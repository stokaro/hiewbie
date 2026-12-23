//! Test plugin for `format-view@2`. See `README.md` for its keys.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const SCREEN: &[u8] = b"W table 60 10 Unruly\n\
R 0 selected first\n\
T heading heading\n\
R 5 plain fifth\n\
K 2 Mark|Mark five bytes\n\
K 3 Edit|Propose forty bytes\n\
K 4 Bank|Select a bank\n\
K 5 Goto|Go to an address\n\
K 7 Trap|Stop\n";

const KEY_ESCAPE: i32 = 27;
/// The value of the event is the item.
const KEY_SELECT: i32 = 4105;
const F: i32 = 256;

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    /// Copy `len` document bytes at `offset` to `to`.
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
}

static mut OUTPUT: [u8; 1024] = [0; 1024];
static mut INPUT: [u8; 256] = [0; 256];
/// The last of `p`, `b` and `x`.
static mut MODE: i32 = 0;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}

/// Reply with the texts, one after another.
fn reply(texts: &[&[u8]]) -> i32 {
    // SAFETY: the module has one thread, and the host reads the output between
    // two calls.
    let output = unsafe { &mut *addr_of_mut!(OUTPUT) };
    let mut len = 0;
    for byte in texts.iter().flat_map(|text| text.iter()) {
        if let Some(slot) = output.get_mut(len) {
            *slot = *byte;
            len += 1;
        }
    }
    len as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    2
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(OUTPUT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_input(_len: i32) -> *mut u8 {
    addr_of_mut!(INPUT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    reply(&[b"M The test plugin has no report\n"])
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_screen(_length: i64) -> i32 {
    // The host wants `input=document` to have a use.
    // SAFETY: the buffer is longer than four bytes.
    unsafe { read(0, addr_of_mut!(INPUT).cast(), 4) };
    reply(&[SCREEN])
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_event(value: i32, key: i32) -> i32 {
    // SAFETY: as in `reply`.
    let mode = unsafe { &mut *addr_of_mut!(MODE) };
    let more: &[&[u8]] = match key {
        KEY_ESCAPE => match u8::try_from(*mode) {
            Ok(b'p') => &[b"I 1 text 40 Name|Value|again\n"],
            Ok(b'b') => &[b"A bank 0 1\n"],
            Ok(b'x') => &[b"X Stay here\n"],
            _ => &[],
        },
        112 | 98 | 120 => {
            *mode = key;
            &[]
        }
        KEY_SELECT if value == 5 => &[b"N Item 5\n"],
        KEY_SELECT => &[b"N Another item\n"],
        _ if key == F + 2 => &[b"A mark 10 5\n"],
        _ if key == F + 3 => &[b"E 8 ", &[b'A'; 80], b"\nQ  Forty bytes\n"],
        _ if key == F + 4 => &[b"A bank 0 1\nN Bank 1\n"],
        _ if key == F + 5 => &[b"A address 57346 keep\n"],
        _ if key == F + 7 => core::arch::wasm32::unreachable(),
        _ => &[],
    };
    let mut texts: [&[u8]; 4] = [SCREEN, b"", b"", b""];
    for (slot, text) in texts[1..].iter_mut().zip(more) {
        *slot = text;
    }
    reply(&texts)
}
