use super::*;
use crate::{
    Command, Editor, Error, MemorySource, ReferenceDomain, ReferenceKind, ReferenceListProgress,
    ReferenceScope, SearchProgress, ViewMode, instructions::DecodeMode, parse_dos_address,
};

#[path = "../../../../tests/fixtures/dos_images.rs"]
mod fixtures;
use fixtures::{
    BRANCH, COM_SAMPLE, ENTRY, LOAD, OVERLAY, WORD, far_jump_mz, far_slot_mz, mz, put16, put32,
};

use super::pe_edit_tests::fixture as pe_images;

fn offset(n: usize) -> FileOffset {
    FileOffset::new(n as u64)
}

fn inspect_bytes(bytes: Vec<u8>) -> Result<Executable, FormatError> {
    Ok(inspect(&mut Document::new(MemorySource::new(bytes)), None)?.unwrap())
}

fn dos_assembly_editor(bytes: Vec<u8>, at: usize) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(offset(at))).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
}

fn assert_image(editor: &mut Editor<MemorySource>, expected: &[u8]) {
    assert_eq!(editor.document().len(), expected.len() as u64);
    for (index, chunk) in expected.chunks(crate::MAX_READ_BYTES).enumerate() {
        let mut actual = vec![0; chunk.len()];
        let read = editor
            .document_mut()
            .read_at(offset(index * crate::MAX_READ_BYTES), &mut actual)
            .unwrap();
        assert_eq!(read, chunk.len());
        assert_eq!(actual, chunk);
    }
}

#[test]
fn relocation_marks_clip_to_each_row_and_drop_raw_or_stale_metadata() {
    let mut editor = Editor::new(Document::new(MemorySource::new(far_jump_mz())), false);
    editor.refresh_analysis();
    let marks = |editor: &Editor<MemorySource>, at, len| {
        editor.relocation_marks(FileRange {
            offset: offset(at),
            len,
        })
    };
    assert_eq!(
        &marks(&editor, ENTRY, 4)[..5],
        &[false, false, false, true, false]
    );
    assert_eq!(&marks(&editor, ENTRY + 4, 2)[..2], &[true, false]);
    assert_eq!(marks(&editor, ENTRY + 4, 0), [false; 64]);
    assert_eq!(marks(&editor, 0x1c, 4), [false; 64]);
    editor.dispatch(Command::SetRaw(true)).unwrap();
    assert_eq!(marks(&editor, ENTRY, 5), [false; 64]);
    editor.dispatch(Command::SetRaw(false)).unwrap();
    editor.refresh_analysis();
    assert!(marks(&editor, ENTRY, 5)[4]);
    editor.document_mut().overwrite(offset(0x1c), &[9]).unwrap();
    assert_eq!(marks(&editor, ENTRY, 7), [false; 64]);
    editor.refresh_analysis();
    assert_eq!(
        &marks(&editor, ENTRY + 3, 5)[..5],
        &[false, false, true, true, false]
    );
}

#[test]
fn dos_mz_assembly_encodes_near_destinations_in_the_active_cs() {
    let mut bytes = mz();
    put16(&mut bytes, 6, 0);
    let mut editor = dos_assembly_editor(bytes, ENTRY);
    assert_eq!(editor.assemble_at_cursor("nop").unwrap(), [vec![0x90]]);
    assert_eq!(
        editor.assemble_at_cursor("jmps 7A").unwrap(),
        [vec![0xeb, 4]]
    );
    assert_eq!(
        editor.assemble_at_cursor("jmps .3A").unwrap(),
        [vec![0xeb, 4]]
    );
    assert_eq!(
        editor.assemble_at_cursor("jmps $").unwrap(),
        [vec![0xeb, 0xfe]]
    );
    assert!(editor.assemble_at_cursor("jmps .10").is_err());

    let patch = editor
        .preview_assembly_patch(
            "jmps 7B",
            0,
            crate::AssemblySpan::CurrentInstruction,
            crate::AssemblyPadding::Preserve,
        )
        .unwrap();
    assert_eq!(patch.original(), [0xeb, 4]);
    assert_eq!(patch.replacement(), [0xeb, 5]);
    editor.apply_assembly_patch(&patch).unwrap();
    editor.dispatch(Command::Undo).unwrap();
    let mut bytes = [0; 2];
    editor
        .document_mut()
        .read_at(offset(ENTRY), &mut bytes)
        .unwrap();
    assert_eq!(bytes, [0xeb, 4]);
}

#[test]
fn dos_mz_assembly_wraps_ip_at_the_end_of_a_nonzero_cs() {
    let source = LOAD + 0x30 + 0xfffe;
    let size = source + 2;
    let mut bytes = mz();
    bytes.resize(size, 0);
    put16(&mut bytes, 2, (size % 512) as u16);
    put16(&mut bytes, 4, size.div_ceil(512) as u16);
    put16(&mut bytes, 6, 0);
    bytes[source..].copy_from_slice(&[0xeb, 0]);
    let mut editor = dos_assembly_editor(bytes, source);
    assert_eq!(
        editor.assemble_at_cursor("jmps 70").unwrap(),
        [vec![0xeb, 0]]
    );
    assert!(editor.assemble_at_cursor("jmps .10030").is_err());
}

#[test]
fn dos_mz_assembly_outside_the_known_cs_preserves_full_linear_distances() {
    let mut bytes = fixtures::late_call_mz();
    let mut editor = dos_assembly_editor(bytes.clone(), 0x10074);
    assert_eq!(editor.assemble_at_cursor("nop").unwrap(), [vec![0x90]]);
    for source in ["jmp 1007A", "jmp .1003A"] {
        assert_eq!(
            editor.assemble_at_cursor(source).unwrap(),
            [vec![0xe9, 3, 0]]
        );
    }
    assert_eq!(
        editor.assemble_at_cursor("jmps $").unwrap(),
        [vec![0xeb, 0xfe]]
    );
    // The low 16 bits match, but dropping a whole segment would reach the wrong byte.
    assert!(editor.assemble_at_cursor("jmp 7A").is_err());
    assert!(!editor.document().is_dirty());
    let patch = editor
        .preview_assembly_patch(
            "nop",
            0,
            crate::AssemblySpan::CurrentInstruction,
            crate::AssemblyPadding::Preserve,
        )
        .unwrap();
    editor.apply_assembly_patch(&patch).unwrap();
    assert_eq!(editor.cursor(), offset(0x10075));
    assert!(editor.document().is_dirty());
    bytes[0x10074] = 0x90;
    assert_image(&mut editor, &bytes);
    editor.dispatch(Command::Undo).unwrap();
    assert!(!editor.document().is_dirty());
    bytes[0x10074] = 0x9a;
    assert_image(&mut editor, &bytes);
}

#[test]
fn dos_mz_assembly_checks_the_stored_module_and_the_known_cs_independently() {
    let mut bytes = fixtures::late_call_mz();
    let last = bytes.len() - 1;
    let end_of_cs = LOAD + 0x30 + 0xffff;
    for at in [LOAD, end_of_cs, last] {
        bytes[at] = 0x90;
    }
    let mut editor = dos_assembly_editor(bytes.clone(), LOAD);
    // A stored byte before the entry CS has no inferred IP.
    assert_eq!(
        editor.assemble_at_cursor("mov ax,1").unwrap(),
        [vec![0xb8, 1, 0], vec![0xc7, 0xc0, 1, 0]]
    );
    for at in [end_of_cs, last] {
        editor.dispatch(Command::Goto(offset(at))).unwrap();
        assert_eq!(editor.assemble_at_cursor("nop").unwrap(), [vec![0x90]]);
        assert!(editor.assemble_at_cursor("mov ax,1").is_err());
    }
    assert!(!editor.document().is_dirty());
    assert_image(&mut editor, &bytes);
}

