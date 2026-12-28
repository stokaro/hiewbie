//! HIEW 8.63 cells for #889 on the images of `tests/fixtures/pe_header_edits.rs`.
use super::pe_header_edits as fixture;
use super::*;
use crate::terminal::analysis::AnalysisPage;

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
    // value in decimal, such as ARMNT (1C4h) and ARM64 (AA64h). Hiewbie
    // names ARM64 as the ELF, Mach-O and TE headers do (H21-19).
    for (bits, machine, name) in [
        (32, 0x01c4, "(452)"),
        (64, 0xaa64, "ARM64"),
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
            .nth(5)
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
    // DEC-52 fills the unused Decode Shift+F8 slot on supported images.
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
        ("Reloc", on),
        ("OffTbl", on),
        ("GoCurs", on),
    ];
    let mut hex = decode;
    hex[0] = ("", off);
    hex[7] = ("", off);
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
        ": 4D5A0000                       andeq       r5,r0,sp,asr #20",
        ": 00000000                       andeq       r0,r0,r0",
    ];
    let x86_64 = [
        ": 4D5A                           pop          r10",
        ": 0000                           add          [rax],al",
    ];
    let thumb = [
        ": 4D5A                           ldrh        r5,[r1,r1]",
        ": 0000                           movs        r0,r0",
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
            hiew_opcode_column(&mut ui);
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
        hiew_opcode_column(&mut ui);
        assert_eq!(ui.editor.decode_context().mode, Some(DecodeMode::Arm));
        let rows = decode_rows(&mut ui, width, height);
        assert_eq!(rows[0].trim_start(), "a32 PE .00400000", "{width}");
        assert!(rows[1].ends_with(": 4D5A0000                       andeq       r5,r0,sp,asr #20"));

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

#[test]
fn arm_and_thumb_rows_take_hiew_spelling_and_colors() {
    // HIEW 8.63 rows for the same encodings: the mnemonic fills 12 cells,
    // operands are joined by bare commas, immediates take `#` and HIEW's
    // numbers, and a `.` branch target starts one cell earlier.
    let arm: [(u32, &str); 15] = [
        (0xE381_20FF, "orr         r2,r1,#0000000FF"),
        (0xE081_2283, "add         r2,r1,r3,lsl #5"),
        (0xE081_2413, "add         r2,r1,r3,lsl r4"),
        (0xE1A0_2063, "mov         r2,r3,rrx"),
        (0xE801_00F0, "stmda       r1,{r4-r7}"),
        (0xE9D1_8001, "ldmib       r1,{r0,pc}^"),
        (0xE10F_2000, "mrs         r2,CPSR"),
        (0xE129_F003, "msr         CPSR_cf,r3"),
        (0xE328_F00F, "msr         CPSR_f,#00000000F"),
        (0xED91_2504, "ldc         p5,c2,[r1,#010]"),
        (0xEE11_0F10, "mrc         p15,0,r0,c1,c0"),
        (0xEE22_3F34, "mcr         p15,1,r3,c2,c4,1"),
        (0xF5D1_F004, "pld         [r1,#4]"),
        (0xB25D_D008, "subslt      sp,sp,#8"),
        (0xEAFF_FFF0, "b           000000000 --↑1"),
    ];
    let thumb: [(u16, &str); 9] = [
        (0x45C8, "cmp         r8,r9"),
        (0x5088, "str         r0,[r1,r2]"),
        (0x6888, "ldr         r0,[r1,#8]"),
        (0xAA01, "add         r2,sp,#4"),
        (0xB530, "push        {r4,r5,lr}"),
        (0xBE12, "bkpt        012"),
        (0xB672, "cpsid       i"),
        (0xB2D1, "uxtb        r1,r2"),
        // HIEW points a branch to itself up.
        (0xE7FE, "b           000000010 --↑1"),
    ];
    let colors = crate::hiew_ini::CodeColors {
        number: 0x1d,
        memory: 0x1a,
        name: 0x1e,
        comment: None,
    };
    let bytes: Vec<u8> = arm
        .iter()
        .flat_map(|(word, _)| word.to_le_bytes())
        .collect();
    let thumb_bytes: Vec<u8> = thumb
        .iter()
        .flat_map(|(half, _)| half.to_le_bytes())
        .collect();
    for (data, mode, rows) in [
        (
            bytes,
            DecodeMode::Arm,
            arm.iter()
                .map(|(word, text)| (format!("{:08X}", word.swap_bytes()), *text))
                .collect::<Vec<_>>(),
        ),
        (
            thumb_bytes,
            DecodeMode::Thumb,
            thumb
                .iter()
                .map(|(half, text)| (format!("{:04X}", half.swap_bytes()), *text))
                .collect(),
        ),
    ] {
        let mut ui = ui(&data);
        ui.code_colors = colors;
        ui.editor
            .dispatch(Command::SetDecodeMode(Some(mode)))
            .unwrap();
        ui.editor
            .dispatch(Command::SetMode(ViewMode::Code))
            .unwrap();
        hiew_opcode_column(&mut ui);
        let cells = screen_cells(&mut ui, 80, 25);
        // Opcodes start at column 12 and mnemonics at 43 after the label column.
        for (index, (opcode, text)) in rows.iter().enumerate() {
            let y = index as u16 + 1;
            assert_eq!(cells_text(&cells, 12, y, 30).trim_end(), opcode, "{mode:?}");
            assert_eq!(cells_text(&cells, 43, y, 37).trim_end(), *text, "{mode:?}");
        }
        if mode == DecodeMode::Arm {
            // `orr r2,r1,#0000000FF`: registers 17h, commas 1Bh, numbers 1Dh.
            let mut expected = vec![0x1b; 12];
            expected.extend([0x17, 0x17, 0x1b, 0x17, 0x17, 0x1b]);
            expected.extend([0x1d; 10]);
            assert_eq!(cells_attributes(&cells, 43, 1, 28), expected);
            // `ldc p5,c2,[r1,#010]`: the bracketed address is one 1Ah piece.
            assert_eq!(cells_attributes(&cells, 61, 10, 9), vec![0x1a; 9]);
            // `msr CPSR_cf,r3`: the status register takes ColorCodeName.
            assert_eq!(cells_attributes(&cells, 55, 8, 7), vec![0x1e; 7]);
        }
        assert_eq!(ui.editor.document().generation(), 0);
    }

    // A mapped target starts one cell before the operand column.
    let mut image = fixture::image(32, 0x01c0);
    image[0x40..0x44].copy_from_slice(&0xEA00_0001_u32.to_le_bytes());
    let mut ui = ui(&image);
    key(&mut ui, KeyCode::Enter);
    hiew_opcode_column(&mut ui);
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(cells_text(&cells, 1, 17, 10), ".00400040:");
    assert_eq!(cells_text(&cells, 43, 17, 26), "b          .00040004C --↓1");
    assert_unchanged(&mut ui, &image);
}

#[test]
fn ctrl_f1_visits_each_width_and_returns_to_automatic_like_hiew() {
    // HIEW 8.63 Ctrl+F1 in Decode selects the next width of the current
    // instruction set: x86 16, 32 and 64, ARM 16 (Thumb) and 32 (ARM).
    // After each width once, the automatic width returns. Shift+F1 keeps
    // the width and restarts the count; a chosen 64 becomes ARM at 32.
    let pe32 = |label: &str| format!("{label:>3} PE .00400000");
    let pe64 = |label: &str| format!("{label:>3} PE+.00000001`40000000");
    let thumb = Some(DecodeMode::Thumb);
    let arm = Some(DecodeMode::Arm);
    let (x16, x32, x64) = (
        Some(DecodeMode::X86_16),
        Some(DecodeMode::X86_32),
        Some(DecodeMode::X86_64),
    );
    // (bits, machine, keys after Enter, (title label, override, first opcode bytes) after each key)
    type Step<'a> = (&'a str, &'a str, Option<DecodeMode>, &'a str);
    let ctrl = "Ctrl+F1";
    let shift = "Shift+F1";
    let cases: [(u8, u16, Vec<Step>); 5] = [
        // An ARM image: 16, 32, automatic; then x86 at the same width.
        (
            32,
            0x01c0,
            vec![
                (ctrl, "16", thumb, "4D5A "),
                (ctrl, "32", arm, "4D5A0000 "),
                (ctrl, "a32", None, "4D5A0000 "),
                (shift, "a32", x32, "4D "),
                (ctrl, "64", x64, "4D5A "),
            ],
        ),
        // An x86 image: 64, 16, 32, automatic.
        (
            32,
            0x014c,
            vec![
                (ctrl, "64", x64, "4D5A "),
                (ctrl, "16", x16, "4D "),
                (ctrl, "32", x32, "4D "),
                (ctrl, "a32", None, "4D "),
                (ctrl, "64", x64, "4D5A "),
            ],
        ),
        // Shift+F1 after a chosen width restarts the count at that width.
        (
            32,
            0x01c0,
            vec![
                (ctrl, "16", thumb, "4D5A "),
                (shift, "16", x16, "4D "),
                (ctrl, "32", x32, "4D "),
                (ctrl, "64", x64, "4D5A "),
                (ctrl, "16", x16, "4D "),
                (ctrl, "a32", x32, "4D "),
            ],
        ),
        // A chosen x86 64 switches to ARM at 32.
        (
            32,
            0x014c,
            vec![
                (ctrl, "64", x64, "4D5A "),
                (shift, "32", arm, "4D5A0000 "),
                (ctrl, "16", thumb, "4D5A "),
                (ctrl, "32", arm, "4D5A0000 "),
                (ctrl, "a32", arm, "4D5A0000 "),
                (shift, "a32", None, "4D "),
            ],
        ),
        // ARM has no 64-bit width: automatic 64 is Thumb, then 16, 32, back.
        (
            64,
            0x8664,
            vec![
                (shift, "a64", thumb, "4D5A "),
                (ctrl, "16", thumb, "4D5A "),
                (ctrl, "32", arm, "4D5A0000 "),
                (ctrl, "a64", thumb, "4D5A "),
                (shift, "a64", None, "4D5A "),
            ],
        ),
    ];
    for (bits, machine, steps) in cases {
        let image = fixture::image(bits, machine);
        for (width, height) in [(80, 25), (100, 35)] {
            let mut ui = ui(&image);
            key(&mut ui, KeyCode::Enter);
            for (index, (press, label, mode, opcode)) in steps.iter().enumerate() {
                let modifiers = if *press == ctrl {
                    KeyModifiers::CONTROL
                } else {
                    KeyModifiers::SHIFT
                };
                ui.key(KeyEvent::new(KeyCode::F(1), modifiers));
                assert!(ui.dialog.is_none(), "{machine:X} {index}");
                assert_eq!(
                    ui.editor.decode_mode_override(),
                    *mode,
                    "{machine:X} {index} {width}"
                );
                let rows = decode_rows(&mut ui, width, height);
                let title = if bits == 64 { pe64(label) } else { pe32(label) };
                assert_eq!(
                    rows[0],
                    format!("{title:>26}"),
                    "{machine:X} {index} {width}"
                );
                // The first row starts at the image base.
                assert!(
                    rows[1].contains(&format!("00000: {opcode}")),
                    "{machine:X} {index} {width}: {}",
                    rows[1]
                );
            }
            assert_unchanged(&mut ui, &image);
        }
    }

    // Ctrl+F1 outside Decode and for other decoders changes nothing.
    let image = fixture::image(32, 0x01c0);
    let mut ui = ui(&image);
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::CONTROL));
    assert_eq!(ui.editor.decode_mode_override(), None);
    key(&mut ui, KeyCode::Enter);
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins");
    extensions_tests::load(&mut ui, &examples.join("chip8-decoder/chip8-decoder.hxe"));
    key(&mut ui, KeyCode::Esc);
    let chip8 =
        hiewbie_core::instructions::ContributedName::parse_architecture("chip8-decoder.chip8");
    let other = DecodeMode::Contributed(chip8.unwrap());
    ui.editor
        .dispatch(Command::SetDecodeMode(Some(other)))
        .unwrap();
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::CONTROL));
    assert_eq!(ui.editor.decode_mode_override(), Some(other));
    assert_unchanged(&mut ui, &image);
}

#[test]
fn thumb_row_at_a_section_start_has_no_it_marker() {
    // The first .text row of an ARM image decoded as Thumb: nothing in the
    // section precedes it, so no IT block can be open there.
    let mut image = fixture::image(32, 0x01c0);
    image[0x400..0x402].copy_from_slice(&[0x88, 0x00]);
    let mut ui = ui(&image);
    key(&mut ui, KeyCode::Enter);
    ui.editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::Thumb)))
        .unwrap();
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0x400)))
        .unwrap();
    hiew_opcode_column(&mut ui);
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(cells_text(&cells, 1, 1, 10), ".00401000:");
    assert_eq!(
        cells_text(&cells, 39, 1, 24).trim_end(),
        "    lsls        r0,r1,#2"
    );
    assert_unchanged(&mut ui, &image);
}

