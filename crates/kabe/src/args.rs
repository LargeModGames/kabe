//! The command line.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::PathBuf;

use kabe::aa::Aa;
use kabe::command::Command;
use kabe::pause::{OnBattery, Rules};
use kabe::settings::{Monitor, Settings, Values};
use kabe::surface::FULL_SCALE;

/// What the command line asks for.
#[derive(Debug, PartialEq)]
pub enum Parsed {
    /// Print [`HELP`] and exit.
    Help,
    /// Print the version and exit.
    Version,
    /// Draw a shader as the wallpaper.
    Run(Run),
    /// Draw one frame of a wallpaper off screen and save it as a picture.
    Shot(Shot),
    /// Send a command to the run that is active.
    Command(Command),
    /// End a run and remove its wallpaper windows.
    Restore,
}

/// The arguments of `kabe run`.
#[derive(Debug, Default, PartialEq)]
pub struct Run {
    /// The settings that the command line gives.
    pub settings: Settings,
    /// The run ends after this many seconds.
    pub seconds: Option<NonZeroU32>,
    /// The settings file to read in place of the one of the user.
    pub config: Option<PathBuf>,
}

/// The arguments of `kabe shot`.
#[derive(Debug, PartialEq, Eq)]
pub struct Shot {
    /// The shader file or the wallpaper folder.
    pub wallpaper: PathBuf,
    /// The PNG file to write.
    pub picture: PathBuf,
    /// The size of the picture in pixels.
    pub size: [u32; 2],
    /// The time of the frame in seconds.
    pub time: u32,
}

/// What a run draws and how.
#[derive(Debug, PartialEq)]
pub struct Plan {
    /// The shader file or the wallpaper folder of the main wallpaper.
    pub shader: PathBuf,
    /// The pause rules, with the main frame limit.
    pub rules: Rules,
    /// The render scale in percent.
    pub scale: NonZeroU32,
    /// The main anti-aliasing method.
    pub aa: Aa,
    /// What single monitors draw in place of the main wallpaper, limit and method, by name.
    pub monitors: BTreeMap<String, Monitor>,
    /// The values that the settings give to wallpapers.
    pub values: Values,
}

/// The plan of a run from the `given` command line and the settings `file`. `given` wins.
pub fn resolve(given: Settings, mut file: Settings) -> Result<Plan, String> {
    // A wallpaper, a frame limit or a method of the command line holds for each monitor.
    for monitor in file.monitors.values_mut() {
        if given.shader.is_some() {
            monitor.shader = None;
        }
        if given.fps.is_some() {
            monitor.fps = None;
        }
        if given.aa.is_some() {
            monitor.aa = None;
        }
    }
    let settings = given.or(file);
    let shader = settings
        .shader
        .ok_or("run needs a wallpaper: name one, or set `shader` in the settings file")?;
    let rules = Rules {
        fps: settings.fps.unwrap_or(DEFAULT_FPS),
        pause_covered: settings.pause_covered.unwrap_or(true),
        on_battery: settings.on_battery.unwrap_or(OnBattery::Pause),
    };
    Ok(Plan {
        shader,
        rules,
        scale: settings.scale.unwrap_or(FULL_SCALE),
        aa: settings.aa.unwrap_or_default(),
        monitors: settings.monitors,
        values: settings.values,
    })
}

/// The frame limit when `--fps` is not given.
pub const DEFAULT_FPS: NonZeroU32 = NonZeroU32::new(60).unwrap();

/// The `--help` text.
pub const HELP: &str = "\
kabe: live shader wallpapers

Usage: kabe run [WALLPAPER] [--fps N] [--seconds N] [--covered RULE]
                            [--battery RULE] [--scale N] [--aa METHOD]
                            [--config FILE]
       kabe shot <WALLPAPER> <PICTURE> [--size WxH] [--time S]
       kabe set <WALLPAPER> [--monitor NAME]
       kabe reload [--config FILE]
       kabe pause | resume | status | state | restore
       kabe [OPTIONS]

