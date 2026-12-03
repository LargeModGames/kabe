//! The ending `.kabe` in the system: an entry that makes a double click on a package open
//! it in the window of kabe.

#[cfg(not(windows))]
use std::path::PathBuf;

/// The name of the kind of file in the registry of Windows.
#[cfg(windows)]
const CLASS: &str = r"HKCU\Software\Classes\kabe.wallpaper";

/// The key of the ending in the registry of Windows.
#[cfg(windows)]
const ENDING: &str = r"HKCU\Software\Classes\.kabe";

/// Says if a double click on a package opens kabe.
#[cfg(windows)]
pub fn enabled() -> bool {
    let command = format!(r"{CLASS}\shell\open\command");
    crate::login::reg(&["query", &command, "/ve"]).unwrap_or(false)
}

/// Makes a double click on a package open this program, or takes that away.
#[cfg(windows)]
pub fn set(on: bool) -> Result<(), String> {
    use crate::login::reg;
    let done = if on {
        let here = std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))?;
        let line = format!("\"{}\" \"%1\"", here.display());
        let command = format!(r"{CLASS}\shell\open\command");
        reg(&["add", ENDING, "/ve", "/d", "kabe.wallpaper", "/f"])?
            && reg(&["add", CLASS, "/ve", "/d", "kabe wallpaper", "/f"])?
            && reg(&["add", &command, "/ve", "/d", &line, "/f"])?
    } else {
        // Keys that are not there are off already.
        !enabled() || (reg(&["delete", CLASS, "/f"])? && reg(&["delete", ENDING, "/f"])?)
    };
    if done {
        Ok(())
    } else {
        Err("cannot change what opens a .kabe file: reg.exe reported an error".to_string())
    }
}

/// The folder of the user for the data of programs.
#[cfg(not(windows))]
fn data() -> Option<PathBuf> {
    let set = |name| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    set("XDG_DATA_HOME")
        .filter(|data| data.is_absolute())
        .or_else(|| Some(set("HOME")?.join(".local/share")))
}

/// The file that names the kind of file, and the entry of the program that opens it.
#[cfg(not(windows))]
fn files() -> Option<[PathBuf; 2]> {
    let data = data()?;
    Some([
        data.join("mime/packages/kabe.xml"),
        data.join("applications/kabe-open.desktop"),
    ])
}

/// The kind of file of a package, for the list of the system.
#[cfg(not(windows))]
const KIND: &str = "\
<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">
  <mime-type type=\"application/x-kabe\">
    <comment>kabe wallpaper</comment>
    <glob pattern=\"*.kabe\"/>
  </mime-type>
</mime-info>
";

/// The entry of the program that opens a package with `program`, a path in quotes.
#[cfg(not(windows))]
fn entry_text(program: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=kabe\nComment=Open a kabe wallpaper\n\
         Exec={program} %f\nMimeType=application/x-kabe;\nNoDisplay=true\n"
    )
}

/// Says if a double click on a package opens kabe.
#[cfg(not(windows))]
pub fn enabled() -> bool {
    files().is_some_and(|[_, entry]| entry.is_file())
}

/// Makes a double click on a package open this program, or takes that away.
#[cfg(not(windows))]
pub fn set(on: bool) -> Result<(), String> {
    let [kind, entry] = files().ok_or("the system names no folder for the data of programs")?;
    let cannot = |e: std::io::Error| format!("cannot change what opens a .kabe file: {e}");
    if on {
        let here = std::env::current_exe().map_err(cannot)?;
        for (file, text) in [
            (&kind, KIND.to_string()),
            (&entry, entry_text(&crate::login::quoted(&here))),
        ] {
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder).map_err(cannot)?;
            }
            std::fs::write(file, text).map_err(cannot)?;
        }
    } else {
        for file in [&kind, &entry] {
            match std::fs::remove_file(file) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(cannot(error));
                }
                _ => {}
            }
        }
    }
    // The system reads the two files into its lists. A system with no such tool reads the
    // files itself, or not at all.
    let mime = kind.parent().and_then(|packages| packages.parent());
    if let Some(mime) = mime {
        let _ = std::process::Command::new("update-mime-database")
            .arg(mime)
            .status();
    }
    if on {
        let _ = std::process::Command::new("xdg-mime")
            .args(["default", "kabe-open.desktop", "application/x-kabe"])
            .status();
    }
    Ok(())
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn the_entry_opens_a_package_with_the_program() {
        let text = entry_text("\"/opt/kabe/bin/kabe-gui\"");
        assert!(
            text.contains("\nExec=\"/opt/kabe/bin/kabe-gui\" %f\n"),
            "{text}"
        );
        assert!(text.contains("\nMimeType=application/x-kabe;\n"), "{text}");
        assert!(KIND.contains("<glob pattern=\"*.kabe\"/>"));
    }
}
