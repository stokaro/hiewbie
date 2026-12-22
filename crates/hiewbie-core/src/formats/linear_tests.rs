use super::*;
use crate::{Command, Editor, MemorySource, ReferenceKind, SearchProgress, ViewMode};

#[path = "../../../../tests/fixtures/linear_images.rs"]
mod fixture;

fn inspect_fixture(bytes: Vec<u8>) -> Executable {
    inspect(&mut Document::new(MemorySource::new(bytes)), None)
        .unwrap()
        .unwrap()
}

fn offset(value: usize) -> FileOffset {
    FileOffset::new(value as u64)
}

fn va(value: u64) -> VirtualAddress {
    VirtualAddress::new(value)
}

fn finish_reference_search(
    editor: &mut Editor<MemorySource>,
) -> Result<Option<SearchProgress>, crate::Error> {
    for _ in 0..256 {
        match editor.step_search(128)? {
            Some(SearchProgress::Pending { .. }) => {}
            result => return Ok(result),
        }
    }
    panic!("reference scan did not finish within the fixture budget");
}

#[test]
fn linear_decode_switches_width_at_the_checked_new_header() {
    use crate::instructions::{DecodeMode, DecodeStatus};

    for lx in [false, true] {
        let mut bytes = fixture::sample(lx);
        fixture::word(&mut bytes, 2, 0x100);
        // The DOS load ends before the new signature. The gap uses the same
        // automatic mode, and an opcode at the boundary may not consume the signature.
        bytes[0x110..0x115].copy_from_slice(&[0xb8, 0x34, 0x12, 0x90, 0x90]);
        bytes[fixture::HEADER - 1] = 0xb8;
        bytes[fixture::ENTRY..fixture::ENTRY + 5].copy_from_slice(&[0xb8, 0x78, 0x56, 0x34, 0x12]);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.refresh_analysis();
        let stub = editor.executable().unwrap().dos_stub.unwrap();
        assert_eq!(stub.image_size(), 0x100);
        assert_eq!(stub.newer_header, offset(fixture::HEADER));

        for at in [0, 0x40, 0x100, 0x110, fixture::HEADER - 1] {
            editor.dispatch(Command::Goto(offset(at))).unwrap();
            assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_16));
        }
        let rows = editor.code_viewport(offset(0x110), 1).unwrap();
        assert_eq!(rows[0].instruction.bytes(), &[0xb8, 0x34, 0x12]);
        assert!(!rows[0].mapped);
        let boundary = editor
            .code_viewport(offset(fixture::HEADER - 1), 2)
            .unwrap();
        assert_eq!(boundary[0].instruction.bytes(), &[0xb8]);
        assert_eq!(boundary[0].instruction.status, DecodeStatus::Truncated);
        assert_eq!(boundary[1].offset, offset(fixture::HEADER));
        assert_eq!(boundary[1].mode, Some(DecodeMode::X86_32));
        for at in [fixture::HEADER, fixture::ENTRY] {
            editor.dispatch(Command::Goto(offset(at))).unwrap();
            assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_32));
        }
        let entry = editor.code_rows(1).unwrap();
        assert_eq!(
            entry[0].instruction.bytes(),
            &[0xb8, 0x78, 0x56, 0x34, 0x12]
        );
        assert!(entry[0].mapped);
        assert_eq!(entry[0].instruction.address, va(0x10010));

        editor.dispatch(Command::Goto(offset(0x110))).unwrap();
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
            .unwrap();
        let overridden = editor.code_rows(1).unwrap();
        assert_eq!(
            overridden[0].instruction.bytes(),
            &[0xb8, 0x34, 0x12, 0x90, 0x90]
        );
        editor.dispatch(Command::SetDecodeMode(None)).unwrap();
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_16));

        fixture::word(&mut bytes, 8, 0); // Invalid DOS header size, valid linear image.
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        assert!(image.is_linear_image());
        assert!(image.dos_stub.is_none());
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_32));
    }
}

#[test]
fn linear_follow_and_f6_share_local_pointer_fixups_and_raw_provenance() {
    for lx in [false, true] {
        let bytes = fixture::with_local_pointer_fixups(lx);
        let entry = offset(fixture::ENTRY);
        let slot = offset(fixture::SECOND_PAGE + 0x30);
        let destination = offset(fixture::SECOND_PAGE + 0x40);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(entry)).unwrap();
        editor.code_viewport(entry, 1).unwrap();
        editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
        assert_eq!(editor.cursor(), slot);
        editor.dispatch(Command::ReturnBranch).unwrap();
        editor.code_viewport(entry, 1).unwrap();
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), destination);
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), entry);

        for bytewise in [false, true] {
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            if bytewise {
                editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
            }
            editor.dispatch(Command::Goto(destination)).unwrap();
            editor.dispatch(Command::FindReferences).unwrap();
            for (source, kind, expected) in [
                (entry, ReferenceKind::Branch, &[0xff, 0x25, 0, 0, 0, 0][..]),
                (
                    slot,
                    ReferenceKind::Relocation {
                        record: FileRange {
                            offset: offset(fixture::FIXUP_RECORDS + 7),
                            len: 7,
                        },
                    },
                    &[0; 4][..],
                ),
            ] {
                let result = (0..bytes.len()).find_map(|_| match editor.step_search(13).unwrap() {
                    Some(SearchProgress::Pending { .. }) => None,
                    result => result,
                });
                assert_eq!(result, Some(SearchProgress::Found(source)));
                let hit = editor.reference_hit().unwrap();
                assert_eq!(hit.kind, kind);
                assert_eq!(hit.bytes(), expected);
                assert_eq!(hit.destination, va(0x10040));
                if source == entry {
                    editor.dispatch(Command::NextReference).unwrap();
                }
            }
        }

        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(destination)).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert!(matches!(
            editor.scan_search(1).unwrap(),
            Some(SearchProgress::Pending { .. })
        ));
        editor.cancel_search();
        assert_eq!(editor.cursor(), destination);
        assert!(!editor.is_searching_references());

        editor.dispatch(Command::Goto(entry)).unwrap();
        for (field, value) in [
            (12, 0x60), // The first zero-fill target byte.
            (8, 1),     // A runtime-resolved external ordinal.
            (7, 0xff),  // A record with unknown source geometry.
        ] {
            editor
                .document_mut()
                .overwrite(offset(fixture::FIXUP_RECORDS + field), &[value])
                .unwrap();
            editor.code_viewport(entry, 1).unwrap();
            let history = editor.navigation_order();
            assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
            assert_eq!(editor.cursor(), entry);
            assert_eq!(editor.navigation_order(), history);
            assert!(editor.document_mut().undo().unwrap());
        }
        editor.code_viewport(entry, 1).unwrap();
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), destination);
    }
}

#[test]
fn linear_overlapping_writes_retire_the_slot_without_exposing_a_raw_fallback() {
    let mut image = fixture::with_local_pointer_fixups(true);
    let record = fixture::FIXUP_RECORDS + 14;
    image[record..record + 7].copy_from_slice(&[5, 0, 0x31, 0, 1, 0x40, 0]);
    for index in 1..5 {
        fixture::dword(&mut image, fixture::FIXUP_PAGES + index * 4, 21);
    }
    // The conflicting slot even contains a plausible mapped pointer.
    fixture::dword(&mut image, fixture::SECOND_PAGE + 0x30, 0x10040);
    let mut editor = Editor::new(Document::new(MemorySource::new(image)), true);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let entry = offset(fixture::ENTRY);
    editor.dispatch(Command::Goto(entry)).unwrap();
    editor.code_viewport(entry, 1).unwrap();
    let history = editor.navigation_order();
    assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
    assert_eq!(editor.cursor(), entry);
    assert_eq!(editor.navigation_order(), history);
    assert!(editor.executable().unwrap().pointer_relocations_incomplete);
}

#[test]
fn linear_partial_slot_write_hides_only_affected_instruction_sources() {
    for lx in [false, true] {
        let mut bytes = fixture::with_local_pointer_fixups(lx);
        let target = offset(fixture::SECOND_PAGE + 0x40);
        let untouched = offset(fixture::SECOND_PAGE + 0x50);
        let modified = offset(fixture::SECOND_PAGE + 0x5e);
        let record = fixture::FIXUP_RECORDS + 7;
        // The last two bytes of the short stored page hold a plausible
        // branch. The four-byte loader write also extends into zero-fill.
        bytes[record + 2] = 0x5e;
        bytes[fixture::SECOND_PAGE + 0x50..fixture::SECOND_PAGE + 0x52]
            .copy_from_slice(&[0xeb, 0xee]);
        bytes[fixture::SECOND_PAGE + 0x5e..fixture::SECOND_PAGE + 0x60]
            .copy_from_slice(&[0xeb, 0xe0]);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(modified)).unwrap();
        editor.code_viewport(modified, 1).unwrap();
        let history = editor.navigation_order();
        assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
        assert_eq!(editor.cursor(), modified);
        assert_eq!(editor.navigation_order(), history);

        editor.dispatch(Command::Goto(untouched)).unwrap();
        editor.code_viewport(untouched, 1).unwrap();
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), target);
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            finish_reference_search(&mut editor).unwrap(),
            Some(SearchProgress::Found(untouched))
        );
        assert_eq!(editor.reference_hit().unwrap().kind, ReferenceKind::Branch);
        editor.dispatch(Command::NextReference).unwrap();
        assert!(matches!(
            finish_reference_search(&mut editor),
            Err(crate::Error::ReferenceScanIncomplete)
        ));
        assert_eq!(editor.cursor(), untouched);
        assert!(editor.executable().unwrap().pointer_relocations_incomplete);
    }
}

