//! Independently authored Game Boy cartridges for format and workflow tests.
//!
//! They hold a few instructions and a header with correct checksums. Of the
//! logo that a console compares they have only the first eight bytes, which are
//! the signature of the format, so no console starts them. Nothing comes from a
//! commercial ROM.

pub const BANK: usize = 16 * 1024;
/// Where the code behind the entry starts.
pub const START: usize = 0x150;

/// A cartridge of `banks` banks with the type byte `kind`.
///
/// The entry is `NOP`, `JP $0150`. The code there calls `$4000` and `$0160`,
/// ends in a loop and has a jump to work RAM behind it. Each bank from 1 on
/// starts with `LD A,<bank>` and `RET`.
pub fn cartridge(kind: u8, banks: usize) -> Vec<u8> {
    assert!(banks.is_power_of_two() && (2..=512).contains(&banks));
    let mut image = vec![0; banks * BANK];
    image[0x100..0x104].copy_from_slice(&[0x00, 0xc3, 0x50, 0x01]);
    image[0x104..0x10c].copy_from_slice(&[0xce, 0xed, 0x66, 0x66, 0xcc, 0x0d, 0x00, 0x0b]);
    image[0x134..0x13b].copy_from_slice(b"HB DEMO");
    image[0x143] = 0x80;
    image[0x144..0x146].copy_from_slice(b"HB");
    image[0x146] = 3;
    image[0x147] = kind;
    image[0x148] = banks.trailing_zeros() as u8 - 1;
    image[0x14a] = 1;
    image[0x14b] = 0x33;
    image[START..START + 0x10].copy_from_slice(&[
        0xcd, 0x00, 0x40, // CALL $4000
        0xcd, 0x60, 0x01, // CALL $0160
        0xe0, 0x44, // LDH ($FF44),A
        0x22, // LD (HL+),A
        0xcb, 0x37, // SWAP A
        0x18, 0xfe, // JR $015B
        0xc3, 0x00, 0xc0, // JP $C000
    ]);
    image[0x160] = 0xc9; // RET
    for bank in 1..banks {
        image[bank * BANK..][..3].copy_from_slice(&[0x3e, bank as u8, 0xc9]);
    }
    sign(&mut image);
    image
}

/// Write the checksums that the bytes have.
pub fn sign(image: &mut [u8]) {
    let mut sum = 0_u8;
    for byte in &image[0x134..0x14d] {
        sum = sum.wrapping_sub(*byte).wrapping_sub(1);
    }
    image[0x14d] = sum;
    image[0x14e..0x150].fill(0);
    let sum: u64 = image.iter().map(|byte| u64::from(*byte)).sum();
    image[0x14e..0x150].copy_from_slice(&(sum as u16).to_be_bytes());
}
