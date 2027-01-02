use crate::Source;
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

const VIEW: View = View {
    rows: 25,
    selected: None,
};

fn screen(bytes: Vec<u8>, view: View) -> String {
    Panel::default().open(&mut Bytes::new(bytes), view)
}

fn map_of(bytes: Vec<u8>, selected: Option<u64>) -> String {
    map::reply(&mut Bytes::new(bytes), selected)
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

    // The entry goes back from PC, which is 8 bytes behind it.
    for (entry, text) in [
        ([0xfe, 0xff, 0xff, 0xea], "b 008000000"),
        ([0xfd, 0xff, 0xff, 0xea], "b 007FFFFFC"),
        ([0x2e, 0, 0, 0x0a], "no branch"),
    ] {
        bytes[..4].copy_from_slice(&entry);
        assert!(screen(bytes.clone(), VIEW).contains(text), "{text}");
    }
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
