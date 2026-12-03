//! The text layer of a wallpaper: lines of text that kabe draws over the shader.

use std::fmt::{self, Write};

use chrono::{DateTime, Local};
use glyphon::{
    Attrs, Buffer, Cache, Color, ColorMode, Family, FontSystem, Metrics, Resolution, Shaping,
    SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport,
};
use serde::Deserialize;

use crate::lyrics;
use crate::media::{self, Media};
use crate::render::{part, point};

/// Which point of a line of text is at its position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    /// The left end.
    #[default]
    Left,
    /// The middle.
    Centre,
    /// The right end.
    Right,
}

/// One line of text of a wallpaper.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The text, with the `%` parts of `strftime` for the local date and time, and parts
    /// such as `{media.title}` for the playing track.
    pub text: String,
    /// The position of the top of the line, in percent of the picture from its top left.
    pub at: [f32; 2],
    /// The height of the line in percent of the shorter side of the picture.
    pub size: f32,
    /// The point of the line that is at `at`.
    pub align: Align,
    /// The family name of the font. `None` is the sans-serif font of the system.
    pub font: Option<String>,
    /// The colour: its red, green and blue.
    pub colour: [u8; 3],
}

impl Line {
    /// The text of the line at the moment `now`, while `media` plays. A line for the
    /// playing track is empty while no player has a track.
    #[must_use]
    pub fn shown(&self, now: &DateTime<Local>, media: &Media) -> String {
        if media::wanted(&self.text) && media.title.is_empty() {
            return String::new();
        }
        let mut shown = String::new();
        // A part that the moment cannot fill ends the text. It is no panic.
        let _ = write!(shown, "{}", now.format(&self.text));
        match media.fill(&shown) {
            Ok(filled) => filled,
            Err(_) => shown,
        }
    }
}

/// Says what is wrong with the `%` and `{media.}` parts of `text`, if something is.
pub fn check(text: &str) -> Result<(), String> {
    if let Err(name) = Media::default().fill(text) {
        return Err(format!(
            "`{{media.{name}}}` in `{text}` is no part of the playing track: the parts are {}",
            media::NAMES.join(", ")
        ));
    }
    let bad = chrono::format::StrftimeItems::new(text)
        .any(|item| matches!(item, chrono::format::Item::Error));
    if bad {
        return Err(format!(
            "`{text}` has a `%` part that is no part of a date or a time (write `%%` for a \
             percent sign)"
        ));
    }
    Ok(())
}

/// The names of the font families of the system, in the order of the alphabet. It reads
/// each font file of the system, so it takes a moment.
#[must_use]
pub fn families() -> Vec<String> {
    let fonts = FontSystem::new();
    let names = fonts.db().faces();
    let names = names.filter_map(|face| Some(face.families.first()?.0.clone()));
    let mut names: Vec<String> = names.collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// Draws the lines of one wallpaper into the pictures of one renderer.
pub struct Layer {
    fonts: FontSystem,
    swash: SwashCache,
    viewport: Viewport,
    atlas: TextAtlas,
    renderer: TextRenderer,
    /// For each line, the text that its buffer has.
    buffers: Vec<(String, Buffer)>,
    /// The size of the picture and the area in it that the buffers are made for.
    made_for: ([u32; 2], [f32; 4]),
    /// Where each line is in the picture, in pixels: left, top, right, bottom.
    boxes: Vec<[f32; 4]>,
}

impl fmt::Debug for Layer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Layer").finish_non_exhaustive()
    }
}

