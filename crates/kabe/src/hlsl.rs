//! HLSL wallpapers: wgslift translates Direct3D shaders to WGSL, and kabe fills their
//! constant buffers by the names of the members.

use std::collections::BTreeMap;
use std::num::NonZeroU64;

use wgpu::naga::{self, BuiltIn};
use wgslift::reflection::{
    Binding, BindingKind, LayoutType, Member, SampleType, SamplerType, ScalarType, StorageAccess,
    TextureDimension,
};
use wgslift::syntax::{IncludeResolver, Severity};

use crate::passes::{self, Part, Sampler, View};
use crate::shader::{ShaderError, Source, UNIFORM_SIZE};

/// The bind group of the resources that a shader declares. Group 0 is that of kabe.
pub(crate) const GROUP: u32 = 1;

/// The name of the shader itself among the files of a translation.
const MAIN: &str = "shader";

/// The form of the entry point of an HLSL wallpaper.
pub(crate) const SIGNATURE: &str = "float4 main(float4 position : SV_Position) : SV_Target";

/// The part of `struct Kabe` that the text after the shader reads.
const KABE: &str = "
struct Kabe { @size(24) resolution: vec2<f32>, frame: u32 }
@group(0) @binding(0) var<uniform> kabe: Kabe;
";

/// An HLSL shader as WGSL that defines `main_image`.
pub(crate) struct Module {
    pub wgsl: String,
    /// What the shader reads: the number in [`GROUP`] and what kabe puts there.
    pub resources: Vec<(u32, Resource)>,
    /// A line for each value that nothing sets.
    pub notes: Vec<String>,
}

/// What kabe gives to a resource of the shader.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Resource {
    /// A constant buffer: its first bytes, and the values that each frame writes.
    Buffer(Vec<u8>, Vec<Slot>),
    /// `struct Kabe`, which a GLSL shader reads.
    Kabe,
    /// The spectrum and the waveform of the sound.
    Sound,
    /// A picture with nothing on it.
    Blank,
    /// A sampler, and if it compares.
    Sampler(Sampler, bool),
    /// A texture or a buffer of the wallpaper.
    Item {
        ty: wgpu::BindingType,
        name: String,
        part: Part,
        writes: bool,
        /// The bytes of one element of a buffer.
        stride: u32,
    },
}

/// A value of kabe in a constant buffer: a scalar, a vector or a matrix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Slot {
    offset: u32,
    scalar: ScalarType,
    rows: u8,
    columns: u8,
    /// The bytes from one row and from one column to the next.
    strides: [u32; 2],
    live: Live,
}

/// The values of one step of a frame.
pub(crate) struct Moment {
    /// The packed `struct Kabe`, with the size of what the step draws.
    pub kabe: [u8; UNIFORM_SIZE],
    pub view: View,
    /// The number of the step in the frame.
    pub iteration: u32,
}

/// The values that kabe knows.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Live {
    /// One number, at this byte of the packed `struct Kabe`.
    Number(usize),
    /// Up to four numbers from this byte on.
    Numbers(usize),
    Frame,
    Resolution,
    TexelSize,
    Mouse,
    MouseDown,
    Eye,
    Zoom,
    /// The directions right, up and forward of the camera, as the rows of a matrix.
    Basis,
    Iteration,
}