#[test]
fn linear_f6_reports_stored_chain_word_and_parent_record() {
    for lx in [false, true] {
        let mut editor = Editor::new(
            Document::new(MemorySource::new(fixture::with_fixups(lx))),
            true,
        );
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::Goto(offset(fixture::SECOND_PAGE + 0x14)))
            .unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            finish_reference_search(&mut editor).unwrap(),
            Some(SearchProgress::Found(offset(fixture::DATA + 0x34)))
        );
        assert!(matches!(
            editor.reference_hit().unwrap().kind,
            ReferenceKind::RelativeFixup { .. }
        ));
        editor.dispatch(Command::NextReference).unwrap();
        assert_eq!(
            finish_reference_search(&mut editor).unwrap(),
            Some(SearchProgress::Found(offset(fixture::SECOND_PAGE + 0x28)))
        );
        let hit = editor.reference_hit().unwrap();
        assert_eq!(hit.destination, va(0x10014));
        assert_eq!(hit.bytes(), &0xfff00034_u32.to_le_bytes());
        assert_eq!(
            hit.kind,
            ReferenceKind::Relocation {
                record: FileRange {
                    offset: offset(fixture::FIXUP_RECORDS + 33),
                    len: 7,
                },
            }
        );
    }
}

#[test]
fn linear_rel32_follow_and_f6_use_local_fixups_for_single_and_split_fields() {
    for lx in [false, true] {
        for split in [false, true] {
            let bytes = fixture::with_relative_fixups(lx, split);
            let source = offset(if split {
                fixture::SECOND_PAGE - 3
            } else {
                fixture::ENTRY
            });
            let field = FileOffset::new(source.get() + 1);
            let target = offset(fixture::SECOND_PAGE + 0x40);
            let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            editor.dispatch(Command::Goto(source)).unwrap();
            let rows = editor.code_viewport(source, 1).unwrap();
            assert_eq!(rows[0].instruction.bytes(), &[0xe8, 0, 0, 0, 0]);
            assert_eq!(rows[0].branch_number, Some(1));
            editor.dispatch(Command::FollowBranch(1)).unwrap();
            assert_eq!(editor.cursor(), target);
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(editor.cursor(), source);

            for bytewise in [false, true] {
                editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
                if bytewise {
                    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
                }
                editor.dispatch(Command::Goto(target)).unwrap();
                editor.dispatch(Command::FindReferences).unwrap();
                assert_eq!(
                    finish_reference_search(&mut editor).unwrap(),
                    Some(SearchProgress::Found(source))
                );
                let hit = editor.reference_hit().unwrap();
                assert_eq!(hit.kind, ReferenceKind::Branch);
                assert_eq!(hit.bytes(), &[0xe8, 0, 0, 0, 0]);
                assert_eq!(hit.destination, va(if split { 0x11040 } else { 0x10040 }));
                editor.dispatch(Command::NextReference).unwrap();
                assert_eq!(
                    finish_reference_search(&mut editor).unwrap(),
                    Some(SearchProgress::Found(field))
                );
                let hit = editor.reference_hit().unwrap();
                assert_eq!(hit.bytes(), &[0; 4]);
                assert_eq!(
                    hit.kind,
                    ReferenceKind::RelativeFixup {
                        record: FileRange {
                            offset: offset(fixture::FIXUP_RECORDS),
                            len: 7,
                        },
                    }
                );
                editor.dispatch(Command::NextReference).unwrap();
                assert_eq!(
                    finish_reference_search(&mut editor).unwrap(),
                    Some(SearchProgress::NotFound)
                );
            }
        }
    }
}

#[test]
fn linear_rel32_rejects_bad_geometry_and_rechecks_edits_and_undo() {
    for lx in [false, true] {
        let bytes = fixture::with_relative_fixups(lx, true);
        let source = offset(fixture::SECOND_PAGE - 3);
        let target = offset(fixture::SECOND_PAGE + 0x40);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(source)).unwrap();
        for (at, edit, incomplete) in [
            // Different target in the continuation record.
            (fixture::FIXUP_RECORDS + 12, &[0x41][..], true),
            // Both page-table entries describe the same origin page.
            (fixture::FIXUP_PAGES + 4, &[14, 0, 0, 0][..], true),
            // Retire one half by moving it to an unrelated in-page slot.
            (fixture::FIXUP_RECORDS + 9, &[0x58, 0][..], true),
            // A data immediate of the same width must not become a branch.
            (fixture::SECOND_PAGE - 3, &[0xb8][..], false),
        ] {
            editor.document_mut().overwrite(offset(at), edit).unwrap();
            let rows = editor.code_viewport(source, 1).unwrap();
            assert!(rows[0].branch_target().is_none());
            let history = editor.navigation_order();
            assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
            assert_eq!(editor.cursor(), source);
            assert_eq!(editor.navigation_order(), history);
            assert_eq!(
                editor.executable().unwrap().pointer_relocations_incomplete,
                incomplete
            );
            assert!(editor.document_mut().undo().unwrap());
        }
        editor.code_viewport(source, 1).unwrap();
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), target);
    }
}

#[test]
fn invalid_dos_stub_does_not_hide_valid_linear_image() {
    for lx in [false, true] {
        let mut bytes = fixture::sample(lx);
        fixture::word(&mut bytes, 2, 0xffff);
        let image = inspect_fixture(bytes);
        assert!(image.dos.is_none());
        assert!(image.dos_stub.is_none());
        assert_eq!(
            image.format,
            if lx {
                BinaryFormat::Lx
            } else {
                BinaryFormat::Le
            }
        );
        assert_eq!(image.va_to_file(va(0x10010)), Ok(offset(fixture::ENTRY)));
    }
}

#[test]
fn mz_chains_to_le_and_lx_and_loads_only_the_checked_pages() {
    for (lx, format, stride) in [(false, BinaryFormat::Le, 4), (true, BinaryFormat::Lx, 8)] {
        let bytes = fixture::sample(lx);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        assert_eq!(image.format, format);
        assert!(image.dos.is_none());
        let stub = image.dos_stub.unwrap();
        assert_eq!(stub.load_offset(), 0x40);
        assert_eq!(stub.image_size() as usize, fixture::HEADER);
        assert_eq!(stub.entry_offset(), 0x40);
        assert_eq!(stub.newer_header, offset(fixture::HEADER));
        assert!(image.fields.iter().any(|field| {
            field.name == "DOS.e_ip" && field.range.offset == offset(0x14) && field.range.len == 2
        }));
        assert_eq!(image.entry, Some(va(0x10010)));
        assert_eq!(image.va_to_file(va(0x10010)), Ok(offset(fixture::ENTRY)));
        assert_eq!(image.va_to_file(va(0x12000)), Ok(offset(fixture::DATA)));
        assert_eq!(image.file_to_va(offset(fixture::DATA)), Ok(va(0x12000)));
        assert_eq!(image.va_to_file(va(0x10060)), Err(AddressError::ZeroFill));
        assert_eq!(image.va_to_file(va(0x11000)), Err(AddressError::ZeroFill));
        assert_eq!(image.va_to_file(va(0x30000)), Err(AddressError::Unmapped));
        assert_eq!(image.va_to_file(va(0x31000)), Err(AddressError::Unmapped));
        let page = image
            .records
            .iter()
            .find(|row| row.name == format!("{format}.Page[1]"))
            .unwrap();
        assert_eq!(page.record.offset, offset(fixture::PAGES));
        assert_eq!(page.record.len, stride);
        assert_eq!(
            page.target,
            Some(FileRange {
                offset: offset(fixture::SECOND_PAGE),
                len: 0x60
            })
        );
        assert!(
            image
                .fields
                .iter()
                .any(|field| field.name == "DOS.e_lfanew" && field.range.offset == offset(0x3c))
        );

        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor(), offset(fixture::ENTRY));
        let rows = editor.code_rows(1).unwrap();
        assert!(rows[0].instruction.text.starts_with("ret"));
        assert_eq!(rows[0].instruction.address, va(0x10010));
    }
}

#[test]
fn linear_chains_reject_invalid_geometry_with_dos_fallback() {
    for lx in [false, true] {
        for (field, value, reason) in [
            (0x28, 0, "page size"),
            (0x2c, u32::MAX, "page extent"),
            (0x44, u32::MAX, "object table"),
            (0x48, 0x14, "page table"),
            (0x80, 0, "page"),
        ] {
            let mut bytes = fixture::sample(lx);
            fixture::dword(&mut bytes, fixture::HEADER + field, value);
            let image = inspect_fixture(bytes);
            assert_eq!(image.format, BinaryFormat::Mz);
            assert_eq!(
                image.dos.unwrap().newer_header,
                Some(offset(fixture::HEADER))
            );
            assert!(
                image.notes.iter().any(|note| note.contains(reason)),
                "{:?}",
                image.notes
            );
        }
        let mut truncated = fixture::sample(lx);
        truncated.truncate(fixture::HEADER + 0x12);
        assert_eq!(inspect_fixture(truncated).format, BinaryFormat::Mz);
    }
}

