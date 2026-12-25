//! Small PE images assembled from documented fields. No program binaries or
//! third-party fixture data are distributed.

use super::*;
use crate::formats::{self, AddressError};
use crate::symbols::{MAX_SYMBOL_TEXT_BYTES, PeRawImport, PeRawImportCell, PeRawImportEntry};
use crate::{Command, Document, FileOffset, MemorySource};

const OPTIONAL: usize = 0x98;

fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put64(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

fn text(bytes: &mut [u8], at: usize, value: &[u8]) {
    bytes[at..at + value.len()].copy_from_slice(value);
    bytes[at + value.len()] = 0;
}

fn dir(bytes: &mut [u8], bits: u8, index: usize, rva: u32, size: u32) {
    let at = OPTIONAL + if bits == 64 { 112 } else { 96 } + index * 8;
    put32(bytes, at, rva);
    put32(bytes, at + 4, size);
}

fn set_thunk(bytes: &mut [u8], bits: u8, at: usize, value: u64) {
    if bits == 64 {
        put64(bytes, at, value);
    } else {
        put32(bytes, at, value as u32);
    }
}

fn base(bits: u8) -> u64 {
    if bits == 64 { 0x1_4000_0000 } else { 0x40_0000 }
}

fn resize_section(bytes: &mut Vec<u8>, bits: u8, size: u32) {
    bytes.resize(0x200 + size as usize, 0);
    let section = OPTIONAL + if bits == 64 { 240 } else { 224 };
    put32(bytes, section + 8, size);
    put32(bytes, section + 16, size);
    put32(
        bytes,
        OPTIONAL + 56,
        0x1000 + size.div_ceil(0x1000) * 0x1000,
    );
}

fn fixture(bits: u8) -> Vec<u8> {
    let mut bytes = vec![0; 0xa00];
    bytes[..2].copy_from_slice(b"MZ");
    put32(&mut bytes, 0x3c, 0x80);
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    put16(&mut bytes, 0x84, if bits == 64 { 0x8664 } else { 0x14c });
    put16(&mut bytes, 0x86, 1);
    let optional_size = if bits == 64 { 240 } else { 224 };
    put16(&mut bytes, 0x94, optional_size);
    put16(&mut bytes, OPTIONAL, if bits == 64 { 0x20b } else { 0x10b });
    put32(&mut bytes, OPTIONAL + 16, 0x1600);
    if bits == 64 {
        put64(&mut bytes, OPTIONAL + 24, base(bits));
    } else {
        put32(&mut bytes, OPTIONAL + 28, base(bits) as u32);
    }
    put32(&mut bytes, OPTIONAL + 32, 0x1000);
    put32(&mut bytes, OPTIONAL + 36, 0x200);
    put32(&mut bytes, OPTIONAL + 56, 0x2000);
    put32(&mut bytes, OPTIONAL + 60, 0x200);
    put32(&mut bytes, OPTIONAL + if bits == 64 { 108 } else { 92 }, 16);
    let section = OPTIONAL + usize::from(optional_size);
    bytes[section..section + 5].copy_from_slice(b".data");
    put32(&mut bytes, section + 8, 0x800);
    put32(&mut bytes, section + 12, 0x1000);
    put32(&mut bytes, section + 16, 0x800);
    put32(&mut bytes, section + 20, 0x200);
    put32(&mut bytes, section + 36, 0xc000_0040);

    dir(&mut bytes, bits, 0, 0x1000, 0x180);
    put32(&mut bytes, 0x20c, 0x10c0);
    put32(&mut bytes, 0x210, 7);
    put32(&mut bytes, 0x214, 5);
    put32(&mut bytes, 0x218, 4);
    put32(&mut bytes, 0x21c, 0x1040);
    put32(&mut bytes, 0x220, 0x1060);
    put32(&mut bytes, 0x224, 0x1070);
    for (index, value) in [0x1600, 0x1610, 0x1100, 0, 0x1620].into_iter().enumerate() {
        put32(&mut bytes, 0x240 + index * 4, value);
    }
    for (index, (name_rva, ordinal_index)) in [(0x1080, 0), (0x1086, 0), (0x108c, 2), (0x1096, 4)]
        .into_iter()
        .enumerate()
    {
        put32(&mut bytes, 0x260 + index * 4, name_rva);
        put16(&mut bytes, 0x270 + index * 2, ordinal_index);
    }
    text(&mut bytes, 0x280, b"Alias");
    text(&mut bytes, 0x286, b"Alpha");
    text(&mut bytes, 0x28c, b"Forwarded");
    text(&mut bytes, 0x296, b"Zulu");
    text(&mut bytes, 0x2c0, b"fixture.dll");
    text(&mut bytes, 0x300, b"other.#12");

    dir(&mut bytes, bits, 1, 0x1200, 40);
    put32(&mut bytes, 0x400, 0x1300);
    put32(&mut bytes, 0x40c, 0x1380);
    put32(&mut bytes, 0x410, 0x1340);
    let width = if bits == 64 { 8 } else { 4 };
    let ordinal_flag = if bits == 64 { 1u64 << 63 } else { 1u64 << 31 };
    for at in [0x500, 0x540] {
        set_thunk(&mut bytes, bits, at, 0x13a0);
        set_thunk(&mut bytes, bits, at + width, ordinal_flag | 0xfedc);
    }
    text(&mut bytes, 0x580, b"KERNEL32.dll");
    put16(&mut bytes, 0x5a0, 17);
    text(&mut bytes, 0x5a2, b"CreateFileA");
    bytes[0x800] = 0xc3;
    bytes
}

fn loaded(bytes: Vec<u8>) -> (Document<MemorySource>, Executable) {
    let mut document = Document::new(MemorySource::new(bytes));
    let image = formats::inspect(&mut document, None).unwrap().unwrap();
    (document, image)
}

fn inspect(bytes: Vec<u8>) -> Result<SymbolTable, FormatError> {
    let (mut document, image) = loaded(bytes);
    super::super::inspect(&mut document, &image)
}

/// The export directory cannot be read. A note says why, the imports stay.
fn invalid_exports(bytes: Vec<u8>, expected: &str) {
    let table = inspect(bytes).unwrap();
    assert!(table.pe_exports().is_empty());
    assert!(
        table
            .entries
            .iter()
            .all(|symbol| symbol.kind != SymbolKind::Export)
    );
    let note = table.empty_list_note(Some(SymbolKind::Export)).unwrap();
    assert!(note.starts_with("PE export directory: "), "{note}");
    assert!(note.contains(expected), "{note}");
}

fn invalid_code_imports(bytes: Vec<u8>, expected: &str) {
    let (mut document, image) = loaded(bytes);
    let mut reader = super::super::relocation_reader(&mut document, &image).unwrap();
    let error = code_imports(&mut reader, &image).unwrap_err();
    assert!(matches!(error, FormatError::Invalid { .. }), "{error}");
    assert!(error.to_string().contains(expected), "{error}");
}

#[test]
fn zero_size_pe_tables_show_the_checked_records_without_granting_loader_targets() {
    for bits in [32, 64] {
        let mut bytes = fixture(bits);
        dir(&mut bytes, bits, 0, 0x1000, 0);
        dir(&mut bytes, bits, 1, 0x1200, 0);
        invalid_code_imports(bytes.clone(), "incomplete PE symbol directory");
        let (mut document, image) = loaded(bytes.clone());
        let revision = document.revision().unwrap();
        let rows = image.inspect_pe_symbol_rows(&mut document, None).unwrap();
        assert!(rows.exports && rows.imports);
        let table = super::super::inspect(&mut document, &image).unwrap();
        let symbol = |key| table.entries.iter().find(|row| row.name == key).unwrap();
        let import = symbol("CreateFileA");
        assert_eq!(import.kind, SymbolKind::Import);
        assert_eq!(import.record.offset.get(), 0x500);
        let forwarder = symbol("Forwarded");
        assert_eq!(forwarder.record.offset.get(), 0x248);
        assert_eq!(forwarder.target, SymbolTarget::Unavailable);
        assert!(
            table
                .notes
                .iter()
                .any(|note| note.contains("no declared size"))
        );
        assert!(
            table
                .notes
                .iter()
                .any(|note| note.contains("checked prefix"))
        );
        assert_eq!(document.revision().unwrap(), revision);
        let mut read = vec![0; bytes.len()];
        document.read_at(FileOffset::new(0), &mut read).unwrap();
        assert_eq!(read, bytes);
        assert!(!document.is_dirty());
    }
}

#[test]
fn pe_summary_counts_only_file_backed_rows_within_the_declared_tables() {
    for bits in [32, 64] {
        let mut bytes = fixture(bits);
        // A later ordinal counts even when the first two slots are holes.
        bytes[0x240..0x248].fill(0);
        let (mut document, image) = loaded(bytes.clone());
        assert!(
            image
                .inspect_pe_symbol_rows(&mut document, None)
                .unwrap()
                .exports
        );
        // A size of one cannot cover a descriptor. A zero size can never
        // recover a descriptor that crosses the end of the section.
        for (rva, size) in [(0x1200, 1), (0x17ff, 0), (u32::MAX, 0)] {
            dir(&mut bytes, bits, 1, rva, size);
            dir(&mut bytes, bits, 0, rva, size);
            let (mut document, image) = loaded(bytes.clone());
            let rows = image.inspect_pe_symbol_rows(&mut document, None).unwrap();
            assert!(!rows.imports && !rows.exports);
        }
    }
}

#[test]
fn goto_with_the_name_of_a_forwarded_export_opens_the_forwarder() {
    for bits in [32, 64] {
        let source = MemorySource::new(fixture(bits));
        let mut editor = crate::Editor::new(Document::new(source), false);
        editor
            .dispatch(Command::SetMode(crate::ViewMode::Code))
            .unwrap();
        editor.goto_expression("Forwarded").unwrap();
        assert_eq!(editor.mode(), crate::ViewMode::Hex);
        let mut text = [0; 9];
        let cursor = editor.cursor();
        editor.document_mut().read_at(cursor, &mut text).unwrap();
        assert_eq!(&text, b"other.#12");
    }
}

#[test]
fn pe32_and_pe64_keep_aliases_ordinals_forwarders_and_iat_slots_distinct() {
    for bits in [32, 64] {
        let (mut document, image) = loaded(fixture(bits));
        let table = super::super::inspect(&mut document, &image).unwrap();
        let names: Vec<_> = table
            .entries
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "Alias",
                "Alpha",
                "Forwarded",
                "Zulu",
                "#8",
                "CreateFileA",
                "#65244"
            ]
        );
        assert_eq!(table.entries[0].ordinal, Some(7));
        assert_eq!(table.entries[1].ordinal, Some(7));
        assert_eq!(table.entries[0].record, table.entries[1].record);
        assert_eq!(table.entries[0].record.offset, FileOffset::new(0x240));
        assert_eq!(table.entries[0].record.len, 4);
        assert_eq!(table.entries[0].library.as_deref(), Some("fixture.dll"));
        assert_eq!(
            table.entries[0].target,
            SymbolTarget::Virtual(VirtualAddress::new(base(bits) + 0x1600))
        );
        assert_eq!(
            table.entries[0].target.file_offset(&image).unwrap(),
            FileOffset::new(0x800)
        );
        assert_eq!(
            table.entries[2].target,
            SymbolTarget::PeExportForwarder(crate::formats::FileRange {
                offset: FileOffset::new(0x300),
                len: 10,
            })
        );
        assert!(table.entries[2].detail.contains("other.#12"));
        assert_eq!(
            table.entries[2].target.file_offset(&image),
            Err(AddressError::Unmapped)
        );
        assert_eq!(table.entries[4].ordinal, Some(8));
        let exports = table.pe_exports();
        assert_eq!(exports.len(), 5);
        assert_eq!(exports[0].rva, exports[1].rva);
        assert!(exports[0].has_name && exports[1].has_name);
        assert_eq!(exports[2].symbol_index, 2);
        assert_eq!(exports[2].forwarder.as_deref(), Some("other.#12"));
        assert!(!exports[4].has_name);
        assert!(exports[4].forwarder.is_none());
        let imported = &table.entries[5];
        assert_eq!(imported.kind, SymbolKind::Import);
        assert_eq!(imported.library.as_deref(), Some("KERNEL32.dll"));
        assert_eq!(imported.ordinal, None);
        assert!(imported.detail.contains("hint 17"));
        assert_eq!(imported.record.offset, FileOffset::new(0x500));
        assert_eq!(imported.record.len, if bits == 64 { 8 } else { 4 });
        assert_eq!(
            imported.target,
            SymbolTarget::ImportSlot(VirtualAddress::new(base(bits) + 0x1340))
        );
        assert_eq!(
            imported.target.file_offset(&image).unwrap(),
            FileOffset::new(0x540)
        );
        assert_eq!(table.entries[6].ordinal, Some(0xfedc));
    }
}

