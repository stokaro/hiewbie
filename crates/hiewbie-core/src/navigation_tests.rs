use crate::formats::{Endian, VirtualAddress};
use crate::instructions::DecodeMode;
use crate::{
    BookmarkCommand, BookmarkViewport, Command, Document, Editor, Effect, FileOffset,
    MAX_NAVIGATION_HISTORY, MemorySource, SearchProgress, SearchRepeat, SearchRequest, ViewMode,
};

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
    assert_eq!(editor.cursor(), offset(2));
    assert_eq!(
        editor.dispatch(Command::ReturnNavigation).unwrap(),
        Effect::None
    );
    assert!(editor.dispatch(Command::ReturnBranch).is_err());
    assert_eq!(editor.cursor(), offset(2));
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
