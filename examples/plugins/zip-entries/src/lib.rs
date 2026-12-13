//! Example hiewbie analysis plugin, plugin ABI 1.
//!
//! Lists the entries of a ZIP archive. The directory of an archive is at its
//! end and the entries are anywhere before it, so the module declares
//! `input=document` and reads the parts it needs with `hiewbie.read`. Each
//! entry becomes a view row that goes to its local header. ZIP64 archives and
//! archives behind a self-extracting program work too.
//!
//! One report holds a page of entries. The view takes events: `n` and `p` show
//! the next and the previous page, which the module reads at that moment.
//! Its version 3 manifest contributes an ordinary command as well as retaining
//! its two format signatures for the F8 route.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn document_len() -> i64;
    /// Copy document bytes to `to` and return how many, at most 64 KiB.
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
}

const MAX_OUTPUT: usize = 16 * 1024;
const MAX_ROWS: usize = 250;
const MAX_PAGES: usize = 512;
/// The end record without its comment, which is at most 65,535 bytes long.
const END_RECORD: usize = 22;
const ZIP64_LOCATOR: u64 = 20;
const ZIP64_END_RECORD: usize = 56;
const BUFFER: usize = END_RECORD + 0xffff;
const ENTRY: usize = 46;
const LOCAL_HEADER: u64 = 30;
/// The longest name a row shows; a view row has at most 120 characters.
const MAX_NAME: usize = 80;
/// Space a row needs at most, so that a page ends before the report is full.
const ROW_BYTES: usize = 160;

static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];
static mut STATE: State = State {
    buffer: [0; BUFFER],
    start: 0,
    len: 0,
    archive: None,
    page: 0,
    pages: [Position {
        offset: 0,
        index: 0,
    }; MAX_PAGES],
};

struct State {
    /// Document bytes from `start`.
    buffer: [u8; BUFFER],
    start: u64,
    len: usize,
    archive: Option<Archive>,
    page: usize,
    /// The first entry of every page shown so far, and of the one after it.
    pages: [Position; MAX_PAGES],
}

#[derive(Clone, Copy)]
struct Archive {
    /// The end record, for the finding.
    end_record: u64,
    directory: u64,
    directory_end: u64,
    entries: u64,
    /// Bytes before the archive, such as a self-extracting program. Offsets in
    /// the archive do not count them.
    prefix: u64,
}

#[derive(Clone, Copy)]
struct Position {
    offset: u64,
    index: u64,
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(OUTPUT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    // SAFETY: the host calls one export at a time, on one thread, and writes
    // guest memory only where a `read` call asks it to.
    let state = unsafe { &mut *addr_of_mut!(STATE) };
    state.archive = state.find_archive();
    if let Some(archive) = state.archive {
        state.pages[0] = Position {
            offset: archive.directory,
            index: 0,
        };
    }
    state.report()
}

/// `n` and `p` change the page; other keys repeat it.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_event(_row: i32, key: i32) -> i32 {
    // SAFETY: as in `hiewbie_analyze`.
    let state = unsafe { &mut *addr_of_mut!(STATE) };
    let entries = state.archive.map_or(0, |archive| archive.entries);
    match u8::try_from(key) {
        Ok(b'n') if state.page + 1 < MAX_PAGES => {
            let next = state.pages[state.page + 1];
            if next.index > state.pages[state.page].index && next.index < entries {
                state.page += 1;
            }
        }
        Ok(b'p') => state.page = state.page.saturating_sub(1),
        _ => {}
    }
    state.report()
}

impl State {
    /// Bytes `offset..offset + len` of the document, or `None` past its end.
    fn bytes(&mut self, offset: u64, len: usize) -> Option<&[u8]> {
        let inside = offset
            .checked_sub(self.start)
            .and_then(|at| usize::try_from(at).ok())
            .filter(|at| at.checked_add(len).is_some_and(|end| end <= self.len));
        let at = match inside {
            Some(at) => at,
            None => {
                self.fill(offset);
                0
            }
        };
        self.buffer[..self.len].get(at..at.checked_add(len)?)
    }

