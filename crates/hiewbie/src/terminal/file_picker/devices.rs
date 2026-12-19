//! The Devices list that Alt+F3 opens in Files (FK-32). HIEW 8.63 lists the
//! drive letters in a window 18 cells wide; Enter opens the raw volume.

use std::io;
use std::path::PathBuf;
use std::time::Instant;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent};
use ratatui::layout::{Margin, Rect};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use crate::terminal::modal_keys::Binding;
use crate::terminal::mouse::{ListGesture, ListPointer};
use crate::terminal::render::{FOCUSED_ROW, PANEL, narrow_dialog_surface};

/// The most devices that the list offers.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
const MAX_DEVICES: usize = 256;

/// HIEW's frame is 18 cells wide: a margin, a 14-cell row and a margin.
const ROW_WIDTH: usize = 14;

/// The one function the list adds to HIEW's blank bar.
pub(super) const KEYS: &[Binding<()>] =
    &[Binding::new(3, "Path", ()).documented("Type a device path")];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Device {
    /// What the row shows, such as `C:` or `disk3s1`.
    pub(super) label: String,
    pub(super) path: PathBuf,
}

pub(super) enum Selection {
    Continue,
    Cancel,
    Open(Device),
    /// F3 opens the typed Open Device dialog.
    TypePath,
}

pub(super) struct List {
    devices: Vec<Device>,
    selected: usize,
    first: usize,
    rows: usize,
    pointer: ListPointer,
}

impl List {
    pub(super) fn new(devices: Vec<Device>) -> Self {
        Self {
            devices,
            selected: 0,
            first: 0,
            rows: 1,
            pointer: ListPointer::default(),
        }
    }

    pub(super) fn host() -> io::Result<Self> {
        host_devices().map(Self::new)
    }

    pub(super) fn reset_pointer(&mut self) {
        self.pointer.reset();
    }

    pub(super) fn key(&mut self, key: KeyEvent) -> Selection {
        self.reset_pointer();
        if key.kind == KeyEventKind::Release {
            return Selection::Continue;
        }
        if crate::terminal::is_control_char(key, 'c') {
            return Selection::Cancel;
        }
        if matches!(crate::terminal::modal_keys::action(KEYS, key), Some(Ok(()))) {
            return Selection::TypePath;
        }
        // HIEW 8.63 ignores letters, F1 and the other function keys here.
        if !key.modifiers.is_empty() {
            return Selection::Continue;
        }
        let last = self.devices.len().saturating_sub(1);
        match key.code {
            KeyCode::Esc => return Selection::Cancel,
            KeyCode::Enter if key.kind == KeyEventKind::Press => return self.open_selected(),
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
        self.devices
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

    /// Draw the list centered in `area`: one row per device, at least one.
    pub(super) fn render(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let longest = self
            .devices
            .iter()
            .map(|device| Line::raw(device.label.as_str()).width())
            .max()
            .unwrap_or(0)
            .max(ROW_WIDTH);
        // A row margin and the border on each side, then two cells of surface.
        let width = u16::try_from(longest.saturating_add(8))
            .unwrap_or(u16::MAX)
            .min(area.width.saturating_sub(2));
        let rows = u16::try_from(self.devices.len().max(1)).unwrap_or(u16::MAX);
        let height = rows.saturating_add(4).min(area.height.saturating_sub(2));
        let surface = narrow_dialog_surface(
            frame,
            area,
            width,
            height,
            Line::raw(" Devices ").centered(),
            PANEL,
        );
        let body = surface.content.inner(Margin::new(1, 0));
        self.rows = usize::from(body.height).max(1);
        self.first = self
            .first
            .clamp(self.selected.saturating_sub(self.rows - 1), self.selected)
            .min(self.devices.len().saturating_sub(self.rows));
        self.pointer
            .frame(body, self.first, self.devices.len(), surface.close);
        if body.is_empty() {
            return;
        }
        for (row, device) in self
            .devices
            .iter()
            .skip(self.first)
            .take(self.rows)
            .enumerate()
        {
            let style = if row + self.first == self.selected {
                FOCUSED_ROW
            } else {
                PANEL
            };
            frame.render_widget(
                Paragraph::new(device.label.as_str()).style(style),
                Rect::new(body.x, body.y + row as u16, body.width, 1),
            );
        }
    }
}

/// HIEW lists the assigned drive letters, but not a `subst` letter, whose
/// target is a directory and cannot be opened as a volume.
#[cfg(windows)]
fn host_devices() -> io::Result<Vec<Device>> {
    let mask = hiewbie_windows_metadata::logical_drive_mask()?;
    Ok(drive_devices(mask, |letter| {
        hiewbie_windows_metadata::drive_target(letter).ok()
    }))
}

#[cfg(any(windows, test))]
fn drive_devices(mask: u32, target: impl Fn(u8) -> Option<std::ffi::OsString>) -> Vec<Device> {
    (0..26u8)
        .filter(|bit| mask & (1 << bit) != 0)
        .map(|bit| b'A' + bit)
        .filter(|&letter| {
            !target(letter).is_some_and(|target| target.to_string_lossy().starts_with(r"\??\"))
        })
        .map(|letter| {
            let letter = char::from(letter);
            Device {
                label: format!("{letter}:"),
                path: PathBuf::from(format!(r"\\.\{letter}:")),
            }
        })
        .collect()
}

/// A Unix host lists its whole disks and partitions.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
fn host_devices() -> io::Result<Vec<Device>> {
    Ok(hiewbie_unix_device::block_devices(MAX_DEVICES)?
        .into_iter()
        .map(|device| Device {
            label: device.name,
            path: device.path,
        })
        .collect())
}

#[cfg(not(any(
    windows,
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd"
)))]
fn host_devices() -> io::Result<Vec<Device>> {
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_lists_the_assigned_letters_without_subst_drives() {
        let mask = 1 << 2 | 1 << 3 | 1 << 25;
        let devices = drive_devices(mask, |letter| match letter {
            b'C' => Some(r"\Device\HarddiskVolume3".into()),
            b'D' => Some(r"\??\C:\probe\substd".into()),
            _ => None,
        });
        assert_eq!(
            devices,
            [
                Device {
                    label: "C:".into(),
                    path: PathBuf::from(r"\\.\C:")
                },
                Device {
                    label: "Z:".into(),
                    path: PathBuf::from(r"\\.\Z:")
                },
            ]
        );
    }
}
