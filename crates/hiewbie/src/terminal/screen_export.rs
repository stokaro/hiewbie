use std::path::Path;

use hiewbie::file::{FileSource, MAX_SCREEN_BYTES, SaveError, ScreenDestination};
#[cfg(unix)]
use hiewbie_core::codepage::cp437;
use hiewbie_core::screen::{MAX_SCREEN_CELLS, encode_body};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Span;
use ratatui::widgets::Paragraph;

use super::field::{Field, History, HistoryMenu, check_paste};
use super::modal_keys::{self, Bar, Binding};
use super::render::{
    PANEL, SELECTED, render_edit_field, render_file_question, row, two_title_dialog,
};
use crate::clipboard::{self, Copied};
use crate::settings::PositionBar;
use crate::settings::cursor::CaretMode;

use super::{
    Help, HelpTopic, KeyCode, KeyEvent, KeyModifiers, escaped_text, unsafe_terminal_character,
};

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

pub(super) fn snapshot(buffer: &Buffer, bar: PositionBar) -> Result<Snapshot, &'static str> {
    let width = usize::from(buffer.area.width);
    let cells = width * usize::from(buffer.area.height);
    if cells == 0 || cells > MAX_SCREEN_CELLS || cells != buffer.content.len() {
        return Err("The current screen is empty or too large to export");
    }

    // The HIEW body excludes the top status row, bottom function keys, and
    // the column of the position bar. A continuation cell contributes a space.
    let columns = match bar {
        PositionBar::Left => 1..width,
        PositionBar::Right => 0..width - 1,
        PositionBar::Percent => 0..width,
    };
    let rows = buffer
        .content
        .chunks_exact(width)
        .skip(1)
        .take(usize::from(buffer.area.height).saturating_sub(2))
        .map(|row| {
            row[columns.clone()]
                .iter()
                .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
        });
    Ok(Snapshot {
        hiew: encode_body(columns.len(), rows),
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
    path: Field<char>,
    history: Option<HistoryMenu>,
    error: Option<String>,
    overwrite: Option<ScreenDestination>,
    pub(super) help: Option<Help>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ScreenKey {
    Continue,
    Cancel,
    Save,
}

#[derive(Clone, Copy)]
enum ScreenCommand {
    Help,
    Format,
}

const HELP_KEY: Binding<ScreenCommand> = Binding::help_key(ScreenCommand::Help);
const FORMAT_KEYS: &[Binding<ScreenCommand>] = &[
    HELP_KEY,
    Binding::new(2, "Format", ScreenCommand::Format)
        .documented("Choose the HIEW body or the full UTF-8 screen"),
];

impl ScreenPrompt {
    pub(super) fn new(snapshot: Snapshot) -> Self {
        Self {
            snapshot,
            format: Format::default(),
            path: Field::default(),
            history: None,
            error: None,
            overwrite: None,
            help: None,
        }
    }

    fn functions(&self) -> &'static [Binding<ScreenCommand>] {
        if self.help.is_some() || self.history.is_some() {
            &[]
        } else if self.overwrite.is_some() {
            &[HELP_KEY]
        } else {
            FORMAT_KEYS
        }
    }

    pub(super) fn key(&mut self, key: KeyEvent, paths: &History<String>) -> ScreenKey {
        let Some(key) = Help::route_key(&mut self.help, key) else {
            return ScreenKey::Continue;
        };
        if self.history.is_some() {
            if let Some(path) = paths.pick(&mut self.history, key) {
                self.path.set(path.chars().collect());
                self.error = None;
            }
            return ScreenKey::Continue;
        }
        if self.overwrite.is_none()
            && (key.code == KeyCode::Esc || super::is_control_char(key, 'c'))
        {
            return ScreenKey::Cancel;
        }
        if let Some(Ok(command)) = modal_keys::action(self.functions(), key) {
            match command {
                ScreenCommand::Help => {
                    let topic = if self.overwrite.is_some() {
                        HelpTopic::ScreenReplace
                    } else {
                        HelpTopic::ScreenExport
                    };
                    self.help = Some(Help::new(topic).with_bindings(self.functions()));
                }
                ScreenCommand::Format => {
                    self.format = match self.format {
                        Format::Hiew => Format::Utf8,
                        Format::Utf8 => Format::Hiew,
                    };
                    self.error = None;
                }
            }
            return ScreenKey::Continue;
        }
        if self.overwrite.is_some() {
            return match super::save::answer(key) {
                Some(true) => ScreenKey::Save,
                Some(false) => {
                    self.overwrite = None;
                    ScreenKey::Continue
                }
                None => ScreenKey::Continue,
            };
        }
        if self.path.edits(key) {
            self.error = None;
            return ScreenKey::Continue;
        }
        if !matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) {
            return ScreenKey::Continue;
        }
        match key.code {
            KeyCode::Enter if self.path.values().is_empty() => return ScreenKey::Cancel,
            KeyCode::Enter => return ScreenKey::Save,
            KeyCode::PageDown if key.modifiers.is_empty() => {
                self.history = paths.menu();
            }
            KeyCode::Char(ch) if !unsafe_terminal_character(ch) => {
                self.error = self
                    .path
                    .type_char(ch, MAX_PATH_BYTES)
                    .err()
                    .map(str::to_owned);
            }
            _ => {}
        }
        ScreenKey::Continue
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.path.caret_mode()
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        (self.help.is_none() && self.history.is_none() && self.overwrite.is_none())
            .then_some(MAX_PATH_BYTES)
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if let Some(limit) = self.paste_limit() {
            self.error = data
                .and_then(|text| {
                    check_paste(text, limit)?;
                    self.path.put_text(text, limit)
                })
                .err()
                .map(str::to_owned);
        }
    }

    pub(super) fn prepare_destination(
        &self,
        source: &FileSource,
    ) -> Result<ScreenDestination, SaveError> {
        let path = self.destination_path();
        if path.is_empty() {
            return Err(SaveError::Unsupported("enter an output file path"));
        }
        ScreenDestination::prepare(source, Path::new(&path))
    }

    pub(super) fn clipboard_destination(&self) -> bool {
        self.path.values() == ['*']
    }

    pub(super) fn copy_snapshot(&self) -> Result<Copied, SaveError> {
        let copied = match self.format {
            // The reference puts OEM text on the Windows clipboard.
            #[cfg(windows)]
            Format::Hiew => {
                hiewbie_windows_input::write_oem_clipboard_text(self.bytes()?)?;
                Copied::Clipboard
            }
            #[cfg(unix)]
            Format::Hiew => {
                // Only the line ends are control characters in the body.
                let text: String = self
                    .bytes()?
                    .iter()
                    .filter(|&&byte| byte != b'\r')
                    .map(|&byte| match byte {
                        0x7f => '⌂',
                        byte => cp437(byte),
                    })
                    .collect();
                clipboard::write(&text)?
            }
            Format::Utf8 => {
                let text = self
                    .snapshot
                    .utf8
                    .as_deref()
                    .map_err(|&message| SaveError::Unsupported(message))?;
                clipboard::write(text)?
            }
        };
        Ok(copied)
    }

    pub(super) fn confirm_destination(&mut self, destination: ScreenDestination) {
        self.overwrite = Some(destination);
    }

    pub(super) fn take_confirmed_destination(&mut self) -> Option<ScreenDestination> {
        self.overwrite.take()
    }

    pub(super) fn destination_path(&self) -> String {
        self.path.text()
    }

    pub(super) fn bytes(&self) -> Result<&[u8], SaveError> {
        self.snapshot
            .bytes(self.format)
            .map_err(SaveError::Unsupported)
    }

    pub(super) fn report_failure(&mut self, error: SaveError) {
        self.error = Some(escaped_text(&error.to_string()));
    }

    pub(super) fn render(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        paths: &History<String>,
        layout: crate::settings::Layout,
    ) {
        let title = match self.format {
            Format::Hiew => " Save screen (HIEW) ",
            Format::Utf8 => " Save full screen (UTF-8) ",
        };
        let body = two_title_dialog(
            frame,
            area,
            68,
            6,
            title.into(),
            ratatui::text::Line::from(" '*' = save to clipboard ").centered(),
        )
        .content;
        if area.height > 0 {
            let bar = row(area, area.height - 1);
            modal_keys::render(frame, bar, self.functions(), Bar::Wide);
        }
        if body.height == 0 || body.width <= 6 {
            return;
        }
        frame.render_widget(Paragraph::new("File: ").style(PANEL), row(body, 0));
        let field = Rect::new(body.x + 6, body.y, body.width - 6, 1);
        let caret = self.paste_limit().map(|_| self.path.caret());
        render_edit_field(frame, field, &self.path.text(), caret, SELECTED, false);
        if let Some(error) = self.error.as_deref().filter(|_| body.height > 1) {
            frame.render_widget(Paragraph::new(error).style(PANEL), row(body, 1));
        }
        if self.overwrite.is_some() {
            let path = self.path.text();
            render_file_question(frame, area, "Replace the existing file", &path, None);
        }
        if let Some(menu) = &self.history {
            paths.render(menu, frame, area, Clone::clone);
        }
        if let Some(help) = &mut self.help {
            help.render(frame, area, layout);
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
        let snapshot = snapshot(&buffer, PositionBar::Left).unwrap();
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
        assert!(snapshot(&Buffer::empty(Rect::ZERO), PositionBar::Left).is_err());
        let oversized = Buffer::empty(Rect::new(0, 0, 1024, 257));
        assert!(snapshot(&oversized, PositionBar::Left).is_err());
    }
}