#[test]
fn one_bad_linear_page_keeps_other_pages_and_exact_record_navigation() {
    for (lx, format, width, reason) in [
        (
            false,
            BinaryFormat::Le,
            4,
            "invalid LE physical page number",
        ),
        (
            true,
            BinaryFormat::Lx,
            8,
            "truncated or out-of-range structure",
        ),
    ] {
        let bytes = fixture::with_bad_first_page(lx, false);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        assert_eq!(image.format, format);
        assert_eq!(image.entry, None);
        assert_eq!(image.va_to_file(va(0x10010)), Err(AddressError::Unmapped));
        assert_eq!(image.va_to_file(va(0x12000)), Ok(offset(fixture::DATA)));
        let index = image
            .records
            .iter()
            .position(|row| row.name.ends_with(".Page[1]"))
            .unwrap();
        let page = &image.records[index];
        assert_eq!(page.status, StructureStatus::Unsupported);
        assert_eq!(page.record.offset, offset(fixture::PAGES));
        assert_eq!(page.record.len, width);
        assert_eq!(page.target, None);
        assert!(page.detail.contains(reason), "{page:?}");
        assert!(
            image
                .records
                .iter()
                .any(|row| row.name.ends_with("ImportModule[1] DOS1"))
        );

        let raw_record = image.structure_ref(index).unwrap();
        assert!(editor.dispatch(Command::GotoEntry).is_err());
        assert_eq!(editor.cursor(), offset(0));
        editor
            .dispatch(Command::GotoStructureRecord(raw_record))
            .unwrap();
        assert_eq!(editor.cursor(), offset(fixture::PAGES));
        let mut raw = vec![0; bytes.len()];
        editor.document_mut().read_at(offset(0), &mut raw).unwrap();
        assert_eq!(raw, bytes);
    }
}

#[test]
fn invalid_lx_page_extent_and_iteration_base_do_not_hide_the_stored_entry() {
    for kind in [0, 1] {
        let mut bytes = fixture::sample(true);
        let second_stored_page = fixture::PAGES + 16;
        if kind == 0 {
            fixture::word(&mut bytes, second_stored_page + 4, 0x1001);
        } else {
            fixture::word(&mut bytes, second_stored_page + 6, 1);
            fixture::dword(&mut bytes, fixture::HEADER + 0x4c, fixture::HEADER as u32);
        }
        let image = inspect_fixture(bytes);
        assert_eq!(image.entry, Some(va(0x10010)));
        assert_eq!(image.va_to_file(va(0x10010)), Ok(offset(fixture::ENTRY)));
        assert_eq!(image.va_to_file(va(0x12000)), Err(AddressError::Unmapped));
        let broken = linear_row(&image, "Page[3]");
        assert_eq!(broken.status, StructureStatus::Unsupported);
        assert_eq!(broken.record.offset, offset(second_stored_page));
        assert_eq!(broken.target, None);
    }
}

#[test]
fn unsupported_page_kinds_keep_raw_records_without_invented_targets() {
    for (lx, kind, message) in [
        (false, 4, "LE range page"),
        (false, 5, "unknown page attributes"),
        (true, 4, "unused LX page kind"),
    ] {
        let bytes = fixture::with_first_page_kind(lx, kind);
        let image = inspect_fixture(bytes.clone());
        let row = linear_row(&image, "Page[1]");
        assert_eq!(row.status, StructureStatus::Unsupported);
        assert!(row.detail.contains(message), "{}", row.detail);
        assert_eq!(row.record.offset, offset(fixture::PAGES));
        assert_eq!(row.target, None);
        assert_eq!(image.entry, None);
        assert!(image.compressed_section_ref(1).is_none());
        assert_eq!(image.va_to_file(va(0x10010)), Err(AddressError::Unmapped));
        assert_eq!(image.va_to_file(va(0x12000)), Ok(offset(fixture::DATA)));

        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        let mut actual = vec![0; bytes.len()];
        editor
            .document_mut()
            .read_at(offset(0), &mut actual)
            .unwrap();
        assert_eq!(actual, bytes);
    }
}

#[test]
fn only_checked_terminal_pages_define_implicit_zero_fill() {
    for (lx, kind, expected) in [
        (false, 0, AddressError::ZeroFill),
        (false, 3, AddressError::ZeroFill),
        (false, 1, AddressError::Unmapped), // No usable iteration stream.
        (false, 2, AddressError::Unmapped),
        (false, 4, AddressError::Unmapped),
        (false, 5, AddressError::Unmapped),
        (true, 0, AddressError::ZeroFill),
        (true, 3, AddressError::ZeroFill),
        (true, 2, AddressError::Unmapped),
        (true, 4, AddressError::Unmapped),
        (true, 5, AddressError::Unmapped), // Missing packed payload.
    ] {
        let mut bytes = fixture::sample(lx);
        fixture::dword(&mut bytes, fixture::OBJECTS, 0x3100);
        let width = if lx { 8 } else { 4 };
        let row = fixture::PAGES + 2 * width;
        if lx {
            fixture::word(&mut bytes, row + 6, kind);
            if kind == 5 {
                fixture::word(&mut bytes, row + 4, 0);
            }
        } else {
            bytes[row + 3] = kind as u8;
            if kind == 1 {
                bytes[row + 2] = 0;
            }
        }
        let image = inspect_fixture(bytes);
        let tail = va(0x13000);
        assert_eq!(
            image.va_to_file(tail),
            Err(expected),
            "LX={lx}, kind={kind}",
        );
        let layout = image.file_layout().unwrap();
        assert_eq!(
            layout.ranges().iter().any(|range| matches!(
                range,
                ImageRange::ZeroFill { address, len: 0x100, .. } if *address == tail
            )),
            expected == AddressError::ZeroFill,
            "LX={lx}, kind={kind}",
        );
        let descriptor = linear_row(&image, "Page[3]");
        assert_eq!(
            descriptor.record,
            FileRange {
                offset: offset(row),
                len: width as u64,
            }
        );
        if expected == AddressError::Unmapped {
            assert_eq!(descriptor.status, StructureStatus::Unsupported);
            assert_eq!(descriptor.target, None);
            if kind != 2 {
                assert!(layout.inventory_incomplete());
            }
        }
        if kind == 5 {
            assert!(descriptor.detail.contains(if lx {
                "EXEPACK2 data"
            } else {
                "unknown page attributes"
            }));
        }
        assert_eq!(image.entry, Some(va(0x10010)));
        assert_eq!(image.va_to_file(va(0x10010)), Ok(offset(fixture::ENTRY)));
    }
}

#[test]
fn lx_keeps_encoded_page_bytes_out_of_the_linear_address_map() {
    for kind in [1, 5] {
        let mut bytes = fixture::sample(true);
        fixture::word(&mut bytes, fixture::PAGES + 6, kind);
        let image = inspect_fixture(bytes);
        assert_eq!(image.format, BinaryFormat::Lx);
        assert!(image.entry.is_none());
        assert_eq!(image.va_to_file(va(0x10010)), Err(AddressError::Unmapped));
        let page = &image.records[0];
        assert_eq!(page.target.unwrap().offset, offset(fixture::SECOND_PAGE));
        let reference = image.compressed_section_ref(1).unwrap();
        let mut job = compressed::DecodeSection::start(&image, reference).unwrap();
        let mut input = fixture::sample(true);
        fixture::word(&mut input, fixture::PAGES + 6, kind);
        let mut document = Document::new(MemorySource::new(input));
        assert!(job.step(&mut document).unwrap().is_none());
        assert!(job.step(&mut document).is_err());
    }
}

#[test]
fn optional_tables_retain_exact_records_and_only_checked_local_targets() {
    for lx in [false, true] {
        let image = inspect_fixture(fixture::with_tables(lx));
        let format = image.format;
        let row = |label| {
            image
                .records
                .iter()
                .find(|r| r.name == format!("{format}.{label}"))
                .unwrap()
        };
        let entry = row("Entry[1]");
        assert_eq!(
            entry.record,
            FileRange {
                offset: offset(fixture::ENTRY_TABLE + 4),
                len: 5
            }
        );
        assert_eq!(entry.target.unwrap().offset, offset(fixture::ENTRY));
        let external = row("Entry[3]");
        assert_eq!(external.record.offset, offset(fixture::ENTRY_TABLE + 15));
        assert!(external.target.is_none() && external.detail.contains("module 1"));
        let [named, forward] = image.linear_exports() else {
            panic!("expected the local export and forwarder");
        };
        assert_eq!(
            (named.ordinal, named.name.as_str(), named.resident),
            (1, "Run", true)
        );
        assert_eq!(&image.records[named.record_index], entry);
        assert!(named.forwarder.is_none());
        assert_eq!(forward.ordinal, 3);
        assert!(forward.name.is_empty());
        assert_eq!(&image.records[forward.record_index], external);
        assert_eq!(
            forward.forwarder,
            Some(LinearForwarder {
                module: 1,
                procedure: 0x22
            })
        );
        assert_eq!(
            row("ResidentName Mod").record.offset,
            offset(fixture::RESIDENT)
        );
        assert_eq!(row("ResidentName Run").target, entry.target);
        assert_eq!(row("NonresidentName Extra").target, entry.target);
        let resource = row("Resource[0] type 9 ID 1");
        assert_eq!(resource.record.offset, offset(fixture::RESOURCE));
        assert_eq!(
            resource.target,
            Some(FileRange {
                offset: offset(fixture::SECOND_PAGE + 0x50),
                len: 0x10
            })
        );
        assert_eq!(
            row("ImportModule[1] DOS1").record.offset,
            offset(fixture::MODULES)
        );
        let [module] = image.linear_import_modules() else {
            panic!("expected one checked import module");
        };
        assert_eq!(module.name, "DOS1");
        assert_eq!(
            &image.records[module.record_index],
            row("ImportModule[1] DOS1")
        );
        assert_eq!(
            row("ImportProcedure[1] Fun").record.offset,
            offset(fixture::MODULES + 6)
        );
    }
}

#[test]
fn linear_export_list_flags_do_not_remove_metadata_or_name_aliases() {
    for lx in [false, true] {
        let mut bytes = fixture::with_tables(lx);
        bytes[fixture::ENTRY_TABLE + 4] = 0;
        bytes[fixture::ENTRY_TABLE + 15] = 0;
        let image = inspect_fixture(bytes);
        assert!(image.linear_exports().is_empty());
        assert_eq!(
            linear_row(&image, "Entry[1]").target.unwrap().offset,
            offset(fixture::ENTRY)
        );
        let forward = linear_row(&image, "Entry[3]");
        assert!(forward.target.is_none());
        assert!(forward.detail.contains("name offset 22"));
        assert!(linear_row(&image, "NonresidentName Extra").target.is_some());
    }
}

