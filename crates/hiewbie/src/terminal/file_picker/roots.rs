use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use ratatui::layout::{Margin, Rect};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use crate::terminal::escaped_native_name;
use crate::terminal::mouse::{ListGesture, ListPointer};
use crate::terminal::render::{
    ACTIVE_SEARCH_FIELD, FOCUSED_ROW, HEADER, PANEL, dialog_surface_layout, file_prompt_surface,
};

#[cfg(unix)]
fn host_roots() -> io::Result<Vec<PathBuf>> {
    Ok(vec![PathBuf::from("/")])
}

#[cfg(windows)]
fn host_roots() -> io::Result<Vec<PathBuf>> {
    hiewbie_windows_metadata::logical_drive_mask().map(drive_roots)
}

#[cfg(any(windows, test))]
fn drive_roots(mask: u32) -> Vec<PathBuf> {
    (0..26)
        .filter(|&bit| mask & (1 << bit) != 0)
        .map(|bit| PathBuf::from(format!("{}:\\", char::from(b'A' + bit))))
        .collect()
}

#[cfg(unix)]
fn contains_root(root: &Path, current: &Path) -> bool {
    current.starts_with(root)
}

#[cfg(windows)]
fn contains_root(root: &Path, current: &Path) -> bool {
    use std::path::{Component, Prefix};

    let drive = |path: &Path| match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                Some(letter.to_ascii_uppercase())
            }
            _ => None,
        },
        _ => None,
    };
    drive(root).is_some_and(|letter| drive(current) == Some(letter))
}

pub(super) enum Selection {
    Continue,
    Cancel,
    Open(PathBuf),
}

pub(super) struct Chooser {
    roots: Vec<PathBuf>,
    drive_letters: bool,
    drive_targets: Vec<String>,
    selected: usize,
    first: usize,
    rows: usize,
    pointer: ListPointer,
}

impl Chooser {
    pub(super) fn host(current: &Path) -> io::Result<Self> {
        let roots = host_roots()?;
        let selected = roots
            .iter()
            .position(|root| contains_root(root, current))
            .unwrap_or(0);
        Ok(Self {
            drive_targets: drive_targets(&roots),
            roots,
            drive_letters: cfg!(windows),
            selected,
            first: 0,
            rows: 1,
            pointer: ListPointer::default(),
        })
    }

    pub(super) fn reset_pointer(&mut self) {
        self.pointer.reset();
    }

    pub(super) fn key(&mut self, key: KeyEvent) -> Selection {
        self.reset_pointer();
        if crate::terminal::is_control_char(key, 'c') {
            return Selection::Cancel;
        }
        if self.drive_letters
            && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
            && let KeyCode::Char(letter) = key.code
            && let Some(index) = self
                .roots
                .iter()
                .position(|path| drive_letter(path) == letter.to_ascii_uppercase())
        {
            self.selected = index;
            return self.open_selected();
        }
        if !key.modifiers.is_empty() {
            return Selection::Continue;
        }
        let last = self.roots.len().saturating_sub(1);
        match key.code {
            KeyCode::Esc => return Selection::Cancel,
            KeyCode::Enter => return self.open_selected(),
            KeyCode::Left if self.drive_letters => self.selected = self.selected.saturating_sub(1),
            KeyCode::Right if self.drive_letters => self.selected = (self.selected + 1).min(last),
            KeyCode::Up if !self.drive_letters => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down if !self.drive_letters => self.selected = (self.selected + 1).min(last),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = last,
            KeyCode::PageUp => self.selected = self.selected.saturating_sub(self.rows),
            KeyCode::PageDown => self.selected = (self.selected + self.rows).min(last),
            _ => {}
        }
        Selection::Continue
    }

    fn open_selected(&self) -> Selection {
        self.roots
            .get(self.selected)
            .cloned()
            .map_or(Selection::Continue, Selection::Open)
    }

    pub(super) fn mouse(&mut self, event: MouseEvent, now: Instant) -> Option<Selection> {
        match self.pointer.gesture(event, now)? {
            ListGesture::Select(row) => self.selected = row,
            ListGesture::Activate(row) => {
                self.selected = row;
                return Some(self.open_selected());
            }
            ListGesture::Scroll(down) => {
                let code = match (self.drive_letters, down) {
                    (true, true) => KeyCode::Right,
                    (true, false) => KeyCode::Left,
                    (false, true) => KeyCode::Down,
                    (false, false) => KeyCode::Up,
                };
                return Some(self.key(KeyEvent::new(code, KeyModifiers::NONE)));
            }
            ListGesture::Close => return Some(Selection::Cancel),
        }
        Some(Selection::Continue)
    }

    pub(super) fn render(&mut self, frame: &mut Frame<'_>, area: Rect) {
        if self.drive_letters {
            self.render_drives(frame, area);
            return;
        }
        let height = (self.roots.len() as u16 + 4).min(area.height.saturating_sub(2));
        let surface = dialog_surface_layout(
            frame,
            area,
            26,
            height,
            Line::raw("Select root").centered(),
            HEADER,
        );
        let body = surface.content.inner(Margin::new(1, 0));
        self.rows = usize::from(body.height).max(1);
        self.first = self
            .first
            .clamp(self.selected.saturating_sub(self.rows - 1), self.selected)
            .min(self.roots.len().saturating_sub(self.rows));
        self.pointer
            .frame(body, self.first, self.roots.len(), surface.close);
        if body.is_empty() {
            return;
        }
        for (row, path) in self
            .roots
            .iter()
            .skip(self.first)
            .take(self.rows)
            .enumerate()
        {
            let style = if row + self.first == self.selected {
                FOCUSED_ROW
            } else {
                super::BODY
            };
            let line = Rect::new(body.x, body.y + row as u16, body.width, 1);
            frame.render_widget(
                Paragraph::new(escaped_native_name(path.as_os_str())).style(style),
                line,
            );
        }
    }

