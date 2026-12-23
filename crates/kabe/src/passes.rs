//! The passes of a wallpaper: the shaders that run before the shader of its picture, and the
//! textures and buffers between them.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::Path;

use serde::Deserialize;
use wgpu::TextureFormat as Format;
use wgslift::reflection::{BindingKind, IoBinding, TextureFormat};

use crate::hlsl::{self, GROUP, Resource};
use crate::shader::{self, Goal, Language, ShaderError, Source};

/// The most mip levels of a texture.
const MAX_MIPS: u32 = 14;
/// The most runs of a pass in a frame, or in each step.
const MAX_REPEAT: u32 = 256;

/// What a wallpaper has besides the shader of its picture.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Passes {
    /// The passes of a frame, in their order.
    pub list: Vec<Pass>,
    /// The textures that the shaders share, by name.
    pub textures: BTreeMap<String, Texture>,
    /// The buffers that the shaders share, by name.
    pub buffers: BTreeMap<String, Buffer>,
    /// How the samplers read, by their names in the shaders.
    pub samplers: BTreeMap<String, Sampler>,
    /// Where the picture is seen from.
    pub camera: Camera,
    /// The names that the shader of the picture has for textures and buffers.
    pub bind: BTreeMap<String, String>,
    /// The file that goes before the text of each GLSL shader.
    pub common: Option<String>,
    /// The text of each file that a pass or an `#include` names.
    pub files: BTreeMap<String, String>,
}

/// What a wallpaper with only one shader has.
pub(crate) static NONE: Passes = Passes {
    list: Vec::new(),
    textures: BTreeMap::new(),
    buffers: BTreeMap::new(),
    samplers: BTreeMap::new(),
    camera: Camera::DEFAULT,
    bind: BTreeMap::new(),
    common: None,
    files: BTreeMap::new(),
};

/// A table `[[pass]]`: a shader that runs before the shader of the picture.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pass {
    /// The shader file.
    pub file: String,
    /// The entry point of a compute shader.
    pub compute: Option<String>,
    /// The entry point of a vertex shader. Without one the pass covers its whole target.
    pub vertex: Option<String>,
    /// The entry point of a pixel shader, `main` by default.
    pub pixel: Option<String>,
    /// The texture that the pixel shader draws: `name`, or `name.mip` with `mips`.
    pub to: Option<String>,
    /// The names that the shader has for textures and buffers: `name`, `name.previous`,
    /// `name.mip`, `name.above` or `name.below`.
    #[serde(default)]
    pub bind: BTreeMap<String, String>,
    /// It runs only when what it writes is new: at the start and after a change of the size.
    #[serde(default)]
    pub once: bool,
    /// It runs in steps of 1/60 second, whatever the frame rate is.
    #[serde(default)]
    pub simulate: bool,
    /// How often it runs in a frame, or in each step.
    pub repeat: Option<NonZeroU32>,
    /// It runs for each smaller mip level of this texture, or from the smallest to the
    /// largest with `name.reverse`.
    pub mips: Option<String>,
    /// The threads of a compute shader. By default one for each texel or element that it writes.
    pub threads: Option<[u32; 3]>,
    /// How the picture mixes with what the target has.
    pub blend: Option<Blend>,
    /// The depth texture.
    pub depth: Option<String>,
    /// What the vertex shader draws.
    pub draw: Option<Draw>,
}

/// How a pass mixes with its target.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Blend {
    /// The sum.
    Add,
    /// The alpha value of the pass says how much of the target it covers.
    Alpha,
}

/// The vertices of a pass with a vertex shader.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draw {
    /// The number of vertices.
    pub vertices: u32,
    /// The number of copies: a number, or the name of a buffer for one of each element.
    #[serde(default = "Count::one")]
    pub instances: Count,
    /// What the vertices make.
    #[serde(default)]
    pub topology: Topology,
}

/// A number, or the number of elements of a buffer.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged, expecting = "a number or the name of a buffer")]
pub enum Count {
    /// The number.
    Number(u32),
    /// The name of the buffer.
    Of(String),
}

impl Count {
    fn one() -> Self {
        Self::Number(1)
    }
}

/// What the vertices of a pass make.
#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Topology {
    /// Three vertices for each triangle.
    #[default]
    TriangleList,
    /// Each vertex makes a triangle with the two before it.
    TriangleStrip,
    /// Two vertices for each line.
    LineList,
    /// One pixel for each vertex.
    PointList,
}

