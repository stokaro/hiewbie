//! Generated DOS stub and NE tables. Contains only synthetic bytes.

pub const HEADER: usize = 0x80;
pub const SEGMENTS: usize = 0xc0;
pub const CODE: usize = 0x200;
pub const ENTRY: usize = CODE + 4;
pub const DATA: usize = 0x300;
pub const ITERATED: usize = 0x320;

pub fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

pub fn ne() -> Vec<u8> {
    let mut bytes = vec![0; 0x400];
    bytes[..2].copy_from_slice(b"MZ");
    for (at, value) in [(2, HEADER as u16), (4, 1), (8, 4), (0x3c, HEADER as u16)] {
        put16(&mut bytes, at, value);
    }
    bytes[HEADER..HEADER + 2].copy_from_slice(b"NE");
    bytes[HEADER + 2] = 5;
    bytes[HEADER + 0x36] = 2;
    for (at, value) in [
        (0x14, 4),    // Entry IP
        (0x16, 1),    // Entry segment ordinal
        (0x18, 0x28), // Stack pointer in the allocation-only segment
        (0x1a, 3),
        (0x1c, 4), // Segment count
        (0x22, (SEGMENTS - HEADER) as u16),
        (0x32, 4), // Sector shift
    ] {
        put16(&mut bytes, HEADER + at, value);
    }
    for (index, words) in [
        [0x20, 0x20, 0x0000, 0x20],
        [0x30, 0x10, 0x0001, 0x20],
        [0x00, 0x00, 0x0001, 0x40],
        [0x32, 0x10, 0x0009, 0x20],
    ]
    .into_iter()
    .enumerate()
    {
        for (field, word) in words.into_iter().enumerate() {
            put16(&mut bytes, SEGMENTS + index * 8 + field * 2, word);
        }
    }
    bytes[ENTRY..ENTRY + 2].copy_from_slice(&[0xeb, 4]); // Near jump to CS:000A.
    bytes[CODE + 0x0a] = 0xc3; // ret
    bytes[DATA] = 0x42;
    bytes
}

#[allow(dead_code)] // Some fixture consumers only inspect ordinary segments.
pub fn with_iterated(os2: bool) -> Vec<u8> {
    let mut bytes = ne();
    bytes[HEADER + 0x36] = if os2 { 1 } else { 2 };
    put16(&mut bytes, HEADER + 0x14, 6);
    put16(&mut bytes, HEADER + 0x16, 4);
    put16(&mut bytes, SEGMENTS + 3 * 8 + 4, 8);
    let packed = [4, 0, 2, 0, 0x90, 0xc3, 2, 0, 1, 0, 0xf4];
    put16(&mut bytes, SEGMENTS + 3 * 8 + 2, packed.len() as u16);
    bytes[ITERATED..][..packed.len()].copy_from_slice(&packed);
    bytes
}

#[allow(dead_code)] // Some fixture consumers only inspect ordinary segments.
pub fn with_iterated_fixups() -> Vec<u8> {
    let mut bytes = with_loader();
    bytes[0x101] = 4;
    put16(&mut bytes, 0x103, 6);
    put16(&mut bytes, SEGMENTS + 3 * 8 + 4, 0x108);
    let packed = [
        1, 0, 10, 0, 4, 0, 0x90, 0xc3, 0xff, 0xff, 0xc3, 0x90, 0x90, 0,
    ];
    put16(&mut bytes, SEGMENTS + 3 * 8 + 2, packed.len() as u16);
    bytes[ITERATED..][..packed.len()].copy_from_slice(&packed);
    let fixups = [
        2, 0, // Count immediately after the packed stream.
        5, 0, 0, 0, 4, 0, 6, 0, // Chain at logical offsets 0 and 4, target 0004:0006.
        5, 4, 6, 0, 0xff, 0, 1, 0, // Additive at logical offset 6, target entry #1.
    ];
    let start = ITERATED + packed.len();
    bytes[start..][..fixups.len()].copy_from_slice(&fixups);
    bytes
}

