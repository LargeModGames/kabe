//! The Settings screen: the run, the colours, the monitors and the folders. Each part is a
//! panel on the ground of the window.

use std::num::NonZeroU32;
use std::path::Path;

use eframe::egui::{self, Align, Align2, Color32, Layout, Rect, Sense, Stroke, Ui, pos2, vec2};
use kabe::aa::Aa;
use kabe::manifest::Value;
use kabe::pause::OnBattery;

use super::{App, Shown, open, rect_at, region};
use crate::look::Look;
use crate::widgets::{self, FIELD, TEXT, mono, plain, strong};

/// The width of the label of a row.
const LABEL: f32 = 268.0;

/// The height of a row.
const ROW: f32 = 46.0;

/// Where the cells of the monitor table start, from the left of the panel.
const CELLS: [f32; 5] = [0.0, 96.0, 200.0, 320.0, 398.0];

/// The narrowest column of panels: two columns need this much room each, or the panels
/// stand in one column.
const COLUMN: f32 = 680.0;

/// Ready palettes: a name, then `background`, `foreground` and `accent`.
const PRESETS: [(&str, [[u8; 3]; 3]); 7] = [
    (
        "Tokyo Night",
        [[0x1a, 0x1b, 0x26], [0xc0, 0xca, 0xf5], [0x7a, 0xa2, 0xf7]],
    ),
    (
        "Gruvbox",
        [[0x28, 0x28, 0x28], [0xeb, 0xdb, 0xb2], [0xfa, 0xbd, 0x2f]],
    ),
    (
        "Catppuccin",
        [[0x1e, 0x1e, 0x2e], [0xcd, 0xd6, 0xf4], [0xcb, 0xa6, 0xf7]],
    ),
    (
        "Nord",
        [[0x2e, 0x34, 0x40], [0xec, 0xef, 0xf4], [0x88, 0xc0, 0xd0]],
    ),
    (
        "Rosé Pine",
        [[0x19, 0x17, 0x24], [0xe0, 0xde, 0xf4], [0xeb, 0xbc, 0xba]],
    ),
    (
        "Monokai",
        [[0x27, 0x28, 0x22], [0xf8, 0xf8, 0xf2], [0xf9, 0x26, 0x72]],
    ),
    (
        "Paper",
        [[0xf4, 0xef, 0xe6], [0x2b, 0x2a, 0x33], [0xc0, 0x53, 0x3a]],
    ),
];

/// The anti-aliasing methods: the method, its name in the window and what it does.
const METHODS: [(Aa, &str, &str); 5] = [
    (
        Aa::Off,
        "Off",
        "No smoothing: the edges of the shader stay as it draws them.",
    ),
    (
        Aa::Fxaa,
        "FXAA",
        "One quick pass that softens the edges. Fine lines can still shimmer.",
    ),
    (
        Aa::Smaa,
        "SMAA",
        "Three quick passes that follow the shapes of the edges. Fine lines can still shimmer.",
    ),
    (
        Aa::Ssaa,
        "SSAA",
        "The shader draws four points in each pixel: the smoothest picture, four times the work.",
    ),
    (
        Aa::Taa,
        "TAA",
        "The shader draws a moving point in each pixel, and the frames are blended: smooth at \
         little cost, with a short trail behind fast motion.",
    ),
];

/// The name of `aa` in the window.
fn method(aa: Aa) -> &'static str {
    METHODS
        .iter()
        .find(|(each, _, _)| *each == aa)
        .map_or("Off", |(_, name, _)| name)
}

/// The frame limit of a run that has none in its settings.
const DEFAULT_FPS: &str = "60";

/// A path as the window shows it: with the short name of the folder of the user in front.
pub(super) fn short(path: &Path) -> String {
    let folders: &[(&str, &str)] = if cfg!(windows) {
        &[("APPDATA", "%APPDATA%"), ("LOCALAPPDATA", "%LOCALAPPDATA%")]
    } else {
        &[("HOME", "~")]
    };
    for (variable, name) in folders {
        let folder = std::env::var_os(variable).filter(|folder| !folder.is_empty());
        if let Some(rest) = folder.and_then(|folder| path.strip_prefix(folder).ok()) {
            return Path::new(name).join(rest).display().to_string();
        }
    }
    path.display().to_string()
}