/// A table `[texture.NAME]`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Texture {
    /// The WebGPU name of the format, `rgba16float` by default.
    #[serde(default = "Texture::format")]
    pub format: String,
    /// The width and the height, and the number of layers of an array. Without it the texture
    /// has the size of the picture.
    pub size: Option<Vec<u32>>,
    /// The size as a part of the picture, in place of `size`.
    pub scale: Option<f32>,
    /// The number of mip levels.
    #[serde(default = "Texture::mips")]
    pub mips: u32,
}

impl Texture {
    fn format() -> String {
        "rgba16float".to_string()
    }

    fn mips() -> u32 {
        1
    }

    /// It holds the depth of a pass, not a picture.
    pub(crate) fn is_depth(&self) -> bool {
        self.format == "depth32float"
    }
}

/// The texture format with this WebGPU name.
pub(crate) fn format(name: &str) -> Option<Format> {
    Some(match name {
        "r8unorm" => Format::R8Unorm,
        "rg8unorm" => Format::Rg8Unorm,
        "rgba8unorm" => Format::Rgba8Unorm,
        "rgba8uint" => Format::Rgba8Uint,
        "rgba8sint" => Format::Rgba8Sint,
        "rgb10a2unorm" => Format::Rgb10a2Unorm,
        "rg11b10ufloat" => Format::Rg11b10Ufloat,
        "r16float" => Format::R16Float,
        "rg16float" => Format::Rg16Float,
        "rgba16float" => Format::Rgba16Float,
        "rgba16uint" => Format::Rgba16Uint,
        "rgba16sint" => Format::Rgba16Sint,
        "r32float" => Format::R32Float,
        "r32uint" => Format::R32Uint,
        "r32sint" => Format::R32Sint,
        "rg32float" => Format::Rg32Float,
        "rg32uint" => Format::Rg32Uint,
        "rg32sint" => Format::Rg32Sint,
        "rgba32float" => Format::Rgba32Float,
        "rgba32uint" => Format::Rgba32Uint,
        "rgba32sint" => Format::Rgba32Sint,
        "depth32float" => Format::Depth32Float,
        _ => return None,
    })
}

/// A table `[buffer.NAME]`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Buffer {
    /// The number of elements. The shaders say how large one is.
    pub count: NonZeroU32,
}

/// A table `[sampler.NAME]`: what a name such as `pointWrap` cannot say.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Sampler {
    /// It takes the nearest texel and does not mix.
    pub nearest: bool,
    /// What it reads outside of the texture, across and down.
    pub address: [Address; 2],
    /// The most samples for a surface that is seen from the side.
    pub anisotropy: u16,
}

impl Default for Sampler {
    fn default() -> Self {
        Self::by_name("")
    }
}

/// What a sampler reads outside of its texture.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Address {
    /// The texel at the edge.
    Clamp,
    /// The texture again.
    Repeat,
    /// The texture again, turned at each edge.
    Mirror,
}

impl Sampler {
    /// The sampler that a name such as `linearClamp` or `pointWrap` says.
    pub(crate) fn by_name(name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        let has = |words: [&str; 2]| words.iter().any(|word| name.contains(word));
        let address = if name.contains("mirror") {
            Address::Mirror
        } else if has(["wrap", "repeat"]) {
            Address::Repeat
        } else {
            Address::Clamp
        };
        Self {
            nearest: has(["point", "nearest"]),
            address: [address; 2],
            anisotropy: 1,
        }
    }
}

/// The table `[camera]`: a point that looks at a target, or that stands at `eye`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Camera {
    /// The angles up and around in degrees, and the distance from the target.
    pub start: [f32; 3],
    /// What it looks at.
    pub target: [f32; 3],
    /// A fixed place, in place of the target.
    pub eye: Option<[f32; 3]>,
    /// How far it leans to the side, in degrees.
    pub roll: f32,
    /// The angle of view across the picture, in degrees.
    pub fov: f32,
    /// The slow movement.
    pub drift: Option<Drift>,
}

/// How far a camera swings from its start.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drift {
    /// Up and down, in degrees.
    #[serde(default)]
    pub pitch: f32,
    /// To the sides, in degrees.
    #[serde(default)]
    pub yaw: f32,
    /// The time of one swing.
    pub seconds: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// What a shader reads of the camera at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct View {
    pub eye: [f32; 3],
    /// The directions right, up and forward.
    pub basis: [[f32; 3]; 3],
    /// The tangent of half the angle of view.
    pub zoom: f32,
}

