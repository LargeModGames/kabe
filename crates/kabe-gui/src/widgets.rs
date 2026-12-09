//! The widgets of the window, in its look: thin lines, round corners, an inverted fill on
//! what is chosen.

use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Rect, Response, Role, Sense,
    Stroke, StrokeKind, TextureId, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use eframe::epaint::RectShape;

use crate::look::{Look, STRONG, WIDE, mix};

/// The size of the text that is read.
pub const TEXT: f32 = 13.0;

/// The height of a button.
pub const BUTTON: f32 = 32.0;

/// The height of a field.
pub const FIELD: f32 = 28.0;

/// The font of plain text.
pub fn plain(size: f32) -> FontId {
    FontId::proportional(size)
}

/// The font of text that carries weight.
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(STRONG.into()))
}

/// The font of values and paths.
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// The ring around the widget that has the keyboard.
fn focus(ui: &Ui, look: &Look, response: &Response, rect: Rect, radius: f32) {
    if response.has_focus() {
        let ring = Stroke::new(2.0, look.accent);
        ui.painter()
            .rect_stroke(rect.expand(2.0), radius + 2.0, ring, StrokeKind::Outside);
    }
}

/// A line of text with no wrap, and its size.
fn line(ui: &Ui, text: &str, font: FontId, color: Color32) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout_no_wrap(text.to_string(), font, color)
}

/// Plain text in one colour.
pub fn text(ui: &mut Ui, text: &str, font: FontId, color: Color32) -> Response {
    ui.label(egui::RichText::new(text).font(font).color(color))
}

/// A name in wide capitals, with `spacing` of the text size between two letters. It gets
/// smaller when it does not fit `width`, down to half its size, and then takes more lines.
pub fn wide(ui: &mut Ui, look: &Look, name: &str, size: f32, spacing: f32, width: f32) -> Response {
    let job = |size: f32, wrap: f32| {
        let format = TextFormat {
            extra_letter_spacing: size * spacing,
            ..TextFormat::simple(FontId::new(size, FontFamily::Name(WIDE.into())), look.fg)
        };
        let mut job = LayoutJob::single_section(name.to_uppercase(), format);
        job.wrap.max_width = wrap;
        job
    };
    let mut galley = ui.painter().layout_job(job(size, f32::INFINITY));
    if galley.size().x > width {
        let fitted = (size * width / galley.size().x).max(size * 0.5);
        galley = ui.painter().layout_job(job(fitted, width));
    }
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, look.fg);
    response
}

/// A word of the navigation, with a line under the one that is chosen.
pub fn tab(ui: &mut Ui, look: &Look, text: &str, on: bool, size: f32, dim: bool) -> Response {
    let color = if on || !dim { look.fg } else { look.dim };
    let font = if on { strong(size) } else { plain(size) };
    // The width is that of the strong text, so the words do not move when the choice does.
    let width = line(ui, text, strong(size), color).size().x;
    let galley = line(ui, text, font, color);
    let size = vec2(width, galley.size().y + 8.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, text));
    ui.painter()
        .galley(rect.min + vec2(0.0, 4.0), galley, color);
    if on {
        let under = Stroke::new(1.0, look.fg);
        ui.painter()
            .hline(rect.x_range(), rect.bottom() - 0.5, under);
    }
    focus(ui, look, &response, rect, 2.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A row of choices in one frame. The one that is chosen has the inverted fill. The parts
/// share the room up to the width of `size` in equal parts. The result is the choice that was
/// clicked.
pub fn segments(
    ui: &mut Ui,
    look: &Look,
    salt: &str,
    choices: &[&str],
    on: Option<usize>,
    size: Vec2,
) -> Option<usize> {
    let (fill, height) = (size.x, size.y);
    let galleys: Vec<_> = choices
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            let (font, color) = if on == Some(index) {
                (strong(TEXT), look.bg)
            } else {
                (plain(TEXT), look.fg)
            };
            // The width of the strong text, as for a tab.
            let width = line(ui, choice, strong(TEXT), color).size().x + 28.0;
            (line(ui, choice, font, color), width.round())
        })
        .collect();
    let total: f32 = galleys.iter().map(|(_, width)| width).sum();
    // The room that is left goes to the parts in equal shares.
    let extra = ((fill - total) / choices.len() as f32).max(0.0).floor();
    let galleys: Vec<_> = galleys
        .into_iter()
        .map(|(galley, width)| (galley, width + extra))
        .collect();
    let total = total + extra * choices.len() as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(total, height), Sense::hover());
    ui.painter().rect_filled(rect, 8.0, look.bg);
    let mut clicked = None;
    let mut left = rect.left();
    let last = choices.len().saturating_sub(1);
    for (index, (galley, width)) in galleys.into_iter().enumerate() {
        let part = Rect::from_min_size(pos2(left, rect.top()), vec2(width, height));
        let response = ui.interact(part, ui.scope_id().with((salt, index)), Sense::click());
        let chosen = on == Some(index);
        response
            .widget_info(|| WidgetInfo::selected(Role::RadioButton, true, chosen, choices[index]));
        // The fill of an end part follows the round corners of the frame.
        let corners = CornerRadius {
            nw: if index == 0 { 8 } else { 0 },
            sw: if index == 0 { 8 } else { 0 },
            ne: if index == last { 8 } else { 0 },
            se: if index == last { 8 } else { 0 },
        };
        if chosen {
            ui.painter().rect_filled(part, corners, look.fg);
        } else if response.hovered() {
            ui.painter().rect_filled(part, corners, look.hover);
        }
        let color = if chosen { look.bg } else { look.fg };
        let at = part.center() - galley.size() / 2.0;
        ui.painter().galley(at, galley, color);
        if index > 0 {
            ui.painter()
                .vline(left, rect.y_range(), Stroke::new(1.0, look.fg));
        }
        focus(ui, look, &response, part, 6.0);
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            clicked = Some(index);
        }
        left += width;
    }
    let frame = Stroke::new(1.0, look.fg);
    ui.painter()
        .rect_stroke(rect, 8.0, frame, StrokeKind::Inside);
    clicked
}

