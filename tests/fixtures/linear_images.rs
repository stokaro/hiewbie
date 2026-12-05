//! Independently generated LE and LX fixtures with reordered physical pages.

#[allow(dead_code)]
pub const HEADER: usize = 0x140;
#[allow(dead_code)]
pub const OBJECTS: usize = HEADER + 0xc4;
#[allow(dead_code)]
pub const PAGES: usize = OBJECTS + 2 * 24;
#[allow(dead_code)]
pub const DATA: usize = 0x400;
#[allow(dead_code)]
pub const SECOND_PAGE: usize = DATA + 0x1000;
#[allow(dead_code)]
pub const ENTRY: usize = SECOND_PAGE + 0x10;

pub fn word(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

pub fn dword(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

pub fn sample(lx: bool) -> Vec<u8> {
    image(lx, true)
}

fn image(lx: bool, reordered: bool) -> Vec<u8> {
    let short_page = if reordered { SECOND_PAGE } else { DATA };
    let mut bytes = vec![0; short_page + 0x60];
    bytes[..2].copy_from_slice(b"MZ");
    word(&mut bytes, 2, HEADER as u16);
    word(&mut bytes, 4, 1);
    word(&mut bytes, 8, 4);
    word(&mut bytes, 24, 0x1c);
    dword(&mut bytes, 0x3c, HEADER as u32);
    bytes[HEADER..HEADER + 2].copy_from_slice(if lx { b"LX" } else { b"LE" });
    word(&mut bytes, HEADER + 8, 2);
    word(&mut bytes, HEADER + 10, if lx { 1 } else { 4 });
    for (field, value) in [
        (0x14, if reordered { 2 } else { 1 }),
        (0x18, 1),
        (0x1c, 0x10),
        (0x28, 0x1000),
        (0x2c, if lx { 4 } else { 0x60 }),
        (0x38, 0xc0),
        (0x40, (OBJECTS - HEADER) as u32),
        (0x44, 2),
        (0x48, (PAGES - HEADER) as u32),
        (0x80, DATA as u32),
    ] {
        dword(&mut bytes, HEADER + field, value);
    }
    for (object, fields) in [
        (OBJECTS, [0x3000, 0x10000, 0x2005, 1, 3]),
        (OBJECTS + 24, [0x1100, 0x30000, 0x2003, 4, 1]),
    ] {
        for (i, field) in fields.into_iter().enumerate() {
            dword(&mut bytes, object + 4 * i, field);
        }
    }
    if lx {
        let first = ((short_page - DATA) >> 4) as u32;
        let third = if reordered { (0, 0x1000, 0) } else { (0, 0, 3) };
        for (i, (offset, size, kind)) in [(first, 0x60, 0), (0, 0, 3), third, (0, 0, 2)]
            .into_iter()
            .enumerate()
        {
            dword(&mut bytes, PAGES + 8 * i, offset);
            word(&mut bytes, PAGES + 8 * i + 4, size);
            word(&mut bytes, PAGES + 8 * i + 6, kind);
        }
    } else {
        let first = if reordered { (2, 0) } else { (1, 0) };
        let third = if reordered { (1, 0) } else { (0, 3) };
        for (i, (physical, kind)) in [first, (0, 3), third, (0, 2)].into_iter().enumerate() {
            bytes[PAGES + 4 * i..PAGES + 4 * i + 4].copy_from_slice(&[0, 0, physical, kind]);
        }
    }
    bytes[DATA..].fill(0x90);
    bytes[short_page + 0x10] = 0xc3;
    bytes
}

#[allow(dead_code)]
pub const RESOURCE: usize = 0x260;
#[allow(dead_code)]
pub const RESIDENT: usize = 0x270;
#[allow(dead_code)]
pub const ENTRY_TABLE: usize = 0x280;
#[allow(dead_code)]
pub const MODULES: usize = 0x300;

#[allow(
    dead_code,
    reason = "The fixture is shared by parser and frontend tests"
)]
pub fn with_tables(lx: bool) -> Vec<u8> {
    tables(sample(lx))
}

#[allow(
    dead_code,
    reason = "Only the bounded fuzz corpus requires the compact image"
)]
pub fn compact_with_tables(lx: bool) -> Vec<u8> {
    tables(image(lx, false))
}

