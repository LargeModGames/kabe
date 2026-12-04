//! The pictures of the window: the live picture of one wallpaper, and the stills of the library.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, TextureHandle, TextureId, TextureOptions};
use eframe::egui_wgpu::RenderState;
use eframe::wgpu;
use kabe::picture::Picture;
use kabe::render::{Area, Renderer, STILL_FORMAT};
use kabe::settings::Values;
use kabe::shader::{Language, Source, Uniforms, local_date, wrapped_time};
use kabe::text::Line;
use kabe::wallpaper::{self, Wallpaper};

/// A number that differs when the shader text or a value of a wallpaper differs.
fn shader_key(source: Source<'_>) -> u64 {
    let mut hasher = DefaultHasher::new();
    (source.language == Language::Glsl).hash(&mut hasher);
    source.defines.hash(&mut hasher);
    source.text.hash(&mut hasher);
    hasher.finish()
}

/// A number that differs when the shader, a text line or a picture of a wallpaper differs.
pub fn key(source: Source<'_>) -> u64 {
    let mut hasher = DefaultHasher::new();
    shader_key(source).hash(&mut hasher);
    format!("{:?}{:?}", source.lines, source.pictures).hash(&mut hasher);
    hasher.finish()
}

/// The live picture: one wallpaper that draws each frame into a texture of the window.
pub struct Stage {
    render: RenderState,
    renderer: Option<Renderer>,
    /// The [`key`] of the wallpaper that `renderer` draws.
    shown: Option<u64>,
    /// The [`shader_key`] of the shader that `renderer` has.
    compiled: Option<u64>,
    /// A renderer that a thread makes for a new shader: the [`shader_key`] of the shader,
    /// and the renderer or why it cannot draw.
    making: Option<(u64, mpsc::Receiver<Result<Renderer, String>>)>,
    /// The text and the pictures of the wallpaper that was shown last, for the renderer
    /// that comes from the thread.
    layers: (Vec<Line>, Vec<Picture>),
    texture: Option<wgpu::Texture>,
    id: Option<TextureId>,
    start: Instant,
    last: Instant,
    frames: u32,
    /// The time of the picture while it stands still.
    held: Option<Duration>,
    /// Why the wallpaper cannot draw.
    pub error: Option<String>,
}

impl Stage {
    /// A stage with no wallpaper, on the graphics device of the window.
    pub fn new(render: RenderState) -> Self {
        let now = Instant::now();
        Self {
            render,
            renderer: None,
            shown: None,
            compiled: None,
            making: None,
            layers: (Vec::new(), Vec::new()),
            texture: None,
            id: None,
            start: now,
            last: now,
            frames: 0,
            held: None,
            error: None,
        }
    }

    /// Replaces the text lines and the pictures of the wallpaper on the stage at once, with
    /// no new shader.
    pub fn layers(&mut self, lines: &[Line], pictures: &[Picture]) {
        if let Some(renderer) = &mut self.renderer {
            renderer.set_layers(lines, pictures);
            // The wallpaper that comes next is not the one that was shown.
            self.shown = None;
        }
    }