/// An ARM image with PC-relative A32 loads and ADR at .00401000 and Thumb
/// forms at .00401080, as in the HIEW 8.63 captures for ARM-03.
fn pc_relative_image() -> Vec<u8> {
    let mut image = fixture::image(32, 0x01c0);
    let a32: [u32; 16] = [
        0xE59F_2010, // ldr r2,[pc,#0x10]
        0xE51F_2004, // ldr r2,[pc,#-4]
        0xE5DF_2010, // ldrb
        0xE1DF_21B0, // ldrh
        0xE1DF_21D0, // ldrsb
        0xE1CF_21D0, // ldrd r2,r3
        0xE58F_2010, // str
        0xF5DF_F010, // pld
        0xED9F_2504, // ldc p5,c2
        0xE28F_2010, // add r2,pc,#0x10 (adr)
        0xE24F_2004, // sub r2,pc,#4 (adr)
        0xE51F_F004, // ldr pc,[pc,#-4]
        0xE59F_2FFC, // ldr r2,[pc,#0xffc], into .data
        0x059F_2010, // ldreq
        0xE79F_2003, // ldr r2,[pc,r3]
        0xE15F_20B4, // ldrh r2,[pc,#-4]
    ];
    for (index, word) in a32.iter().enumerate() {
        let at = 0x400 + 4 * index;
        image[at..at + 4].copy_from_slice(&word.to_le_bytes());
    }
    for index in 0..16_u32 {
        let at = 0x440 + 4 * index as usize;
        image[at..at + 4].copy_from_slice(&0x1111_1111_u32.wrapping_mul(index + 1).to_le_bytes());
    }
    let thumb: [u16; 16] = [
        0x4A04, 0xA201, 0xF8DF, 0x2010, 0xF85F, 0x2010, 0xF20F, 0x0204, 0x4800, 0xF81F, 0x2010,
        0xF2AF, 0x0204, 0x4900, 0xBF00, 0xBF00,
    ];
    for (index, half) in thumb.iter().enumerate() {
        let at = 0x480 + 2 * index;
        image[at..at + 2].copy_from_slice(&half.to_le_bytes());
    }
    for index in 0..8_u32 {
        let at = 0x4a0 + 4 * index as usize;
        image[at..at + 4].copy_from_slice(&(0xA0B0_C0D0 + index).to_le_bytes());
    }
    image[0x634..0x638].fill(0x90);
    image
}

#[test]
fn arm_pc_relative_operands_name_the_address_and_the_loaded_value_like_hiew() {
    // HIEW 8.63 at 100×35 from the label column. A load adds the value it
    // reads at its own width; a store, a preload, a coprocessor transfer and
    // a register offset do not. ADD and SUB with PC print as ADR. HIEW writes
    // the key behind the value; here it stands next to its address.
    let rows = [
        " ldr         r2,[000401018] --↓1 ;=E58F2010",
        " ldr         r2,[000401008] --↓2 ;=E5DF2010",
        "2ldrb        r2,[000401020] --↓3 ;=04",
        " ldrh        r2,[000401024] --↓4 ;=2010",
        " ldrsb       r2,[000401028] --↓5 ;=04",
        " ldrd        r2,r3,[00040102C] --↓6 ;=E59F2FFCE51FF004",
        "1str         r2,[000401030] --↓7",
        " pld         [000401034] --↓8",
        "3ldc         p5,c2,[000401038] --↓9",
        "4adr         r2,00040103C --↓A",
        "5adr         r2,00040102C --↓6",
        "6ldr         pc,[000401030] --↓7 ;=E59F2FFC",
        "7ldr         r2,[000402034] --↓B ;=90909090",
        "8ldreq       r2,[00040104C] --↓C ;=44444444",
        "9ldr         r2,[pc,r3]",
        "Aldrh        r2,[000401040] --↓D ;=1111",
    ];
    let image = pc_relative_image();
    let mut ui = ui(&image);
    key(&mut ui, KeyCode::Enter);
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0x400)))
        .unwrap();
    let cells = screen_cells(&mut ui, 100, 35);
    for (index, row) in rows.iter().enumerate() {
        let y = index as u16 + 1;
        assert_eq!(
            cells_text(&cells, 1, y, 10),
            format!(".{:08X}:", 0x0040_1000 + 4 * index)
        );
        // A repeated operand address reuses its first key: the second row
        // for .0040102C and .00401030 shows 6 and 7 again.
        let shown = cells_text(&cells, 42, y, 56);
        assert_eq!(shown.trim_end(), *row, "row {y}");
    }
    // The address is one ColorCodeMemory piece, the value behind the key plain
    // row color, and an ADR address ColorCodeNumber.
    let colors = ui.code_colors;
    assert_eq!(cells_attributes(&cells, 58, 1, 11), vec![colors.memory; 11]);
    assert_eq!(cells_text(&cells, 69, 1, 5), " --↓1");
    assert_eq!(cells_attributes(&cells, 74, 1, 11), vec![0x1b; 11]);
    assert_eq!(cells_attributes(&cells, 58, 10, 9), vec![colors.number; 9]);

    // Alt+F11 Naked shows the encoded operands as in HIEW, which also
    // drops the label keys of these rows; hiewbie keeps them. HIEW's LDRD
    // names one register (ARM-01). A second press returns.
    let naked = [
        "ldr         r2,[pc,#010]",
        "ldr         r2,[pc,#-4]",
        "ldrb        r2,[pc,#010]",
        "ldrh        r2,[pc,#010]",
        "ldrsb       r2,[pc,#010]",
        "ldrd        r2,r3,[pc,#010]",
        "str         r2,[pc,#010]",
        "pld         [pc,#010]",
        "ldc         p5,c2,[pc,#010]",
        "add         r2,pc,#000000010",
        "sub         r2,pc,#4",
        "ldr         pc,[pc,#-4]",
        "ldr         r2,[pc,#0FFC]",
        "ldreq       r2,[pc,#010]",
        "ldr         r2,[pc,r3]",
        "ldrh        r2,[pc,#-4]",
    ];
    alt(&mut ui, KeyCode::F(11));
    let cells = screen_cells(&mut ui, 100, 35);
    for (index, row) in naked.iter().enumerate() {
        let y = index as u16 + 1;
        let shown = cells_text(&cells, 43, y, 55);
        assert_eq!(
            shown.split(" --").next().unwrap().trim_end(),
            *row,
            "row {y}"
        );
    }
    alt(&mut ui, KeyCode::F(11));
    let cells = screen_cells(&mut ui, 100, 35);
    assert_eq!(cells_text(&cells, 42, 1, 56).trim_end(), rows[0]);

    // Decode edit keeps the resolved operands at file offsets, without
    // labels. HIEW adds the PC offset to the file offset of .00401030 and
    // shows [000001434] past the file; hiewbie maps the .data address to
    // its file offset and reads the value there.
    let edit = [
        "ldr         r2,[000000418] ;=E58F2010",
        "ldr         r2,[000000408] ;=E5DF2010",
        "ldrb        r2,[000000420] ;=04",
        "ldrh        r2,[000000424] ;=2010",
        "ldrsb       r2,[000000428] ;=04",
        "ldrd        r2,r3,[00000042C] ;=E59F2FFCE51FF004",
        "str         r2,[000000430]",
        "pld         [000000434]",
        "ldc         p5,c2,[000000438]",
        "adr         r2,00000043C",
        "adr         r2,00000042C",
        "ldr         pc,[000000430] ;=E59F2FFC",
        "ldr         r2,[000000634] ;=90909090",
        "ldreq       r2,[00000044C] ;=44444444",
        "ldr         r2,[pc,r3]",
        "ldrh        r2,[000000440] ;=1111",
    ];
    key(&mut ui, KeyCode::F(3));
    let cells = screen_cells(&mut ui, 100, 35);
    for (index, row) in edit.iter().enumerate() {
        let y = (1..34)
            .find(|&y| cells_text(&cells, 1, y, 10) == format!(" {:08X}:", 0x400 + 4 * index))
            .unwrap();
        assert_eq!(cells_text(&cells, 42, y, 56).trim_end(), format!(" {row}"));
    }
    key(&mut ui, KeyCode::Esc);

    // The profile and --naked-operands choose the state at startup.
    let mut profile = crate::settings::Profile::default();
    profile.naked_operands = true;
    ui.apply_decode_profile(&profile);
    let cells = screen_cells(&mut ui, 100, 35);
    assert_eq!(
        cells_text(&cells, 42, 1, 40).trim_end(),
        " ldr         r2,[pc,#010] --↓1"
    );
    ui.apply_decode_profile(&crate::settings::Profile::default());

    // At 80 columns ten bytes leave room for the key and the value.
    let cells = screen_cells(&mut ui, 80, 25);
    for (y, row) in [(1, rows[0]), (16, rows[15])] {
        assert_eq!(cells_text(&cells, 32, y, 48).trim_end(), row);
    }
    // The gap behind the mnemonic gives way to a value of eight bytes.
    assert_eq!(
        cells_text(&cells, 32, 6, 48).trim_end(),
        " ldrd  r2,r3,[00040102C] --↓6 ;=E59F2FFCE51FF004"
    );
    assert_unchanged(&mut ui, &image);
}

#[test]
fn thumb_pc_relative_operands_name_the_address_and_the_loaded_value_like_hiew() {
    // HIEW 8.63 at 80×25 for the 16-bit forms, without the label keys,
    // which depend on earlier screens. A target past the stored bytes keeps
    // its address without a value or a label.
    let rows = [
        (0x0040_1080, "ldr         r2,[000401094] --↓? ;=F2AF2010"),
        (0x0040_1082, "adr         r2,000401088 --↓?"),
        (0x0040_1090, "ldr         r0,[000401094] --↓? ;=F2AF2010"),
        (0x0040_109A, "ldr         r1,[00040109C] --↓? ;=BF00BF00"),
        (0x0040_10A2, "adr         r0,000401364"),
        (0x0040_10BC, "ldr         r5,[0004014BC]"),
    ];
    let mut image = pc_relative_image();
    // Past the .text virtual size, so the file stores no value.
    image[0x4bc..0x4be].copy_from_slice(&0x4DFF_u16.to_le_bytes());
    let mut ui = ui(&image);
    key(&mut ui, KeyCode::Enter);
    ui.editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::Thumb)))
        .unwrap();
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0x480)))
        .unwrap();
    let cells = screen_cells(&mut ui, 100, 35);
    for (address, row) in rows {
        let y = (1..34)
            .find(|&y| cells_text(&cells, 1, y, 10) == format!(".{address:08X}:"))
            .unwrap();
        let shown = cells_text(&cells, 43, y, 56);
        // The first row has no known IT state in this view.
        let shown = shown.strip_prefix("IT? ").unwrap_or(&shown);
        let mut shown: Vec<char> = shown.trim_end().chars().collect();
        if let Some(arrow) = shown.iter().position(|&c| c == '↓') {
            shown[arrow + 1] = '?';
        }
        assert_eq!(shown.iter().collect::<String>(), row, "{address:08X}");
    }

    // HIEW Naked spells ADR as ADD with PC and gives a 16-bit literal
    // offset three digits.
    alt(&mut ui, KeyCode::F(11));
    let cells = screen_cells(&mut ui, 100, 35);
    for (address, row) in [
        (0x0040_1080, "ldr         r2,[pc,#0010]"),
        (0x0040_1082, "add         r2,pc,#4"),
        (0x0040_1090, "ldr         r0,[pc]"),
        (0x0040_109A, "ldr         r1,[pc]"),
        (0x0040_10A2, "add         r0,pc,#02C0"),
        (0x0040_10BC, "ldr         r5,[pc,#03FC]"),
    ] {
        let y = (1..34)
            .find(|&y| cells_text(&cells, 1, y, 10) == format!(".{address:08X}:"))
            .unwrap();
        let shown = cells_text(&cells, 43, y, 56);
        let shown = shown.strip_prefix("IT? ").unwrap_or(&shown);
        assert_eq!(
            shown.split(" --").next().unwrap().trim_end(),
            row,
            "{address:08X}"
        );
    }
    alt(&mut ui, KeyCode::F(11));

    // Decode edit resolves to file offsets.
    key(&mut ui, KeyCode::F(3));
    let cells = screen_cells(&mut ui, 100, 35);
    let y = (1..34)
        .find(|&y| cells_text(&cells, 1, y, 10) == " 00000480:")
        .unwrap();
    let shown = cells_text(&cells, 43, y, 56);
    let shown = shown.strip_prefix("IT? ").unwrap_or(&shown);
    assert_eq!(shown.trim_end(), "ldr         r2,[000000494] ;=F2AF2010");
    key(&mut ui, KeyCode::Esc);
    assert_unchanged(&mut ui, &image);
}

