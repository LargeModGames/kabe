//! The wallpapers of the library, as the window lists them.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::SystemTime;

use kabe::library::Library;
use kabe::manifest::{self, Manifest};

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
