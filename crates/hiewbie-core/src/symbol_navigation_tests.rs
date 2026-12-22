use std::{cell::Cell, io, rc::Rc};

use crate::symbols::{SymbolKind, SymbolTarget};
use crate::*;

use crate::symbol_fixtures as fixtures;

use crate::macho_fixtures;

fn editor(bytes: Vec<u8>) -> Editor<MemorySource> {
    Editor::new(Document::new(MemorySource::new(bytes)), false)
}

fn named(editor: &mut Editor<MemorySource>, name: &str) -> usize {
    editor.refresh_symbols();
    editor
        .symbols()
        .unwrap()
        .entries
        .iter()
        .position(|symbol| symbol.name == name)
        .unwrap()
}

#[test]
fn symbol_targets_records_and_forwarder_strings_preserve_byte_transactions() {
    let bytes = fixtures::pe64();
    let mut editor = editor(bytes.clone());
    let import = named(&mut editor, "external");
    assert_eq!(
        editor.symbols().unwrap().entries[import].kind,
        SymbolKind::Import
    );
    assert!(matches!(
        editor.symbols().unwrap().entries[import].target,
        SymbolTarget::ImportSlot(_)
    ));
    editor.dispatch(Command::GotoSymbol(import)).unwrap();
    assert_eq!(editor.cursor().get(), 0x360);
    editor.dispatch(Command::GotoSymbolRecord(import)).unwrap();
    assert_eq!(editor.cursor().get(), 0x340);
    let export = named(&mut editor, "entry_symbol");
    editor.dispatch(Command::GotoSymbol(export)).unwrap();
    assert_eq!(editor.cursor().get(), 0x200);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let context = editor.decode_context();
    let forwarded = named(&mut editor, "#2");
    editor.dispatch(Command::GotoSymbol(forwarded)).unwrap();
    assert_eq!(editor.cursor().get(), 0x490);
    assert_eq!(editor.mode(), ViewMode::Hex);
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor().get(), 0x200);
    assert_eq!(editor.mode(), ViewMode::Code);
    assert_eq!(editor.decode_context(), context);
    editor
        .dispatch(Command::GotoSymbolRecord(forwarded))
        .unwrap();
    assert_eq!(editor.cursor().get(), 0x444);
    assert_eq!(editor.mode(), ViewMode::Code);
    let history = editor.navigation_order();
    assert!(editor.dispatch(Command::GotoSymbol(usize::MAX)).is_err());
    assert_eq!(editor.navigation_order(), history);
    assert_eq!(editor.cursor().get(), 0x444);
    let mut after = vec![0; bytes.len()];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut after)
        .unwrap();
    assert_eq!(after, bytes);
    assert!(!editor.document().is_dirty());
}

#[test]
fn an_unterminated_pe_forwarder_keeps_the_editor_position_and_view() {
    let mut bytes = fixtures::pe64();
    // The export directory ends at 0x500. A later zero cannot terminate this string.
    bytes[0x490..0x500].fill(b'X');
    let mut editor = editor(bytes);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::GotoEntry).unwrap();
    let position = editor.cursor();
    let history = editor.navigation_order();
    let forwarded = named(&mut editor, "#2");
    let row = &editor.symbols().unwrap().entries[forwarded];
    assert_eq!(row.target, SymbolTarget::Unavailable);
    assert!(row.detail.contains("unterminated"));
    assert!(editor.dispatch(Command::GotoSymbol(forwarded)).is_err());
    assert_eq!(editor.cursor(), position);
    assert_eq!(editor.mode(), ViewMode::Code);
    assert_eq!(editor.navigation_order(), history);
    assert!(!editor.document().is_dirty());
}

