//! The passes of a wallpaper on the graphics device, and what the shader of its picture reads.

use std::collections::{BTreeMap, HashMap};
use std::num::NonZeroU64;

use crate::hlsl::{self, GROUP, Moment, PICTURE, Resource, Slot};
use crate::passes::{self, Address, Blend, Camera, Count, Part, Passes, Program, Topology};
use crate::shader::{self, Language, UNIFORM_SIZE};

/// The seconds between two steps of a simulation.
const STEP: f32 = 1.0 / 60.0;
/// The most steps in one frame, so a simulation keeps its speed down to 10 frames per second.
const MAX_STEPS: u32 = 6;
/// The offset of a uniform buffer binding is a multiple of this.
const SLOT: usize = 256;
/// The frames that a history needs before a still.
const SETTLE: f32 = 1.0;
/// The longest time in seconds that a simulation runs before a still.
const RUN_UP: f32 = 20.0;

/// The textures, buffers and pipelines between the shaders of one wallpaper.
#[derive(Debug)]
pub(crate) struct Graph {
    items: Vec<Item>,
    passes: Vec<Pass>,
    /// What the shader of the picture reads.
    picture: Option<Set>,
    camera: Camera,
    size: [u32; 2],
    /// The frames since the textures are new.
    frame: u32,
    /// The steps of the simulations that are due, with a part of one.
    due: f32,
}

/// A texture or a buffer that the shaders share.
#[derive(Debug)]
struct Item {
    name: String,
    kind: Kind,
    /// Two of them: a shader reads what it had before.
    double: bool,
    made: Vec<Made>,
    /// The one that the shaders write.
    now: usize,
    /// Nothing wrote it yet.
    fresh: bool,
}

#[derive(Debug)]
enum Kind {
    Texture {
        format: wgpu::TextureFormat,
        /// The size, or the part of the picture.
        size: Result<[u32; 3], f32>,
        mips: u32,
        usage: wgpu::TextureUsages,
    },
    Buffer {
        count: u32,
        stride: u32,
    },
}

#[derive(Debug)]
enum Made {
    Texture(wgpu::Texture),
    Buffer(wgpu::Buffer),
}

#[derive(Debug)]
struct Pass {
    pipeline: Pipeline,
    sets: Vec<Set>,
    once: bool,
    simulate: bool,
    repeat: u32,
    /// The texture whose levels it draws, and if from the smallest to the largest.
    mips: Option<(usize, bool)>,
    /// The items that it writes.
    writes: Vec<usize>,
    /// The items whose two textures change places before it runs.
    flips: Vec<usize>,
}

#[derive(Debug)]
enum Pipeline {
    Compute {
        pipeline: wgpu::ComputePipeline,
        workgroup: [u32; 3],
        threads: Option<[u32; 3]>,
    },
    Render {
        pipeline: wgpu::RenderPipeline,
        to: (usize, Part),
        /// It keeps what the target has.
        keeps: bool,
        depth: Option<usize>,
        vertices: u32,
        instances: u32,
    },
}

/// The bind group of one shader, for each step of a frame.
#[derive(Debug)]
struct Set {
    group: u32,
    layout: wgpu::BindGroupLayout,
    entries: Vec<(u32, Bound)>,
    uniforms: Vec<Uniform>,
    /// By the step, and by which texture of each double item is the new one.
    groups: HashMap<(usize, u64), wgpu::BindGroup>,
}

#[derive(Debug)]
enum Bound {
    Uniform(usize),
    View(wgpu::TextureView),
    Sampler(wgpu::Sampler),
    Item {
        index: usize,
        part: Part,
        ty: wgpu::BindingType,
    },
}

/// A constant buffer with the values of each step.
#[derive(Debug)]
struct Uniform {
    buffer: wgpu::Buffer,
    /// The bytes of one step before a frame writes its values.
    first: Vec<u8>,
    /// `None` is the whole `struct Kabe`.
    slots: Option<Vec<Slot>>,
    /// The bytes of all steps.
    data: Vec<u8>,
}

/// What the bind groups of a wallpaper take from the renderer.
pub(crate) struct Host<'a> {
    pub device: &'a wgpu::Device,
    /// The texture with the sound.
    pub audio: &'a wgpu::Texture,
}

