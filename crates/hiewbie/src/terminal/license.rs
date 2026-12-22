//! Hiewbie's own information panel. HIEW 8.63 shows its license panel at
//! 8,9 62×10 only while Ctrl and Alt are held, in every state, and blanks the
//! footer. With a marked block it adds the block's range and length, and the
//! frame grows to 7,9 62×12 (FK-56). The rows here describe hiewbie; none
//! repeat HIEW's text.

use hiewbie_core::ByteSource;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::key_hints::LicenseReturn;
use super::render::{PANEL, information_surface, render_full_function_bar, row};
use super::{Dialog, Ui};

/// The held chord that shows the panel.
pub(super) const CHORD: KeyModifiers = KeyModifiers::CONTROL.union(KeyModifiers::ALT);

/// HIEW 8.63 shows the panel for Ctrl and Alt with or without Shift (#1181).
pub(super) fn holds_panel(held: KeyModifiers) -> bool {
    held.difference(KeyModifiers::SHIFT) == CHORD
}

/// The panel's surface; its double frame is 62×10, or 62×12 with a block.
const WIDTH: u16 = 66;
const HEIGHT: u16 = 12;
const BLOCK_ROWS: u16 = 2;
const LABEL: usize = 8;

impl<S: ByteSource> Ui<S> {
    /// Ctrl and Alt are both down on a terminal that reports their release.
    pub(super) fn license_chord_held(&self) -> bool {
        holds_panel(self.held_modifiers)
    }

    pub(super) fn license_panel_visible(&self) -> bool {
        self.license_chord_held() && !self.license_hidden
    }

    /// While the chord is held, HIEW reads keys for the panel alone: I hides
    /// it until the next key, F2 and the other keys leave it shown.
    pub(super) fn license_key(&mut self, key: KeyEvent) -> bool {
        if !self.license_chord_held() || !key.modifiers.contains(CHORD) {
            return false;
        }
        self.license_hidden = matches!(key.code, KeyCode::Char('i' | 'I'));
        true
    }

    /// The held panel and the F1 → I fallback hide the caret.
    pub(super) fn license_hides_caret(&self) -> bool {
        self.license_panel_visible() || matches!(self.dialog, Some(super::Dialog::License(_)))
    }

    /// The panel for the modifiers `held` with it, or for a command.
    pub(super) fn render_license_panel(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        held: KeyModifiers,
    ) {
        if area.height == 0 {
            return;
        }
        let screen_ruler = match &self.dialog {
            Some(Dialog::License(LicenseReturn::View { screen_ruler })) => *screen_ruler,
            // HIEW 8.81 counts from the screen edge with Shift.
            _ => self.later_keys && held.contains(KeyModifiers::SHIFT),
        };
        self.render_text_ruler(frame, screen_ruler);
        render_full_function_bar(frame, row(area, area.height - 1), &[""; 12], &[]);
        let title = Line::from(concat!(" hiewbie ", env!("CARGO_PKG_VERSION"), " ")).centered();
        let block = self
            .editor
            .block_selection()
            .map(|block| block.range)
            .filter(|range| range.len > 0);
        let height = if block.is_some() {
            HEIGHT + BLOCK_ROWS
        } else {
            HEIGHT
        };
        let content = information_surface(frame, area, WIDTH, height, title);
        if content.width < 2 || content.height == 0 {
            return;
        }
        let size = self.editor.document().len();
        let mut rows = vec![
            ("File", self.label.clone()),
            ("Size", format!("{size} bytes ({size:X}h)")),
        ];
        // HIEW 8.63 names the first and last offset and the length (FK-56).
        if let Some(range) = block {
            let last = range.offset.get().saturating_add(range.len - 1);
            let length = range.len;
            rows.push(("Block", format!("{:08X}-{last:08X}", range.offset.get())));
            rows.push(("Length", format!("{length} bytes ({length:X}h)")));
        }
        rows.extend([
            ("Version", env!("CARGO_PKG_VERSION").to_owned()),
            (
                "License",
                concat!(env!("CARGO_PKG_LICENSE"), "; see the LICENSE file").to_owned(),
            ),
            ("Project", env!("CARGO_PKG_REPOSITORY").to_owned()),
            (
                "System",
                format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            ),
        ]);
        let text = Rect::new(content.x + 1, content.y, content.width - 1, content.height);
        let room = usize::from(text.width).saturating_sub(LABEL + 2);
        for (index, (label, value)) in rows.into_iter().enumerate().take(usize::from(text.height)) {
            let line = format!(
                "{label:>width$}: {}",
                fit_tail(&value, room),
                width = LABEL - 1
            );
            frame.render_widget(Paragraph::new(line).style(PANEL), row(text, index as u16));
        }
        // The bottom border carries a caption like the top one.
        let caption = Line::from(" Copyright (c) 2026 Stokaro ").centered();
        frame.render_widget(
            Paragraph::new(caption).style(PANEL),
            Rect::new(content.x, content.bottom(), content.width, 1),
        );
    }
}

/// Keep the end of a long value, such as the file name of a deep path.
fn fit_tail(value: &str, room: usize) -> String {
    let count = value.chars().count();
    if count <= room {
        return value.to_owned();
    }
    let keep = room.saturating_sub(1);
    let tail: String = value.chars().skip(count - keep).collect();
    format!("…{tail}")
}

#[cfg(test)]
mod tests {
    use super::fit_tail;

    #[test]
    fn long_values_keep_their_end() {
        assert_eq!(fit_tail("abc", 3), "abc");
        assert_eq!(fit_tail("/very/long/name.bin", 9), "…name.bin");
        assert_eq!(fit_tail("abc", 0), "…");
    }
}