    /// Load the buffer from `offset`.
    fn fill(&mut self, offset: u64) {
        self.start = offset;
        self.len = 0;
        while self.len < BUFFER {
            let Ok(at) = i64::try_from(offset + self.len as u64) else {
                return;
            };
            let free = &mut self.buffer[self.len..];
            // SAFETY: the host writes at most `free.len()` bytes.
            let count = unsafe { read(at, free.as_mut_ptr(), free.len() as i32) };
            match usize::try_from(count) {
                Ok(count) if count > 0 => self.len += count,
                _ => return,
            }
        }
    }

    /// Find the end record, which ends the file except for a comment.
    fn find_archive(&mut self) -> Option<Archive> {
        // SAFETY: the import only returns a number.
        let len = u64::try_from(unsafe { document_len() }).ok()?;
        let tail = len.saturating_sub(BUFFER as u64);
        self.fill(tail);
        let last = self.len.checked_sub(END_RECORD)?;
        let at = (0..=last).rev().find(|at| {
            let record = &self.buffer[*at..self.len];
            record.starts_with(b"PK\x05\x06")
                && END_RECORD + usize::from(u16_at(record, 20)) == record.len()
        })?;
        let record = &self.buffer[at..];
        let end_record = tail + at as u64;
        let mut entries = u64::from(u16_at(record, 10));
        let mut size = u64::from(u32_at(record, 12));
        let mut offset = u64::from(u32_at(record, 16));
        let mut directory_end = end_record;
        if entries == 0xffff || size == 0xffff_ffff || offset == 0xffff_ffff {
            if let Some((at, wide)) = self.zip64(end_record) {
                directory_end = at;
                entries = wide[0];
                size = wide[1];
                offset = wide[2];
            }
        }
        let directory = directory_end.checked_sub(size)?;
        Some(Archive {
            end_record,
            directory,
            directory_end,
            entries,
            prefix: directory.checked_sub(offset)?,
        })
    }

    /// The offset of the ZIP64 end record, and the entry count, size and
    /// offset of the directory it holds.
    fn zip64(&mut self, end_record: u64) -> Option<(u64, [u64; 3])> {
        let locator = end_record.checked_sub(ZIP64_LOCATOR)?;
        let bytes = self.bytes(locator, ZIP64_LOCATOR as usize)?;
        if !bytes.starts_with(b"PK\x06\x07") {
            return None;
        }
        // The stored offset does not count a prefix. The record is normally
        // right before its locator.
        let stored = u64_at(bytes, 8);
        let adjacent = locator.checked_sub(ZIP64_END_RECORD as u64)?;
        for at in [adjacent, stored] {
            if let Some(bytes) = self.bytes(at, ZIP64_END_RECORD)
                && bytes.starts_with(b"PK\x06\x06")
            {
                return Some((
                    at,
                    [u64_at(bytes, 32), u64_at(bytes, 40), u64_at(bytes, 48)],
                ));
            }
        }
        None
    }

    fn report(&mut self) -> i32 {
        // SAFETY: as in `hiewbie_analyze`; `STATE` and `OUTPUT` are separate.
        let output = unsafe { &mut *addr_of_mut!(OUTPUT) };
        let mut report = Report { output, len: 0 };
        let Some(archive) = self.archive else {
            report.text(b"M No ZIP end record at the end of the file\n");
            return report.len as i32;
        };
        report.text(b"F ");
        report.number(archive.end_record);
        report.text(b" 22 end record\n");
        if archive.directory_end - archive.directory >= ENTRY as u64 {
            report.text(b"F ");
            report.number(archive.directory);
            report.text(b" 46 central directory\n");
        }
        let first = self.pages[self.page];
        let Position {
            mut offset,
            mut index,
        } = first;
        let mut rows = 0;
        while index < archive.entries && rows < MAX_ROWS && report.len + 2 * ROW_BYTES < MAX_OUTPUT
        {
            let Some(next) = self.entry(&archive, offset, &mut report) else {
                report.text(b"V The directory is damaged here\n");
                index = archive.entries;
                break;
            };
            offset = next;
            index += 1;
            rows += 1;
        }
        if let Some(next) = self.pages.get_mut(self.page + 1) {
            *next = Position { offset, index };
        }
        report.text(b"M ");
        if rows == 0 {
            report.text(b"No entries");
        } else {
            report.number(first.index + 1);
            report.text(b"-");
            report.number(first.index + rows as u64);
            report.text(b" of ");
            report.number(archive.entries);
            report.text(b" entries");
            if archive.entries > rows as u64 {
                report.text(b"; n and p change the page");
            }
        }
        report.text(b"\n");
        report.len as i32
    }

