//! Offscreen and surface-agnostic shader renderer built on wgpu.

use std::fmt;
use std::num::NonZeroU64;
use std::sync::Arc;

use crate::aa::{self, Aa, Post};
use crate::audio;
use crate::graph::{Graph, Host};
use crate::hlsl::{GROUP, PICTURE};
use crate::lyrics;
use crate::media::{self, Cover};
use crate::picture::{self, Picture};
use crate::shader::{self, Language, ShaderError, Source, Uniforms};
use crate::text::{Layer, Line};

/// Error returned when creating, updating, or running a renderer fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    /// The wallpaper shader failed parsing or validation.
    Shader(ShaderError),
    /// The GPU backend rejected the shader module or render pipeline.
    Pipeline(String),
    /// The target texture format does not match the renderer pipeline format.
    FormatMismatch {
        /// Format the renderer pipeline was compiled for.
        expected: wgpu::TextureFormat,
        /// Format of the texture passed to [`Renderer::render`].
        actual: wgpu::TextureFormat,
    },
    /// The graphics adapter cannot draw on the surface.
    Surface,
    /// A side of a still is 0 or above this limit of the graphics adapter.
    Size(u32),
}

impl From<ShaderError> for RenderError {
    fn from(err: ShaderError) -> Self {
        Self::Shader(err)
    }
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shader(err) => err.fmt(f),
            Self::Pipeline(message) => f.write_str(message),
            Self::FormatMismatch { expected, actual } => {
                write!(
                    f,
                    "target texture format {actual:?} does not match pipeline format {expected:?}"
                )
            }
            Self::Surface => f.write_str("the graphics adapter cannot draw on the surface"),
            Self::Size(limit) => {
                write!(
                    f,
                    "each side of the picture must be from 1 to {limit} pixels"
                )
            }
        }
    }
}

impl std::error::Error for RenderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Shader(err) => Some(err),
            Self::Pipeline(_) | Self::FormatMismatch { .. } | Self::Surface | Self::Size(_) => None,
        }
    }
}

/// The graphics objects that [`open`] gives.
pub type Gpu = (wgpu::Instance, wgpu::Adapter, wgpu::Device, wgpu::Queue);

/// Opens the fast graphics adapter of `backends`.
pub fn open(backends: wgpu::Backends) -> Result<Gpu, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .map_err(|e| format!("cannot find a graphics adapter: {e}"))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: features(&adapter),
        ..Default::default()
    }))
    .map_err(|e| format!("cannot open the graphics adapter: {e}"))?;
    Ok((instance, adapter, device, queue))
}

/// The optional features of `adapter` that a renderer uses.
#[must_use]
pub fn features(adapter: &wgpu::Adapter) -> wgpu::Features {
    adapter.features() & wgpu::Features::FLOAT32_FILTERABLE
}

/// The texture format of a renderer that makes stills.
pub const STILL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Renders one wallpaper shader into caller-supplied textures.
#[derive(Debug)]
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    bind_group_layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    /// The passes before the shader, and what it reads itself.
    graph: Graph,
    /// The frames that are left before a still, when it has begun.
    ahead: Option<u32>,
    /// The spectrum and the waveform of the sound, see [`audio::Frame::texture`].
    audio_texture: wgpu::Texture,
    /// The shader reads the playing track.
    media: bool,
    /// The wallpaper reacts to the sound.
    audio: bool,
    lines: Vec<Line>,
    /// Draws `lines`. A wallpaper with no text has none.
    layer: Option<Layer>,
    pictures: Vec<Picture>,
    /// Draws `pictures`. A wallpaper with no picture has none.
    picture_layer: Option<picture::Layer>,
    area: Area,
    /// The area of the last frame in its pixels.
    drawn: [f32; 4],
    /// The method of the settings.
    wanted: Aa,
    /// The method that fits the wallpaper.
    aa: Aa,
    /// The passes after the shader of `aa`. Off and SSAA have none.
    post: Option<Post>,
}

/// The part of the picture that no bar of the system covers, such as the taskbar: left, top,
/// right and bottom as fractions of the picture, from its top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area(pub [f32; 4]);

impl Area {
    /// The whole picture.
    pub const WHOLE: Self = Self([0.0, 0.0, 1.0, 1.0]);

    /// The area of a picture of `size` pixels when bars cover `inset` of its sides: left,
    /// top, right and bottom, in the units of `size`.
    #[must_use]
    pub fn inside(size: [f32; 2], inset: [f32; 4]) -> Self {
        let [width, height] = size.map(|side| side.max(1.0));
        let [left, top, right, bottom] = inset;
        let area = Self([
            left / width,
            top / height,
            1.0 - right / width,
            1.0 - bottom / height,
        ]);
        let [left, top, right, bottom] = area.0;
        // A bar that leaves no room, or a wrong number, leaves the whole picture.
        let fits = area.0.iter().all(|part| (0.0..=1.0).contains(part));
        if fits && left < right && top < bottom {
            area
        } else {
            Self::WHOLE
        }
    }

    /// The area in the pixels of a picture of `size`: left, top, right and bottom.
    #[must_use]
    pub fn pixels(self, size: [u32; 2]) -> [f32; 4] {
        let [width, height] = size.map(|side| side as f32);
        let [left, top, right, bottom] = self.0;
        [left * width, top * height, right * width, bottom * height]
    }
}

/// The point at `at`, in percent of `area` in pixels (left, top, right, bottom).
pub(crate) fn point(area: [f32; 4], at: [f32; 2]) -> [f32; 2] {
    let [left, top, right, bottom] = area;
    [
        left + at[0] / 100.0 * (right - left),
        top + at[1] / 100.0 * (bottom - top),
    ]
}

/// `percent` of the shorter side of `area` in pixels, at least one pixel.
pub(crate) fn part(area: [f32; 4], percent: f32) -> f32 {
    let [left, top, right, bottom] = area;
    (percent / 100.0 * (right - left).min(bottom - top)).max(1.0)
}

