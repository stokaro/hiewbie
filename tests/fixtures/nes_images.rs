//! Independently authored NES homebrew fixtures for format and workflow tests.
//!
//! The NROM image boots into a five-byte loop and contains one CHR tile plus
//! profile-declared nametable, palette, pointer table, and text data. It is not
//! derived from a commercial ROM or an upstream binary.

pub const HEADER: usize = 16;
pub const PRG_BANK: usize = 16 * 1024;
pub const CHR_BANK: usize = 8 * 1024;

pub fn homebrew() -> Vec<u8> {
    let mut image = vec![0; HEADER + 2 * PRG_BANK + CHR_BANK];
    image[..4].copy_from_slice(b"NES\x1a");
    image[4] = 2;
    image[5] = 1;
    image[6] = 1; // vertical nametable mirroring
    image[7] = 8; // NES 2.0
    image[10] = 7; // 8 KiB declared volatile PRG-RAM
    image[11] = 0; // CHR-ROM, no declared CHR-RAM
    let prg = &mut image[HEADER..HEADER + 2 * PRG_BANK];
    prg.fill(0xEA); // 6502 NOP padding
    prg[PRG_BANK + 0x100..PRG_BANK + 0x104].copy_from_slice(&[0x78, 0xD8, 0x4C, 0x00]); // SEI; CLD; JMP $C100
    prg[PRG_BANK + 0x104] = 0xC1;
    prg[PRG_BANK + 0x200] = 0x40; // NMI: RTI
    prg[PRG_BANK + 0x300] = 0x40; // IRQ: RTI
    prg[PRG_BANK + 0x400..PRG_BANK + 0x408].copy_from_slice(b"HB263NES");
    prg[PRG_BANK + 0x500..PRG_BANK + 0x506].copy_from_slice(b"HELLO\0");
    // Three explicit (count, value) runs for the profile decoder.
    prg[PRG_BANK + 0x600..PRG_BANK + 0x606].copy_from_slice(&[3, b'A', 2, b'B', 1, b'C']);
    // One nametable: 960 tile identifiers followed by 64 attribute bytes.
    prg[PRG_BANK + 0x800..PRG_BANK + 0x800 + 960].fill(1);
    prg[PRG_BANK + 0x800 + 960..PRG_BANK + 0xC00].fill(0b11_10_01_00);
    prg[PRG_BANK + 0xC00..PRG_BANK + 0xC20].copy_from_slice(&[0x0F, 0x01, 0x11, 0x21].repeat(8));
    prg[PRG_BANK + 0xC20..PRG_BANK + 0xC26].copy_from_slice(&[0x00, 0xC5, 0x00, 0xC8, 0x00, 0xCC]);
    prg[2 * PRG_BANK - 6..2 * PRG_BANK].copy_from_slice(&[0x00, 0xC2, 0x00, 0xC1, 0x00, 0xC3]);
    let chr = &mut image[HEADER + 2 * PRG_BANK..];
    // Tile zero: left half color index 1, right half color index 2.
    for row in 0..8 {
        chr[row] = 0xF0;
        chr[8 + row] = 0x0F;
    }
    image
}

pub fn uxrom(prg_banks: usize) -> Vec<u8> {
    assert!((2..=255).contains(&prg_banks));
    let mut image = vec![0; HEADER + prg_banks * PRG_BANK];
    image[..4].copy_from_slice(b"NES\x1a");
    image[4] = prg_banks as u8;
    image[6] = 0x20; // mapper 2
    for bank in 0..prg_banks {
        image[HEADER + bank * PRG_BANK..HEADER + (bank + 1) * PRG_BANK].fill(bank as u8);
    }
    let end = image.len();
    image[end - 6..].copy_from_slice(&[0x00, 0x80, 0x00, 0xC0, 0x00, 0x60]);
    image
}

pub fn cnrom(chr_banks: usize) -> Vec<u8> {
    assert!((1..=255).contains(&chr_banks));
    let mut image = vec![0; HEADER + 2 * PRG_BANK + chr_banks * CHR_BANK];
    image[..4].copy_from_slice(b"NES\x1a");
    image[4] = 2;
    image[5] = chr_banks as u8;
    image[6] = 0x30; // mapper 3
    for bank in 0..chr_banks {
        image[HEADER + 2 * PRG_BANK + bank * CHR_BANK
            ..HEADER + 2 * PRG_BANK + (bank + 1) * CHR_BANK]
            .fill(bank as u8);
    }
    image[HEADER + 2 * PRG_BANK - 6..HEADER + 2 * PRG_BANK]
        .copy_from_slice(&[0x00, 0x80, 0x00, 0xC0, 0x00, 0xC0]);
    image
}
