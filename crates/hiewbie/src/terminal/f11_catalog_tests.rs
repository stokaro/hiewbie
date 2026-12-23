//! F11 in HIEW 8.63's window with hiewbie's rows (F11-01, F11-02) and
//! HIEW's keys over it (F11-03 to F11-05). The positions and attributes are
//! the ones measured in HIEW 8.63 at 80x25 and 100x35; see
//! `docs/evidence/extension-discovery.md`.

use super::*;
use ratatui::buffer::Buffer;

const PALETTE: [Color; 16] = [
    Color::Black,
    Color::Blue,
    Color::Green,
    Color::Cyan,
    Color::Red,
    Color::Magenta,
    Color::Yellow,
    Color::Gray,
    Color::DarkGray,
    Color::LightBlue,
    Color::LightGreen,
    Color::LightCyan,
    Color::LightRed,
    Color::LightMagenta,
    Color::LightYellow,
    Color::White,
];

/// The console attribute of a cell, as HIEW's screen buffer stores it.
fn attribute(frame: &Buffer, x: u16, y: u16) -> u8 {
    let cell = &frame[(x, y)];
    let index = |color: Color| {
        PALETTE
            .iter()
            .position(|known| *known == color)
            .unwrap_or_else(|| panic!("{color:?} at {x},{y}")) as u8
    };
    index(cell.bg) << 4 | index(cell.fg)
}

fn text(frame: &Buffer, y: u16, from: u16, to: u16) -> String {
    (from..to).map(|x| frame[(x, y)].symbol()).collect()
}

fn catalog() -> Ui<MemorySource> {
    let mut app = ui(&b"0123456789ABCDEF".repeat(8));
    app.extension_directory = Some(PathBuf::from("/opt/hiewbie/extensions"));
    key(&mut app, KeyCode::F(11));
    app
}

/// The window is 70 cells wide and four rows shorter than the terminal,
/// cyan (30h), its frame inset by two columns and one row, the selected row
/// 0Fh and the others 31h, a bullet before each loaded entry, the directory
/// in the bottom frame and a 03h shadow two columns right and one row down.
#[test]
fn f11_01_the_catalog_uses_the_hiew_window_at_80x25_and_100x35() {
    for (width, height) in [(80_u16, 25_u16), (100, 35)] {
        let mut app = catalog();
        let frame = screen_cells(&mut app, width, height);
        let left = (width - 70) / 2;
        let right = left + 69;
        let (top, bottom) = (2, height - 3);
        let (frame_left, frame_right, frame_bottom) = (left + 2, right - 2, bottom - 1);
        assert_eq!(
            (frame_left, frame_right),
            if width == 80 { (7, 72) } else { (17, 82) }
        );
        assert_eq!(frame_bottom, if width == 80 { 21 } else { 31 });
        for y in top..=bottom {
            for x in left..=right {
                if y == top && (frame_right..=right).contains(&x) {
                    assert_eq!(attribute(&frame, x, y), 0x38, "[x] at {x},{y}");
                } else if (top + 2..=top + 3).contains(&y) && (left + 4..=right - 4).contains(&x) {
                    // Rows without an entry stay 30h, as in HIEW.
                    let expected = if y == top + 2 { 0x0F } else { 0x31 };
                    assert_eq!(attribute(&frame, x, y), expected, "row at {x},{y}");
                } else {
                    assert_eq!(attribute(&frame, x, y), 0x30, "surface at {x},{y}");
                }
            }
        }
        assert_eq!(text(&frame, top, frame_right, right + 1), "[x]");
        assert_eq!(frame[(frame_left, top + 1)].symbol(), "╔");
        assert_eq!(frame[(frame_right, top + 1)].symbol(), "╗");
        assert_eq!(frame[(frame_left, frame_bottom)].symbol(), "╚");
        assert_eq!(frame[(frame_right, frame_bottom)].symbol(), "╝");
        let title = text(&frame, top + 1, frame_left + 1, frame_right);
        assert_eq!(title.trim_matches('═'), " Extensions ");
        let directory = text(&frame, frame_bottom, frame_left + 1, frame_right);
        let start = directory.find('/').unwrap();
        assert_eq!(directory.trim_matches('═'), "/opt/hiewbie/extensions");
        // Centered as HIEW centers its folder: the extra cell goes right.
        assert_eq!(start, (64 - 23) / 2 * '═'.len_utf8());
        // A bullet at the first column of the row, the name three later.
        assert_eq!(
            text(&frame, top + 2, left + 4, left + 23),
            "•  First block byte"
        );
        assert_eq!(
            text(&frame, top + 3, left + 4, left + 24),
            "•  Invert block bits"
        );
        // The bottom rows inside the frame keep hiewbie's description.
        let divider = text(&frame, frame_bottom - 3, left + 4, right - 3);
        assert!(divider.chars().all(|c| c == '─'), "{divider}");
        assert!(
            text(&frame, frame_bottom - 2, left + 4, right - 3)
                .starts_with("Go to the first byte of the marked block")
        );
        assert!(
            text(&frame, frame_bottom - 1, left + 4, right - 3)
                .starts_with("HEM helper is not installed")
        );
        // The shadow keeps the characters below in 03h.
        for y in top + 1..=bottom + 1 {
            for x in right + 1..=right + 2 {
                assert_eq!(attribute(&frame, x, y), 0x03, "shadow at {x},{y}");
            }
        }
        for x in left + 2..=right + 2 {
            assert_eq!(attribute(&frame, x, bottom + 1), 0x03, "shadow at {x}");
        }
        assert_eq!(attribute(&frame, left + 1, bottom + 1), 0x1B);
        assert_eq!(attribute(&frame, right + 3, top + 1), 0x1B);
    }
}

