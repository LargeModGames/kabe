//! The dock of the Editor: the layers of the wallpaper, and the fields of the one that is
//! chosen.

use eframe::egui::{self, Align, Color32, Layout, Rect, Sense, Stroke, Ui, pos2, vec2};
use kabe::manifest::{Picture, Text, Value};
use kabe::text::Align as Side;

use super::{Tab, first, ground, outline, shown};
use crate::app::{App, Field, region};
use crate::edit::{Layer, PIECES, Piece, number};
use crate::look::Look;
use crate::widgets::{self, FIELD, Mark, TEXT, mono, plain, strong};

/// The height of a row of the layer list.
const ROW: f32 = 28.0;

/// The sides of a layer that can be at its position, as the manifest names them.
const SIDES: [(&str, Side); 3] = [
    ("left", Side::Left),
    ("centre", Side::Centre),
    ("right", Side::Right),
];

/// A label above what `add` draws, in a column of `width`.
pub(super) fn labelled(
    ui: &mut Ui,
    look: &Look,
    label: &str,
    width: f32,
    add: impl FnOnce(&mut Ui),
) {
    ui.allocate_ui_with_layout(vec2(width, 48.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 4.0;
        widgets::text(ui, label, plain(12.0), look.dim);
        add(ui);
    });
}

/// A menu in the look of a field, with a block of `swatch` before its text. `add` puts its
/// choices in.
pub(super) fn chooser(
    ui: &mut Ui,
    look: &Look,
    (salt, now, swatch): (&str, &str, Option<Color32>),
    width: f32,
    add: impl FnOnce(&mut Ui),
) {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for state in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.open,
        ] {
            state.bg_stroke = Stroke::new(1.0, look.hair);
            state.weak_bg_fill = look.bg;
            state.bg_fill = look.bg;
        }
        ui.spacing_mut().interact_size.y = FIELD;
        // The room of the block is kept with spaces before the text.
        let now = match swatch {
            Some(_) => format!("     {now}"),
            None => now.to_string(),
        };
        let text = egui::RichText::new(now).font(plain(TEXT)).color(look.fg);
        let menu = egui::ComboBox::from_id_salt(salt)
            .selected_text(text)
            .width(width);
        let response = menu.show_ui(ui, add).response;
        if let Some(colour) = swatch {
            let rect = response.rect;
            let left = rect.left() + ui.spacing().button_padding.x + 1.0;
            let block = Rect::from_center_size(pos2(left + 6.0, rect.center().y), vec2(12.0, 12.0));
            widgets::swatch(ui, look, block, colour);
        }
    });
}

