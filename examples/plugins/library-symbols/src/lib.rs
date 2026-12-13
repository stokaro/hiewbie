//! Example hiewbie analysis plugin, plugin ABI 1.
//!
//! Contributes the `extension.library-symbols.inspect` command. It lists the
//! symbols of a static library (`.a` or `.lib`) from its symbol table, with the
//! member that defines each. A row goes to the header of the member. It reads
//! the tables of GNU ar, of Microsoft LIB and of the BSD ar that macOS uses,
//! and not the object files.
//!
//! The manifest has an argument for a part of the name. Its `asks=` line joins
//! that argument to F5, so the editor asks for a new text over the open view,
//! and the module then gets the key and reads the argument again.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    /// Copy up to `len` bytes of an argument to `to`, and return its length.
    fn argument(index: i32, to: *mut u8, len: i32) -> i32;
    /// Copy document bytes to `to` and return how many, at most 64 KiB.
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
}

const MAX_TABLE: usize = 4 * 1024 * 1024;
const MAX_LONG_NAMES: usize = 1024 * 1024;
const MAX_OUTPUT: usize = 256 * 1024;
const MAX_FILTER: usize = 1024;
const MAX_ROWS: usize = 2000;
/// A view row has at most 120 characters.
const MAX_SYMBOL: usize = 80;
const MAX_MEMBER: usize = 32;
/// Where the name of the member starts, unless the symbol is longer.
const COLUMN: usize = 40;

/// Room for a row, and for the message at the end of the report.
const MAX_RECORD: usize = 160;

const MAGIC: usize = 8;
const HEADER: usize = 60;

static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];
static mut FILTER: [u8; MAX_FILTER] = [0; MAX_FILTER];
/// The data of the member with the symbols. The two large buffers have only zeros
/// at first, so they take no space in the module.
static mut TABLE: [u8; MAX_TABLE] = [0; MAX_TABLE];
/// The names that do not fit into a header, in GNU and Microsoft libraries.
static mut LONG_NAMES: [u8; MAX_LONG_NAMES] = [0; MAX_LONG_NAMES];
static mut LIBRARY: Library = Library {
    table: &[],
    layout: None,
    long_names: &[],
};

struct Library {
    table: &'static [u8],
    layout: Option<Layout>,
    long_names: &'static [u8],
}

#[derive(Clone, Copy)]
enum Layout {
    /// A big-endian count, the offset of a member for each symbol, and the names
    /// in the same order. The numbers have this many bytes.
    InOrder(usize),
    /// The size of a little-endian array with a place in the names and the offset
    /// of a member for each symbol, the array, and the size of the names.
    Indexed { start: usize, width: usize },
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
    // guest memory only where an import asks it to. It calls this one once.
    let (library, table, long_names) = unsafe {
        (
            &mut *addr_of_mut!(LIBRARY),
            &mut *addr_of_mut!(TABLE),
            &mut *addr_of_mut!(LONG_NAMES),
        )
    };
    library.load(table, long_names);
    library.report()
}

/// F5 comes after the user has changed the filter. Every key shows the list
/// again.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_event(_row: i32, _key: i32) -> i32 {
    // SAFETY: as in `hiewbie_analyze`.
    let library = unsafe { &*addr_of!(LIBRARY) };
    library.report()
}

impl Library {
    /// Find the symbols and the long names among the first members.
    fn load(&mut self, table: &'static mut [u8], long_names: &'static mut [u8]) {
        let mut table = Some(table);
        let mut magic = [0; MAGIC];
        if fill(0, &mut magic) < MAGIC || !matches!(&magic, b"!<arch>\n" | b"!<thin>\n") {
            return;
        }
        let mut at = MAGIC as u64;
        // Microsoft has two members with symbols before the long names. The first
        // one has the layout of GNU ar.
        for _ in 0..3 {
            let Some(header) = header(at) else { return };
            let Some(size) = decimal(&header[48..58]) else {
                return;
            };
            let mut data = at + HEADER as u64;
            let mut len = size;
            let mut long = [0; 24];
            let mut name = header[..16].trim_ascii_end();
            if let Some(extra) = name.strip_prefix(b"#1/").and_then(decimal) {
                let count = fill(data, &mut long).min(extra as usize);
                name = trim_zeros(&long[..count]);
                data += extra;
                len = len.saturating_sub(extra);
            }
            let layout = match name {
                b"/" => Some(Layout::InOrder(4)),
                b"/SYM64/" => Some(Layout::InOrder(8)),
                b"__.SYMDEF" | b"__.SYMDEF SORTED" => Some(Layout::Indexed { start: 4, width: 4 }),
                b"__.SYMDEF_64" | b"__.SYMDEF_64 SORTED" => {
                    Some(Layout::Indexed { start: 8, width: 8 })
                }
                b"//" => {
                    let room = MAX_LONG_NAMES.min(usize::try_from(len).unwrap_or(usize::MAX));
                    let count = fill(data, &mut long_names[..room]);
                    self.long_names = &long_names[..count];
                    return;
                }
                _ => return,
            };
            if let Some(table) = table.take() {
                let room = MAX_TABLE.min(usize::try_from(len).unwrap_or(usize::MAX));
                let count = fill(data, &mut table[..room]);
                self.table = &table[..count];
                self.layout = layout;
            }
            // Members start at even offsets.
            let Some(next) = at.checked_add(HEADER as u64 + size) else {
                return;
            };
            at = next + next % 2;
        }
    }