/// HIEW's keys sit in HIEW's slots: 5Hidden, 6Info, 9Unload and 10Load.
/// hiewbie adds 2Path, 3Follow and 4Rescan in slots HIEW leaves empty. A key
/// that does nothing for the selected row is dimmed and says why.
#[test]
fn f11_03_the_bar_dims_unload_and_load_where_they_do_nothing() {
    let mut app = catalog();
    let bar = screen(&mut app, 80, 25);
    let bar = bar.lines().last().unwrap();
    assert_eq!(
        bar,
        " 1Help   2Path   3Follow 4Rescan 5Hidden 6Info   7       8       9Unload10Load"
    );
    let frame = screen_cells(&mut app, 80, 25);
    let label = |frame: &Buffer, x: u16| frame[(x, 24)].fg;
    let active = label(&frame, 34);
    assert_ne!(label(&frame, 66), active, "Unload on a bundled row");
    assert_ne!(label(&frame, 74), active, "Load on a loaded row");
    key(&mut app, KeyCode::F(9));
    assert!(screen(&mut app, 80, 25).contains("Bundled extensions cannot be unloaded"));
    key(&mut app, KeyCode::F(10));
    assert!(screen(&mut app, 80, 25).contains("The selected entry is loaded"));
    assert!(matches!(app.dialog, Some(Dialog::Extensions(_))));
    assert_unchanged(&mut app, &b"0123456789ABCDEF".repeat(8));
}

