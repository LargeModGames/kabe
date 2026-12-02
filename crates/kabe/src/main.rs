//! kabe: live shader wallpapers.

mod args;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(windows)]
mod win32;

use std::process::ExitCode;
use std::time::{Duration, Instant};

use kabe::pause::{OnBattery, Rules};
use kabe::shader::{Language, Source};

#[cfg(target_os = "linux")]
use wayland::{restore, run};
#[cfg(windows)]
use win32::{restore, run};

#[cfg(not(any(windows, target_os = "linux")))]
const NO_BACKEND: &str = "this platform has no wallpaper backend yet";

#[cfg(not(any(windows, target_os = "linux")))]
fn run(_source: Source<'_>, _rules: Rules, _end: Option<Instant>) -> Result<(), String> {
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
        Ok(args::Parsed::Run(options)) => finish(run_shader(&options)),
        Ok(args::Parsed::Restore) => finish(restore()),
        Err(message) => {
            eprintln!("kabe: {message}\n\n{}", args::HELP);
            ExitCode::from(2)
        }
    }
}

fn run_shader(options: &args::Run) -> Result<(), String> {
    let path = options.shader.display();
    let language = Language::from_path(&options.shader).ok_or_else(|| {
        format!("cannot tell the language of {path}: the name must end in .wgsl, .glsl or .frag")
    })?;
    let text =
        std::fs::read_to_string(&options.shader).map_err(|e| format!("cannot read {path}: {e}"))?;
    let source = Source {
        language,
        text: &text,
    };
    kabe::shader::validate(source).map_err(|e| format!("{path}: {e}"))?;
    let end = options
        .seconds
        .map(|seconds| Instant::now() + Duration::from_secs(seconds.get().into()));
    let rules = Rules {
        fps: options.fps,
        pause_covered: options.pause_covered,
        on_battery: OnBattery::Draw,
    };
    run(source, rules, end)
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
