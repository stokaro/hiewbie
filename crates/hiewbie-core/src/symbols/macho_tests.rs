//! Generated integer-field fixtures only; no executable samples are imported.

use crate::formats::macho::dyld::{
    LC_DYLD_CHAINED_FIXUPS, LC_DYLD_EXPORTS_TRIE, LC_DYLD_INFO_ONLY,
};

use super::*;
use crate::formats::Endian;
use crate::instructions::DecodeMode;
use crate::{Command, Document, Editor, FileOffset, MemorySource, formats};

fn put16(bytes: &mut [u8], at: usize, value: u16, endian: Endian) {
    bytes[at..at + 2].copy_from_slice(&match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    });
}

fn put32(bytes: &mut [u8], at: usize, value: u32, endian: Endian) {
    bytes[at..at + 4].copy_from_slice(&match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    });
}

fn put64(bytes: &mut [u8], at: usize, value: u64, endian: Endian) {
    bytes[at..at + 8].copy_from_slice(&match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    });
}

fn aligned(value: usize, alignment: usize) -> usize {
    value.div_ceil(alignment) * alignment
}

struct Fixture {
    bytes: Vec<u8>,
    endian: Endian,
    width: usize,
    sections: Vec<usize>,
    addresses: Vec<u64>,
    symtab: usize,
    symbols: usize,
    strings: usize,
    dylibs: Vec<usize>,
    extra: Vec<usize>,
}

impl Fixture {
    fn value(&mut self, index: usize, value: u64) {
        if self.width == 16 {
            put64(
                &mut self.bytes,
                self.symbols + index * self.width + 8,
                value,
                self.endian,
            );
        } else {
            put32(
                &mut self.bytes,
                self.symbols + index * self.width + 8,
                value as u32,
                self.endian,
            );
        }
    }
}

fn command(kind: u32, size: usize, endian: Endian) -> Vec<u8> {
    let mut bytes = vec![0; size];
    put32(&mut bytes, 0, kind, endian);
    put32(&mut bytes, 4, size as u32, endian);
    bytes
}

fn fixture(bits: u8, endian: Endian) -> Fixture {
    fixture_with(
        bits,
        endian,
        &[(LC_LOAD_DYLIB, "/usr/lib/libDemo.dylib".into())],
        &[],
    )
}

fn fixture_with(
    bits: u8,
    endian: Endian,
    libraries: &[(u32, String)],
    extra: &[Vec<u8>],
) -> Fixture {
    let wide = bits == 64;
    let (header, segment_size, section_size, width) = if wide {
        (32, 72, 80, 16)
    } else {
        (28, 56, 68, 12)
    };
    let section_kinds = [0, 0x11, 0x13, 0x12, 1];
    let segment = header;
    let symtab = segment + segment_size + section_size * section_kinds.len();
    let mut commands = vec![
        command(
            if wide { LC_SEGMENT_64 } else { LC_SEGMENT },
            symtab - segment,
            endian,
        ),
        command(LC_SYMTAB, 24, endian),
    ];
    let mut dylibs = Vec::new();
    let mut next = symtab + 24;
    for (kind, name) in libraries {
        let size = aligned(24 + name.len() + 1, if wide { 8 } else { 4 });
        let mut bytes = command(*kind, size, endian);
        put32(&mut bytes, 8, 24, endian);
        bytes[24..24 + name.len()].copy_from_slice(name.as_bytes());
        dylibs.push(next);
        next += size;
        commands.push(bytes);
    }
    let mut extra_positions = Vec::new();
    for bytes in extra {
        extra_positions.push(next);
        next += bytes.len();
        commands.push(bytes.clone());
    }
    let data = aligned(next, 256);
    let symbols = aligned(data + 3 * 64, 256);
    let names = [
        "_entry",
        "_private",
        "_local",
        "_puts",
        "_absolute",
        "_common",
        "_alias",
        "_tls",
        "_tlv",
        "_tls_zero",
        "_bss",
        "_debug",
        "",
        "_prebound",
        "_end",
        "_dynamic",
        "_self",
        "_unknown",
    ];
    let strings = symbols + names.len() * width;
    let mut text = vec![0];
    let mut indices = Vec::new();
    for name in names {
        if name.is_empty() {
            indices.push(0);
        } else {
            indices.push(text.len() as u32);
            text.extend_from_slice(name.as_bytes());
            text.push(0);
        }
    }
    let file_size = aligned(strings + text.len(), 256);
    let mut bytes = vec![0; file_size];
    let mut at = header;
    for command in &commands {
        bytes[at..at + command.len()].copy_from_slice(command);
        at += command.len();
    }
    put32(
        &mut bytes,
        0,
        if wide { 0xfeed_facf } else { 0xfeed_face },
        endian,
    );
    put32(&mut bytes, 4, if wide { 0x0100_000c } else { 12 }, endian);
    put32(&mut bytes, 12, 2, endian);
    put32(&mut bytes, 16, commands.len() as u32, endian);
    put32(&mut bytes, 20, (next - header) as u32, endian);
    put32(&mut bytes, 24, 0x80, endian);
    bytes[segment + 8..segment + 14].copy_from_slice(b"__TEXT");
    if wide {
        put64(&mut bytes, segment + 24, 0x1000, endian);
        put64(&mut bytes, segment + 32, file_size as u64 + 0x100, endian);
        put64(&mut bytes, segment + 48, file_size as u64, endian);
        put32(&mut bytes, segment + 56, 7, endian);
        put32(&mut bytes, segment + 60, 5, endian);
        put32(&mut bytes, segment + 64, section_kinds.len() as u32, endian);
    } else {
        put32(&mut bytes, segment + 24, 0x1000, endian);
        put32(&mut bytes, segment + 28, file_size as u32 + 0x100, endian);
        put32(&mut bytes, segment + 36, file_size as u32, endian);
        put32(&mut bytes, segment + 40, 7, endian);
        put32(&mut bytes, segment + 44, 5, endian);
        put32(&mut bytes, segment + 48, section_kinds.len() as u32, endian);
    }
    let mut sections = Vec::new();
    let mut addresses = Vec::new();
    for (index, kind) in section_kinds.into_iter().enumerate() {
        let at = segment + segment_size + index * section_size;
        let zero = matches!(kind, 1 | 0x12);
        let offset = if zero { 0 } else { data + index * 64 };
        let address = 0x1000
            + if zero {
                file_size + (index - 3) * 64
            } else {
                offset
            } as u64;
        bytes[at..at + 6].copy_from_slice(b"__test");
        bytes[at + 16..at + 22].copy_from_slice(b"__TEXT");
        if wide {
            put64(&mut bytes, at + 32, address, endian);
            put64(&mut bytes, at + 40, 32, endian);
            put32(&mut bytes, at + 48, offset as u32, endian);
            put32(&mut bytes, at + 64, kind, endian);
        } else {
            put32(&mut bytes, at + 32, address as u32, endian);
            put32(&mut bytes, at + 36, 32, endian);
            put32(&mut bytes, at + 40, offset as u32, endian);
            put32(&mut bytes, at + 56, kind, endian);
        }
        sections.push(at);
        addresses.push(address);
    }
    put32(&mut bytes, symtab + 8, symbols as u32, endian);
    put32(&mut bytes, symtab + 12, names.len() as u32, endian);
    put32(&mut bytes, symtab + 16, strings as u32, endian);
    put32(&mut bytes, symtab + 20, text.len() as u32, endian);
    bytes[strings..strings + text.len()].copy_from_slice(&text);
    let entries = [
        (N_SECT | N_EXT, 1, 0, addresses[0] + 4),
        (N_SECT | N_EXT | N_PEXT, 1, 0, addresses[0] + 8),
        (N_SECT, 1, 0, addresses[0] + 12),
        (N_UNDF | N_EXT, 0, 0x140, 0),
        (N_ABS | N_EXT, 0, 0, 0x1234),
        (N_UNDF | N_EXT, 0, 0xf00, 0x20),
        (N_INDR | N_EXT, 0, 0, u64::from(indices[0])),
        (N_SECT | N_EXT, 2, 0, addresses[1] + 4),
        (N_SECT | N_EXT, 3, 0, addresses[2] + 4),
        (N_SECT | N_EXT, 4, 0, addresses[3] + 4),
        (N_SECT | N_EXT, 5, 0, addresses[4] + 4),
        (0x24, 255, 0, u64::from(u32::MAX)),
        (N_SECT | N_EXT, 1, 0, addresses[0]),
        (N_PBUD | N_EXT, 0, 0xff00, 0xaaaa),
        (N_SECT | N_EXT, 1, 0, addresses[0] + 32),
        (N_UNDF | N_EXT, 0, 0xfe00, 0),
        (N_UNDF | N_EXT, 0, 0, 0),
        (0x4 | N_EXT, 0, 0, 0x9876),
    ];
    for (index, (flags, section, description, value)) in entries.into_iter().enumerate() {
        let at = symbols + index * width;
        put32(&mut bytes, at, indices[index], endian);
        bytes[at + 4] = flags;
        bytes[at + 5] = section;
        put16(&mut bytes, at + 6, description, endian);
        if wide {
            put64(&mut bytes, at + 8, value, endian);
        } else {
            put32(&mut bytes, at + 8, value as u32, endian);
        }
    }
    Fixture {
        bytes,
        endian,
        width,
        sections,
        addresses,
        symtab,
        symbols,
        strings,
        dylibs,
        extra: extra_positions,
    }
}

fn inspect(bytes: Vec<u8>) -> Result<(Executable, SymbolTable), FormatError> {
    let mut document = Document::new(MemorySource::new(bytes));
    let image = formats::inspect(&mut document, None)?.expect("generated Mach-O header");
    let symbols = crate::symbols::inspect(&mut document, &image)?;
    Ok((image, symbols))
}

fn named<'a>(table: &'a SymbolTable, name: &str) -> &'a Symbol {
    table
        .entries
        .iter()
        .find(|symbol| symbol.name == name)
        .expect("fixture symbol")
}

#[test]
fn nlist_widths_and_byte_orders_preserve_names_kinds_records_and_targets() {
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            let fixture = fixture(bits, endian);
            let at = fixture.symbols;
            let address = fixture.addresses[0] + 4;
            let (image, table) = inspect(fixture.bytes).unwrap();
            assert_eq!(table.entries.len(), 16);
            let export = named(&table, "_entry");
            assert_eq!(export.kind, SymbolKind::Export);
            assert_eq!(export.record.offset.get(), at as u64);
            assert_eq!(export.record.len, u64::from(bits / 8) + 8);
            assert_eq!(
                export.target,
                SymbolTarget::Virtual(VirtualAddress::new(address))
            );
            assert_eq!(
                export.target.file_offset(&image),
                Ok(FileOffset::new(address - 0x1000))
            );
            assert_eq!(named(&table, "_private").kind, SymbolKind::Defined);
            assert!(
                named(&table, "_private")
                    .detail
                    .contains("private external")
            );
            assert_eq!(named(&table, "_local").kind, SymbolKind::Defined);
            let import = named(&table, "_puts");
            assert_eq!(import.kind, SymbolKind::Import);
            assert_eq!(import.library.as_deref(), Some("/usr/lib/libDemo.dylib"));
            assert_eq!(import.ordinal, Some(1));
            assert!(import.detail.contains("weak reference"));
            assert_eq!(
                named(&table, "_prebound").library.as_deref(),
                Some("<main executable>")
            );
            assert_eq!(
                named(&table, "_dynamic").library.as_deref(),
                Some("<dynamic lookup>")
            );
            assert_eq!(named(&table, "_self").library.as_deref(), Some("<self>"));
            assert!(table.notes.iter().any(|note| note.contains("STABS")));
            assert!(table.notes.iter().any(|note| note.contains("Unnamed")));
        }
    }
}