/// A panel: a round frame one step lighter than the ground, with a small title.
fn panel(ui: &mut Ui, look: &Look, title: &str, add: impl FnOnce(&mut Ui)) {
    let margin = egui::Margin {
        left: 18,
        right: 18,
        top: 16,
        bottom: 10,
    };
    let frame = egui::Frame::new()
        .fill(look.lift)
        .stroke(Stroke::new(1.0, look.hair))
        .corner_radius(10.0)
        .inner_margin(margin);
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        widgets::text(ui, title, strong(12.0), look.dim);
        ui.add_space(8.0);
        add(ui);
    });
}

/// A row of a panel: its label, then its controls. A row that is not the first one has a
/// line above it.
fn row(ui: &mut Ui, look: &Look, first: bool, label: &str, add: impl FnOnce(&mut Ui)) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    if !first {
        let line = Stroke::new(1.0, look.hair);
        ui.painter().hline(rect.x_range(), rect.top(), line);
    }
    let at = rect.left_center();
    ui.painter()
        .text(at, Align2::LEFT_CENTER, label, plain(TEXT), look.fg);
    let controls = Rect::from_min_max(pos2(rect.left() + LABEL, rect.top()), rect.max);
    region(ui, controls, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        add(ui);
    });
}

/// Small text that explains a control.
fn note(ui: &mut Ui, look: &Look, text: &str) {
    widgets::text(ui, text, plain(12.5), look.dim);
}

