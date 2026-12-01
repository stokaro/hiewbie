//! Independently generated LE and LX fixtures with reordered physical pages.

#[allow(dead_code)]
pub const HEADER: usize = 0x140;
#[allow(dead_code)]
pub const OBJECTS: usize = HEADER + 0xc4;
#[allow(dead_code)]
pub const PAGES: usize = OBJECTS + 2 * 24;
#[allow(dead_code)]
pub const DATA: usize = 0x400;
#[allow(dead_code)]
pub const SECOND_PAGE: usize = DATA + 0x1000;
#[allow(dead_code)]
pub const ENTRY: usize = SECOND_PAGE + 0x10;

pub fn word(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

pub fn dword(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

pub fn sample(lx: bool) -> Vec<u8> {
    image(lx, true)
}

fn image(lx: bool, reordered: bool) -> Vec<u8> {
    let short_page = if reordered { SECOND_PAGE } else { DATA };
    let mut bytes = vec![0; short_page + 0x60];
    bytes[..2].copy_from_slice(b"MZ");
    word(&mut bytes, 2, HEADER as u16);
    word(&mut bytes, 4, 1);
    word(&mut bytes, 8, 4);
    word(&mut bytes, 24, 0x1c);
    dword(&mut bytes, 0x3c, HEADER as u32);
    bytes[HEADER..HEADER + 2].copy_from_slice(if lx { b"LX" } else { b"LE" });
    word(&mut bytes, HEADER + 8, 2);
    word(&mut bytes, HEADER + 10, if lx { 1 } else { 4 });
    for (field, value) in [
        (0x14, if reordered { 2 } else { 1 }),
        (0x18, 1),
        (0x1c, 0x10),
        (0x28, 0x1000),
        (0x2c, if lx { 4 } else { 0x60 }),
        (0x38, 0xc0),
        (0x40, (OBJECTS - HEADER) as u32),
        (0x44, 2),
        (0x48, (PAGES - HEADER) as u32),
        (0x80, DATA as u32),
    ] {
        dword(&mut bytes, HEADER + field, value);
    }
    for (object, fields) in [
        (OBJECTS, [0x3000, 0x10000, 0x2005, 1, 3]),
        (OBJECTS + 24, [0x1100, 0x30000, 0x2003, 4, 1]),
    ] {
        for (i, field) in fields.into_iter().enumerate() {
            dword(&mut bytes, object + 4 * i, field);
        }
    }
    if lx {
        let first = ((short_page - DATA) >> 4) as u32;
        let third = if reordered { (0, 0x1000, 0) } else { (0, 0, 3) };
        for (i, (offset, size, kind)) in [(first, 0x60, 0), (0, 0, 3), third, (0, 0, 2)]
            .into_iter()
            .enumerate()
        {
            dword(&mut bytes, PAGES + 8 * i, offset);
            word(&mut bytes, PAGES + 8 * i + 4, size);
            word(&mut bytes, PAGES + 8 * i + 6, kind);
        }
    } else {
        let first = if reordered { (2, 0) } else { (1, 0) };
        let third = if reordered { (1, 0) } else { (0, 3) };
        for (i, (physical, kind)) in [first, (0, 3), third, (0, 2)].into_iter().enumerate() {
            bytes[PAGES + 4 * i..PAGES + 4 * i + 4].copy_from_slice(&[0, 0, physical, kind]);
        }
    }
    bytes[DATA..].fill(0x90);
    bytes[short_page + 0x10] = 0xc3;
    bytes
}

#[allow(dead_code)]
pub const RESOURCE: usize = 0x260;
#[allow(dead_code)]
pub const RESIDENT: usize = 0x270;
#[allow(dead_code)]
pub const ENTRY_TABLE: usize = 0x280;
#[allow(dead_code)]
pub const MODULES: usize = 0x300;

#[allow(
    dead_code,
    reason = "The fixture is shared by parser and frontend tests"
)]
pub fn with_tables(lx: bool) -> Vec<u8> {
    tables(sample(lx))
}

#[allow(
    dead_code,
    reason = "Only the bounded fuzz corpus requires the compact image"
)]
pub fn compact_with_tables(lx: bool) -> Vec<u8> {
    tables(image(lx, false))
}

fn tables(mut bytes: Vec<u8>) -> Vec<u8> {
    let procedures = MODULES + 5;
    let last = procedures + 5;
    let fixups = OBJECTS + 0xc0;
    let nonresident = bytes.len();
    bytes.extend_from_slice(b"\x05Extra\x01\x00\x00");
    for (field, value) in [
        (0x30, last - fixups),
        (0x50, RESOURCE - HEADER),
        (0x54, 1),
        (0x58, RESIDENT - HEADER),
        (0x5c, ENTRY_TABLE - HEADER),
        (0x68, fixups - HEADER),
        (0x6c, MODULES - HEADER),
        (0x70, MODULES - HEADER),
        (0x74, 1),
        (0x78, procedures - HEADER),
        (0x88, nonresident),
        (0x8c, 9),
    ] {
        dword(&mut bytes, HEADER + field, value as u32);
    }
    word(&mut bytes, RESOURCE, 9);
    word(&mut bytes, RESOURCE + 2, 1);
    dword(&mut bytes, RESOURCE + 4, 0x10);
    word(&mut bytes, RESOURCE + 8, 1);
    dword(&mut bytes, RESOURCE + 10, 0x50);
    bytes[RESIDENT..RESIDENT + 13].copy_from_slice(b"\x03Mod\x00\x00\x03Run\x01\x00\x00");
    bytes[ENTRY_TABLE..ENTRY_TABLE + 23].copy_from_slice(&[
        1, 3, 1, 0, 1, 0x10, 0, 0, 0, // ordinal 1, local entry
        1, 0, // ordinal 2 is unused
        1, 4, 0, 0, 1, 1, 0, 0x22, 0, 0, 0, // ordinal 3, external forwarder
        0,
    ]);
    bytes[MODULES..last].copy_from_slice(b"\x04DOS1\x00\x03Fun");
    bytes
}
