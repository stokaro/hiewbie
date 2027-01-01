//! The columns of Decode and the keys of its rows (#1247, #1252).

use super::{isa_images as images, pe_header_edits as pe, pe_loader_fixture as loader, *};

/// Decode of `image` with the row at `offset` first.
pub(super) fn decode(image: &[u8], offset: usize) -> Ui<MemorySource> {
    let mut app = ui(image);
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.dispatch(Command::Goto(FileOffset::new(offset as u64)));
    app
}

/// The first `count` rows without the bar at the left edge.
pub(super) fn rows(
    app: &mut Ui<MemorySource>,
    (width, height): (u16, u16),
    count: usize,
) -> Vec<String> {
    screen(app, width, height)
        .lines()
        .skip(1)
        .take(count)
        .map(|line| line.trim_end().chars().skip(1).collect())
        .collect()
}

/// Press each key at the row that shows it. It opens the place in the given
/// mode, and Backspace returns to the row and to Decode.
fn follow(app: &mut Ui<MemorySource>, keys: &[(char, usize, usize, ViewMode)]) {
    for &(label, from, to, mode) in keys {
        // The numbers belong to the rows on the screen.
        screen(app, 80, 25);
        key(app, KeyCode::Char(label));
        assert_eq!(app.editor.cursor().get(), to as u64, "key {label}");
        assert_eq!(app.editor.mode(), mode, "key {label}");
        key(app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), from as u64, "key {label}");
        assert_eq!(app.editor.mode(), ViewMode::Code, "key {label}");
    }
}

const EMPTY_SLOT: usize = 0x5c0;
const CODE_SLOT: usize = 0x5d0;
const FUNCTION: usize = loader::CODE + 0x20;

/// A call of an import, a direct call, calls through an empty cell and
/// through a cell with the address of the function, and a register call.
fn x86_calls(bits: u8) -> Vec<u8> {
    let mut image = loader::image(bits, false);
    let mut at = loader::CODE;
    let mut put = |bytes: &[u8]| {
        image[at..at + bytes.len()].copy_from_slice(bytes);
        at += bytes.len();
        at
    };
    let mut next = loader::CODE;
    for slot in [Some(loader::IAT), None, Some(EMPTY_SLOT), Some(CODE_SLOT)] {
        let Some(slot) = slot else {
            next += 5;
            put(&[0xe8]);
            put(&((FUNCTION - next) as u32).to_le_bytes());
            continue;
        };
        next += 6;
        let operand = match bits {
            64 => (slot - next) as u32,
            _ => loader::BASE as u32 + loader::rva(slot),
        };
        put(&[0xff, 0x15]);
        put(&operand.to_le_bytes());
    }
    put(&[0xff, 0xd0, 0xc3]);
    image[FUNCTION] = 0xc3;
    loader::dword(
        &mut image,
        CODE_SLOT,
        loader::BASE as u32 + loader::rva(FUNCTION),
    );
    image
}

#[test]
fn keys_of_x86_calls_tell_code_from_the_cell_with_an_address() {
    let start = loader::CODE;
    let expected = [
        (
            32,
            "d,[000401250]",
            [
                ".00401040: FF1550124000           call         {import} --↓1*",
                ".00401046: E815000000             call        .000401060 --↓2",
                ".0040104B: FF15C0134000           call         d,[0004013C0] --↓3*",
                ".00401051: FF15D0134000           call         d,[0004013D0] --↓2 --↓4*",
                ".00401057: FFD0                   call         eax",
            ],
        ),
        (
            64,
            "q,[000401250]",
            [
                ".00401040: FF150A020000       call         {import} --↓1*",
                ".00401046: E815000000         call        .000401060 --↓2",
                ".0040104B: FF156F030000       call         q,[0004013C0] --↓3*",
                ".00401051: FF1579030000       call         q,[0004013D0] --↓2 --↓4*",
                ".00401057: FFD0               call         rax",
            ],
        ),
    ];
    for (bits, cell, expected) in expected {
        let mut app = decode(&x86_calls(bits), start);
        for import in ["named_symbol", cell] {
            let shown = rows(&mut app, (80, 25), 5);
            assert_eq!(shown, expected.map(|row| row.replace("{import}", import)));
            follow(
                &mut app,
                &[
                    ('1', start, loader::IAT, ViewMode::Hex),
                    ('2', start, FUNCTION, ViewMode::Code),
                    ('3', start, EMPTY_SLOT, ViewMode::Hex),
                    // The call has a key for the code and one for the cell.
                    ('4', start, CODE_SLOT, ViewMode::Hex),
                ],
            );
            assert_eq!(rows(&mut app, (80, 25), 5), shown);
            // Alt+F11 changes the names and leaves the keys.
            alt(&mut app, KeyCode::F(11));
        }
    }
}

