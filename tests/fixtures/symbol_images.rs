//! Independently generated integer fields and names, shared by frontend tests.
//! This contains no external executable or proprietary HIEW material.

fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

pub fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put64(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

pub fn pe64() -> Vec<u8> {
    let mut bytes = vec![0; 0x800];
    bytes[..2].copy_from_slice(b"MZ");
    put32(&mut bytes, 0x3c, 0x80);
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    put16(&mut bytes, 0x84, 0x8664);
    put16(&mut bytes, 0x86, 1);
    put16(&mut bytes, 0x94, 240);
    put16(&mut bytes, 0x98, 0x20b);
    put32(&mut bytes, 0xa8, 0x1000);
    put64(&mut bytes, 0xb0, 0x1_4000_0000);
    put32(&mut bytes, 0xb8, 0x1000);
    put32(&mut bytes, 0xbc, 0x200);
    put32(&mut bytes, 0xd0, 0x2000);
    put32(&mut bytes, 0xd4, 0x200);
    put32(&mut bytes, 0x104, 16);
    // Export and ordinary import data directories.
    put32(&mut bytes, 0x108, 0x1200);
    put32(&mut bytes, 0x10c, 0x100);
    put32(&mut bytes, 0x110, 0x1100);
    put32(&mut bytes, 0x114, 40);
    bytes[0x188..0x18d].copy_from_slice(b".text");
    put32(&mut bytes, 0x190, 0x600);
    put32(&mut bytes, 0x194, 0x1000);
    put32(&mut bytes, 0x198, 0x600);
    put32(&mut bytes, 0x19c, 0x200);
    put32(&mut bytes, 0x1ac, 0x6000_0020);
    bytes[0x200..0x208].copy_from_slice(&[0xeb, 4, 0x90, 0x90, 0x90, 0x90, 0xc3, 0x90]);
    put32(&mut bytes, 0x300, 0x1140);
    put32(&mut bytes, 0x30c, 0x1180);
    put32(&mut bytes, 0x310, 0x1160);
    put64(&mut bytes, 0x340, 0x11a0);
    put64(&mut bytes, 0x360, 0x11a0);
    bytes[0x380..0x389].copy_from_slice(b"demo.dll\0");
    bytes[0x3a2..0x3ab].copy_from_slice(b"external\0");
    put32(&mut bytes, 0x40c, 0x1280);
    put32(&mut bytes, 0x410, 1);
    put32(&mut bytes, 0x414, 2);
    put32(&mut bytes, 0x418, 1);
    put32(&mut bytes, 0x41c, 0x1240);
    put32(&mut bytes, 0x420, 0x1250);
    put32(&mut bytes, 0x424, 0x1258);
    put32(&mut bytes, 0x440, 0x1000);
    put32(&mut bytes, 0x444, 0x1290);
    put32(&mut bytes, 0x450, 0x1260);
    bytes[0x460..0x46d].copy_from_slice(b"entry_symbol\0");
    bytes[0x480..0x487].copy_from_slice(b"sample\0");
    bytes[0x490..0x49e].copy_from_slice(b"other.forward\0");
    bytes
}

pub fn sectionless_elf64() -> Vec<u8> {
    const BASE: u64 = 0x40_0000;
    const DYNAMIC: usize = 0xc0;
    const SYMBOLS: usize = 0x220;
    const STRINGS: usize = 0x270;
    const HASH: usize = 0x2b0;
    const JMPREL: usize = 0x2d0;
    const SLOT: u64 = 0x300;
    const CODE: u64 = 0x310;
    let names = b"\0external\0entry_symbol\0libfixture.so\0";
    let tags = [
        (1, 23), // DT_NEEDED
        (4, BASE + HASH as u64),
        (5, BASE + STRINGS as u64),
        (6, BASE + SYMBOLS as u64),
        (10, names.len() as u64),
        (11, 24),
        (2, 24),
        (20, 7),
        (23, BASE + JMPREL as u64),
        (0, 0),
    ];
    let mut bytes = vec![0; 0x320];
    bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    put16(&mut bytes, 16, 3);
    put16(&mut bytes, 18, 62);
    put32(&mut bytes, 20, 1);
    put64(&mut bytes, 32, 64);
    put16(&mut bytes, 52, 64);
    put16(&mut bytes, 54, 56);
    put16(&mut bytes, 56, 2);
    let size = bytes.len() as u64;
    for (at, kind, offset, size) in [(64, 1, 0, size), (120, 2, DYNAMIC, 16 * tags.len() as u64)] {
        put32(&mut bytes, at, kind);
        put32(&mut bytes, at + 4, 7);
        put64(&mut bytes, at + 8, offset as u64);
        put64(&mut bytes, at + 16, BASE + offset as u64);
        put64(&mut bytes, at + 32, size);
        put64(&mut bytes, at + 40, size);
    }
    for (index, (kind, value)) in tags.into_iter().enumerate() {
        put64(&mut bytes, DYNAMIC + 16 * index, kind);
        put64(&mut bytes, DYNAMIC + 16 * index + 8, value);
    }
    put32(&mut bytes, SYMBOLS + 24, 1);
    bytes[SYMBOLS + 28] = 0x12;
    put32(&mut bytes, SYMBOLS + 48, 10);
    bytes[SYMBOLS + 52] = 0x12;
    put16(&mut bytes, SYMBOLS + 54, 1);
    put64(&mut bytes, SYMBOLS + 56, BASE + CODE);
    put64(&mut bytes, SYMBOLS + 64, 1);
    bytes[STRINGS..STRINGS + names.len()].copy_from_slice(names);
    for (index, value) in [1, 3, 1, 0, 2, 0].into_iter().enumerate() {
        put32(&mut bytes, HASH + 4 * index, value);
    }
    put64(&mut bytes, JMPREL, BASE + SLOT);
    put64(&mut bytes, JMPREL + 8, (1 << 32) | 7);
    bytes[CODE as usize] = 0xc3;
    bytes
}