impl Renderer {
    /// Builds a renderer for a validated wallpaper shader and target texture format.
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        source: Source<'_>,
    ) -> Result<Self, RenderError> {
        Self::with_aa(device, queue, format, source, Aa::Off)
    }

    /// Builds a renderer as [`Renderer::new`] that smooths its picture with `aa`.
    pub fn with_aa(
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        source: Source<'_>,
        aa: Aa,
    ) -> Result<Self, RenderError> {
        let wanted = aa;
        let aa = fitting(source, aa);
        let mut built = shader::build(source, aa)?;

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kabe-uniforms"),
            size: shader::UNIFORM_SIZE as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let audio_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kabe-audio"),
            size: wgpu::Extent3d {
                width: audio::BINS,
                height: 2,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        write_audio(&queue, &audio_texture, &audio::Frame::silent());
        let audio_view = audio_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let audio_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("kabe-audio"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("kabe-bind-group-layout"),
            entries: &[
                fragment(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(shader::UNIFORM_SIZE as u64),
                    },
                ),
                fragment(1, PICTURE),
                fragment(2, SAMPLER),
            ],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("kabe-bind-group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&audio_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&audio_sampler),
                },
            ],
        });
        let graph = make_graph(&device, &queue, &audio_texture, source, &mut built)?;
        let layouts = (&bind_group_layout, graph.layout());
        let pipeline = checked(&device, || {
            Ok(create_pipeline(
                &device,
                layouts,
                format,
                source.language,
                built.text,
            ))
        })?;
        let post = Post::new(&device, &queue, format, aa);

        let mut renderer = Self {
            device,
            queue,
            format,
            bind_group_layout,
            pipeline,
            uniform_buffer,
            bind_group,
            graph,
            ahead: None,
            audio_texture,
            media: reads_media(source),
            audio: source.audio,
            lines: Vec::new(),
            layer: None,
            pictures: Vec::new(),
            picture_layer: None,
            area: Area::WHOLE,
            drawn: [0.0; 4],
            wanted,
            aa,
            post,
        };
        renderer.set_lines(source.lines);
        renderer.set_pictures(source.pictures);
        Ok(renderer)
    }

    fn set_lines(&mut self, lines: &[Line]) {
        self.lines = lines.to_vec();
        match &mut self.layer {
            _ if lines.is_empty() => self.layer = None,
            Some(layer) => layer.reset(),
            None => self.layer = Some(Layer::new(&self.device, &self.queue, self.format)),
        }
    }

    fn set_pictures(&mut self, pictures: &[Picture]) {
        self.pictures = pictures.to_vec();
        match &mut self.picture_layer {
            _ if pictures.is_empty() => self.picture_layer = None,
            Some(layer) => layer.reset(),
            None => self.picture_layer = Some(picture::Layer::new(&self.device, self.format)),
        }
    }

    /// Replaces the text lines and the pictures of the wallpaper. The shader stays as it
    /// is, so nothing compiles.
    pub fn set_layers(&mut self, lines: &[Line], pictures: &[Picture]) {
        if self.lines != lines {
            self.set_lines(lines);
        }
        if self.pictures != pictures {
            self.set_pictures(pictures);
        }
    }

    /// Where each text line was in the last frame, in its pixels: left, top, right, bottom.
    #[must_use]
    pub fn line_boxes(&self) -> &[[f32; 4]] {
        self.layer.as_ref().map_or(&[], Layer::boxes)
    }

    /// Where each picture was in the last frame, in its pixels: left, top, right, bottom.
    #[must_use]
    pub fn picture_boxes(&self) -> Vec<[f32; 4]> {
        let square = |picture: &Picture| {
            let [left, top, side] = picture.square(self.drawn);
            [left, top, left + side, top + side]
        };
        self.pictures.iter().map(square).collect()
    }

    /// Replaces the active wallpaper shader after validating the new source.
    pub fn set_shader(&mut self, source: Source<'_>) -> Result<(), RenderError> {
        let aa = fitting(source, self.wanted);
        let mut built = shader::build(source, aa)?;
        let (device, queue) = (&self.device, &self.queue);
        let graph = make_graph(device, queue, &self.audio_texture, source, &mut built)?;
        let layouts = (&self.bind_group_layout, graph.layout());
        self.pipeline = checked(device, || {
            Ok(create_pipeline(
                device,
                layouts,
                self.format,
                source.language,
                built.text,
            ))
        })?;
        self.graph = graph;
        if aa != self.aa {
            self.post = Post::new(device, queue, self.format, aa);
            self.aa = aa;
        }
        if let Some(post) = &mut self.post {
            post.reset();
        }
        self.media = reads_media(source);
        if self.audio && !source.audio {
            write_audio(&self.queue, &self.audio_texture, &audio::Frame::silent());
        }
        self.audio = source.audio;
        self.set_lines(source.lines);
        self.set_pictures(source.pictures);
        Ok(())
    }

    /// Smooths the picture with `aa` from the next frame on. SSAA and TAA change the entry
    /// point of the shader, so the answer says if it must be set again with
    /// [`Renderer::set_shader`].
    pub fn set_aa(&mut self, aa: Aa) -> bool {
        self.wanted = aa;
        let aa = if self.graph.is_empty() {
            aa
        } else {
            without_points(aa)
        };
        if aa == self.aa {
            return false;
        }
        let entry = |aa| matches!(aa, Aa::Ssaa | Aa::Taa).then_some(aa);
        let again = entry(aa) != entry(self.aa);
        self.post = Post::new(&self.device, &self.queue, self.format, aa);
        self.aa = aa;
        again
    }

    /// Sets the part of the picture that no bar of the system covers. Text, pictures and
    /// `kabe.area` count in it. The answer says if it changed, so that the frame is drawn
    /// again.
    pub fn set_area(&mut self, area: Area) -> bool {
        let changed = self.area != area;
        self.area = area;
        changed
    }

    /// The part of the picture that no bar of the system covers.
    #[must_use]
    pub fn area(&self) -> Area {
        self.area
    }

    /// Returns the texture format this renderer was created for.
    #[must_use]
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Loads what the first frame reads of the playing track and waits a moment for: the
    /// cover and the lyrics. It sends no work to the device, so another thread can do it.
    pub fn ready_media(&self) {
        if !self.pictures.is_empty() {
            let _ = media::cover();
        }
        if self.lines.iter().any(|line| lyrics::wanted(&line.text)) {
            lyrics::fill(&mut media::now());
        }
    }

    /// Draws one frame of the active shader into `target` using `uniforms`.
    pub fn render(
        &mut self,
        target: &wgpu::Texture,
        uniforms: &Uniforms,
    ) -> Result<(), RenderError> {
        let cover = self.cover();
        let sound = self.audio.then(audio::now);
        self.render_with(target, uniforms, cover, sound.as_deref())
    }

    /// The cover of the playing track, for a wallpaper that shows it.
    fn cover(&self) -> Option<Arc<Cover>> {
        if self.pictures.is_empty() {
            None
        } else {
            media::cover()
        }
    }

    /// Draws one frame with `cover` as the cover of the playing track and `sound` as the
    /// sound that the shader reads.
    fn render_with(
        &mut self,
        target: &wgpu::Texture,
        uniforms: &Uniforms,
        cover: Option<Arc<Cover>>,
        sound: Option<&audio::Frame>,
    ) -> Result<(), RenderError> {
        if target.format() != self.format {
            return Err(RenderError::FormatMismatch {
                expected: self.format,
                actual: target.format(),
            });
        }
        let media = if self.media {
            crate::media::now().uniform()
        } else {
            [0.0; 4]
        };
        let size = [target.width(), target.height()];
        let area = self.area.pixels(size);
        self.drawn = area;
        let levels = sound.map_or([0.0; 10], |sound| {
            write_audio(&self.queue, &self.audio_texture, sound);
            sound.levels
        });
        // A shader with passes starts its textures at frame 0.
        let frame = if self.graph.is_empty() {
            uniforms.frame
        } else {
            self.graph.frame(size)
        };
        let uniforms = Uniforms { frame, ..*uniforms };
        let bytes = shader::pack_uniforms(&uniforms, media, area, levels);
        self.queue.write_buffer(&self.uniform_buffer, 0, &bytes);
        if let Some(layer) = &mut self.picture_layer {
            layer.prepare(&self.device, &self.queue, &self.pictures, size, area, cover);
        }
        if let Some(layer) = &mut self.layer {
            layer
                .prepare(&self.device, &self.queue, &self.lines, size, area)
                .map_err(RenderError::Pipeline)?;
        }

        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        // With passes after the shader, the shader draws into a texture of theirs.
        let scene = match &mut self.post {
            Some(post) => post.scene(&self.device, size),
            None => view.clone(),
        };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("kabe-frame"),
            });
        self.graph
            .encode(&self.device, &self.queue, &mut encoder, size, &bytes);
        {
            let clear = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
            let mut pass = aa::begin(&mut encoder, &[&scene], clear);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            if let Some(group) = self.graph.group(&self.device) {
                pass.set_bind_group(GROUP, group, &[]);
            }
            pass.draw(0..3, 0..1);
            if self.post.is_none() {
                self.draw_layers(&mut pass)?;
            }
        }
        if let Some(post) = &mut self.post {
            post.encode(&self.queue, &mut encoder, &view);
        }
        // Text and pictures stay sharp: they come after the smoothing.
        if self.post.is_some() && (self.layer.is_some() || self.picture_layer.is_some()) {
            let mut pass = aa::begin(&mut encoder, &[&view], wgpu::LoadOp::Load);
            self.draw_layers(&mut pass)?;
        }
        self.queue.submit([encoder.finish()]);
        Ok(())
    }

    fn draw_layers(&self, pass: &mut wgpu::RenderPass<'_>) -> Result<(), RenderError> {
        if let Some(layer) = &self.picture_layer {
            layer.draw(pass);
        }
        if let Some(layer) = &self.layer {
            layer.draw(pass).map_err(RenderError::Pipeline)?;
        }
        Ok(())
    }

    /// Draws one frame off screen as RGBA bytes, row by row from the top. Needs [`STILL_FORMAT`].
    pub fn still(&mut self, size: [u32; 2], uniforms: &Uniforms) -> Result<Vec<u8>, RenderError> {
        if self.format != STILL_FORMAT {
            return Err(RenderError::FormatMismatch {
                expected: STILL_FORMAT,
                actual: self.format,
            });
        }
        let limit = self.device.limits().max_texture_dimension_2d;
        if size.iter().any(|side| !(1..=limit).contains(side)) {
            return Err(RenderError::Size(limit));
        }
        // A picture that is too large for the graphics memory is an error, not a panic.
        let oom_scope = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let internal_scope = self.device.push_error_scope(wgpu::ErrorFilter::Internal);
        let validation_scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let texture = offscreen(&self.device, size, self.format);
        let pixels = (|| {
            while !self.warm_up(size, uniforms, 32)? {
                // The frames must not pile up in memory.
                let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
            }
            self.ahead = None;
            self.still_frame(&texture, uniforms)?;
            read_pixels(&self.device, &self.queue, &texture)
        })();
        let validation_err = pollster::block_on(validation_scope.pop());
        let internal_err = pollster::block_on(internal_scope.pop());
        let oom_err = pollster::block_on(oom_scope.pop());
        if let Some(err) = validation_err.or(internal_err).or(oom_err) {
            return Err(RenderError::Pipeline(err.to_string()));
        }
        pixels
    }

    /// Draws up to `most` of the frames that the passes of the wallpaper need before the still
    /// of `size` with `uniforms`. The result says if all of them are drawn.
    /// [`Renderer::still`] draws those that are left.
    ///
    /// # Errors
    ///
    /// A frame that cannot be drawn.
    pub fn warm_up(
        &mut self,
        size: [u32; 2],
        uniforms: &Uniforms,
        most: u32,
    ) -> Result<bool, RenderError> {
        let left = self.ahead.unwrap_or_else(|| {
            if !self.graph.is_empty() {
                self.graph.restart();
            }
            self.graph.run_up(uniforms.time)
        });
        let after = left.saturating_sub(most);
        self.ahead = Some(after);
        if left > 0 {
            let texture = offscreen(&self.device, size, self.format);
            for before in (after + 1..=left).rev() {
                let time = uniforms.time - before as f32 / 60.0;
                self.still_frame(&texture, &Uniforms { time, ..*uniforms })?;
            }
        }
        Ok(after == 0)
    }

    fn still_frame(
        &mut self,
        texture: &wgpu::Texture,
        uniforms: &Uniforms,
    ) -> Result<(), RenderError> {
        // A still draws the test sound, and never starts the capture.
        let sound = self.audio.then(|| audio::test(uniforms.time));
        let cover = self.cover();
        self.render_with(texture, uniforms, cover, sound.as_ref())
    }
}