#[test]
fn names_and_targets_refresh_after_edit_restore_undo_redo_discard_and_save() {
    let mut editor = editor(fixtures::pe64());
    named(&mut editor, "entry_symbol");
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(0x460)))
        .unwrap();
    editor.dispatch(Command::WriteByte(b'E')).unwrap();
    assert!(editor.symbols().is_none());
    named(&mut editor, "Entry_symbol");
    editor.dispatch(Command::Undo).unwrap();
    named(&mut editor, "entry_symbol");
    editor.dispatch(Command::Redo).unwrap();
    named(&mut editor, "Entry_symbol");
    editor
        .dispatch(Command::Goto(FileOffset::new(0x460)))
        .unwrap();
    editor.dispatch(Command::RestoreByte).unwrap();
    named(&mut editor, "entry_symbol");
    editor.dispatch(Command::Undo).unwrap();
    named(&mut editor, "Entry_symbol");
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x440), &0x1006_u32.to_le_bytes())
        .unwrap();
    let index = named(&mut editor, "Entry_symbol");
    editor.dispatch(Command::GotoSymbol(index)).unwrap();
    assert_eq!(editor.cursor().get(), 0x206);
    editor.dispatch(Command::DiscardEdit).unwrap();
    let index = named(&mut editor, "entry_symbol");
    editor.dispatch(Command::GotoSymbol(index)).unwrap();
    assert_eq!(editor.cursor().get(), 0x200);
    let mut saved = fixtures::pe64();
    saved[0x460] = b'S';
    editor.complete_save(MemorySource::new(saved));
    assert!(editor.symbols().is_none());
    named(&mut editor, "Sntry_symbol");
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor.refresh_symbols();
    assert!(editor.symbols().is_none());
    assert!(editor.symbol_problem().unwrap().contains("raw"));
    editor.dispatch(Command::SetRaw(false)).unwrap();
    named(&mut editor, "Sntry_symbol");
}

#[test]
fn malformed_imports_leave_headers_code_and_raw_bytes_usable() {
    let mut bytes = fixtures::pe64();
    fixtures::put32(&mut bytes, 0x300, u32::MAX);
    // A bound address table has no names to fall back to.
    fixtures::put32(&mut bytes, 0x304, 1);
    let mut editor = editor(bytes);
    editor.refresh_analysis();
    assert!(editor.executable().is_some());
    assert!(editor.symbols().is_none());
    editor.refresh_symbols();
    let descriptor = named(&mut editor, "demo.dll");
    let table = editor.symbols().unwrap();
    assert_eq!(table.entries[descriptor].kind, SymbolKind::Dependency);
    assert_eq!(table.entries[descriptor].target, SymbolTarget::Unavailable);
    assert_eq!(
        table.entries[descriptor].record.offset,
        FileOffset::new(0x300)
    );
    assert!(
        table
            .notes
            .iter()
            .any(|note| note.contains("Malformed ordinary PE imports"))
    );
    assert!(editor.symbol_problem().is_none());
    assert!(editor.analysis_problem().is_none());
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(
        editor.code_rows(1).unwrap()[0].instruction.bytes(),
        &[0xeb, 4]
    );
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x300), &0x1140_u32.to_le_bytes())
        .unwrap();
    assert!(editor.symbols().is_none(), "discard stale DLL diagnostics");
    let repaired = named(&mut editor, "external");
    assert!(matches!(
        editor.symbols().unwrap().entries[repaired].target,
        SymbolTarget::ImportSlot(_)
    ));
}

#[test]
fn symbol_inspection_is_lazy_and_cached_for_one_document_generation() {
    struct Counted {
        source: MemorySource,
        symbol_reads: Rc<Cell<usize>>,
    }
    impl ByteSource for Counted {
        fn len(&self) -> u64 {
            self.source.len()
        }
        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            if offset.get() >= 0x300 {
                self.symbol_reads.set(self.symbol_reads.get() + 1);
            }
            self.source.read_at(offset, out)
        }
    }
    let reads = Rc::new(Cell::new(0));
    let source = Counted {
        source: MemorySource::new(fixtures::pe64()),
        symbol_reads: Rc::clone(&reads),
    };
    let mut editor = Editor::new(Document::new(source), false);
    editor.refresh_analysis();
    editor.dispatch(Command::GotoEntry).unwrap();
    editor.code_rows(1).unwrap();
    assert_eq!(reads.get(), 0);
    assert!(editor.pe_summary_rows().is_none());
    editor.refresh_pe_summary().unwrap();
    let summary = reads.get();
    assert!(summary > 0);
    assert!(editor.symbols().is_none());
    editor.refresh_pe_summary().unwrap();
    assert_eq!(reads.get(), summary);
    editor.refresh_symbols();
    let parsed = reads.get();
    assert!(parsed > summary);
    for _ in 0..3 {
        editor.refresh_symbols();
    }
    assert_eq!(reads.get(), parsed);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x460), b"E")
        .unwrap();
    editor.refresh_symbols();
    assert!(reads.get() > parsed);
    assert!(
        editor
            .symbols()
            .unwrap()
            .entries
            .iter()
            .any(|symbol| symbol.name == "Entry_symbol")
    );
}

