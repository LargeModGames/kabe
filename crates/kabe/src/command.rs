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
    /// Say what the run draws, in the form of [`State`].
    State,
    /// Read the settings again: from this file, or from the file of the start.
    Reload {
        /// The settings file, as a full path.
        file: Option<PathBuf>,
    },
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
            Self::State => "state".to_string(),
            Self::Reload { file: None } => "reload".to_string(),
            Self::Reload { file: Some(file) } => format!("reload\t{}", file.to_str()?),
            Self::Stop => "stop".to_string(),
        };
        let parts = match self {
            Self::Set { .. } => 3,
            Self::Reload { file: Some(_) } => 2,
            _ => 1,
        };
        let plain = !line.contains(['\n', '\r']) && line.split('\t').count() == parts;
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
            ("state", None, None) => Self::State,
            ("reload", None, None) => Self::Reload { file: None },
            ("reload", Some(file), None) if !file.is_empty() => Self::Reload {
                file: Some(PathBuf::from(file)),
            },
            ("stop", None, None) => Self::Stop,
            _ => return None,
        };
        parts.next().is_none().then_some(command)
    }
}

/// What a run draws: the answer of [`Command::State`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// The render scale of the run in percent.
    pub scale: u32,
    /// A `pause` command holds the run.
    pub paused: bool,
    /// The monitors of the run.
    pub monitors: Vec<Monitor>,
}

/// One monitor of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Monitor {
    /// The name of the monitor, as in `DISPLAY1` or `eDP-1`.
    pub name: String,
    /// The size of the monitor in pixels.
    pub size: [u32; 2],
    /// The frame limit in frames per second.
    pub fps: u32,
    /// The monitor draws nothing now.
    pub paused: bool,
    /// The part of the monitor that no bar of the system covers, in its pixels: left, top,
    /// right, bottom.
    pub free: [u32; 4],
    /// The wallpaper: its folder, its manifest or its shader file, as a full path.
    pub wallpaper: PathBuf,
}

impl State {
    /// The answer that carries the state: a line for the run, then a line for each monitor.
    /// The parts of a line have a tab between them.
    #[must_use]
    pub fn text(&self) -> String {
        let word = |paused| if paused { "paused" } else { "drawing" };
        let mut text = format!("run\t{}\t{}\n", self.scale, word(self.paused));
        for monitor in &self.monitors {
            let [width, height] = monitor.size;
            let [left, top, right, bottom] = monitor.free;
            text += &format!(
                "monitor\t{}\t{width}x{height}\t{}\t{}\t{left},{top},{right},{bottom}\t{}\n",
                monitor.name,
                monitor.fps,
                word(monitor.paused),
                monitor.wallpaper.display()
            );
        }
        text
    }

    /// Reads an answer that `text` wrote.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let paused = |word: &str| match word {
            "paused" => Some(true),
            "drawing" => Some(false),
            _ => None,
        };
        let mut lines = text.lines();
        let run: Vec<&str> = lines.next()?.split('\t').collect();
        let ["run", scale, word] = run[..] else {
            return None;
        };
        let monitor = |line: &str| {
            // The path is the last part, so a tab in it does no harm.
            let parts: Vec<&str> = line.splitn(7, '\t').collect();
            let ["monitor", name, size, fps, word, free, wallpaper] = parts[..] else {
                return None;
            };
            let (width, height) = size.split_once('x')?;
            let mut sides = free.split(',').map(|side| side.parse().ok());
            let free = [
                sides.next()??,
                sides.next()??,
                sides.next()??,
                sides.next()??,
            ];
            if sides.next().is_some() {
                return None;
            }
            Some(Monitor {
                name: name.to_string(),
                size: [width.parse().ok()?, height.parse().ok()?],
                fps: fps.parse().ok()?,
                paused: paused(word)?,
                free,
                wallpaper: PathBuf::from(wallpaper),
            })
        };
        Some(Self {
            scale: scale.parse().ok()?,
            paused: paused(word)?,
            monitors: lines.map(monitor).collect::<Option<_>>()?,
        })
    }
}

/// The pipe of this user for the commands of a second kabe.
#[cfg(windows)]
pub fn pipe_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    format!(r"\\.\pipe\kabe-{user}")
}

/// The socket of this user for the commands of a second kabe.
#[cfg(target_os = "linux")]
pub fn socket_path() -> Result<PathBuf, String> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
    Ok(PathBuf::from(dir).join("kabe.sock"))
}