    /// Where each text line and each picture was in the last frame, in its pixels: left,
    /// top, right, bottom.
    pub fn boxes(&self) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
        let Some(renderer) = &self.renderer else {
            return Default::default();
        };
        (renderer.line_boxes().to_vec(), renderer.picture_boxes())
    }

    /// The time of the picture since its start.
    pub fn clock(&self) -> Duration {
        self.held.unwrap_or_else(|| self.start.elapsed())
    }

    /// Says if the time of the picture stands still.
    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    /// Makes the time of the picture stand still, or go on from where it stood.
    pub fn hold(&mut self, hold: bool) {
        match (hold, self.held) {
            (true, None) => self.held = Some(self.start.elapsed()),
            (false, Some(held)) => {
                self.start = Instant::now() - held;
                self.held = None;
            }
            _ => {}
        }
    }

    /// Puts a wallpaper on the stage. A new shader is compiled by a thread, since that can
    /// take half a second, and the last picture stays until it is done. A wallpaper with an
    /// error leaves the last good picture.
    pub fn show(&mut self, wallpaper: Wallpaper) {
        let source = wallpaper.source();
        if self.shown == Some(key(source)) {
            return;
        }
        self.shown = Some(key(source));
        let shader = shader_key(source);
        self.layers = (source.lines.to_vec(), source.pictures.to_vec());
        match &mut self.renderer {
            // Moved text needs no new shader.
            Some(renderer) if self.compiled == Some(shader) => {
                renderer.set_layers(source.lines, source.pictures);
                self.making = None;
                self.error = None;
            }
            // The renderer that comes takes the text of the moment.
            _ if self
                .making
                .as_ref()
                .is_some_and(|(making, _)| *making == shader) => {}
            _ => {
                let (device, queue) = (self.render.device.clone(), self.render.queue.clone());
                let (sender, receiver) = mpsc::channel();
                // The thread sends no work to the device: see [`Stills::busy`].
                std::thread::spawn(move || {
                    let made = Renderer::new(device, queue, STILL_FORMAT, wallpaper.source());
                    let made = made.inspect(Renderer::ready_media);
                    let _ = sender.send(made.map_err(|error| error.to_string()));
                });
                self.making = Some((shader, receiver));
            }
        }
    }

    /// Takes the renderer that the thread has made, if it is done.
    fn receive(&mut self) {
        let Some((shader, made)) = &self.making else {
            return;
        };
        let shader = *shader;
        match made.try_recv() {
            Ok(Ok(mut renderer)) => {
                renderer.set_layers(&self.layers.0, &self.layers.1);
                self.renderer = Some(renderer);
                self.compiled = Some(shader);
                self.error = None;
            }
            Ok(Err(error)) => self.error = Some(error),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("the shader was not compiled".to_string());
            }
        }
        self.making = None;
    }

    /// Says that no wallpaper can be shown, and why.
    pub fn fail(&mut self, error: String) {
        self.shown = None;
        self.making = None;
        self.error = Some(error);
    }

    /// Draws the frame of this moment at `size` pixels, with the pointer at `mouse` and
    /// text and pictures inside `area`. Gives the texture for the window, or `None` while
    /// there is no picture.
    pub fn draw(&mut self, size: [u32; 2], mouse: [f32; 2], area: Area) -> Option<TextureId> {
        self.receive();
        let clock = self.clock();
        let renderer = self.renderer.as_mut()?;
        renderer.set_area(area);
        let size =
            size.map(|side| side.clamp(1, self.render.device.limits().max_texture_dimension_2d));
        let fits = |texture: &wgpu::Texture| [texture.width(), texture.height()] == size;
        if !self.texture.as_ref().is_some_and(fits) {
            let texture = self.render.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("kabe-stage"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: STILL_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            // egui reads a texture as the bytes of the screen, and the shader writes those.
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let mut egui = self.render.renderer.write();
            let (device, filter) = (&self.render.device, wgpu::FilterMode::Linear);
            match self.id {
                Some(id) => egui.update_egui_texture_from_wgpu_texture(device, &view, filter, id),
                None => self.id = Some(egui.register_native_texture(device, &view, filter)),
            }
            self.texture = Some(texture);
            self.frames = 0;
        }
        let now = Instant::now();
        // The window can draw more often than the picture needs.
        if self.frames > 0 && now - self.last < Duration::from_millis(15) {
            return self.id;
        }
        let uniforms = Uniforms {
            resolution: size.map(|side| side as f32),
            mouse,
            time: wrapped_time(clock),
            delta: (now - self.last).as_secs_f32(),
            frame: self.frames,
            date: local_date(),
        };
        renderer.render(self.texture.as_ref()?, &uniforms).ok()?;
        self.last = now;
        self.frames = self.frames.wrapping_add(1);
        self.id
    }
}

/// The still of one wallpaper: its picture, or why it has none.
struct Still {
    /// The number of the caller for the wallpaper and its values when the still was drawn.
    key: u64,
    picture: Result<TextureHandle, String>,
}

type Drawing = (
    String,
    u64,
    [u32; 2],
    mpsc::Receiver<Result<Renderer, String>>,
);

/// The stills of the library, drawn when a tile first needs one.
pub struct Stills {
    render: RenderState,
    stills: HashMap<String, Still>,
    /// The still that a thread draws now: its name, its number, its size, and the pixels or
    /// the error.
    drawing: Option<Drawing>,
}

/// A still is drawn with this many pixels for each pixel of its tile, and then made small.
const OVERSAMPLE: u32 = 3;

impl Stills {
    /// No stills yet, on the graphics device of the window.
    pub fn new(render: RenderState) -> Self {
        Self {
            render,
            stills: HashMap::new(),
            drawing: None,
        }
    }

    /// The still of the wallpaper `name`, if one is drawn. It can be an old one.
    pub fn get(&self, name: &str) -> Option<&TextureHandle> {
        self.stills.get(name)?.picture.as_ref().ok()
    }

    /// Says if the still of `name` was drawn, or failed, for this number of the caller.
    pub fn is_current(&self, name: &str, key: u64) -> bool {
        self.stills.get(name).is_some_and(|still| still.key == key)
    }

