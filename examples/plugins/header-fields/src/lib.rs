//! Example hiewbie format-view plugin, plugin ABI 2.
//!
//! The manifest line `contributes=format-view@2` gives F8 the screens of this
//! module for an HDF1 file, a toy format made up for this example:
//!
//! ```text
//! offset 0   4 bytes   "HDF1"
//! offset 4   1 byte    version, 1 to 255
//! offset 5   1 byte    flags: bit 0 payload checksum, bit 1 read-only,
//!                      bit 2 debug build; bits 3 to 7 are reserved
//! offset 6   2 bytes   load address, big endian
//! offset 8   16 bytes  title, ASCII padded with zero bytes
//! offset 24  1 byte    region: 0 any, 1 Japan, 2 Americas, 3 Europe
//! offset 25  3 bytes   reserved
//! offset 28  2 bytes   payload length, little endian
//! offset 30  2 bytes   checksum: the sum of bytes 0 to 29, little endian
//! offset 32            the payload
//! ```
//!
//! F8 calls `hiewbie_screen(length)`, and every key calls
//! `hiewbie_event(value, key)`. Each reply is the whole screen in the records
//! of ADR 0015. The editor draws the windows in the forms of HIEW and owns
//! the prompt and the review, so the module sends only what they show:
//!
//! ```text
//! W fields 76 14                       HIEW's header list, 76 by 14 cells
//! R 0 plain 00000000: Magic   HDF1     a line that shows row 0
//! R 1 selected 00000004: Version  1    the row under the cursor
//! K 3 Edit|Enter a new value           a function key
//! N HDF1 header, version 1             the status row
//! I 2 text 76  Load address |Value|8000    asks for a value
//! ```
//!
//! The editor passes the answer of a prompt to `hiewbie_input` and calls
//! `hiewbie_event(prompt, 4107)`. The module answers with the bytes to
//! change, the field and the new checksum, which the user reviews as one
//! edit:
//!
//! ```text
//! E 6 1234
//! E 30 9702
//! Q  Load address changes, and the checksum follows it
//! ```
//!
//! The command `fields` lists the same fields as rows. Build with
//! `examples/plugins/build.sh`; the script packs the module and
//! `header-fields.manifest` into `header-fields.hxe`.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const MAX_OUTPUT: usize = 8192;
const HEADER: usize = 32;
/// The bytes that the checksum adds up.
const SUMMED: usize = 30;
const MAX_FIELD: usize = 16;
const MAX_ANSWER: usize = 256;

// The keys of `hiewbie_event`. A function key is 256 and its number.
const KEY_ENTER: i32 = 13;
const KEY_ESCAPE: i32 = 27;
const KEY_F3: i32 = 256 + 3;
const KEY_F8: i32 = 256 + 8;
const KEY_UP: i32 = 4097;
const KEY_DOWN: i32 = 4098;
const KEY_PAGE_UP: i32 = 4101;
const KEY_PAGE_DOWN: i32 = 4102;
const KEY_HOME: i32 = 4103;
const KEY_END: i32 = 4104;
/// A click on row `value`, and a double click.
const KEY_SELECT: i32 = 4105;
const KEY_OPEN: i32 = 4106;
/// The answer of prompt `value`.
const KEY_ANSWER: i32 = 4107;

/// `hiewbie.context` kind of the rows of the user's screen.
const CONTEXT_ROWS: i32 = 8;
/// Rows that the frame and the margin of a window take.
const FRAME_ROWS: usize = 4;

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    /// Copy up to `len` document bytes from `offset` to `to` and return the
    /// number of copied bytes.
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
    /// The length of the document.
    fn document_len() -> i64;
    /// A value of the editor's context; -1 when it has none.
    fn context(kind: i32) -> i64;
}

static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];
/// The answer of a prompt.
static mut ANSWER: [u8; MAX_ANSWER] = [0; MAX_ANSWER];
static mut ANSWER_LEN: usize = 0;
/// What is on the screen between two keys.
static mut STATE: State = State {
    page: 0,
    rows: [0; PAGE_ROWS.len()],
    option: None,
};