#[test]
fn dos_mz_assembly_preserves_a_far_selector_relocation() {
    let bytes = far_jump_mz();
    let mut editor = dos_assembly_editor(bytes.clone(), ENTRY);
    let patch = editor
        .preview_assembly_patch(
            "call 0001:0005",
            0,
            crate::AssemblySpan::CurrentInstruction,
            crate::AssemblyPadding::Preserve,
        )
        .unwrap();
    assert_eq!(patch.original(), [0xea, 4, 0, 1, 0]);
    assert_eq!(patch.replacement(), [0x9a, 5, 0, 1, 0]);
    assert_eq!(editor.document().generation(), 0);

    editor.apply_assembly_patch(&patch).unwrap();
    let mut saved = vec![0; bytes.len()];
    editor
        .document_mut()
        .read_at(offset(0), &mut saved)
        .unwrap();
    assert_eq!(saved[..ENTRY], bytes[..ENTRY]);
    assert_eq!(saved[ENTRY..ENTRY + 5], [0x9a, 5, 0, 1, 0]);
    assert_eq!(saved[ENTRY + 5..], bytes[ENTRY + 5..]);
    editor.refresh_analysis();
    let record = &editor.executable().unwrap().records[0];
    assert_eq!(record.record.offset, offset(0x1c));
    assert_eq!(record.target.unwrap().offset, offset(ENTRY + 3));
}

#[test]
fn dos_mz_assembly_can_replace_relocated_calls_and_jumps_without_moving_the_word() {
    for opcode in [0x9a, 0xea] {
        let mut original = far_jump_mz();
        original[ENTRY] = opcode;
        let mut editor = dos_assembly_editor(original.clone(), ENTRY);
        assert_eq!(editor.assemble_at_cursor("nop").unwrap(), [vec![0x90]]);
        let patch = editor
            .preview_assembly_patch(
                "nop",
                0,
                crate::AssemblySpan::CurrentInstruction,
                crate::AssemblyPadding::Preserve,
            )
            .unwrap();
        assert_eq!(patch.original(), &original[ENTRY..ENTRY + 5]);
        assert_eq!(patch.replacement(), [0x90]);
        assert!(!editor.document().is_dirty());
        editor.apply_assembly_patch(&patch).unwrap();
        assert!(editor.document().is_dirty());
        assert_eq!(editor.cursor(), offset(ENTRY + 1));
        let mut expected = original.clone();
        expected[ENTRY] = 0x90;
        let mut actual = vec![0; original.len()];
        editor
            .document_mut()
            .read_at(offset(0), &mut actual)
            .unwrap();
        assert_eq!(actual, expected);
        editor.dispatch(Command::Undo).unwrap();
        editor
            .document_mut()
            .read_at(offset(0), &mut actual)
            .unwrap();
        assert_eq!(actual, original);
        assert!(!editor.document().is_dirty());
        editor.dispatch(Command::Redo).unwrap();
        editor
            .document_mut()
            .read_at(offset(0), &mut actual)
            .unwrap();
        assert_eq!(actual, expected);
    }
}

#[test]
fn dos_mz_assembly_padding_can_overwrite_a_following_word_without_rewriting_the_table() {
    let mut bytes = far_jump_mz();
    bytes[ENTRY - 1] = 0x90;
    let mut editor = dos_assembly_editor(bytes.clone(), ENTRY - 1);
    let patch = editor
        .preview_assembly_patch(
            "nop",
            0,
            crate::AssemblySpan::Explicit(6),
            crate::AssemblyPadding::Nop,
        )
        .unwrap();
    assert_eq!(patch.replacement(), [0x90; 6]);
    assert_eq!(editor.cursor(), offset(ENTRY - 1));
    assert_eq!(editor.document().generation(), 0);
    editor.apply_assembly_patch(&patch).unwrap();
    assert!(editor.document().is_dirty());
    bytes[ENTRY - 1..ENTRY + 5].fill(0x90);
    let mut actual = vec![0; bytes.len()];
    editor
        .document_mut()
        .read_at(offset(0), &mut actual)
        .unwrap();
    assert_eq!(actual, bytes);
    editor.refresh_analysis();
    assert_eq!(
        editor.executable().unwrap().records[0]
            .target
            .unwrap()
            .offset,
        offset(ENTRY + 3)
    );
}

#[test]
fn dos_mz_assembly_cannot_grow_the_load_module() {
    let mut bytes = mz();
    put16(&mut bytes, 6, 0);
    bytes[OVERLAY - 1] = 0x90;
    let mut editor = dos_assembly_editor(bytes, OVERLAY - 1);
    assert_eq!(editor.assemble_at_cursor("nop").unwrap(), [vec![0x90]]);
    assert!(editor.assemble_at_cursor("mov ax,1").is_err());
    editor.dispatch(Command::Goto(offset(OVERLAY))).unwrap();
    assert!(editor.assemble_at_cursor("nop").is_err());
    assert_eq!(editor.document().generation(), 0);
}

#[test]
fn dos_overlay_headers_keep_rebased_file_positions_and_root_addresses_separate() {
    let image = inspect_bytes(fixtures::nested_overlays(false)).unwrap();
    let overlays = image.dos_overlays();
    assert_eq!(overlays.len(), 2);
    assert_eq!(image.entry, Some(VirtualAddress::new(0)));
    assert_eq!(image.regions.len(), 1);
    assert_eq!(image.file_to_va(offset(0x180)), Err(AddressError::Unmapped));
    for (index, start, end, size) in [(0, 0x140, 0x1d0, 0x90), (1, 0x1d0, 0x250, 0x80)] {
        let overlay = &overlays[index];
        assert_eq!(
            overlay.range,
            FileRange {
                offset: offset(start),
                len: 0x40
            }
        );
        assert_eq!(
            overlay.header.entry_file_offset(),
            Some(offset(start + 0x40))
        );
        assert_eq!(overlay.header.overlay.unwrap().offset, offset(end));
        let fields = image.dos_overlay_fields(index).unwrap();
        assert_eq!(fields[1].value, size);
        assert_eq!(fields[1].range.offset, offset(start + 2));
        assert_eq!(
            fields[13].name,
            format!("DOS.Overlay[{}].e_ovno", index + 1)
        );
        assert_eq!(fields[13].value, index as u64 + 1);
        let record = image
            .records
            .iter()
            .find(|row| row.record == overlay.range)
            .unwrap();
        assert_eq!(record.kind, StructureKind::Header);
        assert_eq!(record.target, Some(overlay.range));
    }
}

#[test]
fn dos_overlay_chain_stops_at_padding_malformed_headers_and_the_count_limit() {
    let padded = inspect_bytes(fixtures::nested_overlays(true)).unwrap();
    assert!(padded.dos_overlays().is_empty());
    assert_eq!(padded.dos.unwrap().overlay.unwrap().offset, offset(OVERLAY));
    for (field, invalid_value) in [(2, 512), (4, 0), (0x18, 0x3f), (8, 0x100)] {
        let mut malformed = fixtures::nested_overlays(false);
        put16(&mut malformed, 0x1d0 + field, invalid_value);
        let image = inspect_bytes(malformed).unwrap();
        assert_eq!(image.dos_overlays().len(), 1);
        assert_eq!(
            image.dos_overlays()[0].header.overlay.unwrap().offset,
            offset(0x1d0)
        );
    }
    let mut truncated = fixtures::nested_overlays(false);
    truncated.truncate(0x250 - 1);
    assert_eq!(inspect_bytes(truncated).unwrap().dos_overlays().len(), 1);

    let example = fixtures::nested_overlays(false);
    let mut repeated = example[..OVERLAY].to_vec();
    for _ in 0..100 {
        repeated.extend_from_slice(&example[OVERLAY..0x1d0]);
    }
    let image = inspect_bytes(repeated).unwrap();
    assert_eq!(image.dos_overlays().len(), 64);
    assert_eq!(image.dos.unwrap().overlay.unwrap().offset, offset(OVERLAY));
}

