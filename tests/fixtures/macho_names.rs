//! A generated x86-64 Mach-O program with symbols, a stub and two pointers
//! that the loader binds. The code is the one that licensed HIEW 8.63 showed on
//! 2026-12-26 (docs/reference/hiew-8.63.md).

#![allow(dead_code)]

pub const BASE: u64 = 0x1_0000_0000;
/// `_start`, the entry point.
pub const START: usize = 0x470;
pub const ALPHA: usize = 0x4f0;
pub const TWO: usize = 0x510;
pub const LONG: usize = 0x520;
pub const STUB: usize = 0x524;
pub const HELPER: usize = 0x52c;
/// The pointer to `dyld_stub_binder`.
pub const GOT: usize = 0x1000;
/// The pointer to `_ext_function`.
pub const LAZY: usize = 0x1008;
pub const COUNTER: usize = 0x1010;
/// The records of the symbols, 16 bytes each.
pub const SYMBOLS: usize = 0x2000;
// Original compiler inputs for the format-specific Decode display tests.
// Clang: namespace mesh { struct Grid { int solve(int); }; }
// Swift: public struct Grid { public func solve<T>(_ value: T) -> T { value } }
// GNU Fortran: module mesh with a contained procedure called solve.
pub const READABLE_BINARY_LABELS: [(&str, &str); 5] = [
    ("__ZN4mesh4Grid5solveEi", "mesh::Grid::solve(int)"),
    ("_floor_value", "floor_value"),
    ("_$s4Mesh4GridV5solveyxxlF", "Mesh.Grid.solve"),
    ("__D4mesh5solveFiZi", "mesh.solve"),
    ("___mesh_MOD_solve", "mesh.solve"),
];

pub const LONG_FUNCTION: &str = "_aVeryLongFunctionNameThatNeedsMoreThanFortyColumns";
pub const LONG_DATA: &str = "_aVeryLongDataNameThatNeedsMoreThanFortyColumns";

const CODE: &str = "\
    e87b000000 e886000000 e971000000 0f846b000000 eb00 e884000000 e88f000000 e88e000000 \
    8b05740b0000 8905720b0000 488d0547000000 488d0d600b0000 833d590b000005 ff155b0b0000 \
    ff25550b0000 48b8f004000001000000 48b81010000001000000 8b05430b0000 8a052e0b0000 c3 \
    662e0f1f840000000000 6690 \
    90 c3 662e0f1f840000000000 0f1f4000 \
    90 b801000000 c3 660f1f840000000000 \
    90 c3 662e0f1f840000000000 0f1f4000 \
    90 c3 0000 ff25de0a0000 0000 4c8d1df50a0000 4153 ff25c50a0000 90 6800000000 e9e6ffffff";

/// The name, the type, the section and the address of each symbol. The first
/// one is a record of the debugger, which is no name.
const NAMES: [(&str, u8, u8, u64); 15] = [
    ("debug_record", 0x24, 1, ALPHA as u64),
    ("_beta_local", 0x0e, 1, 0x500),
    ("_short_target", 0x0e, 1, 0x487),
    ("_two_first", 0x0e, 1, TWO as u64),
    ("_local_word", 0x0e, 6, 0x1014),
    ("_pointer", 0x0e, 6, 0x1018),
    ("_inside", 0x0e, 1, 0x502),
    ("__dyld_private", 0x0e, 6, 0x1028),
    ("_start", 0x0f, 1, START as u64),
    ("_alpha", 0x0f, 1, ALPHA as u64),
    ("_two_second", 0x0f, 1, TWO as u64),
    (LONG_FUNCTION, 0x0f, 1, LONG as u64),
    ("_gCounter", 0x0f, 6, COUNTER as u64),
    (LONG_DATA, 0x0f, 6, 0x1020),
    ("_ext_function", 0x01, 0, 0),
];
/// The second symbol of another file, after the ones above.
const BINDER: &str = "dyld_stub_binder";

fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put64(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

fn command(kind: u32, len: usize) -> Vec<u8> {
    let mut bytes = vec![0; len];
    put32(&mut bytes, 0, kind);
    put32(&mut bytes, 4, len as u32);
    bytes
}

/// A name, the place in the file, the size, the flags and two reserved words.
type Section<'a> = (&'a str, usize, usize, u32, u32, u32);

fn segment(name: &str, at: usize, len: usize, protection: u32, sections: &[Section]) -> Vec<u8> {
    let mut bytes = command(0x19, 72 + 80 * sections.len());
    bytes[8..8 + name.len()].copy_from_slice(name.as_bytes());
    put64(&mut bytes, 24, BASE + at as u64);
    put64(&mut bytes, 32, len.next_multiple_of(0x1000) as u64);
    put64(&mut bytes, 40, at as u64);
    put64(&mut bytes, 48, len as u64);
    put32(&mut bytes, 56, protection);
    put32(&mut bytes, 60, protection);
    put32(&mut bytes, 64, sections.len() as u32);
    for (index, &(section, at, len, flags, first, width)) in sections.iter().enumerate() {
        let entry = 72 + 80 * index;
        bytes[entry..entry + section.len()].copy_from_slice(section.as_bytes());
        bytes[entry + 16..entry + 16 + name.len()].copy_from_slice(name.as_bytes());
        put64(&mut bytes, entry + 32, BASE + at as u64);
        put64(&mut bytes, entry + 40, len as u64);
        put32(&mut bytes, entry + 48, at as u32);
        put32(&mut bytes, entry + 64, flags);
        put32(&mut bytes, entry + 68, first);
        put32(&mut bytes, entry + 72, width);
    }
    bytes
}

/// The place of the table with the symbols of the stub and the pointers.
pub fn imports() -> usize {
    SYMBOLS + 16 * (NAMES.len() + 1)
}

pub fn program() -> Vec<u8> {
    program_with_long_name(LONG_FUNCTION)
}

pub const RUST_SYMBOL: &str = "__RNvC9hiew_test25decode_instruction_target";
pub const RUST_NAME: &str = "hiew_test::decode_instruction_target";

pub fn program_with_long_name(long_name: &str) -> Vec<u8> {
    let mut bytes = vec![0; 0x2000];
    let code: Vec<u8> = CODE
        .split_whitespace()
        .flat_map(|part| {
            (0..part.len())
                .step_by(2)
                .map(|at| u8::from_str_radix(&part[at..at + 2], 16).unwrap())
        })
        .collect();
    bytes[START..START + code.len()].copy_from_slice(&code);
    put64(&mut bytes, LAZY, BASE + HELPER as u64 + 0x10);
    put32(&mut bytes, COUNTER, 5);
    put32(&mut bytes, 0x1014, 6);
    put64(&mut bytes, 0x1018, BASE + ALPHA as u64);
    put32(&mut bytes, 0x1020, 9);

    let mut strings = vec![0];
    let mut records = Vec::new();
    for (name, kind, section, at) in NAMES.into_iter().chain([(BINDER, 0x01, 0, 0)]) {
        let name = if name == LONG_FUNCTION {
            long_name
        } else {
            name
        };
        let mut record = [0; 16];
        put32(&mut record, 0, strings.len() as u32);
        record[4] = kind;
        record[5] = section;
        put64(&mut record, 8, if section == 0 { 0 } else { BASE + at });
        records.extend(record);
        strings.extend(name.as_bytes());
        strings.push(0);
    }
    let external = NAMES.len() as u32 - 1;
    bytes.extend(&records);
    // The pointer of the binder, then the stub and the pointer of the function.
    for index in [external + 1, external, external] {
        bytes.extend(index.to_le_bytes());
    }
    let string_table = bytes.len();
    bytes.extend(&strings);

    let link = bytes.len() - SYMBOLS;
    let mut symtab = command(0x2, 24);
    put32(&mut symtab, 8, SYMBOLS as u32);
    put32(&mut symtab, 12, NAMES.len() as u32 + 1);
    put32(&mut symtab, 16, string_table as u32);
    put32(&mut symtab, 20, strings.len() as u32);
    let mut dysymtab = command(0xb, 80);
    put32(&mut dysymtab, 56, imports() as u32);
    put32(&mut dysymtab, 60, 3);
    let mut entry = command(0x8000_0028, 24);
    put64(&mut entry, 8, START as u64);
    let commands = [
        segment(
            "__TEXT",
            0,
            0x1000,
            5,
            &[
                ("__text", START, LONG + 2 - START, 0x8000_0400, 0, 0),
                ("__stubs", STUB, 6, 0x8000_0408, 1, 6),
                ("__stub_helper", HELPER, 0x1a, 0x8000_0400, 0, 0),
            ],
        ),
        segment(
            "__DATA",
            0x1000,
            0x1000,
            3,
            &[
                ("__got", GOT, 8, 6, 0, 0),
                ("__la_symbol_ptr", LAZY, 8, 7, 2, 0),
                ("__data", COUNTER, 0x20, 0, 0, 0),
            ],
        ),
        segment("__LINKEDIT", SYMBOLS, link, 1, &[]),
        symtab,
        dysymtab,
        entry,
    ];
    put32(&mut bytes, 0, 0xfeed_facf);
    put32(&mut bytes, 4, 0x0100_0007);
    put32(&mut bytes, 8, 3);
    put32(&mut bytes, 12, 2);
    put32(&mut bytes, 16, commands.len() as u32);
    put32(
        &mut bytes,
        20,
        commands.iter().map(|command| command.len() as u32).sum(),
    );
    put32(&mut bytes, 24, 0x0020_0085);
    let mut at = 32;
    for command in &commands {
        bytes[at..at + command.len()].copy_from_slice(command);
        at += command.len();
    }
    assert!(at <= START);
    bytes
}