struct State {
    page: usize,
    /// The selected row of each page.
    rows: [usize; PAGE_ROWS.len()],
    /// The list of regions is open, with this one selected.
    option: Option<usize>,
}

/// The rows of the header page and of its two child pages.
const PAGE_ROWS: [usize; 3] = [10, 4, 4];
/// The first field is row 1 of the header page.
const FIRST_FIELD: usize = 1;
const ROW_FLAGS: usize = 8;
const ROW_CHECKSUM: usize = 9;

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    2
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(OUTPUT).cast()
}

/// Where the editor writes the answer of a prompt.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_input(len: i32) -> *mut u8 {
    // SAFETY: the host calls one export at a time, on one thread.
    unsafe { ANSWER_LEN = (len.max(0) as usize).min(MAX_ANSWER) };
    addr_of_mut!(ANSWER).cast()
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    LittleEndian,
    BigEndian,
    Bits,
    Text,
    Region,
}

/// One field of the header.
struct Field {
    offset: usize,
    len: usize,
    kind: Kind,
    name: &'static [u8],
}

const fn field(offset: usize, len: usize, kind: Kind, name: &'static [u8]) -> Field {
    Field { offset, len, kind, name }
}

const FIELDS: [Field; 6] = [
    field(4, 1, Kind::LittleEndian, b"Version"),
    field(5, 1, Kind::Bits, b"Flags"),
    field(6, 2, Kind::BigEndian, b"Load address"),
    field(8, 16, Kind::Text, b"Title"),
    field(24, 1, Kind::Region, b"Region"),
    field(28, 2, Kind::LittleEndian, b"Payload length"),
];

const REGIONS: [&[u8]; 4] = [b"Any", b"Japan", b"Americas", b"Europe"];
const FLAGS: [&[u8]; 3] = [b"Payload checksum", b"Read-only", b"Debug build"];
/// F8 again leaves the view for the editor's own header page of the file.
const HEADER_KEY: &[u8] = b"K 8 Header|Show the editor's own header page for this file\n";
const NOT_HDF1: &[u8] = b"This file is not an HDF1 file";

/// The header, when the document is an HDF1 file.
struct Header {
    bytes: [u8; HEADER],
    length: u64,
}

impl Header {
    fn read() -> Option<Self> {
        // SAFETY: an import without memory arguments.
        let length = u64::try_from(unsafe { document_len() }).ok()?;
        let mut bytes = [0; HEADER];
        // SAFETY: the host writes up to `HEADER` bytes to `bytes`.
        let copied = unsafe { read(0, bytes.as_mut_ptr(), HEADER as i32) };
        (copied == HEADER as i32 && &bytes[..4] == b"HDF1").then_some(Self { bytes, length })
    }

    fn stored(&self) -> u16 {
        u16::from_le_bytes([self.bytes[30], self.bytes[31]])
    }

    fn payload(&self) -> u16 {
        u16::from_le_bytes([self.bytes[28], self.bytes[29]])
    }

    fn region(&self) -> usize {
        usize::from(self.bytes[24])
    }
}

fn checksum(bytes: &[u8]) -> u16 {
    bytes[..SUMMED]
        .iter()
        .fold(0u16, |sum, byte| sum.wrapping_add(u16::from(*byte)))
}

/// The value of a field as its row and its prompt show it.
fn value(out: &mut Writer<'_>, header: &Header, field: usize) {
    let bytes = &header.bytes;
    match field {
        0 => out.number(u64::from(bytes[4])),
        1 => out.bits(bytes[5]),
        2 => out.hex(u64::from(u16::from_be_bytes([bytes[6], bytes[7]])), 4),
        3 => {
            for &byte in bytes[8..24].iter().take_while(|byte| **byte != 0) {
                out.text(&[if byte.is_ascii_graphic() || byte == b' ' { byte } else { b'.' }]);
            }
        }
        4 => out.text(REGIONS.get(header.region()).copied().unwrap_or(b"Unknown")),
        _ => out.hex(u64::from(header.payload()), 4),
    }
}

