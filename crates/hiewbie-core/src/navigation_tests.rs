use std::io;

use crate::calculator::result_entry;
use crate::formats::{Endian, VirtualAddress};
use crate::instructions::DecodeMode;
use crate::{
    BookmarkCommand, BookmarkViewport, ByteSource, Command, DisplayBaseRequest, Document, Editor,
    Effect, FileOffset, MAX_NAVIGATION_HISTORY, MemorySource, SearchProgress, SearchRepeat,
    SearchRequest, ViewMode,
};

#[test]
fn copied_addresses_keep_mapped_and_based_forms_without_leading_space() {
    let mut raw = editor(&[0; 32]);
    raw.dispatch(Command::Goto(offset(10))).unwrap();
    assert_eq!(raw.address_for_copy().unwrap(), "0000000A");
    raw.dispatch(Command::SetDisplayBase(DisplayBaseRequest::Add(0x100)))
        .unwrap();
    let based = raw.address_for_copy().unwrap();
    assert_eq!(based, "0000010A");
    raw.dispatch(Command::Goto(offset(0))).unwrap();
    raw.goto_display_expression(&based).unwrap();
    assert_eq!(raw.cursor(), offset(10));
    raw.dispatch(Command::SetDisplayBase(DisplayBaseRequest::Subtract(0x20)))
        .unwrap();
    assert_eq!(raw.address_for_copy().unwrap(), "-00000016");

    let mut mapped = editor(&crate::symbol_fixtures::pe64());
    mapped.refresh_analysis();
    mapped.dispatch(Command::Goto(offset(0x200))).unwrap();
    let copied = mapped.address_for_copy().unwrap();
    assert_eq!(copied, ".00000001`40001000");
    mapped.dispatch(Command::Goto(offset(0))).unwrap();
    mapped.goto_display_expression(&copied).unwrap();
    assert_eq!(mapped.cursor(), offset(0x200));
    assert!(!mapped.document().is_dirty());
}

#[test]
fn code_address_copy_uses_the_rendered_instruction_start() {
    let mut code = editor(&[0xe9, 0, 0, 0, 0, 0x90]).with_hiew_x86_decode();
    code.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    code.dispatch(Command::Goto(offset(2))).unwrap();
    let rows = code.code_viewport(offset(0), 3).unwrap();
    assert_eq!(rows[0].offset, offset(0));
    assert_eq!(code.address_for_copy().unwrap(), "00000000");

    code.dispatch(Command::Goto(offset(5))).unwrap();
    assert_eq!(code.address_for_copy().unwrap(), "00000005");
    assert!(!code.document().is_dirty());
}

#[test]
fn grouped_high_address_copies_and_goto_remain_exact() {
    struct Sparse;
    impl ByteSource for Sparse {
        fn len(&self) -> u64 {
            u64::MAX
        }

        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            let count = (u64::MAX - offset.get()).min(out.len() as u64) as usize;
            out[..count].fill(0);
            Ok(count)
        }
    }

    let mut editor = Editor::new(Document::new(Sparse), false);
    let high = u64::MAX - 1;
    editor.dispatch(Command::Goto(offset(high))).unwrap();
    assert_eq!(editor.address_for_copy().unwrap(), "FFFFFFFF`FFFFFFFE");
    editor.dispatch(Command::Goto(offset(0))).unwrap();
    editor.goto_display_expression("FFFFFFFF`FFFFFFFE").unwrap();
    assert_eq!(editor.cursor(), offset(high));
    editor.dispatch(Command::Goto(offset(0))).unwrap();
    editor.goto_display_expression("FFFFFFFFFFFFFFFEh").unwrap();
    assert_eq!(editor.cursor(), offset(high));
    for malformed in [
        "1`2",
        "FFFFFFFF`FFFFFFFF",
        "FFFFFFFF`FFFFFFFG",
        "FFFFFFFF`FFFFFFFE`0",
    ] {
        assert!(editor.goto_display_expression(malformed).is_err());
        assert_eq!(editor.cursor(), offset(high));
    }
    assert!(!editor.document().is_dirty());
}

