//! Generated PE32 mappings for checked Goto tests. The bytes are never executed.

#[allow(dead_code)]
pub const OPTIONAL: usize = 0x98;
#[allow(dead_code)]
pub const TEXT_HEADER: usize = OPTIONAL + 96;
#[allow(dead_code)]
pub const DATA_HEADER: usize = TEXT_HEADER + 40;

pub fn pe32() -> Vec<u8> {
    let mut bytes = vec![0; 0x620];
    bytes[..2].copy_from_slice(b"MZ");
    put32(&mut bytes, 0x3c, 0x80);
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    bytes[0x84..0x86].copy_from_slice(&0x14c_u16.to_le_bytes());
    bytes[0x86..0x88].copy_from_slice(&2_u16.to_le_bytes());
    bytes[0x94..0x96].copy_from_slice(&96_u16.to_le_bytes());
    bytes[OPTIONAL..OPTIONAL + 2].copy_from_slice(&0x10b_u16.to_le_bytes());
    for (field, value) in [
        (16, 0x1000),
        (28, 0x400000),
        (32, 0x1000),
        (36, 0x200),
        (56, 0x3000),
        (60, 0x200),
    ] {
        put32(&mut bytes, OPTIONAL + field, value);
    }
    for (header, name, virtual_size, address, file, flags) in [
        (TEXT_HEADER, b".text", 0x280, 0x1000, 0x200, 0x6000_0020),
        (DATA_HEADER, b".data", 0x100, 0x2000, 0x400, 0xc000_0040),
    ] {
        bytes[header..header + name.len()].copy_from_slice(name);
        for (field, value) in [
            (8, virtual_size),
            (12, address),
            (16, 0x200),
            (20, file),
            (36, flags),
        ] {
            put32(&mut bytes, header + field, value);
        }
    }
    bytes[0x220..0x222].copy_from_slice(&[0xeb, 4]);
    bytes[0x226] = 0xc3;
    bytes[0x420] = 0xa5;
    bytes[0x600..0x607].copy_from_slice(b"OVERLAY");
    bytes
}

pub fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}
