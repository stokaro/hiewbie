//! The keys and the pages without an editor. The terminal tests of hiewbie
//! check the same workflow with the cells on the screen.

use super::{Key, Panel, Reply, View};
use crate::tests::{Bytes, PROFILE, images};

struct App {
    panel: Panel,
    source: Bytes,
    view: View,
    reply: Reply,
}

impl App {
    fn new(bytes: Vec<u8>) -> Self {
        let mut app = Self {
            panel: Panel::default(),
            source: Bytes(bytes),
            view: View {
                columns: 80,
                rows: 25,
                cursor: 0,
                bank: None,
            },
            reply: Reply::default(),
        };
        app.reply = app.panel.open(&mut app.source, app.view);
        app
    }

    fn press(&mut self, key: Key) -> &mut Self {
        self.reply = self.panel.press(&mut self.source, self.view, key);
        if let Some(bank) = self.record("A bank 0 ") {
            self.view.bank = Some(bank.parse().unwrap());
            self.reply = self.panel.press(&mut self.source, self.view, Key::Redraw);
        }
        self
    }

    fn keys(&mut self, text: &str) -> &mut Self {
        for character in text.chars() {
            self.press(Key::Char(character));
        }
        self
    }

    fn profile(&mut self) -> &mut Self {
        self.press(Key::Function(9)).press(Key::Function(10));
        self.press(Key::Answer(super::PROMPT_PROFILE, PROFILE.to_vec()))
    }

    /// The rest of the first record that starts with `prefix`.
    fn record(&self, prefix: &str) -> Option<String> {
        self.reply
            .text
            .lines()
            .find_map(|line| line.strip_prefix(prefix))
            .map(ToOwned::to_owned)
    }

    fn records(&self, prefix: &str) -> Vec<&str> {
        self.reply
            .text
            .lines()
            .filter_map(|line| line.strip_prefix(prefix))
            .collect()
    }

    #[track_caller]
    fn shows(&mut self, text: &str) -> &mut Self {
        assert!(
            self.reply.text.contains(text),
            "{text}\n{}",
            self.reply.text
        );
        self
    }
}

#[test]
fn the_header_has_its_keys_and_every_child_returns_to_it() {
    let mut app = App::new(images::homebrew());
    let header = app.reply.text.clone();
    app.shows("W dialog 74 18 \n")
        .shows("NES 2.0 cartridge")
        .shows(" 2 Reset         0000800C   $C100   FO 00004110  PRG 1 fixed");
    assert_eq!(
        app.records("K "),
        [
            "2 Flags|Show the cartridge flags",
            "3 Edit|Inspect header bytes and review individual fields",
            "4 GoHdr|Go to the cartridge signature in the current mode",
            "5 Entry|Go to RESET in the current mode",
            "6 Banks|Inspect physical banks and CPU or PPU windows",
            "7 Tiles|Browse CHR-ROM tiles",
            "9 Assets|Browse the resource list or load a profile",
            "10 Dir|Browse cartridge records and vector sources",
            "12 Resour|Open resources with the PE resource key",
        ]
    );
    for slot in [2, 3, 6, 7, 9, 10, 12] {
        app.press(Key::Function(slot));
        assert_ne!(app.reply.text, header, "F{slot}");
        app.press(Key::Escape);
        assert_eq!(app.reply.text, header, "F{slot}");
    }
    app.press(Key::Escape);
    assert_eq!(app.record("A "), Some("close".into()));
    app.view.columns = 96;
    app.press(Key::Redraw)
        .shows("K 9 |Browse the resource list");
}

#[test]
fn a_narrow_header_puts_its_columns_one_under_the_other() {
    let mut app = App::new(images::homebrew());
    app.view.columns = 60;
    app.view.rows = 40;
    app.press(Key::Redraw).shows("W dialog 74 24 \n");
    let rows = app.records("T plain ");
    assert_eq!(rows[0], format!("Format{:>48}", "NES 2.0 cartridge"));
    assert_eq!(rows[1], format!("Board{:>49}", "NROM"));
    assert_eq!(rows[11], format!("CHR banks{:>45}", "1 x 8K"));
    assert!(rows[12].starts_with(" Section"));
}

