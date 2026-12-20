//! Generated ELF profiles with known dynamic tags, versions, and slot records.

use super::*;
use crate::formats::StructureRef;
use crate::formats::elf::dynamic::*;
use std::cell::Cell;

const DYNAMIC: usize = 0x600;
const HASH: usize = 0x800;
const GNU_HASH: usize = 0x840;
const VERSYM: usize = 0x900;
const VERDEF: usize = 0x920;
const VERNEED: usize = 0x960;
const REL: usize = 0xa00;
const JMPREL: usize = 0xa80;
const SLOT: usize = 0xb00;

fn reference_search<S: ByteSource>(
    editor: &mut crate::Editor<S>,
) -> Result<crate::SearchProgress, crate::Error> {
    for _ in 0..1024 {
        if let Some(progress) = editor.step_search(13)?
            && !matches!(progress, crate::SearchProgress::Pending { .. })
        {
            return Ok(progress);
        }
    }
    panic!("ELF reference search did not complete");
}

#[test]
fn elf_reference_preparation_reads_partial_records_and_is_cancellable() {
    use crate::{Command, Editor, FileOffset, ReferenceListProgress, SearchProgress};

    struct Counted<'a> {
        source: MemorySource,
        read: &'a Cell<usize>,
        fail_at: &'a Cell<Option<FileOffset>>,
    }

    impl ByteSource for Counted<'_> {
        fn len(&self) -> u64 {
            self.source.len()
        }

        fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> std::io::Result<usize> {
            if self.fail_at.get() == Some(offset) {
                return Err(std::io::Error::other("fixture relocation read failed"));
            }
            let count = self.source.read_at(offset, output)?;
            self.read.set(self.read.get() + count);
            Ok(count)
        }
    }

    let mut file = fixture(64, Endian::Little, true, false);
    file.strip_sections();
    file.relocate(REL, 0, 8, address(SLOT)); // R_X86_64_RELATIVE.
    file.word(REL + 16, address(TEXT));
    file.relocate(JMPREL, 0, 0, address(SLOT)); // R_X86_64_NONE.
    file.word(SLOT, address(TEXT));
    let read = Cell::new(0);
    let fail_at = Cell::new(None);
    let mut editor = Editor::new(
        Document::new(Counted {
            source: MemorySource::new(file.bytes),
            read: &read,
            fail_at: &fail_at,
        }),
        false,
    );
    let target = FileOffset::new(TEXT as u64);
    editor.dispatch(Command::Goto(target)).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    read.set(0);
    assert!(matches!(
        editor.scan_search(0).unwrap(),
        Some(SearchProgress::Pending { .. })
    ));
    assert_eq!(read.get(), 0);
    assert!(matches!(
        editor.scan_search(1).unwrap(),
        Some(SearchProgress::Pending { .. })
    ));
    assert_eq!(read.get(), 1);
    assert_eq!(editor.cursor(), target);
    assert!(editor.reference_relocation().is_none());
    editor.cancel_search();
    assert!(!editor.is_searching());
    assert_eq!(editor.cursor(), target);

    let open = || Command::OpenReferenceList {
        scope: None,
        raw_pointers: None,
    };
    editor.dispatch(open()).unwrap();
    for _ in 0..15 {
        read.set(0);
        assert_eq!(
            editor.step_reference_list(3).unwrap(),
            ReferenceListProgress::Scanning
        );
        assert_eq!(read.get(), 3);
        assert!(editor.reference_list().unwrap().hits().is_empty());
    }
    editor.dispatch(Command::CloseReferenceList).unwrap();
    editor.dispatch(open()).unwrap();
    read.set(0);
    editor.step_reference_list(3).unwrap();
    assert_eq!(read.get(), 3);
    assert_eq!(editor.reference_list().unwrap().position().get(), 0);
    fail_at.set(Some(FileOffset::new((REL + 3) as u64)));
    assert!(matches!(
        editor.step_reference_list(3),
        Err(crate::Error::Io(_))
    ));
    assert!(editor.reference_list().unwrap().hits().is_empty());
    fail_at.set(None);
    read.set(0);
    editor.step_reference_list(3).unwrap();
    assert_eq!(read.get(), 3);
    editor
        .document_mut()
        .overwrite(
            FileOffset::new((REL + 16) as u64),
            &address(TEXT + 4).to_le_bytes(),
        )
        .unwrap();
    assert!(editor.reference_list().is_none());
    assert!(editor.step_reference_list(3).is_err());
    editor.document_mut().discard();
    editor.dispatch(open()).unwrap();
    for _ in 0..1024 {
        if editor.step_reference_list(13).unwrap() == ReferenceListProgress::Complete {
            break;
        }
    }
    let list = editor.reference_list().unwrap();
    assert_eq!(list.progress(), ReferenceListProgress::Complete);
    let [hit] = list.hits() else {
        panic!("one checked relocation should reach the target");
    };
    assert_eq!(hit.source.offset, FileOffset::new(SLOT as u64));
    let crate::ReferenceKind::Relocation { record } = hit.kind else {
        panic!("expected the relocation record");
    };
    assert_eq!(record.offset, FileOffset::new(REL as u64));
    assert_eq!(hit.bytes(), address(TEXT).to_le_bytes());
    assert_eq!(editor.cursor(), target);
    assert!(!editor.document().is_dirty());
}