/// Sends a command to the run through its pipe and gives the answer.
#[cfg(windows)]
pub fn send(command: &Command) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::os::windows::fs::OpenOptionsExt;
    use std::time::Duration;

    let line = command.line().ok_or(UNSENDABLE)?;
    let open = || {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            // SECURITY_IDENTIFICATION: the server of the pipe cannot act as this user.
            .security_qos_flags(0x0001_0000)
            .open(pipe_name())
    };
    // The pipe takes one client at a time. Error 231 says that it is busy, and a wallpaper
    // with a large shader can keep it busy for some seconds.
    let busy = |pipe: &std::io::Result<std::fs::File>| {
        pipe.as_ref().is_err_and(|e| e.raw_os_error() == Some(231))
    };
    let mut pipe = open();
    for _ in 0..200 {
        if !busy(&pipe) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        pipe = open();
    }
    let mut pipe = pipe.map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "no run is active".to_string(),
        _ if e.raw_os_error() == Some(231) => "the run is busy with another command".to_string(),
        _ => format!("cannot reach the run: {e}"),
    })?;
    let lost = |e: std::io::Error| format!("lost the run: {e}");
    pipe.write_all(line.as_bytes()).map_err(lost)?;
    let mut answer = Vec::new();
    let mut part = [0u8; 512];
    loop {
        match pipe.read(&mut part) {
            Ok(0) => break,
            Ok(count) => answer.extend_from_slice(&part[..count]),
            // The run closes its end after the answer, and that reads as an error.
            Err(_) if !answer.is_empty() => break,
            Err(e) => return Err(lost(e)),
        }
    }
    String::from_utf8(answer).map_err(|e| e.to_string())
}

/// Sends a command to the run through its socket and gives the answer.
#[cfg(target_os = "linux")]
pub fn send(command: &Command) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    let line = command.line().ok_or(UNSENDABLE)?;
    let mut stream = UnixStream::connect(socket_path()?).map_err(|_| "no run is active")?;
    // A run that hangs or is stopped never answers. A large shader can take some seconds.
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let mut answer = String::new();
    stream
        .write_all(line.as_bytes())
        .and_then(|()| stream.read_to_string(&mut answer))
        .map_err(|e| format!("the run gave no answer: {e}"))?;
    Ok(answer)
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
            Command::State,
            Command::Reload { file: None },
            Command::Reload {
                file: Some(PathBuf::from("C:/Users/a/kabe draft.toml")),
            },
            Command::Stop,
        ] {
            let line = command.line().unwrap();
            assert!(line.ends_with('\n'), "{line:?}");
            assert_eq!(Command::parse(&line), Some(command));
        }
        assert_eq!(set("a.glsl", None).line().unwrap(), "set\t\ta.glsl\n");
    }

    #[test]
    fn the_state_of_a_run_comes_back_from_its_text() {
        let monitor = |name: &str, paused, wallpaper: &str| Monitor {
            name: name.to_string(),
            size: [2560, 1440],
            fps: 60,
            paused,
            free: [0, 35, 2560, 1392],
            wallpaper: PathBuf::from(wallpaper),
        };
        let state = State {
            scale: 75,
            paused: false,
            monitors: vec![
                monitor("DISPLAY1", false, "C:/walls/star nest"),
                monitor("", true, "/home/a/walls/a\tb.glsl"),
            ],
        };
        let text = state.text();
        let start = "run\t75\tdrawing\nmonitor\tDISPLAY1\t2560x1440\t60\tdrawing\t0,35,2560,1392\t";
        assert!(text.starts_with(start), "{text}");
        assert_eq!(State::parse(&text), Some(state));
        let none = State {
            scale: 100,
            paused: true,
            monitors: Vec::new(),
        };
        assert_eq!(none.text(), "run\t100\tpaused\n");
        assert_eq!(State::parse(&none.text()), Some(none));
        for text in [
            "",
            "ok\n",
            "run\t100\n",
            "run\tfull\tdrawing\n",
            "run\t100\tdrawing\nmonitor\tA\t1x1\t60\tdrawing\t0,0,1,1\n",
            "run\t100\tdrawing\nmonitor\tA\t1x1\t60\tdrawing\ta.glsl\n",
            "run\t100\tdrawing\nmonitor\tA\t1x1\t60\tdrawing\t0,0,1\ta.glsl\n",
            "run\t100\tdrawing\nmonitor\tA\t1x1\t60\tdrawing\t0,0,1,1,1\ta.glsl\n",
            "run\t100\tdrawing\nmonitor\tA\t1920\t60\tdrawing\t0,0,1,1\ta.glsl\n",
            "run\t100\tdrawing\nscreen\tA\t1x1\t60\tdrawing\t0,0,1,1\ta.glsl\n",
        ] {
            assert_eq!(State::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_part_with_a_tab_or_a_line_break_has_no_line() {
        assert_eq!(set("a\tb.glsl", None).line(), None);
        assert_eq!(set("a\nb.glsl", None).line(), None);
        assert_eq!(set("a.glsl", Some("DP\t1")).line(), None);
        let reload = |file: &str| Command::Reload {
            file: Some(PathBuf::from(file)),
        };
        assert_eq!(reload("a\tb.toml").line(), None);
        assert_eq!(reload("a\nb.toml").line(), None);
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
            "reload\t\n",
            "reload\ta.toml\tb\n",
            "state\tnow\n",
        ] {
            assert_eq!(Command::parse(line), None, "{line:?}");
        }
    }
}
