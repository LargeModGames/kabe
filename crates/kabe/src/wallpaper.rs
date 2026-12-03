//! A wallpaper: a shader file, or a folder with a manifest.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::manifest;
use crate::render::{self, Renderer, STILL_FORMAT};
use crate::shader::{self, Language, Source, Uniforms, wrapped_time};

/// A wallpaper that is read and checked: its shader text and the values of its manifest.
pub struct Wallpaper {
    shader: PathBuf,
    language: Language,
    text: String,
    defines: Vec<(String, String)>,
}

impl Wallpaper {
    /// Reads the shader file or the wallpaper folder at `path`.
    pub fn load(path: PathBuf) -> Result<Self, String> {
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
            if !shader.exists() {
                return format!(
                    "cannot find the wallpaper {name}: no file or folder has this path, and no \
                     wallpaper of the library has this name"
                );
            }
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
        shader::validate(wallpaper.source())
            .map_err(|e| format!("{}: {e}", wallpaper.shader.display()))?;
        Ok(wallpaper)
    }

    /// The shader file of the wallpaper.
    pub fn path(&self) -> &Path {
        &self.shader
    }

    /// The shader text with its language and the values of the manifest.
    pub fn source(&self) -> Source<'_> {
        Source {
            language: self.language,
            defines: &self.defines,
            text: &self.text,
        }
    }

    /// Draws the frame at `time` seconds with no window.
    pub fn still(&self, size: [u32; 2], time: u32) -> Result<Vec<u8>, String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Held by a test that draws: two threads that open Vulkan at the same moment crash its loader.
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn each_wallpaper_folder_of_the_repository_draws_a_picture() {
        let _gpu = GPU.lock();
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

    #[test]
    fn each_own_wallpaper_repeats_within_the_hour() {
        let _gpu = GPU.lock();
        // Wallpapers of other authors, which do not repeat.
        const OTHER: [&str; 1] = ["star-nest"];
        let difference = |a: &[u8], b: &[u8]| {
            let sum: u64 = a
                .iter()
                .zip(b)
                .map(|(a, b)| u64::from(a.abs_diff(*b)))
                .sum();
            sum as f64 / a.len() as f64
        };
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wallpapers");
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if OTHER.iter().any(|name| path.ends_with(name)) {
                continue;
            }
            let mut wallpaper = Wallpaper::load(path.clone()).unwrap();
            // The speed of the manifest, then one that is not a whole number.
            for speed in [None, Some("2.3")] {
                if let Some(speed) = speed {
                    let named = |(name, _): &&mut (String, String)| name == "speed";
                    let value = wallpaper.defines.iter_mut().find(named);
                    let value = value.unwrap_or_else(|| panic!("{} has no speed", path.display()));
                    value.1 = speed.to_string();
                }
                let start = match wallpaper.still([64, 36], 0) {
                    Ok(pixels) => pixels,
                    Err(error) if error.starts_with("cannot find a graphics adapter") => {
                        eprintln!("skipping the wallpaper test: {error}");
                        return;
                    }
                    Err(error) => panic!("{}: {error}", path.display()),
                };
                let second = wallpaper.still([64, 36], 1).unwrap();
                let last = wallpaper.still([64, 36], 3599).unwrap();
                // The step over the wrap is a step of one second, like the step after it.
                let (step, wrap) = (difference(&start, &second), difference(&last, &start));
                assert!(
                    wrap <= 2.0 * step + 0.5,
                    "{} jumps when the time starts again: {wrap} against {step}",
                    path.display()
                );
            }
        }
    }
}