#[test]
fn sectionless_elf_relative_reference_search_uses_dynamic_tags() {
    use crate::{Command, Editor, FileOffset, SearchProgress, ViewMode};

    for (bits, endian, machine, relative, binding) in [
        (32, Endian::Little, 3, 8, 7),
        (64, Endian::Little, 62, 8, 7),
        (64, Endian::Big, 183, 1027, 1026),
    ] {
        let mut file = fixture(bits, endian, false, false);
        file.strip_sections();
        file.half(18, machine);
        let width = file.word_size();
        let target = address(TEXT);
        let slot = SLOT + 0x40;
        let packed = REL + 0x40;
        let packed_slot = slot + 0x10;
        file.relocate(REL, 0, relative, address(slot));
        file.relocate(JMPREL, 1, binding, address(SLOT));
        file.word(SLOT, target);
        if bits == 64 {
            file.word(REL + 2 * width, target);
            file.word(slot, 0x1234);
        } else {
            file.word(slot, target);
        }
        file.program(2, 2, DYNAMIC, 23 * 2 * width);
        for (index, tag, value) in [
            (19, DT_RELR, address(packed)),
            (20, DT_RELRSZ, (2 * width) as u64),
            (21, DT_RELRENT, width as u64),
            (22, 0, 0),
        ] {
            file.dynamic_tag(index, tag, value);
        }
        file.word(packed, address(packed_slot));
        file.word(packed + width, 3); // Next slot via bitmap.
        for at in [packed_slot, packed_slot + width, packed_slot + 2 * width] {
            file.word(at, target);
        }
        let stored_slot = file.bytes[slot..slot + width].to_vec();
        let mut editor = Editor::new(Document::new(MemorySource::new(file.bytes)), false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(TEXT as u64)))
            .unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        for (at, record) in [
            (slot, REL),
            (packed_slot, packed),
            (packed_slot + width, packed + width),
        ] {
            assert_eq!(
                reference_search(&mut editor).unwrap(),
                SearchProgress::Found(FileOffset::new(at as u64))
            );
            let hit = editor.reference_relocation().unwrap();
            assert_eq!(hit.record.offset.get(), record as u64);
            assert_eq!(hit.destination.get(), target);
            if at == slot {
                assert_eq!(hit.bytes(), stored_slot);
            }
            assert!(editor.symbols().is_none());
            editor.dispatch(Command::NextReference).unwrap();
        }
        assert_eq!(
            reference_search(&mut editor).unwrap(),
            SearchProgress::NotFound
        );
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn conflicting_elf_loader_records_make_the_reference_search_incomplete() {
    use crate::{Command, Editor, FileOffset, ViewMode};

    let mut file = fixture(64, Endian::Little, true, false);
    file.strip_sections();
    file.relocate(REL, 0, 8, address(SLOT));
    file.word(REL + 16, address(TEXT));
    file.relocate(JMPREL, 1, 7, address(SLOT));
    file.word(SLOT, address(TEXT));
    let mut editor = Editor::new(Document::new(MemorySource::new(file.bytes)), false);
    let at = FileOffset::new(TEXT as u64);
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor.dispatch(Command::Goto(at)).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert!(
        reference_search(&mut editor)
            .unwrap_err()
            .to_string()
            .contains("Reference scan incomplete")
    );
    assert!(editor.reference_relocation().is_none());
    assert_eq!(editor.cursor(), at);
}

#[test]
fn elf_reference_search_keeps_only_slots_clear_of_other_loader_writes() {
    use crate::{Command, Editor, Error, FileOffset, SearchProgress, ViewMode};

    for (bits, endian, machine, relative, conflict, delta, truncate_load) in [
        (32, Endian::Little, 40, 23, 8, 3, false),   // R_ARM_ABS8.
        (32, Endian::Big, 40, 23, 5, -1, false),     // R_ARM_ABS16.
        (64, Endian::Little, 62, 8, 10, 7, true),    // R_X86_64_32 crosses backing.
        (64, Endian::Big, 183, 1027, 259, 1, false), // R_AARCH64_ABS16.
        (64, Endian::Little, 62, 8, 0xffff, 0, false), // Unknown write width.
    ] {
        let mut file = fixture(bits, endian, false, false);
        file.strip_sections();
        file.half(18, machine);
        let width = file.word_size();
        let stride = width * if bits == 32 { 2 } else { 3 };
        let good = SLOT;
        let bad = SLOT + 0x20;
        let target = address(TEXT);
        file.dynamic_tag(
            17,
            if bits == 32 { DT_RELSZ } else { DT_RELASZ },
            (2 * stride) as u64,
        );
        for (index, slot) in [good, bad].into_iter().enumerate() {
            let record = REL + index * stride;
            file.relocate(record, 0, relative, address(slot));
            file.word(slot, target);
            if bits == 64 {
                file.word(record + 2 * width, target);
            }
        }
        file.relocate(
            JMPREL,
            1,
            conflict,
            address(bad.checked_add_signed(delta).unwrap()),
        );
        if truncate_load {
            file.program(1, 1, STRINGS, bad + width - STRINGS);
        }
        let valid_bytes = file.bytes[good..good + width].to_vec();
        let mut editor = Editor::new(Document::new(MemorySource::new(file.bytes)), false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(TEXT as u64)))
            .unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            reference_search(&mut editor).unwrap(),
            SearchProgress::Found(FileOffset::new(good as u64)),
        );
        let hit = editor.reference_relocation().unwrap();
        assert_eq!(hit.record.offset, FileOffset::new(REL as u64));
        assert_eq!(hit.destination.get(), target);
        assert_eq!(hit.bytes(), valid_bytes);
        editor.dispatch(Command::NextReference).unwrap();
        assert!(
            matches!(
                reference_search(&mut editor),
                Err(Error::ReferenceScanIncomplete)
            ),
            "machine={machine} type={conflict}"
        );
        assert_eq!(editor.cursor(), FileOffset::new(good as u64));
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn elf_reference_search_checks_section_candidates_against_packed_loader_writes() {
    use crate::{Command, Editor, Error, FileOffset, SearchProgress, ViewMode};

    for (packed_word, expected_conflict) in [
        (address(SLOT + 0x20), false),
        (address(SLOT + 2), true),
        (1, true), // A RELR bitmap without its initial address.
    ] {
        let mut file = fixture(64, Endian::Little, false, false);
        file.half(60, 6);
        file.section_u32(5, 4, 4, 4); // SHT_RELA.
        file.section_u32(5, 24, 40, 4); // Linked DYNSYM.
        file.section_word(5, 16, 24, REL as u64);
        file.section_word(5, 20, 32, 24);
        file.section_word(5, 36, 56, 24);
        file.relocate(REL, 0, 8, address(SLOT)); // R_X86_64_RELATIVE.
        file.word(REL + 16, address(TEXT));
        file.relocate(JMPREL, 0, 0, address(SLOT)); // NONE occupies no bytes.
        file.program(2, 2, DYNAMIC, 23 * 16);
        let packed = REL + 0x40;
        file.dynamic_tag(19, DT_RELR, address(packed));
        file.dynamic_tag(20, DT_RELRSZ, 8);
        file.dynamic_tag(21, DT_RELRENT, 8);
        file.dynamic_tag(22, 0, 0);
        file.word(packed, packed_word);

        let mut document = Document::new(MemorySource::new(file.bytes));
        let image = formats::inspect(&mut document, None).unwrap().unwrap();
        assert_eq!(image.pointer_relocations.len(), 1);
        assert_eq!(image.pointer_relocations[0].record.offset.get(), REL as u64);
        let mut editor = Editor::new(document, false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(TEXT as u64)))
            .unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        if expected_conflict {
            assert!(matches!(
                reference_search(&mut editor),
                Err(Error::ReferenceScanIncomplete)
            ));
            assert!(editor.reference_relocation().is_none());
            assert_eq!(editor.cursor(), FileOffset::new(TEXT as u64));
        } else {
            assert_eq!(
                reference_search(&mut editor).unwrap(),
                SearchProgress::Found(FileOffset::new(SLOT as u64)),
            );
            assert_eq!(
                editor.reference_relocation().unwrap().record.offset.get(),
                REL as u64
            );
            editor.dispatch(Command::NextReference).unwrap();
            assert_eq!(
                reference_search(&mut editor).unwrap(),
                SearchProgress::NotFound
            );
        }
    }
}

#[test]
fn elf_reference_lists_find_the_indirect_instruction_and_keep_the_slot_row() {
    use crate::{Command, Editor, FileOffset, ReferenceKind, ReferenceListProgress, ViewMode};

    let destination = FileOffset::new((TEXT + 0x10) as u64);
    let source = FileOffset::new(TEXT as u64);
    let mut x86 = indirect_branch_fixture(64);
    // The aligned scan traverses the file-backed header before reaching TEXT.
    x86.bytes[TEXT - 0x10..TEXT].fill(0x90);
    x86.relocate(REL, 0, 8, address(SLOT + 8)); // R_X86_64_RELATIVE
    x86.word(REL + 16, address(TEXT + 0x10));

    let mut arm = arm_literal_fixture(Endian::Big, true, false);
    arm.dynamic_tag(0, DT_REL, address(REL));
    arm.dynamic_tag(1, DT_RELSZ, 8);
    arm.dynamic_tag(2, DT_RELENT, 8);
    arm.relocate(REL, 0, 23, address(TEXT + 8)); // R_ARM_RELATIVE
    arm.word(TEXT + 8, address(TEXT + 0x11)); // Thumb destination.
    for (fixture, slot, mode) in [
        (x86, SLOT + 8, DecodeMode::X86_64),
        (arm, TEXT + 8, DecodeMode::Arm),
    ] {
        let instruction = fixture.bytes[TEXT..TEXT + if mode.is_x86() { 6 } else { 4 }].to_vec();
        let mut editor = Editor::new(Document::new(MemorySource::new(fixture.bytes)), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        editor.dispatch(Command::Goto(destination)).unwrap();
        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: None,
            })
            .unwrap();
        for _ in 0..1024 {
            if editor.step_reference_list(13).unwrap() != ReferenceListProgress::Scanning {
                break;
            }
        }
        let list = editor.reference_list().unwrap();
        assert_eq!(list.progress(), ReferenceListProgress::Complete);
        let hit = &list.hits()[0];
        assert_eq!(
            (hit.source.offset, hit.kind, hit.bytes()),
            (source, ReferenceKind::Branch, instruction.as_slice())
        );
        if mode.is_x86() {
            let other = list.hits()[1].relocation().unwrap();
            assert_eq!(other.source.offset, FileOffset::new(slot as u64));
            assert_eq!(other.record.offset, FileOffset::new(REL as u64));
        }
        assert_eq!(editor.cursor(), destination);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn x86_indirect_elf_branch_uses_preferred_addend_and_revalidates_edited_records() {
    use crate::{Command, Editor, FileOffset, ViewMode};

    let mut file = indirect_branch_fixture(64);
    let preferred = TEXT + 0x10;
    file.relocate(REL, 0, 8, address(SLOT + 8)); // R_X86_64_RELATIVE
    file.word(REL + 16, address(preferred));

    let mut editor = Editor::new(Document::new(MemorySource::new(file.bytes)), false);
    let at = FileOffset::new(TEXT as u64);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(at)).unwrap();
    let row = &editor.code_rows(1).unwrap()[0];
    assert_eq!(row.branch_number, Some(1));
    assert_eq!(row.indirect_target, None);

    editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new((SLOT + 8) as u64));
    assert_eq!(editor.mode(), ViewMode::Hex);
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), at);

    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(preferred as u64));
    assert_eq!(editor.mode(), ViewMode::Code);
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), at);

    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(
            FileOffset::new((REL + 8) as u64),
            &((1_u64 << 32) | 6).to_le_bytes(), // R_X86_64_GLOB_DAT
        )
        .unwrap();
    let history = editor.navigation_order();
    let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
    assert!(
        error.to_string().contains("runtime loader state"),
        "{error}"
    );
    assert_eq!(editor.cursor(), at);
    assert_eq!(editor.navigation_order(), history);
    editor.dispatch(Command::Undo).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(preferred as u64));
}

