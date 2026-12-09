//! The Library screen: the live picture, the drawer of stills, and the values of the
//! wallpaper that the chosen display draws.

use std::collections::BTreeMap;

use eframe::egui::{
    self, Align, Color32, Layout, Rect, Sense, Stroke, TextureId, Ui, Vec2, pos2, vec2,
};
use kabe::manifest::Value;
use kabe::pause::OnBattery;
use kabe::render::Area;
use kabe::settings::Settings;

use super::{App, Field, Shown, pixels, rect_at, region};
use crate::catalog::{self, Source};
use crate::draft::Draft;
use crate::look::Look;
use crate::widgets::{self, FIELD, Mark, TEXT, TILE_LABEL, Tile, mono, plain, strong};

/// The width of the column at the right.
const SIDE: f32 = 300.0;

/// The size of the still of a tile.
const TILE: Vec2 = Vec2::new(143.0, 80.0);

/// The room between two tiles.
const GAP: Vec2 = Vec2::new(14.0, 8.0);

/// The width of the field of a value.
const VALUE: f32 = 126.0;

/// Reads a colour as a user types it: `#7aa2f7`, with or without the first sign.
fn parse_colour(text: &str) -> Option<[u8; 3]> {
    let digits = text.trim().trim_start_matches('#');
    let whole = digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    let [_, red, green, blue] = u32::from_str_radix(digits, 16)
        .ok()
        .filter(|_| whole)?
        .to_be_bytes();
    Some([red, green, blue])
}

/// A field for a number, with its text at the left as in the other fields. A drag across
/// it changes the number. The result says if the number changed.
fn number_field(ui: &mut Ui, field: egui::DragValue<'_>) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(VALUE, FIELD), Sense::hover());
    let mut changed = false;
    let layout = Layout::left_to_right(Align::Center).with_main_align(Align::Min);
    region(ui, rect, layout, |ui| {
        ui.spacing_mut().interact_size = rect.size();
        changed = ui.add(field).changed();
    });
    changed
}

/// The name of a value as a label: `line_width` is "Line width".
fn label_of(name: &str) -> String {
    let words = name.replace('_', " ");
    let mut letters = words.chars();
    let first = letters
        .next()
        .map(|letter| letter.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}

/// The values of a wallpaper in the order of the window: the numbers and the switches first,
/// then the colours with the palette in its order.
pub(super) fn ordered(define: &BTreeMap<String, Value>) -> Vec<(String, Value)> {
    let pairs = define.iter().map(|(name, value)| (name.clone(), *value));
    let mut values: Vec<(String, Value)> = pairs.collect();
    values.sort_by_key(|(name, value)| {
        let palette = ["background", "foreground", "accent"];
        let place = palette.iter().position(|colour| colour == name);
        let colour = matches!(value, Value::Colour(_));
        (colour, place.unwrap_or(palette.len()))
    });
    values
}

/// Why a monitor of a run with these settings draws nothing: the pause rules that are on.
fn hold(settings: &Settings) -> &'static str {
    let battery = settings.on_battery.unwrap_or(OnBattery::Pause) == OnBattery::Pause;
    match (battery, settings.pause_covered.unwrap_or(true)) {
        (true, true) => "On battery power, or under a window.",
        (true, false) => "The machine is on battery power.",
        (false, true) => "A window covers the wallpaper.",
        // The rules of the run are those of its command line.
        (false, false) => "A pause rule of the run holds it.",
    }
}

impl App {
    /// Draws the Library screen into `body`.
    pub(super) fn library_screen(&mut self, ui: &mut Ui, look: &Look, body: Rect) {
        let side = Rect::from_min_max(pos2(body.right() - SIDE, body.top()), body.max);
        let left = Rect::from_min_max(body.min, pos2(side.left(), body.bottom()));
        // The picture has the top of the window, a bit more than a third of it.
        let height = (left.height() * 0.376).round().clamp(160.0, 440.0);
        let stage = Rect::from_min_size(left.min, vec2(left.width(), height));
        let drawer = Rect::from_min_max(pos2(left.left(), stage.bottom()), left.max);
        self.stage_part(ui, look, stage);
        self.drawer(ui, look, drawer);
        self.side(ui, look, side);
        let line = Stroke::new(1.0, look.hair);
        ui.painter().hline(left.x_range(), stage.bottom(), line);
        ui.painter().vline(side.left(), body.y_range(), line);
    }

