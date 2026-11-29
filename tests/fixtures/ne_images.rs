//! Generated DOS stub and NE tables. Contains only synthetic bytes.

pub const HEADER: usize = 0x80;
pub const SEGMENTS: usize = 0xc0;
pub const CODE: usize = 0x200;
pub const ENTRY: usize = CODE + 4;
pub const DATA: usize = 0x300;

pub fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

pub fn ne() -> Vec<u8> {
    let mut bytes = vec![0; 0x400];
    bytes[..2].copy_from_slice(b"MZ");
    for (at, value) in [(2, HEADER as u16), (4, 1), (8, 4), (0x3c, HEADER as u16)] {
        put16(&mut bytes, at, value);
    }
    bytes[HEADER..HEADER + 2].copy_from_slice(b"NE");
    bytes[HEADER + 2] = 5;
    bytes[HEADER + 0x36] = 2;
    for (at, value) in [
        (0x14, 4),    // Entry IP
        (0x16, 1),    // Entry segment ordinal
        (0x18, 0x28), // Stack pointer in the allocation-only segment
        (0x1a, 3),
        (0x1c, 4), // Segment count
        (0x22, (SEGMENTS - HEADER) as u16),
        (0x32, 4), // Sector shift
    ] {
        put16(&mut bytes, HEADER + at, value);
    }
    for (index, words) in [
        [0x20, 0x20, 0x0000, 0x20],
        [0x30, 0x10, 0x0001, 0x20],
        [0x00, 0x00, 0x0001, 0x40],
        [0x32, 0x10, 0x0009, 0x20],
    ]
    .into_iter()
    .enumerate()
    {
        for (field, word) in words.into_iter().enumerate() {
            put16(&mut bytes, SEGMENTS + index * 8 + field * 2, word);
        }
    }
    bytes[ENTRY..ENTRY + 2].copy_from_slice(&[0xeb, 4]); // Near jump to CS:000A.
    bytes[CODE + 0x0a] = 0xc3; // ret
    bytes[DATA] = 0x42;
    bytes
}