fn tables(mut bytes: Vec<u8>) -> Vec<u8> {
    let procedures = MODULES + 5;
    let last = procedures + 5;
    let fixups = OBJECTS + 0xc0;
    let nonresident = bytes.len();
    bytes.extend_from_slice(b"\x05Extra\x01\x00\x00");
    for (field, value) in [
        (0x30, last - fixups),
        (0x50, RESOURCE - HEADER),
        (0x54, 1),
        (0x58, RESIDENT - HEADER),
        (0x5c, ENTRY_TABLE - HEADER),
        (0x68, fixups - HEADER),
        (0x6c, MODULES - HEADER),
        (0x70, MODULES - HEADER),
        (0x74, 1),
        (0x78, procedures - HEADER),
        (0x88, nonresident),
        (0x8c, 9),
    ] {
        dword(&mut bytes, HEADER + field, value as u32);
    }
    word(&mut bytes, RESOURCE, 9);
    word(&mut bytes, RESOURCE + 2, 1);
    dword(&mut bytes, RESOURCE + 4, 0x10);
    word(&mut bytes, RESOURCE + 8, 1);
    dword(&mut bytes, RESOURCE + 10, 0x50);
    bytes[RESIDENT..RESIDENT + 13].copy_from_slice(b"\x03Mod\x00\x00\x03Run\x01\x00\x00");
    bytes[ENTRY_TABLE..ENTRY_TABLE + 23].copy_from_slice(&[
        1, 3, 1, 0, 1, 0x10, 0, 0, 0, // ordinal 1, local entry
        1, 0, // ordinal 2 is unused
        1, 4, 0, 0, 1, 1, 0, 0x22, 0, 0, 0, // ordinal 3, external forwarder
        0,
    ]);
    bytes[MODULES..last].copy_from_slice(b"\x04DOS1\x00\x03Fun");
    bytes
}

/// Local, unbacked, and forwarded exports with distinct sort orders.
#[allow(dead_code)] // Some fixture consumers only inspect other loader tables.
pub fn with_export_variants(lx: bool) -> Vec<u8> {
    let mut bytes = with_tables(lx);
    let name_table = bytes.len() - 9;
    bytes.truncate(name_table);
    let names = b"\x05Extra\x01\x00\x04Able\x04\x00\x00";
    bytes.extend_from_slice(names);
    dword(&mut bytes, HEADER + 0x8c, names.len() as u32);

    let entries = [
        4, 3, 1, 0, // four 32-bit entries in object 1
        1, 0x10, 0x00, 0, 0, // ordinal 1, resident Run and nonresident Extra
        1, 0x20, 0x00, 0, 0, // ordinal 2, unnamed stored entry
        1, 0x00, 0x10, 0, 0, // ordinal 3, zero-filled page
        1, 0x10, 0x20, 0, 0, // ordinal 4, nonresident Able on the reordered page
        2, 4, 0, 0, // two external forwarders
        1, 1, 0, 0x22, 0, 0, 0, // ordinal 5, forward by import ordinal
        0, 1, 0, 0x01, 0, 0, 0, // ordinal 6, forward by imported name offset
        0,
    ];
    bytes[ENTRY_TABLE..ENTRY_TABLE + entries.len()].copy_from_slice(&entries);
    bytes[SECOND_PAGE + 0x20] = 0xcc;
    bytes[DATA + 0x10] = 0xc3;
    bytes
}

#[allow(dead_code)]
pub const FIXUP_PAGES: usize = OBJECTS + 0xc0;
#[allow(dead_code)]
pub const FIXUP_RECORDS: usize = FIXUP_PAGES + 5 * 4;
#[allow(dead_code)]
pub const FIXUP_MODULES: usize = 0x340;

#[allow(dead_code)]
pub fn with_fixups(lx: bool) -> Vec<u8> {
    fixups(with_tables(lx), SECOND_PAGE)
}

#[allow(dead_code)]
pub fn with_first_page_kind(lx: bool, kind: u8) -> Vec<u8> {
    first_page_kind(with_fixups(lx), lx, kind)
}

#[allow(dead_code)]
pub fn compact_with_first_page_kind(lx: bool, kind: u8) -> Vec<u8> {
    first_page_kind(compact_with_fixups(lx), lx, kind)
}

