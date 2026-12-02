//! The command line.

use std::num::NonZeroU32;
use std::path::PathBuf;

use kabe::pause::OnBattery;

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    /// Print [`HELP`] and exit.
    Help,
    /// Print the version and exit.
    Version,
    /// Draw a shader as the wallpaper.
    Run(Run),
    /// End a run and remove its wallpaper windows.
    Restore,
}

/// The arguments of `kabe run`.
#[derive(Debug, PartialEq, Eq)]
pub struct Run {
    /// The file of the wallpaper shader.
    pub shader: PathBuf,
    /// The frame limit in frames per second.
    pub fps: NonZeroU32,
    /// The run ends after this many seconds.
    pub seconds: Option<NonZeroU32>,
    /// A monitor draws nothing while it is covered.
    pub pause_covered: bool,
    /// The rule for battery power.
    pub on_battery: OnBattery,
}

/// The frame limit when `--fps` is not given.
pub const DEFAULT_FPS: NonZeroU32 = NonZeroU32::new(60).unwrap();

/// The `--help` text.
pub const HELP: &str = "\
kabe: live shader wallpapers

Usage: kabe run <SHADER> [--fps N] [--seconds N] [--covered RULE]
                        [--battery RULE]
       kabe restore
       kabe [OPTIONS]

Commands:
  run <SHADER>         draw a shader as the wallpaper of each monitor: WGSL
                       (.wgsl), or GLSL in the Shadertoy form (.glsl, .frag)
  restore              end a run and make the desktop normal again

Options for run:
      --fps N          limit the frame rate to N frames per second (default 60)
      --seconds N      end the run after N seconds
      --covered RULE   on a monitor that a full-screen or maximized window
                       covers: pause (default) or draw
      --battery RULE   on battery power: pause (default), draw, or N for a
                       limit of N frames per second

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
        Some("restore") => match args.next() {
            None => Ok(Parsed::Restore),
            Some(other) => Err(format!("unknown argument {other}")),
        },
        Some(other) => Err(format!("unknown argument {other}")),
    }
}

fn parse_run(mut args: impl Iterator<Item = String>) -> Result<Parsed, String> {
    let mut shader = None;
    let mut fps = DEFAULT_FPS;
    let mut seconds = None;
    let mut pause_covered = true;
    let mut on_battery = OnBattery::Pause;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--fps" => fps = positive(&mut args, "--fps")?,
            "--seconds" => seconds = Some(positive(&mut args, "--seconds")?),
            "--covered" => {
                pause_covered = match args.next().as_deref() {
                    Some("pause") => true,
                    Some("draw") => false,
                    _ => return Err("--covered needs pause or draw".to_string()),
                }
            }
            "--battery" => {
                on_battery = match args.next().as_deref() {
                    Some("pause") => OnBattery::Pause,
                    Some("draw") => OnBattery::Draw,
                    limit => limit
                        .and_then(|limit| limit.parse().ok())
                        .map(OnBattery::Limit)
                        .ok_or("--battery needs pause, draw or a whole number above zero")?,
                }
            }
            _ if arg.starts_with('-') || shader.is_some() => {
                return Err(format!("unknown argument {arg}"));
            }
            _ => shader = Some(PathBuf::from(arg)),
        }
    }
    let shader = shader.ok_or("run needs a shader file")?;
    Ok(Parsed::Run(Run {
        shader,
        fps,
        seconds,
        pause_covered,
        on_battery,
    }))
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

    fn run(shader: &str, fps: u32, seconds: Option<u32>) -> Result<Parsed, String> {
        Ok(Parsed::Run(Run {
            shader: PathBuf::from(shader),
            fps: NonZeroU32::new(fps).unwrap(),
            seconds: seconds.map(|s| NonZeroU32::new(s).unwrap()),
            pause_covered: true,
            on_battery: OnBattery::Pause,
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
            "restore",
            "--fps",
            "--seconds",
            "--covered",
            "--battery",
        ] {
            assert!(HELP.contains(text), "{text}");
        }
    }

    #[test]
    fn run_reads_the_shader_with_the_default_limit() {
        assert_eq!(parse_strs(&["run", "a.wgsl"]), run("a.wgsl", 60, None));
    }

    #[test]
    fn run_reads_its_options_before_and_after_the_shader() {
        assert_eq!(
            parse_strs(&["run", "--fps", "30", "a.wgsl", "--seconds", "5"]),
            run("a.wgsl", 30, Some(5))
        );
    }

    #[test]
    fn run_without_a_shader_is_an_error() {
        assert_eq!(
            parse_strs(&["run", "--fps", "30"]),
            Err("run needs a shader file".to_string())
        );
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
            Ok(Parsed::Run(run)) => Ok(run.pause_covered),
            other => Err(other),
        };
        assert_eq!(covered("pause"), Ok(true));
        assert_eq!(covered("draw"), Ok(false));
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
            Ok(Parsed::Run(run)) => Ok(run.on_battery),
            other => Err(other),
        };
        assert_eq!(battery("pause"), Ok(OnBattery::Pause));
        assert_eq!(battery("draw"), Ok(OnBattery::Draw));
        assert_eq!(
            battery("30"),
            Ok(OnBattery::Limit(NonZeroU32::new(30).unwrap()))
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
    fn restore_takes_no_argument() {
        assert_eq!(parse_strs(&["restore"]), Ok(Parsed::Restore));
        assert_eq!(
            parse_strs(&["restore", "now"]),
            Err("unknown argument now".to_string())
        );
    }
}
