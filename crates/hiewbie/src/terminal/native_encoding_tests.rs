//! Generated fixtures; no HIEW table data is used.
use super::*;
use hiewbie_core::encoding::{self, EncodingId};

fn choose_native(ui: &mut Ui<MemorySource>, name: &str) {
    key(ui, KeyCode::F(8));
    // Reopening an existing native selection already opens the catalog.
    if !screen(ui, 80, 25).contains("Native encodings") {
        key(ui, KeyCode::F(2));
    }
    type_text(ui, name);
    key(ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
}

fn utf32_le(text: &str) -> Vec<u8> {
    text.chars()
        .flat_map(|ch| u32::from(ch).to_le_bytes())
        .collect()
}

#[test]
fn native_iso_text_patch_previews_before_staging_and_keeps_undo() {
    let source = b"pre\x1b$B$\x22$\x24\x1b(BZ";
    let mut ui = ui(source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    choose_native(&mut ui, "iso-2022-jp");
    for apply in [false, true] {
        control(&mut ui, KeyCode::Char('e'));
        assert!(screen(&mut ui, 80, 25).contains("Edit ISO-2022-JP text"));
        type_text(&mut ui, "6");
        key(&mut ui, KeyCode::Tab);
        type_text(&mut ui, "2");
        key(&mut ui, KeyCode::Tab);
        ui.paste("A");
        key(&mut ui, KeyCode::Enter);
        assert!(ui.text_patch_pending());
        for _ in 0..8 {
            ui.step_text_patch();
        }
        let preview = screen(&mut ui, 80, 25);
        assert!(preview.contains("Source 0x3 + 0x5"), "{preview}");
        assert!(preview.contains("41 1B 24 42"), "{preview}");
        assert!(preview.contains("State transitions"), "{preview}");
        assert_eq!(bytes(&mut ui), source);
        assert!(!ui.editor.is_editing());
        key(&mut ui, if apply { KeyCode::Enter } else { KeyCode::Esc });
        assert!(ui.dialog.is_none());
    }
    assert!(ui.editor.is_editing(), "{}", ui.message);
    assert_eq!(bytes(&mut ui), b"preA\x1b$B$\x24\x1b(BZ");
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), source);
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), b"preA\x1b$B$\x24\x1b(BZ");
    ui.dispatch(Command::DiscardEdit);
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn native_picker_filters_aliases_previews_and_cancels_without_mutation() {
    let source = b"\xcf\xf0\xe8\xe2\xe5\xf2\r\n";
    let mut ui = ui(source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    let original = screen(&mut ui, 80, 25);
    let cursor = ui.editor.cursor();
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(2));
    type_text(&mut ui, "1251");
    let preview = screen(&mut ui, 80, 25);
    assert!(preview.contains("windows-1251"), "{preview}");
    assert!(preview.contains("Привет"), "{preview}");
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), original);
    assert_eq!(ui.editor.cursor(), cursor);
    assert_eq!(ui.editor.document().generation(), 0);
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
    choose_native(&mut ui, "1251");
    assert!(screen(&mut ui, 80, 25).contains("Привет"));
    assert_eq!(
        ui.current_text_profile(),
        hiewbie_core::strings::StringEncoding::Native(encoding::resolve("1251").unwrap())
    );
    assert_eq!(ui.editor.document().generation(), 0);
}

