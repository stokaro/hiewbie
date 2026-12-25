//! Names, comments and keys in Decode, after captures of HIEW 8.63.

use hiewbie_core::annotations::TextAnnotation;

use super::super::render::dos_style;
use super::*;

const LONG: &str = "aVeryLongExportedFunctionNameThatNeedsMoreThanFortyColumns";

/// A DLL with `.text` at 1000h (file 200h) and `.data` at 2000h (file 400h).
/// The exports name four functions, a word and an address without file bytes.
fn dll(wide: bool, code: &[u8]) -> Vec<u8> {
    let names = [
        "ExportedFunc",
        "Alpha",
        "Zeta",
        LONG,
        "gCounter",
        "NoFileBytes",
    ];
    named_dll(wide, code, names)
}

/// The same DLL with other export names in the same order.
pub(super) fn named_dll(wide: bool, code: &[u8], names: [&str; 6]) -> Vec<u8> {
    let base: u64 = if wide { 0x1_4000_0000 } else { 0x40_0000 };
    let mut image = vec![0; 0x800];
    let put = |image: &mut Vec<u8>, at: usize, bytes: &[u8]| {
        image[at..at + bytes.len()].copy_from_slice(bytes);
    };
    let word = |value: u32| value.to_le_bytes();
    let optional = 0x98;
    let directories = optional + if wide { 112 } else { 96 };
    let sections = directories + 128;
    put(&mut image, 0, b"MZ");
    put(&mut image, 0x3c, &word(0x80));
    put(&mut image, 0x80, b"PE\0\0");
    put(
        &mut image,
        0x84,
        &(if wide { 0x8664u16 } else { 0x14c }).to_le_bytes(),
    );
    put(&mut image, 0x86, &2u16.to_le_bytes());
    let size = (sections - optional) as u16;
    put(&mut image, 0x94, &size.to_le_bytes());
    let flags = if wide { 0x2022u16 } else { 0x2102 };
    put(&mut image, 0x96, &flags.to_le_bytes());
    let magic = if wide { 0x20bu16 } else { 0x10b };
    put(&mut image, optional, &magic.to_le_bytes());
    put(&mut image, optional + 16, &word(0x1000));
    if wide {
        put(&mut image, optional + 24, &base.to_le_bytes());
    } else {
        put(&mut image, optional + 28, &word(base as u32));
    }
    for (field, value) in [
        (32, 0x1000),
        (36, 0x200),
        (40, 6),
        (48, 6),
        (56, 0x4000),
        (60, 0x200),
    ] {
        put(&mut image, optional + field, &word(value));
    }
    put(&mut image, optional + 68, &3u16.to_le_bytes());
    put(&mut image, directories - 4, &word(16));
    for (index, (name, rva, raw, virtual_size, raw_size, flags)) in [
        (b".text\0", 0x1000, 0x200, 0x200, 0x200, 0x6000_0020),
        (b".data\0", 0x2000, 0x400, 0x1000, 0x400, 0xc000_0040),
    ]
    .into_iter()
    .enumerate()
    {
        let at = sections + 40 * index;
        put(&mut image, at, name);
        for (field, value) in [(8, virtual_size), (12, rva), (16, raw_size), (20, raw)] {
            put(&mut image, at + field, &word(value));
        }
        put(&mut image, at + 36, &word(flags));
    }
    image[0x200..0x400].fill(0xcc);
    put(&mut image, 0x200, code);
    for function in [0x280, 0x290, 0x2a0, 0x2b0] {
        put(&mut image, function, &[0x33, 0xc0, 0xc3]);
    }
    // The slot at 2010h holds the address of the first function.
    put(&mut image, 0x410, &(base + 0x1080).to_le_bytes());

    // Export directory at 2100h. Ordinals start at 1.
    let functions = [0x1080, 0x1090, 0x10a0, 0x10a0, 0x10b0, 0x2000, 0x2f00];
    let ordinals: [u16; 6] = [0, 1, 1, 4, 5, 6];
    let mut names: Vec<(&str, u16)> = names.into_iter().zip(ordinals).collect();
    names.sort_unstable();
    let rva = |at: usize| (at - 0x400 + 0x2000) as u32;
    let (table, name_table, ordinals, mut text) = (0x530, 0x560, 0x580, 0x5a0);
    for (index, function) in functions.into_iter().enumerate() {
        put(&mut image, table + 4 * index, &word(function));
    }
    for (index, (name, ordinal)) in names.iter().copied().enumerate() {
        put(&mut image, name_table + 4 * index, &word(rva(text)));
        put(&mut image, ordinals + 2 * index, &ordinal.to_le_bytes());
        put(&mut image, text, name.as_bytes());
        text += name.len() + 1;
    }
    put(&mut image, text, b"names.dll\0");
    for (field, value) in [
        (12, rva(text)),
        (16, 1),
        (20, functions.len() as u32),
        (24, names.len() as u32),
        (28, rva(table)),
        (32, rva(name_table)),
        (36, rva(ordinals)),
    ] {
        put(&mut image, 0x500 + field, &word(value));
    }
    put(&mut image, directories, &word(0x2100));
    put(&mut image, directories + 4, &word(0x200));
    image
}

