//! The F8 screens (ADR 0015, format-view point 2): the cartridge header and,
//! over it, the table of the banks.
//!
//! The editor calls the plugin once per key. Every call reads the header again,
//! so a screen never shows bytes that have changed since.

use std::fmt::{Display, Write};

use hiewbie_decoder_guest::{Code, Instruction, Status};

use crate::Source;
use crate::cartridge::{Cartridge, ENTRY, Mapper};
use crate::{decode, map};

const HEADER_COLUMNS: u16 = 74;
const BANKS_COLUMNS: u16 = 62;
/// The rows that the frame of a window and its margin take.
const FRAME: u16 = 4;
/// The columns that the frame of a window and its margin take: of the header,
/// and of the table, whose rows have a space on both sides.
const HEADER_FRAME: u16 = 6;
const BANKS_FRAME: u16 = 8;
/// The columns in front of the value of a header field, and those for it.
const LABEL: u16 = 37;
const VALUE: u16 = HEADER_COLUMNS - HEADER_FRAME - LABEL;
/// The bank table shows at most this many rows.
const BANK_ROWS: u16 = 12;

/// What the user did, as the editor reports it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    /// The editor needs the windows again, or the key has no meaning here.
    Redraw,
    Enter,
    Escape,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Function(u8),
    Select(u64),
    Open(u64),
}

/// What the editor shows around the screen.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub columns: u16,
    pub rows: u16,
    /// Changes with every edit of the document.
    pub revision: u64,
    /// The bank that the user selected in the slot of the address map.
    pub bank: Option<u64>,
}

#[derive(Default)]
pub struct Panel {
    /// The bank table is open, with its selected row.
    banks: Option<u64>,
    /// The global checksum of a revision and length. The sum reads the whole
    /// file, so it is not made again for each key.
    sum: Option<(u64, u64, Option<u16>)>,
}

impl Panel {
    /// F8: show the header.
    pub fn open(&mut self, source: &mut dyn Source, view: View) -> String {
        self.banks = None;
        self.press(source, view, Key::Redraw)
    }

    pub fn press(&mut self, source: &mut dyn Source, view: View, key: Key) -> String {
        let read = Cartridge::read(source).and_then(|cartridge| {
            let sum = self.global_sum(&cartridge, source, view.revision)?;
            Ok((cartridge, sum))
        });
        let (cartridge, sum) = match read {
            Ok(read) => read,
            Err(error) => return format!("A close\nN {error}\n"),
        };
        let action = self.handle(&cartridge, view, key);
        let mut out = String::new();
        header(&mut out, &cartridge, sum, view);
        if let Some(selected) = self.banks {
            banks(&mut out, &cartridge, selected, view);
        }
        self.keys(&mut out, &cartridge);
        out.push_str(&action);
        out
    }

    fn global_sum(
        &mut self,
        cartridge: &Cartridge,
        source: &mut dyn Source,
        revision: u64,
    ) -> Result<Option<u16>, String> {
        match self.sum {
            Some((known, len, sum)) if (known, len) == (revision, cartridge.len) => Ok(sum),
            _ => {
                let sum = cartridge.global_sum(source)?;
                self.sum = Some((revision, cartridge.len, sum));
                Ok(sum)
            }
        }
    }

    /// Change the state. Returns the record of what the editor does, if any.
    fn handle(&mut self, cartridge: &Cartridge, view: View, key: Key) -> String {
        match key {
            Key::Function(4) if self.banks.is_none() => return "A offset 260 keep\n".into(),
            Key::Function(5) => return format!("A offset {ENTRY} keep\n"),
            _ => {}
        }
        let Some(selected) = self.banks else {
            match key {
                Key::Escape => return "A close\n".into(),
                Key::Function(6) if cartridge.mapper.switches() => {
                    let last = cartridge.banks() - 1;
                    self.banks = Some(view.bank.unwrap_or(1).min(last));
                }
                _ => {}
            }
            return String::new();
        };
        let last = cartridge.banks().saturating_sub(1);
        let page = u64::from(BANK_ROWS);
        let selected = match key {
            Key::Escape | Key::Function(8) => {
                self.banks = None;
                return String::new();
            }
            Key::Up => selected.saturating_sub(1),
            Key::Down => selected + 1,
            Key::PageUp => selected.saturating_sub(page),
            Key::PageDown => selected + page,
            Key::Home => 0,
            Key::End => last,
            Key::Select(bank) | Key::Open(bank) => bank,
            Key::Enter | Key::Redraw | Key::Function(_) => selected,
        }
        .min(last);
        self.banks = Some(selected);
        match key {
            Key::Enter | Key::Open(_) if cartridge.reaches(selected) => {
                format!("A bank {} {selected}\n", map::SLOT)
            }
            Key::Enter | Key::Open(_) => {
                format!("X The cartridge cannot show bank {selected} at 4000h\n")
            }
            Key::Function(4) => cartridge
                .bank(selected)
                .map_or_else(String::new, |part| format!("A offset {} hex\n", part.start)),
            _ => String::new(),
        }
    }

