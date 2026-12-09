//! The Values and the Details parts of the dock: the named values that the shader reads, and
//! what the library says about the wallpaper.

use eframe::egui::{self, Align, Layout, Sense, Stroke, Ui, vec2};
use kabe::manifest::Value;

use super::dock::{chooser, labelled};
use crate::app::library::ordered;
use crate::app::settings::short;
use crate::app::{App, Field, open};
use crate::look::Look;
use crate::widgets::{self, FIELD, TEXT, mono, plain, strong};

/// The kinds of a new value: the name of each one, and the value that it starts with.
const KINDS: [(&str, Value); 4] = [
    ("Number", Value::Float(1.0)),
    ("Whole number", Value::Int(1)),
    ("Colour", Value::Colour([255, 255, 255])),
    ("Switch", Value::Bool(false)),
];

/// The licences of the menu, as SPDX names them.
const LICENCES: [&str; 6] = [
    "GPL-3.0-or-later",
    "MIT",
    "Apache-2.0",
    "CC0-1.0",
    "CC-BY-4.0",
    "CC-BY-SA-4.0",
];

/// The width of the field of a default.
const DEFAULT: f32 = 126.0;

/// The kind of a value in the words of the window.
fn kind(value: Value) -> &'static str {
    match value {
        Value::Bool(_) => "switch",
        Value::Int(_) => "whole number",
        Value::Float(_) => "number",
        Value::Colour(_) => "colour",
    }
}

/// Small text that explains a part.
fn note(ui: &mut Ui, look: &Look, text: &str) {
    let text = egui::RichText::new(text).font(plain(12.5)).color(look.dim);
    ui.add(egui::Label::new(text).wrap());
}

