//! kabe: live shader wallpapers.

mod args;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(windows)]
mod win32;

use std::io::ErrorKind;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use kabe::manifest;
use kabe::settings::{self, Settings};
use kabe::shader::{Language, Source};

#[cfg(target_os = "linux")]
use wayland::{restore, run};
#[cfg(windows)]
use win32::{restore, run};

#[cfg(not(any(windows, target_os = "linux")))]
const NO_BACKEND: &str = "this platform has no wallpaper backend yet";

#[cfg(not(any(windows, target_os = "linux")))]
fn run(
    _source: Source<'_>,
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
    let (mut shader, rules, scale) = args::resolve(options.settings, file)?;
    let manifest = match manifest::of(&shader) {
        Some(file) => Some(
            manifest::load(&file)
                .map_err(|e| format!("cannot read the wallpaper in {}: {e}", file.display()))?,
        ),
        None => None,
    };
    if let Some(manifest) = &manifest {
        shader.clone_from(&manifest.shader);
    }
    let path = shader.display();
    let language = Language::from_path(&shader).ok_or_else(|| {
        format!(
            "cannot tell what {path} is: a shader file ends in .wgsl, .glsl or .frag, and a \
             wallpaper is a folder with {}",
            manifest::FILE
        )
    })?;
    let text = std::fs::read_to_string(&shader).map_err(|e| format!("cannot read {path}: {e}"))?;
    let defines = manifest
        .map(|manifest| manifest.values())
        .unwrap_or_default();
    let source = Source {
        language,
        defines: &defines,
        text: &text,
    };
    kabe::shader::validate(source).map_err(|e| format!("{path}: {e}"))?;
    let end = options
        .seconds
        .map(|seconds| Instant::now() + Duration::from_secs(seconds.get().into()));
    run(source, rules, scale, end)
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
