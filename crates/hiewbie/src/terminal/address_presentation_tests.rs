//! Address presentation and Base, including the paired H16/H17 Windows cases.
use super::*;

#[test]
fn base_help_preserves_every_panel_cell_and_the_interior_caret() {
    for (width, height) in [(80, 25), (100, 35)] {
        for (data, cursor, panel_width) in [((0..128).collect(), 6, 18), (pe_fixture(), 0x240, 27)]
        {
            let mut view = ui(&data);
            view.dispatch(Command::Goto(FileOffset::new(cursor)));
            control(&mut view, KeyCode::F(5));
            let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
            let x = (width - panel_width) / 2;
            let y = (height - 12) / 2 + 1;
            let panel = |term: &mut Terminal<TestBackend>, view: &mut Ui<MemorySource>| {
                term.draw(|frame| view.render(frame)).unwrap();
                let buffer = term.backend().buffer();
                let mut cells = Vec::new();
                for row in y..y + 12 {
                    for column in x..x + panel_width {
                        cells.push(buffer[(column, row)].clone());
                    }
                }
                cells
            };
            let list = panel(&mut term, &mut view);
            assert_eq!(list.len(), usize::from(panel_width) * 12);
            let backend = term.backend().buffer();
            assert_eq!(backend[(x + 2, y + 1)].symbol(), "╔");
            assert_eq!(backend[(x + panel_width - 3, y + 10)].symbol(), "╝");
            assert_eq!(backend[(x + panel_width - 2, y)].symbol(), "x");
            assert_eq!(backend[(x + 4, y + 2)].bg, Color::Black);
            key(&mut view, KeyCode::F(1));
            assert!(screen(&mut view, width, height).contains("[Base]"));
            key(&mut view, KeyCode::Esc);
            assert_eq!(panel(&mut term, &mut view), list);
            key(&mut view, KeyCode::Down);
            let second = panel(&mut term, &mut view);
            let backend = term.backend().buffer();
            assert_eq!(backend[(x + 4, y + 2)].fg, Color::Blue);
            assert_eq!(backend[(x + 4, y + 3)].bg, Color::Black);
            type_text(&mut view, "12");
            key(&mut view, KeyCode::Left);
            let draft = panel(&mut term, &mut view);
            let caret = (x + 5, y + 3);
            term.backend_mut().assert_cursor_position(caret);
            for help in [
                KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE),
                KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL),
            ] {
                view.key(help);
                assert!(screen(&mut view, width, height).contains("[Base]"));
                assert!(!view.has_input_caret());
                key(&mut view, KeyCode::Esc);
                assert_eq!(panel(&mut term, &mut view), draft);
                term.backend_mut().assert_cursor_position(caret);
            }
            key(&mut view, KeyCode::Esc);
            assert_eq!(panel(&mut term, &mut view), second);
            key(&mut view, KeyCode::Esc);
            assert_eq!(view.editor.cursor().get(), cursor);
            assert_eq!(view.editor.display_base().delta(), 0);
            assert_unchanged(&mut view, &data);
        }
    }
}

fn expect_title<S: ByteSource>(view: &mut Ui<S>, expected: &[&str]) {
    for (w, h) in [(80, 25), (100, 35)] {
        let grid = screen(view, w, h);
        let title = grid.lines().next().unwrap();
        for part in expected {
            assert!(
                title.contains(part),
                "{w}×{h} missing {part:?} in {title:?}"
            );
        }
    }
}

#[test]
fn mapped_titles_preserve_physical_virtual_and_selected_member_coordinates() {
    for (data, member, offset, label, va, physical, profile) in [
        (
            pe_navigation::pe32(),
            None,
            0x200,
            "PE ",
            ".00401000",
            " 00000200",
            "a32",
        ),
        (
            pe_fixture(),
            None,
            0x200,
            "PE+",
            ".00000001`40001000",
            " 00000000`00000200",
            "a64",
        ),
        (
            mapped_universal_macho(),
            Some(1),
            0x280,
            "M64",
            ".00000002`00000080",
            " 00000000`00000280",
            "A64",
        ),
    ] {
        let mut view = ui(&data);
        if let Some(index) = member {
            view.editor.dispatch(Command::SelectSlice(index)).unwrap();
            let image = view.editor.executable().unwrap();
            assert_eq!(
                image.file_to_slice(FileOffset::new(offset)).unwrap().get(),
                0x80
            );
        }
        for mode in [ViewMode::Hex, ViewMode::Code, ViewMode::Text] {
            view.dispatch(Command::SetMode(mode));
            view.dispatch(Command::Goto(FileOffset::new(offset)));
            expect_title(&mut view, &["FRO", label, va]);
            if mode == ViewMode::Code {
                expect_title(&mut view, &[profile]);
                view.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)));
                expect_title(&mut view, &[" 16 ", va]);
                view.dispatch(Command::SetDecodeMode(None));
                expect_title(&mut view, &[profile, va]);
            }
            // Global is bound in the binary modes. Text shares the setting.
            let toggle = |view: &mut Ui<MemorySource>| {
                if mode == ViewMode::Text {
                    view.dispatch(Command::SetMode(ViewMode::Hex));
                }
                alt(view, KeyCode::F(1));
                if mode == ViewMode::Text {
                    view.dispatch(Command::SetMode(mode));
                }
            };
            toggle(&mut view);
            expect_title(&mut view, &[label, physical]);
            toggle(&mut view);
            expect_title(&mut view, &[label, va]);
            assert_eq!(view.editor.cursor().get(), offset);
            assert_eq!(view.editor.executable().unwrap().selected_slice, member);
        }
        assert_unchanged(&mut view, &data);
    }
}