/// The address printed at the start of each body row.
fn row_addresses(ui: &mut Ui<MemorySource>, width: u16, height: u16) -> Vec<String> {
    let cells = screen_cells(ui, width, height);
    (1..height - 1)
        .map(|y| cells_text(&cells, 1, y, 10))
        .collect()
}

#[test]
fn arm_and_thumb_goto_put_the_target_on_hiews_row() {
    // HIEW 8.63 put a Goto target in ARM and Thumb Decode after half the body
    // rows, rounded down, and kept the first row at the start of the file.
    let image = pc_relative_image();
    for (width, height, target, address, row, first) in [
        (80, 25, "42C", 0x0040_102C, 11, 0x0040_1000),
        (80, 24, "42C", 0x0040_102C, 11, 0x0040_1000),
        (80, 26, "42C", 0x0040_102C, 12, 0x0040_03FC),
        (80, 27, "42C", 0x0040_102C, 12, 0x0040_03FC),
        (80, 30, "42C", 0x0040_102C, 14, 0x0040_03F4),
        (100, 35, "400", 0x0040_1000, 16, 0x0040_03C0),
        (80, 25, "20", 0x0040_0020, 8, 0x0040_0000),
        (80, 25, "2C", 0x0040_002C, 11, 0x0040_0000),
        (80, 25, "30", 0x0040_0030, 11, 0x0040_0004),
    ] {
        let mut view = ui(&image);
        key(&mut view, KeyCode::Enter);
        screen_cells(&mut view, width, height);
        key(&mut view, KeyCode::F(5));
        type_text(&mut view, target);
        key(&mut view, KeyCode::Enter);
        let rows = row_addresses(&mut view, width, height);
        let case = format!("{width}×{height} {target}");
        assert_eq!(rows[0], format!(".{first:08X}:"), "{case}");
        assert_eq!(rows[row], format!(".{address:08X}:"), "{case}");
        assert_eq!(
            view.editor.cursor().get(),
            u64::from_str_radix(target, 16).unwrap()
        );
        let title = cells_text(&screen_cells(&mut view, width, height), 0, 0, width);
        assert!(title.contains(&format!(".{address:08X}")), "{title}");
    }

    // Thumb rows above the target follow hiewbie's 32-bit instructions, so
    // the first row differs from HIEW's .0040108C while the target keeps its row.
    let mut view = ui(&image);
    key(&mut view, KeyCode::Enter);
    control(&mut view, KeyCode::F(1));
    screen_cells(&mut view, 80, 25);
    key(&mut view, KeyCode::F(5));
    type_text(&mut view, "4A2");
    key(&mut view, KeyCode::Enter);
    let rows = row_addresses(&mut view, 80, 25);
    assert_eq!(rows[11], ".004010A2:");
    assert_eq!(rows[0], ".00401082:");
    assert_eq!(rows[3], ".0040108C:");

    // Byte search uses the same rows. Ctrl+End shows the last instruction. HIEW
    // 8.63 puts the last byte in a row of its own, with whole words above it.
    let mut view = ui(&image);
    key(&mut view, KeyCode::Enter);
    screen_cells(&mut view, 80, 25);
    key(&mut view, KeyCode::F(7));
    type_text(&mut view, ".rsrc");
    key(&mut view, KeyCode::Enter);
    view.advance_search();
    let rows = row_addresses(&mut view, 80, 25);
    assert_eq!(view.editor.cursor().get(), 0x1c8);
    assert_eq!(
        (rows[0].as_str(), rows[11].as_str()),
        (".0040019C:", ".004001C8:")
    );
    control(&mut view, KeyCode::End);
    let rows = row_addresses(&mut view, 80, 25);
    assert_eq!(
        (rows[0].as_str(), rows[21].as_str()),
        (".004031A8:", ".004031FC:")
    );
    assert_unchanged(&mut view, &image);
}

/// A PE image with `code` at the start of `.text`, file offset 400h.
fn image_with_code(machine: u16, code: &[u8]) -> Vec<u8> {
    let mut image = fixture::image(32, machine);
    image[0x400..0x400 + code.len()].copy_from_slice(code);
    image
}

/// The incoming mark and the label keys of each Decode row from `.text`,
/// keyed by the row's offset in the section.
fn label_keys(image: &[u8]) -> Vec<(u64, char, String, String)> {
    let mut view = ui(image);
    key(&mut view, KeyCode::Enter);
    view.editor
        .dispatch(Command::Goto(FileOffset::new(0x400)))
        .unwrap();
    let cells = screen_cells(&mut view, 100, 35);
    (1..34)
        .filter_map(|y| {
            let address = cells_text(&cells, 2, y, 8);
            let offset = u64::from_str_radix(&address, 16)
                .ok()?
                .checked_sub(0x0040_1000)?;
            let mark = cells_text(&cells, 42, y, 1).chars().next()?;
            let text = cells_text(&cells, 43, y, 56).trim_end().to_owned();
            // The value that a load reads follows its first key.
            let keys = text.split(" --").skip(1);
            let keys = keys.filter_map(|key| key.split(' ').next());
            let keys = keys.collect::<Vec<_>>().join(" ");
            Some((offset, mark, keys, text))
        })
        .collect()
}

/// The view mode and cursor after pressing a label key.
fn follow_key(image: &[u8], label: char) -> (ViewMode, u64) {
    let mut view = ui(image);
    key(&mut view, KeyCode::Enter);
    view.editor
        .dispatch(Command::Goto(FileOffset::new(0x400)))
        .unwrap();
    screen_cells(&mut view, 100, 35);
    key(&mut view, KeyCode::Char(label));
    (view.editor.mode(), view.editor.cursor().get())
}

#[test]
fn repeated_addresses_reuse_one_label_key_like_hiew() {
    // HIEW 8.63 at 100×35 gives one key to each branch target and one to
    // each data address. A row that keys of both kinds reach shows `*`. The
    // key of the slot of a jump is an addition and keeps the other numbers.
    let address = |offset: u32| (0x0040_1000 + offset).to_le_bytes();
    let mut x86 = vec![0xc3; 0x80];
    let mut put = |at: usize, bytes: &[u8]| x86[at..at + bytes.len()].copy_from_slice(bytes);
    put(0x08, &[0xeb, 0x26]); // jmp short .00401030
    put(0x0a, &[0xa1]); // mov eax,[00401030]
    put(0x0b, &address(0x30));
    put(0x0f, &[0xa1]); // mov eax,[00401032]
    put(0x10, &address(0x32));
    put(0x14, &[0x8b, 0x1d]); // mov ebx,[00401032]
    put(0x16, &address(0x32));
    put(0x1a, &[0xe8, 0x15, 0, 0, 0]); // call .00401034
    put(0x1f, &[0xe9, 0x10, 0, 0, 0]); // jmp .00401034
    put(0x24, &[0xff, 0x25]); // jmp [00401048]
    put(0x26, &address(0x48));
    put(0x2a, &[0xa1]); // mov eax,[00401048]
    put(0x2b, &address(0x48));
    put(0x30, &[0x40, 0xc3, 0x41, 0xc3, 0x42, 0xc3, 0x43]);
    put(0x48, &address(0x36)); // the slot points at .00401036
    let x86 = image_with_code(0x014c, &x86);
    let keys = label_keys(&x86);
    let find = |keys: &[(u64, char, String, String)], offset| {
        keys.iter()
            .find(|row| row.0 == offset)
            .map(|row| (row.1, row.2.clone()))
            .unwrap()
    };
    for (offset, mark, label) in [
        (0x08, ' ', "↓1"),
        (0x0a, ' ', "↓2"),
        (0x0f, ' ', "↓3"),
        (0x14, ' ', "↓3"),
        (0x1a, ' ', "↓4"),
        (0x1f, ' ', "↓4"),
        (0x24, ' ', "↓5 ↓6*"),
        (0x2a, ' ', "↓6"),
        (0x30, '*', ""),
        (0x32, '3', ""),
        (0x34, '4', ""),
        (0x36, '5', ""),
    ] {
        assert_eq!(find(&keys, offset), (mark, label.into()), "x86 {offset:X}");
    }
    // The pointer key follows the slot to its target in Decode; the data key
    // opens the slot in Hex.
    assert_eq!(follow_key(&x86, '5'), (ViewMode::Code, 0x436));
    assert_eq!(follow_key(&x86, '6'), (ViewMode::Hex, 0x448));

    let words = |list: &[u32]| -> Vec<u8> { list.iter().flat_map(|w| w.to_le_bytes()).collect() };
    let mut arm = words(&[
        0xEA00_0006, // b .00401020
        0xE59F_0014, // ldr r0,[00401020]
        0xE28F_1010, // adr r1,00401020
        0xE59F_201C, // ldr r2,[00401030]
        0xE58F_3018, // str r3,[00401030]
        0xEB00_0001, // bl .00401020
        0xEA00_0000, // b .00401020
    ]);
    arm.resize(0x80, 0);
    let arm = image_with_code(0x01c0, &arm);
    let keys = label_keys(&arm);
    for (offset, mark, label) in [
        (0x00, ' ', "↓1"),
        (0x04, ' ', "↓2"),
        (0x08, ' ', "↓2"),
        (0x0c, ' ', "↓3"),
        (0x10, ' ', "↓3"),
        (0x14, ' ', "↓1"),
        (0x18, ' ', "↓1"),
        (0x20, '*', ""),
        (0x30, '3', ""),
    ] {
        assert_eq!(find(&keys, offset), (mark, label.into()), "ARM {offset:X}");
    }

    // A literal load that reads an address has a second key for it, LDR PC
    // included. The first key opens the slot like any data address.
    let mut literals = words(&[
        0xE58F_3018, // str r3,[00401020]
        0xE59F_F014, // ldr pc,[00401020]
        0xE59F_0010, // ldr r0,[00401020]
        0xE59F_F01C, // ldr pc,[00401030], which holds no address
        0xE58F_3018, // str r3,[00401030]
        0xE1A0_0000,
        0xE1A0_0000,
        0xE1A0_0000,
        0x0040_1040, // .00401040
        0xE1A0_0000,
        0xE1A0_0000,
        0xE1A0_0000,
        0xE59F_2FFC,
        0xE1A0_0000,
        0xE1A0_0000,
        0xE1A0_0000,
        0xE3A0_0001, // mov r0,#1
    ]);
    literals.resize(0x80, 0);
    let literals = image_with_code(0x01c0, &literals);
    let keys = label_keys(&literals);
    for (offset, mark, text) in [
        (0x00, ' ', "str         r3,[000401020] --↓1"),
        (0x04, ' ', "ldr         pc,[000401020] --↓1 ;=00401040 --↓2"),
        (0x08, ' ', "ldr         r0,[000401020] --↓1 ;=00401040 --↓2"),
        (0x0c, ' ', "ldr         pc,[000401030] --↓3 ;=E59F2FFC"),
        (0x10, ' ', "str         r3,[000401030] --↓3"),
        (0x20, '1', "subeq       r1,r0,r0,asr #32"),
        (0x30, '3', "ldr         r2,[000402034] --↓4 ;=00000000"),
        (0x40, '2', "mov         r0,#1"),
    ] {
        let row = keys.iter().find(|row| row.0 == offset).unwrap();
        assert_eq!((row.1, row.3.as_str()), (mark, text), "literal {offset:X}");
    }
    assert_eq!(follow_key(&literals, '1'), (ViewMode::Hex, 0x420));
    assert_eq!(follow_key(&literals, '2'), (ViewMode::Code, 0x440));
    assert_eq!(follow_key(&literals, '3'), (ViewMode::Hex, 0x430));
}

/// The console attribute byte of a cell: background in the high nibble.
fn attribute(cell: &ratatui::buffer::Cell) -> u8 {
    let nibble = |color: Color, default: u8| match color {
        Color::Black => 0,
        Color::Blue => 1,
        Color::Green => 2,
        Color::Cyan => 3,
        Color::Red => 4,
        Color::Magenta => 5,
        Color::Yellow => 6,
        Color::Gray => 7,
        Color::DarkGray => 8,
        Color::LightBlue => 9,
        Color::LightGreen => 10,
        Color::LightCyan => 11,
        Color::LightRed => 12,
        Color::LightMagenta => 13,
        Color::LightYellow => 14,
        Color::White => 15,
        _ => default,
    };
    nibble(cell.bg, 0) << 4 | nibble(cell.fg, 7)
}

/// `width` cells of row `y` from column `x`.
pub(super) fn cells_text(cells: &ratatui::buffer::Buffer, x: u16, y: u16, width: u16) -> String {
    (x..x + width).map(|x| cells[(x, y)].symbol()).collect()
}

/// The attributes of `width` cells of row `y` from column `x`.
pub(super) fn cells_attributes(
    cells: &ratatui::buffer::Buffer,
    x: u16,
    y: u16,
    width: u16,
) -> Vec<u8> {
    (x..x + width).map(|x| attribute(&cells[(x, y)])).collect()
}

