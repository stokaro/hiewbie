//! Synthetic PE delay imports, bound descriptors, COFF symbols and PDB references.

#![allow(dead_code)]

#[path = "pe_coff_auxiliary.rs"]
pub mod coff_auxiliary;

pub const BASE: u64 = 0x40_0000;
pub const CODE: usize = 0x240;
pub const DELAY: usize = 0x300;
pub const LOOKUP: usize = 0x420;
pub const IAT: usize = 0x450;
pub const BOUND: usize = 0x550;
pub const DEBUG: usize = 0x600;
pub const RSDS: usize = 0x820;
pub const NB10: usize = 0x860;
pub const UNKNOWN: usize = 0x8a0;
pub const COFF: usize = 0x900;
pub const ORDINARY: usize = 0x700;
pub const ORDINARY_IAT: usize = 0x750;

pub fn image(bits: u8, legacy_va: bool) -> Vec<u8> {
    let wide = bits == 64;
    let width = usize::from(bits / 8);
    let optional = 0x98;
    let directory = optional + if wide { 112 } else { 96 };
    let section = directory + 16 * 8;
    let slot_address = |file| rva(file) + if legacy_va { BASE as u32 } else { 0 };
    let mut bytes = vec![0; 0xa00];
    bytes[..2].copy_from_slice(b"MZ");
    dword(&mut bytes, 0x3c, 0x80);
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    word(&mut bytes, 0x84, if wide { 0x8664 } else { 0x14c });
    word(&mut bytes, 0x86, 1);
    dword(&mut bytes, 0x8c, COFF as u32);
    dword(&mut bytes, 0x90, 4);
    word(&mut bytes, 0x94, (section - optional) as u16);
    word(&mut bytes, optional, if wide { 0x20b } else { 0x10b });
    dword(&mut bytes, optional + 16, rva(CODE));
    dword(
        &mut bytes,
        optional + if wide { 24 } else { 28 },
        BASE as u32,
    );
    for (field, value) in [(32, 0x1000), (36, 0x200), (56, 0x2000), (60, 0x200)] {
        dword(&mut bytes, optional + field, value);
    }
    dword(&mut bytes, directory - 4, 16);
    for (index, source, length) in [(6, DEBUG, 84), (11, BOUND, 0x60), (13, DELAY, 64)] {
        dword(&mut bytes, directory + index * 8, rva(source));
        dword(&mut bytes, directory + index * 8 + 4, length);
    }
    bytes[section..section + 5].copy_from_slice(b".text");
    for (field, value) in [
        (8, 0x600),
        (12, 0x1000),
        (16, 0x600),
        (20, 0x200),
        (36, 0xe000_0020),
    ] {
        dword(&mut bytes, section + field, value);
    }
    bytes[0x200..CODE].fill(0x90);
    bytes[CODE..CODE + 32].fill(0x90);
    for at in [CODE, CODE + 16] {
        bytes[at..at + 2].copy_from_slice(&[0xff, 0x15]);
        let pointer = if wide {
            (IAT - at - 6) as u32
        } else {
            BASE as u32 + rva(IAT)
        };
        dword(&mut bytes, at + 2, pointer);
    }
    bytes[CODE + 6] = 0xc3;
    dword(&mut bytes, DELAY, u32::from(!legacy_va));
    for (field, at) in [
        (4, 0x380),
        (8, 0x400),
        (12, IAT),
        (16, LOOKUP),
        (20, 0x480),
        (24, 0x4b0),
    ] {
        dword(&mut bytes, DELAY + field, slot_address(at));
    }
    dword(&mut bytes, DELAY + 28, 0x1234_5678);
    text(&mut bytes, 0x380, b"probe.dll");
    word(&mut bytes, 0x4e0, 7);
    text(&mut bytes, 0x4e2, b"named_symbol");
    let ordinal = (1u64 << (bits - 1)) | 17;
    thunk(&mut bytes, LOOKUP, width, u64::from(slot_address(0x4e0)));
    thunk(&mut bytes, LOOKUP + width, width, ordinal);
    for at in [IAT, 0x480, 0x4b0] {
        // On-disk addresses are different from both names and ordinals.
        thunk(&mut bytes, at, width, BASE + u64::from(rva(CODE + 6)));
        thunk(
            &mut bytes,
            at + width,
            width,
            BASE + u64::from(rva(CODE + 6)),
        );
    }

    dword(&mut bytes, BOUND, 0x1000_0001);
    word(&mut bytes, BOUND + 4, 24);
    word(&mut bytes, BOUND + 6, 1);
    dword(&mut bytes, BOUND + 8, 0x2000_0002);
    word(&mut bytes, BOUND + 12, 34);
    text(&mut bytes, BOUND + 24, b"probe.dll");
    text(&mut bytes, BOUND + 34, b"forward.dll");

    for (index, payload, length) in [(0, RSDS, 37), (1, NB10, 24), (2, UNKNOWN, 5)] {
        let at = DEBUG + index * 28;
        dword(&mut bytes, at + 12, 2);
        dword(&mut bytes, at + 16, length);
        dword(&mut bytes, at + 24, payload as u32);
    }
    bytes[RSDS..RSDS + 4].copy_from_slice(b"RSDS");
    bytes[RSDS + 4..RSDS + 20].copy_from_slice(&[
        0x78, 0x56, 0x34, 0x12, 0xcd, 0xab, 0x57, 0x13, 0x24, 0x68, 1, 2, 3, 4, 5, 6,
    ]);
    dword(&mut bytes, RSDS + 20, 3);
    text(&mut bytes, RSDS + 24, b"C:\\probe.pdb");
    bytes[NB10..NB10 + 4].copy_from_slice(b"NB10");
    dword(&mut bytes, NB10 + 8, 0x1234_5678);
    dword(&mut bytes, NB10 + 12, 7);
    text(&mut bytes, NB10 + 16, b"old.pdb");
    bytes[UNKNOWN..UNKNOWN + 5].copy_from_slice(b"NEW!\0");

    bytes[COFF..COFF + 5].copy_from_slice(b"local");
    dword(&mut bytes, COFF + 8, (CODE - 0x200) as u32);
    word(&mut bytes, COFF + 12, 1);
    word(&mut bytes, COFF + 14, 0x20);
    bytes[COFF + 16] = 3;
    bytes[COFF + 17] = 1;
    let long = COFF + 36;
    dword(&mut bytes, long + 4, 4);
    word(&mut bytes, long + 12, u16::MAX);
    bytes[long + 16] = 2;
    let undefined = COFF + 54;
    bytes[undefined..undefined + 8].copy_from_slice(b"external");
    bytes[undefined + 16] = 2;
    let strings = COFF + 72;
    dword(&mut bytes, strings, 25);
    text(&mut bytes, strings + 4, b"absolute_long_symbol");
    bytes
}

