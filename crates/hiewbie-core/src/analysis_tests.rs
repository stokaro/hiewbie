//! Independently generated images: exact bytes, no external executable fixtures.

use crate::formats::{Endian, Machine, VirtualAddress};
use crate::instructions::{AddressOperand, DecodeMode, DecodeStatus};
use crate::*;

use crate::aarch64_images;

fn put16(bytes: &mut [u8], offset: usize, value: u16) {
    bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}
fn put32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}
fn put64(bytes: &mut [u8], offset: usize, value: u64) {
    bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn pe32() -> Vec<u8> {
    let mut bytes = vec![0; 0x400];
    bytes[..2].copy_from_slice(b"MZ");
    put32(&mut bytes, 0x3c, 0x80);
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    put16(&mut bytes, 0x84, 0x14c);
    put16(&mut bytes, 0x86, 1);
    put16(&mut bytes, 0x94, 224);
    put16(&mut bytes, 0x96, 0x102);
    let optional = 0x98;
    put16(&mut bytes, optional, 0x10b);
    put32(&mut bytes, optional + 16, 0x1000);
    put32(&mut bytes, optional + 28, 0x400000);
    put32(&mut bytes, optional + 32, 0x1000);
    put32(&mut bytes, optional + 36, 0x200);
    put32(&mut bytes, optional + 56, 0x2000);
    put32(&mut bytes, optional + 60, 0x200);
    let section = optional + 224;
    bytes[section..section + 5].copy_from_slice(b".text");
    put32(&mut bytes, section + 8, 0x100);
    put32(&mut bytes, section + 12, 0x1000);
    put32(&mut bytes, section + 16, 0x200);
    put32(&mut bytes, section + 20, 0x200);
    put32(&mut bytes, section + 36, 0x60000020);
    bytes[0x200..0x208].copy_from_slice(&[0xeb, 4, 0x90, 0x90, 0x90, 0x90, 0xc3, 0x90]);
    bytes
}

fn arm64_macho() -> Vec<u8> {
    let mut bytes = vec![0; 0x210];
    put32(&mut bytes, 0, 0xfeedfacf);
    put32(&mut bytes, 4, 0x0100000c);
    put32(&mut bytes, 12, 2);
    put32(&mut bytes, 16, 2);
    put32(&mut bytes, 20, 96);
    put32(&mut bytes, 32, 0x19);
    put32(&mut bytes, 36, 72);
    bytes[40..46].copy_from_slice(b"__TEXT");
    put64(&mut bytes, 56, 0x100000000);
    put64(&mut bytes, 64, 0x1000);
    put64(&mut bytes, 80, 0x210);
    put32(&mut bytes, 88, 7);
    put32(&mut bytes, 92, 5);
    put32(&mut bytes, 104, 0x80000028);
    put32(&mut bytes, 108, 24);
    put64(&mut bytes, 112, 0x200);
    bytes[0x200..0x20c].copy_from_slice(&[2, 0, 0, 0x14, 0x1f, 0x20, 3, 0xd5, 0xc0, 3, 0x5f, 0xd6]);
    bytes
}

fn editor(bytes: Vec<u8>) -> Editor<MemorySource> {
    Editor::new(Document::new(MemorySource::new(bytes)), false)
}

fn raw(bytes: Vec<u8>, mode: DecodeMode) -> Editor<MemorySource> {
    let mut editor = editor(bytes);
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
    editor
}

/// The destinations that HIEW 8.63 shows for a raw file of 128 KiB.
#[test]
fn sixteen_bit_branches_stay_in_their_64_kib_of_a_flat_file() {
    let rows: [(u64, &[u8], u64); 11] = [
        (0x1f000, &[0xe9, 0x10, 0x00], 0x1f013),
        (0x1f003, &[0x75, 0x10], 0x1f015),
        (0x1f005, &[0xe8, 0x00, 0x10], 0x10008),
        (0x1f008, &[0xe8, 0x00, 0x30], 0x1200b),
        (0x1f00b, &[0xe2, 0xf0], 0x1effd),
        (0x1f00d, &[0x66, 0xe9, 0x10, 0, 0, 0], 0x1f023),
        (0x1f013, &[0xe9, 0x00, 0x80], 0x17016),
        // Beside the border an 8-bit displacement leaves the 64 KiB.
        (0xfffa, &[0xe9, 0x10, 0x00], 0x0000d),
        (0xfffd, &[0xeb, 0x10], 0x1000f),
        (0xffff, &[0x74, 0x05], 0x10006),
        (0x10001, &[0xe8, 0xf0, 0xff], 0x1fff4),
    ];
    let mut image = vec![0x90; 0x20000];
    for (offset, bytes, _) in rows {
        image[offset as usize..][..bytes.len()].copy_from_slice(bytes);
    }
    let mut editor = raw(image, DecodeMode::X86_16);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    for (offset, bytes, destination) in rows {
        editor
            .dispatch(Command::Goto(FileOffset::new(offset)))
            .unwrap();
        let row = editor.code_rows(1).unwrap().remove(0);
        assert_eq!(row.instruction.bytes(), bytes);
        let target = row.instruction.direct_branch.unwrap().address;
        assert_eq!(target.get(), destination, "{offset:X}");
        assert!(
            row.instruction.text.ends_with(&format!("{destination:x}")),
            "{}",
            row.instruction.text
        );
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor().get(), destination);

        // F6 finds the branch from its destination.
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            complete_reference_search(&mut editor, 4096),
            SearchProgress::Found(FileOffset::new(offset)),
            "{destination:X}"
        );
    }

    // The assembler takes the destination that the row shows. It does not write
    // the prefix 66, because the 16-bit form gets there too.
    editor.dispatch(Command::BeginEdit).unwrap();
    for (offset, bytes, _) in rows.into_iter().filter(|(_, bytes, _)| bytes[0] != 0x66) {
        editor
            .dispatch(Command::Goto(FileOffset::new(offset)))
            .unwrap();
        let text = editor.assembly_site().unwrap().1.text.as_str().to_owned();
        let encodings = editor.assemble_at_cursor(&text).unwrap();
        assert!(
            encodings.iter().any(|encoding| encoding == bytes),
            "{text}: {encodings:02X?}"
        );
    }
}

#[test]
fn identical_pe_and_arm64_macho_workflows_are_independent_of_host_cpu() {
    for (bytes, mode, entry, destination) in [
        (pe32(), DecodeMode::X86_32, 0x401000, 0x206),
        (arm64_macho(), DecodeMode::Aarch64, 0x100000200, 0x208),
    ] {
        let mut editor = editor(bytes);
        editor.refresh_analysis();
        assert_eq!(editor.decode_context().mode, Some(mode));
        assert!(!editor.decode_context().overridden);
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor().get(), 0x200);
        let rows = editor.code_rows(4).unwrap();
        assert_eq!(rows[0].instruction.address.get(), entry);
        assert_eq!(rows[0].instruction.status, DecodeStatus::Decoded);
        assert_eq!(rows[0].branch_number, Some(1));
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor().get(), destination);
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor().get(), 0x200);
        assert!(!editor.decode_context().overridden);
    }
}

#[test]
fn aarch64_macho_branch_does_not_follow_into_a_partial_zero_fill_word() {
    let mut bytes = arm64_macho();
    put64(&mut bytes, 80, 0x209);
    let mut editor = editor(bytes);
    editor.dispatch(Command::GotoEntry).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let entry = editor.cursor();
    let row = &editor.code_rows(1).unwrap()[0];
    assert_eq!(row.branch_target().unwrap().address.get(), 0x100000208);
    let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
    assert!(error.to_string().contains("zero-fill"), "{error}");
    assert_eq!(editor.cursor(), entry);
    assert!(editor.dispatch(Command::ReturnBranch).is_err());
}

fn complete_reference_search(editor: &mut Editor<MemorySource>, budget: usize) -> SearchProgress {
    for _ in 0..editor.document().len().max(1) {
        match editor.step_search(budget).unwrap().unwrap() {
            SearchProgress::Pending { .. } => {}
            result => return result,
        }
    }
    panic!("reference search did not advance");
}

#[test]
fn aarch64_compare_branches_share_navigation_and_reference_targets() {
    // LLVM MC: CBGT W3, #63, #12; reserved condition; CBHNE W3, WZR, #4; RET.
    let code = [0x751f_8063u32, 0x7480_0040, 0x74ff_c023, 0xd65f_03c0];
    let mut editor = raw(
        code.into_iter().flat_map(u32::to_le_bytes).collect(),
        DecodeMode::Aarch64,
    );
    let start = FileOffset::new(0);
    let target = FileOffset::new(12);
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let rows = editor.code_rows(4).unwrap();
    assert_eq!(rows[0].branch_number, Some(1));
    assert_eq!(rows[1].instruction.status, DecodeStatus::InvalidEncoding);
    assert_eq!(rows[1].branch_number, None);
    assert_eq!(rows[2].branch_number, Some(1));
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), target);
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), start);

    editor.dispatch(Command::Goto(target)).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    for (index, source) in [(0, start), (2, FileOffset::new(8))] {
        assert_eq!(
            complete_reference_search(&mut editor, 1),
            SearchProgress::Found(source)
        );
        let hit = editor.reference_hit().unwrap();
        assert_eq!(hit.destination.get(), 0x100c);
        assert_eq!(hit.bytes(), &code[index].to_le_bytes());
        editor.dispatch(Command::NextReference).unwrap();
    }
    assert_eq!(
        complete_reference_search(&mut editor, 1),
        SearchProgress::NotFound
    );
}

#[test]
fn cpu_catalog_changes_retire_references_and_redecode_edited_bytes() {
    use crate::instructions::CpuProfile;
    let data = vec![0xdf, 0xc3, 0xeb, 0x00, 0xc3];
    let mut editor = raw(data.clone(), DecodeMode::X86_32).with_hiew_x86_decode();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .dispatch(Command::SetCpuProfile(Some(CpuProfile::X86Strict)))
        .unwrap();
    let rows = editor.code_rows(3).unwrap();
    assert_eq!(rows[0].instruction.status, DecodeStatus::Unknown);
    assert_eq!(rows[0].instruction.bytes(), &data[..2]);
    assert_eq!(rows[0].branch_number, None);
    assert_eq!(rows[1].offset.get(), 2);
    assert_eq!(rows[1].branch_number, Some(1));
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor().get(), 4);
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        editor.scan_search(64).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(2)))
    );
    editor
        .dispatch(Command::SetCpuProfile(Some(CpuProfile::IntelX87)))
        .unwrap();
    assert!(editor.accept_search_result().is_err());
    assert_eq!(editor.cursor().get(), 4);
    editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
    let original = editor.code_rows(1).unwrap().remove(0).instruction;
    assert_eq!(original.display_text(), "ffreep st(3) ; Intel free + pop");
    assert_eq!(original.text, "ffreep st(3)");
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0), &[0xdd])
        .unwrap();
    let changed = editor.code_rows(1).unwrap().remove(0).instruction;
    assert_eq!(changed.bytes(), &[0xdd, 0xc3]);
    assert!(changed.cpu_note.is_none());
    assert!(editor.is_editing() && editor.document().is_dirty());
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(editor.code_rows(1).unwrap()[0].instruction, original);
    assert!(!editor.document().is_dirty());
    editor.dispatch(Command::SetCpuProfile(None)).unwrap();
    assert!(
        editor.code_rows(1).unwrap()[0]
            .instruction
            .cpu_note
            .is_none()
    );
}

#[test]
fn amd_profiles_retire_searches_and_follow_edited_fcmov_bytes() {
    use crate::instructions::CpuProfile;
    let data = vec![0xda, 0xc1, 0xeb, 0x00, 0xc3];
    let mut editor = raw(data.clone(), DecodeMode::X86_32).with_hiew_x86_decode();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .dispatch(Command::SetCpuProfile(Some(CpuProfile::AmdX87)))
        .unwrap();
    assert!(
        editor.code_rows(1).unwrap()[0]
            .instruction
            .cpu_note
            .is_none()
    );
    editor.dispatch(Command::Goto(FileOffset::new(4))).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        editor.scan_search(64).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(2)))
    );
    editor
        .dispatch(Command::SetCpuProfile(Some(CpuProfile::AMD_PICKER)))
        .unwrap();
    assert!(editor.accept_search_result().is_err());
    assert_eq!(editor.cursor().get(), 4);
    editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
    let rows = editor.code_rows(2).unwrap();
    let original = rows[0].instruction.clone();
    assert_eq!(original.cpu_note.unwrap().entry, "AMD-1049");
    assert!(original.display_text().ends_with(" ; FCOMI/FCMOV risk"));
    assert_eq!((rows[1].offset.get(), rows[1].branch_number), (2, Some(1)));
    editor.dispatch(Command::BeginEdit).unwrap();
    // FCMOVB becomes FCOMI with the same length and loses the note.
    editor
        .document_mut()
        .overwrite(FileOffset::new(0), &[0xdb, 0xf1])
        .unwrap();
    let changed = editor.code_rows(1).unwrap().remove(0).instruction;
    assert_eq!(changed.bytes(), &[0xdb, 0xf1]);
    assert!(changed.cpu_note.is_none());
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(editor.code_rows(1).unwrap()[0].instruction, original);
    assert!(!editor.document().is_dirty());
    editor
        .dispatch(Command::SetCpuProfile(Some("amd-830f10".parse().unwrap())))
        .unwrap();
    assert!(
        editor.code_rows(1).unwrap()[0]
            .instruction
            .cpu_note
            .is_none()
    );
    let mut bytes = vec![0; data.len()];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    assert_eq!(bytes, data);
}

#[test]
fn hiew_16_branch_navigation_and_aligned_search_share_instruction_boundaries() {
    // HIEW sees C5, F8, then JA at byte 2. The portable decoder reads
    // C5F877 as one VEX instruction and skips the overlapping branch.
    let data = vec![0xc5, 0xf8, 0x77, 1, 0x90, 0xc3];
    let target = FileOffset::new(5);
    let mut portable = raw(data.clone(), DecodeMode::X86_16);
    portable.dispatch(Command::Goto(target)).unwrap();
    portable.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        complete_reference_search(&mut portable, 1),
        SearchProgress::NotFound
    );

    let mut hiew = raw(data, DecodeMode::X86_16).with_hiew_x86_decode();
    hiew.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let rows = hiew.code_viewport(FileOffset::new(0), 5).unwrap();
    assert_eq!(rows[0].instruction.bytes(), &[0xc5]);
    assert_eq!(rows[0].instruction.status, DecodeStatus::InvalidEncoding);
    assert_eq!(rows[2].offset, FileOffset::new(2));
    assert_eq!(rows[2].branch_number, Some(1));
    hiew.dispatch(Command::MoveCode(1)).unwrap();
    assert_eq!(hiew.cursor(), FileOffset::new(1));
    hiew.dispatch(Command::MoveCode(1)).unwrap();
    assert_eq!(hiew.cursor(), FileOffset::new(2));
    hiew.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(hiew.cursor(), target);
    hiew.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        complete_reference_search(&mut hiew, 1),
        SearchProgress::Found(FileOffset::new(2))
    );
    assert!(!hiew.document().is_dirty());
}

#[test]
fn a_ready_reference_hit_is_not_published_after_changing_decode_profile() {
    for restore_profile in [false, true] {
        let mut editor = editor(vec![0x90, 0xeb, 0xfd, 0xcc]);
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            editor.scan_search(64).unwrap(),
            Some(SearchProgress::Found(FileOffset::new(1)))
        );
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert_eq!(editor.mode(), ViewMode::Hex);
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)))
            .unwrap();
        if restore_profile {
            editor.dispatch(Command::SetDecodeMode(None)).unwrap();
        }
        assert!(matches!(
            editor.accept_search_result(),
            Err(Error::Analysis(_))
        ));
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert_eq!(editor.mode(), ViewMode::Hex);
        assert!(!editor.is_searching());
        assert_eq!(
            editor.dispatch(Command::ReturnNavigation).unwrap(),
            Effect::None
        );
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            complete_reference_search(&mut editor, 64),
            SearchProgress::Found(FileOffset::new(1))
        );
    }
}

#[test]
fn replacing_a_document_at_the_same_generation_retires_f6_results() {
    let target = FileOffset::new(0x206);
    let old_source = FileOffset::new(0x200);
    let new_source = FileOffset::new(0x202);
    let mut replacement = pe32();
    put32(&mut replacement, 0x98 + 28, 0x500000);
    replacement[0x200..0x204].copy_from_slice(&[0x90, 0x90, 0xeb, 2]);

    for (budget, publish) in [(1, false), (4096, false), (4096, true)] {
        let mut editor = editor(pe32());
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(target)).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        let mut status = editor.scan_search(budget).unwrap().unwrap();
        if budget == 1 {
            assert!(matches!(status, SearchProgress::Pending { .. }));
        } else {
            for _ in 0..4 {
                if !matches!(status, SearchProgress::Pending { .. }) {
                    break;
                }
                status = editor.scan_search(budget).unwrap().unwrap();
            }
            assert_eq!(status, SearchProgress::Found(old_source));
        }
        if publish {
            assert_eq!(editor.accept_search_result().unwrap(), Some(status));
            assert_eq!(editor.reference_hit().unwrap().source.offset, old_source);
        }
        let cursor = editor.cursor();
        let history = editor.navigation_order();
        *editor.document_mut() = Document::new(MemorySource::new(replacement.clone()));
        assert_eq!(editor.document().generation(), 0);
        assert!(editor.executable().is_none());
        assert!(editor.reference_scan_position().is_none());

        match status {
            SearchProgress::Pending { .. } => assert!(editor.scan_search(4096).is_err()),
            SearchProgress::Found(_) if publish => {
                assert!(editor.reference_hit().is_none());
                assert!(editor.dispatch(Command::NextReference).is_err());
            }
            SearchProgress::Found(_) => assert!(editor.accept_search_result().is_err()),
            unexpected => panic!("unexpected search state: {unexpected:?}"),
        }
        assert_eq!(editor.cursor(), cursor);
        assert_eq!(editor.navigation_order(), history);
        assert!(editor.reference_hit().is_none());

        editor.dispatch(Command::Goto(target)).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            complete_reference_search(&mut editor, 4096),
            SearchProgress::Found(new_source),
        );
        let hit = editor.reference_hit().unwrap();
        assert_eq!(hit.destination.get(), 0x501006);
        assert_eq!(hit.bytes(), &[0xeb, 2]);
    }
}

#[test]
fn canceling_a_reference_scan_does_not_publish_or_advance_its_resume_point() {
    let mut bytes = vec![0x90; 16];
    bytes[4..6].copy_from_slice(&[0xeb, 0xfa]); // EB -6 from address 6 to 0.
    bytes[8..10].copy_from_slice(&[0xeb, 0xf6]); // EB -10 from address 10 to 0.
    let mut editor = editor(bytes);
    editor.dispatch(Command::FindReferences).unwrap();
    assert!(matches!(
        editor.scan_search(1).unwrap(),
        Some(SearchProgress::Pending { .. })
    ));
    editor.cancel_search();
    assert_eq!(editor.accept_search_result().unwrap(), None);
    assert_eq!(editor.cursor(), FileOffset::new(0));
    assert_eq!(editor.mode(), ViewMode::Hex);
    assert!(editor.reference_hit().is_none());
    assert_eq!(
        editor.dispatch(Command::ReturnNavigation).unwrap(),
        Effect::None
    );

    editor.dispatch(Command::FindReferences).unwrap();
    let first = FileOffset::new(4);
    let second = FileOffset::new(8);
    assert_eq!(
        complete_reference_search(&mut editor, 1),
        SearchProgress::Found(first)
    );
    editor.dispatch(Command::NextReference).unwrap();
    assert_eq!(
        editor.scan_search(64).unwrap(),
        Some(SearchProgress::Found(second))
    );
    editor.cancel_search();
    assert_eq!(editor.accept_search_result().unwrap(), None);
    assert_eq!(editor.cursor(), first);
    assert_eq!(editor.reference_hit().unwrap().source.offset, first);
    editor.dispatch(Command::NextReference).unwrap();
    assert_eq!(
        complete_reference_search(&mut editor, 1),
        SearchProgress::Found(second)
    );
}

#[test]
fn raw_reference_search_follows_instructions_and_preserves_return_history() {
    let mut bytes = vec![0xcc; 0x80];
    bytes[..2].copy_from_slice(&[0xeb, 0x3e]);
    bytes[8..13].copy_from_slice(&[0xe8, 0x33, 0, 0, 0]);
    bytes[0x10..0x15].copy_from_slice(&[0xa1, 0x40, 0, 0, 0]);
    bytes[0x50..0x52].copy_from_slice(&[0xeb, 0xee]);
    // A branch encoding inside MOV's immediate, visible only in bytewise scanning.
    bytes[0x70..0x75].copy_from_slice(&[0xb8, 0xeb, 0xcd, 0, 0]);
    let mut editor = editor(bytes);
    editor
        .dispatch(Command::Goto(FileOffset::new(0x40)))
        .unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    for expected in [0, 8, 0x50] {
        let result = complete_reference_search(&mut editor, 1);
        assert_eq!(result, SearchProgress::Found(FileOffset::new(expected)));
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(editor.cursor().get(), expected);
        editor.dispatch(Command::NextReference).unwrap();
    }
    assert_eq!(
        complete_reference_search(&mut editor, 1),
        SearchProgress::NotFound
    );
    assert_eq!(editor.cursor().get(), 0x50);
    for expected in [0x50, 8, 0, 0x50] {
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor().get(), expected);
    }
    editor
        .dispatch(Command::Goto(FileOffset::new(0x40)))
        .unwrap();
    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    for expected in [0, 8, 0x50, 0x71] {
        assert_eq!(
            complete_reference_search(&mut editor, 1),
            SearchProgress::Found(FileOffset::new(expected))
        );
        editor.dispatch(Command::NextReference).unwrap();
    }
    assert_eq!(
        complete_reference_search(&mut editor, 1),
        SearchProgress::NotFound
    );
    assert!(!editor.document().is_dirty());
}