impl Live {
    /// The matrix with this name.
    fn matrix(name: &str, rows: u8, columns: u8) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        let short = name.strip_suffix("rotation").or(name.strip_suffix("basis"));
        let found = matches!(short.unwrap_or(&name), "camera" | "view");
        (found && (rows, columns) == (3, 3)).then_some(Self::Basis)
    }

    /// The value with this name, in the spellings that HLSL programs use: `time`, `iTime`,
    /// `g_Time`, `ElapsedTime`. The names are those of the wgslift playground.
    fn from_name(name: &str) -> Option<Self> {
        // The names that a GLSL shader reads.
        let own = match name {
            "kabe_date" => Some(32),
            "kabe_media" => Some(48),
            "kabe_area" => Some(64),
            "kabe_audio" => Some(80),
            "kabe_audio_att" => Some(96),
            "kabe_level" => Some(112),
            _ => None,
        };
        if let Some(offset) = own {
            return Some(Self::Numbers(offset));
        }
        let name: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
        let name = name.to_ascii_lowercase();
        let short = name.strip_prefix(['g', 'i', 'u', 'f']).filter(|short| {
            let words = ["time", "resolution", "mouse", "frame"];
            words.iter().any(|word| short.starts_with(word))
        });
        Some(match short.unwrap_or(&name) {
            "time" | "seconds" | "totaltime" | "elapsedtime" | "globaltime" | "gametime"
            | "currenttime" => Self::Number(16),
            "delta" | "deltatime" | "timedelta" | "frametime" | "dt" => Self::Number(20),
            // The picture is another one only after a new start.
            "frame" | "framecount" | "frameindex" | "framenumber" | "framesstill" => Self::Frame,
            "resolution" | "viewport" | "screensize" | "viewportsize" | "rendersize"
            | "targetsize" | "outputsize" | "windowsize" => Self::Resolution,
            "texelsize" | "pixelsize" | "invresolution" | "inverseresolution" | "rcpresolution" => {
                Self::TexelSize
            }
            "mouse" | "mousepos" | "mouseposition" | "cursor" | "cursorpos" | "cursorposition"
            | "pointer" | "pointerpos" | "pointerposition" => Self::Mouse,
            "mousedown" | "mousepressed" | "cursordown" | "cursorpressed" | "pointerdown"
            | "pointerpressed" => Self::MouseDown,
            "eye" | "eyepos" | "eyeposition" | "camera" | "camerapos" | "cameraposition"
            | "view" | "viewpos" | "viewposition" => Self::Eye,
            "zoom" => Self::Zoom,
            "iteration" => Self::Iteration,
            _ => return None,
        })
    }

    /// The numbers for a member with `columns`, one row after the other.
    fn numbers(self, moment: &Moment, columns: u8) -> [f64; 12] {
        let vector = |[x, y, z]: [f32; 3], w: f64| [x.into(), y.into(), z.into(), w];
        let mut numbers = [0.0; 12];
        if self == Self::Basis {
            let rows = moment.view.basis.iter().flatten();
            for (number, value) in numbers.iter_mut().zip(rows) {
                *number = f64::from(*value);
            }
            return numbers;
        }
        let four = match self {
            Self::Eye => vector(moment.view.eye, 1.0),
            Self::Zoom => [moment.view.zoom.into(); 4],
            Self::Iteration => [moment.iteration.into(); 4],
            _ => self.plain(&moment.kabe, columns),
        };
        numbers[..4].copy_from_slice(&four);
        numbers
    }

    /// The numbers that come from the packed `struct Kabe`.
    fn plain(self, kabe: &[u8; UNIFORM_SIZE], components: u8) -> [f64; 4] {
        let word = |at: usize| kabe[at..at + 4].try_into().unwrap_or_default();
        let float = |at| f64::from(f32::from_le_bytes(word(at)));
        let [width, height] = [float(0).max(1.0), float(4).max(1.0)];
        match self {
            Self::Number(at) => [float(at); 4],
            Self::Numbers(at) => [0, 4, 8, 12].map(|i| match i {
                // `level`, the last value, has two numbers.
                _ if at + i + 4 > UNIFORM_SIZE => 0.0,
                _ => float(at + i),
            }),
            Self::Frame => [f64::from(u32::from_le_bytes(word(24))); 4],
            Self::Resolution if components == 3 => [width, height, 1.0, 0.0],
            Self::Resolution => [width, height, 1.0 / width, 1.0 / height],
            Self::TexelSize => [1.0 / width, 1.0 / height, width, height],
            Self::Mouse => [float(8) / width, float(12) / height, 0.0, 0.0],
            _ => [0.0; 4],
        }
    }
}

/// Writes one number at `offset` as the type of its member.
fn put(bytes: &mut [u8], offset: usize, scalar: ScalarType, number: f64) {
    let raw = match scalar {
        ScalarType::Float => (number as f32).to_le_bytes(),
        ScalarType::Int => (number as i32).to_le_bytes(),
        ScalarType::Uint => (number as u32).to_le_bytes(),
        ScalarType::Bool => u32::from(number != 0.0).to_le_bytes(),
    };
    if let Some(place) = bytes.get_mut(offset..offset + 4) {
        place.copy_from_slice(&raw);
    }
}