/// The label of a row, padded to `width` columns.
fn label(out: &mut Writer<'_>, name: &[u8], width: usize) {
    out.text(name);
    for _ in name.len()..width {
        out.text(b" ");
    }
}

fn checksum_text(out: &mut Writer<'_>, header: &Header) {
    let computed = checksum(&header.bytes);
    out.hex(u64::from(header.stored()), 4);
    if computed == header.stored() {
        out.text(b" correct");
    } else {
        out.text(b" wrong, ");
        out.hex(u64::from(computed), 4);
        out.text(b" expected");
    }
}

/// The offset of the bytes that a row shows, for its first column and Enter.
fn row_offset(page: usize, row: usize) -> Option<u64> {
    match (page, row) {
        (0, 0) | (2, 1) => Some(0),
        (0, 7) | (2, 0) => Some(30),
        (0, _) => Some(row_field(page, row)?.1.offset as u64),
        (1, _) => Some(5),
        _ => None,
    }
}

/// The field of a row of the header page.
fn row_field(page: usize, row: usize) -> Option<(usize, &'static Field)> {
    let index = row.checked_sub(FIRST_FIELD).filter(|_| page == 0)?;
    Some((index, FIELDS.get(index)?))
}

/// The text of a row in the form of HIEW's header list: the offset, the name
/// and the value.
fn row_text(out: &mut Writer<'_>, header: &Header, page: usize, row: usize) {
    match row_offset(page, row) {
        Some(offset) => {
            out.hex(offset, 8);
            out.text(b": ");
        }
        None => out.text(b"          "),
    }
    let flags = header.bytes[5];
    match (page, row) {
        (0, 0) => out.text(b"Magic           HDF1"),
        (0, 7) => {
            label(out, b"Checksum", 16);
            checksum_text(out, header);
        }
        (0, ROW_FLAGS) => out.text("Flag bits \u{25ba}".as_bytes()),
        (0, ROW_CHECKSUM) => out.text("Checksum \u{25ba}".as_bytes()),
        (0, _) => {
            if let Some((index, field)) = row_field(page, row) {
                label(out, field.name, 16);
                value(out, header, index);
            }
        }
        (1, 3) => {
            label(out, b"Bits 3-7  Reserved", 28);
            out.text(if flags >> 3 == 0 { b"zero" } else { b"not zero" });
        }
        (1, _) => {
            out.text(b"Bit ");
            out.number(row as u64);
            out.text(b"     ");
            label(out, FLAGS[row], 18);
            out.text(if flags & (1 << row) != 0 { b"set" } else { b"clear" });
        }
        (_, 0) => {
            out.text(b"Stored    ");
            out.hex(u64::from(header.stored()), 4);
        }
        (_, 1) => {
            out.text(b"Computed  ");
            out.hex(u64::from(checksum(&header.bytes)), 4);
        }
        (_, 2) => out.text(b"The sum of bytes 0 to 29, modulo 10000h"),
        _ => out.text(b"Editing a field on the header page updates it"),
    }
}

fn summary(out: &mut Writer<'_>, header: &Header, page: usize) {
    match page {
        0 => {
            out.text(b"HDF1 header, version ");
            out.number(u64::from(header.bytes[4]));
        }
        1 => {
            out.text(b"Flags ");
            out.bits(header.bytes[5]);
        }
        _ => {
            out.text(b"Checksum ");
            checksum_text(out, header);
        }
    }
}

