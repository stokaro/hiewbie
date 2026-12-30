//! Independently generated data for DOS format inspection tests.
//! No part of this program is run or copied from a reference product.

#[allow(dead_code)]
pub const COM_SAMPLE: [u8; 16] = [
    0xeb, 0x02, 0xcc, 0xcc, 0xb8, 0x34, 0x12, 0xc3, 0, 0x90, 0x90, 0x90, 1, 2, 3, 4,
];

#[allow(dead_code)]
pub const LOAD: usize = 0x40;
#[allow(dead_code)]
pub const ENTRY: usize = LOAD + 0x34;
#[allow(dead_code)]
pub const BRANCH: usize = LOAD + 0x3a;
#[allow(dead_code)]
pub const WORD: usize = LOAD + 0x3c;
#[allow(dead_code)]
pub const OVERLAY: usize = 0x140;

pub fn mz() -> Vec<u8> {
    let mut bytes = vec![0; OVERLAY + 0x10];
    bytes[..2].copy_from_slice(b"MZ");
    put16(&mut bytes, 2, OVERLAY as u16);
    put16(&mut bytes, 4, 1);
    put16(&mut bytes, 6, 2);
    put16(&mut bytes, 8, 4);
    put16(&mut bytes, 10, 0x30);
    put16(&mut bytes, 12, 0x80);
    put16(&mut bytes, 14, 0x40);
    put16(&mut bytes, 16, 0x1234);
    put16(&mut bytes, 20, 4);
    put16(&mut bytes, 22, 3);
    put16(&mut bytes, 24, 0x1c);
    put16(&mut bytes, 0x1c, 0x0c);
    put16(&mut bytes, 0x1e, 3);
    put16(&mut bytes, 0x20, 0xff);
    bytes[ENTRY..ENTRY + 2].copy_from_slice(&[0xeb, 4]); // jmp short 000A in initial CS
    bytes[BRANCH] = 0xc3;
    put16(&mut bytes, WORD, 0x9abc);
    bytes[OVERLAY..OVERLAY + 7].copy_from_slice(b"OVERLAY");
    bytes
}

#[allow(dead_code)]
pub fn far_jump_mz() -> Vec<u8> {
    let mut bytes = mz();
    put16(&mut bytes, 6, 1);
    put16(&mut bytes, 0x1c, 7); // Relocate the selector of the jump at 0003:0004.
    bytes[ENTRY..ENTRY + 5].copy_from_slice(&[0xea, 4, 0, 1, 0]);
    bytes[LOAD + 0x14..LOAD + 0x16].copy_from_slice(&[0xeb, 2]);
    bytes
}

/// A far call at 10074h, four bytes past the end of the entry CS window.
#[allow(dead_code)]
pub fn late_call_mz() -> Vec<u8> {
    let size = 0x10000 + OVERLAY;
    let mut bytes = vec![0; size];
    bytes[..2].copy_from_slice(b"MZ");
    for (field, value) in [
        (2, (size % 512) as u16),
        (4, size.div_ceil(512) as u16),
        (6, 1),
        (8, 4),
        (12, u16::MAX),
        (16, 0x100),
        (20, 4),
        (22, 3),
        (24, 0x1c),
        (0x1c, 7),
        (0x1e, 0x1003),
    ] {
        put16(&mut bytes, field, value);
    }
    bytes[0x54] = 0xcb;
    bytes[0x7a] = 0xc3;
    for at in [ENTRY, ENTRY + 0x10000] {
        bytes[at..at + 5].copy_from_slice(&[0x9a, 4, 0, 1, 0]);
    }
    bytes
}