#[test]
fn a_calculator_result_in_goto_uses_the_address_domains() {
    let mut editor = editor(&crate::symbol_fixtures::pe64());
    editor.refresh_analysis();
    let entry = |typed: &str, result| result_entry(typed, result, 16);
    editor.goto_display_expression(&entry("", 0x200)).unwrap();
    assert_eq!(editor.cursor(), offset(0x200));
    editor.goto_display_expression(&entry("+", 0x10)).unwrap();
    assert_eq!(editor.cursor(), offset(0x210));
    editor.goto_display_expression(&entry("-", 0x20)).unwrap();
    assert_eq!(editor.cursor(), offset(0x1F0));
    let address = editor.executable().unwrap().entry.unwrap().get();
    let copied = format!(".{address:X}");
    editor
        .goto_display_expression(&entry(".", address))
        .unwrap();
    let mapped = editor.cursor();
    editor.dispatch(Command::Goto(offset(0))).unwrap();
    editor.goto_display_expression(&copied).unwrap();
    assert_eq!(editor.cursor(), mapped);
    assert_ne!(mapped, offset(0));
    editor
        .dispatch(Command::SetDisplayBase(DisplayBaseRequest::Add(0x100)))
        .unwrap();
    editor.goto_display_expression(&entry("", 0x310)).unwrap();
    assert_eq!(editor.cursor(), offset(0x210));

    let before = (editor.cursor(), editor.navigation_order());
    for expression in [entry("", u64::MAX), entry("+", u64::MAX), "0x10h".into()] {
        assert!(
            editor.goto_display_expression(&expression).is_err(),
            "{expression}"
        );
        assert_eq!((editor.cursor(), editor.navigation_order()), before);
    }
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.document().is_dirty());
}

fn editor(bytes: &[u8]) -> Editor<MemorySource> {
    Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false)
}

fn offset(value: u64) -> FileOffset {
    FileOffset::new(value)
}

fn viewport(top: u64, column: u16) -> BookmarkViewport {
    BookmarkViewport {
        top: offset(top),
        column,
    }
}

fn return_to(editor: &mut Editor<MemorySource>, mode: ViewMode, at: u64, view: BookmarkViewport) {
    assert_eq!(
        editor.dispatch(Command::ReturnNavigation).unwrap(),
        Effect::RestoreNavigation(view)
    );
    assert_eq!(editor.mode(), mode);
    assert_eq!(editor.cursor(), offset(at));
}

#[test]
fn navigation_return_recovers_view_and_address_domain_across_modes() {
    let mut editor = editor(&crate::symbol_fixtures::pe64());
    editor.refresh_analysis();
    editor.dispatch(Command::Goto(offset(0x21a))).unwrap();
    let mapped = editor.decode_context();
    editor.set_navigation_viewport(viewport(0x200, 0));
    editor.goto_expression(".140001030").unwrap();

    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
        .unwrap();
    editor
        .dispatch(Command::SetEndian(Some(Endian::Big)))
        .unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
    editor.refresh_analysis();
    let raw = editor.decode_context();
    editor.set_navigation_viewport(viewport(0x230, 11));
    editor.goto_expression(".1250").unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();

    return_to(&mut editor, ViewMode::Text, 0x230, viewport(0x230, 11));
    assert_eq!(editor.decode_context(), raw);
    assert!(editor.executable().is_none());
    return_to(&mut editor, ViewMode::Hex, 0x21a, viewport(0x200, 0));
    assert_eq!(editor.decode_context(), mapped);
    assert!(editor.executable().is_some());
}

#[test]
fn navigation_return_matches_registered_goto_cycles() {
    let data = [0; 0x900];
    let mut simple = editor(&data);
    for location in ["10", "100", "280"] {
        simple.goto_expression(location).unwrap();
    }
    simple.dispatch(Command::Move(1)).unwrap();
    assert_eq!(simple.cursor(), offset(0x281));
    for at in [0x100, 0x10, 0, 0x100] {
        return_to(&mut simple, ViewMode::Hex, at, viewport(at, 0));
    }

    let mut duplicate = editor(&data);
    for location in ["10", "100", "10", "100"] {
        duplicate.goto_expression(location).unwrap();
    }
    for at in [0x10, 0x100, 0, 0x10, 0x100, 0] {
        return_to(&mut duplicate, ViewMode::Hex, at, viewport(at, 0));
    }

    let mut revisited = editor(&data);
    for location in ["10", "100", "280"] {
        revisited.goto_expression(location).unwrap();
    }
    for at in [0x100, 0x10] {
        return_to(&mut revisited, ViewMode::Hex, at, viewport(at, 0));
    }
    revisited.goto_expression("380").unwrap();
    assert!(revisited.goto_expression("200000").is_err());
    for at in [0x10, 0, 0x100, 0x10, 0, 0x100] {
        return_to(&mut revisited, ViewMode::Hex, at, viewport(at, 0));
    }
    assert_eq!(revisited.document().generation(), 0);
}