/// A window with one line for each of `count` rows, or as many as fit.
fn window(
    out: &mut Writer<'_>,
    head: &[u8],
    count: usize,
    selected: usize,
    mut line: impl FnMut(&mut Writer<'_>, usize),
) {
    // SAFETY: an import without memory arguments.
    let screen = usize::try_from(unsafe { context(CONTEXT_ROWS) }).unwrap_or(0);
    // As HIEW's lists: four rows of the screen stay visible, and the list
    // scrolls when the cursor leaves its last row.
    let height = count.min(screen.saturating_sub(4 + FRAME_ROWS)).max(1);
    let first = (selected + 1).saturating_sub(height);
    out.text(b"W ");
    let mut parts = head.splitn(2, |byte| *byte == b'|');
    out.text(parts.next().unwrap_or(b""));
    out.text(b" ");
    out.number((height + FRAME_ROWS) as u64);
    if let Some(title) = parts.next() {
        out.text(b" ");
        out.text(title);
    }
    out.text(b"\n");
    for row in first..(first + height).min(count) {
        out.text(b"R ");
        out.number(row as u64);
        out.text(if row == selected { b" selected " } else { b" plain " });
        line(out, row);
        out.text(b"\n");
    }
}

/// The windows and the keys.
fn draw(out: &mut Writer<'_>, state: &State) {
    let Some(header) = Header::read() else {
        out.text(b"W fields 76 5\nT plain ");
        out.text(NOT_HDF1);
        out.text(b"\n");
        out.text(HEADER_KEY);
        return;
    };
    let (page, row) = (state.page, state.rows[state.page]);
    window(out, b"fields 76", PAGE_ROWS[page], row, |out, row| {
        row_text(out, &header, page, row);
    });
    if let Some(option) = state.option {
        window(out, b"list 26| Region ", REGIONS.len(), option, |out, region| {
            out.text(REGIONS[region]);
        });
        return;
    }
    if page == 0 {
        out.text(if row_field(page, row).is_some() {
            b"K 3 Edit|Enter a new value for the field\n"
        } else {
            b"U 3 Edit|This row has no field\n"
        });
    }
    out.text(HEADER_KEY);
}

/// The status row says what the page shows. With a proposal, the editor says
/// there which bytes it staged, so the reply leaves the row to it.
fn status(out: &mut Writer<'_>, state: &State) {
    out.text(b"N ");
    match Header::read() {
        Some(header) => summary(out, &header, state.page),
        None => out.text(b"Not an HDF1 file"),
    }
    out.text(b"\n");
}

/// The first screen. F8 starts on the header page again.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_screen(_length: i64) -> i32 {
    let state = state();
    state.page = 0;
    state.option = None;
    reply(state, |_| {})
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_event(item: i32, key: i32) -> i32 {
    let state = state();
    let item = usize::try_from(item).unwrap_or(0);
    let Some(header) = Header::read() else {
        return reply(state, |out| {
            match key {
                KEY_ESCAPE => out.leave(b"A close\n"),
                KEY_F8 => out.leave(b"A header\n"),
                _ => {}
            }
        });
    };
    if key == KEY_ANSWER {
        // SAFETY: the host wrote `ANSWER_LEN` bytes before this call and calls
        // one export at a time, on one thread.
        let (answer, len) = unsafe { (&*addr_of!(ANSWER), ANSWER_LEN) };
        let mut bytes = [0; MAX_FIELD];
        return reply(state, |out| match FIELDS.get(item) {
            Some(field) => match encode(field, &answer[..len], &mut bytes) {
                Ok(()) => propose(out, &header, field, &bytes[..field.len]),
                Err(reason) => alert(out, reason),
            },
            None => alert(out, b"Unknown field"),
        });
    }
    if let Some(option) = state.option {
        return region_key(state, &header, option, item, key);
    }
    let page = state.page;
    let selected = &mut state.rows[page];
    if let Some(row) = moved(key, item, *selected, PAGE_ROWS[page]) {
        *selected = row;
    }
    let row = *selected;
    match key {
        KEY_ESCAPE if page != 0 => state.page = 0,
        KEY_ESCAPE => return reply(state, |out| out.leave(b"A close\n")),
        KEY_F8 => return reply(state, |out| out.leave(b"A header\n")),
        KEY_ENTER | KEY_OPEN if page == 0 && row >= ROW_FLAGS => {
            state.page = row - ROW_FLAGS + 1;
        }
        KEY_ENTER | KEY_OPEN => {
            return reply(state, |out| {
                if let Some(offset) = row_offset(page, row) {
                    out.leave(b"A offset ");
                    out.number(offset);
                    out.text(b" keep\n");
                }
            });
        }
        KEY_F3 => match row_field(page, row) {
            Some((_, field)) if field.kind == Kind::Region => {
                state.option = Some(header.region().min(REGIONS.len() - 1));
            }
            Some((index, field)) => {
                return reply(state, |out| {
                    out.text(b"I ");
                    out.number(index as u64);
                    out.text(b" text 76  ");
                    out.text(field.name);
                    out.text(b" |Value|");
                    value(out, &header, index);
                    out.text(b"\n");
                });
            }
            None => {}
        },
        _ => {}
    }
    reply(state, |_| {})
}

/// A key in the list of regions.
fn region_key(state: &mut State, header: &Header, option: usize, item: usize, key: i32) -> i32 {
    let option = moved(key, item, option, REGIONS.len()).unwrap_or(option);
    state.option = Some(option);
    match key {
        KEY_ESCAPE => state.option = None,
        KEY_ENTER | KEY_OPEN => {
            state.option = None;
            return reply(state, |out| {
                for field in FIELDS.iter().filter(|field| field.kind == Kind::Region) {
                    propose(out, header, field, &[option as u8]);
                }
            });
        }
        _ => {}
    }
    reply(state, |_| {})
}

/// Where a key moves the selection of a list of `count` rows.
fn moved(key: i32, item: usize, row: usize, count: usize) -> Option<usize> {
    const PAGE: usize = 8;
    let last = count - 1;
    Some(match key {
        KEY_UP => row.saturating_sub(1),
        KEY_DOWN => (row + 1).min(last),
        KEY_PAGE_UP => row.saturating_sub(PAGE),
        KEY_PAGE_DOWN => (row + PAGE).min(last),
        KEY_HOME => 0,
        KEY_END => last,
        KEY_SELECT | KEY_OPEN => item.min(last),
        _ => return None,
    })
}

/// The bytes of the value that the user typed: a hexadecimal number, or
/// decimal with the suffix `t`; binary digits; or the text itself.
fn encode(field: &Field, answer: &[u8], to: &mut [u8; MAX_FIELD]) -> Result<(), &'static [u8]> {
    const NUMBER: &[u8] = b"Enter a hexadecimal number, or decimal with the suffix t";
    const LARGE: &[u8] = b"The value is too large for the field";
    let (digits, radix) = match (field.kind, answer.split_last()) {
        (Kind::Text, _) => {
            if answer.len() > field.len {
                return Err(b"The text is longer than the field");
            }
            to[..answer.len()].copy_from_slice(answer);
            return Ok(());
        }
        (Kind::Bits, _) if answer.len() != 8 => return Err(b"Enter eight binary digits"),
        (Kind::Bits, _) => (answer, 2),
        (_, Some((b't' | b'T', digits))) => (digits, 10),
        _ => (answer, 16),
    };
    if digits.is_empty() {
        return Err(NUMBER);
    }
    let mut value = 0u32;
    for &digit in digits {
        let digit = char::from(digit).to_digit(radix).ok_or(NUMBER)?;
        value = value * radix + digit;
        if value >> (8 * field.len) != 0 {
            return Err(LARGE);
        }
    }
    let bytes = value.to_le_bytes();
    for index in 0..field.len {
        to[index] = match field.kind {
            Kind::BigEndian => bytes[field.len - 1 - index],
            _ => bytes[index],
        };
    }
    Ok(())
}