/// A line across the dock, with room above and below it.
fn rule(ui: &mut Ui, look: &Look) {
    ui.add_space(14.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    let line = Stroke::new(1.0, look.hair);
    ui.painter().hline(rect.x_range(), rect.top(), line);
    ui.add_space(14.0);
}

impl App {
    /// The values of `[define]`: the name, the kind and the default of each one, and the
    /// fields for a new one.
    pub(super) fn values_tab(&mut self, ui: &mut Ui, look: &Look) {
        let Some(session) = &self.editor.session else {
            return;
        };
        let values = ordered(&session.manifest().define);
        ui.spacing_mut().item_spacing.y = 8.0;
        let width = ui.available_width();
        let cells = [width - DEFAULT - 92.0 - 32.0, 92.0, DEFAULT];
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (label, cell) in ["Name", "Type", "Default"].into_iter().zip(cells) {
                ui.allocate_ui_with_layout(
                    vec2(cell, 16.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_width(cell);
                        widgets::text(ui, label, plain(12.0), look.dim);
                    },
                );
            }
        });
        if values.is_empty() {
            note(ui, look, "This wallpaper has no value yet.");
        }
        for (name, value) in values {
            self.default_row(ui, look, &name, value, cells);
        }
        ui.add_space(6.0);
        self.new_value(ui, look);
        rule(ui, look);
        widgets::text(ui, "Colours of the user", strong(TEXT), look.fg);
        let palette = "The values background, foreground and accent take the palette that the \
                       user chose in Settings. The defaults here are for a user with no palette.";
        note(ui, look, palette);
    }

    /// One value: its name, its kind, the field of its default and the button that takes
    /// the value away.
    fn default_row(&mut self, ui: &mut Ui, look: &Look, name: &str, value: Value, cells: [f32; 3]) {
        let id = format!("define.{name}");
        let mut new = None;
        let mut remove = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let cell = |ui: &mut Ui, width: f32, text: &str, font, color| {
                let size = vec2(width, FIELD);
                ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                    ui.set_width(width);
                    let text = egui::RichText::new(text).font(font).color(color);
                    ui.add(egui::Label::new(text).truncate());
                });
            };
            cell(ui, cells[0], name, mono(12.5), look.fg);
            cell(ui, cells[1], kind(value), plain(12.5), look.dim);
            match value {
                Value::Float(number) => {
                    let field = Field {
                        id: &id,
                        hint: "",
                        width: DEFAULT,
                        left: 0.0,
                    };
                    let typed = self.value_field(ui, look, field, format!("{number:?}")).1;
                    let typed = typed.and_then(|text| text.trim().parse::<f64>().ok());
                    new = typed.map(Value::Float);
                }
                Value::Int(number) => {
                    let field = Field {
                        id: &id,
                        hint: "",
                        width: DEFAULT,
                        left: 0.0,
                    };
                    let typed = self.value_field(ui, look, field, number.to_string()).1;
                    let typed = typed.and_then(|text| text.trim().parse::<i64>().ok());
                    new = typed.map(Value::Int);
                }
                Value::Bool(mut on) => {
                    let size = vec2(DEFAULT, FIELD);
                    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                        ui.set_width(DEFAULT);
                        if widgets::switch(ui, look, &mut on, name).changed() {
                            new = Some(Value::Bool(on));
                        }
                    });
                }
                Value::Colour(colour) => {
                    new = self.colour_field(ui, look, &id, colour).map(Value::Colour);
                }
            }
            ui.add_space(8.0);
            remove = widgets::cross(ui, look, &format!("Remove {name}")).clicked();
        });
        if let Some(new) = new {
            self.edit(|session| session.set_define(name, new));
        }
        if remove {
            self.edit(|session| session.remove_define(name));
        }
    }

    /// The fields of a new value: its name and its kind.
    fn new_value(&mut self, ui: &mut Ui, look: &Look) {
        let width = ui.available_width();
        labelled(ui, look, "A new value", width, |ui| {
            let (name, _) = &mut self.editor.new_value;
            let size = vec2(width, FIELD);
            widgets::text_field(
                ui,
                look,
                name,
                size,
                "its name, as the shader reads it",
                mono(12.5),
                0.0,
            );
        });
        let names = KINDS.map(|(name, _)| name);
        let on = Some(self.editor.new_value.1);
        let mut kind = None;
        labelled(ui, look, "Type of the new value", width, |ui| {
            kind = widgets::segments(ui, look, "kind", &names, on, vec2(width, FIELD));
        });
        if let Some(kind) = kind {
            self.editor.new_value.1 = kind;
        }
        ui.add_space(4.0);
        if widgets::button(ui, look, "Add value", false, 0.0).clicked() {
            let (name, kind) = self.editor.new_value.clone();
            let name = name.trim().to_string();
            let taken = self.editor.session.as_ref();
            let taken = taken.is_some_and(|session| session.manifest().define.contains_key(&name));
            if taken {
                self.note = Some(format!("the wallpaper has a value `{name}` already"));
            } else if self
                .edit(|session| session.set_define(&name, KINDS[kind].1))
                .is_some()
            {
                self.editor.new_value.0.clear();
            }
        }
        ui.add_space(4.0);
        let reads = "The shader reads a value by its name. A new default draws the picture \
                     again after a moment.";
        note(ui, look, reads);
    }

    /// A field for one line of the manifest about the wallpaper.
    fn detail(&mut self, ui: &mut Ui, look: &Look, cell: (&str, &str, f32), now: &Option<String>) {
        let (label, key, width) = cell;
        let mut typed = None;
        labelled(ui, look, label, width, |ui| {
            let size = vec2(width, FIELD);
            let mut text = match &self.editing {
                Some((id, text)) if id == key => text.clone(),
                _ => now.clone().unwrap_or_default(),
            };
            let (_, response) =
                widgets::text_field(ui, look, &mut text, size, "", plain(TEXT), 0.0);
            if response.has_focus() {
                self.editing = Some((key.to_string(), text.clone()));
            } else if self.editing.as_ref().is_some_and(|(id, _)| id == key) {
                self.editing = None;
            }
            typed = response.changed().then_some(text);
        });
        if let Some(text) = typed {
            self.edit(|session| session.set_detail(key, &text));
        }
    }

    /// The name, the author and the licence of the wallpaper, its picture for the library,
    /// and its files.
    pub(super) fn details_tab(&mut self, ui: &mut Ui, look: &Look) {
        let Some(session) = &self.editor.session else {
            return;
        };
        let manifest = session.manifest().clone();
        let (home, name) = (session.home().to_path_buf(), session.name().to_string());
        ui.spacing_mut().item_spacing.y = 10.0;
        let width = ui.available_width();
        let half = ((width - 8.0) / 2.0).floor();
        self.detail(ui, look, ("Name", "name", width), &manifest.name);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            self.detail(ui, look, ("Author", "author", half), &manifest.author);
            self.licence(
                ui,
                look,
                manifest.license.as_deref().unwrap_or_default(),
                half,
            );
        });
        let other = manifest.license.as_deref();
        if other.is_some_and(|licence| !LICENCES.contains(&licence)) {
            self.detail(
                ui,
                look,
                ("Other licence", "license", width),
                &manifest.license,
            );
        }
        self.detail(ui, look, ("Made from", "source", width), &manifest.source);

        rule(ui, look);
        let mut sound = manifest.audio;
        let mut switched = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            switched = widgets::switch(ui, look, &mut sound, "Reacts to sound").changed();
            widgets::text(ui, "Reacts to sound", strong(TEXT), look.fg);
        });
        if switched {
            self.edit(|session| session.set_audio(sound));
        }
        let listens = "Turn it on when the shader reads the sound the computer plays. kabe \
                       listens only while such a wallpaper draws.";
        note(ui, look, listens);

        rule(ui, look);
        widgets::text(ui, "Picture for the library", strong(TEXT), look.fg);
        let index = self.entries.iter().position(|entry| entry.name == name);
        let mut budget = true;
        let picture = index.and_then(|index| self.still(ui, index, &mut budget));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let (rect, _) = ui.allocate_exact_size(vec2(160.0, 90.0), Sense::hover());
            widgets::still(ui, look, rect, picture);
            ui.vertical(|ui| {
                ui.add_space(26.0);
                note(ui, look, "The frame at 10 s, made again at each save.");
            });
        });

        rule(ui, look);
        ui.horizontal(|ui| {
            widgets::text(ui, "Files", strong(TEXT), look.fg);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::small(ui, look, "Open folder").clicked() {
                    open(&home);
                }
            });
        });
        let files = std::fs::read_dir(&home).ok();
        let mut files: Vec<(String, u64)> = files
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|file| {
                let size = file
                    .metadata()
                    .ok()
                    .filter(std::fs::Metadata::is_file)?
                    .len();
                Some((file.file_name().to_string_lossy().into_owned(), size))
            })
            .collect();
        files.sort();
        ui.spacing_mut().item_spacing.y = 6.0;
        for (file, size) in files {
            ui.horizontal(|ui| {
                widgets::text(ui, &file, mono(12.5), look.fg);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let size = format!("{:.1} kB", size as f64 / 1000.0);
                    widgets::text(ui, &size, mono(12.5), look.dim);
                });
            });
        }
        let path = egui::RichText::new(short(&home))
            .font(mono(12.0))
            .color(look.dim);
        ui.add(egui::Label::new(path).truncate());
    }

    /// The menu of the licences. "Other" gives a field for a licence that the menu does not
    /// have.
    fn licence(&mut self, ui: &mut Ui, look: &Look, now: &str, width: f32) {
        let listed = LICENCES.contains(&now);
        let label = match now {
            "" => "None",
            _ if listed => now,
            _ => "Other",
        };
        let mut picked = None;
        labelled(ui, look, "Licence", width, |ui| {
            chooser(ui, look, ("licence", label, None), width, |ui| {
                for licence in LICENCES {
                    if ui.selectable_label(licence == now, licence).clicked() {
                        picked = Some(licence);
                    }
                }
                let other = !listed && !now.is_empty();
                if ui.selectable_label(other, "Other").clicked() && !other {
                    picked = Some("Other");
                }
                if ui.selectable_label(now.is_empty(), "None").clicked() {
                    picked = Some("");
                }
            });
        });
        if let Some(licence) = picked {
            self.edit(|session| session.set_detail("license", licence));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_value_has_its_word() {
        let words = KINDS.map(|(_, value)| kind(value));
        assert_eq!(words, ["number", "whole number", "colour", "switch"]);
    }
}
