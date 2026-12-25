//! The Game Boy plugin in the terminal: the entry, banks, branches and the F8
//! screens of generated cartridges.

use super::*;
use gameboy_images::{BANK, START, cartridge};

const MBC1: u8 = 1;
const MBC5: u8 = 0x19;

/// An editor in Hex with the packaged plugin loaded.
fn ui(bytes: &[u8]) -> Ui<MemorySource> {
    let mut app = super::ui(bytes);
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/gameboy/gameboy.hxe");
    extensions_tests::load(&mut app, &package);
    super::key(&mut app, KeyCode::Esc);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app
}

/// Press a key and let the module answer, as the event loop does.
fn key<S: ByteSource>(app: &mut Ui<S>, code: KeyCode) {
    super::key(app, code);
    while app.run_pending_extension() {}
}

fn fit<S: ByteSource>(app: &mut Ui<S>, width: u16, height: u16) {
    app.fit_extension_view(Rect::new(0, 0, width, height));
    while app.run_pending_extension() {}
}

fn screen<S: ByteSource>(app: &mut Ui<S>, width: u16, height: u16) -> String {
    fit(app, width, height);
    super::screen(app, width, height)
}

fn select(app: &mut Ui<MemorySource>, bank: usize) {
    app.editor
        .dispatch(Command::SelectBank { slot: 0, bank })
        .unwrap();
}

/// The code of the cartridge, in Code.
fn code(image: &[u8]) -> Ui<MemorySource> {
    let mut app = ui(image);
    app.dispatch(Command::Goto(FileOffset::new(START as u64)));
    app.dispatch(Command::SetMode(ViewMode::Code));
    app
}

fn has_row(screen: &str, row: &str) -> bool {
    screen.lines().any(|line| line.trim_end().ends_with(row))
}

#[test]
fn a_cartridge_opens_at_its_entry_and_the_jump_leads_to_its_code() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&cartridge(MBC1, 4));
        let title = screen(&mut app, width, height);
        assert!(title.lines().next().unwrap().contains(" GB "), "{title}");
        app.dispatch(Command::GotoEntry);
        assert_eq!(app.editor.cursor().get(), 0x100);
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.editor.mode(), ViewMode::Code);
        let rows = screen(&mut app, width, height);
        assert!(has_row(&rows, "NOP"), "{rows}");
        assert!(has_row(&rows, "JP          $0150 --↓1"), "{rows}");
        app.dispatch(Command::Goto(FileOffset::new(0x101)));
        let _ = screen(&mut app, width, height);
        // Enter changes the view in Code, as in HIEW. The key of the row
        // follows its target.
        key(&mut app, KeyCode::Char('1'));
        assert_eq!(app.editor.cursor().get(), 0x150);
        let rows = screen(&mut app, width, height);
        assert!(rows.contains(".00000150"), "{rows}");
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), 0x101);
    }
}

#[test]
fn code_shows_the_rows_of_a_cartridge_at_both_sizes() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = code(&cartridge(MBC1, 4));
        let rows = screen(&mut app, width, height);
        for row in [
            // Without a bank and without file bytes there is no key.
            "CALL        $4000",
            "CALL        $0160 --↓1",
            "LDH         ($FF44),A",
            "LD          (HL+),A",
            "SWAP        A",
            "JR          $015B --↑2",
            "JP          $C000",
            "1RET",
        ] {
            assert!(has_row(&rows, row), "{row}: {rows}");
        }
        key(&mut app, KeyCode::Char('1'));
        assert_eq!(app.editor.cursor().get(), 0x160);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), START as u64);
        assert_eq!(screen(&mut app, width, height), rows);
    }
}

#[test]
fn a_call_into_the_switchable_window_follows_the_selected_bank() {
    let mut app = code(&cartridge(MBC1, 4));
    let _ = screen(&mut app, 80, 25);
    let cursor = app.editor.cursor();
    assert!(app.editor.dispatch(Command::FollowBranch(1)).is_ok());
    assert_eq!(app.editor.cursor().get(), 0x160, "the first key is $0160");
    app.editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(app.editor.cursor(), cursor);
    for bank in [3, 1] {
        select(&mut app, bank);
        let rows = screen(&mut app, 80, 25);
        assert!(has_row(&rows, "CALL        $4000 --↓1"), "{rows}");
        key(&mut app, KeyCode::Char('1'));
        assert_eq!(app.editor.cursor().get(), (bank * BANK) as u64);
        let rows = screen(&mut app, 80, 25);
        assert!(has_row(&rows, &format!("LD          A,$0{bank}")), "{rows}");
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor(), cursor);
    }
    // An MBC1 shows bank 0 at 4000h up to 256 KiB, and an MBC5 always.
    for (kind, banks, shown) in [(MBC1, 16, true), (MBC1, 32, false), (MBC5, 32, true)] {
        let mut app = code(&cartridge(kind, banks));
        select(&mut app, 0);
        let rows = screen(&mut app, 80, 25);
        let call = if shown {
            "CALL        $4000 --↓1"
        } else {
            "CALL        $4000"
        };
        assert!(has_row(&rows, call), "{kind:x} {banks}: {rows}");
        key(&mut app, KeyCode::Char('1'));
        let target = if shown { 0 } else { 0x160 };
        assert_eq!(app.editor.cursor().get(), target, "{kind:x} {banks}");
    }
}

