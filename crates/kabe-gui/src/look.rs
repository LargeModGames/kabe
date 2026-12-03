//! The look of the window: its colours from the palette of the user, and its fonts.

use std::path::PathBuf;

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily};
use kabe::manifest::Value;
use kabe::settings::Values;

/// The font family of the text that carries weight: names, what is chosen, the primary action.
pub const STRONG: &str = "strong";

/// The font family of the wide capitals: "KABE" and the name of a wallpaper.
pub const WIDE: &str = "wide";

/// Syncopate Bold by Astigmatic, with the Apache License 2.0 (see the folder `fonts`).
const SYNCOPATE: &[u8] = include_bytes!("../fonts/Syncopate-Bold.ttf");

/// The colours of the window. Each one is a palette value or a mix of two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// The ground of the window.
    pub bg: Color32,
    /// The text, and the fill of what is chosen.
    pub fg: Color32,
    /// The focus ring.
    pub accent: Color32,
    /// The lines.
    pub hair: Color32,
    /// The text that is not the main thing.
    pub dim: Color32,
    /// The ground of a panel: one small step lighter than the window.
    pub lift: Color32,
    /// The ground of a button under the pointer.
    pub hover: Color32,
}

impl Look {
    /// The look for the palette in the table `[values]` of the settings. A value that is not
    /// there, or is no colour, is the one of Tokyo Night.
    pub fn new(values: &Values) -> Self {
        let colour = |name: &str, default: [u8; 3]| {
            let [red, green, blue] = match values.all.get(name) {
                Some(Value::Colour(colour)) => *colour,
                _ => default,
            };
            Color32::from_rgb(red, green, blue)
        };
        let bg = colour("background", [0x1a, 0x1b, 0x26]);
        let fg = colour("foreground", [0xc0, 0xca, 0xf5]);
        Self {
            bg,
            fg,
            accent: colour("accent", [0x7a, 0xa2, 0xf7]),
            hair: mix(bg, fg, 0.34),
            dim: mix(bg, fg, 0.72),
            lift: mix(bg, fg, 0.06),
            hover: mix(bg, fg, 0.10),
        }
    }

    /// The style of the widgets of egui in this look: fields with a thin line, round
    /// corners, no shadow.
    pub fn style(&self) -> egui::Style {
        use egui::{FontId, Stroke, TextStyle};
        let mut style = egui::Style {
            text_styles: [
                (TextStyle::Small, FontId::proportional(12.0)),
                (TextStyle::Body, FontId::proportional(13.0)),
                (TextStyle::Button, FontId::proportional(13.0)),
                (TextStyle::Monospace, FontId::monospace(12.5)),
                (
                    TextStyle::Heading,
                    FontId::new(15.0, FontFamily::Name(STRONG.into())),
                ),
            ]
            .into(),
            drag_value_text_style: TextStyle::Monospace,
            ..Default::default()
        };
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(9.0, 4.0);
        style.spacing.interact_size = egui::vec2(40.0, 28.0);
        style.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 4.0,
            bar_inner_margin: 10.0,
            bar_outer_margin: 6.0,
            foreground_color: true,
            dormant_background_opacity: 0.35,
            active_background_opacity: 0.35,
            interact_background_opacity: 0.35,
            dormant_handle_opacity: 1.0,
            active_handle_opacity: 1.0,
            interact_handle_opacity: 1.0,
            ..egui::style::ScrollStyle::solid()
        };
        let visuals = &mut style.visuals;
        let [red, green, blue, _] = self.bg.to_array().map(u32::from);
        visuals.dark_mode = red + green + blue < 3 * 128;
        visuals.panel_fill = self.bg;
        visuals.extreme_bg_color = self.bg;
        visuals.faint_bg_color = self.lift;
        visuals.window_fill = self.lift;
        visuals.window_stroke = Stroke::new(1.0, self.hair);
        visuals.window_corner_radius = 10.into();
        visuals.menu_corner_radius = 10.into();
        visuals.window_shadow = egui::Shadow::NONE;
        visuals.popup_shadow = egui::Shadow::NONE;
        visuals.selection.bg_fill = self.hair;
        visuals.selection.stroke = Stroke::new(1.0, self.fg);
        visuals.hyperlink_color = self.fg;
        let widgets = &mut visuals.widgets;
        let states = [
            (&mut widgets.noninteractive, self.bg, self.hair),
            (&mut widgets.inactive, self.bg, self.hair),
            (&mut widgets.hovered, self.hover, self.fg),
            (&mut widgets.active, self.hover, self.accent),
            (&mut widgets.open, self.hover, self.fg),
        ];
        for (state, ground, line) in states {
            state.bg_fill = ground;
            state.weak_bg_fill = ground;
            state.bg_stroke = Stroke::new(1.0, line);
            state.fg_stroke = Stroke::new(1.0, self.fg);
            state.corner_radius = 6.into();
            state.expansion = 0.0;
        }
        style
    }
}

