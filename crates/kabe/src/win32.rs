//! Windows backend: one wallpaper window for each monitor, behind the desktop icons.

#![allow(unsafe_code)]

use std::num::{NonZeroIsize, NonZeroU32};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use kabe::pacing::Pacer;
use kabe::pause::{Paused, Rules};
use kabe::shader::{Uniforms, wrapped_time};
use kabe::surface::{FULL_SCALE, Target, scaled};
use wgpu::rwh::{RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW,
    HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW, MonitorFromWindow,
    ScreenToClient,
};
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, FindWindowExW,
    FindWindowW, GWL_EXSTYLE, GetCursorPos, GetWindowLongPtrW, IsIconic, IsWindowVisible,
    LWA_ALPHA, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, PostMessageW, QS_ALLINPUT,
    RegisterClassW, SMTO_NORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageTimeoutW,
    SetLayeredWindowAttributes, SetWindowPos, WINDOW_EX_STYLE, WM_CLOSE, WM_DESTROY, WNDCLASSW,
    WS_CHILD, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_VISIBLE,
};
use windows::core::{BOOL, PCWSTR, w};

use crate::wallpaper::Show;

const CLASS: PCWSTR = w!("kabe-wallpaper");

/// Asks Progman to draw the system wallpaper in a child window of its own.
const SPAWN_WORKER: u32 = 0x052C;

/// The time between two checks of the pause rules.
const POLL: Duration = Duration::from_millis(500);

/// Set by Ctrl+C and by a wallpaper window that is asked to close or is destroyed.
static STOP: AtomicBool = AtomicBool::new(false);

/// A wallpaper window, destroyed on drop.
struct Window {
    hwnd: HWND,
    size: [u32; 2],
    /// The size of the picture in pixels: `size` at the render scale.
    drawn: [u32; 2],
    /// The rectangle of the monitor in screen coordinates.
    area: RECT,
    /// The name of the display of the monitor.
    display: [u16; 32],
}

