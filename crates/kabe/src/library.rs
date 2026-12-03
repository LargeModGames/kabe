//! The library: the folders that hold wallpapers, and the names of the wallpapers in them.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use crate::settings::user_folder;

/// The folders of the library. A wallpaper has the name of its folder.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Library {
    /// The folder of the user's own wallpapers.
    pub user: Option<PathBuf>,
    /// The folder of the wallpapers that come with kabe.
    pub shipped: Option<PathBuf>,
}

impl Library {
    /// The library of the user and of the program file `program`, from the environment that
    /// `var` reads.
    pub fn of(var: impl Fn(&str) -> Option<OsString>, program: Option<&Path>) -> Self {
        let data = user_folder(var, "XDG_DATA_HOME", ".local/share");
        Self {
            user: data.map(|data| data.join("kabe").join("wallpapers")),
            shipped: program.and_then(shipped),
        }
    }

    /// The library of the program that runs.
    #[must_use]
    pub fn here() -> Self {
        let program = std::env::current_exe().ok();
        Self::of(|name| std::env::var_os(name), program.as_deref())
    }

    /// The wallpaper with this name: the folder of the user is searched first.
    #[must_use]
    pub fn find(&self, name: &Path) -> Option<PathBuf> {
        let folders = [&self.user, &self.shipped].into_iter().flatten();
        folders
            .map(|folder| folder.join(name))
            .find(|path| path.exists())
    }

    /// The path of the wallpaper that `value` stands for. A value with no folder part is a
    /// name of the library first. Each other value is a path that counts from `base`.
    #[must_use]
    pub fn locate(&self, value: &Path, base: &Path) -> PathBuf {
        let mut parts = value.components();
        let name = matches!(
            (parts.next(), parts.next()),
            (Some(Component::Normal(_)), None)
        );
        let found = if name { self.find(value) } else { None };
        found.unwrap_or_else(|| base.join(value))
    }
}

/// The folder of the wallpapers that come with the program file `program`.
fn shipped(program: &Path) -> Option<PathBuf> {
    let folder = program.parent()?;
    // A build in the target folder of its source tree takes the wallpapers of the tree.
    let tree = folder.parent().and_then(Path::parent);
    let tree = tree.filter(|tree| tree.join("Cargo.toml").is_file());
    let source = tree.map(|tree| tree.join("wallpapers"));
    if let Some(source) = source.filter(|source| source.is_dir()) {
        return Some(source);
    }
    if cfg!(windows) {
        Some(folder.join("wallpapers"))
    } else {
        Some(folder.parent()?.join("share/kabe/wallpapers"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch folder with these folders in it, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str, folders: &[&str]) -> Self {
            let root = std::env::temp_dir().join(format!("kabe-{name}-{}", std::process::id()));
            for folder in folders {
                std::fs::create_dir_all(root.join(folder)).unwrap();
            }
            Self(root)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_user_folder_is_in_the_data_folder_of_the_platform() {
        let var = |pairs: &'static [(&str, &str)]| {
            move |name: &str| {
                let value = pairs.iter().find(|(key, _)| *key == name)?.1;
                Some(OsString::from(value))
            }
        };
        let folder = Path::new("kabe").join("wallpapers");
        let user = |pairs| Library::of(var(pairs), None).user;
        if cfg!(windows) {
            assert_eq!(
                user(&[("APPDATA", "C:/Users/a/AppData/Roaming")]),
                Some(Path::new("C:/Users/a/AppData/Roaming").join(&folder))
            );
        } else {
            assert_eq!(
                user(&[("XDG_DATA_HOME", "/x"), ("HOME", "/home/a")]),
                Some(Path::new("/x").join(&folder))
            );
            assert_eq!(
                user(&[("XDG_DATA_HOME", "relative"), ("HOME", "/home/a")]),
                Some(Path::new("/home/a/.local/share").join(&folder))
            );
        }
        assert_eq!(Library::of(var(&[]), None), Library::default());
    }

    #[test]
    fn the_shipped_folder_is_beside_the_program_or_in_its_source_tree() {
        let scratch = Scratch::new(
            "shipped",
            &["app/bin", "tree/target/release", "tree/wallpapers"],
        );
        let root = &scratch.0;
        let installed = if cfg!(windows) {
            root.join("app/bin").join("wallpapers")
        } else {
            root.join("app").join("share/kabe/wallpapers")
        };
        assert_eq!(shipped(&root.join("app/bin/kabe")), Some(installed));
        let built = root.join("tree/target/release/kabe");
        assert_ne!(shipped(&built), Some(root.join("tree").join("wallpapers")));
        std::fs::write(root.join("tree/Cargo.toml"), "").unwrap();
        assert_eq!(shipped(&built), Some(root.join("tree").join("wallpapers")));
    }

    #[test]
    fn a_name_is_looked_up_in_the_folder_of_the_user_first() {
        let scratch = Scratch::new("find", &["user/both", "shipped/both", "shipped/massif"]);
        let library = Library {
            user: Some(scratch.0.join("user")),
            shipped: Some(scratch.0.join("shipped")),
        };
        let find = |name: &str| library.find(Path::new(name));
        assert_eq!(find("both"), Some(scratch.0.join("user").join("both")));
        assert_eq!(
            find("massif"),
            Some(scratch.0.join("shipped").join("massif"))
        );
        assert_eq!(find("nope"), None);
        assert_eq!(Library::default().find(Path::new("both")), None);
    }

    #[test]
    fn a_value_with_no_folder_part_is_a_name_and_each_other_value_is_a_path() {
        let scratch = Scratch::new("locate", &["shipped/massif"]);
        let library = Library {
            user: None,
            shipped: Some(scratch.0.join("shipped")),
        };
        let base = Path::new("base");
        let locate = |value: &str| library.locate(Path::new(value), base);
        assert_eq!(locate("massif"), scratch.0.join("shipped").join("massif"));
        assert_eq!(locate("nope"), base.join("nope"));
        assert_eq!(locate("a.glsl"), base.join("a.glsl"));
        assert_eq!(locate("./massif"), base.join("./massif"));
        assert_eq!(locate("walls/massif"), base.join("walls/massif"));
        assert_eq!(locate(".."), base.join(".."));
        let full = scratch.0.join("massif");
        assert_eq!(library.locate(&full, base), full);
        assert_eq!(
            library.locate(Path::new("a.glsl"), Path::new("")),
            PathBuf::from("a.glsl")
        );
    }
}
