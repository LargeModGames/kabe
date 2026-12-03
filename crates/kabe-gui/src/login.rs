//! The start of kabe at login: an entry of the system that starts a run with each session.

#[cfg(not(windows))]
use std::path::{Path, PathBuf};

/// The name of the entry.
const NAME: &str = "kabe";

/// The key of Windows whose values start with the session of the user.
#[cfg(windows)]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// Runs `reg.exe` with no console window. The result says if it ended well.
#[cfg(windows)]
pub(crate) fn reg(arguments: &[&str]) -> Result<bool, String> {
    use std::os::windows::process::CommandExt;
    let mut command = std::process::Command::new("reg");
    // CREATE_NO_WINDOW: reg.exe is a console program.
    command.args(arguments).creation_flags(0x0800_0000);
    let output = command.output();
    let output = output.map_err(|e| format!("cannot run reg.exe: {e}"))?;
    Ok(output.status.success())
}

/// Says if kabe starts at login.
#[cfg(windows)]
pub fn enabled() -> bool {
    reg(&["query", RUN_KEY, "/v", NAME]).unwrap_or(false)
}

/// Turns the start at login on or off. The entry starts this program with `--start`: it
/// starts a run with no console window, and ends at once.
#[cfg(windows)]
pub fn set(on: bool) -> Result<(), String> {
    let done = if on {
        let here = std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))?;
        let line = format!("\"{}\" --start", here.display());
        reg(&[
            "add", RUN_KEY, "/v", NAME, "/t", "REG_SZ", "/d", &line, "/f",
        ])?
    } else {
        // An entry that is not there is off already.
        !enabled() || reg(&["delete", RUN_KEY, "/v", NAME, "/f"])?
    };
    if done {
        Ok(())
    } else {
        Err("cannot change the start at login: reg.exe reported an error".to_string())
    }
}

/// The autostart file of the session of the user.
#[cfg(not(windows))]
fn entry() -> Option<PathBuf> {
    let set = |name| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let config = set("XDG_CONFIG_HOME")
        .filter(|config| config.is_absolute())
        .or_else(|| Some(set("HOME")?.join(".config")))?;
    Some(config.join("autostart").join(format!("{NAME}.desktop")))
}

/// Says if kabe starts at login.
#[cfg(not(windows))]
pub fn enabled() -> bool {
    entry().is_some_and(|entry| entry.is_file())
}

/// Turns the start at login on or off: the autostart file starts the renderer.
#[cfg(not(windows))]
pub fn set(on: bool) -> Result<(), String> {
    let entry = entry().ok_or("the system names no folder for the autostart file")?;
    let cannot = |e: std::io::Error| format!("cannot change {}: {e}", entry.display());
    if !on {
        return match std::fs::remove_file(&entry) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(cannot(error)),
            _ => Ok(()),
        };
    }
    let text = entry_text(&command()?);
    if let Some(folder) = entry.parent() {
        std::fs::create_dir_all(folder).map_err(cannot)?;
    }
    std::fs::write(&entry, text).map_err(cannot)
}

/// The text of the autostart file that runs `command`.
#[cfg(not(windows))]
fn entry_text(command: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName={NAME}\nComment=Live shader wallpapers\n\
         Exec={command}\n"
    )
}

/// The command that starts a run, as a session file has it.
#[cfg(not(windows))]
pub fn command() -> Result<String, String> {
    Ok(run_command(&crate::runner::renderer()?))
}

/// The path of a program in quotes, as a desktop file has it.
#[cfg(not(windows))]
pub(crate) fn quoted(program: &Path) -> String {
    let mut quoted = String::new();
    for letter in program.to_string_lossy().chars() {
        // The signs that a desktop file reads inside quotes.
        if matches!(letter, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(letter);
    }
    format!("\"{quoted}\"")
}

/// The command that starts a run with the renderer at this path: the path in quotes, then
/// `run`.
#[cfg(not(windows))]
fn run_command(renderer: &Path) -> String {
    format!("{} run", quoted(renderer))
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn the_autostart_file_runs_the_renderer_with_its_path_in_quotes() {
        let plain = run_command(Path::new("/usr/bin/kabe"));
        assert_eq!(plain, "\"/usr/bin/kabe\" run");
        let odd = run_command(Path::new("/home/a b/$x/kabe"));
        assert_eq!(odd, "\"/home/a b/\\$x/kabe\" run");
        let text = entry_text(&plain);
        let head = "[Desktop Entry]\nType=Application\nName=kabe\n";
        assert!(text.starts_with(head), "{text}");
        assert!(text.ends_with("Exec=\"/usr/bin/kabe\" run\n"), "{text}");
    }
}
