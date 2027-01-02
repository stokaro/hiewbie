//! The Game Boy Advance plugin in the terminal: the entry, branches between ARM
//! and Thumb code, and the F8 screens of a generated cartridge.

use super::*;
use hiewbie_core::DisplayBaseRequest;
use hiewbie_core::instructions::{ArmRevision, DecodeMode};

use gba_images::{CALLED, RAM_ENTRY, START, THUMB, image, sign};

/// An editor in Hex with the packaged plugin loaded.
fn ui(bytes: &[u8]) -> Ui<MemorySource> {
    let mut app = super::ui(bytes);
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/gba/gba.hxe");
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

fn screen<S: ByteSource>(app: &mut Ui<S>, width: u16, height: u16) -> String {
    app.fit_extension_view(Rect::new(0, 0, width, height));
    while app.run_pending_extension() {}
    super::screen(app, width, height)
}

/// Go to a file offset in Code.
fn code(app: &mut Ui<MemorySource>, offset: usize) {
    app.dispatch(Command::Goto(FileOffset::new(offset as u64)));
    app.dispatch(Command::SetMode(ViewMode::Code));
}

/// Move to Thumb in the Ctrl+A list.
fn thumb(app: &mut Ui<MemorySource>) {
    control(app, KeyCode::Char('a'));
    key(app, KeyCode::Char('5'));
}

fn has_row(screen: &str, row: &str) -> bool {
    screen.lines().any(|line| line.trim_end().ends_with(row))
}

#[test]
fn a_cartridge_opens_at_its_address_and_the_entry_branch_leads_behind_the_header() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&image());
        let hex = screen(&mut app, width, height);
        assert!(hex.lines().next().unwrap().contains(" GBA "), "{hex}");
        assert!(hex.contains(".08000000:  2E 00 00 EA"), "{hex}");
        app.dispatch(Command::GotoEntry);
        assert_eq!(app.editor.cursor().get(), 0);
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.editor.mode(), ViewMode::Code);
        let rows = screen(&mut app, width, height);
        assert!(has_row(&rows, "b          .0080000C0 --↓1"), "{rows}");
        // Enter changes the view in Code, as in HIEW. The key of the row
        // follows its target.
        key(&mut app, KeyCode::Char('1'));
        assert_eq!(app.editor.cursor().get(), RAM_ENTRY as u64);
        let rows = screen(&mut app, width, height);
        assert!(rows.contains(".080000C0: 070000EA"), "{rows}");
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), 0);
    }
}

#[test]
fn code_shows_arm_rows_at_both_sizes() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&image());
        code(&mut app, START);
        let rows = screen(&mut app, width, height);
        for row in [
            "mov         r0,#004000000",
            "str         r0,[r0,#0208]",
            // The address and the loaded value have a key each.
            "ldr         r1,[008000104] --↓1 ;=080000FD --↓2",
            "adr         r2,0080000FD --↓3",
            "bx          r2",
            // The target is behind the end of the file.
            "b          .008001000",
        ] {
            assert!(has_row(&rows, row), "{row}: {rows}");
        }
        app.dispatch(Command::Goto(FileOffset::new(0xf8)));
        let _ = app.editor.code_rows(1).unwrap();
        assert!(app.editor.dispatch(Command::FollowBranch(1)).is_err());
        assert_eq!(app.editor.cursor().get(), 0xf8);
    }
}