#[test]
fn full_physical_titles_above_four_gib_survive_decoder_changes_and_compact_view() {
    let source = LargeSource {
        len: 0x1_0000_1000,
        largest_read: Rc::new(Cell::new(0)),
    };
    let mut view = Ui::new(
        Editor::new(Document::new(source), false),
        "large.bin".into(),
    );
    let at = FileOffset::new(0x1_0000_0010);
    for mode in [ViewMode::Text, ViewMode::Hex, ViewMode::Code] {
        view.dispatch(Command::SetMode(mode));
        view.dispatch(Command::Goto(at));
        expect_title(&mut view, &["FRO", "00000001`00000010"]);
        if mode == ViewMode::Code {
            for (profile, marker) in [
                (None, "a32"),
                (Some(DecodeMode::X86_64), "64"),
                (Some(DecodeMode::Aarch64), "A64"),
            ] {
                view.dispatch(Command::SetDecodeMode(profile));
                let small = screen(&mut view, 23, 5);
                let title = small.lines().next().unwrap();
                assert!(
                    title.contains(marker) && title.contains("00000001`00000010"),
                    "{small}"
                );
                expect_title(&mut view, &[marker, "00000001`00000010"]);
            }
        }
        assert_eq!(view.editor.cursor(), at);
        assert!(!view.editor.document().is_dirty());
    }
}

#[test]
fn edit_titles_track_draft_pending_bytes_and_cancellation_at_both_widths() {
    for mode in [ViewMode::Hex, ViewMode::Code] {
        let data = pe_fixture();
        let mut view = ui(&data);
        view.dispatch(Command::SetMode(mode));
        view.dispatch(Command::Goto(FileOffset::new(0x200)));
        let profile = if mode == ViewMode::Code {
            "a64"
        } else {
            "    PE+"
        };
        expect_title(&mut view, &["FRO", profile, "PE+.00000001`40001000"]);
        key(&mut view, KeyCode::F(3));
        expect_title(
            &mut view,
            &["FWO EDITMODE", profile, "PE+ 00000000`00000200"],
        );
        view.theme = crate::settings::Theme::HighContrast;
        type_text(&mut view, "5");
        assert_eq!(view.pending_nibble, Some(5));
        assert_eq!(bytes(&mut view), data);
        assert!(!view.editor.document().is_dirty());
        expect_title(&mut view, &["FWO DIRTY", profile, "PE+ 00000000`00000200"]);
        type_text(&mut view, "7");
        let mut changed = data.clone();
        changed[0x200] = 0x57;
        assert_eq!(bytes(&mut view), changed);
        assert!(view.editor.document().is_dirty());
        assert_eq!(view.pending_nibble, None);
        expect_title(&mut view, &["FWO DIRTY", profile, "PE+ 00000000`00000201"]);
        key(&mut view, KeyCode::Esc);
        expect_title(
            &mut view,
            &["FWO --------", profile, "PE+.00000001`40001000"],
        );
        assert_eq!(view.editor.cursor().get(), 0x200);
        assert_unchanged(&mut view, &data);
    }
}

#[test]
fn cancel_decode_restores_the_original_byte_and_viewport_after_scrolling() {
    let data = [0x90; 256];
    let mut view = ui(&data);
    view.dispatch(Command::SetMode(ViewMode::Code));
    view.dispatch(Command::Goto(FileOffset::new(0x33)));
    view.top = 0x30;
    for dirty in [false, true] {
        screen(&mut view, 80, 8);
        key(&mut view, KeyCode::F(3));
        assert_eq!(view.editor.cursor().get(), 0x33);
        if dirty {
            type_text(&mut view, "57");
        }
        for _ in 0..10 {
            screen(&mut view, 80, 8);
            key(&mut view, KeyCode::Down);
        }
        screen(&mut view, 80, 8);
        assert!(view.top > 0x30);
        assert_eq!(view.editor.document().is_dirty(), dirty);
        key(&mut view, KeyCode::Esc);
        screen(&mut view, 80, 8);
        assert_eq!(view.editor.cursor().get(), 0x33);
        assert_eq!(view.top, 0x30);
        assert_unchanged(&mut view, &data);
    }
}
