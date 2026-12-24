use super::*;
use crate::coff_objects::{
    CODE, CoffSection, CoffSymbol, DATA, ZERO_DATA, code_section, coff_object, external_symbol,
    first_section,
};
use crate::instructions::MachineFormat;
use crate::symbols::{SymbolKind, SymbolTarget};
use crate::{Command, Editor, MemorySource};

const LONG_NAME: &[u8] = b".debug$S_of_a_function";

fn inspected(bytes: Vec<u8>) -> Result<Option<Executable>, FormatError> {
    inspect(&mut Document::new(MemorySource::new(bytes)), None)
}

fn data<'a>(name: &'a [u8], data: &'a [u8]) -> CoffSection<'a> {
    CoffSection {
        name,
        data,
        size: data.len() as u32,
        flags: DATA,
        relocations: &[],
    }
}

const ZERO: CoffSection<'static> = CoffSection {
    name: b".bss",
    data: &[],
    size: 0x30,
    flags: ZERO_DATA,
    relocations: &[],
};

fn object(machine: u16, big: bool) -> Vec<u8> {
    let sections = [
        code_section(b".text$mn", &[0xc3; 6], &[(1, 2, 4)]),
        data(LONG_NAME, &[1, 2, 3]),
        ZERO,
    ];
    let symbols = [
        external_symbol(b"Start", 1, 1),
        CoffSymbol {
            name: b"zero_filled_name",
            value: 8,
            section: 3,
            kind: 0,
            class: 3,
        },
        external_symbol(b"__imp_ExitProcess", 0, 0),
        CoffSymbol {
            name: b"common",
            value: 16,
            section: 0,
            kind: 0,
            class: 2,
        },
    ];
    coff_object(machine, big, &sections, &symbols)
}

fn put(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn record<'a>(image: &'a Executable, name: &str) -> &'a StructureRecord {
    let found = image.records.iter().find(|record| record.name == name);
    found.unwrap_or_else(|| panic!("{name}: {:?}", image.records))
}

#[test]
fn an_object_has_a_machine_and_sections_without_addresses() {
    for big in [false, true] {
        for (number, machine, bits) in [
            (0x14c, Machine::X86, 32),
            (0x8664, Machine::X86_64, 64),
            (0x1c0, Machine::Arm, 32),
            (0x1c4, Machine::Thumb, 32),
            (0xaa64, Machine::Aarch64, 64),
            (0xa641, Machine::Aarch64, 64),
            (0x5064, Machine::Other(0x5064), 64),
            (0x166, Machine::Other(0x166), 32),
        ] {
            let bytes = object(number, big);
            let length = bytes.len() as u64;
            let image = inspected(bytes).unwrap().unwrap();
            let format = if bits == 64 {
                BinaryFormat::Coff64
            } else {
                BinaryFormat::Coff32
            };
            assert_eq!(
                (image.format, image.machine, image.bitness, image.endian),
                (format, machine, bits, Endian::Little)
            );
            assert_eq!(image.format.to_string(), "COFF object");
            assert_eq!((image.entry, image.image_base), (None, None));
            assert!(image.regions.is_empty() && image.notes.is_empty());
            assert_eq!(image.slice.len, length);
            let start = first_section(big, 3);
            let sections: Vec<_> = image
                .pe_sections()
                .iter()
                .enumerate()
                .map(|(index, section)| {
                    let bytes = image.coff_section_bytes(index);
                    let bytes = bytes.map(|bytes| (bytes.offset.get(), bytes.len));
                    (section.name.as_str(), bytes, section.unavailable)
                })
                .collect();
            assert_eq!(
                sections,
                [
                    (".text$mn", Some((start, 6)), None),
                    (".debug$S_of_a_function", Some((start + 6, 3)), None),
                    (".bss", None, None),
                ]
            );
            assert_eq!(image.pe_sections()[2].raw_size, 0x30);
            let relocations = record(&image, "Section[0] relocations");
            assert_eq!(
                (relocations.target, relocations.detail.as_str()),
                (
                    Some(FileRange {
                        offset: FileOffset::new(start + 9),
                        len: 10
                    }),
                    "1 entries"
                )
            );
            assert_eq!(record(&image, "Section[2] .bss").target, None);
            assert!(image.coff_object().unwrap().has_symbols());
            let facts = image.machine_facts();
            assert_eq!(facts.is_some(), matches!(machine, Machine::Other(_)));
            if let Some(facts) = facts {
                assert_eq!((facts.format, facts.wide), (MachineFormat::Pe, bits == 64));
            }
        }
    }
}