/// `call` or `jmp` from the code offset `at` to the code offset `target`.
fn near(opcode: u8, at: i32, target: i32) -> [u8; 5] {
    let [a, b, c, d] = (target - at - 5).to_le_bytes();
    [opcode, a, b, c, d]
}

fn code32() -> Vec<u8> {
    let mut code = Vec::new();
    for target in [0x80, 0x90, 0xa0, 0xb0] {
        code.extend(near(0xe8, code.len() as i32, target));
    }
    code.extend([0xeb, 0x6a]); // jmps 401080h
    code.extend([0xa1, 0x00, 0x20, 0x40, 0x00]); // mov eax,[402000h]
    code.extend([0x68, 0x08, 0x20, 0x40, 0x00]); // push 402008h
    // mov d,[402000h],402008h
    code.extend([0xc7, 0x05, 0x00, 0x20, 0x40, 0x00, 0x08, 0x20, 0x40, 0x00]);
    code.extend([0xff, 0x15, 0x10, 0x20, 0x40, 0x00]); // call d,[402010h]
    code.extend(near(0xe8, code.len() as i32, 0x1f00));
    code.push(0xc3);
    code
}

fn decode(image: &[u8], offset: u64) -> Ui<MemorySource> {
    let mut app = ui(image);
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.dispatch(Command::Goto(FileOffset::new(offset)));
    app
}

fn code64() -> Vec<u8> {
    let mut code = near(0xe8, 0, 0x80).to_vec();
    code.extend([0x48, 0x8b, 0x05, 0xf4, 0x0f, 0x00, 0x00]); // mov rax,[rip+0ff4h]
    code.extend(near(0xe8, code.len() as i32, 0x1f00));
    // mov rcx,140002008h
    code.extend([0x48, 0xb9, 0x08, 0x20, 0x00, 0x40, 0x01, 0x00, 0x00, 0x00]);
    code
}

fn rows(app: &mut Ui<MemorySource>, width: u16, height: u16) -> Vec<String> {
    screen(app, width, height)
        .lines()
        .map(|line| line.trim_end().chars().skip(1).collect())
        .collect()
}

/// Everything after the opcode column of a row with 32-bit addresses.
fn text(row: &str) -> String {
    row.chars().skip(41).collect()
}

fn note(app: &mut Ui<MemorySource>, offset: u64, kind: TextAnnotation, value: &str) {
    app.dispatch(Command::Goto(FileOffset::new(offset)));
    app.dispatch(Command::OpenAnnotations(AnnotationDialog::Text(kind)));
    type_text(app, value);
    key(app, KeyCode::Enter);
}

