//! Synthetic PE32 and PE32+ COFF records, generated from the documented layouts.

use super::{COFF, dword, image as loader_image, word};

pub const FILE_NAME: &str = "src/generated/file_name_spanning_three_records.c";
pub const TABLE: usize = COFF;

pub fn image(bits: u8, overrun: bool) -> Vec<u8> {
    let mut bytes = loader_image(bits, false);
    bytes.resize(0xb00, 0);
    let directories = 0x98 + if bits == 64 { 112 } else { 96 };
    bytes[directories..directories + 16 * 8].fill(0);
    // The .text auxiliary record retains the association metadata for .bss.
    word(&mut bytes, 0x86, 2);
    dword(&mut bytes, 0x98 + 56, 0x3000);
    let bss = directories + 16 * 8 + 40;
    bytes[bss..bss + 4].copy_from_slice(b".bss");
    dword(&mut bytes, bss + 8, 0x40);
    dword(&mut bytes, bss + 12, 0x2000);
    dword(&mut bytes, bss + 36, 0xc000_0080);
    bytes[TABLE..].fill(0);
    dword(&mut bytes, 0x90, 16);
    for (index, name, section, class, aux) in [
        (0, ".file", -2_i16, 103, 3),
        (4, ".text", 1, 3, 1),
        (6, "function", 1, 2, 1),
        (8, "weak", 0, 105, 1),
        (10, ".bf", 1, 101, 1),
        (12, "unknown", 0, 251, 1),
        (14, "later", 1, 2, 0),
        (15, "last", 1, 2, u8::from(overrun)),
    ] {
        let start = TABLE + 18 * index;
        bytes[start..start + name.len()].copy_from_slice(name.as_bytes());
        word(&mut bytes, start + 12, section as u16);
        bytes[start + 16] = class;
        bytes[start + 17] = aux;
    }
    let file = TABLE + 18;
    bytes[file..file + FILE_NAME.len()].copy_from_slice(FILE_NAME.as_bytes());
    let section = TABLE + 18 * 5;
    dword(&mut bytes, section, 0x600);
    word(&mut bytes, section + 4, 3);
    dword(&mut bytes, section + 8, 0x1234);
    word(&mut bytes, section + 12, 2);
    bytes[section + 14] = 5;
    let function = TABLE + 18 * 6;
    dword(&mut bytes, function + 8, 0x40);
    word(&mut bytes, function + 14, 0x20);
    dword(&mut bytes, function + 18, 10);
    dword(&mut bytes, function + 22, 7);
    let weak = TABLE + 18 * 9;
    dword(&mut bytes, weak, 6);
    dword(&mut bytes, weak + 4, 3);
    word(&mut bytes, TABLE + 18 * 11 + 4, 24);
    bytes[TABLE + 18 * 13..TABLE + 18 * 14].fill(0xa5);
    dword(&mut bytes, TABLE + 18 * 16, 4);
    bytes
}

#[allow(
    dead_code,
    reason = "The shared fixture also serves CLI and terminal tests"
)]
pub fn with_damaged_owners(bits: u8) -> Vec<u8> {
    let mut bytes = image(bits, false);
    let function = TABLE + 18 * 6;
    dword(&mut bytes, function, 0);
    dword(&mut bytes, function + 4, 1);
    word(&mut bytes, TABLE + 18 * 14 + 12, 3);
    bytes
}

#[allow(
    dead_code,
    reason = "The shared fixture also serves CLI and terminal tests"
)]
pub fn with_partial_auxiliary_group(bits: u8) -> Vec<u8> {
    let mut bytes = image(bits, false);
    let owner = TABLE + 18 * 15;
    let strings = TABLE + 18 * 18;
    let name = "long_final_symbol";
    bytes[owner..owner + 8].fill(0);
    dword(&mut bytes, owner + 4, 4);
    dword(&mut bytes, owner + 8, 0x80);
    bytes[owner + 17] = 3;
    // Two entries can be inspected before the declared string table. Give them
    // names so that a reader skipping past the malformed owner is observable.
    bytes[owner + 18..owner + 26].copy_from_slice(b"fakeaux1");
    bytes[owner + 36..owner + 44].copy_from_slice(b"fakeaux2");
    dword(&mut bytes, 0x90, 18);
    dword(&mut bytes, strings, 5 + name.len() as u32);
    bytes[strings + 4..strings + 4 + name.len()].copy_from_slice(name.as_bytes());
    bytes
}