impl Window {
    /// The name of the monitor as a user writes it: `DISPLAY1` for the display `\\.\DISPLAY1`.
    fn name(&self) -> String {
        let end = self.display.iter().position(|&unit| unit == 0);
        let name = String::from_utf16_lossy(&self.display[..end.unwrap_or(self.display.len())]);
        name.trim_start_matches(r"\\.\").to_string()
    }

    /// The part of the monitor that a maximized window fills: all but the taskbar.
    fn work_area(&self) -> RECT {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let known = unsafe {
            GetMonitorInfoW(
                MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
                &mut info,
            )
        };
        if known.as_bool() {
            info.rcWork
        } else {
            self.area
        }
    }

    /// The highest frame limit that makes sense: the monitor shows no more frames.
    fn cap(&self) -> NonZeroU32 {
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let name = PCWSTR(self.display.as_ptr());
        let known = unsafe { EnumDisplaySettingsW(name, ENUM_CURRENT_SETTINGS, &mut mode) };
        // A rate of 0 or 1 stands for the default rate of the hardware. Windows gives 59 for
        // a monitor of 59.94 Hz, so the cap is one above the rate.
        if known.as_bool() && mode.dmDisplayFrequency > 1 {
            NonZeroU32::MIN.saturating_add(mode.dmDisplayFrequency)
        } else {
            NonZeroU32::MAX
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// One monitor: its window, the target on that window and its frame limit.
struct Output {
    // The target is declared before the window, so its surface drops first.
    target: Target,
    window: Window,
    pacer: Pacer,
    /// No frame starts before this time.
    deadline: Instant,
    last: Instant,
    frames: u32,
    paused: Paused,
    /// The frame limit of this monitor.
    fps: NonZeroU32,
}

impl Output {
    fn new(
        instance: &wgpu::Instance,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        module: HINSTANCE,
        window: Window,
        show: &Show,
    ) -> Result<Output, String> {
        let name = window.name();
        let hwnd = NonZeroIsize::new(window.hwnd.0 as isize).ok_or("the window has no handle")?;
        let mut handle = Win32WindowHandle::new(hwnd);
        // Vulkan needs the module handle. DX12 does not.
        handle.hinstance = NonZeroIsize::new(module.0 as isize);
        // SAFETY: the window lives until after the surface drops, here and in `Output`.
        let surface = unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(RawDisplayHandle::Windows(WindowsDisplayHandle::new())),
                raw_window_handle: RawWindowHandle::Win32(handle),
            })
        }
        .map_err(|e| format!("cannot create a surface on the wallpaper window: {e}"))?;
        let target = Target::new(
            surface,
            adapter,
            device.clone(),
            queue.clone(),
            window.drawn,
            show.wallpaper(&name).source(),
        )
        .map_err(|e| e.to_string())?;
        let now = Instant::now();
        Ok(Output {
            target,
            pacer: Pacer::new(window.cap()),
            window,
            deadline: now,
            last: now,
            frames: 0,
            paused: Paused::default(),
            fps: show.fps(&name),
        })
    }

    /// Takes the frame limit of the pause rules, or a pause for `None`.
    fn apply(&mut self, limit: Option<NonZeroU32>, now: Instant) {
        self.paused.set(limit.is_none(), now);
        if let Some(limit) = limit.map(|limit| limit.min(self.window.cap()))
            && self.pacer.fps() != limit
        {
            self.pacer = Pacer::new(limit);
        }
    }

    /// Draws the frame of `now` in a run that began at `start`.
    fn draw(&mut self, cursor: POINT, start: Instant, now: Instant) -> Result<(), String> {
        let mut mouse = cursor;
        unsafe {
            let _ = ScreenToClient(self.window.hwnd, &mut mouse);
        }
        let [size, drawn] =
            [self.window.size, self.window.drawn].map(|s| s.map(|side| side as f32));
        let uniforms = Uniforms {
            resolution: drawn,
            mouse: [
                mouse.x as f32 * drawn[0] / size[0],
                mouse.y as f32 * drawn[1] / size[1],
            ],
            time: wrapped_time(now - start),
            delta: (now - self.last).as_secs_f32(),
            frame: self.frames,
        };
        if self.target.draw(&uniforms).map_err(|e| e.to_string())? {
            self.frames = self.frames.wrapping_add(1);
        }
        self.deadline = self.pacer.next_deadline(now);
        self.last = now;
        Ok(())
    }
}

/// Draws `source` on each monitor until Ctrl+C, `kabe restore` or `end`.
pub fn run(
    show: Show,
    rules: Rules,
    scale: NonZeroU32,
    end: Option<Instant>,
) -> Result<(), String> {
    let progman = find_progman()?;
    unsafe {
        SendMessageTimeoutW(
            progman,
            SPAWN_WORKER,
            WPARAM(0xD),
            LPARAM(1),
            SMTO_NORMAL,
            1000,
            None,
        );
    }
    let icons =
        unsafe { FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), PCWSTR::null()) }
            .map_err(|_| {
                "cannot find the icon view in Progman: kabe needs the desktop layout of \
                 Windows 11 24H2 or newer"
            })?;
    unsafe { SetConsoleCtrlHandler(Some(on_console_ctrl), true) }
        .map_err(|e| format!("cannot handle Ctrl+C: {e}"))?;

    // DX12 is the native path of the Windows compositor. WGPU_BACKEND selects another one.
    let backends = wgpu::Backends::from_env().unwrap_or(wgpu::Backends::DX12);
    let (instance, adapter, device, queue) = kabe::render::open(backends)?;

    // DX12 stretches a picture that is smaller than its window. Vulkan does not.
    let scale = if scale < FULL_SCALE && adapter.get_info().backend != wgpu::Backend::Dx12 {
        eprintln!("kabe: only DX12 can scale the picture up, so the render scale is not used");
        FULL_SCALE
    } else {
        scale
    };
    let module: HINSTANCE = unsafe { GetModuleHandleW(None) }
        .map_err(|e| e.to_string())?
        .into();
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: module,
        lpszClassName: CLASS,
        ..Default::default()
    };
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err("cannot register the window class".to_string());
    }
    let mut outputs = monitors()
        .into_iter()
        .map(|(monitor, display)| {
            let window = create_window(progman, icons, module, monitor, display, scale)?;
            Output::new(&instance, &adapter, &device, &queue, module, window, &show)
        })
        .collect::<Result<Vec<_>, String>>()?;

    #[cfg(debug_assertions)]
    let panic_frame = std::env::var("KABE_TEST_PANIC_FRAME")
        .ok()
        .and_then(|frame| frame.parse::<u32>().ok());
    let start = Instant::now();
    for output in &mut outputs {
        output.apply(Some(output.fps), start);
    }
    // The first check comes after the first frames, so each monitor has a picture.
    let mut next_poll = start + POLL;
    loop {
        pump_messages();
        let now = Instant::now();
        if STOP.load(Ordering::Relaxed) || end.is_some_and(|end| now >= end) {
            break;
        }
        if now >= next_poll {
            next_poll = now + POLL;
            let on_battery = on_battery();
            let areas: Vec<RECT> = outputs.iter().map(|o| o.window.work_area()).collect();
            for (output, covered) in outputs.iter_mut().zip(covered(progman, &areas)) {
                let rules = Rules {
                    fps: output.fps,
                    ..rules
                };
                output.apply(rules.limit(covered, on_battery), now);
            }
        }
        #[cfg(debug_assertions)]
        if let Some(frame) = panic_frame
            && outputs.iter().any(|output| output.frames == frame)
        {
            panic!("test panic at frame {frame}");
        }
        let mut cursor = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut cursor);
        }
        let mut wake = end.map_or(next_poll, |end| end.min(next_poll));
        let mut drawing = false;
        for output in outputs.iter_mut().filter(|o| !o.paused.is_paused()) {
            if now >= output.deadline {
                output.draw(cursor, start, now)?;
            }
            wake = wake.min(output.deadline);
            drawing = true;
        }
        if drawing {
            std::thread::sleep(wake.saturating_duration_since(Instant::now()));
        } else {
            wait_for_message(wake);
        }
    }

    let now = Instant::now();
    let seconds = (now - start).as_secs_f64();
    for output in &outputs {
        let [width, height] = output.window.drawn;
        println!(
            "monitor {}: {width}x{height}, {} frames in {seconds:.1} s ({:.1} per second), \
             paused {:.1} s",
            output.window.name(),
            output.frames,
            f64::from(output.frames) / seconds,
            output.paused.total(now).as_secs_f64()
        );
    }
    Ok(())
}