#[test]
fn x86_indirect_elf_branch_keeps_runtime_or_conflicting_slots_in_hex() {
    use crate::{Command, Editor, FileOffset, ViewMode};

    for (kind, slot_delta, problem) in [
        (7, 0, "overlapping ELF dynamic relocations"),
        (10, 4, "overlapping ELF dynamic relocations"),
        (u64::from(u32::MAX), 0, "unsupported ELF dynamic relocation"),
        (0, 0, "proven ELF pointer relocation"),
    ] {
        let mut file = indirect_branch_fixture(64);
        if kind != 0 {
            file.relocate(REL, 0, 8, address(SLOT + 8));
            file.word(REL + 16, address(TEXT + 0x10));
            file.relocate(JMPREL, 1, kind, address(SLOT + 8 + slot_delta));
        } else {
            file.relocate(REL, 0, 0, 0);
        }
        let mut editor = Editor::new(Document::new(MemorySource::new(file.bytes)), false);
        let at = FileOffset::new(TEXT as u64);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(at)).unwrap();
        let history = editor.navigation_order();
        let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
        assert!(error.to_string().contains(problem), "{error}");
        assert_eq!(editor.cursor(), at);
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(editor.navigation_order(), history);
        editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new((SLOT + 8) as u64));
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), at);
    }
}

#[test]
fn x86_indirect_elf_exec_branch_follows_ordinary_slots_after_checking_relocations() {
    use crate::{Command, Editor, FileOffset, ViewMode};

    for bits in [32, 64] {
        let mut file = indirect_branch_fixture(bits);
        file.half(16, 2); // ET_EXEC retains its linked preferred addresses.
        file.relocate(REL, 0, 0, 0);
        let source = FileOffset::new(TEXT as u64);
        let target = FileOffset::new((TEXT + 8) as u64);
        let mut editor = Editor::new(Document::new(MemorySource::new(file.bytes)), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(source)).unwrap();
        assert_eq!(editor.code_rows(1).unwrap()[0].indirect_target, None);
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), target);
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), source);

        // A truncated relocation table cannot establish absence of loader writes.
        editor.dispatch(Command::BeginEdit).unwrap();
        let stride = usize::from(bits / 8);
        let size_tag = FileOffset::new((DYNAMIC + 35 * stride) as u64);
        editor
            .document_mut()
            .overwrite(size_tag, &1_u64.to_le_bytes()[..stride])
            .unwrap();
        let history = editor.navigation_order();
        let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("truncated ELF dynamic relocation"),
            "{error}"
        );
        assert_eq!(editor.cursor(), source);
        assert_eq!(editor.navigation_order(), history);
        editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new((SLOT + 8) as u64));
    }
}

#[test]
fn x86_indirect_elf_branch_reads_stored_rel_and_relr_addends() {
    use crate::{Command, Editor, FileOffset, ViewMode};

    for bits in [32, 64] {
        let mut file = indirect_branch_fixture(bits);
        if bits == 32 {
            file.relocate(REL, 0, 8, address(SLOT + 8)); // R_386_RELATIVE
        } else {
            file.relocate(REL, 0, 0, 0);
            let word = file.word_size();
            let packed = REL + 0x40;
            file.program(2, 2, DYNAMIC, 23 * 2 * word);
            file.dynamic_tag(19, DT_RELR, address(packed));
            file.dynamic_tag(20, DT_RELRSZ, (2 * word) as u64);
            file.dynamic_tag(21, DT_RELRENT, word as u64);
            file.dynamic_tag(22, 0, 0);
            file.word(packed, address(SLOT)); // Put the relative pointer in a bitmap.
            file.word(packed + word, 3);
            // The unrelated original binding cannot overlap the first RELR slot.
            file.relocate(JMPREL, 1, 7, address(SLOT + 0x18));
        }
        let mut editor = Editor::new(Document::new(MemorySource::new(file.bytes)), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(TEXT as u64)))
            .unwrap();
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new((TEXT + 8) as u64));
    }
}

fn indirect_branch_fixture(bits: u8) -> Fixture {
    let mut file = fixture(bits, Endian::Little, true, false);
    file.strip_sections();
    file.half(16, 3); // ET_DYN
    file.bytes[TEXT..TEXT + 2].copy_from_slice(&[0xff, 0x25]);
    let operand = if bits == 64 {
        (SLOT + 8 - (TEXT + 6)) as u32 // jmp [RIP + disp32]
    } else {
        address(SLOT + 8) as u32 // jmp [disp32]
    };
    file.scalar(TEXT + 2, operand);
    file.bytes[TEXT + 8] = 0xc3;
    file.bytes[TEXT + 0x10] = 0xc3;
    file.word(SLOT + 8, address(TEXT + 8));
    file
}