#[test]
fn pe_summary_cancellation_and_stale_results_leave_the_view_alone() {
    use std::sync::atomic::{AtomicBool, Ordering};

    struct StopAtDescriptor {
        source: MemorySource,
        canceled: Rc<AtomicBool>,
    }

    impl ByteSource for StopAtDescriptor {
        fn len(&self) -> u64 {
            self.source.len()
        }

        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            if offset.get() == 0x300 {
                self.canceled.store(true, Ordering::Release);
            }
            self.source.read_at(offset, out)
        }
    }

    let stop = Rc::new(AtomicBool::new(false));
    let original = fixtures::pe64();
    let mut editor = Editor::new(
        Document::new(StopAtDescriptor {
            source: MemorySource::new(original.clone()),
            canceled: Rc::clone(&stop),
        }),
        false,
    );
    editor.refresh_analysis();
    let position = editor.cursor();
    let revision = editor.document().revision().unwrap();
    assert!(!stop.load(Ordering::Acquire));
    assert!(matches!(
        editor.prepare_pe_summary(&stop),
        Err(Error::Canceled(_))
    ));
    assert!(editor.pe_summary_rows().is_none());
    assert_eq!(editor.cursor(), position);
    assert_eq!(editor.document().revision().unwrap(), revision);
    assert!(!editor.document().is_dirty());

    let prepared = editor.prepare_pe_summary(&AtomicBool::new(false)).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x340), &[0; 8])
        .unwrap();
    editor.refresh_analysis();
    assert!(editor.apply_analysis(prepared).is_err());
    assert!(editor.pe_summary_rows().is_none());
    assert!(editor.document().is_dirty());
    editor.dispatch(Command::DiscardEdit).unwrap();
    let mut actual = vec![0; original.len()];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut actual)
        .unwrap();
    assert_eq!(actual, original);
    assert!(!editor.document().is_dirty());
}

#[test]
fn pe_summary_keys_follow_pending_slots_undo_and_discard() {
    let original = fixtures::pe64();
    let mut editor = editor(original.clone());
    let check = |editor: &mut Editor<MemorySource>, imports, exports| {
        assert!(editor.pe_summary_rows().is_none());
        editor.refresh_analysis();
        editor.refresh_pe_summary().unwrap();
        let rows = editor.pe_summary_rows().unwrap().unwrap();
        assert_eq!((rows.imports, rows.exports), (imports, exports));
        assert!(editor.symbols().is_none());
    };
    check(&mut editor, true, true);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x340), &[0; 8])
        .unwrap();
    check(&mut editor, false, true);
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x440), &[0; 8])
        .unwrap();
    check(&mut editor, false, false);
    let mut actual = vec![0; original.len()];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut actual)
        .unwrap();
    let mut expected = original.clone();
    expected[0x340..0x348].fill(0);
    expected[0x440..0x448].fill(0);
    assert_eq!(actual, expected);
    assert!(editor.document().is_dirty());
    editor.dispatch(Command::Undo).unwrap();
    check(&mut editor, false, true);
    editor.dispatch(Command::DiscardEdit).unwrap();
    check(&mut editor, true, true);
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut actual)
        .unwrap();
    assert_eq!(actual, original);
    assert!(!editor.document().is_dirty());
}

