//! The window: what it knows, and what happens to its changes.

mod editor;
mod library;
mod settings;
#[cfg(debug_assertions)]
mod test;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Layout, Rect, Stroke, Ui, UiBuilder, pos2, vec2};
use kabe::command::Command;
use kabe::library::Library;
use kabe::wallpaper::Wallpaper;

use crate::catalog::{self, Entry, Source};
use crate::draft::Draft;
use crate::ending;
use crate::link::{self, Link};
use crate::login;
use crate::look::Look;
use crate::runner;
use crate::stage::{self, Stage, Stills};
use crate::widgets;

/// The height of the strip at the bottom of the window.
const FOOT: f32 = 60.0;

/// A changed value goes to the run and to the pictures this long after the last change.
const SETTLE: Duration = Duration::from_millis(150);

/// The live picture draws this often.
const FRAME: Duration = Duration::from_millis(16);

/// The answer of the link when no run is there. It is a state, not a fault.
const NO_RUN: &str = "no run is active";

/// The screens of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    /// The live picture, the library and the values of a wallpaper.
    Library,
    /// One wallpaper, with its layers and their fields.
    Editor,
    /// The run, the colours, the monitors and the folders.
    Settings,
}

/// What a monitor draws.
#[derive(Debug, Clone, PartialEq)]
enum Shown {
    /// The wallpaper of the library with this place in the list.
    Entry(usize),
    /// A wallpaper that is not in the library.
    Other(PathBuf),
}

/// What the draft says for the monitors. It is worked out when the draft or the run changes.
#[derive(Default)]
struct View {
    /// The names of the monitors: those of the run, or without a run those of the draft.
    monitors: Vec<String>,
    /// What the monitors with no wallpaper of their own draw.
    main: Option<Shown>,
    /// What each monitor of `monitors` draws.
    each: Vec<Option<Shown>>,
    /// For each wallpaper of the library, a number that differs when its still differs.
    keys: Vec<u64>,
}

/// The window of kabe.
pub struct App {
    library: Library,
    entries: Vec<Entry>,
    /// The settings file of the user, when the system has a place for it.
    file: Option<PathBuf>,
    /// The text of the settings file when the window opened.
    saved: String,
    draft: Draft,
    /// Why the window must not write the settings file.
    locked: Option<String>,
    link: Link,
    /// The run got the draft, so it must read its own file again at the end.
    sent: bool,
    screen: Screen,
    /// The monitor that a click changes. `None` stands for each monitor.
    target: Option<String>,
    /// The part of the library that the drawer shows.
    source: Option<Source>,
    search: String,
    newest: bool,
    stage: Stage,
    stills: Stills,
    view: View,
    /// The colours that the style of egui was made for.
    look: Option<Look>,
    /// The field that has the keyboard, and its text while it is no value yet.
    editing: Option<(String, String)>,
    /// When the changes of the draft go to the run and to the pictures.
    apply_at: Option<Instant>,
    /// What last went wrong, for the bottom line.
    note: Option<String>,
    /// The log file of a run that the window starts.
    log: Option<PathBuf>,
    /// The run that the window started, while it is not known how it went.
    runner: Option<std::process::Child>,
    /// kabe starts at login: as the switch says, and as the system had it at the start.
    login: bool,
    login_was: bool,
    /// A double click on a package opens kabe: as the switch says, and as the system had it
    /// at the start.
    opens: bool,
    opens_was: bool,
    /// The Editor and the wallpaper that is open in it.
    editor: editor::Editor,
    /// The file dialog of "Add wallpaper", while it is open.
    adding: Option<mpsc::Receiver<Option<PathBuf>>>,
    /// The wallpaper of the user whose Delete waits for the second click.
    deleting: Option<String>,
    /// The window ends.
    done: bool,
    #[cfg(debug_assertions)]
    test: test::Test,
}

/// A field for the text of a value.
struct Field<'a> {
    /// The name of the field among the fields of the window.
    id: &'a str,
    /// The text of an empty field: the value that holds without one.
    hint: &'a str,
    width: f32,
    /// The room at the left of the text, for a block that the caller draws there.
    left: f32,
}

/// The draft file of a settings file: beside it, so a path in it means the same.
fn draft_path(file: &Path) -> PathBuf {
    file.with_file_name("kabe.draft.toml")
}