/// Writes the values of one step into the bytes of a constant buffer.
pub(crate) fn fill(bytes: &mut [u8], slots: &[Slot], moment: &Moment) {
    for slot in slots {
        let numbers = slot.live.numbers(moment, slot.columns);
        let count = usize::from(slot.rows) * usize::from(slot.columns);
        for (i, number) in numbers[..count].iter().enumerate() {
            let place = [i / usize::from(slot.columns), i % usize::from(slot.columns)];
            let [row, column] = [0, 1].map(|side| place[side] * slot.strides[side] as usize);
            put(
                bytes,
                slot.offset as usize + row + column,
                slot.scalar,
                *number,
            );
        }
    }
}

pub(crate) fn error(message: String) -> ShaderError {
    ShaderError {
        line: None,
        column: None,
        message,
    }
}

/// The numbers of a `[define]` value for a member with `components`.
fn numbers(name: &str, text: &str, components: u8) -> Result<Vec<f64>, ShaderError> {
    let number = |part: &str| match part.trim() {
        "true" => 1.0,
        "false" => 0.0,
        part => part.parse().unwrap_or_default(),
    };
    let mut numbers: Vec<f64> = text.split(',').map(number).collect();
    // A colour for a member that has an alpha value too.
    if (numbers.len(), components) == (3, 4) {
        numbers.push(1.0);
    }
    if numbers.len() == usize::from(components) {
        return Ok(numbers);
    }
    Err(error(format!(
        "the value `{name}` of the wallpaper does not fit the shader (it has {} numbers, and \
         the shader wants {components})",
        numbers.len()
    )))
}

/// Collects the first bytes and the live values of one constant buffer.
struct Filler<'a> {
    defines: &'a [(String, String)],
    /// The buffer of a Windows Terminal shader.
    terminal: bool,
    bytes: Vec<u8>,
    slots: Vec<Slot>,
    notes: Vec<String>,
}

impl Filler<'_> {
    fn members(&mut self, members: &[Member], start: u32) -> Result<(), ShaderError> {
        for member in members {
            let (name, offset) = (member.name.as_str(), start + member.offset);
            if let LayoutType::Struct { members, .. } = &member.layout.ty {
                self.members(members, offset)?;
                continue;
            }
            if let LayoutType::Vector { scalar, components } = member.layout.ty {
                let define = self.defines.iter().find(|(define, _)| define == name);
                if let Some((_, text)) = define {
                    let numbers = numbers(name, text, components)?;
                    for (i, number) in numbers.into_iter().enumerate() {
                        put(&mut self.bytes, offset as usize + 4 * i, scalar, number);
                    }
                    continue;
                }
                if let Some(live) = Live::from_name(name) {
                    self.slots.push(Slot {
                        offset,
                        scalar,
                        rows: 1,
                        columns: components,
                        strides: [0, 4],
                        live,
                    });
                    continue;
                }
                if self.terminal {
                    // `Background` stays transparent.
                    let number = f64::from(u8::from(name == "Scale"));
                    put(&mut self.bytes, offset as usize, scalar, number);
                    continue;
                }
            }
            if let LayoutType::Matrix {
                scalar,
                rows,
                columns,
                stride,
                column_major,
            } = member.layout.ty
                && let Some(live) = Live::matrix(name, rows, columns)
            {
                self.slots.push(Slot {
                    offset,
                    scalar,
                    rows,
                    columns,
                    strides: if column_major {
                        [4, stride]
                    } else {
                        [stride, 4]
                    },
                    live,
                });
                continue;
            }
            match &member.default {
                Some(default) => {
                    let place = offset as usize..offset as usize + default.len();
                    if let Some(place) = self.bytes.get_mut(place) {
                        place.copy_from_slice(default);
                    }
                }
                None => self.notes.push(format!(
                    "the value `{name}` of the shader is 0: give it a value in [define] of the \
                     wallpaper, or a default in the shader"
                )),
            }
        }
        Ok(())
    }
}

