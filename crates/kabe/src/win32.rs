//! Windows backend: one wallpaper window for each monitor, behind the desktop icons.

#![allow(unsafe_code)]

use std::num::NonZeroIsize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use kabe::pacing::Pacer;
use kabe::render::Renderer;
use kabe::shader::Uniforms;
use wgpu::rwh::{RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR, ScreenToClient};
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowExW, FindWindowW,
    GetCursorPos, LWA_ALPHA, MSG, PM_REMOVE, PeekMessageW, PostMessageW, RegisterClassW,
    SMTO_NORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageTimeoutW,
    SetLayeredWindowAttributes, SetWindowPos, WM_CLOSE, WM_DESTROY, WNDCLASSW, WS_CHILD,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_VISIBLE,
};
use windows::core::{BOOL, PCWSTR, w};

const CLASS: PCWSTR = w!("kabe-wallpaper");

/// Asks Progman to draw the system wallpaper in a child window of its own.
const SPAWN_WORKER: u32 = 0x052C;

/// Set by Ctrl+C and by a wallpaper window that is asked to close or is destroyed.
static STOP: AtomicBool = AtomicBool::new(false);

/// A wallpaper window, destroyed on drop.
struct Window {
    hwnd: HWND,
    size: [u32; 2],
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// One monitor: its window, the surface on that window and the renderer.
struct Output {
    // The surface is declared before the window, so it drops first.
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    window: Window,
    frames: u32,
}

impl Output {
    fn new(
        instance: &wgpu::Instance,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        module: HINSTANCE,
        window: Window,
        source: &str,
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
        let [width, height] = window.size;
        let mut config = surface
            .get_default_config(adapter, width, height)
            .ok_or("the graphics adapter cannot draw on the wallpaper window")?;
        // A shader writes display values, so the format must not encode them again.
        let unorm = wgpu::TextureFormat::Bgra8Unorm;
        if surface.get_capabilities(adapter).formats.contains(&unorm) {
            config.format = unorm;
        }
        config.present_mode = wgpu::PresentMode::Fifo;
        surface.configure(device, &config);
        let renderer = Renderer::new(device.clone(), queue.clone(), config.format, source)
            .map_err(|e| e.to_string())?;
        Ok(Output {
            surface,
            config,
            renderer,
            window,
            frames: 0,
        })
    }

    fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        cursor: POINT,
        mut uniforms: Uniforms,
    ) -> Result<(), String> {
        let texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(device, &self.config);
                return Ok(());
            }
            _ => return Ok(()),
        };
        let mut mouse = cursor;
        unsafe {
            let _ = ScreenToClient(self.window.hwnd, &mut mouse);
        }
        uniforms.resolution = self.window.size.map(|side| side as f32);
        uniforms.mouse = [mouse.x as f32, mouse.y as f32];
        self.renderer
            .render(&texture.texture, &uniforms)
            .map_err(|e| e.to_string())?;
        queue.present(texture);
        self.frames += 1;
        Ok(())
    }
}

/// Draws `source` on each monitor until Ctrl+C, `kabe restore` or `end`.
pub fn run(source: &str, mut pacer: Pacer, end: Option<Instant>) -> Result<(), String> {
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
    loop {
        pump_messages();
        let now = Instant::now();
        if STOP.load(Ordering::Relaxed) || end.is_some_and(|end| now >= end) {
            break;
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
            time: (now - start).as_secs_f32(),
            delta: (now - last).as_secs_f32(),
            frame,
        };
        for output in &mut outputs {
            output.draw(&device, &queue, cursor, uniforms)?;
        }
        frame = frame.wrapping_add(1);
        last = now;
        std::thread::sleep(
            pacer
                .next_deadline(now)
                .saturating_duration_since(Instant::now()),
        );
    }

    let seconds = start.elapsed().as_secs_f64();
    for (index, output) in outputs.iter().enumerate() {
        let [width, height] = output.window.size;
        println!(
            "monitor {}: {width}x{height}, {} frames in {seconds:.1} s ({:.1} per second)",
            index + 1,
            output.frames,
            f64::from(output.frames) / seconds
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
