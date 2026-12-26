//! The NES cartridge plugin in the terminal: navigation, modal geometry, and
//! reviewed changes.

use super::*;

fn install<S: ByteSource>(mut app: Ui<S>) -> Ui<S> {
    let package =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/nes-cartridge/nes-cartridge.hxe");
    extensions_tests::load(&mut app, &package);
    super::key(&mut app, KeyCode::Esc);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app
}

/// An editor in Hex with the packaged plugin loaded.
fn ui(bytes: &[u8]) -> Ui<MemorySource> {
    install(super::ui(bytes))
}

/// Let the module answer, as the event loop does between two keys.
fn settle<S: ByteSource>(app: &mut Ui<S>) {
    while app.run_pending_extension() {}
}

fn key<S: ByteSource>(app: &mut Ui<S>, code: KeyCode) {
    super::key(app, code);
    settle(app);
}

fn type_text<S: ByteSource>(app: &mut Ui<S>, text: &str) {
    for character in text.chars() {
        key(app, KeyCode::Char(character));
    }
}

fn fit<S: ByteSource>(app: &mut Ui<S>, width: u16, height: u16) {
    app.fit_extension_view(Rect::new(0, 0, width, height));
    settle(app);
}

fn screen<S: ByteSource>(app: &mut Ui<S>, width: u16, height: u16) -> String {
    fit(app, width, height);
    super::screen(app, width, height)
}

fn screen_cells<S: ByteSource>(
    app: &mut Ui<S>,
    width: u16,
    height: u16,
) -> ratatui::buffer::Buffer {
    fit(app, width, height);
    super::screen_cells(app, width, height)
}

#[test]
fn nes_keyboard_tile_review_cancel_apply_and_stale_refusal() {
    let original = nes_images::homebrew();
    let mut app = ui(&original);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(6));
    assert!(matches!(app.dialog, Some(Dialog::Screen(_))));
    assert!(screen(&mut app, 100, 30).contains("PRG bank  Offset"));
    key(&mut app, KeyCode::Tab);
    let tile_screen = screen(&mut app, 100, 30);
    assert!(
        tile_screen.contains("[1] 1  1  1  2  2  2  2"),
        "{tile_screen}"
    );
    key(&mut app, KeyCode::Char('3'));
    assert!(screen(&mut app, 100, 30).contains("Review pixel (0,0): 1 -> 3"));
    key(&mut app, KeyCode::Esc);
    assert!(!app.editor.document().is_dirty());
    key(&mut app, KeyCode::Char('3'));
    key(&mut app, KeyCode::Enter);
    assert!(app.editor.document().is_dirty());
    assert!(app.dialog.is_none());
    let mut bytes = vec![0; original.len()];
    app.editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    let chr = nes_images::HEADER + 2 * nes_images::PRG_BANK;
    assert_eq!(bytes[chr + 8], 0x8F);
    assert_eq!(app.editor.mode(), ViewMode::Hex);
    assert_eq!(app.editor.cursor().get(), (chr + 8) as u64);
    let status = screen(&mut app, 80, 25);
    let notice = status
        .lines()
        .find(|line| line.contains("NES edit staged"))
        .unwrap();
    assert!(notice.trim_end().ends_with("NES edit staged"), "{notice}");
    assert!(app.editor.is_editing());
    assert_eq!(&bytes[..chr + 8], &original[..chr + 8]);
    assert_eq!(&bytes[chr + 9..], &original[chr + 9..]);
    app.editor.dispatch(Command::Undo).unwrap();
    app.editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    assert_eq!(bytes, original);

    // The module reads the document on each key, so a header that changes
    // behind the open window shows at once.
    let mut app = ui(&original);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(6));
    assert!(screen(&mut app, 100, 30).contains("NROM"));
    app.editor
        .document_mut()
        .replace_literal(FileOffset::new(8), 1, &[1])
        .unwrap();
    key(&mut app, KeyCode::Down);
    let changed = screen(&mut app, 100, 30);
    assert!(changed.contains("unqualified"), "{changed}");
    assert!(matches!(app.dialog, Some(Dialog::Screen(_))));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
}