#[test]
fn navigation_return_matches_registered_goto_and_search_order() {
    let mut data = [b'.'; 0x900];
    for hit in [0x30, 0x120, 0x250, 0x350, 0x550] {
        data[hit] = b'A';
    }
    let mut editor = editor(&data);
    editor.goto_expression("10").unwrap();
    editor.start_search(SearchRequest::bytes(vec![b'A']).unwrap());
    assert_eq!(
        editor.step_search(0x900).unwrap(),
        Some(SearchProgress::Found(offset(0x30)))
    );
    editor.set_navigation_viewport(viewport(0, 0));
    editor.goto_expression("240").unwrap();
    editor.start_search(SearchRequest::bytes(vec![b'A']).unwrap());
    assert_eq!(
        editor.step_search(0x900).unwrap(),
        Some(SearchProgress::Found(offset(0x250)))
    );
    editor.set_navigation_viewport(viewport(0x190, 0));
    for (at, top) in [(0x250, 0x190), (0x30, 0), (0, 0), (0x250, 0x190)] {
        return_to(&mut editor, ViewMode::Hex, at, viewport(top, 0));
    }
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(0x900).unwrap(),
        Some(SearchProgress::Found(offset(0x350)))
    );
    assert_eq!(editor.document().generation(), 0);
}

#[test]
fn all_three_bookmark_tables_keep_their_own_numbers_and_views() {
    use crate::{BOOKMARK_SLOTS, BookmarkMark};
    use BookmarkCommand::{Delete, Select, Store};

    let data = [0xcc; 512];
    let mut editor = editor(&data);
    let modes = [
        (ViewMode::Text, 32),
        (ViewMode::Hex, 160),
        (ViewMode::Code, 288),
    ];
    for (mode, base) in modes {
        editor.dispatch(Command::SetMode(mode)).unwrap();
        for i in 1..=BOOKMARK_SLOTS as u64 + 1 {
            editor
                .dispatch(Command::Goto(offset(base + 3 * i)))
                .unwrap();
            editor
                .dispatch(Command::Bookmark(Store(viewport(base + i, 0))))
                .unwrap();
        }
        assert_eq!(editor.bookmark_marks()[7], BookmarkMark::Current);
        editor.dispatch(Command::Bookmark(Select(4))).unwrap();
        editor.dispatch(Command::Bookmark(Delete)).unwrap();
        assert_eq!(editor.bookmark_marks()[3], BookmarkMark::Empty);
    }
    for (mode, base) in modes {
        editor.dispatch(Command::SetMode(mode)).unwrap();
        for slot in (1..=8).rev() {
            let previous = editor.cursor();
            let effect = editor.dispatch(Command::Bookmark(Select(slot))).unwrap();
            assert_eq!(editor.mode(), mode);
            if slot == 4 {
                assert_eq!(effect, Effect::None);
                assert_eq!(editor.cursor(), previous);
            } else {
                let i = u64::from(slot);
                assert_eq!(editor.cursor(), offset(base + 3 * i));
                assert_eq!(effect, Effect::RestoreBookmark(viewport(base + i, 0)));
            }
        }
        editor.dispatch(Command::Goto(offset(base + 100))).unwrap();
        editor
            .dispatch(Command::Bookmark(Store(viewport(base + 90, 0))))
            .unwrap();
        assert_eq!(editor.bookmark_marks()[3], BookmarkMark::Current);
    }
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.document().is_dirty());
    let mut actual = [0; 512];
    editor
        .document_mut()
        .read_at(offset(0), &mut actual)
        .unwrap();
    assert_eq!(actual, data);
}