    fn keys(&self, out: &mut String, cartridge: &Cartridge) {
        let entry = "K 5 Entry|Go to the entry point in the current mode\n";
        if self.banks.is_some() {
            out.push_str("K 4 Bytes|Go to the selected bank in Hex\n");
            out.push_str(entry);
            out.push_str("K 8 Header|Return to the cartridge header\n");
            return;
        }
        out.push_str("K 4 GoHdr|Go to the cartridge header in the current mode\n");
        out.push_str(entry);
        out.push_str(match cartridge.mapper {
            Mapper::None => "U 6 Banks|This cartridge has no switchable bank\n",
            Mapper::Other => "U 6 Banks|The banks of this cartridge type are not supported\n",
            _ => "K 6 Banks|Select the bank at 4000h\n",
        });
    }
}

/// The rows that a window of `rows` rows has for text. The key bar is never
/// covered, and a very low window has no margin.
fn body(rows: u16, view: View) -> usize {
    let height = usize::from(rows.min(view.rows.saturating_sub(1)));
    height.saturating_sub(if height >= 5 { 4 } else { 2 })
}

/// `text` for a window of `columns` columns. A cut row ends in an arrow. The
/// text is ASCII.
fn fit(text: &str, columns: u16, frame: u16, view: View) -> String {
    let width = usize::from(columns.min(view.columns).saturating_sub(frame));
    let text = text.trim_end();
    if text.len() <= width {
        return text.into();
    }
    let kept = width.checked_sub(1).and_then(|end| text.get(..end));
    kept.map_or_else(String::new, |kept| format!("{kept}→"))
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

/// The instructions in the four bytes at 0100h, up to the last one that fits.
fn entry(cartridge: &Cartridge) -> String {
    let bytes = cartridge.field(ENTRY as usize, 4);
    let mut text = String::new();
    let mut at = 0;
    let mut row = Instruction::new();
    while at < bytes.len() {
        let code = Code {
            bytes: &bytes[at..],
            before: &[],
            previous: None,
            address: ENTRY + at as u64,
            profile: None,
            big_endian: false,
        };
        decode::decode(&code, &mut row);
        if row.status() != Status::Ok {
            break;
        }
        let comma = if at > 0 { ", " } else { "" };
        if text.len() + comma.len() + row.text().len() > usize::from(VALUE) {
            break;
        }
        text.push_str(comma);
        text.push_str(row.text());
        at += row.length().max(1);
    }
    text
}

fn size(bytes: u64) -> String {
    if bytes.is_multiple_of(1024) {
        format!("{} KiB", bytes / 1024)
    } else {
        format!("{bytes} bytes")
    }
}

/// The result of a checksum, and the mark of a wrong one.
fn check<T: PartialEq + Display>(expected: Option<(bool, T)>) -> (char, String) {
    match expected {
        Some((true, _)) => (' ', "correct".into()),
        Some((false, expected)) => ('!', format!("WRONG, the bytes give {expected}")),
        None => (' ', "not checked, larger than 8 MiB".into()),
    }
}

fn header(out: &mut String, cartridge: &Cartridge, sum: Option<u16>, view: View) {
    let byte = |at| cartridge.byte(at);
    let color = match byte(0x143) {
        0x80 => "Game Boy and Game Boy Color",
        0xc0 => "Game Boy Color only",
        flag if flag & 0x80 != 0 => "Game Boy Color, unusual value",
        _ => "Game Boy",
    };
    let old_licensee = byte(0x14b);
    let super_game_boy = match (byte(0x146), old_licensee) {
        (3, 0x33) => "uses its functions",
        (3, _) => "ignored, old licensee is not 33",
        _ => "no functions",
    };
    let licensee = if old_licensee == 0x33 {
        "the new code applies"
    } else {
        "the new code does not apply"
    };
    let rom = cartridge.declared().map_or_else(
        || "unknown".into(),
        |len| format!("{}, {} banks", size(len), len / crate::cartridge::BANK),
    );
    let ram = match (cartridge.mapper, byte(0x149)) {
        (Mapper::Mbc2, _) => "512 half bytes in the MBC2",
        (_, 0) => "none",
        (_, 2) => "8 KiB",
        (_, 3) => "32 KiB, 4 banks",
        (_, 4) => "128 KiB, 16 banks",
        (_, 5) => "64 KiB, 8 banks",
        _ => "unknown",
    };
    let destination = match byte(0x14a) {
        0 => "Japan",
        1 => "outside Japan",
        _ => "unknown",
    };
    let header_sum = cartridge.header_sum();
    let (header_mark, header_check) = check(Some((
        header_sum == cartridge.declared_header_sum(),
        format!("{header_sum:02X}"),
    )));
    let declared = cartridge.declared_global_sum();
    let (global_mark, global_check) = check(sum.map(|sum| {
        let [high, low] = sum.to_be_bytes();
        (sum == declared, format!("{high:02X} {low:02X}"))
    }));
    let (size_mark, file) = match cartridge.declared() {
        Some(len) if len == cartridge.len => (' ', size(len)),
        _ => (
            '!',
            format!("{}, not the size in the header", size(cartridge.len)),
        ),
    };
    let window = match (cartridge.mapper, view.bank) {
        (Mapper::None, _) => "bank 1, fixed".into(),
        (Mapper::Other, _) => "the banks of this type are not supported".into(),
        (_, None) => "no bank selected".into(),
        (_, Some(bank)) if cartridge.reaches(bank) => format!("bank {bank}"),
        (_, Some(bank)) => format!("nothing, bank {bank} is never here"),
    };
    let title = printable(cartridge.title());
    let maker = printable(cartridge.field(0x144, 2));
    let kind = cartridge.kind;
    let version = byte(0x14c).to_string();
    let field = |mark: char, at: usize, len: usize, name: &str, value: &str| {
        let bytes = hex(cartridge.field(at, len));
        format!("{mark}{at:04X}  {name:<16} {bytes:<12} {value}")
    };
    let rows = [
        field(' ', 0x100, 4, "Entry point", &entry(cartridge)),
        format!(" 0134  {:<16} {title}", "Title"),
        field(' ', 0x143, 1, "Color flag", color),
        field(' ', 0x144, 2, "New licensee", &maker),
        field(' ', 0x146, 1, "Super Game Boy", super_game_boy),
        field(' ', 0x147, 1, "Cartridge type", kind),
        field(' ', 0x148, 1, "ROM size", &rom),
        field(' ', 0x149, 1, "RAM size", ram),
        field(' ', 0x14a, 1, "Destination", destination),
        field(' ', 0x14b, 1, "Old licensee", licensee),
        field(' ', 0x14c, 1, "Version", &version),
        field(header_mark, 0x14d, 1, "Header checksum", &header_check),
        field(global_mark, 0x14e, 2, "Global checksum", &global_check),
        String::new(),
        format!("{size_mark}File  {file}"),
        format!(" 4000  {window}"),
    ];
    let height = rows.len() as u16 + FRAME;
    let _ = writeln!(
        out,
        "W dialog {HEADER_COLUMNS} {height}  Game Boy cartridge "
    );
    for row in rows.iter().take(body(height, view)) {
        let row = fit(row, HEADER_COLUMNS, HEADER_FRAME, view);
        let _ = writeln!(out, "T plain {row}");
    }
}

fn banks(out: &mut String, cartridge: &Cartridge, selected: u64, view: View) {
    let count = cartridge.banks();
    let height = BANK_ROWS.min(count as u16) + FRAME;
    let _ = writeln!(
        out,
        "W table {BANKS_COLUMNS} {height}  Bank  Offset    Size       Window at 4000h "
    );
    let _ = writeln!(
        out,
        "B  {}  {}/{count} ",
        cartridge.kind,
        selected.saturating_add(1)
    );
    // The selected row stays near the middle.
    let shown = body(height, view) as u64;
    let first = selected
        .saturating_sub(shown / 2)
        .min(count.saturating_sub(shown));
    for bank in first..(first + shown).min(count) {
        let Some(part) = cartridge.bank(bank) else {
            break;
        };
        let role = if bank == selected {
            "selected"
        } else {
            "plain"
        };
        let state = if !cartridge.reaches(bank) {
            "never here"
        } else if view.bank == Some(bank) {
            "selected"
        } else {
            ""
        };
        let row = format!(
            " {bank:>4}  {:08X}  {:<9}  {state}",
            part.start,
            size(part.len)
        );
        let row = fit(&row, BANKS_COLUMNS, BANKS_FRAME, view);
        let _ = writeln!(out, "R {bank} {role} {row}");
    }
}