#[test]
fn nes_keyboard_profile_asset_edit_and_bank_selection() {
    let original = nes_images::homebrew();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("assets.json");
    std::fs::write(
        &path,
        serde_json::json!({
            "name":"Fixture assets",
            "version":1,
            "identity":{"mapper":0,"prg_rom_bytes":32768,"chr_rom_bytes":8192,
                "marker_bank":1,"marker_offset":1024,"marker_bytes":[72,66,50,54,51,78,69,83]},
            "resources":[{"name":"message","prg_bank":1,"bank_offset":1280,
                "kind":{"type":"text","length":6}}]
        })
        .to_string(),
    )
    .unwrap();
    let mut app = ui(&original);
    app.extension_data_directory = Some(temp.path().join("state"));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::Char('c'));
    key(&mut app, KeyCode::Char('r'));
    key(&mut app, KeyCode::Char('l'));
    app.paste(path.to_str().unwrap());
    key(&mut app, KeyCode::Enter);
    let assets = screen(&mut app, 100, 30);
    assert!(
        assets.contains("Asset 1/1") && assets.contains("message"),
        "{assets}"
    );
    for (width, height) in [(80, 25), (100, 35)] {
        let dx = (width - 80) / 2;
        let dy = (height - 25) / 2;
        let directory = screen_cells(&mut app, width, height);
        assert_eq!(directory[(dx + 4, 3)].symbol(), "╔");
        assert_eq!(directory[(dx + 4, 3)].bg, Color::Cyan);
        key(&mut app, KeyCode::F(9));
        let store = screen_cells(&mut app, width, height);
        assert_eq!(store[(dx + 7, dy + 11)].symbol(), "╔");
        assert_eq!(store[(dx + 72, dy + 13)].symbol(), "╝");
        assert_eq!(store[(dx + 8, dy + 12)].bg, Color::Gray);
        for x in dx + 9..=dx + 70 {
            let cell = &store[(x, dy + 12)];
            assert_eq!((cell.fg, cell.bg), (Color::White, Color::Cyan));
        }
        assert!(screen(&mut app, width, height).contains("NES_00004510.bin"));
        key(&mut app, KeyCode::Esc);
        assert_eq!(screen_cells(&mut app, width, height), directory);
    }
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Right);
    let focus = screen_cells(&mut app, 80, 25);
    assert_eq!(focus[(13, 5)].symbol(), "E");
    assert_eq!(focus[(13, 5)].bg, Color::Black);
    assert_eq!(focus[(12, 5)].bg, Color::Cyan);
    assert!(screen(&mut app, 80, 25).contains("Byte 00004511 = 45"));
    key(&mut app, KeyCode::F(3));
    let input = screen(&mut app, 80, 25);
    assert!(
        input.contains("Resource byte") && input.contains("00004511"),
        "{input}"
    );
    app.paste("41");
    assert!(screen(&mut app, 80, 25).contains("00004511: 41"));
    key(&mut app, KeyCode::Enter);
    assert!(screen(&mut app, 100, 30).contains("45 -> 41"));
    key(&mut app, KeyCode::Enter);
    let mut current = vec![0; original.len()];
    app.editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut current)
        .unwrap();
    assert_eq!(
        current[nes_images::HEADER + nes_images::PRG_BANK + 0x501],
        b'A'
    );
    app.editor.dispatch(Command::Undo).unwrap();
    app.editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut current)
        .unwrap();
    assert_eq!(current, original);

    let mut ux = ui(&nes_images::uxrom(3));
    key(&mut ux, KeyCode::F(8));
    key(&mut ux, KeyCode::Char('c'));
    assert!(screen(&mut ux, 100, 30).contains("PRG    -    unresolved"));
    key(&mut ux, KeyCode::Char('p'));
    assert!(screen(&mut ux, 100, 30).contains("PRG    0    selected"));
    key(&mut ux, KeyCode::Char('p'));
    assert!(screen(&mut ux, 100, 30).contains("PRG    1    selected"));
}

#[test]
fn nes_keyboard_header_review_refuses_invalid_value_and_applies_one_field() {
    let original = nes_images::homebrew();
    let mut app = ui(&original);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::Char('c'));
    key(&mut app, KeyCode::Char('e'));
    type_text(&mut app, "T=4");
    key(&mut app, KeyCode::Enter);
    let refused = screen(&mut app, 100, 30);
    assert!(refused.contains("cannot be edited safely"), "{refused}");
    assert!(!app.editor.document().is_dirty());
    key(&mut app, KeyCode::Char('e'));
    type_text(&mut app, "M=0");
    key(&mut app, KeyCode::Enter);
    assert!(screen(&mut app, 100, 30).contains("Review Mirroring FO 6: 01 -> 00"));
    key(&mut app, KeyCode::Enter);
    let mut byte = [0];
    app.editor
        .document_mut()
        .read_at(FileOffset::new(6), &mut byte)
        .unwrap();
    assert_eq!(byte, [0]);
    app.editor.dispatch(Command::Undo).unwrap();
    app.editor
        .document_mut()
        .read_at(FileOffset::new(6), &mut byte)
        .unwrap();
    assert_eq!(byte, [1]);
}

#[test]
fn nes_decoded_rows_reflow_and_keep_the_final_byte_visible_on_resize() {
    let source = nes_images::homebrew();
    let mut app = ui(&source);
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/nes-assets.json");
    for code in [KeyCode::F(8), KeyCode::F(9), KeyCode::F(10)] {
        key(&mut app, code);
    }
    app.paste(path.to_str().unwrap());
    for code in [KeyCode::Enter, KeyCode::End, KeyCode::Enter] {
        key(&mut app, code);
    }
    let full = screen_cells(&mut app, 80, 25);
    assert!(screen(&mut app, 80, 25).contains("000  41 41 41 42 42 43"));
    let narrow = screen(&mut app, 26, 15);
    assert!(narrow.contains("000  41 41 41 42"));
    assert!(narrow.contains("004  42 43"));
    key(&mut app, KeyCode::Down);
    let selected = screen_cells(&mut app, 26, 15);
    assert_eq!(selected[(7, 6)].bg, Color::Cyan);
    assert_eq!(selected[(7, 7)].bg, Color::Black);
    assert_eq!(screen_cells(&mut app, 80, 25), full);
    assert_eq!(screen_cells(&mut app, 26, 15), selected);
    key(&mut app, KeyCode::Char('g'));
    assert_eq!(app.editor.cursor().get(), 0x4610);
    assert_unchanged(&mut app, &source);
}

