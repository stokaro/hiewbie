//! The offer to move back an original that an interrupted F9 save set aside.
//!
//! When the fallback publication stops before it links the saved file, the
//! file argument names an empty path and the original is in the save's
//! private reservation. Opening that path shows this offer before the editor
//! starts. HIEW has no interrupted-save recovery, so the window uses the
//! surface, wording and keys of the save notices.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hiewbie::file::{FileSource, Recovery};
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

pub(crate) struct RestoreOffer<'a> {
    pub(crate) path: &'a Path,
    /// `.hiewbie-reserve-*/original` beside the path.
    pub(crate) reserved: PathBuf,
    pub(crate) startup: FileStartup,
}

fn lines(offer: &RestoreOffer<'_>) -> Vec<Line<'static>> {
    let name = offer
        .path
        .file_name()
        .unwrap_or(offer.path.as_os_str())
        .to_string_lossy();
    // The reservation is beside the file. Its name and `original` say where.
    let mut reserved = offer.reserved.iter().rev().take(2).collect::<Vec<_>>();
    reserved.reverse();
    let reserved = reserved.into_iter().collect::<PathBuf>();
    vec![
        Line::raw(format!("{} is missing.", escaped_text(&name))),
        Line::raw("An interrupted save left the original file in"),
        Line::raw(escaped_text(&reserved.to_string_lossy())),
        Line::raw("Y moves it back | Esc cancels"),
    ]
}

pub(super) fn render(frame: &mut Frame<'_>, offer: &RestoreOffer<'_>) {
    let area = frame.area();
    frame.render_widget(Block::default().style(BASE), area);
    if area.height == 0 {
        return;
    }
    render_full_function_bar(frame, row(area, area.height - 1), &[""; 12], &[]);
    render_write_notice(frame, area, " Recovery ", lines(offer));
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
    guard.set_input_caret(false)?;
    loop {
        terminal.draw(|frame| render(frame, offer))?;
        let InputEvent::Terminal(Event::Key(key)) = guard.wait_for_input()? else {
            continue;
        };
        match choice(key) {
            Some(true) => break,
            Some(false) => {
                return Err(refusal(format!(
                    "cannot open {}: the path is empty. The original file is still in {}. Run hiewbie --recovery FILE",
                    offer.path.display(),
                    offer.reserved.display()
                )));
            }
            None => {}
        }
    }
    Recovery::open(offer.path)
        .and_then(|recovery| recovery.restore_original())
        .map_err(|error| refusal(format!("cannot move the original back: {error}")))?;
    FileSource::open(offer.path).map_err(|error| {
        refusal(format!(
            "the original is back at {}, but it cannot be opened: {error}",
            offer.path.display()
        ))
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