#[test]
fn mapped_nested_returns_keep_reference_cycle_bookmarks_and_next_byte_hit() {
    let mut data = crate::symbol_fixtures::pe64();
    // Entry at 200h and a second jump at 218h both reach 206h.
    // The byte search has a second match at 220h.
    data[0x206..0x208].copy_from_slice(&[0xeb, 4]);
    data[0x208..0x220].fill(0x90);
    data[0x20c] = 0xc3;
    data[0x218..0x21a].copy_from_slice(&[0xeb, 0xec]);
    data[0x220..0x222].copy_from_slice(&[0xeb, 4]);
    let mut editor = editor(&data).with_hiew_x86_decode();
    editor.refresh_analysis();
    let mapped = editor.decode_context();
    editor.dispatch(Command::Goto(offset(0x10))).unwrap();
    editor.set_navigation_viewport(viewport(0, 0));
    editor.goto_expression(".140001002").unwrap();
    editor.start_search(SearchRequest::bytes(vec![0xeb, 4]).unwrap());
    assert_eq!(
        editor.step_search(4096).unwrap(),
        Some(SearchProgress::Found(offset(0x206)))
    );
    editor.set_navigation_viewport(viewport(0x160, 0));
    editor
        .dispatch(Command::Bookmark(BookmarkCommand::Store(viewport(
            0x160, 0,
        ))))
        .unwrap();
    let marks = editor.bookmark_marks();
    for (command, at, top) in [
        (Command::FindReferences, 0x200, 0x1ea),
        (Command::NextReference, 0x218, 0x202),
    ] {
        editor.dispatch(command).unwrap();
        // Metadata and the first executable span can occupy separate steps.
        let result = (0..8)
            .filter_map(|_| editor.step_search(4096).unwrap())
            .find(|step| !matches!(step, SearchProgress::Pending { .. }));
        assert_eq!(result, Some(SearchProgress::Found(offset(at))));
        assert_eq!(editor.mode(), ViewMode::Code);
        editor.set_reference_viewport_top(offset(top));
        assert_eq!(editor.last_search_hit(), Some(offset(0x206)));
    }
    for (from, to) in [(0x218, 0x206), (0x206, 0x20c)] {
        assert_eq!(editor.cursor(), offset(from));
        editor.code_viewport(offset(from), 1).unwrap();
        editor.set_navigation_viewport(viewport(from, 0));
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), offset(to));
    }
    editor.set_navigation_viewport(viewport(0x20c, 0));
    editor
        .dispatch(Command::GotoFileTarget(offset(0x80)))
        .unwrap();
    assert_eq!(editor.cursor(), offset(0x80));
    for at in [0x20c, 0x206, 0x218] {
        return_to(&mut editor, ViewMode::Code, at, viewport(at, 0));
        assert_eq!(editor.decode_context(), mapped);
        assert_eq!(editor.last_search_hit(), Some(offset(0x206)));
    }
    for (at, top) in [(0x218, 0x202), (0x200, 0x1ea)] {
        assert_eq!(
            editor.dispatch(Command::ReturnNavigation).unwrap(),
            Effect::PositionViewport(offset(top))
        );
        assert_eq!(editor.cursor(), offset(at));
        assert_eq!(editor.mode(), ViewMode::Code);
    }
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    return_to(&mut editor, ViewMode::Hex, 0x206, viewport(0x160, 0));
    assert_eq!(editor.bookmark_marks(), marks);
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(4096).unwrap(),
        Some(SearchProgress::Found(offset(0x220)))
    );
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.document().is_dirty());
    let mut actual = vec![0; data.len()];
    editor
        .document_mut()
        .read_at(offset(0), &mut actual)
        .unwrap();
    assert_eq!(actual, data);
}

