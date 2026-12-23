//! The wallpapers of the library, as the window lists them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use kabe::library::Library;
use kabe::manifest::{self, Manifest};
use kabe::settings::Values;
use kabe::shader::Language;
use kabe::wallpaper::Wallpaper;

/// Where a wallpaper of the library is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// It came with kabe.
    Shipped,
    /// It is in the wallpaper folder of the user.
    Mine,
}

/// One wallpaper of the library.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The name of the wallpaper in the library: the name of its folder.
    pub name: String,
    /// The folder of the wallpaper.
    pub folder: PathBuf,
    /// Where the wallpaper is from.
    pub source: Source,
    /// The series of the wallpaper, as in "Survey Sheet". It is empty when the name has none.
    pub series: String,
    /// The name that the window shows, as in "Massif".
    pub title: String,
    /// The manifest: who made the wallpaper, its licence, its values.
    pub manifest: Manifest,
    /// When the manifest last changed.
    pub changed: SystemTime,
}

/// Lists the wallpapers of the library by name. A wallpaper of the user hides a shipped one
/// with the same name, as a search by name does. A folder with no manifest that kabe can
/// read is no wallpaper.
pub fn scan(library: &Library) -> Vec<Entry> {
    let mut entries = BTreeMap::new();
    let folders = [
        (&library.user, Source::Mine),
        (&library.shipped, Source::Shipped),
    ];
    for (folder, source) in folders {
        let found = folder
            .as_ref()
            .and_then(|folder| std::fs::read_dir(folder).ok());
        for folder in found.into_iter().flatten().flatten() {
            let folder = folder.path();
            let file = folder.join(manifest::FILE);
            let name = folder.file_name().and_then(|name| name.to_str());
            let (Some(name), Ok(manifest)) = (name, manifest::load(&file)) else {
                continue;
            };
            let full = manifest.name.as_deref().unwrap_or(name);
            let (series, title) = full.split_once(": ").unwrap_or(("", full));
            let changed = file.metadata().and_then(|file| file.modified());
            entries.entry(name.to_string()).or_insert(Entry {
                name: name.to_string(),
                source,
                series: series.to_string(),
                title: title.to_string(),
                changed: changed.unwrap_or(SystemTime::UNIX_EPOCH),
                manifest,
                folder,
            });
        }
    }
    entries.into_values().collect()
}

/// Adds a wallpaper to `user`, the wallpaper folder of the user. `source` is a shader file,
/// or the manifest of a wallpaper folder. The result is the name of the new wallpaper.
pub fn add(user: &Path, source: &Path) -> Result<String, String> {
    let manifest = source
        .file_name()
        .is_some_and(|name| name == manifest::FILE);
    if !manifest && Language::from_path(source).is_none() {
        return Err(format!(
            "choose a shader file (.wgsl, .glsl, .frag, .hlsl) or the file {} of a wallpaper folder",
            manifest::FILE
        ));
    }
    // An error of the wallpaper shows before a file is copied.
    Wallpaper::load(source.to_path_buf(), &Values::default())?;
    let folder = source.parent().unwrap_or(Path::new(""));
    let name = if manifest {
        folder.file_name()
    } else {
        source.file_stem()
    };
    let name = name.and_then(|name| name.to_str());
    let name = name.ok_or("the name of this wallpaper cannot be a folder name")?;
    let target = user.join(name);
    if target.exists() {
        return Err(format!("your library has a wallpaper {name} already"));
    }
    let copy = || {
        std::fs::create_dir_all(&target)?;
        if !manifest {
            let file = source.file_name().unwrap_or_default();
            std::fs::copy(source, target.join(file))?;
            let mut text = toml_edit::DocumentMut::new();
            text["name"] = toml_edit::value(name);
            text["shader"] = toml_edit::value(file.to_string_lossy().as_ref());
            return std::fs::write(target.join(manifest::FILE), text.to_string());
        }
        // The files of the folder, and no folder in it.
        for file in std::fs::read_dir(folder)? {
            let file = file?.path();
            if let Some(name) = file.file_name().filter(|_| file.is_file()) {
                std::fs::copy(&file, target.join(name))?;
            }
        }
        Ok(())
    };
    let copied = copy().map_err(|e| format!("cannot copy to {}: {e}", target.display()));
    // A wallpaper whose shader is not in its folder does not work as a copy.
    let works = copied.and_then(|()| Wallpaper::load(target.clone(), &Values::default()));
    if let Err(error) = works {
        let _ = std::fs::remove_dir_all(&target);
        return Err(error);
    }
    Ok(name.to_string())
}