#[test]
fn nes_nametable_map_focus_traces_cell_to_exact_source_byte() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("map.json");
    std::fs::write(&path, serde_json::json!({
        "name":"Fixture map",
        "version":1,
        "backgrounds":[{"nametable":"map","palette":"palette","chr_bank":0,"pattern_table":0}],
        "preview_rgb":(0_u8..64).map(|i| [i,0,0]).collect::<Vec<_>>(),
        "identity":{"mapper":0,"prg_rom_bytes":32768,"chr_rom_bytes":8192,
            "marker_bank":1,"marker_offset":1024,"marker_bytes":[72,66,50,54,51,78,69,83]},
        "resources":[
            {"name":"map","prg_bank":1,"bank_offset":2048,"kind":{"type":"nametable"}},
            {"name":"palette","prg_bank":1,"bank_offset":3072,"kind":{"type":"palette"}},
            {"name":"pointers","prg_bank":1,"bank_offset":3104,"kind":{"type":"pointer_table","entries":3}}
        ]
    }).to_string()).unwrap();
    let mut app = ui(&nes_images::homebrew());
    app.extension_data_directory = Some(temp.path().join("state"));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::Char('c'));
    key(&mut app, KeyCode::Char('r'));
    key(&mut app, KeyCode::Char('l'));
    app.paste(path.to_str().unwrap());
    key(&mut app, KeyCode::Enter);
    let directory = screen(&mut app, 80, 25);
    assert!(directory.contains("Nametable + attrs") && directory.contains("16-bit CPU pointers"));
    assert!(
        directory.contains("Asset 1/3") && directory.contains("pointers"),
        "{directory}"
    );
    {
        use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::*};

        // An address list belongs to the selected resource, not the directory underneath.
        pointer(&mut app, Down(Left), 18, 6);
        pointer(&mut app, Up(Left), 18, 6);
        assert!(screen(&mut app, 80, 25).contains("Asset 3/3"));
        key(&mut app, KeyCode::Enter);
        screen(&mut app, 80, 25);
        pointer(&mut app, Down(Left), 18, 7);
        pointer(&mut app, Up(Left), 18, 7);
        let pointers = screen_cells(&mut app, 80, 25);
        assert_eq!(pointers[(18, 7)].bg, Color::Black);
        assert_eq!(pointers[(18, 6)].bg, Color::Cyan);
        key(&mut app, KeyCode::Esc);
        assert!(screen(&mut app, 80, 25).contains("Asset 3/3"));
        key(&mut app, KeyCode::Up);
        key(&mut app, KeyCode::Enter);
        key(&mut app, KeyCode::End);
        let full = screen_cells(&mut app, 80, 25);
        for (width, height) in [(64, 20), (40, 14), (32, 13)] {
            let frame = screen(&mut app, width, height);
            assert!(frame.contains("00004C2F = 21"), "{frame}");
            let narrow = screen_cells(&mut app, width, height);
            assert!(
                (0..height).any(|y| (0..width - 1).any(|x| {
                    let left = &narrow[(x, y)];
                    let right = &narrow[(x + 1, y)];
                    left.bg == Color::Black
                        && left.fg == Color::White
                        && left.symbol() == "2"
                        && right.bg == Color::Black
                        && right.symbol() == "1"
                })),
                "palette focus lost at width {width}"
            );
        }
        assert_eq!(screen_cells(&mut app, 80, 25), full);
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::Home);
        assert_eq!(screen(&mut app, 80, 25), directory);
    }
    key(&mut app, KeyCode::Enter);
    assert!(screen(&mut app, 100, 30).contains("Cell (0,0): tile 01, palette 0"));
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Down);
    assert!(screen(&mut app, 100, 30).contains("Cell (2,2): tile 01, palette 3"));
    key(&mut app, KeyCode::Char(' '));
    let preview = screen(&mut app, 80, 25);
    assert!(preview.contains("preview RGB"), "{preview}");
    assert!(preview.contains("Pattern FO 00008020"));
    key(&mut app, KeyCode::F(7));
    let tile = screen(&mut app, 80, 25);
    assert!(tile.contains("Tile 001"), "{tile}");
    assert!(tile.contains("Preview from palette   Palette FO 00004C10"));
    key(&mut app, KeyCode::Esc);
    assert_eq!(screen(&mut app, 80, 25), preview);
    key(&mut app, KeyCode::F(7));
    key(&mut app, KeyCode::F(9));
    assert!(screen(&mut app, 80, 25).contains("Cell (2,2)    Tile 01"));
    key(&mut app, KeyCode::Char('g'));
    assert_eq!(
        app.editor.cursor().get(),
        (nes_images::HEADER + nes_images::PRG_BANK + 0x800 + 2 * 32 + 2) as u64
    );
    assert!(app.dialog.is_none());
}

#[test]
fn nes_vector_navigation_uses_the_selected_bank_context() {
    let mut nrom = ui(&nes_images::homebrew());
    key(&mut nrom, KeyCode::F(8));
    key(&mut nrom, KeyCode::Char('c'));
    assert!(screen(&mut nrom, 100, 30).contains("2 Reset"));
    key(&mut nrom, KeyCode::Char('2'));
    assert_eq!(
        nrom.editor.cursor().get(),
        (nes_images::HEADER + nes_images::PRG_BANK + 0x100) as u64
    );
    assert!(nrom.dialog.is_none());

    let mut ux = ui(&nes_images::uxrom(3));
    key(&mut ux, KeyCode::F(8));
    key(&mut ux, KeyCode::Char('c'));
    let cursor = ux.editor.cursor();
    key(&mut ux, KeyCode::Char('1'));
    assert_eq!(ux.editor.cursor(), cursor);
    assert!(matches!(ux.dialog, Some(Dialog::Screen(_))));
    assert!(screen(&mut ux, 80, 25).contains("Vector target is unresolved"));
    key(&mut ux, KeyCode::Esc);
    key(&mut ux, KeyCode::Char('p'));
    key(&mut ux, KeyCode::Char('p'));
    key(&mut ux, KeyCode::Char('1'));
    assert_eq!(
        ux.editor.cursor().get(),
        (nes_images::HEADER + nes_images::PRG_BANK) as u64
    );
}