impl Item {
    /// The size at a mip level, for a picture of `picture` pixels.
    fn size(&self, picture: [u32; 2], level: u32) -> [u32; 3] {
        let size = match &self.kind {
            Kind::Buffer { count, .. } => return [*count, 1, 1],
            Kind::Texture { size: Ok(size), .. } => *size,
            Kind::Texture {
                size: Err(part), ..
            } => {
                let [width, height] = picture.map(|side| (side as f32 * part).round() as u32);
                [width, height, 1]
            }
        };
        let [width, height, layers] = size;
        [(width >> level).max(1), (height >> level).max(1), layers]
    }

    /// The number of its mip levels.
    fn levels(&self) -> u32 {
        match self.made.first() {
            Some(Made::Texture(texture)) => texture.mip_level_count(),
            _ => 1,
        }
    }

    fn make(&mut self, device: &wgpu::Device, picture: [u32; 2]) {
        let [width, height, layers] = self.size(picture, 0);
        let count = 1 + usize::from(self.double);
        self.made = (0..count)
            .map(|_| match &self.kind {
                Kind::Buffer { count, stride } => {
                    Made::Buffer(device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some(&self.name),
                        size: u64::from(*count) * u64::from(*stride),
                        usage: wgpu::BufferUsages::STORAGE,
                        mapped_at_creation: false,
                    }))
                }
                Kind::Texture {
                    format,
                    mips,
                    usage,
                    ..
                } => Made::Texture(device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(&self.name),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: layers,
                    },
                    mip_level_count: (*mips).min(1 + width.max(height).ilog2()),
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: *format,
                    usage: *usage,
                    view_formats: &[],
                })),
            })
            .collect();
        self.now = 0;
        self.fresh = true;
    }

    fn part(&self, part: Part) -> Option<&Made> {
        let index = match part {
            Part::Previous => self.now ^ 1,
            _ => self.now,
        };
        self.made.get(index)
    }

    /// The view of `part` in the step of mip `level`. A shader writes to one level.
    fn view(
        &self,
        part: Part,
        level: u32,
        writes: bool,
        dimension: wgpu::TextureViewDimension,
    ) -> Option<wgpu::TextureView> {
        let Some(Made::Texture(texture)) = self.part(part) else {
            return None;
        };
        let one = match part {
            Part::Mip => Some(level),
            Part::Above => Some(level.saturating_sub(1)),
            Part::Below => Some((level + 1).min(texture.mip_level_count() - 1)),
            Part::All | Part::Previous => writes.then_some(0),
        };
        Some(texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(dimension),
            base_mip_level: one.unwrap_or(0),
            mip_level_count: one.map(|_| 1),
            ..Default::default()
        }))
    }
}

fn sampler(device: &wgpu::Device, spec: &passes::Sampler, compares: bool) -> wgpu::Sampler {
    let [u, v] = spec.address.map(|address| match address {
        Address::Clamp => wgpu::AddressMode::ClampToEdge,
        Address::Repeat => wgpu::AddressMode::Repeat,
        Address::Mirror => wgpu::AddressMode::MirrorRepeat,
    });
    let (filter, mips) = if spec.nearest {
        (wgpu::FilterMode::Nearest, wgpu::MipmapFilterMode::Nearest)
    } else {
        (wgpu::FilterMode::Linear, wgpu::MipmapFilterMode::Linear)
    };
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("kabe-sampler"),
        address_mode_u: u,
        address_mode_v: v,
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter: mips,
        anisotropy_clamp: spec.anisotropy.max(1),
        compare: compares.then_some(wgpu::CompareFunction::LessEqual),
        ..Default::default()
    })
}