#[test]
fn hiew_wide_aligned_scan_finds_the_branch_after_invalid_vex_l() {
    for mode in [DecodeMode::X86_32, DecodeMode::X86_64] {
        // The portable VPXOR consumes EB as ModR/M. HIEW rejects its
        // 256-bit form and sees a short jump beginning with EB.
        let data = vec![0xc5, 0xed, 0xef, 0xeb, 1, 0x90, 0xc3];
        let target = FileOffset::new(6);
        let mut portable = raw(data.clone(), mode);
        portable.dispatch(Command::Goto(target)).unwrap();
        portable.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            complete_reference_search(&mut portable, 1),
            SearchProgress::NotFound
        );

        let mut hiew = raw(data, mode).with_hiew_x86_decode();
        hiew.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let rows = hiew.code_viewport(FileOffset::new(0), 5).unwrap();
        assert_eq!(rows[0].instruction.text, "#UD(vex.L)");
        assert_eq!(rows[1].offset, FileOffset::new(3));
        assert_eq!(rows[1].branch_number, Some(1));
        hiew.dispatch(Command::MoveCode(1)).unwrap();
        assert_eq!(hiew.cursor(), FileOffset::new(3));
        hiew.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(hiew.cursor(), target);
        hiew.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            complete_reference_search(&mut hiew, 1),
            SearchProgress::Found(FileOffset::new(3)),
        );
        assert!(!hiew.document().is_dirty());
    }
}

#[test]
fn hiew_fma3_prefix_rejection_leaves_modrm_available_to_aligned_reference_scan() {
    for mode in [DecodeMode::X86_32, DecodeMode::X86_64] {
        let rejected = [0xc4, 0xe2, 0x68, 0x98];
        let data = [rejected.as_slice(), &[0xeb, 2, 0x90, 0x90, 0xc3]].concat();
        let mut hiew = raw(data, mode).with_hiew_x86_decode();
        hiew.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let rows = hiew.code_viewport(FileOffset::new(0), 2).unwrap();
        assert_eq!(rows[0].instruction.bytes(), rejected);
        assert_eq!(rows[0].instruction.text, "#UD");
        assert!(rows[0].branch_target().is_none());
        assert_eq!(rows[1].offset, FileOffset::new(4));
        assert_eq!(rows[1].branch_number, Some(1));

        hiew.dispatch(Command::Goto(FileOffset::new(8))).unwrap();
        hiew.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            complete_reference_search(&mut hiew, 1),
            SearchProgress::Found(FileOffset::new(4))
        );
        assert!(!hiew.document().is_dirty());
    }
}

#[test]
fn hiew_avx_lane_rejection_resumes_aligned_references_after_the_opcode() {
    // The Windows fixture independently observes the original stopping before EB.
    let rejected = [0xc4, 0xe3, 0x69, 0x06];
    for mode in [DecodeMode::X86_32, DecodeMode::X86_64] {
        let data = [rejected.as_slice(), &[0xeb, 2, 0x90, 0x90, 0xc3]].concat();
        let mut hiew = raw(data, mode).with_hiew_x86_decode();
        hiew.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let rows = hiew.code_viewport(FileOffset::new(0), 2).unwrap();
        assert_eq!(rows[0].instruction.bytes(), rejected);
        assert_eq!(rows[0].instruction.text, "#UD(vex.L)");
        assert!(rows[0].branch_target().is_none());
        assert_eq!(rows[1].offset, FileOffset::new(4));
        assert_eq!(rows[1].branch_number, Some(1));
        hiew.dispatch(Command::Goto(FileOffset::new(8))).unwrap();
        hiew.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            complete_reference_search(&mut hiew, 1),
            SearchProgress::Found(FileOffset::new(4))
        );
        assert!(!hiew.document().is_dirty());
    }
}

#[test]
fn hiew_avx_move_alignment_reaches_following_reference() {
    for mode in [DecodeMode::X86_32, DecodeMode::X86_64] {
        for (first, text, status) in [
            (
                [0xc4, 0xe1, 0x7d, 0x6e],
                "#UD(vex.L)",
                DecodeStatus::InvalidEncoding,
            ),
            ([0xc5, 0xf9, 0x50, 0x8d], "vmovmskpd", DecodeStatus::Decoded),
        ] {
            let data = [first.as_slice(), &[0xeb, 2, 0x90, 0x90, 0xc3]].concat();
            let mut hiew = raw(data, mode).with_hiew_x86_decode();
            hiew.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            let rows = hiew.code_viewport(FileOffset::new(0), 2).unwrap();
            assert_eq!(rows[0].instruction.bytes(), first);
            assert_eq!(rows[0].instruction.status, status);
            assert!(rows[0].instruction.text.starts_with(text));
            assert_eq!(rows[0].instruction.address_operand, None);
            assert_eq!(rows[0].instruction.x86_displacement_bytes, 0);
            assert!(rows[0].branch_target().is_none());
            assert_eq!(rows[1].offset, FileOffset::new(4));
            assert_eq!(rows[1].branch_number, Some(1));

            hiew.dispatch(Command::Goto(FileOffset::new(8))).unwrap();
            hiew.dispatch(Command::FindReferences).unwrap();
            assert_eq!(
                complete_reference_search(&mut hiew, 1),
                SearchProgress::Found(FileOffset::new(4))
            );
            assert!(!hiew.document().is_dirty());
        }
    }
}

#[test]
fn hiew_avx_arithmetic_rejection_continues_f6_after_the_opcode() {
    for mode in [DecodeMode::X86_32, DecodeMode::X86_64] {
        let first = [0xc4, 0xe2, 0x6d, 0xdc];
        let data = [first.as_slice(), &[0xeb, 2, 0x90, 0x90, 0xc3]].concat();
        let mut hiew = raw(data, mode).with_hiew_x86_decode();
        hiew.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let rows = hiew.code_viewport(FileOffset::new(0), 2).unwrap();
        assert_eq!(rows[0].instruction.bytes(), first);
        assert_eq!(rows[0].instruction.text, "#UD(vex.L)");
        assert!(rows[0].branch_target().is_none());
        assert_eq!(rows[0].instruction.address_operand, None);
        assert_eq!(rows[1].offset, FileOffset::new(4));
        assert_eq!(rows[1].branch_number, Some(1));

        hiew.dispatch(Command::Goto(FileOffset::new(8))).unwrap();
        hiew.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            complete_reference_search(&mut hiew, 1),
            SearchProgress::Found(FileOffset::new(4))
        );
        assert!(!hiew.document().is_dirty());
    }
}

#[test]
fn hiew_compatibility_boundaries_preserve_the_following_reference() {
    for mode in [DecodeMode::X86_32, DecodeMode::X86_64] {
        for (first, display) in [
            (&[0x0f, 0xc5, 0x4c, 0xb3][..], "pextrw"),
            (&[0xc4, 0xe1, 0x79, 0xc5, 0x4c, 0xb3][..], "vpextrw"),
            (&[0xc4, 0xe3, 0x7d, 0x14][..], "#UD(vex.L)"),
            (&[0x0f, 0x3a, 0x60][..], "#UD"),
            (&[0xc4, 0xe3, 0x75, 0x60][..], "#UD(vex.vvvv)"),
            (&[0xc4, 0xe2, 0x73, 0xf7][..], "#UD"),
            (&[0xf2, 0x0f, 0xbd][..], "#UD"),
            (&[0x0f, 0xb8][..], "#UD"),
        ] {
            let data = [first, &[0xeb, 2, 0x90, 0x90, 0xc3]].concat();
            let mut hiew = raw(data, mode).with_hiew_x86_decode();
            hiew.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            let rows = hiew.code_viewport(FileOffset::new(0), 2).unwrap();
            let start = FileOffset::new(first.len() as u64);
            assert_eq!(rows[0].instruction.bytes(), first);
            assert!(rows[0].instruction.text.starts_with(display));
            assert_eq!(rows[0].instruction.address_operand, None);
            assert!(rows[0].branch_target().is_none());
            assert_eq!(rows[1].offset, start);
            assert_eq!(rows[1].branch_number, Some(1));

            hiew.dispatch(Command::Goto(FileOffset::new(start.get() + 4)))
                .unwrap();
            hiew.dispatch(Command::FindReferences).unwrap();
            assert_eq!(
                complete_reference_search(&mut hiew, 1),
                SearchProgress::Found(start)
            );
            assert!(!hiew.document().is_dirty());
        }
    }
}

#[test]
fn mapped_reference_search_matches_virtual_operands_and_rejects_stale_continuation() {
    let mut bytes = pe32();
    let optional = 0x98;
    let section = optional + 224;
    bytes.copy_within(section..section + 40, section + 16);
    bytes[section..section + 16].fill(0);
    put16(&mut bytes, 0x84, 0x8664);
    put16(&mut bytes, 0x94, 240);
    put16(&mut bytes, optional, 0x20b);
    put64(&mut bytes, optional + 24, 0x1_4000_0000);
    bytes[0x200..].fill(0xcc);
    bytes[0x200..0x205].copy_from_slice(&[0xe8, 0x3b, 0, 0, 0]);
    bytes[0x210..0x217].copy_from_slice(&[0x48, 0x8b, 0x05, 0x29, 0, 0, 0]);
    bytes[0x220..0x222].copy_from_slice(&[0x48, 0xb8]);
    put64(&mut bytes, 0x222, 0x1_4000_1040);
    let mut editor = editor(bytes);
    editor
        .dispatch(Command::Goto(FileOffset::new(0x240)))
        .unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(editor.cursor().get(), 0x240);
    assert!(matches!(
        editor.step_search(3).unwrap(),
        Some(SearchProgress::Pending { .. })
    ));
    editor.cancel_search();
    assert_eq!(editor.mode(), ViewMode::Hex);
    assert_eq!(editor.cursor().get(), 0x240);
    assert!(!editor.is_searching());
    editor.dispatch(Command::FindReferences).unwrap();
    for (expected, kind, len) in [
        (0x200, ReferenceKind::Branch, 5),
        (0x210, ReferenceKind::PcRelative, 7),
        (0x220, ReferenceKind::AddressLiteral, 10),
    ] {
        assert_eq!(
            complete_reference_search(&mut editor, 3),
            SearchProgress::Found(FileOffset::new(expected)),
        );
        let hit = editor.reference_hit().unwrap();
        assert_eq!(hit.kind, kind);
        assert_eq!(hit.bytes().len(), len);
        assert_eq!(hit.destination.get(), 0x1_4000_1040);
        editor.dispatch(Command::NextReference).unwrap();
    }
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x220), &[0xcc])
        .unwrap();
    assert!(editor.step_search(3).is_err());
    assert!(editor.dispatch(Command::NextReference).is_err());
    assert_eq!(editor.cursor().get(), 0x220);
}

#[test]
fn modes_share_cursor_and_pending_bytes() {
    let mut editor = raw(vec![0x90, 0xc3], DecodeMode::X86_64);
    editor.dispatch(Command::Goto(FileOffset::new(1))).unwrap();
    for mode in [ViewMode::Code, ViewMode::Text, ViewMode::Hex] {
        editor.dispatch(Command::CycleMode).unwrap();
        assert_eq!(editor.mode(), mode);
        assert_eq!(editor.cursor().get(), 1);
    }
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(0xcc)).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    assert_eq!(editor.code_rows(1).unwrap()[0].instruction.bytes(), &[0xcc]);
    editor.dispatch(Command::DiscardEdit).unwrap();
    assert_eq!(editor.code_rows(1).unwrap()[0].instruction.bytes(), &[0xc3]);
}

#[test]
fn ordinary_raw_decodes_as_x86_and_forced_raw_preserves_explicit_context() {
    let mut editor = editor(vec![0x90; 8]);
    assert_eq!(editor.code_rows(2).unwrap().len(), 2);
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_32));
    // Without addresses a dotted number is an offset, as in HIEW 8.63.
    editor.goto_expression(".1").unwrap();
    assert_eq!(editor.cursor().get(), 1);
    assert!(editor.goto_expression(".8").is_err());
    editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
    editor.dispatch(Command::SetRaw(true)).unwrap();
    assert!(editor.code_rows(2).is_err());
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
        .unwrap();
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
        .unwrap();
    editor.goto_expression(".1003").unwrap();
    assert_eq!(editor.cursor().get(), 3);
    let rows = editor.code_rows(2).unwrap();
    assert_eq!(rows[0].instruction.address.get(), 0x1003);
    assert!(rows[0].mapped);
    assert!(editor.decode_context().raw && editor.decode_context().overridden);
    editor
        .dispatch(Command::SetEndian(Some(Endian::Big)))
        .unwrap();
    assert_eq!(
        editor.code_rows(1).unwrap()[0].instruction.status,
        DecodeStatus::Unsupported
    );
}

#[test]
fn dotted_goto_and_unmapped_failure_preserve_the_cursor() {
    let mut editor = editor(pe32());
    editor.goto_expression(".401006").unwrap();
    assert_eq!(editor.cursor().get(), 0x206);
    editor.goto_expression(".4198402t").unwrap();
    assert_eq!(editor.cursor().get(), 0x202);
    for input in [".401200", ".FFFFFFFFFFFFFFFF", ".+1", ".", ".1.2"] {
        let original = editor.cursor();
        assert!(editor.goto_expression(input).is_err(), "accepted {input}");
        assert_eq!(editor.cursor(), original);
    }
    assert_eq!(
        parse_virtual_address(".FFFFFFFFFFFFFFFF").unwrap().get(),
        u64::MAX
    );
}

#[test]
fn calculator_reads_virtual_and_file_positions_from_current_metadata() {
    let mut editor = editor(pe32());
    editor
        .dispatch(Command::Goto(FileOffset::new(0x200)))
        .unwrap();
    assert_eq!(editor.calculate("@o", 0).unwrap(), 0x401000);
    assert_eq!(editor.calculate("@O", 0).unwrap(), 0x200);
    editor
        .document_mut()
        .overwrite(FileOffset::new(0xB4), &0x500000u32.to_le_bytes())
        .unwrap();
    assert_eq!(editor.calculate("@o", 0).unwrap(), 0x501000);
    assert_eq!(editor.cursor().get(), 0x200);
}

#[test]
fn edited_header_mapping_is_invalidated_for_undo_discard_and_save() {
    let mut editor = editor(pe32());
    editor.refresh_analysis();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0xb4), &0x500000u32.to_le_bytes())
        .unwrap();
    assert!(
        editor.executable().is_none(),
        "stale metadata escaped its generation"
    );
    assert!(editor.goto_expression(".401000").is_err());
    editor.goto_expression(".501000").unwrap();
    assert_eq!(editor.cursor().get(), 0x200);
    editor.dispatch(Command::Undo).unwrap();
    editor.goto_expression(".401000").unwrap();
    editor.dispatch(Command::Redo).unwrap();
    editor.goto_expression(".501000").unwrap();
    editor.dispatch(Command::DiscardEdit).unwrap();
    editor.goto_expression(".401000").unwrap();
    let mut saved = pe32();
    put32(&mut saved, 0xb4, 0x600000);
    editor.complete_save(MemorySource::new(saved));
    assert!(editor.executable().is_none());
    editor.goto_expression(".601000").unwrap();
    assert!(editor.goto_expression(".401000").is_err());
}

#[test]
fn branch_targets_are_redecoded_after_pending_edits_and_undo() {
    let mut editor = editor(pe32());
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(
        editor.code_rows(1).unwrap()[0]
            .instruction
            .direct_branch
            .unwrap()
            .address
            .get(),
        0x401006
    );
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x201), &[2])
        .unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor().get(), 0x204);
    editor.dispatch(Command::ReturnBranch).unwrap();
    editor.dispatch(Command::Undo).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor().get(), 0x206);
}

fn pe32_operand_navigation() -> Vec<u8> {
    let mut bytes = pe32();
    bytes[0x200..0x210].copy_from_slice(&[
        0xa1, 0x11, 0x10, 0x40, 0, // mov eax, [0x401011]
        0xb8, 0x14, 0x10, 0x40, 0, // mov eax, 0x401014
        0xff, 0x15, 0x20, 0x10, 0x40, 0, // call dword ptr [0x401020]
    ]);
    put32(&mut bytes, 0x220, 0x401030);
    bytes
}

#[test]
fn mapped_operands_follow_data_and_checked_pointer_contents_separately() {
    use crate::instructions::AddressOperand;

    let mut editor = editor(pe32_operand_navigation());
    editor
        .dispatch(Command::Goto(FileOffset::new(0x205)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let rows = editor.code_viewport(FileOffset::new(0x200), 3).unwrap();
    assert_eq!(rows[0].branch_number, Some(1));
    assert_eq!(
        rows[0].operand,
        Some(AddressOperand::Memory(VirtualAddress::new(0x401011)))
    );
    assert_eq!(
        rows[1].operand,
        Some(AddressOperand::Literal(VirtualAddress::new(0x401014)))
    );
    assert_eq!(
        rows[2].operand,
        Some(AddressOperand::Indirect {
            slot: VirtualAddress::new(0x401020),
            width: 4,
        })
    );
    assert_eq!(rows[2].indirect_target, Some(VirtualAddress::new(0x401030)));

    let display = editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(display, Effect::PositionViewport(FileOffset::new(0x211)));
    assert_eq!(editor.mode(), ViewMode::Hex);
    assert_eq!(editor.cursor(), FileOffset::new(0x211));
    assert!(editor.has_data_operand_return());
    let display = editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(display, Effect::PositionViewport(FileOffset::new(0x200)));
    assert_eq!(editor.mode(), ViewMode::Code);
    assert_eq!(editor.cursor(), FileOffset::new(0x205));
    assert!(!editor.has_data_operand_return());

    editor.code_viewport(FileOffset::new(0x200), 3).unwrap();
    editor.dispatch(Command::OpenBranchSlot(3)).unwrap();
    assert_eq!(editor.mode(), ViewMode::Hex);
    assert_eq!(editor.cursor(), FileOffset::new(0x220));
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0x205));

    editor.code_viewport(FileOffset::new(0x200), 3).unwrap();
    editor.dispatch(Command::FollowBranch(3)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0x230));
    assert_eq!(editor.mode(), ViewMode::Code);
    assert!(!editor.has_data_operand_return());
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0x205));
    let original = pe32_operand_navigation();
    let mut unchanged = vec![0; original.len()];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut unchanged)
        .unwrap();
    assert_eq!(unchanged, original);
    assert!(!editor.document().is_dirty());

    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
        .unwrap();
    editor.dispatch(Command::SetRaw(true)).unwrap();
    let rows = editor.code_viewport(FileOffset::new(0x200), 3).unwrap();
    assert!(rows[0].instruction.address_operand.is_some());
    assert!(rows.iter().all(|row| row.operand.is_none()));
    assert!(rows.iter().all(|row| row.branch_number.is_none()));
}

#[test]
fn explicit_raw_x86_64_base_links_a_checked_indirect_slot_and_destination() {
    let base = 0x1_0000_0000;
    let mut bytes = vec![0x90; 0x28];
    bytes[4..10].copy_from_slice(&[0xff, 0x15, 6, 0, 0, 0]); // call [RIP + 6]
    put64(&mut bytes, 0x10, base + 0x20);
    bytes[0x20] = 0xc3;
    let mut editor = raw(bytes.clone(), DecodeMode::X86_64);
    let source = FileOffset::new(4);
    let slot = FileOffset::new(0x10);
    let target = FileOffset::new(0x20);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(source)).unwrap();
    assert!(editor.code_rows(1).unwrap()[0].branch_number.is_none());
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(base)))
        .unwrap();
    let origin = BookmarkViewport {
        top: FileOffset::new(2),
        column: 0,
    };
    editor.set_navigation_viewport(origin);
    let rows = editor.code_viewport(origin.top, 3).unwrap();
    let row = rows.iter().find(|row| row.offset == source).unwrap();
    assert_eq!(
        row.operand,
        Some(AddressOperand::Indirect {
            slot: VirtualAddress::new(base + 0x10),
            width: 8,
        })
    );
    assert_eq!(row.indirect_target, Some(VirtualAddress::new(base + 0x20)));
    assert_eq!(row.branch_number, Some(1));
    assert_eq!(
        editor.dispatch(Command::OpenBranchSlot(1)).unwrap(),
        Effect::PositionViewport(slot)
    );
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), source);
    assert_eq!(editor.mode(), ViewMode::Code);
    assert_eq!(
        editor.dispatch(Command::FollowBranch(1)).unwrap(),
        Effect::None
    );
    assert_eq!(editor.cursor(), target);
    assert_eq!(
        editor.dispatch(Command::ReturnBranch).unwrap(),
        Effect::RestoreNavigation(origin)
    );
    assert_eq!(editor.cursor(), source);
    assert_eq!(editor.decode_context().base.get(), base);
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_64));

    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(slot, &(base + bytes.len() as u64).to_le_bytes())
        .unwrap();
    editor.follow_unknown_destination(1);
    assert_eq!(editor.cursor(), source);
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(
        editor.dispatch(Command::FollowBranch(1)).unwrap(),
        Effect::None
    );
    assert_eq!(editor.cursor(), target);
    assert_eq!(editor.document().source().as_slice(), &bytes);
}

