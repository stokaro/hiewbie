use std::collections::BTreeSet;

use hiewbie_decoder_guest::{Code, Instruction, Kind, Status};

use crate::Source;
use crate::decode::{arm, thumb};
use crate::map;
use crate::panel::{Key, Panel, View};

#[path = "../../../tests/fixtures/gba_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod images;

use images::{image, sign};

const ROM: u64 = 0x0800_0000;

struct Bytes {
    bytes: Vec<u8>,
    /// The length of a file that is larger than `bytes`.
    len: u64,
}

impl Bytes {
    fn new(bytes: Vec<u8>) -> Self {
        let len = bytes.len() as u64;
        Self { bytes, len }
    }
}

impl Source for Bytes {
    fn len(&self) -> u64 {
        self.len
    }

    fn read(&mut self, offset: u64, to: &mut [u8]) -> Result<(), String> {
        let start = usize::try_from(offset).unwrap();
        to.copy_from_slice(self.bytes.get(start..start + to.len()).ok_or("outside")?);
        Ok(())
    }
}

/// The A32 instructions of ARMv4T, with the flags and access of each. The shifts
/// are operands.
const ARM: &str = "and ands eor eors sub subs rsb rsbs add adds adc adcs sbc sbcs rsc rscs \
    tst teq cmp cmn orr orrs mov movs bic bics mvn mvns adr \
    mul muls mla mlas umull umulls umlal umlals smull smulls smlal smlals \
    swp swpb ldr ldrb ldrt ldrbt ldrh ldrsb ldrsh str strb strt strbt strh \
    ldm ldmda ldmdb ldmib stm stmda stmdb stmib push pop \
    b bl bx mrs msr svc udf cdp mcr mrc ldc ldcl stc stcl";
const THUMB: &str = "lsls lsrs asrs adds subs movs cmp ands eors adcs sbcs rors tst rsbs cmn \
    orrs muls bics mvns add mov bx ldr ldrb ldrh ldrsb ldrsh str strb strh adr sub push pop \
    ldm stmia udf svc b bl beq bne bhs blo bmi bpl bvs bvc bhi bls bge blt bgt ble";
const CONDITIONS: &str = "eq ne hs lo mi pl vs vc hi ls ge lt gt le";

type Decode = fn(&Code<'_>, &mut Instruction);

const VIEW: View = View {
    rows: 25,
    selected: None,
};

fn one(decode: Decode, bytes: &[u8], address: u64) -> Instruction {
    let mut out = Instruction::new();
    let code = Code {
        bytes,
        before: &[],
        previous: None,
        address,
        profile: None,
        big_endian: false,
    };
    decode(&code, &mut out);
    out
}

fn a32(word: u32, address: u64) -> Instruction {
    one(arm, &word.to_le_bytes(), address)
}

fn screen(bytes: Vec<u8>, view: View) -> String {
    Panel::default().open(&mut Bytes::new(bytes), view)
}

fn map_of(bytes: Vec<u8>, selected: Option<u64>) -> String {
    map::reply(&mut Bytes::new(bytes), selected)
}

#[test]
fn every_instruction_has_the_text_of_the_table() {
    let table = include_str!("../../../tests/fixtures/armv4t-decode.tsv");
    let mut addresses = [ROM; 2];
    let mut mnemonics = [BTreeSet::new(), BTreeSet::new()];
    for line in table.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [decoder, bytes, text] = fields[..] else {
            panic!("{line}");
        };
        let state = usize::from(decoder == "thumb.-");
        let bytes: Vec<u8> = (0..bytes.len() / 2)
            .map(|at| u8::from_str_radix(&bytes[2 * at..2 * at + 2], 16).unwrap())
            .collect();
        let row = one([arm, thumb][state], &bytes, addresses[state]);
        if text == "?" {
            assert_eq!(row.status(), Status::Undefined, "{line}");
        } else {
            assert_eq!((row.text(), row.status()), (text, Status::Ok), "{line}");
            mnemonics[state].insert(text.split(' ').next().unwrap());
        }
        assert_eq!(row.length(), bytes.len(), "{line}");
        addresses[state] += bytes.len() as u64;
    }
    // The instruction set of the manual, without conditions.
    let [mut arm, mut thumb] = mnemonics;
    for name in ARM.split_whitespace() {
        assert!(arm.remove(name), "{name}");
    }
    for name in THUMB.split_whitespace() {
        assert!(thumb.remove(name), "{name}");
    }
    assert!(thumb.is_empty(), "{thumb:?}");
    // What is left are nine instructions with the other 14 conditions.
    for condition in CONDITIONS.split_whitespace() {
        for name in ["b", "bl", "bx", "ldrb", "ldrh", "mov", "pop", "svc", "swp"] {
            assert!(arm.remove(format!("{name}{condition}").as_str()));
        }
    }
    assert!(arm.is_empty(), "{arm:?}");
}

