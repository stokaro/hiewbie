//! Original synthetic PE/COFF fixtures written from Microsoft field layouts.

pub fn word(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

pub fn dword(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// Nine full pages of independent loader writes, then a relocated MOV
/// immediate and a padding slot. All payloads have unique file backing.
#[allow(dead_code, reason = "Shared by native and portable verification")]
pub fn many_base_relocations(machine: u16) -> (Vec<u8>, usize, usize) {
    let wide = machine == 0x8664;
    let dirs = 0x98 + if wide { 112 } else { 96 };
    let section = dirs + 17 * 8;
    let mut bytes = sample(machine);
    bytes.resize(0xca00, 0);
    bytes[dirs..section].fill(0);
    bytes[0x200..].fill(0);
    dword(&mut bytes, 0x98 + 16, 0xa0a0);
    dword(&mut bytes, 0x98 + 56, 0xe000);
    dword(&mut bytes, section + 8, 0xc800);
    dword(&mut bytes, section + 16, 0xc800);
    dword(&mut bytes, dirs + 5 * 8, 0xb000);
    dword(&mut bytes, dirs + 5 * 8 + 4, 9 * 1032 + 12);
    let kind = if wide { 0xa000 } else { 0x3000 };
    let mut at = 0xa200;
    for page in 0..9 {
        dword(&mut bytes, at, (page as u32 + 1) * 4096);
        dword(&mut bytes, at + 4, 1032);
        for i in 0..512 {
            word(&mut bytes, at + 8 + i * 2, kind + i as u16 * 8);
            dword(&mut bytes, 0x200 + page * 4096 + i * 8, 0x4010b0);
        }
        at += 1032;
    }
    let code = 0x92a0;
    let prefix = if wide { &[0x48, 0xb8][..] } else { &[0xb8][..] };
    bytes[code..code + prefix.len()].copy_from_slice(prefix);
    dword(&mut bytes, code + prefix.len(), 0x4010b0);
    dword(&mut bytes, at, 0xa000);
    dword(&mut bytes, at + 4, 12);
    word(&mut bytes, at + 8, kind + 0xa0 + prefix.len() as u16);
    (bytes, code, at + 8)
}

#[allow(dead_code, reason = "Shared by native and portable verification")]
pub fn arm_literal_branch() -> Vec<u8> {
    let mut bytes = sample(0x1c4);
    let table = 0x98 + 96;
    bytes[table..table + 17 * 8].fill(0);
    bytes[0x200..].fill(0);
    dword(&mut bytes, 0x98 + 16, 0x1001);
    dword(&mut bytes, table + 5 * 8, 0x1200);
    dword(&mut bytes, table + 5 * 8 + 4, 12);
    bytes[0x200..0x204].copy_from_slice(&[0xdf, 0xf8, 0, 0xf0]); // ldr.w pc, [pc, #0]
    dword(&mut bytes, 0x204, 0x401009);
    bytes[0x208..0x20a].copy_from_slice(&[0x70, 0x47]); // bx lr
    dword(&mut bytes, 0x400, 0x1000);
    dword(&mut bytes, 0x404, 12);
    word(&mut bytes, 0x408, 0x3004); // HIGHLOW at the word used by LDR.W.
    bytes
}

pub fn sample(machine: u16) -> Vec<u8> {
    let mut bytes = vec![0; 0x800];
    bytes[..2].copy_from_slice(b"MZ");
    dword(&mut bytes, 0x3c, 0x80);
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    word(&mut bytes, 0x84, machine);
    word(&mut bytes, 0x86, 1);
    let wide = matches!(machine, 0x8664 | 0xaa64);
    let optional = 0x98;
    let minimum = if wide { 112 } else { 96 };
    let table = optional + minimum;
    word(&mut bytes, 0x94, (minimum + 17 * 8) as u16);
    word(&mut bytes, optional, if wide { 0x20b } else { 0x10b });
    dword(&mut bytes, optional + if wide { 24 } else { 28 }, 0x400000);
    dword(&mut bytes, optional + 16, 0x1000);
    dword(&mut bytes, optional + 32, 0x1000);
    dword(&mut bytes, optional + 36, 0x200);
    dword(&mut bytes, optional + 56, 0x3000);
    dword(&mut bytes, optional + 60, 0x200);
    dword(&mut bytes, table - 4, 17);
    for (index, address, size) in [
        (2, 0x1100, 0xa0),
        (3, 0x12b8, 12),
        (4, 0x780, 32),
        (5, 0x1200, 24),
        (6, 0x1250, 56),
        (8, 0x1000, 0),
        (9, 0x1290, if wide { 40 } else { 24 }),
        (10, 0x12d0, 16),
        (16, 0x12e0, 4),
    ] {
        dword(&mut bytes, table + index * 8, address);
        dword(&mut bytes, table + index * 8 + 4, size);
    }
    let section = table + 17 * 8;
    bytes[section..section + 5].copy_from_slice(b".text");
    for (offset, value) in [
        (8, 0x600),
        (12, 0x1000),
        (16, 0x500),
        (20, 0x200),
        (36, 0x6000_0020),
    ] {
        dword(&mut bytes, section + offset, value);
    }
    bytes[0x200] = 0xc3;
    word(&mut bytes, 0x30e, 1);
    dword(&mut bytes, 0x310, 10);
    dword(&mut bytes, 0x314, 0x8000_0020);
    word(&mut bytes, 0x32c, 1);
    word(&mut bytes, 0x32e, 1);
    dword(&mut bytes, 0x330, 0x8000_0090);
    dword(&mut bytes, 0x334, 0x8000_0040);
    dword(&mut bytes, 0x338, 7);
    dword(&mut bytes, 0x33c, 0x8000_0040);
    word(&mut bytes, 0x34e, 2);
    for (offset, data) in [(0x350, 0x60), (0x358, 0x70)] {
        dword(&mut bytes, offset, 1033);
        dword(&mut bytes, offset + 4, data);
    }
    dword(&mut bytes, 0x360, 0x1300);
    dword(&mut bytes, 0x364, 4);
    dword(&mut bytes, 0x368, 1200);
    dword(&mut bytes, 0x370, 0x1304);
    dword(&mut bytes, 0x374, 2);
    word(&mut bytes, 0x390, 4);
    for (i, unit) in "Café".encode_utf16().enumerate() {
        word(&mut bytes, 0x392 + i * 2, unit);
    }

    dword(&mut bytes, 0x400, 0x1000);
    dword(&mut bytes, 0x404, 24);
    for (i, value) in [0x3310, 0x4314, 0xfedc, 0x5318, 0x7320, 0xa328, 0x3530, 0]
        .into_iter()
        .enumerate()
    {
        word(&mut bytes, 0x408 + i * 2, value);
    }
    for (at, rva, raw) in [(0x450, 0, 0x760), (0x46c, 0x1300, 0x503)] {
        dword(&mut bytes, at + 12, 2);
        dword(&mut bytes, at + 16, 4);
        dword(&mut bytes, at + 20, rva);
        dword(&mut bytes, at + 24, raw);
    }
    bytes[0x500..0x506].copy_from_slice(b"DATAAB");
    bytes[0x760..0x764].copy_from_slice(b"RSDS");
    bytes[0x770..0x777].copy_from_slice(b"overlay");
    for (at, size) in [(0x780, 12), (0x790, 9)] {
        dword(&mut bytes, at, size);
        word(&mut bytes, at + 4, 0x200);
        word(&mut bytes, at + 6, 2);
    }
    bytes[0x788..0x78c].copy_from_slice(b"CERT");
    bytes[0x798] = 0x55;
    bytes
}

/// PE32 and PE32+ controls for F7 Import and F9 Export in the F8 summary.
/// Every table starts in the gap before the independent resource tree.
#[allow(
    dead_code,
    reason = "Shared by the terminal and Windows reference replay"
)]
pub fn summary_tables(bits: u8) -> Vec<(&'static str, Vec<u8>)> {
    let (machine, table, iat_size) = match bits {
        32 => (0x14c, 0x98 + 96, 8),
        64 => (0x8664, 0x98 + 112, 16),
        _ => unreachable!(),
    };
    let directory = |bytes: &mut [u8], index: usize, rva: u32, size: u32| {
        dword(bytes, table + index * 8, rva);
        dword(bytes, table + index * 8 + 4, size);
    };
    let mut empty = resource_store_sample(machine);
    empty[0x340..0x349].copy_from_slice(b"probe.dll");
    let mut base = empty.clone();
    dword(&mut base, 0x360, 0x11a0);
    dword(&mut base, 0x380, 0x11a0);
    base[0x3a2..0x3a9].copy_from_slice(b"Example");
    let mut cases = vec![("absent", base.clone())];
    for (name, index, rva, size) in [
        ("basic", 1, 0x1100, 40),
        ("rvaonly", 1, 0x1100, 0),
        ("justsize", 1, 0, 40),
        ("emptybound", 11, 0x1100, 16),
        ("onlyiat", 12, 0x1100, 16),
        ("iatonly", 12, 0x1180, iat_size),
    ] {
        let mut bytes = base.clone();
        directory(&mut bytes, index, rva, size);
        cases.push((name, bytes));
    }
    let mut bound = base.clone();
    directory(&mut bound, 11, 0x11c0, 32);
    dword(&mut bound, 0x3c0, 0x1000_0000);
    dword(&mut bound, 0x3c4, 16);
    bound[0x3d0..0x3d9].copy_from_slice(b"probe.dll");
    cases.push(("boundname", bound));

    let mut ordinary = base.clone();
    directory(&mut ordinary, 1, 0x1100, 40);
    directory(&mut ordinary, 12, 0x1180, iat_size);
    dword(&mut ordinary, 0x300, 0x1160);
    dword(&mut ordinary, 0x30c, 0x1140);
    dword(&mut ordinary, 0x310, 0x1180);
    cases.push(("regular", ordinary.clone()));
    for (name, at, value) in [
        ("regularZeroSize", table + 12, 0),
        ("shortdesc", table + 12, 20),
        ("iatNoLookup", 0x300, 0),
        ("emptyIAT", 0x380, 0),
    ] {
        let mut bytes = ordinary.clone();
        dword(&mut bytes, at, value);
        cases.push((name, bytes));
    }
    let mut zero = ordinary.clone();
    zero[0x360..0x400].fill(0);
    cases.push(("regularZeroSlot", zero));
    ordinary.copy_within(0x300..0x314, 0x314);
    dword(&mut ordinary, table + 12, 60);
    dword(&mut ordinary, 0x300, 0x11d0);
    dword(&mut ordinary, 0x310, 0x11e0);
    cases.push(("emptyfirst", ordinary));

    let mut delay = base;
    directory(&mut delay, 13, 0x1100, 64);
    for (at, value) in [
        (0x300, 1),
        (0x304, 0x1140),
        (0x308, 0x1150),
        (0x30c, 0x1180),
        (0x310, 0x1160),
    ] {
        dword(&mut delay, at, value);
    }
    cases.push(("delayalone", delay.clone()));
    directory(&mut delay, 12, 0x1180, iat_size);
    cases.push(("delayname", delay.clone()));
    directory(&mut delay, 12, 0, 0);
    dword(&mut delay, 0x360, 0);
    dword(&mut delay, 0x380, 0);
    cases.push(("emptydelay", delay));

    let mut export = empty;
    directory(&mut export, 0, 0x1100, 0x90);
    cases.push(("emptyexport", export.clone()));
    for (index, word) in [0x1140, 1, 1, 1, 0x1160, 0x1168, 0x1170]
        .into_iter()
        .enumerate()
    {
        dword(&mut export, 0x30c + index * 4, word);
    }
    dword(&mut export, 0x360, 0x1000);
    dword(&mut export, 0x368, 0x1178);
    export[0x378..0x37d].copy_from_slice(b"Hello");
    cases.push(("withExport", export.clone()));
    let mut ordinal = export.clone();
    for at in [0x318, 0x320, 0x324] {
        dword(&mut ordinal, at, 0);
    }
    cases.push(("ordinalExport", ordinal));
    let mut hole = export.clone();
    dword(&mut hole, 0x360, 0);
    cases.push(("emptyExportSlot", hole));
    dword(&mut export, table + 4, 0);
    cases.push(("zeroSizeExport", export));
    cases
}