#[test]
fn navigation_return_preserves_search_resume_and_bookmarks() {
    let mut editor = editor(b"----a----a---b");
    editor.dispatch(Command::Goto(offset(1))).unwrap();
    editor
        .dispatch(Command::Bookmark(BookmarkCommand::Store(viewport(0, 0))))
        .unwrap();
    let marks = editor.bookmark_marks();
    editor.set_navigation_viewport(viewport(0, 0));
    editor.start_search(SearchRequest::bytes(vec![b'a']).unwrap());
    assert_eq!(
        editor.step_search(16).unwrap(),
        Some(SearchProgress::Found(offset(4)))
    );
    editor.set_navigation_viewport(viewport(0, 0));
    return_to(&mut editor, ViewMode::Hex, 4, viewport(0, 0));
    assert_eq!(editor.last_search_hit(), Some(offset(4)));
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(16).unwrap(),
        Some(SearchProgress::Found(offset(9)))
    );
    editor.dispatch(Command::Goto(offset(11))).unwrap();
    editor.set_navigation_viewport(viewport(2, 0));
    editor.dispatch(Command::GotoLastSearchHit).unwrap();
    return_to(&mut editor, ViewMode::Hex, 11, viewport(2, 0));
    return_to(&mut editor, ViewMode::Hex, 9, viewport(9, 0));
    return_to(&mut editor, ViewMode::Hex, 4, viewport(0, 0));
    assert_eq!(editor.bookmark_marks(), marks);
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.document().is_dirty());
}

#[test]
fn navigation_return_records_only_the_accepted_search_hit() {
    let mut data = [0; 256];
    data[150] = 0xf4;
    let mut editor = editor(&data);
    editor.dispatch(Command::Goto(offset(12))).unwrap();
    editor.set_navigation_viewport(viewport(0, 8));
    editor.start_search(SearchRequest::bytes(vec![0xf4]).unwrap());
    assert!(matches!(
        editor.step_search(16).unwrap(),
        Some(SearchProgress::Pending { .. })
    ));
    editor.dispatch(Command::Goto(offset(42))).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    while editor.is_searching() {
        editor.step_search(32).unwrap();
    }
    assert_eq!(editor.cursor(), offset(150));
    return_to(&mut editor, ViewMode::Code, 150, viewport(150, 0));
    return_to(&mut editor, ViewMode::Code, 150, viewport(150, 0));
}

#[test]
fn navigation_return_records_successful_header_jumps_only() {
    let mut editor = editor(&crate::symbol_fixtures::pe64());
    editor.dispatch(Command::Goto(offset(0x10))).unwrap();
    editor.refresh_analysis();
    let field = editor.executable().unwrap().fields[0].range.offset;
    editor.dispatch(Command::GotoFileTarget(field)).unwrap();
    assert_eq!(editor.cursor(), field);
    editor.dispatch(Command::GotoEntry).unwrap();
    assert!(
        editor
            .dispatch(Command::GotoFileTarget(offset(u64::MAX)))
            .is_err()
    );
    assert!(editor.goto_expression(".10000000000000000").is_err());
    assert!(editor.goto_expression(".99999999").is_err());

    let cursor = editor.cursor();
    editor.start_search(SearchRequest::bytes(vec![0x4d, 0x5a]).unwrap());
    assert_eq!(
        editor.step_search(0x1000).unwrap(),
        Some(SearchProgress::NotFound)
    );
    editor.start_search(SearchRequest::bytes(vec![0x90]).unwrap());
    editor.cancel_search();
    assert_eq!(editor.cursor(), cursor);

    return_to(
        &mut editor,
        ViewMode::Hex,
        field.get(),
        viewport(field.get(), 0),
    );
    return_to(&mut editor, ViewMode::Hex, 0x10, viewport(0x10, 0));
    return_to(
        &mut editor,
        ViewMode::Hex,
        field.get(),
        viewport(field.get(), 0),
    );
}

#[test]
fn navigation_return_uses_the_most_recent_jump_and_preserves_branch_zero() {
    let mut data = [0xcc; 48];
    data[..2].copy_from_slice(&[0xeb, 6]);
    let mut editor = editor(&data).with_hiew_x86_decode();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), offset(8));
    editor.goto_expression("10").unwrap();
    return_to(&mut editor, ViewMode::Code, 8, viewport(8, 0));
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), offset(0));

    editor.dispatch(Command::FollowBranch(1)).unwrap();
    editor.goto_expression("10").unwrap();
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), offset(0));
    return_to(&mut editor, ViewMode::Code, 8, viewport(8, 0));
}

