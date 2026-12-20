//! Original MIT-licensed ELF fixtures, generated from integer fields and names.
//! No foreign executable, toolchain output, or proprietary HIEW material is used.
//! Offsets are deliberately fixed so consumers can assert independent answers.

pub const TEXT: usize = 0x200;
pub const DATA: usize = 0x280;
pub const RELOCATIONS: usize = 0x300;
pub const SYMBOLS: usize = 0x380;
pub const STRINGS: usize = 0x400;
pub const SECTION_NAMES: usize = 0x430;
pub const EXTENDED_INDICES: usize = 0x4b0;
pub const RELR: usize = 0x4d0;
pub const SECTIONS: usize = 0x500;
pub const BASE: u64 = 0x40_0000;
pub const EXTENDED_DATA_SECTION: usize = 0xff00;
pub const EXTENDED_NAME_SECTION: usize = 0xff01;

/// ELF64 executable with an optional PT_INTERP and a PT_DYNAMIC backed by
/// .dynamic and .dynstr. The three data areas begin at 200h, 300h and 500h.
#[allow(dead_code, reason = "Shared by the H21 replay and ELF library tests")]
pub fn needed(interpreter: Option<&str>, names: &[&str], with_symtab: bool) -> Vec<u8> {
    let mut bytes = vec![0; 0x900];
    bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    put16(&mut bytes, 16, 2, false);
    put16(&mut bytes, 18, 62, false);
    put32(&mut bytes, 20, 1, false);
    put64(&mut bytes, 24, BASE + 0x180, false);
    put64(&mut bytes, 32, 0x40, false);
    put64(&mut bytes, 40, 0x700, false);
    for (index, value) in [64, 56, 2 + u16::from(interpreter.is_some()), 64, 4, 3]
        .into_iter()
        .enumerate()
    {
        put16(&mut bytes, 52 + 2 * index, value, false);
    }

    let mut strings = vec![0];
    let mut entries = Vec::new();
    for name in names {
        entries.push((1, strings.len() as u64)); // DT_NEEDED
        strings.extend_from_slice(name.as_bytes());
        strings.push(0);
    }
    entries.extend([(5, BASE + 0x500), (10, strings.len() as u64)]);
    if with_symtab {
        entries.extend([(6, BASE + 0x400), (11, 24)]); // DT_SYMTAB and DT_SYMENT
    }
    entries.push((0, 0));
    let length = entries.len() as u64 * 16;
    assert!(length <= 0x100 && strings.len() <= 0x100);
    bytes[0x500..0x500 + strings.len()].copy_from_slice(&strings);
    for (index, (tag, value)) in entries.into_iter().enumerate() {
        put64(&mut bytes, 0x300 + 16 * index, tag, false);
        put64(&mut bytes, 0x308 + 16 * index, value, false);
    }

    let mut segments = vec![];
    if let Some(path) = interpreter {
        assert!(path.len() < 0x100);
        bytes[0x200..0x200 + path.len()].copy_from_slice(path.as_bytes());
        segments.push((3, 0x200, path.len() as u64 + 1, 1));
    }
    segments.extend([(1, 0, 0x900, 0x1000), (2, 0x300, length, 8)]);
    for (index, (kind, offset, size, align)) in segments.into_iter().enumerate() {
        let at = 0x40 + index * 56;
        put32(&mut bytes, at, kind, false);
        put32(&mut bytes, at + 4, if kind == 1 { 5 } else { 4 }, false);
        for (i, value) in [offset, BASE + offset, BASE + offset, size, size, align]
            .into_iter()
            .enumerate()
        {
            put64(&mut bytes, at + 8 + i * 8, value, false);
        }
    }

    let sections = b"\0.dynamic\0.dynstr\0.shstrtab\0";
    bytes[0x600..0x600 + sections.len()].copy_from_slice(sections);
    for (index, name, kind, offset, size) in [
        (1, 1, 6, 0x300, length),
        (2, 10, 3, 0x500, strings.len() as u64),
        (3, 18, 3, 0x600, sections.len() as u64),
    ] {
        let at = 0x700 + index * 64;
        put32(&mut bytes, at, name, false);
        put32(&mut bytes, at + 4, kind, false);
        if index != 3 {
            put64(&mut bytes, at + 8, 2, false);
            put64(&mut bytes, at + 16, BASE + offset, false);
        }
        put64(&mut bytes, at + 24, offset, false);
        put64(&mut bytes, at + 32, size, false);
        put64(&mut bytes, at + 48, if index == 1 { 8 } else { 1 }, false);
        if index == 1 {
            put32(&mut bytes, at + 40, 2, false);
            put64(&mut bytes, at + 56, 16, false);
        }
    }
    bytes
}