fn alert(out: &mut Writer<'_>, reason: &[u8]) {
    out.text(b"X ");
    out.text(reason);
    out.text(b"\n");
}

/// The bytes that the new value of `field` changes, or why there are none.
fn propose(out: &mut Writer<'_>, header: &Header, field: &Field, value: &[u8]) {
    let refusal: Option<&[u8]> = match field.offset {
        4 if value[0] == 0 => Some(b"Version 0 is not valid; nothing changed"),
        5 if value[0] >> 3 != 0 => Some(b"Bits 3 to 7 are reserved; nothing changed"),
        28 if u64::from(u16::from_le_bytes([value[0], value[1]]))
            > header.length.saturating_sub(HEADER as u64) =>
        {
            Some(b"The payload is longer than the file; nothing changed")
        }
        _ => None,
    };
    if let Some(refusal) = refusal {
        return alert(out, refusal);
    }
    let mut edited = header.bytes;
    edited[field.offset..field.offset + field.len].copy_from_slice(value);
    if edited == header.bytes {
        return out.text(b"M The value is already there\n");
    }
    let sum = checksum(&edited).to_le_bytes();
    out.summary = false;
    out.text(b"E ");
    out.number(field.offset as u64);
    out.text(b" ");
    for byte in value {
        out.hex(u64::from(*byte), 2);
    }
    out.text(b"\n");
    if sum != [header.bytes[30], header.bytes[31]] {
        out.text(b"E 30 ");
        out.hex(u64::from(sum[0]), 2);
        out.hex(u64::from(sum[1]), 2);
        out.text(b"\n");
    }
    out.text(b"Q  ");
    out.text(field.name);
    out.text(b" changes, and the checksum follows it\n");
}

