//! A wallpaper: a shader file, or a folder with a manifest.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::aa::Aa;
use crate::manifest;
use crate::passes::Passes;
use crate::picture::Picture;
use crate::render::{self, Renderer, STILL_FORMAT};
use crate::settings::Values;
use crate::shader::{self, Language, Source, Uniforms, local_date, wrapped_time};
use crate::text::Line;

/// A wallpaper that is read and checked: its shader text and the values of its manifest.
pub struct Wallpaper {
    origin: PathBuf,
    shader: PathBuf,
    language: Language,
    text: String,
    defines: Vec<(String, String)>,
    lines: Vec<Line>,
    pictures: Vec<Picture>,
    audio: bool,
    passes: Passes,
    fps: Option<NonZeroU32>,
    notes: Vec<String>,
}

impl Wallpaper {
    /// Reads the shader file or the wallpaper folder at `path`, with the values that the
    /// settings give it.
    pub fn load(path: PathBuf, values: &Values) -> Result<Self, String> {
        let mut notes = Vec::new();
        let origin = std::path::absolute(&path).unwrap_or_else(|_| path.clone());
        let manifest = match manifest::of(&path) {
            Some(file) => {
                let mut manifest = manifest::load(&file)
                    .map_err(|e| format!("cannot read the wallpaper in {}: {e}", file.display()))?;
                let folder = file.parent().and_then(Path::file_name);
                notes = manifest.apply(folder.and_then(|name| name.to_str()), values);
                Some(manifest)
            }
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
                "cannot tell what {name} is: a shader file ends in .wgsl, .glsl, .frag or .hlsl, \
                 and a wallpaper is a folder with {}",
                manifest::FILE
            )
        })?;
        let text =
            std::fs::read_to_string(&shader).map_err(|e| format!("cannot read {name}: {e}"))?;
        // The files of a wallpaper are beside its manifest, or beside a shader with none.
        let folder = manifest::of(&origin).unwrap_or_else(|| origin.clone());
        let mut passes = manifest.as_ref().map(manifest::Manifest::passes);
        let mut passes = passes.take().unwrap_or_default();
        if language == Language::Hlsl || !passes.list.is_empty() || passes.common.is_some() {
            passes.read(folder.parent().unwrap_or(Path::new("")), &text)?;
        }
        let (defines, lines, pictures, audio, fps) = manifest
            .map(|m| (m.values(language), m.lines(), m.pictures(), m.audio, m.fps))
            .unwrap_or_default();
        let mut wallpaper = Self {
            origin,
            shader,
            language,
            text,
            defines,
            lines,
            pictures,
            audio,
            passes,
            fps,
            notes,
        };
        let built = shader::build(wallpaper.source(), Aa::Off)
            .map_err(|e| format!("{}: {e}", wallpaper.shader.display()))?;
        wallpaper.notes.extend(built.notes);
        Ok(wallpaper)
    }

    /// The shader file of the wallpaper.
    pub fn path(&self) -> &Path {
        &self.shader
    }

    /// What was read: the folder, the manifest or the shader file, as a full path.
    pub fn origin(&self) -> &Path {
        &self.origin
    }

    /// The most frames in a second that the wallpaper needs, when its manifest says so.
    pub fn fps(&self) -> Option<NonZeroU32> {
        self.fps
    }

    /// A line for each value of the settings that does not fit this wallpaper, and for each
    /// value of an HLSL shader that nothing sets.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// The shader text with its language and the values of the manifest.
    pub fn source(&self) -> Source<'_> {
        Source {
            language: self.language,
            defines: &self.defines,
            text: &self.text,
            lines: &self.lines,
            pictures: &self.pictures,
            audio: self.audio,
            passes: &self.passes,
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
        self.still_on(device, queue, size, time)
    }

    /// Draws the frame at `time` seconds with no window, on a graphics device that is open.
    pub fn still_on(
        &self,
        device: wgpu::Device,
        queue: wgpu::Queue,
        size: [u32; 2],
        time: u32,
    ) -> Result<Vec<u8>, String> {
        let mut renderer = self.still_renderer(device, queue)?;
        still_frame(&mut renderer, size, time)
    }

    /// The renderer of the stills of this wallpaper, with what its first frame reads of the
    /// playing track. This is the slow part of a still, and it sends no work to the device,
    /// so another thread than the one that draws can do it.
    pub fn still_renderer(
        &self,
        device: wgpu::Device,
        queue: wgpu::Queue,
    ) -> Result<Renderer, String> {
        let renderer = Renderer::new(device, queue, STILL_FORMAT, self.source())
            .map_err(|e| format!("{}: {e}", self.shader.display()))?;
        renderer.ready_media();
        Ok(renderer)
    }
}