#[test]
fn a_wrong_header_checksum_is_shown_and_blocks_nothing() {
    let mut image = cartridge(MBC1, 4);
    let sum = image[0x14d];
    image[0x14d] = sum.wrapping_add(1);
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&image);
        key(&mut app, KeyCode::F(8));
        let header = screen(&mut app, width, height);
        for text in [
            "0134  Title            HB DEMO",
            "0147  Cartridge type   01           MBC1",
            &format!("WRONG, the bytes give {sum:02X}"),
            "4000  no bank selected",
        ] {
            assert!(header.contains(text), "{text}: {header}");
        }
        // F5 goes to the entry, and Code decodes it.
        key(&mut app, KeyCode::F(5));
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.cursor().get(), 0x100);
        key(&mut app, KeyCode::Enter);
        let rows = screen(&mut app, width, height);
        assert!(has_row(&rows, "JP          $0150 --↓1"), "{rows}");
    }
}

#[test]
fn the_bank_table_selects_the_bank_that_code_uses() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = code(&cartridge(MBC1, 4));
        key(&mut app, KeyCode::F(8));
        assert!(screen(&mut app, width, height).contains("4000  no bank selected"));
        key(&mut app, KeyCode::F(6));
        let table = screen(&mut app, width, height);
        assert!(table.contains("Window at 4000h"), "{table}");
        assert!(!table.contains("never here"), "{table}");
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Enter);
        let table = screen(&mut app, width, height);
        assert!(
            table.contains("2  00008000  16 KiB     selected"),
            "{table}"
        );
        key(&mut app, KeyCode::Esc);
        let selected = screen(&mut app, width, height);
        assert!(selected.contains("4000  bank 2 "), "{selected}");
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none());
        let rows = screen(&mut app, width, height);
        assert!(has_row(&rows, "CALL        $4000 --↓1"), "{rows}");
        key(&mut app, KeyCode::Char('1'));
        assert_eq!(app.editor.cursor().get(), 2 * BANK as u64);
    }
}

#[test]
fn the_bank_table_shows_bank_0_only_where_the_chip_can() {
    for (banks, shown) in [(4, true), (32, false)] {
        let mut app = code(&cartridge(MBC1, banks));
        for code in [KeyCode::F(8), KeyCode::F(6), KeyCode::Home, KeyCode::Enter] {
            key(&mut app, code);
        }
        let table = screen(&mut app, 80, 25);
        let refused = "The cartridge cannot show bank 0 at 4000h";
        assert_eq!(table.contains(refused), !shown, "{table}");
        let state = if shown { "selected" } else { "never here" };
        let row = format!("0  00000000  16 KiB     {state}");
        if !shown {
            // The next key closes the red window.
            key(&mut app, KeyCode::Esc);
        }
        let table = screen(&mut app, 80, 25);
        assert!(table.contains(&row), "{table}");
    }
}

#[test]
fn a_long_header_row_is_whole_or_ends_in_an_arrow() {
    let mut image = cartridge(MBC5, 512);
    image[0x100..0x104].fill(0x86);
    image[0x143] = 0x84;
    image[0x14b] = 0;
    image.push(0);
    let mut app = ui(&image);
    key(&mut app, KeyCode::F(8));
    for (width, height) in [(80, 25), (100, 35)] {
        let header = screen(&mut app, width, height);
        for text in [
            "86 86 86 86  ADD A,(HL), ADD A,(HL)         ║",
            "84           Game Boy Color, unusual value  ║",
            "03           ignored, old licensee is not 33║",
            "not checked, larger than 8 MiB ║",
        ] {
            assert!(header.contains(text), "{text}: {header}");
        }
        assert!(!header.contains('→'), "{header}");
    }
    let header = screen(&mut app, 60, 25);
    for text in ["ignored, old lic→║", "not checked, lar→║"] {
        assert!(header.contains(text), "{text}: {header}");
    }
}

#[test]
fn without_the_plugin_no_list_has_the_decoder() {
    let image = cartridge(MBC1, 4);
    let mut app = super::ui(&image);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    let plain = screen(&mut app, 80, 25);
    assert!(!plain.lines().next().unwrap().contains(" GB "), "{plain}");
    control(&mut app, KeyCode::Char('a'));
    assert!(!screen(&mut app, 80, 25).contains("gameboy"));
    let mut app = ui(&image);
    control(&mut app, KeyCode::Char('a'));
    assert!(screen(&mut app, 80, 25).contains("gameboy.sm83"));
}

#[test]
fn a_file_without_a_header_has_the_addresses_that_the_user_gives() {
    // The first bytes of a bank and an instruction that the file cuts.
    let mut app = ui(&[0x3e, 3, 0x20, 0xfc, 0xcd, 0]);
    control(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::Char('7'));
    let picker = screen(&mut app, 80, 25);
    assert!(picker.contains("gameboy.sm83"), "{picker}");
    key(&mut app, KeyCode::F(4));
    for digit in "4000".chars() {
        key(&mut app, KeyCode::Char(digit));
    }
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.mode(), ViewMode::Code);
    let rows = screen(&mut app, 80, 25);
    assert!(rows.contains("4000"), "{rows}");
    for row in ["LD          A,$03", "JR          NZ,$4000 --↑1", "#TRUNC"] {
        assert!(has_row(&rows, row), "{row}: {rows}");
    }
}