#[test]
fn nes_entry_preserves_mode_and_hex_enter_decodes_the_same_byte() {
    for mode in [ViewMode::Hex, ViewMode::Code] {
        let mut app = ui(&nes_images::homebrew());
        app.editor.dispatch(Command::SetMode(mode)).unwrap();
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(5));
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.mode(), mode);
        assert_eq!(app.editor.cursor().get(), 0x4110);
        if mode == ViewMode::Hex {
            let frame = screen(&mut app, 80, 25);
            assert!(frame.contains(".0000C100:  78 D8 4C 00-C1"), "{frame}");
            // The title names the format, as it names PE or ELF.
            let title = frame.lines().next().unwrap();
            assert!(title.contains(" NES         .0000C100"), "{title}");
            assert!(!frame.contains("JMP         $C100"));
            key(&mut app, KeyCode::Enter);
        }
        assert_eq!(app.editor.mode(), ViewMode::Code);
        assert_eq!(app.editor.cursor().get(), 0x4110);
        assert!(screen(&mut app, 80, 25).contains("JMP         $C100"));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(4));
        assert_eq!(app.editor.cursor().get(), 0);
        assert_eq!(app.editor.mode(), ViewMode::Code);
        assert!(app.dialog.is_none());
    }
}

#[test]
fn nes_entry_on_the_first_decode_page_keeps_it_until_resync() {
    let mut image = nes_images::homebrew();
    image[0x800c..0x800e].copy_from_slice(&0x8000u16.to_le_bytes());
    image[0x10..0x14].copy_from_slice(&[0x78, 0xd8, 0xa2, 0x40]);
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&image);
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(5));
        assert_eq!(app.editor.mode(), ViewMode::Hex);
        assert!(
            screen(&mut app, width, height)
                .lines()
                .nth(1)
                .unwrap()
                .contains(".00008000:  78 D8 A2 40")
        );
        key(&mut app, KeyCode::Enter);
        let code = screen(&mut app, width, height);
        assert_eq!(app.editor.mode(), ViewMode::Code);
        assert_eq!(app.editor.cursor().get(), 0x10);
        assert_eq!(app.top, 0);
        assert!(code.contains("LDX         #$40") && code.contains("NES header"));
        // `/` puts the current instruction on the first row.
        key(&mut app, KeyCode::Char('/'));
        let aligned = screen(&mut app, width, height);
        assert_eq!(app.editor.cursor().get(), 0x10);
        assert_eq!(app.top, 0x10);
        assert!(aligned.lines().nth(1).unwrap().contains(".00008000:"));
        assert_unchanged(&mut app, &image);
    }
}

#[test]
fn nes_header_children_restore_the_header_and_the_saved_position() {
    for key_code in [2, 3, 6, 7, 9, 10, 12] {
        let mut app = ui(&nes_images::homebrew());
        key(&mut app, KeyCode::Right);
        let cursor = app.editor.cursor();
        key(&mut app, KeyCode::F(8));
        let header = screen(&mut app, 80, 25);
        key(&mut app, KeyCode::F(key_code));
        assert_ne!(screen(&mut app, 80, 25), header, "F{key_code}");
        key(&mut app, KeyCode::Esc);
        assert_eq!(screen(&mut app, 80, 25), header, "F{key_code}");
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.cursor(), cursor);
        assert!(!app.editor.document().is_dirty());
    }
}