#[test]
fn unresolved_values_never_become_navigation_addresses() {
    let (image, table) = inspect(fixture(64, Endian::Little).bytes).unwrap();
    for name in [
        "_puts",
        "_absolute",
        "_common",
        "_alias",
        "_tls",
        "_tlv",
        "_tls_zero",
        "_bss",
        "_prebound",
        "_end",
        "_unknown",
    ] {
        let symbol = named(&table, name);
        assert_eq!(symbol.target, SymbolTarget::Unavailable, "{name}");
        assert!(symbol.target.file_offset(&image).is_err(), "{name}");
    }
    let common = named(&table, "_common");
    assert_eq!(common.kind, SymbolKind::Defined);
    assert_eq!(common.size, Some(32));
    assert_eq!(common.library, None);
    assert_eq!(common.ordinal, None);
    assert!(common.detail.contains("alignment 2^15"));
    assert!(named(&table, "_alias").detail.contains("_entry"));
    assert_eq!(named(&table, "_absolute").kind, SymbolKind::Export);
}

#[test]
fn library_ordinals_include_all_dependency_commands_and_old_ordinal_254() {
    let kinds = [
        LC_LOAD_DYLIB,
        LC_LOAD_WEAK_DYLIB,
        LC_REEXPORT_DYLIB,
        LC_LAZY_LOAD_DYLIB,
        LC_LOAD_UPWARD_DYLIB,
    ];
    let libraries = (0..254)
        .map(|index| (kinds[index % kinds.len()], format!("lib{index}.dylib")))
        .collect::<Vec<_>>();
    let mut fixture = fixture_with(64, Endian::Little, &libraries, &[]);
    put16(
        &mut fixture.bytes,
        fixture.symbols + 3 * fixture.width + 6,
        0x0500,
        Endian::Little,
    );
    let (_, table) = inspect(fixture.bytes).unwrap();
    assert_eq!(
        named(&table, "_puts").library.as_deref(),
        Some("lib4.dylib")
    );
    assert_eq!(
        named(&table, "_dynamic").library.as_deref(),
        Some("lib253.dylib")
    );
}

#[test]
fn flat_namespace_does_not_interpret_descriptor_as_library_ordinal() {
    let mut fixture = fixture(32, Endian::Big);
    put32(&mut fixture.bytes, 24, 0, Endian::Big);
    put16(
        &mut fixture.bytes,
        fixture.symbols + 3 * fixture.width + 6,
        0xfa00,
        Endian::Big,
    );
    let (_, table) = inspect(fixture.bytes).unwrap();
    let import = named(&table, "_puts");
    assert_eq!(import.library, None);
    assert_eq!(import.ordinal, None);
    assert!(import.detail.contains("flat namespace"));
}

#[test]
fn thumb_mode_is_marked_only_for_aligned_arm_definitions() {
    for bits in [32, 64] {
        let mut fixture = fixture(bits, Endian::Little);
        put16(&mut fixture.bytes, fixture.symbols + 6, 0x8, Endian::Little);
        let address = fixture.addresses[0] + 4;
        let (_, table) = inspect(fixture.bytes).unwrap();
        let expected = if bits == 32 {
            SymbolTarget::Thumb(VirtualAddress::new(address))
        } else {
            SymbolTarget::Virtual(VirtualAddress::new(address))
        };
        assert_eq!(named(&table, "_entry").target, expected);
    }
    let mut fixture = fixture(32, Endian::Little);
    put16(&mut fixture.bytes, fixture.symbols + 6, 0x8, Endian::Little);
    fixture.value(0, fixture.addresses[0] + 5);
    let (_, table) = inspect(fixture.bytes).unwrap();
    assert_eq!(named(&table, "_entry").target, SymbolTarget::Unavailable);
}

#[test]
fn zero_length_loader_payloads_do_not_create_symbol_rows() {
    let endian = Endian::Little;
    let commands = [
        command(LC_DYLD_INFO_ONLY, 48, endian),
        command(LC_DYLD_EXPORTS_TRIE, 16, endian),
        command(LC_DYLD_CHAINED_FIXUPS, 16, endian),
        command(LC_DYSYMTAB, 80, endian),
    ];
    let mut fixture = fixture_with(64, endian, &[], &commands);
    // A UUID-shaped unknown-to-this-reader command replaces LC_SYMTAB.
    put32(&mut fixture.bytes, fixture.symtab, 0x1b, endian);
    let (_, table) = inspect(fixture.bytes).unwrap();
    assert!(table.entries.is_empty());
    assert!(
        table
            .notes
            .iter()
            .any(|note| note.contains("No Mach-O LC_SYMTAB"))
    );
}

#[test]
fn one_damaged_nlist_entry_keeps_the_other_symbols() {
    for bits in [32, 64] {
        let mut large = fixture(bits, Endian::Big);
        put32(
            &mut large.bytes,
            large.symtab + 12,
            super::super::MAX_SYMBOLS as u32 + 1,
            Endian::Big,
        );
        assert!(inspect(large.bytes).is_err());
        let (_, intact) = inspect(fixture(bits, Endian::Big).bytes).unwrap();
        // The name, the row of the damaged symbol, and what its details say.
        for (mutation, name, detail) in [
            (0, "nstrx_FFFFFFFF", "name unavailable"),
            (1, "_entry", "section ordinal is invalid"),
            (2, "_entry", "section ordinal is invalid"),
            (3, "_puts", "two-level library ordinal"),
            (4, "_entry", "outside its declared section"),
            (5, "_alias", "its name is unavailable"),
        ] {
            let mut fixture = fixture(bits, Endian::Big);
            match mutation {
                0 => put32(&mut fixture.bytes, fixture.symbols, u32::MAX, Endian::Big),
                1 => fixture.bytes[fixture.symbols + 5] = 0,
                2 => fixture.bytes[fixture.symbols + 5] = 6,
                3 => fixture.bytes[fixture.symbols + 3 * fixture.width + 5] = 1,
                4 => fixture.value(0, fixture.addresses[0] + 33),
                _ => fixture.value(6, u64::from(u32::MAX)),
            }
            let (_, table) = inspect(fixture.bytes).unwrap();
            assert_eq!(table.entries.len(), intact.entries.len());
            let damaged = named(&table, name);
            assert!(damaged.detail.contains(detail), "{}", damaged.detail);
            if matches!(mutation, 1 | 2 | 4) {
                assert_eq!(damaged.target, SymbolTarget::Unavailable);
            } else if mutation == 0 {
                // Only the name is lost.
                assert_eq!(damaged.target, named(&intact, "_entry").target);
            }
            for (row, expected) in table.entries.iter().zip(&intact.entries) {
                if row.name != name {
                    assert_eq!((&row.name, row.target), (&expected.name, expected.target));
                }
            }
        }

        // A string table that ends early costs the names behind its end.
        let mut fixture = fixture(bits, Endian::Big);
        put32(&mut fixture.bytes, fixture.symtab + 20, 3, Endian::Big);
        let (_, table) = inspect(fixture.bytes).unwrap();
        assert_eq!(table.entries.len(), intact.entries.len());
        assert!(
            table
                .macho_rows()
                .iter()
                .filter(|row| !row.name.is_empty())
                .all(|row| row.name.starts_with("nstrx_"))
        );
    }
}

#[test]
fn malformed_section_extents_library_names_and_ordinals_fail() {
    for mutation in 0..6 {
        let mut fixture = fixture(64, Endian::Little);
        match mutation {
            0 => put64(
                &mut fixture.bytes,
                fixture.sections[0] + 32,
                u64::MAX,
                Endian::Little,
            ),
            1 => put64(
                &mut fixture.bytes,
                fixture.sections[0] + 40,
                u64::MAX,
                Endian::Little,
            ),
            2 => put32(
                &mut fixture.bytes,
                fixture.sections[0] + 48,
                1,
                Endian::Little,
            ),
            3 => put32(&mut fixture.bytes, fixture.dylibs[0] + 8, 8, Endian::Little),
            4 => {
                let at = fixture.dylibs[0];
                let size = u32_at(&fixture.bytes, at + 4, Endian::Little) as usize;
                fixture.bytes[at + 24..at + size].fill(b'x');
            }
            5 => put16(
                &mut fixture.bytes,
                fixture.symbols + 3 * fixture.width + 6,
                0x0200,
                Endian::Little,
            ),
            _ => unreachable!(),
        }
        // A section's file offset that disagrees with its VA remains visible as
        // an unresolved definition; it cannot silently point into the header.
        if mutation == 5 {
            // Only the library of that import is unknown.
            let (_, table) = inspect(fixture.bytes).unwrap();
            let import = named(&table, "_puts");
            assert_eq!(import.library, None);
            assert!(import.detail.contains("outside the dylib list"));
            assert_ne!(named(&table, "_entry").target, SymbolTarget::Unavailable);
        } else if mutation == 2 {
            let (_, table) = inspect(fixture.bytes).unwrap();
            assert_eq!(named(&table, "_entry").target, SymbolTarget::Unavailable);
        } else {
            assert!(inspect(fixture.bytes).is_err(), "mutation={mutation}");
        }
    }
}

#[test]
fn a_symbol_name_beyond_the_limit_is_cut() {
    let mut fixture = fixture(64, Endian::Little);
    let offset = fixture.bytes.len();
    fixture.bytes.push(0);
    fixture.bytes.extend(std::iter::repeat_n(
        b'x',
        super::super::MAX_SYMBOL_NAME_BYTES + 1,
    ));
    fixture.bytes.push(0);
    put32(&mut fixture.bytes, fixture.symtab + 12, 1, Endian::Little);
    put32(
        &mut fixture.bytes,
        fixture.symtab + 16,
        offset as u32,
        Endian::Little,
    );
    put32(
        &mut fixture.bytes,
        fixture.symtab + 20,
        (super::super::MAX_SYMBOL_NAME_BYTES + 3) as u32,
        Endian::Little,
    );
    let (_, table) = inspect(fixture.bytes).unwrap();
    let name = &table.entries[0].name;
    assert_eq!(name.len(), super::super::MAX_SYMBOL_NAME_BYTES);
    assert!(name.ends_with("xx..."));
}

#[test]
fn duplicate_symtab_fails_and_out_of_slice_linkedit_ranges_are_noted() {
    let endian = Endian::Little;
    let fixture = fixture_with(64, endian, &[], &[command(LC_SYMTAB, 24, endian)]);
    assert!(inspect(fixture.bytes).is_err());
    for kind in [LC_DYLD_EXPORTS_TRIE, LC_DYLD_CHAINED_FIXUPS] {
        let mut fixture = fixture_with(64, endian, &[], &[command(kind, 16, endian)]);
        put32(&mut fixture.bytes, fixture.extra[0] + 8, u32::MAX, endian);
        put32(&mut fixture.bytes, fixture.extra[0] + 12, 1, endian);
        let (_, table) = inspect(fixture.bytes).unwrap();
        assert_ne!(named(&table, "_entry").target, SymbolTarget::Unavailable);
        assert!(
            table
                .notes
                .iter()
                .any(|note| note.contains("outside the selected file slice")),
            "{:?}",
            table.notes
        );
    }
}

