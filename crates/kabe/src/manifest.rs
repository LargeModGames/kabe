//! The manifest of a wallpaper: the file `wallpaper.toml` in the folder of the wallpaper.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::settings::{Values, plain_path};
use crate::shader::Language;

/// The name of the manifest in the folder of a wallpaper.
pub const FILE: &str = "wallpaper.toml";

/// What a wallpaper is and how it draws.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// The name of the wallpaper.
    pub name: Option<String>,
    /// Who made the wallpaper.
    pub author: Option<String>,
    /// The licence of the wallpaper.
    pub license: Option<String>,
    /// Where the wallpaper comes from.
    pub source: Option<String>,
    /// The file of the wallpaper shader.
    pub shader: PathBuf,
    /// Named values that the shader reads.
    #[serde(default)]
    pub define: BTreeMap<String, Value>,
}

/// A value of the `[define]` table.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(try_from = "Raw")]
pub enum Value {
    /// `true` or `false`.
    Bool(bool),
    /// A whole number.
    Int(i64),
    /// A number with a fraction.
    Float(f64),
    /// A colour: its red, green and blue, written as `"#rrggbb"`.
    Colour([u8; 3]),
}

/// A value as TOML has it.
#[derive(Deserialize)]
#[serde(
    untagged,
    expecting = "a number, true, false or a colour such as \"#7aa2f7\""
)]
enum Raw {
    Bool(bool),
    Int(i64),
    /// A whole number above the largest `i64`, which would else be read as a float.
    Big(u64),
    Float(f64),
    Text(String),
}

impl TryFrom<Raw> for Value {
    type Error = String;

    fn try_from(raw: Raw) -> Result<Self, String> {
        Ok(match raw {
            Raw::Bool(value) => Self::Bool(value),
            Raw::Int(value) => Self::Int(value),
            Raw::Big(value) => return Err(format!("{value} is too large for a shader")),
            Raw::Float(value) => Self::Float(value),
            Raw::Text(text) => {
                let digits = text.strip_prefix('#').filter(|digits| {
                    digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit())
                });
                let colour = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok());
                let [_, red, green, blue] = colour
                    .ok_or_else(|| format!("`{text}` is not a colour such as \"#7aa2f7\""))?
                    .to_be_bytes();
                Self::Colour([red, green, blue])
            }
        })
    }
}

impl Value {
    /// The kind of the value, in the words of a message.
    fn kind(self) -> &'static str {
        match self {
            Self::Bool(_) => "true or false",
            Self::Int(_) => "a whole number",
            Self::Float(_) => "a number",
            Self::Colour(_) => "a colour",
        }
    }

    /// This value in the kind of `other`. A whole number is also a number with a fraction.
    fn like(self, other: Value) -> Option<Value> {
        match (self, other) {
            (Self::Int(value), Self::Float(_)) => Some(Self::Float(value as f64)),
            _ if std::mem::discriminant(&self) == std::mem::discriminant(&other) => Some(self),
            _ => None,
        }
    }
}

impl Manifest {
    /// Takes the values that the settings give to a wallpaper with the folder name `name`.
    /// The result has a line for each value of the wallpaper's own table that does not fit.
    pub fn apply(&mut self, name: Option<&str>, values: &Values) -> Vec<String> {
        let own = name.and_then(|name| Some((name, values.own.get(name)?)));
        let own = own.iter().flat_map(|(name, table)| {
            let entries = table.iter();
            entries.map(move |(key, value)| (Some(*name), key, *value))
        });
        let all = values.all.iter().map(|(key, value)| (None, key, *value));
        let mut notes = Vec::new();
        for (table, key, given) in all.chain(own) {
            let had = self.define.get(key).copied();
            match (had.and_then(|had| given.like(had)), table) {
                (Some(value), _) => {
                    self.define.insert(key.clone(), value);
                }
                // A value of `[values]` is for the wallpapers that have it.
                (None, None) => {}
                (None, Some(name)) => notes.push(match had {
                    Some(had) => format!(
                        "[wallpaper.{name}] of the settings: `{key}` must be {}",
                        had.kind()
                    ),
                    None => format!(
                        "[wallpaper.{name}] of the settings: the wallpaper has no value `{key}`"
                    ),
                }),
            }
        }
        notes
    }

