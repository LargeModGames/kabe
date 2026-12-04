//! The draft of the settings file: what the window changes before OK writes it.

use std::num::NonZeroU32;

use kabe::aa::Aa;
use kabe::manifest::Value;
use kabe::pause::OnBattery;
use kabe::settings::{self, Settings};
use toml_edit::{DocumentMut, Item, Table, TableLike};

/// The text of a settings file. It keeps its comments and its order while its values change.
#[derive(Default)]
pub struct Draft {
    doc: DocumentMut,
    settings: Settings,
}

impl Draft {
    /// Reads the text of a settings file.
    pub fn parse(text: &str) -> Result<Self, String> {
        let settings = settings::parse(text)?;
        let doc = text
            .parse()
            .map_err(|e: toml_edit::TomlError| e.to_string())?;
        Ok(Self { doc, settings })
    }

    /// The text of the file as it is now.
    pub fn text(&self) -> String {
        self.doc.to_string()
    }

    /// What the text says. A `shader` value is as the file has it: a name or a path.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Shows the wallpaper `name` on `monitor`, or with `None` on each monitor.
    pub fn show(&mut self, name: &str, monitor: Option<&str>) {
        let root = self.doc.as_table_mut();
        // A run needs a main wallpaper, also when only one monitor gets one.
        if monitor.is_none() || !root.contains_key("shader") {
            put(root, "shader", name.into());
        }
        match monitor {
            Some(monitor) => {
                if let Some(table) = sub(root, "monitor", monitor) {
                    put(table, "shader", name.into());
                }
            }
            None => each(root, "monitor", |table| {
                table.remove("shader");
            }),
        }
        self.changed();
    }

    /// Makes `monitor` draw the main wallpaper again.
    pub fn follow_main(&mut self, monitor: &str) {
        if let Some(table) = sub(self.doc.as_table_mut(), "monitor", monitor) {
            table.remove("shader");
        }
        self.changed();
    }

    /// Gives `value` to the value `key` of the wallpaper in the folder `wallpaper`, or with
    /// `None` of each wallpaper that has a value of this name.
    pub fn set_value(&mut self, wallpaper: Option<&str>, key: &str, value: Value) {
        let root = self.doc.as_table_mut();
        let table = match wallpaper {
            Some(wallpaper) => sub(root, "wallpaper", wallpaper),
            None => root
                .entry("values")
                .or_insert_with(toml_edit::table)
                .as_table_like_mut(),
        };
        let text = match value {
            Value::Bool(value) => value.into(),
            Value::Int(value) => value.into(),
            Value::Float(value) => value.into(),
            Value::Colour([red, green, blue]) => format!("#{red:02x}{green:02x}{blue:02x}").into(),
        };
        if let Some(table) = table {
            put(table, key, text);
        }
        self.changed();
    }

    /// Takes the own values of the wallpaper in the folder `wallpaper` away.
    pub fn clear_values(&mut self, wallpaper: &str) {
        each(self.doc.as_table_mut(), "wallpaper", |_| {});
        if let Some(tables) = self
            .doc
            .get_mut("wallpaper")
            .and_then(Item::as_table_like_mut)
        {
            tables.remove(wallpaper);
        }
        self.changed();
    }

    /// Takes the wallpaper `name` out of the file: a monitor that drew it draws the main
    /// wallpaper, a main wallpaper that was `name` becomes `main`, and its own values go.
    pub fn forget(&mut self, name: &str, main: Option<&str>) {
        let is = |item: Option<&Item>| item.and_then(Item::as_str) == Some(name);
        let root = self.doc.as_table_mut();
        if is(root.get("shader")) {
            match main {
                Some(main) => put(root, "shader", main.into()),
                None => drop(root.remove("shader")),
            }
        }
        each(root, "monitor", |table| {
            if is(table.get("shader")) {
                table.remove("shader");
            }
        });
        self.clear_values(name);
    }

    /// Sets the frame limit of `monitor`, or with `None` of the run. No limit takes the key
    /// away, so the default holds.
    pub fn set_fps(&mut self, monitor: Option<&str>, fps: Option<NonZeroU32>) {
        let root = self.doc.as_table_mut();
        let table = match monitor {
            Some(monitor) => sub(root, "monitor", monitor),
            None => Some(root as &mut dyn TableLike),
        };
        if let Some(table) = table {
            match fps {
                Some(fps) => put(table, "fps", i64::from(fps.get()).into()),
                None => drop(table.remove("fps")),
            }
        }
        self.changed();
    }

    /// Sets the anti-aliasing method of `monitor`, or with `None` of the run. No method takes
    /// the key away: the monitor follows the run, and the run has the default.
    pub fn set_aa(&mut self, monitor: Option<&str>, aa: Option<Aa>) {
        let root = self.doc.as_table_mut();
        let table = match monitor {
            Some(monitor) => sub(root, "monitor", monitor),
            None => Some(root as &mut dyn TableLike),
        };
        if let Some(table) = table {
            match aa {
                Some(aa) => put(table, "aa", aa.name().into()),
                None => drop(table.remove("aa")),
            }
        }
        self.changed();
    }

