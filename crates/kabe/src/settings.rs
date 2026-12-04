//! The settings file of a user.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::aa::Aa;
use crate::library::Library;
use crate::manifest::{self, Value};
use crate::pause::OnBattery;
use crate::surface::FULL_SCALE;

/// The values that the settings give to wallpapers, in place of those of their manifests.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Values {
    /// For each wallpaper that has a value of this name: the table `[values]`.
    pub all: BTreeMap<String, Value>,
    /// For one wallpaper, by the name of its folder: the tables `[wallpaper.NAME]`. They win.
    pub own: BTreeMap<String, BTreeMap<String, Value>>,
}

/// The settings of a run. A value that nobody gave is `None`.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Settings {
    /// The file of the wallpaper shader.
    pub shader: Option<PathBuf>,
    /// The frame limit in frames per second.
    pub fps: Option<NonZeroU32>,
    /// A monitor draws nothing while it is covered.
    pub pause_covered: Option<bool>,
    /// The rule for battery power.
    pub on_battery: Option<OnBattery>,
    /// The render scale in percent, from 1 to 100.
    pub scale: Option<NonZeroU32>,
    /// The anti-aliasing method.
    pub aa: Option<Aa>,
    /// What single monitors draw in place of `shader`, `fps` and `aa`, by the name of the
    /// monitor.
    pub monitors: BTreeMap<String, Monitor>,
    /// The values for wallpapers.
    pub values: Values,
}

/// The settings of one monitor: a table `[monitor.NAME]` of the settings file.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Monitor {
    /// The file of the wallpaper shader.
    pub shader: Option<PathBuf>,
    /// The frame limit in frames per second.
    pub fps: Option<NonZeroU32>,
    /// The anti-aliasing method.
    pub aa: Option<Aa>,
}

impl Settings {
    /// Takes each value that `self` does not have from `other`.
    #[must_use]
    pub fn or(self, other: Settings) -> Settings {
        Settings {
            shader: self.shader.or(other.shader),
            fps: self.fps.or(other.fps),
            pause_covered: self.pause_covered.or(other.pause_covered),
            on_battery: self.on_battery.or(other.on_battery),
            scale: self.scale.or(other.scale),
            aa: self.aa.or(other.aa),
            monitors: if self.monitors.is_empty() {
                other.monitors
            } else {
                self.monitors
            },
            values: if self.values == Values::default() {
                other.values
            } else {
                self.values
            },
        }
    }
}

/// The keys of the settings file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    shader: Option<PathBuf>,
    fps: Option<NonZeroU32>,
    covered: Option<Rule>,
    battery: Option<Battery>,
    scale: Option<NonZeroU32>,
    aa: Option<Aa>,
    #[serde(default)]
    monitor: BTreeMap<String, Monitor>,
    #[serde(default)]
    values: BTreeMap<String, Value>,
    #[serde(default)]
    wallpaper: BTreeMap<String, BTreeMap<String, Value>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Rule {
    Pause,
    Draw,
}

#[derive(Deserialize)]
#[serde(
    untagged,
    expecting = "\"pause\", \"draw\" or a whole number above zero"
)]
enum Battery {
    Rule(Rule),
    Limit(NonZeroU32),
}