#[test]
fn vectors_and_entry_keep_the_mode_and_decode_changes_it() {
    let mut app = App::new(images::homebrew());
    for (key, action) in [
        (Key::Function(5), "address 49408 keep"),
        (Key::Enter, "address 49408 keep"),
        (Key::Char('d'), "address 49408 code"),
        (Key::Char('1'), "address 49664 keep"),
        (Key::Char('3'), "address 49920 keep"),
        (Key::Function(4), "offset 0 keep"),
    ] {
        app.press(key.clone());
        assert_eq!(app.record("A "), Some(action.into()), "{key:?}");
    }
    let mut ux = App::new(images::uxrom(3));
    ux.press(Key::Char('1'))
        .shows("X Vector target is unresolved for this bank context");
    let mut cut = images::homebrew();
    cut.truncate(0x800b);
    App::new(cut)
        .press(Key::Function(5))
        .shows("X Vector bytes are unavailable");
}

#[test]
fn bank_keys_select_only_what_the_board_switches() {
    let mut app = App::new(images::uxrom(3));
    app.press(Key::Function(6))
        .shows("CPU $8000-BFFF   PRG    -    unresolved");
    app.keys("p").shows("CPU $8000-BFFF   PRG    0    selected");
    app.keys("p").shows("CPU $8000-BFFF   PRG    1    selected");
    app.shows("R 1 selected        1  00004010   16384     $8000 selected");
    app.keys("pp").shows("PRG    0    selected");
    app.press(Key::End).press(Key::Enter);
    app.shows("CPU $8000-BFFF   PRG    2    selected");
    app.keys("c")
        .shows("X CHR bank is unavailable in this mapper profile");
    app.press(Key::Right)
        .shows("T plain  No physical CHR-ROM banks");

    // A bank without bytes in the file cannot be chosen.
    let mut cut = images::uxrom(4);
    cut.truncate(images::HEADER + images::PRG_BANK);
    let mut app = App::new(cut);
    app.press(Key::Function(6)).keys("pp");
    assert_eq!(app.view.bank, Some(0));
    app.press(Key::Down)
        .press(Key::Enter)
        .shows("X PRG bank 1 has no bytes in this file");
}

#[test]
fn a_cnrom_bank_opens_its_tiles_and_a_tile_needs_one() {
    let mut app = App::new(images::cnrom(2));
    app.press(Key::Function(7))
        .shows("Select a CNROM CHR bank first");
    app.keys("1").shows("X Select a CNROM CHR bank first");
    app.press(Key::Function(6)).press(Key::Right);
    app.press(Key::Down).press(Key::Enter);
    assert_eq!(app.view.bank, Some(1));
    app.shows(" CHR bank 1    Tile 000 / 511     FO 0000A010    16 bytes");
    app.press(Key::Escape).shows("PPU $0000-1FFF   CHR    1");
}

#[test]
fn a_painted_pixel_becomes_a_reviewed_change_of_both_planes() {
    let mut app = App::new(images::homebrew());
    app.press(Key::Function(6)).press(Key::Tab).shows("[1] 1 ");
    app.keys("3");
    assert_eq!(app.records("E "), ["32784 F0", "32792 8F"]);
    assert_eq!(
        app.records("Q "),
        [
            " Review pixel (0,0): 1 -> 3",
            " L 00008010  F0 -> F0    H 00008018  0F -> 8F",
        ]
    );
    assert_eq!(app.record("A "), Some("offset 32792 hex".into()));
    assert_eq!(app.record("N "), Some("NES edit staged".into()));
    app.shows("[3] 1 ");
    // A discarded review shows the stored tile again.
    app.press(Key::Redraw).shows("[1] 1 ");
    assert!(app.records("E ").is_empty());
}

#[test]
fn tiles_go_to_exact_ranges() {
    let mut app = App::new(images::homebrew());
    app.press(Key::Function(7)).press(Key::End).press(Key::Down);
    app.shows("Tile 511 / 511");
    for (key, action) in [
        (Key::Char('l'), "offset 40961 hex"),
        (Key::Char('h'), "offset 40969 hex"),
        (Key::Function(2), "mark 40960 16"),
        (Key::Function(4), "offset 40960 hex"),
    ] {
        app.press(key.clone());
        assert_eq!(app.record("A "), Some(action.into()), "{key:?}");
    }
    app.keys("[").shows("Tile 510").press(Key::PageUp);
    app.shows("Tile 502").keys("]").shows("Tile 503");
}