/// Says if two paths name one place. Windows has no fixed case for a name.
fn same(a: &Path, b: &Path) -> bool {
    let fold = |path: &Path| path.to_string_lossy().to_lowercase();
    a == b
        || (cfg!(windows) && a.components().count() == b.components().count() && {
            let pairs = a.components().zip(b.components());
            pairs
                .into_iter()
                .all(|(a, b)| fold(a.as_ref()) == fold(b.as_ref()))
        })
}

impl App {
    /// Reads the library and the settings of the user, and starts the link to the run.
    pub fn new(cc: &eframe::CreationContext<'_>, package: Option<PathBuf>) -> Result<Self, String> {
        let render = cc.wgpu_render_state.clone();
        let render = render.ok_or("the window has no graphics device")?;
        crate::look::install(&cc.egui_ctx);
        let library = Library::here();
        let file = kabe::settings::user_path(|name| std::env::var_os(name));
        let mut locked = None;
        let saved = match file.as_deref().map(std::fs::read_to_string) {
            Some(Ok(text)) => text,
            Some(Err(error)) if error.kind() != std::io::ErrorKind::NotFound => {
                locked = Some(format!("cannot read the settings file: {error}"));
                String::new()
            }
            _ => String::new(),
        };
        let draft = Draft::parse(&saved).unwrap_or_else(|error| {
            let first = error.lines().next().unwrap_or_default();
            locked = Some(format!(
                "kabe.toml has an error, so OK writes nothing: {first}"
            ));
            Draft::default()
        });
        let link = Link::new(cc.egui_ctx.clone());
        // A window that ended with no OK and no Cancel left its draft, and the run may
        // still draw from it.
        let old = file.as_deref().map(draft_path);
        if let Some(old) = old.filter(|old| old.exists()) {
            let _ = std::fs::remove_file(old);
            link.send(Command::Reload { file: None });
        }
        let mut app = Self {
            entries: catalog::scan(&library),
            library,
            file,
            saved,
            draft,
            locked,
            link,
            sent: false,
            screen: Screen::Library,
            target: None,
            source: None,
            search: String::new(),
            newest: false,
            stage: Stage::new(render.clone()),
            stills: Stills::new(render, stage::still_folder(|name| std::env::var_os(name))),
            view: View::default(),
            look: None,
            editing: None,
            apply_at: None,
            note: None,
            log: runner::log_path(|name| std::env::var_os(name)),
            runner: None,
            login: false,
            login_was: false,
            opens: false,
            opens_was: false,
            editor: editor::Editor::new(),
            adding: None,
            deleting: None,
            done: false,
            #[cfg(debug_assertions)]
            test: test::Test::from_env(),
        };
        app.login = login::enabled();
        app.login_was = app.login;
        app.opens = ending::enabled();
        app.opens_was = app.opens;
        app.refresh();
        app.restage();
        if let Some(package) = package {
            app.screen = Screen::Editor;
            app.import(&package);
        }
        Ok(app)
    }

    /// Works out again what each monitor draws.
    fn refresh(&mut self) {
        let settings = self.draft.settings();
        let monitors: Vec<String> = match &self.link.state {
            Some(state) => state.monitors.iter().map(|m| m.name.clone()).collect(),
            None => settings.monitors.keys().cloned().collect(),
        };
        let base = self.file.as_deref().and_then(Path::parent);
        let shown = |value: &Path| {
            let path = self.library.locate(value, base.unwrap_or(Path::new("")));
            let entry = self.entries.iter().position(|e| same(&e.folder, &path));
            entry.map_or(Shown::Other(path), Shown::Entry)
        };
        let main = settings.shader.as_deref().map(shown);
        let own = |name: &String| {
            let mut tables = settings.monitors.iter();
            let table = tables.find(|(key, _)| key.eq_ignore_ascii_case(name));
            let own = table.and_then(|(_, table)| table.shader.as_deref());
            own.map(shown).or_else(|| main.clone())
        };
        let each = monitors.iter().map(own).collect();
        let key = |entry: &Entry| {
            let mut manifest = entry.manifest.clone();
            manifest.apply(Some(&entry.name), &settings.values);
            let mut hasher = DefaultHasher::new();
            format!("{:?}", manifest.define).hash(&mut hasher);
            // A wallpaper that the Editor saved is a new one.
            entry.changed.hash(&mut hasher);
            hasher.finish()
        };
        let keys = self.entries.iter().map(key).collect();
        self.view = View {
            monitors,
            main,
            each,
            keys,
        };
        // The display that was chosen can be gone.
        let known = |target: &String| self.view.monitors.iter().any(|m| m == target);
        if !self.target.as_ref().is_some_and(known) {
            self.target = None;
        }
    }