impl Set {
    /// The bind group `group` of a shader that `stage` runs in up to `steps` steps of a frame.
    fn new(
        host: &Host<'_>,
        items: &[Item],
        stage: wgpu::ShaderStages,
        group: u32,
        resources: Vec<(u32, Resource)>,
        steps: usize,
    ) -> Self {
        let device = host.device;
        let mut uniforms: Vec<Uniform> = Vec::new();
        let mut uniform = |first: Vec<u8>, slots| {
            let size = NonZeroU64::new(first.len() as u64);
            let data = vec![0; first.len().next_multiple_of(SLOT) * steps];
            uniforms.push(Uniform {
                buffer: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("kabe-constants"),
                    size: data.len() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                first,
                slots,
                data,
            });
            let ty = wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: size,
            };
            (ty, Bound::Uniform(uniforms.len() - 1))
        };
        let whole = wgpu::TextureViewDescriptor::default();
        let mut layout = Vec::new();
        let mut entries = Vec::new();
        for (binding, resource) in resources {
            let (ty, bound) = match resource {
                Resource::Buffer(first, slots) => uniform(first, Some(slots)),
                Resource::Kabe => uniform(vec![0; UNIFORM_SIZE], None),
                Resource::Sound => (PICTURE, Bound::View(host.audio.create_view(&whole))),
                Resource::Blank => (PICTURE, Bound::View(blank(device).create_view(&whole))),
                Resource::Sampler(spec, compares) => {
                    let ty = match (compares, spec.nearest) {
                        (true, _) => wgpu::SamplerBindingType::Comparison,
                        (_, true) => wgpu::SamplerBindingType::NonFiltering,
                        _ => wgpu::SamplerBindingType::Filtering,
                    };
                    let sampler = sampler(device, &spec, compares);
                    (wgpu::BindingType::Sampler(ty), Bound::Sampler(sampler))
                }
                Resource::Item { ty, name, part, .. } => {
                    let index = items.iter().position(|item| item.name == name);
                    let index = index.unwrap_or_default();
                    (ty, Bound::Item { index, part, ty })
                }
            };
            layout.push(wgpu::BindGroupLayoutEntry {
                binding,
                visibility: stage,
                ty,
                count: None,
            });
            entries.push((binding, bound));
        }
        Self {
            group,
            layout: device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("kabe-own-layout"),
                entries: &layout,
            }),
            entries,
            uniforms,
            groups: HashMap::new(),
        }
    }

    /// Takes the values of step `slot`.
    fn fill(&mut self, slot: usize, moment: &Moment) {
        for uniform in &mut self.uniforms {
            let start = slot * uniform.first.len().next_multiple_of(SLOT);
            let bytes = &mut uniform.data[start..start + uniform.first.len()];
            match &uniform.slots {
                Some(slots) => {
                    bytes.copy_from_slice(&uniform.first);
                    hlsl::fill(bytes, slots, moment);
                }
                None => bytes.copy_from_slice(&moment.kabe),
            }
        }
    }

    /// Sends the values of the first `steps` steps to the device.
    fn write(&self, queue: &wgpu::Queue, steps: usize) {
        for uniform in &self.uniforms {
            let end = steps * uniform.first.len().next_multiple_of(SLOT);
            queue.write_buffer(&uniform.buffer, 0, &uniform.data[..end]);
        }
    }

    /// The bind group of step `slot`, which works on mip `level`.
    fn group(
        &mut self,
        device: &wgpu::Device,
        items: &[Item],
        slot: usize,
        level: u32,
    ) -> &wgpu::BindGroup {
        let mut turns = 0;
        for (_, bound) in &self.entries {
            if let Bound::Item { index, .. } = bound {
                turns = turns << 1 | items[*index].now as u64;
            }
        }
        let (layout, entries, uniforms) = (&self.layout, &self.entries, &self.uniforms);
        self.groups.entry((slot, turns)).or_insert_with(|| {
            // The views live until the bind group is made.
            let views: Vec<_> = entries
                .iter()
                .map(|(_, bound)| match bound {
                    Bound::Item { index, part, ty } => {
                        let (writes, dimension) = match ty {
                            wgpu::BindingType::Texture { view_dimension, .. } => {
                                (false, *view_dimension)
                            }
                            wgpu::BindingType::StorageTexture { view_dimension, .. } => {
                                (true, *view_dimension)
                            }
                            _ => return None,
                        };
                        items[*index].view(*part, level, writes, dimension)
                    }
                    _ => None,
                })
                .collect();
            let entries: Vec<_> = entries
                .iter()
                .zip(&views)
                .filter_map(|((binding, bound), view)| {
                    let resource = match bound {
                        Bound::Uniform(index) => {
                            let Uniform { buffer, first, .. } = &uniforms[*index];
                            wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer,
                                offset: (slot * first.len().next_multiple_of(SLOT)) as u64,
                                size: NonZeroU64::new(first.len() as u64),
                            })
                        }
                        Bound::View(view) => wgpu::BindingResource::TextureView(view),
                        Bound::Sampler(sampler) => wgpu::BindingResource::Sampler(sampler),
                        Bound::Item { index, part, .. } => match (items[*index].part(*part)?, view)
                        {
                            (Made::Buffer(buffer), _) => buffer.as_entire_binding(),
                            (_, Some(view)) => wgpu::BindingResource::TextureView(view),
                            _ => return None,
                        },
                    };
                    Some(wgpu::BindGroupEntry {
                        binding: *binding,
                        resource,
                    })
                })
                .collect();
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("kabe-own"),
                layout,
                entries: &entries,
            })
        })
    }
}