    /// The name of each `[define]` value and its text in a shader of `language`.
    #[must_use]
    pub fn values(&self, language: Language) -> Vec<(String, String)> {
        let text = |value: &Value| match value {
            Value::Bool(value) => value.to_string(),
            Value::Int(value) => value.to_string(),
            // The debug form keeps the point of a float: 1.0, not 1.
            Value::Float(value) => format!("{value:?}"),
            Value::Colour(colour) => {
                let [red, green, blue] = colour.map(|byte| f32::from(byte) / 255.0);
                // WGSL needs the type: a plain vec3 of three numbers has no fixed one.
                let kind = match language {
                    Language::Wgsl => "vec3<f32>",
                    Language::Glsl => "vec3",
                };
                format!("{kind}({red:?}, {green:?}, {blue:?})")
            }
        };
        let pairs = self.define.iter();
        pairs
            .map(|(name, value)| (name.clone(), text(value)))
            .collect()
    }
}

/// Reads the text of a manifest.
pub fn parse(text: &str) -> Result<Manifest, String> {
    let manifest: Manifest = toml::from_str(text).map_err(|e| e.to_string())?;
    plain_path(&manifest.shader)?;
    for (name, value) in &manifest.define {
        check("[define]", name, *value)?;
    }
    Ok(manifest)
}

/// Refuses a value of `table` that a shader cannot have.
pub(crate) fn check(table: &str, name: &str, value: Value) -> Result<(), String> {
    let mut letters = name.chars();
    let first = letters
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    if !first || !letters.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!(
            "`{name}` in {table} is not a name for a shader value"
        ));
    }
    // A shader has numbers of 32 bits.
    let fits = match value {
        Value::Bool(_) | Value::Colour(_) => true,
        Value::Int(value) => i32::try_from(value).is_ok(),
        Value::Float(value) => (value as f32).is_finite(),
    };
    if !fits {
        return Err(format!("`{name}` in {table} is too large for a shader"));
    }
    Ok(())
}

/// Reads a manifest. Its shader path counts from the folder of the manifest.
pub fn load(path: &Path) -> Result<Manifest, std::io::Error> {
    let text = std::fs::read_to_string(path)?;
    let mut manifest = parse(&text).map_err(std::io::Error::other)?;
    if let Some(folder) = path.parent() {
        manifest.shader = folder.join(&manifest.shader);
    }
    Ok(manifest)
}