    /// What the display that is chosen draws.
    fn chosen(&self) -> Option<&Shown> {
        let Some(target) = &self.target else {
            return self.view.main.as_ref();
        };
        let place = self.view.monitors.iter().position(|m| m == target)?;
        self.view.each[place].as_ref()
    }

    /// The size of the monitor that is chosen, or of the first one, when a run is there.
    fn monitor_size(&self) -> Option<[u32; 2]> {
        let monitors = &self.link.state.as_ref()?.monitors;
        let chosen = |m: &&kabe::command::Monitor| Some(&m.name) == self.target.as_ref();
        let monitor = monitors.iter().find(chosen).or(monitors.first())?;
        Some(monitor.size)
    }

    /// Puts the wallpaper of the display that is chosen on the stage, or in the Editor the
    /// wallpaper that is open.
    fn restage(&mut self) {
        if self.screen == Screen::Editor {
            return self.restage_editor();
        }
        let path = match self.chosen() {
            Some(Shown::Entry(index)) => self.entries[*index].folder.clone(),
            Some(Shown::Other(path)) => path.clone(),
            None => return self.stage.fail("No wallpaper yet. Click one.".to_string()),
        };
        match Wallpaper::load(path, &self.draft.settings().values) {
            Ok(wallpaper) => self.stage.show(wallpaper),
            Err(error) => self.stage.fail(error),
        }
    }

    /// The settings that the run draws from while the window is open: the draft. While the
    /// Editor has a wallpaper open, the display that is chosen draws its working folder.
    fn live(&self) -> String {
        let text = self.draft.text();
        let session = self.editor.session.as_ref();
        let Some(session) = session.filter(|_| self.screen == Screen::Editor) else {
            return text;
        };
        let Ok(mut live) = Draft::parse(&text) else {
            return text;
        };
        live.show(&session.work().to_string_lossy(), self.target.as_deref());
        live.text()
    }

    /// Shows another screen. The desktop draws the working folder of the Editor only while
    /// the Editor shows.
    fn go(&mut self, screen: Screen) {
        let editing = |screen| screen == Screen::Editor && self.editor.session.is_some();
        let live = editing(self.screen) || editing(screen);
        self.screen = screen;
        if live {
            self.apply();
        }
    }

    /// Sends the draft to the run, and brings the pictures of the window up to it.
    fn apply(&mut self) {
        self.apply_at = None;
        let flushed = self.editor.session.as_mut().map(|session| session.flush());
        if let Some(Err(error)) = flushed {
            self.note = Some(error);
        }
        self.refresh();
        self.restage();
        let Some(file) = self.file.as_deref().filter(|_| self.locked.is_none()) else {
            return;
        };
        let draft = draft_path(file);
        let written = file.parent().map_or(Ok(()), std::fs::create_dir_all);
        match written.and_then(|()| std::fs::write(&draft, self.live())) {
            Ok(()) => {
                self.link.send(Command::Reload { file: Some(draft) });
                self.sent = true;
            }
            Err(error) => self.note = Some(format!("cannot write {}: {error}", draft.display())),
        }
    }

    /// The name of the program and the screens, on the top line of each screen.
    fn nav(&mut self, ui: &mut Ui, look: &Look) {
        ui.spacing_mut().item_spacing.x = 26.0;
        widgets::wide(ui, look, "kabe", 15.0, 0.2, 200.0);
        let screens = [
            ("Library", Screen::Library),
            ("Editor", Screen::Editor),
            ("Settings", Screen::Settings),
        ];
        for (label, screen) in screens {
            if widgets::tab(ui, look, label, self.screen == screen, 14.0, false).clicked() {
                self.go(screen);
            }
        }
    }

