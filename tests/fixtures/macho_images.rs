//! Original MIT-licensed fixtures generated from public Apple integer layouts.
//! Constants are literal expected file positions, not parser-derived offsets.

pub const CONTENT: usize = 0x400;
pub const DATA: usize = 0x500;
pub const RELOCATIONS: usize = 0x600;
pub const SYMBOLS: usize = 0x700;
pub const STRINGS: usize = 0x740;
pub const ENTRY: usize = 0x500;

#[allow(dead_code, reason = "Shared by format and frontend tests")]
pub fn inline_metadata(cpu: u32, big: bool) -> Vec<u8> {
    let start = header_size(cpu) + segment_size(cpu);
    let mut bytes = vec![0; 0x320];
    header(&mut bytes, cpu, big, 2, 8, (segment_size(cpu) + 184) as u32);
    let segment = header_size(cpu);
    put32(&mut bytes, segment, if cpu == 7 { 1 } else { 0x19 }, big);
    put32(&mut bytes, segment + 4, segment_size(cpu) as u32, big);
    bytes[segment + 8..segment + 14].copy_from_slice(b"__TEXT");
    segment_mapping(&mut bytes, cpu, big, 0x4000, 0x100, 0, 0x100, 0);

    for (offset, words) in [
        (0, &[0x8000_001c, 32, 16][..]),
        (32, &[0xc, 40, 24, 0x1234, 0x0002_0304, 0x0001_0200]),
        (
            72,
            &[
                0x32,
                40,
                1,
                0x000d_0001,
                0x000e_0500,
                2,
                3,
                0x03e8_0002,
                999,
                0x0002_0100,
            ],
        ),
        (112, &[0x1b, 24]),
        (136, &[0x2a, 16]),
        (152, &[0x24, 16, 0x000a_0f07, 0x000d_0000]),
        (168, &[0xe, 16, 12]),
    ] {
        for (index, word) in words.iter().enumerate() {
            put32(&mut bytes, start + offset + index * 4, *word, big);
        }
    }
    bytes[start + 16..start + 30].copy_from_slice(b"@loader_path/\0");
    bytes[start + 56..start + 68].copy_from_slice(b"@rpath/libD\0");
    bytes[start + 120..start + 136].copy_from_slice(&[
        0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xfe, 0xdc, 0xba, 0x98, 0x76, 0x54, 0x32,
        0x10,
    ]);
    put64(
        &mut bytes,
        start + 144,
        (1234 << 40) | (5 << 30) | (6 << 20) | (7 << 10) | 8,
        big,
    );
    bytes[start + 180..start + 184].copy_from_slice(b"dy\0\0");
    bytes
}

#[allow(dead_code, reason = "Shared by format and frontend tests")]
pub fn file_tail_sample(cpu: u32, big: bool) -> Vec<u8> {
    let mut bytes = object(cpu, big, &[[4, 0]]);
    let note = header_size(cpu) + segment_size(cpu) + 2 * section_size(cpu) + 24;
    let functions = note + 40;
    put32(&mut bytes, 16, 4, big);
    put32(
        &mut bytes,
        20,
        (functions + 16 - header_size(cpu)) as u32,
        big,
    );
    put32(&mut bytes, note, 0x31, big);
    put32(&mut bytes, note + 4, 40, big);
    put64(&mut bytes, note + 24, 0x780, big);
    put64(&mut bytes, note + 32, 0x20, big);
    for (offset, value) in [(0, 0x26), (4, 16), (8, 0x7b0), (12, 0x10)] {
        put32(&mut bytes, functions + offset, value, big);
    }
    bytes[0x7f0..0x7f4].copy_from_slice(b"MZxx");
    bytes
}