#[test]
fn a_long_import_name_leaves_its_key_on_the_screen() {
    let name: String = ('a'..='z').cycle().take(200).collect();
    let mut image = x86_calls(32);
    let record = 0x720;
    image[record + 2..record + 202].copy_from_slice(name.as_bytes());
    loader::dword(&mut image, loader::LOOKUP, loader::rva(record));
    let mut app = decode(&image, loader::CODE);
    let shown = rows(&mut app, (80, 25), 1);
    let row = ".00401040: FF1550124000           call         abcdefghijklmnopqrstuvwxy… --↓1*";
    assert_eq!(shown, [row]);
    follow(&mut app, &[('1', loader::CODE, loader::IAT, ViewMode::Hex)]);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(7));
    let info = row_info(&mut app);
    let text: String = info
        .lines()
        .filter_map(|line| line.split('║').nth(2))
        .filter_map(|line| line.get(10..))
        .map(str::trim_end)
        .collect();
    assert!(text.contains(&name), "{info}");
}

/// #1542: a window has the parts of the current row that a narrow screen cuts.
#[test]
fn a_window_shows_the_complete_text_of_a_row() {
    use hiewbie_core::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};

    let name: String = ('a'..='z').cycle().take(200).collect();
    let mut image = x86_calls(32);
    let record = 0x720;
    image[record + 2..record + 202].copy_from_slice(name.as_bytes());
    loader::dword(&mut image, loader::LOOKUP, loader::rva(record));
    let mut app = decode(&image, loader::CODE);
    let comment = "opens the settings before the first window of the program";
    for (kind, text) in [
        (
            TextAnnotation::Name,
            "Start_of_the_program_that_calls_the_import",
        ),
        (TextAnnotation::Comment, comment),
    ] {
        app.dispatch(Command::SetAnnotationText {
            kind,
            domain: AnnotationDomain::File,
            text: AnnotationText::new(text).unwrap(),
            id: None,
        });
    }
    let shown = screen(&mut app, 80, 25);
    assert!(
        !shown.contains(&name) && !shown.contains(comment),
        "{shown}"
    );
    for (code, modifiers) in [
        (KeyCode::F(8), KeyModifiers::CONTROL),
        (KeyCode::Char(' '), KeyModifiers::NONE),
    ] {
        app.key(KeyEvent::new(code, modifiers));
        let window = screen(&mut app, 80, 25);
        let lines: Vec<&str> = window
            .lines()
            .filter_map(|line| line.split('║').nth(1))
            .map(str::trim_end)
            .collect();
        for line in [
            " Address  .00401040",
            " Offset   00000240",
            " Bytes    FF 15 50 12 40 00",
            " Name     Start_of_the_program_that_calls_the_import",
        ] {
            assert!(lines.contains(&line), "{line}: {window}");
        }
        let text: String = lines.iter().filter_map(|line| line.get(10..)).collect();
        assert!(text.contains(&format!("{name} --↓1*")), "{window}");
        let last = lines.iter().position(|line| line.starts_with(" Comment"));
        let words: Vec<&str> = lines[last.unwrap()..]
            .iter()
            .flat_map(|line| line.split_whitespace())
            .collect();
        assert_eq!(words.join(" "), format!("Comment {comment}"), "{window}");
        // Any key closes the window, and the cursor stays.
        key(&mut app, KeyCode::Char('1'));
        assert_eq!(screen(&mut app, 80, 25), shown);
        assert_eq!(app.editor.cursor().get(), loader::CODE as u64);
    }
    // The keys are those of the rows on the screen.
    for _ in 0..3 {
        key(&mut app, KeyCode::Down);
    }
    key(&mut app, KeyCode::Char(' '));
    let window = screen(&mut app, 80, 25);
    let row = "║ Code     call d,[0004013D0] --↓2 --↓4* ║";
    assert!(window.contains(row), "{window}");
}

