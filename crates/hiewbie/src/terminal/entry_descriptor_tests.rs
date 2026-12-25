//! Entry and the header windows of files whose entry point names a function
//! descriptor (#1251).

use super::descriptor_images::{self as images, CODE, CODE_AT, DATA, DATA_AT, EM_PPC64};
use super::*;

fn elf(entry: u64, code: u64) -> Vec<u8> {
    images::elf((EM_PPC64, 1), true, entry, &images::descriptor(code, true))
}

/// The rows of the front window without its frame.
fn window(app: &mut Ui<MemorySource>, width: u16, height: u16) -> Vec<String> {
    screen(app, width, height)
        .lines()
        .filter_map(|line| {
            let start = line.find('║')? + '║'.len_utf8();
            let end = line.rfind('║')?;
            line.get(start..end).map(|row| row.trim_end().to_owned())
        })
        .collect()
}

#[test]
fn entry_from_the_header_opens_the_code_in_code_and_the_descriptor_in_hex() {
    let good = elf(DATA, CODE + 0x10);
    let bad = elf(DATA, DATA);
    for (image, mode, at, opens) in [
        (&good, ViewMode::Code, CODE_AT + 0x10, ViewMode::Code),
        (&good, ViewMode::Hex, DATA_AT, ViewMode::Hex),
        (&bad, ViewMode::Code, DATA_AT, ViewMode::Hex),
        (&bad, ViewMode::Hex, DATA_AT, ViewMode::Hex),
    ] {
        let mut app = ui(image);
        app.dispatch(Command::SetMode(mode));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(5));
        assert_eq!(app.editor.cursor().get(), at);
        assert_eq!(app.editor.mode(), opens);
        let shown = screen(&mut app, 80, 25);
        let reason = "the function descriptor of the entry point names data";
        assert_eq!(shown.contains(reason), mode != opens, "{shown}");
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), 0);
        assert_eq!(app.editor.mode(), mode);
    }
}

#[test]
fn header_windows_show_the_code_behind_a_function_descriptor() {
    let descriptor = images::descriptor(CODE + 0x10, false);
    let mut overlay = images::pe(DATA, &descriptor);
    overlay.extend([0; 32]);
    let plain = images::descriptor(0, false);
    for (image, without, rows) in [
        (
            elf(DATA, CODE + 0x10),
            elf(CODE, 0),
            [
                " Entry point                00000000`00402000",
                " Entry descriptor                    Yes",
                " Code entry point           00000000`00401010",
            ],
        ),
        (
            images::te(DATA, &descriptor),
            images::te(CODE, &plain),
            [
                " Entry point                         00002000",
                " Entry descriptor                         Yes",
                " Code entry point                    00001010",
            ],
        ),
    ] {
        for (width, height) in [(80, 25), (100, 35)] {
            let mut app = ui(&image);
            key(&mut app, KeyCode::F(8));
            let shown = window(&mut app, width, height);
            let entry = shown.iter().position(|row| row == rows[0]);
            assert_eq!(shown[entry.unwrap()..][..3], rows, "{shown:#?}");
            // Without a descriptor the header is two rows shorter, which
            // leaves space for the decoder.
            let mut app = ui(&without);
            key(&mut app, KeyCode::F(8));
            let plain = window(&mut app, width, height);
            assert!(
                plain.iter().any(|row| row.contains("Decoder")),
                "{plain:#?}"
            );
            let header = |rows: &[String]| {
                let own = rows.iter().filter(|row| !row.contains("Decoder"));
                own.count()
            };
            assert_eq!(header(&plain) + 2, header(&shown), "{plain:#?}");
            assert!(!plain.iter().any(|row| row.contains("escriptor")));
        }
    }
    let mut app = ui(&overlay);
    key(&mut app, KeyCode::F(8));
    let shown = screen(&mut app, 80, 25);
    let row = "║ Entry descriptor             Yes │ Code entry point       00001010 ║";
    assert!(
        shown.contains(row) && shown.contains("║ Decoder  "),
        "{shown}"
    );
    // An address that leads nowhere has no value.
    let mut app = ui(&elf(DATA, 0));
    key(&mut app, KeyCode::F(8));
    let shown = window(&mut app, 80, 25);
    let row = " Code entry point                    Unresolved";
    assert!(shown.iter().any(|shown| shown == row), "{shown:#?}");
}

/// #1455: the longest header window leaves the title and the message free.
#[test]
fn a_header_with_a_descriptor_leaves_the_title_and_the_message_visible() {
    for (height, decoder) in [(25, false), (26, false), (27, true)] {
        let mut app = ui(&elf(DATA, CODE + 0x10));
        key(&mut app, KeyCode::F(8));
        // SymTbl is gray in a file without symbols.
        key(&mut app, KeyCode::F(8));
        let shown = screen(&mut app, 80, height);
        let rows: Vec<_> = shown.lines().collect();
        assert!(
            rows[0].contains("fixture.bin") && rows[0].contains("hiewbie "),
            "{shown}"
        );
        assert!(
            rows[usize::from(height) - 2].contains("This file has no symbol table section"),
            "{shown}"
        );
        assert_eq!(shown.contains("Decoder"), decoder, "{shown}");
        for label in ["Entry descriptor", "Code entry point", "String table index"] {
            assert!(shown.contains(label), "{label}\n{shown}");
        }
    }
}
