//! HIEW 8.63's Help frames in Search, Hex edit and Decode edit (FK-38),
//! measured at 80x25 and 100x35 in the #907 function-key sweep.

use super::*;
use ratatui::buffer::Buffer;

/// Assert a green (20h) double frame at `top`,`left` of `width` by `height`
/// with `title` centered in its top border.
pub(in crate::terminal) fn assert_help_frame(
    frame: &Buffer,
    (top, left, width, height): (u16, u16, u16, u16),
    title: &str,
) {
    let right = left + width - 1;
    let bottom = top + height - 1;
    let row = |y: u16| {
        (left..=right)
            .map(|x| frame[(x, y)].symbol())
            .collect::<String>()
    };
    let border = row(top);
    assert!(border.starts_with('╔') && border.ends_with('╗'), "{border}");
    let inset = (usize::from(width) - title.chars().count()) / 2;
    assert_eq!(
        border
            .chars()
            .skip(inset)
            .take(title.chars().count())
            .collect::<String>(),
        title
    );
    let base = row(bottom);
    assert!(base.starts_with('╚') && base.ends_with('╝'), "{base}");
    for y in top + 1..bottom {
        assert_eq!(frame[(left, y)].symbol(), "║", "{left},{y}");
        assert_eq!(frame[(right, y)].symbol(), "║", "{right},{y}");
    }
    for (x, y) in [(left, top), (right, bottom), (left + 1, top + 1)] {
        assert_eq!(
            (frame[(x, y)].fg, frame[(x, y)].bg),
            (Color::Black, Color::Green)
        );
    }
    // Nothing of the frame above or below it.
    assert_ne!(frame[(left, top - 1)].symbol(), "╔");
    assert_ne!(frame[(left, bottom + 1)].symbol(), "╚");
}

fn help_frame(ui: &mut Ui<MemorySource>, width: u16, height: u16) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend().buffer().clone()
}

/// HIEW 8.63: F1 opens Help at 4,6 68×17 in Search and 3,6 68×19 in Hex edit
/// at 80x25, and at 9,6 88×17 and 8,6 88×20 at 100x35. Decode edit keeps
/// 4,6 68×17 and 9,6 88×17. Extra rows scroll inside the frame.
#[test]
fn fk38_search_and_edit_help_use_hiews_frames_at_80x25_and_100x35() {
    let data = [0x90_u8; 64];
    for ((width, height), search, hex_edit, decode_edit) in [
        ((80, 25), (4, 6, 68, 17), (3, 6, 68, 19), (4, 6, 68, 17)),
        ((100, 35), (9, 6, 88, 17), (8, 6, 88, 20), (9, 6, 88, 17)),
    ] {
        let mut ui = ui(&data);
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::F(1));
        assert_help_frame(&help_frame(&mut ui, width, height), search, "[FindEdit]");
        key(&mut ui, KeyCode::End);
        let last = help_frame(&mut ui, width, height);
        assert_help_frame(&last, search, "[FindEdit]");
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::Esc);
        assert!(ui.dialog.is_none());

        key(&mut ui, KeyCode::F(3));
        type_text(&mut ui, "4");
        key(&mut ui, KeyCode::F(1));
        assert_help_frame(&help_frame(&mut ui, width, height), hex_edit, "[HexEdit]");
        key(&mut ui, KeyCode::End);
        assert_help_frame(&help_frame(&mut ui, width, height), hex_edit, "[HexEdit]");
        key(&mut ui, KeyCode::Esc);
        assert_eq!(ui.pending_nibble, Some(4));
        assert_eq!(bytes(&mut ui), data);
        key(&mut ui, KeyCode::Esc);

        ui.dispatch(Command::SetMode(ViewMode::Code));
        key(&mut ui, KeyCode::F(3));
        key(&mut ui, KeyCode::F(1));
        assert_help_frame(
            &help_frame(&mut ui, width, height),
            decode_edit,
            "[CodeEdit]",
        );
        key(&mut ui, KeyCode::Esc);
        assert!(ui.editor.is_editing());
        assert_eq!(bytes(&mut ui), data);
        assert!(!ui.editor.document().is_dirty());
    }
}