#[test]
fn symbols_have_file_offsets_and_names_from_the_string_table() {
    for big in [false, true] {
        let mut editor = Editor::new(Document::new(MemorySource::new(object(0x8664, big))), false);
        editor.refresh_symbols();
        let table = editor.symbols().unwrap();
        assert!(table.notes.is_empty(), "{:?}", table.notes);
        let start = first_section(big, 3);
        let found: Vec<_> = table
            .entries
            .iter()
            .map(|symbol| (symbol.name.as_str(), symbol.kind, symbol.target))
            .collect();
        assert_eq!(
            found,
            [
                (
                    "Start",
                    SymbolKind::Defined,
                    SymbolTarget::File(FileOffset::new(start + 1))
                ),
                (
                    "zero_filled_name",
                    SymbolKind::Defined,
                    SymbolTarget::Unavailable
                ),
                (
                    "__imp_ExitProcess",
                    SymbolKind::Import,
                    SymbolTarget::Unavailable
                ),
                ("common", SymbolKind::Defined, SymbolTarget::Unavailable),
            ]
        );
        assert_eq!(table.entries[0].record.len, if big { 20 } else { 18 });
        // The rows of the file show file offsets, and so does the title.
        editor
            .dispatch(Command::Goto(FileOffset::new(start)))
            .unwrap();
        assert_eq!(
            editor.address_for_copy().unwrap(),
            format!("00000000`{start:08X}")
        );
    }
}

#[test]
fn an_object_without_symbols_needs_consistent_sections() {
    let sections = [code_section(b".text", &[0xc3; 4], &[]), ZERO];
    let bytes = coff_object(0x14c, false, &sections, &[]);
    let image = inspected(bytes.clone()).unwrap().unwrap();
    assert_eq!(image.pe_sections().len(), 2);
    assert!(!image.coff_object().unwrap().has_symbols());
    for (at, value) in [
        // The name, the address, the size and the place of the first section,
        // its relocations, and then no section with bytes.
        (20, 0),
        (20 + 12, 0x1000),
        (20 + 16, 0x1000),
        (20 + 20, 16),
        (20 + 24, 0x1000),
        (20 + 20, 0),
    ] {
        let mut bytes = bytes.clone();
        put(&mut bytes, at, value);
        assert_eq!(inspected(bytes).unwrap(), None, "{at} {value:X}");
    }
}

#[test]
fn other_files_with_a_machine_number_stay_raw() {
    let bytes = object(0x8664, false);
    let length = bytes.len() as u32;
    let changed = |changes: &[(usize, u32)]| {
        let mut bytes = bytes.clone();
        for &(at, value) in changes {
            put(&mut bytes, at, value);
        }
        bytes
    };
    let strings = bytes.len() - 4 - LONG_NAME.len() - 1 - 17 - 18;
    for (name, bytes) in [
        ("no section", changed(&[(0, 0x8664)])),
        ("too many sections", changed(&[(0, 0xffff_8664)])),
        ("sections past the end", changed(&[(0, 0x0100_8664)])),
        ("an optional header", changed(&[(16, 0xe0)])),
        ("an executable", changed(&[(16, 0x0002_0000)])),
        ("a library", changed(&[(16, 0x2000_0000)])),
        ("symbols over the sections", changed(&[(8, 100)])),
        ("symbols past the end", changed(&[(8, length)])),
        ("too many symbols", changed(&[(12, u32::MAX)])),
        ("a short string table", changed(&[(strings, 3)])),
        ("a long string table", changed(&[(strings, 0x1000)])),
        ("a header alone", bytes[..20].to_vec()),
        ("a part of a header", bytes[..19].to_vec()),
        ("text", b"db 0x90, 0x90 ; two instructions\n".repeat(8)),
        // The header of a member of an import library.
        ("an import", {
            let mut bytes = vec![0, 0, 0xff, 0xff, 0, 0, 0x64, 0x86];
            bytes.resize(64, 1);
            bytes
        }),
        // An object of the compiler's own link-time format.
        ("another class", {
            let mut bytes = object(0x8664, true);
            bytes[12] ^= 1;
            bytes
        }),
    ] {
        assert_eq!(inspected(bytes).unwrap(), None, "{name}");
    }
}