impl Camera {
    const DEFAULT: Self = Self {
        start: [18.0, 28.0, 4.2],
        target: [0.0; 3],
        eye: None,
        roll: 0.0,
        fov: 40.0,
        drift: None,
    };

    /// The view at `time` seconds. y is up and z goes into the picture, as in Direct3D.
    pub(crate) fn view(&self, time: f32) -> View {
        let [mut pitch, mut yaw, distance] = self.start;
        if let Some(drift) = self.drift {
            // Whole numbers of swings in the hour, so the start of a new hour is no jump.
            let hour = shader::TIME_PERIOD_SECS as f32;
            let turn = std::f32::consts::TAU * time / hour;
            let swings = (hour / drift.seconds).round().max(1.0);
            pitch += drift.pitch * (turn * (swings * 0.71).round().max(1.0) + 1.0).sin();
            yaw += drift.yaw * (turn * swings).sin();
        }
        let ((sp, cp), (sy, cy)) = (pitch.to_radians().sin_cos(), yaw.to_radians().sin_cos());
        let forward = [cp * sy, -sp, cp * cy];
        let (side, top) = ([cy, 0.0, -sy], [sp * sy, cp, sp * cy]);
        let (s, c) = self.roll.to_radians().sin_cos();
        let mix = |a: f32, b: f32| std::array::from_fn(|i| side[i] * a + top[i] * b);
        let away = |i: usize| self.target[i] - forward[i] * distance;
        View {
            eye: self.eye.unwrap_or_else(|| std::array::from_fn(away)),
            basis: [mix(c, s), mix(-s, c), forward],
            zoom: (self.fov.to_radians() / 2.0).tan(),
        }
    }
}

/// Which part of a texture or a buffer a shader uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    All,
    /// What it had before the pass that writes it now.
    Previous,
    /// The mip level of the step.
    Mip,
    /// The next larger level.
    Above,
    /// The next smaller level.
    Below,
}

/// Splits `name.part`.
pub(crate) fn refer(text: &str) -> Result<(&str, Part), String> {
    let (name, part) = text.split_once('.').unwrap_or((text, ""));
    let part = match part {
        "" if name == text => Part::All,
        "previous" => Part::Previous,
        "mip" => Part::Mip,
        "above" => Part::Above,
        "below" => Part::Below,
        _ => {
            return Err(format!(
                "`{text}`: after the point comes previous, mip, above or below"
            ));
        }
    };
    Ok((name, part))
}

/// The texture of the key `mips`, and if its levels go from the smallest to the largest.
pub(crate) fn chain(text: &str) -> (&str, bool) {
    match text.strip_suffix(".reverse") {
        Some(name) => (name, true),
        None => (text, false),
    }
}