#[test]
fn explicit_raw_x86_32_base_links_near_pointers_with_both_operand_widths() {
    for (base, prefix, width) in [(0x401000_u32, &[][..], 4), (0x4000, &[0x66][..], 2)] {
        let mut bytes = vec![0x90; 0x28];
        bytes[..prefix.len()].copy_from_slice(prefix);
        let at = prefix.len();
        bytes[at..at + 2].copy_from_slice(&[0xff, 0x15]); // call [disp32]
        put32(&mut bytes, at + 2, base + 0x10);
        bytes[0x10..0x10 + width].copy_from_slice(&(base + 0x20).to_le_bytes()[..width]);
        let mut editor = raw(bytes, DecodeMode::X86_32);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        assert_eq!(editor.code_rows(1).unwrap()[0].branch_number, None);
        editor
            .dispatch(Command::SetRawBase(VirtualAddress::new(u64::from(base))))
            .unwrap();
        let row = &editor.code_rows(1).unwrap()[0];
        assert_eq!(row.branch_number, Some(1));
        assert_eq!(
            row.operand,
            Some(AddressOperand::Indirect {
                slot: VirtualAddress::new(u64::from(base + 0x10)),
                width,
            })
        );
        assert_eq!(
            row.indirect_target,
            Some(VirtualAddress::new(u64::from(base + 0x20)))
        );

        // The second key of the row opens the slot too.
        assert!(row.pointer_opens_address_cell());
        assert_eq!(row.pointer.map(|pointer| pointer.number), Some(2));
        for command in [
            Command::OpenBranchSlot(1),
            Command::OpenBranchSlot(2),
            Command::FollowBranch(2),
        ] {
            editor.dispatch(command).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(0x10), "{command:?}");
            assert_eq!(editor.mode(), ViewMode::Hex);
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(0));
            assert_eq!(editor.mode(), ViewMode::Code);
        }

        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x20));
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert_eq!(editor.decode_context().base.get(), u64::from(base));
    }
}

#[test]
fn explicit_raw_x86_32_indirect_slots_reject_address_wrap_and_segment_state() {
    let source = FileOffset::new(0);
    for (opcode, slot, problem) in [
        (&[0xff, 0x25][..], 0xffff_fffe_u32, "32-bit address space"),
        (
            &[0x64, 0xff, 0x25][..],
            0xffff_fff0,
            "register or segment state",
        ),
    ] {
        let mut bytes = vec![0x90; 0x28];
        bytes[..opcode.len()].copy_from_slice(opcode);
        put32(&mut bytes, opcode.len(), slot);
        put32(&mut bytes, 0x1e, 0xffff_fff0);
        let mut editor = raw(bytes, DecodeMode::X86_32);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::SetRawBase(VirtualAddress::new(0xffff_ffe0)))
            .unwrap();
        editor.code_rows(1).unwrap();
        let history = editor.navigation_order();
        for command in [Command::FollowBranch(1), Command::OpenBranchSlot(1)] {
            let error = editor.dispatch(command).unwrap_err().to_string();
            assert!(error.contains(problem), "{error}");
            assert_eq!(editor.cursor(), source);
            assert_eq!(editor.mode(), ViewMode::Code);
            assert_eq!(editor.navigation_order(), history);
        }
    }
}

#[test]
fn indirect_pointer_is_revalidated_after_edits_and_rejects_unbacked_targets() {
    let mut editor = editor(pe32_operand_navigation());
    editor
        .dispatch(Command::Goto(FileOffset::new(0x20a)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.code_rows(1).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x220), &0x1234_u32.to_le_bytes())
        .unwrap();
    editor.follow_unknown_destination(1);
    assert_eq!(editor.cursor(), FileOffset::new(0x20a));
    assert_eq!(editor.mode(), ViewMode::Code);
    assert!(editor.dispatch(Command::ReturnBranch).is_err());
    assert!(editor.document().is_dirty());
    editor.dispatch(Command::Undo).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0x230));
    assert!(!editor.document().is_dirty());
}

#[test]
fn indirect_pointer_slot_cannot_read_into_zero_fill() {
    let mut image = pe32_operand_navigation();
    let section = 0x98 + 0xe0;
    put32(&mut image, section + 8, 0x300);
    put32(&mut image, 0x20c, 0x4011fe);
    let mut editor = editor(image);
    editor
        .dispatch(Command::Goto(FileOffset::new(0x20a)))
        .unwrap();
    let rows = editor.code_rows(1).unwrap();
    assert_eq!(rows[0].branch_number, Some(1));
    assert_eq!(rows[0].indirect_target, None);
    assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
    assert!(editor.dispatch(Command::ReturnBranch).is_err());
    assert_eq!(editor.cursor(), FileOffset::new(0x20a));
}

#[test]
fn restoring_header_bytes_refreshes_mappings_and_keeps_independent_undo() {
    for (restore, start) in [
        (Command::RestoreByte, 0xb6),
        (Command::RestorePreviousByte, 0xb7),
    ] {
        let mut editor = editor(pe32());
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(0xb6)))
            .unwrap();
        editor.dispatch(Command::WriteByte(0x50)).unwrap();
        editor.goto_expression(".501000").unwrap();
        assert!(editor.goto_expression(".401000").is_err());
        assert_eq!(
            editor.executable().unwrap().image_base,
            Some(VirtualAddress::new(0x500000))
        );

        editor
            .dispatch(Command::Goto(FileOffset::new(start)))
            .unwrap();
        let generation = editor.document().generation();
        editor.dispatch(restore).unwrap();
        assert_eq!(editor.cursor().get(), 0xb6);
        assert!(editor.document().generation() > generation);
        assert!(editor.executable().is_none());
        assert!(editor.goto_expression(".501000").is_err());
        editor.goto_expression(".401000").unwrap();
        assert_eq!(editor.cursor().get(), 0x200);
        assert!(!editor.document().is_dirty());
        assert!(editor.is_editing());
        assert_eq!(editor.mode(), ViewMode::Code);

        editor.dispatch(Command::Undo).unwrap();
        assert!(editor.goto_expression(".401000").is_err());
        editor.goto_expression(".501000").unwrap();
        assert!(editor.document().is_dirty());
        editor.dispatch(Command::Redo).unwrap();
        assert!(editor.goto_expression(".501000").is_err());
        editor.goto_expression(".401000").unwrap();
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn restoring_branch_bytes_refreshes_code_and_targets_without_reverting_other_edits() {
    for (restore, start) in [
        (Command::RestoreByte, 0x201),
        (Command::RestorePreviousByte, 0x202),
    ] {
        let mut editor = editor(pe32());
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(0x201)))
            .unwrap();
        editor.dispatch(Command::WriteByte(2)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(0x207)))
            .unwrap();
        editor.dispatch(Command::WriteByte(0xcc)).unwrap();
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(
            editor.code_rows(1).unwrap()[0].instruction.bytes(),
            &[0xeb, 2]
        );
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor().get(), 0x204);
        editor.dispatch(Command::ReturnBranch).unwrap();

        editor
            .dispatch(Command::Goto(FileOffset::new(start)))
            .unwrap();
        editor.dispatch(restore).unwrap();
        assert_eq!(editor.cursor().get(), 0x201);
        assert!(editor.executable().is_none());
        editor
            .dispatch(Command::Goto(FileOffset::new(0x200)))
            .unwrap();
        // Follow immediately, without a render/refresh of the restored bytes.
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor().get(), 0x206);
        editor.dispatch(Command::ReturnBranch).unwrap();
        let row = editor.code_rows(1).unwrap().remove(0);
        assert_eq!(row.instruction.bytes(), &[0xeb, 4]);
        assert_eq!(
            row.instruction.direct_branch.unwrap().address.get(),
            0x401006
        );

        for (command, target) in [(Command::Undo, 0x204), (Command::Redo, 0x206)] {
            editor.dispatch(command).unwrap();
            editor.dispatch(Command::FollowBranch(1)).unwrap();
            assert_eq!(editor.cursor().get(), target);
            editor.dispatch(Command::ReturnBranch).unwrap();
        }
        let mut bytes = [0; 8];
        editor
            .document_mut()
            .read_at(FileOffset::new(0x200), &mut bytes)
            .unwrap();
        assert_eq!(bytes, [0xeb, 4, 0x90, 0x90, 0x90, 0x90, 0xc3, 0xcc]);
        let patches = editor.document().patches().unwrap();
        assert_eq!(patches.len(), 1);
        assert_eq!(patches[0].offset, FileOffset::new(0x207));
        assert_eq!(patches[0].bytes, [0xcc]);
        assert!(editor.is_editing());
        assert_eq!(editor.mode(), ViewMode::Code);
    }
}

#[test]
fn unmapped_overlay_does_not_fabricate_followable_virtual_branches() {
    let mut bytes = pe32();
    bytes.extend_from_slice(&[0xeb, 0xfe]);
    let mut editor = editor(bytes);
    editor
        .dispatch(Command::Goto(FileOffset::new(0x400)))
        .unwrap();
    let row = editor.code_rows(1).unwrap().remove(0);
    assert!(!row.mapped);
    assert_eq!(row.instruction.address.get(), 0x400);
    assert_eq!(row.branch_number, None);
    // The row shows the file offset of the destination and the mark `X`.
    let target = row.instruction.direct_branch.unwrap().address;
    assert_eq!(target.get(), 0x400);
    assert!(row.branch_outside_file);
    assert_eq!(row.branch_virtual_address, None);
    assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
    assert_eq!(editor.cursor().get(), 0x400);
}

#[test]
fn unavailable_machine_and_malformed_headers_keep_raw_editing_available() {
    let mut bytes = pe32();
    put16(&mut bytes, 0x84, 0x9999);
    let mut editor = editor(bytes);
    editor.refresh_analysis();
    assert_eq!(editor.executable().unwrap().machine, Machine::Other(0x9999));
    assert!(editor.code_rows(1).is_err());
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
        .unwrap();
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(
        editor.code_rows(1).unwrap()[0].instruction.status,
        DecodeStatus::Decoded
    );
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x3c), &u32::MAX.to_le_bytes())
        .unwrap();
    editor.refresh_analysis();
    assert!(editor.analysis_problem().is_some());
    assert!(editor.executable().is_none());
    editor.dispatch(Command::WriteByte(0xcc)).unwrap();
    assert!(editor.document().is_dirty());
    assert_eq!(
        editor.code_rows(1).unwrap()[0].instruction.address.get(),
        0x201
    );
}

#[test]
fn decode_up_reconstructs_the_row_before_the_top_of_the_viewport() {
    // At 120x30, HIEW reaches 6D1h over this run of two-byte rows.
    // In a 23-row body its bounded forward decode starts on the other phase.
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        for (height, top, expected, second) in [
            (28, 0x6d1, 0x6cf, 0x6d1),
            (23, 0x6dc, 0x6db, 0x6dd),
            (33, 0x6c8, 0x6c7, 0x6c9),
        ] {
            let source = [0xcd, 0x21].repeat(900);
            let mut editor = raw(source.clone(), mode).with_hiew_x86_decode();
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            let start = FileOffset::new(top);
            editor.dispatch(Command::Goto(start)).unwrap();
            editor.code_viewport(start, height).unwrap();
            editor.dispatch(Command::MoveCode(-1)).unwrap();
            assert_eq!(editor.cursor().get(), expected, "{mode:?} at {height} rows");
            let rows = editor.code_viewport(editor.cursor(), height).unwrap();
            assert_eq!(rows[1].offset.get(), second);
            assert!(!editor.is_editing());
            assert!(!editor.document().is_dirty());
            let mut unchanged = vec![0; source.len()];
            editor
                .document_mut()
                .read_at(FileOffset::new(0), &mut unchanged)
                .unwrap();
            assert_eq!(unchanged, source);
        }
    }
}

#[test]
fn decode_up_retains_grouped_padding_and_clamps_at_the_first_instruction() {
    for pad in [0x90, 0xcc] {
        let mut editor = raw(vec![pad; 1800], DecodeMode::X86_32).with_hiew_x86_decode();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(0x5bd)))
            .unwrap();
        for expected in [0x5ae, 0x59f, 0x590] {
            editor.code_viewport(editor.cursor(), 23).unwrap();
            editor.dispatch(Command::MoveCode(-1)).unwrap();
            assert_eq!(editor.cursor().get(), expected);
        }
    }
    let mut editor = raw(vec![0xb8, 1, 0, 0, 0, 0xc3], DecodeMode::X86_16).with_hiew_x86_decode();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(FileOffset::new(5))).unwrap();
    for expected in [3, 0, 0] {
        editor.code_viewport(editor.cursor(), 23).unwrap();
        editor.dispatch(Command::MoveCode(-1)).unwrap();
        assert_eq!(editor.cursor().get(), expected);
    }
}

#[test]
fn decode_up_reads_one_bounded_lookbehind_across_row_batches() {
    #[derive(Debug, Default)]
    struct CountingSource {
        reads: Vec<(u64, usize)>,
        failed: std::cell::Cell<bool>,
    }
    impl ByteSource for CountingSource {
        fn len(&self) -> u64 {
            u64::MAX
        }
        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
            if self.failed.get() {
                return Err(std::io::Error::other("source changed"));
            }
            self.reads.push((offset.get(), out.len()));
            // Single-byte PUSH except for INT 55h at offsets 64 and 65.
            out.fill(0x55);
            if offset.get() <= 64
                && let Some(byte) = out.get_mut((64 - offset.get()) as usize)
            {
                *byte = 0xcd;
            }
            Ok(out.len())
        }
    }

    let document = Document::new(CountingSource::default());
    let mut editor = Editor::new(document, true).with_hiew_x86_decode();
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let top = 1u64 << 40;
    editor
        .dispatch(Command::Goto(FileOffset::new(top)))
        .unwrap();
    for height in [28, MAX_CODE_ROWS] {
        let start = editor.cursor();
        editor.code_viewport(start, height).unwrap();
        let before = editor.document().source().reads.len();
        editor.dispatch(Command::MoveCode(-1)).unwrap();
        assert_eq!(editor.cursor().get(), start.get() - 1);
        let reads = &editor.document().source().reads[before..];
        let span = height * 15;
        assert!(
            reads.len() <= 15,
            "Up on {height} rows made {} source reads",
            reads.len()
        );
        assert_eq!(reads[0], (start.get() - span as u64, span));
        // Only the last 14 starts can need bytes past the old top.
        assert!(
            reads[1..]
                .iter()
                .all(|&(at, len)| at + 15 > start.get() && len <= 15)
        );
    }

    // A failed read must keep the actual byte, even inside the first row.
    let start = FileOffset::new(64);
    let inside = FileOffset::new(65);
    editor.dispatch(Command::Goto(inside)).unwrap();
    let rows = editor.code_viewport(start, 28).unwrap();
    assert_eq!(rows[0].instruction.length, 2);
    editor.document().source().failed.set(true);
    assert!(matches!(
        editor.dispatch(Command::MoveCode(-1)),
        Err(Error::Io(_))
    ));
    assert_eq!(editor.cursor(), inside);
    assert!(!editor.document().is_dirty());
    editor.document().source().failed.set(false);
    editor.dispatch(Command::MoveCode(-1)).unwrap();
    assert_eq!(editor.cursor().get(), 63);
}

#[test]
fn decode_up_reads_pending_bytes_again_after_undo_and_redo() {
    let source = [0xcd, 0x21].repeat(900);
    let mut editor = raw(source.clone(), DecodeMode::X86_16).with_hiew_x86_decode();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let top = FileOffset::new(0x6dc);
    let first = FileOffset::new(top.get() - 23 * 15);
    let step = |editor: &mut Editor<MemorySource>, expected, dirty| {
        let generation = editor.document().generation();
        editor.dispatch(Command::Goto(top)).unwrap();
        editor.code_viewport(top, 23).unwrap();
        editor.dispatch(Command::MoveCode(-1)).unwrap();
        assert_eq!(editor.cursor().get(), expected);
        assert_eq!(editor.document().generation(), generation);
        assert_eq!(editor.document().is_dirty(), dirty);
        assert_eq!(editor.document().source().as_slice(), source);
    };
    step(&mut editor, 0x6db, false);
    // One-byte PUSH at the start of the walk changes the alignment.
    editor.document_mut().overwrite(first, &[0x55]).unwrap();
    step(&mut editor, 0x6da, true);
    assert!(editor.document_mut().undo().unwrap());
    step(&mut editor, 0x6db, false);
    assert!(editor.document_mut().redo().unwrap());
    step(&mut editor, 0x6da, true);
}

#[test]
fn decode_up_prefers_the_observed_forward_step_on_ambiguous_bytes() {
    let mut editor = raw([0xcd, 0x21].repeat(900), DecodeMode::X86_16).with_hiew_x86_decode();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let start = FileOffset::new(0x6da);
    editor.dispatch(Command::Goto(start)).unwrap();
    editor.code_viewport(start, 23).unwrap();
    editor.dispatch(Command::MoveCode(1)).unwrap();
    assert_eq!(editor.cursor().get(), 0x6dc);
    editor.code_viewport(editor.cursor(), 23).unwrap();
    editor.dispatch(Command::MoveCode(-1)).unwrap();
    assert_eq!(editor.cursor(), start);

    // Plain disassembly retains the byte fallback without a displayed row.
    editor.code_rows(1).unwrap();
    editor.dispatch(Command::MoveCode(-1)).unwrap();
    assert_eq!(editor.cursor().get(), 0x6d9);
}

#[test]
fn instruction_walk_retraces_known_boundaries_and_has_a_bounded_fallback() {
    let mut editor = raw(vec![0xb8, 1, 0, 0, 0, 0x90, 0xc3], DecodeMode::X86_32);
    for (count, expected) in [(1, 5), (1, 6), (-1, 5), (-1, 0)] {
        editor.dispatch(Command::MoveCode(count)).unwrap();
        assert_eq!(editor.cursor().get(), expected);
    }
    editor.dispatch(Command::Goto(FileOffset::new(6))).unwrap();
    editor.dispatch(Command::MoveCode(-1)).unwrap();
    assert_eq!(editor.cursor().get(), 5);
    assert!(editor.dispatch(Command::MoveCode(i32::MIN)).is_err());
    assert_eq!(editor.cursor().get(), 5);
}

#[test]
fn branch_history_and_viewport_have_explicit_limits() {
    let mut editor = raw(vec![0xeb, 0xfe], DecodeMode::X86_32);
    for _ in 0..MAX_NAVIGATION_HISTORY + 5 {
        editor.dispatch(Command::FollowBranch(1)).unwrap();
    }
    for _ in 0..MAX_NAVIGATION_HISTORY {
        editor.dispatch(Command::ReturnBranch).unwrap();
    }
    assert!(editor.dispatch(Command::ReturnBranch).is_err());
    assert!(editor.dispatch(Command::FollowBranch(0)).is_err());
    assert!(editor.dispatch(Command::FollowBranch(10)).is_err());
    assert!(editor.code_rows(MAX_CODE_ROWS + 1).is_err());
}

#[test]
fn raw_address_overflow_is_reported_without_wrapping_file_offsets() {
    let mut editor = raw(vec![0x90; 3], DecodeMode::X86_64);
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(u64::MAX - 1)))
        .unwrap();
    let rows = editor.code_rows(3).unwrap();
    assert_eq!(rows.len(), 3);
    for (row, address) in rows[..2].iter().zip([u64::MAX - 1, u64::MAX]) {
        assert!(row.mapped);
        assert_eq!(row.instruction.status, DecodeStatus::Decoded);
        assert_eq!(row.instruction.address.get(), address);
    }
    let data = &rows[2];
    assert!(!data.mapped);
    assert_eq!(data.instruction.address.get(), 2);
    assert_eq!(data.instruction.status, DecodeStatus::Data);
    assert_eq!(data.instruction.bytes(), [0x90]);
    assert!(
        data.instruction
            .text
            .contains("raw base plus file offset overflows")
    );
    assert!(data.branch_number.is_none());
    assert_eq!(editor.cursor().get(), 0);
    assert!(editor.goto_expression(".0").is_err());
    assert_eq!(editor.cursor().get(), 0);
}

#[test]
fn instruction_search_ready_result_rejects_switching_fat_members() {
    let image = arm64_macho();
    let mut bytes = vec![0; 0x2000 + image.len()];
    bytes[..4].copy_from_slice(&0xcafebabeu32.to_be_bytes());
    bytes[4..8].copy_from_slice(&2u32.to_be_bytes());
    for (index, start) in [0x1000u32, 0x2000].into_iter().enumerate() {
        let header = 8 + index * 20;
        for (field, value) in [0x0100000c, 0, start, image.len() as u32, 12]
            .into_iter()
            .enumerate()
        {
            let at = header + field * 4;
            bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
        }
        let start = start as usize;
        bytes[start..start + image.len()].copy_from_slice(&image);
    }
    let mut editor = editor(bytes);
    editor.dispatch(Command::SelectSlice(0)).unwrap();
    editor.dispatch(Command::GotoEntry).unwrap();
    let part = [InstructionSearchPart {
        source: "nop".into(),
        candidate: 0,
    }];
    let request = editor
        .instruction_search_request(&part, DecodeMode::Aarch64, InstructionSearchStep::Command)
        .unwrap();
    editor.start_search(request);
    assert_eq!(
        editor.scan_search(16).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(0x1204)))
    );
    editor.dispatch(Command::SelectSlice(1)).unwrap();
    assert!(matches!(
        editor.accept_search_result(),
        Err(Error::Analysis(_))
    ));
    assert_eq!(editor.cursor(), FileOffset::new(0x2000));
    assert_eq!(editor.last_search_hit(), None);
    editor.dispatch(Command::GotoEntry).unwrap();
    let request = editor
        .instruction_search_request(&part, DecodeMode::Aarch64, InstructionSearchStep::Command)
        .unwrap();
    editor.start_search(request);
    assert_eq!(
        editor.step_search(16).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(0x2204)))
    );
    assert!(!editor.document().is_dirty());
}