#[allow(dead_code, reason = "Shared by format and headless tests")]
pub fn dysymtab_sample(cpu: u32, big: bool) -> (Vec<u8>, usize) {
    let mut bytes = object(cpu, big, &[]);
    let wide = cpu & 0x0100_0000 != 0;
    let mut command = [0; 80];
    put32(&mut bytes, 12, 6, big); // MH_DYLIB.
    put32(&mut command, 0, 0xb, big);
    put32(&mut command, 4, 80, big);
    for (relative, value) in [
        (8, 1), // One local symbol starting at nlist[1].
        (12, 1),
        (16, 0), // One external definition starting at nlist[0].
        (20, 1),
    ] {
        put32(&mut command, relative, value, big);
    }
    for (index, (offset, width)) in [
        (0x768, 8),
        (0x778, if wide { 56 } else { 52 }),
        (0x7b4, 4),
        (0x7c4, 4),
        (0x7d0, 8),
        (0x7e0, 8),
    ]
    .into_iter()
    .enumerate()
    {
        put32(&mut command, 32 + index * 8, offset as u32, big);
        put32(&mut command, 36 + index * 8, 1, big);
        bytes[offset..offset + width].fill(0xa0 + index as u8);
    }

    // One independently useful record in each legacy semantic table. The
    // values deliberately cross-link to both nlist records, the module row,
    // the external-reference row, the dynamic relocation row, and mapped
    // Objective-C metadata.
    put32(&mut bytes, 0x768, 0, big);
    put32(&mut bytes, 0x76c, 0, big);
    for (relative, value) in [
        (0, 16), // "module" in the LC_SYMTAB string table.
        (4, 0),
        (8, 1),
        (12, 0),
        (16, 1),
        (20, 1),
        (24, 1),
        (28, 0),
        (32, 1),
        (36, 2 | (3 << 16)),
        (40, 1 | (2 << 16)),
    ] {
        put32(&mut bytes, 0x778 + relative, value, big);
    }
    if wide {
        put32(&mut bytes, 0x778 + 44, 4, big);
        put64(&mut bytes, 0x778 + 48, 0x1100, big);
    } else {
        put32(&mut bytes, 0x778 + 44, 0x1100, big);
        put32(&mut bytes, 0x778 + 48, 4, big);
    }
    put32(
        &mut bytes,
        0x7b4,
        if big { (1 << 8) | 2 } else { 1 | (2 << 24) },
        big,
    );
    bytes[STRINGS + 16..STRINGS + 23].copy_from_slice(b"module\0");
    let at = append_command(&mut bytes, cpu, big, &command);
    (bytes, at)
}

#[allow(dead_code, reason = "Shared by format and headless paging tests")]
pub fn many_sections(cpu: u32, big: bool, sections: u32, build_commands: u32) -> Vec<u8> {
    let wide = cpu & 0x0100_0000 != 0;
    let section_bytes = section_size(cpu) * sections as usize;
    let segment_bytes = segment_size(cpu) + section_bytes;
    let build_bytes = 24 + 16 * 8;
    let commands = segment_bytes + build_commands as usize * build_bytes;
    let length = header_size(cpu) + commands;
    let mut bytes = vec![0; length];
    header(&mut bytes, cpu, big, 2, 1 + build_commands, commands as u32);
    segment(&mut bytes, cpu, big, sections);
    let segment_start = header_size(cpu);
    bytes[segment_start + 8..segment_start + 14].copy_from_slice(b"__DATA");
    segment_mapping(
        &mut bytes,
        cpu,
        big,
        0x1000,
        length as u64,
        0,
        length as u64,
        0,
    );

    let last = segment_start + segment_bytes - section_size(cpu);
    bytes[last..last + 8].copy_from_slice(b"__last\0\x80");
    bytes[last + 16..last + 22].copy_from_slice(b"__DATA");
    put32(
        &mut bytes,
        last + if wide { 72 } else { 64 },
        0x1234_5678,
        big,
    );
    if wide {
        put32(&mut bytes, last + 76, 0x89ab_cdef, big);
    }

    for (index, start) in (segment_start + segment_bytes..length)
        .step_by(build_bytes)
        .enumerate()
    {
        for (word, value) in [0x32, build_bytes as u32, 1, 0x000d_0001, 0x000e_0500, 16]
            .into_iter()
            .enumerate()
        {
            put32(&mut bytes, start + word * 4, value, big);
        }
        for tool in 0..16 {
            put32(&mut bytes, start + 24 + tool * 8, 3, big);
            put32(
                &mut bytes,
                start + 28 + tool * 8,
                (index * 16 + tool) as u32,
                big,
            );
        }
    }
    bytes
}

pub fn put32(bytes: &mut [u8], at: usize, value: u32, big: bool) {
    bytes[at..at + 4].copy_from_slice(&if big {
        value.to_be_bytes()
    } else {
        value.to_le_bytes()
    });
}

pub fn put64(bytes: &mut [u8], at: usize, value: u64, big: bool) {
    bytes[at..at + 8].copy_from_slice(&if big {
        value.to_be_bytes()
    } else {
        value.to_le_bytes()
    });
}