#[test]
fn explicit_com_maps_entry_segment_branches_and_reference_sources() {
    let mut editor = Editor::new(Document::new(MemorySource::new(COM_SAMPLE.to_vec())), false);
    editor.refresh_analysis();
    assert!(editor.executable().is_none());
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_32));

    editor.dispatch(Command::SetDosCom(true)).unwrap();
    editor.refresh_analysis();
    let image = editor.executable().unwrap();
    assert_eq!((image.format, image.bitness), (BinaryFormat::Com, 16));
    assert_eq!(image.entry, Some(VirtualAddress::new(0x100)));
    assert!(image.dos.is_none());
    assert!(image.fields.is_empty());
    assert!(image.records.is_empty());
    let context = editor.decode_context();
    assert_eq!(context.mode, Some(DecodeMode::X86_16));
    assert!(context.overridden);

    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    assert_eq!(editor.view_address(offset(0)), (0x100, true));
    editor.goto_expression("0000:0104").unwrap();
    assert_eq!(editor.cursor(), offset(4));
    for rejected in ["0001:00F4", "0:00FF", "0:0110", "0:10000", ".10000"] {
        assert!(editor.goto_expression(rejected).is_err(), "{rejected}");
        assert_eq!(editor.cursor(), offset(4));
    }
    editor.dispatch(Command::GotoRegion(0)).unwrap();
    assert_eq!(editor.cursor(), offset(0));
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let rows = editor.code_rows(3).unwrap();
    assert_eq!(rows[0].instruction.address.get(), 0x100);
    assert_eq!(rows[0].branch_target().unwrap().address.get(), 0x104);
    assert_eq!(rows[0].branch_number, Some(1));
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), offset(4));
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: None,
        })
        .unwrap();
    for _ in 0..COM_SAMPLE.len() {
        if editor.step_reference_list(4).unwrap() == crate::ReferenceListProgress::Complete {
            break;
        }
    }
    let references = editor.reference_list().unwrap();
    assert_eq!(
        references.progress(),
        crate::ReferenceListProgress::Complete
    );
    assert_eq!(references.query().domain, crate::ReferenceDomain::Com);
    assert_eq!(
        references.query().classes(),
        "Near branch, CS-relative near and far slots"
    );
    assert_eq!(references.query().destination.get(), 0x104);
    assert_eq!(references.hits().len(), 1);
    assert_eq!(references.hits()[0].source.offset, offset(0));
    assert_eq!(references.hits()[0].bytes(), &[0xeb, 0x02]);
    editor.dispatch(Command::CloseReferenceList).unwrap();
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), offset(0));

    editor.code_rows(1).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: None,
        })
        .unwrap();
    editor.dispatch(Command::SetDosCom(false)).unwrap();
    editor.refresh_analysis();
    assert!(editor.executable().is_none());
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_32));
    assert!(editor.reference_list().is_none());
    assert!(editor.dispatch(Command::ReturnBranch).is_err());
    assert_eq!(editor.cursor(), offset(4));
    assert!(editor.dispatch(Command::GotoEntry).is_err());
}

#[test]
fn com_segment_wrap_excludes_the_psp_and_the_file_only_tail() {
    let mut bytes = vec![0x90; 0xff04];
    bytes[..4].copy_from_slice(&[0xff, 0x26, 0x06, 0x01]); // jmp word [0106h]
    bytes[6..8].copy_from_slice(&0x0108u16.to_le_bytes());
    bytes[0xfefd..0xff00].copy_from_slice(&[0xe9, 0x00, 0x01]); // IP wraps to 0100h
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::SetDosCom(true)).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let rows = editor.code_rows(1).unwrap();
    assert!(rows[0].operand.is_none());
    assert!(rows[0].branch_target().is_none());
    assert!(rows[0].branch_number.is_none());
    assert!(rows[0].branch_problem.unwrap().contains("runtime"));
    editor.goto_expression("0000:FFFD").unwrap();
    let rows = editor.code_rows(2).unwrap();
    assert_eq!(rows[0].instruction.address.get(), 0xfffd);
    assert_eq!(rows[0].branch_target().unwrap().address.get(), 0x100);
    assert_eq!(rows[1].offset, offset(0xff00));
    assert!(!rows[1].mapped);
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), offset(0));
    editor.goto_expression("0000:FFFF").unwrap();
    assert_eq!(editor.cursor(), offset(0xfeff));
    for rejected in [".10000", ".00FF", "0:10000"] {
        assert!(editor.goto_expression(rejected).is_err(), "{rejected}");
        assert_eq!(editor.cursor(), offset(0xfeff));
    }
    editor.goto_expression("FF00").unwrap();
    assert_eq!(editor.cursor(), offset(0xff00));
    let image = editor.executable().unwrap();
    assert_eq!(image.regions[0].file.len, 0xff00);
    assert!(image.notes.iter().any(|note| note.contains("FO 0xFF00")));
}

#[test]
fn com_empty_input_and_return_to_detected_mz_keep_raw_access() {
    let mut empty = Editor::new(Document::new(MemorySource::new(vec![])), false);
    empty.dispatch(Command::SetDosCom(true)).unwrap();
    assert!(empty.dispatch(Command::GotoEntry).is_err());
    assert!(empty.executable().unwrap().regions.is_empty());
    assert_eq!(empty.cursor(), offset(0));

    let mut editor = Editor::new(Document::new(MemorySource::new(mz())), false);
    editor.refresh_analysis();
    assert_eq!(editor.executable().unwrap().format, BinaryFormat::Mz);
    editor.dispatch(Command::SetDosCom(true)).unwrap();
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.cursor(), offset(0));
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor.refresh_analysis();
    assert!(editor.executable().is_none());
    editor.dispatch(Command::SetRaw(false)).unwrap();
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.cursor(), offset(ENTRY));
    let mut unchanged = vec![0; mz().len()];
    editor
        .document_mut()
        .read_at(offset(0), &mut unchanged)
        .unwrap();
    assert_eq!(unchanged, mz());
    assert!(!editor.document().is_dirty());
}

#[test]
fn header_and_relocations_retain_separate_exact_spans() {
    let bytes = mz();
    let image = inspect_bytes(bytes.clone()).unwrap();
    assert_eq!((image.format, image.bitness), (BinaryFormat::Mz, 16));
    let dos = image.dos.unwrap();
    assert_eq!(dos.entry.to_string(), "0003:0004");
    assert_eq!(dos.stack.to_string(), "0040:1234");
    assert_eq!(
        dos.load,
        FileRange {
            offset: offset(LOAD),
            len: 0x100
        }
    );
    assert_eq!(
        dos.overlay,
        Some(FileRange {
            offset: offset(OVERLAY),
            len: 16
        })
    );
    assert_eq!(image.va_to_file(dos.entry.linear()), Ok(offset(ENTRY)));
    assert_eq!(
        image.file_to_va(offset(OVERLAY)),
        Err(AddressError::Unmapped)
    );
    assert_eq!(
        image.file_to_va(offset(LOAD - 1)),
        Err(AddressError::Unmapped)
    );
    assert!(image.image_base.is_none());
    for field in &image.fields {
        let index = field.range.offset.get() as usize;
        assert_eq!(
            field.value,
            u64::from(u16::from_le_bytes(
                bytes[index..index + 2].try_into().unwrap()
            ))
        );
        assert_eq!(field.range.len, 2);
    }
    assert_eq!(image.records.len(), 2);
    assert_eq!(
        image.records[0].record,
        FileRange {
            offset: offset(0x1c),
            len: 4
        }
    );
    assert_eq!(
        image.records[0].target,
        Some(FileRange {
            offset: offset(WORD),
            len: 2
        })
    );
    assert_eq!(image.records[1].record.offset, offset(0x20));
    assert_eq!(image.records[1].status, StructureStatus::Unsupported);
    assert!(image.records[1].target.is_none());
}

#[test]
fn dos_relocation_lookup_uses_the_written_span() {
    let image = inspect_bytes(mz()).unwrap();
    let lookup = |start, len| {
        image
            .relocation_writes_overlapping(FileRange {
                offset: offset(start),
                len,
            })
            .map(|(_, _, record)| record.record.offset)
            .collect::<Vec<_>>()
    };
    assert_eq!(lookup(WORD + 1, 1), [offset(0x1c)]);
    assert!(lookup(WORD - 1, 1).is_empty());
    assert!(lookup(WORD + 2, 1).is_empty());
    assert!(lookup(WORD, 0).is_empty());
    assert!(lookup(0x1c, 4).is_empty());
}