    /// Call `each` with the name of every symbol and the offset of its member,
    /// and return whether the table is whole.
    fn symbols(&self, mut each: impl FnMut(&[u8], u64)) -> bool {
        let table = self.table;
        match self.layout {
            None => true,
            Some(Layout::InOrder(width)) => {
                let Some(count) = big(table, 0, width) else {
                    return false;
                };
                let names = count
                    .checked_add(1)
                    .and_then(|fields| fields.checked_mul(width as u64))
                    .and_then(|start| table.get(usize::try_from(start).ok()?..));
                let Some(mut names) = names else { return false };
                for index in 1..=count as usize {
                    let (Some(member), Some(end)) = (
                        big(table, index * width, width),
                        names.iter().position(|&byte| byte == 0),
                    ) else {
                        return false;
                    };
                    each(&names[..end], member);
                    names = &names[end + 1..];
                }
                true
            }
            Some(Layout::Indexed { start, width }) => {
                let Some(size) =
                    little(table, 0, width).and_then(|size| usize::try_from(size).ok())
                else {
                    return false;
                };
                let names = size
                    .checked_add(start + width)
                    .and_then(|start| table.get(start..));
                let Some(names) = names else { return false };
                for entry in table[start..start + size].chunks_exact(2 * width) {
                    let place = little(entry, 0, width).unwrap_or(u64::MAX);
                    let name = usize::try_from(place).ok().and_then(|at| names.get(at..));
                    let name = name
                        .and_then(|name| Some(&name[..name.iter().position(|&byte| byte == 0)?]));
                    let (Some(name), Some(member)) = (name, little(entry, width, width)) else {
                        return false;
                    };
                    each(name, member);
                }
                true
            }
        }
    }

    fn report(&self) -> i32 {
        // SAFETY: as in `hiewbie_analyze`; the pointer and the length describe
        // `FILTER`.
        let (output, filter) = unsafe {
            let filter = &mut *addr_of_mut!(FILTER);
            let len = argument(0, filter.as_mut_ptr(), MAX_FILTER as i32);
            (
                &mut *addr_of_mut!(OUTPUT),
                &filter[..(len.max(0) as usize).min(MAX_FILTER)],
            )
        };
        let mut report = Text {
            buffer: output,
            len: 0,
        };
        if self.layout.is_none() {
            report.put(b"M No static library with a table of symbols\n");
            return report.len as i32;
        }
        let (mut all, mut found, mut shown) = (0, 0, 0);
        // Symbols of one member mostly follow each other.
        let mut member = Member::default();
        let whole = self.symbols(|name, at| {
            all += 1;
            if !contains(name, filter) {
                return;
            }
            found += 1;
            if shown == MAX_ROWS || report.len + 2 * MAX_RECORD > MAX_OUTPUT {
                return;
            }
            shown += 1;
            if member.at != at {
                member = self.member(at);
            }
            report.row(name, &member);
        });
        if shown == 0 {
            // A view without rows takes no keys, and F5 has to stay.
            report.put(b"V No symbol has this text in its name\n");
        }
        report.put(b"M ");
        report.number(found);
        if !filter.is_empty() {
            report.put(b" of ");
            report.number(all);
        }
        report.put(if all == 1 {
            b" symbol" as &[u8]
        } else {
            b" symbols"
        });
        if found > shown {
            report.put(b"; the first ");
            report.number(shown);
            report.put(b" are here, F5 finds the others");
        }
        if !whole {
            report.put(b"; the table is damaged or too long");
        }
        report.put(b"\n");
        report.len as i32
    }

