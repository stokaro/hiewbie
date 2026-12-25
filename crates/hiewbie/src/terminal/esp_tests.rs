//! The Xtensa plugin in the terminal: the segments and the code of generated ESP
//! application images, the F8 screens and the other images of a flash memory.

use super::*;

use esp_images::{
    ENTRY_OFFSET, FLASH_OFFSET, LITERAL_OFFSET, LOCAL_OFFSET, esp32, esp32c3, esp32s3_flash,
    esp8266,
};

fn load(app: &mut Ui<MemorySource>, name: &str) {
    let package = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins")
        .join(name)
        .join(name)
        .with_extension("hxe");
    extensions_tests::load(app, &package);
    super::key(app, KeyCode::Esc);
}

/// An editor in Hex with the packaged plugin loaded.
fn ui(bytes: &[u8]) -> Ui<MemorySource> {
    let mut app = super::ui(bytes);
    load(&mut app, "xtensa");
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

/// The entry point in Code.
fn entry(app: &mut Ui<MemorySource>) {
    app.dispatch(Command::GotoEntry);
    app.dispatch(Command::SetMode(ViewMode::Code));
}

fn has_row(screen: &str, row: &str) -> bool {
    screen.lines().any(|line| line.trim_end().ends_with(row))
}

fn title(screen: &str) -> &str {
    screen.lines().next().unwrap()
}

#[test]
fn an_esp32_image_opens_at_its_entry_point_with_the_addresses_of_its_segments() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&esp32());
        let hex = screen(&mut app, width, height);
        assert!(title(&hex).contains(" ESP "), "{hex}");
        for row in [
            " 00000010:  00 8F 01 00",
            ".3FFB0000:  05 00 00 00",
            ".40080000:  00 00 FB 3F",
            " 00000070:  00 00 00 00",
            ".400D0020:  36 41 00 22",
        ] {
            assert!(hex.contains(row), "{row}: {hex}");
        }
        app.dispatch(Command::GotoEntry);
        assert_eq!(app.editor.cursor().get(), ENTRY_OFFSET as u64);
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.editor.mode(), ViewMode::Code);
        let rows = screen(&mut app, width, height);
        assert!(title(&rows).contains(" XTEN "), "{rows}");
        assert!(rows.contains(".40080008: 364100 "), "{rows}");
        for row in [
            "entry       a1,32",
            "l32r        a2,0x40080000 --↑1",
            "l32i.n      a3,a2,0",
            "call8      .04008002C --↓2",
            "l32r        a8,0x40080004 --↑3",
            // The register is not known, and the ROM is not in the file.
            "callx8      a8",
            "call8       0x40008534",
            "beqz.n      a10,.040080023 --↓4",
            "loop        a3,.040080023 --↓4",
            "4mul.s       f1,f2,f3",
            "call8      .0400D0028 --↓5",
            "6j          .040080029 --↑6",
            "2entry       a1,32",
            "bnez        a2,.040080029 --↑6",
            "retw.n",
            // The two bytes behind the code are no instruction.
            "#TRUNC",
            "db 0x18 ; Header of segment 2",
        ] {
            assert!(has_row(&rows, row), "{row}: {rows}");
        }
    }
}

#[test]
fn a_call_and_a_literal_load_follow_their_targets_and_return() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&esp32());
        entry(&mut app);
        let start = screen(&mut app, width, height);
        // Enter changes the view in Code, as in HIEW. The key of a row follows
        // its target.
        for (digit, target, address) in [
            ('2', LOCAL_OFFSET, ".4008002C"),
            ('5', FLASH_OFFSET + 8, ".400D0028"),
        ] {
            key(&mut app, KeyCode::Char(digit));
            assert_eq!(app.editor.cursor().get(), target as u64);
            assert_eq!(app.editor.mode(), ViewMode::Code);
            let rows = screen(&mut app, width, height);
            assert!(title(&rows).contains(address), "{rows}");
            assert!(rows.contains(&format!("{address}: 364100 ")), "{rows}");
            key(&mut app, KeyCode::Backspace);
            assert_eq!(screen(&mut app, width, height), start);
        }
        // Data opens in Hex.
        key(&mut app, KeyCode::Char('1'));
        assert_eq!(app.editor.cursor().get(), LITERAL_OFFSET as u64);
        assert_eq!(app.editor.mode(), ViewMode::Hex);
        let hex = screen(&mut app, width, height);
        assert!(hex.contains(".40080000:  00 00 FB 3F"), "{hex}");
        key(&mut app, KeyCode::Backspace);
        assert_eq!(screen(&mut app, width, height), start);
        // `call8` of the ROM and `callx8` have no target in the file.
        for offset in [0x49, 0x46] {
            app.dispatch(Command::Goto(FileOffset::new(offset)));
            let _ = app.editor.code_rows(1).unwrap();
            assert!(app.editor.dispatch(Command::FollowBranch(1)).is_err());
            assert_eq!(app.editor.cursor().get(), offset);
        }
    }
}