#[test]
fn dos_instruction_relocations_come_from_the_displayed_instruction() {
    let bytes = far_jump_mz();
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(offset(ENTRY + 1))).unwrap();
    editor.code_viewport(offset(ENTRY), 4).unwrap();

    let query = editor.instruction_relocations().unwrap();
    assert!(!query.incomplete);
    assert_eq!(query.instruction.offset, offset(ENTRY));
    assert_eq!(query.instruction.len, 5);
    let rows = editor
        .instruction_relocation_rows(query)
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].record.offset, offset(0x1c));
    assert_eq!(rows[0].write.offset, offset(ENTRY + 3));
    assert_eq!(editor.cursor(), offset(ENTRY + 1));
    assert!(!editor.document().is_dirty());

    let selection = rows[0].selection;
    assert_eq!(
        editor.goto_instruction_relocation(selection).unwrap(),
        crate::Effect::PositionViewport(offset(0x1c)),
    );
    assert_eq!(editor.mode(), ViewMode::Hex);
    assert_eq!(editor.cursor(), offset(0x1c));
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.mode(), ViewMode::Code);
    assert_eq!(editor.cursor(), offset(ENTRY + 1));

    editor.document_mut().overwrite(offset(0x1c), &[0]).unwrap();
    assert_eq!(editor.instruction_relocation_rows(query).count(), 0);
    assert!(editor.goto_instruction_relocation(selection).is_err());
    assert_eq!(editor.cursor(), offset(ENTRY + 1));
}

#[test]
fn full_final_page_and_short_zm_header_are_recognized() {
    let mut bytes = mz();
    bytes.resize(514, 0);
    bytes[..2].copy_from_slice(b"ZM");
    put16(&mut bytes, 2, 0);
    put16(&mut bytes, 8, 3);
    put32(&mut bytes, 0x3c, 0x1f0);
    bytes[0x1f0..0x1f4].copy_from_slice(b"PE\0\0");
    let image = inspect_bytes(bytes).unwrap();
    let dos = image.dos.unwrap();
    assert_eq!(
        dos.load,
        FileRange {
            offset: offset(48),
            len: 464
        }
    );
    assert_eq!(
        dos.overlay,
        Some(FileRange {
            offset: offset(512),
            len: 2
        })
    );
    assert!(
        !image
            .fields
            .iter()
            .any(|field| field.name == "DOS.e_lfanew")
    );
}

#[test]
fn invalid_newer_chains_and_unsupported_signatures_preserve_the_dos_mapping() {
    for (pointer, magic, message, has_target) in [
        (0xfffffffe, *b"    ", "Invalid newer-header pointer", false),
        (0x20, *b"    ", "Invalid newer-header pointer", false),
        (OVERLAY as u32, *b"NE\0\0", "NE signature", true),
        (OVERLAY as u32, *b"LX\0\0", "LX signature", true),
        (OVERLAY as u32, *b"LE\0\0", "LE signature", true),
        (OVERLAY as u32, *b"PE\0\0", "PE header rejected", true),
    ] {
        let mut bytes = mz();
        put32(&mut bytes, 0x3c, pointer);
        bytes[OVERLAY..OVERLAY + 4].copy_from_slice(&magic);
        let image = inspect_bytes(bytes).unwrap();
        assert_eq!(image.format, BinaryFormat::Mz);
        assert_eq!(image.va_to_file(image.entry.unwrap()), Ok(offset(ENTRY)));
        assert!(
            image.notes.iter().any(|note| note.contains(message)),
            "{message}"
        );
        assert_eq!(
            image.dos.unwrap().newer_header,
            has_target.then_some(offset(OVERLAY))
        );
    }
}

#[test]
fn malformed_dos_headers_and_table_spans_are_rejected_before_mapping() {
    for (at, field, message) in [
        (2, 512, "last-page"),
        (4, 0, "page count"),
        (4, 2, "out-of-range structure"),
        (8, 1, "paragraph header"),
        (8, 0x100, "paragraph header"),
        (6, u16::MAX, "relocation table"),
        (24, 24, "relocation table"),
        (24, 62, "relocation table"),
    ] {
        let mut bytes = mz();
        put16(&mut bytes, at, field);
        assert!(
            inspect_bytes(bytes)
                .unwrap_err()
                .to_string()
                .contains(message),
            "{message}"
        );
    }
    let original = mz();
    for end in 2..OVERLAY {
        assert!(
            inspect_bytes(original[..end].to_vec()).is_err(),
            "truncated at {end:X}"
        );
    }
}

#[test]
fn dos_mz_large_table_allows_an_unrelated_patch_and_preserves_every_record() {
    let (mut original, load) = fixtures::many_mz_relocations(12_997);
    let mut editor = dos_assembly_editor(original.clone(), load);
    let patch = editor
        .preview_assembly_patch(
            "nop",
            0,
            crate::AssemblySpan::CurrentInstruction,
            crate::AssemblyPadding::Preserve,
        )
        .unwrap();
    assert_eq!(patch.original(), [0x1e]);
    assert_eq!(patch.replacement(), [0x90]);
    editor.apply_assembly_patch(&patch).unwrap();
    assert!(editor.document().is_dirty());
    original[load] = 0x90;
    assert_image(&mut editor, &original);
}

#[test]
fn dos_mz_full_range_includes_the_last_record_and_its_branch() {
    for count in [4096, 4097, 12_997, u16::MAX] {
        let (bytes, load) = fixtures::many_mz_relocations(count);
        let last = usize::from(count) - 1;
        let table_end = 0x1c + last * 4;
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(offset(load + 4))).unwrap();
        let rows = editor.code_viewport(offset(load), 3).unwrap();
        assert!(rows[1].branch_target().is_some(), "{count}");
        let query = editor.instruction_relocations().unwrap();
        assert!(!query.incomplete);
        let hits = editor
            .instruction_relocation_rows(query)
            .collect::<Vec<_>>();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].write.offset, offset(load + 4));
        assert_eq!(hits[0].record.offset, offset(table_end));
        let image = editor.executable().unwrap();
        assert!(image.records.len() <= MAX_FORMAT_RECORDS);
        assert!(!image.notes.iter().any(|note| note.contains("capped")));
        assert!(image.structure_ref(last + 1).is_none());
        let selection = image.structure_ref(last).unwrap();
        assert_eq!(hits[0].selection, selection);
        editor.goto_instruction_relocation(selection).unwrap();
        assert_eq!(
            (editor.mode(), editor.cursor()),
            (ViewMode::Hex, offset(table_end))
        );
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(
            (editor.mode(), editor.cursor()),
            (ViewMode::Code, offset(load + 4))
        );
        editor
            .dispatch(Command::GotoStructureRecord(selection))
            .unwrap();
        assert_eq!(editor.cursor(), offset(table_end));
        editor.dispatch(Command::GotoStructure(selection)).unwrap();
        assert_eq!(editor.cursor(), offset(load + 4));
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn dos_mz_invalid_last_word_stays_browsable_without_a_target() {
    let (mut bytes, _) = fixtures::many_mz_relocations(4097);
    let at = 0x1c + 4096 * 4;
    put16(&mut bytes, at + 2, u16::MAX);
    let image = inspect_bytes(bytes).unwrap();
    assert_eq!(image.structure_count(), 4097);
    assert!(!image.dos_relocations_complete());
    let record = image.structure_record(4096).unwrap();
    assert_eq!(record.record.offset, offset(at));
    assert_eq!(record.status, StructureStatus::Unsupported);
    assert!(record.target.is_none());
    assert!(image.structure_record(4097).is_none());
}

#[test]
fn dos_mz_overlay_headers_are_not_relocation_records() {
    let mut editor = dos_assembly_editor(fixtures::nested_overlays(false), LOAD);
    assert_eq!(editor.assemble_at_cursor("push ds").unwrap(), [vec![0x1e]]);
}

