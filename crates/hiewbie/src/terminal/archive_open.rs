//! Follow a path into an archive while the terminal stays responsive, and ask
//! for a password when an archive needs one.
//!
//! HIEW opens an archive as any other file, so it has no such prompt. The
//! window is the one that HIEW uses for a file name.

use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use hiewbie::archive::{Error, Opened, Opening, Purpose, leads_nowhere};
use hiewbie::file::FileSource;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Margin, Rect};
use ratatui::text::Line;
use ratatui::{Frame, Terminal};

use super::backend::EditorBackend;
use super::field::TextField;
use super::help::{Help, HelpTopic};
use super::input::InputEvent;
use super::lifecycle::TerminalGuard;
use super::modal_keys::{self, Bar, Binding};
use super::render::{render_full_function_bar, row, titled_file_prompt_surface};
use super::save::cancels_worker;
use super::{clipboard, escaped_native_name, escaped_text, is_control_char};

/// Most archives open before a window about it could be read.
const QUIET: Duration = Duration::from_millis(150);
const POLL: Duration = Duration::from_millis(16);

pub(super) enum Followed {
    Opened(Opened),
    /// The user pressed Esc in the password window or during the work.
    Canceled,
    /// The message for the user, with the characters of the file escaped.
    Failed(String),
}