/// Deletes the wallpaper `name` from `user`, the wallpaper folder of the user, and its
/// working folder from `works`.
pub fn delete(user: &Path, works: Option<&Path>, name: &str) -> Result<(), String> {
    let folders = [Some(user.join(name)), works.map(|works| works.join(name))];
    for folder in folders.into_iter().flatten().filter(|f| f.exists()) {
        std::fs::remove_dir_all(&folder)
            .map_err(|e| format!("cannot delete {}: {e}", folder.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHADER: &str =
        "fn main_image(p: vec2<f32>) -> vec4<f32> {\n    return vec4<f32>(0.0);\n}\n";

    #[test]
    fn a_shader_file_or_a_wallpaper_folder_is_added_to_the_library_of_the_user() {
        let root = std::env::temp_dir().join(format!("kabe-add-{}", std::process::id()));
        let user = root.join("user");
        let from = root.join("from/rain drops");
        std::fs::create_dir_all(from.join("deep")).unwrap();
        std::fs::write(from.join("rain.wgsl"), SHADER).unwrap();
        std::fs::write(from.join("bad.wgsl"), "fn nope() {}").unwrap();
        std::fs::write(from.join("notes.txt"), "").unwrap();
        std::fs::write(from.join("deep/more.txt"), "").unwrap();
        std::fs::write(
            from.join(manifest::FILE),
            "name = \"Weather: Rain\"\nshader = \"rain.wgsl\"\n",
        )
        .unwrap();

        let file = add(&user, &from.join("rain.wgsl"));
        let folder = add(&user, &from.join(manifest::FILE));
        let twice = add(&user, &from.join("rain.wgsl"));
        let bad = add(&user, &from.join("bad.wgsl"));
        let text = add(&user, &from.join("notes.txt"));
        let library = Library {
            user: Some(user.clone()),
            shipped: None,
        };
        let entries = scan(&library);
        let copied = user.join("rain drops/notes.txt").is_file();
        let deep = user.join("rain drops/deep").exists();
        let _ = std::fs::remove_dir_all(&root);

        assert_eq!(file.as_deref(), Ok("rain"));
        assert_eq!(folder.as_deref(), Ok("rain drops"));
        assert!(twice.unwrap_err().contains("already"));
        assert!(bad.is_err() && text.unwrap_err().starts_with("choose a shader file"));
        let short: Vec<_> = entries
            .iter()
            .map(|entry| {
                (
                    entry.name.as_str(),
                    entry.series.as_str(),
                    entry.title.as_str(),
                )
            })
            .collect();
        assert_eq!(
            short,
            [("rain", "", "rain"), ("rain drops", "Weather", "Rain")]
        );
        assert!(copied && !deep);
    }

    #[test]
    fn the_library_is_listed_by_name_and_the_user_folder_wins() {
        let root = std::env::temp_dir().join(format!("kabe-catalog-{}", std::process::id()));
        let wallpaper = |folder: &str, manifest: &str| {
            let folder = root.join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(manifest::FILE), manifest).unwrap();
        };
        wallpaper("user/both", "name = \"Mine: Both\"\nshader = \"a.wgsl\"\n");
        wallpaper("user/plain", "shader = \"a.wgsl\"\n");
        wallpaper("shipped/both", "name = \"Theirs\"\nshader = \"a.wgsl\"\n");
        wallpaper(
            "shipped/massif",
            "name = \"Survey Sheet: Massif\"\nauthor = \"A\"\nlicense = \"MIT\"\n\
             shader = \"a.wgsl\"\n[define]\nspeed = 6.0\n",
        );
        wallpaper("shipped/broken", "name = 1\n");
        std::fs::create_dir_all(root.join("shipped/empty")).unwrap();
        std::fs::write(root.join("shipped/notes.txt"), "").unwrap();
        let library = Library {
            user: Some(root.join("user")),
            shipped: Some(root.join("shipped")),
        };
        let entries = scan(&library);
        let none = scan(&Library {
            user: Some(root.join("nope")),
            shipped: None,
        });
        let _ = std::fs::remove_dir_all(&root);
        let short: Vec<_> = entries
            .iter()
            .map(|entry| {
                (
                    entry.name.as_str(),
                    entry.series.as_str(),
                    entry.title.as_str(),
                    entry.source,
                )
            })
            .collect();
        assert_eq!(
            short,
            [
                ("both", "Mine", "Both", Source::Mine),
                ("massif", "Survey Sheet", "Massif", Source::Shipped),
                ("plain", "", "plain", Source::Mine),
            ]
        );
        assert_eq!(entries[1].manifest.author.as_deref(), Some("A"));
        assert_eq!(
            entries[1].manifest.define["speed"],
            manifest::Value::Float(6.0)
        );
        assert_eq!(entries[1].folder, root.join("shipped").join("massif"));
        assert!(none.is_empty());
    }

    #[test]
    fn a_delete_takes_the_wallpaper_and_its_working_folder() {
        let root = std::env::temp_dir().join(format!("kabe-delete-{}", std::process::id()));
        let (user, works) = (root.join("user"), root.join("editing"));
        let folders = [
            "user/gone",
            "editing/gone",
            "user/solo",
            "user/kept",
            "editing/kept",
        ];
        for folder in folders {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            std::fs::write(root.join(folder).join(manifest::FILE), "").unwrap();
        }
        let deleted = [
            delete(&user, Some(&works), "gone"),
            delete(&user, Some(&works), "solo"),
        ];
        let left = folders.map(|folder| root.join(folder).exists());
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(deleted, [Ok(()), Ok(())]);
        assert_eq!(left, [false, false, false, true, true]);
    }
}