fn first_page_kind(mut bytes: Vec<u8>, lx: bool, kind: u8) -> Vec<u8> {
    if lx {
        word(&mut bytes, PAGES + 6, u16::from(kind));
    } else {
        bytes[PAGES + 3] = kind;
    }
    bytes
}

#[allow(dead_code)] // Some fixture consumers only inspect loader structures.
pub fn with_local_pointer_fixups(lx: bool) -> Vec<u8> {
    let mut bytes = with_tables(lx);
    // Both displacements are deliberately unrelocated. The loader describes
    // the absolute operand of JMP [slot] and the 32-bit pointer in the slot.
    let fixups = [7, 0, 0x12, 0, 1, 0x30, 0, 7, 0, 0x30, 0, 1, 0x40, 0];
    for (index, relative) in [0, 14, 14, 14, 14].into_iter().enumerate() {
        dword(&mut bytes, FIXUP_PAGES + index * 4, relative);
    }
    dword(&mut bytes, HEADER + 0x6c, (FIXUP_RECORDS - HEADER) as u32);
    bytes[FIXUP_RECORDS..FIXUP_RECORDS + fixups.len()].copy_from_slice(&fixups);
    bytes[ENTRY..ENTRY + 6].copy_from_slice(&[0xff, 0x25, 0, 0, 0, 0]);
    bytes[SECOND_PAGE + 0x30..SECOND_PAGE + 0x34].fill(0);
    bytes[SECOND_PAGE + 0x40] = 0xc3;
    bytes
}

#[allow(dead_code)] // A parser fixture shared with command and terminal replays.
pub fn with_relative_fixups(lx: bool, split: bool) -> Vec<u8> {
    let mut bytes = with_tables(lx);
    let mut records = vec![8, 0, 0x11, 0, 1, 0x40, 0];
    let (source, offsets) = if split {
        // Put logical pages 1 and 2 in adjacent file and virtual ranges.
        if lx {
            dword(&mut bytes, PAGES, 0);
            word(&mut bytes, PAGES + 4, 0x1000);
            dword(&mut bytes, PAGES + 8, 0x100);
            word(&mut bytes, PAGES + 12, 0x60);
            word(&mut bytes, PAGES + 14, 0);
            bytes[PAGES + 16..PAGES + 24].copy_from_slice(&[0, 0, 0, 0, 0, 0, 3, 0]);
        } else {
            bytes[PAGES..PAGES + 12].copy_from_slice(&[0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 0, 3]);
        }
        records.copy_from_slice(&[8, 0, 0xfe, 0x0f, 1, 0x40, 0x10]);
        records.extend_from_slice(&[8, 0, 0xfe, 0xff, 1, 0x40, 0x10]);
        (SECOND_PAGE - 3, [0, 7, 14, 14, 14])
    } else {
        (ENTRY, [0, 7, 7, 7, 7])
    };
    for (index, relative) in offsets.into_iter().enumerate() {
        dword(&mut bytes, FIXUP_PAGES + index * 4, relative);
    }
    dword(&mut bytes, HEADER + 0x6c, (FIXUP_RECORDS - HEADER) as u32);
    bytes[FIXUP_RECORDS..FIXUP_RECORDS + records.len()].copy_from_slice(&records);
    bytes[source..source + 5].copy_from_slice(&[0xe8, 0, 0, 0, 0]);
    bytes[SECOND_PAGE + 0x40] = 0xc3;
    bytes
}

#[allow(dead_code)]
pub fn compact_with_fixups(lx: bool) -> Vec<u8> {
    fixups(compact_with_tables(lx), DATA)
}