    /// Sets the render scale in percent. No scale takes the key away, so the default holds.
    pub fn set_scale(&mut self, scale: Option<NonZeroU32>) {
        let root = self.doc.as_table_mut();
        match scale {
            Some(scale) => put(root, "scale", i64::from(scale.get()).into()),
            None => drop(root.remove("scale")),
        }
        self.changed();
    }

    /// Sets the rule for a covered monitor.
    pub fn set_covered(&mut self, pause: bool) {
        let rule = if pause { "pause" } else { "draw" };
        put(self.doc.as_table_mut(), "covered", rule.into());
        self.changed();
    }

    /// Sets the rule for battery power.
    pub fn set_battery(&mut self, rule: OnBattery) {
        let value = match rule {
            OnBattery::Pause => "pause".into(),
            OnBattery::Draw => "draw".into(),
            OnBattery::Limit(limit) => i64::from(limit.get()).into(),
        };
        put(self.doc.as_table_mut(), "battery", value);
        self.changed();
    }

    /// Reads the document again after a change, and drops the tables that the change left empty.
    fn changed(&mut self) {
        let root = self.doc.as_table_mut();
        for outer in ["monitor", "wallpaper"] {
            each(root, outer, |_| {});
        }
        match settings::parse(&self.doc.to_string()) {
            Ok(settings) => self.settings = settings,
            Err(error) => debug_assert!(false, "a change broke the draft: {error}"),
        }
    }
}

/// Puts a value into a table. A value that is there keeps its place and its comment.
pub fn put(table: &mut dyn TableLike, key: &str, mut value: toml_edit::Value) {
    if let Some(old) = table.get_mut(key).and_then(Item::as_value_mut) {
        *value.decor_mut() = old.decor().clone();
        *old = value;
    } else {
        table.insert(key, Item::Value(value));
    }
}

/// The table `[outer.NAME]`, made when it is not there. A name that differs only in its case
/// from a table that is there stands for that table, as the names of monitors do.
fn sub<'a>(root: &'a mut Table, outer: &str, name: &str) -> Option<&'a mut dyn TableLike> {
    let implicit = || {
        let mut table = Table::new();
        // No line `[outer]` alone above its tables.
        table.set_implicit(true);
        Item::Table(table)
    };
    let tables = root
        .entry(outer)
        .or_insert_with(implicit)
        .as_table_like_mut()?;
    let same = |(key, _): &(&str, &Item)| key.eq_ignore_ascii_case(name);
    let key = tables.iter().find(same).map(|(key, _)| key.to_string());
    let key = key.unwrap_or_else(|| name.to_string());
    tables
        .entry(&key)
        .or_insert_with(toml_edit::table)
        .as_table_like_mut()
}

