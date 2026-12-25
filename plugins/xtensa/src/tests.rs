use std::cell::Cell;

use hiewbie_decoder_guest::{Code, Instruction, Kind, Status};

use crate::Source;
use crate::decode::decode;
use crate::image::{Checksum, Images, MAX_IMAGES, Place};
use crate::map;
use crate::panel::{Key, Panel, View};

#[path = "../../../tests/fixtures/esp_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod images;

use images::{ENTRY, ENTRY_OFFSET, ESP32, ESP32C3, ESP32S3, image};

const CHIPS: [&str; 4] = ["esp8266", "esp32", "esp32s2", "esp32s3"];
const VIEW: View = View {
    rows: 25,
    revision: 1,
    selected: None,
};

struct Bytes {
    bytes: Vec<u8>,
    /// The length of a file that is larger than `bytes`. The rest is zeros.
    len: u64,
    /// How many bytes the plugin took, and how often.
    taken: Cell<u64>,
    reads: Cell<usize>,
}

impl Bytes {
    fn new(bytes: Vec<u8>) -> Self {
        let len = bytes.len() as u64;
        Self {
            bytes,
            len,
            taken: Cell::new(0),
            reads: Cell::new(0),
        }
    }
}

impl Source for Bytes {
    fn len(&self) -> u64 {
        self.len
    }

    fn read(&mut self, offset: u64, to: &mut [u8]) -> Result<(), String> {
        assert!(offset + to.len() as u64 <= self.len, "outside the file");
        self.taken.set(self.taken.get() + to.len() as u64);
        self.reads.set(self.reads.get() + 1);
        to.fill(0);
        let start = usize::try_from(offset).unwrap().min(self.bytes.len());
        let rest = &self.bytes[start..];
        let length = rest.len().min(to.len());
        to[..length].copy_from_slice(&rest[..length]);
        Ok(())
    }
}

fn one(bytes: &[u8], address: u64, profile: Option<usize>) -> Instruction {
    let mut out = Instruction::new();
    let code = Code {
        bytes,
        before: &[],
        previous: None,
        address,
        profile,
        big_endian: false,
    };
    decode(&code, &mut out);
    out
}

fn map_of(bytes: Vec<u8>, selected: Option<u64>) -> String {
    map::reply(&mut Bytes::new(bytes), selected)
}

fn screen(bytes: Vec<u8>, view: View) -> String {
    Panel::default().open(&mut Bytes::new(bytes), view)
}

/// The target that the text of an instruction names.
fn target(text: &str) -> Option<(Kind, u64)> {
    let (mnemonic, operands) = text.split_once(' ')?;
    let kind = match mnemonic {
        "call0" | "call4" | "call8" | "call12" => Kind::Call,
        "j" => Kind::Jump,
        "l32r" => Kind::Read,
        "break" | "break.n" => return None,
        name if name.starts_with('b') || name.starts_with("loop") => Kind::Branch,
        _ => return None,
    };
    let address = operands.rsplit(',').next().unwrap();
    let digits = address.strip_prefix("0x").unwrap();
    Some((kind, u64::from_str_radix(digits, 16).unwrap()))
}

#[test]
fn every_instruction_has_the_text_and_the_target_of_the_table() {
    let table = include_str!("../../../tests/fixtures/xtensa-decode.tsv");
    let mut chip = usize::MAX;
    let mut address = 0;
    let mut count = [0; 4];
    for line in table.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [name, bytes, text] = fields[..] else {
            panic!("{line}");
        };
        let next = CHIPS.iter().position(|chip| *chip == name).unwrap();
        if next != chip {
            (chip, address) = (next, 0x400d_0000);
        }
        let bytes: Vec<u8> = (0..bytes.len() / 2)
            .map(|at| u8::from_str_radix(&bytes[2 * at..2 * at + 2], 16).unwrap())
            .collect();
        let row = one(&bytes, address, Some(chip));
        if text == "?" {
            assert_eq!(row.status(), Status::Unknown, "{line}");
        } else {
            assert_eq!((row.text(), row.status()), (text, Status::Ok), "{line}");
            assert_eq!(row.targets(), target(text).as_slice(), "{line}");
        }
        assert_eq!(row.length(), bytes.len(), "{line}");
        address += bytes.len() as u64;
        count[chip] += 1;
    }
    assert_eq!(count, [1586, 2810, 1882, 4524]);
}

