//! Contract between kabe and a wallpaper shader.

use std::collections::BTreeMap;
use std::fmt::{self, Write};
use std::path::Path;
use std::time::Duration;

use chrono::{Datelike, Timelike};
use wgpu::naga;

use crate::aa::Aa;
use crate::hlsl;
use crate::passes::{self, Passes, Program};
use crate::picture::Picture;
use crate::text::Line;

/// Language of a wallpaper shader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    /// WGSL that defines `main_image` and reads the uniform block `kabe`.
    Wgsl,
    /// GLSL in the Shadertoy form: it defines `mainImage` and reads `iResolution`, `iTime`,
    /// `iTimeDelta`, `iFrame`, `iMouse` and `iDate`.
    Glsl,
    /// HLSL: a Direct3D pixel shader `main`, whose constant buffers kabe fills by the names
    /// of their members.
    Hlsl,
}

impl Language {
    /// The language that the extension of `path` names: `.wgsl`, `.glsl`, `.frag` or `.hlsl`.
    #[must_use]
    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "wgsl" => Some(Self::Wgsl),
            "glsl" | "frag" => Some(Self::Glsl),
            "hlsl" => Some(Self::Hlsl),
            _ => None,
        }
    }

    /// The kabe text before the user text.
    fn prelude(self) -> &'static str {
        match self {
            Self::Wgsl => PRELUDE,
            Self::Glsl => GLSL_PRELUDE,
            Self::Hlsl => "",
        }
    }

    /// The kabe text after the user text: the entry point, which draws the points of `aa`
    /// in each pixel of a picture.
    fn postlude(self, goal: Goal) -> String {
        let aa = match goal {
            Goal::Picture(aa) => aa,
            Goal::Buffer => {
                return format!("\nvoid main() {{{GLSL_VALUES}{GLSL_BUFFER}");
            }
        };
        let count = match aa {
            Aa::Ssaa => "4",
            _ => "1",
        };
        // A rotated grid of four points, and eight points of the Halton (2, 3) sequence.
        let offset = match (self, aa) {
            (Self::Wgsl | Self::Hlsl, Aa::Ssaa) => "kabe_ssaa[i]",
            (Self::Wgsl | Self::Hlsl, Aa::Taa) => "kabe_taa[kabe.frame % 8u]",
            (Self::Glsl, Aa::Ssaa) => "kabe_ssaa[kabe_i]",
            (Self::Glsl, Aa::Taa) => "kabe_taa[kabe_frame % 8u]",
            _ => "vec2(0.0)",
        };
        match self {
            Self::Wgsl | Self::Hlsl => WGSL_POSTLUDE.to_string(),
            Self::Glsl => format!("\nvoid main() {{{GLSL_VALUES}{GLSL_PICTURE}"),
        }
        .replace("COUNT", count)
        .replace("OFFSET", offset)
    }

    fn signature(self) -> &'static str {
        match self {
            Self::Wgsl => "fn main_image(frag_coord: vec2<f32>) -> vec4<f32>",
            Self::Glsl => "void mainImage(out vec4 fragColor, in vec2 fragCoord)",
            Self::Hlsl => hlsl::SIGNATURE,
        }
    }

    /// Name of the fragment entry point in the text from [`build`].
    #[must_use]
    pub fn fragment_entry(self) -> &'static str {
        match self {
            Self::Wgsl | Self::Hlsl => "kabe_fs",
            Self::Glsl => "main",
        }
    }
}

/// The text of a wallpaper shader and its language.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Source<'a> {
    /// The language of `text`.
    pub language: Language,
    /// The values of the wallpaper that `text` reads: the name and the text of each one.
    pub defines: &'a [(String, String)],
    /// The shader as its author wrote it.
    pub text: &'a str,
    /// The lines of text that kabe draws over the shader.
    pub lines: &'a [Line],
    /// The pictures that kabe draws over the shader, under the text.
    pub pictures: &'a [Picture],
    /// The shader reacts to the sound the computer plays.
    pub audio: bool,
    /// What runs before the shader, and the files that it includes.
    pub passes: &'a Passes,
}

impl<'a> Source<'a> {
    /// A WGSL shader.
    #[must_use]
    pub fn wgsl(text: &'a str) -> Self {
        Self {
            language: Language::Wgsl,
            defines: &[],
            text,
            lines: &[],
            pictures: &[],
            audio: false,
            passes: &passes::NONE,
        }
    }

    /// A GLSL shader in the Shadertoy form.
    #[must_use]
    pub fn glsl(text: &'a str) -> Self {
        Self {
            language: Language::Glsl,
            defines: &[],
            text,
            lines: &[],
            pictures: &[],
            audio: false,
            passes: &passes::NONE,
        }
    }

    /// An HLSL pixel shader.
    #[must_use]
    pub fn hlsl(text: &'a str) -> Self {
        Self {
            language: Language::Hlsl,
            defines: &[],
            text,
            lines: &[],
            pictures: &[],
            audio: false,
            passes: &passes::NONE,
        }
    }