/// The colour at `part` of the way from `from` to `to`, mixed as the bytes are.
pub fn mix(from: Color32, to: Color32, part: f32) -> Color32 {
    let channel = |from: u8, to: u8| {
        (f32::from(from) + (f32::from(to) - f32::from(from)) * part).round() as u8
    };
    Color32::from_rgb(
        channel(from.r(), to.r()),
        channel(from.g(), to.g()),
        channel(from.b(), to.b()),
    )
}

/// The font files of the system for plain text, strong text and values. A file that is not
/// found leaves the font of egui in its place.
fn system_fonts() -> [Option<PathBuf>; 3] {
    #[cfg(windows)]
    {
        let folder = std::env::var_os("WINDIR").map(|windows| PathBuf::from(windows).join("Fonts"));
        ["segoeui.ttf", "seguisb.ttf", "consola.ttf"].map(|file| Some(folder.as_ref()?.join(file)))
    }
    #[cfg(not(windows))]
    {
        // fontconfig knows the fonts that the user chose for the desktop.
        ["sans-serif", "sans-serif:bold", "monospace"].map(|pattern| {
            let found = std::process::Command::new("fc-match")
                .args(["--format", "%{file}", pattern])
                .output()
                .ok()?;
            let file = String::from_utf8(found.stdout).ok()?;
            (!file.is_empty()).then(|| PathBuf::from(file))
        })
    }
}

/// The fonts of the window: those of the system first, then those of egui.
pub fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let plain = fonts.families[&FontFamily::Proportional].clone();
    fonts
        .families
        .insert(FontFamily::Name(STRONG.into()), plain);
    let families = [
        FontFamily::Proportional,
        FontFamily::Name(STRONG.into()),
        FontFamily::Monospace,
    ];
    let wide = FontData::from_static(SYNCOPATE);
    fonts.font_data.insert(WIDE.to_string(), wide.into());
    // A letter that the wide font does not have comes from the fonts of plain text.
    let mut wide = vec![WIDE.to_string()];
    wide.extend(fonts.families[&FontFamily::Proportional].clone());
    fonts.families.insert(FontFamily::Name(WIDE.into()), wide);
    for (family, file) in families.into_iter().zip(system_fonts()) {
        let Some(bytes) = file.and_then(|file| std::fs::read(file).ok()) else {
            continue;
        };
        let name = format!("system-{family}");
        fonts
            .font_data
            .insert(name.clone(), FontData::from_owned(bytes).into());
        if let Some(family) = fonts.families.get_mut(&family) {
            family.insert(0, name);
        }
    }
    fonts
}

/// Sets the fonts of the window.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_look_takes_the_palette_of_the_settings_and_tokyo_night_without_one() {
        let look = Look::new(&Values::default());
        assert_eq!(look.bg, Color32::from_rgb(0x1a, 0x1b, 0x26));
        assert_eq!(look.fg, Color32::from_rgb(0xc0, 0xca, 0xf5));
        assert_eq!(look.accent, Color32::from_rgb(0x7a, 0xa2, 0xf7));
        // The lines are a third of the way from the ground to the text.
        assert_eq!(look.hair, Color32::from_rgb(82, 87, 108));
        let settings = "[values]\nbackground = \"#282828\"\nforeground = 1\n";
        let look = Look::new(&kabe::settings::parse(settings).unwrap().values);
        assert_eq!(look.bg, Color32::from_rgb(0x28, 0x28, 0x28));
        assert_eq!(look.fg, Color32::from_rgb(0xc0, 0xca, 0xf5));
    }

    #[test]
    fn a_mix_is_between_its_two_colours() {
        let (black, white) = (Color32::BLACK, Color32::WHITE);
        assert_eq!(mix(black, white, 0.0), black);
        assert_eq!(mix(black, white, 1.0), white);
        assert_eq!(mix(black, white, 0.5), Color32::from_rgb(128, 128, 128));
    }
}
