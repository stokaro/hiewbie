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

/// The most mount points that the Unix Drive list offers.
#[cfg(unix)]
const MAX_ROOTS: usize = 256;

/// Kernel filesystems that hold no files to inspect.
#[cfg(unix)]
const PSEUDO_FILE_SYSTEMS: &[&[u8]] = &[
    b"autofs",
    b"binfmt_misc",
    b"bpf",
    b"cgroup",
    b"cgroup2",
    b"configfs",
    b"debugfs",
    b"devfs",
    b"devpts",
    b"devtmpfs",
    b"efivarfs",
    b"fdescfs",
    b"fusectl",
    b"hugetlbfs",
    b"linprocfs",
    b"linsysfs",
    b"mqueue",
    b"mqueuefs",
    b"nsfs",
    b"proc",
    b"procfs",
    b"pstore",
    b"rpc_pipefs",
    b"securityfs",
    b"selinuxfs",
    b"sysfs",
    b"tracefs",
];

/// A mount point, its filesystem type, and whether the system hides it.
#[cfg(unix)]
type UnixMount = (std::ffi::OsString, std::ffi::OsString, bool);

/// HIEW lists drive letters. A Unix host lists the mount points that hold
/// files, and `/` when the mount table cannot be read. Nothing is opened.
#[cfg(unix)]
fn host_roots() -> io::Result<Vec<PathBuf>> {
    Ok(unix_roots(platform_mounts().unwrap_or_default()))
}

#[cfg(unix)]
fn unix_roots(mounts: Vec<UnixMount>) -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStrExt;

    let mut roots: Vec<PathBuf> = mounts
        .into_iter()
        .filter(|(path, file_system, hidden)| {
            !hidden
                && path.as_bytes().starts_with(b"/")
                && !PSEUDO_FILE_SYSTEMS.contains(&file_system.as_bytes())
        })
        .map(|(path, ..)| PathBuf::from(path))
        .collect();
    roots.push(PathBuf::from("/"));
    roots.sort();
    roots.dedup();
    roots.truncate(MAX_ROOTS);
    roots
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn platform_mounts() -> io::Result<Vec<UnixMount>> {
    use std::io::Read;

    const MAX_TABLE: u64 = 1024 * 1024;
    let mut table = Vec::new();
    std::fs::File::open("/proc/self/mounts")?
        .take(MAX_TABLE)
        .read_to_end(&mut table)?;
    Ok(proc_mounts(&table))
}

#[cfg(any(target_os = "macos", target_os = "freebsd"))]
fn platform_mounts() -> io::Result<Vec<UnixMount>> {
    Ok(hiewbie_unix_device::mounts(MAX_ROOTS * 4)?
        .into_iter()
        .map(|mount| (mount.path, mount.file_system, mount.hidden))
        .collect())
}

#[cfg(all(
    unix,
    not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        target_os = "freebsd"
    ))
))]
fn platform_mounts() -> io::Result<Vec<UnixMount>> {
    Ok(Vec::new())
}

