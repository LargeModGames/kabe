//! The picture layer of a wallpaper: the cover of the playing track, drawn over the shader.

use std::fmt;
use std::sync::Arc;

use crate::media::Cover;
use crate::render::{part, point};
use crate::text::Align;

/// One picture of a wallpaper: the cover of the playing track in a square.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Picture {
    /// The position of the top of the square, in percent of the picture from its top left.
    pub at: [f32; 2],
    /// The side of the square in percent of the shorter side of the picture.
    pub size: f32,
    /// The point of the square that is at `at`.
    pub align: Align,
    /// How round the corners are, in percent: 0 is a square and 100 a circle.
    pub round: f32,
}

impl Picture {
    /// The square in `area` of a picture (pixels: left, top, right, bottom): its left, its
    /// top and its side.
    pub(crate) fn square(&self, area: [f32; 4]) -> [f32; 3] {
        let side = part(area, self.size);
        let before = match self.align {
            Align::Left => 0.0,
            Align::Centre => side / 2.0,
            Align::Right => side,
        };
        let [x, y] = point(area, self.at);
        [x - before, y, side]
    }
}

const SHADER: &str = "\
struct Square {
    rect: vec4<f32>,
    resolution: vec2<f32>,
    radius: f32,
}

@group(0) @binding(0) var<uniform> square: Square;
@group(0) @binding(1) var cover: texture_2d<f32>;
@group(0) @binding(2) var cover_sampler: sampler;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) at: vec2<f32>,
}

@vertex
fn picture_vs(@builtin(vertex_index) i: u32) -> Corner {
    let at = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    let pixel = square.rect.xy + at * square.rect.zw;
    let clip = vec2<f32>(pixel.x, square.resolution.y - pixel.y) / square.resolution * 2.0 - 1.0;
    return Corner(vec4<f32>(clip, 0.0, 1.0), at);
}

@fragment
fn picture_fs(corner: Corner) -> @location(0) vec4<f32> {
    // The distance in pixels to the edge of the square with round corners.
    let inner = 0.5 * square.rect.zw - square.radius;
    let p = abs((corner.at - 0.5) * square.rect.zw) - inner;
    let d = length(max(p, vec2<f32>(0.0))) + min(max(p.x, p.y), 0.0) - square.radius;
    let colour = textureSample(cover, cover_sampler, corner.at);
    return vec4<f32>(colour.rgb, clamp(0.5 - d, 0.0, 1.0));
}
";

/// The size of a picture in pixels, and the area in it (left, top, right, bottom).
type Place = ([u32; 2], [f32; 4]);

/// Byte size of `struct Square`.
const SQUARE_SIZE: u64 = 32;

/// Draws the pictures of one wallpaper into the pictures of one renderer.
pub struct Layer {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// One group for each picture. It is empty while there is no cover.
    squares: Vec<wgpu::BindGroup>,
    /// The cover, the size of the picture and the area that `squares` are made for.
    made_for: Option<(Option<Arc<Cover>>, Place)>,
}

impl fmt::Debug for Layer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Layer").finish_non_exhaustive()
    }
}

impl Layer {
    /// A layer for pictures of `format`.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("kabe-picture-layout"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("kabe-picture-pipeline-layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kabe-picture"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("kabe-picture-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("picture_vs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("picture_fs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    // The alpha of the wallpaper stays as the shader wrote it.
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent::OVER,
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("kabe-picture-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            layout,
            sampler,
            squares: Vec::new(),
            made_for: None,
        }
    }

    /// Forgets the pictures, so that the next [`Layer::prepare`] makes each one again.
    pub fn reset(&mut self) {
        self.made_for = None;
    }

    /// Makes `pictures` ready for a picture of `size` pixels that shows `cover`, placed in
    /// `area` of it. It does nothing while the cover, the size and the area are the same.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pictures: &[Picture],
        size: [u32; 2],
        area: [f32; 4],
        cover: Option<Arc<Cover>>,
    ) {
        let same_cover = |made: &Option<Arc<Cover>>| match (made, &cover) {
            (Some(made), Some(cover)) => Arc::ptr_eq(made, cover),
            (None, None) => true,
            _ => false,
        };
        if matches!(&self.made_for, Some((made, at)) if same_cover(made) && *at == (size, area)) {
            return;
        }
        self.squares.clear();
        if let Some(cover) = &cover {
            let squares = pictures.iter().map(|picture| picture.square(area));
            // The cover in the pixels of the largest square, so that no square shrinks it much.
            let largest = squares
                .clone()
                .fold(1.0, |side: f32, square| side.max(square[2]));
            let view = upload(device, queue, cover, largest.ceil() as u32);
            let group = |(picture, [left, top, side]): (&Picture, [f32; 3])| {
                let radius = picture.round.clamp(0.0, 100.0) / 100.0 * side / 2.0;
                let [width, height] = size.map(|side| side as f32);
                let numbers = [left, top, side, side, width, height, radius, 0.0];
                let bytes: Vec<u8> = numbers.iter().flat_map(|n| n.to_le_bytes()).collect();
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("kabe-picture-square"),
                    size: SQUARE_SIZE,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                queue.write_buffer(&buffer, 0, &bytes);
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("kabe-picture-group"),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                    ],
                })
            };
            self.squares = pictures.iter().zip(squares).map(group).collect();
        }
        self.made_for = Some((cover, (size, area)));
    }

    /// Draws the pictures of the last [`Layer::prepare`] in `pass`.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        for square in &self.squares {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, square, &[]);
            pass.draw(0..4, 0..1);
        }
    }
}

/// A texture with the middle square of `cover`, made `side` pixels wide and no larger than
/// the cover is.
fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    cover: &Cover,
    side: u32,
) -> wgpu::TextureView {
    let [width, height] = cover.size;
    let side = side.clamp(1, width.min(height).max(1));
    let pixels = image::RgbaImage::from_raw(width, height, cover.pixels.clone())
        .map(image::DynamicImage::ImageRgba8)
        .unwrap_or_else(|| image::DynamicImage::new_rgba8(1, 1))
        .resize_to_fill(side, side, image::imageops::FilterType::Lanczos3)
        .into_rgba8();
    let extent = wgpu::Extent3d {
        width: side,
        height: side,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("kabe-picture-cover"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        // The cover has display values, as the shader writes them.
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        &pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * side),
            rows_per_image: Some(side),
        },
        extent,
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_a_square_at_its_place_on_each_screen() {
        let picture = |align| Picture {
            at: [50.0, 10.0],
            size: 10.0,
            align,
            round: 0.0,
        };
        let wide = [0.0, 0.0, 200.0, 100.0];
        assert_eq!(picture(Align::Left).square(wide), [100.0, 10.0, 10.0]);
        assert_eq!(picture(Align::Centre).square(wide), [95.0, 10.0, 10.0]);
        let tall = [0.0, 0.0, 100.0, 200.0];
        assert_eq!(picture(Align::Right).square(tall), [40.0, 20.0, 10.0]);
        // A bar of 40 pixels at the top: the square counts in the area under it.
        let under_bar = [0.0, 40.0, 200.0, 140.0];
        assert_eq!(picture(Align::Left).square(under_bar), [100.0, 50.0, 10.0]);
    }
}