#[test]
fn an_esp8266_image_has_the_instructions_of_its_chip() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&esp8266());
        // The program behind the boot loader is on the screen.
        entry(&mut app);
        assert_eq!(app.editor.cursor().get(), 0x1028);
        let rows = screen(&mut app, width, height);
        assert!(rows.contains(".40100008: 12C1F0 "), "{rows}");
        for row in [
            "addi        a1,a1,-16",
            "l32r        a2,0x40100000 --↑1",
            "call0      .040100020 --↓2",
            "callx0      a0",
            "2l32i.n      a2,a2,0",
            "#UNK ; Windowed Register Option",
        ] {
            assert!(has_row(&rows, row), "{row}: {rows}");
        }
        // Another chip in the Ctrl+A list has the option.
        control(&mut app, KeyCode::Char('a'));
        let list = screen(&mut app, width, height);
        assert!(list.contains("║ Auto         xtensa.xtensa ║"), "{list}");
        assert!(list.contains("║ CPU   auto, ESP8266, LX106 ║"), "{list}");
        for chip in ["ESP8266, LX106", "ESP32, LX6"] {
            key(&mut app, KeyCode::F(6));
            let list = screen(&mut app, width, height);
            assert!(list.contains(&format!(" {chip} ║")), "{list}");
        }
        key(&mut app, KeyCode::Esc);
        let rows = screen(&mut app, width, height);
        assert!(has_row(&rows, "entry       a1,32"), "{rows}");
    }
}

#[test]
fn code_of_the_esp32_s3_shows_its_vector_instructions() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&esp32s3_flash());
        entry(&mut app);
        assert_eq!(app.editor.cursor().get(), 0x1_0028);
        let rows = screen(&mut app, width, height);
        // The longest instruction needs more than 80 columns.
        let long = "ee.vmulas.s16.qacc.ldbc.incp.qup q3,a2,q0,q1,q4";
        let long = if width == 80 {
            long.to_owned()
        } else {
            format!("{long},q5")
        };
        for row in [
            "ee.vld.128.ip q0,a2,16",
            &long,
            "ee.set_bit_gpio_out 3",
            "l32r        a8,0x40374004 --↑2",
            "salt        a2,a2,a3",
        ] {
            assert!(has_row(&rows, row), "{row}: {rows}");
        }
        assert!(rows.contains(".40374011: 2E08CDE1 "), "{rows}");
        assert!(rows.contains(".40374015: 344075 "), "{rows}");
    }
}

#[test]
fn f8_shows_the_header_and_a_wrong_checksum() {
    let mut bytes = esp32();
    let sum = *bytes.last().unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&bytes);
        key(&mut app, KeyCode::F(8));
        let header = screen(&mut app, width, height);
        for text in [
            "═ ESP application image ═",
            "║ 00000001  Segments         04           4  ",
            "║ 00000004  Entry point      08 00 08 40  40080008  ",
            "║ 0000000C  Chip             00 00        ESP32  ",
            "║!000000AF  Checksum         00           WRONG, the segments give 01",
            "║ Image  0, the file has 1 ",
            "║ Bytes  00000000-000000AF, 176 bytes ",
        ] {
            assert!(header.contains(text), "{text}: {header}");
        }
        assert_eq!(sum, 1);
        // F5 goes to the entry point, and Code decodes it.
        key(&mut app, KeyCode::F(5));
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.cursor().get(), ENTRY_OFFSET as u64);
        key(&mut app, KeyCode::Enter);
        let rows = screen(&mut app, width, height);
        assert!(has_row(&rows, "entry       a1,32"), "{rows}");
    }
}

