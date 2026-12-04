//! The Editor screen: the live picture of one wallpaper as a stage, and a dock beside it
//! with the layers of the wallpaper and their fields.

mod code;
mod dock;
mod sheets;

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Layout, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
    pos2, vec2,
};
use kabe::render::Area;
use kabe::wallpaper::Wallpaper;

use super::{App, Screen, pixels, rect_at, region};
use crate::catalog::{self, Source};
use crate::edit::{self, Layer, Session, TEMPLATES, Template};
use crate::look::Look;
use crate::pack;
use crate::widgets::{self, Mark, TEXT, mono, plain, strong};

/// The time between two looks at the working folder for a change of another program.
const WATCH: Duration = Duration::from_millis(500);

/// The width of the dock, and its width while it shows the text of the shader.
const DOCK: f32 = 400.0;
const CODE: f32 = 560.0;

/// The parts of the dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    /// The layers and the fields of the one that is chosen.
    Layers,
    /// The text of the shader.
    Shader,
    /// The named values that the shader reads.
    Values,
    /// What the library says about the wallpaper.
    Details,
}

/// The height of the bar under the picture.
const BAR: f32 = 41.0;

/// What the Editor knows beside the wallpaper that is open.
pub(super) struct Editor {
    /// The wallpaper that is open.
    pub session: Option<Session>,
    /// The part of the dock that shows.
    tab: Tab,
    /// The name and the kind of the value that the Values part adds next.
    new_value: (String, usize),
    /// The layer whose fields the dock shows.
    chosen: Layer,
    /// The layer that the pointer drags, and how far the pointer is from the position of
    /// the layer, in percent of the picture.
    drag: Option<(Layer, Vec2)>,
    /// The layer whose corner the pointer drags: its size and the distance of the pointer
    /// from the middle of its frame when the drag started, and that middle.
    resize: Option<(Layer, f32, f32, egui::Pos2)>,
    /// When the working folder is looked at next.
    watch_at: Instant,
    /// The file dialog for a package while it is open, and if it is the one of Export.
    dialog: Option<(bool, mpsc::Receiver<Option<PathBuf>>)>,
    /// The font families of the system, for the font of a text line. The list is empty
    /// until a thread has read the fonts, and `reading` is that thread.
    fonts: Vec<String>,
    reading: Option<mpsc::Receiver<Vec<String>>>,
}

impl Editor {
    /// An Editor with no wallpaper.
    pub fn new() -> Self {
        Self {
            session: None,
            tab: Tab::Layers,
            new_value: (String::new(), 0),
            chosen: Layer::Shader,
            drag: None,
            resize: None,
            watch_at: Instant::now(),
            dialog: None,
            fonts: Vec::new(),
            reading: None,
        }
    }
}

/// A number of a layer as its field shows it: one digit after the point, or none.
fn shown(value: f32) -> String {
    let tenths = (f64::from(value) * 10.0).round();
    if tenths % 10.0 == 0.0 {
        format!("{}", tenths / 10.0)
    } else {
        format!("{:.1}", tenths / 10.0)
    }
}

/// The first line of what went wrong, for the bottom line of the window.
fn first(error: &str) -> String {
    error.lines().next().unwrap_or_default().to_string()
}

/// A panel: a round frame with this ground. The line around it is drawn by [`outline`]
/// after the content.
fn ground(ui: &Ui, rect: Rect, fill: Color32) {
    ui.painter().rect_filled(rect, 10.0, fill);
}

/// The line around a panel.
fn outline(ui: &Ui, look: &Look, rect: Rect) {
    let line = Stroke::new(1.0, look.hair);
    ui.painter()
        .rect_stroke(rect, 10.0, line, StrokeKind::Inside);
}

impl App {
    /// The folder of the working folders: beside the wallpaper folder of the user.
    pub(super) fn works(&self) -> Option<PathBuf> {
        let user = self.library.user.as_deref()?;
        Some(user.parent()?.join("editing"))
    }

    /// Opens the wallpaper at this place of the library in the Editor. A wallpaper that
    /// came with kabe is not changed: the Editor opens a copy of it.
    pub(super) fn edit_entry(&mut self, index: usize) {
        let (folder, source) = (
            self.entries[index].folder.clone(),
            self.entries[index].source,
        );
        let home = match (&self.library.user, source) {
            (Some(user), Source::Shipped) => edit::copy_of(user, &folder),
            _ => Ok(folder),
        };
        self.open_home(home);
    }

