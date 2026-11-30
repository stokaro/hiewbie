use std::path::Path;

use hiewbie::file::{FileSource, MAX_SCREEN_BYTES, SaveError, ScreenDestination};
use hiewbie_core::screen::{MAX_SCREEN_CELLS, encode_body};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Span;
use ratatui::widgets::Paragraph;

use super::modal_keys::{self, Bar, Binding};
use super::render::{PANEL, dialog_surface, render_input_field, row};
use super::{KeyCode, KeyEvent, KeyModifiers, escaped_text};

const MAX_PATH_BYTES: usize = 4096;

pub(super) struct Snapshot {
    hiew: Result<Vec<u8>, &'static str>,
    utf8: Result<String, &'static str>,
}

impl Snapshot {
    pub(super) fn bytes(&self, format: Format) -> Result<&[u8], &'static str> {
        match format {
            Format::Hiew => self.hiew.as_deref().map_err(|message| *message),
            Format::Utf8 => self
                .utf8
                .as_ref()
                .map(|text| text.as_bytes())
                .map_err(|message| *message),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) enum Format {
    #[default]
    Hiew,
    Utf8,
}

pub(super) fn snapshot(buffer: &Buffer) -> Result<Snapshot, &'static str> {
    let width = usize::from(buffer.area.width);
    let cells = width * usize::from(buffer.area.height);
    if cells == 0 || cells > MAX_SCREEN_CELLS || cells != buffer.content.len() {
        return Err("The current screen is empty or too large to export");
    }

    // The HIEW body excludes the top status row, bottom function keys,
    // and left scrollbar. A continuation cell contributes a space.
    let rows = buffer
        .content
        .chunks_exact(width)
        .skip(1)
        .take(usize::from(buffer.area.height).saturating_sub(2))
        .map(|row| {
            row[1..]
                .iter()
                .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
        });
    Ok(Snapshot {
        hiew: encode_body(width - 1, rows),
        utf8: snapshot_utf8(buffer),
    })
}

fn snapshot_utf8(buffer: &Buffer) -> Result<String, &'static str> {
    let width = usize::from(buffer.area.width);
    let mut output = String::with_capacity(buffer.content.len() + usize::from(buffer.area.height));
    for row in buffer.content.chunks_exact(width) {
        let mut column = 0;
        while column < width {
            let symbol = row[column].symbol();
            if symbol.is_empty() {
                output.push(' ');
                column += 1;
                continue;
            }
            if symbol.len() > MAX_SCREEN_BYTES.saturating_sub(output.len()) {
                return Err("The UTF-8 screen output is too large");
            }
            for ch in symbol.chars() {
                output.push(if ch.is_control() { '\u{fffd}' } else { ch });
                if output.len() >= MAX_SCREEN_BYTES {
                    return Err("The UTF-8 screen output is too large");
                }
            }
            // Ratatui keeps wide glyphs in their leading cell.
            column += Span::raw(symbol).width().max(1);
        }
        if output.len() >= MAX_SCREEN_BYTES {
            return Err("The UTF-8 screen output is too large");
        }
        output.push('\n');
    }
    Ok(output)
}

pub(super) struct ScreenPrompt {
    snapshot: Snapshot,
    format: Format,
    path: String,
    error: Option<String>,
    overwrite: Option<ScreenDestination>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ScreenKey {
    Continue,
    Cancel,
    Save,
}

const FORMAT_KEYS: &[Binding<()>] = &[Binding::new(2, "Format", ())];

impl ScreenPrompt {
    pub(super) fn new(snapshot: Snapshot) -> Self {
        Self {
            snapshot,
            format: Format::default(),
            path: String::new(),
            error: None,
            overwrite: None,
        }
    }

    fn functions(&self) -> &'static [Binding<()>] {
        if self.overwrite.is_none() {
            FORMAT_KEYS
        } else {
            &[]
        }
    }