#[test]
fn only_a_known_address_is_a_target() {
    for (word, address, targets) in [
        (0xea00_002e_u32, ROM, vec![(Kind::Jump, ROM + 0xc0)]),
        (0x0a00_002e, ROM, vec![(Kind::Branch, ROM + 0xc0)]),
        (0xebff_fffe, ROM, vec![(Kind::Call, ROM)]),
        // The address space has 32 bits.
        (0xeaff_fffd, 0, vec![(Kind::Jump, 0xffff_fffc)]),
        (0xe12f_ff1f, ROM, vec![(Kind::Jump, ROM + 8)]),
        (0x112f_ff1f, ROM, vec![(Kind::Branch, ROM + 8)]),
        (0xe28f_f004, ROM, vec![(Kind::Jump, ROM + 12)]),
        (0xe3a0_f408, ROM, vec![(Kind::Jump, ROM)]),
        (0xe59f_1010, ROM, vec![(Kind::Read, ROM + 0x18)]),
        (0xe50f_1004, ROM, vec![(Kind::Write, ROM + 4)]),
        (0xe1df_10b4, ROM, vec![(Kind::Read, ROM + 12)]),
        (0xe59f_f000, ROM, vec![(Kind::Vector, ROM + 8)]),
        (0xe28f_0001, ROM, vec![(Kind::Read, ROM + 9)]),
        // The register is not known.
        (0xe12f_ff11, ROM, vec![]),
        (0xe1a0_f00e, ROM, vec![]),
        (0xe791_f102, ROM, vec![]),
        (0xe79f_1002, ROM, vec![]),
        (0xe49f_1004, ROM, vec![]),
    ] {
        assert_eq!(a32(word, address).targets(), targets, "{word:08x}");
    }
    for (halves, address, targets) in [
        // An odd address keeps the editor in Thumb code.
        (&[0xe7fe_u16][..], ROM, vec![(Kind::Jump, ROM + 1)]),
        (&[0xd0fe], ROM, vec![(Kind::Branch, ROM + 1)]),
        (&[0xf000, 0xf803], ROM, vec![(Kind::Call, ROM + 11)]),
        (&[0xf7ff, 0xfffe], ROM, vec![(Kind::Call, ROM + 1)]),
        // BX PC goes to A32 code at a multiple of 4.
        (&[0x4778], ROM, vec![(Kind::Jump, ROM + 4)]),
        (&[0x4778], ROM + 2, vec![]),
        // MOV to PC does not change the state.
        (&[0x46ff], ROM, vec![(Kind::Jump, ROM + 5)]),
        (&[0x4801], ROM + 2, vec![(Kind::Read, ROM + 8)]),
        (&[0xa001], ROM, vec![(Kind::Read, ROM + 8)]),
        (&[0x4770], ROM, vec![]),
        (&[0x46f7], ROM, vec![]),
        (&[0x9001], ROM, vec![]),
    ] {
        let bytes: Vec<u8> = halves.iter().flat_map(|half| half.to_le_bytes()).collect();
        let row = one(thumb, &bytes, address);
        assert_eq!(row.targets(), targets, "{halves:x?}");
    }
}