#[test]
fn textual_assembly_resolves_symbols_from_the_current_logical_generation() {
    let mut editor = editor(fixtures::pe64());
    editor.dispatch(Command::GotoEntry).unwrap();
    assert!(editor.symbols().is_none());
    assert_eq!(
        editor.assemble_at_cursor("jmp @entry_symbol").unwrap(),
        [vec![0xE9, 0xFB, 0xFF, 0xFF, 0xFF]],
    );
    assert!(editor.symbols().is_some());
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x440), &0x1006_u32.to_le_bytes())
        .unwrap();
    assert!(editor.symbols().is_none());
    assert_eq!(
        editor.assemble_at_cursor("jmps entry_symbol").unwrap(),
        [vec![0xEB, 0x04]],
    );
    assert!(editor.document().is_dirty());
    assert_eq!(editor.cursor(), FileOffset::new(0x200));
}

#[test]
fn textual_assembly_requires_an_unambiguous_object_cursor_address() {
    use crate::formats::{AddressError, VirtualAddress};

    let cpu = 0x0100_0007;
    let original = macho_fixtures::object(cpu, false, &[]);
    let mut unique = editor(original.clone());
    unique
        .dispatch(Command::Goto(FileOffset::new(
            macho_fixtures::CONTENT as u64,
        )))
        .unwrap();
    assert_eq!(
        unique.assemble_at_cursor("jmp _target").unwrap(),
        [vec![0xe9, 0xfb, 0x00, 0x00, 0x00]],
    );
    assert_eq!(unique.document().source().as_slice(), original);
    assert!(!unique.document().is_dirty());

    let mut bytes = original;
    // Different file sections share the same virtual range. Forward mapping
    // alone would encode an apparent self-branch instead of rejecting it.
    macho_fixtures::put64(
        &mut bytes,
        macho_fixtures::section_at(cpu, 1) + 32,
        0x1000,
        false,
    );
    macho_fixtures::put64(&mut bytes, macho_fixtures::SYMBOLS + 16 + 8, 0x1000, false);
    let mut ambiguous = editor(bytes.clone());
    let cursor = FileOffset::new(macho_fixtures::CONTENT as u64);
    ambiguous.dispatch(Command::Goto(cursor)).unwrap();
    ambiguous.refresh_analysis();
    let image = ambiguous.executable().unwrap();
    assert_eq!(image.file_to_va(cursor), Ok(VirtualAddress::new(0x1000)));
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x1000)),
        Err(AddressError::Ambiguous),
    );
    let context = ambiguous.decode_context();
    assert!(matches!(
        ambiguous.assemble_at_cursor("jmp _target"),
        Err(Error::Analysis(_))
    ));
    assert!(
        ambiguous.symbols().is_none(),
        "reject the cursor before resolving source operands"
    );
    assert_eq!(ambiguous.cursor(), cursor);
    assert_eq!(ambiguous.decode_context(), context);
    assert_eq!(ambiguous.document().source().as_slice(), bytes);
    assert_eq!(ambiguous.document().generation(), 0);
}

#[test]
fn textual_assembly_rejects_object_file_symbols_without_unique_roundtrips() {
    use crate::formats::{AddressError, VirtualAddress};

    let cpu = 0x0100_0007;
    for virtual_overlap in [true, false] {
        let mut bytes = macho_fixtures::object(cpu, false, &[]);
        let second = macho_fixtures::section_at(cpu, 1);
        let target_file = if virtual_overlap {
            // The cursor VA remains unique, but _target shares its VA with
            // another byte in __text. Both symbols remain valid file targets.
            macho_fixtures::put64(&mut bytes, second + 32, 0x1040, false);
            macho_fixtures::put64(&mut bytes, macho_fixtures::SYMBOLS + 16 + 8, 0x1040, false);
            FileOffset::new(macho_fixtures::DATA as u64)
        } else {
            // The other direction is ambiguous: these file bytes belong to
            // two different declared section VAs.
            macho_fixtures::put32(
                &mut bytes,
                second + 48,
                (macho_fixtures::CONTENT + 0x20) as u32,
                false,
            );
            FileOffset::new((macho_fixtures::CONTENT + 0x20) as u64)
        };
        let mut editor = editor(bytes.clone());
        let cursor = FileOffset::new(macho_fixtures::CONTENT as u64);
        editor.dispatch(Command::Goto(cursor)).unwrap();
        let index = named(&mut editor, "_target");
        assert_eq!(
            editor.symbols().unwrap().entries[index].target,
            SymbolTarget::File(target_file)
        );
        let image = editor.executable().unwrap();
        assert_eq!(image.va_to_file(VirtualAddress::new(0x1000)), Ok(cursor));
        if virtual_overlap {
            assert_eq!(
                image.file_to_va(target_file),
                Ok(VirtualAddress::new(0x1040))
            );
            assert_eq!(
                image.va_to_file(VirtualAddress::new(0x1040)),
                Err(AddressError::Ambiguous)
            );
        } else {
            assert_eq!(image.file_to_va(target_file), Err(AddressError::Ambiguous));
        }
        let context = editor.decode_context();
        assert!(matches!(
            editor.assemble_at_cursor("jmp _target"),
            Err(Error::Assembly(
                crate::assembly::AssemblyError::UnresolvedSymbol(_)
            ))
        ));
        assert_eq!(editor.cursor(), cursor);
        assert_eq!(editor.decode_context(), context);
        assert_eq!(editor.document().source().as_slice(), bytes);
        assert_eq!(editor.document().generation(), 0);
    }
}