#[test]
fn arm_elf_literal_pc_follows_checked_dynamic_relocations_in_both_states() {
    use crate::{BookmarkViewport, Command, Editor, Effect, FileOffset, SearchProgress, ViewMode};

    let origin = FileOffset::new(TEXT as u64);
    let slot = FileOffset::new((TEXT + 8) as u64);
    let destination = FileOffset::new((TEXT + 0x10) as u64);
    for (endian, be8) in [
        (Endian::Little, false),
        (Endian::Big, false),
        (Endian::Big, true),
    ] {
        for thumb in [false, true] {
            for kind in [DT_REL, DT_RELA, DT_RELR] {
                let mut file = arm_literal_fixture(endian, be8, thumb);
                let pointer = address(TEXT + 0x10) | u64::from(!thumb);
                let (size, stride) = match kind {
                    DT_REL => (DT_RELSZ, DT_RELENT),
                    DT_RELA => (DT_RELASZ, DT_RELAENT),
                    _ => (DT_RELRSZ, DT_RELRENT),
                };
                let record_width = match kind {
                    DT_REL => 8,
                    DT_RELA => 12,
                    _ => 4,
                };
                for (index, tag, value) in [
                    (0, kind, address(REL)),
                    (1, size, record_width),
                    (2, stride, record_width),
                ] {
                    file.dynamic_tag(index, tag, value);
                }
                file.relocate(REL, 0, 23, address(TEXT + 8)); // R_ARM_RELATIVE.
                if kind == DT_RELA {
                    file.word(REL + 8, pointer);
                } else {
                    file.word(TEXT + 8, pointer);
                }
                let slot_bytes = file.bytes[TEXT + 8..TEXT + 12].to_vec();

                let mut editor = Editor::new(Document::new(MemorySource::new(file.bytes)), false);
                editor.dispatch(Command::GotoEntry).unwrap();
                editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
                let viewport = BookmarkViewport {
                    top: origin,
                    column: 0,
                };
                editor.set_navigation_viewport(viewport);
                let source_mode = if thumb {
                    DecodeMode::Thumb
                } else {
                    DecodeMode::Arm
                };
                let target_mode = if thumb {
                    DecodeMode::Arm
                } else {
                    DecodeMode::Thumb
                };
                assert_eq!(editor.decode_context().mode, Some(source_mode));
                let row = &editor.code_rows(1).unwrap()[0];
                assert_eq!(row.branch_number, Some(1));
                // The dynamic record, not the stored word, supplies the
                // destination of the second key.
                assert_eq!(
                    row.code_destination().map(|branch| branch.address.get()),
                    Some(pointer & !1)
                );
                assert_eq!(
                    editor.dispatch(Command::OpenBranchSlot(1)).unwrap(),
                    Effect::PositionViewport(slot)
                );
                assert_eq!(editor.mode(), ViewMode::Hex);
                editor.dispatch(Command::ReturnBranch).unwrap();
                assert_eq!(editor.cursor(), origin);
                assert_eq!(
                    editor.dispatch(Command::FollowBranch(2)).unwrap(),
                    Effect::PositionViewport(destination)
                );
                assert_eq!(editor.decode_context().mode, Some(target_mode));
                assert_eq!(editor.code_rows(1).unwrap()[0].instruction.text, "nop");
                if target_mode == DecodeMode::Thumb {
                    for _ in 0..2 {
                        editor.dispatch(Command::FindReferences).unwrap();
                        assert_eq!(
                            reference_search(&mut editor).unwrap(),
                            SearchProgress::Found(slot),
                            "{endian:?} BE8={be8} dynamic tag={kind}",
                        );
                        let hit = editor.reference_relocation().unwrap();
                        assert_eq!(hit.destination.get(), pointer & !1);
                        assert_eq!(hit.record.offset, FileOffset::new(REL as u64));
                        assert_eq!(hit.bytes(), slot_bytes);
                        assert_eq!(editor.mode(), ViewMode::Hex);
                        editor.dispatch(Command::NextReference).unwrap();
                        assert_eq!(
                            reference_search(&mut editor).unwrap(),
                            SearchProgress::NotFound
                        );
                        editor.dispatch(Command::ReturnNavigation).unwrap();
                        assert_eq!(editor.mode(), ViewMode::Code);
                        assert_eq!(editor.cursor(), destination);
                        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
                        editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
                    }
                }
                assert_eq!(
                    editor.dispatch(Command::ReturnBranch).unwrap(),
                    Effect::RestoreNavigation(viewport)
                );
                assert_eq!(editor.cursor(), origin);
                assert_eq!(editor.decode_context().mode, Some(source_mode));
                assert!(!editor.document().is_dirty());
            }
        }
    }
}

#[test]
fn thumb_state_reference_matching_requires_a_backed_thumb_code_target() {
    use crate::{Command, Editor, FileOffset, ReferenceListProgress, ViewMode};

    for (view, mode, delta, executable, complete, expected) in [
        (ViewMode::Code, DecodeMode::Thumb, 0, true, true, true),
        (ViewMode::Code, DecodeMode::Thumb, 0, true, false, false),
        (ViewMode::Code, DecodeMode::Arm, 0, true, true, false),
        (ViewMode::Code, DecodeMode::Thumb, 0, false, true, false),
        (ViewMode::Hex, DecodeMode::Thumb, 0, true, true, false),
        (ViewMode::Hex, DecodeMode::Thumb, 1, true, true, true),
    ] {
        let mut file = arm_literal_fixture(Endian::Big, true, false);
        for (index, tag, value) in [
            (0, DT_REL, address(REL)),
            (1, DT_RELSZ, 8),
            (2, DT_RELENT, 8),
        ] {
            file.dynamic_tag(index, tag, value);
        }
        file.relocate(REL, 0, 23, address(TEXT + 8));
        file.word(TEXT + 8, address(TEXT + 0x11));
        if !executable {
            file.scalar(52 + 24, 4); // PF_R without PF_X.
        }
        if !complete {
            // A wide Thumb prefix straddles the zero-fill edge of PT_LOAD.
            put16(&mut file.bytes, TEXT + 0x10, 0xf000, Endian::Little);
            file.scalar(52 + 16, (TEXT + 0x12) as u32);
        }
        let mut editor = Editor::new(Document::new(MemorySource::new(file.bytes)), false);
        editor.dispatch(Command::SetMode(view)).unwrap();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        editor.dispatch(Command::SetMode(view)).unwrap();
        let target = FileOffset::new((TEXT + 0x10 + delta) as u64);
        editor.dispatch(Command::Goto(target)).unwrap();
        if !complete {
            editor.dispatch(Command::FindReferences).unwrap();
            assert_eq!(
                reference_search(&mut editor).unwrap(),
                crate::SearchProgress::NotFound
            );
            assert_eq!(editor.cursor(), target);
        }
        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: None,
            })
            .unwrap();
        for _ in 0..256 {
            if editor.step_reference_list(128).unwrap() != ReferenceListProgress::Scanning {
                break;
            }
        }
        let list = editor.reference_list().unwrap();
        assert_eq!(list.progress(), ReferenceListProgress::Complete);
        assert_eq!(
            list.query().thumb_state_relocations,
            view == ViewMode::Code && mode == DecodeMode::Thumb && executable && complete,
        );
        assert_eq!(
            list.hits().iter().any(|hit| hit.relocation().is_some()),
            expected,
            "{view:?} {mode:?} delta={delta} executable={executable} complete={complete}",
        );
    }
}

#[test]
fn arm_elf_literal_pc_rechecks_loader_records_and_preserves_return_state_on_failure() {
    use crate::{Command, Editor, FileOffset, ViewMode};

    let origin = FileOffset::new(TEXT as u64);
    let slot = FileOffset::new((TEXT + 8) as u64);
    let target = FileOffset::new((TEXT + 0x10) as u64);
    let mut file = arm_literal_fixture(Endian::Big, true, false);
    for (index, tag, value) in [
        (0, DT_REL, address(REL)),
        (1, DT_RELSZ, 16),
        (2, DT_RELENT, 8),
    ] {
        file.dynamic_tag(index, tag, value);
    }
    file.word(TEXT + 8, address(TEXT + 0x10) | 1);
    file.relocate(REL, 0, 23, address(TEXT + 8));
    file.relocate(REL + 8, 0, 0, address(TEXT + 11));
    let mut editor = Editor::new(Document::new(MemorySource::new(file.bytes)), false);
    editor.dispatch(Command::GotoEntry).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::FollowBranch(2)).unwrap();
    assert_eq!(editor.cursor(), target);
    editor.dispatch(Command::ReturnBranch).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();

    for (at, bytes, reason) in [
        (
            FileOffset::new((REL + 4) as u64),
            &0x116_u32.to_be_bytes()[..], // R_ARM_JUMP_SLOT for a symbol.
            "runtime loader state",
        ),
        (
            FileOffset::new((REL + 12) as u64),
            &8_u32.to_be_bytes()[..], // R_ARM_ABS8 writes the last slot byte.
            "overlapping ELF dynamic relocations",
        ),
        (
            FileOffset::new((DYNAMIC + 12) as u64),
            &15_u32.to_be_bytes()[..],
            "truncated ELF dynamic relocation",
        ),
        (
            FileOffset::new(7),
            &[65][..], // ELFOSABI_ARM_FDPIC.
            "ARM FDPIC",
        ),
        (
            slot,
            &(address(TEXT + 0x12) as u32).to_be_bytes()[..],
            "misaligned ARM target",
        ),
    ] {
        editor.document_mut().overwrite(at, bytes).unwrap();
        let history = editor.navigation_order();
        let error = editor.dispatch(Command::FollowBranch(2)).unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(editor.cursor(), origin);
        assert_eq!(editor.navigation_order(), history);
        editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
        assert_eq!(editor.mode(), ViewMode::Hex);
        assert_eq!(editor.cursor(), slot);
        editor.dispatch(Command::ReturnBranch).unwrap();
        editor.dispatch(Command::Undo).unwrap();
        editor.dispatch(Command::FollowBranch(2)).unwrap();
        assert_eq!(editor.cursor(), target);
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), origin);
    }
}

