//! The exports that the editor calls and the imports that it offers.

use std::cell::RefCell;

use hiewbie_decoder_guest::{Call, MAX_OUTPUT};

use crate::panel::{Key, Panel, View};
use crate::{Source, asm, decode, map};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn document_len() -> i64;
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
    fn context(kind: i32) -> i64;
}

const ABI: i32 = 2;
const CONTEXT_ROWS: i32 = 8;

#[derive(Default)]
struct Guest {
    panel: Panel,
    /// The last reply, and what the editor passes with the next call.
    output: Vec<u8>,
    input: Vec<u8>,
}

thread_local! {
    static GUEST: RefCell<Guest> = RefCell::default();
}

fn with<T>(call: impl FnOnce(&mut Guest) -> T) -> T {
    GUEST.with_borrow_mut(call)
}

struct Document;

impl Source for Document {
    fn len(&self) -> u64 {
        // SAFETY: an import without memory arguments.
        u64::try_from(unsafe { document_len() }).unwrap_or(0)
    }

    fn read(&mut self, offset: u64, to: &mut [u8]) -> Result<(), String> {
        let start = i64::try_from(offset).map_err(|_| "The offset is too large")?;
        let len = i32::try_from(to.len()).map_err(|_| "The range is too large")?;
        // SAFETY: the editor writes at most `len` bytes to the buffer.
        let copied = unsafe { read(start, to.as_mut_ptr(), len) };
        if copied == len {
            Ok(())
        } else {
            Err("The bytes lie outside the document".into())
        }
    }
}

fn view() -> View {
    // SAFETY: an import without memory arguments.
    let rows = unsafe { context(CONTEXT_ROWS) };
    View {
        rows: u16::try_from(rows).unwrap_or(0),
    }
}

impl Guest {
    fn answer(&mut self, text: String) -> i32 {
        self.output = text.into_bytes();
        self.output.len() as i32
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    ABI
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    with(|guest| guest.output.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_input(len: i32) -> *mut u8 {
    with(|guest| {
        guest.input = vec![0; usize::try_from(len).unwrap_or(0)];
        guest.input.as_mut_ptr()
    })
}

/// The plugin has no command of its own.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_map(_len: i64) -> i32 {
    with(|guest| {
        let reply = map::reply(&mut Document);
        guest.answer(reply)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_decode(
    length: i32,
    address: i64,
    count: i32,
    _decoder: i32,
    profile: i32,
    before: i32,
    order: i32,
) -> i32 {
    with(|guest| {
        let call = Call {
            length,
            address,
            count,
            profile,
            before,
            order,
        };
        guest.output = vec![0; MAX_OUTPUT];
        hiewbie_decoder_guest::reply(&guest.input, call, &mut guest.output, decode::decode)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_assemble(
    length: i32,
    address: i64,
    _decoder: i32,
    profile: i32,
    _order: i32,
    destination: i64,
) -> i32 {
    with(|guest| {
        let length = usize::try_from(length).unwrap_or(0);
        let source = guest.input.get(..length).unwrap_or(&guest.input);
        let profile = usize::try_from(profile).unwrap_or(decode::ATMEGA328P);
        let destination = (destination != i64::MIN).then_some(destination);
        let reply = asm::reply(source, address as u64, profile, destination);
        guest.answer(reply)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_profile(
    _decoder: i32,
    format: i32,
    _machine: i32,
    subtype: i32,
    flags: i32,
    layout: i32,
) -> i32 {
    decode::profile(format, subtype, flags as u32, layout)
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_screen(_len: i64) -> i32 {
    with(|guest| {
        let reply = guest.panel.open(&mut Document, view());
        guest.answer(reply)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_event(value: i32, key: i32) -> i32 {
    with(|guest| {
        let item = u64::try_from(value).unwrap_or(0);
        let key = match key {
            13 => Key::Enter,
            27 => Key::Escape,
            258..=268 => Key::Function((key - 256) as u8),
            4097 => Key::Up,
            4098 => Key::Down,
            4101 => Key::PageUp,
            4102 => Key::PageDown,
            4103 => Key::Home,
            4104 => Key::End,
            4105 => Key::Select(item),
            4106 => Key::Open(item),
            _ => Key::Redraw,
        };
        let reply = guest.panel.press(&mut Document, view(), key);
        guest.answer(reply)
    })
}