/// The manifest that `path` stands for: `path` is a wallpaper folder or a `.toml` file.
#[must_use]
pub fn of(path: &Path) -> Option<PathBuf> {
    if path.is_dir() {
        Some(path.join(FILE))
    } else {
        (path.extension()?.eq_ignore_ascii_case("toml")).then(|| path.to_path_buf())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAR: &str = "\
name = \"Star Nest\"
author = \"Pablo Roman Andrioli\"
license = \"MIT\"
source = \"https://www.shadertoy.com/view/XlfGRj\"
shader = \"star-nest.glsl\"

[define]
mousespeed = 0.25
steps = 20
fast = true
zoom = 1.0
";

    #[test]
    fn a_manifest_with_each_key_is_read() {
        let manifest = parse(STAR).unwrap();
        assert_eq!(manifest.name.as_deref(), Some("Star Nest"));
        assert_eq!(manifest.author.as_deref(), Some("Pablo Roman Andrioli"));
        assert_eq!(manifest.license.as_deref(), Some("MIT"));
        assert_eq!(
            manifest.source.as_deref(),
            Some("https://www.shadertoy.com/view/XlfGRj")
        );
        assert_eq!(manifest.shader, PathBuf::from("star-nest.glsl"));
        assert_eq!(manifest.define["mousespeed"], Value::Float(0.25));
        assert_eq!(manifest.define["steps"], Value::Int(20));
        assert_eq!(manifest.define["fast"], Value::Bool(true));
    }

    #[test]
    fn only_the_shader_is_needed() {
        let manifest = parse("shader = \"a.wgsl\"").unwrap();
        assert_eq!(manifest.name, None);
        assert!(manifest.define.is_empty());
        assert!(parse("name = \"a\"").unwrap_err().contains("shader"));
        assert!(
            parse("shader = \"a.wgsl\"\nnope = 1")
                .unwrap_err()
                .contains("line 2")
        );
    }

    #[test]
    fn each_value_has_its_text_for_a_shader() {
        let values = parse(STAR).unwrap().values(Language::Glsl);
        let pairs: Vec<_> = values
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect();
        assert_eq!(
            pairs,
            [
                ("fast", "true"),
                ("mousespeed", "0.25"),
                ("steps", "20"),
                ("zoom", "1.0")
            ]
        );
    }

    #[test]
    fn a_colour_is_a_vector_of_the_shader_language() {
        let manifest = parse("shader = \"a.wgsl\"\n[define]\naccent = \"#FF8000\"\n").unwrap();
        assert_eq!(manifest.define["accent"], Value::Colour([255, 128, 0]));
        let text = |language| manifest.values(language)[0].1.clone();
        assert_eq!(text(Language::Wgsl), "vec3<f32>(1.0, 0.5019608, 0.0)");
        assert_eq!(text(Language::Glsl), "vec3(1.0, 0.5019608, 0.0)");
    }

    #[test]
    fn a_value_needs_a_shader_name_and_a_number_or_a_truth_value() {
        for (define, part) in [
            ("\"two words\" = 1", "not a name"),
            ("\"1st\" = 1", "not a name"),
            ("\"a;b\" = 1", "not a name"),
            ("a = \"text\"", "`text` is not a colour"),
            ("a = \"#12345\"", "is not a colour"),
            ("a = \"#12345g\"", "is not a colour"),
            ("a = \"#+12345\"", "is not a colour"),
            ("a = [1, 2]", "a number, true, false or a colour"),
            ("a = inf", "too large"),
            ("a = nan", "too large"),
            ("a = 1e39", "too large"),
            ("a = 5000000000", "too large"),
            ("a = 9223372036854775808", "too large"),
        ] {
            let error = parse(&format!("shader = \"a.glsl\"\n[define]\n{define}\n")).unwrap_err();
            assert!(error.contains(part), "{define}: {error}");
        }
    }

    #[test]
    fn the_settings_give_values_to_a_wallpaper_that_has_them() {
        let text = "shader = \"a.wgsl\"\n[define]\nspeed = 6.0\nsteps = 20\nfast = true\n\
                    accent = \"#7aa2f7\"\n";
        let settings = "[values]\nspeed = 2\naccent = \"#ff8000\"\nother = 1\nfast = 3\n\
                        [wallpaper.massif]\nspeed = 3.5\nsteps = 2.5\nnope = 1\n\
                        [wallpaper.upland]\nspeed = 9.0\n";
        let values = crate::settings::parse(settings).unwrap().values;
        let mut manifest = parse(text).unwrap();
        let notes = manifest.apply(Some("massif"), &values);
        assert_eq!(manifest.define["speed"], Value::Float(3.5));
        assert_eq!(manifest.define["accent"], Value::Colour([255, 128, 0]));
        assert_eq!(manifest.define["steps"], Value::Int(20));
        assert_eq!(manifest.define["fast"], Value::Bool(true));
        assert_eq!(manifest.define.len(), 4);
        assert_eq!(
            notes,
            [
                "[wallpaper.massif] of the settings: the wallpaper has no value `nope`",
                "[wallpaper.massif] of the settings: `steps` must be a whole number",
            ]
        );
        // A wallpaper with no table of its own takes `[values]`: a whole number for a float.
        let mut manifest = parse(text).unwrap();
        assert!(manifest.apply(Some("other"), &values).is_empty());
        assert_eq!(manifest.define["speed"], Value::Float(2.0));
        let mut manifest = parse(text).unwrap();
        assert!(manifest.apply(None, &Values::default()).is_empty());
        assert_eq!(manifest, parse(text).unwrap());
    }

    #[test]
    fn a_shader_path_in_double_quotes_is_an_error_when_it_has_escapes() {
        let error = parse("shader = \"shaders\\new.glsl\"").unwrap_err();
        assert!(error.contains("single quotes"), "{error}");
    }

    #[test]
    fn a_folder_or_a_toml_file_stands_for_a_manifest() {
        let folder = std::env::temp_dir().join(format!("kabe-manifest-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join(FILE);
        std::fs::write(&file, "shader = \"shaders/a.glsl\"\n").unwrap();
        let from_folder = of(&folder);
        let manifest = load(&file);
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(from_folder, Some(file.clone()));
        assert_eq!(of(&file), Some(file));
        assert_eq!(
            of(Path::new("WALLPAPER.TOML")),
            Some(PathBuf::from("WALLPAPER.TOML"))
        );
        assert_eq!(of(Path::new("a.glsl")), None);
        assert_eq!(of(Path::new("no-such-folder")), None);
        assert_eq!(manifest.unwrap().shader, folder.join("shaders/a.glsl"));
    }
}