fn fat_fixture(first: &Fixture, second: &Fixture) -> Vec<u8> {
    let mut bytes = vec![0; 0x4000 + second.bytes.len()];
    put32(&mut bytes, 0, 0xcafe_babe, Endian::Big);
    put32(&mut bytes, 4, 2, Endian::Big);
    for (index, (offset, fixture)) in [(0x1000, first), (0x4000, second)].into_iter().enumerate() {
        let at = 8 + index * 20;
        let cpu = u32_at(&fixture.bytes, 4, fixture.endian);
        put32(&mut bytes, at, cpu, Endian::Big);
        put32(&mut bytes, at + 8, offset as u32, Endian::Big);
        put32(&mut bytes, at + 12, fixture.bytes.len() as u32, Endian::Big);
        put32(&mut bytes, at + 16, 12, Endian::Big);
        bytes[offset..offset + fixture.bytes.len()].copy_from_slice(&fixture.bytes);
    }
    bytes
}

#[test]
fn selected_fat_slice_controls_byte_order_and_global_record_offsets() {
    let first = fixture(64, Endian::Little);
    let second = fixture(32, Endian::Big);
    let second_record = second.symbols as u64;
    let second_target = second.addresses[0] + 4 - 0x1000;
    let mut document = Document::new(MemorySource::new(fat_fixture(&first, &second)));
    let image = formats::inspect(&mut document, Some(1)).unwrap().unwrap();
    let table = crate::symbols::inspect(&mut document, &image).unwrap();
    assert_eq!(image.bitness, 32);
    assert_eq!(image.endian, Endian::Big);
    let symbol = named(&table, "_entry");
    assert_eq!(symbol.record.offset.get(), 0x4000 + second_record);
    assert_eq!(
        symbol.target.file_offset(&image),
        Ok(FileOffset::new(0x4000 + second_target))
    );
    assert_eq!(table.slice, image.slice);
}

#[test]
fn editor_slice_selection_invalidates_symbols_without_changing_document_generation() {
    let mut first = fixture(32, Endian::Little);
    let mut second = fixture(64, Endian::Big);
    first.bytes[first.strings + 1] = b'A';
    second.bytes[second.strings + 1] = b'B';
    put16(&mut first.bytes, first.symbols + 6, 0x8, first.endian);
    let mut editor = Editor::new(
        Document::new(MemorySource::new(fat_fixture(&first, &second))),
        false,
    );
    let generation = editor.document().generation();
    editor.refresh_symbols();
    let table = editor.symbols().unwrap();
    assert_eq!(table.entries.len(), 16);
    assert_eq!(table.slice.offset.get(), 0x1000);
    assert_eq!(table.generation, generation);
    assert_eq!(
        named(table, "Aentry").record.offset.get(),
        0x1000 + first.symbols as u64
    );
    assert!(
        table
            .entries
            .iter()
            .all(|symbol| table.slice.contains(symbol.record.offset))
    );
    assert!(!table.entries.iter().any(|symbol| symbol.name == "Bentry"));
    let thumb_index = table
        .entries
        .iter()
        .position(|symbol| symbol.name == "Aentry")
        .unwrap();
    editor.dispatch(Command::GotoSymbol(thumb_index)).unwrap();
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));

    editor.dispatch(Command::SelectSlice(1)).unwrap();
    assert_eq!(editor.document().generation(), generation);
    assert!(editor.symbols().is_none());
    assert_eq!(editor.executable().unwrap().selected_slice, Some(1));
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Aarch64));
    editor.refresh_symbols();
    let table = editor.symbols().unwrap();
    assert_eq!(table.entries.len(), 16);
    assert_eq!(table.slice.offset.get(), 0x4000);
    assert_eq!(table.generation, generation);
    assert_eq!(
        named(table, "Bentry").record.offset.get(),
        0x4000 + second.symbols as u64
    );
    assert!(
        table
            .entries
            .iter()
            .all(|symbol| table.slice.contains(symbol.record.offset))
    );
    assert!(!table.entries.iter().any(|symbol| symbol.name == "Aentry"));

    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
        .unwrap();
    editor.dispatch(Command::SelectSlice(0)).unwrap();
    assert_eq!(editor.document().generation(), generation);
    assert!(editor.symbols().is_none());
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_64));
}

#[test]
fn stripped_and_truncated_symbol_tables_keep_raw_bytes_unchanged() {
    let mut stripped = fixture(64, Endian::Little);
    put32(&mut stripped.bytes, stripped.symtab + 12, 0, Endian::Little);
    let (_, table) = inspect(stripped.bytes).unwrap();
    assert!(table.entries.is_empty());
    assert!(table.notes.iter().any(|note| note.contains("nlist")));

    let mut fixture = fixture(64, Endian::Little);
    let length = fixture.bytes.len();
    put32(
        &mut fixture.bytes,
        fixture.symtab + 8,
        length as u32 - 1,
        Endian::Little,
    );
    let mut document = Document::new(MemorySource::new(fixture.bytes.clone()));
    let image = formats::inspect(&mut document, None).unwrap().unwrap();
    assert!(crate::symbols::inspect(&mut document, &image).is_err());
    assert_eq!(document.source().as_slice(), fixture.bytes);
    assert_eq!(document.generation(), 0);
}

#[test]
fn relocatable_symbols_use_section_bytes_when_image_mapping_differs() {
    let mut fixture = fixture(64, Endian::Little);
    put32(&mut fixture.bytes, 12, 1, Endian::Little);
    let section_file = u32_at(&fixture.bytes, fixture.sections[0] + 48, Endian::Little);
    put32(
        &mut fixture.bytes,
        fixture.sections[0] + 48,
        section_file + 4,
        Endian::Little,
    );
    let (_, table) = inspect(fixture.bytes).unwrap();
    assert_eq!(
        named(&table, "_entry").target,
        SymbolTarget::File(FileOffset::new(u64::from(section_file) + 8))
    );
}

#[test]
fn relocatable_thumb_definition_follows_declared_section_and_seeds_it_context() {
    let endian = Endian::Little;
    let mut fixture = fixture(32, endian);
    put32(&mut fixture.bytes, 12, 1, endian);
    put16(&mut fixture.bytes, fixture.symbols + 6, 8, endian);
    let section_field = fixture.sections[0] + 40;
    let section_file = u32_at(&fixture.bytes, section_field, endian) + 4;
    put32(&mut fixture.bytes, section_field, section_file, endian);
    let start = section_file as usize + 4;
    // movs r0, #1; it ne; movne r1, #2
    fixture.bytes[start..start + 6].copy_from_slice(&[0x01, 0x20, 0x18, 0xbf, 0x02, 0x21]);
    let mut editor = Editor::new(Document::new(MemorySource::new(fixture.bytes)), false);
    editor.refresh_symbols();
    let symbol_index = editor
        .symbols()
        .unwrap()
        .entries
        .iter()
        .position(|entry| entry.name == "_entry")
        .unwrap();

    assert_eq!(
        editor.symbols().unwrap().entries[symbol_index].target,
        SymbolTarget::ThumbFile(FileOffset::new(start as u64))
    );
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Code))
        .unwrap();
    editor.dispatch(Command::GotoSymbol(symbol_index)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(start as u64));
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
    let rows = editor.code_rows(3).unwrap();
    assert!(!rows[0].thumb_it_unknown);
    assert!(rows[0].instruction.text.starts_with("movs r0,"));
    assert!(rows[2].instruction.text.starts_with("movne r1,"));
    assert_eq!(rows[2].offset, FileOffset::new(start as u64 + 4));
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0));
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
}

#[test]
fn section_zero_fill_and_resolvers_never_borrow_unrelated_mapped_bytes() {
    let mut fixture = fixture(64, Endian::Little);
    put64(
        &mut fixture.bytes,
        fixture.sections[4] + 32,
        fixture.addresses[0],
        Endian::Little,
    );
    fixture.value(10, fixture.addresses[0] + 4);
    put32(&mut fixture.bytes, 12, 1, Endian::Little);
    put16(
        &mut fixture.bytes,
        fixture.symbols + 6,
        0x100,
        Endian::Little,
    );
    let (image, table) = inspect(fixture.bytes).unwrap();
    // Link-time sections now supply the object mapping. Overlapping BSS and
    // text coordinates are ambiguous; neither can borrow the other's bytes.
    assert_eq!(
        image.va_to_file(VirtualAddress::new(fixture.addresses[0] + 4)),
        Err(crate::formats::AddressError::Ambiguous)
    );
    assert_eq!(named(&table, "_bss").target, SymbolTarget::Unavailable);
    assert_eq!(named(&table, "_entry").target, SymbolTarget::Unavailable);
}

#[test]
fn invalid_utf8_names_are_lossy_text_without_changing_underlying_bytes() {
    let mut fixture = fixture(32, Endian::Big);
    fixture.bytes[fixture.strings + 1] = 0xff;
    let original = fixture.bytes.clone();
    let mut document = Document::new(MemorySource::new(fixture.bytes));
    let image = formats::inspect(&mut document, None).unwrap().unwrap();
    let table = crate::symbols::inspect(&mut document, &image).unwrap();
    assert_eq!(table.entries[0].name, "\u{fffd}entry");
    assert_eq!(document.source().as_slice(), original);
}

struct Sparse {
    prefix: Vec<u8>,
    member: Vec<u8>,
    member_offset: u64,
    bytes_read: usize,
}
impl ByteSource for Sparse {
    fn len(&self) -> u64 {
        self.member_offset + self.member.len() as u64
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
        let start = offset.get();
        let length = self.len().saturating_sub(start).min(out.len() as u64) as usize;
        out[..length].fill(0);
        for (base, bytes) in [(0, &self.prefix), (self.member_offset, &self.member)] {
            let low = start.max(base);
            let high = (start + length as u64).min(base + bytes.len() as u64);
            if low < high {
                out[(low - start) as usize..(high - start) as usize]
                    .copy_from_slice(&bytes[(low - base) as usize..(high - base) as usize]);
            }
        }
        self.bytes_read += length;
        Ok(length)
    }
}
#[test]
fn fat64_global_symbol_offsets_can_exceed_four_gibibytes() {
    let fixture = fixture(64, Endian::Big);
    let offset = (1_u64 << 32) + 0x1000;
    let record = fixture.symbols as u64;
    let target = fixture.addresses[0] + 4 - 0x1000;
    let mut prefix = vec![0; 40];
    put32(&mut prefix, 0, 0xcafe_babf, Endian::Little);
    put32(&mut prefix, 4, 1, Endian::Little);
    put32(&mut prefix, 8, 0x0100_000c, Endian::Little);
    put64(&mut prefix, 16, offset, Endian::Little);
    put64(&mut prefix, 24, fixture.bytes.len() as u64, Endian::Little);
    put32(&mut prefix, 32, 12, Endian::Little);
    let mut document = Document::new(Sparse {
        prefix,
        member: fixture.bytes,
        member_offset: offset,
        bytes_read: 0,
    });
    let image = formats::inspect(&mut document, None).unwrap().unwrap();
    let table = crate::symbols::inspect(&mut document, &image).unwrap();
    let symbol = named(&table, "_entry");
    assert_eq!(symbol.record.offset.get(), offset + record);
    assert_eq!(
        symbol.target.file_offset(&image),
        Ok(FileOffset::new(offset + target))
    );
    assert!(document.source().bytes_read < 16 * 1024);
}

#[path = "../../../../tests/fixtures/macho_dyld.rs"]
mod dyld_fixture;

