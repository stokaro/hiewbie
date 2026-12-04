//! End-to-end ELF record selection uses independent fixed fixture offsets.

use crate::elf_structure_fixtures as fixtures;
use crate::formats::{FileRange, StructureKind, StructureRef, StructureStatus, VirtualAddress};
use crate::*;

fn editor(bytes: Vec<u8>) -> Editor<MemorySource> {
    Editor::new(Document::new(MemorySource::new(bytes)), false)
}

fn selection(editor: &mut Editor<MemorySource>, name: &str) -> StructureRef {
    editor.refresh_analysis();
    let image = editor.executable().unwrap();
    let index = image
        .records
        .iter()
        .position(|record| record.name == name)
        .unwrap_or_else(|| panic!("missing {name}: {:?}", image.records));
    image.structure_ref(index).unwrap()
}

#[test]
fn elf_relocation_source_target_and_symbol_records_are_distinct_in_all_profiles() {
    for (bits, big, symbol_offset, symbol_size, relocation_size, patch_size) in [
        (32, false, 0x390, 16, 8, 4),
        (32, true, 0x390, 16, 8, 4),
        (64, false, 0x398, 24, 24, 8),
        (64, true, 0x398, 24, 24, 8),
    ] {
        let original = fixtures::elf(bits, big, 1);
        let mut editor = editor(original.clone());
        let reference = selection(&mut editor, "Relocation[3:0]");
        let record = &editor.executable().unwrap().records[reference.index];
        assert_eq!(record.kind, StructureKind::Relocation);
        assert_eq!(record.status, StructureStatus::Interpreted);
        assert_eq!(
            record.record,
            FileRange {
                offset: FileOffset::new(0x300),
                len: relocation_size
            }
        );
        assert_eq!(
            record.target,
            Some(FileRange {
                offset: FileOffset::new(0x208),
                len: patch_size
            })
        );
        editor
            .dispatch(Command::GotoStructureRecord(reference))
            .unwrap();
        assert_eq!(editor.cursor().get(), 0x300);
        editor.dispatch(Command::GotoStructure(reference)).unwrap();
        assert_eq!(editor.cursor().get(), 0x208);

        let symbol = selection(&mut editor, "Relocation[3:0].Symbol");
        let record = &editor.executable().unwrap().records[symbol.index];
        assert_eq!(record.record.offset.get(), 0x300);
        assert_eq!(
            record.target,
            Some(FileRange {
                offset: FileOffset::new(symbol_offset),
                len: symbol_size
            })
        );
        editor.dispatch(Command::GotoStructure(symbol)).unwrap();
        assert_eq!(editor.cursor().get(), symbol_offset);
        assert_ne!(editor.cursor().get(), 0x288);
        let mut actual = vec![0; original.len()];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut actual)
            .unwrap();
        assert_eq!(actual, original);
        assert!(!editor.document().is_dirty());
        assert!(
            editor
                .executable()
                .unwrap()
                .va_to_file(VirtualAddress::new(0x40_0208))
                .is_err()
        );
    }
}

