use std::path::Path;

use hiewbie::file::{FileSource, MAX_SCREEN_BYTES, SaveError, ScreenDestination};
#[cfg(unix)]
use hiewbie_core::codepage::cp437;
use hiewbie_core::screen::{MAX_SCREEN_CELLS, encode_body};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};
use ratatui::text::Span;
use ratatui::widgets::{Clear, Paragraph};

use super::field::{Field, History, HistoryMenu, check_paste};
use super::modal_keys::{self, Bar, Binding};
use super::render::{
    MARK, PANEL, SELECTED, render_edit_field, render_file_question, row, two_title_dialog,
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
    /// The captured cells, to choose a part of them.
    cells: Buffer,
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
        cells: buffer.clone(),
    })
}

/// Both forms of the cells in `area`, without any cell beside it.
fn part(
    cells: &Buffer,
    area: Rect,
) -> (Result<Vec<u8>, &'static str>, Result<String, &'static str>) {
    let mut part = Buffer::empty(Rect::new(0, 0, area.width, area.height));
    for y in 0..area.height {
        // A wide character that begins left of the area leaves its second cell.
        let mut covered =
            area.x > 0 && Span::raw(cells[(area.x - 1, area.y + y)].symbol()).width() > 1;
        for x in 0..area.width {
            let cell = &cells[(area.x + x, area.y + y)];
            let width = Span::raw(cell.symbol()).width();
            let cut = width > 1 && x + 1 == area.width;
            if !std::mem::replace(&mut covered, width > 1) && !cut {
                part[(x, y)].set_symbol(cell.symbol());
            }
        }
    }
    let rows = part
        .content
        .chunks_exact(usize::from(area.width))
        .map(|row| {
            row.iter()
                .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
        });
    (
        encode_body(usize::from(area.width), rows),
        snapshot_utf8(&part),
    )
}

/// The choice of a part of the captured screen.
#[derive(Clone, Copy)]
struct AreaChoice {
    /// The fixed corner. Without it the cursor still looks for one.
    corner: Option<Position>,
    cursor: Position,
}

impl AreaChoice {
    fn area(&self) -> Rect {
        let corner = self.corner.unwrap_or(self.cursor);
        let (left, right) = (corner.x.min(self.cursor.x), corner.x.max(self.cursor.x));
        let (top, bottom) = (corner.y.min(self.cursor.y), corner.y.max(self.cursor.y));
        Rect::new(left, top, right - left + 1, bottom - top + 1)
    }

    /// Move the cursor on a screen of this size. Shift fixes the corner first.
    fn step(&mut self, key: KeyEvent, size: Rect) {
        let (last_x, last_y) = (size.width - 1, size.height - 1);
        let before = self.cursor;
        match key.code {
            KeyCode::Left => self.cursor.x = before.x.saturating_sub(1),
            KeyCode::Right => self.cursor.x = (before.x + 1).min(last_x),
            KeyCode::Up => self.cursor.y = before.y.saturating_sub(1),
            KeyCode::Down => self.cursor.y = (before.y + 1).min(last_y),
            KeyCode::Home => self.cursor.x = 0,
            KeyCode::End => self.cursor.x = last_x,
            KeyCode::PageUp => self.cursor.y = 0,
            KeyCode::PageDown => self.cursor.y = last_y,
            KeyCode::Char(' ' | '*') => {
                self.corner = if self.corner.is_some() {
                    None
                } else {
                    Some(before)
                };
            }
            _ => return,
        }
        if key.modifiers == KeyModifiers::SHIFT && self.cursor != before {
            self.corner.get_or_insert(before);
        }
    }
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
    /// The part of the screen that F3 chose.
    area: Option<Rect>,
    choice: Option<AreaChoice>,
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
    Area,
}