#[test]
fn loader_rows_have_exact_records_with_or_without_nlist() {
    use dyld_fixture as f;
    let (image, modern) = inspect(f::modern(6)).unwrap();
    let definition = named(&modern, "_def");
    assert_eq!(definition.record.offset.get(), (f::EXPORT + 23) as u64);
    assert_eq!(definition.record.len, 3);
    assert_eq!(
        definition.target.file_offset(&image).unwrap().get(),
        f::CODE as u64
    );
    let forward = named(&modern, "_fwd");
    assert_eq!(forward.target, SymbolTarget::Unavailable);
    assert_eq!(forward.ordinal, Some(1));
    assert!(forward.detail.contains("reexport of _x"));
    assert!(
        named(&modern, "_res")
            .detail
            .contains("resolver offset 0x410")
    );
    let binding = named(&modern, "_target");
    assert_eq!(binding.record.offset.get(), f::SLOT as u64);
    assert_eq!(binding.record.len, 8);
    assert_eq!(
        binding.target,
        SymbolTarget::ImportSlot(VirtualAddress::new(f::BASE + f::SLOT as u64))
    );
    assert!(binding.detail.contains("weak import"));
    assert!(modern.entries.iter().any(|entry| {
        entry.record.offset.get() == (f::CHAIN + 64) as u64
            && entry.target == SymbolTarget::Unavailable
            && entry.name == "_target"
    }));
    let rebase = named(&modern, "Rebase");
    assert_eq!(rebase.record.offset.get(), (f::SLOT + 8) as u64);
    assert_eq!(
        rebase.target.file_offset(&image).unwrap().get(),
        f::CODE as u64
    );

    let (image, classic) = inspect(f::classic()).unwrap();
    let header = named(&classic, "__mh_execute_header");
    assert_eq!(header.target.file_offset(&image).unwrap().get(), 0);
    assert!(header.detail.contains("linker-defined"));
    for (name, source, target) in [
        ("_normal", f::BIND + 16, f::SLOT),
        ("_lazy", f::LAZY + 11, f::SLOT + 8),
        ("_weak", f::WEAK + 11, f::SLOT + 16),
        ("_indr", f::INDIRECT, f::SLOT),
    ] {
        let entry = named(&classic, name);
        assert_eq!(entry.record.offset.get(), source as u64, "{name}");
        assert_eq!(
            entry.target.file_offset(&image).unwrap().get(),
            target as u64,
            "{name}"
        );
    }
    assert!(named(&classic, "_normal").detail.contains("addend -2"));
    assert_eq!(
        named(&classic, "_weak").library.as_deref(),
        Some("<weak lookup>")
    );
    assert_eq!(
        named(&classic, "LOCAL|ABS").record.offset.get(),
        (f::INDIRECT + 4) as u64
    );
    assert_eq!(
        named(&classic, "Rebase").record.offset.get(),
        (f::REBASE + 4) as u64
    );
}

fn relocation_search<S: ByteSource>(
    editor: &mut Editor<S>,
) -> Result<crate::SearchProgress, crate::Error> {
    for _ in 0..1024 {
        if let Some(progress) = editor.step_search(13)?
            && !matches!(progress, crate::SearchProgress::Pending { .. })
        {
            return Ok(progress);
        }
    }
    panic!("Mach-O reference search did not complete");
}

#[test]
fn macho_classic_rebase_preparation_reads_partial_records_and_restarts() {
    use crate::{ReferenceKind, ReferenceListProgress, SearchProgress, ViewMode};
    use dyld_fixture as f;
    use std::{cell::RefCell, rc::Rc};

    type Reads = Rc<RefCell<Vec<(u64, usize)>>>;

    struct Counted {
        source: MemorySource,
        reads: Reads,
    }

    impl ByteSource for Counted {
        fn len(&self) -> u64 {
            self.source.len()
        }

        fn read_at(&mut self, offset: FileOffset, bytes: &mut [u8]) -> std::io::Result<usize> {
            let count = self.source.read_at(offset, bytes)?;
            self.reads.borrow_mut().push((offset.get(), count));
            Ok(count)
        }
    }

    let mut bytes = f::classic();
    let mut command = 32;
    while command < 32 + u32_at(&bytes, 20, Endian::Little) as usize {
        let kind = u32_at(&bytes, command, Endian::Little);
        let size = u32_at(&bytes, command + 4, Endian::Little) as usize;
        if kind == 0x8000_0022 {
            bytes[command + 16..command + 40].fill(0);
        }
        if kind == 0xb {
            f::put32(&mut bytes, command, 0x100); // No indirect symbols in this fixture.
        }
        command += size;
    }
    // A repeat opcode emits three adjacent pointers from the same provenance.
    bytes[f::REBASE + 4] = 0x53;
    for slot in [f::SLOT + 24, f::SLOT + 32, f::SLOT + 40] {
        f::put64(&mut bytes, slot, f::BASE + f::CODE as u64);
    }
    let reads = Reads::default();
    let mut editor = Editor::new(
        Document::new(Counted {
            source: MemorySource::new(bytes),
            reads: reads.clone(),
        }),
        false,
    );
    let target = FileOffset::new(f::CODE as u64);
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor.dispatch(Command::Goto(target)).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    reads.borrow_mut().clear();
    assert!(matches!(
        editor.scan_search(0).unwrap(),
        Some(SearchProgress::Pending { .. })
    ));
    assert!(reads.borrow().is_empty());
    assert!(matches!(
        editor.scan_search(1).unwrap(),
        Some(SearchProgress::Pending { .. })
    ));
    assert_eq!(&*reads.borrow(), &[(0, 1)]);
    editor.cancel_search();

    let open = Command::OpenReferenceList {
        scope: None,
        raw_pointers: None,
    };
    editor.dispatch(open).unwrap();
    for at in 0..28 {
        reads.borrow_mut().clear();
        assert_eq!(
            editor.step_reference_list(1).unwrap(),
            ReferenceListProgress::Scanning
        );
        assert_eq!(&*reads.borrow(), &[(at, 1)]);
        assert!(editor.reference_list().unwrap().hits().is_empty());
    }
    editor.dispatch(Command::CloseReferenceList).unwrap();
    editor.dispatch(open).unwrap();
    reads.borrow_mut().clear();
    editor.step_reference_list(1).unwrap();
    assert_eq!(&*reads.borrow(), &[(0, 1)]);

    let last_slot_byte = (f::SLOT + 47) as u64;
    let mut slots_read = Vec::new();
    for _ in 0..2048 {
        reads.borrow_mut().clear();
        assert_eq!(
            editor.step_reference_list(1).unwrap(),
            ReferenceListProgress::Scanning
        );
        assert_eq!(
            reads.borrow().iter().map(|(_, count)| count).sum::<usize>(),
            1
        );
        let (offset, _) = reads.borrow()[0];
        if ((f::SLOT + 24) as u64..=last_slot_byte).contains(&offset) {
            slots_read.push(offset);
        }
        assert!(editor.reference_list().unwrap().hits().is_empty());
        if offset == last_slot_byte {
            break;
        }
    }
    assert_eq!(
        slots_read,
        ((f::SLOT + 24) as u64..=last_slot_byte).collect::<Vec<_>>()
    );

    for _ in 0..128 {
        if editor.step_reference_list(128).unwrap() == ReferenceListProgress::Complete {
            break;
        }
    }
    let list = editor.reference_list().unwrap();
    assert_eq!(list.progress(), ReferenceListProgress::Complete);
    let hits = list.hits();
    assert_eq!(hits.len(), 3);
    for (hit, slot) in hits.iter().zip([f::SLOT + 24, f::SLOT + 32, f::SLOT + 40]) {
        assert_eq!(hit.source.offset, FileOffset::new(slot as u64));
        let ReferenceKind::Relocation { record } = hit.kind else {
            panic!("expected classic rebase provenance");
        };
        assert_eq!(record.offset.get(), (f::REBASE + 4) as u64);
        assert_eq!(hit.bytes(), (f::BASE + f::CODE as u64).to_le_bytes());
    }
    assert_eq!(editor.cursor(), target);
}

#[test]
fn macho_chained_words_and_indirect_records_stay_within_each_step_budget() {
    use dyld_fixture as f;
    use std::{cell::RefCell, rc::Rc};

    #[derive(Default)]
    struct Reads {
        bytes: usize,
        offsets: Vec<u64>,
    }

    struct Counted {
        source: MemorySource,
        reads: Rc<RefCell<Reads>>,
    }

    impl ByteSource for Counted {
        fn len(&self) -> u64 {
            self.source.len()
        }

        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
            let count = self.source.read_at(offset, out)?;
            let mut reads = self.reads.borrow_mut();
            reads.bytes += count;
            reads
                .offsets
                .extend(offset.get()..offset.get() + count as u64);
            Ok(count)
        }
    }

    for (bytes, ranges, expected_pointers) in [
        (
            f::modern(6),
            &[(f::SLOT, f::SLOT + 16)][..],
            &[(f::SLOT + 8, f::SLOT + 8)][..],
        ),
        (
            f::classic(),
            &[
                (f::INDIRECT, f::INDIRECT + 8),
                (f::NLIST, f::NLIST + 8),
                (f::STRINGS + 1, f::STRINGS + 7),
            ][..],
            &[(f::SLOT + 24, f::REBASE + 4)][..],
        ),
        (
            f::threaded(),
            &[
                (f::THREADED_SLOT, f::THREADED_SLOT + 16),
                (f::THREADED_SECOND_PAGE, f::THREADED_SECOND_PAGE + 16),
            ][..],
            &[
                (f::THREADED_SLOT + 8, f::THREADED_SLOT + 8),
                (f::THREADED_SECOND_PAGE, f::THREADED_SECOND_PAGE),
            ][..],
        ),
    ] {
        let reads = Rc::new(RefCell::new(Reads::default()));
        let mut document = Document::new(Counted {
            source: MemorySource::new(bytes),
            reads: reads.clone(),
        });
        let image = formats::inspect(&mut document, None).unwrap().unwrap();
        let mut load = MachReferenceLoad::new(&image);
        reads.borrow_mut().offsets.clear();
        let mut prepared = None;
        for _ in 0..2048 {
            reads.borrow_mut().bytes = 0;
            let mut budget = 1;
            let step = load.step(&mut document, &image, &mut budget).unwrap();
            assert_eq!(
                reads.borrow().bytes,
                1 - budget,
                "the preparation step must charge every byte"
            );
            if step.is_some() {
                prepared = step;
                break;
            }
        }
        let (pointers, incomplete) = prepared.expect("the bounded walk must complete");
        assert!(!incomplete);
        assert_eq!(pointers.len(), expected_pointers.len());
        for (pointer, &(slot, record)) in pointers.iter().zip(expected_pointers) {
            assert_eq!(pointer.source.offset, FileOffset::new(slot as u64));
            assert_eq!(pointer.record.offset, FileOffset::new(record as u64));
        }
        for &(start, end) in ranges {
            let expected: Vec<_> = (start as u64..end as u64).collect();
            let seen: Vec<_> = reads
                .borrow()
                .offsets
                .iter()
                .copied()
                .filter(|offset| expected.contains(offset))
                .collect();
            assert_eq!(seen, expected, "resume without rereading completed bytes");
        }
    }
}

#[test]
fn fat64_threaded_binds_preserve_member_offsets_in_symbols_and_f6() {
    use dyld_fixture as f;

    let member = f::threaded();
    let start = (1_u64 << 32) + 0x1000;
    let endian = Endian::Big;
    let mut prefix = vec![0; 40];
    put32(&mut prefix, 0, 0xcafe_babf, endian);
    put32(&mut prefix, 4, 1, endian);
    put32(&mut prefix, 8, 0x0100_000c, endian);
    put32(&mut prefix, 12, 0x8000_0002, endian);
    put64(&mut prefix, 16, start, endian);
    put64(&mut prefix, 24, member.len() as u64, endian);
    put32(&mut prefix, 32, 12, endian);
    let offset = |relative| FileOffset::new(start + relative as u64);
    let expected = member[f::THREADED_SECOND_PAGE..f::THREADED_SECOND_PAGE + 8].to_vec();
    let mut editor = Editor::new(
        Document::new(Sparse {
            prefix,
            member,
            member_offset: start,
            bytes_read: 0,
        }),
        false,
    );
    editor.refresh_symbols();
    let table = editor.symbols().unwrap();
    for (record, length) in [(f::THREADED_DO_BIND, 1), (f::THREADED_SLOT, 8)] {
        assert!(table.entries.iter().any(|entry| {
            entry.name == "_threaded"
                && entry.record.offset == offset(record)
                && entry.record.len == length
        }));
    }
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Hex))
        .unwrap();
    let target = offset(f::CODE + 4);
    editor.dispatch(Command::Goto(target)).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    let source = offset(f::THREADED_SECOND_PAGE);
    assert_eq!(
        relocation_search(&mut editor).unwrap(),
        crate::SearchProgress::Found(source)
    );
    let hit = editor.reference_relocation().unwrap();
    assert_eq!((hit.source.offset, hit.record.offset), (source, source));
    assert_eq!(hit.bytes(), expected);
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), target);
}