/// A picture that the shader can sample, in a bind group layout.
pub(crate) const PICTURE: wgpu::BindingType = wgpu::BindingType::Texture {
    sample_type: wgpu::TextureSampleType::Float { filterable: true },
    view_dimension: wgpu::TextureViewDimension::D2,
    multisampled: false,
};

/// The type of a texture or a storage buffer in a bind group layout, and if the shader
/// writes it.
pub(crate) fn binding_type(kind: &BindingKind) -> Option<(wgpu::BindingType, bool)> {
    let view = |dimension| {
        Some(match dimension {
            TextureDimension::D2 => wgpu::TextureViewDimension::D2,
            TextureDimension::D2Array => wgpu::TextureViewDimension::D2Array,
            _ => return None,
        })
    };
    Some(match kind {
        BindingKind::Texture {
            dimension,
            sample_type,
            multisampled: false,
        } => {
            let sample_type = match sample_type {
                SampleType::Float => wgpu::TextureSampleType::Float { filterable: true },
                SampleType::UnfilterableFloat => {
                    wgpu::TextureSampleType::Float { filterable: false }
                }
                SampleType::Sint => wgpu::TextureSampleType::Sint,
                SampleType::Uint => wgpu::TextureSampleType::Uint,
                SampleType::Depth => wgpu::TextureSampleType::Depth,
                _ => return None,
            };
            let ty = wgpu::BindingType::Texture {
                sample_type,
                view_dimension: view(*dimension)?,
                multisampled: false,
            };
            (ty, false)
        }
        BindingKind::StorageTexture {
            dimension,
            format,
            access,
        } => {
            let ty = wgpu::BindingType::StorageTexture {
                access: match access {
                    StorageAccess::Read => wgpu::StorageTextureAccess::ReadOnly,
                    StorageAccess::Write => wgpu::StorageTextureAccess::WriteOnly,
                    StorageAccess::ReadWrite => wgpu::StorageTextureAccess::ReadWrite,
                },
                format: passes::format(format.name())?,
                view_dimension: view(*dimension)?,
            };
            (ty, *access != StorageAccess::Read)
        }
        BindingKind::StorageBuffer {
            writable, stride, ..
        } => {
            let ty = wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage {
                    read_only: !writable,
                },
                has_dynamic_offset: false,
                min_binding_size: NonZeroU64::new(u64::from(*stride)),
            };
            (ty, *writable)
        }
        _ => return None,
    })
}

/// What kabe gives to `binding`, or why it has nothing for it.
fn resource(
    binding: &Binding,
    shader: &Shader<'_>,
    notes: &mut Vec<String>,
) -> Result<Resource, ShaderError> {
    let name = match binding.array_index {
        Some(index) => &format!("{}[{index}]", binding.name),
        None => &binding.name,
    };
    let (defines, passes) = (shader.source.defines, shader.source.passes);
    if let Some(item) = passes
        .item(name, &binding.kind, shader.bind)
        .map_err(error)?
    {
        return Ok(item);
    }
    match &binding.kind {
        BindingKind::UniformBuffer { size, members } => {
            let mut filler = Filler {
                defines,
                terminal: name == "PixelShaderSettings",
                bytes: vec![0; *size as usize],
                slots: Vec::new(),
                notes: Vec::new(),
            };
            filler.members(members, 0)?;
            notes.append(&mut filler.notes);
            Ok(Resource::Buffer(filler.bytes, filler.slots))
        }
        BindingKind::Texture {
            dimension: TextureDimension::D2,
            multisampled: false,
            ..
        } if name == "kabe_audio_texture" => Ok(Resource::Sound),
        // The text of a terminal. A wallpaper has none.
        BindingKind::Texture {
            dimension: TextureDimension::D2,
            multisampled: false,
            ..
        } if name == "shaderTexture" => Ok(Resource::Blank),
        BindingKind::Sampler { sampler_type } => {
            let mut sampler = passes.sampler(name);
            sampler.nearest |= *sampler_type == SamplerType::NonFiltering;
            Ok(Resource::Sampler(
                sampler,
                *sampler_type == SamplerType::Comparison,
            ))
        }
        BindingKind::Texture { .. } => Err(error(format!(
            "kabe has no picture for the texture `{name}`: a shader gets a [texture] of \
             {}, and the sound as `kabe_audio_texture`",
            crate::manifest::FILE
        ))),
        _ => Err(error(format!(
            "kabe has nothing for `{name}`: no [texture] and no [buffer] of {} has this name",
            crate::manifest::FILE
        ))),
    }
}