/// Independent resource payloads whose directory, file, and size orders differ.
#[allow(
    dead_code,
    reason = "Shared by the parser, terminal, and reference fixtures"
)]
pub fn resource_store_sample(machine: u16) -> Vec<u8> {
    let mut bytes = sample(machine);
    let table = 0x98 + if machine == 0x8664 { 112 } else { 96 };
    bytes[table..table + 17 * 8].fill(0);
    bytes[0x300..0x700].fill(0);
    dword(&mut bytes, table + 16, 0x1200);
    dword(&mut bytes, table + 20, 0x150);
    let root = 0x400;
    word(&mut bytes, root + 14, 4);
    for (index, (kind, name, lang, at, payload)) in [
        (3, 7, 1033, 0x668, &b"ICON5"[..]),
        (10, 11, 1041, 0x620, &b"RAW"[..]),
        (16, 8, 1031, 0x648, &b"SAMPLE7"[..]),
        (24, 9, 1036, 0x638, &b"MANIFEST9"[..]),
    ]
    .into_iter()
    .enumerate()
    {
        let type_entry = root + 16 + index * 8;
        let names = 0x40 + index * 0x30;
        let languages = names + 0x18;
        let data = 0x100 + index * 0x10;
        dword(&mut bytes, type_entry, kind);
        dword(&mut bytes, type_entry + 4, 0x8000_0000 | names as u32);
        word(&mut bytes, root + names + 14, 1);
        dword(&mut bytes, root + names + 16, name);
        dword(
            &mut bytes,
            root + names + 20,
            0x8000_0000 | languages as u32,
        );
        word(&mut bytes, root + languages + 14, 1);
        dword(&mut bytes, root + languages + 16, lang);
        dword(&mut bytes, root + languages + 20, data as u32);
        dword(&mut bytes, root + data, (at + 0xe00) as u32);
        dword(&mut bytes, root + data + 4, payload.len() as u32);
        bytes[at..at + payload.len()].copy_from_slice(payload);
    }
    bytes
}