#[test]
fn macho_multistart_chain_discards_completed_words_when_a_later_start_overlaps() {
    use dyld_fixture as f;

    let mut bytes = f::modern(6);
    let command = 32 + 72 + 48 + 16;
    assert_eq!(
        u32_at(&bytes, command, Endian::Little),
        LC_DYLD_CHAINED_FIXUPS
    );
    f::put32(&mut bytes, command + 12, 84);
    bytes.copy_within(f::CHAIN + 64..f::CHAIN + 76, f::CHAIN + 72);
    f::put32(&mut bytes, f::CHAIN + 8, 72);
    f::put32(&mut bytes, f::CHAIN + 12, 76);
    f::put32(&mut bytes, f::CHAIN + 40, 28);
    f::put16(&mut bytes, f::CHAIN + 62, 0x8001);
    f::put16(&mut bytes, f::CHAIN + 64, f::SLOT as u16);
    f::put64(&mut bytes, f::SLOT, f::CODE as u64);

    for second in [f::SLOT + 8, f::SLOT] {
        let mut bytes = bytes.clone();
        f::put16(&mut bytes, f::CHAIN + 66, 0x8000 | second as u16);
        let mut document = Document::new(MemorySource::new(bytes));
        let image = formats::inspect(&mut document, None).unwrap().unwrap();
        let mut load = MachReferenceLoad::new(&image);
        let (pointers, incomplete) = (0..1024)
            .find_map(|_| {
                let mut budget = 1;
                load.step(&mut document, &image, &mut budget).unwrap()
            })
            .expect("two short chains complete");
        if second == f::SLOT {
            assert!(incomplete);
            assert!(
                pointers.is_empty(),
                "the rejected segment must roll back its first chain"
            );
        } else {
            assert!(!incomplete);
            assert_eq!(pointers.len(), 2);
            assert_eq!(pointers[0].record.offset, FileOffset::new(f::SLOT as u64));
            assert_eq!(pointers[1].record.offset, FileOffset::new(second as u64));
        }
    }
}

#[test]
fn macho_relocation_references_distinguish_slots_records_and_encoded_targets() {
    use dyld_fixture as f;
    for (bytes, slot, record, width, destination) in [
        (
            f::classic(),
            f::SLOT + 24,
            f::REBASE + 4,
            8,
            f::BASE + f::CODE as u64,
        ),
        (
            f::modern(2),
            f::SLOT + 8,
            f::SLOT + 8,
            8,
            f::BASE + f::CODE as u64,
        ),
        (
            f::modern(3),
            f::SLOT + 4,
            f::SLOT + 4,
            4,
            0x1000 + f::CODE as u64,
        ),
        (
            f::modern(6),
            f::SLOT + 8,
            f::SLOT + 8,
            8,
            f::BASE + f::CODE as u64,
        ),
    ] {
        let stored_slot = bytes[slot..slot + width].to_vec();
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor
            .dispatch(Command::SetMode(crate::ViewMode::Hex))
            .unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(f::CODE as u64)))
            .unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            relocation_search(&mut editor).unwrap(),
            crate::SearchProgress::Found(FileOffset::new(slot as u64)),
        );
        let hit = editor.reference_relocation().unwrap();
        assert_eq!(hit.source.offset.get(), slot as u64);
        assert_eq!(hit.record.offset.get(), record as u64);
        assert_eq!(hit.destination.get(), destination);
        assert_eq!(hit.bytes(), stored_slot);
        assert_eq!(editor.mode(), crate::ViewMode::Hex);
        assert!(editor.symbols().is_none());
        editor.dispatch(Command::NextReference).unwrap();
        assert_eq!(
            relocation_search(&mut editor).unwrap(),
            crate::SearchProgress::NotFound
        );
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor().get(), f::CODE as u64);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn arm64e_reference_scan_uses_the_preferred_target_and_keeps_encoded_slot_bytes() {
    use dyld_fixture as f;

    let destination = FileOffset::new(f::CODE as u64);
    let slot = FileOffset::new((f::SLOT + 8) as u64);
    for format in [1, 9, 12] {
        let mut bytes = f::modern(format);
        f::put32(&mut bytes, 8, 2); // CPU_SUBTYPE_ARM64E
        // NOP; RET, both checked independently in the AArch64 corpus.
        f::put32(&mut bytes, f::CODE, 0xd503_201f);
        f::put32(&mut bytes, f::CODE + 4, 0xd65f_03c0);
        let source = bytes[(f::SLOT + 8)..(f::SLOT + 16)].to_vec();
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        editor
            .dispatch(Command::SetMode(crate::ViewMode::Code))
            .unwrap();
        editor.dispatch(Command::Goto(destination)).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            relocation_search(&mut editor).unwrap(),
            crate::SearchProgress::Found(slot),
            "chained pointer format {format}"
        );
        assert_eq!(editor.mode(), crate::ViewMode::Hex);
        let hit = editor.reference_relocation().unwrap();
        assert_eq!(hit.source.offset, slot);
        assert_eq!(hit.record, hit.source);
        assert_eq!(
            hit.destination,
            VirtualAddress::new(f::BASE + f::CODE as u64)
        );
        assert_eq!(hit.bytes(), source);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), destination);
        assert_eq!(editor.mode(), crate::ViewMode::Code);

        // A displacement outside the mapped image is a local fixup without a
        // usable navigation target. The adjacent authenticated bind is external.
        let outside = (1_u64 << 63) | 0x1000;
        editor
            .document_mut()
            .overwrite(slot, &outside.to_le_bytes())
            .unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            relocation_search(&mut editor).unwrap(),
            crate::SearchProgress::NotFound
        );
        assert!(editor.reference_relocation().is_none());
        assert_eq!(editor.cursor(), destination);

        assert!(editor.document_mut().undo().unwrap());
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            relocation_search(&mut editor).unwrap(),
            crate::SearchProgress::Found(slot)
        );
        assert!(!editor.document().is_dirty());
        assert_eq!(editor.document().source().as_slice(), &bytes);
    }
}

#[test]
fn arm64e_rebase_does_not_supply_an_unsigned_indirect_branch_value() {
    use dyld_fixture as f;

    let mut bytes = f::modern(12);
    let slot = f::SLOT + 8;
    let origin = branch_to_macho_slot(&mut bytes, slot, true);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
        .unwrap();
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Code))
        .unwrap();
    editor.dispatch(Command::Goto(origin)).unwrap();
    let history = editor.navigation_order();
    let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("only has a preferred file target")
    );
    assert_eq!(editor.cursor(), origin);
    assert_eq!(editor.navigation_order(), history);
    editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(slot as u64));
    assert_eq!(editor.mode(), crate::ViewMode::Hex);
}

#[test]
fn cache_offset_equal_to_local_address_does_not_supply_an_indirect_target() {
    use dyld_fixture as f;

    let mut bytes = f::cache_chains(11);
    let slot = f::SLOT + 16;
    let origin = branch_to_macho_slot(&mut bytes, slot, true);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Code))
        .unwrap();
    editor.dispatch(Command::Goto(origin)).unwrap();
    let history = editor.navigation_order();
    let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
    assert!(
        error.to_string().contains("requires runtime loader state"),
        "{error}"
    );
    assert_eq!(editor.cursor(), origin);
    assert_eq!(editor.navigation_order(), history);

    editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(slot as u64));
    assert_eq!(editor.mode(), crate::ViewMode::Hex);
    assert!(!editor.document().is_dirty());
}

#[test]
fn fat_reference_scan_reloads_dyld_metadata_after_switching_slices() {
    use dyld_fixture as f;

    let members = [
        (0x0100_0007, 3, f::classic(), f::SLOT + 24, f::REBASE + 4),
        (7, 0, f::modern(3), f::SLOT + 4, f::SLOT + 4),
    ];
    let mut bytes = vec![0; 0x3000];
    let big = Endian::Big;
    put32(&mut bytes, 0, 0xcafe_babe, big);
    put32(&mut bytes, 4, members.len() as u32, big);
    for (index, (cpu, subtype, member, ..)) in members.iter().enumerate() {
        let entry = 8 + index * 20;
        let start = 0x1000 * (index + 1);
        put32(&mut bytes, entry, *cpu, big);
        put32(&mut bytes, entry + 4, *subtype, big);
        put32(&mut bytes, entry + 8, start as u32, big);
        put32(&mut bytes, entry + 12, member.len() as u32, big);
        put32(&mut bytes, entry + 16, 12, big);
        bytes[start..start + member.len()].copy_from_slice(member);
    }
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
    for index in [0, 1, 0] {
        let (_, _, member, slot, record) = &members[index];
        let start = 0x1000 * (index + 1);
        let target = FileOffset::new((start + f::CODE) as u64);
        let slot_offset = FileOffset::new((start + slot) as u64);
        let width = if index == 0 { 8 } else { 4 };
        editor.dispatch(Command::SelectSlice(index)).unwrap();
        assert!(editor.reference_list().is_none());
        assert!(editor.reference_hit().is_none());
        editor.dispatch(Command::Goto(target)).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            relocation_search(&mut editor).unwrap(),
            crate::SearchProgress::Found(slot_offset)
        );
        let hit = editor.reference_relocation().unwrap();
        assert_eq!(hit.source.offset, slot_offset);
        assert_eq!(hit.record.offset, FileOffset::new((start + record) as u64));
        assert_eq!(hit.bytes(), &member[*slot..slot + width]);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), target);

        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: None,
            })
            .unwrap();
        for _ in 0..4 {
            if editor.step_reference_list(4096).unwrap() != crate::ReferenceListProgress::Scanning {
                break;
            }
        }
        let list = editor.reference_list().unwrap();
        assert_eq!(list.progress(), crate::ReferenceListProgress::Complete);
        let hits = list.hits();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].source.offset, slot_offset);
        assert_eq!(hits[0].bytes(), &member[*slot..slot + width]);
        assert_eq!(editor.cursor(), target);
    }

    editor.dispatch(Command::SelectSlice(1)).unwrap();
    editor.dispatch(Command::SelectSlice(0)).unwrap();
    assert!(editor.reference_list().is_none());
    assert!(editor.dispatch(Command::FollowReferenceHit(0)).is_err());
    assert_eq!(editor.cursor().get(), 0x1000);
    assert_eq!(editor.document().source().as_slice(), &bytes);
}