    /// A field whose text stands for a value. While the field has the keyboard, its text
    /// stays as it is typed, also when it is no value yet. The result has the text when
    /// it changed.
    fn value_field(
        &mut self,
        ui: &mut Ui,
        look: &Look,
        field: Field<'_>,
        shown: String,
    ) -> (Rect, Option<String>) {
        let mut text = match &self.editing {
            Some((id, text)) if id == field.id => text.clone(),
            _ => shown,
        };
        let (size, font) = (vec2(field.width, widgets::FIELD), widgets::mono(12.5));
        let (hint, left) = (field.hint, field.left);
        let (rect, response) = widgets::text_field(ui, look, &mut text, size, hint, font, left);
        if response.has_focus() {
            self.editing = Some((field.id.to_string(), text.clone()));
        } else if self.editing.as_ref().is_some_and(|(id, _)| id == field.id) {
            self.editing = None;
        }
        (rect, response.changed().then_some(text))
    }

    /// A field for a whole number above zero. `hint` is the number that holds while the
    /// field is empty. The result is `Some` when the number changed, with `None` in it for
    /// an empty field.
    fn count_field(
        &mut self,
        ui: &mut Ui,
        look: &Look,
        id: &str,
        shown: Option<NonZeroU32>,
        hint: &str,
    ) -> Option<Option<NonZeroU32>> {
        let shown = shown.map(|count| count.to_string()).unwrap_or_default();
        let field = Field {
            id,
            hint,
            width: 64.0,
            left: 0.0,
        };
        let (_, typed) = self.value_field(ui, look, field, shown);
        let typed = typed?;
        if typed.trim().is_empty() {
            return Some(None);
        }
        typed.trim().parse().ok().map(Some)
    }

    /// Records a change of a value: it goes on its way when no other one follows it.
    fn changed(&mut self) {
        self.apply_at = Some(Instant::now() + SETTLE);
    }

    /// Writes the draft as the settings file.
    fn write(&mut self) -> Result<(), String> {
        if let Some(reason) = &self.locked {
            return Err(reason.clone());
        }
        let file = self.file.as_ref();
        let file = file.ok_or("this system names no folder for the settings file")?;
        let (draft, text) = (draft_path(file), self.draft.text());
        // The draft takes the place of the file in one step.
        let folder = file.parent().map_or(Ok(()), std::fs::create_dir_all);
        folder
            .and_then(|()| std::fs::write(&draft, &text))
            .and_then(|()| std::fs::rename(&draft, file))
            .map_err(|e| format!("cannot write {}: {e}", file.display()))?;
        self.saved = text;
        Ok(())
    }

    /// Starts a run. A run needs a main wallpaper in its settings file, so when the file
    /// has none, the choice of the window is kept now.
    fn start(&mut self) {
        let saved = kabe::settings::parse(&self.saved).ok();
        if saved.is_none_or(|saved| saved.shader.is_none()) {
            if self.draft.settings().shader.is_none() {
                self.note = Some("Click a wallpaper first: a run needs one.".to_string());
                return;
            }
            if let Err(error) = self.write() {
                self.note = Some(error);
                return;
            }
        }
        let started = match &self.log {
            Some(log) => runner::start(log),
            None => Err("this system names no folder for the log of the run".to_string()),
        };
        match started {
            Ok(run) => {
                self.runner = Some(run);
                self.note = None;
            }
            Err(error) => self.note = Some(error),
        }
    }