impl Passes {
    /// Refuses a name that nothing has and a value that cannot be.
    pub(crate) fn check(&self) -> Result<(), String> {
        for (name, texture) in &self.textures {
            let wrong = |what: &str| Err(format!("[texture.{name}]: {what}"));
            if format(&texture.format).is_none() {
                return wrong(&format!(
                    "`{}` is no format, such as rgba16float",
                    texture.format
                ));
            }
            let sides = texture.size.as_deref();
            if sides.is_some_and(|size| !(1..=3).contains(&size.len()) || size.contains(&0)) {
                return wrong("`size` is the width, the height and the number of layers");
            }
            if sides.is_some() && texture.scale.is_some() {
                return wrong("it has `size` or `scale`, not both");
            }
            if texture
                .scale
                .is_some_and(|scale| !(0.01..=1.0).contains(&scale))
            {
                return wrong("`scale` is from 0.01 to 1");
            }
            if !(1..=MAX_MIPS).contains(&texture.mips) {
                return wrong(&format!("`mips` is from 1 to {MAX_MIPS}"));
            }
        }
        if let Some(name) = self.buffers.keys().find(|n| self.textures.contains_key(*n)) {
            return Err(format!("`{name}` is a texture and a buffer"));
        }
        let texture = |key: &str, name: &str| match self.textures.get(name) {
            Some(texture) => Ok(texture),
            None => Err(format!("`{key}` names `{name}`, and no [texture] has it")),
        };
        let bound = |bind: &BTreeMap<String, String>, mips: bool| {
            for (key, value) in bind {
                let (name, part) = refer(value)?;
                if matches!(part, Part::Above | Part::Below) && !mips {
                    return Err(format!("`{value}` needs the key `mips`"));
                }
                if !self.buffers.contains_key(name) {
                    texture(key, name)?;
                } else if !matches!(part, Part::All | Part::Previous) {
                    return Err(format!("`{key}`: the buffer `{name}` has no mip levels"));
                }
            }
            Ok(())
        };
        bound(&self.bind, false)?;
        for pass in &self.list {
            let checked = (|| {
                bound(&pass.bind, pass.mips.is_some())?;
                if let Some(to) = &pass.to {
                    texture("to", refer(to)?.0)?;
                }
                if let Some(mips) = &pass.mips {
                    texture("mips", chain(mips).0)?;
                }
                if let Some(depth) = &pass.depth
                    && !texture("depth", depth)?.is_depth()
                {
                    return Err(format!("`{depth}` has not the format depth32float"));
                }
                if let Some(Draw {
                    instances: Count::Of(name),
                    ..
                }) = &pass.draw
                    && !self.buffers.contains_key(name)
                {
                    return Err(format!(
                        "`instances` names `{name}`, and no [buffer] has it"
                    ));
                }
                if pass.compute.is_some() {
                    if pass.vertex.is_some() || pass.pixel.is_some() || pass.to.is_some() {
                        return Err("a compute shader has no `pixel`, `vertex` or `to`".to_string());
                    }
                } else if pass.to.is_none() {
                    return Err("`to` must name the texture that the pass draws".to_string());
                }
                if pass.repeat.is_some_and(|repeat| repeat.get() > MAX_REPEAT) {
                    return Err(format!("`repeat` is from 1 to {MAX_REPEAT}"));
                }
                if pass.vertex.is_some() != pass.draw.is_some() {
                    return Err("`vertex` and `draw` belong together".to_string());
                }
                Ok(())
            })();
            checked.map_err(|e: String| format!("[[pass]] of {}: {e}", pass.file))?;
        }
        if self.camera.drift.is_some_and(|drift| drift.seconds <= 0.0) {
            return Err("[camera]: `seconds` of the drift is above 0".to_string());
        }
        Ok(())
    }

    /// Reads the files of the passes from `folder`, with those that `picture`, the shader of
    /// the picture, and they include.
    ///
    /// # Errors
    ///
    /// Says which file of a pass it cannot read.
    pub fn read(&mut self, folder: &Path, picture: &str) -> Result<(), String> {
        let named = self.list.iter().map(|pass| &pass.file).chain(&self.common);
        for name in named.cloned().collect::<Vec<_>>() {
            if !self.files.contains_key(&name) {
                let text = file(folder, &name).map_err(|e| format!("cannot read {name}: {e}"))?;
                self.include(folder, &text);
                self.files.insert(name, text);
            }
        }
        self.include(folder, picture);
        Ok(())
    }

    /// Reads the files that `text` includes. A file that is not there is no error yet: a
    /// line of the preprocessor can leave the `#include` out.
    fn include(&mut self, folder: &Path, text: &str) {
        for line in text.lines() {
            let Some(name) = line.trim_start().strip_prefix('#') else {
                continue;
            };
            let Some(name) = name.trim_start().strip_prefix("include") else {
                continue;
            };
            let name = name.trim_start().strip_prefix(['"', '<']);
            let Some((name, _)) = name.and_then(|name| name.split_once(['"', '>'])) else {
                continue;
            };
            if self.files.contains_key(name) {
                continue;
            }
            if let Ok(text) = file(folder, name) {
                self.files.insert(name.to_string(), text.clone());
                self.include(folder, &text);
            }
        }
    }

    /// The text of the file `common`. Its last line ends before a shader starts.
    pub(crate) fn common(&self) -> String {
        let name = self.common.as_ref();
        name.and_then(|name| self.files.get(name))
            .map_or(String::new(), |text| format!("{text}\n"))
    }

    /// The sampler with this name in a shader.
    pub(crate) fn sampler(&self, name: &str) -> Sampler {
        let given = self.samplers.get(name).cloned();
        given.unwrap_or_else(|| Sampler::by_name(name))
    }
}

/// Reads a file of the wallpaper in `folder`. A copy and a package have no folder in them, so
/// a name has no folder part.
fn file(folder: &Path, name: &str) -> std::io::Result<String> {
    if Path::new(name).file_name() != Some(name.as_ref()) {
        return Err(std::io::Error::other(
            "it must be beside the file wallpaper.toml",
        ));
    }
    std::fs::read_to_string(folder.join(name))
}

/// A pass that is ready for the graphics device.
pub(crate) struct Program {
    /// The file and the entry points.
    pub name: String,
    /// A compute shader, a pixel shader, or a vertex shader and a pixel shader.
    pub stages: Vec<Stage>,
    /// `numthreads` of a compute shader.
    pub workgroup: [u32; 3],
}