#[allow(dead_code, reason = "Shared by format and frontend tests")]
pub fn file_tail_sample(bits: u8, big: bool) -> Vec<u8> {
    let mut bytes = elf(bits, big, 2);
    if bits == 64 {
        put64(&mut bytes, 0x40 + 32, 0x300, big);
    } else {
        put32(&mut bytes, 0x40 + 16, 0x300, big);
    }
    bytes.resize(0x840, 0);
    section_word(&mut bytes, bits, big, 8, 16, 24, 0x900);
    bytes[0x820..0x824].copy_from_slice(b"MZxx");
    bytes
}

#[allow(dead_code, reason = "Shared by format and headless paging tests")]
pub fn many_sections(bits: u8, big: bool, count: u16) -> Vec<u8> {
    let mut bytes = elf(bits, big, 2);
    bytes.resize(section_header(bits, usize::from(count)), 0);
    put16(&mut bytes, if bits == 64 { 60 } else { 48 }, count, big);
    for index in 10..usize::from(count) {
        section_u32(&mut bytes, bits, big, index, 4, 4, 1);
        section_word(&mut bytes, bits, big, index, 36, 56, 32);
    }
    bytes
}

pub fn put16(bytes: &mut [u8], at: usize, value: u16, big: bool) {
    let value = if big {
        value.to_be_bytes()
    } else {
        value.to_le_bytes()
    };
    bytes[at..at + 2].copy_from_slice(&value);
}

pub fn put32(bytes: &mut [u8], at: usize, value: u32, big: bool) {
    let value = if big {
        value.to_be_bytes()
    } else {
        value.to_le_bytes()
    };
    bytes[at..at + 4].copy_from_slice(&value);
}

pub fn put64(bytes: &mut [u8], at: usize, value: u64, big: bool) {
    let value = if big {
        value.to_be_bytes()
    } else {
        value.to_le_bytes()
    };
    bytes[at..at + 8].copy_from_slice(&value);
}

pub fn section_header(bits: u8, index: usize) -> usize {
    SECTIONS + index * if bits == 64 { 64 } else { 40 }
}

pub fn section_word(
    bytes: &mut [u8],
    bits: u8,
    big: bool,
    index: usize,
    at32: usize,
    at64: usize,
    value: u64,
) {
    let at = section_header(bits, index);
    if bits == 64 {
        put64(bytes, at + at64, value, big);
    } else {
        put32(bytes, at + at32, u32::try_from(value).unwrap(), big);
    }
}

pub fn section_u32(
    bytes: &mut [u8],
    bits: u8,
    big: bool,
    index: usize,
    at32: usize,
    at64: usize,
    value: u32,
) {
    put32(
        bytes,
        section_header(bits, index) + if bits == 64 { at64 } else { at32 },
        value,
        big,
    );
}