/// F6 shows a read-only gray box over the list, 66 cells wide and four rows
/// taller than its lines, centered, as HIEW's Info. Its title names the
/// entry; Esc returns to the list with the same selection.
#[test]
fn f11_03_info_is_a_read_only_box_over_the_list_at_80x25_and_100x35() {
    for (width, height) in [(80_u16, 25_u16), (100, 35)] {
        let mut app = catalog();
        app.hem.unavailable = None;
        key(&mut app, KeyCode::Down);
        let list = screen_cells(&mut app, width, height);
        key(&mut app, KeyCode::F(6));
        let frame = screen_cells(&mut app, width, height);
        let shown = screen(&mut app, width, height);
        let lines = [
            "Bundled with hiewbie",
            "Invert block bits · invert-block",
            "Stage a bitwise complement of the marked block",
            "",
            "Kind:        block operation",
            "Last result: Not run in this session",
        ];
        let box_height = lines.len() as u16 + 4;
        let left = (width - 66) / 2;
        let right = left + 65;
        let top = (height - box_height) / 2;
        let bottom = top + box_height - 1;
        for y in top..=bottom {
            for x in left..=right {
                let expected = if y == top && (right - 2..=right).contains(&x) {
                    0x78
                } else {
                    0x70
                };
                assert_eq!(
                    attribute(&frame, x, y),
                    expected,
                    "Info at {x},{y}\n{shown}"
                );
            }
        }
        assert_eq!(text(&frame, top, right - 2, right + 1), "[x]");
        assert_eq!(frame[(left + 2, top + 1)].symbol(), "╔");
        assert_eq!(frame[(right - 2, bottom - 1)].symbol(), "╝");
        let title = text(&frame, top + 1, left + 3, right - 2);
        assert_eq!(title.trim_matches('═'), "Invert block bits");
        for (index, line) in lines.iter().enumerate() {
            let row = text(&frame, top + 2 + index as u16, left + 4, right - 3);
            assert_eq!(row.trim_end(), *line, "{shown}");
        }
        // The shadow turns the cells below it 00h and keeps their glyphs, as
        // HIEW's does: the list frame stays under the bottom row.
        for y in top + 1..=bottom + 1 {
            for x in right + 1..=right + 2 {
                assert_eq!(attribute(&frame, x, y), 0x00, "shadow at {x},{y}");
                assert_eq!(frame[(x, y)].symbol(), list[(x, y)].symbol());
            }
        }
        for x in left + 2..=right + 2 {
            assert_eq!(attribute(&frame, x, bottom + 1), 0x00, "shadow at {x}");
            assert_eq!(
                frame[(x, bottom + 1)].symbol(),
                list[(x, bottom + 1)].symbol(),
                "shadow at {x}"
            );
        }
        assert_eq!(frame[((width + 70) / 2 - 3, bottom + 1)].symbol(), "║");
        // Read-only: typing and arrows change nothing; Esc returns.
        for code in [
            KeyCode::Down,
            KeyCode::Char('x'),
            KeyCode::F(9),
            KeyCode::F(10),
        ] {
            key(&mut app, code);
            assert_eq!(screen_cells(&mut app, width, height), frame, "{code:?}");
        }
        key(&mut app, KeyCode::Esc);
        assert_eq!(screen_cells(&mut app, width, height), list);
        assert_unchanged(&mut app, &b"0123456789ABCDEF".repeat(8));
    }
}

/// F5 shows the entries that are not loaded and hides them again; the
/// selection stays on its entry. F9 leaves the row without its bullet and
/// F10 loads the same file again, as HIEW does with a module.
#[test]
fn f11_04_and_f11_05_hidden_unload_and_load_keep_the_row() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("a-invert.hxe"),
        hiewbie_core::extensions::pack(
            "hiewbie-extension 4\nkind=operation\nid=local-invert\nname=Local invert\noperation=invert-block\n",
            None,
        )
        .unwrap(),
    )
    .unwrap();
    std::fs::write(directory.path().join("b-broken.hxe"), "not a manifest\n").unwrap();
    let mut app = ui(&b"0123456789ABCDEF".repeat(8));
    app.extension_directory = Some(directory.path().to_owned());
    key(&mut app, KeyCode::F(11));
    let rows = |app: &mut Ui<MemorySource>| {
        let frame = screen_cells(app, 80, 25);
        (4..18)
            .map(|y| text(&frame, y, 9, 71).trim_end().to_owned())
            .filter(|row| !row.is_empty())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        rows(&mut app),
        [
            "•  First block byte",
            "•  Invert block bits",
            "•  Local invert"
        ]
    );
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::F(5));
    assert_eq!(
        rows(&mut app),
        [
            "•  First block byte",
            "•  Invert block bits",
            "•  Local invert",
            "   b-broken.hxe (not loaded)"
        ]
    );
    assert!(screen(&mut app, 80, 25).contains("F5 hides what is not loaded"));
    // The selection stayed on Invert block bits.
    assert!(screen(&mut app, 80, 25).contains("Stage a bitwise complement"));
    key(&mut app, KeyCode::F(5));
    assert_eq!(rows(&mut app).len(), 3);
    assert!(screen(&mut app, 80, 25).contains(" 1 hidden; F5 shows it "));

    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::F(9));
    assert_eq!(
        rows(&mut app),
        [
            "•  First block byte",
            "•  Invert block bits",
            "   Local invert"
        ]
    );
    assert!(
        !(0..app.extensions.len()).any(|index| app.extensions.id(index) == Some("local-invert"))
    );
    let frame = screen_cells(&mut app, 80, 25);
    // The row keeps the selection; now Load is active and Unload is not.
    assert_eq!(attribute(&frame, 9, 6), 0x0F);
    assert_ne!(
        frame[(66, 24)].fg,
        frame[(34, 24)].fg,
        "Unload on an unloaded row"
    );
    assert_eq!(
        frame[(74, 24)].fg,
        frame[(34, 24)].fg,
        "Load on an unloaded row"
    );
    key(&mut app, KeyCode::F(10));
    assert_eq!(
        rows(&mut app),
        [
            "•  First block byte",
            "•  Invert block bits",
            "•  Local invert"
        ]
    );
    assert!(screen(&mut app, 80, 25).contains("Loaded Local invert"));
    assert!(
        (0..app.extensions.len()).any(|index| app.extensions.id(index) == Some("local-invert"))
    );
    assert_unchanged(&mut app, &b"0123456789ABCDEF".repeat(8));
}

