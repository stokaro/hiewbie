//! Independently authored Game Boy Advance files for format and workflow tests.
//!
//! They hold a few instructions and a header with a correct checksum. The bytes
//! of the logo that a console compares are generated placeholders, so no console
//! starts them. Nothing comes from a commercial ROM.

/// The code behind the header, where the entry branch leads.
pub const RAM_ENTRY: usize = 0xc0;
/// The first A32 instruction that does something.
pub const START: usize = 0xe4;
/// The Thumb function that the A32 code starts.
pub const THUMB: usize = 0xfc;
/// The Thumb function that it calls, which goes to A32 code with `bx pc`.
pub const CALLED: usize = 0x108;

/// A file of 512 bytes that works as a cartridge and as a multiboot image.
pub fn image() -> Vec<u8> {
    let mut image = vec![0; 0x200];
    word(&mut image, 0x00, 0xea00_002e); // b C0
    for (at, byte) in image[0x04..0xa0].iter_mut().enumerate() {
        *byte = (at * 37 + 11) as u8;
    }
    image[0xa0..0xa7].copy_from_slice(b"HB DEMO");
    image[0xac..0xb0].copy_from_slice(b"AHBE");
    image[0xb0..0xb2].copy_from_slice(b"HB");
    image[0xb2] = 0x96;
    image[0xbc] = 2;
    for (at, code) in [
        (0xc0, 0xea00_0007),  // b E4, the entry of a multiboot image
        (0xe0, 0xeaff_ffff),  // b E4, the entry for a GameCube
        (0xe4, 0xe3a0_0301),  // mov r0,#0x4000000
        (0xe8, 0xe580_0208),  // str r0,[r0,#0x208]
        (0xec, 0xe59f_1010),  // ldr r1,[104]
        (0xf0, 0xe28f_2005),  // adr r2,FD
        (0xf4, 0xe12f_ff12),  // bx r2
        (0xf8, 0xea00_03c0),  // b 1000, behind the end of the file
        (0x104, 0x0800_00fd), // the address of the Thumb function
        (0x10c, 0xe12f_ff1e), // bx lr
    ] {
        word(&mut image, at, code);
    }
    for (at, code) in [
        (0xfc, 0x4901_u16), // ldr r1,[104]
        (0xfe, 0xf000),     // bl 108
        (0x100, 0xf803),
        (0x102, 0xe7fe), // b 102
        (0x108, 0x4778), // bx pc, to the A32 code at 10C
        (0x10a, 0x46c0), // mov r8,r8
    ] {
        image[at..at + 2].copy_from_slice(&code.to_le_bytes());
    }
    sign(&mut image);
    image
}

fn word(image: &mut [u8], at: usize, value: u32) {
    image[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// Write the header checksum that the bytes have.
pub fn sign(image: &mut [u8]) {
    let sum = image[0xa0..0xbd]
        .iter()
        .fold(0x19_u8, |sum, byte| sum.wrapping_add(*byte));
    image[0xbd] = sum.wrapping_neg();
}