/// Two literal loads, whose first value is an address of the image, and a
/// call, a return and a register call.
fn arm_loads(wide: bool) -> Vec<u8> {
    let (mut image, code) = if wide {
        let code = [
            0x5800_00c0, // ldr x0,401018
            0x1800_00e1, // ldr w1,401020
            0x9400_0002, // bl 401010
            0xd63f_0000, // blr x0
            0xd65f_03c0, // ret
            0xd503_201f, // nop
        ];
        (pe::image(64, 0xaa64), code)
    } else {
        let code = [
            0xe59f_0010, // ldr r0,[pc,#10h]
            0xe59f_1010, // ldr r1,[pc,#10h]
            0xeb00_0000, // bl 401010
            0xe12f_ff30, // blx r0
            0xe12f_ff1e, // bx lr
            0xe320_f000, // nop
        ];
        (pe::image(32, 0x01c0), code)
    };
    for (index, word) in code.iter().enumerate() {
        image[0x400 + 4 * index..][..4].copy_from_slice(&u32::to_le_bytes(*word));
    }
    if wide {
        image[0x418..0x420].copy_from_slice(&0x1_4000_2000_u64.to_le_bytes());
        image[0x420..0x424].copy_from_slice(&0x1234_5678_u32.to_le_bytes());
    } else {
        image[0x418..0x41c].copy_from_slice(&0x0040_2000_u32.to_le_bytes());
        image[0x41c..0x420].copy_from_slice(&0x1234_5678_u32.to_le_bytes());
    }
    image
}

#[test]
fn literal_loads_have_a_key_for_the_cell_and_one_for_an_address_in_it() {
    for (wide, expected) in [
        (
            false,
            [
                [
                    ".00401000: 10009FE5             ldr         r0,[000401018] --↓1 ;=00402000 --↓2",
                    ".00401004: 10109FE5             ldr         r1,[00040101C] --↓3 ;=12345678",
                    ".00401008: 000000EB             bl         .000401010 --↓4",
                    ".0040100C: 30FF2FE1             blx         r0",
                ],
                [
                    " 00000400: 10009FE5             ldr         r0,[000000418] --↓1 ;=00402000 --↓2",
                    " 00000404: 10109FE5             ldr         r1,[00000041C] --↓3 ;=12345678",
                    " 00000408: 000000EB             bl          000000410 --↓4",
                    " 0000040C: 30FF2FE1             blx         r0",
                ],
            ],
        ),
        (
            true,
            [
                [
                    ".40001000: C0000058           ldr x0, 0x140001018 --↓1 ;=0000000140002000 --↓2",
                    ".40001004: E1000018           ldr w1, 0x140001020 --↓3 ;=12345678",
                    ".40001008: 02000094           bl 0x140001010 --↓4",
                    ".4000100C: 00003FD6           blr x0",
                ],
                [
                    " 00000400: C0000058           ldr x0, 0x418 --↓1 ;=0000000140002000 --↓2",
                    " 00000404: E1000018           ldr w1, 0x420 --↓3 ;=12345678",
                    " 00000408: 02000094           bl 0x410 --↓4",
                    " 0000040C: 00003FD6           blr x0",
                ],
            ],
        ),
    ] {
        let mut app = decode(&arm_loads(wide), 0x400);
        let number = if wide { 0x420 } else { 0x41c };
        for addresses in expected {
            assert_eq!(rows(&mut app, (80, 25), 4), addresses, "{wide}");
            for _ in 0..2 {
                follow(
                    &mut app,
                    &[
                        ('1', 0x400, 0x418, ViewMode::Hex),
                        ('2', 0x400, 0x600, ViewMode::Code),
                        ('3', 0x400, number, ViewMode::Hex),
                        ('4', 0x400, 0x410, ViewMode::Code),
                    ],
                );
                // The encoded operands have the same keys.
                alt(&mut app, KeyCode::F(11));
                let _ = rows(&mut app, (80, 25), 4);
            }
            // File offsets.
            alt(&mut app, KeyCode::F(1));
        }
    }
}

