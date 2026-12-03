//! Test input for a debug build: clicks and text at fixed times, from the environment. A
//! check script uses it to work the window with no hand on the pointer.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, PointerButton, Pos2, pos2};

/// One piece of test input.
enum Step {
    Move(Pos2),
    Button(Pos2, bool),
    Text(String),
    /// Ctrl+A, pressed or released: all the text of a field.
    SelectAll(bool),
    Finish(bool),
}

/// The test input that is left, by its time after the start.
pub struct Test {
    start: Instant,
    steps: VecDeque<(Duration, Step)>,
    /// The window closes at this time, as by its close button.
    end: Option<Duration>,
    /// A step asks for OK (`true`) or Cancel.
    pub finish: Option<bool>,
}

impl Test {
    /// Reads `KABE_GUI_TEST`: steps with `;` between them, each one a time in milliseconds
    /// and `click X Y`, `drag X Y X Y`, `select`, `text WORDS`, `ok` or `cancel`. `KABE_GUI_TEST_SECONDS`
    /// closes the window after that time.
    pub fn from_env() -> Self {
        let script = std::env::var("KABE_GUI_TEST").unwrap_or_default();
        let mut steps = VecDeque::new();
        for step in script.split(';') {
            let mut words = step.split_whitespace();
            let (Some(at), Some(kind)) = (words.next(), words.next()) else {
                continue;
            };
            let at = Duration::from_millis(at.parse().unwrap_or(0));
            let mut number = || {
                words
                    .next()
                    .and_then(|word| word.parse().ok())
                    .unwrap_or(0.0)
            };
            match kind {
                "click" => {
                    let pos = pos2(number(), number());
                    // One frame for each part, as a hand does it.
                    steps.push_back((at, Step::Move(pos)));
                    steps.push_back((at + Duration::from_millis(60), Step::Button(pos, true)));
                    steps.push_back((at + Duration::from_millis(120), Step::Button(pos, false)));
                }
                "drag" => {
                    let (from, to) = (pos2(number(), number()), pos2(number(), number()));
                    let step = Duration::from_millis(60);
                    steps.push_back((at, Step::Move(from)));
                    steps.push_back((at + step, Step::Button(from, true)));
                    steps.push_back((at + step * 2, Step::Move(from + (to - from) / 2.0)));
                    steps.push_back((at + step * 3, Step::Move(to)));
                    steps.push_back((at + step * 4, Step::Button(to, false)));
                }
                "text" => steps.push_back((at, Step::Text(words.collect::<Vec<_>>().join(" ")))),
                "select" => {
                    steps.push_back((at, Step::SelectAll(true)));
                    steps.push_back((at + Duration::from_millis(60), Step::SelectAll(false)));
                }
                "ok" => steps.push_back((at, Step::Finish(true))),
                "cancel" => steps.push_back((at, Step::Finish(false))),
                _ => {}
            }
        }
        let seconds = std::env::var("KABE_GUI_TEST_SECONDS").ok();
        let end = seconds.and_then(|seconds| seconds.parse().ok());
        Self {
            start: Instant::now(),
            steps,
            end: end.map(Duration::from_secs_f64),
            finish: None,
        }
    }

    /// Says if input is left. A screen that stands still draws no frame, and the input
    /// comes with the frames, so the window must ask for them.
    pub fn waits(&self) -> bool {
        !self.steps.is_empty() || self.end.is_some()
    }

    /// Puts the input whose time has come into the input of this frame.
    pub fn feed(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let now = self.start.elapsed();
        // One step for each frame.
        if self.steps.front().is_some_and(|(at, _)| *at <= now) {
            match self.steps.pop_front().map(|(_, step)| step) {
                Some(Step::Move(pos)) => raw.events.push(Event::PointerMoved(pos)),
                Some(Step::Button(pos, pressed)) => raw.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::default(),
                }),
                Some(Step::Text(text)) => raw.events.push(Event::Text(text)),
                Some(Step::SelectAll(pressed)) => raw.events.push(Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                }),
                Some(Step::Finish(keep)) => self.finish = Some(keep),
                None => {}
            }
        }
        if self.end.is_some_and(|end| end <= now) {
            self.end = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