pub(super) fn read_only(bytes: &[u8]) -> Ui<MemorySource> {
    Ui::new(
        Editor::new(Document::new(MemorySource::new(bytes.to_vec())), true),
        "fixture.bin".into(),
    )
}

pub(super) fn analysis_page(ui: &Ui<MemorySource>) -> Option<AnalysisPage> {
    match &ui.dialog {
        Some(Dialog::Analysis(dialog)) => Some(dialog.page),
        _ => None,
    }
}

pub(super) fn press(ui: &mut Ui<MemorySource>, keys: &[KeyCode]) {
    for &code in keys {
        key(ui, code);
    }
}

fn down(ui: &mut Ui<MemorySource>, count: usize) {
    for _ in 0..count {
        key(ui, KeyCode::Down);
    }
}

fn blank_footer(width: u16) -> Vec<(String, bool)> {
    vec![(String::new(), false); if width > 80 { 12 } else { 10 }]
}

#[test]
fn summary_flags_panels_match_hiew_cells() {
    // HIEW 8.63 F8 F2: a 65-cell panel below the center with the set bits of
    // Characteristics on the left and of DllCharacteristics on the right.
    for (bits, width, height, x, y, rows) in [
        (
            32,
            80,
            25,
            7,
            8,
            [
                "║ 0103 =Characteristics       │ 8140 =DLL flag              ║",
                "║ 0100:32 bit machine         │ 8000:Terminal Server aware  ║",
                "║ 0002:Executable             │ 0100:NX compatible          ║",
                "║ 0001:Relocations stripped   │ 0040:Dynamic base           ║",
                "║                             │                             ║",
                "║                             │ 00000000 =Loader flag       ║",
            ],
        ),
        (
            64,
            100,
            35,
            17,
            13,
            [
                "║ 0022 =Characteristics       │ 8140 =DLL flag              ║",
                "║ 0020:Handle >2Gb addresses  │ 8000:Terminal Server aware  ║",
                "║ 0002:Executable             │ 0100:NX compatible          ║",
                "║                             │ 0040:Dynamic base           ║",
                "║                             │                             ║",
                "║                             │ 00000000 =Loader flag       ║",
            ],
        ),
    ] {
        let image = fixture::image(bits, if bits == 64 { 0x8664 } else { 0x14c });
        let mut ui = ui(&image);
        press(&mut ui, &[KeyCode::F(8), KeyCode::F(2)]);
        let cells = screen_cells(&mut ui, width, height);
        assert_eq!(cells_text(&cells, x + 62, y, 3), "[x]");
        assert_eq!(cells_attributes(&cells, x + 62, y, 3), [0x78; 3]);
        assert_eq!(
            cells_text(&cells, x + 2, y + 1, 61),
            format!("╔{}╗", "═".repeat(59))
        );
        for (row, expected) in rows.iter().enumerate() {
            assert_eq!(cells_text(&cells, x + 2, y + 2 + row as u16, 61), *expected);
        }
        assert_eq!(cells_attributes(&cells, x, y + 2, 65), [0x70; 65]);
        // The shadow dims the summary under it.
        assert_eq!(cells_attributes(&cells, x + 65, y + 1, 2), [0, 0]);
        assert_eq!(cells_attributes(&cells, x + 2, y + 10, 2)[1], 0);
        assert_eq!(footer(&mut ui, width, height), blank_footer(width));
        key(&mut ui, KeyCode::Enter);
        assert_eq!(analysis_page(&ui), Some(AnalysisPage::Overview));
        assert!(!screen(&mut ui, width, height).contains("=Characteristics"));
        assert_unchanged(&mut ui, &image);
    }
}

#[test]
fn section_flags_panel_lists_the_set_bits_of_the_selected_row() {
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    press(
        &mut ui,
        &[KeyCode::F(8), KeyCode::F(6), KeyCode::Down, KeyCode::F(2)],
    );
    let frame = screen(&mut ui, 80, 25);
    for row in [
        "║ 80000000:Writeable        │ 00000040:Initialized      ║",
        "║ 40000000:Readable         │                           ║",
    ] {
        assert!(frame.contains(row), "{frame}");
    }
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("VirtSize"));
    assert_unchanged(&mut ui, &image);
}

#[test]
fn header_list_matches_hiew_rows_colors_and_paging() {
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(3)]);
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(
        cells_text(&cells, 4, 4, 72),
        "║ 00000080: Signature                            00004550/17744        ║"
    );
    assert_eq!(
        cells_text(&cells, 4, 20, 72),
        "║ 000000B0: Base of data                         00002000/8192         ║"
    );
    assert_eq!(
        cells_text(&cells, 4, 21, 72),
        format!("╚{}╝", "═".repeat(70))
    );
    assert_eq!(cells_attributes(&cells, 4, 4, 2), [0x50, 0x50]);
    assert_eq!(cells_attributes(&cells, 6, 4, 68), [0x0f; 68]);
    assert_eq!(cells_attributes(&cells, 6, 5, 68), [0x5f; 68]);
    assert!(cells_text(&cells, 0, 0, 80).contains("FWO"));
    let on = true;
    let off = false;
    assert_eq!(
        footer(&mut ui, 80, 25),
        slots(&[
            ("Help", on),
            ("", off),
            ("Edit", on),
            ("Undo", on),
            ("Gl", on),
            ("", off),
            ("", off),
            ("", off),
            ("Update", on),
            ("", off),
        ])
    );
    // PgDn scrolls a page and selects the last visible row; PgUp the first.
    key(&mut ui, KeyCode::PageDown);
    let cells = screen_cells(&mut ui, 80, 25);
    assert!(cells_text(&cells, 4, 4, 30).contains("000000B4: Image base"));
    assert_eq!(cells_attributes(&cells, 6, 20, 1), [0x0f]);
    key(&mut ui, KeyCode::PageUp);
    let cells = screen_cells(&mut ui, 80, 25);
    assert!(cells_text(&cells, 4, 4, 30).contains("00000080: Signature"));
    assert_eq!(cells_attributes(&cells, 6, 4, 1), [0x0f]);
    // F5 shows offsets from the PE signature.
    key(&mut ui, KeyCode::F(5));
    assert!(screen(&mut ui, 80, 25).contains("║ 00000006: Count of sections"));

    // 100x35 shows 27 rows.
    let cells = screen_cells(&mut ui, 100, 35);
    assert_eq!(
        cells_text(&cells, 14, 3, 72),
        format!("╔{}╗", "═".repeat(70))
    );
    assert!(cells_text(&cells, 14, 30, 72).contains("Win32 version"));
    assert_eq!(
        cells_text(&cells, 14, 31, 72),
        format!("╚{}╝", "═".repeat(70))
    );
    key(&mut ui, KeyCode::Esc);
    assert_eq!(analysis_page(&ui), Some(AnalysisPage::Overview));
    assert_unchanged(&mut ui, &image);
}

#[test]
fn value_editor_saturates_and_reports_values_too_great() {
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(3)]);
    // A typed letter that is not a digit opens an empty field.
    type_text(&mut ui, "G");
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(
        cells_text(&cells, 4, 11, 72),
        format!("╔{}╗", "═".repeat(70))
    );
    assert_eq!(cells_text(&cells, 35, 12, 9), "Signature");
    assert_eq!(cells_text(&cells, 53, 12, 11), "░".repeat(11));
    assert_eq!(cells_attributes(&cells, 53, 12, 11), [0x3f; 11]);
    assert_eq!(footer(&mut ui, 80, 25), blank_footer(80));
    assert!(ui.has_input_caret());
    type_text(&mut ui, "123456789ABC");
    assert_eq!(
        cells_text(&screen_cells(&mut ui, 80, 25), 53, 12, 11),
        "123456789AB"
    );
    key(&mut ui, KeyCode::Enter);
    // Input beyond 32 bits saturates, as in HIEW 8.63.
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(
        cells_text(&cells, 6, 4, 68),
        "00000080: Signature                            FFFFFFFF/4294967295  "
    );
    assert_eq!(cells_attributes(&cells, 6, 4, 1), [0x0e]);

    // A one-byte row rejects 1FF and keeps the text as eight digits.
    down(&mut ui, 9);
    type_text(&mut ui, "1FF");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Number too great"));
    key(&mut ui, KeyCode::Char(' '));
    let frame = screen(&mut ui, 80, 25);
    assert!(!frame.contains("Number too great"));
    assert!(
        frame.contains("Linker version major   000001FF░░░"),
        "{frame}"
    );
    key(&mut ui, KeyCode::Esc);
    // F4 restores the stored value of the selected row.
    press(&mut ui, &[KeyCode::Home, KeyCode::F(4)]);
    assert!(screen(&mut ui, 80, 25).contains("00004550/17744"));
    // Escape closes the list without a question.
    key(&mut ui, KeyCode::Esc);
    assert_eq!(analysis_page(&ui), Some(AnalysisPage::Overview));
    assert_unchanged(&mut ui, &image);
}

#[test]
fn wide_editors_and_questions_sit_where_hiew_draws_them() {
    // HIEW 8.63 at 100x35: the value editor of the first row and the
    // ObjTbl question.
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(3), KeyCode::F(3)]);
    let cells = screen_cells(&mut ui, 100, 35);
    assert_eq!(
        cells_text(&cells, 14, 16, 72),
        format!("╔{}╗", "═".repeat(70))
    );
    assert_eq!(cells_text(&cells, 45, 17, 9), "Signature");
    assert_eq!(cells_text(&cells, 63, 17, 11), "00004550░░░");
    assert_eq!(cells_attributes(&cells, 63, 17, 11), [0x3f; 11]);
    press(
        &mut ui,
        &[
            KeyCode::Esc,
            KeyCode::Esc,
            KeyCode::F(6),
            KeyCode::Down,
            KeyCode::F(7),
        ],
    );
    key(&mut ui, KeyCode::Esc);
    let cells = screen_cells(&mut ui, 100, 35);
    assert_eq!(cells_text(&cells, 71, 15, 3), "[x]");
    assert_eq!(
        cells_text(&cells, 28, 16, 44),
        format!("╔{}╗", "═".repeat(42))
    );
    assert_eq!(
        cells_text(&cells, 34, 17, 32),
        "Keep the changed section table ?"
    );
    assert_eq!(cells_text(&cells, 41, 18, 17), " (Y)es or (N)o ? ");
    assert_eq!(cells_attributes(&cells, 26, 17, 48), [0x4e; 48]);
    assert_eq!(cells_attributes(&cells, 74, 17, 2), [0, 0]);
    assert_eq!(cells_attributes(&cells, 28, 20, 48), [0; 48]);
    type_text(&mut ui, "n");
    assert_unchanged(&mut ui, &image);
}

#[test]
fn bits_editor_toggles_restores_and_highlights_changed_bits() {
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(3)]);
    down(&mut ui, 7);
    key(&mut ui, KeyCode::F(3));
    let row = |ui: &mut Ui<MemorySource>| cells_text(&screen_cells(ui, 80, 25), 35, 14, 24);
    assert_eq!(row(&mut ui), "00000001 00000011 ▌ 0103");
    let on = true;
    assert_eq!(
        footer(&mut ui, 80, 25)[..3],
        slots(&[("Help", on), ("Not", on), ("Undo", on)])
    );
    key(&mut ui, KeyCode::F(2));
    assert_eq!(row(&mut ui), "10000001 00000011 ▌ 8103");
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(cells_attributes(&cells, 35, 14, 2), [0x7f, 0x70]);
    assert_eq!(cells_attributes(&cells, 55, 14, 2), [0x7f, 0x70]);
    type_text(&mut ui, "1");
    assert_eq!(row(&mut ui), "11000001 00000011 ▌ C103");
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(row(&mut ui), "10000001 00000011 ▌ 8103");
    // A letter blanks the function bar, as in HIEW 8.63.
    type_text(&mut ui, "A");
    assert_eq!(footer(&mut ui, 80, 25), blank_footer(80));
    key(&mut ui, KeyCode::Enter);
    let cells = screen_cells(&mut ui, 80, 25);
    assert!(cells_text(&cells, 6, 11, 68).contains("8103/33027"));
    assert_eq!(cells_attributes(&cells, 6, 11, 1), [0x0e]);
    key(&mut ui, KeyCode::Esc);
    assert_unchanged(&mut ui, &image);
}

