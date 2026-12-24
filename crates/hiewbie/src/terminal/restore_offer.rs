//! The offer to move back an original that an interrupted F9 save set aside.
//!
//! When the fallback publication stops before it links the saved file, the
//! path is empty and the original is in the save's private reservation.
//! Opening that path from the command line shows this offer before the editor
//! starts. Opening it from Files or History shows it over the list. HIEW has
//! no interrupted-save recovery, so the window uses the surface, wording and
//! keys of the save notices.

#[cfg(all(test, unix))]
pub(super) mod fixture;

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hiewbie::file::{FileSource, Recovery, SaveError};
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::text::Line;
use ratatui::widgets::Block;
use ratatui::{Frame, Terminal};

use super::backend::EditorBackend;
use super::input::InputEvent;
use super::lifecycle::TerminalGuard;
use super::render::{BASE, render_full_function_bar, render_write_notice, row};
use super::save::confirms_with_y;
use super::{StartupRefusal, escaped_text, is_control_char};
use crate::startup::FileStartup;

/// Shown in the message line of the editor once the original is back.
pub(super) const RESTORED_NOTICE: &str = "Original file moved back. Run hiewbie --recovery FILE.";

/// The file named on the command line, whose original is reserved.
pub(crate) struct RestoreOffer<'a> {
    pub(crate) path: &'a Path,
    /// `.hiewbie-reserve-*/original` beside the path.
    pub(crate) reserved: PathBuf,
    pub(crate) startup: FileStartup,
}

/// A path opened from Files or History that is empty because an
/// interrupted save reserved its original.
#[derive(Debug)]
pub(super) struct ReservedPath {
    path: PathBuf,
    /// `.hiewbie-reserve-*/original` beside the path.
    reserved: PathBuf,
}

impl ReservedPath {
    /// The reservation behind a failed open, if recovery can move it back.
    /// A reservation that recovery refuses gives `None`, and the caller
    /// reports the open error, as on the command line.
    pub(super) fn after_open_error(path: &Path, error: &io::Error) -> Option<Self> {
        if error.kind() != io::ErrorKind::NotFound {
            return None;
        }
        let reserved = crate::recovery_output::restorable_original(path)?;
        Some(Self {
            path: path.to_path_buf(),
            reserved: reserved.path,
        })
    }

    /// Draw the window over what `frame` already holds.
    pub(super) fn render(&self, frame: &mut Frame<'_>) {
        render_window(frame, &self.path, &self.reserved);
    }

    /// The message when the original stays where it is.
    pub(super) fn kept(&self) -> String {
        format!(
            "{} is missing. The original file is still in {}. Run hiewbie --recovery FILE.",
            file_name(&self.path),
            escaped_text(&short(&self.reserved).to_string_lossy())
        )
    }

    /// Ask over the screen that `background` draws. `true` means Y.
    pub(super) fn ask(
        &self,
        terminal: &mut Terminal<EditorBackend<impl Write>>,
        guard: &mut TerminalGuard,
        mut background: impl FnMut(&mut Frame<'_>),
    ) -> io::Result<bool> {
        wait_for_choice(terminal, guard, |frame| {
            background(frame);
            self.render(frame);
        })
    }

    /// Move the original back and open it. On error the message says what
    /// stopped it.
    pub(super) fn restore(&self) -> Result<FileSource, String> {
        restore(&self.path).map_err(|error| {
            escaped_text(&match error {
                RestoreError::Move(error) => format!("Cannot move the original back. {error}"),
                RestoreError::Open(error) => format!(
                    "The original is back at {}, but it cannot be opened. {error}",
                    self.path.display()
                ),
            })
        })
    }
}

enum RestoreError {
    Move(SaveError),
    Open(io::Error),
}

fn restore(path: &Path) -> Result<FileSource, RestoreError> {
    Recovery::open(path)
        .and_then(|recovery| recovery.restore_original())
        .map_err(RestoreError::Move)?;
    FileSource::open(path).map_err(RestoreError::Open)
}

fn file_name(path: &Path) -> String {
    escaped_text(
        &path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy(),
    )
}

/// The reservation is beside the file. Its name and `original` say where.
fn short(reserved: &Path) -> PathBuf {
    let mut names = reserved.iter().rev().take(2).collect::<Vec<_>>();
    names.reverse();
    names.into_iter().collect()
}

fn lines(path: &Path, reserved: &Path) -> Vec<Line<'static>> {
    vec![
        Line::raw(format!("{} is missing.", file_name(path))),
        Line::raw("An interrupted save left the original file in"),
        Line::raw(escaped_text(&short(reserved).to_string_lossy())),
        Line::raw("Y moves it back | Esc cancels"),
    ]
}

/// The window and a blank function bar, over whatever `frame` holds.
fn render_window(frame: &mut Frame<'_>, path: &Path, reserved: &Path) {
    let area = frame.area();
    if area.height == 0 {
        return;
    }
    render_full_function_bar(frame, row(area, area.height - 1), &[""; 12], &[]);
    render_write_notice(frame, area, " Recovery ", lines(path, reserved));
}

pub(super) fn render(frame: &mut Frame<'_>, offer: &RestoreOffer<'_>) {
    frame.render_widget(Block::default().style(BASE), frame.area());
    render_window(frame, offer.path, &offer.reserved);
}

