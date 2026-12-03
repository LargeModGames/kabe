//! The start of the renderer: the program `kabe` beside this one, with its output in a log
//! file. The run goes on when the window ends.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// The log file of a run that the window starts, from the environment that `var` reads.
pub fn log_path(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |name| {
        var(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let state = if cfg!(windows) {
        set("LOCALAPPDATA")
    } else {
        // A value that is not absolute does not count, as the XDG specification says.
        set("XDG_STATE_HOME")
            .filter(|state| state.is_absolute())
            .or_else(|| Some(set("HOME")?.join(".local/state")))
    };
    Some(state?.join("kabe").join("kabe.log"))
}

/// The renderer: the program `kabe` in the folder of this program.
pub fn renderer() -> Result<PathBuf, String> {
    let here = std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))?;
    let name = format!("kabe{}", std::env::consts::EXE_SUFFIX);
    let renderer = here.with_file_name(name);
    if !renderer.is_file() {
        return Err(format!("cannot find the renderer {}", renderer.display()));
    }
    Ok(renderer)
}

/// Starts a run with the settings of the user. Its output goes to the file `log`.
pub fn start(log: &Path) -> Result<Child, String> {
    let renderer = renderer()?;
    let cannot = |e: std::io::Error| format!("cannot write the log {}: {e}", log.display());
    if let Some(folder) = log.parent() {
        std::fs::create_dir_all(folder).map_err(cannot)?;
    }
    let output = std::fs::File::create(log).map_err(cannot)?;
    let errors = output.try_clone().map_err(cannot)?;
    let mut command = Command::new(&renderer);
    command
        .arg("run")
        .stdin(Stdio::null())
        .stdout(output)
        .stderr(errors);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: the renderer is a console program, and it must show no console.
        command.creation_flags(0x0800_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own process group, so a Ctrl+C in the terminal of the window does not end it.
        command.process_group(0);
    }
    command
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", renderer.display()))
}

/// The last line of the log: why a run ended.
pub fn last_line(log: &Path) -> Option<String> {
    let text = std::fs::read_to_string(log).ok()?;
    let line = text.lines().rev().find(|line| !line.trim().is_empty())?;
    Some(line.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_is_in_the_state_folder_of_the_platform() {
        let var = |pairs: &'static [(&str, &str)]| {
            move |name: &str| {
                let value = pairs.iter().find(|(key, _)| *key == name)?.1;
                Some(OsString::from(value))
            }
        };
        let file = Path::new("kabe").join("kabe.log");
        if cfg!(windows) {
            let path = log_path(var(&[("LOCALAPPDATA", "C:/Users/a/AppData/Local")]));
            assert_eq!(
                path,
                Some(Path::new("C:/Users/a/AppData/Local").join(&file))
            );
        } else {
            let path = log_path(var(&[("XDG_STATE_HOME", "/x"), ("HOME", "/home/a")]));
            assert_eq!(path, Some(Path::new("/x").join(&file)));
            let path = log_path(var(&[("XDG_STATE_HOME", "relative"), ("HOME", "/home/a")]));
            assert_eq!(path, Some(Path::new("/home/a/.local/state").join(&file)));
        }
        assert_eq!(log_path(var(&[])), None);
    }

    #[test]
    fn the_last_line_of_a_log_says_why_a_run_ended() {
        let log = std::env::temp_dir().join(format!("kabe-log-{}.log", std::process::id()));
        std::fs::write(&log, "monitor A: 1 frame\nkabe: run needs a wallpaper\n\n").unwrap();
        let line = last_line(&log);
        let _ = std::fs::remove_file(&log);
        assert_eq!(line.as_deref(), Some("kabe: run needs a wallpaper"));
        assert_eq!(last_line(&log), None);
    }
}