impl App {
    /// Draws the Settings screen into `body`.
    pub(super) fn settings_screen(&mut self, ui: &mut Ui, look: &Look, body: Rect) {
        let top = rect_at(body.left(), body.top(), body.width(), 60.0);
        let line = Stroke::new(1.0, look.hair);
        ui.painter().hline(top.x_range(), top.bottom(), line);
        let bar = rect_at(
            top.left() + 28.0,
            top.top() + 13.0,
            top.width() - 56.0,
            34.0,
        );
        region(ui, bar, Layout::left_to_right(Align::Center), |ui| {
            self.nav(ui, look)
        });

        let work = Rect::from_min_max(
            pos2(body.left() + 24.0, top.bottom() + 14.0),
            pos2(body.right() - 24.0, body.bottom()),
        );
        let wide = work.width() >= 2.0 * COLUMN + 14.0;
        region(ui, work, Layout::top_down(Align::Min), |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(14.0, 14.0);
                    if wide {
                        ui.columns(2, |columns| {
                            let [left, right] = columns else { return };
                            self.run_panels(left, look);
                            self.monitor_panels(right, look);
                        });
                    } else {
                        self.run_panels(ui, look);
                        self.monitor_panels(ui, look);
                    }
                });
        });
    }

    /// The panels of the run and of the colours.
    fn run_panels(&mut self, ui: &mut Ui, look: &Look) {
        ui.spacing_mut().item_spacing.y = 14.0;
        panel(ui, look, "The run", |ui| self.run_rows(ui, look));
        panel(ui, look, "Colours", |ui| self.colour_rows(ui, look));
    }

    /// The panels of the monitors and of the files.
    fn monitor_panels(&mut self, ui: &mut Ui, look: &Look) {
        ui.spacing_mut().item_spacing.y = 14.0;
        panel(ui, look, "Monitors", |ui| self.monitor_rows(ui, look));
        panel(ui, look, "Files", |ui| self.file_rows(ui, look));
    }

    /// The state of the run, its frame limit, its render scale and its pause rules.
    fn run_rows(&mut self, ui: &mut Ui, look: &Look) {
        let settings = self.draft.settings();
        let (fps, scale) = (settings.fps, settings.scale);
        let covered = settings.pause_covered.unwrap_or(true);
        let battery = settings.on_battery.unwrap_or(OnBattery::Pause);
        let aa = settings.aa.unwrap_or_default();

        let run = self
            .link
            .state
            .as_ref()
            .map(|state| (state.paused, state.scale));
        let limit = fps.map_or(DEFAULT_FPS.to_string(), |fps| fps.to_string());
        let monitors = self.link.state.as_ref().map(|state| &state.monitors);
        let held = monitors.is_some_and(|all| !all.is_empty() && all.iter().all(|m| m.paused));
        let title = match run {
            Some((true, _)) => "Paused".to_string(),
            Some((false, _)) if held => "Paused by a rule below".to_string(),
            Some((false, _)) => format!("Running, at {limit} frames per second"),
            None => "No run is active".to_string(),
        };
        row(ui, look, true, &title, |ui| self.run_buttons(ui, look, 0.0));
        row(ui, look, false, "Frame limit", |ui| {
            if let Some(new) = self.count_field(ui, look, "fps", fps, DEFAULT_FPS) {
                self.draft.set_fps(None, new);
                self.changed();
            }
            note(ui, look, "frames per second");
        });
        row(ui, look, false, "Render scale", |ui| {
            let typed = self.count_field(ui, look, "scale", scale, "100");
            let percent = |scale: &NonZeroU32| scale.get() <= 100;
            if let Some(new) = typed.filter(|new| new.as_ref().is_none_or(percent)) {
                self.draft.set_scale(new);
                self.changed();
            }
            // A run keeps the render scale of its start.
            let asked = scale.map_or(100, NonZeroU32::get);
            if run.is_some_and(|(_, running)| running != asked) {
                note(ui, look, "percent. The run takes it at its next start.");
            } else {
                note(
                    ui,
                    look,
                    "percent. A smaller picture that the system stretches.",
                );
            }
        });
        row(ui, look, false, "Anti-aliasing", |ui| {
            let names = METHODS.map(|(_, name, _)| name);
            let on = METHODS.iter().position(|(each, _, _)| *each == aa);
            if let Some(choice) = widgets::segments(ui, look, "aa", &names, on, vec2(0.0, FIELD)) {
                // Off is the default, so it needs no key.
                let chosen = METHODS[choice].0;
                self.draft
                    .set_aa(None, (chosen != Aa::Off).then_some(chosen));
                self.changed();
            }
        });
        if let Some((_, _, what)) = METHODS.iter().find(|(each, _, _)| *each == aa) {
            note(ui, look, what);
            ui.add_space(8.0);
        }
        row(
            ui,
            look,
            false,
            "When a window covers the wallpaper",
            |ui| {
                let on = Some(usize::from(!covered));
                let choices = ["Pause", "Keep drawing"];
                if let Some(choice) =
                    widgets::segments(ui, look, "covered", &choices, on, vec2(0.0, FIELD))
                {
                    self.draft.set_covered(choice == 0);
                    self.changed();
                }
            },
        );
        row(ui, look, false, "On battery power", |ui| {
            let (on, limit) = match battery {
                OnBattery::Pause => (0, None),
                OnBattery::Draw => (1, None),
                OnBattery::Limit(limit) => (2, Some(limit)),
            };
            let choices = ["Pause", "Keep drawing", "Limit"];
            let clicked =
                widgets::segments(ui, look, "battery", &choices, Some(on), vec2(0.0, FIELD));
            let typed = self.count_field(ui, look, "battery", limit, "30");
            let thirty = NonZeroU32::new(30).unwrap_or(NonZeroU32::MIN);
            let rule = match (clicked, typed) {
                (Some(0), _) => Some(OnBattery::Pause),
                (Some(1), _) => Some(OnBattery::Draw),
                (Some(_), _) => Some(OnBattery::Limit(limit.unwrap_or(thirty))),
                (None, Some(Some(limit))) => Some(OnBattery::Limit(limit)),
                (None, _) => None,
            };
            if let Some(rule) = rule {
                self.draft.set_battery(rule);
                self.changed();
            }
        });
        self.login_row(ui, look);
    }

    /// The switch for the start at login. It takes effect at OK, like the settings.
    fn login_row(&mut self, ui: &mut Ui, look: &Look) {
        row(ui, look, false, "Start kabe at login", |ui| {
            widgets::switch(ui, look, &mut self.login, "Start kabe at login");
            note(ui, look, if self.login { "On" } else { "Off" });
        });
        // A session with no autostart folder needs the command in its own settings.
        #[cfg(not(windows))]
        if let Ok(command) = crate::login::command() {
            note(
                ui,
                look,
                "A session that starts no autostart files needs this line in its settings:",
            );
            widgets::text(ui, &format!("exec-once = {command}"), mono(12.0), look.dim);
            ui.add_space(8.0);
        }
        self.package_row(ui, look);
    }

    /// The switch for the ending `.kabe`. It takes effect at OK, like the settings.
    fn package_row(&mut self, ui: &mut Ui, look: &Look) {
        row(ui, look, false, "Open .kabe files with kabe", |ui| {
            widgets::switch(ui, look, &mut self.opens, "Open .kabe files with kabe");
            note(ui, look, if self.opens { "On" } else { "Off" });
        });
    }

    /// The palette: one colour of each name for each wallpaper that reads it.
    fn colour_rows(&mut self, ui: &mut Ui, look: &Look) {
        let text = "One palette for each wallpaper that reads these three names. A wallpaper \
                    can have its own values in the library. The window of kabe takes these \
                    colours too.";
        ui.scope(|ui| {
            ui.set_max_width(430.0);
            note(ui, look, text);
        });
        ui.add_space(12.0);
        let rgb = |colour: Color32| [colour.r(), colour.g(), colour.b()];
        let current = [rgb(look.bg), rgb(look.fg), rgb(look.accent)];
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for (name, values) in PRESETS {
                let colours = values.map(|[r, g, b]| Color32::from_rgb(r, g, b));
                let on = values == current;
                if widgets::preset(ui, look, name, colours, on).clicked() && !on {
                    for (key, value) in ["background", "foreground", "accent"]
                        .into_iter()
                        .zip(values)
                    {
                        self.draft.set_value(None, key, Value::Colour(value));
                    }
                    self.changed();
                }
            }
        });
        ui.add_space(10.0);
        let palette = [
            ("Background", "background", look.bg),
            ("Foreground", "foreground", look.fg),
            ("Accent", "accent", look.accent),
        ];
        for (place, (label, name, colour)) in palette.into_iter().enumerate() {
            row(ui, look, place == 0, label, |ui| {
                let now = [colour.r(), colour.g(), colour.b()];
                let id = format!("values.{name}");
                if let Some(new) = self.colour_field(ui, look, &id, now) {
                    self.draft.set_value(None, name, Value::Colour(new));
                    self.changed();
                }
                if place > 0 {
                    return;
                }
                // The strip of the three, as on the page of a wallpaper.
                ui.add_space(14.0);
                let (strip, _) = ui.allocate_exact_size(vec2(110.0, 12.0), Sense::hover());
                for (place, (_, _, colour)) in palette.into_iter().enumerate() {
                    let left = strip.left() + 38.0 * place as f32;
                    widgets::swatch(ui, look, rect_at(left, strip.top(), 34.0, 12.0), colour);
                }
            });
        }
    }

    /// The monitors: what each one draws, and its own frame limit.
    fn monitor_rows(&mut self, ui: &mut Ui, look: &Look) {
        if self.view.monitors.is_empty() {
            note(
                ui,
                look,
                "No monitor is known yet. A run reports its monitors.",
            );
            ui.add_space(8.0);
            return;
        }
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let titles = [
            "Monitor",
            "Size",
            "Wallpaper",
            "Frame limit",
            "Anti-aliasing",
        ];
        for (title, left) in titles.into_iter().zip(CELLS) {
            let at = pos2(head.left() + left, head.center().y);
            ui.painter()
                .text(at, Align2::LEFT_CENTER, title, plain(12.0), look.dim);
        }
        let run_fps = self.draft.settings().fps;
        let run_fps = run_fps.map_or(DEFAULT_FPS.to_string(), |fps| fps.to_string());
        let run_aa = self.draft.settings().aa.unwrap_or_default();
        for place in 0..self.view.monitors.len() {
            let name = self.view.monitors[place].clone();
            let size = self.link.state.as_ref().and_then(|state| {
                let monitor = state.monitors.iter().find(|m| m.name == name)?;
                Some(format!("{} × {}", monitor.size[0], monitor.size[1]))
            });
            let wallpaper = match &self.view.each[place] {
                Some(Shown::Entry(index)) => self.entries[*index].title.clone(),
                Some(Shown::Other(path)) => {
                    let file = path.file_name().unwrap_or(path.as_os_str());
                    file.to_string_lossy().into_owned()
                }
                None => "none".to_string(),
            };
            let tables = &self.draft.settings().monitors;
            let table = tables
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(&name));
            let own_fps = table.and_then(|(_, table)| table.fps);
            let own_aa = table.and_then(|(_, table)| table.aa);
            let own_wallpaper = table.is_some_and(|(_, table)| table.shader.is_some());

            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
            let line = Stroke::new(1.0, look.hair);
            ui.painter().hline(rect.x_range(), rect.top(), line);
            let cell = |place: usize| pos2(rect.left() + CELLS[place], rect.center().y);
            let paint = |place: usize, text: &str, font, color: Color32| {
                let clip = rect_at(
                    cell(place).x,
                    rect.top(),
                    CELLS[place + 1] - CELLS[place] - 8.0,
                    ROW,
                );
                let painter = ui.painter().with_clip_rect(clip);
                painter.text(cell(place), Align2::LEFT_CENTER, text, font, color);
            };
            paint(0, &name, strong(TEXT), look.fg);
            paint(1, size.as_deref().unwrap_or(""), plain(TEXT), look.fg);
            paint(2, &wallpaper, plain(TEXT), look.fg);
            let controls = Rect::from_min_max(pos2(cell(3).x, rect.top()), rect.max);
            region(ui, controls, Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let id = format!("fps.{name}");
                if let Some(new) = self.count_field(ui, look, &id, own_fps, &run_fps) {
                    self.draft.set_fps(Some(&name), new);
                    self.changed();
                }
                if let Some(new) = aa_menu(ui, look, &name, own_aa, run_aa) {
                    self.draft.set_aa(Some(&name), new);
                    self.changed();
                }
                if !own_wallpaper {
                    return note(ui, look, "the main wallpaper");
                }
                if widgets::button(ui, look, "Back to the main wallpaper", false, 0.0).clicked() {
                    self.draft.follow_main(&name);
                    self.apply();
                }
            });
        }
    }

    /// The settings file, the folder of the user's own wallpapers, and the log of the run.
    fn file_rows(&mut self, ui: &mut Ui, look: &Look) {
        let settings = self.file.as_deref().and_then(Path::parent);
        // What each row shows, and what its button opens.
        let rows = [
            (
                "Settings file",
                self.file.clone(),
                settings.map(Path::to_path_buf),
                "Open folder",
            ),
            (
                "Your own wallpapers",
                self.library.user.clone(),
                self.library.user.clone(),
                "Open folder",
            ),
            ("Log of the run", self.log.clone(), self.log.clone(), "Open"),
        ];
        for (place, (label, path, target, action)) in rows.into_iter().enumerate() {
            row(ui, look, place == 0, label, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let Some((path, target)) = path.zip(target) else {
                        return note(ui, look, "this system names no folder for it");
                    };
                    if widgets::button(ui, look, action, false, 0.0).clicked() {
                        open(&target);
                    }
                    let text = egui::RichText::new(short(&path));
                    let text = text.font(mono(12.5)).color(look.dim);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(text).truncate());
                    });
                });
            });
        }
    }
}

/// The menu of the anti-aliasing method of one monitor. `None` follows the run, whose method
/// is `run`. The result is the choice that was made.
fn aa_menu(
    ui: &mut Ui,
    look: &Look,
    monitor: &str,
    own: Option<Aa>,
    run: Aa,
) -> Option<Option<Aa>> {
    let mut chosen = own;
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
        ui.spacing_mut().interact_size.y = FIELD;
        let follow = format!("As the run ({})", method(run));
        let shown = own.map_or(follow.clone(), |aa| method(aa).to_string());
        let menu = egui::ComboBox::from_id_salt(("aa", monitor)).selected_text(shown);
        menu.show_ui(ui, |ui| {
            ui.selectable_value(&mut chosen, None, follow);
            for (aa, name, _) in METHODS {
                ui.selectable_value(&mut chosen, Some(aa), name);
            }
        });
    });
    (chosen != own).then_some(chosen)
}
