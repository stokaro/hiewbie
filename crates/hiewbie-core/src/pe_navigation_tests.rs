use crate::{
    Command, Document, Editor, FileOffset, MemorySource, ViewMode, formats::VirtualAddress,
};

#[path = "../../../tests/fixtures/pe_navigation.rs"]
mod fixture;
use fixture::{DATA_HEADER, OPTIONAL, TEXT_HEADER, put32};

fn editor(bytes: Vec<u8>) -> Editor<MemorySource> {
    Editor::new(Document::new(MemorySource::new(bytes)), false)
}

fn goto(editor: &mut Editor<MemorySource>, expression: &str, expected: u64) {
    editor.goto_expression(expression).unwrap();
    assert_eq!(editor.cursor().get(), expected, "{expression}");
}

fn reject(editor: &mut Editor<MemorySource>, expression: &str, diagnostic: &str) {
    let current = editor.cursor();
    let error = editor.goto_expression(expression).unwrap_err().to_string();
    assert!(error.contains(diagnostic), "{expression}: {error}");
    assert_eq!(editor.cursor(), current, "{expression}");
}

#[test]
fn pe_section_goto_accepts_raw_absolute_and_current_section_coordinates() {
    let original = fixture::pe32();
    let mut editor = editor(original.clone());
    for mode in [ViewMode::Hex, ViewMode::Code, ViewMode::Text] {
        editor.dispatch(Command::SetMode(mode)).unwrap();
        goto(&mut editor, "220", 0x220);
        goto(&mut editor, ".20", 0x20);
        goto(&mut editor, ".1040", 0x240);
        goto(&mut editor, "201", 0x201);
        goto(&mut editor, "..20", 0x220);
        goto(&mut editor, ".401020", 0x220);
        goto(&mut editor, ".402014", 0x414);
        goto(&mut editor, "..20", 0x420);
        goto(&mut editor, "..32t", 0x420);
    }
    editor.dispatch(Command::GotoPeSectionOffset(0x20)).unwrap();
    assert_eq!(editor.cursor().get(), 0x420);
    let alignment = editor
        .executable()
        .unwrap()
        .fields
        .iter()
        .find(|field| field.name == "Optional.SectionAlignment")
        .unwrap();
    assert_eq!(alignment.value, 0x1000);
    assert_eq!(
        (alignment.range.offset.get(), alignment.range.len),
        (0xb8, 4)
    );
    let mut unchanged = vec![0; original.len()];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut unchanged)
        .unwrap();
    assert_eq!(unchanged, original);
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.document().is_dirty());
}

#[test]
fn pe_section_goto_retains_pe32_plus_full_width_virtual_addresses() {
    let mut editor = editor(crate::symbol_fixtures::pe64());
    goto(&mut editor, ".140001001", 0x201);
    goto(&mut editor, "..20", 0x220);
    goto(&mut editor, ".20", 0x20);
    goto(&mut editor, ".1030", 0x230);
    goto(&mut editor, ".140001030", 0x230);
    reject(&mut editor, ".40001030", "no file-backed mapping");
}

#[test]
fn pe_section_goto_does_not_cross_zero_fill_padding_or_the_overlay() {
    let mut editor = editor(fixture::pe32());
    for outside in ["0", "1ff", "500", "5ff", "600"] {
        goto(
            &mut editor,
            outside,
            u64::from_str_radix(outside, 16).unwrap(),
        );
        reject(&mut editor, "..20", "cursor is outside a backed PE section");
    }
    goto(&mut editor, "201", 0x201);
    goto(&mut editor, "..1ff", 0x3ff);
    reject(&mut editor, "..200", "zero-fill");
    reject(&mut editor, "..280", "outside the current PE section");
    goto(&mut editor, "420", 0x420);
    reject(&mut editor, "..100", "outside the current PE section");
    reject(&mut editor, ".FFFFFFFFFFFFFFFFF", "does not fit");
}

#[test]
fn pe_file_view_and_dotted_goto_include_backed_padding_only() {
    use crate::formats::AddressError;

    let mut original = fixture::pe32();
    original[0x4ff..0x503].copy_from_slice(&[0xeb, 1, 0x90, 0xc3]);
    let mut editor = editor(original.clone());
    let address = VirtualAddress::new(0x402100);
    let padding = FileOffset::new(0x500);
    goto(&mut editor, ".402100", padding.get());
    let image = editor.executable().unwrap();
    assert_eq!(image.file_view_va(padding), Ok(address));
    assert_eq!(image.file_to_va(padding), Err(AddressError::Unmapped));
    assert_eq!(image.va_to_file(address), Err(AddressError::Unmapped));
    assert!(editor.dispatch(Command::GotoVirtual(address)).is_err());
    reject(&mut editor, ".401200", "zero-fill");
    reject(&mut editor, ".402200", "no file-backed mapping");
    goto(&mut editor, ".4021FF", 0x5ff);
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), padding);

    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    goto(&mut editor, ".4020FF", 0x4ff);
    let rows = editor.code_viewport(editor.cursor(), 2).unwrap();
    assert_eq!(rows[0].instruction.bytes[..2], [0xeb, 1]);
    assert_eq!(
        rows[0].instruction.direct_branch.unwrap().address.get(),
        0x402102
    );
    assert_eq!(rows[1].instruction.address.get(), 0x402101);
    editor
        .dispatch(Command::FollowBranch(rows[0].branch_number.unwrap()))
        .unwrap();
    assert_eq!(editor.cursor().get(), 0x502);
    assert_eq!(editor.document().generation(), 0);
    let mut unchanged = vec![0; original.len()];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut unchanged)
        .unwrap();
    assert_eq!(unchanged, original);
}