#[test]
fn edit_and_navigation_preserve_header_overlay_and_load_address_domains() {
    let original = mz();
    let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.cursor(), offset(ENTRY));
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_16));
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.goto_expression("0003:0004").unwrap();
    let rows = editor.code_rows(2).unwrap();
    assert_eq!(rows[0].instruction.address.get(), 0x34);
    assert!(rows[0].instruction.text.contains("0x000a"));
    assert_eq!(
        rows[0].instruction.direct_branch.unwrap().address.get(),
        0x3a
    );
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), offset(BRANCH));
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), offset(ENTRY));
    for invalid in ["0000:0100", "FFFF:FFFF", "10000:0000", "0:10000", "1:2:3"] {
        assert!(editor.goto_expression(invalid).is_err(), "{invalid}");
        assert_eq!(editor.cursor(), offset(ENTRY));
    }
    assert_eq!(
        parse_dos_address("FFFF:FFFF").unwrap().linear().get(),
        0x10ffef
    );
    editor.dispatch(Command::FindReferences).unwrap();
    assert!(matches!(
        editor.step_search(1024),
        Err(Error::ReferenceScanIncomplete)
    ));
    assert!(editor.assemble_at_cursor("nop").is_err());
    let record = editor.executable().unwrap().structure_ref(0).unwrap();
    editor.dispatch(Command::GotoStructure(record)).unwrap();
    assert_eq!(editor.cursor(), offset(WORD));
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(0xef)).unwrap();
    let mut logical = original.clone();
    editor
        .document_mut()
        .read_at(offset(0), &mut logical)
        .unwrap();
    let mut expected = original;
    expected[WORD] = 0xef;
    assert_eq!(logical, expected);
    assert!(editor.dispatch(Command::GotoStructure(record)).is_err());
    editor.complete_save(MemorySource::new(logical));
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.cursor(), offset(ENTRY));
    editor.dispatch(Command::SetRaw(true)).unwrap();
    assert!(editor.goto_expression("0003:0004").is_err());
    editor.goto_expression("74").unwrap();
    assert_eq!(editor.cursor(), offset(ENTRY));
}

#[test]
fn near_branch_wraps_within_initial_cs_and_unbacked_entry_does_not_move() {
    let cs = 0x1234_u16;
    let base = usize::from(cs) * 16;
    let start = LOAD + base + 0xfffe;
    let mut bytes = mz();
    bytes.resize(start + 2, 0);
    let len = bytes.len();
    put16(&mut bytes, 2, (len % 512) as u16);
    put16(&mut bytes, 4, len.div_ceil(512) as u16);
    put16(&mut bytes, 6, 0);
    put16(&mut bytes, 20, 0xfffe);
    put16(&mut bytes, 22, cs);
    bytes[start..start + 2].copy_from_slice(&[0xeb, 4]);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
    editor.dispatch(Command::GotoEntry).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let row = &editor.code_rows(1).unwrap()[0];
    assert_eq!(row.offset, offset(start));
    assert_eq!(
        row.instruction.direct_branch.unwrap().address.get(),
        base as u64 + 4
    );
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), offset(LOAD + base + 4));
    editor.dispatch(Command::FindReferences).unwrap();
    let progress = (0..32).find_map(|_| match editor.step_search(4096).unwrap() {
        Some(SearchProgress::Pending { .. }) => None,
        progress => progress,
    });
    assert_eq!(progress, Some(SearchProgress::Found(offset(start))));
    assert_eq!(editor.reference_hit().unwrap().bytes(), &[0xeb, 4]);

    let mut bytes = mz();
    put16(&mut bytes, 22, u16::MAX);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
    assert!(editor.dispatch(Command::GotoEntry).is_err());
    assert_eq!(editor.cursor(), offset(0));
    assert_eq!(
        editor.executable().unwrap().dos.unwrap().entry.segment,
        u16::MAX
    );
}

#[test]
fn dos_f6_tracks_the_active_code_segment_and_checked_far_selector() {
    let bytes = far_jump_mz();
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let check = |editor: &mut Editor<MemorySource>, target, source, width| {
        editor.dispatch(Command::Goto(offset(target))).unwrap();
        assert_eq!(editor.cursor(), offset(target));
        editor.dispatch(Command::FindReferences).unwrap();
        let progress = (0..bytes.len()).find_map(|_| match editor.step_search(1).unwrap() {
            Some(SearchProgress::Pending { .. }) => None,
            progress => progress,
        });
        assert_eq!(progress, Some(SearchProgress::Found(offset(source))));
        let hit = editor.reference_hit().unwrap();
        assert_eq!(hit.kind, ReferenceKind::Branch);
        assert_eq!(hit.source.offset, offset(source));
        assert_eq!(hit.destination.get(), (target - LOAD) as u64);
        assert_eq!(hit.bytes(), &bytes[source..source + width]);
    };
    check(&mut editor, LOAD + 0x14, ENTRY, 5);
    editor.code_viewport(offset(ENTRY), 1).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    check(&mut editor, LOAD + 0x18, LOAD + 0x14, 2);
}

#[test]
fn dos_f6_finds_checked_cs_far_slots_and_destinations() {
    for wide in [false, true] {
        for call in [false, true] {
            let bytes = far_slot_mz(wide, call);
            let length = if wide { 6 } else { 5 };
            for (relative, kind) in [
                (0x14, ReferenceKind::Branch),
                (0x50, ReferenceKind::AbsoluteMemory),
            ] {
                let target = offset(LOAD + relative);
                for (budget, bytewise) in [(1, false), (7, false), (128, true)] {
                    let mut editor =
                        Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
                    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
                    editor.dispatch(Command::Goto(target)).unwrap();
                    if bytewise {
                        editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
                    }
                    editor.dispatch(Command::FindReferences).unwrap();
                    let progress =
                        (0..bytes.len()).find_map(|_| match editor.step_search(budget).unwrap() {
                            Some(SearchProgress::Pending { .. }) => None,
                            progress => progress,
                        });
                    assert_eq!(progress, Some(SearchProgress::Found(offset(ENTRY))));
                    let hit = editor.reference_hit().unwrap();
                    assert_eq!(hit.kind, kind);
                    assert_eq!(hit.destination.get(), relative as u64);
                    assert_eq!(hit.bytes(), &bytes[ENTRY..ENTRY + length]);
                    assert_eq!(editor.cursor(), offset(ENTRY));
                    editor.dispatch(Command::ReturnBranch).unwrap();
                    assert_eq!(editor.cursor(), offset(ENTRY));
                    assert!(!editor.document().is_dirty());
                }
            }
        }
    }
}

#[test]
fn dos_far_reference_list_keeps_slots_with_unverified_destinations() {
    for selector in [0x22, 0x23, 7] {
        let mut bytes = far_slot_mz(false, true);
        let count = u16::from(selector != 0x22);
        put16(&mut bytes, 6, count);
        put16(&mut bytes, 0x1c, selector);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        for (relative, expected) in [(0x14, 0), (0x50, usize::from(selector != 7))] {
            editor
                .dispatch(Command::Goto(offset(LOAD + relative)))
                .unwrap();
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: None,
                    raw_pointers: None,
                })
                .unwrap();
            for _ in 0..bytes.len() {
                if editor.step_reference_list(3).unwrap() != ReferenceListProgress::Scanning {
                    break;
                }
            }
            let list = editor.reference_list().unwrap();
            assert_eq!(list.progress(), ReferenceListProgress::Complete);
            assert_eq!(list.hits().len(), expected, "selector at {selector:X}");
            if let Some(hit) = list.hits().first() {
                assert_eq!(hit.kind, ReferenceKind::AbsoluteMemory);
                assert_eq!(hit.source.offset, offset(ENTRY));
                assert_eq!(hit.bytes(), &bytes[ENTRY..ENTRY + 5]);
            }
        }
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn dos_far_reference_propagates_a_pointer_read_error_without_publishing_a_hit() {
    struct FaultAtPointer(MemorySource);

    impl ByteSource for FaultAtPointer {
        fn len(&self) -> u64 {
            self.0.len()
        }

        fn read_at(&mut self, at: FileOffset, bytes: &mut [u8]) -> std::io::Result<usize> {
            if at == offset(LOAD + 0x50) && bytes.len() == 4 {
                return Err(std::io::Error::other("DOS slot read failed"));
            }
            self.0.read_at(at, bytes)
        }
    }

    let bytes = far_slot_mz(false, true);
    let mut editor = Editor::new(
        Document::new(FaultAtPointer(MemorySource::new(bytes.clone()))),
        false,
    );
    let target = offset(LOAD + 0x14);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(target)).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    let result = (0..bytes.len()).find_map(|_| match editor.step_search(1) {
        Ok(Some(SearchProgress::Pending { .. })) => None,
        result => Some(result),
    });
    let error = result.unwrap().unwrap_err();
    assert!(matches!(error, Error::Io(ref io) if io.to_string() == "DOS slot read failed"));
    assert_eq!(editor.cursor(), target);
    assert!(editor.reference_hit().is_none());
    assert!(!editor.is_searching_references());
    assert!(!editor.document().is_dirty());
}