/// A full MZ table in file order. Its last entry relocates the first call.
#[allow(dead_code)]
pub fn many_mz_relocations(count: u16) -> (Vec<u8>, usize) {
    let rows = usize::from(count);
    let load = (0x1c + rows * 4).next_multiple_of(16);
    let size = load + 16 + rows * 2;
    let mut bytes = vec![0; size];
    bytes[..2].copy_from_slice(b"MZ");
    put16(&mut bytes, 2, (size % 512) as u16);
    put16(&mut bytes, 4, size.div_ceil(512) as u16);
    put16(&mut bytes, 6, count);
    put16(&mut bytes, 8, (load / 16) as u16);
    put16(&mut bytes, 24, 0x1c);
    for row in 0..rows {
        let word = if row + 1 == rows { 4 } else { 16 + row * 2 };
        put16(&mut bytes, 0x1c + row * 4, (word % 16) as u16);
        put16(&mut bytes, 0x1e + row * 4, (word / 16) as u16);
    }
    // push ds | call 0000:0008 | nop | nop | retf
    bytes[load..load + 9].copy_from_slice(&[0x1e, 0x9a, 8, 0, 0, 0, 0x90, 0x90, 0xcb]);
    (bytes, load)
}

/// The generated contiguous and padded chains exercised in HIEW 8.63.
#[allow(dead_code)]
pub fn nested_overlays(padded: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    for (number, size) in [(0, 0x140), (1, 0x90), (2, 0x80)] {
        let start = bytes.len();
        bytes.resize(start + size, 0);
        let image = &mut bytes[start..];
        image[..2].copy_from_slice(b"MZ");
        for (field, value) in [
            (2, size as u16),
            (4, 1),
            (6, 1),
            (8, 4),
            (0x10, 0x1234),
            (0x18, 0x1c),
            (0x1a, number),
            (0x1c, 2),
        ] {
            put16(image, field, value);
        }
        image[0x40..0x44].copy_from_slice(&[0x90, 0xc3, number as u8, 0x90]);
        if padded && number == 0 {
            bytes.extend_from_slice(b"padding-16-bytes");
        }
    }
    bytes.extend_from_slice(b"trailing bytes");
    bytes
}

/// A CS-relative far call or jump through a relocation-backed pointer.
#[allow(dead_code)]
pub fn far_slot_mz(wide: bool, call: bool) -> Vec<u8> {
    let mut bytes = mz();
    put16(&mut bytes, 6, 1);
    let slot = LOAD + 0x50;
    let offset_width = if wide { 4 } else { 2 };
    put16(&mut bytes, 0x1c, 0x20 + offset_width as u16);
    put32(&mut bytes, slot, 4);
    put16(&mut bytes, slot + offset_width, 1);
    // LLVM MC 23.1.6, -triple=i386, .code16:
    // lcallw/ljmpw *%cs:0x20, lcalll/ljmpl *%cs:0x20.
    let opcode = if call { 0x1e } else { 0x2e };
    let instruction: &[u8] = if wide {
        &[0x2e, 0x66, 0xff, opcode, 0x20, 0x00]
    } else {
        &[0x2e, 0xff, opcode, 0x20, 0x00]
    };
    bytes[ENTRY..ENTRY + instruction.len()].copy_from_slice(instruction);
    bytes[LOAD + 0x14..LOAD + 0x16].copy_from_slice(&[0xeb, 2]);
    bytes[LOAD + 0x18] = 0xc3;
    bytes
}

/// A stored near pointer in initial CS, with no writes to it at load time.
#[allow(dead_code)]
pub fn near_slot_mz(wide: bool, call: bool) -> Vec<u8> {
    let mut bytes = mz();
    put16(&mut bytes, 6, 0);
    // LLVM MC 23.1.6, -triple=i386, .code16: near CALL and JMP *%cs:0x20.
    let opcode = if call { 0x16 } else { 0x26 };
    let instruction: &[u8] = if wide {
        &[0x2e, 0x66, 0xff, opcode, 0x20, 0x00]
    } else {
        &[0x2e, 0xff, opcode, 0x20, 0x00]
    };
    bytes[ENTRY..ENTRY + instruction.len()].copy_from_slice(instruction);
    put32(&mut bytes, LOAD + 0x50, 0x30);
    bytes[LOAD + 0x60] = 0xc3;
    bytes
}

pub fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

#[allow(dead_code)]
pub fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}