    pub(super) fn key(&mut self, key: KeyEvent) -> ScreenKey {
        if key.code == KeyCode::Esc || super::is_control_char(key, 'c') {
            return ScreenKey::Cancel;
        }
        if !matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) {
            return ScreenKey::Continue;
        }
        if self.overwrite.is_some() {
            match key.code {
                KeyCode::Char('y' | 'Y') => return ScreenKey::Save,
                KeyCode::Char('n' | 'N') => self.overwrite = None,
                _ => {}
            }
            return ScreenKey::Continue;
        }
        match key.code {
            KeyCode::Enter if self.path.is_empty() => return ScreenKey::Cancel,
            KeyCode::Enter => return ScreenKey::Save,
            _ if modal_keys::action(self.functions(), key).is_some() => {
                self.format = match self.format {
                    Format::Hiew => Format::Utf8,
                    Format::Utf8 => Format::Hiew,
                };
                self.error = None;
            }
            KeyCode::Backspace => {
                self.path.pop();
                self.error = None;
            }
            KeyCode::Char(ch)
                if !ch.is_control() && self.path.len() + ch.len_utf8() <= MAX_PATH_BYTES =>
            {
                self.path.push(ch);
                self.error = None;
            }
            _ => {}
        }
        ScreenKey::Continue
    }

    pub(super) fn reject_paste(&mut self) {
        self.error = Some("Paste rejected. Type the path or press Esc.".into());
    }

    pub(super) fn save(&mut self, source: &FileSource) -> Result<bool, SaveError> {
        let bytes = self
            .snapshot
            .bytes(self.format)
            .map_err(SaveError::Unsupported)?;
        if let Some(confirmed) = self.overwrite.take() {
            confirmed.write(bytes, true)?;
            return Ok(true);
        }
        if self.path.is_empty() {
            return Err(SaveError::Unsupported("enter an output file path"));
        }
        if self.path == "*" {
            return Err(SaveError::Unsupported("Clipboard export is unavailable"));
        }
        let destination = ScreenDestination::prepare(source, Path::new(&self.path))?;
        if destination.requires_confirmation() {
            self.overwrite = Some(destination);
            return Ok(false);
        }
        destination.write(bytes, false)?;
        Ok(true)
    }

    pub(super) fn report_failure(&mut self, error: SaveError) {
        self.error = Some(escaped_text(&error.to_string()));
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let title = match self.format {
            Format::Hiew => " Save screen (HIEW) ",
            Format::Utf8 => " Save full screen (UTF-8) ",
        };
        let body = dialog_surface(frame, area, 68, 7, title, PANEL);
        if area.height > 0 {
            let bar = row(area, area.height - 1);
            modal_keys::render(frame, bar, self.functions(), Bar::Wide);
        }
        if body.height == 0 || body.width <= 6 {
            return;
        }
        frame.render_widget(Paragraph::new("File: ").style(PANEL), row(body, 0));
        let field = Rect::new(body.x + 6, body.y, body.width - 6, 1);
        render_input_field(frame, field, &self.path, true);
        if body.height > 1 {
            let message = if self.overwrite.is_some() {
                "File exists. Y replaces it / N edits the path / Esc cancels"
            } else {
                self.error
                    .as_deref()
                    .unwrap_or("Enter saves / F2 changes format / Esc cancels")
            };
            frame.render_widget(Paragraph::new(message).style(PANEL), row(body, 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Style;

    #[test]
    fn snapshot_projects_only_the_fixed_hiew_body() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 8, 4));
        for (row, text) in ["title", "↑⌂é♦界#", "░r═☺z", "F1 Help"]
            .into_iter()
            .enumerate()
        {
            buffer.set_string(0, row as u16, text, Style::default());
        }
        let snapshot = snapshot(&buffer).unwrap();
        assert_eq!(
            snapshot.bytes(Format::Hiew).unwrap(),
            b"\x7f\x82   # \r\nr\xcd z   \r\n"
        );
        assert_eq!(
            snapshot.bytes(Format::Utf8).unwrap(),
            "title   \n↑⌂é♦界# \n░r═☺z   \nF1 Help \n".as_bytes()
        );
    }

    #[test]
    fn snapshot_keeps_padding_and_wide_characters_without_terminal_controls() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 8, 2));
        buffer.set_string(0, 0, "═é界Z", Style::default());
        buffer[(0, 1)].set_symbol("\u{1b}");
        buffer[(1, 1)].set_symbol("e\u{0301}");
        assert_eq!(
            snapshot_utf8(&buffer).unwrap(),
            "═é界Z   \n�e\u{0301}      \n"
        );
        assert!(snapshot(&Buffer::empty(Rect::ZERO)).is_err());
        let oversized = Buffer::empty(Rect::new(0, 0, 1024, 257));
        assert!(snapshot(&oversized).is_err());
    }
}
