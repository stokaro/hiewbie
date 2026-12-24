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
                ".00401051: FF15D0134000           call         d,[0004013D0] --↓2",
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
                ".00401051: FF1579030000       call         q,[0004013D0] --↓2",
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