#[test]
fn selecting_a_fat_slice_clears_the_previous_raw_base() {
    let image = arm64_macho();
    let mut bytes = vec![0; 0x1000 + image.len()];
    for (offset, value) in [
        (0, 0xcafebabeu32),
        (4, 1),
        (8, 0x0100000c),
        (16, 0x1000),
        (20, image.len() as u32),
        (24, 12),
    ] {
        bytes[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
    }
    bytes[0x1000..].copy_from_slice(&image);
    let mut editor = editor(bytes);
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x8000)))
        .unwrap();
    editor.dispatch(Command::SelectSlice(0)).unwrap();
    let context = editor.decode_context();
    assert!(!context.raw && !context.overridden);
    // Mach-O mappings declare VAs rather than a PE-style RVA image base.
    assert_eq!(context.base.get(), 0);
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.cursor().get(), 0x1200);
    assert_eq!(
        editor.code_rows(1).unwrap()[0].instruction.address.get(),
        0x100000200
    );
}

#[test]
fn unmapped_to_mapped_transition_preserves_the_first_instruction_in_a_region() {
    let mut bytes = pe32();
    // Headers stop at0x1F0, leaving a raw gap before the .text mapping.
    put32(&mut bytes, 0x98 + 60, 0x1f0);
    bytes[0x1ff] = 0xb8; // A truncated mov must not consume the mapped entry bytes.
    let mut editor = editor(bytes);
    editor
        .dispatch(Command::Goto(FileOffset::new(0x1ff)))
        .unwrap();
    let rows = editor.code_rows(2).unwrap();
    assert_eq!(rows[0].instruction.length, 1);
    assert!(!rows[0].mapped);
    assert_eq!(rows[1].offset.get(), 0x200);
    assert_eq!(rows[1].instruction.address.get(), 0x401000);
    assert!(rows[1].mapped);
}

#[test]
fn displayed_branch_labels_reach_letters_and_survive_cursor_movement() {
    let mut editor = editor([0xEB, 0].repeat(14));
    let rows = editor.code_viewport(FileOffset::new(0), 12).unwrap();
    assert_eq!(rows[9].branch_number, Some(10));
    editor.dispatch(Command::MoveCode(1)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(2));
    editor.dispatch(Command::FollowBranch(10)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(20));
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(2));
}

#[test]
fn profile_changes_and_resync_drop_numbered_windows() {
    for change in [
        Command::SetDecodeMode(Some(DecodeMode::X86_16)),
        Command::SetRawBase(VirtualAddress::new(0x100)),
        Command::ResyncCode,
    ] {
        let mut editor = raw(vec![0xeb, 0, 0xeb, 2, 0xcc, 0xcc, 0xc3], DecodeMode::X86_32);
        let rows = editor.code_viewport(FileOffset::new(0), 2).unwrap();
        assert_eq!(rows[0].branch_number, Some(1));
        assert_eq!(rows[1].branch_number, Some(2));
        editor.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
        editor.dispatch(change).unwrap();
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(6));
    }
}

#[test]
fn architectural_x86_wrap_never_wraps_the_raw_file_offset() {
    for (mode, limit, target) in [
        // As in HIEW, an 8-bit displacement in a flat file does not wrap.
        (DecodeMode::X86_16, u64::from(u16::MAX), 0x1_0000),
        (DecodeMode::X86_32, u64::from(u32::MAX), 0),
        (DecodeMode::X86_64, u64::MAX, 0),
    ] {
        let mut editor = raw(vec![0xeb, 0], mode);
        editor
            .dispatch(Command::SetRawBase(VirtualAddress::new(limit - 1)))
            .unwrap();
        let rows = editor.code_viewport(FileOffset::new(0), 1).unwrap();
        let row = &rows[0];
        assert_eq!(row.instruction.bytes(), &[0xeb, 0]);
        let branch = row.instruction.direct_branch.unwrap();
        assert_eq!(branch.address.get(), target);
        // The destination is outside the based file: no key, marked X.
        assert_eq!(row.branch_number, None);
        assert!(row.branch_outside_file);
        assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
        assert_eq!(editor.cursor(), FileOffset::new(0));
        let mut unchanged = [0; 2];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut unchanged)
            .unwrap();
        assert_eq!(unchanged, [0xeb, 0]);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn compact_visual_padding_preserves_plain_disassembly_and_instruction_boundaries() {
    let mut editor = editor(vec![0x90, 0x90, 0x90, 0xCC, 0xCC, 0xC3]);
    let rows = editor.code_rows(5).unwrap();
    assert_eq!(rows[1].offset, FileOffset::new(1));
    assert_eq!(rows[1].instruction.bytes(), [0x90]);
    assert_eq!(rows[4].offset, FileOffset::new(4));
    assert_eq!(rows[4].instruction.bytes(), [0xCC]);
    let rows = editor.code_viewport(FileOffset::new(0), 3).unwrap();
    assert_eq!(rows[0].instruction.bytes(), [0x90, 0x90, 0x90]);
    assert_eq!(rows[1].offset, FileOffset::new(3));
    assert_eq!(rows[1].instruction.bytes(), [0xCC, 0xCC]);
    assert_eq!(rows[2].offset, FileOffset::new(5));
    editor.dispatch(Command::Move(1)).unwrap();
    editor.dispatch(Command::MoveCode(1)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(3));
    editor.dispatch(Command::MoveCode(-1)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0));
}

#[test]
fn branch_numbers_are_limited_to_the_requested_visible_window() {
    let mut editor = raw(vec![0x90, 0xeb, 0xfd], DecodeMode::X86_32);
    assert_eq!(editor.code_rows(1).unwrap()[0].branch_number, None);
    assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
    assert_eq!(editor.cursor().get(), 0);
    assert_eq!(editor.code_rows(2).unwrap()[1].branch_number, Some(1));
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor().get(), 0);
}

#[test]
fn instruction_navigation_does_not_shrink_the_shared_branch_window() {
    let mut editor = raw(vec![0x90, 0x90, 0xeb, 0xfc], DecodeMode::X86_32);
    editor.code_rows(4).unwrap();
    editor.dispatch(Command::MoveCode(1)).unwrap();
    assert_eq!(editor.cursor().get(), 1);
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor().get(), 0);
}

#[test]
fn pe_thumb_machine_tags_select_thumb_without_an_odd_entry_address() {
    for machine in [0x1c2, 0x1c4] {
        for entry in [0x1000, 0x1001] {
            let mut bytes = pe32();
            put16(&mut bytes, 0x84, machine);
            put32(&mut bytes, 0x98 + 16, entry);
            bytes[0x200..0x202].copy_from_slice(&[0, 0xbf]);
            let mut editor = editor(bytes);
            editor.dispatch(Command::GotoEntry).unwrap();
            assert_eq!(editor.cursor().get(), 0x200);
            assert_eq!(editor.executable().unwrap().machine, Machine::Thumb);
            assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
            let rows = editor.code_rows(1).unwrap();
            assert_eq!(rows[0].instruction.length, 2);
            assert_eq!(rows[0].instruction.status, DecodeStatus::Decoded);
        }
    }
}

#[test]
fn arm_blx_follow_and_return_restore_instruction_mode_and_raw_base() {
    let mut editor = raw(
        vec![0, 0, 0, 0xfa, 0, 0, 0, 0, 0, 0xbf, 0x70, 0x47],
        DecodeMode::Arm,
    );
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
        .unwrap();
    editor.code_rows(2).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor().get(), 8);
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
    let row = editor.code_rows(1).unwrap().remove(0);
    assert_eq!(row.instruction.length, 2);
    assert_eq!(row.instruction.address.get(), 0x1008);
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor().get(), 0);
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
    assert_eq!(editor.decode_context().base.get(), 0x1000);
}

#[test]
fn arm_to_thumb_exchange_starts_with_inactive_it_state() {
    let mut bytes = vec![0; 0x42];
    bytes[..4].copy_from_slice(&[0x0e, 0, 0, 0xfa]); // BLX to byte 0x40.
    bytes[0x40..].copy_from_slice(&[0x40, 0x1c]); // ADD encoding sets flags outside IT.
    let mut editor = raw(bytes, DecodeMode::Arm);
    editor.code_rows(1).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0x40));
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
    assert_eq!(
        editor.code_rows(1).unwrap()[0].instruction.text,
        "adds r0, r0, 0x1"
    );
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0));
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
}

// LLVM MC 23.1.6, thumbv7-none-eabi: ittee ne; addne r0,r0,#1;
// movne.w r1,#0x80; lsreq r3,r3,#1; beq.n next; next: nop.
const THUMB_IT: &[u8] = &[
    0x19, 0xbf, 0x40, 0x1c, 0x4f, 0xf0, 0x80, 0x01, 0x5b, 0x08, 0xff, 0xe7, 0x00, 0xbf,
];

#[test]
fn thumb_it_follows_the_mask_across_mixed_widths_and_recovers_from_a_mapped_entry() {
    let mut raw = raw(THUMB_IT.to_vec(), DecodeMode::Thumb);
    let rows = raw.code_rows(6).unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| row.instruction.text.as_str())
            .collect::<Vec<_>>(),
        [
            "ittee ne",
            "addne r0, r0, 0x1",
            "movne.w r1, 0x80",
            "lsreq r3, r3, 0x1",
            "beq 0xc",
            "nop"
        ]
    );
    assert_eq!(
        rows.iter()
            .map(|row| row.instruction.length)
            .collect::<Vec<_>>(),
        [2, 2, 4, 2, 2, 2]
    );
    assert_eq!(
        rows[4].branch_target().unwrap().address,
        VirtualAddress::new(0xc)
    );
    let mut pe = pe32();
    put16(&mut pe, 0x84, 0x1c4);
    pe[0x200..0x200 + THUMB_IT.len()].copy_from_slice(THUMB_IT);
    let mut mapped = editor(pe);
    let rows = mapped.code_viewport(FileOffset::new(0x208), 3).unwrap();
    assert_eq!(rows[0].instruction.text, "lsreq r3, r3, 0x1");
    assert_eq!(rows[1].instruction.text, "beq 0x40100c");
    assert_eq!(
        rows[1].branch_target().unwrap().address,
        VirtualAddress::new(0x40100c)
    );
    assert_eq!(rows[2].instruction.text, "nop");
}

#[test]
fn thumb_rows_start_outside_an_it_block_at_known_starts() {
    // An ARM image decoded as Thumb by choice. Nothing in the file or a
    // section precedes their first byte, and execution reaches the entry
    // point and a branch target by a branch, which cannot enter an IT block.
    let mut pe = pe32();
    put16(&mut pe, 0x84, 0x1c0);
    put32(&mut pe, 0x98 + 16, 0x1010);
    for at in (0x200..0x400).step_by(2) {
        put16(&mut pe, at, 0x0088); // lsls r0, r1, 2
    }
    put16(&mut pe, 0x220, 0xe006); // b 0x401030
    let mut editor = editor(pe);
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::Thumb)))
        .unwrap();
    let unknown = |editor: &mut Editor<MemorySource>, at: u64| {
        let rows = editor.code_viewport(FileOffset::new(at), 1).unwrap();
        if at >= 0x200 {
            assert_eq!(rows[0].instruction.text, "lsls r0, r1, 0x2", "{at:#x}");
        }
        rows[0].thumb_it_unknown
    };
    // The file start, the section start, the entry point, and a row that
    // the look-behind reaches from the section start.
    for at in [0, 0x200, 0x210, 0x204] {
        assert!(!unknown(&mut editor, at), "{at:#x}");
    }
    // Further in, nothing tells whether an IT block is open.
    assert!(unknown(&mut editor, 0x230));
    assert!(unknown(&mut editor, 0x2f0));

    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(0x220)))
        .unwrap();
    editor.refresh_analysis();
    editor.code_viewport(FileOffset::new(0x220), 1).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0x230));
    assert!(!unknown(&mut editor, 0x230));
    assert!(unknown(&mut editor, 0x2f0));
}

#[test]
fn thumb_rows_after_an_unknown_start_do_not_take_a_state_from_another_boundary() {
    // Halfwords F000 up to 23h, IT EQ at 24h and ADDS r0,#1 at 26h. Decoded
    // from 24h, the ADDS is in the IT block. Decoded from 2, the run pairs into
    // BL rows and 22h becomes B.W over 24h, so no IT precedes 26h on screen.
    let mut bytes = [0x00, 0xbf].repeat(0x80);
    for at in (0..0x24).step_by(2) {
        bytes[at..at + 2].copy_from_slice(&[0x00, 0xf0]);
    }
    bytes[0x24..0x28].copy_from_slice(&[0x08, 0xbf, 0x01, 0x30]);
    let mut editor = editor(bytes);
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::Thumb)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let rows = editor.code_viewport(FileOffset::new(0x24), 2).unwrap();
    assert!(rows[1].instruction.text.starts_with("addeq"), "{rows:?}");

    let rows = editor.code_viewport(FileOffset::new(2), 10).unwrap();
    assert!(rows[0].thumb_it_unknown);
    let b_w = rows
        .iter()
        .find(|row| row.offset == FileOffset::new(0x22))
        .unwrap();
    assert_eq!(b_w.instruction.length, 4);
    let adds = rows
        .iter()
        .find(|row| row.offset == FileOffset::new(0x26))
        .unwrap();
    assert!(
        adds.instruction.text.starts_with("adds "),
        "{}",
        adds.instruction.text
    );
    assert!(!adds.thumb_it_unknown);
}

#[test]
fn thumb_it_keeps_a_known_boundary_between_pages_and_discards_it_on_resync_or_edit() {
    let mut bytes = vec![0; 0x400];
    bytes.extend_from_slice(THUMB_IT);
    let mut editor = raw(bytes, DecodeMode::Thumb);
    let start = FileOffset::new(0x402);
    let rows = editor.code_viewport(start, 1).unwrap();
    assert_eq!(rows[0].instruction.text, "adds r0, r0, 0x1");
    assert!(rows[0].thumb_it_unknown);
    let it = FileOffset::new(0x400);
    let first = editor.code_viewport(it, 1).unwrap();
    assert_eq!(first[0].instruction.text, "ittee ne");
    let rows = editor.code_viewport(start, 2).unwrap();
    assert_eq!(rows[0].instruction.text, "addne r0, r0, 0x1");
    assert_eq!(rows[1].instruction.text, "movne.w r1, 0x80");
    let last = editor.code_viewport(FileOffset::new(0x408), 3).unwrap();
    assert_eq!(last[0].instruction.text, "lsreq r3, r3, 0x1");
    assert_eq!(last[2].instruction.text, "nop");
    assert_eq!(
        editor.code_viewport(start, 1).unwrap()[0].instruction.text,
        "addne r0, r0, 0x1"
    );

    editor.dispatch(Command::ResyncCode).unwrap();
    assert!(editor.code_viewport(start, 1).unwrap()[0].thumb_it_unknown);
    editor.code_viewport(it, 1).unwrap();
    editor.document_mut().overwrite(it, &[0]).unwrap(); // Replace IT with NOP.
    let after_edit = editor.code_viewport(start, 1).unwrap();
    assert!(after_edit[0].thumb_it_unknown);
    assert!(editor.document_mut().undo().unwrap());
    editor.code_viewport(it, 1).unwrap();
    assert_eq!(
        editor.code_viewport(start, 1).unwrap()[0].instruction.text,
        "addne r0, r0, 0x1"
    );
    editor
        .dispatch(Command::SetEndian(Some(Endian::Big)))
        .unwrap();
    let rows = editor.code_viewport(start, 1).unwrap();
    assert_ne!(rows[0].instruction.text, "addne r0, r0, 0x1");
    assert_eq!(rows[0].instruction.bytes(), &[0x40, 0x1c]);
    editor.dispatch(Command::SetEndian(None)).unwrap();
    assert!(editor.code_viewport(start, 1).unwrap()[0].thumb_it_unknown);
}

// .text from LLVM MC 23.1.6 (armebv7-none-eabi) and LLD armelfb at VA 0x10000,
// linked with and without --be8. The images below retain only the load segment.
const ARM_BE32: &[u8] = &[
    0xe6, 0xbf, 0x0f, 0x31, 0xfa, 0x00, 0x00, 0x01, 0xea, 0xff, 0xff, 0xff, 0xe3, 0x20, 0xf0, 0x00,
    0xbf, 0x19, 0x1c, 0x40, 0xf0, 0x4f, 0x01, 0x80, 0x08, 0x5b, 0xe7, 0xff, 0xbf, 0x00,
];
const ARM_BE8: &[u8] = &[
    0x31, 0x0f, 0xbf, 0xe6, 0x01, 0x00, 0x00, 0xfa, 0xff, 0xff, 0xff, 0xea, 0x00, 0xf0, 0x20, 0xe3,
    0x19, 0xbf, 0x40, 0x1c, 0x4f, 0xf0, 0x80, 0x01, 0x5b, 0x08, 0xff, 0xe7, 0x00, 0xbf,
];

fn arm_msb_elf(code: &[u8], flags: u32, entry: u32, file_type: u16) -> Vec<u8> {
    let mut bytes = vec![0; 0x100 + code.len()];
    bytes[..7].copy_from_slice(b"\x7fELF\x01\x02\x01");
    for (at, value) in [(16, file_type), (18, 40), (40, 52), (42, 32), (44, 1)] {
        bytes[at..at + 2].copy_from_slice(&value.to_be_bytes());
    }
    for (at, value) in [
        (20, 1),
        (24, entry),
        (28, 52),
        (36, flags),
        (52, 1),
        (56, 0x100),
        (60, 0x10000),
        (64, 0x10000),
        (68, code.len() as u32),
        (72, code.len() as u32),
        (76, 5),
        (80, 0x100),
    ] {
        bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
    }
    bytes[0x100..].copy_from_slice(code);
    bytes
}

#[test]
fn thumb_direct_branch_requires_both_halfwords_of_a_wide_destination() {
    use crate::instructions::ArmRevision;

    // LLVM MC, Thumb: B to PC+0, MOV r8,r8, first halfword of BL.
    for endian in [Endian::Little, Endian::Big] {
        for revision in [None, Some(ArmRevision::V6), Some(ArmRevision::V6T2)] {
            let halfword = |value: u16| match endian {
                Endian::Little => value.to_le_bytes(),
                Endian::Big => value.to_be_bytes(),
            };
            let bytes: Vec<_> = [0xe000, 0x46c0, 0xf000]
                .into_iter()
                .flat_map(halfword)
                .collect();
            let mut editor = raw(bytes, DecodeMode::Thumb);
            editor.dispatch(Command::SetEndian(Some(endian))).unwrap();
            editor.dispatch(Command::SetArmRevision(revision)).unwrap();
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            let origin = FileOffset::new(0);
            let target = FileOffset::new(4);
            let row = &editor.code_rows(1).unwrap()[0];
            assert_eq!(row.branch_target().unwrap().address, VirtualAddress::new(4));
            let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
            assert!(
                error.to_string().contains("Thumb code destination"),
                "{error}"
            );
            assert_eq!(editor.cursor(), origin);
            assert!(editor.dispatch(Command::ReturnBranch).is_err());
            assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));

            editor.dispatch(Command::BeginEdit).unwrap();
            editor
                .document_mut()
                .overwrite(target, &halfword(0x46c0))
                .unwrap();
            editor.dispatch(Command::FollowBranch(1)).unwrap();
            assert_eq!(editor.cursor(), target);
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(editor.cursor(), origin);
            editor.dispatch(Command::Undo).unwrap();
            assert!(editor.dispatch(Command::FollowBranch(1)).is_err());

            // Goto still allows inspection of a partial instruction.
            editor.dispatch(Command::Goto(target)).unwrap();
            let row = &editor.code_rows(1).unwrap()[0];
            assert_eq!(row.instruction.bytes(), halfword(0xf000));
            assert_eq!(row.instruction.status, DecodeStatus::Truncated);
        }
    }
}

#[test]
fn thumb_wide_destination_cannot_cross_the_32_bit_address_limit() {
    let mut editor = raw(
        vec![0x00, 0xe0, 0xc0, 0x46, 0x00, 0xf0, 0x00, 0xf8],
        DecodeMode::Thumb,
    );
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0xffff_fffa)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let row = &editor.code_rows(1).unwrap()[0];
    assert_eq!(
        row.branch_target().unwrap().address,
        VirtualAddress::new(0xffff_fffe)
    );
    let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("exceeds the 32-bit address space"),
        "{error}"
    );
    assert_eq!(editor.cursor(), FileOffset::new(0));
    assert!(editor.dispatch(Command::ReturnBranch).is_err());
}