#[allow(dead_code, reason = "Shared by native and portable verification")]
pub fn modern_load_config_sample(machine: u16) -> Vec<u8> {
    let mut bytes = sample(machine);
    let wide = machine == 0x8664;
    let width = if wide { 8 } else { 4 };
    let base: u64 = if wide { 0x1_4000_0000 } else { 0x40_0000 };
    if wide {
        bytes[0x98 + 24..0x98 + 32].copy_from_slice(&base.to_le_bytes());
    } else {
        dword(&mut bytes, 0x98 + 28, base as u32);
    }
    let table = 0x98 + if wide { 112 } else { 96 };
    let directory = table + 10 * 8;
    let size = if wide { 328 } else { 196 };
    dword(&mut bytes, directory + 4, size + 5);
    let start = 0x4d0;
    bytes[start..start + size as usize + 5].fill(0);
    dword(&mut bytes, start, size + 3);
    dword(&mut bytes, start + if wide { 72 } else { 44 }, 0xa5);
    bytes[start + if wide { 64 } else { 48 }..][..width]
        .copy_from_slice(&0x1234_u64.to_le_bytes()[..width]);
    dword(&mut bytes, start + if wide { 144 } else { 88 }, 0x1041_0000);
    for (narrow, wide_offset, value) in [
        (112, 176, base + 0x1440),
        (116, 184, 3),
        (120, 192, base + 0x1490),
        (124, 200, base + 0x1498),
        (128, 208, base + 0x1000),
        (132, 216, base + 0x1470),
        (144, 232, base + 0x1478),
        (156, 248, base + 0x14a0),
        (160, 256, base + 0x14a8),
        (164, 264, base + 0x1450),
        (168, 272, 2),
        (172, 280, base + 0x1480),
        (176, 288, base + 0x1488),
        (180, 296, base + 0x14f8),
        (184, 304, base + 0x14b0),
        (188, 312, base + 0x1510),
        (192, 320, base + 0x14b8),
    ] {
        let at = start + if wide { wide_offset } else { narrow };
        bytes[at..at + width].copy_from_slice(&value.to_le_bytes()[..width]);
    }
    dword(&mut bytes, start + if wide { 224 } else { 136 }, 0x3456);
    word(&mut bytes, start + if wide { 228 } else { 140 }, 2);
    word(&mut bytes, start + if wide { 230 } else { 142 }, 0x6789);
    dword(&mut bytes, start + if wide { 240 } else { 148 }, 0x1234);
    dword(&mut bytes, start + if wide { 244 } else { 152 }, 0x9abc);
    for (at, rva) in [
        (0x640, 0x1000),
        (0x645, 0x1010),
        (0x64a, 0x1510),
        (0x650, 0x1010),
        (0x654, 0x1510),
    ] {
        dword(&mut bytes, at, rva);
    }
    bytes[0x649] = 0x55;
    bytes[0x210] = 0x90;
    bytes[start + size as usize..start + size as usize + 5].copy_from_slice(b"tail!");
    bytes
}