#[test]
fn absent_directories_remain_an_empty_documented_result() {
    let mut bytes = fixture(64);
    dir(&mut bytes, 64, 0, 0, 0);
    dir(&mut bytes, 64, 1, 0, 0);
    let table = inspect(bytes).unwrap();
    assert!(table.entries.is_empty());
    assert!(table.notes.iter().any(|note| note.contains("debug/PDB")));
}

#[test]
fn unbound_iat_is_a_valid_fallback_when_the_lookup_table_is_absent() {
    for bits in [32, 64] {
        let mut bytes = fixture(bits);
        put32(&mut bytes, 0x400, 0);
        let table = inspect(bytes).unwrap();
        assert_eq!(table.entries[5].name, "CreateFileA");
        assert_eq!(table.entries[5].record.offset, FileOffset::new(0x540));
        assert!(
            table
                .notes
                .iter()
                .any(|note| note.contains("validated unbound IAT"))
        );
    }
}

#[test]
fn bound_iat_with_an_intact_lookup_table_never_becomes_a_code_target() {
    for bits in [32, 64] {
        let mut bytes = fixture(bits);
        put32(&mut bytes, 0x404, 1);
        set_thunk(&mut bytes, bits, 0x540, 0x7654_3210);
        let table = inspect(bytes).unwrap();
        assert_eq!(table.entries[5].name, "CreateFileA");
        assert_eq!(
            table.entries[5].target,
            SymbolTarget::ImportSlot(VirtualAddress::new(base(bits) + 0x1340))
        );
        assert!(
            table
                .notes
                .iter()
                .any(|note| note.contains("binding/forwarder-chain"))
        );
    }
}

#[test]
fn bound_only_imports_delay_imports_and_coff_symbols_have_explicit_gaps() {
    let mut bytes = fixture(64);
    put32(&mut bytes, 0x400, 0);
    put32(&mut bytes, 0x404, u32::MAX);
    put64(&mut bytes, 0x540, 0x0000_7fff_1234_5678);
    dir(&mut bytes, 64, 11, 0xffff_ffff, 32);
    dir(&mut bytes, 64, 13, 0xffff_ffff, 32);
    put32(&mut bytes, 0x8c, 0xffff_ffff);
    put32(&mut bytes, 0x90, 10);
    let table = inspect(bytes).unwrap();
    assert!(
        table
            .entries
            .iter()
            .all(|symbol| symbol.kind != SymbolKind::Import)
    );
    for term in ["bound-only", "bound-import directory", "delay-load", "COFF"] {
        assert!(
            table.notes.iter().any(|note| note.contains(term)),
            "missing {term}"
        );
    }
}

#[test]
fn reserved_import_bits_and_disguised_bound_addresses_are_rejected() {
    for bits in [32, 64] {
        let mut bytes = fixture(bits);
        let flag = if bits == 64 { 1u64 << 63 } else { 1u64 << 31 };
        set_thunk(&mut bytes, bits, 0x500, flag | 0x1_0000);
        let table = inspect(bytes.clone()).unwrap();
        assert!(
            table
                .entries
                .iter()
                .any(|row| row.name == "Alpha" && row.kind == SymbolKind::Export)
        );
        invalid_code_imports(bytes, "reserved bits");
    }
    let mut bytes = fixture(64);
    put64(&mut bytes, 0x500, 0x0000_7fff_1234_5678);
    invalid_code_imports(bytes, "reserved bits or bound address");
    let mut bytes = fixture(32);
    put32(&mut bytes, 0x400, 0);
    put32(&mut bytes, 0x540, 0x7000_0000);
    invalid_code_imports(bytes, "unmapped");
}

#[test]
fn descriptors_lookup_tables_and_iats_require_bounded_terminators() {
    let mut bytes = fixture(32);
    dir(&mut bytes, 32, 1, 0x1200, 20);
    invalid_code_imports(bytes, "unterminated PE import directory");
    let mut bytes = fixture(32);
    put32(&mut bytes, 0x548, 1);
    invalid_code_imports(bytes, "IAT lacks its matching terminator");
    let mut bytes = fixture(32);
    put32(&mut bytes, 0x400, 0x17fc);
    put32(&mut bytes, 0x9fc, 0x8000_0007);
    invalid_code_imports(bytes, "unmapped");
    let mut bytes = fixture(64);
    put32(&mut bytes, 0x400, 0x17fc);
    invalid_code_imports(bytes, "no contiguous file bytes");
    let mut bytes = fixture(64);
    put32(&mut bytes, 0x410, 0);
    invalid_code_imports(bytes, "missing PE import address table");
}

#[test]
fn export_counts_ordinals_and_rva_ranges_are_checked_before_allocation() {
    for field in [0x214, 0x218] {
        let mut bytes = fixture(64);
        put32(&mut bytes, field, MAX_SYMBOLS as u32 + 1);
        invalid_exports(bytes, "symbol table entries");
    }
    let mut bytes = fixture(32);
    put32(&mut bytes, 0x210, u32::MAX);
    invalid_exports(bytes, "ordinal overflow");
    let mut bytes = fixture(64);
    dir(&mut bytes, 64, 1, 0xffff_fff0, 40);
    invalid_code_imports(bytes, "RVA span exceeds 32 bits");
}

