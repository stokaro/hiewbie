//! Independently authored ESP application images for format and workflow tests.
//!
//! Each program has a few instructions of its own, which GNU as of Espressif's
//! toolchain encoded. The headers follow the chapter "Firmware Image Format" of the
//! esptool documentation. Nothing comes from a released firmware.

/// The chip numbers of the extended header.
pub const ESP32: u16 = 0;
pub const ESP32S3: u16 = 9;
/// A chip with a RISC-V processor.
pub const ESP32C3: u16 = 5;

/// The first instruction of the ESP32 program, and its file offset.
pub const ENTRY: u32 = 0x4008_0008;
pub const ENTRY_OFFSET: usize = 0x38;
/// The word that its `L32R` reads.
pub const LITERAL_OFFSET: usize = 0x30;
/// The function that its first `CALL8` calls.
pub const LOCAL: u32 = 0x4008_002c;
pub const LOCAL_OFFSET: usize = 0x5c;
/// The functions in the flash memory, and the file offset of the first one.
pub const FLASH: u32 = 0x400d_0020;
pub const FLASH_OFFSET: usize = 0x90;

/// 40080000: the address of the data and of a function in the flash memory.
/// 40080008: `entry a1,32`, `l32r a2`, `l32i.n a3,a2,0`, `call8 4008002C`, `l32r a8`,
/// `callx8 a8`, `call8 40008534` of the ROM, `beqz.n a10,40080023`, `loop a3,40080023`,
/// `addi.n a2,a2,4`, `mul.s f1,f2,f3`, `call8 400D0028` and a jump to itself.
/// 4008002C: `entry a1,32`, `bnez a2,40080029`, `movi.n a2,1` and `retw.n`.
const PROGRAM: [u8; 56] = [
    0x00, 0x00, 0xfb, 0x3f, 0x20, 0x00, 0x0d, 0x40, 0x36, 0x41, 0x00, 0x21, 0xfd, 0xff, 0x38, 0x02,
    0xa5, 0x01, 0x00, 0x81, 0xfc, 0xff, 0xe0, 0x08, 0x00, 0xa5, 0x51, 0x88, 0x8c, 0x3a, 0x76, 0x83,
    0x01, 0x4b, 0x22, 0x30, 0x12, 0x2a, 0x25, 0x00, 0x50, 0x06, 0xff, 0xff, 0x36, 0x41, 0x00, 0x56,
    0x62, 0xff, 0x0c, 0x12, 0x1d, 0xf0, 0x00, 0x00,
];
/// 400D0020: `entry a1,32`, `movi a2,0x123` and `retw.n`. 400D0028: `entry a1,32`,
/// `movi.n a4,7` and `jx a4`.
const FLASH_PROGRAM: [u8; 16] = [
    0x36, 0x41, 0x00, 0x22, 0xa1, 0x23, 0x1d, 0xf0, 0x36, 0x41, 0x00, 0x0c, 0x74, 0xa0, 0x04, 0x00,
];

/// An image with segments at load addresses. `None` is the ESP8266, whose header
/// does not name a chip.
pub fn image(chip: Option<u16>, entry: u32, segments: &[(u32, &[u8])]) -> Vec<u8> {
    // DIO, 4 MB and 40 MHz.
    let size = if chip.is_some() { 0x20 } else { 0x40 };
    let mut image = vec![0xe9, segments.len() as u8, 2, size];
    image.extend(entry.to_le_bytes());
    if let Some(chip) = chip {
        // No pin for write protection, and the revisions 0.0 to 3.99.
        image.extend([0xee, 0, 0, 0]);
        image.extend(chip.to_le_bytes());
        image.extend([0, 0, 0, 0x8f, 1, 0, 0, 0, 0, 0]);
    }
    for (address, bytes) in segments {
        image.extend(address.to_le_bytes());
        image.extend((bytes.len() as u32).to_le_bytes());
        image.extend(*bytes);
    }
    image.resize(image.len() | 15, 0);
    let sum = segments
        .iter()
        .flat_map(|(_, bytes)| *bytes)
        .fold(0xef, |sum, byte| sum ^ byte);
    image.push(sum);
    image
}

/// A program for the ESP32: data, code for the RAM, padding and code for the
/// flash memory.
pub fn esp32() -> Vec<u8> {
    image(
        Some(ESP32),
        ENTRY,
        &[
            (0x3ffb_0000, &[5, 0, 0, 0, b'd', b'a', b't', b'a']),
            (0x4008_0000, &PROGRAM),
            (0, &[0; 24]),
            (FLASH, &FLASH_PROGRAM),
        ],
    )
}