fn arm_literal_fixture(endian: Endian, be8: bool, thumb: bool) -> Fixture {
    let mut file = fixture(32, endian, false, false);
    file.strip_sections();
    file.half(16, 3); // ET_DYN.
    file.half(18, 40); // EM_ARM.
    file.word(24, address(TEXT) | u64::from(thumb));
    file.scalar(36, if be8 { 0x0580_0200 } else { 0x0500_0200 });
    file.program(2, 2, DYNAMIC, 32);
    file.dynamic_tag(3, 0, 0);
    let code_endian = if be8 { Endian::Little } else { endian };
    if thumb {
        // ldr.w pc, [pc, #4]
        put16(&mut file.bytes, TEXT, 0xf8df, code_endian);
        put16(&mut file.bytes, TEXT + 2, 0xf004, code_endian);
        put32(&mut file.bytes, TEXT + 0x10, 0xe320_f000, code_endian); // A32 NOP.
    } else {
        put32(&mut file.bytes, TEXT, 0xe59f_f000, code_endian); // ldr pc, [pc].
        put16(&mut file.bytes, TEXT + 0x10, 0xbf00, code_endian); // T16 NOP.
    }
    file.word(TEXT + 8, 0);
    file
}

fn address(at: usize) -> u64 {
    BASE + at as u64
}

fn specs() -> [Spec<'static>; 4] {
    [
        Spec {
            name: b"puts",
            value: 0,
            size: 0,
            info: 0x12,
            other: 0,
            section: 0,
        },
        Spec {
            name: b"weak_import",
            value: 0,
            size: 0,
            info: 0x22,
            other: 0,
            section: 0,
        },
        Spec {
            name: b"exported",
            value: address(TEXT),
            size: 4,
            info: 0x12,
            other: 0,
            section: 1,
        },
        Spec {
            name: b"resolver",
            value: address(TEXT + 8),
            size: 4,
            info: 0x1a,
            other: 0,
            section: 1,
        },
    ]
}

impl Fixture {
    fn word_size(&self) -> usize {
        usize::from(self.bits / 8)
    }

    fn word(&mut self, at: usize, value: u64) {
        if self.bits == 64 {
            put64(&mut self.bytes, at, value, self.endian);
        } else {
            put32(
                &mut self.bytes,
                at,
                u32::try_from(value).unwrap(),
                self.endian,
            );
        }
    }

    fn half(&mut self, at: usize, value: u16) {
        put16(&mut self.bytes, at, value, self.endian);
    }

    fn scalar(&mut self, at: usize, value: u32) {
        put32(&mut self.bytes, at, value, self.endian);
    }

    fn strip_sections(&mut self) {
        self.word(if self.bits == 64 { 40 } else { 32 }, 0);
        self.half(if self.bits == 64 { 60 } else { 48 }, 0);
    }

    fn dynamic_tag(&mut self, index: usize, tag: u64, value: u64) {
        let at = DYNAMIC + index * 2 * self.word_size();
        self.word(at, tag);
        self.word(at + self.word_size(), value);
    }

    fn program(&mut self, index: usize, kind: u32, offset: usize, size: usize) {
        let (header, stride) = if self.bits == 64 { (64, 56) } else { (52, 32) };
        let at = header + index * stride;
        let start = at + if self.bits == 64 { 8 } else { 4 };
        let word = self.word_size();
        self.scalar(at, kind);
        self.scalar(at + if self.bits == 64 { 4 } else { 24 }, 6);
        for (index, value) in [offset as u64, address(offset), 0, size as u64, size as u64]
            .into_iter()
            .enumerate()
        {
            self.word(start + index * word, value);
        }
    }

    fn relocate(&mut self, at: usize, symbol: u64, kind: u64, slot: u64) {
        self.word(at, slot);
        let shift = if self.bits == 64 { 32 } else { 8 };
        self.word(at + self.word_size(), symbol << shift | kind);
    }
}

fn fixture(bits: u8, endian: Endian, sysv: bool, gnu: bool) -> Fixture {
    let symbols = specs();
    let mut fixture = build_fixture(bits, endian, true, &symbols);
    let mut at = 1 + symbols
        .iter()
        .map(|spec| spec.name.len() + 1)
        .sum::<usize>();
    let mut add_string = |name: &[u8]| {
        let start = at;
        fixture.bytes[STRINGS + at..STRINGS + at + name.len()].copy_from_slice(name);
        at += name.len() + 1;
        start as u64
    };
    let first = add_string(b"libfixture.so");
    let second = add_string(b"libextra.so");
    let exported = add_string(b"HIEWBIE_2");
    let required = add_string(b"LIBFIXTURE_7");
    fixture.section_word(3, 20, 32, at as u64);
    fixture.half(if bits == 64 { 56 } else { 44 }, 3);
    fixture.program(1, 1, STRINGS, 0x900);
    let word = fixture.word_size();
    let rel_kind = if bits == 64 { DT_RELA } else { DT_REL };
    let width = (if bits == 64 { 3 } else { 2 }) * word as u64;
    let tags = [
        (DT_NEEDED, first),
        (DT_NEEDED, second),
        (DT_STRTAB, address(STRINGS)),
        (DT_STRSZ, at as u64),
        (DT_SYMTAB, address(SYMBOLS)),
        (DT_SYMENT, fixture.entry_size() as u64),
        (if sysv { DT_HASH } else { 0x1234 }, address(HASH)),
        (if gnu { DT_GNU_HASH } else { 0x1235 }, address(GNU_HASH)),
        (DT_VERSYM, address(VERSYM)),
        (DT_VERDEF, address(VERDEF)),
        (DT_VERDEFNUM, 1),
        (DT_VERNEED, address(VERNEED)),
        (DT_VERNEEDNUM, 1),
        (DT_JMPREL, address(JMPREL)),
        (DT_PLTREL, rel_kind),
        (DT_PLTRELSZ, width),
        (rel_kind, address(REL)),
        (if bits == 64 { DT_RELASZ } else { DT_RELSZ }, width),
        (if bits == 64 { DT_RELAENT } else { DT_RELENT }, width),
        (0, 0),
    ];
    fixture.program(2, 2, DYNAMIC, tags.len() * 2 * word);
    for (index, (kind, value)) in tags.into_iter().enumerate() {
        fixture.dynamic_tag(index, kind, value);
    }
    for (index, value) in [1, 5, 1, 0, 2, 3, 4, 0].into_iter().enumerate() {
        fixture.scalar(HASH + index * 4, value);
    }
    for (index, value) in [1, 3, 1, 5].into_iter().enumerate() {
        fixture.scalar(GNU_HASH + index * 4, value);
    }
    fixture.word(
        GNU_HASH + 16,
        if bits == 64 {
            u64::MAX
        } else {
            u64::from(u32::MAX)
        },
    );
    let bucket = GNU_HASH + 16 + word;
    fixture.scalar(bucket, 3);
    fixture.scalar(bucket + 4, gnu_value(b"exported") & !1);
    fixture.scalar(bucket + 8, gnu_value(b"resolver") | 1);
    for (index, value) in [0, 3, 1, 2, 0x8002].into_iter().enumerate() {
        fixture.half(VERSYM + index * 2, value);
    }
    fixture.half(VERDEF, 1);
    fixture.half(VERDEF + 4, 2);
    fixture.half(VERDEF + 6, 1);
    fixture.scalar(VERDEF + 12, 20);
    fixture.scalar(VERDEF + 20, exported as u32);
    fixture.half(VERNEED, 1);
    fixture.half(VERNEED + 2, 1);
    fixture.scalar(VERNEED + 4, first as u32);
    fixture.scalar(VERNEED + 8, 16);
    fixture.half(VERNEED + 16 + 6, 3);
    fixture.scalar(VERNEED + 16 + 8, required as u32);
    fixture.relocate(REL, 2, 6, address(SLOT + word));
    fixture.relocate(JMPREL, 1, 7, address(SLOT));
    fixture
}

fn gnu_value(bytes: &[u8]) -> u32 {
    bytes.iter().fold(5381_u32, |hash, byte| {
        hash.wrapping_mul(33).wrapping_add(u32::from(*byte))
    })
}