#[test]
fn dos_reference_lists_scope_and_classify_unverified_selectors() {
    let target = offset(LOAD + 0x14);
    for (count, extra, state, hits) in [
        (1, 0, ReferenceListProgress::Complete, 1),
        (0, 0, ReferenceListProgress::Complete, 0),
        (2, 6, ReferenceListProgress::Complete, 0),
        (2, 7, ReferenceListProgress::Complete, 0),
        (2, 8, ReferenceListProgress::Complete, 0),
        (2, 0xcf, ReferenceListProgress::Incomplete, 0),
    ] {
        let mut bytes = far_jump_mz();
        put16(&mut bytes, 6, count);
        put16(&mut bytes, 0x20, extra);
        put16(&mut bytes, 0x22, 3);
        // A bytewise lookalike outside the active CS must never become a hit.
        bytes[LOAD..LOAD + 5].copy_from_slice(&[0xea, 4, 0, 1, 0]);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(target)).unwrap();
        editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
        let open = Command::OpenReferenceList {
            scope: Some(ReferenceScope::Region),
            raw_pointers: None,
        };
        editor.dispatch(open).unwrap();
        let query = editor.reference_list().unwrap().query();
        assert_eq!(query.domain, ReferenceDomain::Dos);
        assert_eq!(query.destination_label(), "DOS load+14");
        assert_eq!(
            query.range,
            FileRange {
                offset: offset(LOAD + 0x30),
                len: (OVERLAY - LOAD - 0x30) as u64,
            }
        );
        assert!(query.bytewise);
        for _ in 0..bytes.len() {
            if editor.step_reference_list(3).unwrap() != ReferenceListProgress::Scanning {
                break;
            }
        }
        let list = editor.reference_list().unwrap();
        assert_eq!(list.progress(), state, "relocations {count}, {extra:X}");
        assert_eq!(list.hits().len(), hits);
        if hits != 0 {
            assert_eq!(list.hits()[0].source.offset, offset(ENTRY));
            assert_eq!(list.hits()[0].bytes(), &bytes[ENTRY..ENTRY + 5]);
            editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
            assert_eq!(editor.cursor(), offset(ENTRY));
            editor.dispatch(Command::ReturnNavigation).unwrap();
            assert_eq!(editor.cursor(), target);

            editor.document_mut().overwrite(offset(0x1c), &[8]).unwrap();
            assert!(editor.reference_list().is_none());
            assert!(editor.dispatch(Command::FollowReferenceHit(0)).is_err());
        }
        assert_eq!(editor.cursor(), target);
        assert_eq!(editor.document().source().as_slice(), &bytes);
    }
}

#[test]
fn dos_relocation_follows_a_far_jump_and_establishes_its_code_segment() {
    let mut editor = Editor::new(Document::new(MemorySource::new(far_jump_mz())), false);
    editor.dispatch(Command::GotoEntry).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let viewport = crate::BookmarkViewport {
        top: offset(ENTRY - 1),
        column: 0,
    };
    editor.set_navigation_viewport(viewport);
    let rows = editor.code_viewport(offset(ENTRY), 1).unwrap();
    assert_eq!(rows[0].branch_number, Some(1));
    assert_eq!(rows[0].branch_target().unwrap().address.get(), 0x14);
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), offset(LOAD + 0x14));
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_16));
    let rows = editor.code_viewport(editor.cursor(), 1).unwrap();
    assert_eq!(rows[0].branch_target().unwrap().address.get(), 0x18);
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), offset(LOAD + 0x18));
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), offset(LOAD + 0x14));
    assert_eq!(
        editor.dispatch(Command::ReturnBranch).unwrap(),
        crate::Effect::RestoreNavigation(viewport)
    );
    assert_eq!(editor.cursor(), offset(ENTRY));
    assert_eq!(editor.mode(), ViewMode::Code);
    editor.clear_navigation_history();
    editor.set_navigation_viewport(viewport);
    editor.code_viewport(offset(ENTRY), 1).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), offset(LOAD + 0x14));
    assert_eq!(
        editor.dispatch(Command::ReturnNavigation).unwrap(),
        crate::Effect::RestoreNavigation(viewport)
    );
    assert_eq!(editor.cursor(), offset(ENTRY));
    assert_eq!(editor.mode(), ViewMode::Code);
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.document().is_dirty());
}

#[test]
fn far_jump_refuses_missing_ambiguous_or_unbacked_dos_targets() {
    for (count, extra_relocation, target_segment, reason) in [
        (0, 0, 1, "no load relocation"),
        (2, 7, 1, "overlapping relocations"),
        (2, 8, 1, "overlapping relocations"),
        (1, 0, 0x10, "outside the backed load module"),
    ] {
        let mut bytes = far_jump_mz();
        put16(&mut bytes, 6, count);
        put16(&mut bytes, 0x20, extra_relocation);
        put16(&mut bytes, 0x22, 3);
        put16(&mut bytes, ENTRY + 3, target_segment);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.dispatch(Command::GotoEntry).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let rows = editor.code_viewport(offset(ENTRY), 1).unwrap();
        assert!(rows[0].instruction.x86_far_branch.is_some());
        assert_eq!(rows[0].branch_target(), None);
        let problem = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
        assert!(problem.to_string().contains(reason), "{problem}");
        assert!(editor.dispatch(Command::ReturnBranch).is_err());
        assert_eq!(editor.cursor(), offset(ENTRY));
        assert!(!editor.document().is_dirty());
    }

    let mut editor = Editor::new(Document::new(MemorySource::new(far_jump_mz())), false);
    editor.dispatch(Command::GotoEntry).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    assert!(
        editor.code_viewport(offset(ENTRY), 1).unwrap()[0]
            .branch_target()
            .is_some()
    );
    editor.document_mut().overwrite(offset(0x1c), &[8]).unwrap();
    let rows = editor.code_viewport(offset(ENTRY), 1).unwrap();
    assert_eq!(rows[0].branch_target(), None);
    assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
    assert_eq!(editor.cursor(), offset(ENTRY));
}

#[test]
fn raw_far_and_register_branches_report_unavailable_runtime_state() {
    for (bytes, reason) in [
        (&[0xea, 4, 0, 1, 0][..], "known segment mapping"),
        (&[0xff, 0xe0][..], "runtime register or segment state"),
    ] {
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)))
            .unwrap();
        let rows = editor.code_viewport(offset(0), 1).unwrap();
        assert_eq!(rows[0].branch_number, None);
        let problem = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
        assert!(problem.to_string().contains(reason), "{problem}");
        assert!(editor.dispatch(Command::ReturnBranch).is_err());
        assert_eq!(editor.cursor(), offset(0));
    }
}

