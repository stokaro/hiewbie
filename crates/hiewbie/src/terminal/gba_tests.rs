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

/// Move to `gba.thumb` in the Ctrl+A list.
fn thumb(app: &mut Ui<MemorySource>) {
    control(app, KeyCode::Char('a'));
    key(app, KeyCode::Char('8'));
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
            "ldr         r1,[008000104] --↓1",
            "adr         r2,0080000FD --↓2",
            "bx          r2",
            // The target is behind the end of the file.
            "b           008001000",
        ] {
            assert!(has_row(&rows, row), "{row}: {rows}");
        }
        app.dispatch(Command::Goto(FileOffset::new(0xf8)));
        let _ = app.editor.code_rows(1).unwrap();
        assert!(app.editor.dispatch(Command::FollowBranch(1)).is_err());
        assert_eq!(app.editor.cursor().get(), 0xf8);
    }
}

/// The rows of the plugin and of the built-in decoder with file offsets
/// (#1432).
#[test]
fn a_cartridge_shows_the_file_offset_of_its_operands_beside_file_offsets() {
    for built_in in [false, true] {
        let mut app = ui(&image());
        code(&mut app, START);
        if built_in {
            app.dispatch(Command::SetDecodeMode(Some(DecodeMode::Arm)));
        }
        let check = |app: &mut Ui<MemorySource>, expected: [&str; 3]| {
            let rows = screen(app, 100, 35);
            for row in expected {
                assert!(rows.contains(row), "{built_in} {row}: {rows}");
            }
        };
        // The target of the last branch is behind the end of the file.
        let outside = if built_in {
            ".008001000"
        } else {
            "VA 008001000"
        };
        let offsets = ["r1,[000000104]", "r2,0000000FD", outside];
        key(&mut app, KeyCode::F(3));
        assert!(app.editor.is_editing());
        check(&mut app, offsets);
        if built_in {
            // The assembler reads the number of the row.
            let source = "ldr r1,[104]";
            app.dispatch(Command::Goto(FileOffset::new(0xec)));
            let bytes = app.editor.assemble_patch_candidates(source).unwrap();
            assert_eq!(bytes[0], 0xe59f_1010_u32.to_le_bytes());
            app.dispatch(Command::Goto(FileOffset::new(START as u64)));
        }
        key(&mut app, KeyCode::Esc);
        app.dispatch(Command::ToggleFileOffsets);
        check(&mut app, offsets);
        app.dispatch(Command::SetDisplayBase(DisplayBaseRequest::Add(0x1000)));
        check(&mut app, ["r1,[000001104]", "r2,0000010FD", outside]);
    }
}

#[test]
fn thumb_code_follows_calls_and_bx_changes_the_state() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&image());
        code(&mut app, THUMB);
        thumb(&mut app);
        key(&mut app, KeyCode::Enter);
        let rows = screen(&mut app, width, height);
        assert!(rows.lines().next().unwrap().contains(" THUM "), "{rows}");
        for row in [
            "ldr         r1,[008000104] --↓1",
            "bl         .008000108 --↓2",
            "b          .008000102 --↑3",
            "2bx          pc --↓4",
            "mov         r8,r8",
        ] {
            assert!(has_row(&rows, row), "{row}: {rows}");
        }
        key(&mut app, KeyCode::Char('2'));
        assert_eq!(app.editor.cursor().get(), CALLED as u64);
        let rows = screen(&mut app, width, height);
        assert!(has_row(&rows, "bx          pc --↓1"), "{rows}");
        // BX PC leads to A32 code, and the return to Thumb code.
        key(&mut app, KeyCode::Char('1'));
        assert_eq!(app.editor.cursor().get(), 0x10c);
        let rows = screen(&mut app, width, height);
        assert!(rows.lines().next().unwrap().contains(" ARM "), "{rows}");
        assert!(rows.contains(".0800010C: 1EFF2FE1"), "{rows}");
        assert!(has_row(&rows, "bx          lr"), "{rows}");
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), CALLED as u64);
        let rows = screen(&mut app, width, height);
        assert!(rows.lines().next().unwrap().contains(" THUM "), "{rows}");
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

