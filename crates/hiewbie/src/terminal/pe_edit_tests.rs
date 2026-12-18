//! HIEW 8.63 cells for #889 on the images of `tests/fixtures/pe_header_edits.rs`.
use super::pe_header_edits as fixture;
use super::*;

/// The caption of each footer slot and whether it is active. The document
/// bar spreads its slots over a wide window under UI-008, so the slots are
/// found by their numbers rather than by HIEW's eight-cell positions.
fn footer(ui: &mut Ui<MemorySource>, width: u16, height: u16) -> Vec<(String, bool)> {
    let cells = screen_cells(ui, width, height);
    let y = height - 1;
    let text: Vec<String> = (0..width)
        .map(|x| cells[(x, y)].symbol().to_owned())
        .collect();
    let mut slots = Vec::new();
    let mut x = 0;
    while x < text.len() {
        let number = (slots.len() + 1).to_string();
        let end = x + number.len();
        if end <= text.len() && text[x..end].concat() == number {
            let caption: String = text[end..]
                .iter()
                .take_while(|cell| {
                    cell.chars().all(|ch| ch.is_ascii_alphabetic()) && !cell.is_empty()
                })
                .map(String::as_str)
                .collect();
            let active = cells[(end as u16, y)].fg == Color::Black;
            x = end + caption.len();
            slots.push((caption, active));
        } else {
            x += 1;
        }
    }
    slots
}

fn slots(captions: &[(&str, bool)]) -> Vec<(String, bool)> {
    captions
        .iter()
        .map(|&(caption, active)| (caption.to_owned(), active))
        .collect()
}

#[test]
fn summary_names_machines_like_hiew() {
    // HIEW 8.63 names the machines of its own list and shows any other
    // value in decimal, such as ARMNT (1C4h) and ARM64 (AA64h).
    for (bits, machine, name) in [
        (32, 0x01c4, "(452)"),
        (64, 0xaa64, "(43620)"),
        (64, 0x0200, "IA64"),
        (32, 0x014d, "Intel486"),
        (32, 0x0268, "M68K"),
        (32, 0x0601, "MPPC"),
        (64, 0x9041, "M32R"),
        (32, 0x0ebc, "(3772)"),
        (64, 0x5064, "(20580)"),
        (32, 0, "(0)"),
    ] {
        let image = fixture::image(bits, machine);
        let mut ui = ui(&image);
        key(&mut ui, KeyCode::F(8));
        let frame = screen(&mut ui, 80, 25);
        let row: String = frame
            .lines()
            .nth(6)
            .unwrap()
            .chars()
            .skip(5)
            .take(70)
            .collect();
        assert_eq!(
            row,
            format!("║ Count of sections              3 │ Machine {name:>23} ║"),
            "{machine:X}"
        );
        assert_unchanged(&mut ui, &image);
    }
}

#[test]
fn held_shift_layers_match_hiew() {
    // HIEW 8.63 with Shift pressed and released as separate key records.
    // Decode labels Shift+F1 DisAsm and Shift+F12 AddNam. Hex leaves F1
    // blank and adds F11 Jump. Text offers only F7 NextSr.
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    let held = |ui: &mut Ui<MemorySource>, width, height| {
        ui.update_held_modifiers(KeyModifiers::SHIFT, true);
        let bar = footer(ui, width, height);
        ui.update_held_modifiers(KeyModifiers::NONE, false);
        bar
    };
    let on = true;
    let off = false;
    let decode = [
        ("DisAsm", on),
        ("DelBlk", off),
        ("Insert", on),
        ("PrtBlk", off),
        ("CpyBlk", off),
        ("MovBlk", off),
        ("NextSr", on),
        ("", off),
        ("OffTbl", on),
        ("GoCurs", on),
    ];
    let mut hex = decode;
    hex[0] = ("", off);
    let hex = [&hex[..], &[("Jump", on), ("AddNam", on)]].concat();
    assert_eq!(held(&mut ui, 100, 35), slots(&hex));

    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(held(&mut ui, 80, 25), slots(&decode));
    let wide = [&decode[..], &[("", off), ("AddNam", on)]].concat();
    assert_eq!(held(&mut ui, 100, 35), slots(&wide));
    // The released layer returns to the Decode bar.
    assert_eq!(footer(&mut ui, 80, 25)[0], ("Help".to_owned(), true));

    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    let mut text = [("", off); 12];
    text[6] = ("NextSr", on);
    assert_eq!(held(&mut ui, 100, 35), slots(&text));
    assert_unchanged(&mut ui, &image);
}

/// The title context before the divider and the first two Decode rows.
fn decode_rows(ui: &mut Ui<MemorySource>, width: u16, height: u16) -> [String; 3] {
    let frame = screen(ui, width, height);
    let lines: Vec<&str> = frame.lines().collect();
    let title: String = lines[0]
        .split('│')
        .next()
        .unwrap()
        .chars()
        .rev()
        .take(26)
        .collect();
    let title: String = title.chars().rev().collect();
    [
        title,
        lines[1].trim_end().to_owned(),
        lines[2].trim_end().to_owned(),
    ]
}

