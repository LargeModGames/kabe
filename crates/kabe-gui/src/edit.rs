//! A wallpaper that the Editor has open. Its files are in a working folder, so the wallpaper
//! of the library changes only when the user saves.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use kabe::manifest::{self, Manifest, Value};
use toml_edit::{DocumentMut, Item, Table};

use crate::draft::put;

/// A layer of a wallpaper. kabe draws the shader, then the pictures, then the text lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// The shader of the wallpaper.
    Shader,
    /// The picture at this place of the `[[picture]]` tables.
    Picture(usize),
    /// The text line at this place of the `[[text]]` tables.
    Text(usize),
}

/// A ready layer of "Add layer".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    /// A line of text with this pattern.
    Text(&'static str),
    /// The cover of the playing track.
    Cover,
}

/// The ready layers: a title of the group, then for each one its name and what it adds.
pub const PIECES: [(&str, &[(&str, Piece)]); 3] = [
    (
        "Clock and date",
        &[
            ("Clock", Piece::Text("%H:%M")),
            ("Date", Piece::Text("%A %-d %B %Y")),
            ("Week and day", Piece::Text("WEEK %V   DAY %j")),
            ("Time zone", Piece::Text("UTC %:z")),
        ],
    ),
    (
        "Playing track",
        &[
            ("Title", Piece::Text("{media.title}")),
            ("Artist", Piece::Text("{media.artist}")),
            ("Album", Piece::Text("{media.album}")),
            (
                "Track time",
                Piece::Text("{media.position} / {media.length}"),
            ),
            ("Cover", Piece::Cover),
            ("Lyrics line", Piece::Text("{media.line}")),
            ("Next line", Piece::Text("{media.next}")),
        ],
    ),
    ("Your own", &[("Text", Piece::Text("Text"))]),
];

/// A start for a new wallpaper: its name in the window, what it is, its manifest, the name
/// of its shader file and the shader.
pub struct Template {
    /// The name on the start screen.
    pub title: &'static str,
    /// What the user gets.
    pub about: &'static str,
    folder: &'static str,
    manifest: &'static str,
    shader: (&'static str, &'static str),
}

/// The starts of "New".
pub static TEMPLATES: [Template; 3] = [
    Template {
        title: "A head-up display",
        about: "A clock and the date over a quiet shader. Add the playing track with the mouse, no code.",
        folder: "my-hud",
        manifest: include_str!("../templates/hud.toml"),
        shader: ("hud.wgsl", include_str!("../templates/hud.wgsl")),
    },
    Template {
        title: "An empty WGSL shader",
        about: "One function that returns a colour for each pixel, with the time and the palette ready.",
        folder: "my-shader",
        manifest: include_str!("../templates/empty.toml"),
        shader: ("shader.wgsl", include_str!("../templates/empty.wgsl")),
    },
    Template {
        title: "A Shadertoy GLSL shader",
        about: "Paste the code of a single-pass shader. kabe gives it iTime, iResolution and iMouse.",
        folder: "my-shadertoy",
        manifest: include_str!("../templates/shadertoy.toml"),
        shader: ("shader.glsl", include_str!("../templates/shadertoy.glsl")),
    },
];

/// A number as a manifest has it: one digit after the point, and none for a whole number.
pub fn number(value: f64) -> toml_edit::Value {
    let tenths = (value * 10.0).round();
    if tenths % 10.0 == 0.0 {
        ((tenths / 10.0) as i64).into()
    } else {
        (tenths / 10.0).into()
    }
}

/// A value of `[define]` as a manifest has it.
pub fn define(value: Value) -> toml_edit::Value {
    match value {
        Value::Bool(value) => value.into(),
        Value::Int(value) => value.into(),
        Value::Float(value) => value.into(),
        Value::Colour([red, green, blue]) => format!("#{red:02x}{green:02x}{blue:02x}").into(),
    }
}