#[test]
fn arm_literal_to_thumb_wide_destination_rejects_zero_fill_overlap_or_data() {
    let mut image = arm_elf_with_mapping_symbols(2);
    // ARM LDR PC,[PC,#8] loads a BE32 data pointer from the BE8 image.
    image[0x100..0x104].copy_from_slice(&0xe59f_f008_u32.to_le_bytes());
    image[0x110..0x114].copy_from_slice(&0x10015_u32.to_be_bytes());
    // The existing MOV.W at 0x114 is 4f f0 80 01 in instruction order.
    let mut zero_fill = image.clone();
    zero_fill[68..72].copy_from_slice(&0x16_u32.to_be_bytes());
    let mut overlap = image.clone();
    overlap[44..46].copy_from_slice(&2_u16.to_be_bytes());
    for (offset, value) in [
        (84, 1_u32),
        (88, 0x118),
        (92, 0x10016),
        (96, 0x10016),
        (100, 2),
        (104, 2),
        (108, 5),
        (112, 1),
    ] {
        overlap[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
    }
    let mut inline_data = image.clone();
    inline_data[0x167] = 0x16;
    let origin = FileOffset::new(0x100);
    let slot = FileOffset::new(0x110);
    let target = FileOffset::new(0x114);
    for (specimen, failure) in [
        (image, None),
        (zero_fill, Some("zero-fill")),
        (overlap, Some("overlapping mappings")),
        (inline_data, Some("disagrees with the code mapping")),
    ] {
        let mut editor = editor(specimen);
        editor.dispatch(Command::GotoEntry).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let row = &editor.code_rows(1).unwrap()[0];
        assert_eq!(row.branch_number, Some(1));
        assert_eq!(
            row.code_destination().map(|branch| branch.mode),
            failure.is_none().then_some(DecodeMode::Thumb)
        );
        editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
        assert_eq!(editor.cursor(), slot);
        editor.dispatch(Command::ReturnBranch).unwrap();
        match failure {
            Some(reason) => {
                // The word is an address in the file, so the row has a second
                // key. The key answers why there is no instruction.
                assert!(editor.code_rows(1).unwrap()[0].pointer.is_some());
                let error = editor.dispatch(Command::FollowBranch(2)).unwrap_err();
                assert!(error.to_string().contains(reason), "{error}");
                assert!(editor.dispatch(Command::ReturnBranch).is_err());
            }
            None => {
                editor.dispatch(Command::FollowBranch(2)).unwrap();
                assert_eq!(editor.cursor(), target);
                assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
                assert_eq!(editor.code_rows(1).unwrap()[0].instruction.length, 4);
                editor.dispatch(Command::ReturnBranch).unwrap();
            }
        }
        assert_eq!(editor.cursor(), origin);
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
    }
}

#[test]
fn arm_be8_literal_pc_follow_uses_data_order_and_restores_context() {
    // LLVM MC 23.1.6, armv7-none-eabi: ldr pc, [pc, #8], then a
    // big-endian Thumb pointer. The Thumb NOP uses BE8 code order.
    let mut code = [0; 0x30];
    code[..4].copy_from_slice(&[0x08, 0xf0, 0x9f, 0xe5]);
    code[0x10..0x14].copy_from_slice(&0x1001f_u32.to_be_bytes());
    code[0x1e..0x20].copy_from_slice(&[0x00, 0xbf]);
    let mut editor = editor(arm_msb_elf(&code, 0x0580_0200, 0x10000, 2));
    editor.dispatch(Command::GotoEntry).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let start = FileOffset::new(0x100);
    let slot = FileOffset::new(0x110);
    let target = FileOffset::new(0x11e);
    let origin = crate::BookmarkViewport {
        top: FileOffset::new(0xfc),
        column: 0,
    };
    editor.set_navigation_viewport(origin);
    let row = &editor.code_rows(1).unwrap()[0];
    assert_eq!(
        row.operand,
        Some(AddressOperand::Indirect {
            slot: VirtualAddress::new(0x10010),
            width: 4
        })
    );
    assert_eq!(
        row.code_destination().unwrap().address,
        VirtualAddress::new(0x1001e)
    );
    // The row shows the word as the program reads it.
    assert_eq!(row.loaded_value.unwrap().value, 0x1001f);
    assert_eq!(row.code_destination().unwrap().mode, DecodeMode::Thumb);
    assert_eq!(
        editor.dispatch(Command::OpenBranchSlot(1)).unwrap(),
        Effect::PositionViewport(slot)
    );
    assert_eq!(editor.mode(), ViewMode::Hex);
    assert_eq!(editor.cursor(), slot);
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.mode(), ViewMode::Code);
    assert_eq!(editor.cursor(), start);

    assert_eq!(
        editor.dispatch(Command::FollowBranch(2)).unwrap(),
        Effect::PositionViewport(target)
    );
    assert_eq!(editor.cursor(), target);
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
    assert_eq!(editor.decode_context().endian, Endian::Little);
    let row = &editor.code_rows(1).unwrap()[0];
    assert_eq!(row.instruction.text, "nop");
    assert!(!row.thumb_it_unknown);
    assert_eq!(
        editor.dispatch(Command::ReturnBranch).unwrap(),
        Effect::RestoreNavigation(origin)
    );
    assert_eq!(editor.cursor(), start);
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
    assert!(!editor.document().is_dirty());
}

#[test]
fn thumb_literal_pc_aligns_pc_and_revalidates_edited_target() {
    for (source, instruction) in [
        (2, [0xdf, 0xf8, 0x08, 0xf0]),    // ldr.w pc, [pc, #8]
        (0x12, [0x5f, 0xf8, 0x08, 0xf0]), // ldr.w pc, [pc, #-8]
    ] {
        let mut bytes = vec![0; 0x30];
        bytes[source..source + 4].copy_from_slice(&instruction);
        put32(&mut bytes, 0x0c, 0x1020);
        put32(&mut bytes, 0x20, 0xe320_f000);
        let mut editor = raw(bytes, DecodeMode::Thumb);
        editor
            .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
            .unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let start = FileOffset::new(source as u64);
        editor.dispatch(Command::Goto(start)).unwrap();
        let row = &editor.code_rows(1).unwrap()[0];
        assert_eq!(
            row.operand,
            Some(AddressOperand::Indirect {
                slot: VirtualAddress::new(0x100c),
                width: 4
            })
        );
        assert_eq!(row.code_destination().unwrap().mode, DecodeMode::Arm);
        editor.dispatch(Command::FollowBranch(2)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x20));
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), start);
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));

        editor.dispatch(Command::BeginEdit).unwrap();
        editor
            .document_mut()
            .overwrite(FileOffset::new(0x0c), &0x1022_u32.to_le_bytes())
            .unwrap();
        let error = editor.dispatch(Command::FollowBranch(2)).unwrap_err();
        assert!(
            error.to_string().contains("misaligned ARM target"),
            "{error}"
        );
        assert_eq!(editor.cursor(), start);
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
        assert!(editor.dispatch(Command::ReturnBranch).is_err());
        editor.dispatch(Command::Undo).unwrap();
        editor.dispatch(Command::FollowBranch(2)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x20));
    }
}

#[test]
fn arm_literal_pc_rejects_zero_fill_overlap_and_loader_state() {
    let mut code = [0; 0x30];
    code[..4].copy_from_slice(&0xe59f_f008_u32.to_le_bytes()); // ldr pc, [pc, #8]
    code[0x10..0x14].copy_from_slice(&0x10020_u32.to_be_bytes());
    let image = arm_msb_elf(&code, 0x0580_0200, 0x10000, 2);
    let mut zero_fill = image.clone();
    zero_fill[68..72].copy_from_slice(&0x20_u32.to_be_bytes());
    let mut overlap = image.clone();
    overlap[44..46].copy_from_slice(&2_u16.to_be_bytes());
    for (offset, value) in [
        (84, 1_u32),
        (88, 0x128),
        (92, 0x10020),
        (96, 0x10020),
        (100, 8),
        (104, 8),
        (108, 5),
        (112, 1),
    ] {
        overlap[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
    }
    let mut dynamic = image;
    dynamic[16..18].copy_from_slice(&3_u16.to_be_bytes());
    dynamic[44..46].copy_from_slice(&2_u16.to_be_bytes());
    for (offset, value) in [
        (84, 2_u32),
        (88, 0x128),
        (92, 0x10028),
        (96, 0x10028),
        (100, 8),
        (104, 8),
        (108, 4),
        (112, 4),
    ] {
        dynamic[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
    }
    for (image, reason) in [
        (zero_fill, "zero-fill"),
        (overlap, "overlapping mappings"),
        (dynamic, "requires a proven ELF pointer relocation"),
    ] {
        let start = FileOffset::new(0x100);
        let mut editor = editor(image);
        editor.dispatch(Command::GotoEntry).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let row = &editor.code_rows(1).unwrap()[0];
        assert_eq!(row.branch_number, Some(1));
        assert!(row.code_destination().is_none());
        let error = editor.dispatch(Command::FollowBranch(2)).unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
        assert_eq!(editor.cursor(), start);
        assert!(editor.dispatch(Command::ReturnBranch).is_err());
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
        editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x110));
        assert_eq!(editor.mode(), ViewMode::Hex);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn arm_and_aarch64_register_branches_report_unavailable_runtime_state() {
    for (mode, bytes) in [
        (DecodeMode::Arm, [0x10, 0xff, 0x2f, 0xe1]),     // bx r0
        (DecodeMode::Arm, [0x00, 0xf0, 0x90, 0xe5]),     // ldr pc, [r0]
        (DecodeMode::Aarch64, [0x00, 0x01, 0x1f, 0xd6]), // br x8
        (DecodeMode::Aarch64, [0x10, 0x09, 0x1f, 0xd7]), // braa x8, x16
        (DecodeMode::Aarch64, [0x1f, 0x09, 0x3f, 0xd6]), // blraaz x8
        (DecodeMode::Aarch64, [0xff, 0x0f, 0x5f, 0xd6]), // retab
        (DecodeMode::Aarch64, [0x1f, 0x00, 0x00, 0x55]), // retaasppc #0
        (DecodeMode::Aarch64, [0x3f, 0x00, 0x20, 0x55]), // retabsppc #-4
        (DecodeMode::Aarch64, [0xe8, 0x0b, 0x5f, 0xd6]), // retaasppcr x8
        (DecodeMode::Aarch64, [0xfe, 0x0f, 0x5f, 0xd6]), // retabsppcr x30
        (DecodeMode::Aarch64, [0xe0, 0x03, 0x9f, 0xd6]), // eret
        (DecodeMode::Aarch64, [0xff, 0x0b, 0x9f, 0xd6]), // eretaa
        (DecodeMode::Aarch64, [0xff, 0x0f, 0x9f, 0xd6]), // eretab
    ] {
        let mut editor = raw(bytes.to_vec(), mode);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let row = &editor.code_rows(1).unwrap()[0];
        assert_eq!(row.instruction.status, DecodeStatus::Decoded);
        assert!(row.branch_number.is_none());
        let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
        assert!(
            error.to_string().contains("runtime register state"),
            "{mode}: {error}"
        );
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert_eq!(editor.decode_context().mode, Some(mode));
        assert!(editor.dispatch(Command::ReturnBranch).is_err());
    }
}

#[test]
fn thumb_literal_pc_into_nonfinal_it_slot_is_not_a_branch() {
    // ITT EQ, ldr.w pc, [pc, #8] in the first slot, NOP in the second.
    let bytes = vec![
        0x04, 0xbf, 0xdf, 0xf8, 0x08, 0xf0, 0x00, 0xbf, 0, 0, 0, 0, 0x15, 0, 0, 0, 0, 0, 0, 0, 0,
        0xbf,
    ];
    let mut editor = raw(bytes, DecodeMode::Thumb);
    let rows = editor.code_rows(2).unwrap();
    assert_eq!(rows[1].instruction.status, DecodeStatus::InvalidEncoding);
    assert!(rows[1].operand.is_none());
    assert!(rows[1].branch_target().is_none());
}

#[test]
fn arm_elf_data_order_is_independent_of_a32_and_thumb_instruction_order() {
    for (code, flags, order) in [
        (ARM_BE32, 0x0500_0200, Endian::Big),
        (ARM_BE8, 0x0580_0200, Endian::Little),
    ] {
        let mut editor = editor(arm_msb_elf(code, flags, 0x10000, 2));
        editor.dispatch(Command::GotoEntry).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x100));
        let image = editor.executable().unwrap();
        assert_eq!(image.endian, Endian::Big);
        let field = image
            .fields
            .iter()
            .find(|field| field.name == "ELF.Flags")
            .unwrap();
        assert_eq!(field.value, u64::from(flags));
        assert_eq!(field.range.offset, FileOffset::new(36));
        assert_eq!(editor.decode_context().endian, order);
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[0].instruction.text, "rev r0, r1");
        assert_eq!(rows[0].instruction.bytes(), &code[..4]);
        assert_eq!(rows[1].instruction.text, "blx 0x10010");
        let origin = crate::BookmarkViewport {
            top: FileOffset::new(0xfc),
            column: 0,
        };
        editor.set_navigation_viewport(origin);
        assert_eq!(
            editor.dispatch(Command::FollowBranch(1)).unwrap(),
            Effect::PositionViewport(FileOffset::new(0x110))
        );
        assert_eq!(editor.cursor(), FileOffset::new(0x110));
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
        assert_eq!(editor.decode_context().endian, order);
        let rows = editor.code_rows(6).unwrap();
        assert_eq!(rows[1].instruction.text, "addne r0, r0, 0x1");
        assert_eq!(rows[2].instruction.text, "movne.w r1, 0x80");
        assert_eq!(rows[2].instruction.bytes(), &code[0x14..0x18]);
        assert_eq!(rows[4].instruction.text, "beq 0x1001c");
        assert_eq!(
            editor.dispatch(Command::ReturnBranch).unwrap(),
            Effect::RestoreNavigation(origin)
        );
        assert_eq!(editor.cursor(), FileOffset::new(0x100));
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
        assert_eq!(editor.decode_context().endian, order);
        editor
            .dispatch(Command::SetEndian(Some(Endian::Big)))
            .unwrap();
        assert_eq!(editor.decode_context().endian, Endian::Big);
        editor.dispatch(Command::SetEndian(None)).unwrap();
        assert_eq!(editor.decode_context().endian, order);
        assert_eq!(
            editor.code_rows(1).unwrap()[0].instruction.text,
            "rev r0, r1"
        );
        assert!(!editor.document().is_dirty());

        let mut thumb_entry = self::editor(arm_msb_elf(code, flags, 0x10011, 3));
        let rows = thumb_entry
            .code_viewport(FileOffset::new(0x118), 2)
            .unwrap();
        assert_eq!(thumb_entry.decode_context().endian, order);
        assert_eq!(rows[0].instruction.text, "lsreq r3, r3, 0x1");
        assert_eq!(rows[1].instruction.text, "beq 0x1001c");
        assert!(!rows[0].thumb_it_unknown);
    }
}

// LLVM MC 23.1.6 and LLD emit these four mapping boundaries for a mixed
// .text section. The inline word retains its big-endian data order in BE8.
fn arm_elf_with_mapping_symbols(file_type: u16) -> Vec<u8> {
    const STRINGS: &[u8] = b"\0$a\0$t.thumb\0$d\0$a.end\0";
    let (mut code, suffix, flags) = if file_type == 1 {
        (
            ARM_BE32.to_vec(),
            [0xbf, 0x00, 0xe7, 0xff, 0xbf, 0x00, 0xe3, 0x20, 0xf0, 0],
            0x0500_0200,
        )
    } else {
        (
            ARM_BE8.to_vec(),
            [0x00, 0xbf, 0xe7, 0xff, 0xbf, 0x00, 0x00, 0xf0, 0x20, 0xe3],
            0x0580_0200,
        )
    };
    code.extend_from_slice(&suffix);
    let mut bytes = arm_msb_elf(&code, flags, 0x10000, file_type);
    bytes.resize(0x2a0, 0);
    let base = if file_type == 1 { 0u32 } else { 0x10000 };
    if file_type == 1 {
        bytes[24..32].fill(0); // No entry or program-header table in the object.
        bytes[44..46].fill(0);
    }
    bytes[32..36].copy_from_slice(&0x200u32.to_be_bytes());
    bytes[46..48].copy_from_slice(&40u16.to_be_bytes());
    bytes[48..50].copy_from_slice(&4u16.to_be_bytes());
    for (section, fields) in [
        (1, [1u32, 6, base, 0x100, code.len() as u32, 0, 0, 4, 0]),
        (2, [2, 0, 0, 0x130, 80, 3, 5, 4, 16]),
        (3, [3, 0, 0, 0x180, STRINGS.len() as u32, 0, 0, 1, 0]),
    ] {
        for (index, field) in fields.into_iter().enumerate() {
            let at = 0x200 + section * 40 + (index + 1) * 4;
            bytes[at..at + 4].copy_from_slice(&field.to_be_bytes());
        }
    }
    for (index, (name, value)) in [(1u32, 0), (4, 0x10), (13, 0x20), (16, 0x24)]
        .into_iter()
        .enumerate()
    {
        let at = 0x140 + index * 16;
        bytes[at..at + 4].copy_from_slice(&name.to_be_bytes());
        bytes[at + 4..at + 8].copy_from_slice(&(base + value).to_be_bytes());
        bytes[at + 14..at + 16].copy_from_slice(&1u16.to_be_bytes());
    }
    bytes[0x180..0x180 + STRINGS.len()].copy_from_slice(STRINGS);
    bytes
}

#[test]
fn arm_pe_literal_slot_and_thumb_destination_are_separate_and_revalidated() {
    let mut editor = editor(crate::pe_directory_fixture::arm_literal_branch());
    let instruction = FileOffset::new(0x200);
    let slot = FileOffset::new(0x204);
    let target = FileOffset::new(0x208);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(instruction)).unwrap();
    editor.refresh_analysis();
    let context = editor.decode_context();
    assert_eq!(context.mode, Some(DecodeMode::Thumb));
    editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
    assert_eq!((editor.mode(), editor.cursor()), (ViewMode::Hex, slot));
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(
        (editor.mode(), editor.cursor()),
        (ViewMode::Code, instruction)
    );
    editor.dispatch(Command::FollowBranch(2)).unwrap();
    assert_eq!(editor.cursor(), target);
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), instruction);
    assert_eq!(editor.decode_context(), context);

    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(slot, &0x401008_u32.to_le_bytes())
        .unwrap();
    let order = editor.navigation_order();
    let error = editor.dispatch(Command::FollowBranch(2)).unwrap_err();
    assert!(error.to_string().contains("Thumb state bit"), "{error}");
    assert_eq!(editor.cursor(), instruction);
    assert_eq!(editor.navigation_order(), order);
    editor.dispatch(Command::Undo).unwrap();
    editor.dispatch(Command::DiscardEdit).unwrap();
    editor.dispatch(Command::FollowBranch(2)).unwrap();
    assert_eq!(editor.cursor(), target);
    assert!(!editor.document().is_dirty());
}

#[test]
fn arm_pe_thumb_query_preserves_base_relocation_provenance_and_rejects_imports() {
    use crate::pe_directory_fixture::{arm_literal_branch, dword, word};
    let thumb_code = FileOffset::new(0x208);
    let expected_slot = FileOffset::new(0x204);
    let mut session = editor(arm_literal_branch());
    session.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    session.dispatch(Command::Goto(thumb_code)).unwrap();
    session.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        complete_reference_search(&mut session, 3),
        SearchProgress::Found(FileOffset::new(0x200))
    );
    let branch = session.reference_hit().unwrap();
    assert_eq!(branch.kind, crate::ReferenceKind::Branch);
    assert_eq!(branch.destination, VirtualAddress::new(0x401008));
    session.dispatch(Command::NextReference).unwrap();
    assert_eq!(
        complete_reference_search(&mut session, 3),
        SearchProgress::Found(expected_slot)
    );
    let hit = session.reference_relocation().unwrap();
    assert_eq!(hit.source.offset, expected_slot);
    assert_eq!(hit.record.offset, FileOffset::new(0x408));
    assert_eq!(hit.destination, VirtualAddress::new(0x401008));
    assert_eq!(hit.bytes(), &0x401009_u32.to_le_bytes());

    for (second_patch, iat, expected_error) in [
        (0x2006, false, "checked HIGHLOW relocation"),
        (0, true, "runtime loader state"),
    ] {
        let mut bytes = arm_literal_branch();
        word(&mut bytes, 0x40a, second_patch);
        if iat {
            let directory = 0x98 + 96 + 12 * 8;
            dword(&mut bytes, directory, 0x1004);
            dword(&mut bytes, directory + 4, 4);
        }
        let mut editor = editor(bytes);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(0x200)))
            .unwrap();
        let order = editor.navigation_order();
        let error = editor.dispatch(Command::FollowBranch(2)).unwrap_err();
        assert!(error.to_string().contains(expected_error), "{error}");
        assert_eq!(editor.cursor(), FileOffset::new(0x200));
        assert_eq!(editor.navigation_order(), order);
        editor.dispatch(Command::Goto(thumb_code)).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        loop {
            match editor.step_search(5) {
                Ok(Some(SearchProgress::Pending { .. })) => continue,
                Err(Error::ReferenceScanIncomplete) if !iat => break,
                Ok(Some(SearchProgress::NotFound)) if iat => break,
                other => panic!("expected no published relocation, got {other:?}"),
            }
        }
        assert_eq!(editor.cursor(), thumb_code);
        assert!(editor.reference_relocation().is_none());
    }
}

#[test]
fn arm_pe_preserves_fixed_targets_and_refuses_unproven_loader_writes() {
    use crate::pe_directory_fixture::{arm_literal_branch, dword, word};
    for (second_patch, expected) in [
        (0x2002, "relocation overlaps the branch"),
        (0xf030, "metadata is incomplete"),
    ] {
        let mut bytes = arm_literal_branch();
        word(&mut bytes, 0x40a, second_patch);
        let mut editor = editor(bytes);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(0x200)))
            .unwrap();
        let error = editor.dispatch(Command::FollowBranch(2)).unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
        assert_eq!(editor.cursor(), FileOffset::new(0x200));
    }
    for stripped in [false, true] {
        let mut bytes = arm_literal_branch();
        let directory = 0x98 + 96 + 5 * 8;
        dword(&mut bytes, directory, 0);
        dword(&mut bytes, directory + 4, 0);
        if stripped {
            word(&mut bytes, 0x96, 1);
        }
        let mut editor = editor(bytes);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(0x200)))
            .unwrap();
        let result = editor.dispatch(Command::FollowBranch(2));
        assert_eq!(result.is_ok(), stripped, "{result:?}");
        assert_eq!(
            editor.cursor(),
            FileOffset::new(if stripped { 0x208 } else { 0x200 })
        );
    }
}

#[test]
fn arm_te_highlow_interworks_and_keeps_stripped_file_coordinates() {
    use crate::te_fixtures::{ENTRY, RELOCATION_TARGET, RELOCATIONS, put16, put32, te};
    let mut bytes = te(0x1c2);
    put32(&mut bytes, ENTRY, 0xe59f_f008); // A32 LDR PC at RVA 1010h reads RVA 1020h.
    put32(&mut bytes, RELOCATION_TARGET, 0x401029);
    put16(&mut bytes, RELOCATION_TARGET + 8, 0x4770); // Thumb BX LR at RVA 1028h.
    put16(&mut bytes, RELOCATIONS + 8, 0x3020);
    put16(&mut bytes, RELOCATIONS + 10, 0);
    let mut editor = editor(bytes);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
    editor.dispatch(Command::FollowBranch(2)).unwrap();
    assert_eq!(
        editor.cursor(),
        FileOffset::new((RELOCATION_TARGET + 8) as u64)
    );
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        complete_reference_search(&mut editor, 3),
        SearchProgress::Found(FileOffset::new(RELOCATION_TARGET as u64))
    );
    let hit = editor.reference_relocation().unwrap();
    assert_eq!(hit.destination, VirtualAddress::new(0x401028));
    assert_eq!(hit.record.offset, FileOffset::new((RELOCATIONS + 8) as u64));
    assert_eq!(hit.bytes(), &0x401029_u32.to_le_bytes());
}