#[test]
fn an_empty_string_table_may_have_the_size_zero() {
    let sections = [code_section(b".text", &[0xc3], &[])];
    let mut bytes = coff_object(0x14c, false, &sections, &[external_symbol(b"f", 1, 0)]);
    let end = bytes.len();
    assert_eq!(bytes[end - 4..], [4, 0, 0, 0]);
    bytes[end - 4] = 0;
    let image = inspected(bytes).unwrap().unwrap();
    assert!(image.records.iter().all(|r| r.name != "COFF.StringTable"));
    assert!(image.coff_object().unwrap().has_symbols());
}

#[test]
fn a_damaged_bigobj_header_names_the_problem() {
    let bytes = object(0x8664, true);
    let length = bytes.len() as u32;
    for (at, value, problem) in [
        (44, 0x1000, "the COFF section table extends past the file"),
        (48, 60, "the COFF symbol table overlaps the headers"),
        (48, length, "the COFF symbol table extends past the file"),
        (52, u32::MAX, "the COFF symbol table extends past the file"),
    ] {
        let mut bytes = bytes.clone();
        put(&mut bytes, at, value);
        let error = inspected(bytes.clone()).unwrap_err().to_string();
        assert!(error.contains(problem), "{error}");
        // The bytes stay readable.
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.refresh_analysis();
        assert!(editor.executable().is_none());
        assert_eq!(editor.document_mut().len(), u64::from(length));
    }
}

#[test]
fn a_damaged_section_keeps_the_others() {
    for big in [false, true] {
        let mut bytes = object(0x8664, big);
        let table = if big { 56 } else { 20 };
        put(&mut bytes, table + 16, 0x7fff_ffff);
        put(&mut bytes, table + 24, 0x7fff_ffff);
        let image = inspected(bytes).unwrap().unwrap();
        assert_eq!(image.coff_section_bytes(0), None);
        assert!(image.coff_section_bytes(1).is_some());
        let section = record(&image, "Section[0] .text$mn");
        assert_eq!(
            (section.status, section.target, section.detail.as_str()),
            (
                StructureStatus::Unsupported,
                None,
                "the section extends past the file"
            )
        );
        let relocations = record(&image, "Section[0] relocations");
        assert_eq!(relocations.detail, "the relocations extend past the file");
        assert_eq!(image.coff_object().unwrap().relocations[0], None);
    }
}

#[test]
fn the_first_relocation_can_hold_their_number() {
    let entries = vec![(0x1_0001, 0, 0), (1, 0, 4), (2, 0, 4)];
    let sections = [CoffSection {
        name: b".text",
        data: &[0xe8, 0, 0, 0, 0, 0xc3],
        size: 6,
        flags: CODE | 0x0100_0000,
        relocations: &entries,
    }];
    let bytes = coff_object(0x8664, false, &sections, &[external_symbol(b"f", 1, 0)]);
    let table = |count: u32| {
        let mut bytes = bytes.clone();
        bytes[20 + 32..20 + 34].copy_from_slice(&0xffff_u16.to_le_bytes());
        put(&mut bytes, 60 + 6, count);
        let image = inspected(bytes).unwrap().unwrap();
        let range = image.coff_object().unwrap().relocations[0];
        let detail = record(&image, "Section[0] relocations").detail.clone();
        (range.map(|range| (range.offset.get(), range.len)), detail)
    };
    assert_eq!(table(3), (Some((76, 20)), "2 entries".into()));
    assert_eq!(table(0), (None, "the relocation count is zero".into()));
    assert_eq!(
        table(0x1_0001),
        (None, "the relocations extend past the file".into())
    );
}

