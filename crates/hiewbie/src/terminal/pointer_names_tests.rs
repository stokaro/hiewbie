//! The names of pointer targets in OffTbl, and decorated C++ names (#188).

use super::code_names::named_dll;
use super::{pe_loader_fixture as fixture, *};

const DRAW: &str = "?Draw@Shape@gfx@@QEAAHPEBD_N@Z";
const COUNT: &str = "?count@Shape@gfx@@2HA";

/// The table with the cursor on its first pointer.
fn table(image: &[u8], first: u64) -> Ui<MemorySource> {
    let mut app = ui(image);
    app.dispatch(Command::Goto(FileOffset::new(first)));
    app.key(KeyEvent::new(KeyCode::F(9), KeyModifiers::SHIFT));
    app
}

fn row(app: &mut Ui<MemorySource>, width: u16, address: &str) -> String {
    let screen = screen(app, width, 25);
    let row = screen
        .lines()
        .find(|line| line.contains("║") && line.contains(address))
        .unwrap_or_else(|| panic!("{address}: {screen}"));
    let inside = row.split('║').nth(1).unwrap();
    inside.trim().to_owned()
}

#[test]
fn hdr_31_offset_table_names_exports_data_and_texts() {
    let names = ["Start", "Alpha", "Zeta", "Last", "gCounter", "NoFileBytes"];
    let mut image = named_dll(false, &[0xc3], names);
    image[0x480..0x48d].copy_from_slice(b"Hello, world\0");
    for (index, unit) in "Wide text\0".encode_utf16().enumerate() {
        fixture::word(&mut image, 0x490 + 2 * index, unit);
    }
    for (index, value) in [
        0x40_1080, // Start
        0x40_1090, // two names
        0x40_10a0, // an export without a name
        0x40_2000, // gCounter
        0x40_2080, // text
        0x40_2090, // wide text
        0x40_2f00, // an address without file bytes
        0, 0x40_2084, // the end of the text
        0x40_208b, // a single character
    ]
    .into_iter()
    .enumerate()
    {
        fixture::dword(&mut image, 0x440 + 4 * index, value);
    }
    let mut app = table(&image, 0x440);
    let padded = |row: &str, name: &str, kind: &str| format!("{row}  {name:<40} {kind:>6}");
    for (address, expected) in [
        ("00402040", padded(".00402040: 00401080", "Start", "export")),
        ("00402044", padded(".00402044: 00401090", "Alpha", "export")),
        ("00402048", padded(".00402048: 004010A0", "#3", "export")),
        (
            "0040204C",
            padded(".0040204C: 00402000", "gCounter", "export"),
        ),
        (
            "00402050",
            padded(".00402050: 00402080", "\"Hello, world\"", "text"),
        ),
        (
            "00402054",
            padded(".00402054: 00402090", "L\"Wide text\"", "text"),
        ),
        ("00402058", ".00402058: 00402F00".to_owned()),
        ("0040205C", ".0040205C: 00000000".to_owned()),
        (
            "00402060",
            padded(".00402060: 00402084", "\"o, world\"", "text"),
        ),
        ("00402064", ".00402064: 0040208B".to_owned()),
    ] {
        assert_eq!(row(&mut app, 80, address), expected);
    }
    // Names change nothing about the keys.
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.cursor(), FileOffset::new(0x280));
    assert_unchanged(&mut app, &image);
}

#[test]
fn hdr_31_a_name_of_the_user_comes_first_and_works_in_raw_files() {
    use hiewbie_core::annotations::TextAnnotation;

    let name = |app: &mut Ui<MemorySource>, at: u64, text: &str| {
        app.dispatch(Command::Goto(FileOffset::new(at)));
        let dialog = AnnotationDialog::Text(TextAnnotation::Name);
        app.dispatch(Command::OpenAnnotations(dialog));
        for character in text.chars() {
            key(app, KeyCode::Char(character));
        }
        key(app, KeyCode::Enter);
    };
    let names = ["Start", "Alpha", "Zeta", "Last", "gCounter", "NoFileBytes"];
    let mut image = named_dll(true, &[0xc3], names);
    image[0x440..0x448].copy_from_slice(&0x1_4000_1080_u64.to_le_bytes());
    let mut app = ui(&image);
    name(&mut app, 0x280, "Mine");
    app.dispatch(Command::Goto(FileOffset::new(0x440)));
    app.key(KeyEvent::new(KeyCode::F(9), KeyModifiers::SHIFT));
    assert_eq!(
        row(&mut app, 100, "40002040"),
        format!(
            ".00000001`40002040: 00000001`40001080  {:<42}   name",
            "Mine"
        )
    );

    // The table of a raw file keeps the size of HIEW 8.63 without names.
    let mut raw = vec![0; 0x100];
    raw[0x20] = 0x40;
    let mut app = table(&raw, 0x20);
    let before = screen(&mut app, 80, 25);
    assert_eq!(before.lines().nth(3).unwrap().chars().nth(19), Some('╔'));
    key(&mut app, KeyCode::Esc);
    name(&mut app, 0x40, "table");
    app.dispatch(Command::Goto(FileOffset::new(0x20)));
    app.key(KeyEvent::new(KeyCode::F(9), KeyModifiers::SHIFT));
    assert_eq!(
        row(&mut app, 80, "00000020"),
        format!("00000020: 00000040  {:<40}   name", "table")
    );
}