#[test]
fn x86_coff_indirect_branches_check_base_writes_before_following() {
    use crate::pe_directory_fixture::{dword, sample, word};
    const SOURCE: FileOffset = FileOffset::new(0x200);
    const SLOT: FileOffset = FileOffset::new(0x230);
    const TARGET: FileOffset = FileOffset::new(0x250);

    for (machine, wide) in [(0x14c, false), (0x8664, true)] {
        for (extra, expected) in [
            (0, None),
            (0x2032, Some("checked full-width base relocation")),
            (
                0x2000,
                Some("base relocation overlaps the branch instruction"),
            ),
            (0xf030, Some("base relocation metadata is incomplete")),
        ] {
            let mut bytes = sample(machine);
            let table = 0x98 + if wide { 112 } else { 96 };
            bytes[table..table + 17 * 8].fill(0);
            bytes[0x200..].fill(0);
            dword(&mut bytes, table + 5 * 8, 0x1200);
            dword(&mut bytes, table + 5 * 8 + 4, 16);
            dword(&mut bytes, 0x400, 0x1000);
            dword(&mut bytes, 0x404, 16);
            bytes[0x200..0x202].copy_from_slice(&[0xff, 0x15]);
            if wide {
                dword(&mut bytes, 0x202, 0x2a); // RIP-relative call through RVA 1030h.
                put64(&mut bytes, 0x230, 0x401050);
                put64(&mut bytes, 0x240, 0x401050);
                word(&mut bytes, 0x40a, 0xa030);
                word(&mut bytes, 0x40c, 0xa040);
            } else {
                dword(&mut bytes, 0x202, 0x401030); // Absolute call through RVA 1030h.
                dword(&mut bytes, 0x230, 0x401050);
                dword(&mut bytes, 0x240, 0x401050);
                word(&mut bytes, 0x408, 0x3002); // Linker rebase of the call's address operand.
                word(&mut bytes, 0x40a, 0x3030);
                word(&mut bytes, 0x40c, 0x3040);
            }
            bytes[0x250] = 0xc3;
            word(&mut bytes, 0x40e, extra);

            let mut editor = editor(bytes);
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            editor.dispatch(Command::Goto(SOURCE)).unwrap();
            editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
            assert_eq!(editor.cursor(), SLOT);
            editor.dispatch(Command::ReturnBranch).unwrap();
            if let Some(expected) = expected {
                let error = editor.follow_unknown_destination(1);
                assert!(error.contains(expected), "{error}");
                assert_eq!(editor.cursor(), SOURCE);
            } else {
                editor.dispatch(Command::FollowBranch(1)).unwrap();
                assert_eq!(editor.cursor(), TARGET);
            }
            if extra == 0x2032 {
                editor.dispatch(Command::Goto(TARGET)).unwrap();
                editor.dispatch(Command::FindReferences).unwrap();
                assert_eq!(
                    complete_reference_search(&mut editor, 3),
                    SearchProgress::Found(FileOffset::new(0x240))
                );
                assert_eq!(
                    editor.reference_relocation().unwrap().record.offset,
                    FileOffset::new(0x40c)
                );
                editor.dispatch(Command::NextReference).unwrap();
                loop {
                    match editor.step_search(3) {
                        Ok(Some(SearchProgress::Pending { .. })) => continue,
                        Err(Error::ReferenceScanIncomplete) => break,
                        other => panic!("expected a partial relocation inventory, got {other:?}"),
                    }
                }
            }
        }
    }
}

#[test]
fn pe_relocation_reference_repeats_between_code_hits_and_hex_slots() {
    use crate::pe_directory_fixture::{dword, sample, word};
    let mut image = sample(0x14c);
    let target = FileOffset::new(0x2a0);
    image[0x200..0x2b0].fill(0x90);
    image[0x210] = 0xe9;
    dword(&mut image, 0x211, 0x2a0 - 0x215);
    word(&mut image, 0x40e, 0);
    word(&mut image, 0x410, 0);
    word(&mut image, 0x414, 0x3330);
    image[0x534..0x555].fill(0x90);
    image[0x550] = 0xe8;
    dword(&mut image, 0x551, (0x2a0i32 - 0x555) as u32);
    // 0x508 is unrelocated. 0x514 is a HIGHADJ record, not a full pointer.
    for slot in [0x508, 0x510, 0x514, 0x530] {
        dword(&mut image, slot, 0x4010a0);
    }
    let mut editor = editor(image);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(target)).unwrap();
    editor.clear_navigation_history();
    editor.dispatch(Command::FindReferences).unwrap();
    for (offset, record) in [
        (0x210, None),
        (0x510, Some(0x408)),
        (0x530, Some(0x414)),
        (0x550, None),
    ] {
        assert_eq!(
            complete_reference_search(&mut editor, 1),
            SearchProgress::Found(FileOffset::new(offset)),
        );
        if let Some(record) = record {
            let hit = editor.reference_relocation().unwrap();
            assert_eq!(hit.source.offset, FileOffset::new(offset));
            assert_eq!(hit.record.offset, FileOffset::new(record));
            assert_eq!(hit.destination, VirtualAddress::new(0x4010a0));
            assert_eq!(hit.bytes(), &0x4010a0u32.to_le_bytes());
            assert_eq!(editor.mode(), ViewMode::Hex);
            if offset == 0x510 {
                editor.dispatch(Command::ReturnNavigation).unwrap();
                assert_eq!(editor.mode(), ViewMode::Code);
                assert_eq!(editor.cursor(), FileOffset::new(0x210));
            }
        } else {
            assert!(editor.reference_relocation().is_none());
            assert_eq!(editor.mode(), ViewMode::Code);
        }
        editor.dispatch(Command::NextReference).unwrap();
    }
    assert_eq!(
        complete_reference_search(&mut editor, 1),
        SearchProgress::NotFound
    );
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.mode(), ViewMode::Hex);
    assert_eq!(editor.cursor(), FileOffset::new(0x530));
    assert!(!editor.document().is_dirty());
}

#[test]
fn repeat_f6_preserves_a_relocation_inside_the_instruction_hit() {
    use crate::pe_directory_fixture::overlapping_reference_sample;

    let mut image = overlapping_reference_sample();
    image[0x200..0x33b].fill(0x90);
    let mut editor = editor(image);
    let target = FileOffset::new(0x3f0);
    let instruction = FileOffset::new(0x33b);
    let pointer = FileOffset::new(0x33c);
    editor.dispatch(Command::Goto(target)).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        complete_reference_search(&mut editor, 4096),
        SearchProgress::Found(instruction)
    );
    assert_eq!(editor.mode(), ViewMode::Code);
    editor.dispatch(Command::NextReference).unwrap();
    assert_eq!(
        complete_reference_search(&mut editor, 4096),
        SearchProgress::Found(pointer)
    );
    assert_eq!(editor.mode(), ViewMode::Hex);
    assert_eq!(
        editor.reference_relocation().unwrap().record.offset,
        FileOffset::new(0x408)
    );
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), instruction);
    assert_eq!(editor.mode(), ViewMode::Code);
}

#[test]
fn repeat_f6_preserves_an_instruction_starting_inside_the_relocation_hit() {
    use crate::pe_directory_fixture::code_inside_relocation_sample;

    let mut editor = editor(code_inside_relocation_sample());
    let target = FileOffset::new(0x304);
    let slot = FileOffset::new(0x300);
    let branch = FileOffset::new(0x302);
    editor.dispatch(Command::Goto(target)).unwrap();
    editor.clear_navigation_history();
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        complete_reference_search(&mut editor, 3),
        SearchProgress::Found(slot)
    );
    assert_eq!(editor.mode(), ViewMode::Hex);
    assert_eq!(editor.reference_relocation().unwrap().source.offset, slot);
    editor.dispatch(Command::NextReference).unwrap();
    assert_eq!(
        complete_reference_search(&mut editor, 3),
        SearchProgress::Found(branch)
    );
    assert_eq!(editor.mode(), ViewMode::Code);
    assert!(editor.reference_relocation().is_none());
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), slot);
    assert_eq!(editor.mode(), ViewMode::Hex);
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), target);
}

#[test]
fn ready_reference_results_expire_on_edit_and_profile_changes() {
    enum Change {
        Edit,
        Mode,
    }
    for change in [Change::Edit, Change::Mode] {
        let mut data = vec![0x90; 64];
        data[5..7].copy_from_slice(&[0xeb, 0xf9]);
        let mut editor = raw(data, DecodeMode::X86_32);
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            editor.scan_search(MAX_READ_BYTES).unwrap(),
            Some(SearchProgress::Found(FileOffset::new(5)))
        );
        let retry = match change {
            Change::Edit => {
                editor
                    .document_mut()
                    .overwrite(FileOffset::new(5), &[0x90, 0x90])
                    .unwrap();
                SearchProgress::NotFound
            }
            Change::Mode => {
                editor
                    .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
                    .unwrap();
                SearchProgress::Found(FileOffset::new(5))
            }
        };
        assert!(matches!(editor.accept_search_result(), Err(_) | Ok(None)));
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert!(editor.reference_hit().is_none());
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(editor.step_search(MAX_READ_BYTES).unwrap(), Some(retry));
    }
}

#[test]
fn a_ready_relocation_reference_cannot_publish_after_its_slot_is_edited() {
    use crate::pe_directory_fixture::{dword, sample, word};
    let mut image = sample(0x14c);
    word(&mut image, 0x40e, 0);
    word(&mut image, 0x410, 0);
    dword(&mut image, 0x510, 0x4010a0);
    let mut editor = editor(image);
    let target = FileOffset::new(0x2a0);
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor.dispatch(Command::Goto(target)).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    for _ in 0..16 {
        let progress = editor.scan_search(MAX_READ_BYTES).unwrap().unwrap();
        if !matches!(progress, SearchProgress::Pending { .. }) {
            assert_eq!(progress, SearchProgress::Found(FileOffset::new(0x510)));
            break;
        }
    }
    assert!(editor.reference_relocation().is_none());
    assert_eq!(editor.cursor(), target);
    let document = editor.document_mut();
    document.overwrite(FileOffset::new(0x510), &[0]).unwrap();
    assert!(editor.accept_search_result().is_err());
    assert!(editor.reference_relocation().is_none());
    assert_eq!(editor.cursor(), target);
}

#[test]
fn pe_instruction_relocations_survive_a_full_structure_list() {
    for (machine, kind, prefix, width) in [(0x14c, "HIGHLOW", 1, 4), (0x8664, "DIR64", 2, 8)] {
        let (bytes, entry, record) = crate::pe_directory_fixture::many_base_relocations(machine);
        let mut editor = editor(bytes);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let at = FileOffset::new(entry as u64);
        let cursor = FileOffset::new(at.get() + prefix + width - 1);
        editor.dispatch(Command::Goto(cursor)).unwrap();
        editor.code_viewport(at, 2).unwrap();
        let query = editor.instruction_relocations().unwrap();
        assert!(!query.incomplete, "{kind}");
        let hits = editor
            .instruction_relocation_rows(query)
            .collect::<Vec<_>>();
        assert_eq!(hits.len(), 1);
        let hit = hits[0];
        assert_eq!(hit.kind, kind);
        assert_eq!(hit.record.offset.get(), record as u64);
        assert_eq!(hit.write.offset.get(), entry as u64 + prefix);
        assert_eq!(hit.write.len, width);
        let image = editor.executable().unwrap();
        assert!(hit.selection.index >= crate::formats::MAX_FORMAT_RECORDS);
        let row = image.structure_record(hit.selection.index).unwrap();
        assert_eq!(row.target, Some(hit.write));
        assert_eq!(row.record, hit.record);
        assert!(row.name.ends_with(kind));
        editor.goto_instruction_relocation(hit.selection).unwrap();
        assert_eq!(
            (editor.mode(), editor.cursor()),
            (ViewMode::Hex, hit.record.offset)
        );
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!((editor.mode(), editor.cursor()), (ViewMode::Code, cursor));
        editor
            .document_mut()
            .overwrite(hit.record.offset, &[0, 0])
            .unwrap();
        assert_eq!(editor.instruction_relocation_rows(query).count(), 0);
        assert!(editor.goto_instruction_relocation(hit.selection).is_err());
    }
}

#[test]
fn pe_instruction_relocations_find_highlow_and_dir64_operand_writes() {
    use crate::pe_directory_fixture::{dword, sample, word};

    for (machine, prefix, width, encoding, optional_fixed) in [
        (0x14c, &[0xb8][..], 4, 0x30a1, 96),
        (0x8664, &[0x48, 0xb8][..], 8, 0xa0a2, 112),
    ] {
        let mut bytes = sample(machine);
        let entry = 0x2a0;
        let operand = entry + prefix.len();
        bytes[entry..operand].copy_from_slice(prefix);
        bytes[operand..operand + width].fill(0);
        dword(&mut bytes, 0x98 + optional_fixed + 5 * 8 + 4, 12);
        dword(&mut bytes, 0x404, 12);
        word(&mut bytes, 0x408, encoding);
        word(&mut bytes, 0x40a, 0);

        let mut editor = editor(bytes);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let cursor = FileOffset::new((operand + 1) as u64);
        editor.dispatch(Command::Goto(cursor)).unwrap();
        editor
            .code_viewport(FileOffset::new(entry as u64), 4)
            .unwrap();
        let query = editor.instruction_relocations().unwrap();
        assert!(!query.incomplete);
        assert_eq!(query.instruction.offset.get(), entry as u64);
        assert_eq!(query.instruction.len, (prefix.len() + width) as u64);

        let hits = editor
            .instruction_relocation_rows(query)
            .collect::<Vec<_>>();
        assert_eq!(hits.len(), 1);
        let hit = hits[0];
        assert_eq!(hit.record.offset, FileOffset::new(0x408));
        assert_eq!(hit.write.offset.get(), operand as u64);
        assert_eq!(hit.write.len, width as u64);
        editor
            .dispatch(Command::GotoInstructionRelocation(hit.selection))
            .unwrap();
        assert_eq!(editor.mode(), ViewMode::Hex);
        assert_eq!(editor.cursor(), FileOffset::new(0x408));
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(editor.cursor(), cursor);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn pe_relocation_reference_excludes_ambiguous_and_incomplete_tables() {
    use crate::pe_directory_fixture::{dword, sample, word};
    for trailing_size in [None, Some(7)] {
        let mut bytes = sample(0x14c);
        dword(&mut bytes, 0x510, 0x4010a0);
        word(&mut bytes, 0x40e, 0);
        word(&mut bytes, 0x410, 0);
        if let Some(size) = trailing_size {
            let directory = 0x98 + 96 + 5 * 8;
            dword(&mut bytes, directory + 4, 32);
            dword(&mut bytes, 0x418, 0x1000);
            dword(&mut bytes, 0x41c, size);
        } else {
            // Distinct relocation words that both cover part of the same slot.
            word(&mut bytes, 0x416, 0x3311);
        }
        let mut editor = editor(bytes);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(0x2a0)))
            .unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        let error = loop {
            match editor.step_search(3) {
                Ok(Some(SearchProgress::Pending { .. })) => continue,
                Err(error) => break error,
                other => panic!("expected an incomplete scan, got {other:?}"),
            }
        };
        assert_eq!(
            error.to_string(),
            "Reference scan incomplete: analysis metadata unavailable"
        );
        assert!(editor.reference_relocation().is_none());
    }
}

#[test]
fn te_relocation_reference_reports_preferred_va_and_stripped_file_offset() {
    use crate::te_fixtures::{ENTRY, RELOCATION_TARGET, RELOCATIONS, put16, te32, te64};
    for (mut image, width) in [(te32(), 4), (te64(), 8)] {
        put16(&mut image, RELOCATIONS + 10, 0);
        let mut editor = editor(image);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(ENTRY as u64)))
            .unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            complete_reference_search(&mut editor, 2),
            SearchProgress::Found(FileOffset::new(RELOCATION_TARGET as u64)),
        );
        let hit = editor.reference_relocation().unwrap();
        assert_eq!(hit.bytes().len(), width);
        assert_eq!(hit.record.offset.get(), (RELOCATIONS + 8) as u64);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(ENTRY as u64));
    }
}

#[test]
fn elf_relocation_reference_honors_explicit_addends_and_data_endian() {
    use crate::elf_structure_fixtures as fixture;
    for (bits, big, machine, relative) in [
        (32, false, 3, 8),
        (64, false, 183, 1027),
        (64, true, 183, 1027),
    ] {
        let mut bytes = fixture::elf(bits, big, 3);
        fixture::put16(&mut bytes, 18, machine, big);
        let width = usize::from(bits / 8);
        let target = fixture::BASE + 0x2a0;
        let slot = fixture::TEXT + 8;
        let mut put_word = |at, value| {
            if bits == 32 {
                fixture::put32(&mut bytes, at, value as u32, big);
            } else {
                fixture::put64(&mut bytes, at, value, big);
            }
        };
        put_word(fixture::RELOCATIONS + width, relative);
        if bits == 32 {
            put_word(slot, target);
        } else {
            put_word(fixture::RELOCATIONS + 2 * width, target);
        }
        for at in [0x220, 0x220 + width, 0x230] {
            put_word(at, target);
        }
        let source_bytes = bytes[slot..slot + width].to_vec();
        let mut editor = editor(bytes);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(0x2a0)))
            .unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        for (at, record) in [
            (slot, fixture::RELOCATIONS),
            (0x220, fixture::RELR),
            (0x220 + width, fixture::RELR + width),
        ] {
            assert_eq!(
                complete_reference_search(&mut editor, 1),
                SearchProgress::Found(FileOffset::new(at as u64)),
            );
            let hit = editor.reference_relocation().unwrap();
            assert_eq!(hit.destination.get(), target);
            assert_eq!(hit.record.offset.get(), record as u64);
            if at == slot {
                assert_eq!(hit.bytes(), source_bytes);
            }
            editor.dispatch(Command::NextReference).unwrap();
        }
        assert_eq!(
            complete_reference_search(&mut editor, 1),
            SearchProgress::NotFound
        );
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn arm_reference_scan_matches_direct_branches_and_pc_relative_operands() {
    // Same-section labels assembled with LLVM MC (armv7-none-eabi and
    // aarch64-none-elf) and checked with llvm-objdump. No relocations.
    let arm = [
        0xea00_0001u32,
        0xe28f_0000,
        0xe51f_1004,
        0xe320_f000,
        0xe24f_200c,
    ];
    let thumb = [
        0xe006u16, 0xa003, 0xf20f, 0x0208, 0xf8df, 0x3004, 0x4c00, 0xbf00, 0xbf00, 0xf2af, 0x0504,
        0xf85f, 0x6008,
    ];
    let a64 = [
        0x1400_0004u32,
        0x1000_0060,
        0x5800_0041,
        0xd503_201f,
        0xd65f_03c0,
    ];
    for (mode, endian, bytes, target, hits) in [
        (
            DecodeMode::Arm,
            Endian::Little,
            arm.into_iter().flat_map(u32::to_le_bytes).collect(),
            12,
            &[0, 4, 8, 16][..],
        ),
        (
            DecodeMode::Arm,
            Endian::Big,
            arm.into_iter().flat_map(u32::to_be_bytes).collect(),
            12,
            &[0, 4, 8, 16][..],
        ),
        (
            DecodeMode::Thumb,
            Endian::Little,
            thumb.into_iter().flat_map(u16::to_le_bytes).collect(),
            16,
            &[0, 2, 4, 8, 12, 18, 22][..],
        ),
        (
            DecodeMode::Thumb,
            Endian::Big,
            thumb.into_iter().flat_map(u16::to_be_bytes).collect(),
            16,
            &[0, 2, 4, 8, 12, 18, 22][..],
        ),
        (
            DecodeMode::Aarch64,
            Endian::Little,
            a64.into_iter().flat_map(u32::to_le_bytes).collect(),
            16,
            &[0, 4, 8][..],
        ),
    ] {
        let mut editor = raw(bytes, mode);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::SetEndian(Some(endian))).unwrap();
        editor
            .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
            .unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(target)))
            .unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        for &offset in hits {
            assert_eq!(
                complete_reference_search(&mut editor, 1),
                SearchProgress::Found(FileOffset::new(offset)),
                "{mode:?} {endian:?} at {offset:#x}",
            );
            editor.dispatch(Command::NextReference).unwrap();
        }
        assert_eq!(
            complete_reference_search(&mut editor, 1),
            SearchProgress::NotFound
        );
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn thumb_reference_scan_preserves_it_state_across_work_chunks() {
    // ITT EQ, then a B to byte 8 in the first slot, where it is invalid.
    let bytes = vec![4, 0xbf, 1, 0xe0, 0, 0xbf, 0, 0xbf, 0, 0xbf];
    let mut editor = raw(bytes, DecodeMode::Thumb);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(FileOffset::new(8))).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        complete_reference_search(&mut editor, 1),
        SearchProgress::NotFound
    );
    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        complete_reference_search(&mut editor, 1),
        SearchProgress::Found(FileOffset::new(2)),
    );
}