/// A 32-bit object with one section at address 0, where the code of two
/// functions and a word follow each other. The operands hold the addresses in
/// the object.
pub fn object32() -> Vec<u8> {
    #[rustfmt::skip]
    const CODE: [u8; 0x1c] = [
        0xe8, 0x0b, 0, 0, 0, // call _alpha
        0xa1, 0x18, 0, 0, 0, // mov eax,[_gCounter]
        0x68, 0x18, 0, 0, 0, // push 18h
        0xc3, // The end of _start.
        0x90, 0xc3, // _alpha
        0, 0, 0, 0, 0, 0,
        5, 0, 0, 0, // _gCounter
    ];
    let names = [("_start", 0_u32), ("_alpha", 0x10), ("_gCounter", 0x18)];
    let mut segment = command(1, 56 + 68);
    let mut symtab = command(2, 24);
    let text = 28 + segment.len() + symtab.len();
    let symbols = text + CODE.len();
    let strings = symbols + 12 * names.len();
    for (at, value) in [
        (28, CODE.len()),
        (32, text),
        (36, CODE.len()),
        (40, 7),
        (44, 7),
        (48, 1),
        (56 + 36, CODE.len()),
        (56 + 40, text),
        (56 + 56, 0x8000_0400),
    ] {
        put32(&mut segment, at, value as u32);
    }
    segment[56..62].copy_from_slice(b"__text");
    segment[72..78].copy_from_slice(b"__TEXT");
    let mut bytes = vec![0; 28];
    for (at, value) in [
        (0, 0xfeed_face),
        (4, 7),
        (8, 3),
        (12, 1),
        (16, 2),
        (20, (segment.len() + symtab.len()) as u32),
    ] {
        put32(&mut bytes, at, value);
    }
    let mut table = vec![0];
    let mut records = Vec::new();
    for (name, value) in names {
        records.extend((table.len() as u32).to_le_bytes());
        records.extend([0x0f, 1, 0, 0]);
        records.extend(value.to_le_bytes());
        table.extend(name.as_bytes());
        table.push(0);
    }
    for (at, value) in [
        (8, symbols),
        (12, names.len()),
        (16, strings),
        (20, table.len()),
    ] {
        put32(&mut symtab, at, value as u32);
    }
    for part in [&segment[..], &symtab, &CODE, &records, &table] {
        bytes.extend(part);
    }
    bytes
}