#[test]
fn explicit_decode_changes_retire_branch_returns_but_keep_goto_history() {
    use crate::instructions::ArmRevision;

    for command in [
        Command::SetDecodeMode(Some(DecodeMode::Thumb)),
        Command::SetEndian(Some(Endian::Big)),
        Command::SetRawBase(VirtualAddress::new(0x1000)),
        Command::SetRaw(false),
        Command::SetArmRevision(Some(ArmRevision::V6)),
    ] {
        // Thumb BX PC at 4 branches to the backed A32 word at 8.
        let bytes = [0x00, 0xbf, 0, 0, 0x78, 0x47, 0, 0, 0, 0, 0xa0, 0xe1];
        let mut editor = editor(&bytes);
        editor.dispatch(Command::SetRaw(true)).unwrap();
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::Thumb)))
            .unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.goto_expression("4").unwrap();
        editor.code_rows(1).unwrap();
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), offset(8));
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));

        editor.dispatch(command).unwrap();
        editor.refresh_analysis();
        let context = editor.decode_context();
        assert!(
            editor.dispatch(Command::ReturnBranch).is_err(),
            "{command:?}"
        );
        assert_eq!(editor.cursor(), offset(8));
        assert_eq!(editor.decode_context(), context);
        // Backspace can still return to the ordinary Goto origin.
        return_to(&mut editor, ViewMode::Code, 0, viewport(0, 0));
    }
}

#[test]
fn decoder_profile_changes_expire_reference_hits_but_keep_the_list_query_position() {
    for from_list in [false, true] {
        let data = [0xeb, 2, 0xcc, 0xcc, 0xcc];
        let mut editor = editor(&data).with_hiew_x86_decode();
        editor.dispatch(Command::Goto(offset(4))).unwrap();
        if from_list {
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: None,
                    raw_pointers: None,
                })
                .unwrap();
            for _ in 0..data.len() {
                editor.step_reference_list(64).unwrap();
            }
            editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
        } else {
            editor.dispatch(Command::FindReferences).unwrap();
            assert_eq!(
                editor.step_search(64).unwrap(),
                Some(SearchProgress::Found(offset(0)))
            );
        }
        assert_eq!(editor.cursor(), offset(0));
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)))
            .unwrap();
        assert!(editor.reference_list().is_none());
        assert!(editor.dispatch(Command::NextReference).is_err());
        assert!(editor.dispatch(Command::ReturnBranch).is_err());
        if from_list {
            return_to(&mut editor, ViewMode::Hex, 4, viewport(4, 0));
            assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_16));
            assert!(editor.reference_list().is_none());
        } else {
            editor.dispatch(Command::SetDecodeMode(None)).unwrap();
            editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
            assert_eq!(
                editor.dispatch(Command::ReturnNavigation).unwrap(),
                Effect::None
            );
            assert_eq!(editor.cursor(), offset(0));
        }
    }
}

#[test]
fn branch_return_survives_same_profile_and_byte_edit_then_expires_on_save() {
    let bytes = [0xeb, 2, 0xcc, 0xcc, 0xcc];
    let mut editor = editor(&bytes).with_hiew_x86_decode();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
        .unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
        .unwrap();
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), offset(0));

    editor.dispatch(Command::FollowBranch(1)).unwrap();
    editor.document_mut().overwrite(offset(4), &[0xc3]).unwrap();
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), offset(0));
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    editor.complete_save(MemorySource::new([0xeb, 2, 0xcc, 0xcc, 0xc3].to_vec()));
    assert!(editor.dispatch(Command::ReturnBranch).is_err());
    assert_eq!(editor.cursor(), offset(4));
}