/// `call` in the middle of a function without other keys on its page.
fn scrolling_code() -> Vec<u8> {
    let mut image = pe::image(64, 0x8664);
    let mut code = [0x48, 0x89, 0xc8].repeat(60); // mov rax,rcx
    code.extend([0xe8, 0, 0, 0, 0]);
    code.extend([0x48, 0xb8, 1, 2, 3, 4, 5, 6, 7, 8]); // mov rax,imm64
    code.extend([0x90; 40]);
    image[0x400..0x400 + code.len()].copy_from_slice(&code);
    image
}

#[test]
fn the_columns_stay_in_place_when_keys_scroll_into_view() {
    for size in [(80, 25), (100, 35), (140, 40)] {
        let mut app = decode(&scrolling_code(), 0x400);
        let column = |rows: &[String]| {
            let row = rows.iter().find(|row| row.contains("mov ")).unwrap();
            row[..row.find("mov ").unwrap()].chars().count()
        };
        let before = rows(&mut app, size, 20);
        assert!(!before.iter().any(|row| row.contains("--")), "{before:?}");
        app.dispatch(Command::Goto(FileOffset::new(0x400 + 3 * 55)));
        let after = rows(&mut app, size, 20);
        assert!(after.iter().any(|row| row.ends_with(" --↓1")), "{after:?}");
        assert_eq!(column(&after), column(&before), "{size:?}");
        for (code, width) in [(KeyCode::Left, 2), (KeyCode::Right, 0)] {
            control(&mut app, code);
            assert_eq!(column(&rows(&mut app, size, 20)) + width, column(&after));
        }
    }
}

#[test]
fn long_opcodes_end_with_a_mark_and_leave_room_for_operands_and_keys() {
    let x64 = scrolling_code();
    let ebc = images::pe(images::PE_EBC, true, &images::EBC);
    let header = images::Header {
        machine: images::EM_S390,
        wide: true,
        big: true,
        flags: 0,
    };
    let s390 = images::elf(header, &images::S390);
    let module = |name: &str| {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../plugins")
            .join(name)
    };
    for (image, plugin, offset, expected) in [
        (
            &x64,
            None,
            0x4b9,
            [
                ".400010B9: 48B8010203040506…  mov          rax,08070605`04030201",
                ".00000001`400010B9: 48B80102030405060708           mov          rax,08070605`04030201",
                ".00000001`400010B9: 48B80102030405060708           mov          rax,08070605`04030201",
            ],
        ),
        (
            &ebc,
            Some("ebc/ebc.hxe"),
            images::PE_OFFSET as usize + 0x14,
            [
                ".00401014: E8A901080000000000…  MOVqq       @R1(+1,+8),@R2(-1,-16)",
                ".00000000`00401014: E8A9010800000000001001100000…  MOVqq       @R1(+1,+8),@R2(-1,-16)",
                ".00000000`00401014: E8A901080000000000100110000000000090 MOVqq       @R1(+1,+8),@R2(-1,-16)",
            ],
        ),
        (
            &s390,
            Some("s390/s390.hxe"),
            images::ELF_OFFSET as usize + 4,
            [
                ".00010104: C0E500000010         brasl       %r14,.000010124 --↓1",
                ".00010104: C0E500000010                   brasl       %r14,.000010124 --↓1",
                ".00010104: C0E500000010                   brasl       %r14,.000010124 --↓1",
            ],
        ),
    ] {
        for (size, row) in [(80, 25), (100, 35), (140, 40)].into_iter().zip(expected) {
            let mut app = ui(image);
            if let Some(plugin) = plugin {
                super::extensions_tests::load(&mut app, &module(plugin));
                key(&mut app, KeyCode::Esc);
            }
            app.dispatch(Command::SetMode(ViewMode::Code));
            app.dispatch(Command::Goto(FileOffset::new(offset as u64)));
            assert_eq!(rows(&mut app, size, 1), [row], "{size:?}");
        }
    }
}