/// The method that fits a wallpaper: with passes, the points of a pixel in the last shader
/// would not smooth the scene.
fn fitting(source: Source<'_>, aa: Aa) -> Aa {
    if source.passes.list.is_empty() {
        aa
    } else {
        without_points(aa)
    }
}

fn without_points(aa: Aa) -> Aa {
    match aa {
        Aa::Ssaa | Aa::Taa => Aa::Off,
        aa => aa,
    }
}

/// Makes the passes of a wallpaper, and tries them once with a small picture. The commands of
/// the trial are never sent, so another thread than the one that draws can do it.
fn make_graph(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    audio: &wgpu::Texture,
    source: Source<'_>,
    built: &mut shader::Built,
) -> Result<Graph, RenderError> {
    let programs = std::mem::take(&mut built.programs);
    let resources = std::mem::take(&mut built.resources);
    checked(device, || {
        let mut graph = Graph::new(&Host { device, audio }, source.passes, programs, resources)
            .map_err(RenderError::Pipeline)?;
        if !graph.is_empty() {
            let mut encoder = device.create_command_encoder(&Default::default());
            // One step for the simulations.
            let step = Uniforms {
                resolution: [64.0, 36.0],
                mouse: [0.0; 2],
                time: 0.0,
                delta: 1.0 / 60.0,
                frame: 0,
                date: [0.0; 4],
            };
            let kabe = shader::pack_uniforms(&step, [0.0; 4], [0.0; 4], [0.0; 10]);
            graph.encode(device, queue, &mut encoder, [64, 36], &kabe);
            let _ = encoder.finish();
            graph.restart();
        }
        Ok(graph)
    })
}

/// A linear sampler in a bind group layout.
const SAMPLER: wgpu::BindingType = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);

fn fragment(binding: u32, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    }
}

/// Puts the spectrum and the waveform of `sound` into the audio texture.
fn write_audio(queue: &wgpu::Queue, texture: &wgpu::Texture, sound: &audio::Frame) {
    queue.write_texture(
        texture.as_image_copy(),
        &sound.texture,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(audio::BINS),
            rows_per_image: None,
        },
        texture.size(),
    );
}

/// A shader text names the `media` uniform. Only then does the reader of the track start.
fn reads_media(source: Source<'_>) -> bool {
    let files = source.passes.files.values().map(String::as_str);
    files
        .chain([source.text])
        .any(|text| text.contains("kabe.media") || text.contains("kabe_media"))
}

/// Runs `work`, and gives the error that the graphics device finds in it.
fn checked<T>(
    device: &wgpu::Device,
    work: impl FnOnce() -> Result<T, RenderError>,
) -> Result<T, RenderError> {
    let oom_scope = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let internal_scope = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let validation_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let done = work();
    // Pop in reverse push order before checking so every scope closes cleanly.
    let validation_err = pollster::block_on(validation_scope.pop());
    let internal_err = pollster::block_on(internal_scope.pop());
    let oom_err = pollster::block_on(oom_scope.pop());
    match validation_err.or(internal_err).or(oom_err) {
        Some(err) => Err(RenderError::Pipeline(err.to_string())),
        None => done,
    }
}

/// A texture that a renderer can draw into and that can be read back.
fn offscreen(device: &wgpu::Device, size: [u32; 2], format: wgpu::TextureFormat) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("kabe-still"),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// Reads the bytes of a texture with four bytes for each pixel, row by row.
fn read_pixels(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
) -> Result<Vec<u8>, RenderError> {
    let size = texture.size();
    let row = size.width as usize * 4;
    // The rows of the copy are padded to a multiple of 256 bytes.
    let padded = size.width * 4;
    let padded =
        padded.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("kabe-still-readback"),
        size: u64::from(padded) * u64::from(size.height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(size.height),
            },
        },
        size,
    );
    queue.submit([encoder.finish()]);

    let failed =
        |e: &dyn fmt::Display| RenderError::Pipeline(format!("cannot read the picture: {e}"));
    let slice = staging.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| failed(&e))?;
    match receiver.recv() {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return Err(failed(&e)),
        Err(e) => return Err(failed(&e)),
    }
    let mapped = slice.get_mapped_range().map_err(|e| failed(&e))?;
    let rows = mapped.chunks_exact(padded as usize);
    Ok(rows.flat_map(|padded| &padded[..row]).copied().collect())
}