/// One shader of a pass.
pub(crate) struct Stage {
    pub kind: wgslift::Stage,
    pub language: Language,
    pub text: String,
    pub entry: String,
    /// What it reads and writes: the group, the binding and what kabe puts there.
    pub resources: Vec<(u32, u32, Resource)>,
}

/// A vertex shader that covers the target, with what the pixel shader reads.
fn cover(inputs: &[IoBinding]) -> Result<String, String> {
    let (mut fields, mut values) = (String::new(), String::new());
    for input in inputs {
        let Some(location) = input.location else {
            continue;
        };
        let (semantic, ty) = (input.semantic.as_str(), input.wgsl_type.as_str());
        let value = hlsl::texcoord(semantic, ty).ok_or_else(|| {
            format!(
                "kabe has no value for the input `{semantic}`: a pass with no vertex shader gets \
                 SV_Position, and TEXCOORD0 from 0 to 1"
            )
        })?;
        let how = input.interpolation.as_ref();
        let how = how.map_or(String::new(), |how| format!("@interpolate({how}) "));
        fields += &format!("    @location({location}) {how}v{location}: {ty},\n");
        values += &format!("    v.v{location} = {value};\n");
    }
    Ok(format!(
        "struct V {{
    @builtin(position) position: vec4<f32>,
{fields}}}
@vertex
fn kabe_cover(@builtin(vertex_index) i: u32) -> V {{
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var v: V;
    v.position = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
{values}    return v;
}}
"
    ))
}

/// Refuses a pass that reads what it writes: the graphics device cannot do both.
fn check_uses(pass: &Pass, stages: &[Stage]) -> Result<(), String> {
    let all = stages.iter().flat_map(|stage| &stage.resources);
    let mut uses: Vec<(&str, Part, bool)> = all
        .filter_map(|(.., resource)| match resource {
            Resource::Item {
                name, part, writes, ..
            } => Some((name.as_str(), *part, *writes)),
            _ => None,
        })
        .collect();
    if let Some(to) = &pass.to {
        let (name, part) = refer(to)?;
        uses.push((name, part, true));
    }
    for (name, part, _) in uses.iter().filter(|(.., writes)| *writes) {
        let apart = |other: Part| match other {
            Part::Previous => *part != Part::Previous,
            Part::Above | Part::Below => *part == Part::Mip && pass.mips.is_some(),
            _ => false,
        };
        let mut reads = uses.iter().filter(|(other, _, w)| !w && other == name);
        if reads.any(|(_, other, _)| !apart(*other)) {
            return Err(format!(
                "it reads and writes `{name}`: bind what it reads to `{name}.previous`"
            ));
        }
    }
    if pass.compute.is_some() && !uses.iter().any(|(.., writes)| *writes) {
        return Err("it writes no texture and no buffer".to_string());
    }
    Ok(())
}

impl Passes {
    /// Translates and checks each pass. `source` is the shader of the picture, with the
    /// values of the wallpaper. The second result has the notes.
    pub(crate) fn build(
        &self,
        source: Source<'_>,
    ) -> Result<(Vec<Program>, Vec<String>), ShaderError> {
        let mut notes = Vec::new();
        let mut programs = Vec::new();
        for pass in &self.list {
            let text = self.files.get(&pass.file).map_or("", |text| text);
            let language = Language::from_path(Path::new(&pass.file));
            let program = match language {
                Some(Language::Glsl) => self.glsl(pass, Source { text, ..source }),
                Some(Language::Hlsl) => self.hlsl(pass, Source { text, ..source }, &mut notes),
                _ => Err(hlsl::error("a pass is a .hlsl or a .glsl file".to_string())),
            };
            let program = program.and_then(|program| {
                check_uses(pass, &program.stages).map_err(hlsl::error)?;
                Ok(program)
            });
            // The line is not one of the shader of the picture.
            programs.push(program.map_err(|e| e.of(&pass.file))?);
        }
        Ok((programs, notes))
    }