#[test]
fn only_a_known_address_is_a_target() {
    let program = 0x4008_0000;
    for (bytes, address, text, target) in [
        // A call counts from the word that has its first byte, plus 4.
        (
            &[0xa5, 0x01, 0x00][..],
            0x10,
            "call8 0x4008002c",
            Some((Kind::Call, 0x2c)),
        ),
        (
            &[0xa5, 0x01, 0x00],
            0x13,
            "call8 0x4008002c",
            Some((Kind::Call, 0x2c)),
        ),
        (
            &[0xc5, 0xff, 0xff],
            0x10,
            "call0 0x40080010",
            Some((Kind::Call, 0x10)),
        ),
        (
            &[0x15, 0x00, 0x00],
            0x0f,
            "call4 0x40080010",
            Some((Kind::Call, 0x10)),
        ),
        (
            &[0x35, 0x00, 0x00],
            0x00,
            "call12 0x40080004",
            Some((Kind::Call, 0x04)),
        ),
        // A jump and a branch count from their own address, plus 4.
        (
            &[0x06, 0xff, 0xff],
            0x29,
            "j 0x40080029",
            Some((Kind::Jump, 0x29)),
        ),
        (
            &[0x56, 0x62, 0xff],
            0x2f,
            "bnez a2,0x40080029",
            Some((Kind::Branch, 0x29)),
        ),
        (
            &[0x8c, 0x3a],
            0x1c,
            "beqz.n a10,0x40080023",
            Some((Kind::Branch, 0x23)),
        ),
        (
            &[0x07, 0x62, 0xfc],
            0x20,
            "bbci a2,0,0x40080020",
            Some((Kind::Branch, 0x20)),
        ),
        (
            &[0x26, 0x12, 0x02],
            0x20,
            "beqi a2,1,0x40080026",
            Some((Kind::Branch, 0x26)),
        ),
        (
            &[0x76, 0x02, 0x7f],
            0x00,
            "bf b2,0x40080083",
            Some((Kind::Branch, 0x83)),
        ),
        // The end of a loop is always behind it.
        (
            &[0x76, 0x83, 0xff],
            0x00,
            "loop a3,0x40080103",
            Some((Kind::Branch, 0x103)),
        ),
        // A literal is in front of its instruction, on a word.
        (
            &[0x21, 0xfd, 0xff],
            0x0b,
            "l32r a2,0x40080000",
            Some((Kind::Read, 0x00)),
        ),
        (
            &[0x21, 0xfd, 0xff],
            0x0c,
            "l32r a2,0x40080000",
            Some((Kind::Read, 0x00)),
        ),
        (
            &[0x21, 0xfd, 0xff],
            0x0d,
            "l32r a2,0x40080004",
            Some((Kind::Read, 0x04)),
        ),
        // The register is not known.
        (&[0xe0, 0x08, 0x00], 0x18, "callx8 a8", None),
        (&[0xc0, 0x00, 0x00], 0x18, "callx0 a0", None),
        (&[0xa0, 0x04, 0x00], 0x18, "jx a4", None),
        (&[0x80, 0x00, 0x00], 0x18, "ret", None),
        (&[0x0d, 0xf0], 0x18, "ret.n", None),
        (&[0x1d, 0xf0], 0x18, "retw.n", None),
        (&[0x38, 0x02], 0x18, "l32i.n a3,a2,0", None),
    ] {
        let row = one(bytes, program + address, Some(1));
        assert_eq!((row.text(), row.status()), (text, Status::Ok));
        let target = target.map(|(kind, at)| (kind, program + at));
        assert_eq!(row.targets(), target.as_slice(), "{text}");
    }
    // The address space has 32 bits.
    for (bytes, address, target) in [
        (&[0x06, 0x00, 0x00][..], 0xffff_fffd, 1),
        (&[0x06, 0xfe, 0xff], 0, 0xffff_fffc),
        (&[0x05, 0x00, 0x00], 0xffff_fffd, 0),
        (&[0x21, 0xff, 0xff], 0, 0xffff_fffc),
        (&[0x21, 0xff, 0xff], 0xffff_fffe, 0xffff_fffc),
    ] {
        let row = one(bytes, address, None);
        assert_eq!(row.targets()[0].1, target, "{}", row.text());
    }
}

#[test]
fn a_cut_instruction_takes_the_bytes_that_are_left() {
    for (bytes, chips) in [
        (&[0x36, 0x41, 0x00][..], [true; 4]),
        (&[0xa5, 0x01, 0x00], [true; 4]),
        (&[0x1d, 0xf0], [true; 4]),
        // The first bits of an instruction of 4 bytes, which the other chips
        // read as 3 unknown bytes.
        (&[0x2e, 0x08, 0xcd, 0xe1], [false, false, false, true]),
    ] {
        for (chip, whole) in chips.into_iter().enumerate() {
            let length = if whole { bytes.len() } else { 3 };
            for cut in 0..length {
                let row = one(&bytes[..cut], 0x4037_4011, Some(chip));
                let found = (row.status(), row.length(), row.text());
                assert_eq!(found, (Status::Truncated, cut, ""), "{chip} {bytes:x?}");
            }
            let row = one(bytes, 0x4037_4011, Some(chip));
            assert_eq!(row.length(), length, "{chip} {bytes:x?}");
        }
    }
}

#[test]
fn a_chip_does_not_know_the_instructions_of_a_missing_option() {
    let all = [false, true, true, true];
    let coprocessor = [false, true, false, true];
    for (bytes, text, chips, option) in [
        (
            &[0x36, 0x41, 0x00][..],
            "entry a1,32",
            all,
            "Windowed Register Option",
        ),
        (
            &[0xa5, 0x01, 0x00],
            "call8 0x4008002c",
            all,
            "Windowed Register Option",
        ),
        (&[0x1d, 0xf0], "retw.n", all, "Windowed Register Option"),
        (
            &[0x76, 0x83, 0x01],
            "loop a3,0x40080015",
            coprocessor,
            "Loop Option",
        ),
        (
            &[0x30, 0x22, 0xa2],
            "muluh a2,a2,a3",
            all,
            "32-bit Integer Multiply Option, high half",
        ),
        (
            &[0x30, 0x22, 0xd2],
            "quos a2,a2,a3",
            all,
            "32-bit Integer Divide Option",
        ),
        (
            &[0x30, 0x22, 0x43],
            "min a2,a2,a3",
            all,
            "Miscellaneous Operations Option",
        ),
        (
            &[0x30, 0x12, 0x02],
            "andb b1,b2,b3",
            coprocessor,
            "Boolean Option",
        ),
        (
            &[0x34, 0x02, 0x74],
            "mul.aa.ll a2,a3",
            coprocessor,
            "MAC16 Option",
        ),
        (
            &[0x30, 0x12, 0x2a],
            "mul.s f1,f2,f3",
            coprocessor,
            "Floating-Point Coprocessor Option",
        ),
        (
            &[0x32, 0xe2, 0x00],
            "s32c1i a3,a2,0",
            coprocessor,
            "Conditional Store Option",
        ),
        (
            &[0x32, 0xb2, 0x00],
            "l32ai a3,a2,0",
            all,
            "Multiprocessor Synchronization Option",
        ),
        (
            &[0x70, 0x2e, 0xe3],
            "rur.threadptr a2",
            all,
            "Thread Pointer Option",
        ),
        (&[0x20, 0xb4, 0x03], "rsr.epc4 a2", all, "LX6"),
        (
            &[0x30, 0x22, 0x72],
            "salt a2,a2,a3",
            [false, false, true, true],
            "LX7",
        ),
        (
            &[0x20, 0x21, 0x1e],
            "f64sexp a2,a1,a2",
            [false, true, false, false],
            "ESP32",
        ),
        (
            &[0x24, 0x01, 0x83],
            "ee.vld.128.ip q0,a2,16",
            [false, false, false, true],
            "ESP32-S3",
        ),
    ] {
        for (chip, knows) in chips.into_iter().enumerate() {
            let row = one(bytes, 0x4008_0010, Some(chip));
            let found = (row.text(), row.status(), row.length());
            let expected = if knows {
                (text, Status::Ok, bytes.len())
            } else {
                // The next instruction stays in step.
                (option, Status::Unknown, bytes.len())
            };
            assert_eq!(found, expected, "{}", CHIPS[chip]);
        }
        // Without a chip the decoder knows all of them.
        let row = one(bytes, 0x4008_0010, None);
        assert_eq!((row.text(), row.status()), (text, Status::Ok));
    }
    // Two chips give this word another meaning.
    let word = [0x30, 0x12, 0x06];
    let texts = [Some(2), Some(3), None].map(|chip| one(&word, 0, chip).text().to_owned());
    let vector = "ee.ldf.64.xp f1,f0,a3,a2";
    assert_eq!(texts, ["set_bit_gpio_out 35", vector, vector]);
}

