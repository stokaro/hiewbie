//! Printed blocks (Shift+F4) beside the files that HIEW 8.63 prints (#1282).

use super::{isa_images as images, *};

/// mov eax,2Ah; add eax,7; cmp eax,31h; jnz +1; ret; xor eax,eax; ret
const CODE: [u8; 17] = [
    0xb8, 0x2a, 0, 0, 0, 0x83, 0xc0, 7, 0x83, 0xf8, 0x31, 0x75, 1, 0xc3, 0x31, 0xc0, 0xc3,
];
const START: u64 = images::PE_OFFSET;

/// A view of the code with its first row on top.
fn view(image: &[u8], mode: ViewMode) -> Ui<MemorySource> {
    let mut app = ui(image);
    app.dispatch(Command::SetMode(mode));
    app.dispatch(Command::Goto(FileOffset::new(START)));
    app.top = START;
    screen(&mut app, 80, 25);
    app
}

fn print(app: &mut Ui<MemorySource>, offset: u64, len: u64) -> String {
    let block = FileRange {
        offset: FileOffset::new(offset),
        len,
    };
    let end = FileOffset::new(offset + len);
    let (editor, mut printer) = app.printer();
    let mut output = Vec::new();
    let mut next = block.offset;
    while next < end {
        let after = printer
            .print_rows(editor, block, next, &mut output)
            .unwrap();
        assert!(after > next && after <= end);
        next = after;
    }
    String::from_utf8(output).unwrap()
}

fn lines(rows: &[&str]) -> String {
    rows.iter().map(|row| format!("{row}\r\n")).collect()
}

const RETURN: &str = "retn ; -^-^-^-^-^-^-^-^-^-^-^-^-^-^-^-";

#[test]
fn a_printed_block_has_the_rows_of_decode() {
    let image = images::pe(0x14c, false, &CODE);
    let mut app = view(&image, ViewMode::Code);
    app.key(KeyEvent::new(KeyCode::F(12), KeyModifiers::SHIFT));
    type_text(&mut app, "Start");
    key(&mut app, KeyCode::Enter);
    app.dispatch(Command::Goto(FileOffset::new(START + 8)));
    key(&mut app, KeyCode::Char(';'));
    type_text(&mut app, "note");
    key(&mut app, KeyCode::Enter);
    screen(&mut app, 80, 25);

    // HIEW prints a name on its own line, and the arrow of a key as a blank.
    let printed = print(&mut app, START, 14);
    let last = format!(".0040100D: C3                             {RETURN}");
    assert_eq!(
        printed,
        lines(&[
            "Start",
            ".00401000: B82A000000                     mov          eax,00000002A ;'   *'",
            ".00401005: 83C007                         add          eax,7",
            ".00401008: 83F831                         cmp          eax,031 ;'1' ;note",
            ".0040100B: 7501                           jnz         .00040100E --↓1",
            &last,
        ])
    );

    // The last instruction is whole although the block ends inside it.
    assert_eq!(
        print(&mut app, START + 5, 4),
        lines(&[
            ".00401005: 83C007                         add          eax,7",
            ".00401008: 83F831                         cmp          eax,031 ;'1' ;note",
        ])
    );
    // A block can start inside an instruction.
    assert_eq!(
        print(&mut app, START + 6, 1),
        lines(&[".00401006: C00783                         rol          b,[edi],083 ;'â' ;note"])
    );
    assert_unchanged(&mut app, &image);
}

