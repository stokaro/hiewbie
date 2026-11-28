//! Independently generated data for DOS format inspection tests.
//! No part of this program is run or copied from a reference product.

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

pub fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

#[allow(dead_code)]
pub fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}