#[test]
fn a_section_name_in_the_string_table_has_two_forms() {
    let bytes = object(0x14c, false);
    let name = |stored: &[u8; 8]| {
        let mut bytes = bytes.clone();
        bytes[60..68].copy_from_slice(stored);
        let image = inspected(bytes).unwrap().unwrap();
        image.pe_sections()[1].name.clone()
    };
    let long = std::str::from_utf8(LONG_NAME).unwrap();
    assert_eq!(name(b"/4\0\0\0\0\0\0"), long);
    assert_eq!(name(b"/0000004"), long);
    assert_eq!(name(b"//AAAAAE"), long);
    assert_eq!(name(b"//AAAAAF"), long[1..]);
    for stored in [
        b"/3\0\0\0\0\0\0",
        b"/9999999",
        b"//AAAA=E",
        b"/4x\0\0\0\0\0",
        b"/\0\0\0\0\0\0\0",
    ] {
        let end = stored.iter().position(|&byte| byte == 0).unwrap_or(8);
        assert_eq!(name(stored).as_bytes(), &stored[..end]);
    }
}

#[test]
fn a_long_section_table_lists_its_first_part() {
    let sections = vec![data(b".rdata", &[7]); 5000];
    let bytes = coff_object(
        0x8664,
        true,
        &sections,
        &[external_symbol(b"last", 5000, 0)],
    );
    let image = inspected(bytes.clone()).unwrap().unwrap();
    assert_eq!(image.pe_sections().len(), MAX_FORMAT_ENTRIES - 1);
    assert_eq!(
        image.notes[0],
        "The section table has 5000 entries. The first 4095 are listed."
    );
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.refresh_symbols();
    let symbol = &editor.symbols().unwrap().entries[0];
    assert_eq!(symbol.target, SymbolTarget::Unavailable);
    assert!(symbol.detail.ends_with("the section is not listed"));
}

/// The fuzzer found that a small header can declare this many symbols.
#[test]
fn the_symbol_table_ends_at_the_limit_of_the_program() {
    use crate::symbols::{MAX_SYMBOLS, inspect as symbols};

    let table = |count: usize| {
        let mut bytes = coff_object(0x8664, true, &[code_section(b".text", &[0xc3], &[])], &[]);
        let start = bytes.len();
        put(&mut bytes, 48, start as u32);
        put(&mut bytes, 52, count as u32);
        // Empty names, and an empty string table behind them.
        bytes.resize(start + count * 20 + 4, 0);
        let mut document = Document::new(MemorySource::new(bytes));
        let image = inspect(&mut document, None).unwrap().unwrap();
        symbols(&mut document, &image)
    };
    let full = table(MAX_SYMBOLS).unwrap();
    assert_eq!(full.entries.len(), MAX_SYMBOLS);
    assert_eq!(full.entries[MAX_SYMBOLS - 1].name, "<COFF symbol 524287>");
    let refused = table(MAX_SYMBOLS + 1).unwrap();
    assert!(refused.entries.is_empty());
    assert!(
        refused
            .notes
            .iter()
            .any(|note| note.contains("symbol table entries") && note.contains("524288")),
        "{:?}",
        refused.notes
    );
}

#[test]
fn a_cut_or_changed_object_is_read_without_a_panic() {
    for big in [false, true] {
        let bytes = object(0x8664, big);
        for length in 0..bytes.len() {
            let _ = inspected(bytes[..length].to_vec());
        }
        for at in 0..bytes.len() {
            for value in [0, 0x7f, 0xff] {
                let mut bytes = bytes.clone();
                bytes[at] = value;
                let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
                editor.refresh_symbols();
                editor
                    .dispatch(Command::SetMode(crate::ViewMode::Code))
                    .unwrap();
                editor
                    .dispatch(Command::Goto(FileOffset::new(first_section(big, 3))))
                    .unwrap();
                // A file that stays raw has no decoder.
                let _ = editor.code_rows(8);
            }
        }
    }
}