/// A name for a folder from the name of a wallpaper: small letters, digits and `-`.
fn slug(name: &str) -> String {
    let mut slug = String::new();
    for letter in name.chars() {
        if letter.is_ascii_alphanumeric() {
            slug.push(letter.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        "wallpaper".to_string()
    } else {
        slug.to_string()
    }
}

/// A folder name that `user` does not have yet: `base`, or `base` with a number.
fn free_name(user: &Path, base: &str) -> String {
    let mut name = base.to_string();
    let mut count = 1;
    while user.join(&name).exists() {
        count += 1;
        name = format!("{base}-{count}");
    }
    name
}

/// Copies the files of a wallpaper folder, and no folder in it.
fn copy_files(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for file in std::fs::read_dir(from)? {
        let file = file?.path();
        if let Some(name) = file.file_name().filter(|_| file.is_file()) {
            std::fs::copy(&file, to.join(name))?;
        }
    }
    Ok(())
}

fn cannot(what: &str, path: &Path, error: &std::io::Error) -> String {
    format!("cannot {what} {}: {error}", path.display())
}

/// Makes a copy of the wallpaper in `folder` in `user`, the wallpaper folder of the user.
/// The result is the folder of the copy.
pub fn copy_of(user: &Path, folder: &Path) -> Result<PathBuf, String> {
    let name = folder.file_name().and_then(|name| name.to_str());
    let name = name.ok_or("the name of this wallpaper cannot be a folder name")?;
    let target = user.join(free_name(user, &format!("{name}-copy")));
    copy_files(folder, &target).map_err(|e| cannot("copy to", &target, &e))?;
    let file = target.join(manifest::FILE);
    let renamed = || -> Result<(), String> {
        let text = std::fs::read_to_string(&file).map_err(|e| cannot("read", &file, &e))?;
        let mut doc: DocumentMut = text.parse().map_err(|e| format!("{e}"))?;
        let old = doc.get("name").and_then(Item::as_str).unwrap_or(name);
        let (old, new) = (old.to_string(), format!("{old}, my copy"));
        put(doc.as_table_mut(), "name", new.into());
        if doc.get("source").is_none() {
            put(doc.as_table_mut(), "source", old.into());
        }
        std::fs::write(&file, doc.to_string()).map_err(|e| cannot("write", &file, &e))
    };
    if let Err(error) = renamed() {
        let _ = std::fs::remove_dir_all(&target);
        return Err(error);
    }
    Ok(target)
}

/// Makes a new wallpaper from `template` in `user`. The result is its folder.
pub fn create(user: &Path, template: &Template) -> Result<PathBuf, String> {
    let target = user.join(free_name(user, template.folder));
    let (file, shader) = template.shader;
    std::fs::create_dir_all(&target)
        .and_then(|()| std::fs::write(target.join(manifest::FILE), template.manifest))
        .and_then(|()| std::fs::write(target.join(file), shader))
        .map_err(|e| cannot("write", &target, &e))?;
    Ok(target)
}

/// The change time of a file.
fn stamp(file: &Path) -> Option<SystemTime> {
    file.metadata().and_then(|file| file.modified()).ok()
}

/// A wallpaper that is open in the Editor.
pub struct Session {
    /// The folder of the wallpaper in the library of the user.
    home: PathBuf,
    /// The working folder: the files as the Editor has them now.
    work: PathBuf,
    /// The manifest. It keeps its comments and its order while its values change.
    doc: DocumentMut,
    /// What the manifest says.
    manifest: Manifest,
    /// The text of the shader.
    code: String,
    /// The files of the passes, which another program can change.
    parts: BTreeMap<String, String>,
    /// The manifest, the shader and the files of the passes as the library has them.
    saved: (String, String, BTreeMap<String, String>),
    /// The change times of these files in the working folder, when the session last read or
    /// wrote them.
    seen: Vec<Option<SystemTime>>,
    /// The session has a change that the working folder does not have yet.
    unwritten: bool,
}

impl Session {
    /// Opens the wallpaper in the folder `home`. Its working folder is in `works`. A working
    /// folder that is there has the changes that were not saved the last time.
    pub fn open(home: &Path, works: &Path) -> Result<Self, String> {
        let name = home
            .file_name()
            .ok_or("this wallpaper has no folder name")?;
        let work = works.join(name);
        if !work.join(manifest::FILE).is_file() {
            copy_files(home, &work).map_err(|e| cannot("copy to", &work, &e))?;
        }
        let (doc, manifest, code, parts) = read(&work)?;
        let (saved, _, saved_code, saved_parts) = read(home)?;
        let mut session = Self {
            home: home.to_path_buf(),
            work,
            doc,
            manifest,
            code,
            parts,
            saved: (saved.to_string(), saved_code, saved_parts),
            seen: Vec::new(),
            unwritten: false,
        };
        session.seen = session.stamps();
        Ok(session)
    }

    /// The name of the wallpaper in the library: the name of its folder.
    pub fn name(&self) -> &str {
        let name = self.home.file_name().and_then(|name| name.to_str());
        name.unwrap_or_default()
    }

    /// The folder of the wallpaper in the library of the user.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// The working folder. The pictures of the window and the run draw the wallpaper from it.
    pub fn work(&self) -> &Path {
        &self.work
    }

    /// What the manifest says now.
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The text of the shader now.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// The shader file in the working folder.
    pub fn shader_file(&self) -> PathBuf {
        self.work.join(&self.manifest.shader)
    }

    /// Says if the wallpaper differs from the one of the library.
    pub fn changed(&self) -> bool {
        self.doc.to_string() != self.saved.0
            || self.code != self.saved.1
            || self.parts != self.saved.2
    }

    fn stamps(&self) -> Vec<Option<SystemTime>> {
        let own = [self.work.join(manifest::FILE), self.shader_file()];
        let parts = self.parts.keys().map(|name| self.work.join(name));
        own.into_iter()
            .chain(parts)
            .map(|file| stamp(&file))
            .collect()
    }

    /// Says that the library has the wallpaper as it is now.
    fn keep(&mut self) {
        self.saved = (self.doc.to_string(), self.code.clone(), self.parts.clone());
    }

    /// Changes the manifest. A change that kabe cannot read as a manifest is not made, and
    /// the result says why.
    fn edit(&mut self, change: impl FnOnce(&mut DocumentMut)) -> Result<(), String> {
        let mut doc = self.doc.clone();
        change(&mut doc);
        let shader = self.manifest.shader.clone();
        self.manifest = manifest::parse(&doc.to_string())?;
        // The shader file of an open wallpaper stays the same one.
        debug_assert_eq!(self.manifest.shader, shader);
        self.doc = doc;
        self.unwritten = true;
        Ok(())
    }

    /// Gives `value` to the key `key` of a text line or of a picture.
    pub fn set(&mut self, layer: Layer, key: &str, value: toml_edit::Value) -> Result<(), String> {
        self.edit(|doc| {
            if let Some(table) = table_of(doc, layer) {
                put(table, key, value);
            }
        })
    }

    /// Puts a text line or a picture at `x` and `y`, in percent of the picture.
    pub fn place(&mut self, layer: Layer, x: f64, y: f64) -> Result<(), String> {
        self.edit(|doc| {
            if let Some(table) = table_of(doc, layer) {
                put(table, "x", number(x));
                put(table, "y", number(y));
            }
        })
    }

    /// Takes the key `key` of a text line or of a picture away, so that its default holds.
    pub fn unset(&mut self, layer: Layer, key: &str) -> Result<(), String> {
        self.edit(|doc| {
            if let Some(table) = table_of(doc, layer) {
                table.remove(key);
            }
        })
    }

    /// Adds a ready layer in the middle of the picture. The result is the new layer.
    pub fn add(&mut self, piece: Piece) -> Result<Layer, String> {
        // The colour of the theme, when the wallpaper has one.
        let themed = matches!(
            self.manifest.define.get("foreground"),
            Some(Value::Colour(_))
        );
        let colour = if themed { "foreground" } else { "#ffffff" };
        let mut table = Table::new();
        let (key, layer) = match piece {
            Piece::Text(text) => {
                table.insert("text", toml_edit::value(text));
                ("text", Layer::Text(self.manifest.text.len()))
            }
            Piece::Cover => {
                table.insert("picture", toml_edit::value("media.art"));
                ("picture", Layer::Picture(self.manifest.picture.len()))
            }
        };
        table.insert("x", toml_edit::value(50));
        table.insert("y", toml_edit::value(50));
        match piece {
            Piece::Text(_) => {
                table.insert("size", toml_edit::value(4));
                table.insert("align", toml_edit::value("centre"));
                table.insert("colour", toml_edit::value(colour));
            }
            Piece::Cover => {
                table.insert("size", toml_edit::value(10));
                table.insert("align", toml_edit::value("centre"));
                table.insert("round", toml_edit::value(8));
            }
        }
        self.edit(|doc| push(doc, key, table))?;
        Ok(layer)
    }

    /// Makes a second one of a text line or of a picture, a bit below it. The result is the
    /// new layer.
    pub fn duplicate(&mut self, layer: Layer) -> Result<Layer, String> {
        let (key, new, y) = match layer {
            Layer::Shader => return Err("a wallpaper has one shader".to_string()),
            Layer::Picture(place) => {
                let y = self.manifest.picture.get(place).map(|picture| picture.y);
                ("picture", Layer::Picture(self.manifest.picture.len()), y)
            }
            Layer::Text(place) => {
                let y = self.manifest.text.get(place).map(|text| text.y);
                ("text", Layer::Text(self.manifest.text.len()), y)
            }
        };
        let below = number(f64::from(y.unwrap_or(50.0) + 4.0).min(100.0));
        self.edit(|doc| {
            if let Some(mut table) = table_of(doc, layer).cloned() {
                put(&mut table, "y", below);
                push(doc, key, table);
            }
        })?;
        Ok(new)
    }

    /// Takes a text line or a picture away.
    pub fn remove(&mut self, layer: Layer) -> Result<(), String> {
        let (key, place) = match layer {
            Layer::Shader => return Err("a wallpaper needs its shader".to_string()),
            Layer::Picture(place) => ("picture", place),
            Layer::Text(place) => ("text", place),
        };
        self.edit(|doc| {
            let tables = doc.get_mut(key).and_then(Item::as_array_of_tables_mut);
            if let Some(tables) = tables.filter(|tables| place < tables.len()) {
                tables.remove(place);
                if tables.is_empty() {
                    doc.remove(key);
                }
            }
        })
    }

    /// Gives a value of `[define]` its default, or adds the value.
    pub fn set_define(&mut self, name: &str, value: Value) -> Result<(), String> {
        self.edit(|doc| {
            let table = doc.entry("define").or_insert_with(toml_edit::table);
            if let Some(table) = table.as_table_like_mut() {
                put(table, name, define(value));
            }
        })
    }

    /// Takes a value of `[define]` away.
    pub fn remove_define(&mut self, name: &str) -> Result<(), String> {
        self.edit(|doc| {
            let table = doc.get_mut("define").and_then(Item::as_table_like_mut);
            if let Some(table) = table {
                table.remove(name);
                if table.is_empty() {
                    doc.remove("define");
                }
            }
        })
    }

    /// Sets `name`, `author`, `license` or `source`. An empty text takes the key away.
    pub fn set_detail(&mut self, key: &str, text: &str) -> Result<(), String> {
        self.edit(|doc| {
            if text.trim().is_empty() {
                doc.remove(key);
            } else {
                put(doc.as_table_mut(), key, text.trim().into());
            }
        })
    }

    /// Says if the shader reacts to the sound the computer plays.
    pub fn set_audio(&mut self, on: bool) -> Result<(), String> {
        self.edit(|doc| {
            if on {
                put(doc.as_table_mut(), "audio", true.into());
            } else {
                doc.remove("audio");
            }
        })
    }

    /// Replaces the text of the shader.
    pub fn set_code(&mut self, code: String) {
        if self.code != code {
            self.code = code;
            self.unwritten = true;
        }
    }

    /// Writes the changes into the working folder. The result says if there was one.
    pub fn flush(&mut self) -> Result<bool, String> {
        if !std::mem::take(&mut self.unwritten) {
            return Ok(false);
        }
        let (manifest, shader) = (self.work.join(manifest::FILE), self.shader_file());
        std::fs::write(&manifest, self.doc.to_string())
            .map_err(|e| cannot("write", &manifest, &e))?;
        std::fs::write(&shader, &self.code).map_err(|e| cannot("write", &shader, &e))?;
        // The new text can include another file.
        if let Ok(parts) = parts(&self.work, &self.manifest, &self.code) {
            self.parts = parts;
        }
        self.seen = self.stamps();
        Ok(true)
    }

    /// Looks if another program changed the files of the working folder, and reads them
    /// again then. The result says if they changed.
    pub fn poll(&mut self) -> Result<bool, String> {
        if self.unwritten || self.stamps() == self.seen {
            return Ok(false);
        }
        self.seen = self.stamps();
        let (doc, manifest, code, parts) = read(&self.work)?;
        let same =
            doc.to_string() == self.doc.to_string() && code == self.code && parts == self.parts;
        (self.doc, self.manifest, self.code, self.parts) = (doc, manifest, code, parts);
        self.seen = self.stamps();
        Ok(!same)
    }

    /// Writes the wallpaper into the library.
    pub fn save(&mut self) -> Result<(), String> {
        self.unwritten = true;
        self.flush()?;
        copy_files(&self.work, &self.home).map_err(|e| cannot("write", &self.home, &e))?;
        self.keep();
        Ok(())
    }

    /// Saves the wallpaper as a new one of `user`, and goes on with that one. The wallpaper
    /// that was open stays as the library has it.
    pub fn save_as(&mut self, user: &Path) -> Result<(), String> {
        let name = self.manifest.name.clone();
        let name = name.unwrap_or_else(|| self.name().to_string());
        let folder = free_name(user, &slug(&format!("{name} copy")));
        let (home, works) = (user.join(&folder), self.work.with_file_name(&folder));
        self.set_detail("name", &format!("{name}, copy"))?;
        self.unwritten = true;
        self.flush()?;
        copy_files(&self.work, &works).map_err(|e| cannot("copy to", &works, &e))?;
        copy_files(&works, &home).map_err(|e| cannot("write", &home, &e))?;
        let _ = std::fs::remove_dir_all(&self.work);
        (self.home, self.work) = (home, works);
        self.keep();
        self.seen = self.stamps();
        Ok(())
    }

    /// Puts back the wallpaper as the library has it.
    pub fn revert(&mut self) -> Result<(), String> {
        copy_files(&self.home, &self.work).map_err(|e| cannot("copy to", &self.work, &e))?;
        (self.doc, self.manifest, self.code, self.parts) = read(&self.work)?;
        self.keep();
        self.seen = self.stamps();
        self.unwritten = false;
        Ok(())
    }

    /// Ends the work on a wallpaper that has no change: its working folder is not needed.
    pub fn close(mut self) {
        // Another program can have changed a file a moment ago.
        if self.poll().is_ok() && !self.changed() {
            let _ = std::fs::remove_dir_all(&self.work);
        }
    }
}

/// The files of the passes of a wallpaper, and those that its shaders include.
fn parts(
    folder: &Path,
    manifest: &Manifest,
    code: &str,
) -> Result<BTreeMap<String, String>, String> {
    let mut passes = manifest.passes();
    passes.read(folder, code)?;
    Ok(passes.files)
}

/// Reads the manifest, the shader and the files of the passes of the wallpaper in `folder`.
fn read(
    folder: &Path,
) -> Result<(DocumentMut, Manifest, String, BTreeMap<String, String>), String> {
    let file = folder.join(manifest::FILE);
    let text = std::fs::read_to_string(&file).map_err(|e| cannot("read", &file, &e))?;
    let manifest = manifest::parse(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    let doc = text
        .parse()
        .map_err(|e| format!("{}: {e}", file.display()))?;
    let shader = folder.join(&manifest.shader);
    let code = std::fs::read_to_string(&shader).map_err(|e| cannot("read", &shader, &e))?;
    let parts = parts(folder, &manifest, &code)?;
    Ok((doc, manifest, code, parts))
}

/// The table of a text line or of a picture.
fn table_of(doc: &mut DocumentMut, layer: Layer) -> Option<&mut Table> {
    let (key, place) = match layer {
        Layer::Shader => return None,
        Layer::Picture(place) => ("picture", place),
        Layer::Text(place) => ("text", place),
    };
    let tables = doc.get_mut(key).and_then(Item::as_array_of_tables_mut)?;
    tables.get_mut(place)
}

/// Adds a table to the tables `[[key]]`.
fn push(doc: &mut DocumentMut, key: &str, table: Table) {
    let tables = doc
        .entry(key)
        .or_insert_with(|| Item::ArrayOfTables(toml_edit::ArrayOfTables::new()));
    if let Some(tables) = tables.as_array_of_tables_mut() {
        tables.push(table);
    }
}

#[cfg(test)]
mod tests {
    use kabe::settings::Values;
    use kabe::wallpaper::Wallpaper;

    use super::*;

    /// A scratch folder, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("kabe-edit-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            Self(root)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const MANIFEST: &str = "\
name = \"Clock\"
shader = \"clock.wgsl\"

[define]
# The colour of the text.
foreground = \"#c0caf5\"

[[text]]
text = \"%H:%M\"
x = 50   # the middle
y = 42.6
size = 11
align = \"centre\"
colour = \"foreground\"
";

    const SHADER: &str =
        "fn main_image(p: vec2<f32>) -> vec4<f32> {\n    return vec4<f32>(0.0);\n}\n";

    fn wallpaper(root: &Path) -> PathBuf {
        let home = root.join("user/clock");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join(manifest::FILE), MANIFEST).unwrap();
        std::fs::write(home.join("clock.wgsl"), SHADER).unwrap();
        home
    }

    #[test]
    fn a_change_is_in_the_working_folder_until_it_is_saved() {
        let scratch = Scratch::new("save");
        let home = wallpaper(&scratch.0);
        let works = scratch.0.join("editing");
        let mut session = Session::open(&home, &works).unwrap();
        assert_eq!(session.name(), "clock");
        assert!(!session.changed());

        session.set(Layer::Text(0), "x", number(25.04)).unwrap();
        session.set(Layer::Text(0), "y", number(12.26)).unwrap();
        session.set_code(SHADER.replace("0.0", "1.0"));
        assert!(session.changed());
        assert_eq!(session.flush(), Ok(true));
        assert_eq!(session.flush(), Ok(false));
        let work = std::fs::read_to_string(works.join("clock").join(manifest::FILE)).unwrap();
        // The comment of the value stays, and a whole number has no point.
        assert!(work.contains("x = 25   # the middle\ny = 12.3\n"), "{work}");
        let read = |folder: &Path| std::fs::read_to_string(folder.join(manifest::FILE)).unwrap();
        assert_eq!(read(&home), MANIFEST);

        // The changes are there when the wallpaper is opened again.
        let mut again = Session::open(&home, &works).unwrap();
        assert!(again.changed());
        assert_eq!(again.manifest().text[0].x, 25.0);
        again.save().unwrap();
        assert!(!again.changed());
        assert_eq!(read(&home), work);
        assert!(
            std::fs::read_to_string(home.join("clock.wgsl"))
                .unwrap()
                .contains("1.0")
        );
        again.close();
        assert!(!works.join("clock").exists());
    }

    #[test]
    fn revert_puts_back_the_wallpaper_of_the_library() {
        let scratch = Scratch::new("revert");
        let home = wallpaper(&scratch.0);
        let mut session = Session::open(&home, &scratch.0.join("editing")).unwrap();
        session.set_detail("author", "A").unwrap();
        session.set_detail("name", " ").unwrap();
        session.set_audio(true).unwrap();
        assert_eq!(session.manifest().author.as_deref(), Some("A"));
        assert_eq!(session.manifest().name, None);
        assert!(session.manifest().audio);
        session.set_audio(false).unwrap();
        assert!(!session.manifest().audio);
        session.set_audio(true).unwrap();
        session.flush().unwrap();
        session.revert().unwrap();
        assert!(!session.changed());
        assert_eq!(session.manifest().name.as_deref(), Some("Clock"));
        assert!(!session.manifest().audio);
        assert_eq!(session.flush(), Ok(false));
    }

    #[test]
    fn layers_are_added_copied_and_removed() {
        let scratch = Scratch::new("layers");
        let home = wallpaper(&scratch.0);
        let mut session = Session::open(&home, &scratch.0.join("editing")).unwrap();
        assert_eq!(
            session.add(Piece::Text("{media.title}")),
            Ok(Layer::Text(1))
        );
        assert_eq!(session.add(Piece::Cover), Ok(Layer::Picture(0)));
        assert_eq!(session.duplicate(Layer::Text(0)), Ok(Layer::Text(2)));
        let manifest = session.manifest();
        let texts: Vec<_> = manifest
            .text
            .iter()
            .map(|t| (t.text.as_str(), t.y))
            .collect();
        assert_eq!(
            texts,
            [("%H:%M", 42.6), ("{media.title}", 50.0), ("%H:%M", 46.6)]
        );
        assert_eq!(manifest.text[1].colour, "foreground");
        assert_eq!(manifest.picture[0].round, 8.0);

        session.remove(Layer::Text(0)).unwrap();
        session.remove(Layer::Picture(0)).unwrap();
        assert_eq!(session.manifest().text.len(), 2);
        assert!(session.manifest().picture.is_empty());
        assert!(session.remove(Layer::Shader).is_err());
        assert!(session.duplicate(Layer::Shader).is_err());
    }

    #[test]
    fn a_change_that_is_no_manifest_is_not_made() {
        let scratch = Scratch::new("refuse");
        let home = wallpaper(&scratch.0);
        let mut session = Session::open(&home, &scratch.0.join("editing")).unwrap();
        assert!(session.set(Layer::Text(0), "x", number(150.0)).is_err());
        assert!(session.set(Layer::Text(0), "text", "%Q".into()).is_err());
        assert!(
            session
                .set(Layer::Text(0), "colour", "nope".into())
                .is_err()
        );
        // A text line names this colour, so it cannot go.
        assert!(session.remove_define("foreground").is_err());
        assert!(!session.changed());
        assert_eq!(session.manifest().text[0].x, 50.0);

        session.set_define("glow", Value::Float(0.5)).unwrap();
        session
            .set_define("foreground", Value::Colour([255, 128, 0]))
            .unwrap();
        session.unset(Layer::Text(0), "align").unwrap();
        session.flush().unwrap();
        let text = std::fs::read_to_string(session.work().join(manifest::FILE)).unwrap();
        assert!(
            text.contains("# The colour of the text.\nforeground = \"#ff8000\"\nglow = 0.5\n"),
            "{text}"
        );
        assert!(!text.contains("align"));
        session.remove_define("glow").unwrap();
        assert!(!session.manifest().define.contains_key("glow"));
    }

    #[test]
    fn a_change_of_another_program_is_read() {
        let scratch = Scratch::new("poll");
        let home = wallpaper(&scratch.0);
        let mut session = Session::open(&home, &scratch.0.join("editing")).unwrap();
        assert_eq!(session.poll(), Ok(false));
        let shader = session.shader_file();
        let other = SHADER.replace("0.0", "0.5");
        std::fs::write(&shader, &other).unwrap();
        // A file system can keep a change time for a moment.
        let later = SystemTime::now() + std::time::Duration::from_secs(2);
        let file = std::fs::File::options().write(true).open(&shader).unwrap();
        file.set_modified(later).unwrap();
        drop(file);
        assert_eq!(session.poll(), Ok(true));
        assert_eq!(session.code(), other);
        assert_eq!(session.poll(), Ok(false));
        assert!(session.changed());
    }

    #[test]
    fn a_changed_file_of_a_pass_is_read_and_never_lost() {
        let scratch = Scratch::new("parts");
        let home = wallpaper(&scratch.0);
        let file = home.join(manifest::FILE);
        let text = std::fs::read_to_string(&file).unwrap();
        let pass = "[texture.a]\n[[pass]]\nfile = \"a.glsl\"\nto = \"a\"\n";
        std::fs::write(&file, format!("{text}\n{pass}")).unwrap();
        std::fs::write(home.join("a.glsl"), "one").unwrap();
        let works = scratch.0.join("editing");
        let session = Session::open(&home, &works).unwrap();
        assert!(!session.changed());
        let part = session.work().join("a.glsl");
        std::fs::write(&part, "longer").unwrap();
        let later = SystemTime::now() + std::time::Duration::from_secs(2);
        let open = std::fs::File::options().write(true).open(&part).unwrap();
        open.set_modified(later).unwrap();
        drop(open);
        // The window can close before it looks at the files again.
        session.close();
        assert_eq!(std::fs::read_to_string(&part).unwrap(), "longer");
        let mut session = Session::open(&home, &works).unwrap();
        assert!(session.changed());
        session.save().unwrap();
        assert!(!session.changed());
        let saved = std::fs::read_to_string(home.join("a.glsl")).unwrap();
        assert_eq!(saved, "longer");
        session.close();
        assert!(!part.exists());
    }

    #[test]
    fn a_copy_and_a_new_wallpaper_get_a_free_name_in_the_library_of_the_user() {
        let scratch = Scratch::new("copy");
        let home = wallpaper(&scratch.0);
        let user = scratch.0.join("user");
        let first = copy_of(&user, &home).unwrap();
        let second = copy_of(&user, &home).unwrap();
        assert_eq!(first, user.join("clock-copy"));
        assert_eq!(second, user.join("clock-copy-2"));
        let manifest = manifest::load(&first.join(manifest::FILE)).unwrap();
        assert_eq!(manifest.name.as_deref(), Some("Clock, my copy"));
        assert_eq!(manifest.source.as_deref(), Some("Clock"));

        let mut session = Session::open(&first, &scratch.0.join("editing")).unwrap();
        session.save_as(&user).unwrap();
        assert_eq!(session.name(), "clock-my-copy-copy");
        assert_eq!(
            session.manifest().name.as_deref(),
            Some("Clock, my copy, copy")
        );
        assert!(!session.changed() && session.work().join("clock.wgsl").is_file());
        assert!(!scratch.0.join("editing/clock-copy").exists());

        // Each start of "New" is a wallpaper that kabe can draw.
        for template in &TEMPLATES {
            let folder = create(&user, template).unwrap();
            let again = create(&user, template).unwrap();
            assert_eq!(folder, user.join(template.folder));
            assert_eq!(again, user.join(format!("{}-2", template.folder)));
            Wallpaper::load(folder, &Values::default()).unwrap();
        }
    }

    #[test]
    fn a_folder_name_has_small_letters_digits_and_lines() {
        assert_eq!(slug("HUD Core, my copy"), "hud-core-my-copy");
        assert_eq!(slug("  Rosé   Pine 2 "), "ros-pine-2");
        assert_eq!(slug("!!"), "wallpaper");
    }
}
