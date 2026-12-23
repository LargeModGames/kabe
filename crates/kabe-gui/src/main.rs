//! kabe-gui: the window of kabe. It ends fully when it closes: the renderer runs alone.

// A release build has no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod catalog;
mod draft;
mod edit;
mod ending;
mod link;
mod login;
mod look;
mod pack;
mod runner;
mod stage;
mod widgets;

use eframe::{egui, egui_wgpu, wgpu};

fn main() -> eframe::Result {
    // The entry of the start at login: a run with no console window, and no window of kabe.
    if std::env::args().nth(1).as_deref() == Some("--start") {
        let log = runner::log_path(|name| std::env::var_os(name));
        let started = log.ok_or_else(|| "the system names no folder for the log".to_string());
        if let Err(error) = started.and_then(|log| runner::start(&log)) {
            eprintln!("kabe-gui: {error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    // The graphics API of the renderer on this platform.
    setup.instance_descriptor.backends = if cfg!(windows) {
        wgpu::Backends::from_env().unwrap_or(wgpu::Backends::DX12)
    } else {
        wgpu::Backends::VULKAN
    };
    let own = setup.device_descriptor.clone();
    setup.device_descriptor = std::sync::Arc::new(move |adapter| wgpu::DeviceDescriptor {
        required_features: kabe::render::features(adapter),
        ..own(adapter)
    });
    let size = [1440.0, 900.0];
    #[cfg(debug_assertions)]
    let size = test_size().unwrap_or(size);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("kabe")
            .with_app_id("kabe")
            // No picture from eframe: on Windows the window takes the icon of the program.
            .with_icon(egui::IconData::default())
            .with_inner_size(size)
            .with_min_inner_size([960.0, 600.0]),
        wgpu_options: egui_wgpu::WgpuConfiguration {
            wgpu_setup: setup.into(),
            ..Default::default()
        },
        ..Default::default()
    };
    eframe::run_native(
        "kabe",
        options,
        Box::new(|cc| {
            #[cfg(windows)]
            show_icon(cc);
            Ok(Box::new(app::App::new(cc, package())?))
        }),
    )
}

/// Gives the window the icon of the program, which has a picture for each size. eframe would
/// scale one picture for all of them.
#[cfg(windows)]
fn show_icon(cc: &eframe::CreationContext<'_>) {
    use wgpu::rwh::{HasWindowHandle, RawWindowHandle};
    if let Ok(RawWindowHandle::Win32(window)) = cc.window_handle().map(|handle| handle.as_raw()) {
        kabe::icon::show(window.hwnd);
    }
}

/// The package that the window opens at its start: `kabe-gui FILE.kabe`, as a double click
/// on a package starts it.
fn package() -> Option<std::path::PathBuf> {
    let file = std::path::PathBuf::from(std::env::args_os().nth(1)?);
    let ending = file.extension()?;
    ending.eq_ignore_ascii_case(pack::ENDING).then_some(file)
}

/// The size of the window that a check script asks for: `KABE_GUI_TEST_SIZE=1440x900`.
#[cfg(debug_assertions)]
fn test_size() -> Option<[f32; 2]> {
    let size = std::env::var("KABE_GUI_TEST_SIZE").ok()?;
    let (width, height) = size.split_once('x')?;
    Some([width.parse().ok()?, height.parse().ok()?])
}