pub fn runtime_sample(machine: u16) -> Vec<u8> {
    let mut bytes = sample(machine);
    let wide = machine == 0x8664;
    let width = if wide { 8 } else { 4 };
    let table = 0x98 + if wide { 112 } else { 96 };
    let config_size = if wide { 192 } else { 120 };
    dword(&mut bytes, table + 10 * 8, 0x1390);
    dword(&mut bytes, table + 10 * 8 + 4, config_size);
    for (at, value) in [
        (0x490 + 2 * width, 0x401480),
        (0x490 + 3 * width, 0x401360),
        (0x560, 0x401030),
        (0x560 + width, 0x401000),
        (0x590 + if wide { 88 } else { 60 }, 0x401480),
    ] {
        dword(&mut bytes, at, value);
    }
    dword(&mut bytes, 0x590, config_size);
    if wide {
        for (at, value) in [(0x4b8, 0x1000), (0x4bc, 0x1001), (0x4c0, 0x1378)] {
            dword(&mut bytes, at, value);
        }
        bytes[0x578] = 1;
    }
    bytes
}

/// A mapped section with stored padding followed by raw metadata and overlay bytes.
#[allow(
    dead_code,
    reason = "The fixture is shared by independent test binaries"
)]
pub fn file_tail_sample(machine: u16) -> Vec<u8> {
    let mut bytes = sample(machine);
    let table = 0x98 + if machine == 0x14c { 96 } else { 112 };
    let section = table + 17 * 8;
    dword(&mut bytes, section + 8, 0x480);
    // The second debug payload is mapped. The first is a file-only claim.
    dword(&mut bytes, 0x484, 0x500);
    // One long COFF symbol name and the size-prefixed string table after it.
    dword(&mut bytes, 0x8c, 0x7b0);
    dword(&mut bytes, 0x90, 1);
    dword(&mut bytes, 0x7b4, 4);
    dword(&mut bytes, 0x7b8, 0x20);
    word(&mut bytes, 0x7bc, 1);
    bytes[0x7c0] = 2;
    dword(&mut bytes, 0x7c2, 12);
    bytes[0x7c6..0x7ce].copy_from_slice(b"coffsym\0");
    // A recognizable signature within the overlay remains raw.
    bytes[0x7f0..0x7f4].copy_from_slice(b"MZxx");
    bytes
}