#[allow(dead_code)] // Not every NE scenario needs a private loader.
pub fn with_self_loader() -> Vec<u8> {
    let mut bytes = with_loader();
    put16(&mut bytes, HEADER + 0x0c, 0x0800);
    put16(&mut bytes, HEADER + 0x14, 0x30);
    put16(&mut bytes, 0x103, 0x30);
    put16(&mut bytes, SEGMENTS + 2, 0x40);
    put16(&mut bytes, SEGMENTS + 4, 0x0100);
    put16(&mut bytes, SEGMENTS + 6, 0x40);
    bytes[CODE..CODE + 0x40].fill(0);
    bytes[CODE..CODE + 2].copy_from_slice(b"A0");
    put16(&mut bytes, CODE + 4, 0xffff); // Single relocation-chain site.
    for callback in [0x30, 0x34, 0x38] {
        bytes[CODE + callback] = 0xcb; // Synthetic procedure with a far return.
    }
    let fixups = [
        3, 0, // Records directly after the first stored segment.
        3, 0, 4, 0, 1, 0, 0x30, 0, // BootApp via a relocation chain.
        3, 4, 8, 0, 1, 0, 0x34, 0, // LoadAppSeg, zero addend.
        3, 4, 0x18, 0, 1, 0, 0x38, 0, // ExitProc, zero addend.
    ];
    bytes[CODE + 0x40..][..fixups.len()].copy_from_slice(&fixups);
    bytes
}

#[allow(dead_code)] // Not every NE scenario follows all private callbacks.
pub fn with_chained_self_loader() -> Vec<u8> {
    let mut bytes = with_self_loader();
    for (slot, record) in [(8, 0x4a), (0x18, 0x52)] {
        put16(&mut bytes, CODE + slot, 0xffff);
        bytes[CODE + record + 1] = 0;
    }
    bytes
}

pub fn with_loader() -> Vec<u8> {
    let mut bytes = ne();
    for (field, value) in [
        (0x04, 0x80), // Entry table at 100h
        (0x06, 0x20),
        (0x1e, 2),
        (0x20, 0x12),
        (0x26, 0x60),  // Resident names at E0h
        (0x28, 0x74),  // Module references at F4h
        (0x2a, 0x78),  // Imported names at F8h
        (0x2c, 0x350), // Nonresident names, absolute
        (0x30, 2),
    ] {
        put16(&mut bytes, HEADER + field, value);
    }
    let entries = [
        1, 1, 1, 4, 0, // Fixed #1 points to 0001:0004.
        2, 0, // Unused entries #2 and #3.
        2, 0xff, 1, 0xcd, 0x3f, 2, 2, 0, // Movable #4 points to 0002:0002.
        1, 0xcd, 0x3f, 3, 0x28, 0, // Movable #5 points to allocation-only 0003:0028.
        1, 0xfe, 1, 0x34, 0x12, // Constant #6 has no address.
        1, 9, 1, 0, 0, // Fixed #7 names an invalid segment.
        0,
    ];
    bytes[0x100..0x100 + entries.len()].copy_from_slice(&entries);
    let resident = b"\x04DEMO\0\0\x05First\x01\0\x01G\x02\0\0";
    bytes[0xe0..0xe0 + resident.len()].copy_from_slice(resident);
    let nonresident = b"\x04Demo\0\0\x07Movable\x04\0\0";
    bytes[0x350..0x350 + nonresident.len()].copy_from_slice(nonresident);
    put16(&mut bytes, 0xf4, 1);
    put16(&mut bytes, 0xf6, 5);
    bytes[0xf8..0x100].copy_from_slice(b"\0\x03GDI\x02IO");
    bytes
}

