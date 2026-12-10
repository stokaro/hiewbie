//! Regressions for the paired H21 TE, ELF, and Mach-O header replays (#222).
//!
//! The expected titles are the cells that licensed HIEW 8.63 drew for the same
//! generated files at 80×25; `docs/evidence/hiew-8.63-windows-header-workflows.json`
//! records the replay.

use super::structures::corpus;
use super::*;

fn fixture(name: &str) -> Vec<u8> {
    corpus::corpus()
        .into_iter()
        .find_map(|(file, bytes)| (file == name).then_some(bytes))
        .unwrap_or_else(|| panic!("missing fixture {name}"))
}

/// The 26 title cells before the product name hold the format and address.
fn title_position(app: &mut Ui<MemorySource>) -> String {
    let text = screen(app, 80, 25);
    let title: Vec<char> = text.lines().next().unwrap_or_default().chars().collect();
    let end = title
        .iter()
        .position(|&cell| cell == '│')
        .expect("title separator");
    title[end.saturating_sub(26)..end]
        .iter()
        .collect::<String>()
        .trim()
        .to_owned()
}

#[test]
fn executable_titles_label_the_format_and_show_mapped_addresses() {
    for (name, expected) in [
        ("elf32-linked", "ELF.00400000"),
        ("elf32-object", "ELF 00000000"),
        ("elf64-linked", "E64.00000000`00400000"),
        ("elf64-object", "E64 00000000`00000000"),
        ("macho32-main", "MCH.00001000"),
        ("macho32-thread", "MCH.00001000"),
        ("macho64-main", "M64.00000000`00001000"),
        ("macho64-thread", "M64.00000000`00001000"),
        ("macho64-high-vm", "M64 00000000`00000000"),
        ("macho64-relocatable", "M64 00000000`00000000"),
    ] {
        let mut app = ui(&fixture(name));
        app.dispatch(Command::SetMode(ViewMode::Text));
        assert_eq!(title_position(&mut app), expected, "{name} Text title");
        app.dispatch(Command::SetMode(ViewMode::Hex));
        assert_eq!(title_position(&mut app), expected, "{name} Hex title");
    }
}

#[test]
fn te_titles_apply_the_stripped_header_bias() {
    let mut app = ui(&fixture("te-x86"));
    app.dispatch(Command::SetMode(ViewMode::Hex));
    // The TE header loads 0F8h bytes into the image, where the stripped PE
    // headers ended. HIEW 8.63 shows the image base (.00400000) here.
    assert_eq!(title_position(&mut app), "TE .004000F8");
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(5));
    // Entry RVA 1010h minus the 0F8h stripped-header bias.
    assert_eq!(app.editor.cursor(), FileOffset::new(0xf18));
    assert_eq!(title_position(&mut app), "TE .00401010");
}

#[test]
fn escape_returns_from_a_portable_table_to_the_header() {
    use crate::terminal::analysis::AnalysisPage;

    for name in ["te-x86", "elf64-linked", "macho64-main"] {
        let mut app = ui(&fixture(name));
        app.dispatch(Command::SetMode(ViewMode::Hex));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(6));
        let page = |app: &Ui<MemorySource>| match &app.dialog {
            Some(Dialog::Analysis(dialog)) => Some(dialog.page),
            _ => None,
        };
        assert_eq!(page(&app), Some(AnalysisPage::Regions), "{name} F6");
        key(&mut app, KeyCode::Esc);
        assert_eq!(page(&app), Some(AnalysisPage::Overview), "{name} first Esc");
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none(), "{name} second Esc closes the header");
        assert_eq!(app.editor.cursor(), FileOffset::new(0), "{name} cursor");
    }
}

#[test]
fn a_section_table_opens_on_the_cursor_section() {
    use crate::terminal::analysis::AnalysisPage;

    let selection = |app: &Ui<MemorySource>| match &app.dialog {
        Some(Dialog::Analysis(dialog)) if dialog.page == AnalysisPage::Regions => {
            Some(dialog.selected)
        }
        _ => None,
    };
    let mut app = ui(&fixture("te-x86"));
    app.dispatch(Command::SetMode(ViewMode::Hex));
    let data = app
        .editor
        .executable()
        .and_then(|image| {
            image
                .regions
                .iter()
                .position(|region| region.name == ".data")
        })
        .expect("TE .data region");
    assert_ne!(data, 0);

    // HIEW 8.63 selects .data in ObjTbl after F5 1F08 moves into it.
    app.dispatch(Command::GotoFileTarget(FileOffset::new(0x1f08)));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(6));
    assert_eq!(selection(&app), Some(data));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);

    // It does not remember a row that was only highlighted.
    app.dispatch(Command::GotoFileTarget(FileOffset::new(0)));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(6));
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(6));
    assert_eq!(selection(&app), Some(0));
}

#[test]
fn mach_o_entry_opens_decode_while_elf_and_te_stay_in_hex() {
    for (name, mode, cursor, title) in [
        ("macho32-main", ViewMode::Code, 0x500, "a32 MCH.00001500"),
        (
            "macho64-thread",
            ViewMode::Code,
            0x500,
            "a64 M64.00000000`00001500",
        ),
        (
            "elf64-linked",
            ViewMode::Hex,
            0x200,
            "E64.00000000`00400200",
        ),
        ("te-x86", ViewMode::Hex, 0xf18, "TE .00401010"),
    ] {
        let mut app = ui(&fixture(name));
        app.dispatch(Command::SetMode(ViewMode::Hex));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(5));
        assert!(app.dialog.is_none(), "{name} F5 closes the header");
        assert_eq!(app.editor.cursor(), FileOffset::new(cursor), "{name} entry");
        assert_eq!(app.editor.mode(), mode, "{name} mode");
        assert_eq!(title_position(&mut app), title, "{name} title");
    }
}
