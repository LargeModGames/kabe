//! Anti-aliasing: the methods of the setting `aa`, and the passes after the shader that
//! FXAA, SMAA and TAA draw.

use serde::Deserialize;

/// The anti-aliasing method of a monitor.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Aa {
    /// None.
    #[default]
    Off,
    /// One pass that softens the edges that it finds.
    Fxaa,
    /// Three passes that find edges and blend along their shapes.
    Smaa,
    /// The shader draws four points in each pixel.
    Ssaa,
    /// The shader draws a moving point in each pixel, and the frames are blended.
    Taa,
}

impl Aa {
    /// Each method, in the order of the settings.
    pub const ALL: [Self; 5] = [Self::Off, Self::Fxaa, Self::Smaa, Self::Ssaa, Self::Taa];

    /// The name in the settings file and on the command line.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Fxaa => "fxaa",
            Self::Smaa => "smaa",
            Self::Ssaa => "ssaa",
            Self::Taa => "taa",
        }
    }

    /// The method of this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|aa| aa.name() == name)
    }
}

/// The texture format of the TAA history: eight bits lose the small steps of the blend.
const HISTORY: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const EDGES: wgpu::TextureFormat = wgpu::TextureFormat::Rg8Unorm;
const WEIGHTS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const UNIFORM_SIZE: u64 = 32;

/// The passes after the shader of one renderer: the shader draws into [`Post::scene`], and
/// [`Post::encode`] draws the smooth picture into the target.
#[derive(Debug)]
pub(crate) struct Post {
    aa: Aa,
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    filtered: wgpu::Sampler,
    nearest: wgpu::Sampler,
    pipelines: Vec<wgpu::RenderPipeline>,
    /// AreaTex and SearchTex of SMAA.
    tables: Vec<wgpu::TextureView>,
    frame: Option<Frame>,
    /// TAA has no history to blend into the next frame.
    fresh: bool,
}

/// The textures of one picture size.
#[derive(Debug)]
struct Frame {
    size: [u32; 2],
    scene: wgpu::TextureView,
    /// SMAA: the edges and the weights. TAA: the two histories.
    views: Vec<wgpu::TextureView>,
    /// One for each pass. TAA has one for each history that it reads.
    groups: Vec<wgpu::BindGroup>,
    /// TAA: the history that the next frame reads.
    turn: usize,
}