/// #1355: a DOS call through a CS cell tells code from the cell like the calls of
/// other formats.
#[test]
fn a_dos_call_through_a_cell_has_the_mark_only_without_a_known_destination() {
    // call w,cs:[0108]; three times nop; the cell; four zeros and nops; retn
    let mut image = [
        0x2e, 0xff, 0x16, 0x08, 0x01, 0x90, 0x90, 0x90, 0x10, 0x01, 0, 0, 0x90, 0x90, 0x90, 0x90,
        0xc3,
    ];
    for (address, keys, destination, mode) in [
        (0x0110_u16, "--↓1 --↓2*", 0x10, ViewMode::Code),
        // Address F000h is not in the file.
        (0xf000, "--↓1*", 8, ViewMode::Hex),
    ] {
        image[8..10].copy_from_slice(&address.to_le_bytes());
        let mut app = ui(&image);
        app.dispatch(Command::SetDosCom(true));
        app.dispatch(Command::SetMode(ViewMode::Code));
        app.dispatch(Command::Goto(FileOffset::new(0)));
        let row = rows(&mut app, (80, 25), 1).remove(0);
        assert!(row.ends_with(&format!("w,cs:[00108] {keys}")), "{row}");
        follow(&mut app, &[('1', 0, destination, mode)]);
        if keys.contains('2') {
            follow(&mut app, &[('2', 0, 8, ViewMode::Hex)]);
        }
    }
}

/// #1356 and #1357: the comment of a number and the gap behind the mnemonic give
/// way before the digits, and the other rows keep the columns of HIEW.
#[test]
fn long_operands_keep_their_digits() {
    let with = |mut image: Vec<u8>, code: &[u8]| {
        image[0x400..0x400 + code.len()].copy_from_slice(code);
        image
    };
    // Both addresses of the first row are in the file.
    let x86 = with(
        pe::image(32, 0x014c),
        &[0xc7, 5, 0, 0x20, 0x40, 0, 0x10, 0x20, 0x40, 0],
    );
    let mut arm = with(pe::image(32, 0x01c0), &[0x10, 0xc0, 0x9f, 0xe5]);
    arm[0x418..0x41c].copy_from_slice(&0x0040_2000_u32.to_le_bytes());
    let x64 = with(
        pe::image(64, 0x8664),
        &[
            0x81, 0x3d, 0xf6, 0x0f, 0, 0, 0x10, 0x10, 0x10, 0x10, // cmp [140002000],10101010
            0xc7, 0x05, 0xec, 0x0f, 0, 0, 0x40, 0, 0, 0, // mov [140002000],40
            0xc7, 0x05, 0xe2, 0x0f, 0, 0, 0x10, 0, 0, 0, // mov [140002000],10
        ],
    );
    for (image, size, expected) in [
        (
            &x86,
            (80, 25),
            &[".00401000: C7050020400010204000   mov         d,[000402000],000402010 --↓1 --↓2"][..],
        ),
        (
            &arm,
            (80, 25),
            &[".00401000: 10C09FE5             ldr        r12,[000401018] --↓1 ;=00402000 --↓2"],
        ),
        (
            &x64,
            (100, 35),
            &[
                ".00000001`40001000: 813DF60F000010101010           cmp         d,[00000001`40002000],010101010 --↓1",
                ".00000001`4000100A: C705EC0F000040000000           mov         d,[00000001`40002000],000000040 --↓1",
                ".00000001`40001014: C705E20F000010000000           mov         d,[00000001`40002000],000000010 --↓1",
            ],
        ),
        (
            &x64,
            (80, 25),
            &[
                ".40001000: 813DF60F00001010…  cmp          d,[00000001`40002000],010101010 --↓1",
                ".4000100A: C705EC0F00004000…  mov          d,[00000001`40002000],000000040 --↓1",
                ".40001014: C705E20F00001000…  mov          d,[00000001`40002000],000000010 --↓1",
            ],
        ),
    ] {
        let mut app = decode(image, 0x400);
        let shown = rows(&mut app, size, expected.len());
        // The key of the same cell can have the number of the first row.
        assert_eq!(shown, expected, "{size:?}");
    }
    // With room for the comment it is back.
    let mut app = decode(&x64, 0x400);
    let wide = rows(&mut app, (120, 35), 2);
    assert!(wide[1].ends_with("],000000040 ;'   @' --↓1"), "{wide:?}");
    let narrow = rows(&mut app, (102, 35), 2);
    assert!(narrow[1].ends_with("],000000040 --↓1"), "{narrow:?}");
}

