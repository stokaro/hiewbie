//! Names with bytes that a terminal must not get. Every format, list and
//! prompt has the same text for them (#1255).

use super::code_names::named_dll;
use super::structures::corpus::macho;
use super::structures::ne;
use super::symbols::fixtures;
use super::*;
use crate::terminal::linear_fixture as linear;
use hiewbie_core::annotations::TextAnnotation;

/// A control byte, a byte that is not UTF-8, Escape and a backslash.
const BYTES: &[u8; 5] = b"\x01\x80\x1b\\c";
const TEXT: &str = r"\x01\x80\x1B\\c";

/// The image with `BYTES` in place of the first bytes of a name, and the text
/// of the whole name.
fn renamed(mut image: Vec<u8>, name: &str) -> (Vec<u8>, String) {
    let places: Vec<usize> = image
        .windows(name.len())
        .enumerate()
        .filter(|(_, bytes)| *bytes == name.as_bytes())
        .map(|(at, _)| at)
        .collect();
    assert!(!places.is_empty(), "{name}");
    for at in places {
        image[at..at + BYTES.len()].copy_from_slice(BYTES);
    }
    (image, format!("{TEXT}{}", &name[BYTES.len()..]))
}

fn goto(app: &mut Ui<MemorySource>, input: &str) -> u64 {
    app.dispatch(Command::Goto(FileOffset::new(0)));
    key(app, KeyCode::F(5));
    app.paste(input);
    key(app, KeyCode::Enter);
    assert!(app.dialog.is_none(), "{}", screen(app, 100, 25));
    app.editor.cursor().get()
}

#[test]
fn every_format_shows_the_bytes_of_a_name_and_goto_finds_it() {
    let names = ["First", "Alpha", "Zeta", "Last", "gCounter", "NoFileBytes"];
    for (label, image, name, target) in [
        ("PE", named_dll(false, &[0xc3], names), "gCounter", 0x400),
        ("ELF", fixtures::sectionless_elf64(), "entry_symbol", 0x310),
        (
            "Mach-O",
            macho::object(0x0100_0007, false, &[]),
            "_target",
            macho::DATA as u64,
        ),
        (
            "NE",
            ne::with_named_exports(),
            "Aardvrk",
            ne::CODE as u64 + 0x10,
        ),
        (
            "LE",
            linear::with_tables(false),
            "Extra",
            linear::ENTRY as u64,
        ),
        (
            "LX",
            linear::with_tables(true),
            "Extra",
            linear::ENTRY as u64,
        ),
    ] {
        assert_eq!(goto(&mut ui(&image), name), target, "{label}");
        let (image, text) = renamed(image, name);
        let mut app = ui(&image);
        assert_eq!(goto(&mut app, &text), target, "{label}");
        assert_unchanged(&mut app, &image);
    }
}

#[test]
fn the_export_list_its_mask_and_info_use_the_text_of_the_name() {
    let names = ["First", "Alpha", "Zeta", "Last", "gCounter", "NoFileBytes"];
    let (image, text) = renamed(named_dll(true, &[0xc3], names), "gCounter");
    let mut app = ui(&image);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(9));
    let list = screen(&mut app, 80, 25);
    assert!(list.contains(&text) && list.contains("Alpha"), "{list}");
    assert!(!list.contains('\x1b') && !list.contains('\u{fffd}'));
    for mask in [r"\x01*", r"*\\c*", &text] {
        key(&mut app, KeyCode::F(9));
        app.paste(mask);
        key(&mut app, KeyCode::Enter);
        let list = screen(&mut app, 80, 25);
        assert!(list.contains(&text) && !list.contains("Alpha"), "{list}");
    }
    let info = row_info(&mut app);
    assert!(info.contains(&format!("Name     {text}")), "{info}");
    assert_unchanged(&mut app, &image);
}