#[test]
fn native_catalog_selects_every_profile_without_editing_the_document() {
    // The P0 contract is independent of the generated catalog's contents.
    let named = [
        "ascii",
        "utf-8",
        "utf-16le",
        "utf-16be",
        "utf-16",
        "utf-32le",
        "utf-32be",
        "utf-32",
        "koi8-r",
        "koi8-u",
        "tis-620",
        "macroman",
        "maccyrillic",
    ];
    let iso = (1..=16)
        .filter(|&part| part != 12)
        .map(|part| format!("iso-8859-{part}"));
    let windows = (1250..=1258).map(|page| format!("windows-{page}"));
    let oem = [
        437, 720, 737, 775, 850, 852, 855, 857, 858, 860, 861, 862, 863, 864, 865, 866, 869,
    ]
    .map(|page| format!("cp{page}"));
    for required in named
        .into_iter()
        .map(ToOwned::to_owned)
        .chain(iso)
        .chain(windows)
        .chain(oem)
    {
        assert!(
            encoding::resolve(&required).is_some(),
            "P0 profile {required}"
        );
    }

    let source = b"AB\xffC\n";
    let mut ui = ui(source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    for profile in encoding::profiles() {
        let name = profile.id.as_str();
        choose_native(&mut ui, name);
        assert_eq!(
            ui.text.encoding.annotation_profile().native_encoding,
            Some(profile.id),
            "{name}",
        );
        let decoder = match profile.id {
            EncodingId::UTF16 => EncodingId::UTF16BE,
            EncodingId::UTF32 => EncodingId::UTF32BE,
            id => id,
        };
        assert_eq!(
            ui.current_text_profile(),
            hiewbie_core::strings::StringEncoding::Native(decoder),
            "{name}",
        );
        assert_eq!(ui.editor.document().generation(), 0, "{name}");
        assert_eq!(bytes(&mut ui), source, "{name}");
        assert!(!ui.editor.document().is_dirty(), "{name}");
    }
}

#[test]
fn native_auto_uses_the_legacy_profile_and_explicit_detection_leaves_manual_selection_untouched() {
    let profile = encoding::resolve("windows-1250").unwrap();
    let source = encoding::encode(
        profile,
        &"Příliš žluťoučký kůň úpěl ďábelské ódy.\n".repeat(10),
    )
    .unwrap();
    let mut automatic = ui(&source);
    automatic.dispatch(Command::SetMode(ViewMode::Text));
    assert!(screen(&mut automatic, 80, 25).contains("Příliš žluťoučký kůň"));
    assert_eq!(
        automatic.current_text_profile(),
        hiewbie_core::strings::StringEncoding::Native(profile)
    );
    automatic.begin_edit();
    assert!(automatic.editor.is_editing());
    automatic.enter_text_character('Č');
    assert_eq!(
        bytes(&mut automatic)[0],
        encoding::encode_char(profile, 'Č').unwrap()
    );
    control(&mut automatic, KeyCode::Char('z'));
    assert_eq!(bytes(&mut automatic), source);
    automatic.dispatch(Command::DiscardEdit);

    let mut binary = b"MZ\0\0".to_vec();
    binary.extend_from_slice(&source);
    let mut selected = ui(&binary);
    selected.dispatch(Command::SetMode(ViewMode::Text));
    choose_native(&mut selected, "windows-1251");
    selected.dispatch(Command::SetMode(ViewMode::Hex));
    selected.dispatch(Command::Goto(FileOffset::new(4)));
    selected.dispatch(Command::ToggleBlock);
    selected.dispatch(Command::Goto(FileOffset::new(binary.len() as u64 - 1)));
    selected.dispatch(Command::ToggleBlock);
    selected.dispatch(Command::SetMode(ViewMode::Text));
    let cursor = selected.editor.cursor();
    let block = selected.editor.block_selection();
    key(&mut selected, KeyCode::F(8));
    key(&mut selected, KeyCode::F(7));
    let preview = screen(&mut selected, 80, 25);
    assert!(preview.contains("Windows-1250"), "{preview}");
    assert!(preview.contains("Selection 0x4"), "{preview}");
    key(&mut selected, KeyCode::Esc);
    key(&mut selected, KeyCode::Esc);
    assert_eq!(selected.editor.cursor(), cursor);
    assert_eq!(selected.editor.block_selection(), block);
    assert_eq!(
        selected.current_text_profile(),
        hiewbie_core::strings::StringEncoding::Native(encoding::resolve("windows-1251").unwrap())
    );
    assert_eq!(selected.editor.document().generation(), 0);
    assert!(!selected.editor.document().is_dirty());
    assert_eq!(bytes(&mut selected), binary);
}

#[test]
fn native_picker_empty_filter_and_resize_never_apply_a_stale_row() {
    let source = b"abc";
    let mut ui = ui(source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(2));
    type_text(&mut ui, "does-not-exist");
    assert!(screen(&mut ui, 80, 25).contains("No matching encodings"));
    for (width, height) in [(12, 4), (30, 8), (120, 45)] {
        screen(&mut ui, width, height);
    }
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(ui.dialog, Some(Dialog::TextEncoding(_))));
    control(&mut ui, KeyCode::Char('u'));
    type_text(&mut ui, "utf-32le");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(
        ui.current_text_profile(),
        hiewbie_core::strings::StringEncoding::Native(EncodingId::UTF32LE)
    );
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn utf32_auto_recognizes_longest_bom_and_keeps_source_offsets_in_edit_and_search() {
    let source = utf32_le("\u{feff}A😀B\r\nC");
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    let view = screen(&mut ui, 80, 25);
    assert!(view.contains("A😀 B"), "{view}");
    assert_eq!(
        ui.current_text_profile(),
        hiewbie_core::strings::StringEncoding::Native(EncodingId::UTF32LE)
    );
    ui.dispatch(Command::Goto(FileOffset::new(8)));
    ui.dispatch(Command::BeginEdit);
    ui.enter_text_character('Ж');
    let mut expected = source.clone();
    expected[8..12].copy_from_slice(&u32::from('Ж').to_le_bytes());
    assert_eq!(bytes(&mut ui), expected);
    ui.dispatch(Command::Undo);
    assert_eq!(bytes(&mut ui), source);
    ui.dispatch(Command::DiscardEdit);
    ui.dispatch(Command::Goto(FileOffset::new(0)));
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "😀");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(8));
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn native_legacy_strict_edit_rejects_unrepresentable_text_and_undo_keeps_bytes() {
    let source = b"A\xe9B";
    let mut ui = ui(source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    choose_native(&mut ui, "iso-8859-1");
    ui.dispatch(Command::Goto(FileOffset::new(1)));
    ui.dispatch(Command::BeginEdit);
    ui.enter_text_character('€');
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
    ui.enter_text_character('ñ');
    assert_eq!(bytes(&mut ui), b"A\xf1B");
    ui.dispatch(Command::Undo);
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn native_utf32_refuses_unaligned_edit_without_changing_transaction() {
    let source = utf32_le("AB");
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    choose_native(&mut ui, "utf-32le");
    ui.dispatch(Command::Goto(FileOffset::new(1)));
    ui.dispatch(Command::BeginEdit);
    ui.enter_text_character('C');
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
}

#[test]
fn native_multibyte_edit_rejects_trail_byte_cursor_and_keeps_adjacent_sequences() {
    // CP932: Japanese HIRAGANA LETTER A = 82 A0, I = 82 A2.
    let source = b"!\x82\xa0\x82\xa2!";
    let mut ui = ui(source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    choose_native(&mut ui, "932");
    assert!(screen(&mut ui, 80, 25).contains("あ い"));
    ui.dispatch(Command::Goto(FileOffset::new(2)));
    ui.dispatch(Command::BeginEdit);
    ui.enter_text_character('う');
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
    ui.dispatch(Command::Goto(FileOffset::new(1)));
    ui.enter_text_character('う');
    assert_eq!(bytes(&mut ui), b"!\x82\xa4\x82\xa2!");
    ui.dispatch(Command::Undo);
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn native_iso2022_view_recovers_state_at_goto_and_over_line_boundaries() {
    // Generated JIS X 0208 designations and scalar pairs for あ / い.
    let source = b"\x1b$B$\x22$\x24\x1b(B\r\n\x1b$B$\x22\x1b(B\r\n";
    let mut ui = ui(source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    choose_native(&mut ui, "iso-2022-jp");
    let shown = screen(&mut ui, 80, 25);
    assert!(shown.contains("あ い"), "{shown}");
    assert!(
        shown.lines().filter(|line| line.contains('あ')).count() >= 2,
        "{shown}"
    );
    ui.dispatch(Command::Goto(FileOffset::new(5)));
    assert!(screen(&mut ui, 80, 25).contains('い'));
    key(&mut ui, KeyCode::Down);
    assert!(screen(&mut ui, 80, 25).contains('あ'));
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn native_stateful_goto_starts_bounded_indexing_on_a_tebibyte_source() {
    let largest = Rc::new(Cell::new(0));
    let source = LargeSource {
        len: 1 << 40,
        largest_read: Rc::clone(&largest),
    };
    let mut ui = Ui::new(
        Editor::new(Document::new(source), false),
        "synthetic.iso2022".into(),
    );
    ui.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(2));
    type_text(&mut ui, "iso-2022-jp");
    key(&mut ui, KeyCode::Enter);
    ui.dispatch(Command::Goto(FileOffset::new((1 << 40) - 1024)));
    let shown = screen(&mut ui, 80, 25);
    assert!(
        shown.contains("Indexing text; Esc shows raw bytes"),
        "{shown}"
    );
    assert!(ui.text_index_seek().is_some());
    assert!(largest.get() <= 65536, "read {}", largest.get());
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn native_stateful_text_goto_can_resume_after_escape_to_raw_bytes() {
    let target = 4 * encoding::MAX_SEEK_BYTES + 1;
    let mut source = b"\x1b$B".to_vec();
    source.extend(b"$\x22".repeat(4 * encoding::MAX_SEEK_BYTES));
    source[target + 1] = 0x24;
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    choose_native(&mut ui, "iso-2022-jp");
    key(&mut ui, KeyCode::F(5));
    ui.paste(&format!("{target:X}"));
    key(&mut ui, KeyCode::Enter);
    let (id, offset) = ui
        .text_index_seek()
        .expect("cold Text Goto starts indexing");
    let first = encoding::index_decoder_step(
        ui.editor.document_mut(),
        id,
        offset.get(),
        16 * 1024,
        || false,
    )
    .unwrap();
    let encoding::DecoderIndexProgress::Pending { indexed_until } = first else {
        panic!("one bounded step must leave more work");
    };
    ui.report_text_index(indexed_until, false);
    assert!(screen(&mut ui, 80, 25).contains("4000 / "));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(target as u64));
    assert!(ui.text_index_seek().is_none());
    assert!(!ui.editor.document().is_dirty());

    ui.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut ui, 80, 25);
    let (id, offset) = ui
        .text_index_seek()
        .expect("reentering Text retries the index");
    let next = encoding::index_decoder_step(
        ui.editor.document_mut(),
        id,
        offset.get(),
        16 * 1024,
        || false,
    )
    .unwrap();
    assert!(matches!(
        next,
        encoding::DecoderIndexProgress::Pending {
            indexed_until: 0x8000
        }
    ));
    for _ in 0..64 {
        let Some((id, offset)) = ui.text_index_seek() else {
            break;
        };
        let state = encoding::index_decoder_step(
            ui.editor.document_mut(),
            id,
            offset.get(),
            16 * 1024,
            || false,
        )
        .unwrap();
        match state {
            encoding::DecoderIndexProgress::Pending { indexed_until } => {
                ui.report_text_index(indexed_until, false);
            }
            encoding::DecoderIndexProgress::Ready(_) => {
                ui.report_text_index(offset.get(), true);
                screen(&mut ui, 80, 25);
            }
        }
    }
    let shown = screen(&mut ui, 80, 25);
    assert!(ui.text_index_seek().is_none(), "{shown}");
    assert!(shown.contains('い'), "{shown}");
    assert_eq!(ui.editor.document().generation(), 0);
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(ui.editor.document().source().as_slice(), source);
}

#[test]
fn native_iso2022_text_search_keeps_raw_search_and_disables_unchecked_editing() {
    let source = b"\x1b$B$\x22\x1b(B";
    let mut ui = ui(source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    choose_native(&mut ui, "iso-2022-jp");
    ui.dispatch(Command::BeginEdit);
    ui.enter_text_character('あ');
    assert!(ui.message.contains("Ctrl+E opens the checked Text patch"));
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
    ui.dispatch(Command::DiscardEdit);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "あ");
    key(&mut ui, KeyCode::Enter);
    for _ in 0..4 {
        if !ui.editor.is_searching() {
            break;
        }
        ui.advance_search();
    }
    assert_eq!(
        ui.editor
            .last_search_match()
            .map(|range| (range.offset.get(), range.len)),
        Some((3, 2))
    );

    ui.dispatch(Command::Goto(FileOffset::new(0)));
    key(&mut ui, KeyCode::F(7));
    ui.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    key(&mut ui, KeyCode::Tab);
    type_text(&mut ui, "1B");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(
        ui.editor.last_search_match().map(|range| range.len),
        Some(1)
    );
    assert_eq!(bytes(&mut ui), source);
    assert_eq!(ui.editor.document().generation(), 0);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn native_picker_favorites_recent_and_paste_are_bounded_session_preferences() {
    let mut ui = ui(b"Hello");
    ui.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(2));
    ui.paste("windows-1252");
    assert!(screen(&mut ui, 80, 25).contains("windows-1252"));
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::F(3));
    let favorites = screen(&mut ui, 80, 25);
    assert!(
        favorites.contains("1/1")
            && favorites.contains("Favorites")
            && favorites.contains("* Windows-1252"),
        "{favorites}"
    );
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(5));
    let recent = screen(&mut ui, 80, 25);
    assert!(
        recent.contains("1/1") && recent.contains("Recent") && recent.contains("Windows-1252"),
        "{recent}"
    );
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.document().generation(), 0);
}

#[test]
fn native_encoding_settings_accept_registry_aliases_and_configure_xlt_console() {
    let profile: crate::settings::Text =
        serde_json::from_str(r#"{"encoding":"CP-1251","xlt_code_page":866}"#).unwrap();
    let mut ui = ui(b"\xcf\xf0\xe8\xe2\xe5\xf2");
    ui.text.set_profile(profile);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    assert!(screen(&mut ui, 80, 25).contains("Привет"));
    let encoded = serde_json::to_string(&profile).unwrap();
    assert!(encoded.contains("windows-1251"), "{encoded}");
    assert!(
        serde_json::from_str::<crate::settings::Text>(r#"{"encoding":"host-default"}"#).is_err()
    );
}

#[test]
fn annotation_native_encoding_restores_by_identity_after_xlt_table_count_changes() {
    let source = b"\xcf\xf0\xe8\xe2\xe5\xf2";
    let mut original = ui(source);
    original.dispatch(Command::SetMode(ViewMode::Text));
    choose_native(&mut original, "1251");
    let profile = original.text.encoding.annotation_profile();
    assert_eq!(profile.mode, 0);
    assert_eq!(profile.native_encoding, encoding::resolve("1251"));
    let stored = serde_json::to_string(&profile).unwrap();
    assert!(stored.contains(r#""native_encoding":"windows-1251""#));

    let mut xlt = vec![0; 16 + 2 * 784];
    xlt[..9].copy_from_slice(b"HiewXlat\0");
    xlt[14..16].copy_from_slice(&[5, 0x40]);
    for record in xlt[16..].as_chunks_mut::<784>().0 {
        for map in record[16..].as_chunks_mut::<256>().0 {
            for (byte, value) in map.iter_mut().enumerate() {
                *value = byte as u8;
            }
        }
    }
    let mut restored = ui(source);
    restored
        .text
        .encoding
        .set_tables(Ok(hiewbie_core::translation::parse_xlt(&xlt)
            .unwrap()
            .into()));
    restored.text.encoding.set_xlt_code_page(Some(866));
    restored
        .text
        .encoding
        .restore_annotation_profile(serde_json::from_str(&stored).unwrap());
    restored.dispatch(Command::SetMode(ViewMode::Text));
    assert_eq!(
        restored.current_text_profile(),
        hiewbie_core::strings::StringEncoding::Native(encoding::resolve("1251").unwrap())
    );
    assert!(screen(&mut restored, 80, 25).contains("Привет"));
    assert_eq!(
        restored.text.encoding.loaded_tables().unwrap()[0].glyph(0x86),
        'Ж'
    );
    assert_eq!(restored.text.encoding.annotation_profile(), profile);
    assert_eq!(bytes(&mut restored), source);
    assert_eq!(restored.editor.document().generation(), 0);

    let legacy = serde_json::from_str(r#"{"mode":4,"odd":true,"code_page":866}"#).unwrap();
    restored.text.encoding.restore_annotation_profile(legacy);
    assert_eq!(restored.text.encoding.annotation_profile(), legacy);
    assert!(!restored.editor.document().is_dirty());
}

#[test]
fn native_generic_unicode_modes_use_bom_only_and_ignore_auto_heuristics() {
    let text = "ABCDEFGHabcdefgh\r\n";
    for (name, no_bom, bom, little, big) in [
        (
            "utf-16",
            utf16_fixture(text, Endian::Little),
            vec![0xff, 0xfe],
            EncodingId::UTF16LE,
            EncodingId::UTF16BE,
        ),
        (
            "utf-32",
            utf32_le(text),
            vec![0xff, 0xfe, 0, 0],
            EncodingId::UTF32LE,
            EncodingId::UTF32BE,
        ),
    ] {
        let mut automatic = ui(&no_bom);
        automatic.dispatch(Command::SetMode(ViewMode::Text));
        assert!(screen(&mut automatic, 80, 25).contains("ABCDEFGHabcdefgh"));
        choose_native(&mut automatic, name);
        assert_eq!(
            automatic.current_text_profile(),
            hiewbie_core::strings::StringEncoding::Native(big)
        );
        let mut source = bom;
        source.extend_from_slice(&no_bom);
        let mut marked = ui(&source);
        marked.dispatch(Command::SetMode(ViewMode::Text));
        choose_native(&mut marked, name);
        assert_eq!(
            marked.current_text_profile(),
            hiewbie_core::strings::StringEncoding::Native(little)
        );
        assert_eq!(bytes(&mut marked), source);
        assert!(!marked.editor.document().is_dirty());
    }
}

#[test]
fn quick_cp866_edit_and_search_never_best_fit_an_em_dash() {
    let source = b"A\x86B";
    let mut ui = ui(source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    control(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    ui.dispatch(Command::Goto(FileOffset::new(1)));
    ui.dispatch(Command::BeginEdit);
    ui.enter_text_character('—');
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
    ui.dispatch(Command::DiscardEdit);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "—");
    assert!(screen(&mut ui, 100, 25).contains("Character is unavailable"));
    assert_eq!(bytes(&mut ui), source);
    assert_eq!(ui.editor.document().generation(), 0);
}

#[test]
fn native_catalog_uses_the_table_palette_and_a_single_label_per_family() {
    let source = b"package main\n\nimport (\n\t\"example\"\n)\n";
    let mut app = ui(source);
    app.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(2));
    key(&mut app, KeyCode::Home);
    key(&mut app, KeyCode::Down); // As Is
    for (width, height) in [(80u16, 25u16), (100, 35), (335, 35), (80, 25)] {
        let frame = screen_cells(&mut app, width, height);
        let x = (width - 72) / 2;
        let y = (height - 20).div_ceil(2);
        let colors = |x, y| (frame[(x, y)].fg, frame[(x, y)].bg);
        assert_eq!(frame[(x, y)].symbol(), "╔");
        assert_eq!(colors(x, y), (Color::Black, Color::Cyan));
        assert_eq!(colors(x + 2, y + 2), (Color::Blue, Color::Cyan));
        assert_eq!(colors(x + 2, y + 3), (Color::White, Color::Black));
        assert_eq!(colors(x + 69, y + 3), (Color::White, Color::Black));
        assert_eq!(colors(x + 70, y + 3), (Color::Black, Color::Cyan));
        let visual = screen(&mut app, width, height);
        assert_eq!(visual.matches("Quick").count(), 1);
        assert!(visual.contains("2/116") && visual.contains("package main"));
        assert!(visual.contains("Find: ") && visual.contains("░░░"));
        assert!(!visual.contains("Enter applies") && !visual.contains("source bytes"));
    }
    type_text(&mut app, "1251");
    let filtered = screen(&mut app, 80, 25);
    for marker in [
        "1/1",
        "Cyrillic",
        "windows-1251",
        "70 61 63 6B",
        "package main",
    ] {
        assert!(filtered.contains(marker), "{marker}: {filtered}");
    }
    assert_eq!(filtered.matches("Cyrillic").count(), 1);
    // The filter must never cover the selection on a short terminal.
    for lines in 8..=15 {
        let frame = screen(&mut app, 80, lines);
        assert!(frame.contains("Find: 1251"), "{frame}");
        assert!(frame.contains("Windows-1251"), "{frame}");
    }
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, source);
}

#[test]
fn catalog_accepts_the_pasted_filter_even_before_a_repaint() {
    let source = b"\xcf\xf0\xe8\xe2\xe5\xf2";
    let mut app = ui(source);
    app.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(2));
    app.paste("1251");
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(
        app.current_text_profile(),
        hiewbie_core::strings::StringEncoding::Native(encoding::resolve("1251").unwrap())
    );
    assert_unchanged(&mut app, source);
}

#[test]
fn catalog_retires_mouse_targets_as_soon_as_the_filter_changes() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};
    let mut app = ui(b"abc");
    app.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(2));
    let frame = screen(&mut app, 80, 25);
    let at = frame
        .lines()
        .position(|line| line.contains("CP866"))
        .unwrap() as u16;
    type_text(&mut app, "1251");
    assert_eq!(pointer(&mut app, Down(Left), 12, at), None);
    assert!(screen(&mut app, 80, 25).contains("windows-1251"));
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, b"abc");
}