fn fixups(mut bytes: Vec<u8>, backed_page: usize) -> Vec<u8> {
    let records = [
        0x07, 0x00, 4, 0, 1, 0x10, 0, // internal object offset
        0x27, 0x81, 2, 1, 0x42, 8, 0, 12, 0, // import ordinal with two sources
        0x07, 0x46, 0x18, 0, 1, 0, 1, 0, 4, 0, // import name, wide module and addend
        0x07, 0x07, 0x1c, 0, 1, 2, 0, // internal entry with addend
        0x07, 0x08, 0x20, 0, 1, 0x10, 0, // internal chain with two links
        0x02, 0x00, 0x2c, 0, 1, // selector without a target offset
        0x08, 0x10, 0x34, 0, 1, 0x14, 0, 0, 0, // logical page 3
    ];
    let page3 = (records.len() - 9) as u32;
    for (index, relative) in [0, page3, page3, records.len() as u32, records.len() as u32]
        .into_iter()
        .enumerate()
    {
        dword(&mut bytes, FIXUP_PAGES + index * 4, relative);
    }
    let imports_len = 10;
    bytes.copy_within(MODULES..MODULES + imports_len, FIXUP_MODULES);
    for (field, value) in [
        (0x30, FIXUP_MODULES + imports_len - FIXUP_PAGES),
        (0x6c, FIXUP_RECORDS - HEADER),
        (0x70, FIXUP_MODULES - HEADER),
        (0x78, FIXUP_MODULES + 5 - HEADER),
    ] {
        dword(&mut bytes, HEADER + field, value as u32);
    }
    bytes[FIXUP_RECORDS..FIXUP_RECORDS + records.len()].copy_from_slice(&records);
    dword(&mut bytes, backed_page + 0x20, (0x28 << 20) | 0x30);
    dword(&mut bytes, backed_page + 0x28, (0xfff << 20) | 0x34);
    bytes
}

#[allow(dead_code)] // Only tests for damaged page maps need this variant.
pub fn with_bad_first_page(lx: bool, compact: bool) -> Vec<u8> {
    let mut bytes = if compact {
        compact_with_fixups(lx)
    } else {
        with_fixups(lx)
    };
    if lx {
        dword(&mut bytes, PAGES, u32::MAX);
    } else {
        bytes[PAGES + 2] = 3;
    }
    bytes
}

#[allow(dead_code)]
pub fn le_iterated(compact: bool) -> Vec<u8> {
    let mut bytes = if compact {
        compact_with_fixups(false)
    } else {
        with_fixups(false)
    };
    let map = bytes.len() as u32;
    dword(&mut bytes, HEADER + 0x4c, map);
    bytes[PAGES..PAGES + 4].copy_from_slice(&[0, 0, 3, 1]);
    // The map displacement is in bytes. Use a nonzero, unaligned displacement
    // and trailing data that is outside the two-byte stream terminator.
    bytes.extend_from_slice(b"map\x09\x00\x04\x00\xc3\x90\x90\x90\x00\x00tail");
    bytes
}

#[allow(dead_code)]
pub fn le_iterated_slot(compact: bool) -> Vec<u8> {
    let (mut bytes, start) = if compact {
        (compact_with_fixups(false), DATA)
    } else {
        (with_fixups(false), SECOND_PAGE)
    };
    bytes[PAGES + 3] = 1;
    bytes[start..start + 8].copy_from_slice(b"\x00\x04\x04\x00\xcc\x90\x90\xc3");
    bytes
}

#[allow(dead_code)]
pub fn lx_packed(exepack2: bool) -> Vec<u8> {
    packed_page(with_fixups(true), SECOND_PAGE, exepack2)
}

#[allow(dead_code)]
pub fn compact_lx_packed(exepack2: bool) -> Vec<u8> {
    packed_page(compact_with_fixups(true), DATA, exepack2)
}

#[allow(dead_code)]
pub fn lx_with_packed_chain(exepack2: bool, compact: bool) -> Vec<u8> {
    let (mut bytes, at) = if compact {
        (compact_with_fixups(true), DATA)
    } else {
        (with_fixups(true), SECOND_PAGE)
    };
    // Include both chain words from the ordinary fixture in a single literal.
    const INITIALIZED: u8 = 0x2c;
    let (kind, mut packed) = if exepack2 {
        (5, vec![INITIALIZED << 2])
    } else {
        (1, vec![1, 0, INITIALIZED, 0])
    };
    packed.extend_from_slice(&bytes[at..at + usize::from(INITIALIZED)]);
    packed.extend_from_slice(&[0, 0]);
    word(&mut bytes, PAGES + 4, packed.len() as u16);
    word(&mut bytes, PAGES + 6, kind);
    bytes[at..at + packed.len()].copy_from_slice(&packed);
    bytes
}

#[allow(dead_code)]
pub const LX_SIXPACK_CHAIN: [u8; 20] = [
    0xf1, 0x78, 0xfe, 0xa8, 0x80, 0x9e, 0x04, 0xc3, 0xc4, 0x13, 0x92, 0xf8, 0x7b, 0xa2, 0x7c, 0xbf,
    0x00, 0x5e, 0x6b, 0x64,
];