#[test]
fn dos_far_pointer_slot_and_final_code_target_are_separate_destinations() {
    use crate::{Effect, instructions::AddressOperand};

    for wide in [false, true] {
        for call in [false, true] {
            let bytes = far_slot_mz(wide, call);
            let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
            editor.dispatch(Command::GotoEntry).unwrap();
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            let top = offset(ENTRY - 1);
            let viewport = crate::BookmarkViewport { top, column: 0 };
            editor.set_navigation_viewport(viewport);
            let slot = offset(LOAD + 0x50);
            let code = offset(LOAD + 0x14);
            let row = &editor.code_viewport(offset(ENTRY), 1).unwrap()[0];
            assert_eq!(row.branch_number, Some(1));
            assert_eq!(row.branch_target().unwrap().address.get(), 0x14);
            assert_eq!(row.branch_target().unwrap().mode, DecodeMode::X86_16);
            assert_eq!(
                row.operand,
                Some(AddressOperand::Indirect {
                    slot: VirtualAddress::new(0x50),
                    width: if wide { 6 } else { 4 },
                })
            );

            assert_eq!(
                editor.dispatch(Command::OpenBranchSlot(1)).unwrap(),
                Effect::PositionViewport(slot)
            );
            assert_eq!((editor.mode(), editor.cursor()), (ViewMode::Hex, slot));
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(
                (editor.mode(), editor.cursor()),
                (ViewMode::Code, offset(ENTRY))
            );

            editor.set_navigation_viewport(viewport);
            assert_eq!(
                editor.dispatch(Command::FollowBranch(1)).unwrap(),
                Effect::PositionViewport(code)
            );
            assert_eq!((editor.mode(), editor.cursor()), (ViewMode::Code, code));
            let row = &editor.code_viewport(code, 1).unwrap()[0];
            assert_eq!(row.branch_target().unwrap().address.get(), 0x18);
            assert_eq!(
                editor.dispatch(Command::ReturnBranch).unwrap(),
                Effect::RestoreNavigation(viewport)
            );
            assert_eq!(editor.cursor(), offset(ENTRY));
            assert_eq!(editor.document().generation(), 0);
            let mut observed = vec![0; bytes.len()];
            editor
                .document_mut()
                .read_at(offset(0), &mut observed)
                .unwrap();
            assert_eq!(observed, bytes);
        }
    }
}

#[test]
fn dos_far_pointer_requires_static_segment_complete_backing_and_unambiguous_relocation() {
    let cases = [
        (6, 0, true, "no load relocation"),
        (0x1c, 0x21, true, "overlapping relocations"),
        (0x1c, 0x07, false, "overlapping relocations"),
        (ENTRY + 3, 0xfffd, false, "exceeds the code segment"),
        (ENTRY + 3, 0x00cd, false, "not fully backed"),
        (LOAD + 0x52, 0x40, true, "outside the backed load module"),
    ];
    for (at, field, slot_available, reason) in cases {
        let mut bytes = far_slot_mz(false, false);
        put16(&mut bytes, at, field);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.dispatch(Command::GotoEntry).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let row = &editor.code_viewport(offset(ENTRY), 1).unwrap()[0];
        assert_eq!(row.branch_number, slot_available.then_some(1));
        assert!(row.branch_target().is_none());
        let error = if slot_available {
            editor.follow_unknown_destination(1)
        } else {
            let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
            error.to_string()
        };
        assert!(error.contains(reason), "{at:X}: {error}");
        assert_eq!(editor.cursor(), offset(ENTRY));
        assert_eq!(editor.mode(), ViewMode::Code);
        assert!(editor.dispatch(Command::ReturnBranch).is_err());
        if slot_available {
            editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
            assert_eq!(editor.cursor(), offset(LOAD + 0x50));
            assert_eq!(editor.mode(), ViewMode::Hex);
        } else {
            assert!(editor.dispatch(Command::OpenBranchSlot(1)).is_err());
            assert_eq!(editor.cursor(), offset(ENTRY));
        }
    }

    for (bytes, slot_available, reason) in [
        (
            {
                let mut bytes = far_slot_mz(true, true);
                put32(&mut bytes, LOAD + 0x50, 0x10000);
                bytes
            },
            true,
            "exceeds 16 bits",
        ),
        (
            {
                let mut bytes = far_slot_mz(false, false);
                bytes[ENTRY] = 0x3e; // Explicit DS override needs a runtime register value.
                bytes
            },
            false,
            "requires runtime register or segment state",
        ),
    ] {
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.dispatch(Command::GotoEntry).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        assert_eq!(
            editor.code_viewport(offset(ENTRY), 1).unwrap()[0].branch_number,
            slot_available.then_some(1)
        );
        if slot_available {
            // The key opens the pointer, because its target is unknown.
            assert!(editor.follow_unknown_destination(1).contains(reason));
        } else {
            assert!(
                editor
                    .dispatch(Command::FollowBranch(1))
                    .unwrap_err()
                    .to_string()
                    .contains(reason)
            );
        }
        assert_eq!(editor.cursor(), offset(ENTRY));
        assert!(editor.dispatch(Command::ReturnBranch).is_err());
    }
}

#[test]
fn dos_far_pointers_to_the_same_code_share_a_label_and_keep_their_slots() {
    let mut bytes = far_slot_mz(false, false);
    put16(&mut bytes, 6, 2);
    put16(&mut bytes, 0x20, 0x32);
    put16(&mut bytes, 0x22, 3);
    let next = ENTRY + 5;
    bytes[next..next + 5].copy_from_slice(&[0x2e, 0xff, 0x2e, 0x30, 0]);
    put16(&mut bytes, LOAD + 0x60, 4);
    put16(&mut bytes, LOAD + 0x62, 1);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
    editor.dispatch(Command::GotoEntry).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let rows = editor.code_viewport(offset(ENTRY), 2).unwrap();
    assert_eq!(rows[0].branch_number, Some(1));
    // One destination has one key, as in HIEW 8.63. The slot command opens
    // the pointer of the row at the cursor, else of the first row.
    assert_eq!(rows[1].branch_number, Some(1));
    assert_eq!(rows[0].branch_target(), rows[1].branch_target());
    editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
    assert_eq!(editor.cursor(), offset(LOAD + 0x50));
    editor.dispatch(Command::ReturnBranch).unwrap();
    editor.dispatch(Command::Goto(offset(next))).unwrap();
    editor.code_viewport(offset(ENTRY), 2).unwrap();
    editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
    assert_eq!(editor.cursor(), offset(LOAD + 0x60));
}

#[test]
fn dos_far_pointer_and_segment_metadata_are_rechecked_after_edits() {
    let mut editor = Editor::new(
        Document::new(MemorySource::new(far_slot_mz(false, false))),
        false,
    );
    editor.dispatch(Command::GotoEntry).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let row = &editor.code_viewport(offset(ENTRY), 1).unwrap()[0];
    assert_eq!(row.branch_target().unwrap().address.get(), 0x14);
    editor
        .document_mut()
        .overwrite(offset(LOAD + 0x50), &[8])
        .unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), offset(LOAD + 0x18));
    editor.dispatch(Command::ReturnBranch).unwrap();
    editor
        .document_mut()
        .overwrite(offset(0x1c), &[0x21])
        .unwrap();
    editor.follow_unknown_destination(1);
    assert_eq!(editor.cursor(), offset(ENTRY));
    assert!(editor.dispatch(Command::ReturnBranch).is_err());
}

#[test]
fn navigation_return_uses_the_origin_of_a_dos_segment_jump() {
    let mut editor = Editor::new(Document::new(MemorySource::new(mz())), false);
    editor.dispatch(Command::Goto(offset(WORD))).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let origin = crate::BookmarkViewport {
        top: offset(ENTRY),
        column: 0,
    };
    editor.set_navigation_viewport(origin);
    editor.goto_expression("3:4").unwrap();
    assert_eq!(editor.cursor(), offset(ENTRY));
    assert!(editor.goto_expression("FFFF:FFFF").is_err());
    assert_eq!(
        editor.dispatch(Command::ReturnNavigation).unwrap(),
        crate::Effect::RestoreNavigation(origin)
    );
    assert_eq!(editor.cursor(), offset(WORD));
    assert_eq!(
        editor.dispatch(Command::ReturnNavigation).unwrap(),
        crate::Effect::RestoreNavigation(origin)
    );
    assert_eq!(editor.mode(), ViewMode::Code);
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_16));
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.document().is_dirty());
}