#[test]
fn header_fields_take_a_choice_or_a_number() {
    let mut app = App::new(images::homebrew());
    app.press(Key::Function(3));
    app.shows("U 3 Edit|This byte is for inspection only");
    app.shows("R 0 selected 00000000: Signature / N");
    app.keys("m").press(Key::Function(3));
    app.shows("W list 26 6  Mirroring \nR 0 plain Horizontal\nR 1 selected Vertical\n");
    assert!(app.records("K ").is_empty());
    app.press(Key::Escape).press(Key::Enter).press(Key::Up);
    app.press(Key::Enter);
    assert_eq!(app.records("E "), ["6 00"]);
    app.shows("Q  Review Mirroring FO 6: 01 -> 00\n");
    assert_eq!(app.record("A "), Some("offset 6 hex".into()));

    app.keys("t=");
    assert_eq!(
        app.record("I "),
        Some(format!("{} text 76  Timing |Value|0", super::PROMPT_HEADER))
    );
    let answer = |text: &str| Key::Answer(super::PROMPT_HEADER, text.as_bytes().to_vec());
    app.press(answer("4"))
        .shows("X NES header field or value cannot be edited safely");
    app.press(answer("x")).shows("X Invalid header value");
    app.press(answer("1"));
    assert_eq!(app.records("E "), ["12 01"]);
    app.press(Key::Home).press(Key::Tab);
    app.shows("X This header byte is for inspection only");
    app.press(Key::Enter);
    assert_eq!(app.record("A "), Some("offset 0 hex".into()));
}

#[test]
fn a_profile_stays_until_its_bytes_change() {
    let mut app = App::new(images::homebrew());
    app.press(Key::Function(9))
        .shows("No asset profile selected");
    app.shows("U 3 Edit|Load a profile first");
    app.press(Key::Escape).profile().shows("Asset 1/5");
    app.shows("R 3 plain 00004510       6      1  Text bytes           message");
    app.press(Key::Answer(super::PROMPT_PROFILE, b"{}".to_vec()))
        .shows("X Invalid NES asset profile")
        .shows("Asset 1/5");
    app.reply = app.panel.open(&mut app.source, app.view);
    app.press(Key::Function(9)).shows("Asset 1/5");
    app.source.0[0x4410] = 0;
    app.press(Key::Redraw).shows("No asset profile selected");
}

#[test]
fn a_text_resource_edits_one_byte_and_stores_all() {
    let mut app = App::new(images::homebrew());
    app.profile().press(Key::Select(3)).press(Key::Enter);
    app.shows("W table 76 21  message    raw text bytes ");
    app.press(Key::Right).shows("Byte 00004511 = 45");
    app.shows("T plain  000  HELLO.\nS 7 8 selected\n");
    app.press(Key::Function(3));
    assert_eq!(
        app.record("I "),
        Some(format!(
            "{} text 36  Resource byte |00004511|45",
            super::PROMPT_ASSET_BYTE
        ))
    );
    let answer = |text: &str| Key::Answer(super::PROMPT_ASSET_BYTE, text.as_bytes().to_vec());
    app.press(answer("41"));
    assert_eq!(app.records("E "), ["17681 41"]);
    app.shows("Q  Review asset FO 00004511: 45 -> 41\nQ  message\n");
    app.press(answer("0=0x4a"));
    assert_eq!(app.records("E "), ["17680 4A"]);
    app.press(answer("6=00"))
        .shows("X NES asset byte is outside the declared resource");
    app.press(answer("")).shows("X Invalid hexadecimal byte");
    app.press(Key::Function(9));
    app.shows(&format!(
        "I {} store 70  Store resource ||NES_00004510.bin\n",
        super::PROMPT_STORE
    ));
    assert_eq!(app.reply.derived, b"HELLO\0");
    app.press(Key::Stored(super::PROMPT_STORE));
    app.shows("M Exported 6 raw bytes\n");
    assert!(app.reply.derived.is_empty());
}

#[test]
fn an_encoded_resource_is_for_viewing_and_stores_its_output() {
    let mut app = App::new(images::homebrew());
    app.profile().press(Key::End).press(Key::Enter);
    app.shows(" RLE pairs   6 decoded bytes   View only");
    app.shows("T selected  000  41 41 41 42 42 43\n");
    app.shows("U 3 Edit|No inverse for this transformation");
    app.keys("e")
        .shows("X RLE edit unavailable without a qualified inverse");
    app.view.columns = 26;
    app.press(Key::Down);
    app.shows("T plain  000  41 41 41 42\nT selected  004  42 43\n");
    app.keys("s").shows(" Store decoded bytes ");
    assert_eq!(app.reply.derived, b"AAABBC");
    app.press(Key::Stored(super::PROMPT_STORE))
        .shows("M Exported 6 decoded bytes");
}