#[test]
fn loader_symbols_and_slots_survive_an_unavailable_section_inventory() {
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            let (_, expected) = fixture(bits, endian, true, true).inspect().unwrap();
            let mut damaged = fixture(bits, endian, true, true);
            damaged.half(if bits == 64 { 58 } else { 46 }, 8);
            let (image, symbols) = damaged.inspect().unwrap();
            assert!(
                image
                    .notes
                    .iter()
                    .any(|note| note.starts_with("ELF section inventory unavailable:"))
            );
            assert!(
                symbols
                    .notes
                    .iter()
                    .any(|note| note.starts_with("ELF symbol sections unavailable:"))
            );
            assert_eq!(symbols.entries, expected.entries);
            assert_eq!(
                named(&symbols, "puts")
                    .target
                    .file_offset(&image)
                    .unwrap()
                    .get(),
                SLOT as u64
            );
        }
    }
}

#[test]
fn sectionless_and_sectionful_loader_records_agree_in_both_classes_and_orders() {
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            for (sysv, gnu) in [(true, false), (false, true), (true, true)] {
                let (_, full) = fixture(bits, endian, sysv, gnu).inspect().unwrap();
                let mut stripped = fixture(bits, endian, sysv, gnu);
                let word = stripped.word_size();
                let stride = stripped.entry_size() as u64;
                stripped.strip_sections();
                let (image, table) = stripped.inspect().unwrap();
                assert_eq!(full, table);
                assert_eq!(table.entries.len(), 4, "{:?}", table.notes);
                let puts = named(&table, "puts");
                assert_eq!(puts.kind, SymbolKind::Import);
                assert_eq!(puts.library, None);
                assert_eq!(puts.record.offset.get(), SYMBOLS as u64 + stride);
                assert_eq!(puts.record.len, stride);
                assert_eq!(puts.target.file_offset(&image).unwrap().get(), SLOT as u64);
                assert!(
                    puts.detail
                        .contains("requires LIBFIXTURE_7 from declared libfixture.so")
                );
                assert!(puts.detail.contains("runtime provider unresolved"));
                assert!(puts.detail.contains("JUMP_SLOT pointer slot"));
                assert!(puts.detail.contains("0000000000000A80"));
                let weak = named(&table, "weak_import");
                assert_eq!(
                    weak.target.file_offset(&image).unwrap().get(),
                    (SLOT + word) as u64
                );
                assert!(weak.detail.contains("GLOB_DAT"));
                let exported = named(&table, "exported");
                assert_eq!(exported.kind, SymbolKind::Export);
                assert_eq!(
                    exported.target.file_offset(&image).unwrap().get(),
                    TEXT as u64
                );
                assert!(exported.detail.contains("defines HIEWBIE_2"));
                let resolver = named(&table, "resolver");
                assert_eq!(resolver.target, SymbolTarget::Unavailable);
                assert!(
                    resolver
                        .detail
                        .contains("IFUNC resolver value; runtime result unavailable")
                );
                assert!(resolver.detail.contains("hidden"));
                assert_eq!(table.dependencies.len(), 2);
                assert_eq!(
                    table.elf_library_rows(),
                    ["[No interpreter]", "libfixture.so", "libextra.so"]
                );
                for (ordinal, (dependency, name)) in table
                    .dependencies
                    .iter()
                    .zip(["libfixture.so", "libextra.so"])
                    .enumerate()
                {
                    let at = (DYNAMIC + ordinal * 2 * word) as u64;
                    assert_eq!(dependency.name, name);
                    assert_eq!(dependency.record.offset.get(), at);
                    assert_eq!(dependency.record.len, (2 * word) as u64);
                    assert!(image.records.iter().any(|record| record.name
                        == format!("Dynamic[{ordinal}].DT_NEEDED")
                        && record.record == dependency.record));
                }
            }
        }
    }
}

#[test]
fn elf_library_rows_bound_the_interpreter_and_isolate_bad_string_indices() {
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            for (offset, size, path) in [
                (0x160, 6, "/ld.so"),
                (0x160, 16, "/ld.so"),
                (0x160, 0, "[No interpreter]"),
                (0xffff_fffe, 10, "[No interpreter]"),
            ] {
                let mut file = fixture(bits, endian, true, false);
                file.half(if bits == 64 { 56 } else { 44 }, 4);
                file.program(3, 3, 0x160, size);
                if offset != 0x160 {
                    file.word(
                        if bits == 64 {
                            64 + 3 * 56 + 8
                        } else {
                            52 + 3 * 32 + 4
                        },
                        offset,
                    );
                }
                file.bytes[0x160..0x16a].copy_from_slice(b"/ld.so\0xyz");
                file.dynamic_tag(0, DT_NEEDED, 0x5000);
                let (_, table) = file.inspect().unwrap();
                assert!(table.dependencies.is_empty());
                assert_eq!(table.elf_library_rows(), [path, "*BADPTR*", "libextra.so"]);
            }
            let mut file = fixture(bits, endian, true, false);
            file.dynamic_tag(4, 0x1236, 0); // No DT_SYMTAB
            let (_, table) = file.inspect().unwrap();
            assert_eq!(table.dependencies.len(), 2);
            assert_eq!(table.dependencies[0].name, "libfixture.so");
            assert!(table.elf_library_rows()[1].starts_with("Idx0_"));
        }
    }
}

#[test]
fn corrupt_hash_sizes_chains_and_terminators_preserve_independent_dependencies() {
    let cases: [(usize, u32, &str); 4] = [
        (HASH + 4, u32::MAX, "hash dimensions"),
        (HASH + 4 * 4, 1, "cyclic ELF System V hash chain"),
        (HASH + 8, 100, "hash index is out of range"),
        (HASH + 4, 0, "empty ELF System V hash dimensions"),
    ];
    for (at, value, note) in cases {
        let mut broken = fixture(64, Endian::Little, true, false);
        broken.strip_sections();
        broken.scalar(at, value);
        let (image, table) = broken.inspect().unwrap();
        assert!(table.entries.is_empty());
        assert_eq!(table.dependencies.len(), 2);
        assert!(
            table.notes.iter().any(|reason| reason.contains(note)),
            "{:?}",
            table.notes
        );
        assert_eq!(
            image
                .va_to_file(VirtualAddress::new(address(TEXT)))
                .unwrap()
                .get(),
            TEXT as u64
        );
    }
    let mut broken = fixture(64, Endian::Little, false, true);
    broken.strip_sections();
    broken.scalar(GNU_HASH + 16 + 8 + 8, gnu_value(b"resolver") & !1);
    let (_, table) = broken.inspect().unwrap();
    assert!(table.entries.is_empty());
    assert!(
        table
            .notes
            .iter()
            .any(|reason| reason.contains("DT_GNU_HASH unavailable"))
    );
    let mut broken = fixture(64, Endian::Little, true, false);
    broken.strip_sections();
    broken.dynamic_tag(19, 0x1234, 0);
    let (image, table) = broken.inspect().unwrap();
    assert!(table.entries.is_empty());
    assert!(
        table
            .notes
            .iter()
            .any(|reason| reason.contains("lacks a DT_NULL terminator"))
    );
    assert!(
        image
            .records
            .iter()
            .any(|row| row.name == "Dynamic[0].DT_NEEDED")
    );
}

#[test]
fn version_and_relocation_errors_leave_symbol_records_and_other_evidence_available() {
    for (at, value) in [
        (VERNEED + 12, 16),
        (VERNEED + 8, u32::MAX),
        (VERNEED + 28, 16),
    ] {
        let mut broken = fixture(64, Endian::Little, true, false);
        broken.strip_sections();
        broken.scalar(at, value);
        let (_, table) = broken.inspect().unwrap();
        assert_eq!(table.entries.len(), 4);
        assert_eq!(table.dependencies.len(), 2);
        let puts = named(&table, "puts");
        assert!(matches!(puts.target, SymbolTarget::ImportSlot(_)));
        assert!(!puts.detail.contains("requires LIBFIXTURE"));
        assert!(
            table
                .notes
                .iter()
                .any(|note| note.contains("symbol versions unavailable"))
        );
    }
    let mut broken = fixture(32, Endian::Big, true, false);
    broken.strip_sections();
    broken.relocate(JMPREL, 99, 7, address(SLOT));
    let (_, table) = broken.inspect().unwrap();
    assert_eq!(table.entries.len(), 4);
    let puts = named(&table, "puts");
    assert!(puts.detail.contains("requires LIBFIXTURE_7"));
    assert_eq!(puts.target, SymbolTarget::Unavailable);
    assert!(
        table
            .notes
            .iter()
            .any(|note| note.contains("relocation symbol index is out of range"))
    );
}

