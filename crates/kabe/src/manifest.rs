//! The manifest of a wallpaper: the file `wallpaper.toml` in the folder of the wallpaper.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::settings::plain_path;

/// The name of the manifest in the folder of a wallpaper.
pub const FILE: &str = "wallpaper.toml";

/// What a wallpaper is and how it draws.
#[derive(Debug, PartialEq, Deserialize)]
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
#[serde(untagged, expecting = "a number, true or false")]
pub enum Value {
    /// `true` or `false`.
    Bool(bool),
    /// A whole number.
    Int(i64),
    /// A number with a fraction.
    Float(f64),
}

impl Manifest {
    /// The name of each `[define]` value and its text in a shader.
    #[must_use]
    pub fn values(&self) -> Vec<(String, String)> {
        let text = |value: &Value| match value {
            Value::Bool(value) => value.to_string(),
            Value::Int(value) => value.to_string(),
            // The debug form keeps the point of a float: 1.0, not 1.
            Value::Float(value) => format!("{value:?}"),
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
        let mut letters = name.chars();
        let first = letters
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
        if !first || !letters.all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!(
                "`{name}` in [define] is not a name for a shader value"
            ));
        }
        // A shader has numbers of 32 bits.
        let fits = match *value {
            Value::Bool(_) => true,
            Value::Int(value) => i32::try_from(value).is_ok(),
            Value::Float(value) => (value as f32).is_finite(),
        };
        if !fits {
            return Err(format!("`{name}` in [define] is too large for a shader"));
        }
    }
    Ok(manifest)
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
        let values = parse(STAR).unwrap().values();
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
    fn a_value_needs_a_shader_name_and_a_number_or_a_truth_value() {
        for (define, part) in [
            ("\"two words\" = 1", "not a name"),
            ("\"1st\" = 1", "not a name"),
            ("\"a;b\" = 1", "not a name"),
            ("a = \"text\"", "a number, true or false"),
            ("a = [1, 2]", "a number, true or false"),
            ("a = inf", "too large"),
            ("a = nan", "too large"),
            ("a = 1e39", "too large"),
            ("a = 5000000000", "too large"),
        ] {
            let error = parse(&format!("shader = \"a.glsl\"\n[define]\n{define}\n")).unwrap_err();
            assert!(error.contains(part), "{define}: {error}");
        }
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