/// The screen, and after it what `more` asks the editor for.
fn reply(state: &State, more: impl FnOnce(&mut Writer<'_>)) -> i32 {
    let mut out = writer();
    draw(&mut out, state);
    more(&mut out);
    if out.summary {
        status(&mut out, state);
    }
    out.len as i32
}

fn state() -> &'static mut State {
    // SAFETY: the host calls one export at a time, on one thread, and each
    // export takes the state once.
    unsafe { &mut *addr_of_mut!(STATE) }
}

/// The command `fields`: the header as rows that go to their bytes.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    let mut out = writer();
    let Some(header) = Header::read() else {
        out.text(b"V This file is not an HDF1 file\nM Not an HDF1 file\n");
        return out.len as i32;
    };
    for (index, field) in FIELDS.iter().enumerate() {
        out.text(b"G ");
        out.number(field.offset as u64);
        out.text(b" ");
        out.number(field.len as u64);
        out.text(b" ");
        label(&mut out, field.name, 16);
        value(&mut out, &header, index);
        out.text(b"\n");
    }
    out.text(b"G 30 2 ");
    label(&mut out, b"Checksum", 16);
    checksum_text(&mut out, &header);
    out.text(b"\nM ");
    summary(&mut out, &header, 0);
    out.text(b"\n");
    out.len as i32
}

fn writer() -> Writer<'static> {
    // SAFETY: the host calls one export at a time, on one thread, and does
    // not touch guest memory during a call.
    Writer {
        bytes: unsafe { &mut *addr_of_mut!(OUTPUT) },
        len: 0,
        summary: true,
    }
}

/// Text that stops at the end of its buffer.
struct Writer<'a> {
    bytes: &'a mut [u8],
    len: usize,
    /// The status row has the summary. A review has its own text, and the
    /// editor would keep the summary after the screen is gone.
    summary: bool,
}

impl Writer<'_> {
    /// Start an action that closes the screen.
    fn leave(&mut self, action: &[u8]) {
        self.summary = false;
        self.text(action);
    }

    fn text(&mut self, text: &[u8]) {
        for &byte in text {
            if let Some(slot) = self.bytes.get_mut(self.len) {
                *slot = byte;
                self.len += 1;
            }
        }
    }

    fn number(&mut self, mut value: u64) {
        let mut digits = [0; 20];
        let mut start = digits.len();
        loop {
            start -= 1;
            digits[start] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        self.text(&digits[start..]);
    }

    /// `digits` uppercase hexadecimal digits.
    fn hex(&mut self, value: u64, digits: u32) {
        for digit in (0..digits).rev() {
            self.text(&[b"0123456789ABCDEF"[(value >> (4 * digit)) as usize & 15]]);
        }
    }

    /// Eight binary digits, the highest bit first.
    fn bits(&mut self, value: u8) {
        for bit in (0..8).rev() {
            self.text(if value & (1 << bit) != 0 { b"1" } else { b"0" });
        }
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