/// Draws the frame at `time` seconds with a renderer of [`Wallpaper::still_renderer`].
pub fn still_frame(renderer: &mut Renderer, size: [u32; 2], time: u32) -> Result<Vec<u8>, String> {
    let uniforms = still_uniforms(size, time);
    renderer.still(size, &uniforms).map_err(|e| e.to_string())
}

/// Draws some of the frames that a wallpaper with a state needs before [`still_frame`], so a
/// window can go on between them. The result says if all of them are drawn.
pub fn warm_up(renderer: &mut Renderer, size: [u32; 2], time: u32) -> Result<bool, String> {
    let uniforms = still_uniforms(size, time);
    let warm = renderer.warm_up(size, &uniforms, 10);
    warm.map_err(|e| e.to_string())
}

/// The frame of a run that draws 60 frames per second, with the pointer in the centre.
fn still_uniforms(size: [u32; 2], time: u32) -> Uniforms {
    let [width, height] = size.map(|side| side as f32);
    Uniforms {
        resolution: [width, height],
        mouse: [width / 2.0, height / 2.0],
        time: wrapped_time(Duration::from_secs(time.into())),
        delta: 1.0 / 60.0,
        frame: time.saturating_mul(60),
        date: local_date(),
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
            let wallpaper = Wallpaper::load(path.clone(), &Values::default()).unwrap();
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
        // A wallpaper of another author does not repeat, and the state of a simulation goes on.
        const OTHER: [&str; 2] = ["star-nest", "coral"];
        let difference = |a: &[u8], b: &[u8]| {
            let sum: u64 = a
                .iter()
                .zip(b)
                .map(|(a, b)| u64::from(a.abs_diff(*b)))
                .sum();
            sum as f64 / a.len() as f64
        };
        let backends = if cfg!(windows) {
            wgpu::Backends::DX12
        } else {
            wgpu::Backends::VULKAN
        };
        let (_, _, device, queue) = match render::open(backends) {
            Ok(gpu) => gpu,
            Err(error) if error.starts_with("cannot find a graphics adapter") => {
                eprintln!("skipping the wallpaper test: {error}");
                return;
            }
            Err(error) => panic!("{error}"),
        };
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wallpapers");
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if OTHER.iter().any(|name| path.ends_with(name)) {
                continue;
            }
            let mut wallpaper = Wallpaper::load(path.clone(), &Values::default()).unwrap();
            // A wallpaper that only the sound moves has no clock, and so no speed.
            let has_speed = wallpaper.defines.iter().any(|(name, _)| name == "speed");
            if wallpaper.audio && !has_speed {
                continue;
            }
            // The speed of the manifest, then one that is not a whole number. The waves of the
            // sea have the speed of real ones.
            let speeds = [None, Some("2.3")];
            let count = if path.ends_with("swell") { 1 } else { 2 };
            for speed in &speeds[..count] {
                if let Some(speed) = speed {
                    let named = |(name, _): &&mut (String, String)| name == "speed";
                    let value = wallpaper.defines.iter_mut().find(named);
                    let value = value.unwrap_or_else(|| panic!("{} has no speed", path.display()));
                    value.1 = speed.to_string();
                }
                // One renderer for the three stills: the shader is the slow part.
                let mut renderer = wallpaper
                    .still_renderer(device.clone(), queue.clone())
                    .unwrap();
                let [start, second, last] =
                    [0, 1, 3599].map(|time| still_frame(&mut renderer, [64, 36], time).unwrap());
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
    fn a_value_of_the_settings_changes_the_picture() {
        let _gpu = GPU.lock();
        let scratch = std::env::temp_dir().join(format!("kabe-values-{}", std::process::id()));
        let folder = scratch.join("flat");
        std::fs::create_dir_all(&folder).unwrap();
        let shader =
            "fn main_image(p: vec2<f32>) -> vec4<f32> {\n    return vec4<f32>(tint, 1.0);\n}\n";
        std::fs::write(folder.join("flat.wgsl"), shader).unwrap();
        let manifest = "shader = \"flat.wgsl\"\n[define]\ntint = \"#000000\"\n";
        std::fs::write(folder.join(manifest::FILE), manifest).unwrap();
        let settings = "[values]\ntint = \"#7aa2f7\"\n[wallpaper.flat]\nnope = 1\n";
        let values = crate::settings::parse(settings).unwrap().values;
        let wallpaper = Wallpaper::load(folder, &values);
        let _ = std::fs::remove_dir_all(&scratch);
        let wallpaper = wallpaper.unwrap();
        assert_eq!(
            wallpaper.notes(),
            ["[wallpaper.flat] of the settings: the wallpaper has no value `nope`"]
        );
        match wallpaper.still([4, 4], 0) {
            Ok(pixels) => assert_eq!(pixels[..4], [122, 162, 247, 255]),
            Err(error) if error.starts_with("cannot find a graphics adapter") => {
                eprintln!("skipping the wallpaper test: {error}");
            }
            Err(error) => panic!("{error}"),
        }
    }
}