/// Ends each run by asking its wallpaper windows to close.
pub fn restore() -> Result<(), String> {
    let progman = find_progman()?;
    let next = |after| unsafe { FindWindowExW(Some(progman), after, CLASS, PCWSTR::null()) }.ok();
    let mut windows = Vec::new();
    while let Some(hwnd) = next(windows.last().copied()) {
        windows.push(hwnd);
    }
    for hwnd in &windows {
        unsafe {
            let _ = PostMessageW(Some(*hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    println!("wallpaper windows asked to close: {}", windows.len());
    Ok(())
}

fn find_progman() -> Result<HWND, String> {
    unsafe { FindWindowW(w!("Progman"), PCWSTR::null()) }
        .map_err(|_| "cannot find the desktop window Progman".to_string())
}

/// The rectangle of each monitor in screen coordinates, and the name of its display.
fn monitors() -> Vec<(RECT, [u16; 32])> {
    unsafe extern "system" fn add(
        monitor: HMONITOR,
        _: HDC,
        rect: *mut RECT,
        list: LPARAM,
    ) -> BOOL {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        unsafe {
            let _ = GetMonitorInfoW(monitor, (&raw mut info).cast());
            (*(list.0 as *mut Vec<(RECT, [u16; 32])>)).push((*rect, info.szDevice));
        }
        true.into()
    }
    let mut list: Vec<(RECT, [u16; 32])> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut list as isize));
    }
    list
}

/// Creates a layered child of Progman over `monitor`, just below the icon view.
fn create_window(
    progman: HWND,
    icons: HWND,
    module: HINSTANCE,
    monitor: RECT,
    display: [u16; 32],
    scale: NonZeroU32,
) -> Result<Window, String> {
    let mut origin = POINT {
        x: monitor.left,
        y: monitor.top,
    };
    unsafe {
        let _ = ScreenToClient(progman, &mut origin);
    }
    let (width, height) = (monitor.right - monitor.left, monitor.bottom - monitor.top);
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE,
            CLASS,
            w!("kabe"),
            WS_CHILD | WS_VISIBLE,
            origin.x,
            origin.y,
            width,
            height,
            Some(progman),
            None,
            Some(module),
            None,
        )
    }
    .map_err(|e| format!("cannot create the wallpaper window: {e}"))?;
    let window = Window {
        hwnd,
        size: [width as u32, height as u32],
        drawn: scaled([width as u32, height as u32], scale),
        area: monitor,
        display,
    };
    unsafe {
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA).and_then(|()| {
            SetWindowPos(
                hwnd,
                Some(icons),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        })
    }
    .map_err(|e| format!("cannot place the wallpaper window: {e}"))?;
    Ok(window)
}