#[test]
fn exports_name_their_rows_and_near_branches() {
    let mut app = decode(&dll(false, &code32()), 0x200);
    let shown = rows(&mut app, 100, 35);
    // Of two names the first one in lexical order counts, and of two ordinals
    // the first (DEC-17); HIEW 8.63 shows the last name. A short branch and an address without file bytes keep their
    // numbers. HIEW 8.63 also keeps the number of exported data, and 8.66
    // names it.
    for (y, expected) in [
        (1, " call         ExportedFunc --↓1"),
        (2, " call         Alpha --↓2"),
        (3, " call         #3 --↓3"),
        (5, " jmps        .000401080 --↓1"),
        (6, " mov          eax,[gCounter] --↓5"),
        (10, " call         000402F00 --X"),
    ] {
        assert_eq!(text(&shown[y]), expected);
    }
    // A long name leaves room for the key; the columns stay.
    let long = text(&shown[4]);
    assert_eq!(long, format!(" call         {}… --↓4", &LONG[..38]));
    assert_eq!(
        shown[17],
        "ExportedFunc:                            1xor          eax,eax"
    );
    assert_eq!(
        shown[20],
        "Alpha:     33C0                          2xor          eax,eax"
    );
    assert_eq!(
        shown[26],
        "aVeryLongExportedFunctionNameThatNeedsMo→4xor          eax,eax"
    );
    // At 80 columns the opcode column is four bytes narrower in every row.
    let narrow = rows(&mut app, 80, 25);
    let text_at_80 = |row: &str| row.chars().skip(33).collect::<String>();
    assert_eq!(text_at_80(&narrow[1]), " call         ExportedFunc --↓1");
    assert_eq!(
        text_at_80(&narrow[4]),
        format!(" call         {}… --↓4", &LONG[..26])
    );

    // The name is yellow. The colon and the rest keep their colors.
    let frame = screen_cells(&mut app, 100, 35);
    let yellow = dos_style(0x1e);
    for (x, y, named) in [
        (1, 17, true),
        (12, 17, true),
        (13, 17, false),
        (56, 1, true),
    ] {
        let cell = &frame[(x, y)];
        assert_eq!(
            (Some(cell.fg), Some(cell.bg)) == (yellow.fg, yellow.bg),
            named,
            "cell {x},{y}"
        );
    }

    // The cursor row keeps its bytes and cuts the name.
    app.dispatch(Command::Goto(FileOffset::new(0x2b0)));
    let shown = rows(&mut app, 100, 35);
    assert!(
        shown.contains(&"aVeryLong→ 33C0                          4xor          eax,eax".into()),
        "{shown:#?}"
    );
    // A word in the data section names its row.
    app.dispatch(Command::Goto(FileOffset::new(0x400)));
    let shown = rows(&mut app, 100, 35);
    assert!(shown[1].starts_with("gCounter:  0000 "), "{}", shown[1]);
}

#[test]
fn edit_and_file_offsets_name_short_branches_and_cut_names_to_24_cells() {
    let mut app = decode(&dll(false, &code32()), 0x200);
    alt(&mut app, KeyCode::F(1));
    let shown = rows(&mut app, 100, 35);
    assert_eq!(text(&shown[1]), " call         ExportedFunc --↓1");
    assert_eq!(
        text(&shown[4]),
        format!(" call         {}… --↓4", &LONG[..38])
    );
    assert_eq!(text(&shown[5]), " jmps         ExportedFunc --↓1");
    alt(&mut app, KeyCode::F(1));

    key(&mut app, KeyCode::F(3));
    let shown = rows(&mut app, 100, 35);
    assert_eq!(text(&shown[1]), " call         ExportedFunc");
    assert_eq!(text(&shown[4]), format!(" call         {}→", &LONG[..23]));
    assert_eq!(text(&shown[5]), " jmps         ExportedFunc");
    assert_eq!(text(&shown[7]), " push         000402008 ;' @ ◘'");
    assert_eq!(
        shown[17],
        "ExportedF→ 33C0                           xor          eax,eax"
    );
    // The arrow of a cut operand has the color of the text around it.
    let frame = screen_cells(&mut app, 100, 35);
    assert_eq!(frame[(79, 4)].symbol(), "→");
    assert_eq!(frame[(79, 4)].fg, frame[(43, 4)].fg);
    assert_ne!(frame[(78, 4)].fg, frame[(79, 4)].fg);
}

#[test]
fn names_of_the_user_come_first_and_also_name_data_operands() {
    let mut app = decode(&dll(false, &code32()), 0x200);
    note(&mut app, 0x280, TextAnnotation::Name, "Mine");
    note(&mut app, 0x400, TextAnnotation::Name, "Total");
    note(
        &mut app,
        0x408,
        TextAnnotation::Name,
        "DataNameLongerThanTwentyFourCharacters",
    );
    app.dispatch(Command::Goto(FileOffset::new(0x200)));
    let shown = rows(&mut app, 120, 35);
    for (y, expected) in [
        (1, " call         Mine --↓1"),
        (5, " jmps         Mine --↓1"),
        (6, " mov          eax,[Total] --↓5"),
        (7, " push         DataNameLongerThanTwent→ --↓6"),
        (
            8,
            " mov          d,[Total],DataNameLongerThanTwent→ --↓5 --↓6",
        ),
    ] {
        assert_eq!(text(&shown[y]), expected);
    }
    // The address column shows the name, so the bottom row stays code.
    app.dispatch(Command::Goto(FileOffset::new(0x280)));
    let shown = rows(&mut app, 100, 35);
    assert!(shown.iter().any(|row| row.starts_with("Mine:      33C0")));
    assert!(shown[33].starts_with(".0040"), "{}", shown[33]);

    // Alt+F11 returns the numbers.
    app.dispatch(Command::Goto(FileOffset::new(0x200)));
    alt(&mut app, KeyCode::F(11));
    let shown = rows(&mut app, 100, 35);
    assert_eq!(text(&shown[1]), " call        .000401080 --↓1");
    assert_eq!(text(&shown[6]), " mov          eax,[000402000] --↓5");
    assert!(shown.iter().any(|row| row.starts_with(".00401080: 33C0")));
}