#[test]
fn pointers_and_cells_lead_to_their_bytes() {
    let mut app = App::new(images::homebrew());
    app.profile().press(Key::Open(2));
    app.shows("R 0 selected     0   00004C30   $C500   FO 00004510  PRG 1 fixed");
    app.press(Key::Open(1));
    assert_eq!(app.record("A "), Some("address 51200 hex".into()));
    app.keys("a").shows("X Select a nametable cell first");
    app.press(Key::Escape).press(Key::Home).press(Key::Enter);
    for key in [Key::Right, Key::Right, Key::Down, Key::Down] {
        app.press(key);
    }
    app.shows(" Cell (2,2): tile 01, palette 3   G 00004852   A 00004BD0");
    app.keys("a");
    assert_eq!(app.record("A "), Some("offset 19408 hex".into()));
    app.press(Key::Enter);
    assert_eq!(app.record("A "), Some("offset 18514 hex".into()));
    app.keys(" ")
        .shows("X No background palette and pattern table declared for this map");
}

#[test]
fn a_background_cell_opens_its_tile_with_the_declared_colors() {
    let text = std::str::from_utf8(PROFILE).unwrap().trim_end();
    let rgb = (0..64).map(|i| format!("[{i},0,0]")).collect::<Vec<_>>();
    let background = format!(
        "{},\"preview_rgb\":[{}],\"backgrounds\":[{{\"nametable\":\"nametable\",\
         \"palette\":\"palette\",\"chr_bank\":0,\"pattern_table\":0}}]}}",
        text.strip_suffix('}').unwrap(),
        rgb.join(",")
    );
    let mut app = App::new(images::homebrew());
    app.press(Key::Function(9));
    app.press(Key::Answer(super::PROMPT_PROFILE, background.into_bytes()));
    app.press(Key::Enter).press(Key::Right).keys(" ");
    app.shows(" Palette    palette   (preview RGB)");
    app.shows(" Cell (1,0)    Tile 01    CHR 0   Pattern FO 00008020");
    let preview = app.reply.text.clone();
    app.press(Key::Function(7)).shows("Tile 001 / 511");
    app.shows(" Preview from palette   Palette FO 00004C10");
    app.press(Key::Escape);
    assert_eq!(app.reply.text, preview);
}

#[test]
fn structures_follow_the_selected_bank() {
    let mut app = App::new(images::uxrom(3));
    app.press(Key::Function(10)).press(Key::End);
    app.shows("U").press(Key::Enter);
    app.shows("M No mapped destination. R opens the source bytes");
    app.keys("r");
    assert_eq!(app.record("A "), Some("offset 49166 hex".into()));
    app.press(Key::Up).press(Key::Up).press(Key::Enter);
    app.shows("M No mapped destination");
    app.view.bank = Some(1);
    app.press(Key::Redraw)
        .shows("NMI vector                 0000C00A     00004010     1");
    app.press(Key::Enter);
    assert_eq!(app.record("A "), Some("offset 16400 hex".into()));
}

#[test]
fn notes_change_in_place_and_wrap_inside_the_window() {
    let mut bytes = images::homebrew();
    bytes[10] |= 0x70;
    bytes[15] = 0x80;
    bytes.truncate(0x800e);
    let mut app = App::new(bytes);
    app.shows("Note 1/4  NES 2.0 declares NVRAM");
    app.press(Key::Down)
        .shows("Note 2/4")
        .shows("are preserved");
    app.press(Key::End).shows("Note 4/4");
    app.press(Key::Down).shows("Note 4/4");
    app.press(Key::Function(3)).press(Key::Escape);
    app.shows("Note 4/4").press(Key::Home).shows("Note 1/4");
    app.reply = app.panel.open(&mut app.source, app.view);
    app.shows("Note 1/4");
}

#[test]
fn any_size_of_the_screen_gives_a_reply_within_its_limits() {
    for bytes in [images::homebrew(), images::uxrom(3), images::cnrom(2)] {
        let mut app = App::new(bytes);
        app.profile();
        for (columns, rows) in [(0, 0), (1, 1), (9, 5), (26, 15), (80, 25), (300, 200)] {
            (app.view.columns, app.view.rows) = (columns, rows);
            for page in [2, 3, 6, 7, 9, 10] {
                app.reply = app.panel.open(&mut app.source, app.view);
                app.press(Key::Function(page));
                for item in 0..5 {
                    app.press(Key::Select(item)).press(Key::Enter);
                    app.press(Key::End).press(Key::Escape);
                }
                let text = &app.reply.text;
                assert!(text.len() < 64 * 1024, "{columns}x{rows} F{page}");
                assert!(text.lines().all(|line| line.chars().count() < 280));
            }
        }
    }
}