    /// The live picture of the display that is chosen, with the name of the program and
    /// the display chooser on it.
    fn stage_part(&mut self, ui: &mut Ui, look: &Look, rect: Rect) {
        let response = ui.interact(rect, ui.scope_id().with("stage"), Sense::hover());
        // The picture has the shape of the monitor, and the stage shows its middle part.
        let [width, height] = self.monitor_size().unwrap_or([1920, 1080]);
        let shape = width.max(1) as f32 / height.max(1) as f32;
        let size = rect.size();
        let picture = if size.x / size.y > shape {
            vec2(size.x, size.x / shape)
        } else {
            vec2(size.y * shape, size.y)
        };
        let part = Rect::from_center_size(pos2(0.5, 0.5), size / picture);
        let [pixels_x, pixels_y] = pixels(ui, picture);
        let scale = pixels_x as f32 / picture.x;
        // The pointer feeds the shader, as on the desktop.
        let mouse = response.hover_pos().map_or(picture / 2.0, |pointer| {
            let at = (pointer - rect.min) / size;
            (part.min.to_vec2() + at * part.size()) * picture
        });
        let mouse = [mouse.x * scale, mouse.y * scale];
        // Text and pictures of the wallpaper keep below the bar of the window (18 + 34 px
        // and a gap), so they never run into its controls.
        let below_bar = part.min.y + 60.0 / size.y * part.height();
        let area = Area([part.min.x, below_bar, part.max.x, part.max.y]);
        if let Some(id) = self.stage.draw([pixels_x, pixels_y], mouse, area) {
            ui.painter().image(id, rect, part, Color32::WHITE);
        }
        if let Some(error) = self.stage.error.clone() {
            let width = (rect.width() - 56.0).min(640.0);
            let place = rect_at(
                rect.left() + 28.0,
                rect.top() + 70.0,
                width,
                rect.height() - 90.0,
            );
            region(ui, place, Layout::top_down(Align::Min), |ui| {
                let frame = egui::Frame::new()
                    .fill(look.lift)
                    .stroke(Stroke::new(1.0, look.hair))
                    .corner_radius(10.0)
                    .inner_margin(12.0);
                frame.show(ui, |ui| widgets::text(ui, &error, mono(12.0), look.fg));
            });
        }

        let bar = rect_at(
            rect.left() + 28.0,
            rect.top() + 18.0,
            rect.width() - 56.0,
            34.0,
        );
        region(ui, bar, Layout::left_to_right(Align::Center), |ui| {
            self.nav(ui, look);
            // One monitor needs no chooser.
            if self.view.monitors.len() < 2 {
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut choices = vec!["All monitors"];
                choices.extend(self.view.monitors.iter().map(String::as_str));
                let target = self.target.as_ref();
                let place = target.and_then(|t| self.view.monitors.iter().position(|m| m == t));
                let on = Some(place.map_or(0, |place| place + 1));
                let clicked = widgets::segments(ui, look, "display", &choices, on, vec2(0.0, 30.0));
                if let Some(choice) = clicked {
                    self.target = choice
                        .checked_sub(1)
                        .map(|place| self.view.monitors[place].clone());
                    self.restage();
                }
            });
        });
    }

    /// The wallpapers of the library that the drawer shows, in its order.
    fn visible(&self) -> Vec<usize> {
        let words = self.search.trim().to_lowercase();
        let fits = |index: &usize| {
            let entry = &self.entries[*index];
            let texts = [&entry.title, &entry.series, &entry.name];
            self.source.is_none_or(|source| entry.source == source)
                && texts
                    .iter()
                    .any(|text| text.to_lowercase().contains(&words))
        };
        let mut shown: Vec<usize> = (0..self.entries.len()).filter(fits).collect();
        if self.newest {
            shown.sort_by_key(|index| std::cmp::Reverse(self.entries[*index].changed));
        } else {
            shown.sort_by_cached_key(|index| {
                let entry = &self.entries[*index];
                (entry.title.to_lowercase(), entry.series.to_lowercase())
            });
        }
        shown
    }

    /// The drawer under the picture: the parts of the library, the search, and the stills.
    fn drawer(&mut self, ui: &mut Ui, look: &Look, rect: Rect) {
        let width = rect.width() - 50.0;
        let tools = rect_at(rect.left() + 28.0, rect.top(), width, 54.0);
        let count = |source| self.entries.iter().filter(|e| e.source == source).count();
        let parts = [
            (format!("All {}", self.entries.len()), None),
            (
                format!("Shipped {}", count(Source::Shipped)),
                Some(Source::Shipped),
            ),
            (format!("Mine {}", count(Source::Mine)), Some(Source::Mine)),
        ];
        let hint = format!("Search {} wallpapers", self.entries.len());
        region(ui, tools, Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            for (label, source) in parts {
                let on = self.source == source;
                if widgets::tab(ui, look, &label, on, 13.5, true).clicked() {
                    self.source = source;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                self.sort_menu(ui, look);
                let size = vec2(250.0, 30.0);
                widgets::text_field(ui, look, &mut self.search, size, &hint, plain(TEXT), 3.0);
            });
        });

        let shown = self.visible();
        let columns = (((width + GAP.x) / (TILE.x + GAP.x)).floor() as usize).max(1);
        let grid = Rect::from_min_max(
            pos2(tools.left(), tools.bottom()),
            pos2(rect.right() - 6.0, rect.bottom()),
        );
        // A still is costly, so one frame draws one at most.
        let mut budget = true;
        region(ui, grid, Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing = GAP;
            let rows = shown.len().div_ceil(columns);
            let area = egui::ScrollArea::vertical().auto_shrink(false);
            area.show_rows(ui, TILE.y + TILE_LABEL, rows, |ui, rows| {
                for row in rows {
                    ui.horizontal(|ui| {
                        for index in shown.iter().skip(row * columns).take(columns) {
                            self.tile(ui, look, *index, &mut budget);
                        }
                    });
                }
            });
        });
    }

    /// The menu for the order of the drawer.
    fn sort_menu(&mut self, ui: &mut Ui, look: &Look) {
        ui.scope(|ui| {
            // This menu is a button, so it has the line of one.
            let widgets = &mut ui.visuals_mut().widgets;
            for state in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.open,
            ] {
                state.bg_stroke = Stroke::new(1.0, look.fg);
                state.corner_radius = 8.into();
            }
            ui.spacing_mut().interact_size.y = 30.0;
            let now = if self.newest {
                "Newest first"
            } else {
                "By name"
            };
            let menu = egui::ComboBox::from_id_salt("order").selected_text(now);
            menu.show_ui(ui, |ui| {
                ui.selectable_value(&mut self.newest, true, "Newest first");
                ui.selectable_value(&mut self.newest, false, "By name");
            });
        });
    }

    /// The monitors that draw the wallpaper at this place of the list, for its tile.
    fn mark(&self, index: usize) -> String {
        let monitors = &self.view.monitors;
        let draws = |shown: &&Option<Shown>| **shown == Some(Shown::Entry(index));
        let count = self.view.each.iter().filter(draws).count();
        if monitors.len() < 2 || count == 0 {
            return String::new();
        }
        if count == monitors.len() {
            return "all monitors".to_string();
        }
        let pairs = monitors.iter().zip(&self.view.each);
        let names = pairs
            .filter(|(_, shown)| draws(shown))
            .map(|(name, _)| name.as_str());
        names.collect::<Vec<_>>().join(", ")
    }

    /// The still of the wallpaper at this place of the list. It is drawn when it is not
    /// there or is an old one, and `budget` allows it: one thread draws one still at a time.
    pub(super) fn still(&mut self, ui: &Ui, index: usize, budget: &mut bool) -> Option<TextureId> {
        let entry = &self.entries[index];
        let size = pixels(ui, TILE);
        let key = self.view.keys[index] ^ (u64::from(size[0]) << 32) ^ u64::from(size[1]);
        if *budget && !self.stills.is_current(&entry.name, key) {
            *budget = false;
            if !self.stills.busy(ui.ctx()) && !self.stills.is_current(&entry.name, key) {
                let values = self.draft.settings().values.clone();
                let (name, folder) = (&entry.name, entry.folder.clone());
                self.stills
                    .start(ui.ctx(), (name, key), folder, values, size);
            }
        }
        self.stills.get(&entry.name).map(|picture| picture.id())
    }

    /// One tile of the drawer. A click shows its wallpaper on the display that is chosen.
    fn tile(&mut self, ui: &mut Ui, look: &Look, index: usize, budget: &mut bool) {
        let picture = self.still(ui, index, budget);
        let entry = &self.entries[index];
        let tile = Tile {
            picture,
            title: &entry.title,
            mark: &self.mark(index),
            chosen: self.chosen() == Some(&Shown::Entry(index)),
            sound: entry.manifest.audio,
            size: TILE,
        };
        if widgets::tile(ui, look, &tile).clicked() {
            self.draft.show(&entry.name, self.target.as_deref());
            self.apply();
        }
    }

    /// The column at the right: the wallpaper of the display that is chosen, and the run.
    fn side(&mut self, ui: &mut Ui, look: &Look, rect: Rect) {
        let inner = rect.shrink2(vec2(26.0, 24.0));
        let run = rect_at(inner.left(), inner.bottom() - 84.0, inner.width(), 84.0);
        let about = Rect::from_min_max(inner.min, pos2(inner.right(), run.top() - 12.0));
        region(ui, about, Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            match self.chosen().cloned() {
                Some(Shown::Entry(index)) => self.about(ui, look, index),
                Some(Shown::Other(path)) => {
                    widgets::text(ui, "Not in the library", plain(12.5), look.dim);
                    widgets::text(ui, &path.display().to_string(), mono(12.0), look.fg);
                }
                None => {
                    widgets::text(ui, "No wallpaper yet. Click one.", plain(TEXT), look.dim);
                }
            }
        });
        region(ui, run, Layout::top_down(Align::Min), |ui| {
            self.run_part(ui, look)
        });
    }

    /// The name of a wallpaper, who made it, and a field for each of its values.
    fn about(&mut self, ui: &mut Ui, look: &Look, index: usize) {
        let entry = self.entries[index].clone();
        let width = ui.available_width();
        if !entry.series.is_empty() {
            widgets::text(ui, &entry.series, plain(12.5), look.dim);
        }
        widgets::wide(ui, look, &entry.title, 30.0, 0.07, width);
        ui.add_space(4.0);
        let parts = [&entry.manifest.author, &entry.manifest.license];
        let by: Vec<&str> = parts.into_iter().flatten().map(String::as_str).collect();
        if !by.is_empty() {
            widgets::text(ui, &by.join(", "), plain(12.5), look.dim);
        }
        if entry.manifest.audio {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                widgets::mark(ui, rect.min, Mark::Sound, look.dim);
                widgets::text(ui, "Reacts to sound", plain(12.5), look.dim);
            });
        }

        // The values as the run has them: those of the settings over those of the manifest.
        let mut manifest = entry.manifest.clone();
        manifest.apply(Some(&entry.name), &self.draft.settings().values);
        let palette = ["background", "foreground", "accent"].map(|name| manifest.define.get(name));
        if palette
            .iter()
            .any(|value| matches!(value, Some(Value::Colour(_))))
        {
            ui.add_space(10.0);
            let (strip, _) = ui.allocate_exact_size(vec2(width, 12.0), Sense::hover());
            let colours = palette.into_iter().filter_map(|value| match value {
                Some(Value::Colour([red, green, blue])) => {
                    Some(Color32::from_rgb(*red, *green, *blue))
                }
                _ => None,
            });
            for (place, colour) in colours.enumerate() {
                let block = rect_at(strip.left() + 38.0 * place as f32, strip.top(), 34.0, 12.0);
                widgets::swatch(ui, look, block, colour);
            }
        }
        ui.add_space(16.0);
        for (name, value) in ordered(&manifest.define) {
            self.value_row(ui, look, &entry.name, &name, value);
        }
        let own = self.draft.settings().values.own.contains_key(&entry.name);
        if own {
            ui.add_space(8.0);
            if widgets::link(ui, look, "Back to its own values").clicked() {
                self.draft.clear_values(&entry.name);
                self.changed();
            }
        }
        ui.add_space(14.0);
        let (mut edit, mut delete) = (false, false);
        let asked = self.deleting.as_deref() == Some(entry.name.as_str());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            edit = widgets::button(ui, look, "Edit", false, 0.0).clicked();
            if entry.source == Source::Mine && !asked {
                delete = widgets::link(ui, look, "Delete").clicked();
            }
        });
        if asked {
            ui.add_space(10.0);
            let ask = format!("Delete {}? Its folder does not come back.", entry.title);
            let ask = egui::RichText::new(ask).font(plain(12.5)).color(look.fg);
            ui.add(egui::Label::new(ask).wrap());
            ui.horizontal(|ui| {
                delete = widgets::button(ui, look, "Delete", true, 0.0).clicked();
                if widgets::button(ui, look, "Keep", false, 0.0).clicked() {
                    self.deleting = None;
                }
            });
        }
        if edit {
            self.edit_entry(index);
        } else if delete && asked {
            self.delete_entry(index);
        } else if delete {
            self.deleting = Some(entry.name.clone());
        }
    }

    /// Deletes a wallpaper of the user. A monitor that drew it draws the main wallpaper,
    /// and a main wallpaper that was it becomes the first one that came with kabe. The
    /// settings file changes at once too, since the folder does not come back.
    fn delete_entry(&mut self, index: usize) {
        self.deleting = None;
        let (Some(user), Source::Mine) = (self.library.user.clone(), self.entries[index].source)
        else {
            return;
        };
        let name = self.entries[index].name.clone();
        let shipped = self.entries.iter().find(|e| e.source == Source::Shipped);
        let main = shipped.map(|entry| entry.name.clone());
        self.draft.forget(&name, main.as_deref());
        let file = self.file.clone().filter(|_| self.locked.is_none());
        if let (Some(file), Ok(mut saved)) = (file, Draft::parse(&self.saved)) {
            saved.forget(&name, main.as_deref());
            let text = saved.text();
            if text != self.saved {
                if let Err(error) = std::fs::write(&file, &text) {
                    self.note = Some(format!("cannot write {}: {error}", file.display()));
                    return;
                }
                self.saved = text;
            }
        }
        if self
            .editor
            .session
            .as_ref()
            .is_some_and(|s| s.name() == name)
        {
            self.editor.session = None;
        }
        self.stills.forget(&name);
        let works = self.works();
        if let Err(error) = catalog::delete(&user, works.as_deref(), &name) {
            self.note = Some(error);
        }
        self.entries = catalog::scan(&self.library);
        self.apply();
    }

    /// The label of a value and the field that changes it for this wallpaper.
    fn value_row(&mut self, ui: &mut Ui, look: &Look, wallpaper: &str, name: &str, value: Value) {
        let size = vec2(ui.available_width(), 38.0);
        let label = label_of(name);
        let mut new = None;
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            widgets::text(ui, &label, plain(TEXT), look.fg);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| match value {
                Value::Float(mut number) => {
                    // The text is the number as the settings file gets it: 6.0, not 6.
                    let field = egui::DragValue::new(&mut number)
                        .speed(0.05)
                        .custom_formatter(|number, _| format!("{number:?}"));
                    if number_field(ui, field) && (number as f32).is_finite() {
                        // A drag adds small steps, and their sum has noise in its last digits.
                        new = Some(Value::Float((number * 100.0).round() / 100.0));
                    }
                }
                Value::Int(mut number) => {
                    let all = i64::from(i32::MIN)..=i64::from(i32::MAX);
                    let field = egui::DragValue::new(&mut number).speed(0.1).range(all);
                    new = number_field(ui, field).then_some(Value::Int(number));
                }
                Value::Bool(mut on) => {
                    let changed = widgets::switch(ui, look, &mut on, &label).changed();
                    new = changed.then_some(Value::Bool(on));
                }
                Value::Colour(colour) => {
                    let id = format!("{wallpaper}.{name}");
                    new = self.colour_field(ui, look, &id, colour).map(Value::Colour);
                }
            });
        });
        if let Some(new) = new {
            self.draft.set_value(Some(wallpaper), name, new);
            self.changed();
        }
    }

    /// A field for a colour: its block, which opens the picker, and its text. The result
    /// is a new colour.
    pub(super) fn colour_field(
        &mut self,
        ui: &mut Ui,
        look: &Look,
        id: &str,
        colour: [u8; 3],
    ) -> Option<[u8; 3]> {
        let [red, green, blue] = colour;
        let shown = format!("#{red:02x}{green:02x}{blue:02x}");
        let field = Field {
            id,
            hint: "",
            width: VALUE,
            left: 21.0,
        };
        let (rect, typed) = self.value_field(ui, look, field, shown);
        let typed = typed.and_then(|text| parse_colour(&text));

        let block = rect_at(rect.left() + 8.0, rect.center().y - 6.5, 13.0, 13.0);
        widgets::swatch(ui, look, block, Color32::from_rgb(red, green, blue));
        let open = ui.interact(
            block.expand(4.0),
            ui.scope_id().with(("pick", id)),
            Sense::click(),
        );
        let mut picked = None;
        let popup = egui::Popup::from_toggle_button_response(&open)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        popup.show(|ui| {
            let mut now = Color32::from_rgb(red, green, blue);
            let alpha = egui::color_picker::Alpha::Opaque;
            if egui::color_picker::color_picker_color32(ui, &mut now, alpha) {
                picked = Some([now.r(), now.g(), now.b()]);
            }
        });
        picked.or(typed)
    }

    /// The state of the run, and the buttons that start, hold and end it.
    fn run_part(&mut self, ui: &mut Ui, look: &Look) {
        ui.spacing_mut().item_spacing.y = 2.0;
        let width = ui.available_width();
        match &self.link.state {
            Some(state) => {
                let chosen = |m: &&kabe::command::Monitor| Some(&m.name) == self.target.as_ref();
                let monitors = &state.monitors;
                let monitor = monitors.iter().find(chosen).or(monitors.first());
                // The run draws, and a pause rule holds this monitor.
                let held = !state.paused && monitor.is_some_and(|monitor| monitor.paused);
                let title = match (state.paused, held) {
                    (true, _) => "Paused",
                    (false, true) => "Paused by a rule",
                    (false, false) => "Running",
                };
                widgets::text(ui, title, strong(TEXT), look.fg);
                let limit = monitor.map(|monitor| format!("{} frames per second", monitor.fps));
                let line = if held {
                    hold(self.draft.settings()).to_string()
                } else {
                    limit.unwrap_or_default()
                };
                widgets::text(ui, &line, plain(12.5), look.dim);
            }
            None => {
                widgets::text(ui, "No run is active", strong(TEXT), look.fg);
                widgets::text(
                    ui,
                    "The desktop has no wallpaper of kabe.",
                    plain(12.5),
                    look.dim,
                );
            }
        }
        ui.add_space(10.0);
        self.run_buttons(ui, look, width);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_colour_is_six_hex_digits() {
        assert_eq!(parse_colour("#7aa2f7"), Some([0x7a, 0xa2, 0xf7]));
        assert_eq!(parse_colour(" FF8000 "), Some([255, 128, 0]));
        for text in ["", "#7aa2f", "#7aa2f7f", "#7aa2fg", "+7aa2f7", "#-7aa2f"] {
            assert_eq!(parse_colour(text), None, "{text}");
        }
    }

    #[test]
    fn a_held_monitor_names_the_pause_rules_that_are_on() {
        let hold = |text: &str| hold(&kabe::settings::parse(text).unwrap());
        assert_eq!(hold(""), "On battery power, or under a window.");
        assert_eq!(
            hold("covered = \"draw\""),
            "The machine is on battery power."
        );
        for battery in ["\"draw\"", "30"] {
            let text = format!("battery = {battery}");
            assert_eq!(hold(&text), "A window covers the wallpaper.");
        }
        assert_eq!(
            hold("covered = \"draw\"\nbattery = \"draw\""),
            "A pause rule of the run holds it."
        );
    }

    #[test]
    fn the_name_of_a_value_is_a_label() {
        assert_eq!(label_of("speed"), "Speed");
        assert_eq!(label_of("line_width"), "Line width");
        assert_eq!(label_of(""), "");
    }
}