#[test]
fn an_edited_export_table_changes_the_names() {
    let image = dll(false, &code32());
    let at = image
        .windows(13)
        .position(|bytes| bytes == b"ExportedFunc\0")
        .unwrap() as u64;
    let mut app = decode(&image, 0x200);
    assert_eq!(
        text(&rows(&mut app, 100, 35)[1]),
        " call         ExportedFunc --↓1"
    );
    app.dispatch(Command::Goto(FileOffset::new(at)));
    key(&mut app, KeyCode::F(3));
    for digit in "41".chars() {
        key(&mut app, KeyCode::Char(digit));
    }
    app.dispatch(Command::Goto(FileOffset::new(0x200)));
    assert_eq!(
        text(&rows(&mut app, 100, 35)[1]),
        " call         AxportedFunc"
    );
    key(&mut app, KeyCode::Esc);
    app.dispatch(Command::Goto(FileOffset::new(0x200)));
    assert_eq!(
        text(&rows(&mut app, 100, 35)[1]),
        " call         ExportedFunc --↓1"
    );
}

#[test]
fn immediates_and_slots_share_the_keys_of_their_addresses() {
    let mut app = decode(&dll(false, &code32()), 0x200);
    let shown = rows(&mut app, 100, 35);
    for (y, expected) in [
        (7, " push         000402008 --↓6"),
        (8, " mov          d,[gCounter],000402008 --↓5 --↓6"),
        // The slot holds the address of the first function and has a key too.
        (9, " call         d,[000402010] --↓1 --↓7*"),
    ] {
        assert_eq!(text(&shown[y]), expected);
    }
    key(&mut app, KeyCode::Char('6'));
    assert_eq!(app.editor.cursor().get(), 0x408);
    app.dispatch(Command::Goto(FileOffset::new(0x200)));
    app.dispatch(Command::SetMode(ViewMode::Code));
    rows(&mut app, 100, 35);
    key(&mut app, KeyCode::Char('1'));
    assert_eq!(app.editor.cursor().get(), 0x280);

    // The order of the rows does not matter. The key of a slot without a
    // destination has its own mark and opens the slot.
    let mut code = vec![0xff, 0x15, 0x10, 0x20, 0x40, 0x00];
    code.extend(near(0xe8, code.len() as i32, 0x80));
    code.extend([0xff, 0x15, 0x20, 0x20, 0x40, 0x00].repeat(2));
    let mut slots = decode(&dll(false, &code), 0x200);
    let shown = rows(&mut slots, 100, 35);
    for (y, expected) in [
        (1, " call         d,[000402010] --↓1 --↓4*"),
        (2, " call         ExportedFunc --↓1"),
        (3, " call         d,[000402020] --↓2*"),
        (4, " call         d,[000402020] --↓3*"),
    ] {
        assert_eq!(text(&shown[y]), expected);
    }

    // Naked shows the characters of an immediate in place of its key.
    app.dispatch(Command::Goto(FileOffset::new(0x200)));
    alt(&mut app, KeyCode::F(11));
    let shown = rows(&mut app, 100, 35);
    assert_eq!(text(&shown[7]), " push         000402008 ;' @ ◘'");
    assert_eq!(
        text(&shown[8]),
        " mov          d,[000402000],000402008 ;' @ ◘' --↓5"
    );
}

#[test]
fn wide_images_follow_the_same_rules() {
    let mut app = decode(&dll(true, &code64()), 0x200);
    let shown = rows(&mut app, 100, 35);
    let text = |row: &str| row.chars().skip(50).collect::<String>();
    for (y, expected) in [
        (1, " call         ExportedFunc --↓1"),
        (2, " mov          rax,[gCounter] --↓2"),
        (3, " call         00000001`40002F00 --X"),
        (4, " mov          rcx,00000001`40002008 --↓3"),
    ] {
        assert_eq!(text(&shown[y]), expected);
    }
    assert!(
        shown
            .iter()
            .any(|row| row.starts_with("ExportedFunc:       33C0  ")),
        "{shown:#?}"
    );
}