/// `layouts` are the bind groups of kabe and of the shader itself, and `text` is the shader
/// from [`shader::build`].
fn create_pipeline(
    device: &wgpu::Device,
    (kabe, own): (&wgpu::BindGroupLayout, Option<&wgpu::BindGroupLayout>),
    format: wgpu::TextureFormat,
    language: Language,
    text: String,
) -> wgpu::RenderPipeline {
    let text = text.into();
    let layouts = [Some(kabe), own];
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("kabe-pipeline-layout"),
        bind_group_layouts: &layouts[..1 + usize::from(own.is_some())],
        immediate_size: 0,
    });
    let vertex = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("kabe-vertex"),
        source: wgpu::ShaderSource::Wgsl(shader::VERTEX_WGSL.into()),
    });
    let fragment = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("kabe-shader"),
        source: match language {
            Language::Wgsl | Language::Hlsl => wgpu::ShaderSource::Wgsl(text),
            Language::Glsl => wgpu::ShaderSource::Glsl {
                shader: text,
                stage: wgpu::naga::ShaderStage::Fragment,
                defines: &[],
            },
        },
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("kabe-pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &vertex,
            entry_point: Some(shader::VERTEX_ENTRY),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &fragment,
            entry_point: Some(language.fragment_entry()),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(format.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, MutexGuard, OnceLock};

    use super::*;

    #[test]
    fn the_area_leaves_out_the_bars_and_text_counts_in_it() {
        // A taskbar of 48 pixels at the bottom of 1920x1080, and a bar of 35 at the top.
        let taskbar = Area::inside([1920.0, 1080.0], [0.0, 0.0, 0.0, 48.0]);
        assert_eq!(taskbar.pixels([1920, 1080]), [0.0, 0.0, 1920.0, 1032.0]);
        // At a render scale of 50 the area is the same part of the smaller picture.
        assert_eq!(taskbar.pixels([960, 540]), [0.0, 0.0, 960.0, 516.0]);
        let bar = Area::inside([1920.0, 1080.0], [0.0, 35.0, 0.0, 0.0]).pixels([1920, 1080]);
        assert_eq!(point(bar, [0.0, 0.0]), [0.0, 35.0]);
        assert_eq!(point(bar, [50.0, 100.0]), [960.0, 1080.0]);
        assert_eq!(part(bar, 10.0), 104.5);
        // A bar that fills the monitor, or a bar larger than it, leaves the whole picture.
        assert_eq!(
            Area::inside([100.0, 100.0], [0.0, 60.0, 0.0, 40.0]),
            Area::WHOLE
        );
        assert_eq!(
            Area::inside([100.0, 100.0], [-5.0, 0.0, 0.0, 0.0]),
            Area::WHOLE
        );
    }

    struct TestGpu {
        device: wgpu::Device,
        queue: wgpu::Queue,
    }

    fn shared_gpu() -> Option<MutexGuard<'static, TestGpu>> {
        // Intel Mesa Vulkan crashes when parallel tests create separate devices.
        static GPU: OnceLock<Option<Mutex<TestGpu>>> = OnceLock::new();
        let mutex = GPU
            .get_or_init(|| {
                let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
                    backends: wgpu::Backends::PRIMARY,
                    ..wgpu::InstanceDescriptor::new_without_display_handle()
                });
                let adapter =
                    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                        compatible_surface: None,
                        ..Default::default()
                    }))
                    .ok()?;
                let (device, queue) =
                    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                        required_features: features(&adapter),
                        ..Default::default()
                    }))
                    .ok()?;
                Some(Mutex::new(TestGpu { device, queue }))
            })
            .as_ref()?;
        Some(mutex.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn create_offscreen_texture(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> wgpu::Texture {
        offscreen(device, [width, height], format)
    }

    fn read_rgba8_pixels(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
    ) -> Vec<[u8; 4]> {
        let bytes = read_pixels(device, queue, texture).unwrap();
        bytes.as_chunks::<4>().0.to_vec()
    }

    #[test]
    fn a_still_has_the_pixels_of_one_frame() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU render test: no compatible adapter found");
            return;
        };
        let source = "fn main_image(p: vec2<f32>) -> vec4<f32> { return vec4<f32>(p.x / 4.0, 0.0, kabe.time, 1.0); }";
        let mut renderer = Renderer::new(
            gpu.device.clone(),
            gpu.queue.clone(),
            STILL_FORMAT,
            Source::wgsl(source),
        )
        .unwrap();
        let uniforms = Uniforms {
            resolution: [3.0, 2.0],
            mouse: [0.0, 0.0],
            time: 1.0,
            delta: 0.0,
            frame: 0,
            date: [0.0; 4],
        };
        let pixels = renderer.still([3, 2], &uniforms).unwrap();
        // The centre of the first pixel is at x = 0.5, so its red is 0.5 / 4.
        let row = [32, 0, 255, 255, 96, 0, 255, 255, 159, 0, 255, 255];
        assert_eq!(pixels, [row, row].concat());
        assert_eq!(
            renderer.still([0, 2], &uniforms),
            Err(RenderError::Size(
                gpu.device.limits().max_texture_dimension_2d
            ))
        );
    }

    #[test]
    fn each_anti_aliasing_method_smooths_a_hard_edge() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU anti-aliasing test: no compatible adapter found");
            return;
        };
        let source = "fn main_image(p: vec2<f32>) -> vec4<f32> { \
                      let c = f32(p.y > 0.3 * p.x + 10.0); return vec4<f32>(c, c, c, 1.0); }";
        let format = wgpu::TextureFormat::Rgba8Unorm;
        for aa in Aa::ALL {
            let mut renderer = Renderer::with_aa(
                gpu.device.clone(),
                gpu.queue.clone(),
                format,
                Source::wgsl(source),
                aa,
            )
            .unwrap();
            let texture = create_offscreen_texture(&gpu.device, 48, 32, format);
            // TAA needs a few frames to blend.
            for frame in 0..8 {
                let uniforms = Uniforms {
                    resolution: [48.0, 32.0],
                    mouse: [0.0, 0.0],
                    time: 0.0,
                    delta: 0.0,
                    frame,
                    date: [0.0; 4],
                };
                renderer.render(&texture, &uniforms).unwrap();
            }
            let pixels = read_rgba8_pixels(&gpu.device, &gpu.queue, &texture);
            let grey = pixels.iter().filter(|p| (8..248).contains(&p[0])).count();
            assert_eq!(grey == 0, aa == Aa::Off, "{aa:?}: {grey} grey pixels");
        }
    }

    #[test]
    fn renders_a_known_colour_into_an_offscreen_texture() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU render test: no compatible adapter found");
            return;
        };
        let source = "\
fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let _unused = frag_coord;
    return vec4<f32>(0.2, 0.4, 0.6, 1.0);
}
";
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut renderer = Renderer::new(
            gpu.device.clone(),
            gpu.queue.clone(),
            format,
            Source::wgsl(source),
        )
        .unwrap();
        assert_eq!(renderer.format(), format);

        let texture = create_offscreen_texture(&gpu.device, 4, 4, format);
        let uniforms = Uniforms {
            resolution: [4.0, 4.0],
            mouse: [0.0, 0.0],
            time: 0.0,
            delta: 0.0,
            frame: 0,
            date: [0.0; 4],
        };
        renderer.render(&texture, &uniforms).unwrap();

        let pixels = read_rgba8_pixels(&gpu.device, &gpu.queue, &texture);
        assert_eq!(pixels.len(), 16);
        for pixel in pixels {
            assert_eq!(pixel, [51, 102, 153, 255]);
        }
    }

    #[test]
    fn passes_uniform_values_into_the_rendered_shader() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU uniform test: no compatible adapter found");
            return;
        };
        let source = "\
fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let _unused = frag_coord;
    return vec4<f32>(
        kabe.resolution.x / 255.0,
        kabe.mouse.y / 255.0,
        kabe.time,
        f32(kabe.frame) / 255.0,
    );
}
";
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut renderer = Renderer::new(
            gpu.device.clone(),
            gpu.queue.clone(),
            format,
            Source::wgsl(source),
        )
        .unwrap();
        let texture = create_offscreen_texture(&gpu.device, 2, 2, format);
        let uniforms = Uniforms {
            resolution: [64.0, 32.0],
            mouse: [10.0, 128.0],
            time: 0.8,
            delta: 0.0,
            frame: 200,
            date: [0.0; 4],
        };
        renderer.render(&texture, &uniforms).unwrap();

        let pixels = read_rgba8_pixels(&gpu.device, &gpu.queue, &texture);
        assert_eq!(pixels, vec![[64, 128, 204, 200]; 4]);
    }

    #[test]
    fn rejects_a_target_texture_with_a_different_format() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU format mismatch test: no compatible adapter found");
            return;
        };
        let source = "\
fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let _unused = frag_coord;
    return vec4<f32>(1.0, 0.0, 0.0, 1.0);
}
";
        let mut renderer = Renderer::new(
            gpu.device.clone(),
            gpu.queue.clone(),
            wgpu::TextureFormat::Rgba8Unorm,
            Source::wgsl(source),
        )
        .unwrap();
        let wrong_texture =
            create_offscreen_texture(&gpu.device, 2, 2, wgpu::TextureFormat::Bgra8Unorm);
        let uniforms = Uniforms {
            resolution: [2.0, 2.0],
            mouse: [0.0, 0.0],
            time: 0.0,
            delta: 0.0,
            frame: 0,
            date: [0.0; 4],
        };
        assert_eq!(
            renderer.render(&wrong_texture, &uniforms),
            Err(RenderError::FormatMismatch {
                expected: wgpu::TextureFormat::Rgba8Unorm,
                actual: wgpu::TextureFormat::Bgra8Unorm,
            })
        );
    }

    #[test]
    fn invalid_shader_keeps_the_existing_pipeline_on_set_shader() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU set_shader test: no compatible adapter found");
            return;
        };
        let valid = "\
fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let _unused = frag_coord;
    return vec4<f32>(0.0, 1.0, 0.0, 1.0);
}
";
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut renderer = Renderer::new(
            gpu.device.clone(),
            gpu.queue.clone(),
            format,
            Source::wgsl(valid),
        )
        .unwrap();
        let err = renderer
            .set_shader(Source::wgsl(
                "fn main_image(frag_coord: vec2<f32>) -> vec4<f32> { return ; }",
            ))
            .unwrap_err();
        assert!(matches!(err, RenderError::Shader(shader_err) if shader_err.line == Some(1)));

        let texture = create_offscreen_texture(&gpu.device, 2, 2, format);
        let uniforms = Uniforms {
            resolution: [2.0, 2.0],
            mouse: [0.0, 0.0],
            time: 0.0,
            delta: 0.0,
            frame: 0,
            date: [0.0; 4],
        };
        renderer.render(&texture, &uniforms).unwrap();
        let pixels = read_rgba8_pixels(&gpu.device, &gpu.queue, &texture);
        assert_eq!(pixels, vec![[0, 255, 0, 255]; 4]);
    }

    #[test]
    fn shader_rejected_by_wgpu_returns_an_error_and_keeps_the_old_pipeline() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU pipeline rejection test: no compatible adapter found");
            return;
        };
        let extra_binding = "\
@group(0) @binding(1) var<uniform> extra: vec4<f32>;
fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    return extra + vec4<f32>(frag_coord, 0.0, 1.0);
}
";
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let new_err = Renderer::new(
            gpu.device.clone(),
            gpu.queue.clone(),
            format,
            Source::wgsl(extra_binding),
        )
        .unwrap_err();
        assert!(matches!(new_err, RenderError::Pipeline(_)), "{new_err}");

        let valid = "\
fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let _unused = frag_coord;
    return vec4<f32>(0.0, 0.0, 1.0, 1.0);
}
";
        let mut renderer = Renderer::new(
            gpu.device.clone(),
            gpu.queue.clone(),
            format,
            Source::wgsl(valid),
        )
        .unwrap();
        let set_err = renderer
            .set_shader(Source::wgsl(extra_binding))
            .unwrap_err();
        assert!(matches!(set_err, RenderError::Pipeline(_)), "{set_err}");

        let texture = create_offscreen_texture(&gpu.device, 2, 2, format);
        let uniforms = Uniforms {
            resolution: [2.0, 2.0],
            mouse: [0.0, 0.0],
            time: 0.0,
            delta: 0.0,
            frame: 0,
            date: [0.0; 4],
        };
        renderer.render(&texture, &uniforms).unwrap();
        let pixels = read_rgba8_pixels(&gpu.device, &gpu.queue, &texture);
        assert_eq!(pixels, vec![[0, 0, 255, 255]; 4]);
    }

    /// Draws `glsl` into a new texture of `size` and returns its pixels, top row first.
    fn draw_glsl(gpu: &TestGpu, glsl: &str, size: [u32; 2], uniforms: &Uniforms) -> Vec<[u8; 4]> {
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut renderer = Renderer::new(
            gpu.device.clone(),
            gpu.queue.clone(),
            format,
            Source::glsl(glsl),
        )
        .unwrap();
        let texture = create_offscreen_texture(&gpu.device, size[0], size[1], format);
        renderer.render(&texture, uniforms).unwrap();
        read_rgba8_pixels(&gpu.device, &gpu.queue, &texture)
    }

    #[test]
    fn glsl_shader_draws_its_colour_opaque() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU GLSL colour test: no compatible adapter found");
            return;
        };
        let source = "\
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    fragColor = vec4(0.2, 0.4, 0.6, 0.0);
}
";
        let uniforms = Uniforms {
            resolution: [2.0, 2.0],
            mouse: [0.0, 0.0],
            time: 0.0,
            delta: 0.0,
            frame: 0,
            date: [0.0; 4],
        };
        let pixels = draw_glsl(&gpu, source, [2, 2], &uniforms);
        assert_eq!(pixels, vec![[51, 102, 153, 255]; 4]);
    }

    #[test]
    fn hlsl_draws_its_constants_opaque_with_the_origin_at_the_top_left() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU HLSL test: no compatible adapter found");
            return;
        };
        let source = "\
cbuffer Frame { float2 resolution; float time; };
float3 tint;
float4 main(float4 p : SV_Position, float2 uv : TEXCOORD0) : SV_Target {
    float2 same = abs(p.xy / resolution - uv) < 0.001 ? uv : 0;
    return float4(same, time * tint.b, 0);
}
";
        let defines = [("tint".to_string(), "0.0, 0.0, 0.5".to_string())];
        let source = Source {
            defines: &defines,
            ..Source::hlsl(source)
        };
        let uniforms = Uniforms {
            resolution: [2.0, 4.0],
            mouse: [0.0, 0.0],
            time: 0.4,
            delta: 0.0,
            frame: 0,
            date: [0.0; 4],
        };
        let expected: Vec<[u8; 4]> = [32, 96, 159, 223]
            .into_iter()
            .flat_map(|green| [[64, green, 51, 255], [191, green, 51, 255]])
            .collect();
        // The four points of SSAA lie around the centre of the pixel, so their mean is it.
        for aa in [Aa::Off, Aa::Ssaa] {
            let (device, queue) = (gpu.device.clone(), gpu.queue.clone());
            let mut renderer = Renderer::with_aa(device, queue, STILL_FORMAT, source, aa).unwrap();
            let pixels = renderer.still([2, 4], &uniforms).unwrap();
            assert_eq!(pixels.as_chunks::<4>().0, expected, "{aa:?}");
        }
    }

    #[test]
    fn a_renderer_changes_between_hlsl_and_wgsl() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU HLSL change test: no compatible adapter found");
            return;
        };
        let uniforms = Uniforms {
            resolution: [1.0, 1.0],
            mouse: [0.0, 0.0],
            time: 0.2,
            delta: 0.0,
            frame: 0,
            date: [0.0; 4],
        };
        let red = "float time; float4 main() : SV_Target { return float4(time, 0, 0, 1); }";
        let two = "cbuffer A { float time; }; cbuffer B { float weight = 0.6; };