#[test]
fn a_reason_stands_only_on_an_instruction_of_another_chip() {
    let mut reasons = 0;
    for index in 0..1_u32 << 17 {
        // Words spread over all encodings.
        let word = index.wrapping_mul(0x9e37_79b1).to_le_bytes();
        let rows: Vec<Instruction> = (0..4)
            .map(|chip| one(&word, 0x4008_0000, Some(chip)))
            .collect();
        for (chip, row) in rows.iter().enumerate() {
            if row.status() == Status::Ok {
                continue;
            }
            let known = rows
                .iter()
                .any(|other| other.status() == Status::Ok && other.length() == row.length());
            assert_eq!(
                row.text().is_empty(),
                !known,
                "{chip} {word:x?}: {}",
                row.text()
            );
            reasons += usize::from(known);
        }
    }
    assert!(reasons > 30_000, "{reasons}");
}

#[test]
fn a_program_has_the_addresses_of_its_segments() {
    let map = map_of(images::esp32(), None);
    let flash = images::FLASH;
    assert_eq!(
        map,
        format!(
            "R 1073414144 1073414151 - 32 rw\n\
             R 1074266112 1074266167 - 48 rwx\n\
             R {flash} {} - 144 rx\n\
             C esp32\n\
             E {ENTRY} Entry entry\n\
             N 0 24 Image header\n\
             N 24 8 Header of segment 0\n\
             N 40 8 Header of segment 1\n\
             N 104 8 Header of segment 2\n\
             N 112 24 Padding\n\
             N 136 8 Header of segment 3\n\
             N 160 16 Checksum\n",
            flash + 15
        )
    );
}

#[test]
fn each_image_of_a_file_is_a_bank() {
    // The program is on the screen, and not the boot loader.
    let map = map_of(images::esp8266(), None);
    for record in [
        "R 1074790400 1074790439 0 4128 rwx\nR 1075843088 1075843095 0 4112 rx\n",
        "S 0 Image 2\n\
         B 0 0 0 32 ESP8266 at 00000000h\n\
         B 0 1 4096 80 ESP8266 at 00001000h\n",
        "C esp8266\nE 1074790408 Entry entry\nN 4096 8 Image header\n",
    ] {
        assert!(map.contains(record), "{record}{map}");
    }
    assert_eq!(map_of(images::esp8266(), Some(1)), map);
    let boot = map_of(images::esp8266(), Some(0));
    assert!(
        boot.starts_with("R 1074851840 1074851847 0 16 rwx\nS 0 "),
        "{boot}"
    );
    assert!(boot.contains("E 1074851840 Entry entry\nN 0 8 "), "{boot}");
    // The later chips have their programs at a multiple of 64 KiB.
    let map = map_of(images::esp32s3_flash(), None);
    assert!(
        map.contains("B 0 1 65536 96 ESP32-S3 at 00010000h\nC esp32s3\n"),
        "{map}"
    );
    // A number without an image shows the usual one.
    assert_eq!(map_of(images::esp32s3_flash(), Some(9)), map);
}

#[test]
fn a_chip_with_a_risc_v_processor_has_no_decoder_here() {
    let map = map_of(images::esp32c3(), None);
    assert!(
        map.starts_with("R 1077411840 1077411911 - 32 -\nC -\n"),
        "{map}"
    );
    let text = screen(images::esp32c3(), VIEW);
    assert!(text.contains("05 00        ESP32-C3, RISC-V\n"), "{text}");
    // Also one that the plugin does not know.
    let unknown = image(Some(999), 0x4038_0000, &[(0x4038_0000, &[1])]);
    assert!(map_of(unknown.clone(), None).contains("\nC -\n"));
    assert!(screen(unknown, VIEW).contains("E7 03        unknown chip\n"));
}

#[test]
fn a_segment_without_addresses_of_its_own_has_a_note() {
    let file = image(
        Some(ESP32),
        ENTRY,
        &[
            (ENTRY, &[1; 8]),
            // It ends where the first one starts, and the next one is inside.
            (ENTRY - 4, &[2; 5]),
            (ENTRY + 2, &[3; 2]),
            (ENTRY + 8, &[4; 4]),
            (0xffff_fffe, &[5; 4]),
            (0xffff_fffc, &[6; 4]),
            (ENTRY, &[]),
            (0, &[7; 3]),
        ],
    );
    let images = Images::read(&mut Bytes::new(file.clone())).unwrap();
    let places: Vec<Place> = images.0[0]
        .segments
        .iter()
        .map(|segment| segment.place)
        .collect();
    use Place::{Empty, Mapped, Outside, Padding, Taken};
    assert_eq!(
        places,
        [
            Mapped, Taken, Taken, Mapped, Outside, Mapped, Empty, Padding
        ]
    );
    let map = map_of(file.clone(), None);
    for record in [
        "R 1074266120 1074266127 - 32 rwx\nR 1074266128 1074266131 - 71 rwx\nR 4294967292 4294967295 - 95 -\n",
        "N 48 5 Another segment has the addresses\n",
        "N 83 4 The addresses need more than 32 bits\n",
        "N 115 3 Padding\n",
    ] {
        assert!(map.contains(record), "{record}{map}");
    }
    let mut panel = Panel::default();
    let text = panel.press(&mut Bytes::new(file), VIEW, Key::Function(6));
    for row in [
        "W table 70 12    No  Offset    Size      Addresses          Memory \n",
        "R 0 selected    0  00000020  00000008  40080008-4008000F  IRAM\n",
        "R 1 plain !  1  00000030  00000005  40080004-40080008  addresses in use\n",
        "R 4 plain !  4  00000053  00000004  FFFFFFFE-100000001  above 32 bits\n",
        "R 5 plain    5  0000005F  00000004  FFFFFFFC-FFFFFFFF\n",
        "R 6 plain    6  0000006B  00000000  40080008-40080008  no bytes\n",
        "R 7 plain    7  00000073  00000003  00000000-00000002  padding\n",
    ] {
        assert!(text.contains(row), "{row}{text}");
    }
}