#[test]
fn empty_catalog_cannot_star_a_hidden_entry() {
    let source = b"abc";
    let mut app = ui(source);
    app.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(2));
    type_text(&mut app, "1251");
    assert!(screen(&mut app, 80, 25).contains("windows-1251"));
    type_text(&mut app, "zzz");
    assert!(screen(&mut app, 80, 25).contains("No matching encodings"));
    key(&mut app, KeyCode::F(2));
    control(&mut app, KeyCode::Char('u'));
    key(&mut app, KeyCode::F(3));
    assert!(screen(&mut app, 80, 25).contains("No matching encodings"));
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, source);
}

#[test]
fn extended_encoding_help_only_describes_actions_in_the_open_list() {
    let source = b"abc";
    let mut app = ui(source);
    app.dispatch(Command::SetMode(ViewMode::Text));
    control(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(1));
    let extended = screen(&mut app, 80, 25);
    for marker in [
        "Type / Ctrl-U",
        "Stars",
        "Recent",
        "Preview",
        "Unavailable in this context",
    ] {
        assert!(
            !extended.contains(marker),
            "misleading extended Help: {marker}"
        );
    }
    assert!(extended.contains("Native"));
    key(&mut app, KeyCode::Home);
    key(&mut app, KeyCode::Char(' '));
    assert!(screen(&mut app, 80, 25).contains("Native encodings"));
    key(&mut app, KeyCode::F(1));
    let catalog = screen(&mut app, 80, 25);
    for marker in [
        "Type", "Ctrl-U", "Star", "Recent", "F4", "CodePg", "Detect", "Next", "Table",
    ] {
        assert!(
            catalog.contains(marker),
            "missing catalog command: {marker}"
        );
    }
    for line in catalog.lines().filter(|line| line.contains("║")) {
        assert!(!line.contains('►'), "clipped Help row: {line}");
    }
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, source);
}