/// Checked auxiliary file claims with distinct bytes in otherwise unclaimed space.
#[allow(dead_code, reason = "Shared by parser and frontend verification")]
pub fn section_coff_sample(machine: u16) -> Vec<u8> {
    let mut bytes = file_tail_sample(machine);
    let minimum = if machine == 0x14c { 96 } else { 112 };
    let section = 0x98 + minimum + 17 * 8;
    dword(&mut bytes, section + 24, 0x730);
    dword(&mut bytes, section + 28, 0x748);
    word(&mut bytes, section + 32, 2);
    word(&mut bytes, section + 34, 2);
    bytes[0x730..0x744].copy_from_slice(b"COFF-RELOC-RAW-BYTES");
    bytes[0x748..0x754].copy_from_slice(b"COFF-LINES!!");
    bytes
}

#[allow(dead_code, reason = "Shared by native and portable verification")]
pub fn overstated_directory_count_sample(machine: u16) -> Vec<u8> {
    let mut bytes = file_tail_sample(machine);
    let minimum = if machine == 0x14c { 96 } else { 112 };
    dword(&mut bytes, 0x98 + minimum - 4, 18);
    bytes
}

#[allow(dead_code, reason = "Shared by parser and command-line verification")]
pub fn many_directory_entries_sample(machine: u16, count: usize) -> Vec<u8> {
    let original = sample(machine);
    let minimum = usize::from(u16::from_le_bytes([original[0x94], original[0x95]])) - 17 * 8;
    let directories = 0x98 + minimum;
    let old_section = directories + 17 * 8;
    let section = directories + count * 8;
    let code = (section + 40).next_multiple_of(0x200);
    let mut bytes = vec![0; code + 0x600];
    bytes[..directories].copy_from_slice(&original[..directories]);
    bytes[section..section + 40].copy_from_slice(&original[old_section..old_section + 40]);
    bytes[code..].copy_from_slice(&original[0x200..]);
    word(&mut bytes, 0x94, (minimum + count * 8) as u16);
    dword(&mut bytes, 0x98 + 32, 0x1_0000);
    dword(&mut bytes, 0x98 + 56, 0x2_0000);
    dword(&mut bytes, 0x98 + 60, code as u32);
    dword(&mut bytes, 0x98 + 16, 0x1_0000);
    dword(&mut bytes, section + 12, 0x1_0000);
    dword(&mut bytes, section + 20, code as u32);
    dword(&mut bytes, directories - 4, count as u32);
    dword(&mut bytes, directories + 4 * 8, (code + 0x580) as u32);
    dword(&mut bytes, directories + 4 * 8 + 4, 32);
    bytes
}