pub fn with_ordinary_import(bits: u8, legacy_va: bool, bound_only: bool) -> Vec<u8> {
    let mut bytes = image(bits, legacy_va);
    let directory = 0x98 + if bits == 64 { 112 } else { 96 };
    let width = usize::from(bits / 8);
    let lookup = 0x730;
    let hint = 0x790;
    dword(&mut bytes, directory + 8, rva(ORDINARY));
    dword(&mut bytes, directory + 12, 40);
    dword(&mut bytes, ORDINARY + 12, rva(0x380));
    dword(&mut bytes, ORDINARY + 16, rva(ORDINARY_IAT));
    if bound_only {
        dword(&mut bytes, ORDINARY + 4, u32::MAX);
        thunk(
            &mut bytes,
            ORDINARY_IAT,
            width,
            BASE + u64::from(rva(CODE + 6)),
        );
    } else {
        dword(&mut bytes, ORDINARY, rva(lookup));
        thunk(&mut bytes, lookup, width, u64::from(rva(hint)));
        thunk(&mut bytes, ORDINARY_IAT, width, u64::from(rva(hint)));
        text(&mut bytes, hint + 2, b"ordinary_symbol");
    }
    bytes
}

/// Three independently backed ordinary descriptors, with valid delay, bound, and COFF tables.
pub fn with_three_ordinary_imports(bits: u8) -> Vec<u8> {
    let mut bytes = image(bits, false);
    let directory = 0x98 + if bits == 64 { 112 } else { 96 };
    let width = usize::from(bits / 8);
    dword(&mut bytes, directory + 8, rva(ORDINARY));
    dword(&mut bytes, directory + 12, 80);
    for (index, (library, symbol)) in [
        ("alpha.dll", "alpha_fn"),
        ("middle.dll", "middle_fn"),
        ("omega.dll", "omega_fn"),
    ]
    .into_iter()
    .enumerate()
    {
        let at = ORDINARY + index * 20;
        let lookup = 0x660 + index * 0x18;
        let iat = 0x750 + index * 0x18;
        let name = 0x6a8 + index * 0x10;
        let hint = 0x6d8 + index * 0x0c;
        for (field, pointed_to) in [(0, lookup), (12, name), (16, iat)] {
            dword(&mut bytes, at + field, rva(pointed_to));
        }
        thunk(&mut bytes, lookup, width, u64::from(rva(hint)));
        thunk(&mut bytes, iat, width, u64::from(rva(hint)));
        text(&mut bytes, name, library.as_bytes());
        text(&mut bytes, hint + 2, symbol.as_bytes());
    }
    bytes
}

