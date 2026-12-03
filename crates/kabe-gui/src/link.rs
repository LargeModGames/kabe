//! The link to the run: a thread that sends the commands, so the window never waits for one.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use eframe::egui;
use kabe::command::{self, Command, State};

/// The time between two questions about the state of the run.
const POLL: Duration = Duration::from_secs(1);

/// What the thread reports to the window.
enum Report {
    /// The state of the run, or `None` when no run is active.
    State(Option<State>),
    /// The answer of the run to a command.
    Done(Command, Result<String, String>),
}

/// A command that the run got, and its answer or what went wrong.
pub type Answer = (Command, Result<String, String>);

/// The link of the window to the run that is active.
pub struct Link {
    commands: mpsc::Sender<Command>,
    reports: mpsc::Receiver<Report>,
    /// The state of the run when it last answered, or `None` when no run is active.
    pub state: Option<State>,
}

impl Link {
    /// Starts the thread. It asks for the state at once, and it wakes the window for each report.
    pub fn new(ctx: egui::Context) -> Self {
        let (commands, requests) = mpsc::channel::<Command>();
        let (sender, reports) = mpsc::channel();
        std::thread::spawn(move || {
            let mut last = None;
            let mut wait = Duration::ZERO;
            loop {
                match requests.recv_timeout(wait) {
                    Ok(command) => {
                        let done = tell(&command);
                        if sender.send(Report::Done(command, done)).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                wait = POLL;
                let state = tell(&Command::State).ok();
                let state = state.and_then(|text| State::parse(&text));
                if state != last {
                    last.clone_from(&state);
                    if sender.send(Report::State(state)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }
        });
        Self {
            commands,
            reports,
            state: None,
        }
    }

    /// Sends a command to the run. Its answer comes through [`Link::answers`].
    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    /// Takes in what the thread reported. Gives the answers to the commands, and says if
    /// the state of the run is a new one.
    pub fn answers(&mut self) -> (Vec<Answer>, bool) {
        let mut answers = Vec::new();
        let mut new = false;
        for report in self.reports.try_iter() {
            match report {
                Report::State(state) => {
                    self.state = state;
                    new = true;
                }
                Report::Done(command, done) => answers.push((command, done)),
            }
        }
        (answers, new)
    }
}

/// Sends a command and gives the answer. An answer that reports a failure is an error.
pub fn tell(command: &Command) -> Result<String, String> {
    // A check script keeps the window away from the run of the user.
    #[cfg(debug_assertions)]
    if std::env::var_os("KABE_GUI_TEST_ALONE").is_some_and(|alone| !alone.is_empty()) {
        return Err("no run is active".to_string());
    }
    let answer = send(command)?;
    match answer.strip_prefix(command::ERROR) {
        Some(error) => Err(error.trim_end().to_string()),
        None => Ok(answer),
    }
}

#[cfg(any(windows, target_os = "linux"))]
use command::send;

#[cfg(not(any(windows, target_os = "linux")))]
fn send(_command: &Command) -> Result<String, String> {
    Err("this platform has no wallpaper backend yet".to_string())
}