/// `Some(true)` moves the original back and `Some(false)` leaves it.
pub(super) fn choice(key: KeyEvent) -> Option<bool> {
    if confirms_with_y(key) {
        return Some(true);
    }
    let declined = key.code == KeyCode::Esc
        || is_control_char(key, 'c')
        || matches!(key.code, KeyCode::Char('n' | 'N'))
            && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT);
    (key.kind == KeyEventKind::Press && declined).then_some(false)
}

fn wait_for_choice(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    mut draw: impl FnMut(&mut Frame<'_>),
) -> io::Result<bool> {
    guard.set_input_caret(None)?;
    loop {
        guard.draw(terminal, &mut draw)?;
        match guard.wait_for_input()? {
            InputEvent::Terminal(Event::Key(key)) => {
                if let Some(answer) = choice(key) {
                    return Ok(answer);
                }
            }
            #[cfg(unix)]
            InputEvent::Resumed => super::redraw_terminal(terminal)?,
            _ => {}
        }
    }
}

fn refusal(message: String) -> io::Error {
    io::Error::other(StartupRefusal(message))
}

/// Ask, and on Y move the original back and open it. Declining ends the
/// session because there is no file to open.
pub(super) fn ask(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    offer: &RestoreOffer<'_>,
) -> io::Result<FileSource> {
    if !wait_for_choice(terminal, guard, |frame| render(frame, offer))? {
        return Err(refusal(format!(
            "cannot open {}: the path is empty. The original file is still in {}. Run hiewbie --recovery FILE",
            offer.path.display(),
            offer.reserved.display()
        )));
    }
    restore(offer.path).map_err(|error| match error {
        RestoreError::Move(error) => refusal(format!("cannot move the original back: {error}")),
        RestoreError::Open(error) => refusal(format!(
            "the original is back at {}, but it cannot be opened: {error}",
            offer.path.display()
        )),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;

    fn offer(path: &Path) -> RestoreOffer<'_> {
        RestoreOffer {
            path,
            reserved: path
                .with_file_name(".hiewbie-reserve-Ab12Cd")
                .join("original"),
            startup: FileStartup::default(),
        }
    }

    fn screen(width: u16, height: u16, offer: &RestoreOffer<'_>) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let frame = terminal.draw(|frame| render(frame, offer)).unwrap();
        frame
            .buffer
            .content
            .chunks(usize::from(width))
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect()
    }

    #[test]
    fn the_offer_names_the_file_and_its_reservation_at_80_by_25() {
        let path = Path::new("/work/source.bin");
        let rows = screen(80, 25, &offer(path));
        let text = rows.join("\n");
        for expected in [
            "Recovery",
            "source.bin is missing.",
            "An interrupted save left the original file in",
            ".hiewbie-reserve-Ab12Cd",
            "Y moves it back | Esc cancels",
        ] {
            assert!(text.contains(expected), "{expected}:\n{text}");
        }
        // The function bar keeps its numbered slots under the window.
        assert!(rows[24].starts_with(" 1"), "{}", rows[24]);
        if std::env::var_os("HIEWBIE_PRINT_RESTORE_OFFER").is_some() {
            println!("{text}");
        }
    }

    #[test]
    fn an_untrusted_file_name_is_escaped_and_clipped_to_the_window() {
        let path =
            Path::new("/work/a\u{1b}[31mname-that-is-far-too-long-for-the-recovery-window.bin");
        let rows = screen(80, 25, &offer(path));
        let text = rows.join("\n");
        assert!(!text.contains('\u{1b}'));
        assert!(text.contains("Y moves it back | Esc cancels"));
        let reserved = ReservedPath {
            path: path.to_path_buf(),
            reserved: offer(path).reserved,
        };
        assert!(!reserved.kept().contains('\u{1b}'));
    }

    #[test]
    fn declining_names_the_reservation_beside_the_file() {
        let directory = Path::new("work").join(".hiewbie-reserve-Ab12Cd");
        let reserved = ReservedPath {
            path: Path::new("work").join("source.bin"),
            reserved: directory.join("original"),
        };
        // The reservation keeps the platform's separator.
        let short = Path::new(".hiewbie-reserve-Ab12Cd").join("original");
        assert_eq!(
            reserved.kept(),
            format!(
                "source.bin is missing. The original file is still in {}. \
                 Run hiewbie --recovery FILE.",
                short.display()
            )
        );
    }

    #[test]
    fn y_moves_the_original_back_and_esc_n_or_ctrl_c_leave_it() {
        let key = |code, modifiers| KeyEvent::new(code, modifiers);
        assert_eq!(
            choice(key(KeyCode::Char('y'), KeyModifiers::NONE)),
            Some(true)
        );
        assert_eq!(
            choice(key(KeyCode::Char('Y'), KeyModifiers::SHIFT)),
            Some(true)
        );
        for declined in [
            key(KeyCode::Esc, KeyModifiers::NONE),
            key(KeyCode::Char('n'), KeyModifiers::NONE),
            key(KeyCode::Char('c'), KeyModifiers::CONTROL),
        ] {
            assert_eq!(choice(declined), Some(false), "{declined:?}");
        }
        for ignored in [
            key(KeyCode::Enter, KeyModifiers::NONE),
            key(KeyCode::Char('y'), KeyModifiers::ALT),
            key(KeyCode::F(9), KeyModifiers::NONE),
        ] {
            assert_eq!(choice(ignored), None, "{ignored:?}");
        }
        let mut release = key(KeyCode::Esc, KeyModifiers::NONE);
        release.kind = KeyEventKind::Release;
        assert_eq!(choice(release), None);
    }
}