    /// The member whose header is at `at`, with its name.
    fn member(&self, at: u64) -> Member {
        let mut member = Member {
            at,
            ..Member::default()
        };
        let Some(header) = header(at) else {
            return member;
        };
        member.valid = true;
        let short = header[..16].trim_ascii_end();
        if let Some(len) = short.strip_prefix(b"#1/").and_then(decimal) {
            let room = MAX_MEMBER.min(usize::try_from(len).unwrap_or(usize::MAX));
            member.len = fill(at + HEADER as u64, &mut member.name[..room]);
            member.len = trim_zeros(&member.name[..member.len]).len();
            return member;
        }
        let name = match short.strip_prefix(b"/").and_then(decimal) {
            Some(place) => {
                let place = usize::try_from(place).ok();
                let rest = place.and_then(|at| self.long_names.get(at..));
                let rest = rest.unwrap_or_default();
                // GNU ar ends a name with a slash and a new line, LIB with a zero.
                let end = rest.iter().position(|byte| matches!(byte, 0 | b'\n'));
                &rest[..end.unwrap_or(rest.len())]
            }
            None => short,
        };
        let name = name.strip_suffix(b"/").unwrap_or(name);
        // The end of a path says more than its start.
        let name = &name[name.len().saturating_sub(MAX_MEMBER)..];
        member.name[..name.len()].copy_from_slice(name);
        member.len = name.len();
        member
    }
}

#[derive(Default)]
struct Member {
    at: u64,
    /// There is a header at `at`.
    valid: bool,
    name: [u8; MAX_MEMBER],
    len: usize,
}

/// Read document bytes until `to` is full or the file ends.
fn fill(offset: u64, to: &mut [u8]) -> usize {
    let mut len = 0;
    while len < to.len() {
        let Some(at) = offset
            .checked_add(len as u64)
            .and_then(|at| i64::try_from(at).ok())
        else {
            break;
        };
        let free = &mut to[len..];
        // SAFETY: the host writes at most `free.len()` bytes.
        let count = unsafe { read(at, free.as_mut_ptr(), free.len() as i32) };
        if count <= 0 {
            break;
        }
        len += count as usize;
    }
    len
}

/// The header of a member at this offset.
fn header(at: u64) -> Option<[u8; HEADER]> {
    let mut header = [0; HEADER];
    (fill(at, &mut header) == HEADER && header[58..] == *b"`\n").then_some(header)
}

fn decimal(field: &[u8]) -> Option<u64> {
    let field = field.trim_ascii_end();
    if field.is_empty() {
        return None;
    }
    field.iter().try_fold(0_u64, |value, byte| {
        let digit = byte.wrapping_sub(b'0');
        if digit > 9 {
            return None;
        }
        value.checked_mul(10)?.checked_add(digit.into())
    })
}

fn big(table: &[u8], at: usize, width: usize) -> Option<u64> {
    let bytes = table.get(at..at.checked_add(width)?)?;
    Some(
        bytes
            .iter()
            .fold(0, |value, &byte| value << 8 | u64::from(byte)),
    )
}

fn little(table: &[u8], at: usize, width: usize) -> Option<u64> {
    let bytes = table.get(at..at.checked_add(width)?)?;
    Some(
        bytes
            .iter()
            .rev()
            .fold(0, |value, &byte| value << 8 | u64::from(byte)),
    )
}

fn trim_zeros(name: &[u8]) -> &[u8] {
    let end = name.iter().position(|&byte| byte == 0);
    &name[..end.unwrap_or(name.len())]
}

/// Whether `name` has `part` in it, in upper or lower case.
fn contains(name: &[u8], part: &[u8]) -> bool {
    part.is_empty()
        || name
            .windows(part.len())
            .any(|window| window.eq_ignore_ascii_case(part))
}

struct Text<'a> {
    buffer: &'a mut [u8],
    len: usize,
}

impl Text<'_> {
    fn put(&mut self, bytes: &[u8]) {
        if let Some(slot) = self.buffer.get_mut(self.len..self.len + bytes.len()) {
            slot.copy_from_slice(bytes);
            self.len += bytes.len();
        }
    }

    /// The host takes only text, and a damaged library can have anything.
    fn printable(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.put(&[if matches!(byte, b' '..=b'~') {
                byte
            } else {
                b'?'
            }]);
        }
    }

    /// A symbol and its member. The row goes to the header of the member.
    fn row(&mut self, symbol: &[u8], member: &Member) {
        if member.valid {
            self.put(b"G ");
            self.number(member.at as usize);
            self.put(b" ");
            self.number(HEADER);
            self.put(b" ");
        } else {
            self.put(b"V ");
        }
        if symbol.len() > MAX_SYMBOL {
            self.printable(&symbol[..MAX_SYMBOL - 2]);
            self.put(b"..");
        } else {
            self.printable(symbol);
        }
        for _ in symbol.len()..COLUMN {
            self.put(b" ");
        }
        self.put(b"  ");
        self.printable(&member.name[..member.len]);
        self.put(b"\n");
    }

    fn number(&mut self, mut value: usize) {
        let mut digits = [0; 20];
        let mut first = digits.len();
        loop {
            first -= 1;
            digits[first] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        self.put(&digits[first..]);
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