/// A button: a thin frame, or for the primary action of a screen the inverted fill.
pub fn button(ui: &mut Ui, look: &Look, text: &str, primary: bool, width: f32) -> Response {
    let (font, color) = if primary {
        (strong(TEXT), look.bg)
    } else {
        (plain(TEXT), look.fg)
    };
    let galley = line(ui, text, font, color);
    let size = vec2((galley.size().x + 32.0).max(width), BUTTON);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    let at = rect.center() - galley.size() / 2.0;
    // A button that cannot act now is a thin line and dim text.
    if !ui.is_enabled() {
        let frame = Stroke::new(1.0, look.hair);
        ui.painter()
            .rect_stroke(rect, 8.0, frame, StrokeKind::Inside);
        ui.painter()
            .galley_with_override_text_color(at, galley, look.dim);
        return response;
    }
    let fill = match (primary, response.hovered()) {
        (true, false) => look.fg,
        (true, true) => mix(look.fg, look.bg, 0.12),
        (false, false) => look.bg,
        (false, true) => look.hover,
    };
    ui.painter().rect_filled(rect, 8.0, fill);
    if !primary {
        let frame = Stroke::new(1.0, look.fg);
        ui.painter()
            .rect_stroke(rect, 8.0, frame, StrokeKind::Inside);
    }
    ui.painter().galley(at, galley, color);
    focus(ui, look, &response, rect, 8.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A small button inside a panel: a thin line, 24 pixels high.
pub fn small(ui: &mut Ui, look: &Look, text: &str) -> Response {
    let galley = line(ui, text, plain(12.5), look.fg);
    let size = vec2(galley.size().x + 18.0, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    let fill = if response.hovered() {
        look.hover
    } else {
        look.bg
    };
    ui.painter().rect_filled(rect, 6.0, fill);
    let frame = Stroke::new(1.0, look.hair);
    ui.painter()
        .rect_stroke(rect, 6.0, frame, StrokeKind::Inside);
    let at = rect.center() - galley.size() / 2.0;
    ui.painter().galley(at, galley, look.fg);
    focus(ui, look, &response, rect, 6.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A small button with a cross: it takes away what stands beside it. `label` says what.
pub fn cross(ui: &mut Ui, look: &Look, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    if response.hovered() {
        ui.painter().rect_filled(rect, 6.0, look.hover);
    }
    let color = if response.hovered() {
        look.fg
    } else {
        look.dim
    };
    let (stroke, arm) = (Stroke::new(1.4, color), 4.0);
    let centre = rect.center();
    for turn in [1.0, -1.0] {
        let ends = [
            centre + vec2(-arm, -arm * turn),
            centre + vec2(arm, arm * turn),
        ];
        ui.painter().line_segment(ends, stroke);
    }
    focus(ui, look, &response, rect, 6.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// The mark of a kind of layer, in a square of 14 pixels at `at`.
pub fn mark(ui: &Ui, at: egui::Pos2, kind: Mark, color: Color32) {
    let stroke = Stroke::new(1.4, color);
    let point = |x: f32, y: f32| at + vec2(x, y);
    let painter = ui.painter();
    match kind {
        Mark::Text => {
            painter.line_segment([point(3.0, 3.5), point(11.0, 3.5)], stroke);
            painter.line_segment([point(7.0, 3.5), point(7.0, 11.0)], stroke);
        }
        Mark::Picture => {
            let frame = Rect::from_min_max(point(2.0, 3.0), point(12.0, 11.0));
            painter.rect_stroke(frame, 1.5, stroke, StrokeKind::Inside);
            let hills = [(3.5, 9.0), (5.5, 7.0), (7.5, 9.0), (9.0, 7.8), (10.5, 9.0)];
            let hills = hills.map(|(x, y)| point(x, y)).to_vec();
            painter.add(egui::Shape::line(hills, stroke));
        }
        Mark::Shader => {
            let wave = (0..=20).map(|step| {
                let part = step as f32 / 20.0;
                point(
                    1.5 + 11.0 * part,
                    7.0 - 3.5 * (part * std::f32::consts::TAU).sin(),
                )
            });
            painter.add(egui::Shape::line(wave.collect(), stroke));
        }
        Mark::Sound => {
            for (x, top) in [(2.5, 7.0), (5.5, 3.0), (8.5, 5.5), (11.5, 8.5)] {
                painter.line_segment([point(x, top), point(x, 11.0)], stroke);
            }
        }
    }
}

/// The kinds of layer that have a mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// A line of text.
    Text,
    /// A picture.
    Picture,
    /// The shader.
    Shader,
    /// A wallpaper that reacts to sound.
    Sound,
}

/// Words that act as a button, with no frame.
pub fn link(ui: &mut Ui, look: &Look, text: &str) -> Response {
    let galley = line(ui, text, plain(TEXT), look.dim);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    let color = if response.hovered() {
        look.fg
    } else {
        look.dim
    };
    ui.painter()
        .galley_with_override_text_color(rect.min, galley, color);
    focus(ui, look, &response, rect, 2.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// The frame of a field: the ground, then after the content the line around it.
pub fn field_ground(ui: &Ui, look: &Look, rect: Rect) {
    ui.painter().rect_filled(rect, 6.0, look.bg);
}

/// The line around a field. The field that has the keyboard gets the accent.
pub fn field_frame(ui: &Ui, look: &Look, rect: Rect, focused: bool) {
    let frame = if focused {
        Stroke::new(2.0, look.accent)
    } else {
        Stroke::new(1.0, look.hair)
    };
    ui.painter()
        .rect_stroke(rect, 6.0, frame, StrokeKind::Inside);
}

/// A field for one line of text. `left` is the room that the caller fills before the text.
pub fn text_field(
    ui: &mut Ui,
    look: &Look,
    text: &mut String,
    size: Vec2,
    hint: &str,
    font: FontId,
    left: f32,
) -> (Rect, Response) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    field_ground(ui, look, rect);
    // The text has one row, in the middle of the field.
    let row = line(ui, "0", font.clone(), look.fg).size().y;
    let mut inner = Rect::from_center_size(rect.center(), vec2(rect.width() - 18.0, row));
    inner.min.x += left;
    let edit = egui::TextEdit::singleline(text)
        .frame(egui::Frame::NONE)
        .font(font.clone())
        .text_color(look.fg)
        .hint_text(egui::RichText::new(hint).font(font.clone()).color(look.dim))
        .desired_width(inner.width())
        .margin(egui::Margin::ZERO);
    let response = ui.put(inner, edit);
    // The next widget starts after the field, not after its text.
    ui.allocate_rect(rect, Sense::hover());
    field_frame(ui, look, rect, response.has_focus());
    (rect, response)
}

/// A small block of one colour, as in the palette strip.
pub fn swatch(ui: &Ui, look: &Look, rect: Rect, colour: Color32) {
    ui.painter().rect_filled(rect, 3.0, colour);
    // A block in the colour of the ground needs its line to be seen.
    let line = Stroke::new(1.0, look.hair);
    ui.painter()
        .rect_stroke(rect, 3.0, line, StrokeKind::Inside);
}

/// A ready palette: its three colours and its name. The one in use has the inverted fill.
pub fn preset(ui: &mut Ui, look: &Look, name: &str, colours: [Color32; 3], on: bool) -> Response {
    let color = if on { look.bg } else { look.fg };
    let galley = line(ui, name, plain(TEXT), color);
    let size = vec2(galley.size().x + 70.0, BUTTON);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
    let fill = match (on, response.hovered()) {
        (true, _) => look.fg,
        (false, false) => look.bg,
        (false, true) => look.hover,
    };
    ui.painter().rect_filled(rect, 8.0, fill);
    if !on {
        let frame = Stroke::new(1.0, look.hair);
        ui.painter()
            .rect_stroke(rect, 8.0, frame, StrokeKind::Inside);
    }
    for (place, colour) in colours.into_iter().enumerate() {
        let left = rect.left() + 12.0 + 14.0 * place as f32;
        let block = Rect::from_min_size(pos2(left, rect.center().y - 5.0), vec2(10.0, 10.0));
        swatch(ui, look, block, colour);
    }
    let at = pos2(rect.left() + 58.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, color);
    focus(ui, look, &response, rect, 8.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A switch for a value that is on or off.
pub fn switch(ui: &mut Ui, look: &Look, on: &mut bool, label: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(42.0, 24.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, true, *on, label));
    let (ground, knob) = if *on {
        (look.fg, look.bg)
    } else {
        (look.hair, look.fg)
    };
    ui.painter().rect_filled(rect, 12.0, ground);
    let x = if *on {
        rect.right() - 12.0
    } else {
        rect.left() + 12.0
    };
    ui.painter()
        .circle_filled(pos2(x, rect.center().y), 9.0, knob);
    focus(ui, look, &response, rect, 12.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// The still of a wallpaper in `rect`, or the ground of a panel while it is not drawn yet.
pub fn still(ui: &Ui, look: &Look, rect: Rect, picture: Option<TextureId>) {
    match picture {
        Some(id) => {
            let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let shape = RectShape::filled(rect, 6.0, Color32::WHITE).with_texture(id, all);
            ui.painter().add(shape);
        }
        None => {
            ui.painter().rect_filled(rect, 6.0, look.lift);
        }
    }
    let frame = Stroke::new(1.0, look.hair);
    ui.painter()
        .rect_stroke(rect, 6.0, frame, StrokeKind::Inside);
}

/// One wallpaper in the grid of the library.
pub struct Tile<'a> {
    /// The still of the wallpaper, when it is drawn.
    pub picture: Option<TextureId>,
    /// The name of the wallpaper.
    pub title: &'a str,
    /// The monitors that draw the wallpaper now.
    pub mark: &'a str,
    /// The wallpaper is the one of the display that is chosen.
    pub chosen: bool,
    /// The wallpaper reacts to sound.
    pub sound: bool,
    /// The size of the picture.
    pub size: Vec2,
}

/// The height of the name under the picture of a tile, with the gap above it.
pub const TILE_LABEL: f32 = 23.0;

/// Draws a tile: the still, and under it the name with the monitors that draw it.
pub fn tile(ui: &mut Ui, look: &Look, tile: &Tile<'_>) -> Response {
    let size = tile.size + vec2(0.0, TILE_LABEL);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        let label = if tile.sound {
            format!("{}, reacts to sound", tile.title)
        } else {
            tile.title.to_string()
        };
        WidgetInfo::selected(Role::Button, true, tile.chosen, label)
    });
    let picture = Rect::from_min_size(rect.min, tile.size);
    match tile.picture {
        Some(id) => {
            let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let shape = RectShape::filled(picture, 6.0, Color32::WHITE).with_texture(id, all);
            ui.painter().add(shape);
        }
        None => {
            ui.painter().rect_filled(picture, 6.0, look.lift);
        }
    }
    let frame = match (tile.chosen, response.hovered()) {
        (true, _) => Stroke::new(2.0, look.fg),
        (false, true) => Stroke::new(1.0, look.fg),
        (false, false) => Stroke::new(1.0, look.hair),
    };
    ui.painter()
        .rect_stroke(picture, 6.0, frame, StrokeKind::Inside);
    focus(ui, look, &response, picture, 6.0);

    let (font, color) = if tile.chosen {
        (strong(12.0), look.fg)
    } else {
        (plain(12.0), look.dim)
    };
    let mut job =
        LayoutJob::single_section(tile.title.to_string(), TextFormat::simple(font, color));
    if !tile.mark.is_empty() {
        let mark = TextFormat::simple(strong(12.0), look.fg);
        job.append(&format!(" / {}", tile.mark), 0.0, mark);
    }
    // The sound mark stands at the end of the row, and the name ends before it.
    let room = if tile.sound { 20.0 } else { 0.0 };
    job.wrap = TextWrapping::truncate_at_width(tile.size.x - room);
    let galley = ui.painter().layout_job(job);
    ui.painter()
        .galley(pos2(rect.left(), picture.bottom() + 4.0), galley, color);
    if tile.sound {
        let at = pos2(picture.right() - 14.0, picture.bottom() + 5.0);
        mark(ui, at, Mark::Sound, color);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}