/// A large inspection fixture with one mapped section at the end of the table.
#[allow(dead_code, reason = "Shared by parser and frontend verification")]
pub fn many_sections_sample(machine: u16, count: u16) -> (Vec<u8>, usize) {
    let optional = 0x98;
    let minimum = if machine == 0x8664 { 112 } else { 96 };
    let section_table = optional + minimum;
    let table_end = section_table + usize::from(count) * 40;
    let headers_size = table_end.next_multiple_of(0x200);
    let entry_rva = headers_size.next_multiple_of(0x1000);
    let code_end = headers_size + 0x200;
    let last = table_end - 40;
    let mut bytes = sample(machine);
    bytes.resize(code_end + 16, 0);
    bytes[section_table..].fill(0);
    word(&mut bytes, 0x86, count);
    word(&mut bytes, 0x94, minimum as u16);
    dword(&mut bytes, optional + 16, entry_rva as u32);
    dword(&mut bytes, optional + 56, (entry_rva + 0x1000) as u32);
    dword(&mut bytes, optional + 60, headers_size as u32);
    dword(&mut bytes, section_table - 4, 0);

    bytes[last..last + 8].copy_from_slice(b".last\0\0\0");
    for (offset, value) in [
        (8, 0x20),
        (12, entry_rva),
        (16, 0x200),
        (20, headers_size),
        (24, code_end),
        (28, code_end + 10),
        (36, 0x6000_0020),
    ] {
        dword(&mut bytes, last + offset, value as u32);
    }
    word(&mut bytes, last + 32, 1);
    word(&mut bytes, last + 34, 1);
    bytes[headers_size] = 0xc3;
    bytes[code_end..code_end + 16].copy_from_slice(b"COFF-RELOC+LINES");
    (bytes, last)
}