#[test]
fn one_damaged_export_keeps_the_other_rows() {
    // A name whose ordinal does not exist has no row.
    let mut bytes = fixture(32);
    put16(&mut bytes, 0x270, 5);
    let table = inspect(bytes).unwrap();
    let names: Vec<_> = table.entries[..4].iter().map(|row| &row.name).collect();
    assert_eq!(names, ["Alpha", "Forwarded", "Zulu", "#8"]);
    assert!(
        table
            .notes
            .iter()
            .any(|note| note.contains("ordinal outside the address table"))
    );

    // An address outside the address space has no target.
    let mut bytes = fixture(32);
    put32(&mut bytes, 0x250, u32::MAX);
    let table = inspect(bytes).unwrap();
    assert_eq!(table.entries[3].name, "Zulu");
    assert_eq!(table.entries[3].target, SymbolTarget::Unavailable);
    assert!(
        table.entries[3]
            .detail
            .contains("virtual address exceeds 32 bits")
    );
    assert_ne!(table.entries[0].target, SymbolTarget::Unavailable);

    // The library name is only a label.
    let mut bytes = fixture(32);
    put32(&mut bytes, 0x20c, u32::MAX);
    let table = inspect(bytes).unwrap();
    assert_eq!(table.pe_exports().len(), 5);
    assert_eq!(table.entries[0].library, None);
}

#[test]
fn an_export_name_that_cannot_be_read_leaves_a_blank_row_and_no_code_label() {
    // Unterminated, unmapped and empty names, as in HIEW 8.63.
    for (rva, reason) in [
        (0x17ff, "unterminated symbol name"),
        (0x9000, "unmapped"),
        (0x1085, "empty PE symbol name"),
    ] {
        let mut bytes = fixture(32);
        put32(&mut bytes, 0x26c, rva);
        bytes[0x9ff] = b'A';
        let (mut document, image) = loaded(bytes);
        let table = super::super::inspect(&mut document, &image).unwrap();
        let exports = table.pe_exports();
        assert_eq!(exports.len(), 5);
        assert!(!exports[3].has_name && exports[3].unreadable_name);
        assert!(exports[4].symbol_index == 4 && !exports[4].unreadable_name);
        let row = &table.entries[3];
        assert_eq!((row.name.as_str(), row.ordinal), ("#11", Some(11)));
        assert_eq!(
            row.target,
            SymbolTarget::Virtual(VirtualAddress::new(base(32) + 0x1620))
        );
        assert!(row.detail.contains(reason), "{}", row.detail);

        let mut reader = super::super::relocation_reader(&mut document, &image).unwrap();
        let labels = code_exports(&mut reader, &image).unwrap();
        let labels: Vec<_> = labels
            .iter()
            .map(|(offset, label)| (offset.get(), label.name.as_str()))
            .collect();
        // `Alias` comes before `Alpha` in lexical order.
        assert_eq!(labels, [(0x800, "Alias"), (0x810, "#8")]);
    }
}

#[test]
fn an_import_name_that_cannot_be_read_keeps_the_other_slots() {
    for bits in [32, 64] {
        let width = u64::from(bits / 8);
        let mut bytes = fixture(bits);
        set_thunk(&mut bytes, bits, 0x500, 0x9000);
        let (mut document, image) = loaded(bytes);
        let table = super::super::inspect(&mut document, &image).unwrap();
        let import = &table.entries[5];
        assert_eq!(
            (import.name.as_str(), import.kind),
            ("<n/a>", SymbolKind::Import)
        );
        assert!(import.detail.contains("name unavailable"));
        let slot = VirtualAddress::new(base(bits) + 0x1340);
        assert_eq!(import.target, SymbolTarget::ImportSlot(slot));
        assert_eq!(table.entries[6].name, "#65244");

        // Code has a label for the readable slot only.
        let mut reader = super::super::relocation_reader(&mut document, &image).unwrap();
        let slots = code_imports(&mut reader, &image).unwrap();
        assert!(slots[&slot].is_none());
        let next = VirtualAddress::new(slot.get() + width);
        assert_eq!(slots[&next].as_ref().unwrap().name, "#65244");
    }
}

#[test]
fn an_unmapped_lookup_table_falls_back_to_the_unbound_address_table() {
    for bits in [32, 64] {
        let mut bytes = fixture(bits);
        put32(&mut bytes, 0x400, 0x9000);
        let table = inspect(bytes.clone()).unwrap();
        assert_eq!(table.entries[5].name, "CreateFileA");
        assert_eq!(table.entries[5].record.offset, FileOffset::new(0x540));
        assert!(
            table
                .notes
                .iter()
                .any(|note| note.contains("unmapped lookup table"))
        );
        // A bound address table stores addresses, not names.
        put32(&mut bytes, 0x404, 1);
        invalid_code_imports(bytes, "unmapped");
    }
}

#[test]
fn names_stop_before_an_interior_mapping_overlap() {
    for (value, valid) in [(b"A".as_slice(), true), (b"AB".as_slice(), false)] {
        let mut bytes = fixture(64);
        put32(&mut bytes, 0x260, 0x1400);
        text(&mut bytes, 0x600, value);
        let (mut document, mut image) = loaded(bytes);
        let mut overlap = image.regions.last().unwrap().clone();
        overlap.address = VirtualAddress::new(base(64) + 0x1402);
        overlap.memory_size = 2;
        overlap.file.offset = FileOffset::new(0x900);
        overlap.file.len = 2;
        image.regions.push(overlap);
        let result = super::super::inspect(&mut document, &image);
        if valid {
            assert_eq!(result.unwrap().entries[0].name, "A");
        } else {
            let row = &result.unwrap().entries[0];
            assert_eq!(row.name, "#7");
            assert!(row.detail.contains("unterminated symbol name"));
        }
    }
}

#[test]
fn name_budget_accepts_its_boundary_and_cuts_a_longer_name() {
    let mut bytes = fixture(64);
    resize_section(&mut bytes, 64, 0x3000);
    put32(&mut bytes, 0x260, 0x2000);
    let end = 0x1200 + MAX_SYMBOL_NAME_BYTES;
    bytes[0x1200..end].fill(b'A');
    let name = inspect(bytes.clone()).unwrap().entries[0].name.clone();
    assert_eq!(name, "A".repeat(MAX_SYMBOL_NAME_BYTES));
    bytes[end] = b'A';
    let name = inspect(bytes).unwrap().entries[0].name.clone();
    assert_eq!(name.len(), MAX_SYMBOL_NAME_BYTES);
    assert!(name.ends_with("AA..."));
}

#[test]
fn unmapped_and_zero_fill_exports_preserve_addresses_without_fabricating_offsets() {
    let mut bytes = fixture(64);
    put32(&mut bytes, 0x250, 0x3000);
    let (mut document, image) = loaded(bytes);
    let table = super::super::inspect(&mut document, &image).unwrap();
    assert_eq!(
        table.entries[3].target,
        SymbolTarget::Virtual(VirtualAddress::new(base(64) + 0x3000))
    );
    assert_eq!(
        table.entries[3].target.file_offset(&image),
        Err(AddressError::Unmapped)
    );

    let mut bytes = fixture(64);
    put32(&mut bytes, OPTIONAL + 240 + 8, 0x900);
    put32(&mut bytes, 0x250, 0x1800);
    let (mut document, image) = loaded(bytes);
    let table = super::super::inspect(&mut document, &image).unwrap();
    assert!(table.entries[3].target.file_offset(&image).is_err());
}

#[test]
fn holes_are_skipped_but_a_named_empty_export_is_explicitly_unavailable() {
    let mut bytes = fixture(32);
    put32(&mut bytes, 0x250, 0);
    let table = inspect(bytes).unwrap();
    assert_eq!(table.entries[3].name, "Zulu");
    assert_eq!(table.entries[3].target, SymbolTarget::Unavailable);
    assert!(
        table
            .notes
            .iter()
            .any(|note| note.contains("empty address-table entry"))
    );
    assert!(
        !table
            .entries
            .iter()
            .any(|symbol| symbol.ordinal == Some(10))
    );
}

#[test]
fn records_remain_global_when_a_pe_is_inspected_in_a_nonzero_slice() {
    let (original, mut image) = loaded(fixture(64));
    let mut bytes = vec![0; 0x300];
    bytes.extend_from_slice(original.source().as_slice());
    image.slice.offset = FileOffset::new(0x300);
    for region in &mut image.regions {
        region.file.offset = FileOffset::new(region.file.offset.get() + 0x300);
        region.header.offset = FileOffset::new(region.header.offset.get() + 0x300);
    }
    let mut document = Document::new(MemorySource::new(bytes));
    let table = super::super::inspect(&mut document, &image).unwrap();
    assert_eq!(table.entries[0].record.offset, FileOffset::new(0x540));
    assert_eq!(table.entries[5].record.offset, FileOffset::new(0x800));
    assert_eq!(
        table.entries[5].target.file_offset(&image).unwrap(),
        FileOffset::new(0x840)
    );
}