#[test]
fn ambiguous_and_incomplete_macho_relocations_do_not_publish_a_guessed_target() {
    use dyld_fixture as f;
    let mut conflicting = f::classic();
    // Declare the previously bound SLOT address in the rebase stream too.
    conflicting[f::REBASE + 2] = 0x80;
    let mut truncated = f::classic();
    truncated[f::REBASE + 5] = 0x20; // Segment opcode missing its offset ULEB128.
    for bytes in [conflicting, truncated, f::modern(14)] {
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        let target = FileOffset::new(f::CODE as u64);
        editor
            .dispatch(Command::SetMode(crate::ViewMode::Hex))
            .unwrap();
        editor.dispatch(Command::Goto(target)).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert!(
            relocation_search(&mut editor)
                .unwrap_err()
                .to_string()
                .contains("Reference scan incomplete")
        );
        assert!(editor.reference_relocation().is_none());
        assert_eq!(editor.cursor(), target);
    }
    let mut zero_fill = f::modern(9);
    f::put64(&mut zero_fill, 32 + 32, 0x2000); // Segment memory size, beyond its 0x1000 file span.
    f::put64(&mut zero_fill, f::SLOT + 8, (1 << 63) | 0x1200);
    let mut editor = Editor::new(Document::new(MemorySource::new(zero_fill)), false);
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Hex))
        .unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(f::CODE as u64)))
        .unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        relocation_search(&mut editor).unwrap(),
        crate::SearchProgress::NotFound
    );
}

#[test]
fn macho_relocation_search_is_lazy_and_uses_absolute_offsets_in_a_sparse_fat_member() {
    use dyld_fixture as f;
    let offset = (1_u64 << 32) + 0x1000;
    let member = f::modern(6);
    let mut prefix = vec![0; 40];
    let big = Endian::Big;
    put32(&mut prefix, 0, 0xcafe_babf, big);
    put32(&mut prefix, 4, 1, big);
    put32(&mut prefix, 8, 0x0100_0007, big);
    put32(&mut prefix, 12, 3, big);
    put64(&mut prefix, 16, offset, big);
    put64(&mut prefix, 24, member.len() as u64, big);
    put32(&mut prefix, 32, 12, big);
    let mut editor = Editor::new(
        Document::new(Sparse {
            prefix,
            member,
            member_offset: offset,
            bytes_read: 0,
        }),
        false,
    );
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Hex))
        .unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(offset + f::CODE as u64)))
        .unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    let before = editor.document().source().bytes_read;
    assert!(before < 512);
    assert!(matches!(
        editor.step_search(0).unwrap(),
        Some(crate::SearchProgress::Pending { .. })
    ));
    assert_eq!(editor.document().source().bytes_read, before);
    let slot = FileOffset::new(offset + (f::SLOT + 8) as u64);
    assert_eq!(
        relocation_search(&mut editor).unwrap(),
        crate::SearchProgress::Found(slot)
    );
    let hit = editor.reference_relocation().unwrap();
    assert_eq!(hit.record.offset, slot);
    assert_eq!(hit.source.offset, slot);
    assert!(editor.document().source().bytes_read < 8 * 1024);
}

#[test]
fn arm64e_and_unknown_formats_keep_record_identity_and_no_guessed_addresses() {
    use dyld_fixture as f;
    for format in [1, 9, 12] {
        let (_, table) = inspect(f::modern(format)).unwrap();
        assert!(
            named(&table, "_target")
                .detail
                .contains("authenticated key 2, diversity 0x1234, address diversity true")
        );
        let rebase = named(&table, "Rebase");
        assert!(
            rebase
                .detail
                .contains("preferred rebase target 0x100000400")
        );
        assert_eq!(rebase.target, SymbolTarget::Unavailable);
    }
    let (_, table) = inspect(f::modern(14)).unwrap();
    let raw = named(&table, "Pointer format 14");
    assert_eq!(raw.record.offset.get(), (f::CHAIN + 40) as u64);
    assert_eq!(raw.target, SymbolTarget::Unavailable);
    assert_eq!(named(&table, "_target").target, SymbolTarget::Unavailable);
    assert_eq!(
        named(&table, "_def").target,
        SymbolTarget::Virtual(VirtualAddress::new(f::BASE + f::CODE as u64))
    );
}

#[test]
fn fat64_chained_pool_and_slots_keep_their_selected_member_provenance() {
    use dyld_fixture as f;

    let first = f::modern(9);
    let second = f::chained_zlib_pool(1);
    let member_offset = (1_u64 << 32) + 0x2000;
    let mut prefix = vec![0; 0x1000];
    let endian = Endian::Big;
    put32(&mut prefix, 0, 0xcafe_babf, endian);
    put32(&mut prefix, 4, 2, endian);
    for (index, offset, member) in [(0, 0x1000, &first), (1, member_offset, &second)] {
        let at = 8 + index * 32;
        put32(&mut prefix, at, u32_at(member, 4, Endian::Little), endian);
        put32(
            &mut prefix,
            at + 4,
            u32_at(member, 8, Endian::Little),
            endian,
        );
        put64(&mut prefix, at + 8, offset, endian);
        put64(&mut prefix, at + 16, member.len() as u64, endian);
        put32(&mut prefix, at + 24, 12, endian);
    }
    prefix.extend(first);
    let document = Document::new(Sparse {
        prefix,
        member: second.clone(),
        member_offset,
        bytes_read: 0,
    });
    let mut editor = Editor::new(document, false);
    editor.dispatch(Command::SelectSlice(1)).unwrap();
    editor.refresh_symbols();
    let image = editor.executable().unwrap();
    let table = editor.symbols().unwrap();
    let pool = named(table, "Zlib chained symbol pool");
    assert_eq!(pool.record.offset.get(), member_offset + f::POOL as u64);
    assert_eq!(pool.record.len, 18);
    let slot = named(table, "_target");
    assert_eq!(slot.record.offset.get(), member_offset + f::SLOT as u64);
    assert_eq!(slot.target.file_offset(image), Ok(slot.record.offset));
    let descriptor = image
        .records
        .iter()
        .find(|row| row.name == "LC_DYLD_CHAINED_FIXUPS chained fixups")
        .unwrap();
    assert_eq!(
        descriptor.record.offset.get(),
        member_offset + f::CHAIN_COMMAND as u64 + 8
    );
    assert_eq!(descriptor.record.len, 8);
    assert_eq!(
        descriptor.target.unwrap().offset.get(),
        member_offset + f::CHAIN as u64
    );
    let rebase = FileOffset::new(member_offset + f::SLOT as u64 + 8);
    let base = FileOffset::new(member_offset + f::CODE as u64);
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Hex))
        .unwrap();
    editor.dispatch(Command::Goto(base)).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        relocation_search(&mut editor).unwrap(),
        crate::SearchProgress::Found(rebase)
    );
    let hit = editor.reference_relocation().unwrap();
    assert_eq!((hit.source.offset, hit.record.offset), (rebase, rebase));
    assert_eq!(hit.bytes(), &second[f::SLOT + 8..f::SLOT + 16]);
    editor.dispatch(Command::SelectSlice(0)).unwrap();
    assert!(editor.reference_hit().is_none());
    editor.refresh_symbols();
    let table = editor.symbols().unwrap();
    assert_eq!(
        named(table, "_target").record.offset.get(),
        0x1000 + f::SLOT as u64
    );
    assert!(
        !table
            .entries
            .iter()
            .any(|row| row.name == "Zlib chained symbol pool")
    );
    assert!(editor.document().source().bytes_read < 24 * 1024);
}

#[test]
fn fat64_arm64e_firmware_slots_keep_global_file_offsets() {
    use dyld_fixture as f;

    let member = f::four_byte_chains(10);
    let start = (1_u64 << 32) + 0x1000;
    let endian = Endian::Big;
    let mut prefix = vec![0; 40];
    put32(&mut prefix, 0, 0xcafe_babf, endian);
    put32(&mut prefix, 4, 1, endian);
    put32(&mut prefix, 8, 0x0100_000c, endian);
    put32(&mut prefix, 12, 2, endian);
    put64(&mut prefix, 16, start, endian);
    put64(&mut prefix, 24, member.len() as u64, endian);
    put32(&mut prefix, 32, 12, endian);
    let offset = |relative| FileOffset::new(start + relative as u64);
    let expected = member[f::SLOT + 28..f::SLOT + 36].to_vec();
    let mut editor = Editor::new(
        Document::new(Sparse {
            prefix,
            member,
            member_offset: start,
            bytes_read: 0,
        }),
        false,
    );
    editor.refresh_symbols();
    let image = editor.executable().unwrap();
    let command = image
        .records
        .iter()
        .find(|row| row.name == "LC_DYLD_CHAINED_FIXUPS chained fixups")
        .unwrap();
    assert_eq!(command.record.offset, offset(f::CHAIN_COMMAND + 8));
    assert_eq!(command.target.unwrap().offset, offset(f::CHAIN));
    let table = editor.symbols().unwrap();
    let row = table
        .entries
        .iter()
        .find(|row| row.record.offset == offset(f::SLOT + 4))
        .unwrap();
    assert_eq!(row.record.len, 8);
    assert_eq!(row.target.file_offset(image), Ok(offset(f::CODE)));
    let bind = table
        .entries
        .iter()
        .find(|row| row.record.offset == offset(f::SLOT + 16))
        .unwrap();
    assert_eq!(bind.target.file_offset(image), Ok(offset(f::SLOT + 16)));

    editor
        .dispatch(Command::SetMode(crate::ViewMode::Hex))
        .unwrap();
    let target = offset(f::CODE + 4);
    let source = offset(f::SLOT + 28);
    editor.dispatch(Command::Goto(target)).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        relocation_search(&mut editor).unwrap(),
        crate::SearchProgress::Found(source)
    );
    let hit = editor.reference_relocation().unwrap();
    assert_eq!((hit.source.offset, hit.record.offset), (source, source));
    assert_eq!(hit.bytes(), expected);
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), target);
    assert!(editor.document().source().bytes_read < 24 * 1024);
}

#[test]
fn chained_zlib_names_keep_checked_slots_when_decoded_names_exceed_bounds() {
    use dyld_fixture as f;
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    for (length, problem, note) in [
        (
            512 * 1024 + 1,
            "expanded symbol pool bytes",
            "Opaque chained symbol pool",
        ),
        (
            super::super::MAX_SYMBOL_NAME_BYTES + 2,
            "overlong or unterminated Mach-O expanded symbol name",
            "Zlib chained symbol pool",
        ),
    ] {
        let mut codec = ZlibEncoder::new(Vec::new(), Compression::default());
        let mut raw = vec![b'x'; length];
        raw[length - 1] = 0;
        codec.write_all(&raw).unwrap();
        let compressed = codec.finish().unwrap();
        let bytes = f::with_chained_names(1, &compressed);
        let (image, table) = inspect(bytes.clone()).unwrap();
        assert!(table.notes.iter().any(|message| message.contains(problem)));
        let pool = named(&table, note);
        assert_eq!(pool.record.offset.get(), f::POOL as u64);
        assert_eq!(pool.record.len, compressed.len() as u64);
        assert_eq!(pool.target, SymbolTarget::Unavailable);
        let slot = named(&table, "Import #0");
        assert_eq!(
            slot.target.file_offset(&image),
            Ok(FileOffset::new(f::SLOT as u64))
        );
        let rebase = named(&table, "Rebase");
        assert_eq!(
            rebase.target.file_offset(&image),
            Ok(FileOffset::new(f::CODE as u64))
        );

        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor
            .dispatch(Command::SetMode(crate::ViewMode::Hex))
            .unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(f::CODE as u64)))
            .unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            relocation_search(&mut editor).unwrap(),
            crate::SearchProgress::Found(FileOffset::new(f::SLOT as u64 + 8)),
        );
        let hit = editor.reference_relocation().unwrap();
        assert_eq!(hit.source.offset, hit.record.offset);
    }
}