#[test]
fn nes_dialogs_match_the_863_pe_cell_roles_at_both_widths() {
    for (width, height) in [(80, 25), (100, 35)] {
        let (dx, dy) = ((width - 80) / 2, (height - 25) / 2);
        let mut app = ui(&nes_images::homebrew());
        key(&mut app, KeyCode::F(8));
        let header = screen_cells(&mut app, width, height);
        assert_eq!(header[(5 + dx, 5 + dy)].symbol(), "╔");
        assert_eq!(header[(74 + dx, 20 + dy)].symbol(), "╝");
        assert_eq!(header[(40 + dx, 6 + dy)].symbol(), "│");
        for y in 5 + dy..=20 + dy {
            for x in 5 + dx..=74 + dx {
                let c = &header[(x, y)];
                assert_eq!((c.fg, c.bg), (Color::Black, Color::Gray), "header {x},{y}");
            }
        }
        let text = screen(&mut app, width, height);
        let bar = text.lines().last().unwrap();
        assert_eq!(bar.contains("9Assets"), width == 80);
        assert_eq!(bar.contains("12Resour"), width >= 96);
        let inactive = if width == 80 { 58 } else { 62 };
        let slot = &header[(inactive, height - 1)];
        assert_eq!((slot.fg, slot.bg), (Color::Gray, Color::Cyan));
        for label in ["F5", "F6", "F7", "F9", "F10", "F12"] {
            assert!(
                !text.lines().skip(5 + dy as usize).take(16).any(|s| {
                    s.chars()
                        .skip(5 + dx as usize)
                        .take(70)
                        .collect::<String>()
                        .contains(label)
                }),
                "duplicate {label}"
            );
        }
        key(&mut app, KeyCode::F(2));
        let flags = screen(&mut app, width, height);
        assert!(
            flags.contains("Flags 6") && flags.contains("Flags 7"),
            "{flags}"
        );
        key(&mut app, KeyCode::Down);
        assert_eq!(screen_cells(&mut app, width, height), header);
        key(&mut app, KeyCode::F(3));
        let fields = screen_cells(&mut app, width, height);
        assert_eq!(fields[(4 + dx, 3)].symbol(), "╔");
        assert_eq!(fields[(75 + dx, height - 4)].symbol(), "╝");
        assert_eq!(fields[(4 + dx, 3)].bg, Color::Magenta);
        for x in 6 + dx..=73 + dx {
            assert_eq!(fields[(x, 4)].bg, Color::Black);
            assert_eq!(fields[(x, 5)].bg, Color::Magenta);
            assert_eq!(fields[(x, 5)].fg, Color::White);
        }
        assert_eq!(fields[(5 + dx, 4)].bg, Color::Magenta);
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::F(6));
        let banks = screen_cells(&mut app, width, height);
        let text = screen(&mut app, width, height);
        for name in ["NMI", "Reset", "IRQ/BRK"] {
            let row = text.lines().find(|line| line.contains(name)).unwrap();
            assert!(row.contains("PRG 1 fixed"), "{row}");
        }
        assert_eq!(banks[(5 + dx, 5 + dy)], header[(5 + dx, 5 + dy)]);
        assert_eq!(banks[(8 + dx, 6 + dy)].symbol(), "╔");
        assert_eq!(banks[(70 + dx, 19 + dy)].symbol(), "╝");
        assert_eq!(banks[(9 + dx, 7 + dy)].bg, Color::Cyan);
        for x in 10 + dx..=68 + dx {
            let c = &banks[(x, 7 + dy)];
            assert_eq!((c.fg, c.bg), (Color::White, Color::Black));
            let c = &banks[(x, 8 + dy)];
            assert_eq!((c.fg, c.bg), (Color::Blue, Color::Cyan));
        }
        key(&mut app, KeyCode::Esc);
        assert_eq!(screen_cells(&mut app, width, height), header);
    }
}

#[test]
fn nes_mouse_uses_only_the_front_window_and_cannot_stage_a_review() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEvent, MouseEventKind::*};

    let original = nes_images::homebrew();
    for (width, height) in [(80, 25), (100, 35)] {
        let (dx, dy) = ((width - 80) / 2, (height - 25) / 2);
        let mut app = ui(&original);
        let now = std::time::Instant::now();
        let click = |app: &mut Ui<MemorySource>, x: u16, y: u16| {
            for kind in [Down(Left), Up(Left)] {
                app.mouse_at(
                    MouseEvent {
                        kind,
                        column: x,
                        row: y,
                        modifiers: KeyModifiers::NONE,
                    },
                    now,
                );
                screen(app, width, height);
            }
        };
        key(&mut app, KeyCode::F(8));
        let header = screen(&mut app, width, height);
        let (hx, hy) = close_control(&header);
        key(&mut app, KeyCode::F(6));
        let banks = screen(&mut app, width, height);
        click(&mut app, hx, hy);
        assert_eq!(screen(&mut app, width, height), banks);
        click(&mut app, 13 + dx, 8 + dy);
        assert!(screen(&mut app, width, height).contains("PRG 2/2"));
        pointer(&mut app, ScrollUp, 13 + dx, 8 + dy);
        assert_eq!(screen(&mut app, width, height), banks);
        click(&mut app, 71 + dx, 5 + dy);
        assert_eq!(screen(&mut app, width, height), header);

        key(&mut app, KeyCode::F(3));
        screen(&mut app, width, height);
        for _ in 0..2 {
            click(&mut app, 18 + dx, 10);
        }
        let choice = screen(&mut app, width, height);
        let row = choice
            .lines()
            .position(|line| line.contains("Horizontal"))
            .unwrap() as u16;
        for _ in 0..2 {
            click(&mut app, 34 + dx, row);
        }
        let review = screen(&mut app, width, height);
        assert!(review.contains("Review Mirroring FO 6: 01 -> 00"));
        for _ in 0..2 {
            click(&mut app, 18 + dx, 10);
        }
        assert_eq!(screen(&mut app, width, height), review);
        // The review has one row more than the windows of HIEW's form: the
        // bytes that the editor itself read from the proposal.
        click(&mut app, 70 + dx, 9 + dy);
        let fields = screen(&mut app, width, height);
        assert!(fields.contains("Signature / N") && !fields.contains("Review Mirroring"));
        let (fx, fy) = close_control(&fields);
        click(&mut app, fx, fy);
        assert_eq!(screen(&mut app, width, height), header);
        click(&mut app, hx, hy);
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.cursor().get(), 0);
        assert_unchanged(&mut app, &original);
    }
}

#[test]
fn nes_field_choice_cancel_and_apply_preserve_shared_flags() {
    let original = nes_images::homebrew();
    let mut app = ui(&original);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Char('m'));
    let fields = screen(&mut app, 80, 25);
    for finish in [KeyCode::Esc, KeyCode::Enter] {
        key(&mut app, KeyCode::F(3));
        let choice = screen(&mut app, 80, 25);
        assert!(choice.contains("Horizontal") && choice.contains("Vertical"));
        key(&mut app, KeyCode::Up);
        key(&mut app, KeyCode::Enter);
        assert!(screen(&mut app, 80, 25).contains("Review Mirroring FO 6: 01 -> 00"));
        assert_unchanged(&mut app, &original);
        key(&mut app, finish);
        if finish == KeyCode::Esc {
            assert_unchanged(&mut app, &original);
            assert_eq!(screen(&mut app, 80, 25), fields);
        }
    }
    let mut expected = original.clone();
    expected[6] &= !1;
    assert_eq!(bytes(&mut app), expected);
    assert!(app.editor.document().is_dirty());
    app.editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut app), original);
    assert!(!app.editor.document().is_dirty());
    assert!(app.editor.is_editing());
    app.editor.dispatch(Command::Redo).unwrap();
    assert_eq!(bytes(&mut app), expected);
}

