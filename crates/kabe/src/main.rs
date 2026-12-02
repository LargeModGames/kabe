//! kabe: live shader wallpapers.

mod args;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(windows)]
mod win32;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use kabe::manifest;
use kabe::render::{self, Renderer, STILL_FORMAT};
use kabe::settings::{self, Settings};
use kabe::shader::{Language, Source, Uniforms, wrapped_time};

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

/// A wallpaper that is read and checked: its shader text and the values of its manifest.
struct Wallpaper {
    shader: PathBuf,
    language: Language,
    text: String,
    defines: Vec<(String, String)>,
}

impl Wallpaper {
    /// Reads the shader file or the wallpaper folder at `path`.
    fn load(path: PathBuf) -> Result<Self, String> {
        let manifest = match manifest::of(&path) {
            Some(file) => Some(
                manifest::load(&file)
                    .map_err(|e| format!("cannot read the wallpaper in {}: {e}", file.display()))?,
            ),
            None => None,
        };
        let shader = manifest.as_ref().map_or(path, |m| m.shader.clone());
        let name = shader.display();
        let language = Language::from_path(&shader).ok_or_else(|| {
            format!(
                "cannot tell what {name} is: a shader file ends in .wgsl, .glsl or .frag, and a \
                 wallpaper is a folder with {}",
                manifest::FILE
            )
        })?;
        let text =
            std::fs::read_to_string(&shader).map_err(|e| format!("cannot read {name}: {e}"))?;
        let defines = manifest.map(|m| m.values(language)).unwrap_or_default();
        let wallpaper = Self {
            shader,
            language,
            text,
            defines,
        };
        kabe::shader::validate(wallpaper.source())
            .map_err(|e| format!("{}: {e}", wallpaper.shader.display()))?;
        Ok(wallpaper)
    }

    fn source(&self) -> Source<'_> {
        Source {
            language: self.language,
            defines: &self.defines,
            text: &self.text,
        }
    }

    /// Draws the frame at `time` seconds with no window.
    fn still(&self, size: [u32; 2], time: u32) -> Result<Vec<u8>, String> {
        // The graphics API of a run on this platform.
        let backends = if cfg!(windows) {
            wgpu::Backends::from_env().unwrap_or(wgpu::Backends::DX12)
        } else {
            wgpu::Backends::VULKAN
        };
        let (_, _, device, queue) = render::open(backends)?;
        let renderer = Renderer::new(device, queue, STILL_FORMAT, self.source())
            .map_err(|e| format!("{}: {e}", self.shader.display()))?;
        let [width, height] = size.map(|side| side as f32);
        // The frame of a run that draws 60 frames per second, with the pointer in the centre.
        let uniforms = Uniforms {
            resolution: [width, height],
            mouse: [width / 2.0, height / 2.0],
            time: wrapped_time(Duration::from_secs(time.into())),
            delta: 1.0 / 60.0,
            frame: time.saturating_mul(60),
        };
        renderer.still(size, &uniforms).map_err(|e| e.to_string())
    }
}

fn run_shader(options: args::Run) -> Result<(), String> {
    let file = file_settings(options.config.as_deref())?;
    let (shader, rules, scale) = args::resolve(options.settings, file)?;
    let wallpaper = Wallpaper::load(shader)?;
    let end = options
        .seconds
        .map(|seconds| Instant::now() + Duration::from_secs(seconds.get().into()));
    run(wallpaper.source(), rules, scale, end)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_wallpaper_folder_of_the_repository_draws_a_picture() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wallpapers");
        let mut count = 0;
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let wallpaper = Wallpaper::load(path.clone()).unwrap();
            let pixels = match wallpaper.still([64, 36], 10) {
                Ok(pixels) => pixels,
                Err(error) if error.starts_with("cannot find a graphics adapter") => {
                    eprintln!("skipping the wallpaper test: {error}");
                    return;
                }
                Err(error) => panic!("{}: {error}", path.display()),
            };
            let pixels = pixels.as_chunks::<4>().0;
            let flat = pixels.iter().all(|pixel| *pixel == pixels[0]);
            assert!(!flat, "{} draws one flat colour", path.display());
            count += 1;
        }
        assert!(count > 0);
    }
}
