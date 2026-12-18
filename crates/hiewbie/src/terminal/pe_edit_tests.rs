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

#[test]
fn shift_f1_switches_the_decoder_only_from_decode() {
    // Shift+F1 is blank and inert in HIEW 8.63 Hex and Text.
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT));
    assert!(ui.dialog.is_none());
    key(&mut ui, KeyCode::Enter);
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT));
    assert!(ui.dialog.is_some());
    assert_unchanged(&mut ui, &image);
}
