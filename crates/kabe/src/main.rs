//! kabe: live shader wallpapers.

mod args;
mod wallpaper;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(windows)]
mod win32;

use std::io::ErrorKind;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use kabe::settings::{self, Settings};

use wallpaper::{Show, Wallpaper};

#[cfg(target_os = "linux")]
use wayland::{restore, run};
#[cfg(windows)]
use win32::{restore, run};

#[cfg(not(any(windows, target_os = "linux")))]
const NO_BACKEND: &str = "this platform has no wallpaper backend yet";

#[cfg(not(any(windows, target_os = "linux")))]
fn run(
    _show: Show,
    _rules: kabe::pause::Rules,
    _scale: std::num::NonZeroU32,
    _end: Option<Instant>,
) -> Result<(), String> {
    Err(NO_BACKEND.to_string())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn restore() -> Result<(), String> {
    Err(NO_BACKEND.to_string())
}

fn main() -> ExitCode {
    match args::parse(std::env::args().skip(1)) {
        Ok(args::Parsed::Help) => {
            print!("{}", args::HELP);
            ExitCode::SUCCESS
        }
        Ok(args::Parsed::Version) => {
            println!("kabe {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(args::Parsed::Run(options)) => finish(run_shader(options)),
        Ok(args::Parsed::Shot(options)) => finish(shot(options)),
        Ok(args::Parsed::Restore) => finish(restore()),
        Err(message) => {
            eprintln!("kabe: {message}\n\n{}", args::HELP);
            ExitCode::from(2)
        }
    }
}

/// Reads the settings file `config`, or the one of the user when there is one.
fn file_settings(config: Option<&Path>) -> Result<Settings, String> {
    let user = || settings::user_path(|name| std::env::var_os(name));
    let Some(path) = config.map(Path::to_path_buf).or_else(user) else {
        return Ok(Settings::default());
    };
    match settings::load(&path) {
        Ok(settings) => Ok(settings),
        Err(error) if config.is_none() && error.kind() == ErrorKind::NotFound => {
            Ok(Settings::default())
        }
        Err(error) => Err(format!(
            "cannot read the settings in {}: {error}",
            path.display()
        )),
    }
}

fn run_shader(options: args::Run) -> Result<(), String> {
    let file = file_settings(options.config.as_deref())?;
    let plan = args::resolve(options.settings, file)?;
    let (rules, scale) = (plan.rules, plan.scale);
    let show = Show::load(plan)?;
    let end = options
        .seconds
        .map(|seconds| Instant::now() + Duration::from_secs(seconds.get().into()));
    run(show, rules, scale, end)
}

fn shot(options: args::Shot) -> Result<(), String> {
    let picture = options.picture.display();
    let is_png = options.picture.extension();
    if !is_png.is_some_and(|end| end.eq_ignore_ascii_case("png")) {
        return Err(format!(
            "the picture needs a name that ends in .png: {picture}"
        ));
    }
    let pixels = Wallpaper::load(options.wallpaper)?.still(options.size, options.time)?;
    std::fs::write(&options.picture, kabe::png::encode(options.size, &pixels))
        .map_err(|e| format!("cannot write {picture}: {e}"))
}

fn finish(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("kabe: {message}");
            ExitCode::FAILURE
        }
    }
}