    /// Says if `other` compiles to the same shader and reads the same sound. Its text lines
    /// and pictures can differ.
    #[must_use]
    pub fn same_shader(&self, other: &Self) -> bool {
        let own = (self.language, self.defines, self.text, self.audio);
        own == (other.language, other.defines, other.text, other.audio)
            && self.passes == other.passes
    }
}

/// The names of the textures that a GLSL shader reads.
pub(crate) const CHANNELS: [&str; 4] = ["iChannel0", "iChannel1", "iChannel2", "iChannel3"];

/// Where a shader draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Goal {
    /// The picture, with the points of this method in each pixel.
    Picture(Aa),
    /// A texture for a later pass. Its first row is the bottom, as in Shadertoy.
    Buffer,
}

/// Byte size of the packed `struct Kabe` uniform buffer.
pub const UNIFORM_SIZE: usize = 128;

/// Vertex entry point name defined in [`VERTEX_WGSL`].
pub const VERTEX_ENTRY: &str = "kabe_vs";

/// WGSL vertex shader of every wallpaper: one triangle that covers the target.
pub const VERTEX_WGSL: &str = "\
@vertex
fn kabe_vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}
";

/// WGSL prelude prepended to every WGSL wallpaper shader.
pub const PRELUDE: &str = "\
struct Kabe {
    resolution: vec2<f32>,
    mouse: vec2<f32>,
    time: f32,
    delta: f32,
    frame: u32,
    date: vec4<f32>,
    media: vec4<f32>,
    area: vec4<f32>,
    audio: vec4<f32>,
    audio_att: vec4<f32>,
    level: vec2<f32>,
}

@group(0) @binding(0) var<uniform> kabe: Kabe;
@group(0) @binding(1) var kabe_audio_texture: texture_2d<f32>;
@group(0) @binding(2) var kabe_audio_sampler: sampler;
";

/// WGSL text after the user shader: the entry point. `COUNT` is the number of points in
/// each pixel, and `OFFSET` the offset of one.
const WGSL_POSTLUDE: &str = "
@fragment
fn kabe_fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    var kabe_ssaa = array<vec2<f32>, 4>(
        vec2(-0.125, -0.375), vec2(0.375, -0.125), vec2(0.125, 0.375), vec2(-0.375, 0.125),
    );
    var kabe_taa = array<vec2<f32>, 8>(
        vec2(0.0, -0.16667), vec2(-0.25, 0.16667), vec2(0.25, -0.38889), vec2(-0.375, -0.05556),
        vec2(0.125, 0.27778), vec2(-0.125, -0.27778), vec2(0.375, 0.05556), vec2(-0.4375, 0.38889),
    );
    var sum = vec4<f32>(0.0);
    for (var i = 0; i < COUNT; i++) {
        sum += main_image(pos.xy + OFFSET);
    }
    return sum / f32(COUNT);
}
";

/// GLSL text before the user shader. The block has the layout of `struct Kabe`.
const GLSL_PRELUDE: &str = "\
#version 450
layout(set = 0, binding = 0) uniform Kabe {
    vec2 kabe_resolution;
    vec2 kabe_mouse;
    float kabe_time;
    float kabe_delta;
    uint kabe_frame;
    vec4 kabe_date;
    vec4 kabe_media;
    vec4 kabe_area;
    vec4 kabe_audio;
    vec4 kabe_audio_att;
    vec2 kabe_level;
};
layout(set = 0, binding = 1) uniform texture2D kabe_audio_texture;
layout(set = 0, binding = 2) uniform sampler kabe_audio_sampler;
#define iChannel0 sampler2D(kabe_audio_texture, kabe_audio_sampler)
layout(location = 0) out vec4 kabe_color;
vec3 iResolution;
float iTime;
float iTimeDelta;
int iFrame;
vec4 iMouse;
vec4 iDate;
vec4 iArea;
";

/// The start of the GLSL entry point after the user shader: the values of Shadertoy, which
/// has its origin at the bottom left.
const GLSL_VALUES: &str = "
    iResolution = vec3(kabe_resolution, 1.0);
    iTime = kabe_time;
    iTimeDelta = kabe_delta;
    iFrame = int(kabe_frame);
    iMouse = vec4(kabe_mouse.x, kabe_resolution.y - kabe_mouse.y, 0.0, 0.0);
    iDate = vec4(kabe_date.x, kabe_date.y - 1.0, kabe_date.zw);
    iArea = vec4(kabe_area.x, kabe_resolution.y - kabe_area.w, kabe_area.z, kabe_resolution.y - kabe_area.y);
";

/// The end of the entry point of a GLSL shader that draws a texture for a later pass.
const GLSL_BUFFER: &str = "\
    vec4 kabe_out = vec4(0.0);
    mainImage(kabe_out, gl_FragCoord.xy);
    kabe_color = kabe_out;
}
";