#[test]
fn alias_expansion_cannot_exceed_the_retained_text_budget() {
    const ALIASES: usize = MAX_SYMBOL_TEXT_BYTES / MAX_SYMBOL_NAME_BYTES + 1;
    let mut bytes = fixture(64);
    resize_section(&mut bytes, 64, 0x4_0000);
    dir(&mut bytes, 64, 0, 0x1000, 0x100);
    dir(&mut bytes, 64, 1, 0, 0);
    put32(&mut bytes, 0x20c, 0);
    put32(&mut bytes, 0x214, 1);
    put32(&mut bytes, 0x218, ALIASES as u32);
    put32(&mut bytes, 0x220, 0x2000);
    put32(&mut bytes, 0x224, 0x2_4000);
    for index in 0..ALIASES {
        put32(&mut bytes, 0x1200 + index * 4, 0x3_8000);
        put16(&mut bytes, 0x2_3200 + index * 2, 0);
    }
    bytes[0x3_7200..0x3_7200 + MAX_SYMBOL_NAME_BYTES].fill(b'A');
    invalid_exports(bytes, "symbol text bytes");
}

#[test]
fn named_aliases_and_ordinal_only_exports_share_the_row_budget() {
    let mut bytes = fixture(64);
    resize_section(&mut bytes, 64, 0x34_0000);
    dir(&mut bytes, 64, 0, 0x1000, 0x100);
    dir(&mut bytes, 64, 1, 0, 0);
    put32(&mut bytes, 0x20c, 0);
    put32(&mut bytes, 0x214, 2);
    put32(&mut bytes, 0x218, MAX_SYMBOLS as u32);
    put32(&mut bytes, 0x220, 0x2000);
    put32(&mut bytes, 0x224, 0x21_0000);
    for index in 0..MAX_SYMBOLS {
        put32(&mut bytes, 0x1200 + index * 4, 0x32_0000);
        put16(&mut bytes, 0x20_f200 + index * 2, 0);
    }
    text(&mut bytes, 0x31_f200, b"A");
    invalid_exports(bytes, "symbols exceeds limit");
}

#[test]
fn an_export_list_holds_every_ordinal() {
    struct Counted(MemorySource, usize);
    impl ByteSource for Counted {
        fn len(&self) -> u64 {
            self.0.len()
        }

        fn read_at(&mut self, offset: FileOffset, bytes: &mut [u8]) -> std::io::Result<usize> {
            self.1 += 1;
            self.0.read_at(offset, bytes)
        }
    }

    // The ordinal table stores 16-bit indexes, so 65,536 names are possible.
    const COUNT: usize = 0x1_0000;
    let mut bytes = fixture(32);
    resize_section(&mut bytes, 32, 0x10_0000);
    dir(&mut bytes, 32, 1, 0, 0);
    put32(&mut bytes, 0x214, COUNT as u32);
    put32(&mut bytes, 0x218, COUNT as u32);
    put32(&mut bytes, 0x21c, 0x1_0000);
    put32(&mut bytes, 0x220, 0x5_0000);
    put32(&mut bytes, 0x224, 0x9_0000);
    for index in 0..COUNT {
        put32(&mut bytes, 0xf200 + index * 4, 0x1600);
        put32(&mut bytes, 0x4_f200 + index * 4, 0x1086);
        put16(&mut bytes, 0x8_f200 + index * 2, index as u16);
    }
    let mut document = Document::new(Counted(MemorySource::new(bytes), 0));
    let image = crate::formats::inspect(&mut document, None)
        .unwrap()
        .unwrap();
    let opening = document.source().1;
    let table = super::super::inspect(&mut document, &image).unwrap();
    assert_eq!(table.pe_exports().len(), COUNT);
    assert_eq!(table.entries[COUNT - 1].ordinal, Some(COUNT as u64 + 6));
    // A native source checks the file on every read.
    let reads = document.source().1 - opening;
    assert!(reads < 1000, "{reads}");
}

#[test]
fn repeated_bound_descriptors_cannot_exceed_symbol_budgets() {
    const DLLS: usize = MAX_SYMBOL_TEXT_BYTES / MAX_SYMBOL_NAME_BYTES + 8;
    let mut bytes = fixture(64);
    resize_section(&mut bytes, 64, 0xc_0000);
    bytes[0x200..].fill(0);
    dir(&mut bytes, 64, 0, 0, 0);
    dir(&mut bytes, 64, 1, 0x1000, (DLLS as u32 + 1) * 20);
    for index in 0..DLLS {
        let at = 0x200 + index * 20;
        put32(&mut bytes, at + 4, 1);
        put32(&mut bytes, at + 12, 0xb_0000);
    }
    bytes[0xa_f200..0xa_f200 + MAX_SYMBOL_NAME_BYTES].fill(b'A');
    assert!(matches!(
        inspect(bytes),
        Err(FormatError::Limit {
            resource: "symbol read bytes" | "symbol text bytes",
            ..
        })
    ));
}

#[path = "../../../../tests/fixtures/pe_loader.rs"]
mod loader_fixture;

/// The rows of the stored import tables in a compact form.
fn raw_rows(bytes: Vec<u8>) -> Vec<String> {
    let (mut document, image) = loaded(bytes);
    let cell = |cell: Option<PeRawImportCell>| {
        cell.map_or_else(
            || "-".to_owned(),
            |cell| {
                format!(
                    "{:X}+{}={:X}",
                    cell.record.offset.get(),
                    cell.record.len,
                    cell.value
                )
            },
        )
    };
    crate::symbols::inspect_pe_raw_imports(&mut document, &image)
        .unwrap()
        .into_iter()
        .map(|row| match row {
            PeRawImport::Descriptor {
                kind,
                index,
                record,
                words,
                name,
            } => format!(
                "{kind:?} {index} {:X}+{} {words:X?} {}",
                record.offset.get(),
                record.len,
                name.map_or("-".into(), |(name, _)| name)
            ),
            PeRawImport::Slot {
                index,
                lookup,
                address,
                entry,
            } => format!(
                "{index} {} {} {}",
                cell(lookup),
                cell(address),
                match entry {
                    PeRawImportEntry::Name { hint, name, .. } => format!("{hint} {name}"),
                    PeRawImportEntry::Ordinal(ordinal) => format!("#{ordinal}"),
                    PeRawImportEntry::Unnamed(reason) => format!("? {reason}"),
                }
            ),
            PeRawImport::Problem(text) => format!("! {text}"),
        })
        .collect()
}

const BOUND_SLOT: u64 = loader_fixture::BASE + 0x1046;

#[test]
fn raw_import_rows_keep_stored_fields_and_both_tables_in_each_width() {
    for bits in [32, 64] {
        let width = usize::from(bits / 8);
        let ordinal = (1u64 << (bits - 1)) | 17;
        for legacy in [false, true] {
            if legacy && bits == 64 {
                continue;
            }
            let base = if legacy { loader_fixture::BASE } else { 0 };
            let at = |file| base + u64::from(loader_fixture::rva(file));
            let rows = raw_rows(loader_fixture::with_ordinary_import(bits, legacy, false));
            assert_eq!(
                rows,
                [
                    "Ordinary 0 700+20 [1530, 0, 0, 1180, 1550] probe.dll".to_owned(),
                    format!("0 730+{width}=1590 750+{width}=1590 0 ordinary_symbol"),
                    format!(
                        "Delay 0 300+32 [{:X}, {:X}, {:X}, {:X}, {:X}, {:X}, {:X}, 12345678] probe.dll",
                        u32::from(!legacy),
                        at(0x380),
                        at(0x400),
                        at(0x450),
                        at(0x420),
                        at(0x480),
                        at(0x4b0),
                    ),
                    // The delay IAT keeps its own stored address.
                    format!(
                        "0 420+{width}={:X} 450+{width}={BOUND_SLOT:X} 7 named_symbol",
                        at(0x4e0)
                    ),
                    format!(
                        "1 {:X}+{width}={ordinal:X} {:X}+{width}={BOUND_SLOT:X} #17",
                        0x420 + width,
                        0x450 + width
                    ),
                ]
            );
        }
    }
}

#[test]
fn raw_import_rows_do_not_name_bound_addresses() {
    for bits in [32, 64] {
        let width = bits / 8;
        let rows = raw_rows(loader_fixture::with_ordinary_import(bits, false, true));
        assert_eq!(
            rows[0],
            "Ordinary 0 700+20 [0, FFFFFFFF, 0, 1180, 1550] probe.dll"
        );
        assert_eq!(
            rows[1],
            format!("0 - 750+{width}={BOUND_SLOT:X} ? bound address, no lookup table")
        );
    }
}

