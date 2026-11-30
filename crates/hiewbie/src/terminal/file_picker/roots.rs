use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use ratatui::layout::{Margin, Rect};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use crate::terminal::escaped_text;
use crate::terminal::mouse::{ListGesture, ListPointer};
use crate::terminal::render::{FOCUSED_ROW, HEADER, dialog_surface_layout};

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
            roots,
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
        if !key.modifiers.is_empty() {
            return Selection::Continue;
        }
        let last = self.roots.len().saturating_sub(1);
        match key.code {
            KeyCode::Esc => return Selection::Cancel,
            KeyCode::Enter => return self.open_selected(),
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(last),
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
                let code = if down { KeyCode::Down } else { KeyCode::Up };
                return Some(self.key(KeyEvent::new(code, KeyModifiers::NONE)));
            }
            ListGesture::Close => return Some(Selection::Cancel),
        }
        Some(Selection::Continue)
    }

    pub(super) fn render(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let title = if cfg!(windows) {
            "Select drive"
        } else {
            "Select root"
        };
        let height = (self.roots.len() as u16 + 4).min(area.height.saturating_sub(2));
        let surface =
            dialog_surface_layout(frame, area, 26, height, Line::raw(title).centered(), HEADER);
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
                Paragraph::new(escaped_text(&path.to_string_lossy())).style(style),
                line,
            );
        }
    }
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
}