/// The rows with file offsets (#1432), and the assembler, which takes the
/// addresses of the map.
#[test]
fn a_cartridge_shows_the_file_offset_of_its_operands_beside_file_offsets() {
    let mut app = ui(&image());
    code(&mut app, START);
    let check = |app: &mut Ui<MemorySource>, expected: [&str; 3]| {
        let rows = screen(app, 100, 35);
        for row in expected {
            assert!(rows.contains(row), "{row}: {rows}");
        }
    };
    // The target of the last branch is behind the end of the file.
    let offsets = ["r1,[000000104]", "r2,0000000FD", ".008001000"];
    key(&mut app, KeyCode::F(3));
    assert!(app.editor.is_editing());
    check(&mut app, offsets);
    app.dispatch(Command::Goto(FileOffset::new(0xec)));
    let bytes = app
        .editor
        .assemble_patch_candidates("ldr r1,[104]")
        .unwrap();
    assert_eq!(bytes[0], 0xe59f_1010_u32.to_le_bytes());
    // ARMv4T has no BLX.
    assert!(app.editor.assemble_patch_candidates("blx r3").is_err());
    app.dispatch(Command::Goto(FileOffset::new(START as u64)));
    key(&mut app, KeyCode::Esc);
    app.dispatch(Command::ToggleFileOffsets);
    check(&mut app, offsets);
    app.dispatch(Command::SetDisplayBase(DisplayBaseRequest::Add(0x1000)));
    check(&mut app, ["r1,[000001104]", "r2,0000010FD", ".008001000"]);
}

#[test]
fn thumb_code_follows_calls_and_bx_changes_the_state() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&image());
        code(&mut app, THUMB);
        thumb(&mut app);
        key(&mut app, KeyCode::Enter);
        let rows = screen(&mut app, width, height);
        assert!(rows.lines().next().unwrap().contains(" THM v4T "), "{rows}");
        for row in [
            "ldr         r1,[008000104] --↓1 ;=080000FD --↓2",
            "bl         .008000108 --↓3",
            "b          .008000102 --↑4",
            "3bx          pc --↓5",
            "mov         r8,r8",
        ] {
            assert!(has_row(&rows, row), "{row}: {rows}");
        }
        key(&mut app, KeyCode::Char('3'));
        assert_eq!(app.editor.cursor().get(), CALLED as u64);
        // The target was on the screen, so the rows and their keys stay.
        let rows = screen(&mut app, width, height);
        assert!(has_row(&rows, "3bx          pc --↓5"), "{rows}");
        // BX PC leads to A32 code, and the return to Thumb code.
        key(&mut app, KeyCode::Char('5'));
        assert_eq!(app.editor.cursor().get(), 0x10c);
        let rows = screen(&mut app, width, height);
        assert!(rows.lines().next().unwrap().contains(" ARMv4T "), "{rows}");
        assert!(rows.contains(".0800010C: 1EFF2FE1"), "{rows}");
        assert!(has_row(&rows, "bx          lr"), "{rows}");
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), CALLED as u64);
        let rows = screen(&mut app, width, height);
        assert!(rows.lines().next().unwrap().contains(" THM v4T "), "{rows}");
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), THUMB as u64);
    }
}

/// The rows of an image in Code by address, with single spaces and without what
/// depends on other rows and on the data: the key of the row, the keys behind
/// its operands and the value of a literal load.
fn listing(app: &mut Ui<MemorySource>, length: usize) -> Vec<(u64, String)> {
    let mut rows = Vec::new();
    let mut at = 0;
    while at < length as u64 {
        app.dispatch(Command::Goto(FileOffset::new(at)));
        let shown = screen(app, 140, 60);
        let mut found = 0;
        for line in shown.lines().skip(1) {
            let Some((address, rest)) = line.split_once(": ") else {
                continue;
            };
            let digits = address.trim_start_matches(|next: char| next != '.');
            let address = u64::from_str_radix(&digits[1..], 16).unwrap() - 0x0800_0000;
            let (bytes, text) = rest.split_once(' ').unwrap();
            if address != at || at == length as u64 {
                continue;
            }
            // A key is a digit, a capital letter or `*`, and a mnemonic is lower case.
            let text = text.trim_start_matches(|next: char| !next.is_ascii_lowercase());
            let text = text.split(" --").next().unwrap();
            let text = text.split(" ;=").next().unwrap();
            // The dot of a mapped target. A plugin's row has none for a target
            // outside the file.
            let text = text.replace(" .", " ");
            let words: Vec<&str> = text.split_whitespace().collect();
            rows.push((at, words.join(" ")));
            at += bytes.len() as u64 / 2;
            found += 1;
        }
        assert!(found > 0, "{at:x}: {shown}");
    }
    rows
}