#[test]
fn raw_import_rows_stay_readable_next_to_damage() {
    for bits in [32, 64] {
        let width = usize::from(bits / 8);
        // A failed name keeps the descriptor and its slots.
        let rows = raw_rows(loader_fixture::with_empty_ordinary_dll_name(bits));
        assert_eq!(
            rows.iter()
                .filter(|row| row.starts_with("Ordinary"))
                .count(),
            3
        );
        assert!(
            rows.iter().any(|row| row.ends_with(" middle_fn")),
            "{rows:#?}"
        );

        // The value past the last import differs between the two tables.
        let rows = raw_rows(loader_fixture::with_unterminated_ordinary_iat(bits));
        assert!(
            rows.contains(&"! Slot 1: the lookup table ends, the IAT stores 1".to_owned()),
            "{rows:#?}"
        );
        assert!(rows.iter().any(|row| row.ends_with(" omega_fn")));

        // A lookup RVA outside the image ends this descriptor only.
        let mut bytes = loader_fixture::with_three_ordinary_imports(bits);
        put32(&mut bytes, loader_fixture::ORDINARY + 20, 0x00ff_0000);
        let rows = raw_rows(bytes);
        assert!(
            rows.iter().any(|row| row.starts_with("! Slot 0: ")),
            "{rows:#?}"
        );
        assert!(!rows.iter().any(|row| row.ends_with(" middle_fn")));
        assert!(rows.iter().any(|row| row.ends_with(" omega_fn")));

        // Reserved ordinal bits and a wild name RVA give no name.
        let mut bytes = loader_fixture::with_three_ordinary_imports(bits);
        set_thunk(&mut bytes, bits, 0x660, (1 << (bits - 1)) | 0x1_0011);
        set_thunk(&mut bytes, bits, 0x678, 0x00ff_0000);
        let rows = raw_rows(bytes);
        assert!(
            rows[1].ends_with("? reserved bits in the ordinal"),
            "{rows:#?}"
        );
        assert!(
            rows[3].ends_with("? the entry is not the RVA of a name"),
            "{rows:#?}"
        );

        // The declared directory ends before its terminator.
        let mut bytes = loader_fixture::with_three_ordinary_imports(bits);
        let directory = OPTIONAL + if bits == 64 { 112 } else { 96 };
        put32(&mut bytes, directory + 12, 40);
        let rows = raw_rows(bytes);
        assert!(
            rows[4].starts_with("! unterminated PE import directory at file offset 0x728"),
            "{rows:#?}"
        );
        assert!(rows[5].starts_with("Delay 0"));

        // Every slot has the same width, also at the end of the lookup table.
        assert!(rows[1].contains(&format!("+{width}=")));
    }
}

#[test]
fn raw_import_rows_are_bounded() {
    // A directory of nonzero descriptors ends at the row limit.
    let mut bytes = loader_fixture::image(32, false);
    let count = MAX_SYMBOLS as u32 + 8;
    let table = bytes.len();
    bytes.resize(table + count as usize * 20 + 0x200, 0);
    let section = OPTIONAL + 224;
    let size = (bytes.len() - 0x200) as u32;
    put32(&mut bytes, section + 8, size);
    put32(&mut bytes, section + 16, size);
    put32(&mut bytes, OPTIONAL + 56, 0x100_0000);
    dir(&mut bytes, 32, 1, loader_fixture::rva(table), count * 20);
    for index in 0..count as usize {
        put32(&mut bytes, table + index * 20 + 4, 1);
    }
    let rows = raw_rows(bytes);
    assert_eq!(rows.len(), MAX_SYMBOLS + 1);
    assert!(rows.last().unwrap().starts_with("! "), "{:?}", rows.last());
}

#[test]
fn pe_export_metadata_keeps_the_stored_forwarder_rva_and_optional_name() {
    for bits in [32, 64] {
        for named in [false, true] {
            let (mut document, image) = loaded(loader_fixture::with_sorted_exports(bits, named));
            let table = super::super::inspect(&mut document, &image).unwrap();
            let forwarder = table
                .pe_exports()
                .iter()
                .find(|entry| entry.forwarder.is_some())
                .unwrap();
            let row = &table.entries[forwarder.symbol_index];
            assert_eq!(row.ordinal, Some(2));
            assert_eq!(row.name, if named { "route" } else { "#2" });
            assert_eq!(forwarder.has_name, named);
            assert_eq!(forwarder.rva.get(), u64::from(loader_fixture::rva(0x790)));
            assert_eq!(forwarder.forwarder.as_deref(), Some("other.forward"));
            assert!(
                matches!(row.target, SymbolTarget::PeExportForwarder(range) if range.offset.get() == 0x790)
            );
            assert_eq!(row.target.file_offset(&image), Err(AddressError::Unmapped));
        }
    }
}

#[test]
fn coff_auxiliary_records_keep_their_owners_and_exact_file_spans() {
    use loader_fixture::coff_auxiliary as f;
    for bits in [32, 64] {
        let (mut document, image) = loaded(f::image(bits, false));
        let table = crate::symbols::inspect(&mut document, &image).unwrap();
        assert_eq!(
            table
                .entries
                .iter()
                .map(|symbol| symbol.name.as_str())
                .collect::<Vec<_>>(),
            [
                ".file", ".text", "function", "weak", ".bf", "unknown", "later", "last"
            ]
        );
        let cases = [
            (0, 1, vec![format!("File name: {}", f::FILE_NAME),
                "File name continuation".into(), "File name continuation".into()]),
            (1, 5, vec!["Section definition: length 1536, relocations 3, lines 0, checksum 0x1234, associated section 2, selection 5".into()]),
            (2, 7, vec!["Function definition: tag index 10, size 7, line-table FO 0x0, next function index 0".into()]),
            (3, 9, vec!["Weak external: fallback symbol index 6, search flags 0x3".into()]),
            (4, 11, vec![".bf: line 24, next function-begin index 0".into()]),
            (5, 13, vec!["Raw auxiliary record".into()]),
        ];
        for (index, first, details) in cases {
            let auxiliaries = table.coff_auxiliaries(index);
            assert_eq!(auxiliaries.len(), details.len());
            assert_eq!(
                table.entries[index].record.offset,
                FileOffset::new((f::TABLE + 18 * (first - 1)) as u64)
            );
            for (relative, (row, detail)) in auxiliaries.iter().zip(details).enumerate() {
                assert_eq!(
                    row.record.offset,
                    FileOffset::new((f::TABLE + 18 * (first + relative)) as u64)
                );
                assert_eq!(row.record.len, 18);
                assert_eq!(row.detail, detail);
            }
        }
        assert_eq!(
            table.entries[2].target.file_offset(&image),
            Ok(FileOffset::new(0x240))
        );
        assert_eq!(table.entries[3].target, SymbolTarget::Unavailable);
        assert!(table.coff_auxiliaries(6).is_empty());
        assert!(!document.is_dirty());
    }
}

#[test]
fn coff_damaged_owners_keep_raw_records_and_independent_definitions() {
    use loader_fixture::coff_auxiliary as f;
    for bits in [32, 64] {
        let original = f::with_damaged_owners(bits);
        let (mut document, image) = loaded(original.clone());
        let table = crate::symbols::inspect(&mut document, &image).unwrap();
        assert_eq!(table.entries.len(), 8);
        assert!(
            table
                .notes
                .iter()
                .any(|note| note.contains("long name is outside its string table"))
        );
        assert_eq!(table.entries[0].name, ".file");
        assert_eq!(table.coff_auxiliaries(0).len(), 3);
        let function = &table.entries[2];
        assert_eq!(function.name, "<COFF symbol 6>");
        assert_eq!(function.record.offset.get(), (f::TABLE + 18 * 6) as u64);
        assert_eq!(function.target, SymbolTarget::Unavailable);
        assert!(
            function
                .detail
                .contains("long name is outside its string table")
        );
        let auxiliary = &table.coff_auxiliaries(2)[0];
        assert_eq!(auxiliary.record.offset.get(), (f::TABLE + 18 * 7) as u64);
        assert_eq!(auxiliary.record.len, 18);
        assert_eq!(auxiliary.detail, "Raw auxiliary record");

        let later = &table.entries[6];
        assert_eq!(later.name, "later");
        assert_eq!(later.target, SymbolTarget::Unavailable);
        assert!(later.detail.contains("section ordinal is invalid"));
        let last = &table.entries[7];
        assert_eq!(last.name, "last");
        assert_eq!(last.target.file_offset(&image), Ok(FileOffset::new(0x200)));
        let mut bytes = vec![0; original.len()];
        document.read_at(FileOffset::new(0), &mut bytes).unwrap();
        assert_eq!(bytes, original);
        assert!(!document.is_dirty());
    }
}