#[test]
fn rejected_pe_chain_leaves_budget_for_the_dos_relocation_records() {
    let mut bytes = mz();
    bytes.resize(OVERLAY + 24, 0);
    put32(&mut bytes, 0x3c, OVERLAY as u32);
    bytes[OVERLAY..OVERLAY + 4].copy_from_slice(b"PE\0\0");
    let len = bytes.len() as u64;
    let mut document = Document::new(MemorySource::new(bytes));
    let mut reader = Reader {
        document: &mut document,
        slice: FileRange {
            offset: offset(0),
            len,
        },
        // The DOS fields, chain signature and complete COFF header would
        // leave two bytes. Recovery needs all eight relocation-table bytes.
        read_bytes: MAX_FORMAT_READ_BYTES - 64,
        canceled: None,
    };
    let image = dos::parse(&mut reader, 0).unwrap();
    assert_eq!(image.format, BinaryFormat::Mz);
    assert_eq!(image.va_to_file(image.entry.unwrap()), Ok(offset(ENTRY)));
    assert_eq!(image.records.len(), 2);
    assert_eq!(image.records[0].record.offset, offset(0x1c));
    assert_eq!(image.records[0].target.unwrap().offset, offset(WORD));
    assert_eq!(image.dos.unwrap().newer_header, Some(offset(OVERLAY)));
    assert!(
        image
            .notes
            .iter()
            .any(|note| { note.contains("PE header rejected") && note.contains("read bytes") })
    );
    assert_eq!(reader.read_bytes, MAX_FORMAT_READ_BYTES - 18);
}

#[test]
fn pe_stubs_keep_their_stored_words_whether_or_not_dos_could_load_them() {
    // HIEW 8.63 follows e_lfanew to the PE signature for each of these
    // headers and reads OldHdr from the stored words in 32 bits.
    for (words, loadable, size, overlay, entry) in [
        (&[][..], false, 0, 0xa00, 0),
        (&[(2, 0x90), (8, 4)][..], false, 0xffff_fe90, 0xb70, 0x40),
        (&[(2, 0x90), (4, 1), (8, 1)][..], false, 0x90, 0x970, 0x10),
        (&[(2, 0x90), (4, 1), (8, 2)][..], true, 0x90, 0x970, 0x20),
        (
            &[(2, 0x90), (4, 1), (8, 0x40)][..],
            false,
            0x90,
            0x970,
            0x400,
        ),
        (
            &[(2, 0x90), (4, 1), (8, 4), (6, 1), (24, 0x3c)][..],
            true,
            0x90,
            0x970,
            0x40,
        ),
        (
            &[
                (2, 0xffff),
                (4, 0xffff),
                (8, 0xffff),
                (20, 0xffff),
                (22, 0xffff),
            ][..],
            false,
            0x200_fbff,
            0xfdff_0e01,
            0x20_ffdf,
        ),
    ] {
        let mut bytes = pe_images::image(32, 0x14c);
        for &(at, value) in words {
            put16(&mut bytes, at, value);
        }
        let image = inspect_bytes(bytes).unwrap();
        assert_eq!(image.format, BinaryFormat::Pe32, "{words:?}");
        let stub = image.dos_stub.unwrap();
        assert_eq!(stub.start, offset(0));
        assert_eq!(stub.newer_header, offset(pe_images::PE));
        assert_eq!(
            stub.words[2],
            words.iter().find(|(at, _)| *at == 4).map_or(0, |w| w.1)
        );
        assert_eq!(stub.image_size(), size, "{words:?}");
        assert_eq!(stub.overlay_length(image.slice.len), overlay, "{words:?}");
        assert_eq!(stub.entry_offset(), entry, "{words:?}");
        assert_eq!(stub.declares_newer_header(), !words.contains(&(24, 0x3c)));
        let in_file = |relative| stub.file_offset(relative, image.slice.len);
        assert_eq!(
            in_file(entry),
            (entry < 0xa00).then(|| offset(entry as usize))
        );
        // Only a stub that DOS could load lists its words as header fields.
        let fields = image.fields.iter().any(|field| field.name == "DOS.e_ip");
        assert_eq!(fields, loadable, "{words:?}");
    }
}

/// The 1504-byte text file of the HIEW 8.63 function-key sweep.
fn sweep_text() -> Vec<u8> {
    (0..32)
        .flat_map(|line| {
            format!("Line {line:02} abcdefghijklmnopqrstuvwxyz 0123456789\r\n").into_bytes()
        })
        .collect()
}

fn raw(bytes: &[u8]) -> Executable {
    raw_dos_header(&mut Document::new(MemorySource::new(bytes.to_vec()))).unwrap()
}

#[test]
fn raw_dos_header_reads_any_first_bytes_as_hiews_mz_window() {
    let text = sweep_text();
    assert_eq!(text.len(), 0x5e0);
    assert!(
        inspect(&mut Document::new(MemorySource::new(text.clone())), None)
            .unwrap()
            .is_none()
    );
    let image = raw(&text);
    assert!(image.is_raw_dos_header());
    assert!(image.dos.is_none() && image.regions.is_empty() && image.entry.is_none());
    let stub = image.dos_stub.unwrap();
    assert_eq!(stub.start, offset(0));
    // The values HIEW 8.63 shows for this file.
    assert_eq!(stub.words[0], 0x694c);
    assert_eq!(stub.stack().to_string(), "6867:6A69");
    assert_eq!(stub.entry().to_string(), "706F:6E6D");
    assert_eq!(stub.overlay_length(image.slice.len), 0xff9f_6272);
    assert_eq!(stub.entry_offset(), 0x000d_9b6d);
    assert_eq!(stub.newer_header, offset(0x6968_6766));
    assert_eq!(image.header_field_count(), 0);
    // Real MZ files keep their parsed DOS header.
    assert!(!inspect_bytes(mz()).unwrap().is_raw_dos_header());
}

#[test]
fn raw_dos_header_reads_missing_bytes_as_zero() {
    let one = raw(b"L");
    let stub = one.dos_stub.unwrap();
    assert_eq!(stub.words[0], 0x004c);
    assert!(stub.words[1..].iter().all(|word| *word == 0));
    assert_eq!(stub.newer_header, offset(0));
    assert_eq!(stub.overlay_length(1), 1);
    assert_eq!(stub.entry_offset(), 0);

    let short = raw(&sweep_text()[..16]);
    let words = short.dos_stub.unwrap().words;
    assert_eq!(words[7], 0x6867);
    assert!(words[8..].iter().all(|word| *word == 0));
    assert!(
        raw(&[])
            .dos_stub
            .unwrap()
            .words
            .iter()
            .all(|word| *word == 0)
    );
}

#[test]
fn raw_dos_header_is_read_on_request_and_never_becomes_the_executable() {
    let text = sweep_text();
    let mut editor = Editor::new(Document::new(MemorySource::new(text.clone())), false);
    editor.refresh_analysis();
    assert!(editor.executable().is_none());
    // Only F8 reads the bytes.
    assert!(editor.raw_dos_header().is_none());
    editor.refresh_raw_dos_header();
    assert_eq!(
        editor.raw_dos_header().unwrap().dos_stub.unwrap().words[1],
        0x656e
    );
    assert!(editor.executable().is_none());

    // An edit makes the reading stale until it is read again.
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::Goto(offset(2))).unwrap();
    editor.dispatch(Command::WriteByte(0x34)).unwrap();
    assert!(editor.raw_dos_header().is_none());
    editor.refresh_analysis();
    editor.refresh_raw_dos_header();
    assert_eq!(
        editor.raw_dos_header().unwrap().dos_stub.unwrap().words[1],
        0x6534
    );
    assert!(editor.executable().is_none());

    // A recognized executable, or a malformed one, has no raw reading.
    let mut malformed = b"MZ".to_vec();
    malformed.resize(0x40, 0);
    for bytes in [mz(), malformed] {
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.refresh_analysis();
        editor.refresh_raw_dos_header();
        assert!(editor.raw_dos_header().is_none());
    }
}