#[test]
fn a_cut_file_shows_what_is_left() {
    let whole = images::esp32();
    // It ends inside the code of the flash memory.
    let cut = whole[..images::FLASH_OFFSET + 6].to_vec();
    let map = map_of(cut.clone(), None);
    // The addresses of the missing bytes have no bytes.
    for record in [
        "R 1074593824 1074593829 - 144 rx\nR 1074593830 1074593839 - - rx\n",
        "C esp32\nE 1074266120 Entry entry\n",
    ] {
        assert!(map.contains(record), "{record}{map}");
    }
    assert!(!map.contains("Checksum"), "{map}");
    let mut source = Bytes::new(cut);
    let mut panel = Panel::default();
    let text = panel.open(&mut source, VIEW);
    assert!(
        text.contains(
            "T plain !          Checksum                      the image ends before it\n"
        )
    );
    let text = panel.press(&mut source, VIEW, Key::Function(6));
    assert!(text.contains("R 3 plain !  3  00000090  00000010  400D0020-400D002F  IROM cut\n"));
    // It ends inside the padding.
    let mut source = Bytes::new(whole[..0x78].to_vec());
    let text = Panel::default().press(&mut source, VIEW, Key::Function(6));
    assert!(text.contains("R 2 plain !  2  00000070  00000018  00000000-00000017  padding cut\n"));
    // It ends inside the header, which has the chip at 0Ch.
    let text = screen(whole[..12].to_vec(), VIEW);
    for row in [
        "!0000000C  Chip                          the image ends before it\n",
        "!0000000F  Oldest revision               the image ends before it\n",
        "!00000011  Newest revision               the image ends before it\n",
        "!00000017  SHA-256                       the image ends before it\n",
    ] {
        assert!(text.contains(row), "{row}{text}");
    }
    // Every other length has a map or a reason, and no read outside the file.
    for length in 0..whole.len() {
        let mut source = Bytes::new(whole[..length].to_vec());
        let map = map::reply(&mut source, None);
        // The header of the first segment ends at 20h.
        assert_eq!(map.is_empty(), length < 0x20, "{length:x}");
        let text = panel.open(&mut source, VIEW);
        assert_eq!(text.starts_with("A header\nN "), length < 8, "{length:x}");
        let _ = panel.press(&mut source, VIEW, Key::Function(6));
    }
}

#[test]
fn the_header_shows_each_field_and_its_checks() {
    let text = screen(images::esp32(), VIEW);
    for row in [
        " 00000001  Segments         04           4",
        " 00000002  Flash mode       02           DIO",
        " 00000003  Flash memory     20           4 MB, 40 MHz",
        " 00000004  Entry point      08 00 08 40  40080008",
        " 0000000C  Chip             00 00        ESP32",
        " 0000000F  Oldest revision  00 00        0.0",
        " 00000011  Newest revision  8F 01        3.99",
        " 00000017  SHA-256          00           none",
        " 000000AF  Checksum         01           correct",
        " Image  0, the file has 1",
        " Bytes  00000000-000000AF, 176 bytes",
    ] {
        assert!(text.contains(&format!("T plain {row}\n")), "{row}\n{text}");
    }
    assert!(
        text.starts_with("W dialog 74 16  ESP application image \n"),
        "{text}"
    );
    let keys = "K 4 GoHdr|Go to the image header in the current mode\n\
                K 5 Entry|Go to the entry point in the current mode\n\
                K 6 SegTbl|List the segments with their addresses\n\
                U 7 Image|The file has one image\n";
    assert!(text.ends_with(keys), "{text}");

    // The header of the ESP8266 has 8 bytes.
    let text = screen(images::esp8266(), VIEW);
    for row in [
        " 00001003  Flash memory     40           4 MB, 40 MHz",
        "           Chip                          ESP8266",
        " 0000104F  Checksum         4D           correct",
        " Image  1, the file has 2",
        " Bytes  00001000-0000104F, 80 bytes",
    ] {
        assert!(text.contains(&format!("T plain {row}\n")), "{row}\n{text}");
    }
    assert!(text.contains("K 7 Image|Select one of the images of the file\n"));

    // Every value that an image cannot have.
    let mut bytes = images::esp32();
    bytes[1] = 17;
    bytes[2] = 6;
    bytes[3] = 0x93;
    bytes[4] = 0xff;
    bytes[17..19].fill(0xff);
    bytes[23] = 1;
    let text = screen(bytes, VIEW);
    for row in [
        "!00000001  Segments         11           17, an image has 1 to 16",
        " 00000002  Flash mode       06           unknown mode",
        " 00000003  Flash memory     93           unknown size, unknown clock",
        "!00000004  Entry point      FF 00 08 40  400800FF, in no segment",
        " 00000011  Newest revision  FF FF        any",
        "!00000017  SHA-256          01           the image ends too early",
    ] {
        assert!(text.contains(&format!("T plain {row}\n")), "{row}\n{text}");
    }
    assert!(text.contains("U 5 Entry|No segment of the image has the entry point\n"));
}

#[test]
fn the_header_says_when_the_file_cuts_the_digest() {
    let mut bytes = images::esp32();
    bytes[23] = 1;
    bytes.resize(0xb0 + 32, 0x5a);
    let end = " Bytes  00000000-000000CF, 208 bytes\n";
    let row = " 00000017  SHA-256          01           at the end, not checked\n";
    let text = screen(bytes.clone(), VIEW);
    assert!(text.contains(row) && text.contains(end), "{text}");
    for length in [0xaf, 0xb0, 0xcf] {
        let text = screen(bytes[..length].to_vec(), VIEW);
        let row = "!00000017  SHA-256          01           the image ends too early\n";
        assert!(text.contains(row), "{length:x}: {text}");
    }
}