#[test]
fn textual_assembly_preserves_automatic_and_explicit_raw_address_modes() {
    use crate::{formats::VirtualAddress, instructions::DecodeMode};

    let bytes = vec![0x90; 0x40];
    let mut editor = editor(bytes.clone());
    editor.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
    assert_eq!(
        editor.assemble_at_cursor("jmps 20").unwrap(),
        [vec![0xeb, 0x1c]]
    );
    assert!(editor.executable().is_none());
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_32));
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x140000000)))
        .unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
        .unwrap();
    assert_eq!(
        editor.assemble_at_cursor("jmps 00000001`40000020").unwrap(),
        [vec![0xeb, 0x1c]]
    );
    assert_eq!(editor.cursor(), FileOffset::new(2));
    assert_eq!(editor.document().source().as_slice(), bytes);
    assert_eq!(editor.document().generation(), 0);
}

#[test]
fn aarch64_assembly_uses_updated_executable_symbol_addresses() {
    let mut bytes = fixtures::pe64();
    bytes[0x84..0x86].copy_from_slice(&0xaa64_u16.to_le_bytes()); // IMAGE_FILE_MACHINE_ARM64
    let mut editor = editor(bytes);
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(
        editor.assemble_at_cursor("b @entry_symbol").unwrap(),
        [[0, 0, 0, 0x14]],
    );

    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x440), &0x1018_u32.to_le_bytes())
        .unwrap();
    assert!(editor.symbols().is_none());
    assert_eq!(
        editor.assemble_at_cursor("b @entry_symbol").unwrap(),
        [[6, 0, 0, 0x14]],
    );
    assert_eq!(editor.cursor(), FileOffset::new(0x200));
    assert!(editor.document().is_dirty());
}

#[test]
fn sectionless_elf_import_slot_supplies_a_target_for_f6_reference_search() {
    let mut bytes = fixtures::sectionless_elf64();
    // Both indirect calls read the JUMP_SLOT at 0x300.
    bytes[0x310..0x316].copy_from_slice(&[0xff, 0x15, 0xea, 0xff, 0xff, 0xff]);
    bytes[0x318..0x31e].copy_from_slice(&[0xff, 0x15, 0xe2, 0xff, 0xff, 0xff]);
    let mut editor = editor(bytes);
    let import = named(&mut editor, "external");
    editor.dispatch(Command::GotoSymbol(import)).unwrap();
    assert_eq!(editor.cursor().get(), 0x300);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    for (command, expected) in [
        (Command::FindReferences, 0x310),
        (Command::NextReference, 0x318),
    ] {
        editor.dispatch(command).unwrap();
        let hit = (0..64)
            .find_map(|_| match editor.step_search(23).unwrap().unwrap() {
                SearchProgress::Pending { .. } => None,
                result => Some(result),
            })
            .expect("the bounded scan reaches the next exact instruction reference");
        assert_eq!(hit, SearchProgress::Found(FileOffset::new(expected)));
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(editor.cursor().get(), expected);
    }
    for expected in [0x318, 0x310] {
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor().get(), expected);
    }
    assert!(!editor.document().is_dirty());
}