#[test]
fn malformed_optional_linear_tables_leave_the_page_map_and_entry_intact() {
    let mut bytes = fixture::with_tables(true);
    fixture::dword(
        &mut bytes,
        fixture::HEADER + 0x50,
        (fixture::PAGES - fixture::HEADER) as u32,
    );
    bytes[fixture::RESIDENT] = 255;
    bytes[fixture::MODULES] = 255;
    let image = inspect_fixture(bytes);
    assert_eq!(image.format, BinaryFormat::Lx);
    assert_eq!(image.entry, Some(va(0x10010)));
    assert_eq!(image.va_to_file(va(0x10010)), Ok(offset(fixture::ENTRY)));
    for expected in ["resource table:", "resident names:", "import names:"] {
        assert!(image.notes.iter().any(|note| note.contains(expected)));
    }
    assert!(image.records.iter().any(|row| row.name == "LX.Entry[1]"));
}

fn linear_row<'a>(image: &'a Executable, name: &str) -> &'a StructureRecord {
    let name = format!("{}.{name}", image.format);
    image
        .records
        .iter()
        .find(|row| row.name == name)
        .unwrap_or_else(|| panic!("missing {name}: {:?}", image.notes))
}

#[test]
fn linear_fixups_separate_exact_encoding_store_slots_and_local_targets() {
    for lx in [false, true] {
        let image = inspect_fixture(fixture::with_fixups(lx));
        let row = |name| linear_row(&image, name);
        assert_eq!(
            row("FixupPage[1]").record.offset,
            offset(fixture::FIXUP_PAGES)
        );
        assert_eq!(
            row("FixupPage[1]").target.unwrap().offset,
            offset(fixture::FIXUP_RECORDS)
        );
        let local = row("FixupPage[1].Record[0]");
        assert_eq!(
            local.record,
            FileRange {
                offset: offset(fixture::FIXUP_RECORDS),
                len: 7
            }
        );
        assert_eq!(local.target.unwrap().offset, offset(fixture::ENTRY));
        let source = row("FixupPage[1].Record[0].Source[0]");
        assert_eq!(source.record.offset, offset(fixture::FIXUP_RECORDS + 2));
        assert_eq!(
            source.target,
            Some(FileRange {
                offset: offset(fixture::SECOND_PAGE + 4),
                len: 4
            })
        );
        let ordinal = row("FixupPage[1].Record[1]");
        assert_eq!(ordinal.record.len, 9);
        assert!(ordinal.target.is_none() && ordinal.detail.contains("module 1 ordinal 66"));
        let listed = row("FixupPage[1].Record[1].Source[1]");
        assert_eq!(listed.record.offset, offset(fixture::FIXUP_RECORDS + 14));
        assert_eq!(
            listed.target.unwrap().offset,
            offset(fixture::SECOND_PAGE + 12)
        );
        let external = row("FixupPage[1].Record[2]");
        assert_eq!(external.record.len, 10);
        assert!(
            external.target.is_none()
                && external
                    .detail
                    .contains("procedure-name offset 1; addend 4")
        );
        assert_eq!(
            row("FixupPage[1].Record[3]").target.unwrap().offset,
            offset(fixture::ENTRY + 2)
        );
        let link = row("FixupPage[1].Record[4].Link[1]");
        assert_eq!(link.record.offset, offset(fixture::SECOND_PAGE + 0x28));
        assert_eq!(link.target.unwrap().offset, offset(fixture::ENTRY + 4));
        assert_eq!(row("FixupPage[1].Record[5]").record.len, 5);
        assert!(row("FixupPage[1].Record[5]").target.is_none());
        assert!(row("FixupPage[2]").target.is_none());
        assert_eq!(
            row("FixupPage[3].Record[0].Source[0]")
                .target
                .unwrap()
                .offset,
            offset(fixture::DATA + 0x34)
        );
        assert_eq!(
            row("FixupPageEnd").record.offset,
            offset(fixture::FIXUP_PAGES + 16)
        );
    }
}

#[test]
fn malformed_fixups_preserve_other_pages_and_dos_chained_mapping() {
    let mut bytes = fixture::with_fixups(true);
    bytes[fixture::FIXUP_RECORDS] = 0x0f;
    let image = inspect_fixture(bytes);
    let rejected = linear_row(&image, "FixupPage[1].Record[0]");
    assert_eq!(rejected.status, StructureStatus::Unsupported);
    assert_eq!(rejected.record.len, 45);
    assert!(rejected.detail.contains("unknown linear fixup source"));
    assert!(
        linear_row(&image, "FixupPage[3].Record[0]")
            .target
            .is_some()
    );

    let mut bytes = fixture::with_fixups(false);
    fixture::dword(&mut bytes, fixture::FIXUP_PAGES + 8, u32::MAX);
    let image = inspect_fixture(bytes);
    assert_eq!(image.entry, Some(va(0x10010)));
    assert!(
        image
            .notes
            .iter()
            .any(|note| note.contains("invalid linear executable fixup page offset"))
    );
    assert!(
        !image
            .records
            .iter()
            .any(|row| row.name.contains("FixupPage"))
    );
}

#[test]
fn editing_chain_words_invalidates_old_navigation_and_undo_restores_it() {
    let mut editor = Editor::new(
        Document::new(MemorySource::new(fixture::with_fixups(true))),
        false,
    );
    editor.refresh_analysis();
    let start = editor.executable().unwrap().generation;
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .dispatch(Command::Goto(offset(fixture::SECOND_PAGE + 0x22)))
        .unwrap();
    editor.dispatch(Command::WriteByte(0)).unwrap();
    editor.refresh_analysis();
    let image = editor.executable().unwrap();
    assert_ne!(image.generation, start);
    assert_eq!(image.entry, Some(va(0x10010)));
    let rejected = linear_row(image, "FixupPage[1].Record[4]");
    assert_eq!(rejected.status, StructureStatus::Unsupported);
    assert!(rejected.detail.contains("cycle in linear fixup chain"));
    assert!(
        !image
            .records
            .iter()
            .any(|row| row.name.ends_with(".Link[0]"))
    );
    editor.dispatch(Command::Undo).unwrap();
    editor.refresh_analysis();
    assert!(
        linear_row(
            editor.executable().unwrap(),
            "FixupPage[1].Record[4].Link[1]"
        )
        .target
        .is_some()
    );
}

#[test]
fn signed_fixup_source_offsets_follow_contiguous_cross_page_slots() {
    let mut bytes = fixture::sample(true);
    // Map the first two logical pages to the two consecutive stored pages.
    fixture::dword(&mut bytes, fixture::PAGES, 0);
    fixture::word(&mut bytes, fixture::PAGES + 4, 0x1000);
    fixture::dword(&mut bytes, fixture::PAGES + 8, 0x100);
    fixture::word(&mut bytes, fixture::PAGES + 12, 0x60);
    fixture::word(&mut bytes, fixture::PAGES + 14, 0);
    fixture::word(&mut bytes, fixture::PAGES + 20, 0);
    fixture::word(&mut bytes, fixture::PAGES + 22, 3);
    let records = [
        0x07, 0, 0xfe, 0x0f, 1, 0x10, 0, 0x07, 0, 0xfe, 0xff, 1, 0x10, 0,
    ];
    for (field, value) in [
        (0x30, 20 + records.len()),
        (0x68, fixture::FIXUP_PAGES - fixture::HEADER),
        (0x6c, fixture::FIXUP_RECORDS - fixture::HEADER),
    ] {
        fixture::dword(&mut bytes, fixture::HEADER + field, value as u32);
    }
    for (index, relative) in [0, 7, 14, 14, 14].into_iter().enumerate() {
        fixture::dword(&mut bytes, fixture::FIXUP_PAGES + index * 4, relative);
    }
    bytes[fixture::FIXUP_RECORDS..fixture::FIXUP_RECORDS + records.len()].copy_from_slice(&records);
    let image = inspect_fixture(bytes.clone());
    assert_eq!(
        image.pointer_relocations,
        vec![PointerRelocation {
            source: FileRange {
                offset: offset(fixture::SECOND_PAGE - 2),
                len: 4,
            },
            record: FileRange {
                offset: offset(fixture::FIXUP_RECORDS),
                len: 7,
            },
            value: RelocatedValue::Preferred(va(0x10010)),
        }]
    );
    assert!(!image.pointer_relocations_incomplete);
    for page in [1, 2] {
        let source = linear_row(&image, &format!("FixupPage[{page}].Record[0].Source[0]"));
        assert_eq!(
            source.target,
            Some(FileRange {
                offset: offset(fixture::SECOND_PAGE - 2),
                len: 4
            })
        );
    }
    fixture::word(&mut bytes, fixture::PAGES + 14, 3);
    let image = inspect_fixture(bytes);
    for page in [1, 2] {
        assert!(
            linear_row(&image, &format!("FixupPage[{page}].Record[0].Source[0]"))
                .target
                .is_none()
        );
    }
}