/// The state of one scan of the top-level windows.
struct Scan<'a> {
    progman: HWND,
    areas: &'a [RECT],
    covered: Vec<bool>,
}

/// Says for each area if one window of another program hides all of it.
fn covered(progman: HWND, areas: &[RECT]) -> Vec<bool> {
    let mut scan = Scan {
        progman,
        areas,
        covered: vec![false; areas.len()],
    };
    unsafe {
        // The scan stops early, and then EnumWindows reports an error.
        let _ = EnumWindows(Some(visit), LPARAM(&raw mut scan as isize));
    }
    scan.covered
}

unsafe extern "system" fn visit(hwnd: HWND, scan: LPARAM) -> BOOL {
    let scan = unsafe { &mut *(scan.0 as *mut Scan) };
    // The windows come from front to back, and a window behind the desktop hides nothing.
    if hwnd == scan.progman {
        return false.into();
    }
    if let Some(rect) = opaque_rect(hwnd) {
        for (covered, area) in scan.covered.iter_mut().zip(scan.areas) {
            // A full-screen browser gets 1 pixel smaller when it loses the focus.
            *covered |= rect.left <= area.left + 1
                && rect.top <= area.top + 1
                && rect.right >= area.right - 1
                && rect.bottom >= area.bottom - 1;
        }
    }
    scan.covered.contains(&false).into()
}

/// The rectangle of a window that hides what is behind it.
fn opaque_rect(hwnd: HWND) -> Option<RECT> {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        // Overlays and tool windows can have a full-screen rectangle that shows the desktop.
        let style = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
        if (style & (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW)).0 != 0 {
            return None;
        }
        // The shell cloaks a window that it hides, as on another virtual desktop.
        let mut cloaked = 0u32;
        let read = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        if read.is_err() || cloaked != 0 {
            return None;
        }
        // These bounds are what the user sees: they leave out the resize borders.
        let mut rect = RECT::default();
        let size = size_of::<RECT>() as u32;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast(),
            size,
        )
        .ok()?;
        Some(rect)
    }
}

/// Says if the machine runs on battery power.
fn on_battery() -> bool {
    #[cfg(debug_assertions)]
    if let Some(supplies) = std::env::var_os("KABE_TEST_SUPPLIES") {
        return kabe::power::on_battery(std::path::Path::new(&supplies));
    }
    let mut status = SYSTEM_POWER_STATUS::default();
    // 0: the charger is offline. 1: it is online. 255: not known.
    unsafe { GetSystemPowerStatus(&mut status) }.is_ok() && status.ACLineStatus == 0
}

/// Waits for a window message, at most until `until`.
fn wait_for_message(until: Instant) {
    let millis = until.saturating_duration_since(Instant::now()).as_millis() as u32 + 1;
    unsafe {
        let _ = MsgWaitForMultipleObjects(None, false, millis, QS_ALLINPUT);
    }
}

fn pump_messages() {
    let mut message = MSG::default();
    while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        unsafe {
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        // The run ends first, so each surface drops before its window is destroyed.
        WM_CLOSE | WM_DESTROY => {
            STOP.store(true, Ordering::Relaxed);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

unsafe extern "system" fn on_console_ctrl(_: u32) -> BOOL {
    STOP.store(true, Ordering::Relaxed);
    true.into()
}
