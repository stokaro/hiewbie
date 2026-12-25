//! File attributes use the host's filesystem conventions.

use std::{ffi::OsStr, fs::Metadata};

#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;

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
    let kind = if metadata.is_symlink() {
        'l'
    } else if metadata.is_dir() {
        'd'
    } else {
        '-'
    };
    mode_cells(kind, metadata.mode())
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