#[test]
fn a_cut_instruction_takes_the_bytes_that_are_left() {
    let cut = |decode: Decode, bytes: &[u8]| {
        let row = one(decode, bytes, ROM);
        assert_eq!(
            (row.status(), row.length(), row.text()),
            (Status::Truncated, bytes.len(), "")
        );
    };
    let branch = 0xea00_002e_u32.to_le_bytes();
    for length in 1..4 {
        cut(arm, &branch[..length]);
    }
    cut(thumb, &[0x12]);
    // The first half of BL needs the second one.
    cut(thumb, &[0, 0xf0]);
    cut(thumb, &[0, 0xf0, 3]);
}

#[test]
fn half_of_a_call_is_no_instruction() {
    for (bytes, reason) in [
        (
            &[0x00, 0xf0, 0xc0, 0x46][..],
            "BL prefix without its suffix",
        ),
        (&[0x03, 0xf8], "BL suffix without its prefix"),
    ] {
        let row = one(thumb, bytes, ROM);
        assert_eq!((row.status(), row.length()), (Status::Unknown, 2));
        assert_eq!(row.text(), reason);
    }
}

#[test]
fn a_row_says_what_the_manual_leaves_open() {
    for (word, text) in [
        // Should-be bits, and a result that is also the first operand.
        (0xe150_1001_u32, "cmp r0,r1 ; UNPREDICTABLE"),
        (0xe329_001f, "msr CPSR_cf,#00000001F ; UNPREDICTABLE"),
        (0xe000_0190, "mul r0,r0,r1 ; UNPREDICTABLE"),
        (0xe082_1192, "umull r1,r2,r2,r1 ; UNPREDICTABLE"),
        // The hint NOP of a later version.
        (0xe320_f000, "msr CPSR,#0"),
    ] {
        let row = a32(word, ROM);
        assert_eq!((row.text(), row.status()), (text, Status::Ok));
    }
}

#[test]
fn a_refused_encoding_has_its_reason() {
    let operands = "unpredictable operands";
    for (word, reason) in [
        (0xe12f_ff33_u32, "requires ARMv5T"),
        (0xe1c1_20d8, "requires ARMv5TE"),
        (0xe12f_ff21, "requires ARMv5TEJ"),
        (0xe6bf_0f31, "requires ARMv6"),
        (0xe1d1_0f9f, "requires ARMv6K"),
        (0xe301_0234, "requires ARMv6T2"),
        (0xe710_f211, "requires ARMv7"),
        (0xe191_0c9f, "requires ARMv8"),
        // STL, STLB and STLH.
        (0xe180_fc91, "requires ARMv8"),
        (0xe1c0_fc91, "requires ARMv8"),
        (0xe1e0_fc91, "requires ARMv8"),
        (0xfa00_0000, "condition 1111 is unpredictable in ARMv4T"),
        // An empty list, the base PC, writeback with the user registers, and
        // PC as a factor.
        (0xe890_0000, operands),
        (0xe89f_0001, operands),
        (0xe8f7_000e, operands),
        (0xe000_0f91, operands),
        (0xe4b1_1004, operands),
        // The base that changes is the offset too: ldr r0,[r1],r1 and
        // ldrh r0,[r1,r1]!
        (0xe691_0001, operands),
        (0xe1b1_00b1, operands),
        (0xee01_0f01, "undefined CP15 operation"),
        // No version has the parallel addition with the operation 5.
        (0xe610_0fb0, ""),
    ] {
        let row = a32(word, ROM);
        let found = (row.status(), row.length(), row.text());
        assert_eq!(found, (Status::Undefined, 4, reason), "{word:08x}");
    }
    for (half, reason) in [
        (0x4798_u16, "requires ARMv5T"),
        (0x4608, "requires ARMv6"),
        (0xb110, "requires ARMv6T2"),
        (0xc000, operands),
        (0x4701, operands),
        (0xb600, ""),
    ] {
        let row = one(thumb, &half.to_le_bytes(), ROM);
        let found = (row.status(), row.length(), row.text());
        assert_eq!(found, (Status::Undefined, 2, reason), "{half:04x}");
    }
    let row = one(thumb, &0x4778_u16.to_le_bytes(), ROM + 2);
    assert_eq!(row.text(), "BX PC needs a word-aligned address");
}