/// #1383: a literal load can read the address of a string.
#[test]
fn the_second_key_of_a_literal_load_opens_data_in_hex() {
    let image = |load: &[u8], cell: u64, value: u64, width: usize| {
        let mut image = vec![0; 0x20];
        image[..load.len()].copy_from_slice(load);
        let cell = cell as usize;
        image[cell..cell + width].copy_from_slice(&value.to_le_bytes()[..width]);
        image[0x11..0x16].copy_from_slice(b"Hello");
        image
    };
    for (mode, load, width) in [
        // ldr x0,8
        (DecodeMode::Aarch64, &[0x40, 0, 0, 0x58][..], 8),
        // ldr r0,[pc]
        (DecodeMode::Arm, &[0, 0, 0x9f, 0xe5], 4),
        // ldr r0,[pc,#4]
        (DecodeMode::Thumb, &[1, 0x48], 4),
    ] {
        for (target, view) in [(0x11, ViewMode::Hex), (0x18, ViewMode::Code)] {
            let mut app = ui(&image(load, 8, 0x40_0000 + target, width));
            app.dispatch(Command::SetDecodeMode(Some(mode)));
            app.dispatch(Command::SetRawBase(VirtualAddress::new(0x40_0000)));
            app.dispatch(Command::SetMode(ViewMode::Code));
            app.dispatch(Command::Goto(FileOffset::new(0)));
            let row = rows(&mut app, (100, 35), 1).remove(0);
            assert!(row.ends_with(" --↓2"), "{mode:?} {row}");
            follow(
                &mut app,
                &[('1', 0, 8, ViewMode::Hex), ('2', 0, target as usize, view)],
            );
        }
    }
}

/// #1384: a row without a key marks a cut operand too, and edit marks none.
#[test]
fn a_cut_operand_has_a_mark_in_view_and_none_in_edit() {
    // ld1 {v0.16b-v3.16b},[x1],#40h and the same without the last operand
    let mut app = ui(&[0x20, 0x20, 0xdf, 0x4c, 0x20, 0x20, 0x40, 0x4c]);
    app.dispatch(Command::SetDecodeMode(Some(DecodeMode::Aarch64)));
    app.dispatch(Command::SetRawBase(VirtualAddress::new(0x1_0000_0000)));
    app.dispatch(Command::SetMode(ViewMode::Code));
    let registers = "ld1 {v0.16b, v1.16b, v2.16b, v3.16b}, [x1";
    for (size, ends) in [((80, 25), ["…", "]"]), ((100, 35), ["], #0x…", "]"])] {
        let shown = rows(&mut app, size, 2);
        for (row, end) in shown.iter().zip(ends) {
            assert!(row.ends_with(&format!("{registers}{end}")), "{row}");
        }
    }

    // cmp q,[rsp+rbx*4+12345678h],12345678h
    let code = [
        0x48, 0x81, 0xbc, 0x9c, 0x78, 0x56, 0x34, 0x12, 0x78, 0x56, 0x34, 0x12,
    ];
    let mut app = ui(&code);
    app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)));
    app.dispatch(Command::SetRawBase(VirtualAddress::new(0x1_0000_0000)));
    app.dispatch(Command::SetMode(ViewMode::Code));
    let row = rows(&mut app, (80, 25), 1).remove(0);
    assert!(
        row.contains(" cmp ") && row.ends_with("[012345678],012345678"),
        "{row}"
    );

    // ldr r12,[pc,#10h], and a value of eight digits at 18h
    let mut bytes = vec![0; 0x20];
    bytes[..4].copy_from_slice(&[0x10, 0xc0, 0x9f, 0xe5]);
    bytes[0x18..0x1c].copy_from_slice(&0xe1a0_0000_u32.to_le_bytes());
    let mut app = ui(&bytes);
    app.dispatch(Command::SetDecodeMode(Some(DecodeMode::Arm)));
    app.dispatch(Command::SetMode(ViewMode::Code));
    key(&mut app, KeyCode::F(3));
    let row = rows(&mut app, (80, 25), 1).remove(0);
    assert!(
        row.ends_with("ldr         r12,[000000018] ;=E1A0000"),
        "{row}"
    );
}