#[test]
fn nes_native_functions_show_header_fields_and_checked_sources_at_80_columns() {
    let mut app = ui(&nes_images::homebrew());
    key(&mut app, KeyCode::F(8));
    let header = screen(&mut app, 80, 25);
    for text in ["NES 2.0 cartridge", "NROM", "5Entry", "9Assets"] {
        assert!(header.contains(text), "{text}: {header}");
    }
    assert!(!header.contains("F5  Reset"));
    key(&mut app, KeyCode::F(3));
    let fields = screen(&mut app, 80, 25);
    assert!(fields.contains("Default expansion device"), "{fields}");
    assert!(
        fields.contains("0000000F: Default expansion device") && fields.contains("00/00000000")
    );
    assert!(!fields.contains("imports"));
    key(&mut app, KeyCode::End);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.mode(), ViewMode::Hex);
    assert_eq!(app.editor.cursor().get(), 15);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(10));
    let structures = screen(&mut app, 80, 25);
    assert!(structures.contains("IRQ/BRK vector"), "{structures}");
    assert!(!structures.contains("exports"));
    key(&mut app, KeyCode::End);
    key(&mut app, KeyCode::Char('r'));
    assert_eq!(app.editor.cursor().get(), 0x800e);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(5));
    assert_eq!(app.editor.mode(), ViewMode::Hex);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.mode(), ViewMode::Code);
    assert_eq!(app.editor.cursor().get(), 0x4110);
    assert!(screen(&mut app, 80, 25).contains("JMP         $C100"));
}

#[test]
fn nes_header_cycles_every_diagnostic_without_moving_the_editor() {
    let mut image = nes_images::homebrew();
    image[10] |= 0x70;
    image[15] = 0x80;
    image.truncate(0x800e);
    let mut app = ui(&image);
    key(&mut app, KeyCode::F(8));
    let first = screen(&mut app, 80, 25);
    assert!(
        first.contains("NVRAM with the battery flag clear"),
        "{first}"
    );
    assert!(first.contains("Note 1/4"), "{first}");
    key(&mut app, KeyCode::Down);
    let second = screen(&mut app, 80, 25);
    assert!(second.contains("Unknown extensions"), "{second}");
    assert!(second.contains("are preserved"), "{second}");
    key(&mut app, KeyCode::End);
    let last = screen(&mut app, 80, 25);
    assert!(last.contains("vectors are not fully backed"), "{last}");
    assert!(last.contains("Note 4/4"), "{last}");
    key(&mut app, KeyCode::Up);
    let third = screen(&mut app, 80, 25);
    assert!(third.contains("section is truncated"), "{third}");
    for child in [2, 3, 6, 7, 9, 10, 12] {
        key(&mut app, KeyCode::F(child));
        key(&mut app, KeyCode::Esc);
        assert_eq!(
            screen(&mut app, 80, 25),
            third,
            "F{child} lost the diagnostic"
        );
    }
    key(&mut app, KeyCode::Home);
    assert_eq!(screen(&mut app, 80, 25), first);
    assert_eq!(app.editor.cursor().get(), 0);
}

#[test]
fn nes_structure_targets_follow_the_current_bank_and_keep_unavailable_bytes() {
    let mut app = ui(&nes_images::uxrom(3));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(6));
    key(&mut app, KeyCode::Char('p'));
    key(&mut app, KeyCode::Char('p'));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(10));
    key(&mut app, KeyCode::End);
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_some());
    assert_eq!(app.editor.cursor().get(), 0);
    key(&mut app, KeyCode::Up);
    key(&mut app, KeyCode::Up);
    let list = screen(&mut app, 80, 25);
    assert!(
        list.lines()
            .any(|r| r.contains("NMI vector") && r.contains("00004010")),
        "{list}"
    );
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor().get(), 0x4010);
}

#[test]
fn nes_last_tile_and_bitplanes_mark_exact_ranges() {
    for (action, expected) in [
        (KeyCode::Char('l'), 0xa001),
        (KeyCode::Char('h'), 0xa009),
        (KeyCode::F(2), 0xa000),
    ] {
        let mut app = ui(&nes_images::homebrew());
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(7));
        key(&mut app, KeyCode::End);
        key(&mut app, KeyCode::Down);
        let last = screen(&mut app, 80, 25);
        assert!(last.contains("Tile 511"), "{last}");
        key(&mut app, action);
        assert_eq!(app.editor.cursor().get(), expected);
        if action == KeyCode::F(2) {
            assert_eq!(app.editor.block_selection().unwrap().range.len, 16);
        }
    }
}