/// Follow `opening` to its end over the screen that `background` draws.
pub(super) fn follow(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    opening: &mut Opening,
    mut background: impl FnMut(&mut Frame<'_>),
) -> io::Result<Followed> {
    guard.set_input_caret(None)?;
    let mut last = String::new();
    loop {
        let mut prompt = match run(terminal, guard, opening, &mut background)? {
            Ok(opened) => return Ok(Followed::Opened(opened)),
            Err(Error::Canceled) => return Ok(Followed::Canceled),
            Err(Error::PasswordRequired) => Prompt::new(&opening.archive_path()),
            Err(Error::WrongPassword) => Prompt::again(&opening.archive_path(), &last),
            Err(error) => {
                let archive = opening.archive_path();
                let name = archive.file_name().unwrap_or(archive.as_os_str());
                return Ok(Followed::Failed(format!(
                    "{}: {}",
                    escaped_native_name(name),
                    escaped_text(&error.to_string())
                )));
            }
        };
        let Some(password) = prompt.ask(terminal, guard, &mut background)? else {
            return Ok(Followed::Canceled);
        };
        last.clone_from(&password);
        opening.set_password(password);
    }
}

/// The bytes of the member at `path`, when no file of the host has the path.
/// `None` leaves the path to the ordinary open.
pub(super) fn member(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    path: &Path,
    background: impl FnMut(&mut Frame<'_>),
) -> io::Result<Option<Result<FileSource, String>>> {
    if !path.metadata().is_err_and(|error| leads_nowhere(&error)) {
        return Ok(None);
    }
    let Some(mut opening) = Opening::inside(path, Purpose::Bytes) else {
        return Ok(None);
    };
    Ok(Some(
        match follow(terminal, guard, &mut opening, background)? {
            Followed::Opened(Opened::Member(source)) => Ok(*source),
            Followed::Opened(Opened::File(_) | Opened::Folder(_)) => {
                Err("This is a folder of an archive".into())
            }
            Followed::Canceled => Err("The archive was not opened".into()),
            Followed::Failed(message) => Err(message),
        },
    ))
}

/// Run one step. Input stays unread while the work is quick, so that keys
/// typed ahead reach the next screen.
fn run(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    opening: &mut Opening,
    background: &mut impl FnMut(&mut Frame<'_>),
) -> io::Result<Result<Opened, Error>> {
    let canceled = AtomicBool::new(false);
    let (done, finished) = mpsc::channel();
    thread::scope(|scope| {
        let worker = thread::Builder::new()
            .name("hiewbie-archive".into())
            .spawn_scoped(scope, || {
                let result = opening.run(&canceled);
                // The receiver lives until the scope ends.
                let _ = done.send(());
                result
            })?;
        let shown = if finished.recv_timeout(QUIET) == Err(mpsc::RecvTimeoutError::Timeout) {
            wait(terminal, guard, &canceled, background, || {
                !worker.is_finished()
            })
        } else {
            Ok(())
        };
        if shown.is_err() {
            canceled.store(true, Ordering::Relaxed);
        }
        let result = worker
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        shown.map(|()| {
            if canceled.load(Ordering::Relaxed) {
                Err(Error::Canceled)
            } else {
                result
            }
        })
    })
}

fn wait(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    canceled: &AtomicBool,
    background: &mut impl FnMut(&mut Frame<'_>),
    works: impl Fn() -> bool,
) -> io::Result<()> {
    let resumed = std::cell::Cell::new(false);
    let mut stale = true;
    while works() {
        if std::mem::take(&mut stale) {
            super::redraw_after_worker_resume(terminal, &resumed)?;
            let stops = canceled.load(Ordering::Relaxed);
            terminal.draw(|frame| {
                background(frame);
                render_progress(frame, stops);
            })?;
        }
        match guard.poll_worker_input(POLL, &resumed)? {
            Some(InputEvent::Terminal(Event::Key(key))) if cancels_worker(key) => {
                canceled.store(true, Ordering::Relaxed);
                stale = true;
            }
            Some(InputEvent::Terminal(Event::Resize(_, _))) => stale = true,
            _ => {}
        }
    }
    super::redraw_after_worker_resume(terminal, &resumed)
}

fn render_progress(frame: &mut Frame<'_>, canceled: bool) {
    let area = frame.area();
    if area.is_empty() {
        return;
    }
    let lines: &[&str] = if canceled {
        &["Canceling", "Waiting for pending file I/O"]
    } else {
        &["Reading the archive"]
    };
    render_full_function_bar(frame, row(area, area.height - 1), &[""; 12], &[]);
    super::render::render_progress(
        frame,
        area,
        lines.iter().copied().map(Line::raw).collect(),
        !canceled,
    );
}

#[derive(Clone, Copy)]
enum PromptKey {
    Help,
    Show,
}

/// The password window. The password goes to no history, file or log.
struct Prompt {
    field: TextField,
    archive: String,
    error: Option<&'static str>,
    /// The field shows the password itself until the window closes.
    shown: bool,
    help: Option<Help>,
}

enum Answer {
    Pending,
    Cancel,
    Password(String),
}

impl Prompt {
    fn new(archive: &Path) -> Self {
        Self {
            field: TextField::password(""),
            archive: escaped_native_name(archive.file_name().unwrap_or(archive.as_os_str())),
            error: None,
            shown: false,
            help: None,
        }
    }

    /// Ask again with the wrong password in the field, so that it can be
    /// corrected.
    fn again(archive: &Path, wrong: &str) -> Self {
        Self {
            field: TextField::password(wrong),
            error: Some("The password is wrong"),
            ..Self::new(archive)
        }
    }

    fn keys(&self) -> [Binding<PromptKey>; 2] {
        [
            Binding::help_key(PromptKey::Help),
            Binding::new(2, if self.shown { "Hide" } else { "Show" }, PromptKey::Show),
        ]
    }

    fn ask(
        &mut self,
        terminal: &mut Terminal<EditorBackend<impl Write>>,
        guard: &mut TerminalGuard,
        background: &mut impl FnMut(&mut Frame<'_>),
    ) -> io::Result<Option<String>> {
        let answer = loop {
            let caret = self.help.is_none().then(|| self.field.caret_mode());
            guard.set_input_caret(caret)?;
            terminal.draw(|frame| {
                background(frame);
                self.render(frame);
            })?;
            match guard.wait_for_input()? {
                InputEvent::Terminal(Event::Key(key)) => match self.key(key) {
                    Answer::Pending => {}
                    Answer::Cancel => break None,
                    Answer::Password(password) => break Some(password),
                },
                InputEvent::Terminal(Event::Paste(text)) => self.paste(Ok(&text)),
                #[cfg(windows)]
                InputEvent::PasteRejected(error) => self.paste(Err(error)),
                #[cfg(unix)]
                InputEvent::Resumed => super::redraw_terminal(terminal)?,
                _ => {}
            }
        };
        guard.set_input_caret(None)?;
        Ok(answer)
    }

    fn paste(&mut self, text: Result<&str, &'static str>) {
        if self.help.is_none() {
            self.error = self.field.paste(text).err();
        }
    }

    fn key(&mut self, key: KeyEvent) -> Answer {
        if key.kind == KeyEventKind::Release {
            return Answer::Pending;
        }
        let Some(key) = Help::route_key(&mut self.help, key) else {
            return Answer::Pending;
        };
        if is_control_char(key, 'c')
            || (key.code, key.modifiers) == (KeyCode::Esc, KeyModifiers::NONE)
        {
            return Answer::Cancel;
        }
        if let Some(Ok(action)) = modal_keys::action(&self.keys(), key) {
            match action {
                PromptKey::Help => self.help = Some(Help::new(HelpTopic::ArchivePassword)),
                PromptKey::Show => self.shown = !self.shown,
            }
        } else if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
            if self.field.is_empty() {
                self.error = Some("Enter the password");
            } else {
                return Answer::Password(self.field.text());
            }
        } else if let Some(text) =
            clipboard::request(key, Some(self.field.limit()), clipboard::read)
        {
            self.paste(text.as_deref().map_err(|&error| error));
        } else {
            match self.field.edit(key) {
                Ok(true) => self.error = None,
                Ok(false) => {}
                Err(error) => self.error = Some(error),
            }
        }
        Answer::Pending
    }

    fn render(&mut self, frame: &mut Frame<'_>) {
        let area = frame.area();
        if area.is_empty() {
            return;
        }
        let bar = Rect::new(area.x, area.bottom() - 1, area.width, 1);
        let surface = titled_file_prompt_surface(
            frame,
            area,
            70,
            Line::raw(" Password ").centered(),
            Line::raw(self.error.unwrap_or(&self.archive)).centered(),
        );
        let body = surface.content.inner(Margin::new(1, 0));
        if !body.is_empty() {
            self.field
                .render_password(frame, body, self.help.is_none(), self.shown);
        }
        if let Some(help) = &mut self.help {
            render_full_function_bar(frame, bar, &[""; 12], &[]);
            help.render(frame, area, crate::settings::Layout::default());
        } else {
            modal_keys::render(frame, bar, &self.keys(), Bar::Wide);
        }
    }
}

#[cfg(test)]
#[path = "archive_open_tests.rs"]
mod tests;
