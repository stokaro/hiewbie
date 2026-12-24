//! Generated Mach-O operands with distinct file offsets and virtual addresses.
use super::structures::corpus::macho;
use super::*;
use hiewbie_core::annotations::{AnnotationDialog, TextAnnotation};
use hiewbie_core::instructions::AddressOperand;

const BASE: u64 = 0x1_0000_0000;
const CODE: usize = macho::CONTENT + 0x40;
const DATA: usize = macho::DATA;

fn lea_image(target: usize) -> Vec<u8> {
    let cpu = 0x0100_0007;
    let mut image = macho::object(cpu, false, &[]);
    // Rebase both sections and their nlist values above 4 GiB.
    macho::segment_mapping(
        &mut image,
        cpu,
        false,
        BASE + macho::CONTENT as u64,
        0x300,
        macho::CONTENT as u64,
        0x200,
        0,
    );
    for (index, offset) in [macho::CONTENT, DATA].into_iter().enumerate() {
        let address = BASE + offset as u64;
        macho::put64(
            &mut image,
            macho::section_at(cpu, index) + 32,
            address,
            false,
        );
        macho::put64(&mut image, macho::SYMBOLS + 16 * index + 8, address, false);
    }
    // LEA RAX,[RIP+disp32], followed by a short JMP to a RET.
    let disp = (target as i32 - (CODE + 7) as i32).to_le_bytes();
    image[CODE..CODE + 3].copy_from_slice(&[0x48, 0x8d, 0x05]);
    image[CODE + 3..CODE + 7].copy_from_slice(&disp);
    image[CODE + 7..CODE + 9].copy_from_slice(&[0xeb, 7]);
    image[CODE + 16] = 0xc3;
    image[DATA] = 0x5a;
    image
}

fn decode(image: &[u8]) -> Ui<MemorySource> {
    let mut app = ui(image);
    app.dispatch(Command::Goto(FileOffset::new(CODE as u64)));
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.top = CODE as u64;
    app
}

#[test]
fn macho_lea_has_one_data_shortcut_and_a_separate_branch_across_resize() {
    let image = lea_image(DATA);
    let mut app = decode(&image);
    let rows = app.editor.code_rows(2).unwrap();
    let lea = &rows[0];
    assert_eq!(lea.mode, Some(DecodeMode::X86_64));
    assert_eq!(lea.instruction.address.get(), BASE + CODE as u64);
    assert!(
        matches!(lea.operand, Some(AddressOperand::Memory(va)) if va.get() == BASE + DATA as u64)
    );
    assert!(lea.branch_target().is_none());
    assert_eq!(lea.branch_label, Some('1'));
    assert_eq!(rows[1].branch_label, Some('2'));
    assert_eq!(
        rows[1].branch_target().unwrap().address.get(),
        BASE + CODE as u64 + 16
    );
    app.editor.refresh_symbols();
    let target = app
        .editor
        .symbols()
        .unwrap()
        .entries
        .iter()
        .find(|s| s.name == "_target")
        .unwrap();
    assert_eq!(
        target
            .target
            .file_offset(app.editor.executable().unwrap())
            .unwrap()
            .get(),
        DATA as u64
    );
    app.dispatch(Command::OpenAnnotations(AnnotationDialog::Text(
        TextAnnotation::Comment,
    )));
    type_text(&mut app, "OriginNote");
    key(&mut app, KeyCode::Enter);

    for (width, height) in [(100, 35), (80, 25), (80, 25), (100, 35)] {
        let frame = screen(&mut app, width, height);
        let mut lines = frame.lines().skip(1);
        let data = lines.next().unwrap();
        let branch = lines.next().unwrap();
        assert!(
            data.contains("lea          rax,[00000001`00000500] --↓1"),
            "{data}"
        );
        assert_eq!(data.matches("--").count(), 1);
        assert!(
            branch.ends_with("jmps        .00000001`00000450 --↓2"),
            "{branch}"
        );
        // The edge of the screen cuts the comment.
        assert_eq!(data.ends_with(" ;Origi"), width == 100, "{data}");
        key(&mut app, KeyCode::Char('1'));
        assert_eq!(app.editor.mode(), ViewMode::Hex);
        assert_eq!(app.editor.cursor().get(), DATA as u64);
        assert_eq!(bytes(&mut app)[DATA], 0x5a);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.mode(), ViewMode::Code);
        assert_eq!(app.editor.cursor().get(), CODE as u64);
        assert_eq!(app.top, CODE as u64);
    }
    screen(&mut app, 80, 25);
    key(&mut app, KeyCode::Char('2'));
    assert_eq!(app.editor.mode(), ViewMode::Code);
    assert_eq!(app.editor.cursor().get(), CODE as u64 + 16);
    assert_unchanged(&mut app, &image);
}