/// The end of the GLSL entry point of the picture, as [`WGSL_POSTLUDE`]. Shadertoy draws
/// each pixel opaque.
const GLSL_PICTURE: &str = "\
    vec2 kabe_ssaa[4] = vec2[4](
        vec2(-0.125, -0.375), vec2(0.375, -0.125), vec2(0.125, 0.375), vec2(-0.375, 0.125)
    );
    vec2 kabe_taa[8] = vec2[8](
        vec2(0.0, -0.16667), vec2(-0.25, 0.16667), vec2(0.25, -0.38889), vec2(-0.375, -0.05556),
        vec2(0.125, 0.27778), vec2(-0.125, -0.27778), vec2(0.375, 0.05556), vec2(-0.4375, 0.38889)
    );
    vec2 kabe_at = vec2(gl_FragCoord.x, kabe_resolution.y - gl_FragCoord.y);
    vec3 kabe_sum = vec3(0.0);
    for (int kabe_i = 0; kabe_i < COUNT; kabe_i++) {
        vec4 kabe_out = vec4(0.0);
        mainImage(kabe_out, kabe_at + OFFSET);
        kabe_sum += kabe_out.rgb;
    }
    kabe_color = vec4(kabe_sum / float(COUNT), 1.0);
}
";

/// Per-frame uniform values passed to a wallpaper shader.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Uniforms {
    /// Target width and height in pixels.
    pub resolution: [f32; 2],
    /// Cursor position in pixels, origin at the top left.
    pub mouse: [f32; 2],
    /// Seconds since the wallpaper started, from [`wrapped_time`].
    pub time: f32,
    /// Elapsed seconds since the previous frame.
    pub delta: f32,
    /// Zero-based frame counter.
    pub frame: u32,
    /// The local date and time, from [`local_date`].
    pub date: [f32; 4],
}

/// The local date and time for the `date` uniform: the year, the month from 1, the day of
/// the month, and the seconds since midnight.
#[must_use]
pub fn local_date() -> [f32; 4] {
    let now = chrono::Local::now();
    let seconds =
        f64::from(now.num_seconds_from_midnight()) + f64::from(now.timestamp_subsec_nanos()) / 1e9;
    [
        now.year() as f32,
        now.month() as f32,
        now.day() as f32,
        seconds as f32,
    ]
}

/// The `time` uniform starts again at zero after this many seconds.
pub const TIME_PERIOD_SECS: u64 = 3600;

/// The `time` uniform of a wallpaper that started `elapsed` ago.
///
/// An `f32` of seconds gets coarse on a long run, so the value wraps.
#[must_use]
pub fn wrapped_time(elapsed: Duration) -> f32 {
    Duration::new(elapsed.as_secs() % TIME_PERIOD_SECS, elapsed.subsec_nanos()).as_secs_f32()
}

/// Error returned when a wallpaper shader fails parsing or validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderError {
    /// One-based line number in the user shader text, if the error lies there.
    pub line: Option<u32>,
    /// One-based byte column in that line, if available.
    pub column: Option<u32>,
    /// Error description from naga.
    pub message: String,
}

