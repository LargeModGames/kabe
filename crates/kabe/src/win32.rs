//! Windows backend: one wallpaper window for each monitor, behind the desktop icons.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::num::NonZeroIsize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use kabe::pacing::Pacer;
use kabe::pause::{Paused, Rules};
use kabe::shader::{Source, Uniforms, wrapped_time};
use kabe::surface::Target;
use wgpu::rwh::{RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR, ScreenToClient};
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, FindWindowExW,
    FindWindowW, GWL_EXSTYLE, GetCursorPos, GetWindowLongPtrW, IsIconic, IsWindowVisible,
    LWA_ALPHA, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, PostMessageW, QS_ALLINPUT,
    RegisterClassW, SMTO_NORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageTimeoutW,
    SetLayeredWindowAttributes, SetWindowPos, WINDOW_EX_STYLE, WM_CLOSE, WM_DESTROY, WNDCLASSW,
    WS_CHILD, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_VISIBLE,
};
use windows::core::{BOOL, HRESULT, PCWSTR, w};

// The `windows` crate has this call behind the feature `Win32_Graphics_Dwm`.
windows::core::link!("dwmapi.dll" "system" fn DwmGetWindowAttribute(hwnd: HWND, attribute: u32, value: *mut c_void, size: u32) -> HRESULT);

/// The attribute of a window that the shell hides, as on another virtual desktop.
const DWMWA_CLOAKED: u32 = 14;

/// The rectangle of a window that the user sees, without its resize borders.
const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;

// The `windows` crate has this call behind the feature `Win32_System_Power`. The status has
// 12 bytes, and the first one is the state of the charger.
windows::core::link!("kernel32.dll" "system" fn GetSystemPowerStatus(status: *mut [u8; 12]) -> BOOL);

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
    /// The rectangle of the monitor in screen coordinates.
    area: RECT,
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// One monitor: its window and the target on that window.
struct Output {
    // The target is declared before the window, so its surface drops first.
    target: Target,
    window: Window,
    frames: u32,
    paused: Paused,
}

impl Output {
    fn new(
        instance: &wgpu::Instance,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        module: HINSTANCE,
        window: Window,
        source: Source<'_>,
    ) -> Result<Output, String> {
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
            window.size,
            source,
        )
        .map_err(|e| e.to_string())?;
        Ok(Output {
            target,
            window,
            frames: 0,
            paused: Paused::default(),
        })
    }

    fn draw(&mut self, cursor: POINT, mut uniforms: Uniforms) -> Result<(), String> {
        let mut mouse = cursor;
        unsafe {
            let _ = ScreenToClient(self.window.hwnd, &mut mouse);
        }
        uniforms.resolution = self.window.size.map(|side| side as f32);
        uniforms.mouse = [mouse.x as f32, mouse.y as f32];
        if self.target.draw(&uniforms).map_err(|e| e.to_string())? {
            self.frames += 1;
        }
        Ok(())
    }
}

/// Draws `source` on each monitor until Ctrl+C, `kabe restore` or `end`.
pub fn run(source: Source<'_>, rules: Rules, end: Option<Instant>) -> Result<(), String> {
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
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::from_env().unwrap_or(wgpu::Backends::DX12),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .map_err(|e| format!("cannot find a graphics adapter: {e}"))?;
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .map_err(|e| format!("cannot open the graphics adapter: {e}"))?;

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
        .map(|monitor| {
            let window = create_window(progman, icons, module, monitor)?;
            Output::new(&instance, &adapter, &device, &queue, module, window, source)
        })
        .collect::<Result<Vec<_>, String>>()?;

    #[cfg(debug_assertions)]
    let panic_frame = std::env::var("KABE_TEST_PANIC_FRAME")
        .ok()
        .and_then(|frame| frame.parse::<u32>().ok());
    let start = Instant::now();
    let mut last = start;
    let mut frame = 0u32;
    let mut pacer = Pacer::new(rules.fps);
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
            let areas: Vec<RECT> = outputs.iter().map(|output| output.window.area).collect();
            for (output, covered) in outputs.iter_mut().zip(covered(progman, &areas)) {
                let limit = rules.limit(covered, on_battery);
                output.paused.set(limit.is_none(), now);
                if let Some(limit) = limit
                    && pacer.fps() != limit
                {
                    pacer = Pacer::new(limit);
                }
            }
        }
        if outputs.iter().all(|output| output.paused.is_paused()) {
            wait_for_message(end.map_or(next_poll, |end| end.min(next_poll)));
            continue;
        }
        #[cfg(debug_assertions)]
        if panic_frame == Some(frame) {
            panic!("test panic at frame {frame}");
        }
        let mut cursor = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut cursor);
        }
        let uniforms = Uniforms {
            resolution: [0.0; 2],
            mouse: [0.0; 2],
            time: wrapped_time(now - start),
            delta: (now - last).as_secs_f32(),
            frame,
        };
        for output in &mut outputs {
            if !output.paused.is_paused() {
                output.draw(cursor, uniforms)?;
            }
        }
        frame = frame.wrapping_add(1);
        last = now;
        std::thread::sleep(
            pacer
                .next_deadline(now)
                .saturating_duration_since(Instant::now()),
        );
    }

    let now = Instant::now();
    let seconds = (now - start).as_secs_f64();
    for (index, output) in outputs.iter().enumerate() {
        let [width, height] = output.window.size;
        println!(
            "monitor {}: {width}x{height}, {} frames in {seconds:.1} s ({:.1} per second), \
             paused {:.1} s",
            index + 1,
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

/// The rectangle of each monitor in screen coordinates.
fn monitors() -> Vec<RECT> {
    unsafe extern "system" fn add(_: HMONITOR, _: HDC, rect: *mut RECT, list: LPARAM) -> BOOL {
        unsafe { (*(list.0 as *mut Vec<RECT>)).push(*rect) };
        true.into()
    }
    let mut list: Vec<RECT> = Vec::new();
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
        area: monitor,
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
        let mut cloaked = 0u32;
        let read = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        if read.is_err() || cloaked != 0 {
            return None;
        }
        let mut rect = RECT::default();
        let size = size_of::<RECT>() as u32;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast(),
            size,
        )
        .ok()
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
    let mut status = [0u8; 12];
    // 0: the charger is offline. 1: it is online. 255: not known.
    unsafe { GetSystemPowerStatus(&mut status) }.as_bool() && status[0] == 0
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