    fn glsl(&self, pass: &Pass, source: Source<'_>) -> Result<Program, ShaderError> {
        let source = Source {
            language: Language::Glsl,
            ..source
        };
        if pass.compute.is_some() || pass.vertex.is_some() || pass.pixel.is_some() {
            return Err(hlsl::error(
                "a GLSL pass is `mainImage` and has no entry point".to_string(),
            ));
        }
        shader::check(source, &pass.bind, Goal::Buffer)?;
        let kabe = [
            (0, 0, Resource::Kabe),
            (0, 1, Resource::Sound),
            (0, 2, Resource::Sampler(Sampler::default(), false)),
        ];
        let mut resources = Vec::from(kabe);
        for (binding, resource) in self.channels(&pass.bind)? {
            resources.push((GROUP, binding, resource));
        }
        Ok(Program {
            name: pass.file.clone(),
            stages: vec![Stage {
                kind: wgslift::Stage::Fragment,
                language: Language::Glsl,
                text: shader::text(source, &pass.bind, Goal::Buffer),
                entry: Language::Glsl.fragment_entry().to_string(),
                resources,
            }],
            workgroup: [1; 3],
        })
    }

    /// The textures and samplers of `iChannel0` to `iChannel3`: two bindings for each one.
    pub(crate) fn channels(
        &self,
        bind: &BTreeMap<String, String>,
    ) -> Result<Vec<(u32, Resource)>, ShaderError> {
        let mut resources = Vec::new();
        for (key, value) in bind {
            let channel = shader::CHANNELS.iter().position(|name| name == key);
            let channel = channel.ok_or_else(|| {
                hlsl::error(format!(
                    "a GLSL shader reads iChannel0 to iChannel3, not `{key}`"
                ))
            })? as u32;
            let (name, part) = refer(value).map_err(hlsl::error)?;
            let fits = |texture: &&Texture| {
                let layers = texture.size.as_ref().is_some_and(|size| size.len() > 2);
                !texture.is_depth() && !layers
            };
            if self.textures.get(name).filter(fits).is_none() {
                return Err(hlsl::error(format!(
                    "`{key}` needs a texture with one layer, and `{name}` is none"
                )));
            }
            resources.push((
                2 * channel,
                Resource::Item {
                    ty: hlsl::PICTURE,
                    name: name.to_string(),
                    part,
                    writes: false,
                    stride: 0,
                },
            ));
            resources.push((2 * channel + 1, Resource::Sampler(self.sampler(key), false)));
        }
        Ok(resources)
    }

    fn hlsl(
        &self,
        pass: &Pass,
        source: Source<'_>,
        notes: &mut Vec<String>,
    ) -> Result<Program, ShaderError> {
        let pixel = pass.pixel.as_deref().unwrap_or("main");
        let entries = match (&pass.compute, &pass.vertex) {
            (Some(compute), _) => vec![(wgslift::Stage::Compute, compute.as_str())],
            (None, Some(vertex)) => vec![
                (wgslift::Stage::Vertex, vertex.as_str()),
                (wgslift::Stage::Fragment, pixel),
            ],
            (None, None) => vec![(wgslift::Stage::Fragment, pixel)],
        };
        let mut program = Program {
            name: format!("{} {}", pass.file, entries[0].1),
            stages: Vec::new(),
            workgroup: [1; 3],
        };
        let mut locations = Vec::new();
        for (kind, entry) in entries {
            let group = GROUP + program.stages.len() as u32;
            let shader = hlsl::Shader {
                source,
                kind,
                entry,
                bind: &pass.bind,
                group,
            };
            let output = hlsl::output(&shader, locations)?;
            hlsl::check(&output.wgsl)?;
            let reflection = &output.reflection;
            if kind == wgslift::Stage::Fragment && program.stages.is_empty() {
                program.stages.push(Stage {
                    kind: wgslift::Stage::Vertex,
                    language: Language::Hlsl,
                    text: cover(&reflection.inputs).map_err(hlsl::error)?,
                    entry: "kabe_cover".to_string(),
                    resources: Vec::new(),
                });
            }
            let located = |input: &IoBinding| input.location.is_some();
            if kind == wgslift::Stage::Vertex && reflection.inputs.iter().any(located) {
                return Err(hlsl::error(format!(
                    "`{entry}` reads a vertex buffer, and kabe has none: make each vertex from \
                     SV_VertexID and SV_InstanceID"
                )));
            }
            program.workgroup = reflection.workgroup_size.unwrap_or([1; 3]);
            let resources = hlsl::resources(&output, &shader, notes)?;
            let grouped = resources.into_iter();
            program.stages.push(Stage {
                kind,
                language: Language::Hlsl,
                entry: reflection.entry_point.clone(),
                resources: grouped.map(|(binding, r)| (group, binding, r)).collect(),
                text: output.wgsl,
            });
            let outputs = output.reflection.outputs.into_iter();
            locations = outputs
                .filter_map(|output| Some((output.semantic, output.location?)))
                .collect();
        }
        Ok(program)
    }