/// Parse `/proc/self/mounts`, whose fields escape space, tab, newline and
/// backslash as three octal digits.
#[cfg(any(target_os = "linux", target_os = "android", all(unix, test)))]
fn proc_mounts(table: &[u8]) -> Vec<UnixMount> {
    use std::os::unix::ffi::OsStringExt;

    fn field(raw: &[u8]) -> std::ffi::OsString {
        let mut bytes = Vec::with_capacity(raw.len());
        let mut index = 0;
        while index < raw.len() {
            let escaped = raw
                .get(index + 1..index + 4)
                .filter(|digits| {
                    raw[index] == b'\\' && digits.iter().all(|d| (b'0'..=b'7').contains(d))
                })
                .map(|digits| {
                    digits
                        .iter()
                        .fold(0u16, |value, d| value * 8 + u16::from(d - b'0'))
                })
                .and_then(|value| u8::try_from(value).ok());
            if let Some(byte) = escaped {
                bytes.push(byte);
                index += 4;
            } else {
                bytes.push(raw[index]);
                index += 1;
            }
        }
        std::ffi::OsString::from_vec(bytes)
    }

    table
        .split(|&byte| byte == b'\n')
        .filter_map(|line| {
            let mut fields = line
                .split(|&byte| byte == b' ')
                .filter(|field| !field.is_empty());
            let _source = fields.next()?;
            let path = fields.next()?;
            let file_system = fields.next()?;
            Some((field(path), field(file_system), false))
        })
        .collect()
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
        // The deepest mount that holds the listed directory.
        let selected = roots
            .iter()
            .enumerate()
            .filter(|(_, root)| contains_root(root, current))
            .max_by_key(|(_, root)| root.components().count())
            .map_or(0, |(index, _)| index);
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
        let longest = self
            .roots
            .iter()
            .map(|root| Line::raw(escaped_native_name(root.as_os_str())).width())
            .max()
            .unwrap_or(0);
        let width = u16::try_from(longest.saturating_add(6))
            .unwrap_or(u16::MAX)
            .clamp(26, area.width.saturating_sub(4).max(26));
        let surface = dialog_surface_layout(
            frame,
            area,
            width,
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

    #[cfg(unix)]
    #[test]
    fn unix_drive_list_offers_mount_points_with_files_and_always_the_root() {
        let table = b"sysfs /sys sysfs rw 0 0\n\
/dev/sda1 / ext4 rw 0 0\n\
proc /proc proc rw 0 0\n\
/dev/sdb1 /media/usb\\040key vfat rw 0 0\n\
tmpfs /tmp tmpfs rw 0 0\n\
server:/x /mnt/back\\134slash nfs4 rw 0 0\n\
broken\n";
        let mounts = proc_mounts(table);
        assert_eq!(mounts.len(), 6);
        assert_eq!(
            unix_roots(mounts),
            [
                PathBuf::from("/"),
                PathBuf::from("/media/usb key"),
                PathBuf::from("/mnt/back\\slash"),
                PathBuf::from("/tmp"),
            ]
        );
        let hidden = vec![
            ("/System/Volumes/VM".into(), "apfs".into(), true),
            ("/Volumes/Data".into(), "apfs".into(), false),
        ];
        assert_eq!(
            unix_roots(hidden),
            [PathBuf::from("/"), PathBuf::from("/Volumes/Data")]
        );
        assert_eq!(unix_roots(Vec::new()), [PathBuf::from("/")]);
        let many = (0..MAX_ROOTS + 10)
            .map(|index| (format!("/m{index:04}").into(), "ext4".into(), false))
            .collect();
        assert_eq!(unix_roots(many).len(), MAX_ROOTS);
    }

    #[cfg(unix)]
    #[test]
    fn unix_drive_list_selects_the_deepest_mount_of_the_listing() {
        let roots = unix_roots(vec![("/Volumes/Data".into(), "apfs".into(), false)]);
        let selected = roots
            .iter()
            .enumerate()
            .filter(|(_, root)| contains_root(root, Path::new("/Volumes/Data/work")))
            .max_by_key(|(_, root)| root.components().count())
            .map(|(index, _)| index);
        assert_eq!(selected, Some(1));
        let host = Chooser::host(Path::new("/")).unwrap();
        assert!(host.roots.contains(&PathBuf::from("/")));
        assert_eq!(host.roots[host.selected], Path::new("/"));
    }

    #[test]
    fn drive_mask_lists_only_assigned_letters_in_order() {
        assert_eq!(
            drive_roots((1 << 2) | (1 << 25) | (1 << 31)),
            [PathBuf::from("C:\\"), PathBuf::from("Z:\\")]
        );
        assert!(drive_roots(0).is_empty());
    }

    #[test]
    fn both_drive_keys_keep_the_last_letter_reachable_across_resizes() {
        use super::super::{FileCommand, FilePicker, modal_keys};
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;
        use ratatui::crossterm::event::{MouseButton, MouseEventKind};

        let picker = FilePicker::new(PathBuf::from(r"C:\"), None);
        for slot in [1, 2] {
            let key = KeyEvent::new(KeyCode::F(slot), KeyModifiers::ALT);
            assert!(matches!(
                modal_keys::action(&picker.path_bindings(), key),
                Some(Ok(FileCommand::Roots))
            ));
            // The drive API returns a bit mask. Never open a host volume.
            let mut list = Chooser {
                roots: drive_roots((1 << 26) - 1),
                drive_letters: true,
                drive_targets: ('A'..='Z').map(|letter| format!("Disk {letter}")).collect(),
                selected: 0,
                first: 0,
                rows: 1,
                pointer: ListPointer::default(),
            };
            let press = |list: &mut Chooser, key| list.key(KeyEvent::new(key, KeyModifiers::NONE));
            if slot == 1 {
                press(&mut list, KeyCode::End);
            } else {
                for _ in 0..25 {
                    press(&mut list, KeyCode::Right);
                }
            }
            for width in [24, 80, 31] {
                let mut terminal = Terminal::new(TestBackend::new(width, 25)).unwrap();
                terminal
                    .draw(|frame| list.render(frame, frame.area()))
                    .unwrap();
                assert_eq!(list.selected, 25);
                assert_eq!(list.first + list.rows, 26);
                assert_eq!(list.first == 0, width == 80);
                let buffer = terminal.backend().buffer();
                let (column, row) = (0..25)
                    .flat_map(|y| (0..width).map(move |x| (x, y)))
                    .find(|&at| {
                        buffer[at].symbol() == "Z"
                            && buffer[at].bg == ACTIVE_SEARCH_FIELD.bg.unwrap()
                    })
                    .expect("highlighted last drive is visible");
                let line: String = (0..width).map(|x| buffer[(x, row + 2)].symbol()).collect();
                assert_eq!(line.trim(), "Disk Z");
                if width == 31 {
                    press(&mut list, KeyCode::Left);
                    assert_eq!(list.selected, 24);
                    let event = MouseEvent {
                        kind: MouseEventKind::Down(MouseButton::Left),
                        column,
                        row,
                        modifiers: KeyModifiers::NONE,
                    };
                    assert!(matches!(
                        list.mouse(event, Instant::now()),
                        Some(Selection::Continue)
                    ));
                    assert_eq!(list.selected, 25);
                }
            }
            assert!(matches!(press(&mut list, KeyCode::Enter),
                Selection::Open(root) if root == Path::new(r"Z:\")));
        }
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
