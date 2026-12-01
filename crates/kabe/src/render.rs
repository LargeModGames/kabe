//! Offscreen and surface-agnostic shader renderer built on wgpu.

use std::fmt;
use std::num::NonZeroU64;

use crate::shader::{self, Language, ShaderError, Uniforms};

/// Error returned when creating, updating, or running a renderer fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    /// The wallpaper shader failed WGSL parsing or validation.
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
        }
    }
}

impl std::error::Error for RenderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Shader(err) => Some(err),
            Self::Pipeline(_) | Self::FormatMismatch { .. } | Self::Surface => None,
        }
    }
}

/// Renders one wallpaper shader into caller-supplied textures.
#[derive(Debug)]
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    pipeline_layout: wgpu::PipelineLayout,
    pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

impl Renderer {
    /// Builds a renderer for a validated wallpaper shader and target texture format.
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        user_source: &str,
    ) -> Result<Self, RenderError> {
        shader::validate(Language::Wgsl, user_source)?;
        let wgsl = shader::build(Language::Wgsl, user_source);

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kabe-uniforms"),
            size: shader::UNIFORM_SIZE as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("kabe-bind-group-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(shader::UNIFORM_SIZE as u64),
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("kabe-bind-group"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("kabe-pipeline-layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = create_pipeline(&device, &pipeline_layout, format, &wgsl)?;

        Ok(Self {
            device,
            queue,
            format,
            pipeline_layout,
            pipeline,
            uniform_buffer,
            bind_group,
        })
    }

    /// Replaces the active wallpaper shader after validating the new source.
    pub fn set_shader(&mut self, user_source: &str) -> Result<(), RenderError> {
        shader::validate(Language::Wgsl, user_source)?;
        let wgsl = shader::build(Language::Wgsl, user_source);
        self.pipeline = create_pipeline(&self.device, &self.pipeline_layout, self.format, &wgsl)?;
        Ok(())
    }

    /// Returns the texture format this renderer was created for.
    #[must_use]
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Draws one frame of the active shader into `target` using `uniforms`.
    pub fn render(&self, target: &wgpu::Texture, uniforms: &Uniforms) -> Result<(), RenderError> {
        if target.format() != self.format {
            return Err(RenderError::FormatMismatch {
                expected: self.format,
                actual: target.format(),
            });
        }
        let bytes = shader::pack_uniforms(uniforms);
        self.queue.write_buffer(&self.uniform_buffer, 0, &bytes);

        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("kabe-frame"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("kabe-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        Ok(())
    }
}

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    wgsl: &str,
) -> Result<wgpu::RenderPipeline, RenderError> {
    let oom_scope = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let internal_scope = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let validation_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);

    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("kabe-shader"),
        source: wgpu::ShaderSource::Wgsl(wgsl.into()),
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("kabe-pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some(shader::VERTEX_ENTRY),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some(shader::FRAGMENT_ENTRY),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(format.into())],
        }),
        multiview_mask: None,
        cache: None,
    });

    // Pop in reverse push order before checking so every scope closes cleanly.
    let validation_err = pollster::block_on(validation_scope.pop());
    let internal_err = pollster::block_on(internal_scope.pop());
    let oom_err = pollster::block_on(oom_scope.pop());

    if let Some(err) = validation_err.or(internal_err).or(oom_err) {
        return Err(RenderError::Pipeline(err.to_string()));
    }
    Ok(pipeline)
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, MutexGuard, OnceLock, mpsc};

    use super::*;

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
                    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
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
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test-target"),
            size: wgpu::Extent3d {
                width,
                height,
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

    fn read_rgba8_pixels(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
    ) -> Vec<[u8; 4]> {
        let size = texture.size();
        let bytes_per_pixel = 4_u32;
        let unpadded_row = size.width * bytes_per_pixel;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_row = unpadded_row.div_ceil(align) * align;
        let buffer_size = u64::from(padded_row) * u64::from(size.height);

        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("test-readback"),
            size: buffer_size,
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
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(size.height),
                },
            },
            size,
        );
        queue.submit([encoder.finish()]);

        let slice = staging.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll");
        rx.recv().expect("map callback").expect("map_async");

        let mapped = slice.get_mapped_range().expect("get_mapped_range");
        let mut pixels = Vec::with_capacity((size.width * size.height) as usize);
        for row in 0..size.height as usize {
            let start = row * padded_row as usize;
            for col in 0..size.width as usize {
                let px = start + col * 4;
                pixels.push([mapped[px], mapped[px + 1], mapped[px + 2], mapped[px + 3]]);
            }
        }
        drop(mapped);
        staging.unmap();
        pixels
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
        let renderer =
            Renderer::new(gpu.device.clone(), gpu.queue.clone(), format, source).unwrap();
        assert_eq!(renderer.format(), format);

        let texture = create_offscreen_texture(&gpu.device, 4, 4, format);
        let uniforms = Uniforms {
            resolution: [4.0, 4.0],
            mouse: [0.0, 0.0],
            time: 0.0,
            delta: 0.0,
            frame: 0,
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
        let renderer =
            Renderer::new(gpu.device.clone(), gpu.queue.clone(), format, source).unwrap();
        let texture = create_offscreen_texture(&gpu.device, 2, 2, format);
        let uniforms = Uniforms {
            resolution: [64.0, 32.0],
            mouse: [10.0, 128.0],
            time: 0.8,
            delta: 0.0,
            frame: 200,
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
        let renderer = Renderer::new(
            gpu.device.clone(),
            gpu.queue.clone(),
            wgpu::TextureFormat::Rgba8Unorm,
            source,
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
        let mut renderer =
            Renderer::new(gpu.device.clone(), gpu.queue.clone(), format, valid).unwrap();
        let err = renderer
            .set_shader("fn main_image(frag_coord: vec2<f32>) -> vec4<f32> { return ; }")
            .unwrap_err();
        assert!(matches!(err, RenderError::Shader(shader_err) if shader_err.line == Some(1)));

        let texture = create_offscreen_texture(&gpu.device, 2, 2, format);
        let uniforms = Uniforms {
            resolution: [2.0, 2.0],
            mouse: [0.0, 0.0],
            time: 0.0,
            delta: 0.0,
            frame: 0,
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
        let new_err = Renderer::new(gpu.device.clone(), gpu.queue.clone(), format, extra_binding)
            .unwrap_err();
        assert!(matches!(new_err, RenderError::Pipeline(_)), "{new_err}");

        let valid = "\
fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let _unused = frag_coord;
    return vec4<f32>(0.0, 0.0, 1.0, 1.0);
}
";
        let mut renderer =
            Renderer::new(gpu.device.clone(), gpu.queue.clone(), format, valid).unwrap();
        let set_err = renderer.set_shader(extra_binding).unwrap_err();
        assert!(matches!(set_err, RenderError::Pipeline(_)), "{set_err}");

        let texture = create_offscreen_texture(&gpu.device, 2, 2, format);
        let uniforms = Uniforms {
            resolution: [2.0, 2.0],
            mouse: [0.0, 0.0],
            time: 0.0,
            delta: 0.0,
            frame: 0,
        };
        renderer.render(&texture, &uniforms).unwrap();
        let pixels = read_rgba8_pixels(&gpu.device, &gpu.queue, &texture);
        assert_eq!(pixels, vec![[0, 0, 255, 255]; 4]);
    }
}