#[test]
fn a_revision_that_is_not_set_is_no_limit() {
    for (chip, fields, older, rows) in [
        (
            ESP32,
            [0, 0],
            0,
            ["F  Oldest revision  00 00        0.0", "00 00        any"],
        ),
        // The one byte that older tools write.
        (
            ESP32,
            [0, 0],
            3,
            ["E  Oldest revision  03           3.0", "00 00        any"],
        ),
        (
            ESP32C3,
            [0, 0],
            3,
            ["E  Oldest revision  03           0.3", "00 00        any"],
        ),
        (
            ESP32,
            [301, 0],
            3,
            ["F  Oldest revision  2D 01        3.1", "00 00        any"],
        ),
        (
            ESP32,
            [0, 399],
            3,
            ["F  Oldest revision  00 00        0.0", "8F 01        3.99"],
        ),
        (
            ESP32,
            [0xffff, 0xffff],
            0,
            [
                "F  Oldest revision  FF FF        655.35",
                "FF FF        any",
            ],
        ),
        // What esptool writes for `--min-rev 3` alone.
        (
            ESP32,
            [0, 0xffff],
            3,
            ["E  Oldest revision  03           3.0", "FF FF        any"],
        ),
    ] {
        let mut bytes = image(Some(chip), ENTRY, &[(ENTRY, &[1; 4])]);
        bytes[14] = older;
        bytes[15..17].copy_from_slice(&u16::to_le_bytes(fields[0]));
        bytes[17..19].copy_from_slice(&u16::to_le_bytes(fields[1]));
        let text = screen(bytes, VIEW);
        let [oldest, newest] = rows;
        let oldest = format!("T plain  0000000{oldest}\n");
        let newest = format!("T plain  00000011  Newest revision  {newest}\n");
        assert!(
            text.contains(&oldest) && text.contains(&newest),
            "{oldest}{newest}{text}"
        );
    }
}

#[test]
fn the_flash_memory_has_the_size_and_the_clock_of_its_chip() {
    for (chip, value, text) in [
        (None, 0x00, "512 KB, 40 MHz"),
        (None, 0x1f, "256 KB, 80 MHz"),
        // Two programs of 1 MB, which esptool calls 2MB-c1.
        (None, 0x50, "2MB-c1, 40 MHz"),
        (None, 0x61, "4MB-c1, 26 MHz"),
        (None, 0x72, "unknown size, 20 MHz"),
        (None, 0x95, "16 MB, unknown clock"),
        (Some(ESP32), 0x00, "1 MB, 40 MHz"),
        (Some(ESP32S3), 0x7f, "128 MB, 80 MHz"),
        (Some(ESP32), 0x80, "unknown size, 40 MHz"),
        // Some of the other chips read the clock in another way.
        (Some(ESP32C3), 0x2f, "4 MB"),
    ] {
        let mut bytes = image(chip, ENTRY, &[(ENTRY, &[1; 4])]);
        bytes[3] = value;
        let screen = screen(bytes, VIEW);
        let row = format!(" 00000003  Flash memory     {value:02X}           {text}\n");
        assert!(screen.contains(&row), "{row}{screen}");
    }
}

#[test]
fn the_checksum_covers_the_bytes_of_every_segment() {
    let whole = images::esp32();
    let checksum = |bytes: Vec<u8>| {
        let mut source = Bytes::new(bytes);
        let images = Images::read(&mut source).unwrap();
        images.0[0].check(&mut source).unwrap()
    };
    let expected = whole[0xaf];
    assert_eq!(
        checksum(whole.clone()),
        Checksum::Sum {
            found: expected,
            expected
        }
    );
    let bytes = [0x20..0x28, 0x30..0x68, 0x70..0x88, 0x90..0xa0];
    for at in 0x18..0xaf {
        let mut changed = whole.clone();
        changed[at] ^= 0x5a;
        let covered = bytes.iter().any(|range| range.contains(&at));
        // Another length moves the segments behind it.
        let header = [0x18..0x20, 0x28..0x30, 0x68..0x70, 0x88..0x90];
        if header.iter().any(|range| range.contains(&at)) {
            continue;
        }
        let sum = if covered { expected ^ 0x5a } else { expected };
        let found = checksum(changed);
        assert_eq!(
            found,
            Checksum::Sum {
                found: expected,
                expected: sum
            },
            "{at:x}"
        );
    }
    let mut wrong = whole;
    wrong[0xaf] ^= 0xff;
    let text = screen(wrong, VIEW);
    let row = "T plain !000000AF  Checksum         FE           WRONG, the segments give 01\n";
    assert!(text.contains(row), "{text}");
}

#[test]
fn the_checksum_is_made_once_for_each_version_of_the_file() {
    let mut source = Bytes::new(images::esp32());
    let mut panel = Panel::default();
    let first = panel.open(&mut source, VIEW);
    let taken = source.taken.replace(0);
    assert_eq!(panel.press(&mut source, VIEW, Key::Redraw), first);
    let headers = source.taken.replace(0);
    // The segments have 104 bytes, and the checksum is one more.
    assert_eq!(taken, headers + 105);
    // An edit changes the revision.
    source.bytes[ENTRY_OFFSET] ^= 1;
    let changed = View {
        revision: 2,
        ..VIEW
    };
    assert!(
        panel
            .press(&mut source, changed, Key::Redraw)
            .contains("WRONG")
    );
    // Another image has another checksum.
    let mut source = Bytes::new(images::esp8266());
    let boot = View {
        selected: Some(0),
        ..VIEW
    };
    let text = panel.open(&mut source, boot);
    assert!(text.contains(" 0000001F  Checksum         "), "{text}");
    let text = panel.press(&mut source, VIEW, Key::Redraw);
    assert!(text.contains(" 0000104F  Checksum         "), "{text}");
}

#[test]
fn an_image_above_16_mib_has_no_checked_checksum() {
    let mut header = image(Some(ESP32S3), 0x4200_0020, &[(0x4200_0020, &[0; 16])]);
    header.truncate(0x20);
    for (length, result) in [
        (16 << 20, "correct\n"),
        ((16 << 20) + 1, "not checked, above 16 MB\n"),
    ] {
        header[0x1c..].copy_from_slice(&u32::to_le_bytes(length));
        let mut source = Bytes::new(header.clone());
        // A segment of zeros, and the checksum at the end of a line of 16 bytes.
        let checksum = (0x20 + length as usize) | 15;
        source.bytes.resize(checksum, 0);
        source.bytes.push(0xef);
        source.len = source.bytes.len() as u64;
        let text = Panel::default().open(&mut source, VIEW);
        assert!(text.contains(result), "{length:x}: {text}");
    }
}

