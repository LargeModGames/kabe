//! The wallpapers of a run: what each monitor draws.

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::time::Duration;

use kabe::manifest;
use kabe::render::{self, Renderer, STILL_FORMAT};
use kabe::shader::{Language, Source, Uniforms, wrapped_time};

use crate::args::Plan;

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

/// What one monitor draws when it differs from the main wallpaper.
struct Own {
    monitor: String,
    wallpaper: Option<Wallpaper>,
    fps: Option<NonZeroU32>,
}

/// What a run draws: the main wallpaper, and what single monitors draw in its place.
pub struct Show {
    main: Wallpaper,
    fps: NonZeroU32,
    own: Vec<Own>,
}

impl Show {
    /// Reads each wallpaper of `plan`.
    pub fn load(plan: Plan) -> Result<Self, String> {
        let own = plan.monitors.into_iter().map(|(monitor, settings)| {
            Ok(Own {
                monitor,
                wallpaper: settings.shader.map(Wallpaper::load).transpose()?,
                fps: settings.fps,
            })
        });
        Ok(Self {
            main: Wallpaper::load(plan.shader)?,
            fps: plan.rules.fps,
            own: own.collect::<Result<_, String>>()?,
        })
    }

    fn own(&self, monitor: &str) -> Option<&Own> {
        let same = |own: &&Own| own.monitor.eq_ignore_ascii_case(monitor);
        self.own.iter().find(same)
    }

    /// The wallpaper of the monitor with this name.
    pub fn wallpaper(&self, monitor: &str) -> &Wallpaper {
        let own = self.own(monitor).and_then(|own| own.wallpaper.as_ref());
        own.unwrap_or(&self.main)
    }

    /// The frame limit of the monitor with this name.
    pub fn fps(&self, monitor: &str) -> NonZeroU32 {
        let own = self.own(monitor).and_then(|own| own.fps);
        own.unwrap_or(self.fps)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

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

    #[test]
    fn a_monitor_with_its_own_table_draws_that_and_the_others_draw_the_main_wallpaper() {
        let star = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wallpapers/star-nest");
        let fps = |rate| NonZeroU32::new(rate).unwrap();
        let wallpaper = || Wallpaper::load(star.clone()).unwrap();
        let show = Show {
            main: wallpaper(),
            fps: fps(60),
            own: vec![
                Own {
                    monitor: "DISPLAY2".to_string(),
                    wallpaper: None,
                    fps: Some(fps(30)),
                },
                Own {
                    monitor: "eDP-1".to_string(),
                    wallpaper: Some(wallpaper()),
                    fps: None,
                },
            ],
        };
        assert_eq!(show.fps("DISPLAY1"), fps(60));
        assert_eq!(show.fps("display2"), fps(30));
        assert_eq!(show.fps("eDP-1"), fps(60));
        assert!(std::ptr::eq(show.wallpaper("DISPLAY2"), &show.main));
        assert!(!std::ptr::eq(show.wallpaper("edp-1"), &show.main));
    }
}
