use hiewbie_decoder_guest::{Code, Instruction, Kind, Status};

use crate::Source;
use crate::cartridge::{Cartridge, Mapper};
use crate::decode::decode;
use crate::map;
use crate::panel::{Key, Panel, View};

#[path = "../../../tests/fixtures/gameboy_images.rs"]
mod images;

use images::{BANK, cartridge, sign};

struct Bytes {
    bytes: Vec<u8>,
    read: usize,
}

impl Bytes {
    fn new(bytes: Vec<u8>) -> Self {
        Self { bytes, read: 0 }
    }
}

impl Source for Bytes {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read(&mut self, offset: u64, to: &mut [u8]) -> Result<(), String> {
        let start = usize::try_from(offset).unwrap();
        to.copy_from_slice(self.bytes.get(start..start + to.len()).ok_or("outside")?);
        self.read += to.len();
        Ok(())
    }
}

const VIEW: View = View {
    columns: 80,
    rows: 25,
    revision: 1,
    bank: None,
};

fn one(bytes: &[u8], address: u64) -> Instruction {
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

fn screen(bytes: Vec<u8>, view: View) -> String {
    Panel::default().open(&mut Bytes::new(bytes), view)
}

fn map_of(bytes: Vec<u8>, bank: Option<u64>) -> String {
    map::reply(&mut Bytes::new(bytes), bank)
}

#[test]
fn every_opcode_has_the_text_of_the_table() {
    let mut address = 0x150;
    let mut opcodes = std::collections::BTreeSet::new();
    let table = include_str!("../../../tests/fixtures/sm83-decode.tsv");
    for line in table.lines().filter(|line| !line.starts_with('#')) {
        let mut fields = line.split('\t').skip(1);
        let (bytes, text) = (fields.next().unwrap(), fields.next().unwrap());
        let bytes: Vec<u8> = (0..bytes.len() / 2)
            .map(|at| u8::from_str_radix(&bytes[2 * at..2 * at + 2], 16).unwrap())
            .collect();
        let row = one(&bytes, address);
        if text == "?" {
            assert_eq!((row.status(), row.length()), (Status::Undefined, 1));
        } else {
            assert_eq!((row.text(), row.status()), (text, Status::Ok), "{line}");
        }
        assert_eq!(row.length(), bytes.len(), "{line}");
        opcodes.insert((bytes[0], (bytes[0] == 0xcb).then(|| bytes[1])));
        address += bytes.len() as u64;
    }
    // All first bytes but the prefix, and all bytes behind it.
    assert_eq!(opcodes.len(), 255 + 256);
}

#[test]
fn only_a_known_address_is_a_target() {
    for (bytes, address, targets) in [
        (&[0xc3, 0x50, 1][..], 0x101, vec![(Kind::Jump, 0x150)]),
        (&[0xca, 0x50, 1], 0, vec![(Kind::Branch, 0x150)]),
        (&[0xcd, 0, 0x40], 0, vec![(Kind::Call, 0x4000)]),
        (&[0xdc, 0, 0x40], 0, vec![(Kind::Call, 0x4000)]),
        (&[0x18, 0xfe], 0x150, vec![(Kind::Jump, 0x150)]),
        (&[0x38, 5], 0x150, vec![(Kind::Branch, 0x157)]),
        // The program counter wraps at 64 KiB.
        (&[0x20, 2], 0xfffe, vec![(Kind::Branch, 2)]),
        (&[0x20, 0x80], 0, vec![(Kind::Branch, 0xff82)]),
        (&[0xef], 0, vec![(Kind::Call, 0x28)]),
        (&[0xe9], 0, vec![]),
        (&[0xc9], 0, vec![]),
        (&[0xfa, 0, 0x40], 0, vec![(Kind::Read, 0x4000)]),
        (&[0xea, 0, 0x20], 0, vec![(Kind::Write, 0x2000)]),
        (&[0x08, 0, 0xc0], 0, vec![(Kind::Write, 0xc000)]),
        (&[0xe0, 0x44], 0, vec![(Kind::Write, 0xff44)]),
        (&[0xf0, 0x44], 0, vec![(Kind::Read, 0xff44)]),
        // The register is not known.
        (&[0xe2], 0, vec![]),
        (&[0x21, 0, 0x40], 0, vec![]),
    ] {
        assert_eq!(one(bytes, address).targets(), targets, "{bytes:x?}");
    }
}

#[test]
fn a_cut_instruction_takes_the_bytes_that_are_left() {
    for opcode in 0..=255 {
        let whole = one(&[opcode, 0, 0], 0).length();
        assert!((1..=3).contains(&whole));
        for length in 1..whole {
            let row = one(&[opcode, 0, 0][..length], 0);
            assert_eq!((row.status(), row.length()), (Status::Truncated, length));
            assert_eq!(row.text(), "");
        }
    }
}

#[test]
fn a_map_shows_the_selected_bank() {
    let image = cartridge(1, 8);
    let map = map_of(image.clone(), None);
    assert!(map.contains("R 0 16383 - 0 rx\nR 16384 32767 - - rx\n"));
    assert!(map.contains("\nS 0 ROM 8\nB 0 0 0 16384 ROM bank 0\n"));
    assert!(map.contains("\nB 0 7 114688 16384 ROM bank 7\nE 256 Entry entry\nE 64 VBlank\n"));
    let map = map_of(image.clone(), Some(3));
    assert!(map.contains("\nR 16384 32767 0 49152 rx\n"), "{map}");
    // A small ROM shows bank 0 there too, and a larger one does not.
    assert!(map_of(image, Some(0)).contains("\nR 16384 32767 0 0 rx\n"));
    let map = map_of(cartridge(1, 32), Some(0));
    assert!(map.contains("\nR 16384 32767 - - rx\n"), "{map}");
    assert!(map.contains("\nB 0 0 0 16384 ROM bank 0, never at 4000h\n"));

    let map = map_of(cartridge(0, 2), None);
    assert!(map.contains("\nR 16384 32767 - 16384 rx\n"), "{map}");
    assert!(!map.contains("\nS "), "{map}");
    // HuC1 has banks that the plugin does not know.
    let map = map_of(cartridge(0xff, 4), Some(1));
    assert!(map.contains("\nR 16384 32767 - - rx\n"), "{map}");
    assert!(map.contains("\nN 16384 49152 No bank of this cartridge type\n"));
}

#[test]
fn a_mapper_has_the_banks_of_its_register() {
    for (kind, banks, never) in [
        (1, 128, &[0, 0x20, 0x40, 0x60][..]),
        (5, 16, &[0]),
        (0x11, 256, &[0]),
        (0x19, 512, &[]),
    ] {
        let mut source = Bytes::new(cartridge(kind, 512));
        let cartridge = Cartridge::read(&mut source).unwrap();
        assert_eq!(cartridge.banks(), banks, "{kind:x}");
        let unreachable: Vec<u64> = (0..banks)
            .filter(|bank| !cartridge.reaches(*bank))
            .collect();
        assert_eq!(unreachable, never, "{kind:x}");
        let rest = cartridge.rest().map_or(0, |rest| rest.len);
        assert_eq!(rest, (512 - banks) * BANK as u64, "{kind:x}");
    }
    assert!(!Mapper::Other.switches() && !Mapper::None.switches());
}

#[test]
fn a_small_rom_shows_bank_0_in_the_switchable_window() {
    // The sizes up to which SameBoy 0.16.6 reads bank 0 at 4000h.
    for (kind, largest) in [(1, 16), (3, 16), (5, 8), (0x11, 64), (0x19, 512)] {
        for banks in [2, 4, 8, 16, 32, 64, 128, 256, 512] {
            let image = cartridge(kind, banks);
            let mut source = Bytes::new(image);
            let cartridge = Cartridge::read(&mut source).unwrap();
            let shown = cartridge.window(Some(0)).map(|part| part.start);
            let expected = (banks <= largest).then_some(0);
            assert_eq!(shown, expected, "{kind:x} {banks}");
            assert!(cartridge.reaches(1), "{kind:x} {banks}");
        }
    }
    // One byte more needs another bit of the bank number.
    let mut image = cartridge(1, 32);
    for (len, shown) in [(16 * BANK + 1, false), (16 * BANK, true)] {
        image.truncate(len);
        let mut source = Bytes::new(image.clone());
        assert_eq!(Cartridge::read(&mut source).unwrap().reaches(0), shown);
    }
}

#[test]
fn a_header_row_fits_or_says_that_it_is_cut() {
    const WIDTH: usize = 68;
    let rows = |image: &[u8], view| {
        let text = screen(image.to_vec(), view);
        let rows = text.lines().filter_map(|line| line.strip_prefix("T plain"));
        let rows = rows.map(|row| row.strip_prefix(' ').unwrap_or(row).to_owned());
        rows.collect::<Vec<_>>()
    };
    // At 80 columns no value of a byte makes a row too long.
    for value in 0..=255 {
        let mut image = cartridge(1, 2);
        image[0x134..0x150].fill(value);
        for (at, byte) in image[0x100..0x104].iter_mut().enumerate() {
            *byte = value.wrapping_add(at as u8);
        }
        for bank in [None, Some(0), Some(u64::MAX)] {
            for row in rows(&image, View { bank, ..VIEW }) {
                assert!(row.is_ascii() && row.len() <= WIDTH, "{row}");
            }
        }
    }
    let mut image = cartridge(0x19, 512);
    image[0x100..0x104].fill(0x86);
    image[0x143] = 0x84;
    image[0x14b] = 0;
    image.push(0);
    let shown = rows(&image, VIEW);
    for end in [
        " 86 86 86 86  ADD A,(HL), ADD A,(HL)",
        " Game Boy Color, unusual value",
        " ignored, old licensee is not 33",
        " not checked, larger than 8 MiB",
    ] {
        assert!(
            shown.iter().any(|row| row.ends_with(end)),
            "{end}: {shown:?}"
        );
    }
    let narrow = rows(
        &image,
        View {
            columns: 60,
            ..VIEW
        },
    );
    assert_eq!(narrow.len(), shown.len());
    for (cut, whole) in narrow.iter().zip(&shown) {
        if whole.len() <= WIDTH - 14 {
            assert_eq!(cut, whole);
        } else {
            assert_eq!(*cut, format!("{}→", &whole[..WIDTH - 15]));
        }
    }
    assert!(narrow.iter().any(|row| row.ends_with('→')));
    // The bank table has the same sign.
    let mut panel = Panel::default();
    let view = View {
        columns: 40,
        bank: Some(1),
        ..VIEW
    };
    let table = panel.press(&mut Bytes::new(image), view, Key::Function(6));
    assert!(
        table.contains("R 1 selected     1  00004000  16 KiB     sel→\n"),
        "{table}"
    );
}

#[test]
fn a_file_that_ends_inside_a_bank_keeps_the_bytes_that_it_has() {
    let mut image = cartridge(0x19, 4);
    image.truncate(2 * BANK + 5);
    let map = map_of(image.clone(), Some(2));
    assert!(map.contains("\nR 16384 16388 0 32768 rx\nR 16389 32767 - - rx\n"));
    assert!(map.contains("\nS 0 ROM 3\n"), "{map}");
    let view = screen(image.clone(), VIEW);
    assert!(view.contains("!File  32773 bytes, not the size in the header"));
    image.truncate(0x14f);
    assert_eq!(map_of(image.clone(), None), "");
    assert_eq!(
        screen(image, VIEW),
        "A close\nN The file ends before the end of the cartridge header\n"
    );
}

#[test]
fn the_header_shows_each_field_and_both_checksums() {
    let mut image = cartridge(3, 4);
    image[0x149] = 3;
    sign(&mut image);
    let text = screen(image.clone(), VIEW);
    let sum = image[0x14d];
    for row in [
        " 0100  Entry point      00 C3 50 01  NOP, JP $0150",
        " 0134  Title            HB DEMO",
        " 0143  Color flag       80           Game Boy and Game Boy Color",
        " 0144  New licensee     48 42        HB",
        " 0146  Super Game Boy   03           uses its functions",
        " 0147  Cartridge type   03           MBC1+RAM+battery",
        " 0148  ROM size         01           64 KiB, 4 banks",
        " 0149  RAM size         03           32 KiB, 4 banks",
        " 014A  Destination      01           outside Japan",
        " 014B  Old licensee     33           the new code applies",
        " 014C  Version          00           0",
        &format!(" 014D  Header checksum  {sum:02X}           correct"),
        " File  64 KiB",
        " 4000  no bank selected",
    ] {
        assert!(text.contains(&format!("T plain {row}\n")), "{row}\n{text}");
    }
    assert_eq!(text.matches("correct").count(), 2, "{text}");
    assert!(text.contains("K 6 Banks|"), "{text}");

    // Both sums are wrong now, and the file still has its map.
    image[0x14d] ^= 0xff;
    let text = screen(image.clone(), VIEW);
    let wrong = format!("WRONG, the bytes give {sum:02X}\n");
    assert!(text.contains(&wrong), "{text}");
    assert!(text.contains("T plain !014E  Global checksum"), "{text}");
    assert!(map_of(image, None).contains("E 256 Entry entry\n"));
}

#[test]
fn a_changed_byte_in_a_bank_changes_only_the_global_checksum() {
    // The sum adds eight bytes at once. Compare it with a sum of single bytes.
    let mut image = cartridge(0x19, 2);
    for (at, byte) in image[0x200..].iter_mut().enumerate() {
        *byte = (at * 7 + at / 251) as u8 | 0x80;
    }
    sign(&mut image);
    assert_eq!(screen(image.clone(), VIEW).matches("correct").count(), 2);
    image[2 * BANK - 1] ^= 1;
    let text = screen(image, VIEW);
    assert_eq!(text.matches("correct").count(), 1, "{text}");
    assert!(text.contains("T plain !014E"), "{text}");
}

#[test]
fn the_global_checksum_reads_the_file_once_for_each_revision() {
    let mut source = Bytes::new(cartridge(0x19, 8));
    let mut panel = Panel::default();
    panel.open(&mut source, VIEW);
    let first = source.read;
    assert!(first > 8 * BANK);
    panel.press(&mut source, VIEW, Key::Function(6));
    assert!(source.read - first < BANK);
    let changed = View {
        revision: 2,
        ..VIEW
    };
    panel.press(&mut source, changed, Key::Redraw);
    assert!(source.read - first > 8 * BANK);
}

#[test]
fn the_bank_table_selects_a_bank_and_refuses_one_that_the_chip_cannot_show() {
    let mut source = Bytes::new(cartridge(1, 64));
    let mut panel = Panel::default();
    let mut press = |key, bank| panel.press(&mut source, View { bank, ..VIEW }, key);
    let table = press(Key::Function(6), None);
    assert!(table.contains("R 1 selected     1  00004000  16 KiB\n"));
    assert!(press(Key::Down, None).contains("\nR 2 selected "));
    assert!(press(Key::Enter, None).ends_with("\nA bank 0 2\n"));
    let table = press(Key::Redraw, Some(2));
    assert!(table.contains("R 2 selected     2  00008000  16 KiB     selected\n"));
    assert!(table.contains("T plain  4000  bank 2\n"), "{table}");
    assert!(press(Key::Function(4), Some(2)).ends_with("\nA offset 32768 hex\n"));
    assert!(press(Key::End, Some(2)).contains("\nR 63 selected "));
    assert!(press(Key::Down, Some(2)).contains("\nR 63 selected "));
    assert!(press(Key::PageUp, Some(2)).contains("\nR 51 selected "));
    assert!(
        press(Key::Open(32), Some(2)).ends_with("\nX The cartridge cannot show bank 32 at 4000h\n")
    );
    // Esc closes the table, and then the view.
    assert!(!press(Key::Escape, Some(2)).contains("W table"));
    assert!(press(Key::Escape, Some(2)).ends_with("\nA close\n"));
    assert!(press(Key::Function(5), Some(2)).ends_with("\nA offset 256 keep\n"));
}

#[test]
fn a_cartridge_without_a_known_mapper_has_no_bank_table() {
    for (kind, reason) in [(0, "no switchable bank"), (0xff, "are not supported")] {
        let mut source = Bytes::new(cartridge(kind, 2));
        let mut panel = Panel::default();
        let text = panel.press(&mut source, VIEW, Key::Function(6));
        assert!(!text.contains("W table"), "{text}");
        let key = text.lines().find(|line| line.starts_with("U 6 Banks|"));
        assert!(key.unwrap().contains(reason), "{text}");
    }
}

#[test]
fn a_hostile_header_and_a_small_screen_stay_in_bounds() {
    let mut state = 0x1234_5678_u32;
    for round in 0..400_u16 {
        let mut image = cartridge(1, 2);
        for byte in &mut image[0x100..0x150] {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *byte = state as u8;
        }
        image.truncate(0x150 + usize::from(round) * 73);
        let view = View {
            columns: round % 90,
            rows: round % 40,
            revision: 0,
            bank: Some(u64::from(round) * 3),
        };
        assert!(map_of(image.clone(), view.bank).starts_with("R 0 "));
        let mut source = Bytes::new(image);
        let mut panel = Panel::default();
        for key in [
            Key::Function(6),
            Key::End,
            Key::Enter,
            Key::Open(u64::MAX),
            Key::PageDown,
            Key::Function(4),
            Key::Escape,
        ] {
            let text = panel.press(&mut source, view, key);
            assert!(text.replace('→', "").is_ascii(), "{text}");
            assert!(text.lines().all(|line| line.len() < 200), "{text}");
        }
    }
}
