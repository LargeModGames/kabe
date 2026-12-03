//! The Shader part of the dock: the text of the shader, with the line of an error marked.

use std::sync::Arc;

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Align, Align2, Layout, Rect, Stroke, Ui, pos2, vec2};

use super::first;
use crate::app::{App, region};
use crate::look::Look;
use crate::widgets::{self, TEXT, mono, strong};

/// The width of the column of line numbers.
const GUTTER: f32 = 52.0;

/// The height of the line with the file name, and of the line with the error.
const STRIP: f32 = 36.0;

/// The line and the words of an error of the shader, from the text that says where it is:
/// `FILE: line 82, column 5: WORDS`. An error with no line has all its text as words.
pub(super) fn fault(error: &str) -> (Option<usize>, &str) {
    let found = error.split_once(": line ").and_then(|(_, rest)| {
        let digits = rest.find(|letter: char| !letter.is_ascii_digit())?;
        let line = rest[..digits].parse().ok()?;
        let (_, words) = rest.split_once(": ")?;
        Some((line, words))
    });
    match found {
        Some((line, words)) => (Some(line), words),
        None => (None, error),
    }
}

/// The text of a shader for the screen: a comment is dim, and the line of an error has the
/// colour of the ground, because it stands on a bar in the colour of the text.
fn coloured(look: &Look, code: &str, bad: Option<usize>) -> LayoutJob {
    let mut job = LayoutJob::default();
    let format = |color| TextFormat::simple(mono(12.5), color);
    for (index, line) in code.split_inclusive('\n').enumerate() {
        if bad == Some(index + 1) {
            job.append(line, 0.0, format(look.bg));
            continue;
        }
        let (text, comment) = line.split_at(line.find("//").unwrap_or(line.len()));
        for (part, color) in [(text, look.fg), (comment, look.dim)] {
            if !part.is_empty() {
                job.append(part, 0.0, format(color));
            }
        }
    }
    job
}

impl App {
    /// The text of the shader with the numbers of its lines, the way to the program of the
    /// user for it, and under them the error of the shader.
    pub(super) fn shader_tab(&mut self, ui: &mut Ui, look: &Look, body: Rect) {
        let Some(session) = &self.editor.session else {
            return;
        };
        let (file, name) = (session.shader_file(), session.manifest().shader.clone());
        let mut code = session.code().to_string();
        let error = self.stage.error.clone();
        let (bad, words) = error.as_deref().map_or((None, ""), fault);
        let line = Stroke::new(1.0, look.hair);

        let head = Rect::from_min_size(body.min, vec2(body.width(), STRIP));
        ui.painter().hline(head.x_range(), head.bottom(), line);
        let inner = head.shrink2(vec2(12.0, 0.0));
        let mut open = false;
        region(ui, inner, Layout::right_to_left(Align::Center), |ui| {
            open = widgets::small(ui, look, "Open in my editor").clicked();
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add_space(4.0);
                let name = name.display().to_string();
                widgets::text(ui, &name, mono(12.5), look.fg);
            });
        });
        if open {
            // The file has what the window shows.
            let flushed = self.editor.session.as_mut().map(|session| session.flush());
            match flushed {
                Some(Err(error)) => self.note = Some(first(&error)),
                _ => crate::app::open(&file),
            }
        }

        let foot = if error.is_some() { STRIP } else { 0.0 };
        let text = Rect::from_min_max(
            pos2(body.left() + 1.0, head.bottom() + 1.0),
            pos2(body.right() - 1.0, body.bottom() - foot - 1.0),
        );
        ui.painter().rect_filled(text, 0.0, look.bg);
        let mut changed = false;
        region(ui, text, Layout::top_down(Align::Min), |ui| {
            let area = egui::ScrollArea::both().auto_shrink(false);
            area.show(ui, |ui| {
                // The bar of the bad line is under the text, so it has its place first.
                let bar = ui.painter().add(egui::Shape::Noop);
                let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, _wrap: f32| {
                    let job = coloured(look, text.as_str(), bad);
                    ui.fonts_mut(|fonts| fonts.layout_job(job))
                };
                let margin = egui::Margin {
                    left: GUTTER as i8,
                    right: 12,
                    top: 6,
                    bottom: 6,
                };
                let edit = egui::TextEdit::multiline(&mut code)
                    .code_editor()
                    .frame(egui::Frame::NONE.inner_margin(margin))
                    .desired_width(f32::INFINITY)
                    .layouter(&mut layouter);
                let shown = edit.show(ui);
                changed = shown.response.changed();
                let galley: &Arc<egui::Galley> = &shown.galley;
                let left = shown.galley_pos.x - GUTTER;
                for (index, row) in galley.rows.iter().enumerate() {
                    let top = shown.galley_pos.y + row.pos.y;
                    let height = row.row.size.y;
                    let wrong = bad == Some(index + 1);
                    if wrong {
                        let width = ui.max_rect().width().max(galley.rect.width() + GUTTER);
                        let rect = Rect::from_min_size(pos2(left, top), vec2(width + 24.0, height));
                        ui.painter()
                            .set(bar, egui::Shape::rect_filled(rect, 0.0, look.fg));
                    }
                    let color = if wrong { look.bg } else { look.dim };
                    let at = pos2(left + GUTTER - 14.0, top + height / 2.0);
                    let number = (index + 1).to_string();
                    ui.painter()
                        .text(at, Align2::RIGHT_CENTER, number, mono(12.5), color);
                }
            });
        });
        if changed {
            if let Some(session) = &mut self.editor.session {
                session.set_code(code);
            }
            self.changed();
        }

        if error.is_none() {
            return;
        }
        let bar = Rect::from_min_max(pos2(body.left(), body.bottom() - foot), body.max);
        ui.painter()
            .hline(bar.x_range(), bar.top(), Stroke::new(1.0, look.fg));
        region(
            ui,
            bar.shrink2(vec2(16.0, 0.0)),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                if let Some(line) = bad {
                    widgets::text(ui, &format!("Line {line}"), strong(TEXT), look.fg);
                }
                let words = egui::RichText::new(first(words))
                    .font(mono(12.5))
                    .color(look.fg);
                ui.add(egui::Label::new(words).truncate());
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_of_the_shader_names_its_line() {
        let error = "C:\\a: b\\hud.wgsl: line 82, column 30: no definition in scope for `sped`";
        assert_eq!(
            fault(error),
            (Some(82), "no definition in scope for `sped`")
        );
        assert_eq!(fault("a.wgsl: line 7: x: y"), (Some(7), "x: y"));
        let other = "cannot read a.wgsl: the file is not there";
        assert_eq!(fault(other), (None, other));
    }

    #[test]
    fn a_comment_is_dim_and_the_bad_line_has_the_colour_of_the_ground() {
        let look = Look::new(&Default::default());
        let job = coloured(&look, "let a = 1; // one\nlet b = sped;\n", Some(2));
        let parts: Vec<_> = job
            .sections
            .iter()
            .map(|section| {
                let range = section.byte_range.start.0..section.byte_range.end.0;
                (&job.text[range], section.format.color)
            })
            .collect();
        assert_eq!(
            parts,
            [
                ("let a = 1; ", look.fg),
                ("// one\n", look.dim),
                ("let b = sped;\n", look.bg),
            ]
        );
    }
}