pub fn header_size(cpu: u32) -> usize {
    if cpu & 0x0100_0000 != 0 { 32 } else { 28 }
}
pub fn segment_size(cpu: u32) -> usize {
    if cpu & 0x0100_0000 != 0 { 72 } else { 56 }
}
pub fn section_size(cpu: u32) -> usize {
    if cpu & 0x0100_0000 != 0 { 80 } else { 68 }
}
pub fn section_at(cpu: u32, index: usize) -> usize {
    header_size(cpu) + segment_size(cpu) + index * section_size(cpu)
}

fn header(bytes: &mut [u8], cpu: u32, big: bool, file_type: u32, count: u32, commands_size: u32) {
    let wide = cpu & 0x0100_0000 != 0;
    for (at, value) in [
        (0, if wide { 0xfeed_facf } else { 0xfeed_face }),
        (4, cpu),
        (12, file_type),
        (16, count),
        (20, commands_size),
    ] {
        put32(bytes, at, value, big);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn segment_mapping(
    bytes: &mut [u8],
    cpu: u32,
    big: bool,
    address: u64,
    memory: u64,
    offset: u64,
    size: u64,
    flags: u32,
) {
    let at = header_size(cpu);
    if cpu & 0x0100_0000 != 0 {
        for (relative, value) in [(24, address), (32, memory), (40, offset), (48, size)] {
            put64(bytes, at + relative, value, big);
        }
        put32(bytes, at + 68, flags, big);
    } else {
        for (relative, value) in [(24, address), (28, memory), (32, offset), (36, size)] {
            put32(bytes, at + relative, value as u32, big);
        }
        put32(bytes, at + 52, flags, big);
    }
}

fn segment(bytes: &mut [u8], cpu: u32, big: bool, sections: u32) {
    let wide = cpu & 0x0100_0000 != 0;
    let at = header_size(cpu);
    put32(bytes, at, if wide { 0x19 } else { 1 }, big);
    put32(
        bytes,
        at + 4,
        segment_size(cpu) as u32 + sections * section_size(cpu) as u32,
        big,
    );
    put32(bytes, at + if wide { 56 } else { 40 }, 7, big);
    put32(bytes, at + if wide { 60 } else { 44 }, 7, big);
    put32(bytes, at + if wide { 64 } else { 48 }, sections, big);
}

pub fn unix_thread(cpu: u32, big: bool, thumb: bool) -> Vec<u8> {
    let (flavor, count, pc_offset) = match cpu {
        6 => (1, 18, 68),
        7 => (1, 16, 40),
        0x0100_0007 => (4, 42, 128),
        12 => (1, 17, 60),
        0x0100_000c => (6, 68, 256),
        14 => (1, 19, 4),
        18 => (1, 40, 0),
        0x0100_0012 => (5, 76, 0),
        _ => panic!("fixture has no thread state for this CPU"),
    };
    let mut bytes = vec![0; 0x800];
    let size = 16 + count * 4;
    header(&mut bytes, cpu, big, 2, 2, segment_size(cpu) as u32 + size);
    segment(&mut bytes, cpu, big, 0);
    let at = header_size(cpu);
    bytes[at + 8..at + 14].copy_from_slice(b"__TEXT");
    segment_mapping(&mut bytes, cpu, big, 0x1000, 0x1000, 0, 0x800, 0);
    let thread = at + segment_size(cpu);
    put32(&mut bytes, thread, 5, big);
    put32(&mut bytes, thread + 4, size, big);
    put32(&mut bytes, thread + 8, flavor, big);
    put32(&mut bytes, thread + 12, count, big);
    if cpu & 0x0100_0000 != 0 {
        put64(&mut bytes, thread + 16 + pc_offset, 0x1500, big);
    } else {
        put32(&mut bytes, thread + 16 + pc_offset, 0x1500, big);
    }
    if cpu == 12 {
        put32(
            &mut bytes,
            thread + 16 + 64,
            if thumb { 0x20 } else { 0 },
            big,
        );
        bytes[ENTRY..ENTRY + 4].copy_from_slice(if thumb {
            &[0x00, 0xbf, 0x70, 0x47]
        } else {
            &[0x00, 0x00, 0xa0, 0xe1]
        });
    } else if cpu == 0x0100_000c {
        bytes[ENTRY..ENTRY + 4].copy_from_slice(&[0x1f, 0x20, 0x03, 0xd5]);
    } else {
        bytes[ENTRY..ENTRY + 2].copy_from_slice(&[0x90, 0xc3]);
    }
    bytes
}

pub fn main_entry(cpu: u32, big: bool) -> Vec<u8> {
    let mut bytes = unix_thread(cpu, big, false);
    let at = header_size(cpu) + segment_size(cpu);
    put32(&mut bytes, 20, segment_size(cpu) as u32 + 24, big);
    bytes[at..at + 24].fill(0);
    put32(&mut bytes, at, 0x8000_0028, big);
    put32(&mut bytes, at + 4, 24, big);
    put64(&mut bytes, at + 8, ENTRY as u64, big);
    bytes
}

#[allow(dead_code, reason = "Shared by format and frontend tests")]
pub fn malformed_segment_with_main(
    cpu: u32,
    big: bool,
    address: u64,
    offset: u64,
) -> (Vec<u8>, usize) {
    let mut bytes = main_entry(cpu, big);
    bytes.resize(0xb00, 0x5a);
    let at = header_size(cpu);
    let mut command = vec![0; at + segment_size(cpu)];
    segment(&mut command, cpu, big, 0);
    command[at + 8..at + 14].copy_from_slice(b"__DATA");
    segment_mapping(&mut command, cpu, big, address, 0x100, offset, 0x101, 0);
    let damaged = append_command(&mut bytes, cpu, big, &command[at..]);
    (bytes, damaged)
}

#[allow(dead_code, reason = "Shared by format and frontend tests")]
pub fn linked_sections(cpu: u32, big: bool) -> Vec<u8> {
    let mut bytes = main_entry(cpu, big);
    let wide = cpu & 0x0100_0000 != 0;
    let segment_size = segment_size(cpu);
    let section_size = section_size(cpu);
    let first_section = section_at(cpu, 0);
    bytes.copy_within(
        first_section..first_section + 24,
        first_section + section_size * 2,
    );
    bytes[first_section..first_section + section_size * 2].fill(0);
    let commands = segment_size + section_size * 2 + 24;
    put32(&mut bytes, 20, commands as u32, big);
    segment(&mut bytes, cpu, big, 2);
    segment_mapping(&mut bytes, cpu, big, 0x1000, 0x680, 0, 0x600, 0);
    for (index, label, address, offset) in
        [(0, b"__text", 0x1500, 0x500), (1, b"__peer", 0x1508, 0x508)]
    {
        let at = section_at(cpu, index);
        bytes[at..at + 6].copy_from_slice(label);
        bytes[at + 16..at + 22].copy_from_slice(b"__TEXT");
        let tail = if wide {
            put64(&mut bytes, at + 32, address, big);
            put64(&mut bytes, at + 40, 4, big);
            48
        } else {
            put32(&mut bytes, at + 32, address as u32, big);
            put32(&mut bytes, at + 36, 4, big);
            40
        };
        put32(&mut bytes, at + tail, offset, big);
    }
    bytes[0x508..0x50c].copy_from_slice(b"peer");

    let mut data = vec![0; segment_size];
    put32(&mut data, 0, if wide { 0x19 } else { 1 }, big);
    put32(&mut data, 4, segment_size as u32, big);
    data[8..14].copy_from_slice(b"__DATA");
    if wide {
        for (at, value) in [(24, 0x3000), (32, 0x40), (40, 0x680), (48, 0x40)] {
            put64(&mut data, at, value, big);
        }
        put32(&mut data, 60, 3, big);
    } else {
        for (at, value) in [(24, 0x3000), (28, 0x40), (32, 0x680), (36, 0x40)] {
            put32(&mut data, at, value, big);
        }
        put32(&mut data, 44, 3, big);
    }
    append_command(&mut bytes, cpu, big, &data);
    bytes[0x680..0x684].copy_from_slice(b"data");
    bytes
}

#[allow(dead_code, reason = "Shared by format and frontend tests")]
pub fn linked_section_table_mismatch(cpu: u32, big: bool) -> Vec<u8> {
    let mut bytes = linked_sections(cpu, big);
    let wide = cpu & 0x0100_0000 != 0;
    let segment = segment_size(cpu);
    let section = section_size(cpu);
    let data = section_at(cpu, 2) + 24;
    let count_field = if wide { 64 } else { 48 };
    // Extend __DATA by one record-width of raw bytes but claim two sections.
    put32(&mut bytes, 20, (segment * 2 + section * 3 + 24) as u32, big);
    put32(&mut bytes, data + 4, (segment + section) as u32, big);
    put32(&mut bytes, data + count_field, 2, big);
    bytes[data + segment..data + segment + section].fill(0xa5);

    let mut following = vec![0; segment + section];
    put32(&mut following, 0, if wide { 0x19 } else { 1 }, big);
    put32(&mut following, 4, (segment + section) as u32, big);
    following[8..14].copy_from_slice(b"__MORE");
    put32(&mut following, count_field, 1, big);
    following[segment..segment + 6].copy_from_slice(b"__late");
    following[segment + 16..segment + 22].copy_from_slice(b"__MORE");
    if wide {
        for (at, value) in [(24, 0x4000), (32, 0x40), (40, 0x6c0), (48, 0x40)] {
            put64(&mut following, at, value, big);
        }
        put64(&mut following, segment + 32, 0x4000, big);
        put64(&mut following, segment + 40, 0x20, big);
    } else {
        for (at, value) in [(24, 0x4000), (28, 0x40), (32, 0x6c0), (36, 0x40)] {
            put32(&mut following, at, value, big);
        }
        put32(&mut following, segment + 32, 0x4000, big);
        put32(&mut following, segment + 36, 0x20, big);
    }
    let tail = segment + if wide { 48 } else { 40 };
    for (delta, value) in [(0, 0x6c0), (8, 0x710), (12, if wide { 3 } else { 5 })] {
        put32(&mut following, tail + delta, value, big);
    }
    append_command(&mut bytes, cpu, big, &following);
    bytes[0x6c0..0x6c4].copy_from_slice(b"late");

    let mut symtab = [0; 24];
    for (at, value) in [(0, 2), (4, 24), (8, 0x740), (12, 1), (16, 0x760), (20, 6)] {
        put32(&mut symtab, at, value, big);
    }
    append_command(&mut bytes, cpu, big, &symtab);
    put32(&mut bytes, 0x740, 1, big);
    bytes[0x744..0x746].copy_from_slice(&[0x0f, 3]);
    bytes[0x760..0x766].copy_from_slice(b"\0_sym\0");
    for (index, ordinal) in [(0, 2), (1, 3), (2, 0)] {
        let at = 0x710 + index * 8;
        let external = index == 2;
        let word = if big {
            (ordinal << 8) | if external { 0x50 } else { 0x40 }
        } else {
            ordinal | if external { 0x0c00_0000 } else { 0x0400_0000 }
        };
        put32(&mut bytes, at, (index * 4) as u32, big);
        put32(&mut bytes, at + 4, word, big);
    }
    if !wide {
        for (at, address) in [(0x728, 0x3000), (0x730, 0x4000)] {
            put32(&mut bytes, at, 0xa000_0000, big);
            put32(&mut bytes, at + 4, address, big);
        }
    }
    bytes
}

pub fn append_command(bytes: &mut [u8], cpu: u32, big: bool, command: &[u8]) -> usize {
    let read = |at| {
        let word = bytes[at..at + 4].try_into().unwrap();
        if big {
            u32::from_be_bytes(word)
        } else {
            u32::from_le_bytes(word)
        }
    };
    let count = read(16);
    let size = read(20);
    let at = header_size(cpu) + size as usize;
    bytes[at..at + command.len()].copy_from_slice(command);
    put32(bytes, 16, count + 1, big);
    put32(bytes, 20, size + command.len() as u32, big);
    at
}

#[allow(dead_code, reason = "Shared by format and frontend tests")]
pub fn malformed_thread_with_main(cpu: u32, big: bool) -> (Vec<u8>, usize) {
    let mut bytes = main_entry(cpu, big);
    let mut bad = [0; 24];
    put32(&mut bad, 0, 4, big); // LC_THREAD
    put32(&mut bad, 4, 24, big);
    put32(&mut bad, 8, 0x7fff, big); // Complete unknown flavor, no state words.
    put32(&mut bad, 16, 1, big);
    put32(&mut bad, 20, u32::MAX, big);
    let at = append_command(&mut bytes, cpu, big, &bad);
    (bytes, at)
}

pub fn object(cpu: u32, big: bool, relocations: &[[u32; 2]]) -> Vec<u8> {
    let wide = cpu & 0x0100_0000 != 0;
    let mut bytes = vec![0; 0x800];
    let command_size = segment_size(cpu) + 2 * section_size(cpu);
    header(&mut bytes, cpu, big, 1, 2, command_size as u32 + 24);
    segment(&mut bytes, cpu, big, 2);
    segment_mapping(
        &mut bytes,
        cpu,
        big,
        0x1000,
        0x300,
        CONTENT as u64,
        0x200,
        0,
    );
    for (index, section_name, segment_name, address, offset, flags) in [
        (
            0,
            b"__text".as_slice(),
            b"__TEXT".as_slice(),
            0x1000_u64,
            CONTENT,
            0x8000_0400,
        ),
        (
            1,
            b"__data".as_slice(),
            b"__DATA".as_slice(),
            0x1100,
            DATA,
            0,
        ),
    ] {
        let at = section_at(cpu, index);
        bytes[at..at + section_name.len()].copy_from_slice(section_name);
        bytes[at + 16..at + 16 + segment_name.len()].copy_from_slice(segment_name);
        if wide {
            put64(&mut bytes, at + 32, address, big);
            put64(&mut bytes, at + 40, 0x80, big);
        } else {
            put32(&mut bytes, at + 32, address as u32, big);
            put32(&mut bytes, at + 36, 0x80, big);
        }
        let tail = if wide { 48 } else { 40 };
        put32(&mut bytes, at + tail, offset as u32, big);
        put32(&mut bytes, at + tail + 4, 2, big);
        if index == 0 {
            put32(&mut bytes, at + tail + 8, RELOCATIONS as u32, big);
            put32(&mut bytes, at + tail + 12, relocations.len() as u32, big);
        }
        put32(&mut bytes, at + tail + 16, flags, big);
    }
    let symtab = header_size(cpu) + command_size;
    for (relative, value) in [
        (0, 2),
        (4, 24),
        (8, SYMBOLS as u32),
        (12, 2),
        (16, STRINGS as u32),
        (20, 32),
    ] {
        put32(&mut bytes, symtab + relative, value, big);
    }
    for (index, string_index, section, value) in [(0, 1, 1, 0x1004), (1, 8, 2, 0x1100)] {
        let at = SYMBOLS + index * if wide { 16 } else { 12 };
        put32(&mut bytes, at, string_index, big);
        bytes[at + 4] = 0x0f;
        bytes[at + 5] = section;
        if wide {
            put64(&mut bytes, at + 8, value, big);
        } else {
            put32(&mut bytes, at + 8, value as u32, big);
        }
    }
    bytes[STRINGS..STRINGS + 16].copy_from_slice(b"\0_entry\0_target\0");
    for (index, words) in relocations.iter().enumerate() {
        put32(&mut bytes, RELOCATIONS + index * 8, words[0], big);
        put32(&mut bytes, RELOCATIONS + index * 8 + 4, words[1], big);
    }
    put32(&mut bytes, CONTENT + 4, 0x1234_5678, big);
    put64(&mut bytes, CONTENT + 16, 0x1122_3344_5566_7788, big);
    bytes
}

#[allow(dead_code, reason = "Shared by format and frontend tests")]
pub fn fat_objects(fat64: bool, big: bool) -> Vec<u8> {
    let mut bytes = vec![0; 0x3000];
    put32(
        &mut bytes,
        0,
        if fat64 { 0xcafe_babf } else { 0xcafe_babe },
        big,
    );
    put32(&mut bytes, 4, 2, big);
    for (index, cpu) in [0x0100_0007, 0x0100_000c].into_iter().enumerate() {
        let at = 8 + index * if fat64 { 32 } else { 20 };
        let offset = 0x1000 + index * 0x1000;
        put32(&mut bytes, at, cpu, big);
        if fat64 {
            put64(&mut bytes, at + 8, offset as u64, big);
            put64(&mut bytes, at + 16, 0x800, big);
            put32(&mut bytes, at + 24, 12, big);
        } else {
            put32(&mut bytes, at + 8, offset as u32, big);
            put32(&mut bytes, at + 12, 0x800, big);
            put32(&mut bytes, at + 16, 12, big);
        }
        bytes[offset..offset + 0x800].copy_from_slice(&object(cpu, false, &[[16, 0x0e00_0001]]));
    }
    bytes
}