/// Reads the text of a settings file.
pub fn parse(text: &str) -> Result<Settings, String> {
    let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
    // The names of the systems have no fixed case, so two tables must differ in more.
    let mut names: Vec<&String> = file.monitor.keys().collect();
    names.sort_by_key(|name| name.to_ascii_lowercase());
    if let Some(pair) = names
        .windows(2)
        .find(|pair| pair[0].eq_ignore_ascii_case(pair[1]))
    {
        return Err(format!(
            "the tables [monitor.{}] and [monitor.{}] name the same monitor",
            pair[0], pair[1]
        ));
    }
    let own = file.monitor.values().map(|monitor| &monitor.shader);
    for shader in own.chain([&file.shader]).flatten() {
        plain_path(shader)?;
    }
    if file.scale.is_some_and(|scale| scale > FULL_SCALE) {
        return Err("`scale` must be a whole number from 1 to 100".to_string());
    }
    for (name, value) in &file.values {
        manifest::check("[values]", name, *value)?;
    }
    for (wallpaper, table) in &file.wallpaper {
        for (name, value) in table {
            manifest::check(&format!("[wallpaper.{wallpaper}]"), name, *value)?;
        }
    }
    Ok(Settings {
        shader: file.shader,
        fps: file.fps,
        pause_covered: file.covered.map(|rule| matches!(rule, Rule::Pause)),
        on_battery: file.battery.map(|battery| match battery {
            Battery::Rule(Rule::Pause) => OnBattery::Pause,
            Battery::Rule(Rule::Draw) => OnBattery::Draw,
            Battery::Limit(limit) => OnBattery::Limit(limit),
        }),
        scale: file.scale,
        aa: file.aa,
        monitors: file.monitor,
        values: Values {
            all: file.values,
            own: file.wallpaper,
        },
    })
}

/// Refuses a `shader` path that got control characters from the escapes of TOML.
pub(crate) fn plain_path(shader: &Path) -> Result<(), String> {
    // "C:\new\rain.glsl" in double quotes is valid TOML with a line feed and a return in it.
    if shader.to_string_lossy().contains(char::is_control) {
        return Err(
            "`shader` has a control character: write a path with backslashes in single quotes"
                .to_string(),
        );
    }
    Ok(())
}

/// Reads a settings file. A `shader` value in it is a name of `library`, or a path that counts
/// from the folder of the file.
pub fn load(path: &Path, library: &Library) -> Result<Settings, std::io::Error> {
    let text = std::fs::read_to_string(path)?;
    let mut settings = parse(&text).map_err(std::io::Error::other)?;
    if let Some(folder) = path.parent() {
        let own = settings
            .monitors
            .values_mut()
            .map(|monitor| &mut monitor.shader);
        for shader in own.chain([&mut settings.shader]).flatten() {
            *shader = library.locate(shader, folder);
        }
    }
    Ok(settings)
}

/// The settings file of the user, from the environment that `var` reads.
pub fn user_path(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let config = user_folder(var, "XDG_CONFIG_HOME", ".config")?;
    Some(config.join("kabe").join("kabe.toml"))
}