#[allow(
    dead_code,
    reason = "Also included by independent PE fixture consumers"
)]
pub fn damaged_section_sample(machine: u16) -> (Vec<u8>, usize) {
    let (mut bytes, last) = many_sections_sample(machine, 3);
    bytes.resize(0x480, 0);
    dword(&mut bytes, 0x98 + 56, 0x4000);
    let damaged = last - 40;
    for (at, label, rva, file, size) in [
        (last - 80, b".keep\0\0\0", 0x2000, 0x420, 0x20),
        (damaged, b".broken\0", 0x3000, 0x460, 0x80),
    ] {
        bytes[at..at + 8].copy_from_slice(label);
        for (field, value) in [
            (8, size),
            (12, rva),
            (16, size),
            (20, file),
            (36, 0x4000_0040),
        ] {
            dword(&mut bytes, at + field, value);
        }
    }
    bytes[0x420..0x440].fill(0xa5);
    bytes[0x460..].fill(0xbd);
    (bytes, damaged)
}

/// 64 MOV references. The last immediate also has a file-backed HIGHLOW record.
#[allow(
    dead_code,
    reason = "Also included by PE tests that only use directory fixtures"
)]
pub fn overlapping_reference_sample() -> Vec<u8> {
    let mut image = sample(0x14c);
    image[0x200..0x400].fill(0x90);
    for at in (0x200..0x340).step_by(5) {
        image[at] = 0xb8; // mov eax, 4011f0h
        dword(&mut image, at + 1, 0x4011f0);
    }
    image[0x408..0x418].fill(0);
    word(&mut image, 0x408, 0x313c); // HIGHLOW at RVA 113ch, file offset 33ch
    image
}

/// A HIGHLOW field whose stored bytes also decode as ADD AL followed by JMP.
#[allow(
    dead_code,
    reason = "The fixture is shared by independent test binaries"
)]
pub fn code_inside_relocation_sample() -> Vec<u8> {
    let mut image = sample(0x14c);
    dword(&mut image, 0x98 + 28, 0x00eb_0000);
    image[0x200..0x310].fill(0x90);
    // The branch at file offset 302h lands at 304h (preferred VA EB1104h).
    dword(&mut image, 0x300, 0x00eb_1104);
    image[0x408..0x418].fill(0);
    word(&mut image, 0x408, 0x3100);
    image
}

/// RT_STRING blocks 1 and 2, with two languages for block 1.
#[allow(
    dead_code,
    reason = "The shared fixture is included by multiple test binaries"
)]
pub fn string_table_sample(machine: u16) -> Vec<u8> {
    let mut bytes = sample(machine);
    let table = 0x98 + if machine == 0x14c { 96 } else { 112 };
    bytes[table..table + 17 * 8].fill(0);
    dword(&mut bytes, table + 2 * 8, 0x1100);
    dword(&mut bytes, table + 2 * 8 + 4, 0x300);
    bytes[0x300..0x600].fill(0);

    let entry = |bytes: &mut [u8], at, id, target| {
        dword(bytes, at, id);
        dword(bytes, at + 4, target);
    };
    for (directory, count) in [(0x300, 1), (0x318, 2), (0x338, 2), (0x358, 1)] {
        word(&mut bytes, directory + 14, count);
    }
    entry(&mut bytes, 0x310, 6, 0x8000_0018);
    entry(&mut bytes, 0x328, 1, 0x8000_0038);
    entry(&mut bytes, 0x330, 2, 0x8000_0058);
    entry(&mut bytes, 0x348, 1033, 0x70);
    entry(&mut bytes, 0x350, 1041, 0x80);
    entry(&mut bytes, 0x368, 1033, 0x90);

    for (descriptor, base, strings) in [
        (0x370, 0x500, ["Alpha", "Café"]),
        (0x380, 0x540, ["Beta", "日本語"]),
        (0x390, 0x580, ["Gamma", "rocket 🚀"]),
    ] {
        let mut at = base;
        for value in strings.into_iter().chain([""; 14]) {
            word(&mut bytes, at, value.encode_utf16().count() as u16);
            at += 2;
            for unit in value.encode_utf16() {
                word(&mut bytes, at, unit);
                at += 2;
            }
        }
        dword(&mut bytes, descriptor, 0xe00 + base as u32);
        dword(&mut bytes, descriptor + 4, (at - base) as u32);
        dword(&mut bytes, descriptor + 8, 1200);
    }
    bytes
}