    /// Starts a new wallpaper from a template and opens it.
    fn start_from(&mut self, template: &Template) {
        let home = match &self.library.user {
            Some(user) => edit::create(user, template),
            None => Err("this system names no folder for your wallpapers".to_string()),
        };
        self.open_home(home);
    }

    /// Opens the wallpaper in the folder `home` of the library of the user.
    fn open_home(&mut self, home: Result<PathBuf, String>) {
        // The wallpaper that was open has its last change on disk before another one opens.
        self.close_session();
        let works = self.works();
        let works = works.ok_or_else(|| "this system names no folder for your work".to_string());
        let session = home.and_then(|home| Session::open(&home, &works?));
        match session {
            Ok(session) => {
                self.entries = catalog::scan(&self.library);
                // The desktop shows the wallpaper, as after a click on it in the library.
                self.draft.show(session.name(), self.target.as_deref());
                self.editor.session = Some(session);
                if self.editor.fonts.is_empty() && self.editor.reading.is_none() {
                    let (sender, receiver) = mpsc::channel();
                    std::thread::spawn(move || sender.send(kabe::text::families()));
                    self.editor.reading = Some(receiver);
                }
                self.editor.chosen = Layer::Shader;
                self.editor.drag = None;
                self.editor.resize = None;
                self.screen = Screen::Editor;
                self.note = None;
                self.apply();
            }
            Err(error) => self.note = Some(first(&error)),
        }
    }

    /// Unpacks a package into the library of the user and opens its wallpaper.
    pub(super) fn import(&mut self, package: &Path) {
        let home = match &self.library.user {
            Some(user) => pack::import(package, user),
            None => Err("this system names no folder for your wallpapers".to_string()),
        };
        self.open_home(home);
    }

    /// Writes the wallpaper that is open, as the window shows it, as a package.
    fn export(&mut self, target: &Path) {
        let mut target = target.to_path_buf();
        if target.extension().is_none() {
            target.set_extension(pack::ENDING);
        }
        let Some(session) = &mut self.editor.session else {
            return;
        };
        let written = session
            .flush()
            .and_then(|_| pack::export(session.work(), &target));
        self.note = Some(match written {
            Ok(()) => format!("The package is {}.", target.display()),
            Err(error) => first(&error),
        });
    }