    /// The buttons that start, hold and end the run. `width` is the least width of the
    /// row of them.
    fn run_buttons(&mut self, ui: &mut Ui, look: &Look, width: f32) {
        let paused = self.link.state.as_ref().map(|state| state.paused);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let Some(paused) = paused else {
                if widgets::button(ui, look, "Start", false, width).clicked() {
                    self.start();
                }
                return;
            };
            let each = ((width - 8.0) / 2.0).max(0.0);
            let (action, command) = if paused {
                ("Resume", Command::Resume)
            } else {
                ("Pause", Command::Pause)
            };
            if widgets::button(ui, look, action, false, each).clicked() {
                self.link.send(command);
            }
            if widgets::button(ui, look, "Stop", false, each).clicked() {
                self.link.send(Command::Stop);
            }
        });
    }

    /// Opens the file dialog for a new wallpaper. The window goes on while it is open.
    fn pick(&mut self, ctx: &egui::Context) {
        // A check script names the file, and no dialog opens.
        #[cfg(debug_assertions)]
        if let Some(file) = std::env::var_os("KABE_GUI_TEST_ADD").filter(|file| !file.is_empty()) {
            return self.add(&PathBuf::from(file));
        }
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new()
                .set_title("Add a wallpaper")
                .add_filter("Wallpapers", &["wgsl", "glsl", "frag", "hlsl", "toml"]);
            let _ = sender.send(dialog.pick_file());
            ctx.request_repaint();
        });
        self.adding = Some(receiver);
    }

    /// Adds a shader file or a wallpaper folder to the library of the user.
    fn add(&mut self, file: &Path) {
        let added = match &self.library.user {
            Some(user) => catalog::add(user, file),
            None => Err("this system names no folder for your wallpapers".to_string()),
        };
        match added {
            Ok(name) => {
                self.entries = catalog::scan(&self.library);
                self.source = Some(Source::Mine);
                self.search.clear();
                self.refresh();
                self.restage();
                self.note = Some(format!("{name} is in your library now."));
            }
            Err(error) => {
                self.note = Some(error.lines().next().unwrap_or_default().to_string());
            }
        }
    }

    /// Takes in what the run answered.
    fn listen(&mut self) {
        let picked = self.adding.as_ref().map(mpsc::Receiver::try_recv);
        if let Some(picked) = picked.filter(|picked| *picked != Err(mpsc::TryRecvError::Empty)) {
            self.adding = None;
            if let Ok(Some(file)) = picked {
                self.add(&file);
            }
        }
        self.package_answer();
        // A run that the window started and that ended with an error says why in its log.
        let ended = self.runner.as_mut().and_then(|run| run.try_wait().ok()?);
        if let Some(status) = ended {
            self.runner = None;
            if !status.success() {
                let why = self.log.as_deref().and_then(runner::last_line);
                self.note = Some(why.unwrap_or("the run ended with an error".to_string()));
            }
        }
        let had_run = self.link.state.is_some();
        let (answers, new) = self.link.answers();
        for (command, done) in answers {
            match done {
                Err(error) if error != NO_RUN => {
                    self.note = Some(error.lines().next().unwrap_or_default().to_string());
                }
                Ok(_) if matches!(command, Command::Reload { .. }) => self.note = None,
                _ => {}
            }
        }
        if new {
            self.refresh();
            self.restage();
            // A run that starts now reads the file, and the draft has more.
            if !had_run && self.link.state.is_some() && self.draft.text() != self.saved {
                self.apply_at = Some(Instant::now());
            }
        }
    }

    /// Ends the window. `keep` writes the draft as the settings file, and without it the
    /// run goes back to the file as it was.
    fn finish(&mut self, ctx: &egui::Context, keep: bool) {
        if std::mem::replace(&mut self.done, true) {
            return;
        }
        // The changes of the Editor that are not saved stay in the working folder.
        self.close_session();
        let write = keep && self.locked.is_none() && self.draft.text() != self.saved;
        if write {
            if let Err(error) = self.write() {
                eprintln!("kabe-gui: {error}");
            }
        } else if let Some(file) = &self.file {
            let _ = std::fs::remove_file(draft_path(file));
        }
        if keep
            && self.login != self.login_was
            && let Err(error) = login::set(self.login)
        {
            eprintln!("kabe-gui: {error}");
        }
        if keep
            && self.opens != self.opens_was
            && let Err(error) = ending::set(self.opens)
        {
            eprintln!("kabe-gui: {error}");
        }
        if self.sent || write {
            // The window ends now, so this waits for the run.
            let _ = link::tell(&Command::Reload { file: None });
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// The line at the bottom: what went wrong, or what OK and Cancel do.
    fn hint(&self) -> String {
        if let Some(note) = self.note.as_ref().or(self.locked.as_ref()) {
            return note.clone();
        }
        if self.link.state.is_none() {
            return "No run is active. OK keeps the choice for the next run.".to_string();
        }
        let place = self.target.as_deref().unwrap_or("the desktop");
        format!("Live on {place}. OK keeps it, Cancel puts back what was there.")
    }

    /// The strip at the bottom: the line, OK and Cancel.
    fn footer(&mut self, ui: &mut Ui, look: &Look, rect: Rect) {
        let line = Stroke::new(1.0, look.hair);
        ui.painter().hline(rect.x_range(), rect.top(), line);
        let inner = Rect::from_min_max(
            pos2(rect.left() + 28.0, rect.top()),
            pos2(rect.right() - 26.0, rect.bottom()),
        );
        let ctx = ui.ctx().clone();
        if self.screen == Screen::Editor {
            return self.editor_foot(ui, look, inner);
        }
        // The place where Wallpaper Engine has "Open Wallpaper".
        let mut inner = inner;
        if self.screen == Screen::Library {
            region(ui, inner, Layout::left_to_right(Align::Center), |ui| {
                let add = widgets::button(ui, look, "Add wallpaper", false, 0.0);
                if add.clicked() && self.adding.is_none() {
                    self.pick(&ctx);
                }
                inner.min.x = add.rect.right() + 16.0;
            });
        }
        let layout = Layout::right_to_left(Align::Center);
        let builder = UiBuilder::new().max_rect(inner).layout(layout);
        ui.scope_builder(builder, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if widgets::button(ui, look, "Cancel", false, 110.0).clicked() {
                self.finish(&ctx, false);
            }
            if widgets::button(ui, look, "OK", true, 110.0).clicked() {
                self.finish(&ctx, true);
            }
            ui.add_space(8.0);
            let hint = egui::RichText::new(self.hint()).color(look.dim);
            ui.add(egui::Label::new(hint).truncate());
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.listen();
        #[cfg(debug_assertions)]
        {
            if let Some(keep) = self.test.finish.take() {
                self.finish(&ctx, keep);
            }
            if self.test.waits() {
                ctx.request_repaint_after(Duration::from_millis(30));
            }
        }
        let look = Look::new(&self.draft.settings().values);
        if self.look != Some(look) {
            ctx.set_theme(egui::ThemePreference::Dark);
            ctx.set_style_of(egui::Theme::Dark, look.style());
            self.look = Some(look);
        }
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, look.bg);
        let split = full.bottom() - FOOT;
        let body = Rect::from_min_max(full.min, pos2(full.right(), split));
        let foot = Rect::from_min_max(pos2(full.left(), split), full.max);
        match self.screen {
            Screen::Library => {
                self.library_screen(ui, &look, body);
                // The live picture.
                ctx.request_repaint_after(FRAME);
            }
            Screen::Editor => {
                self.editor_screen(ui, &look, body);
                ctx.request_repaint_after(FRAME);
            }
            Screen::Settings => self.settings_screen(ui, &look, body),
        }
        self.footer(ui, &look, foot);

        // The close button of the window counts as OK.
        if ctx.input(|input| input.viewport().close_requested()) {
            self.finish(&ctx, true);
        }
        let now = Instant::now();
        match self.apply_at {
            Some(at) if at <= now => self.apply(),
            Some(at) => ctx.request_repaint_after(at - now),
            None => {}
        }
        // The window looks again soon for a run that it started and that does not answer yet.
        if self.runner.is_some() && self.link.state.is_none() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let look = self.look.unwrap_or_else(|| Look::new(&Default::default()));
        look.bg.to_normalized_gamma_f32()
    }

    #[cfg(debug_assertions)]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.test.feed(ctx, raw_input);
    }
}

/// Opens a folder in the file manager of the system, or a file in the program for it. A
/// folder that is not there yet is made first.
fn open(path: &Path) {
    if path.extension().is_none() {
        let _ = std::fs::create_dir_all(path);
    }
    let program = if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(program).arg(path).spawn();
}

/// A region of the window with its own layout.
fn region(ui: &mut Ui, rect: Rect, layout: Layout, add: impl FnOnce(&mut Ui)) {
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(layout), add);
}

/// The size of a value in whole pixels of the screen.
fn pixels(ui: &Ui, size: egui::Vec2) -> [u32; 2] {
    let size = size * ui.ctx().pixels_per_point();
    [
        size.x.round().max(1.0) as u32,
        size.y.round().max(1.0) as u32,
    ]
}

/// A rectangle from its left top corner and its size.
fn rect_at(left: f32, top: f32, width: f32, height: f32) -> Rect {
    Rect::from_min_size(pos2(left, top), vec2(width, height))
}