#[test]
fn logical_resource_and_signed_fixup_ranges_cross_multiple_le_or_lx_pages() {
    for lx in [false, true] {
        let original = fixture::cross_page_ranges(lx);
        let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        let mut references = Vec::new();
        for (name, offset, len) in [
            ("Resource[0] type 9 ID 1", 0xffc, 0x100c),
            ("FixupPage[1].Record[0].Source[0]", 0xffe, 4),
            ("FixupPage[2].Record[0].Source[0]", 0xffe, 4),
        ] {
            let record = linear_row(image, name);
            assert!(record.target.is_none(), "{name}");
            let index = image
                .records
                .iter()
                .position(|row| row.name == record.name)
                .unwrap();
            let location = image.logical_target(index).unwrap();
            assert_eq!(
                (location.section, location.offset.get(), location.len),
                (1, offset, len)
            );
            assert!(image.compressed_at_record(index, false).is_none());
            references.push(image.linear_range_at_record(index, false).unwrap());
        }
        for (index, reference) in references.into_iter().enumerate() {
            let mut job = editor.start_linear_range(reference).unwrap();
            let view = (0..20)
                .find_map(|_| editor.step_linear_range(&mut job).unwrap())
                .unwrap();
            assert_eq!(
                view.read(0, 4).unwrap(),
                if lx && index == 0 {
                    &[0xa1; 4]
                } else if lx {
                    &[0xa1, 0xa1, 0xa2, 0xa2]
                } else {
                    &[0; 4]
                }
            );
            if index == 0 {
                let expected = [0xb0, 0xb1, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7];
                assert_eq!(view.read(0x1004, 8), Some(expected.as_slice()));
                assert_eq!(view.parts().len(), 3);
                assert!(matches!(view.parts()[0].backing, LinearRangeBacking::Packed(_)) == lx);
                assert!(matches!(view.parts()[1].backing, LinearRangeBacking::Packed(_)) == lx);
                assert!(
                    matches!(view.parts()[2].backing, LinearRangeBacking::Stored(span)
                    if span == FileRange { offset: offset(fixture::DATA), len: 8 })
                );
            }
            assert!(view.read(view.len(), 1).is_none());
            assert!(editor.step_linear_range(&mut job).is_err());
        }
        assert!(!editor.document().is_dirty());
        let mut actual = vec![0; original.len()];
        editor
            .document_mut()
            .read_at(offset(0), &mut actual)
            .unwrap();
        assert_eq!(actual, original);
    }
}

#[test]
fn logical_ranges_preserve_zero_tail_and_reject_invalid_or_stale_pages() {
    let mut bytes = fixture::cross_page_ranges(true);
    fixture::dword(&mut bytes, fixture::OBJECTS + 16, 2);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
    editor.refresh_analysis();
    let reference = |image: &Executable| {
        let index = image
            .records
            .iter()
            .position(|row| row.name == "LX.Resource[0] type 9 ID 1")
            .unwrap();
        image.linear_range_at_record(index, false)
    };
    let image = editor.executable().unwrap();
    let selected = reference(image).unwrap();
    assert_eq!(image.va_to_file(va(0x12000)), Err(AddressError::ZeroFill));
    let mut job = editor.start_linear_range(selected).unwrap();
    let view = (0..20)
        .find_map(|_| editor.step_linear_range(&mut job).unwrap())
        .unwrap();
    assert!(matches!(
        view.parts()[2].origin,
        LinearRangeOrigin::ZeroTail { offset: 0x2000, .. }
    ));
    assert!(matches!(
        view.parts()[2].backing,
        LinearRangeBacking::ZeroFill
    ));
    assert_eq!(view.read(0x1004, 8), Some(&[0; 8][..]));
    for kind in [2, 4] {
        let current = reference(editor.executable().unwrap()).unwrap();
        let mut stale = editor.start_linear_range(current).unwrap();
        editor
            .document_mut()
            .overwrite(offset(fixture::PAGES + 14), &[kind])
            .unwrap();
        assert!(editor.step_linear_range(&mut stale).is_err());
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        assert!(!view.is_current(editor.document().generation(), image));
        assert!(reference(image).is_none());
        assert_eq!(image.format, BinaryFormat::Lx);
        assert_eq!(image.va_to_file(va(0x12000)), Err(AddressError::Unmapped));
        assert_eq!(
            linear_row(image, "Resource[0] type 9 ID 1").record.offset,
            offset(fixture::RESOURCE)
        );
        assert!(editor.start_linear_range(current).is_err());

        assert!(editor.document_mut().undo().unwrap());
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        assert_eq!(image.va_to_file(va(0x12000)), Err(AddressError::ZeroFill));
        assert!(reference(image).is_some());
        assert!(editor.start_linear_range(current).is_err());
    }
}

#[test]
fn logical_range_over_the_output_budget_keeps_its_raw_record() {
    let mut bytes = fixture::cross_page_ranges(true);
    fixture::dword(&mut bytes, fixture::OBJECTS, 0x90_0000);
    fixture::dword(&mut bytes, fixture::OBJECTS + 4, 0x100_0000);
    fixture::dword(&mut bytes, fixture::RESOURCE + 4, 0x80_0001);
    let image = inspect_fixture(bytes);
    let record = linear_row(&image, "Resource[0] type 9 ID 1");
    let index = image
        .records
        .iter()
        .position(|row| row.name == record.name)
        .unwrap();
    assert!(record.target.is_none() && image.logical_target(index).is_none());
    assert!(image.linear_range_at_record(index, false).is_none());
    assert_eq!(record.record.offset, offset(fixture::RESOURCE));
}

#[test]
fn fixup_records_obey_the_shared_budget_without_discarding_the_image() {
    let mut bytes = fixture::sample(false);
    let slot = [0x07, 0, 4, 0, 1, 0x10, 0];
    let records = slot.repeat(MAX_FORMAT_RECORDS);
    let data = fixture::FIXUP_RECORDS + records.len();
    bytes.resize(data + 0x1060, 0x90);
    for (field, value) in [
        (0x30, 20 + records.len()),
        (0x68, fixture::FIXUP_PAGES - fixture::HEADER),
        (0x6c, fixture::FIXUP_RECORDS - fixture::HEADER),
        (0x80, data),
    ] {
        fixture::dword(&mut bytes, fixture::HEADER + field, value as u32);
    }
    for index in 1..=4 {
        fixture::dword(
            &mut bytes,
            fixture::FIXUP_PAGES + index * 4,
            records.len() as u32,
        );
    }
    bytes[fixture::FIXUP_RECORDS..data].copy_from_slice(&records);
    let image = inspect_fixture(bytes);
    assert_eq!(image.entry, Some(va(0x10010)));
    assert_eq!(image.records.len(), MAX_FORMAT_RECORDS);
    assert!(
        image
            .notes
            .iter()
            .any(|note| note.contains("structure records exceeds limit"))
    );
}

#[test]
fn le_iterated_map_keeps_packed_provenance_and_logical_navigation_separate() {
    use compressed::{Compression, LogicalOffset};

    let original = fixture::le_iterated(false);
    let at = original.len() - 14;
    let mut editor = Editor::new(Document::new(MemorySource::new(original)), false);
    editor.refresh_analysis();
    let image = editor.executable().unwrap();
    assert_eq!(image.format, BinaryFormat::Le);
    assert_eq!(image.va_to_file(va(0x10010)), Err(AddressError::Unmapped));
    assert_eq!(image.file_to_va(offset(at)), Err(AddressError::Unmapped));
    assert_eq!(image.va_to_file(va(0x12000)), Ok(offset(fixture::DATA)));
    assert_eq!(
        image.compressed_sections()[0].encoding,
        Compression::LeIterated(4096)
    );
    let entry = image
        .records
        .iter()
        .position(|row| row.name == "LE.Start")
        .unwrap();
    assert_eq!(image.records[entry].target, None);
    assert_eq!(
        image.logical_target(entry).unwrap().offset,
        LogicalOffset::new(0x10)
    );
    let (page, _) = image.compressed_at_record(entry, false).unwrap();
    let mut job = editor.start_compressed_section(page).unwrap();
    assert!(editor.step_compressed_section(&mut job).unwrap().is_none());
    let view = editor.step_compressed_section(&mut job).unwrap().unwrap();
    assert_eq!(
        view.source().payload,
        FileRange {
            offset: offset(at),
            len: 10
        }
    );
    assert_eq!(
        view.source().compression_header.offset,
        offset(fixture::PAGES)
    );
    assert_eq!(
        view.read(LogicalOffset::new(0x20), 8),
        Some(&[0xc3, 0x90, 0x90, 0x90, 0, 0, 0, 0][..])
    );
    assert_eq!(view.read(LogicalOffset::new(4095), 1), Some(&[0][..]));
    assert!(!editor.document().is_dirty());
}

#[test]
fn le_iterated_physical_slot_expands_a_full_page_from_its_short_stored_span() {
    use compressed::LogicalOffset;

    let mut editor = Editor::new(
        Document::new(MemorySource::new(fixture::le_iterated_slot(false))),
        false,
    );
    editor.refresh_analysis();
    let image = editor.executable().unwrap();
    assert_eq!(image.entry, None);
    assert_eq!(
        image.file_to_va(offset(fixture::SECOND_PAGE)),
        Err(AddressError::Unmapped)
    );
    let page = image.compressed_section_ref(1).unwrap();
    let mut job = editor.start_compressed_section(page).unwrap();
    assert!(editor.step_compressed_section(&mut job).unwrap().is_none());
    let view = editor.step_compressed_section(&mut job).unwrap().unwrap();
    assert_eq!(
        view.source().payload,
        FileRange {
            offset: offset(fixture::SECOND_PAGE),
            len: 8
        }
    );
    assert_eq!(
        view.read(LogicalOffset::new(0), 4),
        Some(&[0xcc, 0x90, 0x90, 0xc3][..])
    );
    assert_eq!(
        view.read(LogicalOffset::new(4092), 4),
        Some(&[0xcc, 0x90, 0x90, 0xc3][..])
    );
    assert_eq!(editor.cursor(), offset(0));
    assert!(!editor.document().is_dirty());
}