#[test]
fn the_segment_table_leads_to_the_bytes() {
    let mut source = Bytes::new(images::esp32());
    let mut panel = Panel::default();
    let mut press = |key| panel.press(&mut source, VIEW, key);
    let table = press(Key::Function(6));
    for text in [
        "W table 70 8    No  Offset    Size      Addresses          Memory \nB  ESP32  1/4 \n",
        "R 0 selected    0  00000020  00000008  3FFB0000-3FFB0007  DRAM\n",
        "R 1 plain    1  00000030  00000038  40080000-40080037  IRAM\n",
        "R 2 plain    2  00000070  00000018  00000000-00000017  padding\n",
        "R 3 plain    3  00000090  00000010  400D0020-400D002F  IROM\n",
        "K 8 Header|Return to the image header\n",
    ] {
        assert!(table.contains(text), "{text}{table}");
    }
    assert!(press(Key::Down).contains("B  ESP32  2/4 \n"));
    assert!(press(Key::Enter).ends_with("\nA offset 48 keep\n"));
    assert!(press(Key::Function(4)).ends_with("\nA offset 40 hex\n"));
    // The entry point has a key in every window.
    assert!(press(Key::Function(5)).ends_with(&format!("\nA offset {ENTRY_OFFSET} keep\n")));
    assert!(press(Key::End).contains("R 3 selected "));
    assert!(press(Key::Down).contains("R 3 selected "));
    assert!(press(Key::PageUp).contains("R 0 selected "));
    assert!(press(Key::Up).contains("R 0 selected "));
    assert!(press(Key::PageDown).contains("R 3 selected "));
    assert!(press(Key::Home).contains("R 0 selected "));
    assert!(press(Key::Select(2)).contains("R 2 selected "));
    assert!(press(Key::Open(3)).ends_with("\nA offset 144 keep\n"));
    // Esc closes the table, and then the view.
    assert!(!press(Key::Escape).contains("W table"));
    assert!(press(Key::Function(4)).ends_with("\nA offset 0 keep\n"));
    assert!(press(Key::Escape).ends_with("\nA close\n"));
    // A segment without bytes in the file has nowhere to go.
    let mut source = Bytes::new(image(Some(ESP32), ENTRY, &[(ENTRY, &[1]), (ENTRY, &[])]));
    let mut panel = Panel::default();
    panel.press(&mut source, VIEW, Key::Function(6));
    let text = panel.press(&mut source, VIEW, Key::Open(1));
    assert!(
        text.ends_with("\nX The image has no bytes of this segment\n"),
        "{text}"
    );
}

#[test]
fn the_names_of_a_table_stand_over_their_columns() {
    for (key, names) in [
        (
            Key::Function(6),
            &["Offset", "Size", "Addresses", "Memory"][..],
        ),
        (Key::Function(7), &["Offset", "Size", "Entry", "Chip"]),
    ] {
        let mut source = Bytes::new(images::esp32s3_flash());
        let text = Panel::default().press(&mut source, VIEW, key);
        let title = text
            .lines()
            .find_map(|line| line.strip_prefix("W table "))
            .unwrap();
        let title = title.splitn(3, ' ').nth(2).unwrap();
        let row = text
            .lines()
            .find_map(|line| line.strip_prefix("R 1 "))
            .unwrap();
        let row = row.split_once(' ').unwrap().1;
        for name in names {
            // A space in front of the title stands for the one of the frame.
            let at = title.find(name).unwrap() - 1;
            assert!(
                row[..at].ends_with(' ') && !row[at..].starts_with(' '),
                "{name}: {text}"
            );
        }
    }
}

#[test]
fn the_image_table_selects_the_image_of_the_map() {
    let mut source = Bytes::new(images::esp32s3_flash());
    let mut panel = Panel::default();
    let mut press = |key, selected| panel.press(&mut source, View { selected, ..VIEW }, key);
    let table = press(Key::Function(7), None);
    assert!(
        table.contains(
            "W table 58 6    No  Offset    Size      Entry     Chip \nB  2/2 \n\
             R 0 plain    0  00000000  00000030  403C8700  ESP32-S3\n\
             R 1 selected *  1  00010000  00000060  40374008  ESP32-S3\n"
        ),
        "{table}"
    );
    // Both keys use the selected row, whose addresses the map may not show.
    assert!(press(Key::Function(5), None).ends_with("\nA offset 65576 hex\n"));
    assert!(press(Key::Home, None).contains("R 0 selected    0  "));
    assert!(press(Key::Function(4), None).ends_with("\nA offset 0 hex\n"));
    assert!(press(Key::Function(5), None).ends_with("\nA offset 32 hex\n"));
    let text = press(Key::Enter, None);
    assert!(text.ends_with("\nA bank 0 0\n"), "{text}");
    // The editor calls again with the new bank.
    let text = press(Key::Redraw, Some(0));
    assert!(
        text.contains("T plain  Image  0, the file has 2\n"),
        "{text}"
    );
    assert!(
        text.contains("403C8700\n") && !text.contains("W table"),
        "{text}"
    );
    assert!(press(Key::Function(5), Some(0)).ends_with("\nA offset 32 keep\n"));
    // A file with one image has no table.
    let mut source = Bytes::new(images::esp32());
    let text = Panel::default().press(&mut source, VIEW, Key::Function(7));
    assert!(!text.contains("W table"), "{text}");
}

#[test]
fn a_copy_of_the_flash_memory_can_start_without_an_image() {
    // The boot loader of the ESP32 is at 1000h and its program at 10000h.
    let mut file = vec![0xff; 0x1000];
    file.extend(image(Some(ESP32), 0x4008_0400, &[(0x4008_0400, &[1; 16])]));
    // The magic number alone makes no image.
    file.resize(0x8000, 0xff);
    file.resize(0x1_0000, 0xe9);
    file.extend(images::esp32());
    file.resize(0x2_0000, 0xff);
    file.extend([0xe9; 64]);
    file.resize(0x3_0000, 0xff);
    file.extend(images::esp32());
    let mut source = Bytes::new(file);
    let starts = |source: &mut Bytes| -> Vec<u64> {
        let images = Images::read(source).unwrap();
        images.0.iter().map(|image| image.start).collect()
    };
    assert_eq!(starts(&mut source), [0x1000, 0x1_0000, 0x3_0000]);
    // An image inside another one is a part of its bytes.
    let inner = images::esp32();
    let mut bytes = vec![0; 0x2_0000];
    let at = 0x1_0000 - 32;
    bytes[at..at + inner.len()].copy_from_slice(&inner);
    let mut source = Bytes::new(image(Some(ESP32), 0x400d_0020, &[(0x400d_0020, &bytes)]));
    assert_eq!(starts(&mut source), [0]);
    // A segment of the ESP8266 can have any length.
    bytes.rotate_right(16);
    bytes.push(0);
    let mut source = Bytes::new(image(None, 0x4020_1010, &[(0x4020_1010, &bytes)]));
    assert_eq!(starts(&mut source), [0]);
    // More images than the list takes.
    let mut file = Vec::new();
    for at in 0..MAX_IMAGES + 4 {
        file.resize(at << 16, 0xff);
        file.extend(images::esp32c3());
    }
    assert_eq!(starts(&mut Bytes::new(file)).len(), MAX_IMAGES);
}

