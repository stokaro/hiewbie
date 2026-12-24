//! The F8 screens (ADR 0015, format-view point 2): the cartridge header and,
//! over it, the list of the load addresses.
//!
//! The editor calls the plugin once per key. Every call reads the header again,
//! so a screen never shows bytes that have changed since.

use std::fmt::Write;

use hiewbie_decoder_guest::{Code, Instruction, Status};

use crate::header::{FIXED, Header, Load};
use crate::{Source, decode, map};

const HEADER_COLUMNS: u16 = 74;
const LIST_COLUMNS: u16 = 34;
/// The rows that the frame of a window and its margin take.
const FRAME: u16 = 4;

/// What the user did, as the editor reports it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    /// The editor needs the windows again, or the key has no meaning here.
    Redraw,
    Enter,
    Escape,
    /// The list has two rows, so each key that moves goes to one of them.
    First,
    Last,
    Function(u8),
    Select(usize),
    Open(usize),
}

/// What the editor shows around the screen.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub rows: u16,
    /// The bank that the user selected in the slot of the address map.
    pub selected: Option<u64>,
}

#[derive(Default)]
pub struct Panel {
    /// The list of the load addresses is open, with its selected row.
    list: Option<usize>,
}

impl Panel {
    /// F8: show the header.
    pub fn open(&mut self, source: &mut dyn Source, view: View) -> String {
        self.list = None;
        self.press(source, view, Key::Redraw)
    }

    pub fn press(&mut self, source: &mut dyn Source, view: View, key: Key) -> String {
        let header = match Header::read(source) {
            Ok(header) => header,
            Err(error) => return format!("A close\nN {error}\n"),
        };
        let load = header.load(view.selected);
        let action = self.handle(&header, load, key);
        let mut out = String::new();
        fields(&mut out, &header, load, view);
        if let Some(selected) = self.list {
            loads(&mut out, selected);
        }
        self.keys(&mut out, &header);
        out.push_str(&action);
        out
    }

    /// Change the state. Returns the record of what the editor does, if any.
    fn handle(&mut self, header: &Header, load: Load, key: Key) -> String {
        if key == Key::Function(5) {
            return format!("A offset {} keep\n", header.entry(load));
        }
        let Some(selected) = self.list else {
            return match key {
                Key::Escape => "A close\n".into(),
                Key::Function(4) => "A offset 0 keep\n".into(),
                Key::Function(6) if header.can_multiboot() => {
                    self.list = Some(load as usize);
                    String::new()
                }
                _ => String::new(),
            };
        };
        let last = Load::ALL.len() - 1;
        let (row, take) = match key {
            Key::Escape | Key::Function(8) => {
                self.list = None;
                return String::new();
            }
            Key::First => (0, false),
            Key::Last => (last, false),
            Key::Select(row) => (row, false),
            Key::Open(row) => (row, true),
            Key::Enter => (selected, true),
            Key::Redraw | Key::Function(_) => (selected, false),
        };
        let row = row.min(last);
        if take {
            self.list = None;
            return format!("A bank {} {row}\n", map::SLOT);
        }
        self.list = Some(row);
        String::new()
    }

    fn keys(&self, out: &mut String, header: &Header) {
        let entry = "K 5 Entry|Go to the entry point in the current mode\n";
        if self.list.is_some() {
            out.push_str(entry);
            out.push_str("K 8 Header|Return to the cartridge header\n");
            return;
        }
        out.push_str("K 4 GoHdr|Go to the cartridge header in the current mode\n");
        out.push_str(entry);
        out.push_str(if header.can_multiboot() {
            "K 6 Load|Select the load address of the file\n"
        } else {
            "U 6 Load|A multiboot image has at most 256 KiB\n"
        });
    }
}

/// The rows that a window of `rows` rows has for text. The key bar is never
/// covered, and a very low window has no margin.
fn body(rows: u16, view: View) -> usize {
    let height = usize::from(rows.min(view.rows.saturating_sub(1)));
    height.saturating_sub(if height >= 5 { 4 } else { 2 })
}