const HELP_KEY: Binding<ScreenCommand> = Binding::help_key(ScreenCommand::Help);
const FORMAT_KEYS: &[Binding<ScreenCommand>] = &[
    HELP_KEY,
    Binding::new(2, "Format", ScreenCommand::Format)
        .documented("Choose the HIEW body or the full UTF-8 screen"),
    Binding::new(3, "Area", ScreenCommand::Area)
        .documented("Choose a part of the screen with the mouse or the arrow keys"),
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
            area: None,
            choice: None,
            help: None,
        }
    }

    fn choose_area(&mut self) {
        let corner = self.area.map(|area| area.as_position());
        self.choice = Some(AreaChoice {
            corner,
            cursor: self.area.map_or(Position::new(1, 1), |area| {
                Position::new(area.right() - 1, area.bottom() - 1)
            }),
        });
        self.error = None;
    }

    /// Keys while the captured screen shows the chosen part.
    fn area_key(&mut self, key: KeyEvent) {
        let Some(choice) = &mut self.choice else {
            return;
        };
        if key.code == KeyCode::Esc || super::is_control_char(key, 'c') {
            self.choice = None;
        } else if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
            let area = choice.area();
            (self.snapshot.hiew, self.snapshot.utf8) = part(&self.snapshot.cells, area);
            self.area = Some(area);
            self.choice = None;
            // The names of a dialog can have any letter, and Enter copies.
            self.format = Format::Utf8;
            self.path.set(vec!['*']);
            self.path.replace_on_next_input();
        } else if matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) {
            choice.step(key, self.snapshot.cells.area);
        }
    }

    /// A press fixes a corner, and a drag moves the other one. Returns whether the
    /// prompt uses the event.
    pub(super) fn mouse(&mut self, event: MouseEvent) -> bool {
        let Some(choice) = &mut self.choice else {
            return false;
        };
        let size = self.snapshot.cells.area;
        let position = Position::new(
            event.column.min(size.width - 1),
            event.row.min(size.height - 1),
        );
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                choice.corner = Some(position);
                choice.cursor = position;
            }
            MouseEventKind::Drag(MouseButton::Left) => choice.cursor = position,
            _ => {}
        }
        true
    }

    fn functions(&self) -> &'static [Binding<ScreenCommand>] {
        if self.help.is_some() || self.history.is_some() || self.choice.is_some() {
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
        if self.choice.is_some() {
            self.area_key(key);
            return ScreenKey::Continue;
        }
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
                ScreenCommand::Area => self.choose_area(),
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
        let covered = self.help.is_some()
            || self.history.is_some()
            || self.overwrite.is_some()
            || self.choice.is_some();
        (!covered).then_some(MAX_PATH_BYTES)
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
        if let Some(choice) = &self.choice {
            render_choice(frame, area, &self.snapshot.cells, choice);
            return;
        }
        let title = match (self.area, self.format) {
            (None, Format::Hiew) => " Save screen (HIEW) ".to_owned(),
            (None, Format::Utf8) => " Save full screen (UTF-8) ".to_owned(),
            (Some(area), format) => format!(
                " Save {} × {} cells ({}) ",
                area.width,
                area.height,
                match format {
                    Format::Hiew => "HIEW",
                    Format::Utf8 => "UTF-8",
                }
            ),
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

/// Show the captured cells with the chosen part, and the keys in the last row,
/// or in the first one while the cursor is at the end.
fn render_choice(frame: &mut Frame<'_>, area: Rect, cells: &Buffer, choice: &AreaChoice) {
    let chosen = choice.area();
    let buffer = frame.buffer_mut();
    for y in 0..area.height {
        for x in 0..area.width {
            let cell = &mut buffer[(area.x + x, area.y + y)];
            match cells.cell((x, y)) {
                Some(captured) => cell.clone_from(captured),
                None => cell.reset(),
            }
            if chosen.contains(Position::new(x, y)) {
                cell.set_style(MARK);
            }
        }
    }
    if area.height > 1 {
        let y = if choice.cursor.y + 1 >= area.height {
            0
        } else {
            area.height - 1
        };
        let keys = if choice.corner.is_some() {
            " Arrows or a drag set the other corner; Enter takes the part; Esc goes back"
        } else {
            " Arrows move; * or a mouse press sets a corner; Enter takes the part"
        };
        // The captured row under the text would show behind it.
        frame.render_widget(Clear, row(area, y));
        frame.render_widget(Paragraph::new(keys).style(PANEL), row(area, y));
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

    fn screen_with_a_dialog() -> Snapshot {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 20, 7));
        for (row, text) in [
            "title               ",
            "▓ 00 ╔═══════════╗  ",
            "▓ 10 ║ 界 имя 1  ║  ",
            "▓ 20 ║ 界 имя 22 ║  ",
            "▓ 30 ╚═══════════╝  ",
            "▓ 40                ",
            " 1Help              ",
        ]
        .into_iter()
        .enumerate()
        {
            buffer.set_string(0, row as u16, text, Style::default());
        }
        snapshot(&buffer, PositionBar::Left).unwrap()
    }

    fn press(prompt: &mut ScreenPrompt, code: KeyCode, modifiers: KeyModifiers) {
        let key = prompt.key(KeyEvent::new(code, modifiers), &History::default());
        assert_eq!(key, ScreenKey::Continue);
    }

    #[test]
    fn the_arrow_keys_take_a_part_of_a_dialog_without_its_frame() {
        let mut prompt = ScreenPrompt::new(screen_with_a_dialog());
        let whole = prompt.bytes().unwrap().to_vec();
        let none = KeyModifiers::NONE;
        press(&mut prompt, KeyCode::F(3), none);
        assert_eq!(prompt.paste_limit(), None);
        // To the first letter, and then to the end of the second row.
        press(&mut prompt, KeyCode::Down, none);
        for _ in 0..9 {
            press(&mut prompt, KeyCode::Right, none);
        }
        press(&mut prompt, KeyCode::Char('*'), none);
        for _ in 0..6 {
            press(&mut prompt, KeyCode::Right, none);
        }
        press(&mut prompt, KeyCode::Down, none);

        // Esc leaves the capture as it was, and F3 begins again.
        let chosen = prompt.choice;
        press(&mut prompt, KeyCode::Esc, none);
        assert!(prompt.choice.is_none() && prompt.area.is_none());
        assert_eq!(prompt.bytes().unwrap(), whole);

        prompt.choice = chosen;
        press(&mut prompt, KeyCode::Enter, none);
        assert_eq!(prompt.area, Some(Rect::new(10, 2, 7, 2)));
        assert_eq!(prompt.bytes().unwrap(), "имя 1  \nимя 22 \n".as_bytes());
        assert!(prompt.clipboard_destination());
        // HIEW's form has no such letters, and its rows are the same cells.
        press(&mut prompt, KeyCode::F(2), none);
        assert_eq!(prompt.bytes().unwrap(), b"    1  \r\n    22 \r\n");
        // The first letter of a file name replaces the star.
        press(&mut prompt, KeyCode::Char('a'), none);
        assert_eq!(prompt.destination_path(), "a");

        // F3 shows the part again, and a larger one comes from the same capture.
        press(&mut prompt, KeyCode::F(3), none);
        press(&mut prompt, KeyCode::PageDown, none);
        press(&mut prompt, KeyCode::End, none);
        press(&mut prompt, KeyCode::Enter, none);
        assert_eq!(prompt.area, Some(Rect::new(10, 2, 10, 5)));
        assert!(
            prompt
                .bytes()
                .unwrap()
                .starts_with("имя 1  ║  \n".as_bytes())
        );
    }

    #[test]
    fn shift_and_an_arrow_or_a_drag_choose_the_same_part() {
        let mut keys = ScreenPrompt::new(screen_with_a_dialog());
        press(&mut keys, KeyCode::F(3), KeyModifiers::NONE);
        for _ in 0..4 {
            press(&mut keys, KeyCode::Right, KeyModifiers::SHIFT);
        }
        press(&mut keys, KeyCode::Down, KeyModifiers::SHIFT);
        press(&mut keys, KeyCode::Enter, KeyModifiers::NONE);

        let mut mouse = ScreenPrompt::new(screen_with_a_dialog());
        let event = |kind, column, row| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        let left = MouseButton::Left;
        // Before F3 the prompt has no use for the mouse.
        assert!(!mouse.mouse(event(MouseEventKind::Down(left), 5, 2)));
        press(&mut mouse, KeyCode::F(3), KeyModifiers::NONE);
        assert!(mouse.mouse(event(MouseEventKind::Down(left), 5, 2)));
        assert!(mouse.mouse(event(MouseEventKind::Drag(left), 0, 0)));
        assert!(mouse.mouse(event(MouseEventKind::Drag(left), 1, 1)));
        assert!(mouse.mouse(event(MouseEventKind::Up(left), 1, 1)));
        press(&mut mouse, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(keys.area, mouse.area);
        assert_eq!(keys.bytes().unwrap(), mouse.bytes().unwrap());
        assert_eq!(keys.bytes().unwrap(), " 00 ╔\n 10 ║\n".as_bytes());
    }

    #[test]
    fn a_wide_character_at_the_edge_becomes_a_blank() {
        let snapshot = screen_with_a_dialog();
        let text = |x, width| part(&snapshot.cells, Rect::new(x, 2, width, 1)).1.unwrap();
        assert_eq!(text(6, 3), " 界\n");
        assert_eq!(text(6, 2), "  \n");
        assert_eq!(text(8, 3), "  и\n");
    }

    #[test]
    fn a_resize_keeps_the_capture_and_the_part() {
        use ratatui::{Terminal, backend::TestBackend};

        let mut prompt = ScreenPrompt::new(screen_with_a_dialog());
        press(&mut prompt, KeyCode::F(3), KeyModifiers::NONE);
        press(&mut prompt, KeyCode::Down, KeyModifiers::SHIFT);
        for (width, height) in [(20, 7), (12, 4), (40, 12)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let layout = crate::settings::Layout::default();
            terminal
                .draw(|frame| prompt.render(frame, frame.area(), &History::default(), layout))
                .unwrap();
            let cells = terminal.backend().buffer();
            assert_eq!(cells[(1, 1)].style().bg, MARK.bg);
            assert_eq!(cells[(1, 2)].style().bg, MARK.bg);
            assert_ne!(cells[(2, 1)].style().bg, MARK.bg);
            assert_eq!(cells[(3, 1)].symbol(), "0");
        }
        press(&mut prompt, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(prompt.bytes().unwrap(), b" \n \n");
    }
}