#[test]
fn a_comment_ends_its_row_as_in_hiew() {
    let long = "C".repeat(90);
    let mut app = decode(&dll(false, &code32()), 0x200);
    for (offset, value) in [
        (0x200, "CallNote"),
        (0x21b, "PushNote"),
        (0x235, "RetNote"),
        // A later byte of the instruction.
        (0x213, "Inside"),
        (0x206, &long),
    ] {
        note(&mut app, offset, TextAnnotation::Comment, value);
    }
    app.dispatch(Command::Goto(FileOffset::new(0x200)));
    let shown = rows(&mut app, 100, 35);
    assert_eq!(text(&shown[1]), " call         ExportedFunc --↓1 ;CallNote");
    assert_eq!(text(&shown[7]), " push         000402008 --↓6 ;PushNote");
    // The comment takes the place of the separator after a return.
    assert_eq!(text(&shown[11]), " retn ;RetNote");
    // The edge of the screen cuts a long one, and the last row stays code.
    assert_eq!(
        text(&shown[2]),
        format!(" call         Alpha --↓2 ;{}", &long[..32])
    );
    assert!(shown[33].starts_with(".0040"), "{}", shown[33]);
    let frame = screen_cells(&mut app, 100, 35);
    let start = shown[1].chars().position(|cell| cell == ';').unwrap() as u16 + 1;
    assert_eq!(
        (frame[(start, 1)].fg, frame[(start + 8, 1)].fg),
        (frame[(43, 1)].fg, frame[(43, 1)].fg)
    );
    let shown = rows(&mut app, 200, 35);
    assert!(shown[4].ends_with(" --↓4 ;Inside"), "{}", shown[4]);

    // Edit shows it after the comment with the characters, Naked not at all.
    key(&mut app, KeyCode::F(3));
    let shown = rows(&mut app, 100, 35);
    assert_eq!(text(&shown[1]), " call         ExportedFunc ;CallNote");
    assert_eq!(text(&shown[7]), " push         000402008 ;' @ ◘' ;PushNote");
    key(&mut app, KeyCode::Esc);
    alt(&mut app, KeyCode::F(11));
    let shown = rows(&mut app, 100, 35);
    assert!(!shown.iter().any(|row| row.contains("Note")), "{shown:#?}");
}

#[test]
fn hex_prints_the_export_at_the_cursor_over_the_rows() {
    for (wide, column) in [(false, 11), (true, 20)] {
        let mut app = ui(&dll(wide, &[]));
        app.dispatch(Command::Goto(FileOffset::new(0x2b0)));
        let shown = |app: &mut Ui<MemorySource>, name: &str| {
            rows(app, 100, 35).iter().any(|row| {
                let hint: String = row.chars().skip(column).collect();
                hint.starts_with(name)
            })
        };
        assert!(shown(&mut app, LONG));
        // Another byte has no hint.
        key(&mut app, KeyCode::Right);
        assert!(!shown(&mut app, LONG));
        key(&mut app, KeyCode::Left);
        // It stays in edit, before and after a change.
        key(&mut app, KeyCode::F(3));
        assert!(shown(&mut app, LONG));
        key(&mut app, KeyCode::Char('9'));
        assert!(shown(&mut app, LONG));
        key(&mut app, KeyCode::Esc);
        // A name of the user comes first.
        app.dispatch(Command::Goto(FileOffset::new(0x400)));
        assert!(shown(&mut app, "gCounter"));
        note(&mut app, 0x400, TextAnnotation::Name, "Mine");
        assert!(shown(&mut app, "Mine"));
    }
}

#[test]
fn header_jumps_put_a_visible_target_on_the_first_decode_row() {
    for wide in [false, true] {
        let mut app = decode(&dll(wide, &code32()), 0x1e0);
        rows(&mut app, 100, 35);
        app.dispatch(Command::Goto(FileOffset::new(0x200)));
        rows(&mut app, 100, 35);
        assert_eq!(app.top, 0x1e0);
        app.dispatch(Command::Goto(FileOffset::new(0x1f0)));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(5));
        assert_eq!((app.top, app.editor.cursor().get()), (0x200, 0x200));
        let shown = rows(&mut app, 100, 35);
        assert!(shown[1].contains(" call "), "{}", shown[1]);
        assert!(shown[33].starts_with('.'), "{}", shown[33]);

        // Enter in the section list does the same.
        app.dispatch(Command::Goto(FileOffset::new(0x1f0)));
        rows(&mut app, 100, 35);
        app.dispatch(Command::Goto(FileOffset::new(0x210)));
        for code in [KeyCode::F(8), KeyCode::F(6), KeyCode::Enter] {
            key(&mut app, code);
        }
        assert_eq!((app.top, app.editor.cursor().get()), (0x200, 0x200));
        let shown = rows(&mut app, 100, 35);
        assert!(shown[33].starts_with('.'), "{}", shown[33]);
    }
}