/// A picture with nothing on it.
fn blank(device: &wgpu::Device) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("kabe-blank"),
        size: wgpu::Extent3d::default(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

/// Collects how the shaders use the textures and the buffers.
struct Uses<'a> {
    passes: &'a Passes,
    items: Vec<Item>,
    /// The device can mix the texels of 32-bit floats.
    filters: bool,
}

impl Uses<'_> {
    fn index(&mut self, name: &str) -> usize {
        if let Some(index) = self.items.iter().position(|item| item.name == name) {
            return index;
        }
        let kind = match (
            self.passes.textures.get(name),
            self.passes.buffers.get(name),
        ) {
            (Some(texture), _) => Kind::Texture {
                format: passes::format(&texture.format).unwrap_or(wgpu::TextureFormat::Rgba16Float),
                size: match texture.size.as_deref() {
                    Some(size) => {
                        let side = |i: usize| size.get(i).copied().unwrap_or(1);
                        Ok([side(0), side(1), side(2)])
                    }
                    None => Err(texture.scale.unwrap_or(1.0)),
                },
                mips: texture.mips,
                usage: wgpu::TextureUsages::empty(),
            },
            (None, buffer) => Kind::Buffer {
                count: buffer.map_or(1, |buffer| buffer.count.get()),
                stride: 0,
            },
        };
        self.items.push(Item {
            name: name.to_string(),
            kind,
            double: false,
            made: Vec::new(),
            now: 0,
            fresh: true,
        });
        self.items.len() - 1
    }

    /// Notes one use of the item `name`.
    fn add(&mut self, resource: &Resource) -> Result<Option<(usize, Part, bool)>, String> {
        let Resource::Item {
            ty,
            name,
            part,
            writes,
            stride: wanted,
        } = resource
        else {
            return Ok(None);
        };
        let index = self.index(name);
        let filters = self.filters;
        let item = &mut self.items[index];
        item.double |= *part == Part::Previous;
        match &mut item.kind {
            Kind::Texture { usage, format, .. } => {
                *usage |= match ty {
                    wgpu::BindingType::StorageTexture { .. } => {
                        wgpu::TextureUsages::STORAGE_BINDING
                    }
                    _ => wgpu::TextureUsages::TEXTURE_BINDING,
                };
                let wide = matches!(
                    format,
                    wgpu::TextureFormat::R32Float
                        | wgpu::TextureFormat::Rg32Float
                        | wgpu::TextureFormat::Rgba32Float
                );
                let mixes = matches!(
                    ty,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        ..
                    }
                );
                if wide && mixes && !filters {
                    return Err(format!(
                        "the graphics adapter cannot filter the 32-bit texture `{name}`: use \
                         rgba16float"
                    ));
                }
            }
            Kind::Buffer { stride, .. } => {
                if *stride != 0 && stride != wanted {
                    return Err(format!(
                        "an element of `{name}` has {stride} bytes in one shader and {wanted} in \
                         another"
                    ));
                }
                *stride = *wanted;
            }
        }
        Ok(Some((index, *part, *writes)))
    }

    /// Notes that a pass draws to the texture `name`.
    fn target(&mut self, name: &str) -> (usize, wgpu::TextureFormat) {
        let index = self.index(name);
        match &mut self.items[index].kind {
            Kind::Texture { usage, format, .. } => {
                *usage |= wgpu::TextureUsages::RENDER_ATTACHMENT;
                (index, *format)
            }
            Kind::Buffer { .. } => (index, wgpu::TextureFormat::Rgba16Float),
        }
    }
}