#[test]
fn bad_le_iteration_never_borrows_a_neighboring_stream_or_hides_stored_pages() {
    let original = fixture::le_iterated(false);
    let start = original.len() - 14;
    for (field, bytes) in [
        (start, &[0xff, 0xff][..]), // expanded size exceeds the page
        (start + 2, &[0xff, 0xff]), // pattern exceeds the input
        (
            fixture::HEADER + 0x4c,
            &(fixture::DATA as u32).to_le_bytes(),
        ), // overlaps stored pages
        (fixture::PAGES, &[0xff, 0xff, 0xff]), // outside the file
    ] {
        let mut malformed = original.clone();
        malformed[field..field + bytes.len()].copy_from_slice(bytes);
        let image = inspect_fixture(malformed);
        assert!(image.compressed_sections().is_empty());
        assert_eq!(image.va_to_file(va(0x12000)), Ok(offset(fixture::DATA)));
        let record = image
            .records
            .iter()
            .find(|row| row.name == "LE.Page[1]")
            .unwrap();
        assert_eq!(record.target, None);
        assert_eq!(record.status, StructureStatus::Unsupported);
    }

    let mut adjacent = original;
    adjacent.truncate(start + 5);
    adjacent[fixture::PAGES + 12..fixture::PAGES + 16].copy_from_slice(&[0, 0, 8, 1]);
    adjacent.extend_from_slice(b"\x00\x10\x01\x00\x42");
    let image = inspect_fixture(adjacent);
    assert_eq!(image.compressed_sections().len(), 1);
    let page = image.compressed_sections()[0];
    assert_eq!(page.index, 4);
    assert_eq!(
        page.payload,
        FileRange {
            offset: offset(start + 5),
            len: 5
        }
    );
    assert_eq!(image.va_to_file(va(0x12000)), Ok(offset(fixture::DATA)));
}

#[test]
fn lx_expands_packed_pages_without_giving_logical_targets_file_offsets() {
    for exepack2 in [false, true] {
        let original = fixture::lx_packed(exepack2);
        let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        assert_eq!(image.format, BinaryFormat::Lx);
        assert!(image.entry.is_none());
        assert_eq!(image.va_to_file(va(0x10010)), Err(AddressError::Unmapped));
        for (name, logical_offset) in [
            ("LX.Start", 0x10),
            ("LX.Entry[1]", 0x10),
            ("LX.ResidentName Run", 0x10),
            ("LX.Resource[0] type 9 ID 1", 0x50),
            ("LX.FixupPage[1].Record[0]", 0x10),
            ("LX.FixupPage[1].Record[0].Source[0]", 4),
        ] {
            let index = image
                .records
                .iter()
                .position(|row| row.name == name)
                .unwrap();
            assert!(image.records[index].target.is_none());
            let location = image.logical_target(index).unwrap();
            assert_eq!(location.section, 1);
            assert_eq!(location.offset.get(), logical_offset);
            assert_eq!(
                image.compressed_at_record(index, false).unwrap().1,
                location.offset
            );
        }
        let page = &image.compressed_sections()[0];
        assert_eq!(page.section_header.offset, offset(fixture::OBJECTS));
        assert_eq!(page.compression_header.offset, offset(fixture::PAGES));
        assert_eq!(
            page.payload,
            FileRange {
                offset: offset(fixture::SECOND_PAGE),
                len: 10
            }
        );
        let reference = image.compressed_section_ref(1).unwrap();
        let mut job = editor.start_compressed_section(reference).unwrap();
        assert!(editor.step_compressed_section(&mut job).unwrap().is_none());
        let view = editor.step_compressed_section(&mut job).unwrap().unwrap();
        assert_eq!(view.len(), 4096);
        use compressed::LogicalOffset;
        assert_eq!(
            view.read(LogicalOffset::new(0), 40).unwrap(),
            [0xc3, 0x90, 0x90, 0x90]
                .repeat(9)
                .into_iter()
                .chain([0; 4])
                .collect::<Vec<_>>()
        );
        assert_eq!(view.read(LogicalOffset::new(4095), 1), Some(&[0][..]));
        assert!(view.read(LogicalOffset::new(4096), 1).is_none());
        assert!(!editor.document().is_dirty());
        let mut raw = vec![0; original.len()];
        editor.document_mut().read_at(offset(0), &mut raw).unwrap();
        assert_eq!(raw, original);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();
        editor
            .dispatch(Command::Goto(offset(fixture::SECOND_PAGE)))
            .unwrap();
        editor.dispatch(Command::WriteByte(0xff)).unwrap();
        editor.refresh_analysis();
        assert!(!view.is_current(editor.document().generation(), editor.executable().unwrap()));
        assert!(editor.start_compressed_section(reference).is_err());
    }
}

#[test]
fn lx_sixpack_preserves_stored_provenance_and_invalidates_logical_views() {
    use compressed::{Compression, LogicalOffset};

    for compact in [false, true] {
        let original = fixture::lx_sixpack_chain(compact);
        let start = if compact {
            fixture::DATA + 0x20
        } else {
            fixture::SECOND_PAGE
        };
        let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        let page = image.compressed_sections()[0];
        let reference = image.compressed_section_ref(1).unwrap();
        assert_eq!(page.encoding, Compression::LxSixPack(4096));
        assert_eq!(page.compression_header.offset, offset(fixture::PAGES));
        assert_eq!(
            page.payload,
            FileRange {
                offset: offset(start),
                len: 20
            }
        );
        assert_eq!(linear_row(image, "Page[1]").target, Some(page.payload));
        assert_eq!(image.va_to_file(va(0x10010)), Err(AddressError::Unmapped));
        assert_eq!(image.va_to_file(va(0x11000)), Err(AddressError::ZeroFill));
        for (name, logical_offset) in [
            ("Start", 0x10),
            ("Entry[1]", 0x10),
            ("Resource[0] type 9 ID 1", 0x50),
            ("FixupPage[1].Record[0]", 0x10),
        ] {
            let index = image
                .records
                .iter()
                .position(|row| row.name == format!("LX.{name}"))
                .unwrap();
            let target = image.logical_target(index).unwrap();
            assert_eq!(target.section, 1);
            assert_eq!(target.offset.get(), logical_offset);
            assert!(image.records[index].target.is_none());
        }

        let mut job = editor.start_compressed_section(reference).unwrap();
        assert!(editor.step_compressed_section(&mut job).unwrap().is_none());
        let view = editor.step_compressed_section(&mut job).unwrap().unwrap();
        assert_eq!(view.source(), page);
        assert_eq!(view.read(LogicalOffset::new(0x10), 1), Some(&[0xc3][..]));
        assert_eq!(
            view.read(LogicalOffset::new(0x20), 4),
            Some(&[0x30, 0, 0x80, 0x02][..])
        );
        assert_eq!(view.read(LogicalOffset::new(0x50), 16), Some(&[0; 16][..]));
        assert_eq!(view.read(LogicalOffset::new(4095), 1), Some(&[0][..]));
        assert!(!editor.document().is_dirty());
        let mut raw = vec![0; original.len()];
        editor.document_mut().read_at(offset(0), &mut raw).unwrap();
        assert_eq!(raw, original);

        editor
            .document_mut()
            .overwrite(offset(start), &[0])
            .unwrap();
        editor.refresh_analysis();
        assert!(!view.is_current(editor.document().generation(), editor.executable().unwrap()));
        assert!(editor.start_compressed_section(reference).is_err());
        assert!(editor.document_mut().undo().unwrap());
        editor.refresh_analysis();
        assert!(editor.start_compressed_section(reference).is_err());
        let fresh = editor
            .executable()
            .unwrap()
            .compressed_section_ref(1)
            .unwrap();
        assert!(editor.start_compressed_section(fresh).is_ok());
    }
}

#[test]
fn lx_sixpack_resource_spans_zero_fill_and_stored_bytes() {
    let mut bytes = fixture::lx_sixpack_chain(false);
    // Use the writer fallback when the map field is omitted.
    fixture::dword(&mut bytes, fixture::HEADER + 0x4c, 0);
    fixture::dword(&mut bytes, fixture::PAGES, 0x100);
    fixture::dword(&mut bytes, fixture::RESOURCE + 4, 0x100c);
    fixture::dword(&mut bytes, fixture::RESOURCE + 10, 0xffc);
    let tail = *b"storedLX";
    bytes[fixture::DATA..fixture::DATA + tail.len()].copy_from_slice(&tail);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.refresh_analysis();
    let image = editor.executable().unwrap();
    let record = image
        .records
        .iter()
        .position(|row| row.name == "LX.Resource[0] type 9 ID 1")
        .unwrap();
    let selected = image.linear_range_at_record(record, false).unwrap();
    let mut job = editor.start_linear_range(selected).unwrap();
    let view = (0..20)
        .find_map(|_| editor.step_linear_range(&mut job).unwrap())
        .unwrap();
    assert_eq!(view.parts().len(), 3);
    assert!(matches!(
        view.parts()[0].backing,
        LinearRangeBacking::Packed(source)
            if source.payload == FileRange { offset: offset(fixture::SECOND_PAGE), len: 20 }
    ));
    assert!(matches!(
        view.parts()[1].backing,
        LinearRangeBacking::ZeroFill
    ));
    assert!(matches!(
        view.parts()[2].backing,
        LinearRangeBacking::Stored(span)
            if span == FileRange { offset: offset(fixture::DATA), len: 8 }
    ));
    assert_eq!(view.read(0, 0x1004), Some(&[0; 0x1004][..]));
    assert_eq!(view.read(0x1004, 8), Some(tail.as_slice()));
}