/// ELF32 uses REL, ELF64 uses RELA. The known relocation changes .text+8;
/// its symbol is .data+8, so a symbol record cannot be confused with the patch.
/// Executable/shared images additionally contain a direct RELR word and bitmap.
pub fn elf(bits: u8, big: bool, file_type: u16) -> Vec<u8> {
    assert!(matches!(bits, 32 | 64));
    assert!(matches!(file_type, 1..=3));
    let is_64 = bits == 64;
    let mapped = file_type != 1;
    let word = usize::from(bits / 8);
    let mut bytes = vec![0; 0x800];
    bytes[..7].copy_from_slice(&[
        0x7f,
        b'E',
        b'L',
        b'F',
        if is_64 { 2 } else { 1 },
        if big { 2 } else { 1 },
        1,
    ]);
    put16(&mut bytes, 16, file_type, big);
    put16(&mut bytes, 18, if is_64 { 62 } else { 3 }, big);
    put32(&mut bytes, 20, 1, big);
    let entry = if mapped { BASE + TEXT as u64 } else { 0 };
    if is_64 {
        put64(&mut bytes, 24, entry, big);
        put64(&mut bytes, 32, if mapped { 0x40 } else { 0 }, big);
        put64(&mut bytes, 40, SECTIONS as u64, big);
    } else {
        put32(&mut bytes, 24, entry as u32, big);
        put32(&mut bytes, 28, if mapped { 0x40 } else { 0 }, big);
        put32(&mut bytes, 32, SECTIONS as u32, big);
    }
    let sizes = if is_64 { 52 } else { 40 };
    for (index, value) in [
        if is_64 { 64 } else { 52 },
        if is_64 { 56 } else { 32 },
        if mapped { 2 } else { 0 },
        if is_64 { 64 } else { 40 },
        10,
        6,
    ]
    .into_iter()
    .enumerate()
    {
        put16(&mut bytes, sizes + index * 2, value, big);
    }
    if mapped {
        put32(&mut bytes, 0x40, 1, big); // PT_LOAD
        if is_64 {
            put32(&mut bytes, 0x44, 7, big);
            for (at, value) in [
                (0x48, 0),
                (0x50, BASE),
                (0x58, BASE),
                (0x60, 0x800),
                (0x68, 0x1000),
                (0x70, 0x1000),
            ] {
                put64(&mut bytes, at, value, big);
            }
            put32(&mut bytes, 0x78, 7, big); // PT_TLS, zero-filled template
            put32(&mut bytes, 0x7c, 4, big);
            for (at, value) in [
                (0x80, 0),
                (0x88, BASE + 0x900),
                (0x90, BASE + 0x900),
                (0x98, 0),
                (0xa0, 0x40),
                (0xa8, 8),
            ] {
                put64(&mut bytes, at, value, big);
            }
        } else {
            for (at, value) in [
                (0x44, 0),
                (0x48, BASE as u32),
                (0x4c, BASE as u32),
                (0x50, 0x800),
                (0x54, 0x1000),
                (0x58, 7),
                (0x5c, 0x1000),
            ] {
                put32(&mut bytes, at, value, big);
            }
            for (at, value) in [
                (0x60, 7), // PT_TLS, zero-filled template
                (0x64, 0),
                (0x68, (BASE + 0x900) as u32),
                (0x6c, (BASE + 0x900) as u32),
                (0x70, 0),
                (0x74, 0x40),
                (0x78, 4),
                (0x7c, 8),
            ] {
                put32(&mut bytes, at, value, big);
            }
        }
    }

    bytes[TEXT..TEXT + 0x40].fill(0x90);
    bytes[TEXT] = 0xc3;
    bytes[DATA..DATA + 0x40].fill(0x5a);
    put32(&mut bytes, TEXT + 8, 0x1234_5678, big);
    let symbol_names = b"\0target\0tls\0absolute\0common\0";
    bytes[STRINGS..STRINGS + symbol_names.len()].copy_from_slice(symbol_names);
    let symbol_stride = if is_64 { 24 } else { 16 };
    for (index, name, info, section, value) in [
        (
            1,
            1,
            0x11,
            2,
            if mapped { BASE + DATA as u64 + 8 } else { 8 },
        ),
        (2, 8, 0x16, 8, 0),
        (3, 12, 0x11, 0xfff1, 0x1234),
        (
            4,
            21,
            0x11,
            if mapped { 0 } else { 0xfff2 },
            if mapped { 0 } else { 4 },
        ),
    ] {
        let at = SYMBOLS + index * symbol_stride;
        put32(&mut bytes, at, name, big);
        if is_64 {
            bytes[at + 4] = info;
            put16(&mut bytes, at + 6, section, big);
            put64(&mut bytes, at + 8, value, big);
            put64(&mut bytes, at + 16, 4, big);
        } else {
            put32(&mut bytes, at + 4, value as u32, big);
            put32(&mut bytes, at + 8, 4, big);
            bytes[at + 12] = info;
            put16(&mut bytes, at + 14, section, big);
        }
    }
    let relocation_stride = if is_64 { 24 } else { 8 };
    for (index, offset, kind) in [(0, 8, 1_u64), (1, 16, 255)] {
        let at = RELOCATIONS + index * relocation_stride;
        let address = if mapped {
            BASE + TEXT as u64 + offset
        } else {
            offset
        };
        if is_64 {
            put64(&mut bytes, at, address, big);
            put64(&mut bytes, at + 8, (1 << 32) | kind, big);
            put64(&mut bytes, at + 16, (-4_i64) as u64, big);
        } else {
            put32(&mut bytes, at, address as u32, big);
            put32(&mut bytes, at + 4, (1 << 8) | kind as u32, big);
        }
    }
    if mapped {
        if is_64 {
            put64(&mut bytes, RELR, BASE + 0x220, big);
            put64(&mut bytes, RELR + word, 3, big);
        } else {
            put32(&mut bytes, RELR, (BASE + 0x220) as u32, big);
            put32(&mut bytes, RELR + word, 3, big);
        }
    }

    let names = [
        "",
        ".text",
        ".data",
        if is_64 { ".rela.text" } else { ".rel.text" },
        ".symtab",
        ".strtab",
        ".shstrtab",
        ".symtab_shndx",
        ".tbss",
        ".relr",
    ];
    let mut name_offsets = [0; 10];
    let mut names_len = 0;
    for (index, name) in names.iter().enumerate() {
        name_offsets[index] = names_len as u32;
        let at = SECTION_NAMES + names_len;
        bytes[at..at + name.len()].copy_from_slice(name.as_bytes());
        names_len += name.len() + 1;
    }
    // (kind, flags, address, offset, size, link, info, alignment, entry size)
    let sections = [
        (0, 0, 0, 0, 0, 0, 0, 0, 0),
        (
            1,
            6,
            if mapped { BASE + TEXT as u64 } else { 0 },
            TEXT,
            0x40,
            0,
            0,
            16,
            0,
        ),
        (
            1,
            3,
            if mapped { BASE + DATA as u64 } else { 0x80 },
            DATA,
            0x40,
            0,
            0,
            8,
            0,
        ),
        (
            if is_64 { 4 } else { 9 },
            0,
            0,
            RELOCATIONS,
            relocation_stride * 2,
            4,
            1,
            word,
            relocation_stride,
        ),
        (
            2,
            0,
            0,
            SYMBOLS,
            symbol_stride * 5,
            5,
            1,
            word,
            symbol_stride,
        ),
        (3, 0, 0, STRINGS, symbol_names.len(), 0, 0, 1, 0),
        (3, 0, 0, SECTION_NAMES, names_len, 0, 0, 1, 0),
        (18, 0, 0, EXTENDED_INDICES, 20, 4, 0, 4, 4),
        (
            8,
            0x403,
            if mapped { BASE + 0x900 } else { 0x200 },
            0,
            0x40,
            0,
            0,
            8,
            0,
        ),
        if mapped {
            (19, 0, 0, RELR, word * 2, 0, 0, word, word)
        } else {
            (0, 0, 0, 0, 0, 0, 0, 0, 0)
        },
    ];
    for (index, (kind, flags, address, offset, size, link, info, align, entry)) in
        sections.into_iter().enumerate()
    {
        let at = section_header(bits, index);
        put32(
            &mut bytes,
            at,
            if kind == 0 { 0 } else { name_offsets[index] },
            big,
        );
        put32(&mut bytes, at + 4, kind, big);
        for (at32, at64, value) in [
            (8, 8, flags),
            (12, 16, address),
            (16, 24, offset as u64),
            (20, 32, size as u64),
            (32, 48, align as u64),
            (36, 56, entry as u64),
        ] {
            section_word(&mut bytes, bits, big, index, at32, at64, value);
        }
        section_u32(&mut bytes, bits, big, index, 24, 40, link);
        section_u32(&mut bytes, bits, big, index, 28, 44, info);
    }
    bytes
}