#[test]
fn goto_finds_every_name_of_an_address_and_names_of_the_user_first() {
    // Alpha and Zeta are two names of one function. Add is also a number.
    let names = ["Add", "Alpha", "Zeta", "Last", "gCounter", "NoFileBytes"];
    let mut app = ui(&named_dll(false, &[0xc3], names));
    assert_eq!(goto(&mut app, "Alpha"), 0x290);
    assert_eq!(goto(&mut app, "Zeta"), 0x290);
    assert_eq!(goto(&mut app, " Zeta "), 0x290);
    assert_eq!(goto(&mut app, "\"Add\""), 0x280);
    app.dispatch(Command::Goto(FileOffset::new(0x410)));
    app.dispatch(Command::OpenAnnotations(AnnotationDialog::Text(
        TextAnnotation::Name,
    )));
    type_text(&mut app, "Zeta");
    key(&mut app, KeyCode::Enter);
    assert_eq!(goto(&mut app, "Zeta"), 0x410);
    assert_eq!(goto(&mut app, "Alpha"), 0x290);

    // A number stays a number.
    assert_eq!(goto(&mut app, "2A0"), 0x2a0);
    for (input, error) in [
        ("alpha!", "The file has no such name"),
        ("\"Nothing\"", "The file has no such name"),
        ("\"\"", "The file has no such name"),
        // The address has no bytes in the file.
        ("\"NoFileBytes\"", "The file has no such name"),
    ] {
        key(&mut app, KeyCode::F(5));
        app.paste(input);
        key(&mut app, KeyCode::Enter);
        let shown = screen(&mut app, 120, 25);
        assert!(shown.contains(error), "{input}\n{shown}");
        assert_eq!(app.editor.cursor().get(), 0x2a0);
        key(&mut app, KeyCode::Esc);
    }
}

#[test]
fn goto_by_name_starts_decode_at_the_named_instruction() {
    // The zero byte before the name is the opcode of a longer instruction.
    let mut code = vec![0; 0x200];
    code[0x101..0x106].copy_from_slice(&[0xb8, 0x2a, 0, 0, 0]);
    for mode in [ViewMode::Code, ViewMode::Hex] {
        let mut app = ui(&code);
        app.editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
            .unwrap();
        app.dispatch(Command::SetMode(mode));
        app.dispatch(Command::Goto(FileOffset::new(0x101)));
        app.dispatch(Command::OpenAnnotations(AnnotationDialog::Text(
            TextAnnotation::Name,
        )));
        type_text(&mut app, "Start");
        key(&mut app, KeyCode::Enter);
        app.dispatch(Command::Goto(FileOffset::new(0)));
        screen(&mut app, 80, 25);
        assert_eq!(goto(&mut app, "\"Start\""), 0x101);
        let shown = screen(&mut app, 80, 25);
        let top = shown.lines().nth(1).unwrap();
        if mode == ViewMode::Code {
            assert!(top.contains("Start:") && top.contains("mov"), "{shown}");
            // An address stays in the middle, as in HIEW.
            assert_eq!(goto(&mut app, "101"), 0x101);
            assert!(!screen(&mut app, 80, 25).contains("Start:"));
        } else {
            assert!(!top.contains("Start"), "{shown}");
        }
    }
}

#[test]
fn goto_takes_a_whole_name_typed_and_pasted() {
    let long = format!("_ZNK10__cxxabiv117__class_type_info{}", "x".repeat(71));
    let names = [
        "_OBJC_CLASS_$_Foo",
        "??$make@H@@YAHH@Z",
        "$LN3",
        "Zażółć",
        &long,
        "NoFileBytes",
    ];
    let image = named_dll(false, &[0xc3; 16], names);
    let mut app = ui(&image);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    let _ = screen(&mut app, 100, 25);
    for name in &names[..5] {
        for input in [(*name).to_owned(), format!("\"{name}\"")] {
            let pasted = goto(&mut app, &input);
            app.dispatch(Command::Goto(FileOffset::new(0)));
            key(&mut app, KeyCode::F(5));
            type_text(&mut app, &input);
            let Some(Dialog::Input(prompt)) = &app.dialog else {
                panic!("Goto prompt expected")
            };
            // A `$` before any other character is the last result.
            if input == "$LN3" {
                assert_eq!(prompt.input.text(), "0000000000000000hLN3");
                key(&mut app, KeyCode::Esc);
                continue;
            }
            assert_eq!(prompt.input.text(), input);
            key(&mut app, KeyCode::Enter);
            assert!(app.dialog.is_none(), "{}", screen(&mut app, 100, 25));
            assert_eq!(app.editor.cursor().get(), pasted, "{input}");
            assert_ne!(pasted, 0, "{input}");
        }
    }
    // Control characters stay out of the field, and its limit is that of a name.
    for (input, message) in [
        ("La\u{1b}st".to_owned(), "Paste contains control characters"),
        ("x".repeat(GOTO_LIMIT + 1), "Paste exceeds the field limit"),
    ] {
        key(&mut app, KeyCode::F(5));
        app.paste(&input);
        assert!(screen(&mut app, 100, 25).contains(message), "{message}");
        key(&mut app, KeyCode::Esc);
    }
}