#[test]
fn elf_executable_and_shared_relocations_use_mapped_addresses_and_checked_sections() {
    for (bits, big, file_type, header_offset, header_size) in
        [(32, true, 2, 0x528, 40), (64, false, 3, 0x540, 64)]
    {
        let mut editor = editor(fixtures::elf(bits, big, file_type));
        let section = selection(&mut editor, "Section[1]");
        let image = editor.executable().unwrap();
        assert_eq!(
            image.records[section.index].record,
            FileRange {
                offset: FileOffset::new(header_offset),
                len: header_size
            }
        );
        assert_eq!(
            image.records[section.index].target,
            Some(FileRange {
                offset: FileOffset::new(0x200),
                len: 0x40
            })
        );
        assert_eq!(
            image
                .va_to_file(VirtualAddress::new(0x40_0208))
                .unwrap()
                .get(),
            0x208
        );
        assert_eq!(
            image.file_to_va(FileOffset::new(0x208)).unwrap().get(),
            0x40_0208
        );
        editor
            .dispatch(Command::GotoStructureRecord(section))
            .unwrap();
        assert_eq!(editor.cursor().get(), header_offset);
        editor.dispatch(Command::GotoStructure(section)).unwrap();
        assert_eq!(editor.cursor().get(), 0x200);
        let relocation = selection(&mut editor, "Relocation[3:0]");
        editor.dispatch(Command::GotoStructure(relocation)).unwrap();
        assert_eq!(editor.cursor().get(), 0x208);
        let direct = selection(&mut editor, "Relr[9:0:0]");
        editor
            .dispatch(Command::GotoStructureRecord(direct))
            .unwrap();
        assert_eq!(editor.cursor().get(), 0x4d0);
        editor.dispatch(Command::GotoStructure(direct)).unwrap();
        assert_eq!(editor.cursor().get(), 0x220);
        let bitmap = selection(&mut editor, "Relr[9:1:1]");
        editor
            .dispatch(Command::GotoStructureRecord(bitmap))
            .unwrap();
        assert_eq!(
            editor.cursor().get(),
            if bits == 64 { 0x4d8 } else { 0x4d4 }
        );
        editor.dispatch(Command::GotoStructure(bitmap)).unwrap();
        assert_eq!(
            editor.cursor().get(),
            if bits == 64 { 0x228 } else { 0x224 }
        );
        let bss = selection(&mut editor, "Section[8]");
        assert!(
            editor.executable().unwrap().records[bss.index]
                .target
                .is_none()
        );
        let cursor = editor.cursor();
        let context = editor.decode_context();
        assert!(editor.dispatch(Command::GotoStructure(bss)).is_err());
        assert_eq!(editor.cursor(), cursor);
        assert_eq!(editor.decode_context(), context);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn elf_unsupported_unknown_nobits_and_compression_preserve_raw_navigation() {
    let mut nobits = fixtures::elf(64, false, 1);
    fixtures::section_u32(&mut nobits, 64, false, 1, 4, 4, 8);
    fixtures::section_word(&mut nobits, 64, false, 1, 16, 24, 0);
    for (case, original, name, source) in [
        (
            "unknown type",
            fixtures::elf(64, false, 1),
            "Relocation[3:1]",
            0x318,
        ),
        ("NOBITS", nobits, "Relocation[3:0]", 0x300),
        (
            "SHF_COMPRESSED",
            fixtures::compressed(64, false),
            "Relocation[3:0]",
            0x300,
        ),
        (
            "GNU .zdebug",
            fixtures::legacy_compressed(64, false),
            "Relocation[3:0]",
            0x300,
        ),
    ] {
        let mut editor = editor(original.clone());
        let reference = selection(&mut editor, name);
        let record = &editor.executable().unwrap().records[reference.index];
        assert_eq!(
            record.status,
            StructureStatus::Unsupported,
            "{case}: {record:?}"
        );
        assert_eq!(record.target, None);
        assert_eq!(record.record.offset.get(), source);
        editor
            .dispatch(Command::Goto(FileOffset::new(0x2a0)))
            .unwrap();
        let context = editor.decode_context();
        let generation = editor.document().generation();
        assert!(editor.dispatch(Command::GotoStructure(reference)).is_err());
        assert_eq!(editor.cursor().get(), 0x2a0);
        assert_eq!(editor.decode_context(), context);
        assert_eq!(editor.document().generation(), generation);
        editor
            .dispatch(Command::GotoStructureRecord(reference))
            .unwrap();
        assert_eq!(editor.cursor().get(), source);
        let symbol = selection(&mut editor, &format!("{name}.Symbol"));
        editor.dispatch(Command::GotoStructure(symbol)).unwrap();
        assert_eq!(editor.cursor().get(), 0x398);
        let mut actual = vec![0; original.len()];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut actual)
            .unwrap();
        assert_eq!(actual, original);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn elf_stored_tls_template_relocations_keep_their_raw_affected_bytes() {
    let mut original = fixtures::elf(64, false, 1);
    original[0x490..0x497].copy_from_slice(b".tdata\0");
    fixtures::section_u32(&mut original, 64, false, 1, 0, 0, 0x60);
    fixtures::section_word(&mut original, 64, false, 1, 8, 8, 0x403);
    fixtures::section_word(&mut original, 64, false, 6, 20, 32, 0x67);
    let mut editor = editor(original.clone());
    let template = selection(&mut editor, "Section[1]");
    assert_eq!(
        editor.executable().unwrap().records[template.index].target,
        Some(FileRange {
            offset: FileOffset::new(0x200),
            len: 0x40
        })
    );
    let relocation = selection(&mut editor, "Relocation[3:0]");
    let record = &editor.executable().unwrap().records[relocation.index];
    assert_eq!(record.status, StructureStatus::Interpreted);
    assert_eq!(record.record.offset.get(), 0x300);
    assert_eq!(
        record.target,
        Some(FileRange {
            offset: FileOffset::new(0x208),
            len: 8
        })
    );
    editor
        .dispatch(Command::GotoStructureRecord(relocation))
        .unwrap();
    assert_eq!(editor.cursor().get(), 0x300);
    editor.dispatch(Command::GotoStructure(relocation)).unwrap();
    assert_eq!(editor.cursor().get(), 0x208);
    let mut actual = vec![0; original.len()];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut actual)
        .unwrap();
    assert_eq!(actual, original);
    assert!(!editor.document().is_dirty());
}

#[test]
fn elf_extended_indices_retain_section_and_symbol_navigation_in_both_orders() {
    for (bits, big, section_offset, symbol_offset) in [
        (32, false, 0x27dd00, 0x390),
        (32, true, 0x27dd00, 0x390),
        (64, false, 0x3fc500, 0x398),
        (64, true, 0x3fc500, 0x398),
    ] {
        let mut editor = editor(fixtures::extended(bits, big, 1));
        let section = selection(&mut editor, "Section[65280]");
        let image = editor.executable().unwrap();
        assert_eq!(
            image.records[section.index].record.offset.get(),
            section_offset
        );
        assert!(image.records.len() < 30);
        editor
            .dispatch(Command::GotoStructureRecord(section))
            .unwrap();
        assert_eq!(editor.cursor().get(), section_offset);
        editor.dispatch(Command::GotoStructure(section)).unwrap();
        assert_eq!(editor.cursor().get(), 0x280);
        let symbol = selection(&mut editor, "Relocation[3:0].Symbol");
        editor.dispatch(Command::GotoStructure(symbol)).unwrap();
        assert_eq!(editor.cursor().get(), symbol_offset);
        editor.refresh_symbols();
        let target = editor
            .symbols()
            .unwrap()
            .entries
            .iter()
            .position(|symbol| symbol.name == "target")
            .unwrap();
        editor.dispatch(Command::GotoSymbol(target)).unwrap();
        assert_eq!(editor.cursor().get(), 0x288);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn elf_tls_absolute_and_common_definitions_keep_exact_symbol_records_without_runtime_targets() {
    for (name, index, kind, offset) in [
        ("tls", 2_u64, 18, 0x3b0),
        ("absolute", 3, 1, 0x3c8),
        ("common", 4, 1, 0x3e0),
    ] {
        let mut original = fixtures::elf(64, false, 1);
        fixtures::put64(&mut original, 0x308, (index << 32) | kind, false);
        let mut editor = editor(original.clone());
        let reference = selection(&mut editor, "Relocation[3:0].Symbol");
        let record = &editor.executable().unwrap().records[reference.index];
        assert_eq!(record.record.offset.get(), 0x300);
        assert_eq!(
            record.target,
            Some(FileRange {
                offset: FileOffset::new(offset),
                len: 24,
            })
        );
        editor.dispatch(Command::GotoStructure(reference)).unwrap();
        assert_eq!(editor.cursor().get(), offset);
        editor.refresh_symbols();
        let index = editor
            .symbols()
            .unwrap()
            .entries
            .iter()
            .position(|symbol| symbol.name == name)
            .unwrap();
        assert_eq!(
            editor.symbols().unwrap().entries[index].target,
            symbols::SymbolTarget::Unavailable
        );
        let context = editor.decode_context();
        assert!(editor.dispatch(Command::GotoSymbol(index)).is_err());
        assert_eq!(editor.cursor().get(), offset);
        assert_eq!(editor.decode_context(), context);
        editor.dispatch(Command::GotoSymbolRecord(index)).unwrap();
        assert_eq!(editor.cursor().get(), offset);
        let mut actual = vec![0; original.len()];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut actual)
            .unwrap();
        assert_eq!(actual, original);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn aarch64_relocation_navigation_rechecks_the_instruction_after_edits() {
    for big in [false, true] {
        let mut bytes = fixtures::elf(64, big, 1);
        fixtures::put16(&mut bytes, 18, 183, big);
        fixtures::put64(&mut bytes, fixtures::RELOCATIONS + 8, (1 << 32) | 283, big);
        fixtures::put32(&mut bytes, 0x208, 0x9400_0000, false);
        let mut editor = editor(bytes);
        let old = selection(&mut editor, "Relocation[3:0]");
        editor.dispatch(Command::GotoStructureRecord(old)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x300));
        editor.dispatch(Command::GotoStructure(old)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x208));
        assert!(!editor.document().is_dirty());

        editor.dispatch(Command::BeginEdit).unwrap();
        editor
            .document_mut()
            .overwrite(FileOffset::new(0x208), &0xd503_201f_u32.to_le_bytes())
            .unwrap();
        assert!(editor.dispatch(Command::GotoStructure(old)).is_err());
        let fresh = selection(&mut editor, "Relocation[3:0]");
        editor
            .dispatch(Command::GotoStructureRecord(fresh))
            .unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x300));
        assert!(editor.dispatch(Command::GotoStructure(fresh)).is_err());
        assert_eq!(editor.cursor(), FileOffset::new(0x300));

        editor.dispatch(Command::Undo).unwrap();
        let restored = selection(&mut editor, "Relocation[3:0]");
        editor.dispatch(Command::GotoStructure(restored)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x208));
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn elf_relocation_selection_is_stale_after_patch_undo_redo_and_discard() {
    let original = fixtures::elf(64, false, 1);
    let mut editor = editor(original.clone());
    let old = selection(&mut editor, "Relocation[3:0]");
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x300), &16_u64.to_le_bytes())
        .unwrap();
    assert!(editor.executable().is_none());
    editor.refresh_analysis();
    let cursor = editor.cursor();
    let context = editor.decode_context();
    let generation = editor.document().generation();
    for command in [
        Command::GotoStructure(old),
        Command::GotoStructureRecord(old),
    ] {
        assert!(
            editor
                .dispatch(command)
                .unwrap_err()
                .to_string()
                .contains("stale")
        );
        assert_eq!(editor.cursor(), cursor);
        assert_eq!(editor.decode_context(), context);
        assert_eq!(editor.document().generation(), generation);
    }
    let fresh = selection(&mut editor, "Relocation[3:0]");
    editor.dispatch(Command::GotoStructure(fresh)).unwrap();
    assert_eq!(editor.cursor().get(), 0x210);
    editor.dispatch(Command::Undo).unwrap();
    assert!(editor.dispatch(Command::GotoStructure(fresh)).is_err());
    assert_eq!(editor.cursor().get(), 0x210);
    let undone = selection(&mut editor, "Relocation[3:0]");
    editor.dispatch(Command::GotoStructure(undone)).unwrap();
    assert_eq!(editor.cursor().get(), 0x208);
    editor.dispatch(Command::Redo).unwrap();
    assert!(editor.dispatch(Command::GotoStructure(undone)).is_err());
    assert_eq!(editor.cursor().get(), 0x208);
    let redone = selection(&mut editor, "Relocation[3:0]");
    editor.dispatch(Command::GotoStructure(redone)).unwrap();
    assert_eq!(editor.cursor().get(), 0x210);
    editor.dispatch(Command::DiscardEdit).unwrap();
    assert!(editor.dispatch(Command::GotoStructure(redone)).is_err());
    let discarded = selection(&mut editor, "Relocation[3:0]");
    editor.dispatch(Command::GotoStructure(discarded)).unwrap();
    assert_eq!(editor.cursor().get(), 0x208);
    let mut actual = vec![0; original.len()];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut actual)
        .unwrap();
    assert_eq!(actual, original);
    assert!(!editor.document().is_dirty());
}