/// A genuine extended section count, string-table index, and symbol section index.
/// Only the fixed set of sections is populated; intervening SHT_NULL entries are sparse.
/// The extended program-count sentinel has separate large-table parser fixtures.
pub fn extended(bits: u8, big: bool, file_type: u16) -> Vec<u8> {
    let mut bytes = elf(bits, big, file_type);
    let stride = if bits == 64 { 64 } else { 40 };
    bytes.resize(section_header(bits, EXTENDED_NAME_SECTION + 1), 0);
    for (old, new) in [(2, EXTENDED_DATA_SECTION), (6, EXTENDED_NAME_SECTION)] {
        let old = section_header(bits, old);
        let new = section_header(bits, new);
        bytes.copy_within(old..old + stride, new);
        bytes[old..old + stride].fill(0);
    }
    put16(&mut bytes, if bits == 64 { 60 } else { 48 }, 0, big);
    put16(&mut bytes, if bits == 64 { 62 } else { 50 }, 0xffff, big);
    section_word(
        &mut bytes,
        bits,
        big,
        0,
        20,
        32,
        (EXTENDED_NAME_SECTION + 1) as u64,
    );
    section_u32(
        &mut bytes,
        bits,
        big,
        0,
        24,
        40,
        EXTENDED_NAME_SECTION as u32,
    );
    let symbol = SYMBOLS + if bits == 64 { 24 } else { 16 };
    put16(
        &mut bytes,
        symbol + if bits == 64 { 6 } else { 14 },
        0xffff,
        big,
    );
    put32(
        &mut bytes,
        EXTENDED_INDICES + 4,
        EXTENDED_DATA_SECTION as u32,
        big,
    );
    bytes
}