#[test]
fn navigation_return_restores_reference_origins_without_consuming_the_hit_cycle() {
    let mut data = [0xcc; 0x80];
    // Both instructions jump to 40h.
    data[0..2].copy_from_slice(&[0xeb, 0x3e]);
    data[8..10].copy_from_slice(&[0xeb, 0x36]);
    let mut editor = editor(&data).with_hiew_x86_decode();
    editor.dispatch(Command::Goto(offset(0x25))).unwrap();
    editor.set_navigation_viewport(viewport(0x10, 0));
    editor.goto_expression("40").unwrap();

    editor.set_navigation_viewport(viewport(0x30, 0));
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        editor.scan_search(0x80).unwrap(),
        Some(SearchProgress::Found(offset(0)))
    );
    assert_eq!(editor.cursor(), offset(0x40));
    assert_eq!(editor.mode(), ViewMode::Hex);
    editor.accept_search_result().unwrap();
    assert_eq!(
        (editor.mode(), editor.cursor()),
        (ViewMode::Code, offset(0))
    );

    editor.set_navigation_viewport(viewport(0, 0));
    editor.dispatch(Command::NextReference).unwrap();
    assert_eq!(
        editor.step_search(0x80).unwrap(),
        Some(SearchProgress::Found(offset(8)))
    );
    editor.dispatch(Command::NextReference).unwrap();
    assert_eq!(
        editor.step_search(0x80).unwrap(),
        Some(SearchProgress::NotFound)
    );

    for expected in [8, 0] {
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), offset(expected));
        assert_eq!(editor.mode(), ViewMode::Code);
    }
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), offset(8));
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    return_to(&mut editor, ViewMode::Hex, 0x40, viewport(0x30, 0));
    return_to(&mut editor, ViewMode::Hex, 0x25, viewport(0x10, 0));
    return_to(&mut editor, ViewMode::Hex, 0x40, viewport(0x30, 0));

    editor.dispatch(Command::GotoHexEof).unwrap();
    assert!(editor.dispatch(Command::FindReferences).is_err());
    assert_eq!(editor.cursor(), offset(0x80));
    assert!(!editor.is_searching());
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    for expected in [0, 8, 0] {
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), offset(expected));
    }
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.document().is_dirty());
}

#[test]
fn navigation_return_ignores_stale_reference_hits_after_an_edit() {
    let data = [0x90, 0xeb, 0xfd, 0xcc, 0xcc];
    let mut editor = editor(&data).with_hiew_x86_decode();
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        editor.step_search(16).unwrap(),
        Some(SearchProgress::Found(offset(1)))
    );
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(0xcc)).unwrap();
    editor.dispatch(Command::DiscardEdit).unwrap();
    // The edit began at the hit.
    assert_eq!(editor.cursor(), offset(1));
    assert_eq!(
        editor.dispatch(Command::ReturnNavigation).unwrap(),
        Effect::None
    );
    assert!(editor.dispatch(Command::ReturnBranch).is_err());
    assert_eq!(editor.cursor(), offset(1));
}

#[test]
fn navigation_return_keeps_only_the_latest_bounded_positions() {
    let data = vec![0; MAX_NAVIGATION_HISTORY + 4];
    let mut editor = editor(&data);
    for n in 1..=MAX_NAVIGATION_HISTORY + 2 {
        editor.goto_expression(&format!("{n:X}")).unwrap();
        editor.goto_expression(&format!("{n:X}")).unwrap();
    }
    for at in (2..MAX_NAVIGATION_HISTORY + 2).rev() {
        return_to(
            &mut editor,
            ViewMode::Hex,
            at as u64,
            viewport(at as u64, 0),
        );
    }
    let latest = (MAX_NAVIGATION_HISTORY + 1) as u64;
    return_to(&mut editor, ViewMode::Hex, latest, viewport(latest, 0));
}

#[test]
fn navigation_return_invalidates_stale_edits_and_same_length_replacement() {
    let original = b"abcdef";
    let mut editor = editor(original);
    editor.goto_expression("2").unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    assert!(editor.dispatch(Command::ReturnNavigation).is_err());
    editor.dispatch(Command::WriteByte(b'Z')).unwrap();
    editor.dispatch(Command::RestorePreviousByte).unwrap();
    assert_eq!(editor.cursor(), offset(2));
    assert!(!editor.document().is_dirty());
    editor.dispatch(Command::DiscardEdit).unwrap();
    assert_eq!(
        editor.dispatch(Command::ReturnNavigation).unwrap(),
        Effect::None
    );
    assert_eq!(editor.cursor(), offset(2));

    editor.goto_expression("5").unwrap();
    editor.complete_save(MemorySource::new(b"uvwxyz".to_vec()));
    assert_eq!(
        editor.dispatch(Command::ReturnNavigation).unwrap(),
        Effect::None
    );
    assert_eq!(editor.cursor(), offset(5));
    let mut data = [0; 6];
    editor.document_mut().read_at(offset(0), &mut data).unwrap();
    assert_eq!(&data, b"uvwxyz");
}