/// The Gage test encoder generated this stream with the OS/4 distance classes.
/// The decoded prefix contains the same two fixup words as the stored fixture.
#[allow(dead_code)]
pub fn lx_sixpack_chain(compact: bool) -> Vec<u8> {
    let (mut bytes, start) = if compact {
        (compact_with_fixups(true), DATA + 0x20)
    } else {
        (with_fixups(true), SECOND_PAGE)
    };
    // LX uses a shifted displacement from the explicit iteration map.
    dword(&mut bytes, HEADER + 0x4c, (start - 0x20) as u32);
    dword(&mut bytes, PAGES, 2);
    word(&mut bytes, PAGES + 4, LX_SIXPACK_CHAIN.len() as u16);
    word(&mut bytes, PAGES + 6, 8);
    bytes[start..start + LX_SIXPACK_CHAIN.len()].copy_from_slice(&LX_SIXPACK_CHAIN);
    bytes
}

#[allow(dead_code)]
pub fn cross_page_ranges(lx: bool) -> Vec<u8> {
    let mut bytes = with_tables(lx);
    dword(&mut bytes, RESOURCE + 4, 0x100c);
    dword(&mut bytes, RESOURCE + 10, 0xffc);
    bytes[DATA..DATA + 8].copy_from_slice(&[0xb0, 0xb1, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7]);
    let records = [7, 0, 0xfe, 0x0f, 1, 0x10, 0, 7, 0, 0xfe, 0xff, 1, 0x10, 0];
    for (field, value) in [
        (0x30, 20 + records.len()),
        (0x6c, FIXUP_RECORDS - HEADER),
        (0x70, 0),
        (0x74, 0),
        (0x78, 0),
    ] {
        dword(&mut bytes, HEADER + field, value as u32);
    }
    for (index, relative) in [0, 7, 14, 14, 14].into_iter().enumerate() {
        dword(&mut bytes, FIXUP_PAGES + index * 4, relative);
    }
    bytes[FIXUP_RECORDS..FIXUP_RECORDS + records.len()].copy_from_slice(&records);
    if lx {
        let packed = [0, 0x10, 1, 0, 0xa1];
        word(&mut bytes, PAGES + 4, packed.len() as u16);
        word(&mut bytes, PAGES + 6, 1);
        bytes[SECOND_PAGE..][..packed.len()].copy_from_slice(&packed);
        let second_packed = SECOND_PAGE + 0x100;
        bytes.resize(second_packed + 5, 0);
        bytes[second_packed..].copy_from_slice(&[0, 4, 0xa2, 0, 0]);
        dword(&mut bytes, PAGES + 8, ((second_packed - DATA) >> 4) as u32);
        word(&mut bytes, PAGES + 12, 5);
        word(&mut bytes, PAGES + 14, 5);
    }
    bytes
}

#[allow(dead_code)]
pub fn compact_lx_cross_page_ranges() -> Vec<u8> {
    let mut bytes = cross_page_ranges(true);
    let second_packed = SECOND_PAGE + 0x100;
    bytes.copy_within(SECOND_PAGE..SECOND_PAGE + 5, DATA + 0x20);
    bytes.copy_within(second_packed..second_packed + 5, DATA + 0x30);
    dword(&mut bytes, PAGES, 2);
    dword(&mut bytes, PAGES + 8, 3);
    word(&mut bytes, PAGES + 20, 8);
    dword(&mut bytes, HEADER + 0x88, 0);
    dword(&mut bytes, HEADER + 0x8c, 0);
    bytes.truncate(DATA + 0x35);
    bytes
}

fn packed_page(mut bytes: Vec<u8>, at: usize, exepack2: bool) -> Vec<u8> {
    let (kind, packed) = if exepack2 {
        // Four literal bytes, then a distance-four long match copying 32 bytes.
        (5, [16, 0xc3, 0x90, 0x90, 0x90, 3, 0x48, 0, 0, 0])
    } else {
        // Nine repetitions of the same four-byte pattern.
        (1, [9, 0, 4, 0, 0xc3, 0x90, 0x90, 0x90, 0, 0])
    };
    word(&mut bytes, PAGES + 4, packed.len() as u16);
    word(&mut bytes, PAGES + 6, kind);
    bytes[at..at + packed.len()].copy_from_slice(&packed);
    bytes
}