#[test]
fn chained_zlib_name_offsets_do_not_become_physical_records() {
    use dyld_fixture as f;
    let mut bytes = f::chained_zlib_pool(1);
    // Name offset 10 is exactly at the end of the expanded string pool.
    f::put32(&mut bytes, f::CHAIN + 64, 1 | (10 << 9));
    let (_, table) = inspect(bytes).unwrap();
    let pool = named(&table, "Zlib chained symbol pool");
    assert_eq!(pool.record.offset.get(), f::POOL as u64);
    assert_eq!(pool.target, SymbolTarget::Unavailable);
    let bind = named(&table, "Import #0");
    assert!(
        bind.detail
            .contains("name unavailable at symbol-pool index 0xA")
    );
    assert_eq!(bind.record.offset.get(), f::SLOT as u64);
    assert!(
        table
            .notes
            .iter()
            .any(|note| note.contains("expanded symbol name index is invalid"))
    );
}

#[test]
fn fat64_segmented_targets_use_the_selected_members_segments() {
    use dyld_fixture as f;

    let member = f::segmented();
    let start = (1_u64 << 32) + 0x1000;
    let endian = Endian::Big;
    let mut prefix = vec![0; 40];
    put32(&mut prefix, 0, 0xcafe_babf, endian);
    put32(&mut prefix, 4, 1, endian);
    put32(&mut prefix, 8, 0x0100_000c, endian);
    put64(&mut prefix, 16, start, endian);
    put64(&mut prefix, 24, member.len() as u64, endian);
    put32(&mut prefix, 32, 12, endian);
    let mut editor = Editor::new(
        Document::new(Sparse {
            prefix,
            member,
            member_offset: start,
            bytes_read: 0,
        }),
        false,
    );
    editor.refresh_symbols();
    let table = editor.symbols().unwrap();
    let find = |slot: usize| {
        table
            .entries
            .iter()
            .position(|row| row.record.offset.get() == start + slot as u64)
            .unwrap()
    };
    let direct = find(f::SLOT);
    let authenticated = find(f::SLOT + 12);
    let code = FileOffset::new(start + f::TARGET_FILE as u64 + 0x28);
    editor.dispatch(Command::GotoSymbol(direct)).unwrap();
    assert_eq!(editor.cursor(), code);
    let history = editor.navigation_order();
    assert!(editor.dispatch(Command::GotoSymbol(authenticated)).is_err());
    assert_eq!(editor.cursor(), code);
    assert_eq!(editor.navigation_order(), history);
    editor
        .dispatch(Command::GotoSymbolRecord(authenticated))
        .unwrap();
    assert_eq!(editor.cursor().get(), start + f::SLOT as u64 + 12);
    assert!(editor.document().source().bytes_read < 16 * 1024);
}

#[test]
fn malformed_loader_families_leave_independent_rows_and_raw_spans() {
    use dyld_fixture as f;
    for (at, value, expected) in [
        (f::EXPORT + 7, 0, "export trie cycle"),
        (f::EXPORT + 22, 0xff, "truncated Mach-O dyld record"),
        (f::EXPORT + 29, 9, "invalid Mach-O reexport ordinal"),
        (f::BIND, 0x19, "Mach-O dyld library ordinal is invalid"),
        (f::BIND + 17, 0x51, "unterminated Mach-O bind stream"),
        (f::INDIRECT, 0x99, "Mach-O indirect nlist index is invalid"),
    ] {
        let mut bytes = f::classic();
        bytes[at] = value;
        let (image, table) = inspect(bytes).unwrap();
        assert!(
            table.notes.iter().any(|note| note.contains(expected)),
            "{expected}: {:?}",
            table.notes
        );
        assert_eq!(
            named(&table, "_lazy")
                .target
                .file_offset(&image)
                .unwrap()
                .get(),
            (f::SLOT + 8) as u64
        );
        assert!(image.records.iter().any(|row| {
            row.target
                .is_some_and(|target| target.offset.get() == f::EXPORT as u64 && target.len == 41)
        }));
    }
    let mut bytes = f::classic();
    bytes[f::BIND] = 0x20;
    bytes[f::BIND + 1..f::BIND + 11].fill(0xff);
    let (_, table) = inspect(bytes).unwrap();
    assert!(
        table
            .notes
            .iter()
            .any(|note| note.contains("oversized Mach-O dyld LEB128"))
    );
    assert!(table.entries.iter().any(|entry| entry.name == "_def"));
    let mut bytes = f::modern(6);
    f::put64(&mut bytes, f::SLOT, (1 << 63) | (1 << 51));
    let (_, table) = inspect(bytes).unwrap();
    assert!(
        table
            .notes
            .iter()
            .any(|note| note.contains("overlapping or repeated Mach-O chained pointer"))
    );
    assert_eq!(named(&table, "_target").target, SymbolTarget::Unavailable);
    assert!(table.entries.iter().any(|entry| entry.name == "_def"));
}

fn branch_to_macho_slot(bytes: &mut [u8], slot: usize, wide: bool) -> FileOffset {
    use dyld_fixture as f;
    let origin = f::CODE + 0x20;
    bytes[origin..origin + 2].copy_from_slice(&[0xff, 0x25]);
    let operand = if wide {
        slot - (origin + 6)
    } else {
        0x1000 + slot
    };
    f::put32(bytes, origin + 2, operand as u32);
    FileOffset::new(origin as u64)
}

#[test]
fn macho_branch_follow_uses_a_checked_rebase_with_separate_slot_navigation() {
    use dyld_fixture as f;
    for (mut bytes, slot, mode) in [
        (f::classic(), f::SLOT + 24, DecodeMode::X86_64),
        (f::modern(2), f::SLOT + 8, DecodeMode::X86_64),
        (f::modern(6), f::SLOT + 8, DecodeMode::X86_64),
        (f::modern(3), f::SLOT + 4, DecodeMode::X86_32),
    ] {
        let origin = branch_to_macho_slot(&mut bytes, slot, mode == DecodeMode::X86_64);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor
            .dispatch(Command::SetMode(crate::ViewMode::Code))
            .unwrap();
        editor.dispatch(Command::Goto(origin)).unwrap();
        let row = editor.code_rows(1).unwrap().remove(0);
        let label = row.branch_number.unwrap();
        assert_eq!(row.indirect_target, None);
        let viewport = crate::BookmarkViewport {
            top: origin,
            column: 7,
        };
        editor.set_navigation_viewport(viewport);
        editor.dispatch(Command::FollowBranch(label)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(f::CODE as u64));
        assert_eq!(editor.mode(), crate::ViewMode::Code);
        assert_eq!(editor.decode_context().mode, Some(mode));
        assert_eq!(
            editor.dispatch(Command::ReturnNavigation).unwrap(),
            crate::Effect::RestoreNavigation(viewport)
        );
        assert_eq!(editor.cursor(), origin);
        assert_eq!(editor.mode(), crate::ViewMode::Code);
        let row = editor.code_rows(1).unwrap().remove(0);
        assert_eq!(
            row.indirect_target,
            Some(VirtualAddress::new(
                if mode == DecodeMode::X86_64 {
                    f::BASE
                } else {
                    0x1000
                } + f::CODE as u64
            ))
        );
        editor.dispatch(Command::OpenBranchSlot(label)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(slot as u64));
        assert_eq!(editor.mode(), crate::ViewMode::Hex);
        assert_eq!(
            editor.dispatch(Command::ReturnNavigation).unwrap(),
            crate::Effect::RestoreNavigation(viewport)
        );
        assert_eq!(editor.cursor(), origin);
        assert_eq!(editor.mode(), crate::ViewMode::Code);
        assert!(editor.symbols().is_none());
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn macho_arm32_literal_branch_follows_only_checked_local_rebases() {
    use crate::{BookmarkViewport, Effect, ReferenceKind, ReferenceListProgress, ViewMode};
    use dyld_fixture as f;

    let origin = FileOffset::new(f::CODE as u64);
    let target = FileOffset::new((f::CODE + 0x40) as u64);
    let slot = FileOffset::new((f::SLOT + 4) as u64);
    let viewport = BookmarkViewport {
        top: FileOffset::new(origin.get() - 0x20),
        column: 7,
    };
    for (source_mode, destination_mode, bind_instruction) in [
        (DecodeMode::Arm, DecodeMode::Thumb, 0xe59f_f3f8u32),
        (DecodeMode::Thumb, DecodeMode::Arm, 0xf3fc_f8df),
    ] {
        let bytes = f::arm32_classic_literal(source_mode == DecodeMode::Thumb);
        let pointer_bytes = bytes[f::SLOT + 4..f::SLOT + 8].to_vec();
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::SetDecodeMode(Some(source_mode)))
            .unwrap();
        editor.dispatch(Command::Goto(origin)).unwrap();
        editor.set_navigation_viewport(viewport);
        editor.code_viewport(viewport.top, 17).unwrap();
        editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
        assert_eq!((editor.mode(), editor.cursor()), (ViewMode::Hex, slot));
        assert_eq!(
            editor.dispatch(Command::ReturnNavigation).unwrap(),
            Effect::RestoreNavigation(viewport),
        );

        editor.code_viewport(viewport.top, 17).unwrap();
        editor.dispatch(Command::FollowBranch(2)).unwrap();
        assert_eq!((editor.mode(), editor.cursor()), (ViewMode::Code, target));
        assert_eq!(editor.decode_context().mode, Some(destination_mode));
        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: None,
            })
            .unwrap();
        for _ in 0..16 {
            if editor.step_reference_list(4096).unwrap() != ReferenceListProgress::Scanning {
                break;
            }
        }
        let list = editor.reference_list().unwrap();
        assert_eq!(list.progress(), ReferenceListProgress::Complete);
        let [hit] = list.hits() else {
            panic!("expected one local rebase hit")
        };
        assert_eq!(hit.source.offset, slot);
        assert_eq!(hit.bytes(), pointer_bytes);
        assert_eq!(hit.destination.get(), 0x1000 + target.get());
        assert!(matches!(hit.kind, ReferenceKind::Relocation { .. }));
        assert_eq!(editor.cursor(), target);
        editor.dispatch(Command::CloseReferenceList).unwrap();
        assert_eq!(
            editor.dispatch(Command::ReturnNavigation).unwrap(),
            Effect::RestoreNavigation(viewport),
        );
        assert_eq!(editor.cursor(), origin);
        assert_eq!(editor.decode_context().mode, Some(source_mode));

        let invalid_pointer = if destination_mode == DecodeMode::Thumb {
            // A Thumb-2 first halfword is backed at the end of the image.
            editor
                .document_mut()
                .overwrite(FileOffset::new(0xffe), &[0, 0xf0])
                .unwrap();
            0x1fffu32
        } else {
            0x1000 + target.get() as u32 + 2
        };
        editor
            .document_mut()
            .overwrite(slot, &invalid_pointer.to_le_bytes())
            .unwrap();
        let history = editor.navigation_order();
        let error = editor.dispatch(Command::FollowBranch(2)).unwrap_err();
        let cause = if destination_mode == DecodeMode::Thumb {
            "Thumb code destination"
        } else {
            "misaligned ARM target"
        };
        assert!(error.to_string().contains(cause), "{error}");
        assert_eq!((editor.mode(), editor.cursor()), (ViewMode::Code, origin));
        assert_eq!(editor.navigation_order(), history);
        assert!(editor.document_mut().undo().unwrap());

        editor
            .document_mut()
            .overwrite(origin, &bind_instruction.to_le_bytes())
            .unwrap();
        let history = editor.navigation_order();
        let error = editor.dispatch(Command::FollowBranch(2)).unwrap_err();
        assert!(
            error.to_string().contains("runtime loader state"),
            "{error}"
        );
        assert_eq!((editor.mode(), editor.cursor()), (ViewMode::Code, origin));
        assert_eq!(editor.navigation_order(), history);
        editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(f::SLOT as u64));
    }
}