/// The cells with the highlight, one text for each row.
fn highlighted(ui: &mut Ui<MemorySource>) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let cells = terminal.backend().buffer();
    (1..24)
        .map(|y| {
            (1..80)
                .filter(|&x| cells[(x, y)].bg == Color::DarkGray)
                .map(|x| cells[(x, y)].symbol())
                .collect::<String>()
        })
        .filter(|text| !text.is_empty())
        .collect()
}

#[test]
fn alt_l_highlights_a_text_in_every_row_of_decode() {
    // mov eax,[ebp][8]; mov [ebp][-4],eax; add eax,[ebp][-4]; push eax; push 40h; ret
    let bytes = [
        0x8b, 0x45, 0x08, 0x89, 0x45, 0xfc, 0x03, 0x45, 0xfc, 0x50, 0x6a, 0x40, 0xc3,
    ];
    let mut ui = ui(&bytes);
    let alt_l = KeyEvent::new(KeyCode::Char('l'), KeyModifiers::ALT);
    ui.key(alt_l);
    assert!(ui.dialog.is_none(), "only Decode has the key");
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    assert!(highlighted(&mut ui).is_empty());

    // The window of HIEW 8.63 at 80x25.
    ui.key(alt_l);
    let window = screen(&mut ui, 80, 25);
    let rows: Vec<&str> = window.lines().collect();
    let cells = |y: usize| rows[y].chars().skip(28).take(24).collect::<String>();
    assert_eq!(cells(11), "╔═Enter highlight code═╗", "{window}");
    assert_eq!(cells(12), "║ ░░░░░░░░░░░░░░░░░░░░ ║", "{window}");
    assert_eq!(cells(13), "╚══════════════════════╝", "{window}");

    for (typed, expected) in [
        ("[ebp][8]", &["[ebp][8]"][..]),
        // The first letter replaces the text of before. The letter case is free.
        ("EAX", &["eax", "eax", "eax", "eax"]),
        // A part of a word, and a character in a comment.
        ("bp", &["bp", "bp", "bp"]),
        ("'@'", &["'@'"]),
        ("push", &["push", "push"]),
    ] {
        if ui.dialog.is_none() {
            ui.key(alt_l);
        }
        type_text(&mut ui, typed);
        key(&mut ui, KeyCode::Enter);
        assert!(ui.dialog.is_none());
        assert_eq!(highlighted(&mut ui), expected, "{typed}");
    }

    // It stays over a movement, another view and an edit. Esc changes nothing.
    key(&mut ui, KeyCode::Down);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::SetMode(ViewMode::Code));
    assert_eq!(highlighted(&mut ui), ["push", "push"]);
    key(&mut ui, KeyCode::F(3));
    assert_eq!(highlighted(&mut ui), ["push", "push"]);
    key(&mut ui, KeyCode::Esc);
    ui.key(alt_l);
    type_text(&mut ui, "ret");
    key(&mut ui, KeyCode::Esc);
    assert_eq!(highlighted(&mut ui), ["push", "push"]);

    // Longer than the 20 cells of the window, and the end of the text shows.
    ui.key(alt_l);
    type_text(&mut ui, "retn and a long text behind it");
    let window = screen(&mut ui, 80, 25);
    assert!(window.contains("long text behind it"), "{window}");
    key(&mut ui, KeyCode::Esc);

    // An empty text removes it.
    ui.key(alt_l);
    for _ in 0..4 {
        key(&mut ui, KeyCode::Backspace);
    }
    key(&mut ui, KeyCode::Enter);
    assert!(highlighted(&mut ui).is_empty());
    assert!(!ui.editor.document().is_dirty());
}