pub fn with_empty_ordinary_dll_name(bits: u8) -> Vec<u8> {
    let mut bytes = with_three_ordinary_imports(bits);
    bytes[0x6b8] = 0;
    bytes
}

pub fn with_unterminated_ordinary_iat(bits: u8) -> Vec<u8> {
    let mut bytes = with_three_ordinary_imports(bits);
    dword(&mut bytes, 0x768 + usize::from(bits / 8), 1);
    bytes
}

/// Give the ordinal, stored RVA, and name sorts three independent orders.
pub fn add_export_order_case(bytes: &mut [u8], bits: u8, at: usize, named_forwarder: bool) {
    let directory = 0x98 + if bits == 64 { 112 } else { 96 };
    dword(bytes, directory, rva(at));
    dword(bytes, directory + 4, 0x100);
    for (field, value) in [
        (0xc, rva(at + 0x80)),
        (0x10, 1),
        (0x14, 4),
        (0x18, if named_forwarder { 4 } else { 3 }),
        (0x1c, rva(at + 0x40)),
        (0x20, rva(at + 0x50)),
        (0x24, rva(at + 0x60)),
    ] {
        dword(bytes, at + field, value);
    }
    for (index, target) in [0x240, at + 0x90, 0x230, 0x248].into_iter().enumerate() {
        dword(bytes, at + 0x40 + index * 4, rva(target));
    }
    let names = [
        (0x68, 2, &b"alpha"[..]),
        (0x70, 3, &b"delta"[..]),
        (0x9f, 1, &b"route"[..]),
        (0x78, 0, &b"zulu"[..]),
    ];
    for (index, (offset, ordinal, name)) in names
        .into_iter()
        .filter(|&(_, ordinal, _)| named_forwarder || ordinal != 1)
        .enumerate()
    {
        dword(bytes, at + 0x50 + index * 4, rva(at + offset));
        word(bytes, at + 0x60 + index * 2, ordinal);
        text(bytes, at + offset, name);
    }
    text(bytes, at + 0x80, b"sample");
    text(bytes, at + 0x90, b"other.forward");
}

pub fn with_sorted_exports(bits: u8, named_forwarder: bool) -> Vec<u8> {
    let mut bytes = image(bits, false);
    add_export_order_case(&mut bytes, bits, 0x700, named_forwarder);
    bytes
}

pub fn with_unterminated_forwarder(bits: u8) -> Vec<u8> {
    let mut bytes = with_sorted_exports(bits, true);
    // Ordinal two points to the last byte of the export directory. The next
    // byte exists in the file but is outside both the directory and section.
    dword(&mut bytes, 0x744, rva(0x7ff));
    bytes[0x7ff] = b'A';
    bytes
}

pub fn rva(at: usize) -> u32 {
    (at + 0xe00) as u32
}

pub fn word(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

pub fn dword(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn text(bytes: &mut [u8], at: usize, value: &[u8]) {
    bytes[at..at + value.len()].copy_from_slice(value);
    bytes[at + value.len()] = 0;
}

fn thunk(bytes: &mut [u8], at: usize, width: usize, value: u64) {
    bytes[at..at + width].copy_from_slice(&value.to_le_bytes()[..width]);
}