#[test]
fn machine_list_writes_the_selected_code() {
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    press(
        &mut ui,
        &[KeyCode::F(8), KeyCode::F(3), KeyCode::Down, KeyCode::F(3)],
    );
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(
        cells_text(&cells, 30, 3, 20),
        format!("╔{}╗", "═".repeat(18))
    );
    assert_eq!(cells_text(&cells, 30, 4, 20), "║ Intel386         ║");
    assert_eq!(cells_attributes(&cells, 32, 4, 16), [0x0f; 16]);
    assert_eq!(cells_attributes(&cells, 32, 5, 16), [0x31; 16]);
    assert_eq!(cells_attributes(&cells, 52, 5, 2), [0x07, 0x07]);
    press(&mut ui, &[KeyCode::Down, KeyCode::Enter]);
    assert!(
        screen(&mut ui, 80, 25)
            .contains("00000084: Machine                              014D/Intel486")
    );
    key(&mut ui, KeyCode::Esc);
    assert_unchanged(&mut ui, &image);
}

#[test]
fn header_update_stages_one_undoable_edit_for_save() {
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(3)]);
    down(&mut ui, 3);
    type_text(&mut ui, "4");
    key(&mut ui, KeyCode::Enter);
    // Nothing reaches the document before Update.
    assert_eq!(bytes(&mut ui), image);
    key(&mut ui, KeyCode::F(9));
    assert!(ui.dialog.is_none());
    assert!(ui.editor.is_editing());
    assert!(ui.editor.document().is_dirty());
    let mut expected = image.clone();
    expected[0x88..0x8c].copy_from_slice(&[4, 0, 0, 0]);
    assert_eq!(bytes(&mut ui), expected);
    assert!(ui.message.contains("F9 saves"), "{}", ui.message);
    ui.editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut ui), image);
    ui.editor.dispatch(Command::Redo).unwrap();
    assert_eq!(bytes(&mut ui), expected);
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
}

fn alt_f5(ui: &mut Ui<MemorySource>) {
    ui.key(KeyEvent::new(KeyCode::F(5), KeyModifiers::ALT));
}

/// The image base that the current analysis uses for addresses.
fn analyzed_base(ui: &mut Ui<MemorySource>) -> Option<u64> {
    ui.editor.refresh_analysis();
    ui.editor
        .executable()
        .and_then(|image| image.image_base)
        .map(VirtualAddress::get)
}

#[test]
fn hdr_24_alt_f5_edits_only_the_pe64_image_base() {
    // A certificate directory and a stored checksum must survive the edit.
    let mut image = fixture::image(64, 0x8664);
    let directories = fixture::OPTIONAL + 112;
    image[directories + 32..directories + 40].copy_from_slice(&[0, 0x0a, 0, 0, 8, 0, 0, 0]);
    image[0xd8..0xdc].copy_from_slice(&0x1234_u32.to_le_bytes());
    image.extend([8, 0, 0, 0, 0, 2, 2, 0]);
    let mut ui = ui(&image);
    key(&mut ui, KeyCode::F(8));
    alt_f5(&mut ui);
    // The list shows the stored field under its value editor.
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.contains("000000B0: Image base"), "{frame}");
    assert!(frame.contains("0000000140000000░░░░░░"), "{frame}");
    assert!(ui.has_input_caret());

    type_text(&mut ui, "FFFFFFFF80000000");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), image, "Update has not run");
    assert_eq!(analyzed_base(&mut ui), Some(0x1_4000_0000));
    key(&mut ui, KeyCode::F(9));
    assert_eq!(
        ui.message,
        "Header ImageBase 140000000 -> FFFFFFFF80000000 staged | F9 saves | Esc discards"
    );
    let mut expected = image.clone();
    expected[0xb0..0xb8].copy_from_slice(&0xffff_ffff_8000_0000_u64.to_le_bytes());
    assert_eq!(bytes(&mut ui), expected);

    // Addresses follow the stored base after the edit, undo and redo.
    let section = |ui: &mut Ui<MemorySource>| {
        ui.editor.refresh_analysis();
        let image = ui.editor.executable().unwrap();
        [0x1_4000_1000, 0xffff_ffff_8000_1000]
            .map(|address| image.va_to_file(VirtualAddress::new(address)).ok())
            .map(|offset| offset.map(FileOffset::get))
    };
    let moved = [None, Some(0x400)];
    let stored = [Some(0x400), None];
    assert_eq!(section(&mut ui), moved);
    ui.editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut ui), image);
    assert_eq!(section(&mut ui), stored);
    ui.editor.dispatch(Command::Redo).unwrap();
    assert_eq!(bytes(&mut ui), expected);
    assert_eq!(section(&mut ui), moved);
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
}

#[test]
fn hdr_24_canceled_and_unchanged_image_bases_stage_nothing() {
    let image = fixture::image(64, 0x8664);
    let mut ui = ui(&image);
    // Escape leaves the value, the list and the summary one at a time.
    key(&mut ui, KeyCode::F(8));
    alt_f5(&mut ui);
    type_text(&mut ui, "180000000");
    press(&mut ui, &[KeyCode::Esc]);
    let frame = screen(&mut ui, 80, 25);
    assert!(
        frame.contains("Image base                           00000001`40000000"),
        "{frame}"
    );
    press(&mut ui, &[KeyCode::Esc]);
    assert_eq!(analysis_page(&ui), Some(AnalysisPage::Overview));
    assert_unchanged(&mut ui, &image);

    // An accepted value can still be undone in the list.
    alt_f5(&mut ui);
    type_text(&mut ui, "180000000");
    press(&mut ui, &[KeyCode::Enter, KeyCode::F(4), KeyCode::F(9)]);
    assert_unchanged(&mut ui, &image);
}

#[test]
fn hdr_24_out_of_range_image_bases_stay_reversible() {
    // More than 64 bits saturates like the other header values. The parser
    // then refuses the image, and Undo restores its addresses.
    let image = fixture::image(64, 0x8664);
    let mut ui = ui(&image);
    key(&mut ui, KeyCode::F(8));
    alt_f5(&mut ui);
    type_text(&mut ui, "12345678901234567890");
    press(&mut ui, &[KeyCode::Enter, KeyCode::F(9)]);
    let mut expected = image.clone();
    expected[0xb0..0xb8].fill(0xff);
    assert_eq!(bytes(&mut ui), expected);
    assert_ne!(analyzed_base(&mut ui), Some(0x1_4000_0000));
    ui.editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut ui), image);
    assert_eq!(analyzed_base(&mut ui), Some(0x1_4000_0000));
}

#[test]
fn hdr_24_alt_f5_edits_the_pe32_image_base_in_four_bytes() {
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    key(&mut ui, KeyCode::F(8));
    alt_f5(&mut ui);
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.contains("000000B4: Image base"), "{frame}");
    assert!(frame.contains("00400000░░░"), "{frame}");
    type_text(&mut ui, "10000000");
    press(&mut ui, &[KeyCode::Enter, KeyCode::F(9)]);
    assert_eq!(
        ui.message,
        "Header ImageBase 400000 -> 10000000 staged | F9 saves | Esc discards"
    );
    let mut expected = image.clone();
    expected[0xb4..0xb8].copy_from_slice(&0x1000_0000_u32.to_le_bytes());
    assert_eq!(bytes(&mut ui), expected);
    assert_eq!(analyzed_base(&mut ui), Some(0x1000_0000));
    ui.editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut ui), image);
    assert_eq!(analyzed_base(&mut ui), Some(0x40_0000));
}

#[test]
fn hdr_24_image_base_key_needs_a_writable_checked_pe_header() {
    let help_row = |ui: &mut Ui<MemorySource>| {
        key(ui, KeyCode::F(1));
        let frame = screen(ui, 80, 25);
        key(ui, KeyCode::Esc);
        frame.contains("Alt-F5   - ImBase - Edit the image base in the header")
    };
    let pe64 = fixture::image(64, 0x8664);
    let pe32 = fixture::image(32, 0x14c);
    let mut unchecked = pe64.clone();
    unchecked.truncate(0xb4);
    for (name, mut ui, image, available) in [
        ("PE32+", ui(&pe64), &pe64, true),
        ("read-only", read_only(&pe64), &pe64, false),
        ("truncated", ui(&unchecked), &unchecked, false),
        ("PE32", ui(&pe32), &pe32, true),
        ("read-only PE32", read_only(&pe32), &pe32, false),
    ] {
        key(&mut ui, KeyCode::F(8));
        assert_eq!(analysis_page(&ui), Some(AnalysisPage::Overview), "{name}");
        assert_eq!(help_row(&mut ui), available, "{name}");
        alt_f5(&mut ui);
        assert_eq!(ui.has_input_caret(), available, "{name}");
        press(&mut ui, &[KeyCode::Esc, KeyCode::Esc]);
        assert_unchanged(&mut ui, image);
    }
}

#[test]
fn checksum_row_calculates_the_image_checksum() {
    // HIEW 8.63 F3 on the Checksum row puts the calculated value in the list.
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(3)]);
    down(&mut ui, 29);
    key(&mut ui, KeyCode::F(3));
    finish_checksum(&mut ui);
    let cells = screen_cells(&mut ui, 80, 25);
    assert!(
        cells_text(&cells, 6, 20, 68)
            .starts_with("000000D8: Checksum                             00007B57/31575")
    );
    assert_eq!(cells_attributes(&cells, 6, 20, 1), [0x0e]);
    key(&mut ui, KeyCode::F(9));
    let mut expected = image.clone();
    expected[0xd8..0xdc].copy_from_slice(&0x7b57_u32.to_le_bytes());
    assert_eq!(bytes(&mut ui), expected);
}

/// Every changed byte run between two images as `(offset, after)`.
fn changes(before: &[u8], after: &[u8]) -> Vec<(usize, Vec<u8>)> {
    let mut runs: Vec<(usize, Vec<u8>)> = Vec::new();
    for (offset, (old, new)) in before.iter().zip(after).enumerate() {
        if old == new {
            continue;
        }
        match runs.last_mut() {
            Some((start, bytes)) if *start + bytes.len() == offset => bytes.push(*new),
            _ => runs.push((offset, vec![*new])),
        }
    }
    runs
}

#[test]
fn section_table_update_stages_and_returns_to_the_summary() {
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(6)]);
    let on = true;
    let off = false;
    let functions = |flags, update| {
        slots(&[
            ("Help", on),
            ("Flags", flags),
            ("Edit", on),
            ("Add", on),
            ("RVA", flags),
            ("Offset", flags),
            ("Clear", on),
            ("Delete", on),
            ("Update", update),
            ("", off),
        ])
    };
    assert_eq!(footer(&mut ui, 80, 25), functions(on, off));
    let wide = footer(&mut ui, 100, 35);
    assert_eq!(wide[10..], slots(&[("Up", off), ("Down", on)]));
    press(&mut ui, &[KeyCode::Down, KeyCode::F(7)]);
    assert_eq!(footer(&mut ui, 80, 25), functions(off, on));
    assert_eq!(bytes(&mut ui), image);
    key(&mut ui, KeyCode::F(9));
    assert_eq!(analysis_page(&ui), Some(AnalysisPage::Overview));
    assert!(ui.editor.is_editing());
    // HIEW 8.63 writes the same runs for F7 F9 on the second row.
    assert_eq!(
        changes(&image, &bytes(&mut ui)),
        [
            (0x1a0, vec![0; 5]),
            (0x1a8, vec![0]),
            (0x1ad, vec![0]),
            (0x1b1, vec![0]),
            (0x1b5, vec![0]),
            (0x1c4, vec![0]),
            (0x1c7, vec![0]),
        ]
    );
    ui.editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut ui), image);
}

#[test]
fn objtbl_drops_offset_out_after_delete_like_hiew() {
    // HIEW 8.63 names ObjTbl's bottom frame `Offset out` when the cursor
    // lies in no section. F8 Delete removes the label until the table
    // closes; Add, Clear, moves and the cursor keys keep it.
    let labeled = format!("╚═ Offset out {}╝", "═".repeat(48));
    let plain = format!("╚{}╝", "═".repeat(61));
    for (width, height, x, y) in [(80, 25, 8, 19), (100, 35, 18, 24)] {
        let bottom = |ui: &mut Ui<MemorySource>| {
            let cells = screen_cells(ui, width, height);
            assert_eq!(cells_attributes(&cells, x, y, 63), [0x30; 63]);
            cells_text(&cells, x, y, 63)
        };
        let image = fixture::image(32, 0x14c);
        let mut ui = ui(&image);
        press(&mut ui, &[KeyCode::F(8), KeyCode::F(6)]);
        assert_eq!(bottom(&mut ui), labeled, "{width}");
        press(&mut ui, &[KeyCode::Down, KeyCode::F(7), KeyCode::F(4)]);
        press(&mut ui, &[KeyCode::F(11), KeyCode::F(12)]);
        assert_eq!(bottom(&mut ui), labeled, "{width}");
        press(&mut ui, &[KeyCode::Home, KeyCode::Down, KeyCode::F(8)]);
        assert_eq!(bottom(&mut ui), plain, "{width}");
        press(&mut ui, &[KeyCode::Up, KeyCode::Down, KeyCode::F(4)]);
        assert_eq!(bottom(&mut ui), plain, "{width}");
        // Leaving without the changes and opening ObjTbl again shows it.
        key(&mut ui, KeyCode::Esc);
        type_text(&mut ui, "n");
        key(&mut ui, KeyCode::F(6));
        assert_eq!(bottom(&mut ui), labeled, "{width}");
        assert_eq!(bytes(&mut ui), image);

        // With the cursor in .data no label shows, before or after Delete.
        let mut ui = super::ui(&image);
        ui.editor
            .dispatch(Command::GotoFileTarget(FileOffset::new(0x600)))
            .unwrap();
        press(&mut ui, &[KeyCode::F(8), KeyCode::F(6)]);
        assert_eq!(bottom(&mut ui), plain, "{width}");
        key(&mut ui, KeyCode::F(8));
        assert_eq!(bottom(&mut ui), plain, "{width}");
        assert_eq!(bytes(&mut ui), image);
    }
}