#[test]
fn failed_follow_and_edited_metadata_cannot_reuse_an_old_loader_selection() {
    let mut fixture = fixture(64, Endian::Little, true, false);
    fixture.strip_sections();
    let mut editor = navigation_editor(fixture);
    let import = symbol_index(&mut editor, "puts");
    let resolver = symbol_index(&mut editor, "resolver");
    editor.dispatch(Command::GotoSymbol(import)).unwrap();
    assert_eq!(editor.cursor().get(), SLOT as u64);
    editor.dispatch(Command::GotoSymbolRecord(import)).unwrap();
    assert_eq!(editor.cursor().get(), (SYMBOLS + 24) as u64);
    let cursor = editor.cursor();
    let generation = editor.document().generation();
    assert!(editor.dispatch(Command::GotoSymbol(resolver)).is_err());
    assert_eq!(editor.cursor(), cursor);
    assert_eq!(editor.document().generation(), generation);
    assert!(!editor.document().is_dirty());
    assert!(editor.dispatch(Command::Undo).is_err());
    let image = editor.executable().unwrap().clone();
    let index = image
        .records
        .iter()
        .position(|row| row.name == "Dynamic[0].DT_NEEDED")
        .unwrap();
    let selection = StructureRef {
        generation,
        slice: image.slice,
        selected_slice: None,
        index,
    };
    editor
        .dispatch(Command::GotoStructureRecord(selection))
        .unwrap();
    assert_eq!(editor.cursor().get(), DYNAMIC as u64);
    editor
        .document_mut()
        .overwrite(FileOffset::new((HASH + 4) as u64), &0_u32.to_le_bytes())
        .unwrap();
    assert!(editor.symbols().is_none());
    assert!(symbols::inspect(editor.document_mut(), &image).is_err());
    let updated = editor.document().generation();
    assert!(
        editor
            .dispatch(Command::GotoStructureRecord(selection))
            .is_err()
    );
    assert!(editor.dispatch(Command::GotoSymbol(import)).is_err());
    assert_eq!(editor.document().generation(), updated);
    assert_eq!(editor.cursor().get(), DYNAMIC as u64);
    assert!(editor.document().is_dirty());
}

#[test]
fn compressed_section_metadata_does_not_hide_independent_loader_bytes_or_supply_targets() {
    let mut fixture = fixture(64, Endian::Little, true, false);
    // Invalid compressed section names live outside PT_LOAD.
    fixture.half(60, 6);
    fixture.half(62, 5);
    fixture.section_u32(5, 4, 4, SHT_STRTAB);
    fixture.section_word(5, 8, 8, SHF_COMPRESSED);
    fixture.section_word(5, 16, 24, 0x1200);
    fixture.section_word(5, 20, 32, 16);
    fixture.section_u32(1, 0, 0, 1);
    let (image, table) = fixture.inspect().unwrap();
    assert!(
        table
            .notes
            .iter()
            .all(|note| !note.starts_with("ELF PT_DYNAMIC unavailable"))
    );
    assert_eq!(
        named(&table, "exported")
            .target
            .file_offset(&image)
            .unwrap()
            .get(),
        TEXT as u64
    );
    assert_eq!(table.entries.len(), 4);
    let mut fixture = self::fixture(64, Endian::Little, true, false);
    fixture.section_word(4, 8, 8, SHF_COMPRESSED);
    let (image, table) = fixture.inspect().unwrap();
    assert_eq!(table.dependencies.len(), 2);
    assert!(table.entries.is_empty());
    assert!(
        table
            .notes
            .iter()
            .any(|note| note.contains("overlap a compressed section"))
    );
    assert_eq!(
        image
            .va_to_file(VirtualAddress::new(address(TEXT)))
            .unwrap()
            .get(),
        TEXT as u64
    );
}

#[test]
fn sparse_loader_records_and_slots_above_four_gib_use_only_bounded_reads() {
    const HIGH: u64 = 1_u64 << 32;
    struct Sparse<'a> {
        fixture: Vec<u8>,
        calls: &'a Cell<usize>,
        bytes: &'a Cell<usize>,
    }
    impl ByteSource for Sparse<'_> {
        fn len(&self) -> u64 {
            HIGH + self.fixture.len() as u64
        }

        fn read_at(&mut self, at: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
            self.calls.set(self.calls.get() + 1);
            self.bytes.set(self.bytes.get() + out.len());
            for (index, byte) in out.iter_mut().enumerate() {
                let at = at.get() + index as u64;
                let fixture_at = if at >= HIGH { at - HIGH } else { at };
                *byte = if at >= HIGH || at < STRINGS as u64 {
                    self.fixture.get(fixture_at as usize).copied().unwrap_or(0)
                } else {
                    0
                };
            }
            Ok(out.len())
        }
    }
    let mut fixture = fixture(64, Endian::Little, true, true);
    fixture.strip_sections();
    fixture.word(64 + 56 + 8, HIGH + STRINGS as u64);
    fixture.word(64 + 2 * 56 + 8, HIGH + DYNAMIC as u64);
    let calls = Cell::new(0);
    let bytes = Cell::new(0);
    let mut document = Document::new(Sparse {
        fixture: fixture.bytes,
        calls: &calls,
        bytes: &bytes,
    });
    let image = formats::inspect(&mut document, None).unwrap().unwrap();
    let table = symbols::inspect(&mut document, &image).unwrap();
    let puts = named(&table, "puts");
    assert_eq!(puts.record.offset.get(), HIGH + (SYMBOLS + 24) as u64);
    assert_eq!(
        puts.target.file_offset(&image).unwrap().get(),
        HIGH + SLOT as u64
    );
    assert_eq!(
        table.dependencies[0].record.offset.get(),
        HIGH + DYNAMIC as u64
    );
    assert!(calls.get() < 100, "{}", calls.get());
    assert!(bytes.get() < 4096, "{}", bytes.get());
    assert!(!document.is_dirty());
}

#[test]
fn empty_gnu_hash_retains_relocation_proven_prefix_and_reports_incomplete_coverage() {
    let make = || {
        let mut fixture = fixture(64, Endian::Little, false, true);
        fixture.scalar(GNU_HASH + 4, 1);
        fixture.scalar(GNU_HASH + 16 + 8, 0);
        fixture
    };
    let mut stripped = make();
    stripped.strip_sections();
    let (_, table) = stripped.inspect().unwrap();
    assert_eq!(table.entries.len(), 2);
    assert!(matches!(
        named(&table, "puts").target,
        SymbolTarget::ImportSlot(_)
    ));
    assert!(
        table
            .notes
            .iter()
            .any(|note| note.contains("only a lower bound"))
    );

    let (_, table) = make().inspect().unwrap();
    assert_eq!(table.entries.len(), 4);
    assert_eq!(named(&table, "exported").kind, SymbolKind::Export);
    assert!(
        named(&table, "puts")
            .detail
            .contains("requires LIBFIXTURE_7")
    );

    let mut empty = make();
    empty.strip_sections();
    empty.dynamic_tag(0, 0, 0);
    let (_, table) = empty.inspect().unwrap();
    assert!(table.entries.is_empty());
    assert!(table.dependencies.is_empty());
    assert!(
        table
            .notes
            .iter()
            .any(|note| note.contains("contains only DT_NULL"))
    );
}

