//! Example hiewbie plugin that serves other plugins, plugin ABI 1.
//!
//! The service `base64` version 1: a request is base64 text with its padding,
//! and the reply is the decoded bytes, or nothing if the text is not valid.
//!
//! The manifest declares `input=request`, so the module gets a request where
//! an analysis gets bytes of the file, and returns a reply instead of a
//! report. It cannot read the open file.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const MAX_REQUEST: usize = 64 * 1024;

static mut REQUEST: [u8; MAX_REQUEST] = [0; MAX_REQUEST];
static mut REPLY: [u8; MAX_REQUEST] = [0; MAX_REQUEST];

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_input(_len: i32) -> *mut u8 {
    addr_of_mut!(REQUEST).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(REPLY).cast()
}

/// Answer the request of `len` bytes and return the length of the reply.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(len: i32) -> i32 {
    let len = usize::try_from(len).unwrap_or(0).min(MAX_REQUEST);
    // SAFETY: the host calls one export at a time, on one thread, and does
    // not touch guest memory during a call.
    let (request, reply) = unsafe { (&*addr_of!(REQUEST), &mut *addr_of_mut!(REPLY)) };
    decode(&request[..len], reply).unwrap_or(0) as i32
}

fn decode(text: &[u8], reply: &mut [u8]) -> Option<usize> {
    let padding = text.iter().rev().take_while(|&&byte| byte == b'=').count();
    if !text.len().is_multiple_of(4) || padding > 2 {
        return None;
    }
    let mut len = 0;
    for group in text.chunks(4) {
        let mut bits = 0;
        for &byte in group {
            bits = bits << 6 | u32::from(value(byte)?);
        }
        for shift in [16, 8, 0] {
            *reply.get_mut(len)? = (bits >> shift) as u8;
            len += 1;
        }
    }
    // Padding inside the text has no value, so only the end can have it.
    let inner = &text[..text.len() - padding];
    (!inner.contains(&b'=')).then_some(len - padding)
}

fn value(byte: u8) -> Option<u8> {
    Some(match byte {
        b'A'..=b'Z' => byte - b'A',
        b'a'..=b'z' => byte - b'a' + 26,
        b'0'..=b'9' => byte - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        b'=' => 0,
        _ => return None,
    })
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