#[test]
fn elf_relr_even_unaligned_direct_empty_bitmap_and_backward_reset_are_navigable() {
    let mut bytes = fixtures::elf(64, true, 3);
    fixtures::section_word(&mut bytes, 64, true, 9, 20, 32, 32);
    for (at, value) in [
        (0x4d0, 0x40_0202),
        (0x4d8, 1),
        (0x4e0, 3),
        (0x4e8, 0x40_0200),
    ] {
        fixtures::put64(&mut bytes, at, value, true);
    }
    let mut editor = editor(bytes);
    for (name, source, target) in [
        ("Relr[9:0:0]", 0x4d0, 0x202),
        ("Relr[9:2:1]", 0x4e0, 0x402),
        ("Relr[9:3:0]", 0x4e8, 0x200),
    ] {
        let reference = selection(&mut editor, name);
        let record = &editor.executable().unwrap().records[reference.index];
        assert_eq!(record.status, StructureStatus::Interpreted);
        assert_eq!(
            record.target,
            Some(FileRange {
                offset: FileOffset::new(target),
                len: 8
            })
        );
        editor
            .dispatch(Command::GotoStructureRecord(reference))
            .unwrap();
        assert_eq!(editor.cursor().get(), source);
        editor.dispatch(Command::GotoStructure(reference)).unwrap();
        assert_eq!(editor.cursor().get(), target);
    }
    assert!(!editor.document().is_dirty());
}