#[test]
fn escape_asks_before_leaving_a_changed_table() {
    for (answer, staged) in [('y', true), ('n', false)] {
        let image = fixture::image(32, 0x14c);
        let mut ui = ui(&image);
        press(
            &mut ui,
            &[KeyCode::F(8), KeyCode::F(6), KeyCode::Down, KeyCode::F(11)],
        );
        // Moving the row back still counts as a change, as in HIEW 8.63.
        key(&mut ui, KeyCode::F(12));
        assert_eq!(footer(&mut ui, 80, 25)[8], ("Update".to_owned(), true));
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::Esc);
        let cells = screen_cells(&mut ui, 80, 25);
        assert_eq!(
            cells_text(&cells, 24, 12, 32),
            "Keep the changed section table ?"
        );
        assert_eq!(cells_text(&cells, 31, 13, 17), " (Y)es or (N)o ? ");
        assert_eq!(cells_attributes(&cells, 20, 12, 1), [0x4e]);
        assert_eq!(footer(&mut ui, 80, 25), blank_footer(80));
        // Other keys keep the question.
        key(&mut ui, KeyCode::F(9));
        assert!(screen(&mut ui, 80, 25).contains("(Y)es or (N)o"));
        type_text(&mut ui, &answer.to_string());
        assert_eq!(analysis_page(&ui), Some(AnalysisPage::Overview));
        assert_eq!(ui.editor.is_editing(), staged);
        assert_eq!(bytes(&mut ui) != image, staged);
    }
}

#[test]
fn enter_on_a_changed_table_asks_then_follows_the_working_row() {
    // HIEW 8.63 asks the same question; after either answer it moves to the
    // selected row of the working copy, here .data at file offset 600h.
    for (answer, staged) in ['y', 'n'].into_iter().zip([true, false]) {
        let image = fixture::image(32, 0x14c);
        let mut ui = ui(&image);
        press(
            &mut ui,
            &[KeyCode::F(8), KeyCode::F(6), KeyCode::Down, KeyCode::F(12)],
        );
        key(&mut ui, KeyCode::Enter);
        assert!(screen(&mut ui, 80, 25).contains("Keep the changed section table ?"));
        // Escape returns to the table.
        key(&mut ui, KeyCode::Esc);
        assert!(screen(&mut ui, 80, 25).contains("3 .data"));
        key(&mut ui, KeyCode::Enter);
        type_text(&mut ui, &answer.to_string());
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor().get(), 0x600);
        assert_eq!(ui.editor.is_editing(), staged);
        let mut expected = image.clone();
        if staged {
            let (second, third) = (0x1a0, 0x1c8);
            expected[second..second + 40].copy_from_slice(&image[third..third + 40]);
            expected[third..third + 40].copy_from_slice(&image[second..second + 40]);
        }
        assert_eq!(bytes(&mut ui), expected);
    }
}

/// Press keys in an editor that analyzes the file on its worker, and do the
/// work of the worker after each one, as the session does.
pub(super) fn press_deferred(ui: &mut Ui<MemorySource>, codes: &[KeyCode]) {
    let canceled = std::sync::atomic::AtomicBool::new(false);
    ui.cooperative_analysis = true;
    for &code in codes {
        key(ui, code);
        while let Some(preparation) = ui.analysis_preparation.take() {
            let prepared = match preparation {
                AnalysisPreparation::PeSummary => ui.editor.prepare_pe_summary(&canceled),
                _ => ui
                    .editor
                    .prepare_analysis(preparation.needs_symbols(), &canceled),
            };
            ui.editor.apply_analysis(prepared.unwrap()).unwrap();
            ui.complete_preparation(preparation);
        }
    }
}

#[test]
fn the_worker_does_not_open_the_header_over_the_section_that_enter_followed() {
    let image = fixture::image(32, 0x14c);
    for (answer, staged) in [('y', true), ('n', false)] {
        let mut ui = ui(&image);
        press_deferred(
            &mut ui,
            &[
                KeyCode::F(8),
                KeyCode::F(6),
                KeyCode::Down,
                KeyCode::F(12),
                KeyCode::Enter,
                KeyCode::Char(answer),
            ],
        );
        assert!(ui.dialog.is_none(), "{answer}");
        assert_eq!(ui.editor.cursor().get(), 0x600);
        if staged {
            assert_eq!(ui.message, "Section table staged | F9 saves | Esc discards");
            assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
        } else {
            assert_eq!(bytes(&mut ui), image);
        }
    }
}

#[test]
fn a_section_table_update_names_the_key_that_saves_in_each_window() {
    let image = fixture::image(32, 0x14c);
    for deferred in [false, true] {
        let mut ui = ui(&image);
        let keys = [KeyCode::F(8), KeyCode::F(6), KeyCode::F(4), KeyCode::F(9)];
        if deferred {
            press_deferred(&mut ui, &keys);
        } else {
            press(&mut ui, &keys);
        }
        // F9 is Export in the header window.
        assert_eq!(analysis_page(&ui), Some(AnalysisPage::Overview));
        assert_eq!(
            ui.message,
            "Section table staged | Close the header, then F9 saves"
        );
        key(&mut ui, KeyCode::Esc);
        assert!(ui.dialog.is_none());
        assert_eq!(
            ui.message,
            "Header changes staged | F9 saves | Esc discards"
        );
        assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
    }
}

#[test]
fn shift_dialogs_move_this_and_later_rows() {
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    press(
        &mut ui,
        &[KeyCode::F(8), KeyCode::F(6), KeyCode::Down, KeyCode::F(5)],
    );
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(cells_text(&cells, 48, 10, 3), "[x]");
    assert_eq!(cells_text(&cells, 30, 11, 19), "╔═══ Shift RVA ═══╗");
    assert_eq!(
        cells_text(&cells, 32, 12, 15),
        format!("+0{}", "░".repeat(13))
    );
    assert_eq!(cells_attributes(&cells, 32, 12, 15), [0x3f; 15]);
    // The shadow dims the table under it.
    assert_eq!(cells_attributes(&cells, 30, 15, 2), [0, 0]);
    type_text(&mut ui, "-1000");
    key(&mut ui, KeyCode::Enter);
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.contains("2 .data    00000084 00001000"), "{frame}");
    assert!(frame.contains("3 .rsrc    00000040 00002000"), "{frame}");
    key(&mut ui, KeyCode::F(6));
    assert!(screen(&mut ui, 80, 25).contains(" Shift Offset "));
    type_text(&mut ui, "12G");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Invalid number"));
    key(&mut ui, KeyCode::Char(' '));
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.contains("12G"), "{frame}");
    // The next character replaces the kept text.
    type_text(&mut ui, "200");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("00000200 00000800 C0000040"));
    key(&mut ui, KeyCode::F(9));
    assert_eq!(
        changes(&image, &bytes(&mut ui)),
        [
            (0x1ad, vec![0x10]),
            (0x1b5, vec![8]),
            (0x1d5, vec![0x20]),
            (0x1dd, vec![0x0a]),
        ]
    );
}

#[test]
fn add_offers_to_expand_a_full_header() {
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(6)]);
    for _ in 0..14 {
        key(&mut ui, KeyCode::F(4));
    }
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(cells_text(&cells, 31, 12, 17), "Expand the header");
    // Only Y and N answer.
    key(&mut ui, KeyCode::F(4));
    assert!(screen(&mut ui, 80, 25).contains("Expand the header"));
    type_text(&mut ui, "n");
    assert!(screen(&mut ui, 80, 25).contains("16 #16"));
    key(&mut ui, KeyCode::F(4));
    type_text(&mut ui, "y");
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.contains("17 #17      00000000 00004000"), "{frame}");
    // The stored section data moves by one file alignment unit.
    key(&mut ui, KeyCode::Home);
    let frame = screen(&mut ui, 80, 25);
    assert!(
        frame.contains("1 .text    00000180 00001000 00000200 00000600"),
        "{frame}"
    );
    assert!(
        frame.contains("3 .rsrc    00000040 00003000 00000200 00000A00"),
        "{frame}"
    );
    key(&mut ui, KeyCode::F(9));
    let staged = bytes(&mut ui);
    assert_eq!(staged.len(), image.len() + 0x200);
    assert_eq!(staged[0x600..], image[0x400..]);
    assert_eq!(staged[0xd4..0xd8], 0x600_u32.to_le_bytes());
    ui.editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut ui), image);
}

#[test]
fn the_field_of_a_section_name_has_one_cell_for_each_byte() {
    for (name, shown) in [
        (&b"ab\x80cdefg"[..], "abÇcdefg"),
        (b"\x01\x80\xe9\xff\\", "☺ÇΘ\u{a0}\\░░░"),
        ("é名".as_bytes(), "├⌐σÉì░░░"),
        (b"\xe9\xe9\xe9\xe9", "ΘΘΘΘ░░░░"),
    ] {
        let mut image = fixture::image(32, 0x14c);
        image[0x178..0x180].fill(0);
        image[0x178..0x178 + name.len()].copy_from_slice(name);
        let open = [KeyCode::F(8), KeyCode::F(6), KeyCode::F(3), KeyCode::F(3)];
        let field = |ui: &mut Ui<MemorySource>| {
            let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let caret = terminal.get_cursor_position().unwrap();
            let cells = terminal.backend().buffer();
            let start = (0..80)
                .rev()
                .find(|&x| x + 8 <= 80 && cells_text(cells, x, caret.y, 8) == shown)
                .unwrap_or_else(|| panic!("{shown}: {}", cells_text(cells, 0, caret.y, 80)));
            usize::from(caret.x - start)
        };
        let mut ui = ui(&image);
        press(&mut ui, &open);
        assert_eq!(field(&mut ui), name.len());
        key(&mut ui, KeyCode::Home);
        assert_eq!(field(&mut ui), 0);

        // Enter without a change keeps every byte.
        press(&mut ui, &[KeyCode::Enter, KeyCode::F(9), KeyCode::F(9)]);
        assert_unchanged(&mut ui, &image);

        // The field takes characters until the name has eight bytes.
        let mut ui = super::ui(&image);
        press(&mut ui, &open);
        key(&mut ui, KeyCode::End);
        type_text(&mut ui, "xyzxyzxyz");
        press(&mut ui, &[KeyCode::Enter, KeyCode::F(9), KeyCode::F(9)]);
        let mut expected = name.to_vec();
        expected.extend(b"xyzxyzxyz");
        expected.truncate(8);
        assert_eq!(bytes(&mut ui)[0x178..0x180], expected);
    }
}

#[test]
fn section_record_editor_stores_names_in_the_working_copy() {
    let image = fixture::image(32, 0x14c);
    let mut ui = ui(&image);
    press(
        &mut ui,
        &[KeyCode::F(8), KeyCode::F(6), KeyCode::F(3), KeyCode::F(3)],
    );
    type_text(&mut ui, "ab");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(9));
    // The record returns to the table, which still holds the change.
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.contains("1 ab       00000180"), "{frame}");
    assert_eq!(bytes(&mut ui), image);
    key(&mut ui, KeyCode::F(9));
    assert_eq!(
        changes(&image, &bytes(&mut ui)),
        [(0x178, b"ab\0\0\0".to_vec())]
    );
}

#[test]
fn read_only_documents_keep_pe_edits_unavailable() {
    let image = fixture::image(32, 0x14c);
    let mut ui = read_only(&image);
    key(&mut ui, KeyCode::F(8));
    assert_eq!(footer(&mut ui, 80, 25)[2], ("Edit".to_owned(), false));
    key(&mut ui, KeyCode::F(3));
    assert!(!screen(&mut ui, 80, 25).contains("00000080: Signature"));
    key(&mut ui, KeyCode::F(6));
    let bar = footer(&mut ui, 80, 25);
    for slot in [2, 3, 4, 5, 6, 7, 8] {
        assert!(!bar[slot].1, "{bar:?}");
    }
    assert!(bar[1].1, "Flags shows bits without editing");
    press(
        &mut ui,
        &[KeyCode::F(7), KeyCode::F(8), KeyCode::F(4), KeyCode::Esc],
    );
    assert_eq!(analysis_page(&ui), Some(AnalysisPage::Overview));
    assert_unchanged(&mut ui, &image);
}