/// What kabe gives to each resource of a translated shader, by its binding.
pub(crate) fn resources(
    output: &wgslift::Output,
    shader: &Shader<'_>,
    notes: &mut Vec<String>,
) -> Result<Vec<(u32, Resource)>, ShaderError> {
    let bindings = output.reflection.bindings.iter();
    bindings
        .map(|binding| Ok((binding.binding, resource(binding, shader, notes)?)))
        .collect()
}

/// The value of an input `TEXCOORD0` with the WGSL type `ty`, from the position `uv`.
pub(crate) fn texcoord(semantic: &str, ty: &str) -> Option<&'static str> {
    let names = ["TEXCOORD", "TEXCOORD0"];
    if !names.iter().any(|name| semantic.eq_ignore_ascii_case(name)) {
        return None;
    }
    Some(match ty {
        "vec2<f32>" => "uv",
        "vec3<f32>" => "vec3<f32>(uv, 0.0)",
        "vec4<f32>" => "vec4<f32>(uv, 0.0, 1.0)",
        _ => return None,
    })
}

/// The value for one input of the entry point, at the point `at` with the position `uv` in
/// the picture.
fn input(
    binding: Option<&naga::Binding>,
    reflection: &wgslift::Reflection,
) -> Result<String, ShaderError> {
    let location = match binding {
        Some(naga::Binding::BuiltIn(BuiltIn::Position { .. })) => {
            return Ok("vec4<f32>(at, 0.0, 1.0)".to_string());
        }
        Some(naga::Binding::BuiltIn(BuiltIn::FrontFacing)) => return Ok("true".to_string()),
        Some(naga::Binding::Location { location, .. }) => Some(*location),
        _ => None,
    };
    let mut inputs = reflection.inputs.iter();
    let input = inputs.find(|input| location.is_some() && input.location == location);
    let semantic = input.map_or("", |input| input.semantic.as_str());
    let value = input.and_then(|input| texcoord(semantic, &input.wgsl_type));
    value.map(str::to_string).ok_or_else(|| {
        error(format!(
            "kabe has no value for the input `{semantic}` of `main`: a wallpaper gets \
             SV_Position, and TEXCOORD0 from 0 to 1"
        ))
    })
}

/// The WGSL function `main_image` that calls the entry point of `output`.
fn main_image(output: &wgslift::Output) -> Result<String, ShaderError> {
    let module = naga::front::wgsl::parse_str(&output.wgsl).map_err(|e| broken(e.message()))?;
    let entry = module.entry_points.first();
    let entry = entry.ok_or_else(|| broken("no entry point"))?;
    let mut arguments = Vec::new();
    for argument in &entry.function.arguments {
        let ty = &module.types[argument.ty];
        let naga::TypeInner::Struct { members, .. } = &ty.inner else {
            arguments.push(input(argument.binding.as_ref(), &output.reflection)?);
            continue;
        };
        let values: Result<Vec<_>, _> = members
            .iter()
            .map(|member| input(member.binding.as_ref(), &output.reflection))
            .collect();
        let name = ty.name.as_deref().unwrap_or_default();
        arguments.push(format!("{name}({})", values?.join(", ")));
    }
    // The first colour target.
    let colour = entry.function.result.as_ref().and_then(|result| {
        let naga::TypeInner::Struct { members, .. } = &module.types[result.ty].inner else {
            return None;
        };
        let target = |member: &&naga::StructMember| {
            let binding = member.binding.as_ref();
            matches!(binding, Some(naga::Binding::Location { location: 0, .. }))
                && matches!(
                    module.types[member.ty].inner,
                    naga::TypeInner::Vector {
                        size: naga::VectorSize::Quad,
                        scalar: naga::Scalar::F32,
                    }
                )
        };
        members.iter().find(target)?.name.as_deref()
    });
    let colour = colour.ok_or_else(|| error(format!("expected `{SIGNATURE}`")))?;
    // Direct3D shows the picture opaque, whatever its alpha value is.
    Ok(format!(
        "fn main_image(at: vec2<f32>) -> vec4<f32> {{
    let uv = at / kabe.resolution;
    return vec4<f32>({}({}).{colour}.rgb, 1.0);
}}
",
        output.reflection.entry_point,
        arguments.join(", ")
    ))
}