#[test]
fn the_rows_read_like_those_of_the_built_in_armv4t_decoder() {
    let table = include_str!("../../../../tests/fixtures/armv4t-decode.tsv");
    let mut compared = 0;
    for (decoder, mode) in [("arm", DecodeMode::Arm), ("thumb", DecodeMode::Thumb)] {
        let mut code = Vec::new();
        for line in table.lines().filter(|line| line.starts_with(decoder)) {
            let bytes = line.split('\t').nth(1).unwrap();
            // The built-in rows say `unsupported` for another version.
            if !line.ends_with('?') {
                let byte = |at| u8::from_str_radix(&bytes[at..at + 2], 16).unwrap();
                code.extend((0..bytes.len()).step_by(2).map(byte));
            }
        }
        let rows = |name: Option<&str>| {
            let mut app = ui(&code);
            let base = VirtualAddress::new(0x0800_0000);
            let mode = name.map_or(mode, |name| name.parse().unwrap());
            for command in [
                Command::SetRawBase(base),
                Command::SetDecodeMode(Some(mode)),
                Command::SetArmRevision(name.is_none().then_some(ArmRevision::V4T)),
                Command::SetMode(ViewMode::Code),
            ] {
                app.dispatch(command);
            }
            listing(&mut app, code.len())
        };
        let ours = rows(Some(&format!("gba.{decoder}")));
        let built_in = rows(None);
        assert_eq!(ours.len(), built_in.len());
        for ((at, ours), (_, expected)) in ours.iter().zip(&built_in) {
            assert_eq!(ours, expected, "{decoder} {at:x}");
            compared += 1;
        }
    }
    assert!(compared > 1_450, "{compared}");
}

/// The keys too: two loads of one literal share one, and a target outside the
/// cartridge has none.
#[test]
fn the_keys_are_those_of_the_built_in_armv4t_decoder() {
    let mut image = image();
    let code: [u32; 8] = [
        0xe59f_0010, // ldr r0,[080000118]
        0xe59f_100c, // ldr r1,[080000118]
        0xe59f_200c, // ldr r2,[08000011C]
        0xea00_0002, // b 08000011C
        0xeaff_fffa, // b 080000100
        0xea00_03fe, // b outside the file
        0x0203_0405,
        0xe12f_ff1e, // bx lr
    ];
    for (index, word) in code.into_iter().enumerate() {
        image[0x100 + 4 * index..][..4].copy_from_slice(&word.to_le_bytes());
    }
    image.truncate(0x120);
    let rows = |mode: DecodeMode, revision| -> Vec<String> {
        let mut app = ui(&image);
        for command in [
            Command::SetDecodeMode(Some(mode)),
            Command::SetArmRevision(revision),
            Command::SetMode(ViewMode::Code),
            Command::Goto(FileOffset::new(0x100)),
        ] {
            app.dispatch(command);
        }
        app.top = 0x100;
        let shown = screen(&mut app, 140, 25);
        shown
            .lines()
            .skip(1)
            .take(6)
            // The plugin has no loaded value and no key behind it.
            .map(|row| row.split(" ;=").next().unwrap().trim_end().to_owned())
            .map(|row| row.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect()
    };
    let mut built_in = rows(DecodeMode::Arm, Some(ArmRevision::V4T));
    let plugin = rows("gba.arm".parse().unwrap(), None);
    // The rows of a plugin have no dot in front of a place outside the file.
    assert!(built_in[5].ends_with(" b .008001114"), "{built_in:#?}");
    built_in[5] = built_in[5].replace(" b .", " b ");
    assert_eq!(plugin, built_in);
    for (row, key) in [(0, "--↓1"), (1, "--↓1"), (2, "--↓2")] {
        assert!(plugin[row].ends_with(key), "{plugin:#?}");
    }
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
fn without_the_plugin_no_list_has_the_decoder() {
    let mut app = super::ui(&image());
    app.dispatch(Command::SetMode(ViewMode::Hex));
    let plain = screen(&mut app, 80, 25);
    assert!(!plain.lines().next().unwrap().contains(" GBA "), "{plain}");
    control(&mut app, KeyCode::Char('a'));
    assert!(!screen(&mut app, 80, 25).contains("gba."));
    let mut app = ui(&image());
    control(&mut app, KeyCode::Char('a'));
    let list = screen(&mut app, 80, 25);
    assert!(list.contains("║ gba.arm    ARM7TDMI ARMv4T ║"), "{list}");
    assert!(list.contains("║ gba.thumb   ARM7TDMI Thumb ║"), "{list}");
}

#[test]
fn a_file_without_a_header_has_the_addresses_that_the_user_gives() {
    // BL to the last halfword, and the first half of another one.
    let mut app = ui(&[0x00, 0xf0, 0x00, 0xf8, 0x70, 0x47, 0x00, 0xf0]);
    thumb(&mut app);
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