#[test]
fn pe_file_view_refuses_ambiguous_padding_and_respects_the_image_end() {
    use crate::formats::AddressError;

    for (field, value) in [(12, 0x2100), (20, 0x500)] {
        let mut bytes = fixture::pe32();
        bytes.resize(0x720, 0);
        put32(&mut bytes, TEXT_HEADER + field, value);
        let mut editor = editor(bytes);
        reject(&mut editor, ".402100", "overlapping mappings");
        assert_eq!(
            editor
                .executable()
                .unwrap()
                .file_view_va(FileOffset::new(0x500)),
            Err(AddressError::Ambiguous),
        );
    }
    let mut bytes = fixture::pe32();
    put32(&mut bytes, OPTIONAL + 56, 0x2140);
    let mut editor = editor(bytes);
    goto(&mut editor, ".40213F", 0x53f);
    reject(&mut editor, ".402140", "no file-backed mapping");
    assert_eq!(editor.view_address(FileOffset::new(0x540)), (0x540, false));
}

#[test]
fn pe_section_goto_uses_a_strict_alignment_boundary_without_absolute_fallback() {
    let mut bytes = fixture::pe32();
    put32(&mut bytes, OPTIONAL + 28, 0);
    // The first section name is independent of the header mapping.
    bytes[TEXT_HEADER..TEXT_HEADER + 8].copy_from_slice(b"headers\0");
    let mut editor = editor(bytes);
    reject(&mut editor, "..20", "cursor is outside a backed PE section");
    goto(&mut editor, "420", 0x420);
    goto(&mut editor, "..20", 0x420);
    goto(&mut editor, ".1000", 0x200);
    goto(&mut editor, "..20", 0x220);
    // The header really maps VA 0x100. A local error must not fall back to it.
    goto(&mut editor, "420", 0x420);
    reject(&mut editor, "..100", "outside the current PE section");
    editor
        .dispatch(Command::GotoVirtual(VirtualAddress::new(0x100)))
        .unwrap();
    assert_eq!(editor.cursor().get(), 0x100);
}

#[test]
fn pe_section_goto_refuses_aliases_in_either_direction() {
    for (field, value, origin) in [
        (20, 0x200, "201"),  // overlapping source disk ranges
        (12, 0x1000, "201"), // overlapping source virtual ranges
        (20, 0x220, "201"),  // only the destination disk range is ambiguous
        (12, 0x1020, "201"), // only the destination virtual range is ambiguous
    ] {
        let mut bytes = fixture::pe32();
        put32(&mut bytes, DATA_HEADER + field, value);
        let mut editor = editor(bytes);
        goto(&mut editor, origin, 0x201);
        reject(&mut editor, "..20", "overlapping mappings");
    }
}

#[test]
fn pe_section_goto_uses_the_current_logical_alignment_after_edit_and_undo() {
    let mut editor = editor(fixture::pe32());
    goto(&mut editor, ".401001", 0x201);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new((OPTIONAL + 32) as u64), &[0; 4])
        .unwrap();
    reject(&mut editor, "..20", "outside the current PE section");
    goto(&mut editor, ".401020", 0x220);
    editor.dispatch(Command::Undo).unwrap();
    goto(&mut editor, "..21", 0x221);
    editor.dispatch(Command::DiscardEdit).unwrap();
    assert!(!editor.document().is_dirty());
}

#[test]
fn pe_section_goto_leaves_explicit_raw_addressing_available() {
    let mut editor = editor(fixture::pe32());
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
        .unwrap();
    goto(&mut editor, ".1020", 0x20);
    assert!(editor.executable().is_none());
    editor.dispatch(Command::SetRaw(false)).unwrap();
    goto(&mut editor, ".401001", 0x201);
    goto(&mut editor, "..20", 0x220);
}

#[test]
fn file_offset_presentation_preserves_navigation_domain_and_decoding() {
    use crate::{BookmarkCommand, BookmarkViewport};
    let mut editor = editor(fixture::pe32());
    goto(&mut editor, ".401020", 0x220);
    let selected = editor.cursor();
    assert_eq!(editor.view_address(selected), (0x401020, true));
    editor.dispatch(Command::ToggleFileOffsets).unwrap();
    assert_eq!(editor.view_address(selected), (0x220, false));
    editor
        .dispatch(Command::Bookmark(BookmarkCommand::Store(
            BookmarkViewport::default(),
        )))
        .unwrap();
    goto(&mut editor, ".1040", 0x240);
    editor.dispatch(Command::ToggleFileOffsets).unwrap();
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), selected);
    assert!(editor.shows_file_offsets());
    editor.dispatch(Command::ToggleFileOffsets).unwrap();
    editor
        .dispatch(Command::Bookmark(BookmarkCommand::Recall))
        .unwrap();
    assert!(editor.shows_file_offsets());

    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let rows = editor.code_viewport(selected, 8).unwrap();
    assert_eq!(rows[0].instruction.address.get(), 0x401020);
    assert_eq!(
        rows[0].instruction.direct_branch.unwrap().address.get(),
        0x401026
    );
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor().get(), 0x226);
    editor.dispatch(Command::ToggleFileOffsets).unwrap();
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), selected);
    assert!(editor.shows_file_offsets());
    assert_eq!(editor.document().generation(), 0);
}