Commands:
  run [WALLPAPER]      draw a wallpaper on each monitor: a WGSL shader (.wgsl),
                       a GLSL shader in the Shadertoy form (.glsl, .frag), an
                       HLSL pixel shader (.hlsl), a folder with
                       wallpaper.toml, or the name of a wallpaper of the
                       library
  shot <WALLPAPER> <PICTURE>
                       draw one frame with no window and save it as a PNG
                       picture
  set <WALLPAPER>      draw another wallpaper in the run that is active: on
                       each monitor, or with --monitor on one (kabe status
                       shows the names)
  reload               make the run read its settings file again, or with
                       --config the file FILE
  pause, resume        stop the drawing of the run, and start it again
  status               say what each monitor of the run draws
  state                the same for a script: a line for the run and a line
                       for each monitor, with a tab between the parts
  restore              end a run and make the desktop normal again

Options for run:
      --fps N          limit the frame rate to N frames per second (default 60)
      --seconds N      end the run after N seconds
      --covered RULE   on a monitor that a full-screen or maximized window
                       covers: pause (default) or draw
      --battery RULE   on battery power: pause (default), draw, or N for a
                       limit of N frames per second
      --scale N        draw the picture at N percent of the monitor size and
                       scale it up: less work for the graphics card (default
                       100)
      --aa METHOD      smooth the edges of the picture: taa (default; blends
                       the frames), off, fxaa, smaa or ssaa (four points in
                       each pixel: four times the work)
      --config FILE    read the settings from FILE

Options for shot:
      --size WxH       the size of the picture in pixels (default 480x270)
      --time S         the time of the frame in whole seconds (default 10)

Library:
  A wallpaper with no folder part, as in `kabe run survey-massif`, is a name
  of the library: a folder in %APPDATA%\\kabe\\wallpapers (Windows) or in
  ~/.local/share/kabe/wallpapers (Linux), or one of the wallpapers that come
  with kabe. ./NAME is always a path.

Settings:
  The file kabe.toml in %APPDATA%\\kabe (Windows) or ~/.config/kabe (Linux)
  can set shader, fps, covered, battery, scale and aa. A table [monitor.NAME]
  sets shader, fps and aa for one monitor: NAME is as in the end line of a run
  (DISPLAY1, eDP-1). An option of the command wins, on each monitor. A table
  [values] gives its values to each wallpaper that has a value of that name,
  and a table [wallpaper.NAME] to the wallpaper in the folder NAME.

Options:
  -h, --help           print this help
  -V, --version        print the version
";

/// Reads the arguments after the program name.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Parsed, String> {
    let mut args = args.into_iter();
    match args.next().as_deref() {
        None | Some("-h" | "--help") => Ok(Parsed::Help),
        Some("-V" | "--version") => Ok(Parsed::Version),
        Some("run") => parse_run(args),
        Some("shot") => parse_shot(args),
        Some("set") => parse_set(args),
        Some("reload") => parse_reload(args),
        Some(word @ ("pause" | "resume" | "status" | "state")) => match args.next() {
            None => Ok(Parsed::Command(match word {
                "pause" => Command::Pause,
                "resume" => Command::Resume,
                "state" => Command::State,
                _ => Command::Status,
            })),
            Some(other) => Err(format!("unknown argument {other}")),
        },
        Some("restore") => match args.next() {
            None => Ok(Parsed::Restore),
            Some(other) => Err(format!("unknown argument {other}")),
        },
        Some(other) => Err(format!("unknown argument {other}")),
    }
}

fn parse_run(mut args: impl Iterator<Item = String>) -> Result<Parsed, String> {
    let mut run = Run::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--fps" => run.settings.fps = Some(positive(&mut args, "--fps")?),
            "--seconds" => run.seconds = Some(positive(&mut args, "--seconds")?),
            "--covered" => {
                run.settings.pause_covered = match args.next().as_deref() {
                    Some("pause") => Some(true),
                    Some("draw") => Some(false),
                    _ => return Err("--covered needs pause or draw".to_string()),
                }
            }
            "--battery" => {
                run.settings.on_battery = match args.next().as_deref() {
                    Some("pause") => Some(OnBattery::Pause),
                    Some("draw") => Some(OnBattery::Draw),
                    limit => Some(
                        limit
                            .and_then(|limit| limit.parse().ok())
                            .map(OnBattery::Limit)
                            .ok_or("--battery needs pause, draw or a whole number above zero")?,
                    ),
                }
            }
            "--scale" => {
                let scale = positive(&mut args, "--scale").ok();
                run.settings.scale = Some(
                    scale
                        .filter(|scale| *scale <= FULL_SCALE)
                        .ok_or("--scale needs a whole number from 1 to 100")?,
                );
            }
            "--aa" => {
                let aa = args.next().and_then(|name| Aa::from_name(&name));
                run.settings.aa = Some(aa.ok_or("--aa needs off, fxaa, smaa, ssaa or taa")?);
            }
            "--config" => {
                let file = args.next().ok_or("--config needs a settings file")?;
                run.config = Some(PathBuf::from(file));
            }
            _ if arg.starts_with('-') || run.settings.shader.is_some() => {
                return Err(format!("unknown argument {arg}"));
            }
            _ => run.settings.shader = Some(PathBuf::from(arg)),
        }
    }
    Ok(Parsed::Run(run))
}