#[test]
fn short_catalog_keeps_the_filter_and_the_highlight_above_the_preview() {
    let source = b"abc";
    let mut app = ui(source);
    app.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(2));
    type_text(&mut app, "1251");
    for height in [25, 12, 11, 10, 9, 8, 25] {
        let view = screen(&mut app, 80, height);
        let filter = view
            .lines()
            .position(|line| line.contains(": 1251"))
            .unwrap();
        let selection = view
            .lines()
            .position(|line| line.contains("Windows-1251"))
            .unwrap();
        assert!(filter < selection);
        let cells = screen_cells(&mut app, 80, height);
        assert_eq!(cells[(16, selection as u16)].bg, Color::Black);
    }
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, source);
}

#[test]
fn catalog_short_preview_preserves_the_warning_and_the_selected_profile() {
    let source = b"x";
    let mut app = ui(source);
    app.dispatch(Command::SetMode(ViewMode::Text));
    let before = app.current_text_profile();
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(2));
    type_text(&mut app, "utf-32le");
    for height in [25, 9, 12, 35] {
        let view = screen(&mut app, 80, height);
        assert!(view.contains("Malformed or truncated preview"), "{view}");
        assert!(
            view.contains("Find: utf-32le") && view.contains("UTF-32LE"),
            "{view}"
        );
        if height >= 25 {
            assert!(
                view.contains("Decode+") && view.contains("Export"),
                "{view}"
            );
        }
        assert_eq!(app.current_text_profile(), before);
    }
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.current_text_profile(), before);
    assert_unchanged(&mut app, source);
}