#[test]
fn macho_lea_skips_zero_fill_and_unmapped_targets_without_consuming_a_key() {
    for target in [macho::CONTENT + 0x200, macho::CONTENT + 0x300] {
        let image = lea_image(target);
        let mut app = decode(&image);
        let rows = app.editor.code_rows(2).unwrap();
        assert!(rows[0].operand.is_none());
        assert_eq!(rows[0].branch_label, None);
        assert_eq!(rows[1].branch_label, Some('1'));
        let frame = screen(&mut app, 100, 35);
        assert!(!frame.lines().nth(1).unwrap().contains("--"));
        assert!(frame.lines().nth(2).unwrap().ends_with("--↓1"));
        key(&mut app, KeyCode::Char('1'));
        assert_eq!(app.editor.mode(), ViewMode::Code);
        assert_eq!(app.editor.cursor().get(), CODE as u64 + 16);
    }
}

#[test]
fn decode_shows_a_backward_key_at_every_width_and_keeps_the_opcode_setting() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};

    // An unnamed target in the same section, with other jump keys.
    let image = lea_image(CODE - 0x20);
    let mut app = decode(&image);
    app.editor.set_jump_table("ZQS".parse().unwrap());
    // The address of the target fits beside the 15 bytes of the first width.
    let first = screen(&mut app, 100, 35);
    let row = first.lines().nth(1).unwrap();
    assert_eq!(row.chars().position(|c| c == 'l'), Some(52));
    control(&mut app, KeyCode::Left);
    let wide = screen(&mut app, 100, 35);
    let row = wide.lines().nth(1).unwrap();
    assert_eq!(row.chars().position(|c| c == 'l'), Some(50));
    assert!(row.ends_with("rax,[00000001`00000420] --↑Q"), "{row}");
    // A width that the user chose stays, and the operand gives way.
    for width in [91, 90, 80, 77, 63, 62, 42, 36, 35, 23] {
        let frame = screen(&mut app, width, 25);
        let lea = frame.lines().nth(1).unwrap();
        let jmp = frame.lines().nth(2).unwrap();
        assert!(lea.ends_with("--↑Q"), "{width}: {lea}");
        assert!(jmp.ends_with("--↓S"), "{width}: {jmp}");
        if width <= 80 {
            assert!(lea.ends_with("… --↑Q"), "{width}: {lea}");
        }
        if width >= 80 {
            for (row, first) in [(lea, 'l'), (jmp, 'j')] {
                assert_eq!(row.chars().position(|c| c == first), Some(50));
            }
        }
    }
    assert_eq!(screen(&mut app, 100, 35), wide);
    control(&mut app, KeyCode::Right);
    assert_eq!(screen(&mut app, 100, 35), first);
    let frame = screen(&mut app, 80, 25);
    let lea = frame.lines().nth(1).unwrap();
    assert!(lea.ends_with("rax,[00000001`00000420] --↑Q"), "{lea}");
    let cells = screen_cells(&mut app, 80, 25);
    assert_eq!(cells[(38, 1)].symbol(), "l");
    assert_eq!(cells[(38, 2)].symbol(), "j");
    pointer(&mut app, Down(Left), 33, 1).unwrap();
    assert_eq!(app.editor.cursor().get(), CODE as u64 + 6);
    let tiny = screen_cells(&mut app, 42, 10);
    assert_eq!(tiny[(23, 1)].symbol(), "F");
    assert_eq!(tiny[(23, 1)].bg, Color::Gray);
    let frame = screen(&mut app, 80, 25);
    assert!(frame.lines().nth(1).unwrap().contains("488D05D9FFFFFF"));
    pointer(&mut app, Down(Left), 38, 1).unwrap();
    assert_eq!(app.editor.cursor().get(), CODE as u64);
    key(&mut app, KeyCode::Char('q'));
    assert_eq!(app.editor.mode(), ViewMode::Hex);
    assert_eq!(app.editor.cursor().get(), CODE as u64 - 0x20);
    key(&mut app, KeyCode::Char('z'));
    assert_eq!(app.editor.mode(), ViewMode::Code);
    assert_eq!(app.editor.cursor().get(), CODE as u64);
    assert_unchanged(&mut app, &image);
}