#[test]
fn thumb_reference_navigation_uses_the_it_state_proven_during_the_scan() {
    let mut bytes = [0, 0xbf].repeat(32);
    // At 0x40, ITT EQ predicates the B at 0x44, whose destination is 0x48.
    // This block lies beyond the viewport's bounded lookbehind from byte zero.
    bytes.extend([4, 0xbf, 0, 0xbf, 0, 0xe0, 0, 0xbf, 0, 0xbf]);
    let source = FileOffset::new(0x44);
    let target = FileOffset::new(0x48);
    for (list, bytewise) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut editor = raw(bytes.clone(), DecodeMode::Thumb);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(target)).unwrap();
        if bytewise {
            editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
        }
        if list {
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: None,
                    raw_pointers: None,
                })
                .unwrap();
            let mut progress = ReferenceListProgress::Scanning;
            for _ in 0..bytes.len() {
                progress = editor.step_reference_list(1).unwrap();
                if progress != ReferenceListProgress::Scanning {
                    break;
                }
            }
            assert_eq!(progress, ReferenceListProgress::Complete);
            let hits = editor.reference_list().unwrap().hits();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].source.offset, source);
            assert_eq!(hits[0].bytes(), &[0, 0xe0]);
            editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
        } else {
            editor.dispatch(Command::FindReferences).unwrap();
            assert_eq!(
                complete_reference_search(&mut editor, 1),
                SearchProgress::Found(source),
            );
        }
        assert_eq!(editor.cursor(), source);
        let text = if bytewise { "b 0x48" } else { "beq 0x48" };
        let rows = editor.code_viewport(FileOffset::new(0x42), 2).unwrap();
        assert_eq!(rows[1].offset, source);
        assert_eq!(rows[1].instruction.text, text);
        let row = &editor.code_rows(1).unwrap()[0];
        assert_eq!(row.thumb_it_unknown, bytewise);
        assert_eq!(row.instruction.text, text);
        if list {
            editor.dispatch(Command::ReturnNavigation).unwrap();
            assert_eq!(editor.cursor(), target);
            assert_eq!(
                editor.reference_list().unwrap().hits()[0].source.offset,
                source
            );
            editor
                .document_mut()
                .overwrite(FileOffset::new(0x40), &[0x1c])
                .unwrap();
            assert!(editor.reference_list().is_none());
            editor.dispatch(Command::Goto(source)).unwrap();
            assert!(editor.code_rows(1).unwrap()[0].thumb_it_unknown);
            editor.dispatch(Command::Goto(target)).unwrap();
            if bytewise {
                editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
            }
            editor.dispatch(Command::FindReferences).unwrap();
            assert_eq!(
                complete_reference_search(&mut editor, 1),
                SearchProgress::Found(source),
            );
            let edited = &editor.code_rows(1).unwrap()[0];
            assert_eq!(edited.instruction.text, "bne 0x48");
            assert!(!edited.thumb_it_unknown);
        }
    }
}

#[test]
fn elf_reference_scan_loads_arm_mapping_symbols_from_hex() {
    for (target, adr, branch, inline_data, thumb_destination) in [
        (0x118, 0xe28f_0010, 0xe002, 0xe24f_0010, true),
        (0x124, 0xe28f_001c, 0xe008, 0xe24f_0004, false),
    ] {
        let mut bytes = arm_elf_with_mapping_symbols(2);
        // An A32 ADR and a Thumb B encode the same address. Only the first
        // target is Thumb code. A second apparent ADR lives in the data span.
        put32(&mut bytes, 0x100, adr);
        put16(&mut bytes, 0x110, branch);
        put32(&mut bytes, 0x120, inline_data);
        let mut editor = editor(bytes);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(target)))
            .unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            complete_reference_search(&mut editor, 1),
            SearchProgress::Found(FileOffset::new(0x100))
        );
        assert_eq!(editor.mode(), ViewMode::Code);
        editor.dispatch(Command::NextReference).unwrap();
        if thumb_destination {
            assert_eq!(
                complete_reference_search(&mut editor, 1),
                SearchProgress::Found(FileOffset::new(0x110))
            );
            assert_eq!(
                editor.code_rows(1).unwrap()[0].mode,
                Some(DecodeMode::Thumb)
            );
            editor.dispatch(Command::NextReference).unwrap();
        }
        assert_eq!(
            complete_reference_search(&mut editor, 1),
            SearchProgress::NotFound
        );
    }
}

#[test]
fn arm_elf_reference_list_reports_the_selected_mapping_boundaries() {
    let mut bytes = arm_elf_with_mapping_symbols(2);
    // Two code references to 0x118 and a matching ADR encoding in inline data.
    put32(&mut bytes, 0x100, 0xe28f_0010);
    put16(&mut bytes, 0x110, 0xe002);
    put32(&mut bytes, 0x120, 0xe24f_0010);
    let mut editor = editor(bytes);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(0x118)))
        .unwrap();

    let scan = |editor: &mut Editor<MemorySource>, scope| {
        editor
            .dispatch(Command::OpenReferenceList {
                scope: Some(scope),
                raw_pointers: None,
            })
            .unwrap();
        let progress = (0..256)
            .map(|_| editor.step_reference_list(3).unwrap())
            .find(|progress| *progress != ReferenceListProgress::Scanning);
        assert_eq!(progress, Some(ReferenceListProgress::Complete));
        let list = editor.reference_list().unwrap();
        (list.query(), list.hits().to_vec())
    };
    for scope in [ReferenceScope::Image, ReferenceScope::Region] {
        let (query, hits) = scan(&mut editor, scope);
        assert_eq!(query.scope, scope);
        assert_eq!(query.source_modes(), &[DecodeMode::Arm, DecodeMode::Thumb]);
        assert_eq!(query.source_profile_label(), "arm/thumb");
        assert_eq!(
            hits.iter()
                .map(|hit| (hit.source.offset.get(), hit.instruction_mode, hit.kind))
                .collect::<Vec<_>>(),
            [
                (0x100, Some(DecodeMode::Arm), ReferenceKind::PcRelative),
                (0x110, Some(DecodeMode::Thumb), ReferenceKind::Branch),
            ],
        );
        assert_eq!(
            query.instruction_starts(),
            "ISA alignment at scope, mapped and ELF symbol bounds (skip marked data)",
        );
    }

    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
    let (query, hits) = scan(&mut editor, ReferenceScope::Region);
    assert!(query.bytewise);
    assert_eq!(
        query.instruction_starts(),
        "Byte starts within mapped and ELF symbol bounds (skip marked data)",
    );
    assert!(hits.iter().any(|hit| hit.source.offset.get() == 0x110));
    assert!(
        hits.iter()
            .all(|hit| !(0x120..0x124).contains(&hit.source.offset.get()))
    );
    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();

    for (offset, len, source_mode, label, boundary) in [
        (0x110, 0x10, Some(DecodeMode::Thumb), "thumb", true),
        (0x112, 0x0e, Some(DecodeMode::Thumb), "thumb", true),
        (0x121, 3, None, "data only", true),
        (0x124, 4, Some(DecodeMode::Arm), "arm", true),
        (0x128, 4, Some(DecodeMode::Arm), "arm", false),
    ] {
        let range = crate::formats::FileRange {
            offset: FileOffset::new(offset),
            len,
        };
        editor.dispatch(Command::SelectFileBlock(range)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(0x118)))
            .unwrap();
        let (query, hits) = scan(&mut editor, ReferenceScope::Selection);
        assert_eq!(query.range, range);
        assert_eq!(query.source_modes(), source_mode.as_slice());
        assert_eq!(query.source_profile_label(), label);
        assert_eq!(query.instruction_starts().contains("ELF"), boundary);
        if source_mode.is_none() {
            assert_eq!(
                query.instruction_starts(),
                "ELF-marked data (no instruction starts)"
            );
            assert!(!query.classes().contains("Branch"));
            assert!(query.classes().starts_with("Relocation"));
            assert!(hits.is_empty());
        }
    }

    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::Arm)))
        .unwrap();
    let (query, hits) = scan(&mut editor, ReferenceScope::Region);
    assert_eq!(query.source_modes(), &[DecodeMode::Arm]);
    assert_eq!(
        query.instruction_starts(),
        "ISA alignment at scope and mapped bounds"
    );
    assert!(hits.iter().any(|hit| hit.source.offset.get() == 0x120));
}

#[test]
fn arm_elf_reference_scan_does_not_fall_back_after_mapping_metadata_failure() {
    let target = FileOffset::new(0x118);
    for (field, value) in [
        (0x250 + 36, 8),          // Undersized symbol entries.
        (0x250 + 20, 16385 * 16), // Symbol inventory above its explicit limit.
        (0x154, 0x10011),         // Unaligned $t mapping.
        (0x164, 0x10010),         // Conflicting $d and $t mappings.
    ] {
        let mut bytes = arm_elf_with_mapping_symbols(2);
        // Checked by the intact mapping table: A32 ADR, Thumb B, then an
        // apparent A32 ADR in data. Both ADR words point at the same target.
        put32(&mut bytes, 0x100, 0xe28f_0010);
        put16(&mut bytes, 0x110, 0xe002);
        put32(&mut bytes, 0x120, 0xe24f_0010);
        bytes[field..field + 4].copy_from_slice(&u32::to_be_bytes(value));

        let mut editor = editor(bytes);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(target)).unwrap();
        let initial_order = editor.navigation_order();
        for bytewise in [false, true] {
            if bytewise {
                editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
            }
            editor.dispatch(Command::FindReferences).unwrap();
            let result = (0..256)
                .map(|_| editor.step_search(3))
                .find(|step| !matches!(step, Ok(Some(SearchProgress::Pending { .. }))));
            assert!(
                matches!(result, Some(Err(Error::ReferenceArmMappingsIncomplete))),
                "{result:?}"
            );
            assert_eq!(editor.cursor(), target);
            assert_eq!(editor.navigation_order(), initial_order);

            editor
                .dispatch(Command::OpenReferenceList {
                    scope: Some(ReferenceScope::Region),
                    raw_pointers: None,
                })
                .unwrap();
            let progress = (0..256)
                .map(|_| editor.step_reference_list(3).unwrap())
                .find(|progress| *progress != ReferenceListProgress::Scanning);
            assert_eq!(progress, Some(ReferenceListProgress::Incomplete));
            let list = editor.reference_list().unwrap();
            assert!(list.hits().is_empty());
            assert!(list.query().source_modes().is_empty());
            assert_eq!(list.query().source_profile_label(), "no checked code");
            assert_eq!(
                list.incomplete_reason(),
                Some("Incomplete ARM ELF mapping symbols")
            );
        }

        // An explicitly requested A32 scan can still inspect the same bytes.
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::Arm)))
            .unwrap();
        editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            complete_reference_search(&mut editor, 3),
            SearchProgress::Found(FileOffset::new(0x100)),
        );
    }

    // Stripping the section table is legitimate and leaves the default profile
    // usable for reference searches.
    let mut stripped = arm_elf_with_mapping_symbols(2);
    stripped[32..36].fill(0);
    stripped[48..50].fill(0);
    put32(&mut stripped, 0x100, 0xe28f_0010);
    let mut stripped = editor(stripped);
    stripped.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    stripped.dispatch(Command::Goto(target)).unwrap();
    stripped.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        complete_reference_search(&mut stripped, 3),
        SearchProgress::Found(FileOffset::new(0x100)),
    );
}

#[test]
fn arm_elf_reference_scan_preserves_verified_code_and_relocations_with_partial_symbols() {
    let target = FileOffset::new(0x118);
    let mut bytes = arm_elf_with_mapping_symbols(2);
    put32(&mut bytes, 0x100, 0xe28f_0010);
    put16(&mut bytes, 0x110, 0xe002);
    put32(&mut bytes, 0x120, 0xe24f_0010);

    // Keep the original symbol table, then add a second, malformed compressed one.
    // Back a PT_DYNAMIC segment and a BE32 R_ARM_RELATIVE word independently.
    bytes.resize(0x380, 0);
    bytes[44..46].copy_from_slice(&3u16.to_be_bytes());
    bytes[48..50].copy_from_slice(&5u16.to_be_bytes());
    for (at, words) in [
        (0x54, [1u32, 0x300, 0x11000, 0x11000, 0x80, 0x80, 6, 0x100]),
        (0x74, [2, 0x310, 0x11010, 0x11010, 0x20, 0x20, 6, 4]),
    ] {
        for (index, word) in words.into_iter().enumerate() {
            let at = at + index * 4;
            bytes[at..at + 4].copy_from_slice(&word.to_be_bytes());
        }
    }
    for (at, word) in [
        (0x2a4, 2u32),
        (0x2a8, 0x800),
        (0x2b0, 0x1c0),
        (0x2b4, 16),
        (0x2b8, 3),
        (0x2bc, 1),
        (0x2c0, 4),
        (0x2c4, 16),
        (0x300, 0x10018),
        (0x310, 17),
        (0x314, 0x11040),
        (0x318, 18),
        (0x31c, 8),
        (0x320, 19),
        (0x324, 8),
        (0x340, 0x11000),
        (0x344, 23),
    ] {
        bytes[at..at + 4].copy_from_slice(&word.to_be_bytes());
    }

    let mut editor = editor(bytes);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(target)).unwrap();
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: None,
        })
        .unwrap();
    let progress = (0..512)
        .map(|_| editor.step_reference_list(8).unwrap())
        .find(|progress| *progress != ReferenceListProgress::Scanning);
    assert_eq!(progress, Some(ReferenceListProgress::Incomplete));
    let list = editor.reference_list().unwrap();
    assert_eq!(
        list.incomplete_reason(),
        Some("Incomplete ARM ELF mapping symbols")
    );
    assert_eq!(
        list.query().source_modes(),
        &[DecodeMode::Arm, DecodeMode::Thumb]
    );
    assert_eq!(
        list.hits()
            .iter()
            .map(|hit| hit.source.offset.get())
            .collect::<Vec<_>>(),
        [0x100, 0x110, 0x300],
    );
    let relocation = &list.hits()[2];
    let ReferenceKind::Relocation { record } = relocation.kind else {
        panic!("expected the checked data relocation");
    };
    assert_eq!(record.offset, FileOffset::new(0x340));
    assert_eq!(relocation.bytes(), &[0, 1, 0, 0x18]);
    editor.dispatch(Command::FollowReferenceHit(2)).unwrap();
    assert_eq!(
        (editor.mode(), editor.cursor()),
        (ViewMode::Hex, FileOffset::new(0x300))
    );
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), target);
    assert!(!editor.document().is_dirty());
}

#[test]
fn arm_elf_mapping_symbols_select_rows_and_never_decode_inline_data() {
    for file_type in [1, 2] {
        let specimen = arm_elf_with_mapping_symbols(file_type);
        let mut editor = editor(specimen);
        editor
            .dispatch(Command::Goto(FileOffset::new(0x100)))
            .unwrap();
        let rows = editor.code_rows(14).unwrap();
        assert_eq!(rows[0].mode, Some(DecodeMode::Arm));
        assert_eq!(rows[0].instruction.text, "rev r0, r1");
        assert_eq!(rows[4].offset, FileOffset::new(0x110));
        assert_eq!(rows[4].mode, Some(DecodeMode::Thumb));
        assert_eq!(rows[4].instruction.text, "ittee ne");
        assert_eq!(rows[5].instruction.text, "addne r0, r0, 0x1");
        assert_eq!(rows[6].instruction.text, "movne.w r1, 0x80");
        assert_eq!(rows[7].instruction.text, "lsreq r3, r3, 0x1");
        assert_eq!(rows[11].offset, FileOffset::new(0x120));
        assert_eq!(rows[11].mode, None);
        assert_eq!(rows[11].instruction.status, DecodeStatus::Data);
        assert_eq!(rows[11].instruction.bytes(), &[0xe7, 0xff, 0xbf, 0]);
        assert_eq!(rows[11].branch_target(), None);
        assert_eq!(rows[12].mode, Some(DecodeMode::Arm));
        assert_eq!(rows[12].instruction.text, "nop");
        assert_eq!(rows[13].offset, FileOffset::new(0x128));
        assert_ne!(rows[13].instruction.status, DecodeStatus::Data);
    }
}

#[test]
fn arm_elf_decode_does_not_read_an_instruction_through_a_data_boundary() {
    let mut specimen = arm_elf_with_mapping_symbols(2);
    // Put the data marker between the halfwords of a Thumb32 MOV. The first
    // halfword is truncated code and the second belongs to the data span.
    specimen[0x167] = 0x16;
    let mut editor = editor(specimen);
    editor
        .dispatch(Command::Goto(FileOffset::new(0x114)))
        .unwrap();
    let rows = editor.code_rows(2).unwrap();
    assert_eq!(rows[0].instruction.status, DecodeStatus::Truncated);
    assert_eq!(rows[0].instruction.bytes(), &[0x4f, 0xf0]);
    assert_eq!(rows[1].offset, FileOffset::new(0x116));
    assert_eq!(rows[1].instruction.status, DecodeStatus::Data);
    assert_eq!(&rows[1].instruction.bytes()[..2], &[0x80, 0x01]);
    assert_eq!(rows[0].branch_target(), None);
    assert_eq!(rows[1].branch_target(), None);
}

#[test]
fn arm_elf_mapping_context_honors_overrides_and_refreshes_after_edits() {
    let specimen = arm_elf_with_mapping_symbols(2);
    let mut editor = editor(specimen);
    let arm_start = FileOffset::new(0x100);
    let thumb_start = FileOffset::new(0x110);
    let thumb_inside = FileOffset::new(0x118);
    editor.dispatch(Command::Goto(arm_start)).unwrap();
    editor.code_rows(4).unwrap();
    assert_eq!(
        editor.dispatch(Command::FollowBranch(1)).unwrap(),
        Effect::PositionViewport(thumb_start)
    );
    assert_eq!(editor.decode_mode_override(), None);
    let rows = editor.code_rows(10).unwrap();
    assert_eq!(rows[7].instruction.status, DecodeStatus::Data);
    assert_eq!(rows[8].mode, Some(DecodeMode::Arm));
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), arm_start);
    editor.dispatch(Command::Goto(thumb_inside)).unwrap();
    let rows = editor.code_rows(1).unwrap();
    assert_eq!(rows[0].instruction.text, "lsreq r3, r3, 0x1");
    assert!(!rows[0].thumb_it_unknown);
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::Arm)))
        .unwrap();
    let rows = editor.code_rows(3).unwrap();
    assert!(rows.iter().all(|row| row.mode == Some(DecodeMode::Arm)));
    assert!(
        rows.iter()
            .all(|row| row.instruction.status != DecodeStatus::Data)
    );
    editor.dispatch(Command::SetDecodeMode(None)).unwrap();
    assert_eq!(
        editor.code_rows(1).unwrap()[0].mode,
        Some(DecodeMode::Thumb)
    );

    editor.dispatch(Command::BeginEdit).unwrap();
    // Move the Thumb marker onto the first ARM marker. The conflicting section
    // then has no trustworthy mapping partition, even for later bytes.
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x157), &[0])
        .unwrap();
    assert_eq!(editor.code_rows(1).unwrap()[0].mode, Some(DecodeMode::Arm));
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(
        editor.code_rows(1).unwrap()[0].instruction.text,
        "lsreq r3, r3, 0x1"
    );
    assert!(!editor.document().is_dirty());
}

#[test]
fn editing_and_undoing_elf_be8_flags_refreshes_instruction_order() {
    let mut editor = editor(arm_msb_elf(ARM_BE8, 0x0580_0200, 0x10000, 2));
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(
        editor.code_rows(1).unwrap()[0].instruction.text,
        "rev r0, r1"
    );
    assert_eq!(editor.decode_context().endian, Endian::Little);

    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(37), &[0])
        .unwrap();
    let changed = editor.code_rows(1).unwrap();
    assert_eq!(editor.decode_context().endian, Endian::Big);
    assert_eq!(changed[0].instruction.bytes(), &ARM_BE8[..4]);
    assert_ne!(changed[0].instruction.text, "rev r0, r1");

    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(
        editor.code_rows(1).unwrap()[0].instruction.text,
        "rev r0, r1"
    );
    assert_eq!(editor.decode_context().endian, Endian::Little);
    assert!(!editor.document().is_dirty());
}

#[test]
fn arm_be8_flag_on_a_relocatable_elf_keeps_section_storage_order() {
    let mut editor = editor(arm_msb_elf(ARM_BE32, 0x0580_0200, 0x10000, 1));
    editor.dispatch(Command::GotoEntry).unwrap();
    let rows = editor.code_rows(1).unwrap();
    assert_eq!(rows[0].instruction.text, "rev r0, r1");
    assert_eq!(editor.decode_context().endian, Endian::Big);
    assert!(
        editor
            .executable()
            .unwrap()
            .notes
            .iter()
            .any(|note| note.contains("ARM BE8 requires"))
    );
}

#[test]
fn changing_arm_revision_discards_it_context_and_stale_branch_destinations() {
    use crate::instructions::ArmRevision;

    let mut editor = editor(arm_elf_with_mapping_symbols(2));
    let arm_start = FileOffset::new(0x100);
    let thumb_start = FileOffset::new(0x110);
    let thumb_inside = FileOffset::new(0x118);
    editor.dispatch(Command::Goto(arm_start)).unwrap();
    editor
        .dispatch(Command::SetArmRevision(Some(ArmRevision::V6T2)))
        .unwrap();
    editor.code_rows(3).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), thumb_start);
    assert_eq!(
        editor.decode_context().arm_revision,
        Some(ArmRevision::V6T2)
    );
    let rows = editor.code_rows(4).unwrap();
    assert_eq!(rows[1].instruction.text, "addne r0, r0, 0x1");
    assert_eq!(rows[2].instruction.text, "movne.w r1, 0x80");

    editor
        .dispatch(Command::SetArmRevision(Some(ArmRevision::V6)))
        .unwrap();
    assert!(editor.dispatch(Command::ReturnBranch).is_err());
    assert_eq!(editor.cursor(), thumb_start);
    let rows = editor.code_rows(4).unwrap();
    assert_eq!(rows[0].instruction.status, DecodeStatus::Unsupported);
    assert!(rows.iter().all(|row| !row.thumb_it_unknown));
    assert_eq!(rows[1].instruction.text, "adds r0, r0, 0x1");
    assert_eq!(rows[2].instruction.status, DecodeStatus::Unsupported);
    assert_eq!(rows[2].instruction.bytes(), &[0x4f, 0xf0]);
    assert!(rows[2].branch_target().is_none());
    assert_eq!(rows[3].offset, FileOffset::new(0x116));
    assert_eq!(rows[3].instruction.bytes(), &[0x80, 0x01]);
    editor.dispatch(Command::Goto(thumb_inside)).unwrap();
    assert_eq!(
        editor.code_rows(1).unwrap()[0].instruction.text,
        "lsrs r3, r3, 0x1"
    );
    editor.dispatch(Command::SetArmRevision(None)).unwrap();
    assert_eq!(
        editor.code_rows(1).unwrap()[0].instruction.text,
        "lsreq r3, r3, 0x1"
    );
    assert!(!editor.document().is_dirty());
}