/// The text comes from GNU objdump, in the notation of HIEW.
#[test]
fn armv4t_rows_have_the_text_of_objdump() {
    let table = include_str!("../../../../tests/fixtures/armv4t-decode.tsv");
    let mut compared = 0;
    for (decoder, mode) in [("arm", DecodeMode::Arm), ("thumb", DecodeMode::Thumb)] {
        let (mut code, mut expected) = (Vec::new(), Vec::new());
        for line in table.lines().filter(|line| line.starts_with(decoder)) {
            let fields: Vec<&str> = line.split('\t').collect();
            // The rows of a later version have no text.
            if fields[2] != "?" {
                let byte = |at| u8::from_str_radix(&fields[1][at..at + 2], 16).unwrap();
                expected.push((code.len() as u64, fields[2].to_owned()));
                code.extend((0..fields[1].len()).step_by(2).map(byte));
            }
        }
        let mut app = ui(&code);
        for command in [
            Command::SetRawBase(VirtualAddress::new(0x0800_0000)),
            Command::SetDecodeMode(Some(mode)),
            Command::SetArmRevision(Some(ArmRevision::V4T)),
            Command::SetMode(ViewMode::Code),
        ] {
            app.dispatch(command);
        }
        let rows = listing(&mut app, code.len());
        assert_eq!(rows.len(), expected.len());
        let other: Vec<_> = rows
            .iter()
            .zip(&expected)
            .filter(|(row, known)| row != known)
            .collect();
        assert!(
            other.is_empty(),
            "{decoder}: {} rows differ: {:#?}",
            other.len(),
            &other[..other.len().min(30)]
        );
        compared += rows.len();
    }
    assert!(compared > 1_450, "{compared}");
}

/// A literal load shows the address, the loaded value and a key for each.
#[test]
fn a_literal_load_has_its_value_and_the_keys_of_both() {
    let mut image = image();
    for (index, word) in [0xe59f_1000_u32, 0xe12f_ff1e, 0x0800_0118]
        .into_iter()
        .enumerate()
    {
        image[0x100 + 4 * index..][..4].copy_from_slice(&word.to_le_bytes());
    }
    let mut app = ui(&image);
    code(&mut app, 0x100);
    let shown = screen(&mut app, 100, 25);
    let row = shown
        .lines()
        .find(|row| row.contains(".08000100:"))
        .unwrap();
    assert!(row.contains("ldr") && row.contains(";=08000118"), "{shown}");
    assert!(row.contains("--↓1") || row.contains("--↓2"), "{shown}");
}

#[test]
fn a_wrong_checksum_is_shown_and_blocks_nothing() {
    let mut bytes = image();
    let sum = bytes[0xbd];
    bytes[0xbd] = sum.wrapping_add(1);
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&bytes);
        key(&mut app, KeyCode::F(8));
        let header = screen(&mut app, width, height);
        for text in [
            "0000  Entry point      2E 00 00 EA  b 0080000C0",
            "00A0  Title            HB DEMO",
            "00AC  Game code        41 48 42 45  AHBE, USA",
            "!00BD  Header checksum",
            &format!("WRONG, the bytes give {sum:02X}"),
            "Load  08000000  Cartridge",
        ] {
            assert!(header.contains(text), "{text}: {header}");
        }
        // F5 goes to the entry, and Code decodes it.
        key(&mut app, KeyCode::F(5));
        assert!(app.dialog.is_none());
        key(&mut app, KeyCode::Enter);
        let rows = screen(&mut app, width, height);
        assert!(has_row(&rows, "b          .0080000C0 --↓1"), "{rows}");
    }
}

