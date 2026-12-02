//! The wallpapers of a run: what each monitor draws.

// Only a backend uses the show of a run.
#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::time::Duration;

use kabe::manifest;
use kabe::render::{self, Renderer, STILL_FORMAT};
use kabe::shader::{Language, Source, Uniforms, wrapped_time};
use kabe::surface::Target;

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

    /// The shader file of the wallpaper.
    pub fn path(&self) -> &Path {
        &self.shader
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

    /// Puts the wallpaper at `path` on the outputs (name, target, stale mark) of `monitor`.
    pub fn change<'a>(
        &mut self,
        path: PathBuf,
        monitor: Option<&str>,
        outputs: impl Iterator<Item = (&'a str, Option<&'a mut Target>, &'a mut bool)>,
    ) -> Result<(), String> {
        let wallpaper = Wallpaper::load(path)?;
        let mut found = monitor.is_none();
        for (name, target, stale) in outputs {
            if monitor.is_some_and(|monitor| !monitor.eq_ignore_ascii_case(name)) {
                continue;
            }
            found = true;
            if let Some(target) = target {
                target
                    .set_shader(wallpaper.source())
                    .map_err(|e| e.to_string())?;
            }
            *stale = true;
        }
        if !found {
            return Err(format!(
                "no monitor has the name {}",
                monitor.unwrap_or_default()
            ));
        }
        self.set(wallpaper, monitor);
        Ok(())
    }

    fn set(&mut self, wallpaper: Wallpaper, monitor: Option<&str>) {
        let Some(monitor) = monitor else {
            self.main = wallpaper;
            self.own.iter_mut().for_each(|own| own.wallpaper = None);
            return;
        };
        let same = |own: &&mut Own| own.monitor.eq_ignore_ascii_case(monitor);
        match self.own.iter_mut().find(same) {
            Some(own) => own.wallpaper = Some(wallpaper),
            None => self.own.push(Own {
                monitor: monitor.to_string(),
                wallpaper: Some(wallpaper),
                fps: None,
            }),
        }
    }

    /// The line of `kabe status` for a monitor.
    pub fn status(&self, monitor: &str, paused: bool) -> String {
        format!(
            "monitor {monitor}: {}, {} frames per second{}\n",
            self.wallpaper(monitor).path().display(),
            self.fps(monitor),
            if paused { ", paused" } else { "" }
        )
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

    #[test]
    fn a_set_command_changes_one_monitor_or_each_one() {
        let star = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wallpapers/star-nest");
        let fps = NonZeroU32::new(60).unwrap();
        let mut show = Show {
            main: Wallpaper::load(star.clone()).unwrap(),
            fps,
            own: Vec::new(),
        };
        let mut stale = [false, false];
        fn outputs(
            stale: &mut [bool; 2],
        ) -> impl Iterator<Item = (&str, Option<&mut Target>, &mut bool)> {
            let [first, second] = stale;
            [("DISPLAY1", None, first), ("DISPLAY2", None, second)].into_iter()
        }
        show.change(star.clone(), Some("display2"), outputs(&mut stale))
            .unwrap();
        assert_eq!(stale, [false, true]);
        assert!(std::ptr::eq(show.wallpaper("DISPLAY1"), &show.main));
        assert!(!std::ptr::eq(show.wallpaper("DISPLAY2"), &show.main));
        let error = show.change(star.clone(), Some("DISPLAY3"), outputs(&mut stale));
        assert_eq!(error, Err("no monitor has the name DISPLAY3".to_string()));
        let error = show.change(star.join("nope"), None, outputs(&mut stale));
        assert!(error.is_err());
        assert!(!std::ptr::eq(show.wallpaper("DISPLAY2"), &show.main));
        show.change(star, None, outputs(&mut stale)).unwrap();
        assert_eq!(stale, [true, true]);
        assert!(std::ptr::eq(show.wallpaper("DISPLAY2"), &show.main));
        assert!(
            show.status("DISPLAY1", true)
                .ends_with("60 frames per second, paused\n")
        );
        assert!(
            show.status("DISPLAY1", false)
                .starts_with("monitor DISPLAY1: ")
        );
    }
}