impl Post {
    /// The passes of `aa` for a target of `format`. Off and SSAA have none.
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        aa: Aa,
    ) -> Option<Self> {
        // The entry point of each pass and the formats that it draws; `None` is the target.
        type Passes = &'static [(&'static str, &'static [Option<wgpu::TextureFormat>])];
        let (code, passes): (&str, Passes) = match aa {
            Aa::Off | Aa::Ssaa => return None,
            Aa::Fxaa => (include_str!("aa/fxaa.wgsl"), &[("fxaa", &[None])]),
            Aa::Smaa => (
                include_str!("aa/smaa.wgsl"),
                &[
                    ("smaa_edges", &[Some(EDGES)]),
                    ("smaa_weights", &[Some(WEIGHTS)]),
                    ("smaa_blend", &[None]),
                ],
            ),
            Aa::Taa => (
                include_str!("aa/taa.wgsl"),
                &[("taa", &[None, Some(HISTORY)])],
            ),
        };
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("kabe-aa"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(UNIFORM_SIZE),
                    },
                    count: None,
                },
                texture(1),
                texture(2),
                texture(3),
                sampler(4),
                sampler(5),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("kabe-aa"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kabe-aa"),
            source: wgpu::ShaderSource::Wgsl(
                format!("{}{code}", include_str!("aa/post.wgsl")).into(),
            ),
        });
        let pipelines = passes
            .iter()
            .map(|(entry, formats)| {
                let targets: Vec<_> = formats
                    .iter()
                    .map(|own| Some(own.unwrap_or(format).into()))
                    .collect();
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("post_vs"),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        buffers: &[],
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some(entry),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        targets: &targets,
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            })
            .collect();
        let tables = if aa == Aa::Smaa {
            vec![
                table(
                    device,
                    queue,
                    [160, 560],
                    EDGES,
                    include_bytes!("../smaa/area.bin"),
                ),
                table(
                    device,
                    queue,
                    [64, 16],
                    wgpu::TextureFormat::R8Unorm,
                    include_bytes!("../smaa/search.bin"),
                ),
            ]
        } else {
            Vec::new()
        };
        let sampler = |filter| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("kabe-aa"),
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            })
        };
        Some(Self {
            aa,
            format,
            layout,
            uniform: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("kabe-aa"),
                size: UNIFORM_SIZE,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            filtered: sampler(wgpu::FilterMode::Linear),
            nearest: sampler(wgpu::FilterMode::Nearest),
            pipelines,
            tables,
            frame: None,
            fresh: true,
        })
    }

    /// TAA starts again from the next frame, with no history.
    pub(crate) fn reset(&mut self) {
        self.fresh = true;
    }

    /// The texture that the shader draws into, for a picture of `size`.
    pub(crate) fn scene(&mut self, device: &wgpu::Device, size: [u32; 2]) -> wgpu::TextureView {
        let frame = match self.frame.take() {
            Some(frame) if frame.size == size => frame,
            _ => {
                self.fresh = true;
                self.frame(device, size)
            }
        };
        self.frame.insert(frame).scene.clone()
    }

    fn frame(&self, device: &wgpu::Device, size: [u32; 2]) -> Frame {
        let view = |format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("kabe-aa"),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let scene = view(self.format);
        let views = match self.aa {
            Aa::Smaa => vec![view(EDGES), view(WEIGHTS)],
            Aa::Taa => vec![view(HISTORY), view(HISTORY)],
            Aa::Off | Aa::Fxaa | Aa::Ssaa => Vec::new(),
        };
        let group = |reads: [&wgpu::TextureView; 3]| {
            let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("kabe-aa"),
                layout: &self.layout,
                entries: &[
                    entry(0, self.uniform.as_entire_binding()),
                    entry(1, wgpu::BindingResource::TextureView(reads[0])),
                    entry(2, wgpu::BindingResource::TextureView(reads[1])),
                    entry(3, wgpu::BindingResource::TextureView(reads[2])),
                    entry(4, wgpu::BindingResource::Sampler(&self.filtered)),
                    entry(5, wgpu::BindingResource::Sampler(&self.nearest)),
                ],
            })
        };
        let groups = match self.aa {
            Aa::Smaa => vec![
                group([&scene, &scene, &scene]),
                group([&views[0], &self.tables[0], &self.tables[1]]),
                group([&scene, &views[1], &views[1]]),
            ],
            Aa::Taa => vec![
                group([&scene, &views[0], &views[0]]),
                group([&scene, &views[1], &views[1]]),
            ],
            Aa::Off | Aa::Fxaa | Aa::Ssaa => vec![group([&scene, &scene, &scene])],
        };
        Frame {
            size,
            scene,
            views,
            groups,
            turn: 0,
        }
    }

    /// Draws the passes from the scene into `target`.
    pub(crate) fn encode(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
    ) {
        let Some(frame) = &mut self.frame else {
            return;
        };
        let [width, height] = frame.size.map(|side| side as f32);
        let reset = if self.fresh { 1.0f32 } else { 0.0 };
        let values = [
            1.0 / width,
            1.0 / height,
            width,
            height,
            reset,
            0.0,
            0.0,
            0.0,
        ];
        let bytes: Vec<u8> = values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        queue.write_buffer(&self.uniform, 0, &bytes);
        self.fresh = false;
        let passes: Vec<(usize, &wgpu::BindGroup, Vec<&wgpu::TextureView>)> = match self.aa {
            Aa::Smaa => vec![
                (0, &frame.groups[0], vec![&frame.views[0]]),
                (1, &frame.groups[1], vec![&frame.views[1]]),
                (2, &frame.groups[2], vec![target]),
            ],
            Aa::Taa => {
                let read = frame.turn;
                frame.turn = 1 - read;
                vec![(0, &frame.groups[read], vec![target, &frame.views[1 - read]])]
            }
            Aa::Off | Aa::Fxaa | Aa::Ssaa => vec![(0, &frame.groups[0], vec![target])],
        };
        for (pipeline, group, views) in passes {
            let mut pass = begin(
                encoder,
                &views,
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            );
            pass.set_pipeline(&self.pipelines[pipeline]);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

/// A render pass that draws into `views`.
pub(crate) fn begin<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    views: &[&wgpu::TextureView],
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'a> {
    let attachments: Vec<_> = views
        .iter()
        .map(|view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })
        })
        .collect();
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("kabe-pass"),
        color_attachments: &attachments,
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

/// A lookup texture of SMAA with `bytes`, row by row.
fn table(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    size: [u32; 2],
    format: wgpu::TextureFormat,
    bytes: &[u8],
) -> wgpu::TextureView {
    let extent = wgpu::Extent3d {
        width: size[0],
        height: size[1],
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("kabe-smaa"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(bytes.len() as u32 / size[1]),
            rows_per_image: None,
        },
        extent,
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_method_has_a_name_that_reads_back() {
        for aa in Aa::ALL {
            assert_eq!(Aa::from_name(aa.name()), Some(aa));
        }
        assert_eq!(Aa::from_name("msaa"), None);
        assert_eq!(Aa::default(), Aa::Off);
    }
}