#[test]
fn the_load_list_gives_a_multiboot_image_its_addresses() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&image());
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(6));
        let list = screen(&mut app, width, height);
        assert!(list.contains("═ Load address ═"), "{list}");
        assert!(list.contains("║ 08000000  Cartridge "), "{list}");
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Enter);
        let header = screen(&mut app, width, height);
        assert!(!header.contains("═ Load address ═"), "{header}");
        assert!(header.contains("Load  02000000  Multiboot"), "{header}");
        // The entry of a multiboot image is behind its header.
        key(&mut app, KeyCode::F(5));
        assert_eq!(app.editor.cursor().get(), RAM_ENTRY as u64);
        key(&mut app, KeyCode::Enter);
        let rows = screen(&mut app, width, height);
        assert!(rows.contains(".020000C0: 070000EA"), "{rows}");
        assert!(has_row(&rows, "b          .0020000E4 --↓1"), "{rows}");
        app.key(KeyEvent::new(KeyCode::F(8), KeyModifiers::SHIFT));
        let banks = screen(&mut app, width, height);
        assert!(
            banks.contains("  *    1  Multiboot at 02000000h "),
            "{banks}"
        );
        assert!(banks.contains(".020000E0  Joybus"), "{banks}");
    }
}

#[test]
fn a_mirror_of_the_cartridge_shows_the_same_bytes() {
    let mut app = ui(&image());
    for (address, title) in [(0x0a00_00e4_u64, ".0A0000E4"), (0x0c00_00e4, ".0C0000E4")] {
        app.dispatch(Command::GotoVirtual(VirtualAddress::new(address)));
        assert_eq!(app.editor.cursor().get(), START as u64);
        let hex = screen(&mut app, 80, 25);
        assert!(hex.lines().next().unwrap().contains(title), "{hex}");
    }
}

#[test]
fn the_cartridge_selects_armv4t_of_the_editor_and_the_plugin_adds_no_decoder() {
    let mut app = super::ui(&image());
    app.dispatch(Command::SetMode(ViewMode::Hex));
    let plain = screen(&mut app, 80, 25);
    assert!(!plain.lines().next().unwrap().contains(" GBA "), "{plain}");
    let mut app = ui(&image());
    control(&mut app, KeyCode::Char('a'));
    let list = screen(&mut app, 80, 25);
    assert!(!list.contains("gba."), "{list}");
    assert!(list.contains("auto, armv4t"), "{list}");
    // BLX came with ARMv5T.
    let mut bytes = image();
    bytes[START..START + 4].copy_from_slice(&0xe12f_ff33_u32.to_le_bytes());
    let mut app = ui(&bytes);
    code(&mut app, START);
    let rows = screen(&mut app, 100, 25);
    let row = rows.lines().find(|row| row.contains("33FF2FE1")).unwrap();
    assert!(!row.contains("blx"), "{rows}");
}

#[test]
fn a_file_without_a_header_has_the_addresses_that_the_user_gives() {
    // BL to the last halfword, and the first half of another one.
    let mut app = ui(&[0x00, 0xf0, 0x00, 0xf8, 0x70, 0x47, 0x00, 0xf0]);
    thumb(&mut app);
    key(&mut app, KeyCode::F(5));
    key(&mut app, KeyCode::F(4));
    for digit in "3000000".chars() {
        key(&mut app, KeyCode::Char(digit));
    }
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Enter);
    app.dispatch(Command::SetMode(ViewMode::Code));
    let rows = screen(&mut app, 80, 25);
    for row in ["bl         .003000004 --↓1", "1bx          lr", "#TRUNC"] {
        assert!(has_row(&rows, row), "{row}: {rows}");
    }
}

#[test]
fn a_header_without_the_fixed_bytes_needs_the_name_of_the_plugin() {
    let mut bytes = image();
    bytes[0xb2] = 0;
    sign(&mut bytes);
    let mut app = ui(&bytes);
    let plain = screen(&mut app, 80, 25);
    assert!(!plain.lines().next().unwrap().contains(" GBA "), "{plain}");
    app.dispatch(Command::SetAddressMap("gba.bus".parse().unwrap()));
    let hex = screen(&mut app, 80, 25);
    assert!(hex.contains(".08000000:  2E 00 00 EA"), "{hex}");
}