#[test]
fn coff_auxiliary_overrun_keeps_the_owner_and_stops_before_the_string_table() {
    use loader_fixture::coff_auxiliary as f;
    for bits in [32, 64] {
        for (original, name, declared, available, target) in [
            (f::image(bits, true), "last", 1, 0, 0x200),
            (
                f::with_partial_auxiliary_group(bits),
                "long_final_symbol",
                3,
                2,
                0x280,
            ),
        ] {
            let (mut document, image) = loaded(original.clone());
            let table = crate::symbols::inspect(&mut document, &image).unwrap();
            assert_eq!(table.entries.len(), 8);
            assert_eq!(table.entries[6].name, "later");
            assert_eq!(table.coff_auxiliaries(0).len(), 3);
            let owner = &table.entries[7];
            assert_eq!(owner.name, name);
            assert_eq!(owner.record.offset, FileOffset::new(0xa0e));
            assert_eq!(owner.record.len, 18);
            assert_eq!(
                owner.target.file_offset(&image),
                Ok(FileOffset::new(target))
            );
            let auxiliaries = table.coff_auxiliaries(7);
            assert_eq!(auxiliaries.len(), available);
            for (record, offset) in auxiliaries.iter().zip([0xa20, 0xa32]) {
                assert_eq!(record.record.offset, FileOffset::new(offset));
                assert_eq!(record.record.len, 18);
                assert_eq!(record.detail, "Raw auxiliary record");
                let mut bytes = [0; 18];
                document.read_at(record.record.offset, &mut bytes).unwrap();
                assert_eq!(bytes, original[offset as usize..offset as usize + 18]);
            }
            assert!(owner.detail.contains("Incomplete auxiliary group"));
            assert!(table.notes.iter().any(|note| {
                note.contains(&format!(
                    "symbol 15 at FO A0E declares {declared} auxiliary records beyond the symbol table"
                ))
            }));
            assert!(!document.is_dirty());
        }
    }
}

#[test]
fn delay_imports_bound_dependencies_and_coff_definitions_keep_their_provenance() {
    use loader_fixture as f;
    for (bits, va) in [(32, false), (32, true), (64, false)] {
        let (mut document, image) = loaded(f::image(bits, va));
        let table = crate::symbols::inspect(&mut document, &image).unwrap();
        let row = |name| {
            table
                .entries
                .iter()
                .find(|entry| entry.name == name)
                .unwrap()
        };
        let width = u64::from(bits / 8);
        for (name, index, ordinal) in [("named_symbol", 0, None), ("#17", 1, Some(17))] {
            let entry = row(name);
            assert_eq!(entry.ordinal, ordinal);
            assert_eq!(entry.library.as_deref(), Some("probe.dll"));
            assert_eq!(entry.record.offset.get(), f::LOOKUP as u64 + index * width);
            assert_eq!(entry.record.len, width);
            assert_eq!(
                entry.target.file_offset(&image).unwrap().get(),
                f::IAT as u64 + index * width
            );
            assert!(
                entry
                    .detail
                    .contains(if va { "legacy VA" } else { "RVA descriptor" })
            );
        }
        let owner = table
            .entries
            .iter()
            .find(|entry| entry.detail.starts_with("bound DLL"))
            .unwrap();
        assert_eq!(owner.record.offset.get(), f::BOUND as u64);
        assert_eq!(owner.target, SymbolTarget::Unavailable);
        let forwarder = row("forward.dll");
        assert_eq!(forwarder.kind, SymbolKind::Dependency);
        assert_eq!(forwarder.record.offset.get(), (f::BOUND + 8) as u64);
        assert!(forwarder.detail.contains("bound forwarder from probe.dll"));
        let local = row("local");
        assert_eq!(local.record.offset.get(), f::COFF as u64);
        assert_eq!(local.record.len, 18);
        assert!(local.detail.contains("1 auxiliary records"));
        assert_eq!(
            local.target.file_offset(&image).unwrap().get(),
            f::CODE as u64
        );
        let absolute = row("absolute_long_symbol");
        assert_eq!(absolute.record.offset.get(), (f::COFF + 36) as u64);
        assert_eq!(absolute.target, SymbolTarget::Unavailable);
        assert_eq!(row("external").target, SymbolTarget::Unavailable);
        assert!(!document.is_dirty());
    }
}

#[test]
fn pe_dll_descriptors_own_only_their_ordinary_or_delay_rows() {
    use crate::symbols::PeImportKind;
    use loader_fixture as f;
    for (bits, legacy_va) in [(32, false), (32, true), (64, false)] {
        for bound_only in [false, true] {
            let input = f::with_ordinary_import(bits, legacy_va, bound_only);
            let (mut document, image) = loaded(input);
            let table = crate::symbols::inspect(&mut document, &image).unwrap();
            let [ordinary, delay] = table.pe_import_descriptors() else {
                panic!("expected an ordinary descriptor and a delay descriptor");
            };
            assert_eq!(ordinary.name, "probe.dll");
            assert_eq!(delay.name, ordinary.name);
            assert_eq!(ordinary.kind, PeImportKind::Ordinary);
            assert_eq!(delay.kind, PeImportKind::Delay);
            assert_eq!(
                (ordinary.record.offset.get(), ordinary.record.len),
                (f::ORDINARY as u64, 20)
            );
            assert_eq!(
                (delay.record.offset.get(), delay.record.len),
                (f::DELAY as u64, 32)
            );
            assert_eq!(ordinary.symbols.end, delay.symbols.start);
            let [ordinary_row] = &table.entries[ordinary.symbols.clone()] else {
                panic!("expected one ordinary import row");
            };
            if bound_only {
                assert_eq!(ordinary_row.kind, SymbolKind::Dependency);
                assert_eq!(ordinary_row.record, ordinary.record);
                assert_eq!(ordinary_row.target, SymbolTarget::Unavailable);
            } else {
                assert_eq!(ordinary_row.name, "ordinary_symbol");
                assert_eq!(
                    ordinary_row.target.file_offset(&image).unwrap().get(),
                    f::ORDINARY_IAT as u64
                );
            }
            let [named, ordinal] = &table.entries[delay.symbols.clone()] else {
                panic!("expected two delay import rows");
            };
            assert_eq!(named.name, "named_symbol");
            assert_eq!(ordinal.ordinal, Some(17));
            assert_eq!(
                named.target.file_offset(&image).unwrap().get(),
                f::IAT as u64
            );
            assert!(
                table.entries[delay.symbols.end..]
                    .iter()
                    .any(|row| row.name == "forward.dll")
            );
            assert!(!document.is_dirty());
        }
    }
}

#[test]
fn malformed_ordinary_import_keeps_checked_descriptors_and_independent_symbols() {
    use loader_fixture as f;
    for bits in [32, 64] {
        for bad_name in [true, false] {
            let (input, label, diagnostic) = if bad_name {
                (
                    f::with_empty_ordinary_dll_name(bits),
                    "<ordinary DLL descriptor 2>",
                    "empty PE symbol name",
                )
            } else {
                (
                    f::with_unterminated_ordinary_iat(bits),
                    "middle.dll",
                    "IAT lacks its matching terminator",
                )
            };
            invalid_code_imports(input.clone(), diagnostic);
            let (mut document, image) = loaded(input);
            let table = super::super::inspect(&mut document, &image).unwrap();
            let [first, damaged, last, delay] = table.pe_import_descriptors() else {
                panic!("expected all four independently checked descriptor ranges");
            };
            assert_eq!(first.name, "alpha.dll");
            assert_eq!(damaged.name, label);
            assert_eq!(last.name, "omega.dll");
            assert_eq!(delay.kind, PeImportKind::Delay);
            let [metadata] = &table.entries[damaged.symbols.clone()] else {
                panic!("a failed descriptor may expose only its own raw record");
            };
            assert_eq!(metadata.name, label);
            assert_eq!(metadata.kind, SymbolKind::Dependency);
            assert_eq!(metadata.target, SymbolTarget::Unavailable);
            assert_eq!(metadata.record, damaged.record);
            assert_eq!(metadata.record.offset, FileOffset::new(0x714));
            assert_eq!(metadata.record.len, 20);
            assert!(metadata.detail.contains(diagnostic), "{}", metadata.detail);
            assert_eq!(table.entries[first.symbols.start].name, "alpha_fn");
            let omega = &table.entries[last.symbols.start];
            assert_eq!(omega.name, "omega_fn");
            assert_eq!(omega.target.file_offset(&image).unwrap().get(), 0x780);
            assert_eq!(table.entries[delay.symbols.start].name, "named_symbol");
            for name in ["forward.dll", "local"] {
                assert!(table.entries.iter().any(|entry| entry.name == name));
            }
            assert!(!table.entries.iter().any(|entry| entry.name == "middle_fn"));
            assert!(!document.is_dirty());
        }
    }
}