#[test]
fn the_segment_table_leads_to_the_bytes_of_a_segment() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&esp32());
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(6));
        let table = screen(&mut app, width, height);
        for text in [
            "╔   No  Offset    Size      Addresses          Memory ═",
            "║    0  00000020  00000008  3FFB0000-3FFB0007  DRAM  ",
            "║    1  00000030  00000038  40080000-40080037  IRAM  ",
            "║    2  00000070  00000018  00000000-00000017  padding  ",
            "║    3  00000090  00000010  400D0020-400D002F  IROM  ",
            "╚ ESP32  1/4 ═",
        ] {
            assert!(table.contains(text), "{text}: {table}");
        }
        for _ in 0..3 {
            key(&mut app, KeyCode::Down);
        }
        let table = screen(&mut app, width, height);
        assert!(table.contains("╚ ESP32  4/4 ═"), "{table}");
        key(&mut app, KeyCode::Enter);
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.cursor().get(), FLASH_OFFSET as u64);
        let hex = screen(&mut app, width, height);
        assert!(title(&hex).contains(".400D0020"), "{hex}");
    }
}

#[test]
fn the_image_table_changes_the_image_on_the_screen() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&esp32s3_flash());
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(7));
        let table = screen(&mut app, width, height);
        for text in [
            "╔   No  Offset    Size      Entry     Chip ═",
            "║    0  00000000  00000030  403C8700  ESP32-S3  ",
            "║ *  1  00010000  00000060  40374008  ESP32-S3  ",
            "╚ 2/2 ═",
        ] {
            assert!(table.contains(text), "{text}: {table}");
        }
        // F5 goes to the entry point in the selected row, although the addresses are
        // those of the other image.
        key(&mut app, KeyCode::Up);
        key(&mut app, KeyCode::F(5));
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.cursor().get(), 0x20);
        assert_eq!(app.editor.mode(), ViewMode::Hex);
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(7));
        key(&mut app, KeyCode::Up);
        key(&mut app, KeyCode::Enter);
        let header = screen(&mut app, width, height);
        assert!(header.contains("║ Image  0, the file has 2 "), "{header}");
        assert!(header.contains("00 87 3C 40  403C8700 "), "{header}");
        key(&mut app, KeyCode::F(5));
        assert_eq!(app.editor.cursor().get(), 0x20);
        key(&mut app, KeyCode::Enter);
        let rows = screen(&mut app, width, height);
        assert!(rows.contains(".403C8700: 364100 "), "{rows}");
        key(&mut app, KeyCode::Down);
        let rows = screen(&mut app, width, height);
        assert!(has_row(&rows, "1j          .0403C8703 --↑1"), "{rows}");
        // The editor's own list has the same images.
        app.key(KeyEvent::new(KeyCode::F(8), KeyModifiers::SHIFT));
        let banks = screen(&mut app, width, height);
        assert!(
            banks.contains("  *    0  ESP32-S3 at 00000000h "),
            "{banks}"
        );
        assert!(
            banks.contains("       1  ESP32-S3 at 00010000h "),
            "{banks}"
        );
    }
}

#[test]
fn an_image_of_a_risc_v_chip_waits_for_the_decoder_that_the_user_selects() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&esp32c3());
        let hex = screen(&mut app, width, height);
        assert!(hex.contains(".40380000:  81 20 01 A0"), "{hex}");
        load(&mut app, "riscv");
        entry(&mut app);
        let rows = screen(&mut app, width, height);
        assert!(!title(&rows).contains(" XTEN "), "{rows}");
        control(&mut app, KeyCode::Char('a'));
        key(&mut app, KeyCode::Char('8'));
        // The chip has registers of 32 bits, which the decoder has to know: the same
        // bytes are no call for the other processors.
        for cpu in ["RV64GC", "RV32GC"] {
            key(&mut app, KeyCode::Char('c'));
            let list = screen(&mut app, width, height);
            assert!(list.contains(&format!(" {cpu} ║")), "{list}");
        }
        key(&mut app, KeyCode::Enter);
        let rows = screen(&mut app, width, height);
        assert!(title(&rows).contains(" RISC "), "{rows}");
        assert!(rows.contains(".40380000: 8120 "), "{rows}");
        assert!(has_row(&rows, "jal        .040380040 --↓1"), "{rows}");
        key(&mut app, KeyCode::Char('1'));
        assert_eq!(app.editor.cursor().get(), 0x60);
        let rows = screen(&mut app, width, height);
        assert!(has_row(&rows, "addi        a0,a0,1"), "{rows}");
    }
}