#[allow(dead_code)] // Some fixture consumers only inspect conventional headers.
pub fn with_link4(segment_offset: usize, resources: bool) -> Vec<u8> {
    let mut bytes = if resources {
        with_resources(false)
    } else {
        with_loader()
    };
    bytes[HEADER + 2] = 4;
    bytes[HEADER + 0x36] = 0;
    put16(&mut bytes, HEADER + 0x1e, 1);
    let imports = if resources { 0x138 } else { 0xf8 };
    bytes[imports..imports + 8].copy_from_slice(b"\0\x06KERNEL");
    bytes.copy_within(SEGMENTS..SEGMENTS + 32, HEADER + segment_offset);
    bytes[HEADER + segment_offset + 32..SEGMENTS + 32].fill(0);
    put16(&mut bytes, HEADER + 0x22, segment_offset as u16);
    bytes
}

#[allow(dead_code)] // Some fixture consumers only inspect later NE headers.
pub fn with_link3(segment_offset: usize) -> Vec<u8> {
    let mut bytes = with_link4(segment_offset, false);
    bytes[HEADER + 2] = 3;
    if segment_offset < 0x34 {
        let segments = HEADER + segment_offset;
        bytes[HEADER + 0x30..segments].fill(0);
        bytes.resize(0x610, 0);
        bytes.copy_within(DATA..DATA + 0x10, 0x400);
        bytes[0x600] = 0x58;
        bytes[DATA..ITERATED + 0x10].fill(0);
        for (ordinal, sector) in [(0, 1), (1, 2), (3, 3)] {
            put16(&mut bytes, segments + ordinal * 8, sector);
        }
        put16(&mut bytes, segments + 3 * 8 + 4, 1);
    }
    bytes
}

#[allow(dead_code)] // Consumers select only the early linker cases they exercise.
pub fn with_early_linker(major: u8, segment_offset: usize) -> Vec<u8> {
    assert!((1..=4).contains(&major));
    let mut bytes = if major == 4 {
        with_link4(segment_offset, false)
    } else {
        with_link3(segment_offset)
    };
    bytes[HEADER + 2] = major;
    put16(&mut bytes, HEADER + 0x0c, 0x0321);
    bytes
}

#[allow(dead_code)] // Some fixture consumers only inspect valid module tables.
pub fn with_damaged_module_reference() -> Vec<u8> {
    let mut bytes = with_link4(0x36, true);
    // Two module references point into the counted-name table at 138h.
    // An out-of-table offset in the first word leaves ordinal two intact.
    put16(&mut bytes, HEADER + 0x1e, 2);
    put16(&mut bytes, 0x134, u16::MAX);
    put16(&mut bytes, 0x136, 1);
    put16(&mut bytes, HEADER + 0x36 + 4, 0x0100);
    put16(&mut bytes, CODE + 0x20, 2);
    for (index, module) in [1, 2].into_iter().enumerate() {
        for (field, word) in [0x0502, 0x10 + index as u16 * 2, module, 7]
            .into_iter()
            .enumerate()
        {
            put16(&mut bytes, CODE + 0x22 + index * 8 + field * 2, word);
        }
    }
    bytes
}

#[allow(dead_code)] // Some fixture consumers only inspect loader and resource tables.
pub fn with_os_fixups() -> Vec<u8> {
    let mut bytes = ne();
    put16(&mut bytes, SEGMENTS + 4, 0x0100);
    put16(&mut bytes, CODE + 0x20, 6);
    for (index, kind) in (1..=6).enumerate() {
        let at = CODE + 0x22 + index * 8;
        bytes[at] = 5;
        let additive = index != 0;
        bytes[at + 1] = if additive { 7 } else { 3 };
        put16(&mut bytes, at + 2, (index * 2) as u16);
        put16(&mut bytes, at + 4, kind);
    }
    put16(&mut bytes, CODE, 0x10);
    put16(&mut bytes, CODE + 0x10, 0xffff);
    bytes
}