#[test]
fn nes_disassembly_navigates_real_cpu_branches_and_raw_sources() {
    let mut image = nes_images::homebrew();
    let reset = nes_images::HEADER + nes_images::PRG_BANK + 0x100;
    image[reset..reset + 8].copy_from_slice(&[0x78, 0xD8, 0x20, 0x10, 0xC1, 0x6C, 0x00, 0xC6]);
    image[reset + 0x10] = 0x60; // RTS at the direct target.
    let mut app = ui(&image);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::Char('c'));
    key(&mut app, KeyCode::Char('d'));
    let code = screen(&mut app, 100, 30);
    assert_eq!(app.editor.mode(), ViewMode::Code, "{code}");
    assert!(app.dialog.is_none());
    assert!(code.contains("2A03"), "{code}");
    assert!(code.contains("C100"), "{code}");
    assert!(code.contains("JSR         $C110"), "{code}");
    key(&mut app, KeyCode::Char('1'));
    assert_eq!(app.editor.cursor().get(), (reset + 0x10) as u64);
    assert!(screen(&mut app, 100, 30).contains("RTS"));
    key(&mut app, KeyCode::Char('0'));
    assert_eq!(app.editor.cursor().get(), reset as u64);
    assert!(screen(&mut app, 100, 30).contains("JSR         $C110"));
    // The key of an indirect jump opens the word with its destination.
    app.dispatch(Command::Goto(FileOffset::new(reset as u64)));
    for _ in 0..2 {
        let code = screen(&mut app, 80, 25);
        assert!(code.contains("JSR         $C110 --↓1"), "{code}");
        assert!(code.contains("JMP         ($C600) --↓2*"), "{code}");
        key(&mut app, KeyCode::Char('2'));
        assert_eq!(app.editor.cursor().get(), (reset + 0x500) as u64);
        assert_eq!(app.editor.mode(), ViewMode::Hex);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), reset as u64);
        assert_eq!(app.editor.mode(), ViewMode::Code);
        alt(&mut app, KeyCode::F(11));
    }
    let _ = screen(&mut app, 100, 30);
    // F6 on the routine finds the call through the map of the plugin.
    key(&mut app, KeyCode::Char('1'));
    key(&mut app, KeyCode::F(6));
    while app.editor.is_searching() {
        app.advance_search();
    }
    let found = screen(&mut app, 100, 30);
    assert_eq!(app.editor.cursor().get(), reset as u64 + 2, "{found}");
}

#[test]
fn a_data_key_opens_the_mirror_that_the_operand_names() {
    // #1475. One PRG bank of 16 KiB is at 8000h and at C000h.
    let homebrew = nes_images::homebrew();
    let mut image = homebrew[..nes_images::HEADER].to_vec();
    image[4] = 1;
    image.extend_from_slice(&homebrew[nes_images::HEADER + nes_images::PRG_BANK..]);
    // LDA $C040, JSR $C030, LDA $8040, JMP ($C040).
    let code = [
        0xAD, 0x40, 0xC0, 0x20, 0x30, 0xC0, 0xAD, 0x40, 0x80, 0x6C, 0x40, 0xC0,
    ];
    image[nes_images::HEADER..][..code.len()].copy_from_slice(&code);
    let mut app = ui(&image);
    app.dispatch(Command::SetMode(ViewMode::Code));
    // The arrow points to the lower mirror from the upper one.
    for (view, other, arrow) in [(0x8000, 0xC000, '↓'), (0xC000, 0x8000, '↑')] {
        app.dispatch(Command::GotoDotted(view));
        let rows = screen(&mut app, 80, 25);
        for row in [
            "LDA         $C040 --↓1".to_owned(),
            "JSR         $C030 --↓2".to_owned(),
            format!("LDA         $8040 --{arrow}3"),
            // The pointer is the byte that the first row loads.
            "JMP         ($C040) --↓1*".to_owned(),
            format!(".{view:08X}: AD40C0"),
        ] {
            assert!(rows.contains(&row), "{row}: {rows}");
        }
        // LDA $C040 and LDA $8040 open the same byte at their own address.
        for (number, address) in [('1', 0xC040), ('3', 0x8040)] {
            key(&mut app, KeyCode::Char(number));
            assert_eq!(app.editor.mode(), ViewMode::Hex);
            assert_eq!(app.editor.cursor().get(), nes_images::HEADER as u64 + 0x40);
            let hex = screen(&mut app, 80, 25);
            assert!(hex.contains(&format!(".{address:08X}")), "{hex}");
            assert!(
                !hex.contains(&format!(".{:08X}", address ^ 0x4000)),
                "{hex}"
            );
            key(&mut app, KeyCode::Backspace);
            let back = screen(&mut app, 80, 25);
            assert!(back.contains(&format!(".{view:08X}: AD40C0")), "{back}");
            assert!(!back.contains(&format!(".{other:08X}: ")), "{back}");
        }
    }
}