    /// What `binding` of a shader is: a texture or a buffer that a pass writes or reads.
    /// `None` when the name is none of the wallpaper.
    pub(crate) fn item(
        &self,
        name: &str,
        kind: &BindingKind,
        bind: &BTreeMap<String, String>,
    ) -> Result<Option<Resource>, String> {
        let text = bind.get(name).map_or(name, |text| text);
        let (item, part) = refer(text)?;
        let (texture, buffer) = (self.textures.get(item), self.buffers.contains_key(item));
        if texture.is_none() && !buffer {
            return Ok(None);
        }
        let (ty, writes) = hlsl::binding_type(kind)
            .ok_or_else(|| format!("kabe cannot give `{item}` to `{name}`"))?;
        let wants_buffer = matches!(ty, wgpu::BindingType::Buffer { .. });
        if wants_buffer != buffer {
            let (is, wants) = match buffer {
                true => ("a buffer", "a texture"),
                false => ("a texture", "a buffer"),
            };
            return Err(format!("`{item}` is {is}, and `{name}` is {wants}"));
        }
        let stride = match kind {
            BindingKind::StorageBuffer { stride, .. } => *stride,
            _ => 0,
        };
        Ok(Some(Resource::Item {
            ty,
            name: item.to_string(),
            part,
            writes,
            stride,
        }))
    }