#[test]
fn code_without_a_header_has_the_addresses_that_the_user_gives() {
    // `call8` of the function behind it, `retw.n`, the function and two bytes of
    // another instruction.
    let code = [
        0x25, 0x00, 0x00, 0x1d, 0xf0, 0x36, 0x41, 0x00, 0x36, 0x41, 0x00, 0x1d, 0xf0, 0xa5, 0x01,
    ];
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&code);
        control(&mut app, KeyCode::Char('a'));
        key(&mut app, KeyCode::Char('7'));
        key(&mut app, KeyCode::F(4));
        for digit in "40081003".chars() {
            key(&mut app, KeyCode::Char(digit));
        }
        key(&mut app, KeyCode::Enter);
        key(&mut app, KeyCode::Enter);
        app.dispatch(Command::SetMode(ViewMode::Code));
        let rows = screen(&mut app, width, height);
        assert!(rows.contains(".40081003: 250000 "), "{rows}");
        for row in ["call8      .040081004 --↓1", "retw.n", "#TRUNC"] {
            assert!(has_row(&rows, row), "{row}: {rows}");
        }
    }
}

#[test]
fn without_the_plugin_no_list_has_the_decoder() {
    let mut app = super::ui(&esp32());
    app.dispatch(Command::SetMode(ViewMode::Hex));
    let plain = screen(&mut app, 80, 25);
    assert!(!title(&plain).contains(" ESP "), "{plain}");
    assert!(plain.contains("00000020:  05 00 00 00"), "{plain}");
    control(&mut app, KeyCode::Char('a'));
    assert!(!screen(&mut app, 80, 25).contains("xtensa"));
    let mut app = ui(&esp32());
    control(&mut app, KeyCode::Char('a'));
    let list = screen(&mut app, 80, 25);
    assert!(list.contains("║ Auto         xtensa.xtensa ║"), "{list}");
    assert!(list.contains("║ xtensa.xtensa       Xtensa ║"), "{list}");
    assert!(list.contains("║ CPU       auto, ESP32, LX6 ║"), "{list}");
}

#[test]
fn an_edited_header_can_take_the_addresses_and_give_them_back() {
    let mut app = ui(&esp32());
    let write = |app: &mut Ui<MemorySource>, offset, byte| {
        let document = app.editor.document_mut();
        document
            .overwrite(FileOffset::new(offset), &[byte])
            .unwrap();
        app.editor.refresh_analysis();
        screen(app, 80, 25)
    };
    let start = screen(&mut app, 80, 25);
    assert!(start.contains(".40080000:  00 00 FB 3F"), "{start}");
    // Without the magic number the file is only bytes. With a wrong number of segments
    // it is an image without addresses.
    let reason = "the map of xtensa has no range for this file";
    for (offset, wrong, right, reason) in [(0, 0, 0xe9, None), (1, 0, 4, Some(reason))] {
        let rows = write(&mut app, offset, wrong);
        assert!(!title(&rows).contains(" ESP "), "{rows}");
        assert!(rows.contains(" 00000030:  00 00 FB 3F"), "{rows}");
        assert_eq!(app.editor.address_map_problem(), reason);
        let rows = write(&mut app, offset, right);
        assert!(title(&rows).contains(" ESP "), "{rows}");
        assert!(rows.contains(".40080000:  00 00 FB 3F"), "{rows}");
    }
    entry(&mut app);
    let rows = screen(&mut app, 80, 25);
    assert!(has_row(&rows, "entry       a1,32"), "{rows}");
}

#[test]
fn rows_beside_file_offsets_have_the_offsets_of_their_targets() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&esp32());
        entry(&mut app);
        let start = screen(&mut app, width, height);
        let modifiers = KeyModifiers::ALT;
        app.key(KeyEvent::new(KeyCode::F(1), modifiers));
        let rows = screen(&mut app, width, height);
        assert!(rows.contains(" 00000038: 364100 "), "{rows}");
        for row in [
            "l32r        a2,000000030 --↑1",
            "call8       00000005C --↓2",
            // The ROM is not in the file.
            "call8       VA 040008534",
            "call8       000000098 --↓5",
        ] {
            assert!(has_row(&rows, row), "{row}: {rows}");
        }
        app.key(KeyEvent::new(KeyCode::F(1), modifiers));
        assert_eq!(screen(&mut app, width, height), start);
    }
}