    /// Draws the still whose renderer the thread has made, if it is done. Gives `true` while
    /// a thread still makes one. The frame is drawn here and not by the thread: work that
    /// another thread sends to the device while the window sets up its surface stops the
    /// window.
    pub fn busy(&mut self, ctx: &egui::Context) -> bool {
        let Some((name, key, size, made)) = &self.drawing else {
            return false;
        };
        let picture = match made.try_recv() {
            Ok(made) => made
                .and_then(|mut renderer| {
                    let large = size.map(|side| side * OVERSAMPLE);
                    wallpaper::still_frame(&mut renderer, large, 10)
                })
                .map(|pixels| {
                    let small = shrink(&pixels, *size, OVERSAMPLE);
                    let size = size.map(|side| side as usize);
                    let image = ColorImage::from_rgba_unmultiplied(size, &small);
                    ctx.load_texture(name, image, TextureOptions::LINEAR)
                }),
            Err(mpsc::TryRecvError::Empty) => return true,
            Err(mpsc::TryRecvError::Disconnected) => Err("the still was not drawn".to_string()),
        };
        self.stills
            .insert(name.clone(), Still { key: *key, picture });
        self.drawing = None;
        false
    }

    /// Starts a thread that makes the renderer for the still of the wallpaper in `folder` at
    /// `size` pixels: its frame after 10 seconds. `key` is the number of the caller for this
    /// wallpaper with its values. The window goes on drawing meanwhile, since the shader can
    /// take half a second to compile.
    pub fn start(
        &mut self,
        ctx: &egui::Context,
        (name, key): (&str, u64),
        folder: PathBuf,
        values: Values,
        size: [u32; 2],
    ) {
        let (device, queue) = (self.render.device.clone(), self.render.queue.clone());
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let made = Wallpaper::load(folder, &values)
                .and_then(|wallpaper| wallpaper.still_renderer(device, queue));
            let _ = sender.send(made);
            ctx.request_repaint();
        });
        self.drawing = Some((name.to_string(), key, size, receiver));
    }
}

/// Makes a picture of `size` pixels from one with `by` times its width and height: each
/// pixel is the mean of a block. Both have four bytes for each pixel.
fn shrink(pixels: &[u8], size: [u32; 2], by: u32) -> Vec<u8> {
    let [width, height] = size.map(|side| side as usize);
    let by = by as usize;
    let mut small = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            for channel in 0..4 {
                let mut sum = 0;
                for row in 0..by {
                    let start = ((y * by + row) * width * by + x * by) * 4 + channel;
                    sum += (0..by)
                        .map(|column| u32::from(pixels[start + column * 4]))
                        .sum::<u32>();
                }
                small.push((sum / (by * by) as u32) as u8);
            }
        }
    }
    small
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_picture_has_the_mean_of_each_block() {
        // Two pixels wide and one high, from blocks of two by two.
        let block = |left: [u8; 4], right: [u8; 4]| [left, left, right, right].concat();
        let top = block([0, 10, 20, 255], [100, 100, 100, 255]);
        let bottom = block([4, 30, 20, 255], [200, 100, 0, 255]);
        let pixels = [top, bottom].concat();
        assert_eq!(
            shrink(&pixels, [2, 1], 2),
            [2, 20, 20, 255, 150, 100, 50, 255]
        );
        assert_eq!(shrink(&pixels, [4, 2], 1), pixels);
    }

    #[test]
    fn the_key_of_a_wallpaper_follows_its_text_and_its_values() {
        let values = [("speed".to_string(), "6.0".to_string())];
        let other = [("speed".to_string(), "3.0".to_string())];
        let source = |defines, text| Source {
            language: Language::Wgsl,
            defines,
            text,
            lines: &[],
            pictures: &[],
        };
        let base = key(source(&values, "a"));
        assert_eq!(base, key(source(&values, "a")));
        assert_ne!(base, key(source(&other, "a")));
        assert_ne!(base, key(source(&values, "b")));
        assert_ne!(base, key(Source::glsl("a")));
        // A text line changes the key of the wallpaper, and not that of its shader.
        let line = kabe::text::Line {
            text: "%H:%M".to_string(),
            at: [50.0, 50.0],
            size: 10.0,
            align: kabe::text::Align::Centre,
            font: None,
            colour: [255, 255, 255],
        };
        let with_line = Source {
            lines: std::slice::from_ref(&line),
            ..source(&values, "a")
        };
        assert_ne!(base, key(with_line));
        assert_eq!(shader_key(source(&values, "a")), shader_key(with_line));
    }
}