#[test]
fn a_cartridge_and_a_multiboot_image_have_their_addresses() {
    let map = map_of(image(), None);
    for record in [
        "R 134217728 134218239 0 0 rx\nR 134218240 167772159 - - rx\n",
        "M 167772160 167772671 134217728\nM 201326592 201327103 134217728\n",
        "S 0 Load address 2\nB 0 0 0 512 Cartridge at 08000000h\n",
        "E 134217728 Entry entry\n",
    ] {
        assert!(map.contains(record), "{record}{map}");
    }
    assert!(!map.contains("Joybus"));

    let map = map_of(image(), Some(1));
    for record in [
        "R 33554432 33554943 0 0 rwx\nR 33554944 33816575 - - rwx\n",
        // The first bank that has a byte is the selected one.
        "S 0 Load address 2\nB 0 1 0 512 Multiboot at 02000000h\n",
        "E 33554624 Entry entry\nE 33554656 Joybus\n",
    ] {
        assert!(map.contains(record), "{record}{map}");
    }
    assert!(!map.contains("\nR 134217728 ") && !map.contains("\nM "));
}

#[test]
fn a_large_file_is_only_a_cartridge() {
    let mut source = Bytes::new(image());
    for (len, record) in [
        (0x4_0000, "S 0 Load address 2\n"),
        (0x4_0001, "R 134217728 134479872 - 0 rx\n"),
        (0x200_0000, "R 134217728 167772159 - 0 rx\nR 234881024 "),
        (
            0x200_0001,
            "N 33554432 1 Behind the 32 MiB of a cartridge\n",
        ),
    ] {
        source.len = len;
        let map = map::reply(&mut source, Some(1));
        assert!(map.contains(record), "{len:x}: {record}{map}");
        assert_eq!(map.contains("\nS "), len <= 0x4_0000);
        let mut panel = Panel::default();
        let text = panel.press(&mut source, VIEW, Key::Function(6));
        assert_eq!(text.contains("W list "), len <= 0x4_0000, "{text}");
        assert_eq!(text.contains("U 6 Load|"), len > 0x4_0000, "{text}");
    }
}

#[test]
fn the_header_shows_each_field_and_its_checks() {
    let mut bytes = image();
    let text = screen(bytes.clone(), VIEW);
    let sum = bytes[0xbd];
    for row in [
        " 0000  Entry point      2E 00 00 EA  b 0080000C0",
        " 00A0  Title            HB DEMO",
        " 00AC  Game code        41 48 42 45  AHBE, USA",
        " 00B0  Maker code       48 42        HB",
        " 00B2  Fixed value      96           correct",
        " 00B3  Unit code        00           Game Boy Advance",
        " 00BC  Version          02           2",
        &format!(" 00BD  Header checksum  {sum:02X}           correct"),
        " File  512 bytes",
        " Load  08000000  Cartridge",
    ] {
        assert!(text.contains(&format!("T plain {row}\n")), "{row}\n{text}");
    }
    // The logo is not on the screen.
    assert!(!text.contains("0004"), "{text}");

    bytes[0xbd] ^= 0xff;
    bytes[0xb2] = 0;
    let given = bytes[0xa0..0xbd]
        .iter()
        .fold(0xe7_u8, |sum, byte| sum.wrapping_sub(*byte));
    let text = screen(bytes.clone(), VIEW);
    for row in [
        "!00B2  Fixed value      00           WRONG, every header has 96".to_owned(),
        format!("WRONG, the bytes give {given:02X}"),
    ] {
        assert!(text.contains(&format!("{row}\n")), "{row}\n{text}");
    }
    // A wrong header still has its map.
    assert!(map_of(bytes, None).contains("E 134217728 Entry entry\n"));
}