impl Layer {
    /// A layer for pictures of `format`. It reads the fonts of the system.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let cache = Cache::new(device);
        // A shader writes display values, and the text must blend like them.
        let mode = if format.is_srgb() {
            ColorMode::Accurate
        } else {
            ColorMode::Web
        };
        let mut atlas = TextAtlas::with_color_mode(device, queue, &cache, format, mode);
        let renderer =
            TextRenderer::new(&mut atlas, device, wgpu::MultisampleState::default(), None);
        Self {
            fonts: FontSystem::new(),
            swash: SwashCache::new(),
            viewport: Viewport::new(device, &cache),
            atlas,
            renderer,
            buffers: Vec::new(),
            made_for: ([0, 0], [0.0; 4]),
            boxes: Vec::new(),
        }
    }

    /// Where each line of the last [`Layer::prepare`] is in the picture, in pixels: left,
    /// top, right, bottom. A line with no text has no width.
    #[must_use]
    pub fn boxes(&self) -> &[[f32; 4]] {
        &self.boxes
    }

    /// The system has a font to draw with.
    #[must_use]
    pub fn has_fonts(&self) -> bool {
        !self.fonts.db().is_empty()
    }

    /// Forgets the lines, so that the next [`Layer::prepare`] makes each one again.
    pub fn reset(&mut self) {
        self.buffers.clear();
        self.made_for = ([0, 0], [0.0; 4]);
    }

    /// Makes `lines` ready for a picture of `size` pixels, placed in `area` of it (pixels:
    /// left, top, right, bottom). It does nothing while no text, no size and no area differs.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        lines: &[Line],
        size: [u32; 2],
        area: [f32; 4],
    ) -> Result<(), String> {
        let now = Local::now();
        let wanted = lines.iter().any(|line| media::wanted(&line.text));
        let mut media = if wanted {
            media::now()
        } else {
            Media::default()
        };
        if lines.iter().any(|line| lyrics::wanted(&line.text)) {
            lyrics::fill(&mut media);
        }
        let resized = self.made_for != (size, area);
        let mut changed = resized;
        let empty = || (String::new(), Buffer::new_empty(Metrics::new(1.0, 1.0)));
        self.buffers.resize_with(lines.len(), empty);
        for (line, (shown, buffer)) in lines.iter().zip(&mut self.buffers) {
            let text = line.shown(&now, &media);
            if !resized && *shown == text {
                continue;
            }
            let height = part(area, line.size);
            buffer.set_metrics(Metrics::new(height, height));
            let family = line.font.as_deref().map_or(Family::SansSerif, Family::Name);
            let attrs = Attrs::new().family(family);
            buffer.set_text(&text, &attrs, Shaping::Advanced, None);
            buffer.shape_until_scroll(&mut self.fonts, false);
            *shown = text;
            changed = true;
        }
        if !changed {
            return Ok(());
        }
        self.made_for = (size, area);
        let [width, height] = size;
        self.viewport.update(queue, Resolution { width, height });
        let placed = |line: &Line, buffer: &Buffer| {
            let width = buffer.layout_runs().next().map_or(0.0, |run| run.line_w);
            let before = match line.align {
                Align::Left => 0.0,
                Align::Centre => width / 2.0,
                Align::Right => width,
            };
            let [left, top] = point(area, line.at);
            [
                left - before,
                top,
                left - before + width,
                top + part(area, line.size),
            ]
        };
        let pairs = lines.iter().zip(&self.buffers);
        self.boxes = pairs
            .map(|(line, (_, buffer))| placed(line, buffer))
            .collect();
        let pairs = lines.iter().zip(&self.buffers).zip(&self.boxes);
        let areas = pairs.map(|((line, (_, buffer)), &[left, top, ..])| {
            let [red, green, blue] = line.colour;
            TextArea {
                buffer,
                left,
                top,
                scale: 1.0,
                bounds: TextBounds::default(),
                default_color: Color::rgb(red, green, blue),
                custom_glyphs: &[],
            }
        });
        self.renderer
            .prepare(
                device,
                queue,
                &mut self.fonts,
                &mut self.atlas,
                &self.viewport,
                areas,
                &mut self.swash,
            )
            .map_err(|e| format!("cannot draw the text: {e}"))?;
        self.atlas.trim();
        Ok(())
    }

    /// Draws the lines of the last [`Layer::prepare`] in `pass`.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) -> Result<(), String> {
        self.renderer
            .render(&self.atlas, &self.viewport, pass)
            .map_err(|e| format!("cannot draw the text: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn line(text: &str) -> Line {
        Line {
            text: text.to_string(),
            at: [0.0, 0.0],
            size: 10.0,
            align: Align::Left,
            font: None,
            colour: [255, 255, 255],
        }
    }

    #[test]
    fn the_font_families_are_in_order_and_each_one_is_there_once() {
        let names = families();
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]), "{names:?}");
    }

    #[test]
    fn a_line_shows_the_date_and_the_time_of_the_moment() {
        let moment = Local.with_ymd_and_hms(2026, 12, 3, 9, 5, 7).unwrap();
        let none = Media::default();
        assert_eq!(line("%H:%M").shown(&moment, &none), "09:05");
        assert_eq!(
            line("%A %-d %B %Y").shown(&moment, &none),
            "Thursday 3 December 2026"
        );
        assert_eq!(line("kabe 100%%").shown(&moment, &none), "kabe 100%");
    }

    #[test]
    fn a_line_shows_the_playing_track_and_nothing_without_one() {
        let moment = Local.with_ymd_and_hms(2026, 12, 3, 9, 5, 7).unwrap();
        let track = Media {
            title: "50% {media.album}".to_string(),
            artist: "A".to_string(),
            ..Media::default()
        };
        let playing = line("%H {media.artist}: {media.title}");
        assert_eq!(playing.shown(&moment, &track), "09 A: 50% {media.album}");
        assert_eq!(playing.shown(&moment, &Media::default()), "");
        assert!(check("{media.title}").is_ok());
        let error = check("{media.song}").unwrap_err();
        assert!(
            error.contains("`{media.song}`") && error.contains("title"),
            "{error}"
        );
    }

    #[test]
    fn a_wrong_part_is_an_error_and_never_a_panic() {
        assert!(check("%H:%M:%S").is_ok());
        assert!(check("no parts").is_ok());
        let error = check("50% done").unwrap_err();
        assert!(error.contains("`50% done`"), "{error}");
        let moment = Local.with_ymd_and_hms(2026, 12, 3, 9, 5, 7).unwrap();
        let _ = line("50% done").shown(&moment, &Media::default());
    }
}
