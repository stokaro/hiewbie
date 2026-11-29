//! Original synthetic Mach-O with an embedded CodeDirectory declaration.

pub fn signed_macho(scatter: u32) -> Vec<u8> {
    let mut bytes = vec![0; 0x500];
    bytes[..4].copy_from_slice(&[0xcf, 0xfa, 0xed, 0xfe]);
    for (at, value) in [
        (4, 0x0100_000c_u32),
        (12, 2),
        (16, 1),
        (20, 16),
        (32, 0x1d),
        (36, 16),
        (40, 0x400),
        (44, 0x80),
    ] {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    for (at, value) in [
        (0x400, 0xfade_0cc0_u32),
        (0x404, 100),
        (0x408, 1),
        (0x410, 20),
        (0x414, 0xfade_0c02),
        (0x418, 80),
        (0x41c, 0x20100),
        (0x424, 48),
        (0x430, 1),
        (0x434, 0x380),
        (0x440, scatter),
    ] {
        bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
    }
    bytes[0x438] = 32;
    bytes[0x43b] = 12;
    bytes
}
