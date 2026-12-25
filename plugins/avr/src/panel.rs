//! The F8 screen (ADR 0015, format-view point 2): the vector table of the
//! ATmega328P with the instruction of each vector.
//!
//! The editor calls the plugin once per key. Every call reads the vectors
//! again, so the screen never shows bytes that have changed since.

use std::fmt::Write;

use hiewbie_decoder_guest::{Code, Instruction, Status};

use crate::Source;
use crate::decode::{self, ATMEGA328P};
use crate::map::{self, Image, VECTOR_BYTES, VECTORS};

const COLUMNS: u16 = 64;
/// The rows that the frame of a window and its margin take.
const FRAME: u16 = 4;
/// The window shows all vectors when the screen has these rows.
const MOST_ROWS: u16 = VECTORS.len() as u16 + FRAME;
/// The names of the columns, over the cells of [`row`].
const TITLE: &str = " No  Name          Word  Byte  Instruction ";

/// What the user did, as the editor reports it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    /// The editor needs the window again, or the key has no meaning here.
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
    pub rows: u16,
}

#[derive(Default)]
pub struct Panel {
    selected: u64,
    /// The first row that the window shows.
    top: u64,
}

impl Panel {
    /// F8: show the table from its first vector.
    pub fn open(&mut self, source: &mut dyn Source, view: View) -> String {
        *self = Self::default();
        self.press(source, view, Key::Redraw)
    }

    pub fn press(&mut self, source: &mut dyn Source, view: View, key: Key) -> String {
        match map::image(source) {
            Ok(Image::Raw) => {}
            Ok(Image::Elf) => return refused("The AVR view shows raw Flash images, not ELF"),
            Ok(Image::IntelHex) => {
                return refused("This is Intel HEX. Convert it: avr-objcopy -I ihex -O binary");
            }
            Err(error) => return refused(&error),
        }
        if key == Key::Escape {
            return "A close\n".into();
        }
        let len = source.len();
        // At least one row, also when the editor says nothing about its rows.
        let height = view.rows.saturating_sub(1).clamp(FRAME + 1, MOST_ROWS);
        let shown = u64::from(height - FRAME);
        let action = self.handle(len, shown, key);

        let mut out = String::new();
        let _ = writeln!(out, "W table {COLUMNS} {height} {TITLE}");
        let flash = decode::flash(ATMEGA328P);
        let _ = if len > flash {
            writeln!(out, "B  {len} bytes, more than the {flash} of ATmega328P ")
        } else {
            writeln!(
                out,
                "B  Flash {len} of {flash} bytes, SRAM 100-8FF, EEPROM 1 KiB "
            )
        };
        let count = VECTORS.len() as u64;
        for index in self.top..(self.top + shown).min(count) {
            let role = if index == self.selected {
                "selected"
            } else {
                "plain"
            };
            let _ = writeln!(out, "R {index} {role} {}", row(source, index));
        }
        out.push_str("K 4 Bytes|Go to the selected vector in Hex\n");
        out.push_str("K 5 Entry|Go to the reset vector in the current mode\n");
        out.push_str(&action);
        out
    }

    /// Change the state. Returns the record of what the editor does, if any.
    fn handle(&mut self, len: u64, shown: u64, key: Key) -> String {
        let last = VECTORS.len() as u64 - 1;
        self.selected = match key {
            Key::Up => self.selected.saturating_sub(1),
            Key::Down => self.selected + 1,
            Key::PageUp => self.selected.saturating_sub(shown),
            Key::PageDown => self.selected + shown,
            Key::Home => 0,
            Key::End => last,
            Key::Select(vector) | Key::Open(vector) => vector,
            _ => self.selected,
        }
        .min(last);
        // The table scrolls only when the selection leaves it.
        self.top = self
            .top
            .min(self.selected)
            .max((self.selected + 1).saturating_sub(shown))
            .min((last + 1).saturating_sub(shown));
        let go = |index: u64, mode: &str| {
            if map::has_vector(len, index) {
                format!("A offset {} {mode}\n", VECTOR_BYTES * index)
            } else {
                "X The file ends before this vector\n".into()
            }
        };
        match key {
            Key::Enter | Key::Open(_) => go(self.selected, "code"),
            Key::Function(4) => go(self.selected, "hex"),
            // The reset vector is at the start of the file.
            Key::Function(5) if len > 0 => "A offset 0 keep\n".into(),
            Key::Function(5) => "X The file is empty\n".into(),
            _ => String::new(),
        }
    }
}

fn refused(reason: &str) -> String {
    format!("A close\nN {reason}\n")
}

/// The cells of one vector.
fn row(source: &mut dyn Source, index: u64) -> String {
    let name = VECTORS.get(index as usize).copied().unwrap_or_default();
    let byte = VECTOR_BYTES * index;
    let word = byte / 2;
    let instruction = instruction(source, index);
    format!("{index:>2}  {name:<12}  {word:04X}  {byte:04X}  {instruction}")
}

/// The instruction of a vector for the ATmega328P, without its comment.
fn instruction(source: &mut dyn Source, index: u64) -> String {
    let len = source.len();
    if !map::has_vector(len, index) {
        return "not in the file".into();
    }
    let address = VECTOR_BYTES * index;
    let mut bytes = [0; VECTOR_BYTES as usize];
    let available = (len - address).min(VECTOR_BYTES) as usize;
    let bytes = &mut bytes[..available];
    if source.read(address, bytes).is_err() {
        return "??".into();
    }
    let code = Code {
        bytes,
        before: &[],
        previous: None,
        address,
        profile: Some(ATMEGA328P),
        big_endian: false,
    };
    let mut out = Instruction::new();
    decode::decode(&code, &mut out);
    if out.status() != Status::Ok {
        return "??".into();
    }
    let text = out.text();
    text.split_once(" ;")
        .map_or(text, |(text, _)| text)
        .to_owned()
}