fn module(device: &wgpu::Device, stage: &passes::Stage) -> wgpu::ShaderModule {
    let text = stage.text.as_str().into();
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("kabe-pass"),
        source: match stage.language {
            Language::Wgsl | Language::Hlsl => wgpu::ShaderSource::Wgsl(text),
            Language::Glsl => wgpu::ShaderSource::Glsl {
                shader: text,
                stage: wgpu::naga::ShaderStage::Fragment,
                defines: &[],
            },
        },
    })
}

/// The pipeline of a pass, and its bind groups for up to `steps` steps of a frame.
fn compile(
    host: &Host<'_>,
    uses: &mut Uses<'_>,
    pass: &passes::Pass,
    program: Program,
    steps: usize,
) -> (Pipeline, Vec<Set>) {
    let device = host.device;
    let mut modules = Vec::new();
    let mut sets = Vec::new();
    for stage in program.stages {
        modules.push((module(device, &stage), stage.entry));
        let mut groups: BTreeMap<u32, Vec<_>> = BTreeMap::new();
        for (group, binding, resource) in stage.resources {
            groups.entry(group).or_default().push((binding, resource));
        }
        let kind = match stage.kind {
            wgslift::Stage::Compute => wgpu::ShaderStages::COMPUTE,
            wgslift::Stage::Vertex => wgpu::ShaderStages::VERTEX,
            _ => wgpu::ShaderStages::FRAGMENT,
        };
        for (group, resources) in groups {
            sets.push(Set::new(host, &uses.items, kind, group, resources, steps));
        }
    }
    let mut layouts: Vec<Option<&wgpu::BindGroupLayout>> = Vec::new();
    for set in &sets {
        layouts.resize(set.group as usize, None);
        layouts.push(Some(&set.layout));
    }
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("kabe-pass"),
        bind_group_layouts: &layouts,
        immediate_size: 0,
    });
    let label = Some(program.name.as_str());
    if pass.compute.is_some() {
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label,
            layout: Some(&layout),
            module: &modules[0].0,
            entry_point: Some(&modules[0].1),
            compilation_options: wgpu::PipelineCompilationOptions {
                // HLSL does not promise it, and the compiler of Direct3D needs seconds for it.
                zero_initialize_workgroup_memory: false,
                ..Default::default()
            },
            cache: None,
        });
        let pipeline = Pipeline::Compute {
            pipeline,
            workgroup: program.workgroup,
            threads: pass.threads,
        };
        return (pipeline, sets);
    }
    // A GLSL pass has no vertex shader of its own.
    let pixel = modules.pop();
    let vertex = modules.pop().unwrap_or_else(|| {
        let text = wgpu::ShaderSource::Wgsl(shader::VERTEX_WGSL.into());
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kabe-vertex"),
            source: text,
        });
        (module, shader::VERTEX_ENTRY.to_string())
    });
    let to = pass.to.as_deref().unwrap_or_default();
    // The names are checked when the wallpaper is read.
    let (name, part) = passes::refer(to).unwrap_or((to, Part::All));
    let (index, format) = uses.target(name);
    let depth = pass.depth.as_ref().map(|name| uses.target(name));
    let draw = pass.draw.as_ref();
    let blend = pass.blend.map(|blend| {
        let (src_factor, dst_factor) = match blend {
            Blend::Add => (wgpu::BlendFactor::One, wgpu::BlendFactor::One),
            Blend::Alpha => (
                wgpu::BlendFactor::SrcAlpha,
                wgpu::BlendFactor::OneMinusSrcAlpha,
            ),
        };
        let component = wgpu::BlendComponent {
            src_factor,
            dst_factor,
            operation: wgpu::BlendOperation::Add,
        };
        wgpu::BlendState {
            color: component,
            alpha: component,
        }
    });
    let targets = [Some(wgpu::ColorTargetState {
        format,
        blend,
        write_mask: wgpu::ColorWrites::ALL,
    })];
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label,
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &vertex.0,
            entry_point: Some(&vertex.1),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState {
            topology: match draw.map(|draw| draw.topology).unwrap_or_default() {
                Topology::TriangleList => wgpu::PrimitiveTopology::TriangleList,
                Topology::TriangleStrip => wgpu::PrimitiveTopology::TriangleStrip,
                Topology::LineList => wgpu::PrimitiveTopology::LineList,
                Topology::PointList => wgpu::PrimitiveTopology::PointList,
            },
            // As Direct3D counts them.
            front_face: wgpu::FrontFace::Cw,
            ..Default::default()
        },
        depth_stencil: depth.map(|(_, format)| wgpu::DepthStencilState {
            format,
            depth_write_enabled: Some(true),
            depth_compare: Some(match draw {
                Some(_) => wgpu::CompareFunction::Less,
                None => wgpu::CompareFunction::Always,
            }),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: pixel
            .as_ref()
            .map(|(module, entry_point)| wgpu::FragmentState {
                module,
                entry_point: Some(entry_point),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &targets,
            }),
        multiview_mask: None,
        cache: None,
    });
    let instances = draw.map_or(1, |draw| match &draw.instances {
        Count::Number(count) => *count,
        Count::Of(name) => uses.passes.buffers.get(name).map_or(1, |b| b.count.get()),
    });
    let pipeline = Pipeline::Render {
        pipeline,
        to: (index, part),
        keeps: draw.is_some() || blend.is_some(),
        depth: depth.map(|(index, _)| index),
        vertices: draw.map_or(3, |draw| draw.vertices),
        instances,
    };
    (pipeline, sets)
}