#[test]
fn ordinary_imports_keep_only_the_checked_descriptor_prefix() {
    use loader_fixture as f;
    for bits in [32, 64] {
        // The size covers one whole descriptor and part of the second.
        let mut partial_row = f::with_three_ordinary_imports(bits);
        dir(&mut partial_row, bits, 1, f::rva(f::ORDINARY), 23);
        let table = inspect(partial_row).unwrap();
        assert_eq!(table.pe_import_descriptors()[0].name, "alpha.dll");
        assert_eq!(table.pe_import_descriptors()[1].kind, PeImportKind::Delay);
        assert!(table.notes.iter().any(|note| note.contains("unterminated")));

        // The oversized directory extends past its mapping. Its prefix and
        // terminating row remain backed in the same section.
        let mut oversized = f::with_three_ordinary_imports(bits);
        dir(&mut oversized, bits, 1, f::rva(f::ORDINARY), 0x300);
        let table = inspect(oversized).unwrap();
        assert_eq!(table.pe_import_descriptors().len(), 4);
        assert!(
            table
                .notes
                .iter()
                .any(|note| note.contains("unchecked declared extent"))
        );

        // No complete descriptor can be read at this address.
        let mut unavailable = f::with_three_ordinary_imports(bits);
        dir(&mut unavailable, bits, 1, f::rva(0x7f8), 40);
        let table = inspect(unavailable).unwrap();
        assert_eq!(table.pe_import_descriptors().len(), 1);
        assert_eq!(table.pe_import_descriptors()[0].kind, PeImportKind::Delay);
        assert!(table.entries.iter().any(|entry| entry.name == "local"));
        assert!(
            table
                .notes
                .iter()
                .any(|note| note.contains("ordinary import directory"))
        );
    }
}

#[test]
fn pe_delay_descriptor_rolls_back_with_its_rows_after_a_malformed_tail() {
    use crate::symbols::PeImportKind;
    use loader_fixture as f;
    for bits in [32, 64] {
        let mut input = f::with_ordinary_import(bits, false, false);
        f::dword(&mut input, f::DELAY + 32, 3);
        let (mut document, image) = loaded(input);
        let table = crate::symbols::inspect(&mut document, &image).unwrap();
        let [ordinary] = table.pe_import_descriptors() else {
            panic!("only the ordinary table should survive");
        };
        assert_eq!(ordinary.kind, PeImportKind::Ordinary);
        assert_eq!(
            table.entries[ordinary.symbols.start].name,
            "ordinary_symbol"
        );
        assert!(!table.entries.iter().any(|row| row.name == "named_symbol"));
        assert!(table.entries.iter().any(|row| row.name == "forward.dll"));
        assert!(
            table
                .notes
                .iter()
                .any(|note| note.contains("PE delay-load imports"))
        );
        assert!(!document.is_dirty());
    }
}

#[test]
fn coff_definitions_keep_original_section_ordinals_after_an_unrelated_mapping_is_omitted() {
    use loader_fixture as f;
    for bits in [32, 64] {
        let mut bytes = f::image(bits, false);
        bytes.resize(0xc00, 0);
        let first = OPTIONAL + if bits == 64 { 240 } else { 224 };
        let second = first + 40;
        put16(&mut bytes, 0x86, 2);
        put32(&mut bytes, OPTIONAL + 56, 0x3000);
        put32(&mut bytes, first + 20, 0x2000);
        bytes[second..second + 6].copy_from_slice(b".data2");
        for (field, value) in [
            (8, 0x200),
            (12, 0x2000),
            (16, 0x200),
            (20, 0xa00),
            (36, 0xc000_0040),
        ] {
            put32(&mut bytes, second + field, value);
        }
        let external = f::COFF + 54;
        put32(&mut bytes, external + 8, 0x20);
        put16(&mut bytes, external + 12, 2);
        let (mut document, image) = loaded(bytes);
        assert!(image.pe_section_region_index(0).is_none());
        assert!(image.pe_section_region_index(1).is_some());
        let table = crate::symbols::inspect(&mut document, &image).unwrap();
        let symbol = |name| {
            table
                .entries
                .iter()
                .find(|row| row.name == name)
                .unwrap_or_else(|| panic!("{bits}: {name} disappeared: {:?}", table.notes))
        };
        let unavailable = symbol("local");
        assert_eq!(unavailable.record.offset.get(), f::COFF as u64);
        assert_eq!(unavailable.target, SymbolTarget::Unavailable);
        let independent = symbol("external");
        assert_eq!(independent.record.offset.get(), external as u64);
        assert_eq!(
            independent.target.file_offset(&image),
            Ok(FileOffset::new(0xa20))
        );
        assert_eq!(
            symbol("absolute_long_symbol").target,
            SymbolTarget::Unavailable
        );
        assert!(!document.is_dirty());
    }
}

#[test]
fn codeview_refs_keep_the_debug_directory_and_payload_ranges_separate() {
    use loader_fixture as f;
    let (_, image) = loaded(f::image(64, false));
    let debug: Vec<_> = image
        .records
        .iter()
        .filter(|record| record.name.starts_with("PE.Debug["))
        .collect();
    assert_eq!(debug.len(), 3);
    let rsds = debug[0];
    assert_eq!(rsds.record.offset.get(), f::DEBUG as u64);
    assert_eq!(rsds.target.unwrap().offset.get(), f::RSDS as u64);
    assert!(
        rsds.detail
            .contains("12345678-ABCD-1357-2468-010203040506; age 3")
    );
    assert!(rsds.detail.contains(r"external PDB path C:\\probe.pdb"));
    assert!(rsds.detail.contains("external symbols not loaded"));
    assert_eq!(rsds.status, crate::formats::StructureStatus::Interpreted);
    assert!(
        debug[1]
            .detail
            .contains("CodeView NB10 offset 0x0; signature 0x12345678; age 7")
    );
    assert!(debug[1].detail.contains("old.pdb"));
    assert_eq!(
        debug[2].status,
        crate::formats::StructureStatus::Unsupported
    );
    assert_eq!(debug[2].target.unwrap().offset.get(), f::UNKNOWN as u64);
    assert!(debug[2].detail.contains("unknown CodeView signature"));
    let coff = image
        .records
        .iter()
        .find(|row| row.name == "PE.COFF.SymbolTable")
        .unwrap();
    assert_eq!(coff.record.offset.get(), 0x8c);
    assert_eq!(coff.target.unwrap().offset.get(), f::COFF as u64);
}

#[test]
fn corrupt_optional_tables_keep_independent_records_and_precise_notes() {
    use loader_fixture as f;
    for (at, value, message) in [
        (
            f::DELAY + 12,
            f::rva(f::LOOKUP),
            "overlapping PE delay thunk tables",
        ),
        (
            f::DELAY,
            2,
            "reserved attributes in PE delay import descriptor",
        ),
        (
            0x98 + 112 + 13 * 8 + 4,
            32,
            "unterminated PE delay import directory",
        ),
        (f::IAT + 16, 5, "PE IAT lacks its matching terminator"),
        (
            f::BOUND + 4,
            8 | (1 << 16),
            "PE bound library name overlaps records",
        ),
        (
            f::BOUND + 12,
            34 | (1 << 16),
            "nonzero reserved PE bound-forwarder field",
        ),
        (0x90, u32::MAX, "symbol table entries"),
        (
            f::COFF + 40,
            1,
            "COFF long name is outside its string table",
        ),
    ] {
        let mut bytes = f::image(64, false);
        f::dword(&mut bytes, at, value);
        let (mut document, image) = loaded(bytes);
        let result = crate::symbols::inspect(&mut document, &image).unwrap();
        assert!(
            result.notes.iter().any(|note| note.contains(message)),
            "{message}: {:?}",
            result.notes
        );
        assert!(
            result
                .entries
                .iter()
                .any(|row| row.name == "forward.dll" || row.name == "local")
        );
        assert!(
            image
                .records
                .iter()
                .any(|row| row.name == "PE.Debug[0]" && row.target.is_some())
        );
        assert!(!document.is_dirty());
    }
    let unsupported = inspect(f::image(64, true)).unwrap();
    assert!(
        unsupported
            .notes
            .iter()
            .any(|note| note.contains("legacy VA-form delay descriptor in PE32+"))
    );
    assert!(
        unsupported
            .entries
            .iter()
            .all(|row| row.kind != SymbolKind::Import)
    );
}

#[test]
fn edited_int_drops_stale_delay_targets_without_touching_the_iat() {
    use crate::{Command, Editor};
    use loader_fixture as f;
    let original = f::image(64, false);
    let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
    editor.refresh_symbols();
    assert!(editor.symbols().is_some());
    editor.dispatch(Command::GotoSymbolRecord(0)).unwrap();
    assert_eq!(editor.cursor().get(), f::LOOKUP as u64);
    editor.dispatch(Command::GotoSymbol(0)).unwrap();
    assert_eq!(editor.cursor().get(), f::IAT as u64);
    editor
        .document_mut()
        .overwrite(FileOffset::new(f::LOOKUP as u64), &[0xff; 8])
        .unwrap();
    assert!(editor.symbols().is_none());
    editor.refresh_symbols();
    assert!(
        editor
            .symbols()
            .unwrap()
            .entries
            .iter()
            .all(|row| row.kind != SymbolKind::Import)
    );
    assert!(editor.dispatch(Command::GotoSymbol(0)).is_err());
    let mut actual = [0; 16];
    editor
        .document_mut()
        .read_at(FileOffset::new(f::IAT as u64), &mut actual)
        .unwrap();
    assert_eq!(actual, original[f::IAT..f::IAT + actual.len()]);
}