#[test]
fn a_printed_block_follows_the_settings_of_the_view() {
    let image = images::pe(0x14c, false, &CODE);
    let mut app = view(&image, ViewMode::Code);
    let branch = |app: &mut Ui<MemorySource>| print(app, START + 0xb, 2);

    // File offsets, as Alt+F1 shows them.
    app.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT));
    screen(&mut app, 80, 25);
    assert_eq!(
        branch(&mut app),
        lines(&[" 0000020B: 7501                           jnz          00000020E --↓1"])
    );
    app.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT));

    // Ctrl+Left makes the opcode column narrow on the screen only. A hidden
    // column has no bytes in the text either.
    let whole = print(&mut app, START, 8);
    assert!(whole.contains(".00401000: B82A000000 "), "{whole}");
    for width in [1, 4] {
        app.code_opcode_bytes = Some(width);
        screen(&mut app, 80, 25);
        assert_eq!(print(&mut app, START, 8), whole);
    }
    app.code_opcode_bytes = Some(0);
    screen(&mut app, 80, 25);
    assert_eq!(
        print(&mut app, START, 8),
        lines(&[
            ".00401000:  mov          eax,00000002A ;'   *'",
            ".00401005:  add          eax,7",
        ])
    );
    app.code_opcode_bytes = None;

    // HIEW prints the keys that the screen has. A row behind it has none.
    app.dispatch(Command::Goto(FileOffset::new(0)));
    app.top = 0;
    screen(&mut app, 80, 25);
    assert_eq!(
        branch(&mut app),
        lines(&[".0040100B: 7501                           jnz         .00040100E"])
    );
}

#[test]
fn a_printed_row_keeps_the_note_of_the_selected_processor() {
    use hiewbie_core::instructions::CpuProfile;

    let mut app = ui(&[0xdf, 0xc3]);
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.dispatch(Command::SetCpuProfile(Some(CpuProfile::IntelX87)));
    let printed = print(&mut app, 0, 2);
    assert!(printed.starts_with(" 00000000: DFC3 "), "{printed}");
    assert!(printed.ends_with(" ; Intel free + pop\r\n"), "{printed}");
}

#[test]
fn a_long_address_stays_beside_the_printed_bytes() {
    // HIEW writes the 18 characters of the address over the first bytes.
    let mut image = images::pe(0x8664, true, &CODE);
    let base = 0x40 + 0x18 + 0x18;
    image[base..base + 8].copy_from_slice(&0x1_4000_0000_u64.to_le_bytes());
    let mut app = view(&image, ViewMode::Code);
    assert_eq!(
        print(&mut app, START, 8),
        lines(&[
            ".00000001`40001000: B82A000000                     mov          eax,00000002A ;'   *'",
            ".00000001`40001005: 83C007                         add          eax,7",
        ])
    );
    let mut app = view(&image, ViewMode::Hex);
    assert_eq!(
        print(&mut app, START, 5),
        lines(&[
            ".00000001`40001000:  B8 2A 00 00-00         -           -             ╕*              ",
        ])
    );
}

#[test]
fn a_printed_hex_block_has_the_addresses_and_characters_of_hex() {
    let image = images::pe(0x14c, false, &CODE);
    let mut app = view(&image, ViewMode::Hex);
    // A mark that starts and ends inside a row leaves the other cells blank.
    assert_eq!(
        print(&mut app, START + 1, 0x10),
        lines(&[
            ".00401000:     2A 00 00-00 83 C0 07-83 F8 31 75-01 C3 31 C0   *   â└•â°1u☺├1└",
            ".00401010:  C3         -           -           -             ├               ",
        ])
    );
    app.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT));
    assert!(print(&mut app, START, 1).starts_with(" 00000200:  B8 "));
}

#[test]
fn a_long_printed_block_covers_each_byte_once() {
    let image = images::pe(0x14c, false, &[0x40; 0x1f0]);
    let mut app = view(&image, ViewMode::Code);
    let printed = print(&mut app, START, 0x1f0);
    assert_eq!(printed.lines().count(), 0x1f0);
    assert_eq!(
        printed.lines().last(),
        Some(".004011EF: 40                             inc          eax")
    );
    let mut app = view(&[0x40; 0x2400], ViewMode::Hex);
    let printed = print(&mut app, 0x208, 0x1401);
    assert_eq!(printed.lines().count(), 0x141);
    assert!(printed.lines().all(|line| line.chars().count() == 77));
    assert_eq!(
        printed.matches(" 40").count() + printed.matches("-40").count(),
        0x1401
    );
}