#[test]
fn valid_symbol_rows_outlive_ambiguous_zero_fill_and_overlapping_slots() {
    let mut ambiguous = fixture(64, Endian::Little, true, false);
    ambiguous.strip_sections();
    ambiguous.relocate(REL, 1, 6, address(SLOT + 8));
    let (_, table) = ambiguous.inspect().unwrap();
    let puts = named(&table, "puts");
    assert!(puts.detail.contains("multiple relocation slots"));
    assert_eq!(puts.target, SymbolTarget::Unavailable);

    let mut zero_fill = fixture(64, Endian::Little, true, false);
    zero_fill.strip_sections();
    zero_fill.relocate(JMPREL, 1, 7, address(0x280));
    let (_, table) = zero_fill.inspect().unwrap();
    assert_eq!(named(&table, "puts").target, SymbolTarget::Unavailable);
    assert!(matches!(
        named(&table, "weak_import").target,
        SymbolTarget::ImportSlot(_)
    ));

    let mut overlap = fixture(64, Endian::Little, true, false);
    overlap.strip_sections();
    overlap.half(56, 4);
    overlap.program(3, 1, SLOT, 8);
    let (_, table) = overlap.inspect().unwrap();
    assert_eq!(named(&table, "puts").target, SymbolTarget::Unavailable);
    assert!(matches!(
        named(&table, "weak_import").target,
        SymbolTarget::ImportSlot(_)
    ));
}

fn aarch64_ilp32_fixture(endian: Endian, explicit_addends: bool) -> Fixture {
    let mut file = fixture(32, endian, true, false);
    file.half(16, 3); // ET_DYN.
    file.half(18, 183); // EM_AARCH64.
    if explicit_addends {
        for (index, tag, value) in [
            (14, DT_PLTREL, DT_RELA),
            (15, DT_PLTRELSZ, 12),
            (16, DT_RELA, address(REL)),
            (17, DT_RELASZ, 12),
            (18, DT_RELAENT, 12),
        ] {
            file.dynamic_tag(index, tag, value);
        }
        file.word(REL + 8, 8);
        file.word(JMPREL + 8, 12);
    }
    file.relocate(REL, 2, 181, address(SLOT + 4));
    file.relocate(JMPREL, 1, 182, address(SLOT));
    file.word(SLOT, address(TEXT));
    file
}

#[test]
fn aarch64_ilp32_loader_slots_keep_four_byte_and_record_provenance() {
    for endian in [Endian::Little, Endian::Big] {
        for rela in [false, true] {
            let file = aarch64_ilp32_fixture(endian, rela);
            let (_, sectionful) = file.inspect().unwrap();
            let mut sectionless = aarch64_ilp32_fixture(endian, rela);
            sectionless.strip_sections();
            let mut editor = navigation_editor(sectionless);
            let index = symbol_index(&mut editor, "weak_import");
            let image = editor.executable().unwrap();
            let symbols = editor.symbols().unwrap();
            assert_eq!(*symbols, sectionful);
            assert_eq!(image.machine, Machine::Aarch64);
            assert_eq!(image.bitness, 32);
            assert_eq!(image.endian, endian);
            for (name, symbol_at, relocation_at, slot, kind) in [
                ("puts", SYMBOLS + 16, JMPREL, SLOT, "JUMP_SLOT"),
                ("weak_import", SYMBOLS + 32, REL, SLOT + 4, "GLOB_DAT"),
            ] {
                let import = named(symbols, name);
                assert_eq!(import.record.offset.get(), symbol_at as u64);
                assert_eq!(import.record.len, 16);
                assert_eq!(
                    import.target,
                    SymbolTarget::ImportSlot(VirtualAddress::new(address(slot)))
                );
                assert!(import.detail.contains(&format!(
                    "{kind} pointer slot; relocation record FO {relocation_at:016X}+{:X}",
                    if rela { 12 } else { 8 },
                )));
                assert!(import.detail.contains("external code address unresolved"));
            }
            editor.dispatch(Command::GotoSymbol(index)).unwrap();
            assert_eq!(editor.cursor().get(), (SLOT + 4) as u64);
            editor.dispatch(Command::GotoSymbolRecord(index)).unwrap();
            assert_eq!(editor.cursor().get(), (SYMBOLS + 32) as u64);
            assert_eq!(editor.document().generation(), 0);
        }
    }
}

#[test]
fn aarch64_ilp32_rejects_bad_slots_without_hiding_symbol_records() {
    for endian in [Endian::Little, Endian::Big] {
        for (case, candidate) in [
            ("unaligned", SLOT + 1),
            ("short backing", 0xcfc),
            ("two distinct slots", SLOT),
            ("overlapping mappings", 0xd00),
        ] {
            let mut file = aarch64_ilp32_fixture(endian, false);
            file.strip_sections();
            file.relocate(JMPREL, 1, 182, address(candidate));
            match case {
                "short backing" => file.program(1, 1, STRINGS, candidate + 3 - STRINGS),
                "two distinct slots" => file.relocate(REL, 1, 181, address(SLOT + 4)),
                "overlapping mappings" => {
                    file.half(44, 5);
                    file.program(3, 1, candidate, 4);
                    file.program(4, 1, candidate, 4);
                }
                _ => {}
            }
            let (image, symbols) = file.inspect().unwrap();
            let import = symbols
                .entries
                .iter()
                .find(|symbol| symbol.name == "puts")
                .unwrap_or_else(|| panic!("{case} {endian:?}: {:?}", symbols.notes));
            assert_eq!(
                import.target,
                SymbolTarget::Unavailable,
                "{case} {endian:?}"
            );
            assert_eq!(import.record.offset.get(), (SYMBOLS + 16) as u64);
            assert_eq!(import.record.len, 16);
            if case != "two distinct slots" {
                assert!(
                    import
                        .detail
                        .contains(&format!("relocation record FO {JMPREL:016X}+8"))
                );
                assert_eq!(
                    named(&symbols, "weak_import").target.file_offset(&image),
                    Ok(FileOffset::new((SLOT + 4) as u64)),
                    "{case} {endian:?}"
                );
            }
        }
    }
}

#[test]
fn aarch64_ilp32_imports_cannot_claim_the_same_slot_for_different_symbols() {
    for endian in [Endian::Little, Endian::Big] {
        for rela in [false, true] {
            let fixture = || {
                let mut file = aarch64_ilp32_fixture(endian, rela);
                file.relocate(REL, 2, 181, address(SLOT));
                file
            };
            let (_, sectionful) = fixture().inspect().unwrap();
            let mut file = fixture();
            file.strip_sections();
            let mut editor = navigation_editor(file);
            let first = symbol_index(&mut editor, "puts");
            let symbols = editor.symbols().unwrap();
            assert_eq!(*symbols, sectionful);
            for (name, record) in [("puts", JMPREL), ("weak_import", REL)] {
                let import = named(symbols, name);
                assert_eq!(
                    import.target,
                    SymbolTarget::Unavailable,
                    "{name} {endian:?} rela={rela}: {}",
                    import.detail
                );
                let width = if rela { 12 } else { 8 };
                assert!(
                    import
                        .detail
                        .contains(&format!("relocation record FO {record:016X}+{width:X}"))
                );
            }

            let cursor = editor.cursor();
            let history = editor.navigation_order();
            assert!(editor.dispatch(Command::GotoSymbol(first)).is_err());
            assert_eq!(editor.cursor(), cursor);
            assert_eq!(editor.navigation_order(), history);
            editor.dispatch(Command::GotoSymbolRecord(first)).unwrap();
            assert_eq!(editor.cursor().get(), (SYMBOLS + 16) as u64);
            assert!(!editor.document().is_dirty());
        }
    }
}

#[test]
fn loader_relocation_types_respect_machine_and_pointer_width() {
    for (bits, machine, got, plt) in [
        (32, 40, Some(21), 22),
        (64, 183, Some(1025), 1026),
        (32, 243, None, 5),
        (64, 243, None, 5),
    ] {
        let mut fixture = fixture(bits, Endian::Big, true, false);
        fixture.strip_sections();
        fixture.half(18, machine);
        fixture.relocate(JMPREL, 1, plt, address(SLOT));
        let word = fixture.word_size();
        fixture.relocate(REL, 2, got.unwrap_or(2), address(SLOT + word));
        let (image, table) = fixture.inspect().unwrap();
        assert_eq!(
            named(&table, "puts")
                .target
                .file_offset(&image)
                .unwrap()
                .get(),
            SLOT as u64
        );
        assert_eq!(
            matches!(
                named(&table, "weak_import").target,
                SymbolTarget::ImportSlot(_)
            ),
            got.is_some()
        );
    }
}
