//! The exports that the editor calls and the imports that it offers.

use std::cell::RefCell;

use crate::Source;
use crate::cpu::Opcodes;
use crate::panel::{Key, Panel, View};
use crate::profile::Profile;
use crate::{decoder, map, report};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn document_len() -> i64;
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
    fn context(kind: i32) -> i64;
    fn argument(index: i32, to: *mut u8, len: i32) -> i32;
    fn invocation(to: *mut u8, len: i32) -> i32;
    fn emit(from: *const u8, len: i32);
    fn load(to: *mut u8, len: i32) -> i32;
    fn store(from: *const u8, len: i32);
}

const ABI: i32 = 2;
const CONTEXT_REVISION: i32 = 1;
const CONTEXT_CURSOR: i32 = 2;
const CONTEXT_COLUMNS: i32 = 7;
const CONTEXT_ROWS: i32 = 8;
const CONTEXT_BANK: i32 = 16;

/// The arguments of the command, in the order of the manifest.
const ARGUMENT_QUERY: i32 = 0;
const ARGUMENT_PROFILE: i32 = 1;
/// The most bytes that one call of `read` copies.
const MAX_READ: usize = 64 * 1024;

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
        let mut at = offset;
        for part in to.chunks_mut(MAX_READ) {
            let start = i64::try_from(at).map_err(|_| "The offset is too large")?;
            // SAFETY: the editor writes at most `len` bytes to the buffer.
            let copied = unsafe { read(start, part.as_mut_ptr(), part.len() as i32) };
            if usize::try_from(copied) != Ok(part.len()) {
                return Err("The bytes lie outside the document".into());
            }
            at += part.len() as u64;
        }
        Ok(())
    }
}

/// A value of the editor's context, `None` when it has none.
fn value(kind: i32) -> Option<u64> {
    // SAFETY: an import without memory arguments.
    u64::try_from(unsafe { context(kind) }).ok()
}

fn selected_bank() -> Option<u64> {
    value(CONTEXT_BANK + map::SLOT as i32)
}

fn view() -> View {
    let size = |kind| {
        value(kind)
            .and_then(|size| u16::try_from(size).ok())
            .unwrap_or(0)
    };
    View {
        columns: size(CONTEXT_COLUMNS),
        rows: size(CONTEXT_ROWS),
        cursor: value(CONTEXT_CURSOR).unwrap_or(0),
        bank: selected_bank(),
    }
}

fn given(index: i32) -> Vec<u8> {
    // SAFETY: a zero length asks only for the size.
    let len = unsafe { argument(index, std::ptr::null_mut(), 0) };
    let mut bytes = vec![0; usize::try_from(len).unwrap_or(0)];
    if !bytes.is_empty() {
        // SAFETY: the editor writes at most `len` bytes to the buffer.
        unsafe { argument(index, bytes.as_mut_ptr(), len) };
    }
    bytes
}

fn derive(bytes: &[u8]) {
    if !bytes.is_empty() {
        // SAFETY: the editor reads the buffer during the call.
        unsafe { emit(bytes.as_ptr(), bytes.len() as i32) };
    }
}

/// The profile that F8 accepted last, in any document, if it describes this
/// one.
fn kept_profile() -> Option<Profile> {
    // SAFETY: a zero length asks only for the size.
    let len = unsafe { load(std::ptr::null_mut(), 0) };
    let mut bytes = vec![0; usize::try_from(len).ok().filter(|len| *len > 0)?];
    // SAFETY: the editor writes at most `len` bytes to the buffer.
    unsafe { load(bytes.as_mut_ptr(), len) };
    Profile::from_json(&bytes)
        .ok()
        .filter(|profile| report::fits(&mut Document, profile))
}

fn keep_profile(bytes: &[u8]) {
    // SAFETY: the editor reads the buffer during the call.
    unsafe { store(bytes.as_ptr(), bytes.len() as i32) };
}

impl Guest {
    fn answer(&mut self, text: String) -> i32 {
        self.output = text.into_bytes();
        self.output.len() as i32
    }

    /// The bytes that came with this call.
    fn input(&mut self, len: i32) -> Vec<u8> {
        let mut input = std::mem::take(&mut self.input);
        input.truncate(usize::try_from(len).unwrap_or(0));
        input
    }

    fn screen(&mut self, run: impl FnOnce(&mut Panel, View) -> crate::panel::Reply) -> i32 {
        let reply = run(&mut self.panel, view());
        derive(&reply.derived);
        if let Some(profile) = self.panel.take_accepted() {
            keep_profile(&profile);
        }
        self.answer(reply.text)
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

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    with(|guest| {
        // The command of the editor has no arguments and shows the resources
        // of the profile from F8. A run by name has both arguments and
        // depends on nothing else.
        // SAFETY: a zero length asks only for the size.
        let by_name = unsafe { invocation(std::ptr::null_mut(), 0) } == 0;
        let (query, file) = if by_name {
            (given(ARGUMENT_QUERY), given(ARGUMENT_PROFILE))
        } else {
            Default::default()
        };
        let loaded = if !file.is_empty() {
            Profile::from_json(&file).map(Some)
        } else if by_name {
            Ok(None)
        } else {
            Ok(kept_profile())
        };
        let loaded = match loaded {
            Ok(loaded) => loaded,
            Err(error) => return guest.answer(format!("X {error}\n")),
        };
        let reply = report::reply(
            &mut Document,
            selected_bank(),
            value(CONTEXT_REVISION).unwrap_or(0),
            &String::from_utf8_lossy(&query),
            loaded.as_ref(),
        );
        derive(&reply.derived);
        guest.answer(reply.text)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_map(_len: i64) -> i32 {
    with(|guest| {
        let reply = map::reply(&mut Document, selected_bank());
        guest.answer(reply)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_decode(
    len: i32,
    address: i64,
    count: i32,
    _decoder: i32,
    profile: i32,
) -> i32 {
    with(|guest| {
        let window = guest.input(len);
        // The editor keeps addresses inside the 16 bits of the manifest.
        let Ok(address) = u16::try_from(address) else {
            return -1;
        };
        let count = usize::try_from(count).unwrap_or(0);
        // The manifest has one `cpu=` line.
        let opcodes = match profile {
            0 => Opcodes::Undocumented,
            _ => Opcodes::Official,
        };
        guest.answer(decoder::reply(&window, address, count, opcodes))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_screen(_len: i64) -> i32 {
    with(|guest| guest.screen(|panel, view| panel.open(&mut Document, view)))
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_event(value: i32, key: i32) -> i32 {
    with(|guest| {
        let item = usize::try_from(value).unwrap_or(0);
        let id = u16::try_from(value).unwrap_or(0);
        let key = match key {
            9 => Key::Tab,
            13 => Key::Enter,
            27 => Key::Escape,
            32..=126 => Key::Char(char::from(key as u8)),
            258..=268 => Key::Function((key - 256) as u8),
            4097 => Key::Up,
            4098 => Key::Down,
            4099 => Key::Left,
            4100 => Key::Right,
            4101 => Key::PageUp,
            4102 => Key::PageDown,
            4103 => Key::Home,
            4104 => Key::End,
            4105 => Key::Select(item),
            4106 => Key::Open(item),
            4107 => {
                let len = guest.input.len() as i32;
                Key::Answer(id, guest.input(len))
            }
            4108 => Key::Stored(id),
            _ => Key::Redraw,
        };
        guest.screen(|panel, view| panel.press(&mut Document, view, key))
    })
}