#[test]
fn catalog_clicks_after_resize_keep_the_preview_separate_from_activation() {
    use ratatui::crossterm::event::{
        MouseButton::Left,
        MouseEvent,
        MouseEventKind::{Down, Up},
    };
    let source = b"abc";
    let mut app = ui(source);
    app.dispatch(Command::SetMode(ViewMode::Text));
    let before = app.current_text_profile();
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(2));
    type_text(&mut app, "1251");
    let now = Instant::now();
    for (width, clicks) in [(80, 1), (335, 2)] {
        let view = screen(&mut app, width, 25);
        let y = view
            .lines()
            .position(|line| line.contains("Windows-1251"))
            .unwrap() as u16;
        for _ in 0..clicks {
            assert!(app.dialog.is_some());
            assert_eq!(app.current_text_profile(), before);
            for kind in [Down(Left), Up(Left)] {
                app.mouse_at(
                    MouseEvent {
                        kind,
                        column: width / 2,
                        row: y,
                        modifiers: KeyModifiers::NONE,
                    },
                    now,
                );
            }
        }
    }
    assert!(app.dialog.is_none());
    assert_eq!(
        app.current_text_profile(),
        hiewbie_core::strings::StringEncoding::Native(encoding::resolve("1251").unwrap())
    );
    assert_unchanged(&mut app, source);
}

/// HIEW 8.83 corrects its dump for double-byte code pages (#195). Hex keeps
/// one cell for each byte, also where a character continues in the next row.
#[test]
fn hex_rows_keep_a_cell_for_each_byte_of_a_double_byte_code_page() {
    let mut data = vec![b'x'];
    data.extend([0x82, 0xa0, 0x8a, 0xbf, 0x8e, 0x9a].repeat(12));
    for (width, height) in [(80, 25), (100, 35), (141, 35)] {
        let mut raw = ui(&data);
        raw.dispatch(Command::SetMode(ViewMode::Hex));
        let rows = |app: &mut Ui<MemorySource>| -> Vec<String> {
            let view = screen(app, width, height);
            view.lines().skip(1).take(6).map(str::to_owned).collect()
        };
        let expected = rows(&mut raw);
        for name in ["windows-932", "windows-936", "euc-kr", "big5"] {
            let mut app = ui(&data);
            app.dispatch(Command::SetMode(ViewMode::Text));
            choose_native(&mut app, name);
            app.dispatch(Command::SetMode(ViewMode::Hex));
            assert_eq!(rows(&mut app), expected, "{name} {width}");
            assert_eq!(bytes(&mut app), data);
        }
    }
}
