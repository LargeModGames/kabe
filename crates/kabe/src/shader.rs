//! Contract between kabe and a WGSL wallpaper shader.

use std::fmt;
use std::time::Duration;

use wgpu::naga;

/// Byte size of the packed `struct Kabe` uniform buffer.
pub const UNIFORM_SIZE: usize = 32;

/// Vertex entry point name defined in [`PRELUDE`].
pub const VERTEX_ENTRY: &str = "kabe_vs";

/// Fragment entry point name defined in [`PRELUDE`].
pub const FRAGMENT_ENTRY: &str = "kabe_fs";

/// WGSL prelude prepended to every wallpaper shader.
pub const PRELUDE: &str = "\
struct Kabe {
    resolution: vec2<f32>,
    mouse: vec2<f32>,
    time: f32,
    delta: f32,
    frame: u32,
}

@group(0) @binding(0) var<uniform> kabe: Kabe;

@vertex
fn kabe_vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn kabe_fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return main_image(pos.xy);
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

/// Error returned when a wallpaper shader fails WGSL parsing or validation.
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

/// Combines [`PRELUDE`] with the user wallpaper shader text.
#[must_use]
pub fn build_wgsl(user_source: &str) -> String {
    let mut wgsl = String::with_capacity(PRELUDE.len() + user_source.len());
    wgsl.push_str(PRELUDE);
    wgsl.push_str(user_source);
    wgsl
}

/// Packs uniform values into the 32-byte WGSL layout of `struct Kabe`.
#[must_use]
pub fn pack_uniforms(uniforms: &Uniforms) -> [u8; UNIFORM_SIZE] {
    let mut bytes = [0u8; UNIFORM_SIZE];
    bytes[0..4].copy_from_slice(&uniforms.resolution[0].to_le_bytes());
    bytes[4..8].copy_from_slice(&uniforms.resolution[1].to_le_bytes());
    bytes[8..12].copy_from_slice(&uniforms.mouse[0].to_le_bytes());
    bytes[12..16].copy_from_slice(&uniforms.mouse[1].to_le_bytes());
    bytes[16..20].copy_from_slice(&uniforms.time.to_le_bytes());
    bytes[20..24].copy_from_slice(&uniforms.delta.to_le_bytes());
    bytes[24..28].copy_from_slice(&uniforms.frame.to_le_bytes());
    bytes
}

const REQUIRED_SIGNATURE: &str = "fn main_image(frag_coord: vec2<f32>) -> vec4<f32>";

/// Parses and validates a wallpaper shader with naga, reporting user line numbers.
pub fn validate(user_source: &str) -> Result<(), ShaderError> {
    let combined = build_wgsl(user_source);
    let module = naga::front::wgsl::parse_str(&combined).map_err(|err| {
        let loc = err
            .labels()
            .find_map(|(span, _)| span_to_user(span, &combined));
        shader_error(loc, err.message().to_string())
    })?;
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    );
    validator.validate(&module).map_err(|err| {
        // Naga appends inner spans after outer scopes in `WithSpan`, so take the last user span.
        let loc = err
            .spans()
            .filter_map(|&(span, _)| span_to_user(span, &combined))
            .last();
        shader_error(loc, format_error_chain(err.as_inner()))
    })?;
    Ok(())
}

fn shader_error(loc: Option<(u32, u32)>, detail: String) -> ShaderError {
    match loc {
        Some((line, column)) => ShaderError {
            line: Some(line),
            column: Some(column),
            message: detail,
        },
        // Errors with no user span come from `kabe_fs` calling `main_image`.
        None => ShaderError {
            line: None,
            column: None,
            message: format!("expected `{REQUIRED_SIGNATURE}` ({detail})"),
        },
    }
}

fn prelude_line_count() -> u32 {
    PRELUDE.bytes().filter(|&b| b == b'\n').count() as u32
}

fn span_to_user(span: naga::Span, combined: &str) -> Option<(u32, u32)> {
    if !span.is_defined() {
        return None;
    }
    let offset = prelude_line_count();
    let loc = span.location(combined);
    (loc.line_number > offset).then(|| (loc.line_number - offset, loc.line_position))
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
    fn uniforms_pack_into_the_wgsl_layout() {
        let uniforms = Uniforms {
            resolution: [1920.0, 1080.0],
            mouse: [123.5, 456.25],
            time: 12.75,
            delta: 0.015_625,
            frame: 42,
        };
        let packed = pack_uniforms(&uniforms);
        let mut expected = [0u8; 32];
        expected[0..4].copy_from_slice(&1920.0_f32.to_le_bytes());
        expected[4..8].copy_from_slice(&1080.0_f32.to_le_bytes());
        expected[8..12].copy_from_slice(&123.5_f32.to_le_bytes());
        expected[12..16].copy_from_slice(&456.25_f32.to_le_bytes());
        expected[16..20].copy_from_slice(&12.75_f32.to_le_bytes());
        expected[20..24].copy_from_slice(&0.015_625_f32.to_le_bytes());
        expected[24..28].copy_from_slice(&42_u32.to_le_bytes());
        expected[28..32].copy_from_slice(&[0, 0, 0, 0]);
        assert_eq!(packed, expected);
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
        assert_eq!(validate(source), Ok(()));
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
        let err = validate(source).unwrap_err();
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
        let err = validate(source).unwrap_err();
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
        let err = validate(source).unwrap_err();
        assert_eq!(err.line, Some(3));
        assert!(err.to_string().contains("line 3"), "{err}");
    }

    #[test]
    fn missing_main_image_fails_with_the_required_signature() {
        let err = validate("").unwrap_err();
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
            let err = validate(source).unwrap_err();
            assert_eq!(err.line, None, "{source} -> {err}");
            assert!(
                err.to_string()
                    .contains("fn main_image(frag_coord: vec2<f32>) -> vec4<f32>"),
                "{source} -> {err}"
            );
        }
    }
}