fn parse_set(mut args: impl Iterator<Item = String>) -> Result<Parsed, String> {
    let mut wallpaper = None;
    let mut monitor = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--monitor" => {
                let name = args.next().filter(|name| !name.is_empty());
                monitor = Some(name.ok_or("--monitor needs the name of a monitor")?);
            }
            _ if arg.starts_with('-') || wallpaper.is_some() => {
                return Err(format!("unknown argument {arg}"));
            }
            _ => wallpaper = Some(PathBuf::from(arg)),
        }
    }
    let wallpaper = wallpaper.ok_or("set needs a wallpaper")?;
    Ok(Parsed::Command(Command::Set { wallpaper, monitor }))
}

fn parse_reload(mut args: impl Iterator<Item = String>) -> Result<Parsed, String> {
    let mut file = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" if file.is_none() => {
                let name = args.next().ok_or("--config needs a settings file")?;
                file = Some(PathBuf::from(name));
            }
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    Ok(Parsed::Command(Command::Reload { file }))
}

fn parse_shot(mut args: impl Iterator<Item = String>) -> Result<Parsed, String> {
    let mut paths = Vec::new();
    let mut size = [480, 270];
    let mut time = 10;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--size" => {
                let value = args.next().unwrap_or_default();
                let sides = value.split_once('x').and_then(|(width, height)| {
                    Some([width.parse::<NonZeroU32>().ok()?, height.parse().ok()?])
                });
                size = sides
                    .ok_or("--size needs a width and a height above zero, as in 480x270")?
                    .map(NonZeroU32::get);
            }
            "--time" => {
                let value = args.next().and_then(|value| value.parse().ok());
                time = value.ok_or("--time needs a whole number of seconds")?;
            }
            _ if arg.starts_with('-') || paths.len() == 2 => {
                return Err(format!("unknown argument {arg}"));
            }
            _ => paths.push(PathBuf::from(arg)),
        }
    }
    let mut paths = paths.into_iter();
    match (paths.next(), paths.next()) {
        (Some(wallpaper), Some(picture)) => Ok(Parsed::Shot(Shot {
            wallpaper,
            picture,
            size,
            time,
        })),
        _ => Err("shot needs a wallpaper and the name of the picture".to_string()),
    }
}