impl Graph {
    /// Makes the pipelines of the passes. `resources` is what the shader of the picture reads.
    pub fn new(
        host: &Host<'_>,
        passes: &Passes,
        programs: Vec<Program>,
        resources: Vec<(u32, Resource)>,
    ) -> Result<Self, String> {
        let mut uses = Uses {
            passes,
            items: Vec::new(),
            filters: host
                .device
                .features()
                .contains(wgpu::Features::FLOAT32_FILTERABLE),
        };
        // All uses first: the shaders say what a texture is for and how large an element is.
        let mut used = Vec::new();
        for (pass, program) in passes.list.iter().zip(&programs) {
            let mut own = Vec::new();
            for (.., resource) in program.stages.iter().flat_map(|stage| &stage.resources) {
                own.extend(uses.add(resource)?);
            }
            if let Some((name, part)) = pass.to.as_deref().and_then(|to| passes::refer(to).ok()) {
                own.push((uses.target(name).0, part, true));
            }
            used.push(own);
        }
        for (_, resource) in &resources {
            uses.add(resource)?;
        }

        // The two textures of an item change places before the pass that reads the old one and
        // writes the new one, or else before the first one that writes it.
        let both = |own: &[(usize, Part, bool)], index: usize| {
            let old = own
                .iter()
                .any(|(i, part, _)| *i == index && *part == Part::Previous);
            old && own.iter().any(|(i, _, writes)| *i == index && *writes)
        };
        let writes = |own: &[(usize, Part, bool)]| -> Vec<usize> {
            let written = own.iter().filter(|(.., writes)| *writes);
            written.map(|(index, ..)| *index).collect()
        };
        let mut list = Vec::new();
        for (at, (pass, program)) in passes.list.iter().zip(programs).enumerate() {
            let flips = |index: &usize| {
                let item = &uses.items[*index];
                let first = || {
                    let any = used.iter().any(|own| both(own, *index));
                    !any && !used[..at].iter().any(|own| writes(own).contains(index))
                };
                item.double && (both(&used[at], *index) || first())
            };
            let own = writes(&used[at]);
            let mut turned: Vec<usize> = own.iter().copied().filter(|i| flips(i)).collect();
            turned.sort_unstable();
            turned.dedup();
            let mips = pass.mips.as_deref().map(|mips| {
                let (name, reverse) = passes::chain(mips);
                (uses.index(name), reverse)
            });
            let levels = mips.map_or(1, |(index, _)| match &uses.items[index].kind {
                Kind::Texture { mips, .. } => *mips,
                Kind::Buffer { .. } => 1,
            });
            let repeat = pass.repeat.map_or(1, std::num::NonZeroU32::get);
            let most = if pass.simulate { MAX_STEPS } else { 1 };
            let steps = (repeat * most * levels) as usize;
            let (pipeline, sets) = compile(host, &mut uses, pass, program, steps);
            list.push(Pass {
                pipeline,
                sets,
                once: pass.once,
                simulate: pass.simulate,
                repeat,
                mips,
                writes: own,
                flips: turned,
            });
        }
        let fragment = wgpu::ShaderStages::FRAGMENT;
        let picture = (!resources.is_empty())
            .then(|| Set::new(host, &uses.items, fragment, GROUP, resources, 1));
        Ok(Self {
            items: uses.items,
            passes: list,
            picture,
            camera: passes.camera,
            size: [0; 2],
            frame: 0,
            due: 0.0,
        })
    }