/// `text` as printable ASCII.
fn printable(text: &[u8]) -> String {
    let end = text
        .iter()
        .rposition(|byte| !matches!(byte, 0 | b' '))
        .map_or(0, |last| last + 1);
    text[..end]
        .iter()
        .map(|byte| match byte {
            b' '..=b'~' => char::from(*byte),
            _ => '.',
        })
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        let space = if out.is_empty() { "" } else { " " };
        let _ = write!(out, "{space}{byte:02X}");
        out
    })
}

/// The instruction at the start of the header.
fn entry(header: &Header, load: Load) -> String {
    let mut row = Instruction::new();
    let code = Code {
        bytes: header.field(0, 4),
        before: &[],
        previous: None,
        address: load.base().into(),
        profile: None,
        big_endian: false,
    };
    decode::arm(&code, &mut row);
    if row.status() == Status::Ok {
        row.text().into()
    } else {
        "no instruction".into()
    }
}

fn size(bytes: u64) -> String {
    if bytes.is_multiple_of(1024) {
        format!("{} KiB", bytes / 1024)
    } else {
        format!("{bytes} bytes")
    }
}

/// The language and region of the last letter of a game code.
const fn destination(letter: u8) -> &'static str {
    match letter {
        b'J' => ", Japan",
        b'E' => ", USA",
        b'P' => ", Europe",
        b'D' => ", German",
        b'F' => ", French",
        b'I' => ", Italian",
        b'S' => ", Spanish",
        _ => "",
    }
}

/// The result of a check, and the mark of a wrong value.
fn check(found: u8, expected: u8, wrong: &str) -> (char, String) {
    if found == expected {
        (' ', "correct".into())
    } else {
        ('!', format!("WRONG, {wrong} {expected:02X}"))
    }
}

fn fields(out: &mut String, header: &Header, load: Load, view: View) {
    let (fixed_mark, fixed) = check(header.byte(0xb2), FIXED, "every header has");
    let (sum_mark, sum) = check(header.byte(0xbd), header.sum(), "the bytes give");
    let code = header.field(0xac, 4);
    let game = printable(code) + destination(header.byte(0xaf));
    let maker = printable(header.field(0xb0, 2));
    let unit = match header.byte(0xb3) {
        0 => "Game Boy Advance",
        _ => "unknown",
    };
    let version = header.byte(0xbc).to_string();
    let field = |mark: char, at: usize, len: usize, name: &str, value: &str| {
        let bytes = hex(header.field(at, len));
        format!("{mark}{at:04X}  {name:<16} {bytes:<12} {value}")
    };
    let rows = [
        field(' ', 0x00, 4, "Entry point", &entry(header, load)),
        format!(
            " 00A0  {:<16} {}",
            "Title",
            printable(header.field(0xa0, 12))
        ),
        field(' ', 0xac, 4, "Game code", &game),
        field(' ', 0xb0, 2, "Maker code", &maker),
        field(fixed_mark, 0xb2, 1, "Fixed value", &fixed),
        field(' ', 0xb3, 1, "Unit code", unit),
        field(' ', 0xbc, 1, "Version", &version),
        field(sum_mark, 0xbd, 1, "Header checksum", &sum),
        String::new(),
        format!(" File  {}", size(header.len)),
        format!(" Load  {:08X}  {}", load.base(), load.name()),
    ];
    let height = rows.len() as u16 + FRAME;
    let _ = writeln!(
        out,
        "W dialog {HEADER_COLUMNS} {height}  Game Boy Advance cartridge "
    );
    for row in rows.iter().take(body(height, view)) {
        let _ = writeln!(out, "T plain {}", row.trim_end());
    }
}

fn loads(out: &mut String, selected: usize) {
    let height = Load::ALL.len() as u16 + FRAME;
    let _ = writeln!(out, "W list {LIST_COLUMNS} {height}  Load address ");
    for (row, load) in Load::ALL.into_iter().enumerate() {
        let role = if row == selected { "selected" } else { "plain" };
        let _ = writeln!(out, "R {row} {role} {:08X}  {}", load.base(), load.name());
    }
}