    /// Add the row of one directory entry and return where the next starts.
    fn entry(&mut self, archive: &Archive, offset: u64, report: &mut Report<'_>) -> Option<u64> {
        let header = self.bytes(offset, ENTRY)?;
        if !header.starts_with(b"PK\x01\x02") {
            return None;
        }
        let method = u16_at(header, 10);
        let packed = u32_at(header, 20);
        let mut size = u64::from(u32_at(header, 24));
        let name = usize::from(u16_at(header, 28));
        let extra = usize::from(u16_at(header, 30));
        let comment = u64::from(u16_at(header, 32));
        let mut local = u64::from(u32_at(header, 42));
        let end = offset + (ENTRY + name + extra) as u64 + comment;
        if end > archive.directory_end {
            return None;
        }
        // A ZIP64 extra field holds the values that do not fit, in this order.
        let mut fields = self.bytes(offset + (ENTRY + name) as u64, extra)?;
        while let Some((head, rest)) = fields.split_at_checked(4) {
            let len = usize::from(u16_at(head, 2));
            let (Some(mut wide), Some(rest)) = (rest.get(..len), rest.get(len..)) else {
                break;
            };
            if u16_at(head, 0) == 1 {
                let mut next = |narrow: u32| {
                    let (value, rest) = wide.split_at_checked(8)?;
                    (narrow == u32::MAX).then(|| {
                        wide = rest;
                        u64_at(value, 0)
                    })
                };
                size = next(size as u32).unwrap_or(size);
                let _ = next(packed);
                local = next(local as u32).unwrap_or(local);
            }
            fields = rest;
        }
        let local = local.checked_add(archive.prefix)?;
        // A local header always lies before the directory.
        if local.checked_add(LOCAL_HEADER)? > archive.directory {
            report.text(b"V ");
        } else {
            report.text(b"G ");
            report.number(local);
            report.text(b" 30 ");
        }
        report.padded(size, 12);
        report.text(match method {
            0 => b"  stored   " as &[u8],
            8 => b"  deflate  ",
            9 => b"  deflate64",
            12 => b"  bzip2    ",
            14 => b"  lzma     ",
            93 => b"  zstd     ",
            95 => b"  xz       ",
            _ => b"  other    ",
        });
        report.text(b"  ");
        let name = self.bytes(offset + ENTRY as u64, name)?;
        for byte in &name[..name.len().min(MAX_NAME)] {
            // The host rejects controls, and the encoding of a name is unknown.
            report.text(&[if matches!(byte, b' '..=b'~') {
                *byte
            } else {
                b'?'
            }]);
        }
        if name.len() > MAX_NAME {
            report.text(b"...");
        }
        report.text(b"\n");
        Some(end)
    }
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from(u16_at(bytes, at)) | u32::from(u16_at(bytes, at + 2)) << 16
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from(u32_at(bytes, at)) | u64::from(u32_at(bytes, at + 4)) << 32
}

struct Report<'a> {
    output: &'a mut [u8],
    len: usize,
}

impl Report<'_> {
    fn text(&mut self, text: &[u8]) {
        if let Some(slot) = self.output.get_mut(self.len..self.len + text.len()) {
            slot.copy_from_slice(text);
            self.len += text.len();
        }
    }

    fn number(&mut self, value: u64) {
        self.padded(value, 0);
    }

    /// A decimal number, right-aligned in `width` columns.
    fn padded(&mut self, mut value: u64, width: usize) {
        let mut digits = [b' '; 20];
        let mut first = digits.len();
        loop {
            first -= 1;
            digits[first] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        self.text(&digits[first.min(digits.len() - width)..]);
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