    /// The layout of what the shader of the picture reads.
    pub fn layout(&self) -> Option<&wgpu::BindGroupLayout> {
        self.picture.as_ref().map(|set| &set.layout)
    }

    /// The shader has no passes.
    pub fn is_empty(&self) -> bool {
        self.passes.is_empty()
    }

    /// The number of the next frame since the textures are new. A new size makes new ones.
    pub fn frame(&self, size: [u32; 2]) -> u32 {
        if self.size == size { self.frame } else { 0 }
    }

    /// The number of frames to draw before a still at `time`.
    pub fn run_up(&self, time: f32) -> u32 {
        let longest = if self.passes.iter().any(|pass| pass.simulate) {
            RUN_UP
        } else if self.items.iter().any(|item| item.double) {
            SETTLE
        } else {
            0.0
        };
        (time.min(longest) / STEP).round() as u32
    }

    /// Starts again with new textures.
    pub fn restart(&mut self) {
        self.size = [0; 2];
        self.due = 0.0;
        for item in &mut self.items {
            item.made.clear();
        }
    }

    /// Makes the textures that the picture of `size` needs.
    fn resize(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        if self.size == size {
            return;
        }
        self.size = size;
        self.frame = 0;
        for item in &mut self.items {
            let follows = matches!(item.kind, Kind::Texture { size: Err(_), .. });
            if follows || item.made.is_empty() {
                item.make(device, size);
            }
        }
        let sets = self.passes.iter_mut().flat_map(|pass| &mut pass.sets);
        for set in sets.chain(&mut self.picture) {
            set.groups.clear();
        }
    }