/// A copy of the flash memory of an ESP32 with a boot loader and two programs.
fn flash_copy() -> Vec<u8> {
    let mut file = vec![0xff; 0x1000];
    file.extend(image(Some(ESP32), 0x4008_0400, &[(0x4008_0400, &[1; 16])]));
    file.resize(0x1_0000, 0xff);
    // The program needs more than 64 KiB.
    let code = [2; 0x1_4000];
    file.extend(image(
        Some(ESP32),
        0x400d_0020,
        &[(0x3ffb_0000, &[3; 8]), (0x400d_0020, &code)],
    ));
    file.resize(0x3_0000, 0xff);
    file.extend(images::esp32());
    file
}

#[test]
fn an_image_with_impossible_lengths_does_not_hide_the_ones_behind_it() {
    let places = |file: &[u8]| -> Vec<(u64, u64)> {
        let images = Images::read(&mut Bytes::new(file.to_vec())).unwrap();
        images
            .0
            .iter()
            .map(|image| (image.start, image.end))
            .collect()
    };
    let whole = flash_copy();
    let last = (0x3_0000, 0x3_00b0);
    assert_eq!(
        places(&whole),
        [(0x1000, 0x1040), (0x1_0000, 0x2_4040), last]
    );

    // An update that stopped: the headers of the segments behind the first one
    // are erased.
    let mut file = whole.clone();
    file[0x1_0028..0x3_0000].fill(0xff);
    assert_eq!(
        places(&file),
        [(0x1000, 0x1040), (0x1_0000, 0x3_0000), last]
    );
    let map = map_of(file.clone(), None);
    assert!(
        map.contains("R 1073414144 1073414151 0 65568 rw\n"),
        "{map}"
    );
    assert!(
        map.contains("B 0 1 65536 131072 ESP32 at 00010000h\n"),
        "{map}"
    );
    assert!(
        map.contains("B 0 2 196608 176 ESP32 at 00030000h\n"),
        "{map}"
    );

    // A wrong length: the file is too short for the first one, the second one is no
    // multiple of 4, and the third one ends inside the code of its program.
    for (at, value) in [(0x101f, 2), (0x101c, 0x11), (0x1_001d, 0x40)] {
        let mut file = whole.clone();
        file[at] = value;
        let found = places(&file);
        assert_eq!(found.len(), 3, "{at:x}: {found:x?}");
        assert_eq!((found[1].0, found[2]), (0x1_0000, last), "{at:x}");
        for pair in found.windows(2) {
            assert!(pair[0].1 <= pair[1].0, "{at:x}: {found:x?}");
        }
        // Each bank still has a map.
        for bank in 0..3 {
            assert!(
                map_of(file.clone(), Some(bank)).starts_with("R "),
                "{at:x} {bank}"
            );
        }
    }
}

#[test]
fn an_image_without_addresses_does_not_take_those_of_the_others_away() {
    let program = images::esp32();
    // Only the header is left of a program, or it has no segment with an address.
    let mut header = program[..24].to_vec();
    header.resize(0x1000, 0xff);
    for empty in [
        header,
        image(Some(ESP32), ENTRY, &[(0, &[0; 16])]),
        image(Some(ESP32), ENTRY, &[]),
        vec![0xe9; 24],
    ] {
        // At the start of the file, and between two others.
        let mut file = empty.clone();
        file.resize(0x1_0000, 0xff);
        file.extend(&program);
        let map = map_of(file, None);
        assert!(
            map.starts_with("R 1073414144 1073414151 - 65568 rw\n"),
            "{map}"
        );
        let mut file = images::esp32c3();
        file.resize(0x1_0000, 0xff);
        file.extend(&empty);
        file.resize(0x2_0000, 0xff);
        file.extend(&program);
        let map = map_of(file.clone(), None);
        assert!(map.contains("S 0 Image 2\n"), "{map}");
        assert!(
            map.contains("B 0 1 131072 176 ESP32 at 00020000h\nC esp32\n"),
            "{map}"
        );
        let text = screen(file, VIEW);
        assert!(text.contains(" Image  1, the file has 2\n"), "{text}");
    }
}

#[test]
fn a_file_with_a_header_at_every_place_takes_a_bounded_number_of_reads() {
    // A header of 16 segments whose addresses are above 32 bits, or a header that
    // no boot loader accepts, at each multiple of 64 KiB.
    let mut good = vec![0xe9, 16, 0, 0, 8, 0, 8, 0x40];
    good.resize(24, 0);
    good.extend([0xff, 0xff, 0xff, 0xff, 4, 0, 0, 0, 0, 0, 0, 0].repeat(16));
    let mut bad = good.clone();
    bad[7] = 0x41;
    for (header, most) in [(good, 2_050 + 64 * 17), (bad, 2_050 + 17)] {
        let mut file = Vec::new();
        for place in 0..256 {
            file.resize(place << 16, 0);
            file.extend(&header);
        }
        let mut source = Bytes::new(file);
        source.len = 128 << 20;
        let _ = Images::read(&mut source);
        let reads = source.reads.get();
        assert!(reads <= most, "{reads}");
    }
}

#[test]
fn a_copy_of_the_flash_memory_can_be_from_a_risc_v_chip() {
    // The ESP32-P4 and the ESP32-S31 run code at other addresses, and their boot
    // loaders are at 2000h.
    for (chip, name, entry) in [
        (18, "ESP32-P4", 0x4ff0_0000),
        (32, "ESP32-S31", 0x2f00_0000),
        (31, "ESP32-E22", 0x3101_0000),
    ] {
        let one = image(Some(chip), entry, &[(entry, &[1; 8])]);
        let mut file = vec![0xff; 0x2000];
        file.extend(&one);
        file.resize(0x1_0000, 0xff);
        file.extend(&one);
        let map = map_of(file, None);
        assert!(
            map.contains(&format!("B 0 0 8192 48 {name} at 00002000h\n")),
            "{map}"
        );
        assert!(
            map.contains(&format!("B 0 1 65536 48 {name} at 00010000h\nC -\n")),
            "{map}"
        );
    }
}