#[test]
fn nes_undocumented_opcodes_need_their_cpu_profile() {
    let mut image = nes_images::homebrew();
    let reset = nes_images::HEADER + nes_images::PRG_BANK + 0x100;
    // LAX $12; AXS #$FC; the unstable ANE; SED; an official JMP to the start.
    image[reset..reset + 10]
        .copy_from_slice(&[0xa7, 0x12, 0xcb, 0xfc, 0x8b, 0xea, 0xf8, 0x4c, 0x00, 0xc1]);
    let mut app = ui(&image);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::Char('d'));
    let code = screen(&mut app, 80, 25);
    assert!(code.contains("#UD ; undocumented"), "{code}");
    assert!(!code.contains("LAX"), "{code}");

    control(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::Char('c'));
    let window = screen(&mut app, 80, 25);
    assert!(window.contains("CPU   Undocumented opcodes"), "{window}");
    key(&mut app, KeyCode::Enter);
    let code = screen(&mut app, 80, 25);
    for row in [
        "LAX         $12 ; LDA+TAX",
        "AXS         #$FC ; X=(A&X)-imm",
        "#UD ; unstable opcode",
        "NOP",
        "SED         ; ADC/SBC stay binary",
        "JMP         $C100",
    ] {
        assert!(code.contains(row), "{row}: {code}");
    }
    assert_eq!(app.editor.cursor().get(), reset as u64);
    // The keys of official targets stay.
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Char('1'));
    assert_eq!(app.editor.cursor().get(), reset as u64);
    // A narrow window cuts the comment, not the instruction.
    let narrow = screen(&mut app, 60, 25);
    assert!(narrow.contains("LAX $12 ; LDA+TAX"), "{narrow}");
    assert!(narrow.contains("AXS #$FC ; X=(A&X"), "{narrow}");
    assert_eq!(bytes(&mut app), image);
}

#[test]
fn reviewed_header_pixel_and_asset_edits_verify_as_a_patch_and_save_exact_bytes() {
    use hiewbie_core::patch::{PatchEncoder, PatchPlan, PatchProgress};

    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source.nes");
    let original = nes_images::homebrew();
    std::fs::write(&source, &original).unwrap();
    let editor = Editor::new(Document::new(FileSource::open(&source).unwrap()), false);
    let mut app = install(Ui::new(editor, "source.nes".into()));
    let press = |app: &mut Ui<FileSource>, keys: &[KeyCode]| {
        assert!(app.open_format_extension());
        settle(app);
        for code in keys {
            key(app, *code);
        }
    };
    use KeyCode::{Char, Down, Enter, F, Right, Up};
    press(&mut app, &[F(3), Char('m'), F(3), Up, Enter, Enter]);
    press(&mut app, &[F(7), Char('3'), Enter]);
    press(&mut app, &[F(9), F(10)]);
    let profile =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/nes-assets.json");
    app.paste(profile.to_str().unwrap());
    for code in [Enter, Down, Down, Down, Enter, Right, F(3)] {
        key(&mut app, code);
    }
    app.paste("41");
    for code in [Enter, Enter] {
        key(&mut app, code);
    }
    assert!(app.dialog.is_none());

    let mut expected = original.clone();
    expected[6] = 0;
    let chr = nes_images::HEADER + 2 * nes_images::PRG_BANK;
    expected[chr + 8] = 0x8f;
    expected[nes_images::HEADER + nes_images::PRG_BANK + 0x501] = b'A';
    assert_eq!(bytes(&mut app), expected);
    for _ in 0..3 {
        app.editor.dispatch(Command::Undo).unwrap();
    }
    assert_eq!(bytes(&mut app), original);
    assert!(!app.editor.document().is_dirty());
    for _ in 0..3 {
        app.editor.dispatch(Command::Redo).unwrap();
    }
    assert_eq!(bytes(&mut app), expected);

    let plan = PatchPlan::new(app.editor.document()).unwrap();
    assert_eq!(plan.ranges().len(), 3);
    let mut encoder = PatchEncoder::new(plan);
    let mut encoded = Vec::new();
    while encoder
        .step(app.editor.document_mut(), &mut encoded)
        .unwrap()
        != PatchProgress::Complete
    {}
    let (patch, rebuilt) = (
        temp.path().join("change.patch"),
        temp.path().join("new.nes"),
    );
    std::fs::write(&patch, &encoded).unwrap();
    let verified = std::process::Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/patch_verify.py"))
        .args([&source, &patch, &rebuilt])
        .output()
        .unwrap();
    assert!(
        verified.status.success(),
        "{}",
        String::from_utf8_lossy(&verified.stderr)
    );
    assert_eq!(std::fs::read(&rebuilt).unwrap(), expected);
    assert_eq!(std::fs::read(&source).unwrap(), original);

    hiewbie::file::save_document(app.editor.document_mut()).unwrap();
    assert_eq!(std::fs::read(&source).unwrap(), expected);
}

#[test]
fn nes_index_shows_the_resources_of_the_profile_that_f8_loaded() {
    let state = tempfile::tempdir().unwrap();
    let index = |app: &mut Ui<MemorySource>| {
        index_command(app, "nes cartridge index");
        settle(app);
        assert!(matches!(app.dialog, Some(Dialog::Extensions(_))));
        key(app, KeyCode::End);
        let shown = screen(app, 80, 25);
        key(app, KeyCode::Esc);
        shown
    };
    let mut app = ui(&nes_images::homebrew());
    app.extension_data_directory = Some(state.path().to_path_buf());
    let before = index(&mut app);
    assert!(!before.contains("Asset"), "{before}");

    let profile =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/nes-assets.json");
    for code in [KeyCode::F(8), KeyCode::F(9), KeyCode::F(10)] {
        key(&mut app, code);
    }
    app.paste(profile.to_str().unwrap());
    key(&mut app, KeyCode::Enter);
    assert!(screen(&mut app, 80, 25).contains("Asset 1/5"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    let after = index(&mut app);
    assert!(after.contains("Asset runs"), "{after}");

    // The profile describes one cartridge and stays out of another.
    let mut other = ui(&nes_images::uxrom(3));
    other.extension_data_directory = Some(state.path().to_path_buf());
    let shown = index(&mut other);
    assert!(shown.contains("PRG"), "{shown}");
    assert!(!shown.contains("Asset"), "{shown}");
}