impl fmt::Display for ShaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.line, self.column) {
            (Some(line), Some(column)) => {
                write!(f, "line {line}, column {column}: {}", self.message)
            }
            (Some(line), None) => write!(f, "line {line}: {}", self.message),
            (None, _) => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for ShaderError {}

impl ShaderError {
    /// This error of `file`, which is not the shader of the picture: the message has the place.
    pub(crate) fn of(self, file: &str) -> Self {
        let place = match (self.line, self.column) {
            (Some(line), Some(column)) => format!("{file}, line {line}, column {column}"),
            (Some(line), None) => format!("{file}, line {line}"),
            (None, _) => file.to_string(),
        };
        Self {
            line: None,
            column: None,
            message: format!("{place}: {}", self.message),
        }
    }
}

/// A checked wallpaper shader with the kabe text around it: WGSL, or GLSL for a GLSL shader.
pub struct Built {
    /// The text for the graphics API.
    pub text: String,
    /// What the shader reads besides the values of kabe.
    pub(crate) resources: Vec<(u32, hlsl::Resource)>,
    /// The passes before it.
    pub(crate) programs: Vec<Program>,
    /// A line for each value of the shader that nothing sets.
    pub notes: Vec<String>,
}

/// Puts the kabe text of its language around the user wallpaper shader text and checks it
/// with naga, with the line of an error in the user text. The entry point draws the points
/// of `aa` in each pixel. HLSL becomes WGSL.
pub fn build(source: Source<'_>, aa: Aa) -> Result<Built, ShaderError> {
    let passes = source.passes;
    let (programs, mut notes) = passes.build(source)?;
    let (text, resources) = match source.language {
        Language::Hlsl => {
            let module = hlsl::translate(source)?;
            notes.extend(module.notes);
            let text = module.wgsl + &source.language.postlude(Goal::Picture(aa));
            hlsl::check(&text)?;
            (text, module.resources)
        }
        Language::Wgsl if !passes.list.is_empty() || !passes.bind.is_empty() => {
            return Err(hlsl::error(
                "the shader of a wallpaper with passes is HLSL or GLSL, not WGSL".to_string(),
            ));
        }
        Language::Wgsl | Language::Glsl => {
            check(source, &passes.bind, Goal::Picture(aa))?;
            (
                text(source, &passes.bind, Goal::Picture(aa)),
                passes.channels(&passes.bind)?,
            )
        }
    };
    // Passes share their constant buffers.
    let mut seen = std::collections::BTreeSet::new();
    notes.retain(|note| seen.insert(note.clone()));
    Ok(Built {
        text,
        resources,
        programs,
        notes,
    })
}

/// The kabe text before the values of the wallpaper, with the textures that `bind` names.
fn head(source: Source<'_>, bind: &BTreeMap<String, String>) -> String {
    let mut text = String::from(source.language.prelude());
    if !bind.is_empty() {
        text.push_str("#undef iChannel0\nvec3 iChannelResolution[4];\n");
    }
    for (i, name) in CHANNELS.iter().enumerate() {
        if bind.contains_key(*name) {
            let (texture, sampler) = (2 * i, 2 * i + 1);
            let _ = write!(
                text,
                "layout(set = 1, binding = {texture}) uniform texture2D kabe_channel{i};
layout(set = 1, binding = {sampler}) uniform sampler kabe_channel{i}_sampler;
#define {name} sampler2D(kabe_channel{i}, kabe_channel{i}_sampler)
"
            );
        }
    }
    text
}

/// A WGSL or GLSL shader with the kabe text around it.
pub(crate) fn text(source: Source<'_>, bind: &BTreeMap<String, String>, goal: Goal) -> String {
    let mut text = head(source, bind);
    for (name, value) in source.defines {
        let _ = match source.language {
            Language::Glsl => writeln!(text, "#define {name} {value}"),
            _ => writeln!(text, "const {name} = {value};"),
        };
    }
    if source.language == Language::Glsl {
        text.push_str(&source.passes.common());
    }
    text.push_str(source.text);
    if source.language == Language::Glsl {
        // A value of the wallpaper must not change the kabe text after the shader.
        for (name, _) in source.defines {
            let _ = write!(text, "\n#undef {name}");
        }
    }
    let mut sizes = String::new();
    for (i, name) in CHANNELS.iter().enumerate() {
        if bind.contains_key(*name) {
            let _ = write!(
                sizes,
                "\n    iChannelResolution[{i}] = vec3(vec2(textureSize({name}, 0)), 1.0);"
            );
        }
    }
    let postlude = source.language.postlude(goal);
    text.push_str(&postlude.replacen("void main() {", &format!("void main() {{{sizes}"), 1));
    text
}

/// Packs uniform values into the WGSL layout of `struct Kabe`. `media` is the playing
/// track, from [`crate::media::Media::uniform`]. `area` is the part of the picture that no
/// bar of the system covers: left, top, right and bottom in pixels. `audio` is the sound,
/// from [`crate::audio::Frame::levels`].
#[must_use]
pub fn pack_uniforms(
    uniforms: &Uniforms,
    media: [f32; 4],
    area: [f32; 4],
    audio: [f32; 10],
) -> [u8; UNIFORM_SIZE] {
    let mut bytes = [0u8; UNIFORM_SIZE];
    bytes[0..4].copy_from_slice(&uniforms.resolution[0].to_le_bytes());
    bytes[4..8].copy_from_slice(&uniforms.resolution[1].to_le_bytes());
    bytes[8..12].copy_from_slice(&uniforms.mouse[0].to_le_bytes());
    bytes[12..16].copy_from_slice(&uniforms.mouse[1].to_le_bytes());
    bytes[16..20].copy_from_slice(&uniforms.time.to_le_bytes());
    bytes[20..24].copy_from_slice(&uniforms.delta.to_le_bytes());
    bytes[24..28].copy_from_slice(&uniforms.frame.to_le_bytes());
    let parts = uniforms
        .date
        .iter()
        .chain(&media)
        .chain(&area)
        .chain(&audio);
    for (part, bytes) in parts.zip(bytes[32..].as_chunks_mut::<4>().0) {
        *bytes = part.to_le_bytes();
    }
    bytes
}

/// Checks a wallpaper shader and its passes, reporting user line numbers.
pub fn validate(source: Source<'_>) -> Result<(), ShaderError> {
    build(source, Aa::Off).map(|_| ())
}

/// Checks the [`text`] of a WGSL or GLSL shader with naga.
pub(crate) fn check(
    source: Source<'_>,
    bind: &BTreeMap<String, String>,
    goal: Goal,
) -> Result<(), ShaderError> {
    let language = source.language;
    let combined = text(source, bind, goal);
    let prelude_lines = line_breaks(&head(source, bind));
    let values = prelude_lines + source.defines.len() as u32;
    let common = match language {
        Language::Glsl => line_breaks(&source.passes.common()),
        _ => 0,
    };
    let before = values + common;
    let user_lines = before + 1..=before + 1 + line_breaks(source.text);
    // The line of `common` that holds the start of `span`.
    let common_line = |span: naga::Span| {
        let line = span
            .is_defined()
            .then(|| span.location(&combined).line_number)?;
        line.checked_sub(values)
            .filter(|line| (1..=common).contains(line))
    };
    let user_loc = |span: naga::Span| {
        if !span.is_defined() {
            return None;
        }
        let loc = span.location(&combined);
        user_lines
            .contains(&loc.line_number)
            .then(|| (loc.line_number - before, loc.line_position))
    };
    // The value of the wallpaper whose line holds the start of `span`.
    let value_of = |span: naga::Span| {
        let line = span
            .is_defined()
            .then(|| span.location(&combined).line_number)?;
        let (name, _) = source
            .defines
            .get(line.checked_sub(prelude_lines + 1)? as usize)?;
        Some(name.as_str())
    };
    let module = match language {
        Language::Wgsl | Language::Hlsl => {
            naga::front::wgsl::parse_str(&combined).map_err(|err| {
                let loc = err.labels().find_map(|(span, _)| user_loc(span));
                let value = err.labels().find_map(|(span, _)| value_of(span));
                shader_error(language, loc, value, err.message().to_string())
            })?
        }
        Language::Glsl => {
            let options = naga::front::glsl::Options::from(naga::ShaderStage::Fragment);
            naga::front::glsl::Frontend::default()
                .parse(&options, &combined)
                .map_err(|errors| {
                    let errors = &errors.errors;
                    let shared = errors.iter().find_map(|err| {
                        let line = Some(common_line(err.meta)?);
                        Some((line, err.kind.to_string()))
                    });
                    if let (Some((line, message)), Some(file)) = (shared, &source.passes.common) {
                        let error = ShaderError {
                            line,
                            column: None,
                            message,
                        };
                        return error.of(file);
                    }
                    // An error in the user text can cause more errors after it.
                    let (loc, error) = errors
                        .iter()
                        .find_map(|err| Some((Some(user_loc(err.meta)?), Some(err))))
                        .unwrap_or((None, errors.first()));
                    let value = errors.iter().find_map(|err| value_of(err.meta));
                    let detail = error.map(|err| err.kind.to_string());
                    shader_error(language, loc, value, detail.unwrap_or_default())
                })?
        }
    };
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    );
    validator.validate(&module).map_err(|err| {
        // Naga appends inner spans after outer scopes in `WithSpan`, so take the last user span.
        let loc = err.spans().filter_map(|&(span, _)| user_loc(span)).last();
        let value = err.spans().find_map(|&(span, _)| value_of(span));
        shader_error(language, loc, value, format_error_chain(err.as_inner()))
    })?;
    Ok(())
}