#[test]
fn lx_sixpack_rejects_malformed_and_oversized_streams_with_raw_access() {
    let mut bytes = fixture::lx_sixpack_chain(false);
    fixture::word(&mut bytes, fixture::PAGES + 4, 16);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
    editor.refresh_analysis();
    let image = editor.executable().unwrap();
    let page = linear_row(image, "Page[1]");
    assert_eq!(page.target.unwrap().len, 16);
    let chain = linear_row(image, "FixupPage[1].Record[4]");
    assert_eq!(chain.status, StructureStatus::Unsupported);
    assert!(chain.detail.contains("truncated LX SixPack bitstream"));
    assert!(image.records.iter().all(|row| !row.name.contains(".Link[")));
    let reference = image.compressed_section_ref(1).unwrap();
    let mut job = editor.start_compressed_section(reference).unwrap();
    assert!(editor.step_compressed_section(&mut job).unwrap().is_none());
    let error = editor.step_compressed_section(&mut job).unwrap_err();
    assert!(error.to_string().contains("truncated LX SixPack bitstream"));

    fixture::word(&mut bytes, fixture::PAGES + 4, 4097);
    bytes.resize(fixture::SECOND_PAGE + 4097, 0);
    let image = inspect_fixture(bytes);
    let page = linear_row(&image, "Page[1]");
    assert_eq!(page.status, StructureStatus::Unsupported);
    assert_eq!(page.target.unwrap().len, 4097);
    assert!(image.compressed_sections().is_empty());
    assert_eq!(image.va_to_file(va(0x12000)), Ok(offset(fixture::DATA)));
}

#[test]
fn lx_packed_fixup_chains_preserve_the_stream_and_both_logical_coordinates() {
    for bytes in [
        fixture::lx_with_packed_chain(false, false),
        fixture::lx_with_packed_chain(true, false),
        fixture::lx_sixpack_chain(false),
    ] {
        let image = inspect_fixture(bytes);
        let index = |name: &str| {
            image
                .records
                .iter()
                .position(|row| row.name == name)
                .unwrap()
        };
        let logical = |offset, len| {
            Some(compressed::LogicalLocation {
                section: 1,
                offset: compressed::LogicalOffset::new(offset),
                len,
            })
        };
        let chain = index("LX.FixupPage[1].Record[4]");
        assert_eq!(image.logical_target(chain), logical(0x10, 1));
        assert_eq!(image.records[chain].status, StructureStatus::Interpreted);
        for (link, source, target) in [(0, 0x20, 0x10), (1, 0x28, 0x14)] {
            let link = index(&format!("LX.FixupPage[1].Record[4].Link[{link}]"));
            assert_eq!(
                image.records[link].record,
                image.compressed_sections()[0].payload
            );
            assert_eq!(image.records[link].target, None);
            assert_eq!(image.logical_record(link), logical(source, 4));
            assert_eq!(image.logical_target(link), logical(target, 1));
            assert_eq!(
                image.compressed_at_record(link, false).unwrap().1.get(),
                target
            );
            assert_eq!(
                image.compressed_at_record(link, true).unwrap().1.get(),
                source
            );
            assert_eq!(
                image.va_to_file(va(0x10000 + source)),
                Err(AddressError::Unmapped)
            );
        }
    }
}

#[test]
fn lx_rejects_bad_packed_fixup_chains_without_retaining_partial_links() {
    let raw = fixture::SECOND_PAGE + 4;
    for (next, displacement, message) in [
        (0x20, 0x34, "cycle in linear fixup chain"),
        (0x23, 0x34, "overlapping links in linear fixup chain"),
        (0xffe, 0x34, "out-of-page link"),
        (0xfff, 0, "chain target exceeds its object"),
    ] {
        let mut bytes = fixture::lx_with_packed_chain(false, false);
        fixture::dword(&mut bytes, raw + 0x28, (next << 20) | displacement);
        let image = inspect_fixture(bytes);
        let chain = linear_row(&image, "FixupPage[1].Record[4]");
        assert_eq!(chain.status, StructureStatus::Unsupported);
        assert!(chain.detail.contains(message), "{}", chain.detail);
        assert!(image.records.iter().all(|row| !row.name.contains(".Link[")));
        assert!(
            linear_row(&image, "FixupPage[1].Record[5]")
                .target
                .is_none()
        );
        assert_eq!(
            image.compressed_sections()[0].payload.offset,
            offset(fixture::SECOND_PAGE)
        );
    }
}

#[test]
fn lx_fixup_expansions_require_a_cumulative_decoded_byte_budget() {
    use super::MAX_FORMAT_READ_BYTES;
    use fixture::{DATA, HEADER, OBJECTS, PAGES, dword, word};

    let page_size = 4096;
    let within_budget = MAX_FORMAT_READ_BYTES / page_size;
    let pages = within_budget + 1;
    let map = OBJECTS + 24;
    let fixup_pages = map + pages * 8;
    let fixup_records = fixup_pages + (pages + 1) * 4;
    let chain = [7, 8, 0x20, 0, 1, 0x10, 0];
    let end = fixup_records + pages * chain.len();
    let mut bytes = fixture::lx_with_packed_chain(true, true);
    let packed_size = u16_at(&bytes, PAGES + 4, Endian::Little);
    let packed = bytes[DATA..][..usize::from(packed_size)].to_vec();
    bytes.resize(end + packed.len(), 0);
    for (field, value) in [
        (0x14, pages),
        (0x30, end - fixup_pages),
        (0x38, fixup_pages - OBJECTS),
        (0x44, 1),
        (0x48, map - HEADER),
        (0x50, 0),
        (0x54, 0),
        (0x58, 0),
        (0x5c, 0),
        (0x68, fixup_pages - HEADER),
        (0x6c, fixup_records - HEADER),
        (0x70, 0),
        (0x74, 0),
        (0x78, 0),
        (0x80, end),
        (0x88, 0),
        (0x8c, 0),
    ] {
        dword(&mut bytes, HEADER + field, value as u32);
    }
    dword(&mut bytes, OBJECTS, (pages * page_size) as u32);
    dword(&mut bytes, OBJECTS + 16, pages as u32);
    for index in 0..pages {
        let at = map + 8 * index;
        dword(&mut bytes, at, 0);
        word(&mut bytes, at + 4, packed_size);
        word(&mut bytes, at + 6, 5);
        let relative = index * chain.len();
        dword(&mut bytes, fixup_pages + index * 4, relative as u32);
        bytes[fixup_records + relative..][..chain.len()].copy_from_slice(&chain);
    }
    dword(
        &mut bytes,
        fixup_pages + pages * 4,
        (pages * chain.len()) as u32,
    );
    bytes[end..].copy_from_slice(&packed);
    let image = inspect_fixture(bytes);
    assert_eq!(image.format, BinaryFormat::Lx);
    assert_eq!(image.compressed_sections().len(), pages);
    assert!(
        image
            .notes
            .iter()
            .any(|note| note.contains("linear fixup decoded page bytes")),
        "{:?}",
        image.notes
    );
    assert_eq!(
        image
            .records
            .iter()
            .filter(|row| row.name.contains(".Link["))
            .count(),
        within_budget * 2
    );
}

#[test]
fn lx_page_decoder_checks_all_token_shapes_and_resource_limits() {
    use super::linear::packed::{exepack2, iterated};
    // One literal, a short copy with one literal, a mid copy, a long copy with
    // one literal, a run, and the terminator. All references overlap output.
    let stream = [
        4, b'A', 0x85, 0, b'B', 0x16, 0, 0x07, 0x11, 0, b'C', 0, 2, b'D', 0, 0,
    ];
    assert_eq!(exepack2(&stream, 18).unwrap(), b"ABBBBBBBBCCCCCDD\0\0");
    assert!(exepack2(&stream, 15).is_err());
    for stream in [
        &[0x12, 0][..],
        &[0x02, 0],
        &[0, 0, 1],
        &[0x05, 0],
        &[1],
        &[0],
        &[0, 1],
    ] {
        assert!(exepack2(stream, 4096).is_err());
    }
    let stream = [3, 0, 2, 0, 7, 9, 0, 0];
    assert_eq!(iterated(&stream, 8, 4).unwrap(), [7, 9, 7, 9, 7, 9, 0, 0]);
    for stream in [
        &[0xff, 0xff, 1, 0, 1][..],
        &[1, 0, 0, 0],
        &[1, 0, 1, 0],
        &[0, 0, 1],
        &[1],
    ] {
        assert!(iterated(stream, 4096, 2048).is_err());
    }
}

/// The tolerant reading of an LE or LX image that strict parsing refuses
/// (HDR-05). The fixture's DOS stub is valid, so strict parsing keeps the
/// file a DOS program and records why it refused the newer header; with a
/// DOS header that fails too, strict parsing fails with the same message.
/// Both readings must agree.
fn inspected(bytes: Vec<u8>, lx: bool) -> HeaderInspection {
    let format = if lx {
        BinaryFormat::Lx
    } else {
        BinaryFormat::Le
    };
    let read = |bytes: Vec<u8>, program: bool| {
        let mut document = Document::new(MemorySource::new(bytes));
        let problem = match inspect(&mut document, None) {
            Ok(Some(image)) if program => {
                assert_eq!(image.format, BinaryFormat::Mz);
                image.rejected_header.unwrap()
            }
            Err(error) if !program => error.to_string(),
            other => panic!("{:?}", other.map(|image| image.map(|image| image.format))),
        };
        let mut image = inspect_header(&mut document, &problem).unwrap().unwrap();
        assert_eq!(image.format, format);
        assert!(image.fields.is_empty() && image.regions.is_empty() && image.entry.is_none());
        assert!(image.linear_objects().is_empty() && image.dos_stub.is_some());
        let inspection = *image.inspection.take().unwrap();
        assert_eq!(inspection.problem, problem);
        inspection
    };
    let mut broken = bytes.clone();
    fixture::word(&mut broken, 4, 0);
    let program = read(bytes, true);
    let failed = read(broken, false);
    assert_eq!(program.fields().len(), failed.fields().len());
    for (left, right) in program.fields().iter().zip(failed.fields()) {
        assert_eq!(
            (&left.name, &left.bytes, &left.state),
            (&right.name, &right.bytes, &right.state)
        );
    }
    assert_eq!(
        (program.entry, program.entry_problem),
        (failed.entry, failed.entry_problem)
    );
    program
}

