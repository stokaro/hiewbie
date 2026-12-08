use super::*;

use crate::terminal::compression_fixture as fixture;

#[test]
fn elf_logical_view_cancels_and_returns_to_the_same_raw_selection() {
    for encoding in [
        fixture::Encoding::Zlib,
        fixture::Encoding::Zstd,
        fixture::Encoding::Gnu,
    ] {
        let original = fixture::elf(64, false, encoding, true);
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('t'));
        let mut selected = 0;
        let row = ui
            .editor
            .executable()
            .unwrap()
            .records
            .iter()
            .position(|row| row.name == "Relocation[5:0]")
            .unwrap();
        while selected < row {
            key(&mut ui, KeyCode::Down);
            selected += 1;
        }
        key(&mut ui, KeyCode::Char('d'));
        assert!(ui.logical_section_decoding().is_some());
        assert!(screen(&mut ui, 80, 25).contains("Esc cancels"));
        ui.advance_logical_section();
        key(&mut ui, KeyCode::Esc);
        assert!(ui.logical_section_decoding().is_none());
        assert_eq!(ui.editor.cursor().get(), 0);
        key(&mut ui, KeyCode::Char('d'));
        for _ in 0..8 {
            if ui.logical_section_decoding().is_none() {
                break;
            }
            ui.advance_logical_section();
        }
        let output = screen(&mut ui, 90, 25);
        assert!(
            output.contains("ELF logical section (read-only)"),
            "{output}"
        );
        assert!(output.contains("Section [1]"));
        assert!(output.contains("L +00000000  45 4C 46 20 44 41 54 41"));
        control(&mut ui, KeyCode::End);
        assert_eq!(screen(&mut ui, 90, 25), output);
        let footer = output.lines().last().unwrap();
        assert!(footer.contains("Help"), "{footer}");
        assert!(!footer.contains("Edit"), "{footer}");
        assert!(!footer.contains("Search"), "{footer}");
        key(&mut ui, KeyCode::End);
        let scrolled = screen(&mut ui, 90, 25);
        control(&mut ui, KeyCode::Char('g'));
        assert!(screen(&mut ui, 90, 25).contains("[ELF logical section]"));
        key(&mut ui, KeyCode::Home);
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 90, 25), scrolled);
        key(&mut ui, KeyCode::F(3));
        key(&mut ui, KeyCode::Char('A'));
        assert!(!ui.editor.is_editing());
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::Char('D'));
        for _ in 0..8 {
            if ui.logical_section_decoding().is_none() {
                break;
            }
            ui.advance_logical_section();
        }
        assert!(screen(&mut ui, 90, 25).contains("Section [5]"));
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::Char('r'));
        assert_eq!(ui.editor.cursor().get(), fixture::REL as u64);
        assert_eq!(bytes(&mut ui), original);
    }
}
