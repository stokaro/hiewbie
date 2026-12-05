//! Generated ELF32/AArch64 RELA import slots in either data byte order.

pub fn sectionless(big: bool) -> Vec<u8> {
    const BASE: u32 = 0x40_0000;
    const DYNAMIC: usize = 0xc0;
    const SYMBOLS: usize = 0x1c0;
    const STRINGS: usize = 0x220;
    const HASH: usize = 0x260;
    const RELA: usize = 0x2a0;
    const JMPREL: usize = 0x2b0;
    let names = b"\0core_call\0core_data\0libfixture.so\0";
    let half = |bytes: &mut [u8], at: usize, value: u16| {
        let data = if big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        };
        bytes[at..at + 2].copy_from_slice(&data);
    };
    let word = |bytes: &mut [u8], at: usize, value: u32| {
        let data = if big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        };
        bytes[at..at + 4].copy_from_slice(&data);
    };
    let tags = [
        (1, 21), // DT_NEEDED links to libfixture.so.
        (4, BASE + HASH as u32),
        (5, BASE + STRINGS as u32),
        (6, BASE + SYMBOLS as u32),
        (10, names.len() as u32),
        (11, 16),
        (7, BASE + RELA as u32),
        (8, 12),
        (9, 12),
        (23, BASE + JMPREL as u32),
        (20, 7), // DT_PLTREL selects RELA.
        (2, 12),
        (0, 0),
    ];
    // The JUMP_SLOT occupies the final four backed bytes.
    let mut bytes = vec![0; 0x304];
    bytes[..7].copy_from_slice(&[0x7f, b'E', b'L', b'F', 1, if big { 2 } else { 1 }, 1]);
    half(&mut bytes, 16, 3);
    half(&mut bytes, 18, 183);
    word(&mut bytes, 20, 1);
    word(&mut bytes, 28, 52);
    half(&mut bytes, 40, 52);
    half(&mut bytes, 42, 32);
    half(&mut bytes, 44, 2);
    let load_size = bytes.len() as u32;
    for (offset, start, kind, size) in [
        (52, 0, 1, load_size),
        (84, DYNAMIC as u32, 2, 8 * tags.len() as u32),
    ] {
        for (index, value) in [kind, start, BASE + start, BASE + start, size, size, 6, 4]
            .into_iter()
            .enumerate()
        {
            word(&mut bytes, offset + index * 4, value);
        }
    }
    for (index, (tag, value)) in tags.into_iter().enumerate() {
        word(&mut bytes, DYNAMIC + index * 8, tag);
        word(&mut bytes, DYNAMIC + index * 8 + 4, value);
    }
    word(&mut bytes, SYMBOLS + 16, 1);
    bytes[SYMBOLS + 16 + 12] = 0x12;
    word(&mut bytes, SYMBOLS + 32, 11);
    bytes[SYMBOLS + 32 + 12] = 0x11;
    bytes[STRINGS..STRINGS + names.len()].copy_from_slice(names);
    for (index, value) in [1, 3, 1, 0, 2, 0].into_iter().enumerate() {
        word(&mut bytes, HASH + index * 4, value);
    }
    word(&mut bytes, RELA, BASE + 0x2fc);
    word(&mut bytes, RELA + 4, 0x2b5);
    word(&mut bytes, JMPREL, BASE + 0x300);
    word(&mut bytes, JMPREL + 4, 0x1b6);
    word(&mut bytes, 0x300, BASE + 0x140);
    bytes
}

/// The GLOB_DAT for core_data and JUMP_SLOT for core_call name the same word.
pub fn with_shared_slot(big: bool) -> Vec<u8> {
    let mut bytes = sectionless(big);
    let slot_address = 0x0040_0300_u32;
    let stored = if big {
        slot_address.to_be_bytes()
    } else {
        slot_address.to_le_bytes()
    };
    bytes[0x2a0..0x2a4].copy_from_slice(&stored);
    bytes
}
