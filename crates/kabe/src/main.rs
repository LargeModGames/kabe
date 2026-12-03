//! kabe: live shader wallpapers.

mod args;
mod show;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(windows)]
mod win32;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[cfg(any(windows, target_os = "linux"))]
use kabe::command::send;
use kabe::command::{self, Command};
use kabe::library::Library;
use kabe::settings::{self, Settings, Values};
use kabe::wallpaper::Wallpaper;

use show::Show;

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

#[cfg(not(any(windows, target_os = "linux")))]
fn send(_command: &Command) -> Result<String, String> {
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
        Ok(args::Parsed::Command(command)) => finish(tell(command)),
        Ok(args::Parsed::Restore) => finish(restore()),
        Err(message) => {
            eprintln!("kabe: {message}\n\n{}", args::HELP);
            ExitCode::from(2)
        }
    }
}

/// The path of the wallpaper that an argument of the command line names.
fn named(library: &Library, wallpaper: &Path) -> PathBuf {
    library.locate(wallpaper, Path::new(""))
}

/// Reads the settings file `config`, or the one of the user when there is one.
fn file_settings(config: Option<&Path>, library: &Library) -> Result<Settings, String> {
    let user = || settings::user_path(|name| std::env::var_os(name));
    let Some(path) = config.map(Path::to_path_buf).or_else(user) else {
        return Ok(Settings::default());
    };
    match settings::load(&path, library) {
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

fn run_shader(mut options: args::Run) -> Result<(), String> {
    let library = Library::here();
    let given = &mut options.settings.shader;
    *given = given.take().map(|shader| named(&library, &shader));
    let (given, config) = (options.settings, options.config);
    // The plan from the settings file of a `reload` command, or from the file of the start.
    let replan = move |file: Option<&Path>| {
        let file = file_settings(file.or(config.as_deref()), &library)?;
        args::resolve(given.clone(), file)
    };
    let (show, rules, scale) = Show::start(Rc::new(replan))?;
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
    let wallpaper = named(&Library::here(), &options.wallpaper);
    let wallpaper = Wallpaper::load(wallpaper, &Values::default())?;
    let pixels = wallpaper.still(options.size, options.time)?;
    std::fs::write(&options.picture, kabe::png::encode(options.size, &pixels))
        .map_err(|e| format!("cannot write {picture}: {e}"))
}

/// Sends a command to the run that is active and prints its answer.
fn tell(mut command: Command) -> Result<(), String> {
    if let Command::Set { wallpaper, .. } = &mut command {
        *wallpaper = std::path::absolute(named(&Library::here(), wallpaper))
            .map_err(|e| format!("cannot use {}: {e}", wallpaper.display()))?;
        // The run reads the wallpaper again. This gives an error of it with no run needed.
        Wallpaper::load(wallpaper.clone(), &Values::default())?;
    }
    if let Command::Reload { file: Some(file) } = &mut command {
        *file = std::path::absolute(&*file)
            .map_err(|e| format!("cannot use {}: {e}", file.display()))?;
    }
    let answer = send(&command)?;
    match answer.strip_prefix(command::ERROR) {
        Some(error) => Err(error.trim_end().to_string()),
        None if answer.is_empty() => Err("the run gave no answer".to_string()),
        None => {
            print!("{answer}");
            Ok(())
        }
    }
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
