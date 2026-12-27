use hiewbie::file::{ExportFormat, ExportOffset, ImportMode};

use super::*;

const SIZES: [(u16, u16); 2] = [(80, 25), (100, 35)];

fn marked(bytes: &[u8]) -> Ui<MemorySource> {
    let mut ui = ui(bytes);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    control(&mut ui, KeyCode::Char('k'));
    ui
}

fn slot(ui: &mut Ui<MemorySource>, width: u16, height: u16, label: &str) -> bool {
    let frame = screen(ui, width, height);
    frame.lines().last().unwrap().contains(label)
}

#[test]
fn f8_makes_get_combine_the_bytes_and_insertion_ends_it() {
    for (width, height) in SIZES {
        let mut ui = marked(b"abcdef");
        control(&mut ui, KeyCode::F(2));
        assert!(slot(&mut ui, width, height, "8Xor"));
        for (code, state) in [
            (KeyCode::F(8), "At file offset 00000000   XOR "),
            (KeyCode::F(8), "At file offset 00000000   Overwrite "),
            (KeyCode::F(8), "At file offset 00000000   XOR "),
            (KeyCode::Insert, "At file offset 00000000   Insert "),
            (KeyCode::F(8), "At file offset 00000000   XOR "),
        ] {
            key(&mut ui, code);
            let frame = screen(&mut ui, width, height);
            assert!(frame.contains(state), "{code:?}: {frame}");
        }
        type_text(&mut ui, "key.bin");
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Enter);
        let UiAction::ReviewBlockImport(request) = key(&mut ui, KeyCode::Enter) else {
            panic!("no review")
        };
        assert_eq!(request.mode, ImportMode::Xor);
        assert_eq!(bytes(&mut ui), b"abcdef");
    }
}

#[test]
fn f8_makes_put_combine_the_bytes_of_the_file_without_a_table() {
    for (width, height) in SIZES {
        let mut ui = marked(b"abcdef");
        key(&mut ui, KeyCode::F(2));
        assert!(slot(&mut ui, width, height, "8Xor"));
        assert!(screen(&mut ui, width, height).contains("('*' = append)"));
        type_text(&mut ui, "out.bin");
        key(&mut ui, KeyCode::Enter);
        // The key works at the offset too.
        key(&mut ui, KeyCode::F(8));
        let frame = screen(&mut ui, width, height);
        assert!(frame.contains("XOR with the bytes of the file"), "{frame}");
        assert!(!frame.contains("append"), "{frame}");

        type_text(&mut ui, "*");
        assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
        let frame = screen(&mut ui, width, height);
        assert!(
            frame.contains("XOR has no bytes to combine with"),
            "{frame}"
        );
        key(&mut ui, KeyCode::PageUp);
        type_text(&mut ui, "10");
        let UiAction::ExportBlock(request) = key(&mut ui, KeyCode::Enter) else {
            panic!("no export")
        };
        assert_eq!(request.format, ExportFormat::Xor);
        assert_eq!(
            request.offset,
            ExportOffset::Absolute(FileOffset::new(0x10))
        );
        assert!(!request.replace_existing);

        // The existing file is in question, as for every other export.
        ui.confirm_block_output();
        let frame = screen(&mut ui, width, height);
        assert!(frame.contains("XOR into the existing file"), "{frame}");
        assert!(frame.contains("out.bin"), "{frame}");
        let UiAction::ExportBlock(request) = key(&mut ui, KeyCode::Char('y')) else {
            panic!("no export")
        };
        assert!(request.replace_existing);
        assert_eq!(request.format, ExportFormat::Xor);

        // Without XOR the table comes back.
        let mut ui = marked(b"abcdef");
        key(&mut ui, KeyCode::F(2));
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(8));
        type_text(&mut ui, "out.bin");
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Enter);
        assert!(screen(&mut ui, width, height).contains("Unicode OEM/Even"));
    }
}

#[test]
fn f5_fills_the_block_with_random_bytes_that_undo_takes_back() {
    let original = [0_u8; 64];
    let mut ui = ui(&original);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    let open = KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT);
    let mut fills = Vec::new();
    for _ in 0..2 {
        ui.dispatch(Command::ClearBlock);
        for offset in [8, 47] {
            ui.dispatch(Command::Goto(FileOffset::new(offset)));
            ui.dispatch(Command::ToggleBlock);
        }
        ui.key(open);
        key(&mut ui, KeyCode::Left);
        let frame = screen(&mut ui, 80, 25);
        assert!(frame.lines().last().unwrap().contains("5Random"), "{frame}");
        key(&mut ui, KeyCode::F(5));
        assert!(ui.dialog.is_none());
        assert!(ui.editor.is_editing());
        assert!(ui.message.contains("Random bytes staged"), "{}", ui.message);
        let filled = bytes(&mut ui);
        assert_eq!(filled[..8], original[..8]);
        assert_eq!(filled[48..], original[48..]);
        assert_ne!(filled[8..48], original[8..48]);
        fills.push(filled);
        ui.dispatch(Command::Undo);
        assert_eq!(bytes(&mut ui), original);
        ui.dispatch(Command::Redo);
        assert_eq!(&bytes(&mut ui), fills.last().unwrap());
        ui.dispatch(Command::DiscardEdit);
        assert_eq!(bytes(&mut ui), original);
    }
    // Each fill has a seed of its own.
    assert_ne!(fills[0], fills[1]);
}