#[test]
fn pe_ordinary_and_bound_import_branches_keep_stored_addresses_out_of_code_navigation() {
    use crate::{Command, Editor, ViewMode};

    for (bits, bound_without_lookup, directory_only) in [
        (32, false, false),
        (64, false, false),
        (32, true, false),
        (64, false, true),
    ] {
        let mut bytes = fixture(bits);
        if bound_without_lookup {
            put32(&mut bytes, 0x400, 0);
            put32(&mut bytes, 0x404, 0x1234_5678);
        }
        let source = 0x800;
        let slot = 0x540;
        let target = 0x810;
        let width = usize::from(bits / 8);
        if directory_only {
            dir(&mut bytes, bits, 1, 0, 0);
            dir(&mut bytes, bits, 12, 0x1340, (3 * width) as u32);
        }
        let local_slot = slot - width;
        let local_source = source + 0x20;
        for (at, pointer) in [(source, slot), (local_source, local_slot)] {
            bytes[at..at + 2].copy_from_slice(&[0xff, 0x15]);
            let operand = if bits == 32 {
                (base(bits) + 0xe00 + pointer as u64) as u32
            } else {
                (pointer as i32 - at as i32 - 6) as u32
            };
            put32(&mut bytes, at + 2, operand);
            set_thunk(
                &mut bytes,
                bits,
                pointer,
                base(bits) + 0xe00 + target as u64,
            );
        }
        bytes[target] = 0xc3;
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        let source = FileOffset::new(source as u64);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(source)).unwrap();
        let row = &editor.code_rows(1).unwrap()[0];
        assert_eq!(row.branch_number, Some(1));
        assert_eq!(row.indirect_target, None);

        let error = editor.follow_unknown_destination(1);
        assert!(error.to_string().contains("PE import slot"), "{error}");
        assert_eq!(editor.cursor(), source);
        assert_eq!(editor.mode(), ViewMode::Code);

        editor
            .dispatch(Command::Goto(FileOffset::new(local_source as u64)))
            .unwrap();
        assert_eq!(
            editor.code_rows(1).unwrap()[0]
                .indirect_target
                .unwrap()
                .get(),
            base(bits) + 0xe00 + target as u64
        );
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(target as u64));
        editor.dispatch(Command::ReturnBranch).unwrap();
        editor.dispatch(Command::Goto(source)).unwrap();
        editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(slot as u64));
        assert_eq!(editor.mode(), ViewMode::Hex);
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), source);
    }
}

#[test]
fn pe_delay_import_branch_uses_edited_metadata_without_replacing_slot_contents() {
    use crate::{Command, Editor, ViewMode};
    use loader_fixture as f;

    for (bits, legacy_va) in [(32, false), (32, true), (64, false)] {
        let bytes = f::image(bits, legacy_va);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        let source = FileOffset::new(f::CODE as u64);
        let slot = FileOffset::new(f::IAT as u64);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(source)).unwrap();
        let error = editor.follow_unknown_destination(1);
        assert!(error.to_string().contains("PE import slot"), "{error}");
        assert_eq!(editor.cursor(), source);
        assert!(editor.symbols().is_none());

        editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
        assert_eq!(editor.cursor(), slot);
        editor.dispatch(Command::ReturnBranch).unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();

        // Invalid attributes must not turn a stored helper VA into a code target.
        let descriptor = FileOffset::new(f::DELAY as u64);
        editor
            .document_mut()
            .overwrite(descriptor, &2_u32.to_le_bytes())
            .unwrap();
        let error = editor.follow_unknown_destination(1);
        assert!(error.to_string().contains("reserved attributes"), "{error}");
        assert_eq!(editor.cursor(), source);
        editor.dispatch(Command::Undo).unwrap();

        let directory = OPTIONAL + if bits == 64 { 112 } else { 96 } + 13 * 8;
        editor
            .document_mut()
            .overwrite(FileOffset::new(directory as u64), &[0; 8])
            .unwrap();
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(f::CODE as u64 + 6));
        editor.dispatch(Command::ReturnBranch).unwrap();
        editor.dispatch(Command::Undo).unwrap();
        let error = editor.follow_unknown_destination(1);
        assert!(error.to_string().contains("PE import slot"), "{error}");
        assert_eq!(editor.cursor(), source);
        assert!(!editor.document().is_dirty());
        assert_eq!(editor.document().source().as_slice(), &bytes);
    }
}

#[test]
fn pe_reference_preparation_reads_partial_import_records_and_restarts() {
    use crate::{Command, Editor, ReferenceListProgress};

    struct ReadLog {
        source: MemorySource,
        reads: Vec<(u64, usize)>,
    }

    impl ByteSource for ReadLog {
        fn len(&self) -> u64 {
            self.source.len()
        }

        fn read_at(&mut self, offset: FileOffset, bytes: &mut [u8]) -> std::io::Result<usize> {
            let count = self.source.read_at(offset, bytes)?;
            self.reads.push((offset.get(), count));
            Ok(count)
        }
    }

    let open = Command::OpenReferenceList {
        scope: None,
        raw_pointers: None,
    };
    for (bytes, descriptor, length) in [
        (fixture(32), 0x400, 20),
        (
            loader_fixture::image(32, true),
            loader_fixture::DELAY as u64,
            32,
        ),
    ] {
        let mut editor = Editor::new(
            Document::new(ReadLog {
                source: MemorySource::new(bytes),
                reads: Vec::new(),
            }),
            true,
        );
        editor.dispatch(open).unwrap();
        let initial = editor.document().source().reads.len();
        editor.step_reference_list(0).unwrap();
        assert_eq!(editor.document().source().reads.len(), initial);

        for index in 0..length - 1 {
            let before = editor.document().source().reads.len();
            assert_eq!(
                editor.step_reference_list(1).unwrap(),
                ReferenceListProgress::Scanning
            );
            assert_eq!(
                &editor.document().source().reads[before..],
                &[(descriptor + index, 1)]
            );
        }

        editor.dispatch(Command::CloseReferenceList).unwrap();
        editor.dispatch(open).unwrap();
        let before = editor.document().source().reads.len();
        editor.step_reference_list(1).unwrap();
        assert_eq!(
            &editor.document().source().reads[before..],
            &[(descriptor, 1)]
        );
    }
}

#[test]
fn pe_delay_slot_supports_bounded_code_reference_search() {
    use crate::{Command, Editor, SearchProgress, ViewMode};
    use loader_fixture as f;
    let mut editor = Editor::new(Document::new(MemorySource::new(f::image(64, false))), true);
    editor.refresh_symbols();
    editor.dispatch(Command::GotoSymbol(0)).unwrap();
    assert_eq!(editor.cursor().get(), f::IAT as u64);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    for expected in [f::CODE, f::CODE + 16] {
        let mut terminal = None;
        for _ in 0..128 {
            let progress = editor.step_search(16).unwrap();
            if !matches!(progress, Some(SearchProgress::Pending { .. })) {
                terminal = progress;
                break;
            }
        }
        assert_eq!(
            terminal,
            Some(SearchProgress::Found(FileOffset::new(expected as u64)))
        );
        editor.dispatch(Command::NextReference).unwrap();
    }
    editor.cancel_search();
    for expected in [f::CODE + 16, f::CODE, f::CODE + 16] {
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor().get(), expected as u64);
    }
}

#[test]
fn coff_string_table_can_cross_four_gib_with_bounded_on_demand_reads() {
    use loader_fixture as f;
    struct Sparse {
        head: Vec<u8>,
        coff: Vec<u8>,
        offset: u64,
        bytes: usize,
    }
    impl ByteSource for Sparse {
        fn len(&self) -> u64 {
            self.offset + self.coff.len() as u64
        }

        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
            let at = offset.get();
            let len = self.len().saturating_sub(at).min(out.len() as u64) as usize;
            out[..len].fill(0);
            for (start, data) in [
                (0, self.head.as_slice()),
                (self.offset, self.coff.as_slice()),
            ] {
                let from = at.max(start);
                let to = (at + len as u64).min(start + data.len() as u64);
                if from < to {
                    out[(from - at) as usize..(to - at) as usize]
                        .copy_from_slice(&data[(from - start) as usize..(to - start) as usize]);
                }
            }
            self.bytes += len;
            Ok(len)
        }
    }
    let mut head = f::image(64, false);
    let offset = (1u64 << 32) - 16;
    let coff = head.split_off(f::COFF);
    f::dword(&mut head, 0x8c, offset as u32);
    let mut document = Document::new(Sparse {
        head,
        coff,
        offset,
        bytes: 0,
    });
    let image = formats::inspect(&mut document, None).unwrap().unwrap();
    let initial = document.source().bytes;
    assert!(initial < 1024);
    let table = crate::symbols::inspect(&mut document, &image).unwrap();
    assert!(document.source().bytes - initial < 1024);
    let external = table
        .entries
        .iter()
        .find(|entry| entry.name == "external")
        .unwrap();
    assert_eq!(external.record.offset.get(), offset + 54);
    assert!(external.record.offset.get() > 1u64 << 32);
    assert_eq!(external.target, SymbolTarget::Unavailable);
}