/// The error at `loc` in the user text, or else for the wallpaper `value` that it names.
fn shader_error(
    language: Language,
    loc: Option<(u32, u32)>,
    value: Option<&str>,
    detail: String,
) -> ShaderError {
    let message = match (loc, value) {
        (Some(_), _) => detail,
        (None, Some(name)) => {
            format!("the value `{name}` of the wallpaper does not fit the shader ({detail})")
        }
        // Errors with no user span come from the kabe text that calls the user function.
        (None, None) => format!("expected `{}` ({detail})", language.signature()),
    };
    ShaderError {
        line: loc.map(|(line, _)| line),
        column: loc.map(|(_, column)| column),
        message,
    }
}

fn line_breaks(text: &str) -> u32 {
    text.bytes().filter(|&b| b == b'\n').count() as u32
}

fn format_error_chain(err: &dyn std::error::Error) -> String {
    let mut message = err.to_string();
    let mut source = err.source();
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_shader_can_have_other_text_lines() {
        let line = Line {
            text: "%H:%M".to_string(),
            at: [50.0, 50.0],
            size: 10.0,
            align: crate::text::Align::Centre,
            font: None,
            colour: [255, 255, 255],
        };
        let values = [("speed".to_string(), "6.0".to_string())];
        let plain = Source::wgsl("a");
        let with_line = Source {
            lines: std::slice::from_ref(&line),
            ..plain
        };
        let with_value = Source {
            defines: &values,
            ..plain
        };
        assert!(plain.same_shader(&with_line) && plain != with_line);
        assert!(!plain.same_shader(&with_value));
        assert!(!plain.same_shader(&Source::wgsl("b")));
        assert!(!plain.same_shader(&Source::glsl("a")));
        assert!(!plain.same_shader(&Source {
            audio: true,
            ..plain
        }));
        let passes = Passes {
            common: Some("common.glsl".to_string()),
            ..Passes::default()
        };
        assert!(!plain.same_shader(&Source {
            passes: &passes,
            ..plain
        }));
    }

    #[test]
    fn uniforms_pack_into_the_wgsl_layout() {
        let uniforms = Uniforms {
            resolution: [1920.0, 1080.0],
            mouse: [123.5, 456.25],
            time: 12.75,
            delta: 0.015_625,
            frame: 42,
            date: [2026.0, 12.0, 3.0, 61_200.5],
        };
        let packed = pack_uniforms(
            &uniforms,
            [61.5, 366.0, 1.0, 1.0],
            [0.0, 35.0, 1920.0, 1080.0],
            [1.5, 1.0, 0.5, 1.0, 1.25, 1.0, 0.75, 1.0, 0.7, 0.9],
        );
        let mut expected = [0u8; UNIFORM_SIZE];
        expected[0..4].copy_from_slice(&1920.0_f32.to_le_bytes());
        expected[4..8].copy_from_slice(&1080.0_f32.to_le_bytes());
        expected[8..12].copy_from_slice(&123.5_f32.to_le_bytes());
        expected[12..16].copy_from_slice(&456.25_f32.to_le_bytes());
        expected[16..20].copy_from_slice(&12.75_f32.to_le_bytes());
        expected[20..24].copy_from_slice(&0.015_625_f32.to_le_bytes());
        expected[24..28].copy_from_slice(&42_u32.to_le_bytes());
        expected[28..32].copy_from_slice(&[0, 0, 0, 0]);
        expected[32..36].copy_from_slice(&2026.0_f32.to_le_bytes());
        expected[36..40].copy_from_slice(&12.0_f32.to_le_bytes());
        expected[40..44].copy_from_slice(&3.0_f32.to_le_bytes());
        expected[44..48].copy_from_slice(&61_200.5_f32.to_le_bytes());
        expected[48..52].copy_from_slice(&61.5_f32.to_le_bytes());
        expected[52..56].copy_from_slice(&366.0_f32.to_le_bytes());
        expected[56..60].copy_from_slice(&1.0_f32.to_le_bytes());
        expected[60..64].copy_from_slice(&1.0_f32.to_le_bytes());
        expected[64..68].copy_from_slice(&0.0_f32.to_le_bytes());
        expected[68..72].copy_from_slice(&35.0_f32.to_le_bytes());
        expected[72..76].copy_from_slice(&1920.0_f32.to_le_bytes());
        expected[76..80].copy_from_slice(&1080.0_f32.to_le_bytes());
        for (i, v) in [1.5_f32, 1.0, 0.5, 1.0, 1.25, 1.0, 0.75, 1.0, 0.7, 0.9]
            .iter()
            .enumerate()
        {
            expected[80 + 4 * i..84 + 4 * i].copy_from_slice(&v.to_le_bytes());
        }
        assert_eq!(packed, expected);
    }

    #[test]
    fn shaders_read_the_sound_in_both_languages() {
        let wgsl = "fn main_image(pos: vec2<f32>) -> vec4<f32> {
    let bin = textureSampleLevel(kabe_audio_texture, kabe_audio_sampler, vec2(0.1, 0.25), 0.0).r;
    return vec4(kabe.audio.x * bin, kabe.audio_att.w, kabe.level.y, 1.0);
}";
        let glsl = "void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    float bin = texture(iChannel0, vec2(fragCoord.x / iResolution.x, 0.25)).x;
    float wave = texelFetch(iChannel0, ivec2(10, 1), 0).x;
    fragColor = vec4(bin, wave + kabe_level.x, kabe_audio.y + kabe_audio_att.z, 1.0);
}";
        validate(Source::wgsl(wgsl)).unwrap();
        validate(Source::glsl(glsl)).unwrap();
    }

    #[test]
    fn language_comes_from_the_file_extension() {
        let language = |path: &str| Language::from_path(Path::new(path));
        assert_eq!(language("a.wgsl"), Some(Language::Wgsl));
        assert_eq!(language("some.dir/a.glsl"), Some(Language::Glsl));
        assert_eq!(language("a.FRAG"), Some(Language::Glsl));
        assert_eq!(language("a.hlsl"), Some(Language::Hlsl));
        for other in ["a.txt", "a", "glsl", ".glsl", "a.glsl.bak"] {
            assert_eq!(language(other), None, "{other}");
        }
    }

    #[test]
    fn time_starts_again_at_zero_after_each_hour() {
        assert_eq!(wrapped_time(Duration::from_millis(1500)), 1.5);
        assert_eq!(wrapped_time(Duration::from_millis(3_599_500)), 3599.5);
        assert_eq!(wrapped_time(Duration::from_secs(3600)), 0.0);
        assert_eq!(wrapped_time(Duration::from_millis(360_000_250)), 0.25);
    }

    #[test]
    fn valid_shader_using_kabe_uniforms_passes_validation() {
        let source = "\
fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let uv = frag_coord / kabe.resolution;
    let m = kabe.mouse / kabe.resolution;
    let blink = f32(kabe.frame & 1u) * kabe.delta;
    return vec4<f32>(uv.x, m.y, sin(kabe.time) + blink, 1.0);
}
";
        assert_eq!(validate(Source::wgsl(source)), Ok(()));
    }

    #[test]
    fn syntax_error_reports_the_line_in_the_user_shader() {
        let source = "\
fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let uv = frag_coord / kabe.resolution;
    let broken = ;
    return vec4<f32>(uv, 0.0, 1.0);
}
";
        let err = validate(Source::wgsl(source)).unwrap_err();
        assert_eq!(err.line, Some(3));
        assert!(err.to_string().contains("line 3"), "{err}");
    }

    #[test]
    fn type_error_reports_the_line_in_the_user_shader() {
        let source = "\
fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let a: f32 = frag_coord.x;
    let b: u32 = kabe.frame;
    let wrong = a + b;
    return vec4<f32>(wrong, 0.0, 0.0, 1.0);
}
";
        let err = validate(Source::wgsl(source)).unwrap_err();
        assert_eq!(err.line, Some(4));
        assert!(err.to_string().contains("line 4"), "{err}");
    }

    #[test]
    fn return_type_error_reports_the_line_in_the_user_shader() {
        let source = "\
fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let uv = frag_coord / kabe.resolution;
    return vec3<f32>(uv, 0.0);
}
";
        let err = validate(Source::wgsl(source)).unwrap_err();
        assert_eq!(err.line, Some(3));
        assert!(err.to_string().contains("line 3"), "{err}");
    }

    #[test]
    fn missing_main_image_fails_with_the_required_signature() {
        let err = validate(Source::wgsl("")).unwrap_err();
        assert_eq!(err.line, None);
        assert!(
            err.to_string()
                .contains("fn main_image(frag_coord: vec2<f32>) -> vec4<f32>"),
            "{err}"
        );
    }

    #[test]
    fn wrong_main_image_signature_names_the_required_signature() {
        let cases = [
            "fn main_image() -> vec4<f32> { return vec4<f32>(1.0); }",
            "fn main_image(frag_coord: vec3<f32>) -> vec4<f32> { return vec4<f32>(frag_coord, 1.0); }",
            "fn main_image(frag_coord: vec2<f32>) -> vec3<f32> { return vec3<f32>(frag_coord, 0.0); }",
            "fn main_image(frag_coord: vec2<f32>) { let _u = frag_coord; }",
        ];
        for source in cases {
            let err = validate(Source::wgsl(source)).unwrap_err();
            assert_eq!(err.line, None, "{source} -> {err}");
            assert!(
                err.to_string()
                    .contains("fn main_image(frag_coord: vec2<f32>) -> vec4<f32>"),
                "{source} -> {err}"
            );
        }
    }

    const GLSL_VALID: &str = "\
#define SPEED 2.0
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = fragCoord / iResolution.xy;
    vec2 m = iMouse.xy / iResolution.xy;
    float blink = float(iFrame % 2) * iTimeDelta;
    fragColor = vec4(uv.x, m.y, sin(iTime * SPEED) + blink, 1.0);
}";

    #[test]
    fn valid_glsl_shader_using_the_shadertoy_inputs_passes_validation() {
        assert_eq!(validate(Source::glsl(GLSL_VALID)), Ok(()));
    }

    #[test]
    fn glsl_syntax_error_reports_the_line_in_the_user_shader() {
        let source = "\
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = fragCoord / iResolution.xy;
    float broken = ;
    fragColor = vec4(uv, 0.0, 1.0);
}
";
        let err = validate(Source::glsl(source)).unwrap_err();
        assert_eq!(err.line, Some(3));
        assert!(err.to_string().contains("line 3"), "{err}");
    }

    #[test]
    fn glsl_type_error_reports_the_line_in_the_user_shader() {
        let source = "\
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    float a = fragCoord.x;
    vec3 b = vec3(1.0);
    vec2 wrong = a + b;
    fragColor = vec4(wrong, 0.0, 1.0);
}
";
        let err = validate(Source::glsl(source)).unwrap_err();
        assert_eq!(err.line, Some(4));
        assert!(err.to_string().contains("line 4"), "{err}");
    }

    #[test]
    fn glsl_without_a_fitting_main_image_names_the_required_signature() {
        let cases = [
            "",
            "float f(float x) { return x; }",
            "void mainImage(out vec3 fragColor, in vec2 fragCoord) { fragColor = vec3(fragCoord, 0.0); }",
        ];
        for source in cases {
            let err = validate(Source::glsl(source)).unwrap_err();
            assert_eq!(err.line, None, "{source} -> {err}");
            assert!(
                err.to_string()
                    .contains("void mainImage(out vec4 fragColor, in vec2 fragCoord)"),
                "{source} -> {err}"
            );
        }
    }

    #[test]
    fn a_shader_reads_the_values_of_its_wallpaper() {
        let wgsl =
            "fn main_image(p: vec2<f32>) -> vec4<f32> { return vec4<f32>(p * speed, 0.0, 1.0); }";
        let glsl = "void mainImage(out vec4 c, in vec2 p) { c = vec4(p * speed, 0.0, 1.0); }";
        let defines = [("speed".to_string(), "0.25".to_string())];
        for mut source in [Source::wgsl(wgsl), Source::glsl(glsl)] {
            assert!(validate(source).is_err());
            source.defines = &defines;
            validate(source).expect("the value should be known");
        }
    }

    #[test]
    fn a_shader_mixes_two_colours_of_its_wallpaper() {
        let wgsl = "fn main_image(p: vec2<f32>) -> vec4<f32> { return vec4<f32>(mix(background, accent, 0.5), 1.0); }";
        let glsl = "void mainImage(out vec4 c, in vec2 p) { c = vec4(mix(background, accent, 0.5), 1.0); }";
        for (mut source, kind) in [
            (Source::wgsl(wgsl), "vec3<f32>"),
            (Source::glsl(glsl), "vec3"),
        ] {
            let defines = [
                ("accent".to_string(), format!("{kind}(1.0, 0.5, 0.0)")),
                ("background".to_string(), format!("{kind}(0.0, 0.0, 0.2)")),
            ];
            source.defines = &defines;
            validate(source).expect("the colours should fit");
        }
    }

    #[test]
    fn a_glsl_value_does_not_reach_the_kabe_text_after_the_shader() {
        let defines = [
            ("x".to_string(), "0.5".to_string()),
            ("rgb".to_string(), "2".to_string()),
        ];
        let mut source = Source::glsl("void mainImage(out vec4 c, in vec2 p) { c = vec4(x); }");
        source.defines = &defines;
        validate(source).expect("the kabe text should not see the values");
    }

    #[test]
    fn an_error_in_a_value_names_the_value() {
        let wgsl = "fn main_image(p: vec2<f32>) -> vec4<f32> { return vec4<f32>(p, 0.0, 1.0); }";
        let glsl =
            "const float zoom = 0.8;\nvoid mainImage(out vec4 c, in vec2 p) { c = vec4(zoom); }";
        for (mut source, name) in [(Source::wgsl(wgsl), "filter"), (Source::glsl(glsl), "zoom")] {
            let defines = [(name.to_string(), "1.0".to_string())];
            source.defines = &defines;
            let err = validate(source).unwrap_err();
            assert_eq!(err.line, None, "{err}");
            let expected = format!("the value `{name}` of the wallpaper");
            assert!(err.message.contains(&expected), "{err}");
        }
    }

    #[test]
    fn an_error_keeps_its_line_in_the_user_shader_after_the_values() {
        let wgsl = "\nfn main_image(p: vec2<f32>) -> vec4<f32> {\n    return nope;\n}";
        let glsl = "\nvoid mainImage(out vec4 c, in vec2 p) {\n    c = nope;\n}";
        let defines = [
            ("a".to_string(), "1".to_string()),
            ("b".to_string(), "2.0".to_string()),
        ];
        for mut source in [Source::wgsl(wgsl), Source::glsl(glsl)] {
            source.defines = &defines;
            assert_eq!(validate(source).unwrap_err().line, Some(3));
        }
    }

    #[test]
    fn glsl_uniform_block_has_the_layout_of_the_wgsl_struct() {
        fn kabe_layout(module: &naga::Module) -> (Vec<u32>, u32) {
            module
                .types
                .iter()
                .find_map(|(_, ty)| match &ty.inner {
                    naga::TypeInner::Struct { members, span }
                        if ty.name.as_deref() == Some("Kabe") =>
                    {
                        Some((members.iter().map(|member| member.offset).collect(), *span))
                    }
                    _ => None,
                })
                .unwrap()
        }
        let wgsl = "fn main_image(p: vec2<f32>) -> vec4<f32> { return vec4<f32>(p, 0.0, 1.0); }";
        let wgsl = naga::front::wgsl::parse_str(&build(Source::wgsl(wgsl), Aa::Off).unwrap().text);
        let wgsl = wgsl.unwrap();
        let glsl = naga::front::glsl::Frontend::default()
            .parse(
                &naga::ShaderStage::Fragment.into(),
                &build(Source::glsl(GLSL_VALID), Aa::Off).unwrap().text,
            )
            .unwrap();
        let expected = (
            vec![0, 8, 16, 20, 24, 32, 48, 64, 80, 96, 112],
            UNIFORM_SIZE as u32,
        );
        assert_eq!(kabe_layout(&wgsl), expected);
        assert_eq!(kabe_layout(&glsl), expected);
    }

    #[test]
    fn the_entry_point_of_each_anti_aliasing_method_is_valid() {
        let wgsl = "fn main_image(p: vec2<f32>) -> vec4<f32> { return vec4<f32>(p, 0.0, 1.0); }";
        let hlsl = "float4 main(float4 p : SV_Position) : SV_Target { return p; }";
        for aa in Aa::ALL {
            let text = |source| build(source, aa).unwrap().text;
            let modules = [
                naga::front::wgsl::parse_str(&text(Source::wgsl(wgsl))).unwrap(),
                naga::front::wgsl::parse_str(&text(Source::hlsl(hlsl))).unwrap(),
                naga::front::glsl::Frontend::default()
                    .parse(
                        &naga::ShaderStage::Fragment.into(),
                        &text(Source::glsl(GLSL_VALID)),
                    )
                    .unwrap(),
            ];
            for module in modules {
                naga::valid::Validator::new(
                    naga::valid::ValidationFlags::all(),
                    naga::valid::Capabilities::empty(),
                )
                .validate(&module)
                .unwrap_or_else(|e| panic!("{aa:?}: {e:?}"));
            }
        }
    }
}