impl App {
    /// Draws the dock into `rect`.
    pub(super) fn dock(&mut self, ui: &mut Ui, look: &Look, rect: Rect) {
        ground(ui, rect, look.lift);
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), 36.0));
        self.dock_tabs(ui, look, head);
        let body = Rect::from_min_max(pos2(rect.left(), head.bottom()), rect.max);
        let tab = self.editor.tab;
        if tab == Tab::Shader {
            self.shader_tab(ui, look, body);
            return outline(ui, look, rect);
        }
        let inner = body.shrink2(vec2(12.0, 12.0));
        region(ui, inner, Layout::top_down(Align::Min), |ui| {
            let area = egui::ScrollArea::vertical().auto_shrink(false);
            area.show(ui, |ui| {
                ui.set_width(ui.available_width());
                match tab {
                    Tab::Layers => {
                        self.layer_list(ui, look);
                        ui.add_space(10.0);
                        self.add_layer(ui, look);
                        ui.add_space(14.0);
                        let size = vec2(ui.available_width(), 1.0);
                        let (rule, _) = ui.allocate_exact_size(size, Sense::hover());
                        let line = Stroke::new(1.0, look.hair);
                        ui.painter().hline(rect.x_range(), rule.top(), line);
                        ui.add_space(14.0);
                        self.layer_fields(ui, look);
                    }
                    Tab::Values => self.values_tab(ui, look),
                    Tab::Details => self.details_tab(ui, look),
                    Tab::Shader => {}
                }
            });
        });
        outline(ui, look, rect);
    }

    /// The names of the parts of the dock. A click shows a part.
    fn dock_tabs(&mut self, ui: &mut Ui, look: &Look, head: Rect) {
        let tabs = [
            (Tab::Layers, "Layers"),
            (Tab::Shader, "Shader"),
            (Tab::Values, "Values"),
            (Tab::Details, "Details"),
        ];
        let width = head.width() / tabs.len() as f32;
        let line = Stroke::new(1.0, look.hair);
        let last = tabs.len() - 1;
        for (place, (tab, label)) in tabs.into_iter().enumerate() {
            let left = head.left() + width * place as f32;
            let cell = Rect::from_min_size(pos2(left, head.top()), vec2(width, head.height()));
            let id = ui.scope_id().with(("dock-tab", place));
            let response = ui.interact(cell, id, Sense::click());
            let on = self.editor.tab == tab;
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, label));
            if !on {
                // The ground of an end part follows the round corners of the panel.
                let round = egui::CornerRadius {
                    nw: if place == 0 { 10 } else { 0 },
                    ne: if place == last { 10 } else { 0 },
                    sw: 0,
                    se: 0,
                };
                let fill = if response.hovered() {
                    look.hover
                } else {
                    look.bg
                };
                ui.painter().rect_filled(cell, round, fill);
                ui.painter().hline(cell.x_range(), cell.bottom(), line);
            }
            if place > 0 {
                ui.painter().vline(cell.left(), cell.y_range(), line);
            }
            let (font, color) = if on {
                (strong(TEXT), look.fg)
            } else {
                (plain(TEXT), look.dim)
            };
            let align = egui::Align2::CENTER_CENTER;
            ui.painter().text(cell.center(), align, label, font, color);
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.editor.tab = tab;
            }
        }
    }

    /// The layers, the front one first. A click chooses one.
    fn layer_list(&mut self, ui: &mut Ui, look: &Look) {
        let Some(session) = &self.editor.session else {
            return;
        };
        let manifest = session.manifest();
        let texts = manifest.text.iter().enumerate().rev();
        let texts = texts.map(|(index, text)| (Layer::Text(index), Mark::Text, text.text.clone()));
        let pictures = manifest.picture.iter().enumerate().rev();
        let pictures = pictures.map(|(index, picture)| {
            let label = picture.picture.clone();
            (Layer::Picture(index), Mark::Picture, label)
        });
        let shader = manifest.shader.display().to_string();
        let shader = (Layer::Shader, Mark::Shader, shader);
        let rows: Vec<_> = texts.chain(pictures).chain([shader]).collect();
        ui.spacing_mut().item_spacing.y = 2.0;
        for (layer, mark, label) in rows {
            let size = vec2(ui.available_width(), ROW);
            let (row, response) = ui.allocate_exact_size(size, Sense::click());
            let chosen = self.editor.chosen == layer;
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, chosen, &label)
            });
            let color = if chosen {
                ui.painter().rect_filled(row, 6.0, look.fg);
                look.bg
            } else {
                if response.hovered() {
                    ui.painter().rect_filled(row, 6.0, look.hover);
                }
                look.fg
            };
            widgets::mark(
                ui,
                pos2(row.left() + 8.0, row.center().y - 7.0),
                mark,
                color,
            );
            let mut job = egui::text::LayoutJob::simple_singleline(label, mono(12.5), color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(row.width() - 40.0);
            let galley = ui.painter().layout_job(job);
            let at = pos2(row.left() + 30.0, row.center().y - galley.size().y / 2.0);
            ui.painter().galley(at, galley, color);
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.editor.chosen = layer;
            }
        }
    }

    /// The button that adds a layer, and its menu of ready layers.
    fn add_layer(&mut self, ui: &mut Ui, look: &Look) {
        let button = widgets::button(ui, look, "Add layer", false, 0.0);
        let mut picked = None;
        let frame = egui::Frame::new()
            .fill(look.bg)
            .stroke(Stroke::new(1.0, look.fg))
            .corner_radius(8.0)
            .inner_margin(8.0);
        let popup = egui::Popup::from_toggle_button_response(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(frame);
        popup.show(|ui| {
            let mut group = |ui: &mut Ui, (title, pieces): (&str, &[(&str, Piece)])| {
                ui.spacing_mut().item_spacing.y = 0.0;
                widgets::text(ui, title, plain(12.0), look.dim);
                ui.add_space(4.0);
                for (name, piece) in pieces {
                    let (row, response) = ui.allocate_exact_size(vec2(168.0, 26.0), Sense::click());
                    response
                        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *name));
                    if response.hovered() {
                        ui.painter().rect_filled(row, 6.0, look.hover);
                    }
                    let at = pos2(row.left() + 8.0, row.center().y);
                    let align = egui::Align2::LEFT_CENTER;
                    ui.painter().text(at, align, *name, plain(TEXT), look.fg);
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        picked = Some(*piece);
                    }
                }
            };
            let [clock, track, own] = PIECES;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.vertical(|ui| {
                    group(ui, clock);
                    ui.add_space(8.0);
                    group(ui, own);
                });
                ui.vertical(|ui| group(ui, track));
            });
            if picked.is_some() {
                ui.close();
            }
        });
        if let Some(layer) = picked.and_then(|piece| self.edit(|session| session.add(piece))) {
            self.editor.chosen = layer;
        }
    }

    /// The fields of the layer that is chosen.
    fn layer_fields(&mut self, ui: &mut Ui, look: &Look) {
        let Some(session) = &self.editor.session else {
            return;
        };
        let (manifest, layer) = (session.manifest(), self.editor.chosen);
        match layer {
            Layer::Text(index) => match manifest.text.get(index).cloned() {
                Some(text) => self.text_fields(ui, look, layer, &text),
                None => self.editor.chosen = Layer::Shader,
            },
            Layer::Picture(index) => match manifest.picture.get(index).cloned() {
                Some(picture) => self.picture_fields(ui, look, layer, &picture),
                None => self.editor.chosen = Layer::Shader,
            },
            Layer::Shader => self.shader_fields(ui, look),
        }
    }

    /// The name of the kind of layer, with the buttons that copy the layer and take it away.
    fn layer_head(&mut self, ui: &mut Ui, look: &Look, title: &str, layer: Layer) {
        ui.horizontal(|ui| {
            widgets::text(ui, title, strong(TEXT), look.fg);
            if layer == Layer::Shader {
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if widgets::small(ui, look, "Remove").clicked()
                    && self.edit(|session| session.remove(layer)).is_some()
                {
                    self.editor.chosen = Layer::Shader;
                }
                if widgets::small(ui, look, "Duplicate").clicked()
                    && let Some(copy) = self.edit(|session| session.duplicate(layer))
                {
                    self.editor.chosen = copy;
                }
            });
        });
        ui.add_space(8.0);
    }

    /// A field for a number of a layer, with its label. A number that the manifest cannot
    /// have stays in the field and changes nothing.
    fn number(
        &mut self,
        ui: &mut Ui,
        look: &Look,
        cell: (&str, &str, f32),
        layer: Layer,
        now: f32,
    ) {
        let (label, key, width) = cell;
        let id = format!("{layer:?}.{key}");
        let mut typed = None;
        labelled(ui, look, label, width, |ui| {
            let field = Field {
                id: &id,
                hint: "",
                width,
                left: 0.0,
            };
            typed = self.value_field(ui, look, field, shown(now)).1;
        });
        let value = typed.and_then(|text| text.trim().parse::<f64>().ok());
        if let Some(value) = value.filter(|value| value.is_finite()) {
            self.edit(|session| session.set(layer, key, number(value)));
        }
    }

    /// The fields that a text line and a picture share: where the layer is, and how large.
    fn placed(&mut self, ui: &mut Ui, look: &Look, layer: Layer, at: [f32; 3]) {
        let width = ((ui.available_width() - 16.0) / 3.0).floor();
        let [x, y, size] = at;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            self.number(ui, look, ("X, percent", "x", width), layer, x);
            self.number(ui, look, ("Y, percent", "y", width), layer, y);
            self.number(ui, look, ("Size, percent", "size", width), layer, size);
        });
    }

    /// The choice of the side of a layer that is at its position.
    fn align_field(&mut self, ui: &mut Ui, look: &Look, layer: Layer, now: Side, width: f32) {
        labelled(ui, look, "Align", width, |ui| {
            let on = SIDES.iter().position(|(_, side)| *side == now);
            let names = ["Left", "Centre", "Right"];
            if let Some(side) = widgets::segments(ui, look, "align", &names, on, vec2(width, FIELD))
            {
                self.edit(|session| session.set(layer, "align", SIDES[side].0.into()));
            }
        });
    }

    /// The fields of a text line.
    fn text_fields(&mut self, ui: &mut Ui, look: &Look, layer: Layer, text: &Text) {
        self.layer_head(ui, look, "Text layer", layer);
        ui.spacing_mut().item_spacing.y = 10.0;
        let width = ui.available_width();
        let mut typed = None;
        labelled(ui, look, "Text", width, |ui| {
            let field = Field {
                id: &format!("{layer:?}.text"),
                hint: "",
                width,
                left: 0.0,
            };
            typed = self.value_field(ui, look, field, text.text.clone()).1;
        });
        if let Some(typed) = typed {
            self.edit(|session| session.set(layer, "text", typed.into()));
        }
        self.placed(ui, look, layer, [text.x, text.y, text.size]);
        self.align_field(ui, look, layer, text.align, width);

        let half = ((width - 8.0) / 2.0).floor();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            // The name of a font family, or nothing for the sans-serif font of the system.
            let mut typed = None;
            let now = text.font.clone().unwrap_or_default();
            labelled(ui, look, "Font", half, |ui| {
                // The fonts of the system are a menu, when they are read.
                if self.editor.fonts.is_empty() {
                    let field = Field {
                        id: &format!("{layer:?}.font"),
                        hint: "System sans",
                        width: half,
                        left: 0.0,
                    };
                    typed = self.value_field(ui, look, field, now.clone()).1;
                    return;
                }
                let label = if now.is_empty() { "System sans" } else { &now };
                let salt = format!("{layer:?}.font");
                chooser(ui, look, (&salt, label, None), half, |ui| {
                    if ui.selectable_label(now.is_empty(), "System sans").clicked() {
                        typed = Some(String::new());
                    }
                    for family in &self.editor.fonts {
                        if ui.selectable_label(*family == now, family).clicked() {
                            typed = Some(family.clone());
                        }
                    }
                });
            });
            match typed.as_deref().map(str::trim) {
                Some("") => drop(self.edit(|session| session.unset(layer, "font"))),
                Some(font) => drop(self.edit(|session| session.set(layer, "font", font.into()))),
                None => {}
            }
            self.colour(ui, look, layer, &text.colour, half);
        });
    }

    /// The colour of a text line: a colour of the wallpaper by its name, or one of its own.
    fn colour(&mut self, ui: &mut Ui, look: &Look, layer: Layer, now: &str, width: f32) {
        let Some(session) = &self.editor.session else {
            return;
        };
        let values = session.manifest().define.iter();
        let named: Vec<(String, [u8; 3])> = values
            .filter_map(|(name, value)| match value {
                Value::Colour(colour) => Some((name.clone(), *colour)),
                _ => None,
            })
            .collect();
        let own = named.iter().all(|(name, _)| name != now);
        let mut picked = None;
        labelled(ui, look, "Colour", width, |ui| {
            let salt = format!("{layer:?}.colour");
            let label = if own { "Own colour" } else { now };
            let block = named.iter().find(|(name, _)| name == now);
            let block = block.map(|(_, [red, green, blue])| Color32::from_rgb(*red, *green, *blue));
            chooser(ui, look, (&salt, label, block), width, |ui| {
                for (name, _) in &named {
                    if ui.selectable_label(name == now, name).clicked() {
                        picked = Some(name.clone());
                    }
                }
                if ui.selectable_label(own, "Own colour").clicked() && !own {
                    picked = Some("#ffffff".to_string());
                }
            });
            // A colour of its own has the field of a colour.
            let digits = now.trim_start_matches('#');
            let rgb = u32::from_str_radix(digits, 16).ok().filter(|_| own);
            if let Some([_, red, green, blue]) = rgb.map(u32::to_be_bytes) {
                let id = format!("{layer:?}.own");
                if let Some([red, green, blue]) =
                    self.colour_field(ui, look, &id, [red, green, blue])
                {
                    picked = Some(format!("#{red:02x}{green:02x}{blue:02x}"));
                }
            }
        });
        if let Some(colour) = picked {
            self.edit(|session| session.set(layer, "colour", colour.into()));
        }
    }

    /// The fields of a picture.
    fn picture_fields(&mut self, ui: &mut Ui, look: &Look, layer: Layer, picture: &Picture) {
        self.layer_head(ui, look, "Picture layer", layer);
        ui.spacing_mut().item_spacing.y = 10.0;
        let width = ui.available_width();
        labelled(ui, look, "Picture", width, |ui| {
            widgets::text(ui, "The cover of the playing track", plain(TEXT), look.fg);
        });
        self.placed(ui, look, layer, [picture.x, picture.y, picture.size]);
        let narrow = ((width - 8.0) / 3.0).floor();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            self.align_field(ui, look, layer, picture.align, width - 8.0 - narrow);
            let cell = ("Round, percent", "round", narrow);
            self.number(ui, look, cell, layer, picture.round);
        });
    }

    /// What the dock says about the shader, and the way to the program of the user for it.
    fn shader_fields(&mut self, ui: &mut Ui, look: &Look) {
        self.layer_head(ui, look, "Shader layer", Layer::Shader);
        let Some(session) = &self.editor.session else {
            return;
        };
        let file = session.shader_file();
        let name = session.manifest().shader.display().to_string();
        ui.spacing_mut().item_spacing.y = 10.0;
        let width = ui.available_width();
        labelled(ui, look, "File", width, |ui| {
            widgets::text(ui, &name, mono(12.5), look.fg);
        });
        if widgets::button(ui, look, "Open in my editor", false, 0.0).clicked() {
            // The file has what the window shows.
            let flushed = self.editor.session.as_mut().map(|session| session.flush());
            match flushed {
                Some(Err(error)) => self.note = Some(first(&error)),
                _ => crate::app::open(&file),
            }
        }
        let note = "kabe reads the file again when it changes on disk.";
        let note = egui::RichText::new(note).font(plain(12.5)).color(look.dim);
        ui.add(egui::Label::new(note).wrap());
    }
}