/// Three named exports with distinct ordinal, file-offset, and name orders.
#[allow(dead_code)] // Some fixture consumers only exercise header and fixup records.
pub fn with_named_exports() -> Vec<u8> {
    let mut bytes = with_loader();
    bytes[0xe8..0xed].copy_from_slice(b"Zebra");
    bytes[0x358..0x35f].copy_from_slice(b"Aardvrk");
    let entries = [
        1, 2, 1, 2, 0, // Fixed #1 at 0002:0002.
        1, 1, 1, 4, 0, // Fixed #2 at 0001:0004.
        1, 0, // Unused #3.
        1, 0xff, 1, 0xcd, 0x3f, 1, 0x10, 0, // Movable #4 at 0001:0010.
        0,
    ];
    bytes[0x100..0x120].fill(0);
    bytes[0x100..0x100 + entries.len()].copy_from_slice(&entries);
    bytes
}

pub fn with_resources(os2: bool) -> Vec<u8> {
    let mut bytes = with_loader();
    bytes.copy_within(0xe0..0x120, 0x120);
    bytes[0xe0..0x120].fill(0);
    for field in [0x04, 0x26, 0x28, 0x2a] {
        let at = HEADER + field;
        let value = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        put16(&mut bytes, at, value + 0x40);
    }
    put16(&mut bytes, HEADER + 0x24, 0x60);
    if os2 {
        bytes[HEADER + 0x36] = 1;
        bytes[0x156] = 1; // OS/2 uses a fixed entry in place of the Win16 constant.
        put16(&mut bytes, 0x158, 0x0a);
        put16(&mut bytes, HEADER + 0x34, 3);
        for (index, value) in [5, 1, 5, 2, 5, 3].into_iter().enumerate() {
            put16(&mut bytes, 0xe0 + index * 2, value);
        }
        return bytes;
    }
    for (at, value) in [
        (0xe0, 2), // Both file offsets and lengths use 4-byte alignment units.
        (0xe2, 0x800a),
        (0xe4, 1),
        (0xea, 0xe0),
        (0xec, 1),
        (0xee, 0x0030),
        (0xf0, 0x8003),
        (0xf6, 0x2c),
        (0xf8, 1),
        (0xfe, 0xe4),
        (0x100, 2),
        (0x102, 0x0040),
        (0x104, 0x31),
    ] {
        put16(&mut bytes, at, value);
    }
    let names = b"\x04DATA\x05Named\0";
    bytes[0x10c..0x10c + names.len()].copy_from_slice(names);
    bytes[0x380..0x384].copy_from_slice(b"data");
    bytes[0x390..0x398].copy_from_slice(b"resource");
    bytes
}

/// Two loader-fixed far instructions into a second file-backed code segment.
#[allow(dead_code)] // Only consumers that test far navigation need this fixture.
pub fn with_internal_far_fixups() -> Vec<u8> {
    let mut bytes = with_loader();
    put16(&mut bytes, SEGMENTS + 4, 0x0100);
    put16(&mut bytes, SEGMENTS + 8 + 4, 0);
    bytes[DATA + 2..DATA + 5].copy_from_slice(&[0x90, 0x90, 0xcb]);
    bytes[ENTRY..ENTRY + 5].copy_from_slice(&[0x9a, 0xff, 0xff, 0, 0]);
    bytes[CODE + 0x10..CODE + 0x18].copy_from_slice(&[0x66, 0xea, 0xff, 0xff, 0, 0, 0, 0]);
    let fixups = [
        2, 0, // Records follow the first segment's stored bytes.
        3, 0, 5, 0, 2, 0, 4, 0, // Far CALL to fixed segment 2, offset 4.
        11, 0, 0x12, 0, 0xff, 0, 4, 0, // Far JMP via entry #4 (0002:0002).
    ];
    bytes[CODE + 0x20..][..fixups.len()].copy_from_slice(&fixups);
    bytes
}