#[test]
fn shift_f1_toggles_x86_and_arm_in_decode_like_hiew() {
    // HIEW 8.63 Shift+F1 in Decode keeps the width and switches between
    // x86 and ARM at each press: 32 bits decode ARM, 16 and 64 bits Thumb.
    // The title keeps the x86 width. Hex and Text leave Shift+F1 inert.
    let x86_32 = [
        ": 4D                             dec          ebp",
        ": 5A                             pop          edx",
    ];
    let arm = [
        ": 4D5A0000                       andeq r5, r0, sp, asr 20",
        ": 00000000                       andeq r0, r0, r0",
    ];
    let x86_64 = [
        ": 4D5A                           pop          r10",
        ": 0000                           add          [rax],al",
    ];
    let thumb = [
        ": 4D5A                           IT? ldrh r5, [r1, r1]",
        ": 0000                           movs r0, r0",
    ];
    let a64 = [
        ": 4D5A0000                       udf #0x5a4d",
        ": 00000000                       udf #0x0",
    ];
    let pe32 = "a32 PE .00400000";
    let pe64 = "a64 PE+.00000001`40000000";
    // A title and the first two rows after the address.
    type Listing<'a> = (&'a str, [&'a str; 2]);
    // The machine's own decoder, then each odd press.
    let cases: [(u8, u16, Listing, Listing, DecodeMode); 5] = [
        (32, 0x014c, (pe32, x86_32), (pe32, arm), DecodeMode::Arm),
        (64, 0x8664, (pe64, x86_64), (pe64, thumb), DecodeMode::Thumb),
        (32, 0x01c0, (pe32, arm), (pe32, x86_32), DecodeMode::X86_32),
        (
            32,
            0x01c4,
            ("THM PE .00400000", thumb),
            (pe32, x86_32),
            DecodeMode::X86_32,
        ),
        (
            64,
            0xaa64,
            ("A64 PE+.00000001`40000000", a64),
            (pe64, x86_64),
            DecodeMode::X86_64,
        ),
    ];
    for (bits, machine, (own_title, own), (title, toggled), mode) in cases {
        let image = fixture::image(bits, machine);
        for (width, height) in [(80, 25), (100, 35)] {
            let mut ui = ui(&image);
            ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT));
            assert!(ui.dialog.is_none(), "{machine:X}");
            assert_eq!(ui.editor.decode_mode_override(), None);
            key(&mut ui, KeyCode::Enter);
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            for press in 0..4 {
                let rows = decode_rows(&mut ui, width, height);
                let (expected_title, expected) = if press % 2 == 0 {
                    assert_eq!(
                        ui.editor.decode_mode_override(),
                        None,
                        "{machine:X} {press}"
                    );
                    (own_title, own)
                } else {
                    assert_eq!(ui.editor.decode_mode_override(), Some(mode), "{machine:X}");
                    (title, toggled)
                };
                assert_eq!(
                    rows[0].trim_start(),
                    expected_title,
                    "{machine:X} {press} {width}"
                );
                // The address column widens at 100 columns for PE32+.
                for (row, expected) in rows[1..].iter().zip(expected) {
                    assert!(row.ends_with(expected), "{machine:X} {press}: {row}");
                }
                ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT));
                assert!(ui.dialog.is_none());
            }
            key(&mut ui, KeyCode::Enter);
            assert_eq!(ui.editor.mode(), ViewMode::Text);
            ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT));
            assert!(ui.dialog.is_none());
            assert_eq!(ui.editor.decode_mode_override(), None);
            assert_unchanged(&mut ui, &image);
        }
    }
}

#[test]
fn shift_f1_restores_an_explicit_decoder_and_ctrl_a_keeps_the_list() {
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    key(&mut ui, KeyCode::Enter);
    ui.editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)))
        .unwrap();
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT));
    assert_eq!(ui.editor.decode_mode_override(), Some(DecodeMode::Thumb));
    assert_eq!(
        decode_rows(&mut ui, 80, 25)[0].trim_start(),
        "16 PE .00400000"
    );
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT));
    assert_eq!(ui.editor.decode_mode_override(), Some(DecodeMode::X86_16));
    assert_eq!(
        decode_rows(&mut ui, 80, 25)[0].trim_start(),
        "16 PE .00400000"
    );

    // Another selection ends the pair: the title names that decoder and
    // the next press starts from it.
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT));
    ui.editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::Aarch64)))
        .unwrap();
    assert_eq!(
        decode_rows(&mut ui, 80, 25)[0].trim_start(),
        "A64 PE .00400000"
    );
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT));
    assert_eq!(ui.editor.decode_mode_override(), Some(DecodeMode::X86_64));

    // Ctrl+A opens the decoder list; Shift+F1 does nothing while editing.
    ui.key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    assert!(ui.dialog.is_some());
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    key(&mut ui, KeyCode::F(3));
    assert!(ui.editor.is_editing());
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT));
    assert_eq!(ui.editor.decode_mode_override(), Some(DecodeMode::X86_64));
    key(&mut ui, KeyCode::Esc);
    assert_unchanged(&mut ui, &image);
}

#[test]
fn h21_16_automatic_arm_keeps_the_width_in_the_title() {
    // HIEW 8.63 titles a 1C0h image a32, as it does for x86. A decoder or
    // revision that the user chooses keeps its name.
    let image = fixture::image(32, 0x01c0);
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = ui(&image);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.decode_context().mode, Some(DecodeMode::Arm));
        let rows = decode_rows(&mut ui, width, height);
        assert_eq!(rows[0].trim_start(), "a32 PE .00400000", "{width}");
        assert!(rows[1].ends_with(": 4D5A0000                       andeq r5, r0, sp, asr 20"));

        ui.editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::Arm)))
            .unwrap();
        assert_eq!(
            decode_rows(&mut ui, width, height)[0].trim_start(),
            "ARM PE .00400000"
        );
        ui.editor.dispatch(Command::SetDecodeMode(None)).unwrap();
        ui.editor
            .dispatch(Command::SetArmRevision(Some(
                hiewbie_core::instructions::ArmRevision::V6,
            )))
            .unwrap();
        assert_eq!(
            decode_rows(&mut ui, width, height)[0].trim_start(),
            "ARMv6 PE .00400000"
        );
        assert_unchanged(&mut ui, &image);
    }
}