fn broken(detail: &str) -> ShaderError {
    error(format!(
        "wgslift made WGSL that does not compile, which is a fault of wgslift ({detail})"
    ))
}

/// The first error of a translation, with its place in the shader.
fn failure(failed: &wgslift::Failed) -> ShaderError {
    let mut errors = failed.diagnostics.iter();
    let first = errors.find(|diagnostic| diagnostic.severity == Severity::Error);
    let Some(first) = first else {
        return error(failed.to_string());
    };
    if first.message.starts_with("there is no entry point") {
        return error(format!("expected `{SIGNATURE}` ({})", first.message));
    }
    let file = failed.files.get(first.span.file);
    let place = file.map(|file| file.line_column(first.span.start));
    let error = ShaderError {
        line: place.map(|(line, _)| line as u32),
        column: place.map(|(_, column)| column as u32),
        message: first.message.clone(),
    };
    match file.map(|file| file.name.as_str()) {
        Some(name) if name != MAIN => error.of(name),
        _ => error,
    }
}

/// The files that an `#include` can name.
struct Files<'a>(&'a BTreeMap<String, String>);

impl IncludeResolver for Files<'_> {
    fn resolve(&mut self, path: &str, _: bool, _: &str) -> Result<(String, String), String> {
        let text = self.0.get(path).cloned();
        text.map(|text| (path.to_string(), text))
            .ok_or_else(|| format!("cannot open `{path}` in the folder of the wallpaper"))
    }
}

/// One shader to translate.
pub(crate) struct Shader<'a> {
    /// The text, and what the wallpaper has for it.
    pub source: Source<'a>,
    pub kind: wgslift::Stage,
    pub entry: &'a str,
    /// The names that it has for textures and buffers.
    pub bind: &'a BTreeMap<String, String>,
    /// The bind group of its resources.
    pub group: u32,
}

/// Translates one shader. `locations` are the outputs of the shader before it.
pub(crate) fn output(
    shader: &Shader<'_>,
    locations: Vec<(String, u32)>,
) -> Result<wgslift::Output, ShaderError> {
    let work = || {
        let mut files = Files(&shader.source.passes.files);
        let options = wgslift::Options {
            stage: shader.kind,
            entry_point: shader.entry.to_string(),
            target: wgslift::Target::Naga,
            group: shader.group,
            includes: Some(&mut files),
            locations,
            texture_formats: shader.source.passes.formats(shader.bind),
            ..Default::default()
        };
        wgslift::translate(MAIN, shader.source.text, options)
    };
    // Deep expressions need more stack than the main thread of a Windows program has.
    let output = std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(64 << 20);
        let thread = thread
            .spawn_scoped(scope, work)
            .map_err(|e| e.to_string())?;
        thread.join().map_err(|_| "wgslift failed".to_string())
    });
    let output = output.map_err(error)?.map_err(|failed| failure(&failed))?;
    if let Some(feature) = output.reflection.features.first() {
        return Err(error(format!(
            "kabe does not turn on the feature `{}` that this shader needs",
            feature.name()
        )));
    }
    Ok(output)
}

/// Translates an HLSL shader to WGSL that defines `main_image`, as a WGSL wallpaper does.
pub(crate) fn translate(source: Source<'_>) -> Result<Module, ShaderError> {
    let shader = Shader {
        source,
        kind: wgslift::Stage::Fragment,
        entry: "main",
        bind: &source.passes.bind,
        group: GROUP,
    };
    let output = output(&shader, Vec::new())?;
    let mut notes = Vec::new();
    let resources = resources(&output, &shader, &mut notes)?;
    // The entry point of kabe calls the one of the shader, once for each point in a pixel.
    let main_image = main_image(&output)?;
    let shader = output.wgsl.replacen("@fragment\n", "", 1);
    Ok(Module {
        wgsl: format!("{shader}{KABE}{main_image}"),
        resources,
        notes,
    })
}