float4 main() : SV_Target { return float4(0, time, weight, 1); }";
        let blue =
            "fn main_image(p: vec2<f32>) -> vec4<f32> { return vec4(0.0, 0.0, kabe.time, 1.0); }";
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let (device, queue) = (gpu.device.clone(), gpu.queue.clone());
        let red = Source::hlsl(red);
        let mut renderer = Renderer::with_aa(device, queue, format, red, Aa::Taa).unwrap();
        let texture = create_offscreen_texture(&gpu.device, 1, 1, format);
        let pixel = |renderer: &mut Renderer| {
            renderer.render(&texture, &uniforms).unwrap();
            read_rgba8_pixels(&gpu.device, &gpu.queue, &texture)[0]
        };
        assert_eq!(pixel(&mut renderer), [51, 0, 0, 255]);
        renderer.set_shader(Source::wgsl(blue)).unwrap();
        assert_eq!(pixel(&mut renderer), [0, 0, 51, 255]);
        renderer.set_shader(Source::hlsl(two)).unwrap();
        assert_eq!(pixel(&mut renderer), [0, 51, 153, 255]);
    }

    #[test]
    fn hlsl_reads_the_sound() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU HLSL sound test: no compatible adapter found");
            return;
        };
        let source = "\
Texture2D<float> kabe_audio_texture; SamplerState smooth_clamp;
float4 main(float2 uv : TEXCOORD0) : SV_Target {
    return kabe_audio_texture.SampleLevel(smooth_clamp, float2(uv.x, 0.25), 0);
}
";
        let source = Source {
            audio: true,
            ..Source::hlsl(source)
        };
        let (device, queue) = (gpu.device.clone(), gpu.queue.clone());
        let mut renderer = Renderer::new(device, queue, STILL_FORMAT, source).unwrap();
        let uniforms = Uniforms {
            resolution: [64.0, 1.0],
            mouse: [0.0, 0.0],
            time: 1.0,
            delta: 0.0,
            frame: 60,
            date: [0.0; 4],
        };
        let pixels = renderer.still([64, 1], &uniforms).unwrap();
        assert!(pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[0] > 0));
    }

    #[test]
    fn glsl_frag_coord_has_its_origin_at_the_bottom_left() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU GLSL origin test: no compatible adapter found");
            return;
        };
        let source = "\
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    fragColor = vec4(fragCoord / iResolution.xy, 0.0, 1.0);
}
";
        let uniforms = Uniforms {
            resolution: [2.0, 4.0],
            mouse: [0.0, 0.0],
            time: 0.0,
            delta: 0.0,
            frame: 0,
            date: [0.0; 4],
        };
        let pixels = draw_glsl(&gpu, source, [2, 4], &uniforms);
        let expected: Vec<[u8; 4]> = [223, 159, 96, 32]
            .into_iter()
            .flat_map(|green| [[64, green, 0, 255], [191, green, 0, 255]])
            .collect();
        assert_eq!(pixels, expected);
    }

    #[test]
    fn glsl_inputs_carry_the_uniform_values() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU GLSL input test: no compatible adapter found");
            return;
        };
        let source = "\
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec3 color = vec3(iTime, iTimeDelta, float(iFrame) / 255.0);
    if (fragCoord.x < 1.0) {
        color = vec3(iResolution.xy / 255.0, iResolution.z);
    } else if (fragCoord.x < 2.0) {
        color = vec3(iMouse.xy / 255.0, iMouse.z + iMouse.w);
    }
    fragColor = vec4(color, 1.0);
}
";
        let uniforms = Uniforms {
            resolution: [64.0, 32.0],
            mouse: [10.0, 12.0],
            time: 0.2,
            delta: 0.4,
            frame: 200,
            date: [0.0; 4],
        };
        let pixels = draw_glsl(&gpu, source, [3, 1], &uniforms);
        assert_eq!(
            pixels,
            vec![[64, 32, 255, 255], [10, 20, 0, 255], [51, 102, 200, 255]]
        );
    }

    #[test]
    fn the_date_reaches_both_languages_and_glsl_counts_the_month_from_zero() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU date test: no compatible adapter found");
            return;
        };
        let uniforms = Uniforms {
            resolution: [1.0, 1.0],
            mouse: [0.0, 0.0],
            time: 0.0,
            delta: 0.0,
            frame: 0,
            date: [2026.0, 12.0, 3.0, 51.0],
        };
        let wgsl = "\
fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(kabe.date.x - 2000.0, kabe.date.yz, 255.0) / 255.0;
}
";
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let source = Source::wgsl(wgsl);
        let mut renderer =
            Renderer::new(gpu.device.clone(), gpu.queue.clone(), format, source).unwrap();
        assert_eq!(renderer.still([1, 1], &uniforms).unwrap(), [26, 12, 3, 255]);

        let glsl = "\
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    fragColor = vec4(iDate.yzw / 255.0, 1.0);
}
";
        assert_eq!(draw_glsl(&gpu, glsl, [1, 1], &uniforms), [[11, 3, 51, 255]]);
    }

    #[test]
    fn a_line_of_text_draws_over_the_shader_where_it_is_put() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU text test: no compatible adapter found");
            return;
        };
        let black = "fn main_image(p: vec2<f32>) -> vec4<f32> { return vec4<f32>(0.0); }";
        let line = Line {
            text: "kabe %%".to_string(),
            at: [100.0, 50.0],
            size: 50.0,
            align: crate::text::Align::Right,
            font: None,
            colour: [255, 255, 255],
        };
        let source = Source {
            lines: std::slice::from_ref(&line),
            ..Source::wgsl(black)
        };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut renderer =
            Renderer::new(gpu.device.clone(), gpu.queue.clone(), format, source).unwrap();
        if !renderer.layer.as_ref().unwrap().has_fonts() {
            eprintln!("skipping GPU text test: the system has no font");
            return;
        }
        let uniforms = Uniforms {
            resolution: [64.0, 32.0],
            mouse: [0.0, 0.0],
            time: 0.0,
            delta: 0.0,
            frame: 0,
            date: [0.0; 4],
        };
        let lit = |pixels: Vec<u8>| -> Vec<bool> {
            let rows = pixels.as_chunks::<{ 64 * 4 }>().0.iter();
            rows.map(|row| row.iter().any(|&byte| byte > 128)).collect()
        };
        let rows = lit(renderer.still([64, 32], &uniforms).unwrap());
        assert!(rows[..16].iter().all(|lit| !lit), "{rows:?}");
        assert!(rows[16..].iter().any(|&lit| lit), "{rows:?}");

        let [_, top, right, bottom] = renderer.line_boxes()[0];
        assert_eq!([top, right, bottom], [16.0, 64.0, 32.0]);

        // The line moves to the top with no new shader.
        let moved = Line {
            at: [100.0, 0.0],
            ..line.clone()
        };
        renderer.set_layers(std::slice::from_ref(&moved), &[]);
        let rows = lit(renderer.still([64, 32], &uniforms).unwrap());
        assert!(rows[..16].iter().any(|&lit| lit), "{rows:?}");
        assert!(rows[16..].iter().all(|lit| !lit), "{rows:?}");
        assert_eq!(renderer.line_boxes()[0][1], 0.0);
        // A picture has its square in the picture of the last frame.
        let picture = Picture {
            at: [50.0, 50.0],
            size: 50.0,
            align: crate::text::Align::Centre,
            round: 0.0,
        };
        renderer.set_layers(std::slice::from_ref(&moved), &[picture]);
        assert_eq!(renderer.picture_boxes(), [[24.0, 16.0, 40.0, 32.0]]);

        // The same renderer draws a wallpaper with no text after it.
        renderer.set_shader(Source::wgsl(black)).unwrap();
        let rows = lit(renderer.still([64, 32], &uniforms).unwrap());
        assert!(rows.iter().all(|lit| !lit), "{rows:?}");
        assert!(renderer.line_boxes().is_empty() && renderer.picture_boxes().is_empty());
    }

    #[test]
    fn the_cover_draws_in_its_square_with_round_corners_and_not_without_a_cover() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU picture test: no compatible adapter found");
            return;
        };
        let black =
            "fn main_image(p: vec2<f32>) -> vec4<f32> { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }";
        let picture = Picture {
            at: [100.0, 0.0],
            size: 50.0,
            align: crate::text::Align::Right,
            round: 100.0,
        };
        let source = Source {
            pictures: std::slice::from_ref(&picture),
            ..Source::wgsl(black)
        };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut renderer =
            Renderer::new(gpu.device.clone(), gpu.queue.clone(), format, source).unwrap();
        let uniforms = Uniforms {
            resolution: [32.0, 16.0],
            mouse: [0.0, 0.0],
            time: 0.0,
            delta: 0.0,
            frame: 0,
            date: [0.0; 4],
        };
        // A cover that is wider than high: red, with a green band at its left end.
        let pixels = (0..16 * 8).flat_map(|i| match i % 16 {
            0..4 => [0, 255, 0, 255],
            _ => [255, 0, 0, 255],
        });
        let cover = Arc::new(Cover {
            size: [16, 8],
            pixels: pixels.collect(),
        });
        let texture = create_offscreen_texture(&gpu.device, 32, 16, format);
        let mut draw = |cover| {
            renderer
                .render_with(&texture, &uniforms, cover, None)
                .unwrap();
            read_rgba8_pixels(&gpu.device, &gpu.queue, &texture)
        };
        let pixels = draw(Some(cover));
        let at = |x: usize, y: usize| pixels[y * 32 + x];
        // The square is the right half of the top rows: the middle of the cover, as a disc.
        assert_eq!(at(28, 4), [255, 0, 0, 255]);
        assert_eq!(at(17, 1), [0, 0, 0, 255]);
        assert_eq!(at(20, 4), [0, 0, 0, 255]);
        assert_eq!(at(28, 12), [0, 0, 0, 255]);
        assert!(draw(None).iter().all(|pixel| *pixel == [0, 0, 0, 255]));
    }

    /// Draws a wallpaper with passes at `time` seconds. `files` are the files of its passes.
    fn draw_passes(
        gpu: &TestGpu,
        manifest: &str,
        files: &[(&str, &str)],
        picture: Source<'_>,
        size: [u32; 2],
        time: f32,
    ) -> Result<Vec<[u8; 4]>, RenderError> {
        let manifest = crate::manifest::parse(manifest).unwrap();
        let mut passes = manifest.passes();
        let files = files.iter().map(|(name, text)| (*name, *text));
        passes.files = files.map(|(n, t)| (n.to_string(), t.to_string())).collect();
        let source = Source {
            passes: &passes,
            ..picture
        };
        let (device, queue) = (gpu.device.clone(), gpu.queue.clone());
        let mut renderer = Renderer::new(device, queue, STILL_FORMAT, source)?;
        let uniforms = Uniforms {
            resolution: size.map(|side| side as f32),
            mouse: [0.0; 2],
            time,
            delta: 1.0 / 60.0,
            frame: 0,
            date: [0.0; 4],
        };
        let pixels = renderer.still(size, &uniforms)?;
        Ok(pixels.as_chunks::<4>().0.to_vec())
    }

    #[test]
    fn a_glsl_buffer_reads_its_last_frame_and_keeps_its_rows() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU test: no adapter available");
            return;
        };
        let manifest = r#"
            shader = "image.glsl"
            common = "common.glsl"
            bind = { iChannel0 = "a" }
            [texture.a]
            [[pass]]
            file = "a.glsl"
            to = "a"
            bind = { iChannel0 = "a.previous" }
        "#;
        // The red value counts the frames, and the green one has the row from the bottom.
        let a = "void mainImage(out vec4 c, in vec2 p) {
            float last = iFrame == 0 ? 0.0 : texelFetch(iChannel0, ivec2(p), 0).r + 1.0;
            c = vec4(last, p.y, iChannelResolution[0].x, 0.25);
        }";
        let image = "void mainImage(out vec4 c, in vec2 p) {
            vec4 a = texelFetch(iChannel0, ivec2(p), 0);
            c = vec4(a.r * PART, a.g * PART, (a.b + a.a) * PART, 1.0);
        }";
        let files = [("a.glsl", a), ("common.glsl", "#define PART (1.0 / 255.0)")];
        let picture = Source::glsl(image);
        let pixels = draw_passes(&gpu, manifest, &files, picture, [4, 3], 0.5).unwrap();
        // Thirty frames before the still. The first row is the one at the top.
        assert_eq!(pixels[0], [30, 2, 4, 255]);
        assert_eq!(pixels[11], [30, 0, 4, 255]);
    }

    #[test]
    fn a_new_size_and_a_new_shader_start_the_buffers_again() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU test: no adapter available");
            return;
        };
        let passes = |text: &str| {
            let manifest = "shader = \"i.glsl\"\nbind = { iChannel0 = \"a\" }\n[texture.a]\n\
                [[pass]]\nfile = \"a.glsl\"\nto = \"a\"\nbind = { iChannel0 = \"a.previous\" }";
            let mut passes = crate::manifest::parse(manifest).unwrap().passes();
            passes.files.insert("a.glsl".to_string(), text.to_string());
            passes
        };
        let count = |step: &str| {
            passes(&format!(
                "void mainImage(out vec4 c, in vec2 p) {{ c = iFrame == 0 ? vec4(0.0)
                 : texelFetch(iChannel0, ivec2(p), 0) + {step} / 255.0; }}"
            ))
        };
        let (one, ten) = (count("1.0"), count("10.0"));
        let image = Source::glsl(
            "void mainImage(out vec4 c, in vec2 p) { c = texelFetch(iChannel0, ivec2(p), 0); }",
        );
        let source = |passes| Source { passes, ..image };
        let (device, queue) = (&gpu.device, &gpu.queue);
        let mut renderer =
            Renderer::new(device.clone(), queue.clone(), STILL_FORMAT, source(&one)).unwrap();
        let draw = |renderer: &mut Renderer, size: [u32; 2], frames: u32| {
            let target = offscreen(device, size, STILL_FORMAT);
            for _ in 0..frames {
                let uniforms = Uniforms {
                    resolution: size.map(|side| side as f32),
                    mouse: [0.0; 2],
                    time: 0.0,
                    delta: 0.0,
                    frame: 500,
                    date: [0.0; 4],
                };
                renderer.render(&target, &uniforms).unwrap();
            }
            read_rgba8_pixels(device, queue, &target)[0][0]
        };
        assert_eq!(draw(&mut renderer, [4, 4], 6), 5);
        assert_eq!(draw(&mut renderer, [8, 4], 3), 2);
        assert_eq!(draw(&mut renderer, [8, 4], 3), 5);
        renderer.set_shader(source(&ten)).unwrap();
        assert_eq!(draw(&mut renderer, [8, 4], 3), 20);
        // A wallpaper with no passes, and a shader that cannot draw.
        let plain = Source::glsl("void mainImage(out vec4 c, in vec2 p) { c = vec4(1.0); }");
        renderer.set_shader(plain).unwrap();
        assert_eq!(draw(&mut renderer, [8, 4], 1), 255);
        assert!(renderer.set_shader(source(&passes("nothing"))).is_err());
        assert_eq!(draw(&mut renderer, [8, 4], 1), 255);
    }

    #[test]
    fn compute_passes_step_a_buffer_and_make_the_mip_levels() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU test: no adapter available");
            return;
        };
        let manifest = r#"
            shader = "image.hlsl"
            [buffer.cells]
            count = 4
            [texture.shape]
            size = [4, 4]
            mips = 3
            [[pass]]
            file = "cells.hlsl"
            compute = "Seed"
            bind = { after = "cells" }
            once = true
            [[pass]]
            file = "cells.hlsl"
            compute = "Step"
            bind = { before = "cells.previous", after = "cells" }
            simulate = true
            repeat = 2
            [[pass]]
            file = "shape.hlsl"
            compute = "Fill"
            bind = { result = "shape.mip" }
            [[pass]]
            file = "shape.hlsl"
            pixel = "Smaller"
            to = "shape.mip"
            bind = { source = "shape.above" }
            mips = "shape"
        "#;
        let cells = r#"
            struct Cell { float count; float3 place; };
            StructuredBuffer<Cell> before;
            RWStructuredBuffer<Cell> after;
            [numthreads(4, 1, 1)] void Seed(uint3 id : SV_DispatchThreadID) {
                after[id.x].count = 10 * id.x;
                after[id.x].place = 1;
            }
            [numthreads(4, 1, 1)] void Step(uint3 id : SV_DispatchThreadID) {
                after[id.x].count = before[id.x].count + 1;
                after[id.x].place = before[id.x].place;
            }
        "#;
        let shape = "
            RWTexture2D<float4> result;
            [numthreads(8, 8, 1)] void Fill(uint3 id : SV_DispatchThreadID) {
                result[id.xy] = id.x < 2 ? 0.4 : 0;
            }
            Texture2D source;
            SamplerState linearClamp;
            float4 Smaller(float4 p : SV_Position, float2 uv : TEXCOORD0) : SV_Target {
                return source.Sample(linearClamp, uv);
            }
        ";
        let image = "
            struct Cell { float count; float3 place; };
            StructuredBuffer<Cell> cells;
            Texture2D shape;
            SamplerState pointClamp;
            float4 main(float4 p : SV_Position, float2 uv : TEXCOORD0) : SV_Target {
                float small = shape.SampleLevel(pointClamp, uv, 2).r;
                float middle = shape.SampleLevel(pointClamp, uv, 1).r;
                return float4(cells[(uint)p.x].count / 255, small, middle, 1);
            }
        ";
        let files = [("cells.hlsl", cells), ("shape.hlsl", shape)];
        let picture = Source {
            language: Language::Hlsl,
            ..Source::glsl(image)
        };
        // Half a second is 31 frames with the still. Each has one step with two runs.
        let pixels = draw_passes(&gpu, manifest, &files, picture, [4, 1], 0.5).unwrap();
        assert_eq!(pixels[0], [62, 51, 102, 255]);
        assert_eq!(pixels[3], [92, 51, 0, 255]);
        // At the start the seed has one step.
        let pixels = draw_passes(&gpu, manifest, &files, picture, [4, 1], 0.0).unwrap();
        assert_eq!(pixels[1][0], 12);
    }

    #[test]
    fn a_vertex_pass_draws_with_depth_and_a_blend_adds() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU test: no adapter available");
            return;
        };
        let manifest = r#"
            shader = "image.hlsl"
            [texture.scene]
            [texture.depth]
            format = "depth32float"
            [[pass]]
            file = "scene.hlsl"
            pixel = "Ground"
            to = "scene"
            [[pass]]
            file = "scene.hlsl"
            vertex = "Corner"
            pixel = "Paint"
            to = "scene"
            depth = "depth"
            draw = { vertices = 6, instances = 2 }
            [[pass]]
            file = "scene.hlsl"
            pixel = "Light"
            to = "scene"
            blend = "add"
        "#;
        // Two squares on the left half. The first one is nearer and covers the second one.
        let scene = "
            float4 Ground() : SV_Target { return float4(0, 0, 0.2, 1); }
            struct V { float4 place : SV_Position; nointerpolation uint which : WHICH; };
            V Corner(uint id : SV_VertexID, uint which : SV_InstanceID) {
                float2 corner = float2(id % 3 == 1 || id == 5, id % 3 == 2 || id == 3);
                V v;
                v.place = float4(corner.x - 1, corner.y * 2 - 1, which ? 0.8 : 0.4, 1);
                v.which = which;
                return v;
            }
            float4 Paint(V v) : SV_Target { return v.which ? float4(0, 1, 0, 1) : float4(1, 0, 0, 1); }
            float4 Light() : SV_Target { return float4(0, 0.4, 0, 0); }
        ";
        let image = "Texture2D<float4> scene;
            float4 main(float4 p : SV_Position) : SV_Target { return scene[(uint2)p.xy]; }";
        let picture = Source {
            language: Language::Hlsl,
            ..Source::glsl(image)
        };
        let files = [("scene.hlsl", scene)];
        let pixels = draw_passes(&gpu, manifest, &files, picture, [4, 4], 0.0).unwrap();
        assert_eq!(pixels[4], [255, 102, 0, 255]);
        assert_eq!(pixels[7], [0, 102, 51, 255]);
    }

    #[test]
    fn an_error_of_the_device_in_a_pass_is_found_before_the_first_frame() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU test: no adapter available");
            return;
        };
        // More layers than a texture can have.
        let manifest = r#"
            shader = "image.hlsl"
            [texture.a]
            size = [4, 4, 100000]
            [[pass]]
            file = "a.hlsl"
            compute = "main"
            simulate = true
        "#;
        let a = "RWTexture2DArray<float4> a;
            [numthreads(1, 1, 1)] void main() { a[uint3(0, 0, 0)] = 1; }";
        let picture = Source {
            language: Language::Hlsl,
            ..Source::glsl("float4 main() : SV_Target { return 1; }")
        };
        let drawn = draw_passes(&gpu, manifest, &[("a.hlsl", a)], picture, [4, 4], 0.0);
        assert!(matches!(drawn, Err(RenderError::Pipeline(_))), "{drawn:?}");
    }

    #[test]
    fn set_shader_changes_the_language() {
        let Some(gpu) = shared_gpu() else {
            eprintln!("skipping GPU language change test: no compatible adapter found");
            return;
        };
        let wgsl = "\
fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let _unused = frag_coord;
    return vec4<f32>(1.0, 0.0, 0.0, 1.0);
}
";
        let glsl = "\
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    fragColor = vec4(0.0, 1.0, 0.0, 1.0);
}
";
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut renderer = Renderer::new(
            gpu.device.clone(),
            gpu.queue.clone(),
            format,
            Source::wgsl(wgsl),
        )
        .unwrap();
        renderer.set_shader(Source::glsl(glsl)).unwrap();

        let texture = create_offscreen_texture(&gpu.device, 2, 2, format);
        let uniforms = Uniforms {
            resolution: [2.0, 2.0],
            mouse: [0.0, 0.0],
            time: 0.0,
            delta: 0.0,
            frame: 0,
            date: [0.0; 4],
        };
        renderer.render(&texture, &uniforms).unwrap();
        let pixels = read_rgba8_pixels(&gpu.device, &gpu.queue, &texture);
        assert_eq!(pixels, vec![[0, 255, 0, 255]; 4]);
    }
}