fn positive(args: &mut impl Iterator<Item = String>, name: &str) -> Result<NonZeroU32, String> {
    args.next()
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| format!("{name} needs a whole number above zero"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Result<Parsed, String> {
        parse(args.iter().map(|s| s.to_string()))
    }

    fn run(shader: Option<&str>, fps: Option<u32>, seconds: Option<u32>) -> Result<Parsed, String> {
        Ok(Parsed::Run(Run {
            settings: Settings {
                shader: shader.map(PathBuf::from),
                fps: fps.and_then(NonZeroU32::new),
                ..Settings::default()
            },
            seconds: seconds.and_then(NonZeroU32::new),
            config: None,
        }))
    }

    #[test]
    fn no_argument_prints_the_help() {
        assert_eq!(parse_strs(&[]), Ok(Parsed::Help));
    }

    #[test]
    fn help_and_version_flags_are_read() {
        assert_eq!(parse_strs(&["-h"]), Ok(Parsed::Help));
        assert_eq!(parse_strs(&["--help"]), Ok(Parsed::Help));
        assert_eq!(parse_strs(&["-V"]), Ok(Parsed::Version));
        assert_eq!(parse_strs(&["--version"]), Ok(Parsed::Version));
    }

    #[test]
    fn an_unknown_argument_is_an_error() {
        assert_eq!(
            parse_strs(&["--nope"]),
            Err("unknown argument --nope".to_string())
        );
    }

    #[test]
    fn help_names_every_flag() {
        for text in [
            "-h",
            "--help",
            "-V",
            "--version",
            "run",
            "shot",
            "set <WALLPAPER>",
            "--monitor",
            "pause, resume",
            "status",
            "state ",
            "reload ",
            "restore",
            "--size",
            "--time",
            "--fps",
            "--seconds",
            "--covered",
            "--battery",
            "--scale",
            "--config",
            "Library:",
        ] {
            assert!(HELP.contains(text), "{text}");
        }
    }

    #[test]
    fn run_reads_the_shader() {
        assert_eq!(
            parse_strs(&["run", "a.wgsl"]),
            run(Some("a.wgsl"), None, None)
        );
        assert_eq!(parse_strs(&["run"]), run(None, None, None));
    }

    #[test]
    fn run_reads_its_options_before_and_after_the_shader() {
        assert_eq!(
            parse_strs(&["run", "--fps", "30", "a.wgsl", "--seconds", "5"]),
            run(Some("a.wgsl"), Some(30), Some(5))
        );
    }

    #[test]
    fn run_reads_the_name_of_a_settings_file() {
        match parse_strs(&["run", "--config", "my.toml"]) {
            Ok(Parsed::Run(run)) => assert_eq!(run.config, Some(PathBuf::from("my.toml"))),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            parse_strs(&["run", "--config"]),
            Err("--config needs a settings file".to_string())
        );
    }

    #[test]
    fn the_command_line_wins_over_the_settings_file() {
        let given = Settings {
            fps: NonZeroU32::new(30),
            aa: Some(Aa::Taa),
            ..Settings::default()
        };
        let file = Settings {
            shader: Some(PathBuf::from("a.glsl")),
            fps: NonZeroU32::new(144),
            pause_covered: Some(false),
            on_battery: Some(OnBattery::Draw),
            scale: NonZeroU32::new(50),
            aa: Some(Aa::Smaa),
            ..Settings::default()
        };
        let rules = Rules {
            fps: NonZeroU32::new(30).unwrap(),
            pause_covered: false,
            on_battery: OnBattery::Draw,
        };
        let plan = Plan {
            shader: PathBuf::from("a.glsl"),
            rules,
            scale: NonZeroU32::new(50).unwrap(),
            aa: Aa::Taa,
            monitors: BTreeMap::new(),
            values: Values::default(),
        };
        assert_eq!(resolve(given, file), Ok(plan));
    }

    #[test]
    fn a_value_of_the_command_line_holds_for_each_monitor() {
        let table = Monitor {
            shader: Some(PathBuf::from("b.wgsl")),
            fps: NonZeroU32::new(30),
            aa: Some(Aa::Fxaa),
        };
        let file = || Settings {
            shader: Some(PathBuf::from("a.glsl")),
            monitors: BTreeMap::from([("DISPLAY2".to_string(), table.clone())]),
            ..Settings::default()
        };
        let plain = resolve(Settings::default(), file()).unwrap();
        assert_eq!(plain.monitors["DISPLAY2"], table);
        let given = Settings {
            shader: Some(PathBuf::from("c.glsl")),
            ..Settings::default()
        };
        let with_shader = resolve(given, file()).unwrap();
        assert_eq!(with_shader.shader, PathBuf::from("c.glsl"));
        assert_eq!(with_shader.monitors["DISPLAY2"].shader, None);
        assert_eq!(with_shader.monitors["DISPLAY2"].fps, NonZeroU32::new(30));
        let given = Settings {
            fps: NonZeroU32::new(144),
            ..Settings::default()
        };
        let with_fps = resolve(given, file()).unwrap();
        assert_eq!(with_fps.monitors["DISPLAY2"].fps, None);
        assert_eq!(with_fps.monitors["DISPLAY2"].shader, table.shader);
        let given = Settings {
            aa: Some(Aa::Ssaa),
            ..Settings::default()
        };
        let with_aa = resolve(given, file()).unwrap();
        assert_eq!(with_aa.monitors["DISPLAY2"].aa, None);
        assert_eq!(with_aa.monitors["DISPLAY2"].fps, table.fps);
    }

    #[test]
    fn run_reads_the_anti_aliasing_method() {
        let aa = |value| match parse_strs(&["run", "a.wgsl", "--aa", value]) {
            Ok(Parsed::Run(run)) => Ok(run.settings.aa),
            Ok(other) => panic!("{other:?}"),
            Err(error) => Err(error),
        };
        assert_eq!(aa("smaa"), Ok(Some(Aa::Smaa)));
        assert_eq!(aa("off"), Ok(Some(Aa::Off)));
        assert_eq!(
            aa("msaa"),
            Err("--aa needs off, fxaa, smaa, ssaa or taa".to_string())
        );
    }

    #[test]
    fn a_run_with_no_settings_has_the_defaults_and_needs_a_shader() {
        let given = Settings {
            shader: Some(PathBuf::from("a.wgsl")),
            ..Settings::default()
        };
        let rules = Rules {
            fps: NonZeroU32::new(60).unwrap(),
            pause_covered: true,
            on_battery: OnBattery::Pause,
        };
        let plan = Plan {
            shader: PathBuf::from("a.wgsl"),
            rules,
            scale: NonZeroU32::new(100).unwrap(),
            aa: Aa::Taa,
            monitors: BTreeMap::new(),
            values: Values::default(),
        };
        assert_eq!(resolve(given, Settings::default()), Ok(plan));
        let error = resolve(Settings::default(), Settings::default()).unwrap_err();
        assert!(error.starts_with("run needs a wallpaper"), "{error}");
    }

    #[test]
    fn run_rejects_a_number_that_is_not_above_zero() {
        for value in ["0", "-1", "1.5", "fast"] {
            assert_eq!(
                parse_strs(&["run", "a.wgsl", "--fps", value]),
                Err("--fps needs a whole number above zero".to_string())
            );
        }
        assert_eq!(
            parse_strs(&["run", "a.wgsl", "--seconds"]),
            Err("--seconds needs a whole number above zero".to_string())
        );
    }

    #[test]
    fn run_rejects_a_second_shader_and_an_unknown_option() {
        assert_eq!(
            parse_strs(&["run", "a.wgsl", "b.wgsl"]),
            Err("unknown argument b.wgsl".to_string())
        );
        assert_eq!(
            parse_strs(&["run", "a.wgsl", "--nope"]),
            Err("unknown argument --nope".to_string())
        );
    }

    #[test]
    fn run_reads_the_rule_for_a_covered_monitor() {
        let covered = |rule| match parse_strs(&["run", "a.wgsl", "--covered", rule]) {
            Ok(Parsed::Run(run)) => Ok(run.settings.pause_covered),
            other => Err(format!("{other:?}")),
        };
        assert_eq!(covered("pause"), Ok(Some(true)));
        assert_eq!(covered("draw"), Ok(Some(false)));
        for args in [
            &["run", "a.wgsl", "--covered", "maybe"][..],
            &["run", "a.wgsl", "--covered"],
        ] {
            assert_eq!(
                parse_strs(args),
                Err("--covered needs pause or draw".to_string())
            );
        }
    }

    #[test]
    fn run_reads_the_rule_for_battery_power() {
        let battery = |rule| match parse_strs(&["run", "a.wgsl", "--battery", rule]) {
            Ok(Parsed::Run(run)) => Ok(run.settings.on_battery),
            other => Err(format!("{other:?}")),
        };
        assert_eq!(battery("pause"), Ok(Some(OnBattery::Pause)));
        assert_eq!(battery("draw"), Ok(Some(OnBattery::Draw)));
        assert_eq!(
            battery("30"),
            Ok(Some(OnBattery::Limit(NonZeroU32::new(30).unwrap())))
        );
        for args in [
            &["run", "a.wgsl", "--battery", "0"][..],
            &["run", "a.wgsl", "--battery", "low"],
            &["run", "a.wgsl", "--battery"],
        ] {
            assert_eq!(
                parse_strs(args),
                Err("--battery needs pause, draw or a whole number above zero".to_string())
            );
        }
    }

    #[test]
    fn run_reads_the_render_scale() {
        let scale = |value| match parse_strs(&["run", "a.wgsl", "--scale", value]) {
            Ok(Parsed::Run(run)) => Ok(run.settings.scale),
            other => Err(format!("{other:?}")),
        };
        assert_eq!(scale("50"), Ok(NonZeroU32::new(50)));
        assert_eq!(scale("100"), Ok(NonZeroU32::new(100)));
        for args in [
            &["run", "a.wgsl", "--scale", "0"][..],
            &["run", "a.wgsl", "--scale", "101"],
            &["run", "a.wgsl", "--scale", "0.5"],
            &["run", "a.wgsl", "--scale"],
        ] {
            assert_eq!(
                parse_strs(args),
                Err("--scale needs a whole number from 1 to 100".to_string())
            );
        }
    }

    #[test]
    fn shot_reads_its_paths_and_options() {
        let shot = |size, time| {
            Ok(Parsed::Shot(Shot {
                wallpaper: PathBuf::from("walls/star"),
                picture: PathBuf::from("star.png"),
                size,
                time,
            }))
        };
        assert_eq!(
            parse_strs(&["shot", "walls/star", "star.png"]),
            shot([480, 270], 10)
        );
        assert_eq!(
            parse_strs(&[
                "shot",
                "--size",
                "1920x1080",
                "walls/star",
                "--time",
                "0",
                "star.png"
            ]),
            shot([1920, 1080], 0)
        );
    }

    #[test]
    fn shot_rejects_a_wrong_call() {
        let needs = "shot needs a wallpaper and the name of the picture".to_string();
        assert_eq!(parse_strs(&["shot"]), Err(needs.clone()));
        assert_eq!(parse_strs(&["shot", "a.wgsl"]), Err(needs));
        assert_eq!(
            parse_strs(&["shot", "a.wgsl", "a.png", "b.png"]),
            Err("unknown argument b.png".to_string())
        );
        for size in ["480", "0x270", "480x", "480x270x3", "ax270"] {
            assert_eq!(
                parse_strs(&["shot", "a.wgsl", "a.png", "--size", size]),
                Err("--size needs a width and a height above zero, as in 480x270".to_string())
            );
        }
        for args in [
            &["shot", "a.wgsl", "a.png", "--time", "1.5"][..],
            &["shot", "a.wgsl", "a.png", "--time"],
        ] {
            assert_eq!(
                parse_strs(args),
                Err("--time needs a whole number of seconds".to_string())
            );
        }
    }

    #[test]
    fn the_commands_for_a_run_are_read() {
        let set = |monitor: Option<&str>| {
            Ok(Parsed::Command(Command::Set {
                wallpaper: PathBuf::from("walls/star"),
                monitor: monitor.map(str::to_string),
            }))
        };
        assert_eq!(parse_strs(&["set", "walls/star"]), set(None));
        assert_eq!(
            parse_strs(&["set", "--monitor", "DISPLAY2", "walls/star"]),
            set(Some("DISPLAY2"))
        );
        assert_eq!(parse_strs(&["pause"]), Ok(Parsed::Command(Command::Pause)));
        assert_eq!(
            parse_strs(&["resume"]),
            Ok(Parsed::Command(Command::Resume))
        );
        assert_eq!(
            parse_strs(&["status"]),
            Ok(Parsed::Command(Command::Status))
        );
        assert_eq!(parse_strs(&["state"]), Ok(Parsed::Command(Command::State)));
        let reload = |file: Option<&str>| {
            Ok(Parsed::Command(Command::Reload {
                file: file.map(PathBuf::from),
            }))
        };
        assert_eq!(parse_strs(&["reload"]), reload(None));
        assert_eq!(
            parse_strs(&["reload", "--config", "draft.toml"]),
            reload(Some("draft.toml"))
        );
        assert_eq!(
            parse_strs(&["reload", "--config"]),
            Err("--config needs a settings file".to_string())
        );
        for args in [
            &["reload", "draft.toml"][..],
            &["reload", "--config", "a.toml", "b.toml"],
        ] {
            let error = parse_strs(args).unwrap_err();
            assert!(error.starts_with("unknown argument "), "{error}");
        }
        assert_eq!(
            parse_strs(&["set"]),
            Err("set needs a wallpaper".to_string())
        );
        for args in [
            &["set", "a.wgsl", "--monitor"][..],
            &["set", "a.wgsl", "--monitor", ""],
        ] {
            assert_eq!(
                parse_strs(args),
                Err("--monitor needs the name of a monitor".to_string())
            );
        }
        assert_eq!(
            parse_strs(&["set", "a.wgsl", "b.wgsl"]),
            Err("unknown argument b.wgsl".to_string())
        );
        assert_eq!(
            parse_strs(&["pause", "now"]),
            Err("unknown argument now".to_string())
        );
    }

    #[test]
    fn restore_takes_no_argument() {
        assert_eq!(parse_strs(&["restore"]), Ok(Parsed::Restore));
        assert_eq!(
            parse_strs(&["restore", "now"]),
            Err("unknown argument now".to_string())
        );
    }
}