/// Valid compression metadata on an allocatable ET_REL section. The stored
/// payload is intentionally opaque: these tests exercise raw provenance only.
pub fn compressed(bits: u8, big: bool) -> Vec<u8> {
    let mut bytes = elf(bits, big, 1);
    section_word(&mut bytes, bits, big, 1, 8, 8, 0x806);
    put32(&mut bytes, TEXT, 1, big); // ELFCOMPRESS_ZLIB
    if bits == 64 {
        put32(&mut bytes, TEXT + 4, 0, big);
        put64(&mut bytes, TEXT + 8, 0x40, big);
        put64(&mut bytes, TEXT + 16, 16, big);
    } else {
        put32(&mut bytes, TEXT + 4, 0x40, big);
        put32(&mut bytes, TEXT + 8, 16, big);
    }
    bytes
}

/// GNU's legacy .zdebug_ convention has a big-endian size regardless of EI_DATA.
/// A numeric relocation offset must not be interpreted inside the packed bytes.
pub fn legacy_compressed(bits: u8, big: bool) -> Vec<u8> {
    let mut bytes = elf(bits, big, 1);
    let name = b".zdebug_info\0";
    bytes[0x490..0x490 + name.len()].copy_from_slice(name);
    section_u32(&mut bytes, bits, big, 1, 0, 0, 0x60);
    section_word(&mut bytes, bits, big, 1, 8, 8, 0);
    section_word(&mut bytes, bits, big, 6, 20, 32, 0x60 + name.len() as u64);
    bytes[TEXT..TEXT + 4].copy_from_slice(b"ZLIB");
    put64(&mut bytes, TEXT + 4, 0x40, true);
    bytes
}
