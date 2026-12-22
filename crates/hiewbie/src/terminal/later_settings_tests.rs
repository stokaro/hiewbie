use super::*;
use crate::settings::{Encoding, Text};
use hiewbie_core::encoding::EncodingId;
use ratatui::crossterm::event::{MouseButton, MouseEventKind};

fn tabbed(source: &[u8], encoding: Encoding, size: u8, wrap: bool) -> Ui<MemorySource> {
    let mut app = ui(source);
    app.text.set_profile(Text {
        encoding,
        wrap: Some(wrap),
        tabs: Some(true),
        tab_size: size.try_into().unwrap(),
        ..Text::default()
    });
    app.dispatch(Command::SetMode(ViewMode::Text));
    app
}

#[test]
fn tab_stops_use_cells_but_keep_the_original_byte_range() {
    let text = "界\tX";
    let utf16 = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let utf32 = text
        .chars()
        .flat_map(|c| u32::from(c).to_le_bytes())
        .collect();
    for (encoding, input, start, len, first) in [
        (Encoding::Cp437, b"a\tX".to_vec(), 1, 1, 2),
        (Encoding::Utf8, text.as_bytes().to_vec(), 3, 1, 3),
        (Encoding::Utf16Le, utf16, 2, 2, 3),
        (Encoding::Native(EncodingId::UTF32LE), utf32, 4, 4, 3),
    ] {
        let mut app = tabbed(&input, encoding, 5, true);
        app.dispatch(Command::SetMode(ViewMode::Hex));
        app.dispatch(Command::Goto(FileOffset::new(start)));
        app.dispatch(Command::ToggleBlock);
        app.dispatch(Command::Goto(FileOffset::new(start + len - 1)));
        app.dispatch(Command::ToggleBlock);
        app.dispatch(Command::Goto(FileOffset::new(0)));
        app.dispatch(Command::SetMode(ViewMode::Text));
        let block = app.editor.block_selection().unwrap().range;
        assert_eq!((block.offset.get(), block.len), (start, len));
        for width in [80, 160, 80] {
            let frame = screen_cells(&mut app, width, 25);
            assert_eq!(frame[(6, 1)].symbol(), "X", "{encoding:?}");
            for x in first..6 {
                assert_eq!(frame[(x, 1)].symbol(), " ");
                assert_eq!(frame[(x, 1)].bg, Color::Magenta);
            }
            assert_ne!(frame[(first - 1, 1)].bg, Color::Magenta);
            assert_ne!(frame[(6, 1)].bg, Color::Magenta);
        }
        pointer(&mut app, MouseEventKind::Down(MouseButton::Left), 5, 1).unwrap();
        assert_eq!(app.editor.cursor().get(), start);
        assert_eq!(app.editor.block_selection().unwrap().range, block);
        assert_eq!(bytes(&mut app), input);
        assert!(!app.editor.document().is_dirty());
    }
}

#[test]
fn custom_stops_follow_wrapped_rows_and_resize_in_both_directions() {
    let input = format!("A\t{}\r\nnext\r\n", "z".repeat(220));
    for size in [1, 3, 4, 8, 32] {
        let mut app = tabbed(input.as_bytes(), Encoding::Cp437, size, true);
        for width in [80, 100, 80] {
            let frame = screen_cells(&mut app, width, 25);
            let stop = u16::from(size).max(2);
            assert_eq!(frame[(1 + stop, 1)].symbol(), "z");
            key(&mut app, KeyCode::Down);
            assert_eq!(app.editor.cursor().get(), u64::from(2 + width - 1 - stop));
            key(&mut app, KeyCode::Up);
            assert_eq!(app.editor.cursor().get(), 0, "width {width}, stop {size}");
        }
        assert_eq!(bytes(&mut app), input.as_bytes());
        assert!(!app.editor.document().is_dirty());
    }
}

#[test]
fn custom_stops_clip_a_final_tab_and_support_bounded_reverse_reads() {
    let source = b"a\t".repeat(20_000);
    for size in [3, 4, 5, 32] {
        let mut app = tabbed(&source, Encoding::Cp437, size, true);
        let pairs = 79_u64.div_ceil(u64::from(size));
        // With a three-cell stop the last 'a' fills column 79 exactly.
        // For the other stops the last tab is clipped at the right edge.
        let row = pairs * 2 - u64::from(size == 3);
        let offset = row * 100;
        app.dispatch(Command::Goto(FileOffset::new(offset)));
        let frame = screen_cells(&mut app, 80, 25);
        assert_eq!(
            frame[(1, 2)].symbol(),
            if size == 3 { " " } else { "a" },
            "stop {size}"
        );
        key(&mut app, KeyCode::Down);
        assert_eq!(app.editor.cursor().get(), offset + row);
        key(&mut app, KeyCode::Up);
        assert_eq!(app.editor.cursor().get(), offset, "stop {size}");
        assert!(!app.editor.document().is_dirty());
    }
}

#[test]
fn unwrapped_tab_stops_remain_independent_of_ctrl_f6_and_horizontal_scroll() {
    let input = format!("a\tX{}\r\nnext\r\n", "z".repeat(200));
    let mut app = tabbed(input.as_bytes(), Encoding::Cp437, 32, false);
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(frame[(33, 1)].symbol(), "X");
    control(&mut app, KeyCode::F(6));
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(frame[(3, 1)].symbol(), "X");
    control(&mut app, KeyCode::F(6));
    control(&mut app, KeyCode::Right);
    assert_eq!(app.text.horizontal(), Some(20));
    let frame = screen_cells(&mut app, 100, 25);
    assert_eq!(frame[(13, 1)].symbol(), "X");
    key(&mut app, KeyCode::Down);
    assert_eq!(app.editor.cursor().get(), 205);
    key(&mut app, KeyCode::Up);
    assert_eq!(app.editor.cursor().get(), 0);
    assert_eq!(bytes(&mut app), input.as_bytes());
    assert!(!app.editor.document().is_dirty());
}