    /// Runs the passes of one frame of `size` pixels, and gives what the shader of the picture
    /// reads. `kabe` is the packed `struct Kabe` of the picture.
    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        size: [u32; 2],
        kabe: &[u8; UNIFORM_SIZE],
    ) {
        self.resize(device, size);
        let number = |at: usize| f32::from_le_bytes(kabe[at..at + 4].try_into().unwrap_or([0; 4]));
        let (time, delta) = (number(16), number(20));
        self.due = (self.due + delta / STEP).clamp(0.0, MAX_STEPS as f32);
        // A frame that comes a little early still has its step.
        let steps = (self.due + 0.01) as u32;
        self.due = (self.due - steps as f32).max(0.0);

        let mut cleared: Vec<usize> = Vec::new();
        for pass in &mut self.passes {
            if pass.once && !pass.writes.iter().any(|index| self.items[*index].fresh) {
                continue;
            }
            let count = pass.repeat * if pass.simulate { steps } else { 1 };
            if count == 0 {
                continue;
            }
            let chain: Vec<u32> = match pass.mips {
                None => vec![0],
                Some((index, false)) => (1..self.items[index].levels()).collect(),
                Some((index, true)) => (0..self.items[index].levels() - 1).rev().collect(),
            };
            let mut compute = matches!(pass.pipeline, Pipeline::Compute { .. }).then(|| {
                encoder
                    .begin_compute_pass(&wgpu::ComputePassDescriptor::default())
                    .forget_lifetime()
            });
            let mut slot = 0;
            for iteration in 0..count {
                for index in &pass.flips {
                    self.items[*index].now ^= 1;
                }
                let (now, delta) = if pass.simulate {
                    let left = (count - 1 - iteration) as f32 / pass.repeat as f32;
                    ((time - STEP * left).max(0.0), STEP)
                } else {
                    (time, delta)
                };
                for level in &chain {
                    let target = match &pass.pipeline {
                        Pipeline::Compute {
                            threads: Some(threads),
                            ..
                        } => *threads,
                        Pipeline::Compute { .. } => pass
                            .writes
                            .first()
                            .map_or([1; 3], |index| self.items[*index].size(size, *level)),
                        Pipeline::Render { to, .. } => self.items[to.0].size(size, *level),
                    };
                    let moment = Moment {
                        kabe: scaled(kabe, size, target, [now, delta]),
                        view: self.camera.view(now),
                        iteration,
                    };
                    for set in &mut pass.sets {
                        set.fill(slot, &moment);
                    }
                    match (&pass.pipeline, &mut compute) {
                        (
                            Pipeline::Compute {
                                pipeline,
                                workgroup,
                                ..
                            },
                            Some(compute),
                        ) => {
                            compute.set_pipeline(pipeline);
                            for set in &mut pass.sets {
                                let number = set.group;
                                let group = set.group(device, &self.items, slot, *level);
                                compute.set_bind_group(number, group, &[]);
                            }
                            let [x, y, z] = std::array::from_fn(|i| {
                                target[i].div_ceil(workgroup[i].max(1)).max(1)
                            });
                            compute.dispatch_workgroups(x, y, z);
                        }
                        (
                            Pipeline::Render {
                                pipeline,
                                to,
                                keeps,
                                depth,
                                vertices,
                                instances,
                            },
                            _,
                        ) => {
                            let flat = wgpu::TextureViewDimension::D2;
                            let view = self.items[to.0].view(to.1, *level, true, flat);
                            let depth = depth.and_then(|index| {
                                let view = self.items[index].view(Part::All, 0, true, flat)?;
                                let first = !cleared.contains(&index);
                                cleared.push(index);
                                Some((view, first))
                            });
                            let Some(view) = view else { continue };
                            let mut draw = target_pass(encoder, &view, *keeps, depth.as_ref());
                            draw.set_pipeline(pipeline);
                            for set in &mut pass.sets {
                                let number = set.group;
                                let group = set.group(device, &self.items, slot, *level);
                                draw.set_bind_group(number, group, &[]);
                            }
                            draw.draw(0..*vertices, 0..*instances);
                        }
                        _ => {}
                    }
                    slot += 1;
                }
            }
            for set in &pass.sets {
                set.write(queue, slot);
            }
        }
        for item in &mut self.items {
            item.fresh = false;
        }
        if let Some(set) = &mut self.picture {
            set.fill(
                0,
                &Moment {
                    kabe: *kabe,
                    view: self.camera.view(time),
                    iteration: 0,
                },
            );
            set.write(queue, 1);
            set.group(device, &self.items, 0, 0);
        }
        self.frame = self.frame.wrapping_add(1);
    }

    /// What the shader of the picture reads in the frame of the last [`Graph::encode`].
    pub fn group(&mut self, device: &wgpu::Device) -> Option<&wgpu::BindGroup> {
        let set = self.picture.as_mut()?;
        Some(set.group(device, &self.items, 0, 0))
    }
}

/// `struct Kabe` for a pass that draws `target` in place of the picture of `size`: positions
/// in pixels are at the same place of the smaller texture.
fn scaled(
    kabe: &[u8; UNIFORM_SIZE],
    size: [u32; 2],
    target: [u32; 3],
    [time, delta]: [f32; 2],
) -> [u8; UNIFORM_SIZE] {
    let mut bytes = *kabe;
    let mut set = |at: usize, value: f32| bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    for side in 0..2 {
        let part = target[side] as f32 / size[side].max(1) as f32;
        set(4 * side, target[side] as f32);
        // The pointer, and the left, top, right and bottom of the free area.
        for at in [8, 64, 72] {
            let at = at + 4 * side;
            let old = f32::from_le_bytes(kabe[at..at + 4].try_into().unwrap_or([0; 4]));
            set(at, old * part);
        }
    }
    set(16, time);
    set(20, delta);
    bytes
}

/// Starts a render pass to `view`. `depth` has a view, and if this is its first use in the
/// frame.
fn target_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    keeps: bool,
    depth: Option<&(wgpu::TextureView, bool)>,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("kabe-pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: if keeps {
                    wgpu::LoadOp::Load
                } else {
                    wgpu::LoadOp::Clear(wgpu::Color::BLACK)
                },
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: depth.map(|(view, first)| {
            wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations {
                    load: if *first {
                        wgpu::LoadOp::Clear(1.0)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }
        }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}