#[test]
fn a_file_without_an_image_has_no_map_and_a_reason() {
    for bytes in [vec![], vec![0xe9; 7], vec![0; 0x1_0040]] {
        assert_eq!(map_of(bytes.clone(), None), "");
        assert_eq!(
            screen(bytes, VIEW),
            "A header\nN The file has no ESP application image\n"
        );
    }
    // The header alone has no address.
    let header = image(Some(ESP32C3), 0x4038_0000, &[]);
    assert_eq!(map_of(header.clone(), None), "");
    let text = screen(header, VIEW);
    assert!(text.contains("!00000001  Segments         00           0, an image has 1 to 16\n"));
    assert!(text.contains("U 6 SegTbl|The image has no segment in the file\n"));
}

#[test]
fn a_program_that_starts_with_a_jump_has_no_map() {
    // A DOS program has the two bytes of the signature, 40h segments and the mode 0.
    let mut program = b"\xe9\x40\x00Copy@(c) 1990 Somebody".to_vec();
    program.resize(67, 0);
    program.extend(*b"\xb4\x09\xba\x03\x01\xcd\x21\xb8\x00\x4c\xcd\x21");
    assert_eq!(map_of(program.clone(), None), "");
    // The header of an image can be damaged like this, so F8 still shows it.
    let text = screen(program, VIEW);
    assert!(text.contains("!00000001  Segments         40           64, an image has 1 to 16\n"));
    // The user can select a damaged image in front of another one.
    let mut file = images::esp32();
    file[2] = 7;
    assert_eq!(map_of(file.clone(), None), "");
    file.resize(0x1_0000, 0xff);
    file.extend(images::esp32());
    for bank in [0, 1] {
        let map = map_of(file.clone(), Some(bank));
        assert!(
            map.starts_with("R ") && map.contains("S 0 Image 2\n"),
            "{map}"
        );
    }
}

#[test]
fn a_page_of_a_low_table_shows_every_row() {
    let segments: Vec<(u32, &[u8])> = (0..16).map(|at| (ENTRY + 16 * at, &[1; 16][..])).collect();
    let file = image(Some(ESP32), ENTRY, &segments);
    for rows in 4..30 {
        let view = View { rows, ..VIEW };
        let mut source = Bytes::new(file.clone());
        let mut panel = Panel::default();
        let mut shown = std::collections::BTreeSet::new();
        for key in [Key::Function(6)].into_iter().chain([Key::PageDown; 16]) {
            let text = panel.press(&mut source, view, key);
            let items = text.lines().filter_map(|line| line.strip_prefix("R "));
            shown.extend(items.map(|row| row.split(' ').next().unwrap().to_owned()));
        }
        assert_eq!(shown.len(), segments.len(), "{rows}: {shown:?}");
    }
}

#[test]
fn a_low_screen_keeps_the_key_bar_and_the_selected_row() {
    let segments: Vec<(u32, &[u8])> = (0..16).map(|at| (ENTRY + 16 * at, &[1; 16][..])).collect();
    let file = image(Some(ESP32), ENTRY, &segments);
    for rows in 0..40 {
        let view = View { rows, ..VIEW };
        let mut panel = Panel::default();
        let mut source = Bytes::new(file.clone());
        for key in [Key::Function(6), Key::End, Key::Up, Key::Home] {
            let text = panel.press(&mut source, view, key);
            let header = text.lines().filter(|line| line.starts_with("T ")).count();
            let table: Vec<_> = text.lines().filter(|line| line.starts_with("R ")).collect();
            // The frame has two rows, and the key bar one.
            let free = usize::from(rows).saturating_sub(3);
            assert!(header <= free && table.len() <= free, "{rows}: {text}");
            if free > 0 {
                let selected = table
                    .iter()
                    .filter(|line| line.contains(" selected "))
                    .count();
                assert_eq!(selected, 1, "{rows}: {text}");
            }
        }
    }
}

#[test]
fn a_hostile_image_stays_in_bounds() {
    let mut state = 0x1234_5678_u32;
    let mut random = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    for round in 0..600_u32 {
        let mut bytes = match round % 3 {
            0 => images::esp32(),
            1 => images::esp8266(),
            _ => images::esp32s3_flash(),
        };
        let start = if round % 3 == 0 { 0 } else { bytes.len() - 80 };
        for _ in 0..1 + random() % 12 {
            let at = start + random() as usize % 80;
            bytes[at] = random() as u8;
        }
        bytes[0] = 0xe9;
        let view = View {
            rows: random() as u16 % 40,
            revision: round.into(),
            selected: Some(u64::from(random() % 4)),
        };
        let map = map_of(bytes.clone(), view.selected);
        let mut last = None;
        for range in map.lines().filter_map(|line| line.strip_prefix("R ")) {
            let mut fields = range.split(' ').map(|field| field.parse::<u64>());
            let (first, end) = (
                fields.next().unwrap().unwrap(),
                fields.next().unwrap().unwrap(),
            );
            assert!(first <= end && end <= u32::MAX.into(), "{map}");
            assert!(last.is_none_or(|last| last < first), "{map}");
            last = Some(end);
        }
        let mut source = Bytes::new(bytes);
        let mut panel = Panel::default();
        for key in [
            Key::Function(6),
            Key::End,
            Key::Select(usize::MAX),
            Key::Open(usize::MAX),
            Key::Function(4),
            Key::Escape,
            Key::Function(7),
            Key::Open(usize::MAX),
            Key::Function(5),
            Key::Escape,
        ] {
            let text = panel.press(&mut source, view, key);
            assert!(text.is_ascii(), "{text}");
            // The frame and the margins take six columns of a dialog and eight of a
            // table.
            let mut width = 0;
            for line in text.lines() {
                if let Some(window) = line.strip_prefix("W ") {
                    let columns = window.split(' ').nth(1).unwrap();
                    let frame = if window.starts_with("table ") { 8 } else { 6 };
                    width = columns.parse::<usize>().unwrap() - frame;
                } else if let Some(row) = line.strip_prefix("T plain ") {
                    assert!(row.len() <= width, "{row}");
                } else if let Some(row) = line.strip_prefix("R ") {
                    let row = row.splitn(3, ' ').nth(2).unwrap();
                    assert!(row.len() <= width, "{row}");
                }
            }
        }
    }
}