/// Checks the WGSL that kabe made from an HLSL shader.
pub(crate) fn check(wgsl: &str) -> Result<(), ShaderError> {
    let module = naga::front::wgsl::parse_str(wgsl).map_err(|e| broken(e.message()))?;
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    );
    let checked = validator.validate(&module);
    checked.map(|_| ()).map_err(|e| broken(&e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shader::{Uniforms, pack_uniforms, validate};

    /// A picture of 200x100, with the pointer at a quarter of each side.
    fn moment() -> Moment {
        let uniforms = Uniforms {
            resolution: [200.0, 100.0],
            mouse: [50.0, 25.0],
            time: 1.5,
            delta: 0.25,
            frame: 7,
            date: [2026.0, 12.0, 23.0, 60.0],
        };
        let audio = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
        Moment {
            kabe: pack_uniforms(&uniforms, [0.0; 4], [0.0; 4], audio),
            view: View {
                eye: [1.0, 2.0, 3.0],
                basis: [[4.0, 5.0, 6.0], [7.0, 8.0, 9.0], [10.0, 11.0, 12.0]],
                zoom: 0.5,
            },
            iteration: 3,
        }
    }

    /// The 32-bit words of each constant buffer in a frame.
    fn words(source: Source<'_>) -> Vec<Vec<[u8; 4]>> {
        let module = translate(source).unwrap_or_else(|e| panic!("{e}"));
        let mut buffers = Vec::new();
        for (_, resource) in module.resources {
            if let Resource::Buffer(mut bytes, slots) = resource {
                fill(&mut bytes, &slots, &moment());
                buffers.push(bytes.as_chunks::<4>().0.to_vec());
            }
        }
        buffers
    }

    #[test]
    fn a_constant_buffer_gets_the_values_by_the_names_of_its_members() {
        let source = Source::hlsl(
            "cbuffer Frame { float2 resolution; float g_Time; uint frameIndex; float4 iMouse; };
struct Sound { float2 kabe_level; bool mouseDown; };
cbuffer More { Sound sound; float weight = 0.75; };
float4 main(float4 p : SV_Position) : SV_Target {
    return float4(resolution, g_Time, frameIndex) + iMouse + sound.kabe_level.x * weight;
}",
        );
        let float = f32::to_le_bytes;
        assert_eq!(
            words(source),
            [
                vec![
                    float(200.0),
                    float(100.0),
                    float(1.5),
                    7_u32.to_le_bytes(),
                    float(0.25),
                    float(0.25),
                    float(0.0),
                    float(0.0),
                ],
                vec![float(9.0), float(10.0), [0; 4], float(0.75)],
            ]
        );
    }

    #[test]
    fn a_matrix_gets_the_camera_in_its_own_order() {
        let source = Source::hlsl(
            "cbuffer Frame { row_major float3x3 camera; float3x3 viewBasis; float3 eye; float zoom;
    uint iteration; };
float4 main(float4 p : SV_Position) : SV_Target {
    return float4(mul(camera, eye) + mul(viewBasis, eye), zoom + iteration);
}",
        );
        let numbers = |list: &[f32]| list.iter().map(|n| n.to_le_bytes()).collect::<Vec<_>>();
        let words = &words(source)[0];
        // A row and a column of three numbers take four words each.
        assert_eq!(words[0..3], numbers(&[4.0, 5.0, 6.0]));
        assert_eq!(words[4..7], numbers(&[7.0, 8.0, 9.0]));
        assert_eq!(words[12..15], numbers(&[4.0, 7.0, 10.0]));
        let end = words.len();
        let eye = words
            .windows(4)
            .position(|w| w == numbers(&[1.0, 2.0, 3.0, 0.5]));
        assert!(eye.is_some_and(|at| at + 4 < end), "{words:?}");
        assert!(words.contains(&3_u32.to_le_bytes()));
    }

    #[test]
    fn a_value_of_the_wallpaper_wins_and_a_missing_one_gives_a_note() {
        let text = "float speed = 1; float4 tint; float gloss;
float4 main(float4 p : SV_Position) : SV_Target { return tint * speed + gloss; }";
        let defines = [
            ("speed".to_string(), "6.0".to_string()),
            ("tint".to_string(), "0.5, 0.25, 0.0".to_string()),
        ];
        let source = Source {
            defines: &defines,
            ..Source::hlsl(text)
        };
        let buffer = &words(source)[0];
        let float = f32::to_le_bytes;
        assert_eq!(buffer[0], float(6.0));
        assert_eq!(buffer[4..8], [0.5, 0.25, 0.0, 1.0].map(float));
        let notes = translate(source).unwrap_or_else(|e| panic!("{e}")).notes;
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("`gloss`"), "{notes:?}");
        // A colour does not fit one number.
        let wrong = [("speed".to_string(), "0.5, 0.25, 0.0".to_string())];
        let source = Source {
            defines: &wrong,
            ..Source::hlsl(text)
        };
        let message = validate(source).unwrap_err().message;
        assert!(message.contains("the value `speed`"), "{message}");
    }

    #[test]
    fn each_form_of_the_entry_point_is_valid() {
        let bodies = [
            "float4 main(float4 p : SV_Position) : SV_Target { return p; }",
            "float4 main(float2 uv : TEXCOORD) : SV_Target0 { return uv.xyxy; }",
            "float3 main(float4 p : SV_POSITION, float4 uv : TEXCOORD0) : SV_Target { return uv.xyz; }",
            "struct V { float4 p : SV_Position; float2 uv : TEXCOORD0; };
float4 main(V v) : SV_Target { return v.p + v.uv.xyxy; }",
            "void main(float4 p : SV_Position, out float4 c : SV_Target) { c = p; }",
            "float4 main() : SV_Target { return 1; }",
        ];
        for text in bodies {
            validate(Source::hlsl(text)).unwrap_or_else(|e| panic!("{text}: {e}"));
        }
    }

    #[test]
    fn a_windows_terminal_shader_is_valid() {
        let text = "Texture2D shaderTexture;
SamplerState samplerState;
cbuffer PixelShaderSettings { float Time; float Scale; float2 Resolution; float4 Background; };
float4 main(float4 pos : SV_POSITION, float2 tex : TEXCOORD) : SV_TARGET {
    float4 text = shaderTexture.Sample(samplerState, tex);
    return lerp(float4(tex, sin(Time) * Scale, 1) + Background / Resolution.x, text, text.a);
}";
        let source = Source::hlsl(text);
        validate(source).unwrap_or_else(|e| panic!("{e}"));
        let module = translate(source).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(module.notes, [""; 0]);
        let resources: Vec<_> = module.resources.iter().map(|(_, r)| r).collect();
        assert!(resources.contains(&&Resource::Blank), "{resources:?}");
        let sampler = Resource::Sampler(Sampler::default(), false);
        assert!(resources.contains(&&sampler), "{resources:?}");
        assert_eq!(words(source)[0][1], 1.0_f32.to_le_bytes());
    }

    #[test]
    fn an_error_has_its_line_or_says_what_kabe_does_not_have() {
        let head = "float4 main(float4 p : SV_Position) : SV_Target";
        let missing = format!("\n{head} {{\n    return colour;\n}}");
        let error = validate(Source::hlsl(&missing)).unwrap_err();
        assert_eq!((error.line, error.column), (Some(3), Some(12)), "{error}");
        let texture = format!("Texture2D picture;\n{head} {{ return picture[uint2(p.xy)]; }}");
        let cases = [
            ("float4 image(float2 p) { return 0; }", SIGNATURE),
            (texture.as_str(), "no picture for the texture `picture`"),
            (
                "float4 main(float3 n : NORMAL) : SV_Target { return n.xyzz; }",
                "no value for the input `NORMAL",
            ),
            (
                "uint4 main() : SV_Target { return 1; }",
                "expected `float4 main",
            ),
        ];
        for (text, part) in cases {
            let error = validate(Source::hlsl(text)).unwrap_err();
            assert_eq!(error.line, None, "{text}: {error}");
            assert!(error.message.contains(part), "{text}: {error}");
        }
    }
}