#[test]
fn malformed_thumb_it_does_not_invent_conditions_or_branch_targets() {
    for (bytes, problem) in [
        (&[0x0c, 0xbf, 0x08, 0xbf, 0x40, 0x1c][..], "nested Thumb IT"),
        (
            &[0x0c, 0xbf, 0x00, 0xe0, 0x40, 0x1c][..],
            "before the final",
        ),
    ] {
        let mut editor = raw(bytes.to_vec(), DecodeMode::Thumb);
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[1].instruction.status, DecodeStatus::InvalidEncoding);
        assert_eq!(rows[1].instruction.bytes(), &bytes[2..4]);
        assert!(rows[1].instruction.text.contains(problem));
        assert!(rows[1].branch_target().is_none());
        assert_eq!(rows[2].instruction.text, "adds r0, r0, 0x1");
        assert!(rows[2].thumb_it_unknown);
    }

    let mut editor = raw(THUMB_IT.to_vec(), DecodeMode::Thumb);
    let rows = editor.code_viewport(FileOffset::new(6), 1).unwrap();
    assert!(rows[0].thumb_it_unknown);
    assert_ne!(rows[0].instruction.text, "movne.w r1, 0x80");
}

#[test]
fn code_view_at_a_large_offset_only_reads_bounded_instruction_windows() {
    #[derive(Debug)]
    struct LargeSource {
        read_bytes: usize,
    }
    impl ByteSource for LargeSource {
        fn len(&self) -> u64 {
            u64::MAX
        }
        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
            let count = out
                .len()
                .min((u64::MAX - offset.get()).min(out.len() as u64) as usize);
            out[..count].fill(0x90);
            self.read_bytes += count;
            Ok(count)
        }
    }
    let mut editor = Editor::new(Document::new(LargeSource { read_bytes: 0 }), true);
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
        .unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(1 << 40)))
        .unwrap();
    let rows = editor.code_rows(20).unwrap();
    assert_eq!(rows.len(), 20);
    assert_eq!(rows[0].offset.get(), 1 << 40);
    assert_eq!(rows[19].instruction.address.get(), (1 << 40) + 19);
    assert!(editor.document().source().read_bytes <= 20 * 15);

    let mut editor = editor.with_hiew_x86_decode();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    for height in [1, MAX_CODE_ROWS] {
        let start = editor.cursor();
        editor.code_viewport(start, height).unwrap();
        let before = editor.document().source().read_bytes;
        editor.dispatch(Command::MoveCode(-1)).unwrap();
        assert_eq!(editor.cursor().get(), start.get() - 15);
        assert!(editor.document().source().read_bytes - before <= height * 15);
    }
}

#[test]
fn assembly_uses_checked_mapped_and_raw_addresses_without_editing() {
    let original = pe32();
    let mut editor = editor(original.clone());
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0x200));
    assert_eq!(
        editor.assemble_at_cursor("jmp 401020").unwrap(),
        [vec![0xE9, 0x1B, 0, 0, 0]],
    );
    editor.dispatch(Command::Move(1)).unwrap();
    assert_eq!(
        editor.assemble_at_cursor("jmp 401020").unwrap(),
        [vec![0xE9, 0x1A, 0, 0, 0]],
    );
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.document().is_dirty());
    assert!(!editor.document_mut().undo().unwrap());

    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x140000000)))
        .unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
        .unwrap();
    assert_eq!(
        editor.assemble_at_cursor("jmps 00000001`40000220").unwrap(),
        [vec![0xEB, 0x1D]],
    );
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x201), &[0x80])
        .unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x202), &[0x81])
        .unwrap();
    assert!(editor.document_mut().undo().unwrap());
    let generation = editor.document().generation();
    let cursor = editor.cursor();
    let state = editor.document().patches().unwrap();
    assert!(matches!(
        editor.assemble_at_cursor("jmp missing_label"),
        Err(Error::Assembly(
            crate::assembly::AssemblyError::UnresolvedSymbol(_)
        ))
    ));
    assert!(editor.assemble_at_cursor("jmps 0").is_err());
    editor
        .dispatch(Command::SetEndian(Some(Endian::Big)))
        .unwrap();
    assert!(editor.assemble_at_cursor("nop").is_err());
    assert_eq!(editor.cursor(), cursor);
    assert!(editor.is_editing());
    assert!(editor.document().is_dirty());
    assert_eq!(editor.document().generation(), generation);
    assert_eq!(editor.document().patches().unwrap(), state);
    assert!(editor.document_mut().redo().unwrap());
    assert!(editor.document_mut().undo().unwrap());
    assert!(editor.document_mut().undo().unwrap());
    assert!(!editor.document_mut().undo().unwrap());
    let mut after = vec![0; original.len()];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut after)
        .unwrap();
    assert_eq!(after, original);
}

#[test]
fn aarch64_assembly_uses_mapped_and_raw_pcs_and_preserves_pending_edits() {
    use crate::assembly::AssemblyError;
    use aarch64_images::{ARM64_BASE, ARM64_CODE_OFFSET, arm64_elf};

    for big in [false, true] {
        let original = arm64_elf(big);
        let mut editor = editor(original.clone());
        let source = format!("b {:x}", ARM64_BASE + 0x18);
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(ARM64_CODE_OFFSET));
        assert_eq!(
            editor.assemble_at_cursor(&source).unwrap(),
            [[6, 0, 0, 0x14]]
        );
        editor.dispatch(Command::Move(4)).unwrap();
        assert_eq!(
            editor.assemble_at_cursor(&source).unwrap(),
            [[5, 0, 0, 0x14]]
        );
        assert_eq!(editor.document().generation(), 0);
        assert!(!editor.document().is_dirty());

        editor.dispatch(Command::SetRaw(true)).unwrap();
        editor
            .dispatch(Command::SetRawBase(VirtualAddress::new(ARM64_BASE)))
            .unwrap();
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::Aarch64)))
            .unwrap();
        assert_eq!(
            editor.assemble_at_cursor(&source).unwrap(),
            [[0xc5, 0xff, 0xff, 0x17]]
        );

        let cursor = editor.cursor();
        editor.dispatch(Command::BeginEdit).unwrap();
        // The rows of Edit have file offsets, and a dot marks an address.
        let source = format!("b .{:x}", ARM64_BASE + 0x18);
        assert_eq!(
            editor.assemble_at_cursor("b 18").unwrap(),
            [[0xc5, 0xff, 0xff, 0x17]]
        );
        editor.document_mut().overwrite(cursor, &[0x80]).unwrap();
        editor
            .document_mut()
            .overwrite(FileOffset::new(cursor.get() + 4), &[0x81])
            .unwrap();
        assert!(editor.document_mut().undo().unwrap());
        let generation = editor.document().generation();
        let patches = editor.document().patches().unwrap();
        assert!(matches!(
            editor.assemble_at_cursor("adrp x0, @missing"),
            Err(Error::Assembly(AssemblyError::UnresolvedSymbol(_)))
        ));
        assert!(matches!(
            editor.assemble_at_cursor("b .0"),
            Err(Error::Assembly(AssemblyError::OutOfRange(_)))
        ));
        assert_eq!(
            editor.assemble_at_cursor(&source).unwrap(),
            [[0xc5, 0xff, 0xff, 0x17]]
        );
        editor
            .dispatch(Command::SetEndian(Some(Endian::Big)))
            .unwrap();
        assert!(matches!(
            editor.assemble_at_cursor("nop"),
            Err(Error::Assembly(AssemblyError::UnsupportedProfile))
        ));
        assert_eq!(editor.cursor(), cursor);
        assert!(editor.is_editing());
        assert!(editor.document().is_dirty());
        assert_eq!(editor.document().generation(), generation);
        assert_eq!(editor.document().patches().unwrap(), patches);
        assert!(editor.document_mut().redo().unwrap());
        assert!(editor.document_mut().undo().unwrap());
        assert!(editor.document_mut().undo().unwrap());
        assert!(!editor.document_mut().undo().unwrap());
        let mut after = vec![0; original.len()];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut after)
            .unwrap();
        assert_eq!(after, original);
    }
}

#[test]
fn aarch64_elf_uses_instruction_order_and_only_follows_backed_operands() {
    use aarch64_images::{ARM64_BASE, ARM64_CODE_OFFSET, arm64_elf};

    for (big, data_order) in [(false, Endian::Little), (true, Endian::Big)] {
        let mut editor = editor(arm64_elf(big));
        let entry = FileOffset::new(ARM64_CODE_OFFSET);
        editor.dispatch(Command::GotoEntry).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        assert_eq!(editor.executable().unwrap().endian, data_order);
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Aarch64));
        assert_eq!(editor.decode_context().endian, Endian::Little);
        assert_eq!(editor.cursor(), entry);

        let rows = editor.code_viewport(entry, 5).unwrap();
        assert_eq!(
            rows[0].operand,
            Some(AddressOperand::Literal(VirtualAddress::new(
                ARM64_BASE + 0x20
            )))
        );
        assert_eq!(
            rows[1].operand,
            Some(AddressOperand::Literal(VirtualAddress::new(ARM64_BASE)))
        );
        assert_eq!(
            rows[2].operand,
            Some(AddressOperand::Memory(VirtualAddress::new(
                ARM64_BASE + 0x30
            )))
        );
        assert_eq!(
            rows[3].instruction.address_operand,
            Some(AddressOperand::Memory(VirtualAddress::new(
                ARM64_BASE + 0x50
            )))
        );
        assert_eq!(rows[3].operand, None);
        assert_eq!(rows[3].branch_number, None);
        assert_eq!(
            rows[4].instruction.direct_branch.unwrap().address.get(),
            ARM64_BASE + 0x18
        );

        let target = FileOffset::new(ARM64_CODE_OFFSET + 0x30);
        assert_eq!(
            editor.dispatch(Command::FollowBranch(3)).unwrap(),
            Effect::PositionViewport(target)
        );
        assert_eq!(editor.mode(), ViewMode::Hex);
        assert_eq!(editor.cursor(), target);
        assert_eq!(
            editor.dispatch(Command::ReturnBranch).unwrap(),
            Effect::PositionViewport(entry)
        );
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(editor.cursor(), entry);

        editor
            .dispatch(Command::SetEndian(Some(Endian::Big)))
            .unwrap();
        let rejected = &editor.code_rows(1).unwrap()[0];
        assert_eq!(rejected.instruction.status, DecodeStatus::Unsupported);
        assert_eq!(rejected.instruction.bytes(), &[0x00, 0x01, 0x00, 0x10]);
        editor.dispatch(Command::SetEndian(None)).unwrap();
        assert_eq!(
            editor.code_rows(1).unwrap()[0].instruction.status,
            DecodeStatus::Decoded
        );
    }
}

#[test]
fn raw_aarch64_operand_navigation_refreshes_after_edit_and_undo() {
    use aarch64_images::{ARM64_BASE, ARM64_CODE_OFFSET, arm64_elf};

    let mut editor = editor(arm64_elf(false).split_off(ARM64_CODE_OFFSET as usize));
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(ARM64_BASE)))
        .unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::Aarch64)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let entry = FileOffset::new(0);
    let original = VirtualAddress::new(ARM64_BASE + 0x30);
    let changed = VirtualAddress::new(ARM64_BASE + 0x20);
    assert_eq!(
        editor.code_viewport(entry, 4).unwrap()[2].operand,
        Some(AddressOperand::Memory(original))
    );
    assert_eq!(editor.code_rows(4).unwrap()[3].operand, None);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(8), &[0xc3, 0x00, 0x00, 0x58])
        .unwrap();
    assert_eq!(
        editor.code_viewport(entry, 4).unwrap()[2].operand,
        Some(AddressOperand::Memory(changed))
    );
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(
        editor.code_viewport(entry, 4).unwrap()[2].operand,
        Some(AddressOperand::Memory(original))
    );
    assert!(!editor.document().is_dirty());
    editor.dispatch(Command::DiscardEdit).unwrap();
    assert_eq!(
        editor.dispatch(Command::FollowBranch(3)).unwrap(),
        Effect::PositionViewport(FileOffset::new(0x30))
    );
}

#[test]
fn jump_table_caps_labels_and_keeps_duplicate_destinations_shared() {
    let mut editor = raw(
        vec![
            0xeb, 6, 0xeb, 4, 0xeb, 4, 0xeb, 4, 0xc3, 0xcc, 0xc3, 0xcc, 0xc3,
        ],
        DecodeMode::X86_32,
    );
    editor.set_jump_table("zQr".parse().unwrap());
    let rows = editor.code_rows(6).unwrap();
    assert_eq!(
        rows.iter()
            .take(4)
            .map(|row| (row.branch_number, row.branch_label))
            .collect::<Vec<_>>(),
        [
            (Some(1), Some('Q')),
            (Some(1), Some('Q')),
            (Some(2), Some('R')),
            (None, None),
        ]
    );
    assert!(editor.dispatch(Command::FollowBranch(3)).is_err());
    assert_eq!(editor.cursor().get(), 0);
    let table = editor.jump_table();
    editor.dispatch(table.command('r').unwrap()).unwrap();
    assert_eq!(editor.cursor().get(), 10);
    editor.dispatch(table.command('z').unwrap()).unwrap();
    assert_eq!(editor.cursor().get(), 0);
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.document().is_dirty());
}

#[test]
fn code_edits_that_break_the_headers_keep_the_opened_format_until_discarded() {
    let original = pe32();
    let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::NopInstruction).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0));
    let mut first = [0; 2];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut first)
        .unwrap();
    assert_eq!(first, [0x90, b'Z']);

    // The terminal prepares analysis on a worker and applies it afterwards.
    let canceled = std::sync::atomic::AtomicBool::new(false);
    let prepared = editor.prepare_analysis(false, &canceled).unwrap();
    editor.apply_analysis(prepared).unwrap();
    assert!(editor.executable().is_some());
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_32));
    // The synchronous route keeps it as well.
    editor.refresh_analysis();
    assert!(editor.executable().is_some());

    editor.dispatch(Command::DiscardEdit).unwrap();
    editor.refresh_analysis();
    assert!(editor.executable().is_some());
    assert!(!editor.document().is_dirty());
}

#[test]
fn cortex_a9_notes_follow_elf_order_interworking_it_state_and_f6() {
    use crate::instructions::CpuProfile;
    // ARM: LDREXEQ, BLX to the Thumb code at 0x10010, LDREX, B 0x10000.
    // Thumb: IT EQ, LDREX.W (conditional), LDREX.W, BX LR.
    let a32 = [0x0191_0f9f_u32, 0xfa00_0001, 0xe191_0f9f, 0xeaff_fffb];
    let thumb = [0xbf08_u16, 0xe851, 0x0f00, 0xe851, 0x0f00, 0x4770];
    for (flags, order) in [(0x0500_0200, Endian::Big), (0x0580_0200, Endian::Little)] {
        let mut code = Vec::new();
        for word in a32 {
            code.extend(match order {
                Endian::Big => word.to_be_bytes(),
                Endian::Little => word.to_le_bytes(),
            });
        }
        for halfword in thumb {
            code.extend(match order {
                Endian::Big => halfword.to_be_bytes(),
                Endian::Little => halfword.to_le_bytes(),
            });
        }
        let mut editor = editor(arm_msb_elf(&code, flags, 0x10000, 2));
        editor.dispatch(Command::GotoEntry).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        assert_eq!(editor.decode_context().endian, order);
        let plain_arm = editor.code_rows(4).unwrap();
        for (cpu, affected) in [
            (Some("cortex-a9-r0p0"), true),
            (Some("cortex-a9-r2p0"), true),
            (Some("cortex-a9-r3p0"), false),
            (Some("cortex-a53-r0p4"), false),
            (None, false),
        ] {
            let profile = cpu.map(|cpu| cpu.parse::<CpuProfile>().unwrap());
            editor.dispatch(Command::SetCpuProfile(profile)).unwrap();
            editor
                .dispatch(Command::Goto(FileOffset::new(0x100)))
                .unwrap();
            let rows = editor.code_rows(4).unwrap();
            for (row, plain) in rows.iter().zip(&plain_arm) {
                let mut unnoted = row.instruction.clone();
                unnoted.cpu_note = None;
                assert_eq!(unnoted, plain.instruction, "{cpu:?} {order:?}");
                assert_eq!(row.branch_number, plain.branch_number);
            }
            assert_eq!(rows[0].instruction.text, "ldrexeq r0, [r1]");
            assert_eq!(
                rows[0].instruction.cpu_note.map(|note| note.entry),
                affected.then_some("A9-751480"),
                "{cpu:?} {order:?}"
            );
            assert!(rows[2].instruction.cpu_note.is_none());
            assert_eq!(rows[1].instruction.text, "blx 0x10010");
            let label = rows[1].branch_number.unwrap();
            editor.dispatch(Command::FollowBranch(label)).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(0x110));
            let rows = editor.code_rows(4).unwrap();
            assert!(rows.iter().all(|row| row.mode == Some(DecodeMode::Thumb)));
            assert_eq!(rows[0].instruction.text, "it eq");
            assert_eq!(rows[1].instruction.text, "ldrexeq r0, [r1]");
            assert_eq!(
                rows[1].instruction.cpu_note.map(|note| note.entry),
                affected.then_some("A9-751480")
            );
            assert_eq!(rows[2].instruction.text, "ldrex r0, [r1]");
            assert!(rows[2].instruction.cpu_note.is_none());
            assert_eq!(rows[3].instruction.bytes(), &code[0x1a..0x1c]);
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(0x100));
            assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
            // Aligned F6 from the noted row finds the branch back to it.
            editor.dispatch(Command::FindReferences).unwrap();
            let progress = (0..64)
                .map(|_| editor.scan_search(256).unwrap())
                .find(|progress| !matches!(progress, Some(SearchProgress::Pending { .. })));
            assert_eq!(
                progress,
                Some(Some(SearchProgress::Found(FileOffset::new(0x10c)))),
                "{cpu:?} {order:?}"
            );
            editor.accept_search_result().unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(0x10c));
            assert_eq!(
                editor.code_rows(1).unwrap()[0].instruction.text,
                "b 0x10000"
            );
        }
    }
}

#[test]
fn cortex_a9_profile_never_decodes_arm_mapping_data() {
    use crate::instructions::CpuProfile;
    for file_type in [1, 2] {
        let mut plain = editor(arm_elf_with_mapping_symbols(file_type));
        plain
            .dispatch(Command::Goto(FileOffset::new(0x100)))
            .unwrap();
        let expected = plain.code_rows(14).unwrap();
        let mut noted = editor(arm_elf_with_mapping_symbols(file_type));
        noted
            .dispatch(Command::SetCpuProfile(Some(
                "cortex-a9-r2p0".parse::<CpuProfile>().unwrap(),
            )))
            .unwrap();
        noted
            .dispatch(Command::Goto(FileOffset::new(0x100)))
            .unwrap();
        let rows = noted.code_rows(14).unwrap();
        assert_eq!(rows.len(), expected.len());
        for (row, plain) in rows.iter().zip(&expected) {
            assert_eq!(row.offset, plain.offset);
            assert_eq!(row.mode, plain.mode);
            assert_eq!(row.instruction, plain.instruction, "{:?}", row.offset);
        }
        assert_eq!(rows[11].instruction.status, DecodeStatus::Data);
        assert!(rows[11].instruction.cpu_note.is_none());
    }
}

#[test]
fn arm_context_rows_step_back_from_the_target() {
    let place = |editor: &mut Editor<MemorySource>, target: u64, preceding, rows| {
        editor
            .dispatch(Command::Goto(FileOffset::new(target)))
            .unwrap();
        editor
            .code_context_origin(preceding, rows)
            .unwrap()
            .map(FileOffset::get)
    };
    // A32 rows keep the target's place in its word, even near the start.
    let mut arm = raw(vec![0; 0x100], DecodeMode::Arm);
    assert_eq!(place(&mut arm, 0x80, 11, 23), Some(0x54));
    assert_eq!(place(&mut arm, 0x2e, 11, 23), Some(0x02));
    assert_eq!(place(&mut arm, 0x2e, 0, 23), Some(0x2e));

    // Thumb rows follow each instruction's width.
    let mut bytes = vec![0; 0x100];
    bytes[0x3a..0x3e].copy_from_slice(&[0xdf, 0xf8, 0x10, 0x20]); // ldr.w
    let mut thumb = raw(bytes, DecodeMode::Thumb);
    assert_eq!(place(&mut thumb, 0x40, 3, 8), Some(0x38));

    // When the run reaches the target inside a 32-bit instruction, no
    // rows end there, so the target stays at the top.
    let mut bytes = vec![0; 0x100];
    bytes[0x22..0x42].fill(0xff);
    let mut thumb = raw(bytes, DecodeMode::Thumb);
    assert_eq!(place(&mut thumb, 0x40, 3, 8), Some(0x40));
}