    fn render_drives(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let surface = file_prompt_surface(frame, area, 72, Line::default());
        let body = surface.content;
        let capacity = usize::from(body.width.saturating_sub(2).div_ceil(2));
        let count = self.roots.len().min(capacity);
        self.rows = count.max(1);
        if count == 0 || body.is_empty() {
            self.pointer.columns(Rect::default(), 0, surface.close, 2);
            return;
        }
        self.first = self
            .first
            .clamp(self.selected.saturating_sub(count - 1), self.selected)
            .min(self.roots.len() - count);
        if let Some(target) = self.drive_targets.get(self.selected)
            && body.bottom() + 1 < area.bottom().saturating_sub(1)
        {
            frame.render_widget(
                Paragraph::new(target.as_str()).centered().style(PANEL),
                Rect::new(body.x, body.bottom() + 1, body.width, 1),
            );
        }
        let width = count as u16 * 2 - 1;
        let start = body.x + (body.width - width) / 2;
        self.pointer.columns(
            Rect::new(start, body.y, width, 1),
            self.first,
            surface.close,
            2,
        );
        for (index, path) in self.roots.iter().enumerate().skip(self.first).take(count) {
            let letter = drive_letter(path);
            let x = start + (index - self.first) as u16 * 2;
            if index == self.selected {
                frame.render_widget(
                    Paragraph::new(format!(" {letter} ")).style(ACTIVE_SEARCH_FIELD),
                    Rect::new(x - 1, body.y, 3, 1),
                );
            } else {
                frame.render_widget(
                    Paragraph::new(letter.to_string()),
                    Rect::new(x, body.y, 1, 1),
                );
            }
        }
    }
}

fn drive_letter(path: &Path) -> char {
    char::from(path.as_os_str().as_encoded_bytes()[0])
}

#[cfg(windows)]
fn drive_targets(roots: &[PathBuf]) -> Vec<String> {
    roots
        .iter()
        .map(|path| {
            let Ok(mapping) = hiewbie_windows_metadata::drive_target(drive_letter(path) as u8)
            else {
                return String::new();
            };
            let mapping = escaped_native_name(&mapping);
            let target = mapping
                .strip_prefix(r"\Device\")
                .or_else(|| mapping.strip_prefix(r"\??\"))
                .unwrap_or(&mapping);
            target.to_owned()
        })
        .collect()
}

#[cfg(unix)]
fn drive_targets(_: &[PathBuf]) -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_mask_lists_only_assigned_letters_in_order() {
        assert_eq!(
            drive_roots((1 << 2) | (1 << 25) | (1 << 31)),
            [PathBuf::from("C:\\"), PathBuf::from("Z:\\")]
        );
        assert!(drive_roots(0).is_empty());
    }

    #[test]
    fn drive_popup_matches_the_three_letter_reference_and_mouse_targets() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;
        use ratatui::crossterm::event::{MouseButton, MouseEventKind};
        use ratatui::style::Color;

        let mut chooser = Chooser {
            roots: drive_roots((1 << 2) | (1 << 13) | (1 << 23)),
            drive_letters: true,
            drive_targets: vec!["Volume".into(), "Mapped N".into(), "Mapped X".into()],
            selected: 0,
            first: 0,
            rows: 1,
            pointer: ListPointer::default(),
        };
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        let press =
            |chooser: &mut Chooser, code| chooser.key(KeyEvent::new(code, KeyModifiers::NONE));
        press(&mut chooser, KeyCode::Right);
        press(&mut chooser, KeyCode::Up);
        terminal
            .draw(|frame| chooser.render(frame, frame.area()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(73, 10)].symbol(), "[");
        assert_eq!(buffer[(6, 11)].symbol(), "╔");
        assert_eq!(buffer[(73, 13)].symbol(), "╝");
        assert_eq!(buffer[(37, 12)].symbol(), "C");
        assert_eq!(buffer[(39, 12)].symbol(), "N");
        assert_eq!(buffer[(41, 12)].symbol(), "X");
        assert_eq!(buffer[(37, 12)].bg, Color::Gray);
        let caption: String = (7..73).map(|x| buffer[(x, 14)].symbol()).collect();
        assert_eq!(caption.trim(), "Mapped N");
        for col in 38..41 {
            assert_eq!(buffer[(col, 12)].fg, Color::White);
            assert_eq!(buffer[(col, 12)].bg, Color::Cyan);
        }

        let event = |kind| MouseEvent {
            kind,
            column: 41,
            row: 12,
            modifiers: KeyModifiers::NONE,
        };
        let now = Instant::now();
        for _ in 0..2 {
            assert!(matches!(
                chooser.mouse(event(MouseEventKind::Down(MouseButton::Left)), now),
                Some(Selection::Continue)
            ));
            if let Some(Selection::Open(path)) =
                chooser.mouse(event(MouseEventKind::Up(MouseButton::Left)), now)
            {
                assert_eq!(path, Path::new("X:\\"));
                assert!(matches!(
                    press(&mut chooser, KeyCode::Char('n')),
                    Selection::Open(path) if path == Path::new("N:\\")
                ));
                return;
            }
        }
        panic!("double click did not open the selected drive");
    }
}