    /// Opens the file dialog for a package: the one that saves for Export, or the one that
    /// opens. The window goes on while it is open.
    fn pick_package(&mut self, ctx: &egui::Context, export: bool) {
        if self.editor.dialog.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        self.editor.dialog = Some((export, receiver));
        // A check script names the file, and no dialog opens.
        #[cfg(debug_assertions)]
        if let Some(file) = std::env::var_os("KABE_GUI_TEST_PACK").filter(|file| !file.is_empty()) {
            let _ = sender.send(Some(PathBuf::from(file)));
            return;
        }
        let session = self.editor.session.as_ref();
        let name = session.map_or(String::new(), |session| session.name().to_string());
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new().add_filter("kabe wallpapers", &[pack::ENDING]);
            let picked = if export {
                dialog
                    .set_title("Export the wallpaper")
                    .set_file_name(format!("{name}.{}", pack::ENDING))
                    .save_file()
            } else {
                dialog.set_title("Open a wallpaper").pick_file()
            };
            let _ = sender.send(picked);
            ctx.request_repaint();
        });
    }

    /// Takes in the file that the dialog for a package gave.
    pub(super) fn package_answer(&mut self) {
        let Some((export, receiver)) = &self.editor.dialog else {
            return;
        };
        let (export, picked) = (*export, receiver.try_recv());
        if picked == Err(mpsc::TryRecvError::Empty) {
            return;
        }
        self.editor.dialog = None;
        match picked {
            Ok(Some(file)) if export => self.export(&file),
            Ok(Some(file)) => self.import(&file),
            _ => {}
        }
    }

    /// Ends the work on the wallpaper that is open. Changes that are not saved stay in its
    /// working folder.
    pub(super) fn close_session(&mut self) {
        if let Some(mut session) = self.editor.session.take() {
            if let Err(error) = session.flush() {
                self.note = Some(first(&error));
            }
            session.close();
        }
    }

    /// Puts the wallpaper of the Editor on the stage, as its working folder has it.
    pub(super) fn restage_editor(&mut self) {
        let Some(session) = &self.editor.session else {
            return;
        };
        let work = session.work().to_path_buf();
        match Wallpaper::load(work, &self.draft.settings().values) {
            Ok(wallpaper) => self.stage.show(wallpaper),
            Err(error) => self.stage.fail(error),
        }
    }

    /// Brings the text lines and the pictures of the stage up to the wallpaper at once.
    fn relayer(&mut self) {
        let Some(session) = &self.editor.session else {
            return;
        };
        let mut manifest = session.manifest().clone();
        manifest.apply(Some(session.name()), &self.draft.settings().values);
        self.stage.layers(&manifest.lines(), &manifest.pictures());
    }

    /// Changes the wallpaper that is open. What goes wrong shows in the bottom line.
    fn edit<T>(&mut self, change: impl FnOnce(&mut Session) -> Result<T, String>) -> Option<T> {
        let session = self.editor.session.as_mut()?;
        match change(session) {
            Ok(done) => {
                self.note = None;
                self.relayer();
                self.changed();
                Some(done)
            }
            Err(error) => {
                self.note = Some(first(&error));
                None
            }
        }
    }

    /// Reads the working folder again when another program changed it.
    fn watch(&mut self) {
        let read = self.editor.reading.as_ref().map(mpsc::Receiver::try_recv);
        if let Some(read) = read.filter(|read| *read != Err(mpsc::TryRecvError::Empty)) {
            self.editor.reading = None;
            self.editor.fonts = read.unwrap_or_default();
        }
        let now = Instant::now();
        if now < self.editor.watch_at {
            return;
        }
        self.editor.watch_at = now + WATCH;
        let polled = self.editor.session.as_mut().map(Session::poll);
        match polled {
            Some(Ok(true)) => {
                self.note = None;
                self.apply();
            }
            Some(Err(error)) => self.note = Some(first(&error)),
            _ => {}
        }
    }

    /// Draws the Editor screen into `body`.
    pub(super) fn editor_screen(&mut self, ui: &mut Ui, look: &Look, body: Rect) {
        let top = rect_at(body.left(), body.top(), body.width(), 60.0);
        let line = Stroke::new(1.0, look.hair);
        ui.painter().hline(top.x_range(), top.bottom(), line);
        let bar = rect_at(
            top.left() + 28.0,
            top.top() + 13.0,
            top.width() - 52.0,
            34.0,
        );
        let session = self.editor.session.as_ref();
        let name = session.map(|session| {
            let name = session.manifest().name.clone();
            name.unwrap_or_else(|| session.name().to_string())
        });
        region(ui, bar, Layout::left_to_right(Align::Center), |ui| {
            self.nav(ui, look);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let ctx = ui.ctx().clone();
                // With no wallpaper open, the start is on the screen and there is nothing
                // to export.
                let open = name.is_some();
                ui.add_enabled_ui(open, |ui| {
                    if widgets::button(ui, look, "Export", false, 0.0).clicked() {
                        self.pick_package(&ctx, true);
                    }
                });
                if widgets::button(ui, look, "Open", false, 0.0).clicked() {
                    self.pick_package(&ctx, false);
                }
                ui.add_enabled_ui(open, |ui| {
                    if widgets::button(ui, look, "New", false, 0.0).clicked() {
                        self.close_session();
                        self.apply();
                    }
                });
                let Some(name) = name else { return };
                ui.add_space(18.0);
                let width = ui.available_width() - 24.0;
                widgets::wide(ui, look, &name, 14.0, 0.1, width);
            });
        });

        let work = Rect::from_min_max(
            pos2(body.left() + 24.0, top.bottom() + 14.0),
            pos2(body.right() - 24.0, body.bottom() - 14.0),
        );
        let coding = self.editor.session.is_some() && self.editor.tab == Tab::Shader;
        let width = if coding { CODE } else { DOCK };
        let width = width.min(work.width() / 2.0);
        let dock = Rect::from_min_max(pos2(work.right() - width, work.top()), work.max);
        let stage = Rect::from_min_max(work.min, pos2(dock.left() - 14.0, work.bottom()));
        if self.editor.session.is_none() {
            self.start_part(ui, look, stage);
            return self.own_part(ui, look, dock);
        }
        self.watch();
        self.stage_panel(ui, look, stage);
        self.dock(ui, look, dock);
    }

    /// The stage: the picture of the wallpaper, the frame of the layer that is chosen, and
    /// under them the bar of the picture.
    fn stage_panel(&mut self, ui: &mut Ui, look: &Look, rect: Rect) {
        ground(ui, rect, look.bg);
        let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - BAR), rect.max);
        let room = Rect::from_min_max(rect.min, pos2(rect.right(), bar.top())).shrink(30.0);
        // The picture has the shape of the monitor.
        let [width, height] = self.monitor_size().unwrap_or([1920, 1080]);
        let shape = width.max(1) as f32 / height.max(1) as f32;
        let size = if room.width() / room.height() > shape {
            vec2(room.height() * shape, room.height())
        } else {
            vec2(room.width(), room.width() / shape)
        };
        let size = size.max(vec2(16.0, 9.0)).round();
        let picture = Rect::from_min_size((room.center() - size / 2.0).round(), size);

        let id = ui.scope_id().with("editor-stage");
        let response = ui.interact(picture, id, Sense::click_and_drag());
        let [pixels_x, pixels_y] = pixels(ui, size);
        let scale = pixels_x as f32 / size.x;
        let mouse = response
            .hover_pos()
            .map_or(size / 2.0, |pointer| pointer - picture.min);
        let mouse = [mouse.x * scale, mouse.y * scale];
        // Text and pictures stand in the part of the monitor that no bar of the system
        // covers, as on the desktop.
        let area = self.monitor().map_or(Area::WHOLE, |monitor| {
            let [width, height] = monitor.size.map(|side| side as f32);
            let [left, top, right, bottom] = monitor.free.map(|side| side as f32);
            Area::inside([width, height], [left, top, width - right, height - bottom])
        });
        if let Some(id) = self.stage.draw([pixels_x, pixels_y], mouse, area) {
            let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(id, picture, all, Color32::WHITE);
        }
        let frame = Stroke::new(1.0, look.hair);
        ui.painter()
            .rect_stroke(picture, 0.0, frame, StrokeKind::Outside);
        let Area([left, top, right, bottom]) = area;
        let free = Rect::from_min_max(
            picture.min + vec2(left, top) * size,
            picture.min + vec2(right, bottom) * size,
        );
        // A line where a bar of the system starts.
        for (edge, inside) in [(free.top(), top > 0.0), (free.bottom(), bottom < 1.0)] {
            if inside {
                ui.painter().hline(picture.x_range(), edge.round(), frame);
            }
        }
        for (edge, inside) in [(free.left(), left > 0.0), (free.right(), right < 1.0)] {
            if inside {
                ui.painter().vline(edge.round(), picture.y_range(), frame);
            }
        }

        // Where the layers are on the screen. A line with no text now still has a place.
        let (lines, pictures) = self.stage.boxes();
        let on_screen = |[left, top, right, bottom]: [f32; 4]| {
            let found = Rect::from_min_max(
                picture.min + vec2(left, top) / scale,
                picture.min + vec2(right, bottom) / scale,
            );
            let wide = (24.0 - found.width()).max(0.0) / 2.0;
            found.expand2(vec2(wide, 0.0))
        };
        let place = |layer: Layer| match layer {
            Layer::Text(index) => lines.get(index).copied().map(on_screen),
            Layer::Picture(index) => pictures.get(index).copied().map(on_screen),
            Layer::Shader => None,
        };
        // The text is drawn last, so it is found first.
        let under = |pointer: egui::Pos2| {
            let texts = (0..lines.len()).rev().map(Layer::Text);
            let covers = (0..pictures.len()).rev().map(Layer::Picture);
            let mut layers = texts.chain(covers);
            layers.find(|layer| place(*layer).is_some_and(|found| found.contains(pointer)))
        };
        let percent = |pointer: egui::Pos2| (pointer - free.min) / free.size() * 100.0;
        let frame = place(self.editor.chosen).map(|found| found.expand2(vec2(6.0, 1.0)));
        // The corner of the frame of the chosen layer under the pointer: it resizes the layer.
        let corner = |pointer: egui::Pos2| {
            let frame = frame?;
            let corners = [
                frame.left_top(),
                frame.right_top(),
                frame.left_bottom(),
                frame.right_bottom(),
            ];
            corners
                .into_iter()
                .find(|corner| corner.distance(pointer) <= 7.0)
        };

        // A drag starts where the button went down. A click has no such place any more.
        let pressed = ui.input(|input| input.pointer.press_origin());
        let pressed = pressed.or(response.interact_pointer_pos());
        let grabbed = pressed
            .filter(|_| response.drag_started())
            .and_then(|origin| {
                let middle = frame?.center();
                corner(origin)?;
                let size = self.size_of(self.editor.chosen)?;
                Some((
                    self.editor.chosen,
                    size,
                    origin.distance(middle).max(1.0),
                    middle,
                ))
            });
        if grabbed.is_some() {
            self.editor.resize = grabbed;
        } else if let Some(origin) =
            pressed.filter(|_| response.drag_started() || response.clicked())
        {
            let layer = under(origin);
            self.editor.chosen = layer.unwrap_or(Layer::Shader);
            let at = layer.and_then(|layer| self.position(layer));
            self.editor.drag = layer
                .zip(at)
                .filter(|_| response.drag_started())
                .map(|(layer, at)| (layer, percent(origin) - at));
        }
        let pointer = response.interact_pointer_pos();
        if let Some(((layer, grip), pointer)) = self.editor.drag.zip(pointer) {
            let mut at = (percent(pointer) - grip).clamp(Vec2::ZERO, Vec2::splat(100.0));
            // The middle of the picture holds a layer that comes near it.
            if (at.x - 50.0).abs() < 0.6 {
                at.x = 50.0;
                let line = Stroke::new(1.0, look.hair);
                ui.painter().vline(free.center().x, picture.y_range(), line);
            }
            if self.position(layer) != Some(at) {
                self.edit(|session| session.place(layer, at.x.into(), at.y.into()));
            }
        }
        if let Some(((layer, size, from, middle), pointer)) = self.editor.resize.zip(pointer) {
            let new = (size * pointer.distance(middle) / from).clamp(0.5, 100.0);
            let new = (new * 10.0).round() / 10.0;
            if self.size_of(layer) != Some(new) {
                self.edit(|session| session.set(layer, "size", edit::number(new.into())));
            }
        }
        let hover = response.hover_pos().and_then(corner);
        if let Some(at) = hover.filter(|_| self.editor.drag.is_none()) {
            let falling =
                frame.is_some_and(|frame| (at.x < frame.center().x) == (at.y < frame.center().y));
            ui.ctx().set_cursor_icon(if falling {
                egui::CursorIcon::ResizeNwSe
            } else {
                egui::CursorIcon::ResizeNeSw
            });
        }
        if response.drag_stopped() {
            self.editor.drag = None;
            self.editor.resize = None;
        }
        self.nudge(ui);

        if let Some(found) = place(self.editor.chosen) {
            self.chosen_frame(ui, look, found.expand2(vec2(6.0, 1.0)), rect);
        }
        // The Shader part of the dock shows the error itself.
        let error = self.stage.error.clone();
        if let Some(error) = error.filter(|_| self.editor.tab != Tab::Shader) {
            // An error of the shader names its file with no folders.
            let session = self.editor.session.as_ref();
            let file = session.map(|session| session.manifest().shader.display().to_string());
            let error = match (code::fault(&error), file) {
                ((Some(line), words), Some(file)) => format!("{file}, line {line}: {words}"),
                _ => error,
            };
            let width = (picture.width() - 24.0).min(640.0);
            let place = rect_at(
                picture.left() + 12.0,
                picture.top() + 12.0,
                width,
                picture.height() - 24.0,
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
        self.stage_bar(ui, look, bar);
        outline(ui, look, rect);
    }

    /// The monitor that the Editor works for: the one that is chosen, or the first one.
    fn monitor(&self) -> Option<&kabe::command::Monitor> {
        let monitors = &self.link.state.as_ref()?.monitors;
        let chosen = |m: &&kabe::command::Monitor| Some(&m.name) == self.target.as_ref();
        monitors.iter().find(chosen).or(monitors.first())
    }

    /// The position of a text line or of a picture, in percent of the picture.
    fn position(&self, layer: Layer) -> Option<Vec2> {
        let manifest = self.editor.session.as_ref()?.manifest();
        match layer {
            Layer::Text(index) => manifest.text.get(index).map(|text| vec2(text.x, text.y)),
            Layer::Picture(index) => {
                let picture = manifest.picture.get(index);
                picture.map(|picture| vec2(picture.x, picture.y))
            }
            Layer::Shader => None,
        }
    }

    /// The size of a text line or a picture, in percent.
    fn size_of(&self, layer: Layer) -> Option<f32> {
        let manifest = self.editor.session.as_ref()?.manifest();
        match layer {
            Layer::Text(index) => manifest.text.get(index).map(|text| text.size),
            Layer::Picture(index) => manifest.picture.get(index).map(|picture| picture.size),
            Layer::Shader => None,
        }
    }

    /// Moves the layer that is chosen with the arrow keys, while no field has the keyboard.
    fn nudge(&mut self, ui: &Ui) {
        let layer = self.editor.chosen;
        let Some(at) = self.position(layer) else {
            return;
        };
        if ui.memory(|memory| memory.focused().is_some()) {
            return;
        }
        let step = ui.input(|input| {
            let size = if input.modifiers.shift { 1.0 } else { 0.1 };
            let key = |key, x: f32, y: f32| {
                if input.key_pressed(key) {
                    vec2(x, y)
                } else {
                    Vec2::ZERO
                }
            };
            let keys = [
                key(egui::Key::ArrowLeft, -1.0, 0.0),
                key(egui::Key::ArrowRight, 1.0, 0.0),
                key(egui::Key::ArrowUp, 0.0, -1.0),
                key(egui::Key::ArrowDown, 0.0, 1.0),
            ];
            keys.into_iter().fold(Vec2::ZERO, |sum, key| sum + key) * size
        });
        if step != Vec2::ZERO {
            let at = (at + step).clamp(Vec2::ZERO, Vec2::splat(100.0));
            self.edit(|session| session.place(layer, at.x.into(), at.y.into()));
        }
    }

    /// The frame around the layer that is chosen: a line, a handle at each corner, and the
    /// position of the layer above it. Nothing of it leaves the panel `within`.
    fn chosen_frame(&self, ui: &Ui, look: &Look, frame: Rect, within: Rect) {
        let painter = ui.painter().with_clip_rect(within);
        let line = Stroke::new(1.0, look.fg);
        painter.rect_stroke(frame, 0.0, line, StrokeKind::Outside);
        let corners = [
            frame.left_top(),
            frame.right_top(),
            frame.left_bottom(),
            frame.right_bottom(),
        ];
        for corner in corners {
            let handle = Rect::from_center_size(corner, vec2(7.0, 7.0));
            painter.rect_filled(handle, 2.0, look.bg);
            painter.rect_stroke(handle, 2.0, line, StrokeKind::Inside);
        }
        let Some(at) = self.position(self.editor.chosen) else {
            return;
        };
        let text = format!("x {}  y {}", shown(at.x), shown(at.y));
        let galley = painter.layout_no_wrap(text, mono(11.0), look.bg);
        let size = galley.size() + vec2(12.0, 4.0);
        let tag = Rect::from_min_size(pos2(frame.left() - 1.0, frame.top() - size.y - 5.0), size);
        painter.rect_filled(tag, 3.0, look.fg);
        painter.galley(tag.min + vec2(6.0, 2.0), galley, look.bg);
    }

    /// The bar under the picture: the time of the picture, and the monitor that it is for.
    fn stage_bar(&mut self, ui: &mut Ui, look: &Look, bar: Rect) {
        let round = CornerRadius {
            nw: 0,
            ne: 0,
            sw: 10,
            se: 10,
        };
        ui.painter().rect_filled(bar, round, look.lift);
        let line = Stroke::new(1.0, look.hair);
        ui.painter().hline(bar.x_range(), bar.top(), line);

        let held = self.stage.is_held();
        let label = if held { "Resume" } else { "Pause" };
        let width = ui
            .painter()
            .layout_no_wrap("Resume".to_string(), plain(TEXT), look.fg)
            .size()
            .x;
        let button = rect_at(bar.left(), bar.top() + 1.0, width + 32.0, BAR - 1.0);
        let id = ui.scope_id().with("editor-pause");
        let response = ui.interact(button, id, Sense::click());
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
        if response.hovered() {
            let round = CornerRadius { se: 0, ..round };
            ui.painter().rect_filled(button, round, look.hover);
        }
        let at = button.center();
        ui.painter()
            .text(at, Align2::CENTER_CENTER, label, plain(TEXT), look.fg);
        ui.painter().vline(button.right(), bar.y_range(), line);
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.stage.hold(!held);
        }

        let seconds = kabe::shader::wrapped_time(self.stage.clock()) as u32;
        let time = format!("{}:{:02} of the hour", seconds / 60, seconds % 60);
        let at = pos2(button.right() + 18.0, bar.center().y);
        ui.painter()
            .text(at, Align2::LEFT_CENTER, time, plain(TEXT), look.fg);

        let about = match self.monitor() {
            Some(monitor) => {
                let [width, height] = monitor.size;
                let fps = monitor.fps;
                let name = &monitor.name;
                format!("{name}, {width} × {height}, {fps} frames per second")
            }
            None => "No run is active".to_string(),
        };
        let at = pos2(bar.right() - 16.0, bar.center().y);
        ui.painter()
            .text(at, Align2::RIGHT_CENTER, about, plain(TEXT), look.dim);
    }

    /// The start of the Editor while no wallpaper is open: the templates.
    fn start_part(&mut self, ui: &mut Ui, look: &Look, rect: Rect) {
        ground(ui, rect, look.bg);
        outline(ui, look, rect);
        let width = 560.0_f32.min(rect.width() - 48.0);
        let height = 44.0 + 82.0 * TEMPLATES.len() as f32 + 60.0;
        let column = Rect::from_center_size(rect.center(), vec2(width, height));
        let mut picked = None;
        region(ui, column, Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            widgets::text(ui, "Start a wallpaper", strong(15.0), look.fg);
            ui.add_space(6.0);
            for template in &TEMPLATES {
                let mark = if template.title.contains("display") {
                    Mark::Text
                } else {
                    Mark::Shader
                };
                let (row, response) = ui.allocate_exact_size(vec2(width, 72.0), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, template.title)
                });
                let fill = if response.hovered() {
                    look.hover
                } else {
                    look.lift
                };
                ui.painter().rect_filled(row, 8.0, fill);
                let line = Stroke::new(1.0, look.hair);
                ui.painter().rect_stroke(row, 8.0, line, StrokeKind::Inside);
                widgets::mark(
                    ui,
                    pos2(row.left() + 20.0, row.center().y - 7.0),
                    mark,
                    look.fg,
                );
                let left = row.left() + 52.0;
                let at = pos2(left, row.top() + 16.0);
                ui.painter()
                    .text(at, Align2::LEFT_TOP, template.title, strong(TEXT), look.fg);
                let about = ui.painter().layout(
                    template.about.to_string(),
                    plain(12.5),
                    look.dim,
                    row.right() - left - 16.0,
                );
                ui.painter()
                    .galley(pos2(left, row.top() + 36.0), about, look.dim);
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    picked = Some(template);
                }
            }
            ui.add_space(8.0);
            let note = "To change a wallpaper you have, choose Edit on it in the Library. A \
                        wallpaper that came with kabe is never changed: the Editor works on a copy.";
            let note = egui::RichText::new(note).font(plain(12.5)).color(look.dim);
            ui.add(egui::Label::new(note).wrap());
        });
        if let Some(template) = picked {
            self.start_from(template);
        }
    }

    /// The wallpapers of the user, beside the templates: a click opens one.
    fn own_part(&mut self, ui: &mut Ui, look: &Look, rect: Rect) {
        ground(ui, rect, look.lift);
        outline(ui, look, rect);
        let inner = rect.shrink2(vec2(16.0, 14.0));
        let own: Vec<usize> = (0..self.entries.len())
            .filter(|index| self.entries[*index].source == Source::Mine)
            .collect();
        let mut picked = None;
        // A still is costly, so one frame draws one at most.
        let mut budget = true;
        let ctx = ui.ctx().clone();
        region(ui, inner, Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            widgets::text(ui, "Your wallpapers", strong(TEXT), look.fg);
            ui.add_space(4.0);
            if own.is_empty() {
                let note = "None yet. A wallpaper that you start or change is kept here.";
                let note = egui::RichText::new(note).font(plain(12.5)).color(look.dim);
                ui.add(egui::Label::new(note).wrap());
            }
            // The list scrolls above the button, which stays just under it.
            let room = ui.available_height() - 52.0;
            let area = egui::ScrollArea::vertical().max_height(room);
            area.show(ui, |ui| {
                ui.set_width(ui.available_width());
                for index in own {
                    let picture = self.still(ui, index, &mut budget);
                    let entry = &self.entries[index];
                    let size = vec2(ui.available_width(), 62.0);
                    let (row, response) = ui.allocate_exact_size(size, Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, &entry.title)
                    });
                    if response.hovered() {
                        ui.painter().rect_filled(row, 6.0, look.hover);
                    }
                    let still = rect_at(row.left() + 4.0, row.top() + 4.0, 96.0, 54.0);
                    widgets::still(ui, look, still, picture);
                    let left = still.right() + 12.0;
                    let at = pos2(left, row.center().y - 9.0);
                    ui.painter()
                        .text(at, Align2::LEFT_CENTER, &entry.title, plain(TEXT), look.fg);
                    let at = pos2(left, row.center().y + 9.0);
                    ui.painter()
                        .text(at, Align2::LEFT_CENTER, &entry.name, mono(12.0), look.dim);
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        picked = Some(index);
                    }
                }
            });
            ui.add_space(8.0);
            if widgets::button(ui, look, "Open a .kabe file", false, 0.0).clicked() {
                self.pick_package(&ctx, false);
            }
        });
        if let Some(index) = picked {
            self.edit_entry(index);
        }
    }

    /// Writes the wallpaper of the Editor into the library.
    fn save(&mut self) {
        if self.edit(Session::save).is_some() {
            self.entries = catalog::scan(&self.library);
            self.refresh();
        }
    }

    /// Saves the wallpaper of the Editor as a new one, and goes on with that one.
    fn save_as(&mut self) {
        let Some(user) = self.library.user.clone() else {
            return;
        };
        if self.edit(|session| session.save_as(&user)).is_none() {
            return;
        }
        self.entries = catalog::scan(&self.library);
        if let Some(session) = &self.editor.session {
            self.draft.show(session.name(), self.target.as_deref());
        }
        self.apply();
    }

    /// The line at the bottom of the Editor: what went wrong, or the state of the wallpaper.
    fn editor_hint(&self) -> String {
        if let Some(note) = self.note.as_ref().or(self.locked.as_ref()) {
            return note.clone();
        }
        let Some(session) = &self.editor.session else {
            return "No wallpaper is open.".to_string();
        };
        if let Some(error) = &self.stage.error {
            let (line, _) = code::fault(error);
            let file = session.manifest().shader.display();
            let kept = "The picture keeps the last version that worked.";
            return match line {
                Some(_) => format!("1 error in {file}. {kept}"),
                None => first(error),
            };
        }
        let saved = if session.changed() {
            "It has changes that are not saved."
        } else {
            "Saved."
        };
        if self.link.state.is_none() {
            return format!("No run is active. {saved}");
        }
        let place = self.target.as_deref().unwrap_or("the desktop");
        format!("Live on {place}. {saved}")
    }

    /// The strip at the bottom of the Editor: the line, Revert, Save as and Save.
    pub(super) fn editor_foot(&mut self, ui: &mut Ui, look: &Look, inner: Rect) {
        let session = self.editor.session.as_ref();
        let (open, changed) = (session.is_some(), session.is_some_and(Session::changed));
        region(ui, inner, Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_enabled_ui(open, |ui| {
                // Save is the primary action while there is something to save.
                if widgets::button(ui, look, "Save", changed, 110.0).clicked() {
                    self.save();
                }
                if widgets::button(ui, look, "Save as", false, 0.0).clicked() {
                    self.save_as();
                }
            });
            ui.add_enabled_ui(changed, |ui| {
                if widgets::button(ui, look, "Revert", false, 0.0).clicked()
                    && self.edit(Session::revert).is_some()
                {
                    self.apply();
                }
            });
            ui.add_space(8.0);
            // The line has the room at the left of the buttons.
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let hint = egui::RichText::new(self.editor_hint()).color(look.fg);
                ui.add(egui::Label::new(hint).truncate());
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_of_a_layer_shows_one_digit_after_the_point_or_none() {
        assert_eq!(shown(50.0), "50");
        assert_eq!(shown(42.6), "42.6");
        assert_eq!(shown(3.249), "3.2");
        assert_eq!(shown(99.96), "100");
        assert_eq!(shown(0.0), "0");
    }
}