#[test]
fn the_checksum_covers_the_bytes_from_the_title_to_the_version() {
    let signed = image();
    for at in 0..0x200 {
        let mut bytes = signed.clone();
        bytes[at] ^= 1;
        let correct = !screen(bytes, VIEW).contains("!00BD");
        assert_eq!(correct, !(0xa0..=0xbd).contains(&at), "{at:x}");
    }
    // Known values: 0 for bytes with the sum E7h, and E7h for zeros.
    let mut bytes = vec![0; 0xc0];
    sign(&mut bytes);
    assert_eq!(bytes[0xbd], 0xe7);
    assert!(!screen(bytes.clone(), VIEW).contains("!00BD"));
    bytes[0xa0] = 0xe7;
    bytes[0xbd] = 0;
    assert!(!screen(bytes, VIEW).contains("!00BD"));
}

#[test]
fn the_list_selects_the_load_address() {
    let mut source = Bytes::new(image());
    let mut panel = Panel::default();
    let mut press = |key, selected| panel.press(&mut source, View { selected, ..VIEW }, key);
    let list = press(Key::Function(6), None);
    assert!(list.contains(
        "W list 34 6  Load address \nR 0 selected 08000000  Cartridge\nR 1 plain 02000000  Multiboot\n"
    ));
    assert!(press(Key::Last, None).contains("R 1 selected 02000000  Multiboot\n"));
    let text = press(Key::Enter, None);
    assert!(text.ends_with("\nA bank 0 1\n") && !text.contains("W list"));
    let text = press(Key::Redraw, Some(1));
    assert!(text.contains(" Load  02000000  Multiboot\n"), "{text}");
    assert!(text.contains("b 0020000C0\n"), "{text}");
    // The entry of a multiboot image is behind its header.
    assert!(press(Key::Function(5), Some(1)).ends_with("\nA offset 192 keep\n"));
    assert!(press(Key::Function(5), None).ends_with("\nA offset 0 keep\n"));
    assert!(press(Key::Function(6), Some(1)).contains("R 1 selected "));
    assert!(press(Key::First, Some(1)).contains("R 0 selected "));
    assert!(press(Key::Open(9), Some(1)).ends_with("\nA bank 0 1\n"));
    // Esc closes the list, and then the view.
    press(Key::Function(6), None);
    assert!(!press(Key::Escape, None).contains("W list"));
    assert!(press(Key::Escape, None).ends_with("\nA close\n"));
}

#[test]
fn a_short_file_has_no_map_and_no_screen() {
    let mut bytes = image();
    bytes.truncate(0xc0);
    // The multiboot entry would be behind the end of the file.
    assert!(map_of(bytes.clone(), Some(1)).contains("E 33554432 Entry entry\n"));
    bytes.truncate(0xbf);
    assert_eq!(map_of(bytes.clone(), None), "");
    assert_eq!(
        screen(bytes, VIEW),
        "A close\nN The file ends before the end of the cartridge header\n"
    );
}

#[test]
fn a_hostile_header_and_a_small_screen_stay_in_bounds() {
    let mut state = 0x1234_5678_u32;
    for round in 0..400_u16 {
        let mut bytes = image();
        for byte in &mut bytes[..0xc0] {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *byte = state as u8;
        }
        let view = View {
            rows: round % 40,
            selected: Some(u64::from(round % 4)),
        };
        assert!(map_of(bytes.clone(), view.selected).starts_with("R 0 "));
        let mut source = Bytes::new(bytes);
        let mut panel = Panel::default();
        for key in [
            Key::Function(6),
            Key::Last,
            Key::Select(usize::MAX),
            Key::Open(usize::MAX),
            Key::Function(4),
            Key::Escape,
        ] {
            let text = panel.press(&mut source, view, key);
            assert!(text.is_ascii(), "{text}");
            assert!(text.lines().all(|line| line.len() < 200), "{text}");
        }
    }
}