/// A file as the Arduino core makes it for the ESP8266: the boot loader and, at
/// 1000h, the program.
pub fn esp8266() -> Vec<u8> {
    // `movi.n a0,0` and a jump to it.
    let boot = [0x0c, 0x00, 0x86, 0xfe, 0xff, 0, 0, 0];
    let mut file = image(None, 0x4010_f000, &[(0x4010_f000, &boot)]);
    file.resize(0x1000, 0xaa);
    // 40201010: `movi.n a2,5`, `mull a2,a2,a2` and a jump to the start.
    let flash = [0x0c, 0x52, 0x20, 0x22, 0x82, 0xc6, 0xfd, 0xff];
    // 40100000: two addresses. 40100008: `addi a1,a1,-16`, `s32i.n a0,a1,12`, `l32r a2`,
    // `call0 40100020`, `l32r a0`, `callx0 a0`, `l32i.n a0,a1,12`, `addi a1,a1,16` and
    // `ret.n`. 40100020: `l32i.n a2,a2,0`, `ret.n` and `entry a1,32`, which this chip lacks.
    let ram = [
        0x00, 0x80, 0xfe, 0x3f, 0x10, 0x10, 0x20, 0x40, 0x12, 0xc1, 0xf0, 0x09, 0x31, 0x21, 0xfc,
        0xff, 0xc5, 0x00, 0x00, 0x01, 0xfc, 0xff, 0xc0, 0x00, 0x00, 0x08, 0x31, 0x12, 0xc1, 0x10,
        0x0d, 0xf0, 0x28, 0x02, 0x0d, 0xf0, 0x36, 0x41, 0x00, 0x00,
    ];
    file.extend(image(
        None,
        0x4010_0008,
        &[(0x4020_1010, &flash), (0x4010_0000, &ram)],
    ));
    file
}

/// A copy of the flash memory of an ESP32-S3: the boot loader and, at 10000h, the
/// program.
pub fn esp32s3_flash() -> Vec<u8> {
    // `entry a1,32` and a jump to itself.
    let boot = [0x36, 0x41, 0x00, 0x06, 0xff, 0xff, 0, 0];
    let mut file = image(Some(ESP32S3), 0x403c_8700, &[(0x403c_8700, &boot)]);
    file.resize(0x1_0000, 0xff);
    // 40374000: two addresses. 40374008: `entry a1,32`, `l32r a2`,
    // `ee.vld.128.ip q0,a2,16`, `ee.vmulas.s16.qacc.ldbc.incp.qup q3,a2,q0,q1,q4,q5`,
    // `ee.set_bit_gpio_out 3`, `l32r a8`, `callx8 a8` and `retw.n`.
    let ram = [
        0x00, 0x80, 0xc8, 0x3f, 0x20, 0x00, 0x00, 0x42, 0x36, 0x41, 0x00, 0x21, 0xfd, 0xff, 0x24,
        0x01, 0x83, 0x2e, 0x08, 0xcd, 0xe1, 0x34, 0x40, 0x75, 0x81, 0xfb, 0xff, 0xe0, 0x08, 0x00,
        0x1d, 0xf0,
    ];
    // 42000020: `entry a1,32`, `salt a2,a2,a3` and `retw.n`.
    let flash = [0x36, 0x41, 0x00, 0x30, 0x22, 0x72, 0x1d, 0xf0];
    file.extend(image(
        Some(ESP32S3),
        0x4037_4008,
        &[(0x4037_4000, &ram), (0x4200_0020, &flash)],
    ));
    file
}

/// A program for the ESP32-C3, whose code is RISC-V. 40380000: `c.jal 40380040` and a
/// jump to itself. 40380040: `addi a0,a0,1` and a return. A processor with registers of
/// 64 bits reads the call as `c.addiw`.
pub fn esp32c3() -> Vec<u8> {
    let mut code = vec![0x81, 0x20, 0x01, 0xa0];
    code.resize(0x40, 0);
    code.extend([0x13, 0x05, 0x15, 0x00, 0x82, 0x80, 0x00, 0x00]);
    image(Some(ESP32C3), 0x4038_0000, &[(0x4038_0000, &code)])
}
