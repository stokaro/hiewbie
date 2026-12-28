//! File attributes use the host's filesystem conventions.

use std::{ffi::OsStr, fs::Metadata};

#[cfg(unix)]
use std::os::unix::fs::{FileTypeExt, MetadataExt};
#[cfg(windows)]
use std::{os::windows::fs::MetadataExt, path::Path};

#[cfg(unix)]
pub(super) const WIDTH: usize = 10;
#[cfg(windows)]
pub(super) const WIDTH: usize = 4;

#[cfg(unix)]
pub(super) const HEADING: &str = "Mode";
#[cfg(windows)]
pub(super) const HEADING: &str = "Attr";

#[cfg(windows)]
const HIDDEN: u32 = 0x02;

#[cfg(windows)]
pub(super) fn cells(metadata: &Metadata) -> [char; WIDTH] {
    let flags = metadata.file_attributes();
    [(0x01, 'r'), (0x20, 'a'), (0x04, 's'), (HIDDEN, 'h')]
        .map(|(mask, letter)| if flags & mask == 0 { '.' } else { letter })
}

#[cfg(unix)]
pub(super) fn cells(metadata: &Metadata) -> [char; WIDTH] {
    mode_cells(unix_kind(metadata), metadata.mode())
}

#[cfg(unix)]
fn unix_kind(metadata: &Metadata) -> char {
    let kind = metadata.file_type();
    if kind.is_symlink() {
        'l'
    } else if kind.is_dir() {
        'd'
    } else if kind.is_socket() {
        's'
    } else if kind.is_fifo() {
        'p'
    } else if kind.is_char_device() {
        'c'
    } else if kind.is_block_device() {
        'b'
    } else {
        '-'
    }
}

/// One display cell before the filename. A link's own type takes precedence.
pub(super) fn name_marker(
    name: &OsStr,
    metadata: &Metadata,
    target: Option<&Metadata>,
) -> Option<char> {
    if metadata.is_symlink() {
        return Some(match target {
            Some(target) if target.is_dir() => '~',
            Some(_) => '@',
            None => '!',
        });
    }
    if metadata.is_dir() {
        return Some(std::path::MAIN_SEPARATOR);
    }
    #[cfg(unix)]
    {
        let _ = name;
        match unix_kind(metadata) {
            's' => return Some('='),
            'p' => return Some('|'),
            'c' => return Some('-'),
            'b' => return Some('+'),
            _ => {}
        }
        (metadata.is_file() && metadata.mode() & 0o111 != 0).then_some('*')
    }
    #[cfg(windows)]
    {
        let extension = Path::new(name).extension()?.to_str()?;
        (metadata.is_file()
            && ["exe", "com", "bat", "cmd"]
                .iter()
                .any(|suffix| extension.eq_ignore_ascii_case(suffix)))
        .then_some('*')
    }
}

#[cfg(unix)]
fn mode_cells(kind: char, mode: u32) -> [char; WIDTH] {
    let mut cells = ['-'; WIDTH];
    cells[0] = kind;
    for (group, shift, special, special_letter) in [
        (0, 6, 0o4000, 's'),
        (1, 3, 0o2000, 's'),
        (2, 0, 0o1000, 't'),
    ] {
        let at = 1 + group * 3;
        let bits = mode >> shift;
        if bits & 4 != 0 {
            cells[at] = 'r';
        }
        if bits & 2 != 0 {
            cells[at + 1] = 'w';
        }
        cells[at + 2] = match (bits & 1 != 0, mode & special != 0) {
            (true, true) => special_letter,
            (false, true) => special_letter.to_ascii_uppercase(),
            (true, false) => 'x',
            (false, false) => '-',
        };
    }
    cells
}

#[cfg(windows)]
pub(super) fn is_hidden(_name: &OsStr, metadata: &Metadata) -> bool {
    metadata.file_attributes() & HIDDEN != 0
}

#[cfg(unix)]
pub(super) fn is_hidden(name: &OsStr, _metadata: &Metadata) -> bool {
    is_hidden_name(name)
}

/// Whether the name alone hides an entry of an archive on this host.
pub(super) fn is_hidden_name(name: &OsStr) -> bool {
    cfg!(unix) && name.as_encoded_bytes().first() == Some(&b'.')
}

#[cfg(all(test, unix))]
#[test]
fn mode_cells_distinguish_special_bits_with_and_without_execute() {
    assert_eq!(
        mode_cells('-', 0o7644),
        ['-', 'r', 'w', 'S', 'r', '-', 'S', 'r', '-', 'T']
    );
    assert_eq!(
        mode_cells('d', 0o7755),
        ['d', 'r', 'w', 's', 'r', '-', 's', 'r', '-', 't']
    );
}