#[test]
fn macho_branch_follow_reloads_an_edited_chained_slot_and_rejects_runtime_values() {
    use dyld_fixture as f;
    let slot = f::SLOT + 8;
    let mut bytes = f::modern(6);
    let origin = branch_to_macho_slot(&mut bytes, slot, true);
    let (slot, original, changed) = (
        FileOffset::new(slot as u64),
        FileOffset::new(f::CODE as u64),
        FileOffset::new(f::CODE as u64 + 0x40),
    );
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Code))
        .unwrap();
    editor.dispatch(Command::Goto(origin)).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), original);
    editor.dispatch(Command::ReturnNavigation).unwrap();

    editor
        .document_mut()
        .overwrite(slot, &changed.get().to_le_bytes())
        .unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), changed);
    editor.dispatch(Command::ReturnNavigation).unwrap();

    // A bind, an out-of-image address, and a tagged rebase all remain
    // inspectable slots without a checked code destination.
    for value in [1_u64 << 63, 0x1000, (1 << 36) | changed.get()] {
        editor
            .document_mut()
            .overwrite(slot, &value.to_le_bytes())
            .unwrap();
        let history = editor.navigation_order();
        let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
        assert!(
            error.to_string().contains("runtime loader state"),
            "{error}"
        );
        assert_eq!(editor.cursor(), origin);
        assert_eq!(editor.mode(), crate::ViewMode::Code);
        assert_eq!(editor.navigation_order(), history);
        assert!(editor.document_mut().undo().unwrap());
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), changed);
        editor.dispatch(Command::ReturnNavigation).unwrap();
    }
    assert_eq!(editor.document().source().as_slice(), &bytes);
}

#[test]
fn indirect_symbol_claim_prevents_macho_rebase_navigation_and_reference_hits() {
    use dyld_fixture as f;
    let mut bytes = f::classic();
    // The rebase now names __la_ptr[0]. Remove the classic bind streams
    // so the conflict is only visible through the indirect symbol table.
    let info = 32 + 152 + 48;
    assert_eq!(&bytes[info..info + 4], &LC_DYLD_INFO_ONLY.to_le_bytes());
    for length in [20, 28, 36] {
        f::put32(&mut bytes, info + length, 0);
    }
    bytes[f::REBASE + 2] = 0x80;
    for indirect_index in [0, 0x99] {
        let mut bytes = bytes.clone();
        f::put32(&mut bytes, f::INDIRECT, indirect_index);
        let origin = branch_to_macho_slot(&mut bytes, f::SLOT, true);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor
            .dispatch(Command::SetMode(crate::ViewMode::Code))
            .unwrap();
        editor.dispatch(Command::Goto(origin)).unwrap();
        let history = editor.navigation_order();
        let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
        assert!(
            error.to_string().contains("incomplete or conflicting"),
            "{error}"
        );
        assert_eq!(editor.cursor(), origin);
        assert_eq!(editor.navigation_order(), history);
        editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
        assert_eq!(editor.cursor().get(), f::SLOT as u64);

        let target = FileOffset::new(f::CODE as u64);
        editor.dispatch(Command::Goto(target)).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert!(matches!(
            relocation_search(&mut editor),
            Err(crate::Error::ReferenceScanIncomplete)
        ));
        assert_eq!(editor.cursor(), target);
        assert!(editor.reference_relocation().is_none());
    }
}

#[test]
fn code_does_not_dereference_a_lazy_slot_into_a_stub_helper() {
    use dyld_fixture as f;
    let mut editor = Editor::new(Document::new(MemorySource::new(f::classic())), false);
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Code))
        .unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(f::CODE as u64)))
        .unwrap();
    let row = editor.code_rows(1).unwrap().remove(0);
    assert!(row.operand.is_some());
    assert_eq!(row.indirect_target, None);
    assert!(editor.symbols().is_none());
    let label = row.branch_number.unwrap();
    let origin = editor.cursor();
    let history = editor.navigation_order();
    let error = editor.dispatch(Command::FollowBranch(label)).unwrap_err();
    assert!(
        error.to_string().contains("runtime loader state"),
        "{error}"
    );
    assert_eq!(editor.cursor(), origin);
    assert_eq!(editor.mode(), crate::ViewMode::Code);
    assert_eq!(editor.navigation_order(), history);
    editor.dispatch(Command::OpenBranchSlot(label)).unwrap();
    assert_eq!(editor.mode(), crate::ViewMode::Hex);
    assert_eq!(editor.cursor().get(), f::SLOT as u64);
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.mode(), crate::ViewMode::Code);
    assert_eq!(editor.cursor().get(), f::CODE as u64);
    editor.refresh_symbols();
    let bindings = &editor.symbols().unwrap().entries;
    let import = bindings
        .iter()
        .position(|entry| entry.name == "_normal")
        .unwrap();
    editor.dispatch(Command::GotoSymbolRecord(import)).unwrap();
    assert_eq!(editor.cursor().get(), (f::BIND + 16) as u64);
    editor.dispatch(Command::GotoSymbol(import)).unwrap();
    assert_eq!(editor.cursor().get(), f::SLOT as u64);
}

#[test]
fn macho_loader_branch_requires_the_entire_slot_to_have_file_bytes() {
    use dyld_fixture as f;
    let mut bytes = f::modern(6);
    f::put64(&mut bytes, 32 + 48, f::SLOT as u64 + 4);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    let origin = FileOffset::new(f::CODE as u64);
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Code))
        .unwrap();
    editor.dispatch(Command::Goto(origin)).unwrap();
    let row = editor.code_rows(1).unwrap().remove(0);
    let label = row.branch_number.unwrap();
    let history = editor.navigation_order();
    for command in [Command::OpenBranchSlot(label), Command::FollowBranch(label)] {
        let error = editor.dispatch(command).unwrap_err();
        assert!(error.to_string().contains("zero-fill"), "{error}");
        assert_eq!(editor.cursor(), origin);
        assert_eq!(editor.mode(), crate::ViewMode::Code);
        assert_eq!(editor.navigation_order(), history);
    }
}

#[test]
fn dyld_payload_reads_stay_lazy_across_fat32_and_sparse_fat64_members() {
    use dyld_fixture as f;
    for wide in [false, true] {
        let offset = if wide { (1_u64 << 32) + 0x1000 } else { 0x1000 };
        let member = f::modern(9);
        let mut prefix = vec![0; if wide { 40 } else { 28 }];
        let big = Endian::Big;
        put32(
            &mut prefix,
            0,
            if wide { 0xcafe_babf } else { 0xcafe_babe },
            big,
        );
        put32(&mut prefix, 4, 1, big);
        put32(&mut prefix, 8, 0x0100_000c, big);
        if wide {
            put64(&mut prefix, 16, offset, big);
            put64(&mut prefix, 24, member.len() as u64, big);
            put32(&mut prefix, 32, 12, big);
        } else {
            put32(&mut prefix, 16, offset as u32, big);
            put32(&mut prefix, 20, member.len() as u32, big);
            put32(&mut prefix, 24, 12, big);
        }
        let mut document = Document::new(Sparse {
            prefix,
            member,
            member_offset: offset,
            bytes_read: 0,
        });
        let image = formats::inspect(&mut document, None).unwrap().unwrap();
        let consumed = document.source().bytes_read;
        assert!(consumed < 512, "{consumed} bytes read by headers");
        let symbols = crate::symbols::inspect(&mut document, &image).unwrap();
        assert!(document.source().bytes_read - consumed < 512);
        let binding = named(&symbols, "_target");
        assert_eq!(binding.record.offset.get(), offset + f::SLOT as u64);
        assert_eq!(
            binding.target.file_offset(&image).unwrap().get(),
            offset + f::SLOT as u64
        );
        assert_eq!(
            named(&symbols, "_def").record.offset.get(),
            offset + (f::EXPORT + 23) as u64
        );
    }
}

#[test]
fn find_references_repeats_and_returns_from_a_macho_import_slot() {
    use dyld_fixture as f;
    let mut bytes = f::modern(6);
    let next_call = f::CODE + 0x20;
    bytes[next_call..next_call + 2].copy_from_slice(&[0xff, 0x15]);
    f::put32(&mut bytes, next_call + 2, (f::SLOT - next_call - 6) as u32);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
    editor.refresh_symbols();
    let index = editor
        .symbols()
        .unwrap()
        .entries
        .iter()
        .position(|row| row.name == "_target" && matches!(row.target, SymbolTarget::ImportSlot(_)))
        .unwrap();
    editor.dispatch(Command::GotoSymbol(index)).unwrap();
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Code))
        .unwrap();
    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Hex))
        .unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    for expected in [f::CODE, next_call] {
        let target = FileOffset::new(expected as u64);
        let mut actual = None;
        for _ in 0..1024 {
            if let Some(progress) = editor.step_search(16).unwrap()
                && !matches!(progress, crate::SearchProgress::Pending { .. })
            {
                actual = Some(progress);
                break;
            }
        }
        assert_eq!(actual, Some(crate::SearchProgress::Found(target)));
        assert_eq!(editor.cursor(), target);
        editor.dispatch(Command::NextReference).unwrap();
    }
    editor.cancel_search();
    for expected in [next_call, f::CODE, next_call] {
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor().get(), expected as u64);
    }
}

#[test]
fn chained_macho32_binds_and_rebases_with_its_declared_width() {
    use dyld_fixture as f;
    let (image, table) = inspect(f::modern(3)).unwrap();
    let binding = named(&table, "_target");
    assert_eq!(binding.record.len, 4);
    assert!(binding.detail.contains("pointer addend 63"));
    assert_eq!(
        binding.target.file_offset(&image).unwrap().get(),
        f::SLOT as u64
    );
    let rebase = named(&table, "Rebase");
    assert_eq!(rebase.record.offset.get(), (f::SLOT + 4) as u64);
    assert_eq!(
        rebase.target.file_offset(&image).unwrap().get(),
        f::CODE as u64
    );
}

#[test]
fn editing_a_chained_word_invalidates_a_previously_checked_slot() {
    use dyld_fixture as f;
    let mut editor = Editor::new(Document::new(MemorySource::new(f::modern(6))), false);
    editor.refresh_symbols();
    let id = editor
        .symbols()
        .unwrap()
        .entries
        .iter()
        .position(|record| matches!(record.target, SymbolTarget::ImportSlot(_)))
        .unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(f::SLOT as u64), &[7])
        .unwrap();
    assert!(editor.symbols().is_none());
    editor.refresh_symbols();
    let table = editor.symbols().unwrap();
    assert!(
        table
            .notes
            .iter()
            .any(|note| note.contains("chained bind import ordinal"))
    );
    assert!(
        !table
            .entries
            .iter()
            .any(|entry| matches!(entry.target, SymbolTarget::ImportSlot(_)))
    );
    assert!(editor.dispatch(Command::GotoSymbol(id)).is_err());
}

#[test]
fn every_stored_nlist_entry_has_a_symtab_row() {
    let bytes = crate::macho_fixtures::object(0x0100_0007, false, &[]);
    let mut document = Document::new(MemorySource::new(bytes));
    let image = formats::inspect(&mut document, None).unwrap().unwrap();
    let table = crate::symbols::inspect(&mut document, &image).unwrap();
    let rows = table.macho_rows();
    assert!(!rows.is_empty());
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(row.index, index as u64);
        if let Some(symbol) = row.symbol {
            assert_eq!(table.entries[symbol].name, row.name);
            assert_eq!(table.entries[symbol].record, row.record);
        }
    }
}