/// Run a checksum scan that a key started, as the event loop does.
fn finish_checksum(ui: &mut Ui<MemorySource>) {
    if ui.checksum_scanning() {
        let result = pe_checksum::calculate(&mut ui.editor, |_| Ok(None), |_, _| Ok(())).unwrap();
        ui.complete_checksum(result);
    }
}

#[test]
fn old_header_reads_any_pe_stub_like_hiew() {
    // HIEW 8.63 F8 F8 on stubs that DOS could load or not: the panel shows
    // the stored words, the overlay length and entry offset in 32 bits, and
    // the NewExe row only for a relocation table address of 0 or from 40h.
    // Hiewbie offers each jump whose target lies in the file; HIEW moves to
    // the end of the file instead (H21-18).
    let (on, off) = (true, false);
    for (name, words, overlay, entry, new_exe, jumps) in [
        (
            "zero",
            &[][..],
            "00000A00",
            "00000000",
            on,
            [on, on, on, on],
        ),
        (
            "p0h4",
            &[(2, 0x90), (8, 4)][..],
            "00000B70",
            "00000040",
            on,
            [off, on, on, on],
        ),
        (
            "tail",
            &[(2, 0x200), (4, 1), (8, 4)],
            "00000800",
            "00000040",
            on,
            [on; 4],
        ),
        (
            "hdr",
            &[(2, 0x90), (4, 1), (8, 0x40)],
            "00000970",
            "00000400",
            on,
            [on; 4],
        ),
        (
            "cs",
            &[(2, 0x90), (4, 1), (8, 4), (20, 0x10), (22, 0xfff0)],
            "00000970",
            "000FFF50",
            on,
            [on, on, off, on],
        ),
        (
            "cpmax",
            &[(2, 0xffff), (4, 0xffff), (8, 4)],
            "FDFF0E01",
            "00000040",
            on,
            [off, on, on, on],
        ),
        (
            "rel3c",
            &[(2, 0x90), (4, 1), (6, 1), (8, 4), (24, 0x3c)],
            "00000970",
            "00000040",
            off,
            [on, on, on, off],
        ),
        (
            "wrap",
            &[(2, 0x90), (4, 1), (8, 0xffff), (20, 0xffff), (22, 0xffff)],
            "00000970",
            "0020FFDF",
            on,
            [on, off, off, on],
        ),
    ] {
        let mut image = fixture::image(32, 0x14c);
        for &(offset, value) in words {
            image[offset..offset + 2].copy_from_slice(&u16::to_le_bytes(value));
        }
        let mut ui = ui(&image);
        key(&mut ui, KeyCode::F(8));
        assert_eq!(
            footer(&mut ui, 80, 25)[7],
            ("OldHdr".to_owned(), on),
            "{name}"
        );
        key(&mut ui, KeyCode::F(8));
        assert_eq!(
            analysis_page(&ui),
            Some(AnalysisPage::DosStubHeader),
            "{name}"
        );
        for (width, height, x, top) in [(80, 25, 18, 4), (100, 35, 28, 9)] {
            let top = top + u16::from(!new_exe);
            let cells = screen_cells(&mut ui, width, height);
            let row = |y| cells_text(&cells, x, y, 44);
            let pages = u16::from_le_bytes([image[4], image[5]]);
            let entry_row = top + 14 + u16::from(new_exe);
            let expected = [
                (top, format!("╔{:═^42}╗", " at 00000000 ")),
                (
                    top + 3,
                    format!("║ Pages in file{:>27} ║", format!("{pages:04X}")),
                ),
                (
                    top + 13,
                    format!("║ Overlay length                  {overlay} ║"),
                ),
                (
                    entry_row,
                    format!("║ Entry point                     {entry} ║"),
                ),
                (entry_row + 1, format!("╚{}╝", "═".repeat(42))),
            ];
            for (y, text) in expected {
                assert_eq!(row(y), text, "{name} {width}x{height}");
            }
            let new_exe_row = "║ NewExe offset                   00000080 ║";
            assert_eq!(row(top + 14) == new_exe_row, new_exe, "{name}");
            for y in top..=entry_row + 1 {
                assert_eq!(
                    cells_attributes(&cells, x, y, 44),
                    [0x70; 44],
                    "{name} row {y}"
                );
            }
        }
        let [overlay_jump, image_jump, entry_jump, new_exe_jump] = jumps;
        assert_eq!(
            footer(&mut ui, 80, 25),
            slots(&[
                ("Help", on),
                ("GoOvr", overlay_jump),
                // #958: Edit opens HIEW's DOS header list.
                ("Edit", on),
                ("Image", image_jump),
                ("Entry", entry_jump),
                ("NewExe", new_exe_jump),
                ("", off),
                ("NewHdr", on),
                ("", off),
                ("GoHdr", on),
            ]),
            "{name}"
        );
        assert_unchanged(&mut ui, &image);
    }
}

#[test]
fn old_header_jumps_follow_the_stored_words() {
    // HIEW 8.63 moves to the overlay, load module, entry and PE header that
    // the stored words name, whether or not DOS could load the stub.
    for (words, slot, target) in [
        (&[][..], 2, 0),
        (&[][..], 6, 0x80),
        (&[(2, 0x200), (4, 1), (8, 4)][..], 2, 0x200),
        (&[(2, 0x90), (8, 4)][..], 5, 0x40),
        (&[(2, 0x90), (4, 1), (8, 0x40)][..], 4, 0x400),
        (&[(2, 0x90), (4, 1), (8, 4), (20, 0x100)][..], 5, 0x140),
    ] {
        let mut image = fixture::image(32, 0x14c);
        for &(offset, value) in words {
            image[offset..offset + 2].copy_from_slice(&u16::to_le_bytes(value));
        }
        let mut ui = ui(&image);
        ui.editor
            .dispatch(Command::GotoFileTarget(FileOffset::new(0x300)))
            .unwrap();
        press(&mut ui, &[KeyCode::F(8), KeyCode::F(8), KeyCode::F(slot)]);
        assert!(ui.dialog.is_none(), "{words:?} F{slot}");
        assert_eq!(ui.editor.cursor().get(), target, "{words:?} F{slot}");
        assert_eq!(bytes(&mut ui), image);
    }
}

/// OldHdr F3 on `image`: the DOS header list of HIEW 8.63 (#958).
fn dos_list(image: &[u8]) -> Ui<MemorySource> {
    let mut ui = ui(image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(8), KeyCode::F(3)]);
    ui
}

/// `sections-32.exe` with the DOS words of the HIEW 8.63 capture.
fn dos_words_image() -> Vec<u8> {
    let mut image = fixture::image(32, 0x14c);
    let words = [
        0x5a4d, 0x0090, 0x0003, 0x0001, 0x0004, 0x0010, 0xffff, 0x0020, 0x00b8, 0x1234, 0x0005,
        0x0006, 0x0040, 0x0007_u16,
    ];
    for (index, word) in words.into_iter().enumerate() {
        image[index * 2..index * 2 + 2].copy_from_slice(&word.to_le_bytes());
    }
    image
}

#[test]
fn dos_stub_list_matches_hiew_cells_at_80x25_and_100x35() {
    // HIEW 8.63, sections-32.exe, F8 F8 F3.
    let image = fixture::image(32, 0x14c);
    let mut ui = dos_list(&image);
    let rows = [
        "║ 00000000: Signature                            5A4D/23117            ║",
        "║ 00000002: Bytes on last page                   0000/0                ║",
        "║ 00000004: Pages in file                        0000/0                ║",
        "║ 00000006: Relocations count                    0000/0                ║",
        "║ 00000008: Paragraphs in header                 0000/0                ║",
        "║ 0000000A: Minimum memory                       0000/0                ║",
        "║ 0000000C: Maximum memory                       0000/0                ║",
        "║ 0000000E: SS                                   0000/0                ║",
        "║ 00000010: SP                                   0000/0                ║",
        "║ 00000012: Checksum                             0000/0                ║",
        "║ 00000014: IP                                   0000/0                ║",
        "║ 00000016: CS                                   0000/0                ║",
        "║ 00000018: Relocations table address            0000/0                ║",
        "║ 0000001A: Overlay number                       0000/0                ║",
        "║ 0000003C: NewExe offset                        00000080/128          ║",
    ];
    for (width, height, x, top) in [(80, 25, 4, 4), (100, 35, 14, 9)] {
        let cells = screen_cells(&mut ui, width, height);
        assert_eq!(cells_text(&cells, x + 71, top - 1, 3), "[x]");
        assert_eq!(cells_attributes(&cells, x + 71, top - 1, 3), [0x58; 3]);
        assert_eq!(
            cells_text(&cells, x, top, 72),
            format!("╔{}╗", "═".repeat(70)),
            "{width}x{height}"
        );
        for (row, text) in rows.iter().enumerate() {
            let y = top + 1 + row as u16;
            assert_eq!(cells_text(&cells, x, y, 72), *text, "{width}x{height}");
            let attribute = if row == 0 { 0x0f } else { 0x5f };
            assert_eq!(cells_attributes(&cells, x + 2, y, 68), [attribute; 68]);
            assert_eq!(cells_attributes(&cells, x - 2, y, 4), [0x50; 4]);
            assert_eq!(cells_attributes(&cells, x + 70, y, 4), [0x50; 4]);
            assert_eq!(cells_attributes(&cells, x + 74, y, 2), [0x03; 2]);
        }
        assert_eq!(
            cells_text(&cells, x, top + 16, 72),
            format!("╚{}╝", "═".repeat(70))
        );
        assert_eq!(cells_attributes(&cells, x, top + 18, 76), [0x03; 76]);
        assert!(cells_text(&cells, 0, 0, width).contains("FWO"));
    }
    let on = true;
    let off = false;
    assert_eq!(
        footer(&mut ui, 80, 25),
        slots(&[
            ("Help", on),
            ("", off),
            ("Edit", on),
            ("Undo", on),
            ("Gl", on),
            ("", off),
            ("", off),
            ("", off),
            ("Update", on),
            ("", off),
        ])
    );
    // Enter changes nothing; F5 counts from the header, which starts at 0.
    press(&mut ui, &[KeyCode::Enter, KeyCode::F(5)]);
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(cells_text(&cells, 4, 5, 72), rows[0]);
    assert!(ui.dialog.is_some());
    assert_unchanged(&mut ui, &image);
}

#[test]
fn dos_size_rows_calculate_both_words_from_the_file_length() {
    // HIEW 8.63: F3 on either size row puts the size of the file in both.
    for (extra, row, last, pages) in [
        (0, 1, "0000/0     ", "0005/5     "),
        (0, 2, "0000/0     ", "0005/5     "),
        (40, 1, "0028/40    ", "0006/6     "),
    ] {
        let mut image = dos_words_image();
        image.resize(image.len() + extra, 0);
        let mut ui = dos_list(&image);
        down(&mut ui, row);
        key(&mut ui, KeyCode::F(3));
        let cells = screen_cells(&mut ui, 80, 25);
        assert_eq!(cells_text(&cells, 53, 6, 11), last, "{extra} {row}");
        assert_eq!(cells_text(&cells, 53, 7, 11), pages, "{extra} {row}");
        // Both words differ from the stored 0090 and 0003.
        let (last_attribute, pages_attribute) = if row == 1 { (0x0e, 0x5e) } else { (0x5e, 0x0e) };
        assert_eq!(cells_attributes(&cells, 6, 6, 1), [last_attribute]);
        assert_eq!(cells_attributes(&cells, 6, 7, 1), [pages_attribute]);
        assert!(!ui.has_input_caret());
        assert_unchanged(&mut ui, &image);
    }
    // Alt+F3 edits the stored word instead.
    let image = dos_words_image();
    let mut ui = dos_list(&image);
    down(&mut ui, 1);
    alt(&mut ui, KeyCode::F(3));
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(
        cells_text(&cells, 4, 11, 72),
        format!("╔{}╗", "═".repeat(70))
    );
    assert_eq!(cells_text(&cells, 31, 12, 18), "Bytes on last page");
    assert_eq!(cells_text(&cells, 53, 12, 11), "00000090░░░");
    assert!(ui.has_input_caret());
}