/// Forget is no longer a single key in the list: F6 Info shows it as F8 for
/// an extension that keeps decisions or data, and it asks first.
#[test]
fn f11_03_forget_needs_info_f8_and_y() {
    let mut app = catalog();
    for code in [KeyCode::F(8), KeyCode::F(7)] {
        key(&mut app, code);
        assert!(matches!(app.dialog, Some(Dialog::Extensions(_))));
        let shown = screen(&mut app, 80, 25);
        assert!(!shown.contains("forget"), "{shown}");
    }
    key(&mut app, KeyCode::F(6));
    let info = screen(&mut app, 80, 25);
    let bar = info.lines().last().unwrap();
    assert!(!bar.contains("Forget"), "{bar}");
}

/// F11 Hem in the list runs the selected entry as Enter does. In a 100×35
/// console the list shows twelve slots with `11Hem` and its Info twelve
/// blank slots after Help, as HIEW's module list does; at 80 columns the
/// bar keeps ten.
#[test]
fn f11_hem_runs_the_selected_entry_as_enter_and_shows_at_100_columns() {
    use hiewbie_core::FileOffset;
    use hiewbie_core::formats::FileRange;

    let original = b"0123456789ABCDEF".repeat(8);
    let mut outcomes = Vec::new();
    for code in [KeyCode::Enter, KeyCode::F(11)] {
        let mut app = catalog();
        app.editor
            .dispatch(Command::SelectFileBlock(FileRange {
                offset: FileOffset::new(2),
                len: 3,
            }))
            .unwrap();
        key(&mut app, KeyCode::Down);
        let wide = screen(&mut app, 100, 35);
        let bar = wide.lines().last().unwrap();
        assert!(bar.contains("10Load"), "{bar}");
        assert!(bar.contains("11Hem"), "{bar}");
        assert_eq!(bar.trim_end().rsplit(' ').next(), Some("12"), "{bar}");
        let narrow = screen(&mut app, 80, 25);
        let bar = narrow.lines().last().unwrap();
        assert!(!bar.contains("11"), "{bar}");
        key(&mut app, KeyCode::F(6));
        let info = screen(&mut app, 100, 35);
        let bar = info.lines().last().unwrap();
        assert!(!bar.contains("Hem"), "{bar}");
        assert_eq!(bar.trim_end().rsplit(' ').next(), Some("12"), "{bar}");
        key(&mut app, KeyCode::Esc);
        key(&mut app, code);
        outcomes.push((bytes(&mut app), app.dialog.is_some()));
    }
    assert_ne!(outcomes[0].0, original, "Enter inverted the block");
    assert_eq!(outcomes[0], outcomes[1]);
}