    /// The format of each texture under the names that a shader with `bind` has for it.
    pub(crate) fn formats(&self, bind: &BTreeMap<String, String>) -> Vec<(String, TextureFormat)> {
        let own = self.textures.keys().map(|name| (name, name.as_str()));
        let bound = bind.iter().filter_map(|(key, value)| {
            let (name, _) = refer(value).ok()?;
            Some((key, name))
        });
        own.chain(bound)
            .filter_map(|(key, name)| {
                let format = TextureFormat::from_name(&self.textures.get(name)?.format)?;
                Some((key.clone(), format))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest;

    fn error(manifest: &str) -> String {
        let text = format!("shader = \"image.hlsl\"\n{manifest}");
        manifest::parse(&text).unwrap_err()
    }

    /// What is wrong with the pass `keys` that has the shader `text`.
    fn build(keys: &str, file: &str, text: &str) -> Result<Vec<Program>, String> {
        let head = "shader = \"image.hlsl\"\n[texture.a]\n[texture.b]\nmips = 4\n";
        let text_of = format!("{head}[[pass]]\nfile = \"{file}\"\n{keys}");
        let mut passes = manifest::parse(&text_of).unwrap().passes();
        passes.files.insert(file.to_string(), text.to_string());
        let source = Source {
            language: Language::Hlsl,
            passes: &passes,
            ..Source::glsl("")
        };
        let built = passes.build(source).map_err(|e| e.to_string());
        built.map(|(programs, _)| programs)
    }

    #[test]
    fn a_manifest_with_a_wrong_name_or_value_says_which_one() {
        let pass = |keys: &str| error(&format!("[texture.a]\n[[pass]]\nfile = \"a.hlsl\"\n{keys}"));
        for (found, words) in [
            (error("[texture.a]\nformat = \"rgb\""), "[texture.a]: `rgb`"),
            (error("[texture.a]\nsize = [4, 0]"), "[texture.a]: `size`"),
            (error("[texture.a]\nmips = 0"), "[texture.a]: `mips`"),
            (error("[texture.a]\nscale = 2.0"), "[texture.a]: `scale`"),
            (
                error("[texture.a]\n[buffer.a]\ncount = 1"),
                "`a` is a texture and a buffer",
            ),
            (error("bind = { x = \"b\" }"), "`x` names `b`"),
            (pass(""), "[[pass]] of a.hlsl: `to`"),
            (pass("to = \"b\""), "`to` names `b`"),
            (pass("to = \"a.next\""), "after the point comes"),
            (
                pass("to = \"a\"\nbind = { x = \"a.above\" }"),
                "needs the key `mips`",
            ),
            (
                pass("to = \"a\"\ncompute = \"main\""),
                "a compute shader has no",
            ),
            (pass("to = \"a\"\nvertex = \"main\""), "`vertex` and `draw`"),
            (pass("to = \"a\"\ndepth = \"a\""), "depth32float"),
            (
                pass("to = \"a\"\nrepeat = 1000"),
                "`repeat` is from 1 to 256",
            ),
        ] {
            assert!(found.contains(words), "{found}");
        }
    }

    #[test]
    fn a_pass_that_reads_what_it_writes_is_refused() {
        let blur = "Texture2D<float4> x;
            float4 main(float4 p : SV_Position) : SV_Target { return x[(uint2)p.xy]; }";
        let same = build("to = \"a\"\nbind = { x = \"a\" }", "a.hlsl", blur);
        let same = same.err().unwrap();
        assert!(
            same.contains("a.hlsl") && same.contains("`a.previous`"),
            "{same}"
        );
        assert!(build("to = \"a\"\nbind = { x = \"a.previous\" }", "a.hlsl", blur).is_ok());
        assert!(build("to = \"a\"\nbind = { x = \"b\" }", "a.hlsl", blur).is_ok());
        let levels = "to = \"b.mip\"\nmips = \"b\"\nbind = { x = \"b.above\" }";
        assert!(build(levels, "a.hlsl", blur).is_ok());
        let idle = "[numthreads(1, 1, 1)] void main() {}";
        let idle = build("compute = \"main\"", "a.hlsl", idle).err().unwrap();
        assert!(idle.contains("writes no texture"), "{idle}");
    }

    #[test]
    fn an_error_names_the_file_and_the_line_of_the_pass() {
        let glsl = "void mainImage(out vec4 c, in vec2 p) {\n    c = nothing;\n}";
        let found = build("to = \"a\"", "a.glsl", glsl).err().unwrap();
        assert!(found.contains("a.glsl") && found.contains('2'), "{found}");
        let hlsl = "float4 main() : SV_Target {\n    return nothing;\n}";
        let found = build("to = \"a\"", "a.hlsl", hlsl).err().unwrap();
        assert!(found.contains("a.hlsl") && found.contains('2'), "{found}");
        let found = build("to = \"a\"", "a.wgsl", "").err().unwrap();
        assert!(
            found.contains("a.wgsl") && found.contains(".hlsl or a .glsl"),
            "{found}"
        );
    }

    #[test]
    fn only_files_beside_the_manifest_are_read() {
        let folder = std::env::temp_dir().join(format!("kabe-passes-{}", std::process::id()));
        let inner = folder.join("wallpaper");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(folder.join("secret.hlsl"), "secret").unwrap();
        std::fs::write(
            inner.join("a.hlsl"),
            "#include \"b.hlsli\"\n#include \"../secret.hlsl\"",
        )
        .unwrap();
        // Two files can include each other.
        std::fs::write(inner.join("b.hlsli"), "  # include <a.hlsl>\n").unwrap();
        let read = |name: &str| {
            let text = format!(
                "shader = \"i.hlsl\"\n[texture.a]\n[[pass]]\nto = \"a\"\nfile = \"{name}\""
            );
            let mut passes = manifest::parse(&text).unwrap().passes();
            passes.read(&inner, "").map(|()| passes.files)
        };
        let files = read("a.hlsl").unwrap();
        assert_eq!(files.keys().collect::<Vec<_>>(), ["a.hlsl", "b.hlsli"]);
        for name in ["../secret.hlsl", "missing.hlsl", ".."] {
            assert!(read(name).unwrap_err().contains(name));
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_camera_looks_at_its_target_and_swings() {
        let still = Camera {
            start: [0.0, 0.0, 2.0],
            fov: 90.0,
            ..Camera::DEFAULT
        };
        let view = still.view(5.0);
        assert_eq!(view.eye, [0.0, 0.0, -2.0]);
        assert_eq!(
            view.basis,
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
        );
        assert!((view.zoom - 1.0).abs() < 1e-6);
        let drift = Drift {
            pitch: 0.0,
            yaw: 90.0,
            seconds: 4.0,
        };
        let turned = Camera {
            drift: Some(drift),
            ..still
        };
        // A quarter of a swing is the largest angle: it looks to the right, from the left.
        let eye = turned.view(1.0).eye;
        assert!(
            (eye[0] + 2.0).abs() < 1e-5 && eye[2].abs() < 1e-5,
            "{eye:?}"
        );
        // The hour starts again with no jump, for any time of a swing.
        let slow = Camera {
            drift: Some(Drift {
                pitch: 30.0,
                yaw: 30.0,
                seconds: 77.0,
            }),
            ..still
        };
        let (start, end) = (slow.view(0.0).eye, slow.view(3600.0).eye);
        let near = start.iter().zip(end).all(|(a, b)| (a - b).abs() < 1e-3);
        assert!(near, "{start:?} {end:?}");
    }
}