/// Non-additive ordinal imports in 16:16 and 16:32 immediate far operands.
#[allow(dead_code)] // Only consumers that test external operands need this fixture.
pub fn with_ordinal_imports() -> Vec<u8> {
    let mut bytes = with_internal_far_fixups();
    bytes[CODE + 0x22 + 1] = 1;
    put16(&mut bytes, CODE + 0x22 + 4, 1);
    put16(&mut bytes, CODE + 0x22 + 6, 7);
    bytes[CODE + 0x2a + 1] = 1;
    put16(&mut bytes, CODE + 0x2a + 4, 2);
    put16(&mut bytes, CODE + 0x2a + 6, 9);
    bytes
}

#[allow(dead_code)] // Only consumers that test indirect far navigation need this fixture.
pub fn with_indirect_far_fixups() -> Vec<u8> {
    let mut bytes = with_internal_far_fixups();
    bytes[CODE..CODE + 0x20].fill(0x90);
    // LLVM MC .code16: lcallw *%cs:0x16 and ljmpl *%cs:0x1a.
    bytes[ENTRY..ENTRY + 5].copy_from_slice(&[0x2e, 0xff, 0x1e, 0x16, 0]);
    bytes[CODE + 0x10..CODE + 0x16].copy_from_slice(&[0x2e, 0x66, 0xff, 0x2e, 0x1a, 0]);
    // Both non-additive pointer chains stop after this one source site.
    bytes[CODE + 0x16..CODE + 0x20].copy_from_slice(&[0xff, 0xff, 0, 0, 0xff, 0xff, 0, 0, 0, 0]);
    put16(&mut bytes, CODE + 0x24, 0x16);
    put16(&mut bytes, CODE + 0x2c, 0x1a);
    bytes
}

#[allow(dead_code)] // Only consumers that test indirect near navigation need this fixture.
pub fn with_indirect_near_slots() -> Vec<u8> {
    let mut bytes = with_indirect_far_fixups();
    // CALL word [cs:0016] and JMP dword [cs:001A].
    bytes[ENTRY + 2] = 0x16;
    bytes[CODE + 0x13] = 0x26;
    put16(&mut bytes, CODE + 0x16, 0x0c);
    bytes[CODE + 0x0c] = 0xc3;
    bytes[CODE + 0x0e] = 0xc3;
    let fixups = [
        1, 0, // A single offset32 record. The CALL's slot is unchanged.
        13, 0, 0x1a, 0, 1, 0, 0x0e, 0,
    ];
    bytes[CODE + 0x20..][..fixups.len()].copy_from_slice(&fixups);
    bytes
}

pub fn with_fixups() -> Vec<u8> {
    let mut bytes = with_loader();
    bytes.copy_within(0x100..0x120, 0x120);
    put16(&mut bytes, HEADER + 4, 0xa0);
    bytes[0x100..0x108].copy_from_slice(b"\x07Foreign");
    put16(&mut bytes, SEGMENTS + 4, 0x0100);
    put16(&mut bytes, CODE + 8, 0x10);
    put16(&mut bytes, CODE + 0x10, 0xffff);
    put16(&mut bytes, CODE + 0x18, 0xffff);
    let records = [
        [0x0005, 0x08, 2, 4],    // Chained offset16, local segment.
        [0x0403, 0x14, 0xff, 4], // Additive far pointer, movable entry ordinal.
        [0x0502, 0x1e, 2, 7],    // Additive selector, imported procedure ordinal.
        [0x0203, 0x18, 1, 8],    // Chained far pointer, imported procedure name.
        [0x040d, 0x00, 3, 0x20], // Additive offset32, allocation-only target.
        [0x040b, 0x0a, 1, 0x0a], // Additive far pointer 16:32, fixed entry.
        [0x0600, 0x1c, 1, 8],    // Additive low byte, same imported name.
        [0x0305, 0x00, 0, 0],    // Operating-system-specific fixup.
        [0x007f, 0x00, 1, 4],    // Unknown source encoding.
    ];
    put16(&mut bytes, CODE + 0x20, records.len() as u16);
    for (index, record) in records.into_iter().enumerate() {
        for (field, value) in record.into_iter().enumerate() {
            put16(&mut bytes, CODE + 0x22 + index * 8 + field * 2, value);
        }
    }
    bytes
}