#[test]
fn hdr_31_import_slots_show_the_stored_import() {
    for bits in [32, 64] {
        let image = fixture::image(bits, false);
        let mut app = table(&image, fixture::IAT as u64);
        let shown = screen(&mut app, 100, 25);
        let row = |name: &str| shown.lines().find(|line| line.contains(name)).unwrap();
        assert!(row("probe.dll!named_symbol").contains("import"), "{shown}");
        assert!(row("probe.dll!#17").contains("import"), "{shown}");
        assert_unchanged(&mut app, &image);

        // A pointer to the slot is not the import itself.
        let mut image = image;
        let slot = fixture::BASE + u64::from(fixture::rva(fixture::IAT));
        let at = 0x3c0;
        let bytes = slot.to_le_bytes();
        image[at..at + usize::from(bits) / 8].copy_from_slice(&bytes[..usize::from(bits) / 8]);
        let mut app = table(&image, at as u64);
        let shown = screen(&mut app, 100, 25);
        let row = shown.lines().find(|line| line.contains("named_symbol"));
        assert!(row.unwrap().contains("slot"), "{shown}");
    }
}

#[test]
fn hdr_30_export_list_switches_between_stored_and_undecorated_names() {
    let names = [DRAW, "?broken@@", "Zeta", "Last", COUNT, "NoFileBytes"];
    let image = named_dll(true, &[0xc3], names);
    let mut app = ui(&image);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(9));
    let stored = screen(&mut app, 80, 25);
    assert!(stored.contains(DRAW) && stored.contains(COUNT), "{stored}");
    assert!(stored.contains("5Undec"), "{stored}");

    // The information has both texts in either state.
    let info = row_info(&mut app);
    assert!(info.contains(&format!("Name     {DRAW}")), "{info}");
    assert!(
        info.contains("C++      public: int __cdecl gfx::Shape::Draw(char const *,bool)"),
        "{info}"
    );

    key(&mut app, KeyCode::F(5));
    let read = screen(&mut app, 80, 25);
    assert!(
        read.contains(" gfx::Shape::Draw(char const *,bool)"),
        "{read}"
    );
    assert!(read.contains(" gfx::Shape::count "), "{read}");
    // A name that cannot be read stays as stored.
    assert!(read.contains(" ?broken@@ "), "{read}");
    assert!(!read.contains(DRAW));

    // The mask finds the text on the screen and the stored name.
    for mask in ["gfx::*(*bool)", "?Draw@*"] {
        key(&mut app, KeyCode::F(9));
        app.paste(mask);
        key(&mut app, KeyCode::Enter);
        let shown = screen(&mut app, 80, 25);
        assert!(shown.contains(" gfx::Shape::Draw("), "{shown}");
        assert!(!shown.contains("gfx::Shape::count"), "{shown}");
    }
    // The choice stays for the next list, and the name stays the same.
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.cursor(), FileOffset::new(0x280));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(9));
    assert_eq!(screen(&mut app, 80, 25).matches("gfx::Shape::").count(), 2);
    key(&mut app, KeyCode::F(5));
    assert!(screen(&mut app, 80, 25).contains(DRAW));
    assert_unchanged(&mut app, &image);
}

#[test]
fn hdr_31_wide_characters_keep_the_kind_at_the_right_edge() {
    use crate::terminal::cursor_offsets::fitted;

    for (text, cells, expected) in [
        ("name", 6, "name  "),
        ("name", 4, "name"),
        ("names", 4, "nam→"),
        ("日本語", 6, "日本語"),
        ("日本語", 5, "日本→"),
        ("日本語", 4, "日→ "),
        ("日本語", 1, "→"),
        ("日本語", 0, ""),
        ("", 2, "  "),
    ] {
        assert_eq!(fitted(text, cells), expected, "{text} {cells}");
    }
}
