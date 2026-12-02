//! The commands that a second `kabe` sends to a run: one line of text each.

use std::path::PathBuf;

/// The start of an answer that reports a failure.
pub const ERROR: &str = "error: ";

/// Why a command has no line.
pub const UNSENDABLE: &str =
    "the path or the monitor name has a tab, a line break or text that is not UTF-8";

/// A command for the run that is active.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Draw another wallpaper, on the named monitor or on each one.
    Set {
        /// The shader file or the wallpaper folder, as a full path.
        wallpaper: PathBuf,
        /// The name of the monitor, as in `DISPLAY1` or `eDP-1`.
        monitor: Option<String>,
    },
    /// Draw nothing until `Resume`.
    Pause,
    /// Draw again after `Pause`.
    Resume,
    /// Say what each monitor draws.
    Status,
    /// End the run.
    Stop,
}

impl Command {
    /// The line that carries the command. `None` when a part has a tab or a line break.
    #[must_use]
    pub fn line(&self) -> Option<String> {
        let line = match self {
            Self::Set { wallpaper, monitor } => {
                let monitor = monitor.as_deref().unwrap_or_default();
                format!("set\t{monitor}\t{}", wallpaper.to_str()?)
            }
            Self::Pause => "pause".to_string(),
            Self::Resume => "resume".to_string(),
            Self::Status => "status".to_string(),
            Self::Stop => "stop".to_string(),
        };
        let parts = line.matches('\t').count();
        let plain =
            !line.contains(['\n', '\r']) && parts == 2 * usize::from(line.starts_with("set"));
        plain.then(|| line + "\n")
    }

    /// Reads a line that `line` wrote.
    #[must_use]
    pub fn parse(line: &str) -> Option<Self> {
        // A line with no end was cut, and a part of a path is no path.
        let mut parts = line.strip_suffix('\n')?.split('\t');
        let command = match (parts.next()?, parts.next(), parts.next()) {
            ("set", Some(monitor), Some(wallpaper)) if !wallpaper.is_empty() => Self::Set {
                wallpaper: PathBuf::from(wallpaper),
                monitor: (!monitor.is_empty()).then(|| monitor.to_string()),
            },
            ("pause", None, None) => Self::Pause,
            ("resume", None, None) => Self::Resume,
            ("status", None, None) => Self::Status,
            ("stop", None, None) => Self::Stop,
            _ => return None,
        };
        parts.next().is_none().then_some(command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(wallpaper: &str, monitor: Option<&str>) -> Command {
        Command::Set {
            wallpaper: PathBuf::from(wallpaper),
            monitor: monitor.map(str::to_string),
        }
    }

    #[test]
    fn each_command_comes_back_from_its_line() {
        for command in [
            set("C:/walls/star nest", None),
            set("/home/a/walls/star", Some("eDP-1")),
            Command::Pause,
            Command::Resume,
            Command::Status,
            Command::Stop,
        ] {
            let line = command.line().unwrap();
            assert!(line.ends_with('\n'), "{line:?}");
            assert_eq!(Command::parse(&line), Some(command));
        }
        assert_eq!(set("a.glsl", None).line().unwrap(), "set\t\ta.glsl\n");
    }

    #[test]
    fn a_part_with_a_tab_or_a_line_break_has_no_line() {
        assert_eq!(set("a\tb.glsl", None).line(), None);
        assert_eq!(set("a\nb.glsl", None).line(), None);
        assert_eq!(set("a.glsl", Some("DP\t1")).line(), None);
    }

    #[test]
    fn a_line_that_is_no_command_is_refused() {
        for line in [
            "",
            "\n",
            "play\n",
            "pause",
            "pause\tnow\n",
            "set\n",
            "set\t\t\n",
            "set\ta\n",
            "set\t\ta\tb\n",
            "set\t\ta.glsl",
        ] {
            assert_eq!(Command::parse(line), None, "{line:?}");
        }
    }
}