/// Changes each table `[outer.NAME]`, then drops those that are empty, and `outer` with them.
fn each(root: &mut Table, outer: &str, mut change: impl FnMut(&mut dyn TableLike)) {
    let Some(tables) = root.get_mut(outer).and_then(Item::as_table_like_mut) else {
        return;
    };
    let mut empty = Vec::new();
    for (key, item) in tables.iter_mut() {
        if let Some(table) = item.as_table_like_mut() {
            change(table);
            if table.is_empty() {
                empty.push(key.get().to_string());
            }
        }
    }
    for key in empty {
        tables.remove(&key);
    }
    if tables.is_empty() {
        root.remove(outer);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    const FILE: &str = "\
# My wallpapers.
shader = \"survey-massif\"   # the main one
fps = 60

# The small screen.
[monitor.DISPLAY2]
shader = \"fields-drift\"
fps = 30

[values]
accent = \"#7aa2f7\"
";

    fn fps(rate: u32) -> Option<NonZeroU32> {
        NonZeroU32::new(rate)
    }

    #[test]
    fn a_wallpaper_for_each_monitor_keeps_the_comments_and_the_frame_limits() {
        let mut draft = Draft::parse(FILE).unwrap();
        draft.show("star-nest", None);
        assert_eq!(
            draft.text(),
            FILE.replace("survey-massif", "star-nest")
                .replace("shader = \"fields-drift\"\n", "")
        );
        let settings = draft.settings();
        assert_eq!(settings.shader, Some(PathBuf::from("star-nest")));
        assert_eq!(settings.monitors["DISPLAY2"].shader, None);
        assert_eq!(settings.monitors["DISPLAY2"].fps, fps(30));
    }

    #[test]
    fn a_wallpaper_for_one_monitor_goes_into_its_table() {
        let mut draft = Draft::parse(FILE).unwrap();
        draft.show("star-nest", Some("display2"));
        assert_eq!(draft.text(), FILE.replace("fields-drift", "star-nest"));
        draft.show("event-barrel", Some("DISPLAY1"));
        let added = "\n[monitor.DISPLAY1]\nshader = \"event-barrel\"\n";
        assert!(draft.text().contains(added), "{}", draft.text());
        assert_eq!(draft.settings().monitors.len(), 2);
        draft.follow_main("DISPLAY1");
        draft.follow_main("Display2");
        let text = draft.text();
        assert!(
            !text.contains("DISPLAY1") && !text.contains("star-nest"),
            "{text}"
        );
        assert!(
            text.contains("# The small screen.\n[monitor.DISPLAY2]\nfps = 30\n"),
            "{text}"
        );
    }

    #[test]
    fn the_first_wallpaper_of_an_empty_file_is_the_main_one_too() {
        let mut draft = Draft::parse("").unwrap();
        draft.show("star-nest", Some("eDP-1"));
        assert_eq!(
            draft.text(),
            "shader = \"star-nest\"\n\n[monitor.eDP-1]\nshader = \"star-nest\"\n"
        );
    }

    #[test]
    fn a_value_goes_to_each_wallpaper_or_to_one() {
        let mut draft = Draft::parse(FILE).unwrap();
        draft.set_value(None, "accent", Value::Colour([255, 128, 0]));
        draft.set_value(Some("survey-massif"), "speed", Value::Float(3.0));
        draft.set_value(Some("survey-massif"), "fast", Value::Bool(true));
        draft.set_value(Some("star-nest"), "steps", Value::Int(20));
        let text = draft.text();
        assert!(text.contains("[values]\naccent = \"#ff8000\"\n"), "{text}");
        assert!(
            text.contains("[wallpaper.survey-massif]\nspeed = 3.0\nfast = true\n"),
            "{text}"
        );
        assert!(!text.contains("[wallpaper]\n"), "{text}");
        let values = &draft.settings().values;
        assert_eq!(values.all["accent"], Value::Colour([255, 128, 0]));
        assert_eq!(values.own["survey-massif"]["speed"], Value::Float(3.0));
        assert_eq!(values.own["star-nest"]["steps"], Value::Int(20));
        draft.clear_values("survey-massif");
        draft.clear_values("star-nest");
        assert_eq!(draft.text(), FILE.replace("#7aa2f7", "#ff8000"));
    }

    #[test]
    fn a_deleted_wallpaper_leaves_the_file() {
        let mut draft = Draft::parse(FILE).unwrap();
        draft.set_value(Some("fields-drift"), "speed", Value::Float(3.0));
        draft.forget("fields-drift", Some("star-nest"));
        assert_eq!(
            draft.text(),
            FILE.replace("shader = \"fields-drift\"\n", "")
        );
        draft.forget("survey-massif", Some("star-nest"));
        assert_eq!(draft.settings().shader, Some(PathBuf::from("star-nest")));
        draft.forget("star-nest", None);
        assert_eq!(draft.settings().shader, None);
    }

    #[test]
    fn the_run_settings_change_in_place() {
        let mut draft = Draft::parse(FILE).unwrap();
        draft.set_fps(None, fps(144));
        draft.set_fps(Some("DISPLAY2"), None);
        draft.set_scale(fps(75));
        draft.set_covered(false);
        draft.set_battery(OnBattery::Limit(fps(30).unwrap()));
        draft.set_aa(None, Some(Aa::Smaa));
        draft.set_aa(Some("DISPLAY2"), Some(Aa::Taa));
        let text = draft.text();
        assert!(
            text.starts_with(
                "# My wallpapers.\nshader = \"survey-massif\"   # the main one\nfps = 144\n"
            ),
            "{text}"
        );
        assert!(
            text.contains("scale = 75\ncovered = \"draw\"\nbattery = 30\n"),
            "{text}"
        );
        let settings = draft.settings();
        assert_eq!(settings.aa, Some(Aa::Smaa));
        assert_eq!(settings.monitors["DISPLAY2"].aa, Some(Aa::Taa));
        assert_eq!(settings.fps, fps(144));
        assert_eq!(settings.monitors["DISPLAY2"].fps, None);
        assert_eq!(settings.pause_covered, Some(false));
        assert_eq!(
            settings.on_battery,
            Some(OnBattery::Limit(fps(30).unwrap()))
        );
        draft.set_battery(OnBattery::Pause);
        draft.set_scale(None);
        draft.set_fps(None, None);
        draft.set_aa(None, None);
        draft.set_aa(Some("DISPLAY2"), None);
        assert_eq!((draft.settings().scale, draft.settings().fps), (None, None));
        assert_eq!(draft.settings().aa, None);
        draft.follow_main("DISPLAY2");
        let text = draft.text();
        assert!(
            text.contains("battery = \"pause\"\n") && !text.contains("monitor"),
            "{text}"
        );
    }

    #[test]
    fn a_file_that_kabe_cannot_read_is_no_draft() {
        assert!(Draft::parse("fps = 0\n").is_err());
        assert!(Draft::parse("shader = \n").is_err());
    }
}