/// A folder of the user: `%APPDATA%` on Windows, and on Linux the folder that the variable
/// `xdg` names, or `fallback` in the home folder.
pub(crate) fn user_folder(
    var: impl Fn(&str) -> Option<OsString>,
    xdg: &str,
    fallback: &str,
) -> Option<PathBuf> {
    let set = |name| {
        var(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if cfg!(windows) {
        set("APPDATA")
    } else {
        // A value that is not absolute does not count, as the XDG specification says.
        set(xdg)
            .filter(|folder| folder.is_absolute())
            .or_else(|| Some(set("HOME")?.join(fallback)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fps(rate: u32) -> Option<NonZeroU32> {
        NonZeroU32::new(rate)
    }

    #[test]
    fn a_file_with_each_key_is_read() {
        let text = "shader = 'a.glsl'\nfps = 30\ncovered = \"draw\"\nbattery = \"pause\"\n\
                    scale = 50\naa = \"smaa\"\n";
        assert_eq!(
            parse(text),
            Ok(Settings {
                shader: Some(PathBuf::from("a.glsl")),
                fps: fps(30),
                pause_covered: Some(false),
                on_battery: Some(OnBattery::Pause),
                scale: fps(50),
                aa: Some(Aa::Smaa),
                ..Settings::default()
            })
        );
        let error = parse("aa = \"msaa\"").unwrap_err();
        assert!(error.contains("expected one of"), "{error}");
    }

    #[test]
    fn each_key_is_optional() {
        assert_eq!(parse(""), Ok(Settings::default()));
        assert_eq!(
            parse("covered = \"pause\""),
            Ok(Settings {
                pause_covered: Some(true),
                ..Settings::default()
            })
        );
    }

    #[test]
    fn the_battery_rule_is_a_word_or_a_frame_limit() {
        let battery = |text: &str| parse(text).map(|settings| settings.on_battery);
        assert_eq!(battery("battery = \"draw\""), Ok(Some(OnBattery::Draw)));
        assert_eq!(
            battery("battery = 30"),
            Ok(Some(OnBattery::Limit(fps(30).unwrap())))
        );
        for text in ["battery = 0", "battery = \"low\"", "battery = 1.5"] {
            let error = battery(text).unwrap_err();
            assert!(error.contains("a whole number above zero"), "{error}");
        }
    }

    #[test]
    fn a_windows_path_in_double_quotes_is_an_error_when_it_has_escapes() {
        let error = parse("shader = \"C:\\new\\rain.glsl\"").unwrap_err();
        assert!(error.contains("single quotes"), "{error}");
        assert_eq!(
            parse("shader = 'C:\\new\\rain.glsl'").unwrap().shader,
            Some(PathBuf::from("C:\\new\\rain.glsl"))
        );
    }

    #[test]
    fn a_monitor_table_has_its_own_shader_and_frame_limit() {
        let text = "shader = \"a.glsl\"\n[monitor.DISPLAY2]\nshader = \"b.wgsl\"\nfps = 30\n\
                    aa = \"taa\"\n[monitor.\"eDP-1\"]\nfps = 24\n";
        let monitors = parse(text).unwrap().monitors;
        let display2 = Monitor {
            shader: Some(PathBuf::from("b.wgsl")),
            fps: fps(30),
            aa: Some(Aa::Taa),
        };
        assert_eq!(monitors["DISPLAY2"], display2);
        assert_eq!(monitors["eDP-1"].fps, fps(24));
        assert_eq!(monitors.len(), 2);
        let error = parse("[monitor.DISPLAY2]\nscale = 50\n").unwrap_err();
        assert!(error.contains("line 2"), "{error}");
        let error = parse("[monitor.DISPLAY2]\nshader = \"C:\\new.glsl\"\n").unwrap_err();
        assert!(error.contains("single quotes"), "{error}");
        let error = parse("[monitor.eDP-1]\nfps = 30\n[monitor.edp-1]\nfps = 24\n").unwrap_err();
        assert!(error.contains("name the same monitor"), "{error}");
    }

    #[test]
    fn the_render_scale_is_a_percent_from_1_to_100() {
        assert_eq!(parse("scale = 100").unwrap().scale, Some(FULL_SCALE));
        assert_eq!(parse("scale = 1").unwrap().scale, fps(1));
        assert!(parse("scale = 101").unwrap_err().contains("from 1 to 100"));
        assert!(parse("scale = 0").is_err());
        assert!(parse("scale = 0.5").is_err());
    }

    #[test]
    fn an_error_names_the_line() {
        for text in [
            "fps = 60\nnope = 1\n",
            "fps = 60\ncovered = \"maybe\"\n",
            "fps = 60\nfps = [1, 2\n",
        ] {
            let error = parse(text).unwrap_err();
            assert!(error.contains("line 2"), "{error}");
        }
        assert!(parse("fps = 0").unwrap_err().contains("line 1"));
    }

    #[test]
    fn a_value_that_is_given_wins_over_the_other_settings() {
        let given = Settings {
            fps: fps(30),
            ..Settings::default()
        };
        let other = Settings {
            shader: Some(PathBuf::from("a.wgsl")),
            fps: fps(144),
            pause_covered: Some(false),
            on_battery: None,
            scale: fps(75),
            aa: Some(Aa::Fxaa),
            monitors: BTreeMap::new(),
            values: Values {
                all: BTreeMap::from([("speed".to_string(), Value::Int(2))]),
                own: BTreeMap::new(),
            },
        };
        assert_eq!(
            given.or(other.clone()),
            Settings {
                fps: fps(30),
                ..other
            }
        );
    }

    #[test]
    fn the_tables_for_wallpapers_hold_shader_values() {
        let text = "[values]\naccent = \"#7aa2f7\"\nspeed = 2\n\
                    [wallpaper.survey-massif]\nspeed = 3.5\nfast = true\n";
        let values = parse(text).unwrap().values;
        assert_eq!(values.all["accent"], Value::Colour([122, 162, 247]));
        assert_eq!(values.all["speed"], Value::Int(2));
        assert_eq!(values.own["survey-massif"]["speed"], Value::Float(3.5));
        assert_eq!(values.own["survey-massif"]["fast"], Value::Bool(true));
        assert_eq!(parse("").unwrap().values, Values::default());
        for (text, part) in [
            ("[values]\na = \"blue\"\n", "line 2"),
            ("[values]\na = 5000000000\n", "`a` in [values] is too large"),
            (
                "[wallpaper.x]\n\"a b\" = 1\n",
                "`a b` in [wallpaper.x] is not a name",
            ),
            ("[wallpaper]\nx = 1\n", "line 2"),
        ] {
            let error = parse(text).unwrap_err();
            assert!(error.contains(part), "{text}: {error}");
        }
    }

    #[test]
    fn a_shader_path_counts_from_the_folder_of_the_file() {
        let folder = std::env::temp_dir().join(format!("kabe-settings-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("kabe.toml");
        let text = "shader = \"shaders/a.glsl\"\n[monitor.DISPLAY2]\nshader = \"b.wgsl\"\n";
        std::fs::write(&file, text).unwrap();
        let settings = load(&file, &Library::default());
        let missing = load(&folder.join("no.toml"), &Library::default());
        let _ = std::fs::remove_dir_all(&folder);
        let settings = settings.unwrap();
        assert_eq!(settings.shader, Some(folder.join("shaders/a.glsl")));
        assert_eq!(
            settings.monitors["DISPLAY2"].shader,
            Some(folder.join("b.wgsl"))
        );
        assert_eq!(missing.unwrap_err().kind(), std::io::ErrorKind::NotFound);
    }

    #[test]
    fn a_shader_name_comes_from_the_library() {
        let folder = std::env::temp_dir().join(format!("kabe-named-{}", std::process::id()));
        let library = Library {
            user: Some(folder.join("wallpapers")),
            shipped: None,
        };
        std::fs::create_dir_all(folder.join("wallpapers/massif")).unwrap();
        let file = folder.join("kabe.toml");
        let text = "shader = \"massif\"\n[monitor.DISPLAY2]\nshader = \"./massif\"\n";
        std::fs::write(&file, text).unwrap();
        let settings = load(&file, &library);
        let _ = std::fs::remove_dir_all(&folder);
        let settings = settings.unwrap();
        assert_eq!(
            settings.shader,
            Some(folder.join("wallpapers").join("massif"))
        );
        assert_eq!(
            settings.monitors["DISPLAY2"].shader,
            Some(folder.join("./massif"))
        );
    }

    #[test]
    fn the_user_file_is_in_the_config_folder_of_the_platform() {
        let var = |pairs: &'static [(&str, &str)]| {
            move |name: &str| {
                let value = pairs.iter().find(|(key, _)| *key == name)?.1;
                Some(OsString::from(value))
            }
        };
        let file = Path::new("kabe").join("kabe.toml");
        if cfg!(windows) {
            let path = user_path(var(&[("APPDATA", "C:/Users/a/AppData/Roaming")]));
            assert_eq!(
                path,
                Some(Path::new("C:/Users/a/AppData/Roaming").join(&file))
            );
        } else {
            let path = user_path(var(&[("XDG_CONFIG_HOME", "/x"), ("HOME", "/home/a")]));
            assert_eq!(path, Some(Path::new("/x").join(&file)));
            for unset in ["", "relative/folder"] {
                let path = user_path(move |name| match name {
                    "XDG_CONFIG_HOME" => Some(OsString::from(unset)),
                    "HOME" => Some(OsString::from("/home/a")),
                    _ => None,
                });
                assert_eq!(path, Some(Path::new("/home/a/.config").join(&file)));
            }
        }
        assert_eq!(user_path(var(&[])), None);
    }
}
