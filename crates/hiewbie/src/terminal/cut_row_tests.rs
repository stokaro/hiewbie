//! The row of an instruction that the end of the file cuts, in the built-in
//! decoders. `extensions_tests.rs` has the ones of plugins.

use super::*;

fn code(bytes: &[u8], mode: DecodeMode, width: u16, height: u16) -> Ui<MemorySource> {
    let mut app = ui(bytes);
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.dispatch(Command::SetDecodeMode(Some(mode)));
    screen(&mut app, width, height);
    app
}

/// Start, length and text of the rows from `top`.
fn rows(app: &mut Ui<MemorySource>, top: u64, count: usize) -> Vec<(u64, usize, String)> {
    let rows = app.editor.code_viewport(FileOffset::new(top), count);
    rows.unwrap()
        .iter()
        .map(|row| {
            let instruction = &row.instruction;
            let text = instruction.display_text().to_string();
            (row.offset.get(), instruction.length, text)
        })
        .collect()
}

/// The rows of a walk from the start of the file.
fn listing(app: &mut Ui<MemorySource>, length: u64) -> Vec<(u64, usize, String)> {
    let mut all: Vec<(u64, usize, String)> = Vec::new();
    while let next = all.last().map_or(0, |(at, size, _)| at + *size as u64)
        && next < length
    {
        all.extend(rows(app, next, 64));
    }
    all
}

/// The last page has the rows of a walk from the start, and all bytes of the cut
/// instruction are in its last row.
#[test]
fn every_built_in_decoder_shows_a_cut_instruction_as_one_row() {
    let thumb = [0, 0xf0, 0, 0xf8, 0, 0xbf];
    for (mode, unit, cut) in [
        (DecodeMode::Arm, &[0, 0, 0xa0, 0xe1][..], &[1, 2, 3][..]),
        (DecodeMode::Thumb, &thumb, &[1, 2, 3, 5]),
        (DecodeMode::Aarch64, &[0x1f, 0x20, 3, 0xd5], &[1, 2, 3]),
        (DecodeMode::X86_16, &[0xe8, 0, 0], &[1, 2]),
        (DecodeMode::X86_32, &[0xe8, 0, 0, 0, 0], &[1, 2, 3, 4]),
        (DecodeMode::X86_64, &[0xe8, 0, 0, 0, 0], &[1, 4]),
    ] {
        for &cut in cut {
            let mut bytes = unit.repeat(200);
            bytes.extend(&unit[..cut]);
            let length = bytes.len() as u64;
            for (width, height) in [(80, 25), (100, 35)] {
                let context = format!("{mode:?} {cut} {width}x{height}");
                let mut app = code(&bytes, mode, width, height);
                let all = listing(&mut app, length);
                // Four bytes of the last five are a whole Thumb instruction.
                let rest = if cut == 5 { 1 } else { cut };
                let last = (length - rest as u64, rest, "#TRUNC".to_owned());
                assert_eq!(all.last(), Some(&last), "{context}");
                control(&mut app, KeyCode::End);
                let end = screen(&mut app, width, height);
                assert!(end.contains("#TRUNC"), "{context}: {end}");
                assert_eq!(app.editor.cursor().get(), length - 1, "{context}");
                let (top, count) = (app.top, app.visible_rows);
                let page = rows(&mut app, top, count);
                assert!(all.ends_with(&page), "{context}: {page:x?}");
                assert!(page.len() + 1 >= count, "{context}: {page:x?}");
                key(&mut app, KeyCode::Up);
                let above = all[all.len() - 2].0;
                assert_eq!(app.editor.cursor().get(), above, "{context}");
            }
        }
    }
}

/// F3 and Enter on the row start with an empty line, and the new instruction
/// gets the bytes that the file does not have.
#[test]
fn an_instruction_replaces_a_cut_one_and_the_file_grows() {
    for (mode, unit, cut, text, expected) in [
        (
            DecodeMode::Aarch64,
            &[0x1f, 0x20, 3, 0xd5][..],
            3,
            "ret",
            &[0xc0, 3, 0x5f, 0xd6][..],
        ),
        (DecodeMode::Thumb, &[0, 0xbf], 1, "bx lr", &[0x70, 0x47]),
    ] {
        let mut original = unit.repeat(40);
        let start = original.len();
        original.extend(&unit[..cut]);
        let mut app = code(&original, mode, 80, 25);
        control(&mut app, KeyCode::End);
        screen(&mut app, 80, 25);
        key(&mut app, KeyCode::F(3));
        screen(&mut app, 80, 25);
        key(&mut app, KeyCode::Enter);
        assert!(matches!(app.dialog, Some(Dialog::Assembly(_))), "{mode:?}");
        assert_eq!(app.editor.cursor().get(), start as u64, "{mode:?}");
        type_text(&mut app, text);
        key(&mut app, KeyCode::Enter);
        let changed = bytes(&mut app);
        assert_eq!(&changed[..start], &original[..start], "{mode:?}");
        assert_eq!(&changed[start..], expected, "{mode:?}");
    }
}

/// Bytes that no next byte makes an instruction are not a cut one.
#[test]
fn an_undefined_x86_opcode_at_the_end_is_not_a_cut_instruction() {
    for (tail, text, length) in [
        (&[0x0f, 0x04][..], "#UD", 2),
        (&[0xf0, 0x0f, 0x04], "#UD(lock)", 3),
        (&[0x0f, 0x38, 0xff], "#UD", 3),
        // `BT` and the 3DNow! opcodes follow these bytes.
        (&[0x0f, 0xba], "#TRUNC", 2),
        (&[0x0f, 0x0f], "#TRUNC", 2),
        (&[0x0f, 0x0f, 0xc1], "#TRUNC", 3),
        (&[0x66], "#TRUNC", 1),
        (&[0x8e], "#TRUNC", 1),
        (&[0xc5, 0xf8], "#TRUNC", 2),
    ] {
        let mut bytes = vec![0x90; 8];
        bytes.extend(tail);
        for mode in [DecodeMode::X86_32, DecodeMode::X86_64] {
            let mut app = code(&bytes, mode, 80, 25);
            let row = rows(&mut app, 8, 1).remove(0);
            assert_eq!(row, (8, length, text.to_owned()), "{mode:?} {tail:02x?}");
        }
    }
}