fn linear_state<'a>(inspection: &'a HeaderInspection, name: &str) -> &'a FieldState {
    &inspection.field(name).unwrap().state
}

#[test]
fn a_linear_object_with_too_many_pages_keeps_the_header_objects_and_entry() {
    use fixture::{ENTRY, HEADER, OBJECTS, dword};
    for lx in [false, true] {
        let mut bytes = fixture::sample(lx);
        // The second object's 1100h bytes fill two pages, not three.
        dword(&mut bytes, OBJECTS + 24 + 16, 3);
        let inspection = inspected(bytes, lx);
        let format = if lx { "LX" } else { "LE" };
        assert!(
            inspection.problem.contains("object extent"),
            "{}",
            inspection.problem
        );
        assert_eq!(
            *linear_state(&inspection, "Object[1].PageCount"),
            FieldState::Invalid("exceeds the pages of the object's size")
        );
        assert_eq!(inspection.valid("DOS.e_lfanew"), Some(HEADER as u64));
        assert_eq!(inspection.valid(&format!("{format}.ObjectCount")), Some(2));
        assert_eq!(
            inspection.valid(&format!("{format}.PageSize")),
            Some(0x1000)
        );
        let extent = if lx {
            "PageOffsetShift"
        } else {
            "LastPageSize"
        };
        assert_eq!(
            inspection.valid(&format!("{format}.{extent}")),
            Some(if lx { 4 } else { 0x60 })
        );
        assert_eq!(inspection.valid("Object[0].RelocationBase"), Some(0x10000));
        assert_eq!(inspection.valid("Object[1].Flags"), Some(0x2003));
        assert_eq!(
            inspection
                .field("Object[1].VirtualSize")
                .unwrap()
                .range
                .offset,
            offset(OBJECTS + 24)
        );
        assert_eq!(
            inspection
                .field(&format!("{format}.Signature"))
                .unwrap()
                .range
                .offset,
            offset(HEADER)
        );
        assert_eq!(inspection.entry, Some(offset(ENTRY)));
        assert_eq!(inspection.entry_problem, None);
    }
}

#[test]
fn linear_values_that_fail_their_checks_are_invalid() {
    use fixture::{HEADER, OBJECTS, dword};
    let invalid = |lx: bool, change: &dyn Fn(&mut Vec<u8>), name: &str, reason: &'static str| {
        let mut bytes = fixture::sample(lx);
        change(&mut bytes);
        let inspection = inspected(bytes, lx);
        assert_eq!(
            *linear_state(&inspection, name),
            FieldState::Invalid(reason),
            "{name}: {}",
            inspection.problem
        );
        inspection
    };
    for lx in [false, true] {
        let format = if lx { "LX" } else { "LE" };
        let name = |field: &str| format!("{format}.{field}");
        invalid(
            lx,
            &|bytes| bytes[HEADER + 2] = 1,
            &name("ByteOrder"),
            "is not little-endian",
        );
        invalid(
            lx,
            &|bytes| dword(bytes, HEADER + 4, 1),
            &name("Level"),
            "is not format level 0",
        );
        let page = invalid(
            lx,
            &|bytes| dword(bytes, HEADER + 0x28, 0x1800),
            &name("PageSize"),
            "is not a power of two up to 64 KiB",
        );
        // Without a page size the entry has no page.
        assert_eq!(
            page.entry_problem,
            Some("The page size, page map or data pages are not stored or not valid")
        );
        invalid(
            lx,
            &|bytes| dword(bytes, HEADER + 0x40, 0x10),
            &name("ObjectTable"),
            "starts inside the header",
        );
        invalid(
            lx,
            &|bytes| dword(bytes, HEADER + 0x44, 9),
            &name("ObjectCount"),
            "exceeds the loader section",
        );
        invalid(
            lx,
            &|bytes| dword(bytes, HEADER + 0x38, 0x10_0000),
            &name("LoaderSize"),
            "ends past the end of the file",
        );
        invalid(
            lx,
            &|bytes| dword(bytes, HEADER + 0x80, 0x280),
            &name("DataPages"),
            "starts inside the loader section",
        );
        invalid(
            lx,
            &|bytes| dword(bytes, HEADER + 0x48, 0xb0),
            &name("PageMap"),
            "lies outside the loader section",
        );
        invalid(
            lx,
            &|bytes| dword(bytes, OBJECTS + 4, 0xffff_f000),
            "Object[0].VirtualSize",
            "the object ends past 4 GiB",
        );
        let overlap = invalid(
            lx,
            &|bytes| dword(bytes, OBJECTS + 24 + 12, 3),
            "Object[1].PageIndex",
            "overlaps the pages of an earlier object",
        );
        // The first object keeps its pages and the entry.
        assert_eq!(overlap.entry_problem, None);
        invalid(
            lx,
            &|bytes| dword(bytes, OBJECTS + 12, 0),
            "Object[0].PageIndex",
            "exceeds the page table limit",
        );
    }
    invalid(
        false,
        &|bytes| dword(bytes, HEADER + 0x2c, 0x1001),
        "LE.LastPageSize",
        "exceeds the page size",
    );
    invalid(
        true,
        &|bytes| dword(bytes, HEADER + 0x2c, 32),
        "LX.PageOffsetShift",
        "exceeds 31",
    );
}

#[test]
fn a_linear_entry_without_stored_code_names_its_problem() {
    use fixture::{HEADER, OBJECTS, dword};
    // Each image also fails strict parsing: the second object claims a
    // third page.
    let problem = |lx: bool, change: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = fixture::sample(lx);
        dword(&mut bytes, OBJECTS + 24 + 16, 3);
        change(&mut bytes);
        inspected(bytes, lx).entry_problem
    };
    for lx in [false, true] {
        assert_eq!(
            problem(lx, &|bytes| dword(bytes, HEADER + 0x18, 0)),
            Some("The image declares no entry point")
        );
        assert_eq!(
            problem(lx, &|bytes| dword(bytes, HEADER + 0x18, 3)),
            Some("The entry object is not in the stored object table")
        );
        assert_eq!(
            problem(lx, &|bytes| dword(bytes, OBJECTS + 8, 0x2003)),
            Some("The object that holds the entry is not code")
        );
        assert_eq!(
            problem(lx, &|bytes| dword(bytes, HEADER + 0x1c, 0x3000)),
            Some("The entry is past the end of its object")
        );
        // The first logical page is a zero-filled one.
        assert_eq!(
            problem(lx, &|bytes| dword(bytes, HEADER + 0x1c, 0x1010)),
            Some("The page that holds the entry has no file data")
        );
        // Cut inside the entry's page.
        let mut short = fixture::sample(lx);
        dword(&mut short, OBJECTS + 24 + 16, 3);
        short.truncate(fixture::ENTRY);
        assert_eq!(
            inspected(short, lx).entry_problem,
            Some("The entry is past the stored bytes of its page")
        );
    }
}

#[test]
fn a_truncated_linear_header_marks_missing_bytes() {
    use fixture::HEADER;
    for lx in [false, true] {
        let format = if lx { "LX" } else { "LE" };
        let mut bytes = fixture::sample(lx);
        bytes.truncate(HEADER + 0x45);
        let inspection = inspected(bytes, lx);
        let count = inspection.field(&format!("{format}.ObjectCount")).unwrap();
        assert_eq!(
            (count.state.clone(), count.hex()),
            (FieldState::Incomplete, "??????02".to_owned())
        );
        assert_eq!(
            *linear_state(&inspection, &format!("{format}.PageMap")),
            FieldState::Unavailable
        );
        assert_eq!(
            *linear_state(&inspection, &format!("{format}.StackSize")),
            FieldState::Unavailable
        );
        assert_eq!(inspection.valid(&format!("{format}.EntryObject")), Some(1));
        assert!(inspection.field("Object[0].VirtualSize").is_none());
        assert_eq!(
            inspection.entry_problem,
            Some("The entry object is not in the stored object table")
        );
    }
}

/// HIEW 8.70 corrects a DDB behind a 16-bit entry (#195). Both kinds of
/// bundle give the same address and export.
#[test]
fn a_16_bit_entry_bundle_locates_the_same_export_as_a_32_bit_one() {
    for lx in [false, true] {
        let wide = fixture::with_tables(lx);
        let mut short = wide.clone();
        let table = [
            1, 1, 1, 0, 1, 0x10, 0, // ordinal 1, a 16-bit entry in object 1
            1, 0, // ordinal 2 is unused
            1, 4, 0, 0, 1, 1, 0, 0x22, 0, 0, 0, // ordinal 3, external forwarder
            0,
        ];
        short[fixture::ENTRY_TABLE..fixture::ENTRY_TABLE + table.len()].copy_from_slice(&table);
        let export = |bytes| {
            let image = inspect_fixture(bytes);
            let export = image.linear_exports[0].clone();
            let record = &image.records[export.record_index];
            assert!(record.target.is_some(), "{record:?}");
            (export.ordinal, export.name.clone(), record.target)
        };
        assert_eq!(export(short), export(wide), "LX={lx}");
    }
}