#[test]
fn dos_value_editor_and_alert_sit_where_hiew_draws_them() {
    let image = fixture::image(32, 0x14c);
    let mut ui = dos_list(&image);
    down(&mut ui, 1);
    type_text(&mut ui, "1");
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(cells_text(&cells, 75, 10, 3), "[x]");
    assert_eq!(cells_text(&cells, 31, 12, 18), "Bytes on last page");
    assert_eq!(cells_text(&cells, 53, 12, 11), "1░░░░░░░░░░");
    assert_eq!(footer(&mut ui, 80, 25), blank_footer(80));
    type_text(&mut ui, "23456");
    key(&mut ui, KeyCode::Enter);
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(
        cells_text(&cells, 18, 11, 44),
        format!("╔{}╗", "═".repeat(42))
    );
    assert_eq!(cells_text(&cells, 32, 12, 16), "Number too great");
    key(&mut ui, KeyCode::Char(' '));
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(cells_text(&cells, 53, 12, 11), "00123456░░░");
    key(&mut ui, KeyCode::Esc);
    // The SP editor moves above the selected row, as for the PE list.
    down(&mut ui, 7);
    key(&mut ui, KeyCode::F(3));
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(
        cells_text(&cells, 4, 8, 72),
        format!("╔{}╗", "═".repeat(70))
    );
    assert_eq!(cells_text(&cells, 53, 9, 11), "00000000░░░");
    key(&mut ui, KeyCode::Esc);
    // The four-byte NewExe offset saturates at 32 bits.
    key(&mut ui, KeyCode::End);
    type_text(&mut ui, "123456789");
    key(&mut ui, KeyCode::Enter);
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(
        cells_text(&cells, 4, 19, 72),
        "║ 0000003C: NewExe offset                        FFFFFFFF/4294967295   ║"
    );
    assert_unchanged(&mut ui, &image);
}

#[test]
fn dos_list_escape_discards_and_f4_restores_the_row() {
    let image = fixture::image(32, 0x14c);
    let mut ui = dos_list(&image);
    type_text(&mut ui, "12");
    key(&mut ui, KeyCode::Enter);
    let cells = screen_cells(&mut ui, 80, 25);
    assert!(cells_text(&cells, 4, 5, 72).contains("0012/18"));
    assert_eq!(cells_attributes(&cells, 6, 5, 1), [0x0e]);
    key(&mut ui, KeyCode::F(4));
    assert!(cells_text(&screen_cells(&mut ui, 80, 25), 4, 5, 72).contains("5A4D/23117"));
    type_text(&mut ui, "12");
    key(&mut ui, KeyCode::Enter);
    // Escape returns to OldHdr without the change, and again to the view.
    key(&mut ui, KeyCode::Esc);
    assert_eq!(analysis_page(&ui), Some(AnalysisPage::DosStubHeader));
    assert!(screen(&mut ui, 80, 25).contains("Signature                           5A4D"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert!(!ui.editor.is_editing());
    assert_unchanged(&mut ui, &image);
}

#[test]
fn dos_list_update_stages_one_undoable_edit_for_save() {
    // HIEW 8.63 writes the file at once; hiewbie stages the change (H21-20).
    let image = fixture::image(32, 0x14c);
    let mut ui = dos_list(&image);
    down(&mut ui, 1);
    type_text(&mut ui, "1234");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(3));
    assert_eq!(bytes(&mut ui), image);
    key(&mut ui, KeyCode::F(9));
    assert!(ui.dialog.is_none());
    assert!(ui.editor.is_editing());
    assert!(ui.editor.document().is_dirty());
    assert_eq!(ui.message, "DOS header staged | F9 saves | Esc discards");
    let mut expected = image.clone();
    expected[2..6].copy_from_slice(&[0, 0, 5, 0]);
    assert_eq!(bytes(&mut ui), expected);
    ui.editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut ui), image);
    ui.editor.dispatch(Command::Redo).unwrap();
    assert_eq!(bytes(&mut ui), expected);
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);

    // The view shows the staged word in edit mode; Escape discards it.
    let mut ui = dos_list(&image);
    down(&mut ui, 1);
    type_text(&mut ui, "90");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(9));
    let shown = screen(&mut ui, 80, 25);
    assert!(shown.contains("EDITMODE"), "{shown}");
    assert!(shown.contains("00000000:  4D 5A 90 00-00 00"), "{shown}");
    key(&mut ui, KeyCode::Esc);
    assert!(!ui.editor.is_editing());
    assert_unchanged(&mut ui, &image);
}

#[test]
fn dos_list_is_unavailable_read_only() {
    let image = fixture::image(32, 0x14c);
    let mut ui = read_only(&image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(8)]);
    assert_eq!(footer(&mut ui, 80, 25)[2], ("Edit".to_owned(), false));
    key(&mut ui, KeyCode::F(3));
    assert!(!screen(&mut ui, 80, 25).contains("00000000: Signature"));
    assert_eq!(analysis_page(&ui), Some(AnalysisPage::DosStubHeader));
}

/// The 1504-byte text file of the HIEW 8.63 function-key sweep.
fn sweep_text() -> Vec<u8> {
    (0..32)
        .flat_map(|line| {
            format!("Line {line:02} abcdefghijklmnopqrstuvwxyz 0123456789\r\n").into_bytes()
        })
        .collect()
}

/// F3 in the MZ window that F8 opens on a file without an executable header.
fn raw_dos_list(bytes: &[u8]) -> Ui<MemorySource> {
    let mut ui = ui(bytes);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(3)]);
    ui
}

/// Whether the DOS list is drawn over the MZ window.
fn raw_list_open(ui: &mut Ui<MemorySource>) -> bool {
    analysis_page(ui) == Some(AnalysisPage::Overview)
        && screen(ui, 80, 25).contains("00000000: Signature")
}

#[test]
fn fk_19_raw_mz_edit_opens_hiews_dos_list_at_80x25_and_100x35() {
    // HIEW 8.63 on the sweep's text file: F8, then F3 in the MZ window.
    let text = sweep_text();
    let mut ui = raw_dos_list(&text);
    assert!(raw_list_open(&mut ui));
    let rows = [
        "║ 00000000: Signature                            694C/26956            ║",
        "║ 00000002: Bytes on last page                   656E/25966            ║",
        "║ 00000004: Pages in file                        3020/12320            ║",
        "║ 00000006: Relocations count                    2030/8240             ║",
        "║ 00000008: Paragraphs in header                 6261/25185            ║",
        "║ 0000000A: Minimum memory                       6463/25699            ║",
        "║ 0000000C: Maximum memory                       6665/26213            ║",
        "║ 0000000E: SS                                   6867/26727            ║",
        "║ 00000010: SP                                   6A69/27241            ║",
        "║ 00000012: Checksum                             6C6B/27755            ║",
        "║ 00000014: IP                                   6E6D/28269            ║",
        "║ 00000016: CS                                   706F/28783            ║",
        "║ 00000018: Relocations table address            7271/29297            ║",
        "║ 0000001A: Overlay number                       7473/29811            ║",
        "║ 0000003C: NewExe offset                        69686766/1768449894   ║",
    ];
    for (width, height, x, top) in [(80, 25, 4, 4), (100, 35, 14, 9)] {
        // HIEW hides the console caret in the list.
        assert!(!caret_visible(&mut ui, width, height), "{width}x{height}");
        let cells = screen_cells(&mut ui, width, height);
        assert_eq!(cells_text(&cells, x + 71, top - 1, 3), "[x]");
        assert_eq!(cells_attributes(&cells, x + 71, top - 1, 3), [0x58; 3]);
        assert_eq!(
            cells_text(&cells, x, top, 72),
            format!("╔{}╗", "═".repeat(70)),
            "{width}x{height}"
        );
        for (row, text) in rows.iter().enumerate() {
            let y = top + 1 + row as u16;
            assert_eq!(cells_text(&cells, x, y, 72), *text, "{width}x{height}");
            let attribute = if row == 0 { 0x0f } else { 0x5f };
            assert_eq!(cells_attributes(&cells, x + 2, y, 68), [attribute; 68]);
        }
        assert_eq!(
            cells_text(&cells, x, top + 16, 72),
            format!("╚{}╝", "═".repeat(70))
        );
        assert!(cells_text(&cells, 0, 0, width).contains("FWO"));
    }
    let on = true;
    let off = false;
    assert_eq!(
        footer(&mut ui, 80, 25),
        slots(&[
            ("Help", on),
            ("", off),
            ("Edit", on),
            ("Undo", on),
            ("Gl", on),
            ("", off),
            ("", off),
            ("", off),
            ("Update", on),
            ("", off),
        ])
    );
    // Enter changes nothing, as in HIEW; Escape returns to the MZ window.
    key(&mut ui, KeyCode::Enter);
    assert!(raw_list_open(&mut ui));
    key(&mut ui, KeyCode::Esc);
    assert!(!raw_list_open(&mut ui));
    let window = screen(&mut ui, 80, 25);
    assert!(window.contains(" at 00000000 "), "{window}");
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert!(!ui.editor.is_editing());
    assert_unchanged(&mut ui, &text);
}

#[test]
fn fk_19_raw_mz_list_stages_a_word_without_making_an_executable() {
    let text = sweep_text();
    let mut ui = raw_dos_list(&text);
    down(&mut ui, 1);
    type_text(&mut ui, "0200");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), text);
    assert!(
        cells_text(&screen_cells(&mut ui, 80, 25), 4, 6, 72).contains("0200/512"),
        "the working copy shows the new word"
    );
    key(&mut ui, KeyCode::F(9));
    assert!(ui.dialog.is_none());
    assert!(ui.editor.is_editing());
    assert_eq!(ui.message, "DOS header staged | F9 saves | Esc discards");
    let mut expected = text.clone();
    expected[2..4].copy_from_slice(&0x200_u16.to_le_bytes());
    assert_eq!(bytes(&mut ui), expected);
    // Hex, Decode and addressing stay raw.
    assert!(ui.editor.executable().is_none());
    ui.editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut ui), text);
}

#[test]
fn fk_19_raw_mz_list_reads_short_files_as_zero_and_never_extends_them() {
    // HIEW 8.63 keeps all 15 rows on a 1-byte file and shows the rest as zero.
    let mut ui = raw_dos_list(b"L");
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(
        cells_text(&cells, 4, 5, 72),
        "║ 00000000: Signature                            004C/76               ║"
    );
    assert_eq!(
        cells_text(&cells, 4, 19, 72),
        "║ 0000003C: NewExe offset                        00000000/0            ║"
    );
    // Hiewbie refuses to edit a word that the file does not store.
    for keys in [&[KeyCode::F(3)][..], &[KeyCode::Char('1')]] {
        press(&mut ui, keys);
        assert_eq!(ui.message, "The field lies past the end of the file");
        assert!(raw_list_open(&mut ui));
    }
    down(&mut ui, 1);
    key(&mut ui, KeyCode::F(3));
    assert_eq!(
        ui.message,
        "The DOS size words lie past the end of the file"
    );
    key(&mut ui, KeyCode::F(9));
    assert_unchanged(&mut ui, b"L");

    // On the first 16 bytes SS is stored and SP is not.
    let text = sweep_text();
    let mut ui = raw_dos_list(&text[..16]);
    down(&mut ui, 7);
    type_text(&mut ui, "1");
    key(&mut ui, KeyCode::Enter);
    assert!(cells_text(&screen_cells(&mut ui, 80, 25), 4, 12, 72).contains("0001/1"));
    down(&mut ui, 1);
    key(&mut ui, KeyCode::F(3));
    assert_eq!(ui.message, "The field lies past the end of the file");
    assert!(cells_text(&screen_cells(&mut ui, 80, 25), 4, 13, 72).contains("0000/0"));
    key(&mut ui, KeyCode::F(9));
    let mut expected = text[..16].to_vec();
    expected[14..16].copy_from_slice(&[1, 0]);
    assert_eq!(bytes(&mut ui), expected);
}

#[test]
fn fk_19_raw_mz_edit_is_unavailable_read_only() {
    let mut ui = read_only(&sweep_text());
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut ui, KeyCode::F(8));
    assert_eq!(footer(&mut ui, 80, 25)[2], ("Edit".to_owned(), false));
    key(&mut ui, KeyCode::F(3));
    assert!(!raw_list_open(&mut ui));
    assert!(!screen(&mut ui, 80, 25).contains("00000000: Signature"));
}

#[test]
fn alt_a_shows_all_numbers_of_the_byte() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&fixture::image(32, 0x14c));
        key(&mut app, KeyCode::F(5));
        type_text(&mut app, "rva 102c");
        key(&mut app, KeyCode::Enter);
        let view = screen(&mut app, width, height);
        assert_eq!(app.editor.cursor().get(), 0x42c);
        alt(&mut app, KeyCode::Char('a'));
        let window = screen(&mut app, width, height);
        for text in [
            " Addresses ",
            "║ File offset  0000042C ",
            "║ Address      .0040102C ",
            "║ RVA          0000102C ",
            "║ Section      .text, byte 2Ch of",
        ] {
            assert!(window.contains(text), "{text}: {window}");
        }
        key(&mut app, KeyCode::Esc);
        assert_eq!(screen(&mut app, width, height), view);
    }
}