#[test]
fn decode_keeps_hidden_bytes_hidden_after_edit_and_resize() {
    let image = lea_image(DATA);
    let mut app = decode(&image);
    control(&mut app, KeyCode::Right);
    // One step past all bytes hides the column.
    while !screen(&mut app, 80, 25).contains("00000440:  lea") {
        control(&mut app, KeyCode::Right);
    }
    let hidden = screen(&mut app, 80, 25);
    let first = hidden.lines().nth(1).unwrap();
    assert!(first.contains("00000440:  lea"), "{first}");
    assert!(first.ends_with("--↓1"));
    key(&mut app, KeyCode::F(3));
    let edit = screen(&mut app, 80, 25);
    assert!(
        edit.lines()
            .nth(1)
            .unwrap()
            .contains("488D05B9000000                 lea")
    );
    key(&mut app, KeyCode::Esc);
    screen(&mut app, 100, 35);
    // Leaving the first edit retains the writable access token for this visit.
    assert_eq!(screen(&mut app, 80, 25), hidden.replacen("↓FRO", "↓FWO", 1));
    assert_unchanged(&mut app, &image);
}

/// FK-20 in the #920 follow-ups to the HIEW 8.63 function-key sweep of #907.
#[test]
fn fk_20_decode_edit_hides_the_branch_arrows() {
    // The sweep's 32 CRLF lines decode with short conditional jumps.
    let lines = (0..32)
        .flat_map(|line| {
            format!("Line {line:02} abcdefghijklmnopqrstuvwxyz 0123456789\r\n").into_bytes()
        })
        .collect::<Vec<_>>();
    let arrows = |frame: &str| {
        frame
            .lines()
            .skip(1)
            .filter(|row| row.contains("--↓") || row.contains("--↑"))
            .count()
    };
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&lines);
        app.dispatch(Command::SetMode(ViewMode::Code));
        let view = screen(&mut app, width, height);
        assert!(arrows(&view) > 0, "{view}");
        key(&mut app, KeyCode::F(3));
        let edit = screen(&mut app, width, height);
        assert_eq!(arrows(&edit), 0, "{edit}");
        // The rows keep their instructions; only the arrows go.
        assert!(
            edit.lines()
                .any(|row| row.contains(" jc ") || row.contains(" jb ")),
            "{edit}"
        );
        key(&mut app, KeyCode::Esc);
        // The title keeps the writable access token after the first edit.
        let rows = |frame: &str| frame.lines().skip(1).collect::<Vec<_>>().join("\n");
        assert_eq!(rows(&screen(&mut app, width, height)), rows(&view));
        assert_eq!(bytes(&mut app), lines);
    }
}
