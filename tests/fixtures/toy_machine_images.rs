//! Generated executables for the `toy-machine` test plugin
//! (`tests/fixtures/plugins/toy-machine`). Their machine values belong to no
//! real machine.

/// `e_machine` and the COFF `Machine` that the plugin claims.
pub const MACHINE: u16 = 60000;
/// The Mach-O `cputype` that the plugin claims.
pub const CPU_TYPE: u32 = 16_777_312;
/// Where [`PROGRAM`] is loaded in every image.
pub const ELF_CODE: u64 = 0x0040_0100;
pub const PE_CODE: u64 = 0x0040_1000;
pub const MACHO_CODE: u64 = 0x1_0000_0100;
/// Its file offset in the ELF and Mach-O images, and in the PE image.
pub const CODE_OFFSET: u64 = 0x100;
pub const PE_CODE_OFFSET: u64 = 0x200;

/// Every length of the instruction set and two branches with a delay slot.
#[rustfmt::skip]
pub const PROGRAM: [u8; 54] = [
    0x01, 0x01, 0x12, 0x34,             // 00 LDI R1, #1234 or #3412
    0x03, 0x05,                         // 04 JSR 10
    0x01, 0x02, 0x00, 0x05,             // 06 LDI R2 in the delay slot
    0x02, 0xfa,                         // 0A BRA 06
    0x00, 0x00,                         // 0C NOP in the delay slot
    0x20, 0x03,                         // 0E MUL R3, extended profile only
    0x10, 0x04, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, // 10 LDV R4
    0x12, 0x05, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, // 20 LDW R5
    0x04, 0x00,                         // 32 RTS
    0x00, 0x00,                         // 34 NOP in the delay slot
];

/// A big-endian ELF32 file with one executable segment and these `e_flags`.
pub fn elf(machine: u16, flags: u32) -> Vec<u8> {
    let mut image = Vec::new();
    image.extend(b"\x7fELF\x01\x02\x01\0\0\0\0\0\0\0\0\0");
    let half = |image: &mut Vec<u8>, value: u16| image.extend(value.to_be_bytes());
    let word = |image: &mut Vec<u8>, value: u32| image.extend(value.to_be_bytes());
    half(&mut image, 2);
    half(&mut image, machine);
    word(&mut image, 1);
    word(&mut image, ELF_CODE as u32);
    word(&mut image, 52);
    word(&mut image, 0);
    word(&mut image, flags);
    for value in [52, 32, 1, 40, 0, 0] {
        half(&mut image, value);
    }
    let end = CODE_OFFSET as u32 + PROGRAM.len() as u32;
    for value in [1, 0, 0x0040_0000, 0x0040_0000, end, end, 5, 0x1000] {
        word(&mut image, value);
    }
    image.resize(CODE_OFFSET as usize, 0);
    image.extend(PROGRAM);
    image
}

/// A PE32 image with one code section.
pub fn pe(machine: u16) -> Vec<u8> {
    let mut image = vec![0; PE_CODE_OFFSET as usize];
    image[..2].copy_from_slice(b"MZ");
    image[0x3c] = 0x40;
    image[0x40..0x44].copy_from_slice(b"PE\0\0");
    let mut put = |offset: usize, bytes: &[u8]| {
        image[offset..offset + bytes.len()].copy_from_slice(bytes);
    };
    put(0x44, &machine.to_le_bytes());
    put(0x46, &1u16.to_le_bytes());
    put(0x54, &0xe0u16.to_le_bytes());
    put(0x56, &0x0102u16.to_le_bytes());
    // The optional header.
    put(0x58, &0x010bu16.to_le_bytes());
    for (offset, value) in [
        (0x68, 0x1000u32),
        (0x6c, 0x1000),
        (0x74, 0x0040_0000),
        (0x78, 0x1000),
        (0x7c, 0x200),
        (0x90, 0x2000),
        (0x94, 0x200),
        (0xb4, 16),
    ] {
        put(offset, &value.to_le_bytes());
    }
    put(0x88, &4u16.to_le_bytes());
    put(0x9c, &3u16.to_le_bytes());
    // The section table.
    put(0x138, b".text\0\0\0");
    for (offset, value) in [
        (0x140, PROGRAM.len() as u32),
        (0x144, 0x1000),
        (0x148, 0x200),
        (0x14c, PE_CODE_OFFSET as u32),
        (0x15c, 0x6000_0020),
    ] {
        put(offset, &value.to_le_bytes());
    }
    image.extend(PROGRAM);
    image.resize(0x400, 0);
    image
}

/// A little-endian 64-bit Mach-O executable with one code section.
pub fn macho(cpu_type: u32, cpu_subtype: u32) -> Vec<u8> {
    let mut image = Vec::new();
    let word = |image: &mut Vec<u8>, value: u32| image.extend(value.to_le_bytes());
    let long = |image: &mut Vec<u8>, value: u64| image.extend(value.to_le_bytes());
    let name = |image: &mut Vec<u8>, text: &str| {
        let mut bytes = [0; 16];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        image.extend(bytes);
    };
    for value in [0xfeed_facf, cpu_type, cpu_subtype, 2, 2, 152 + 24, 1, 0] {
        word(&mut image, value);
    }
    let end = CODE_OFFSET + PROGRAM.len() as u64;
    word(&mut image, 0x19);
    word(&mut image, 152);
    name(&mut image, "__TEXT");
    for value in [0x1_0000_0000, 0x1000, 0, end] {
        long(&mut image, value);
    }
    for value in [5, 5, 1, 0] {
        word(&mut image, value);
    }
    name(&mut image, "__text");
    name(&mut image, "__TEXT");
    long(&mut image, MACHO_CODE);
    long(&mut image, PROGRAM.len() as u64);
    for value in [CODE_OFFSET as u32, 1, 0, 0, 0x8000_0400, 0, 0, 0] {
        word(&mut image, value);
    }
    word(&mut image, 0x8000_0028);
    word(&mut image, 24);
    long(&mut image, CODE_OFFSET);
    long(&mut image, 0);
    image.resize(CODE_OFFSET as usize, 0);
    image.extend(PROGRAM);
    image
}
