//! The format, the map and the profiles on the synthetic cartridges of the
//! repository.

use crate::Source;
use crate::cartridge::{
    Banks, CHR_BANK_LEN, Domain, Image, MapperProfile, MappingStatus, PRG_BANK_LEN, Version,
};
use crate::chr::{Tile, TileEdit};
use crate::cpu::{self, CpuInstructionStatus, Opcodes};
use crate::header::{Field, HeaderEdit};
use crate::map;
use crate::profile::{AssetKind, BackgroundSpec, NametableCell, Profile};

#[path = "../../../tests/fixtures/nes_images.rs"]
pub mod images;

use images::{CHR_BANK, HEADER, PRG_BANK};

pub const PROFILE: &[u8] = include_bytes!("../../../tests/fixtures/nes-assets.json");

/// A document in memory.
pub struct Bytes(pub Vec<u8>);

impl Source for Bytes {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }

    fn read(&mut self, offset: u64, to: &mut [u8]) -> Result<(), String> {
        let at = usize::try_from(offset).map_err(|_| "offset")?;
        let bytes = at.checked_add(to.len()).and_then(|end| self.0.get(at..end));
        to.copy_from_slice(bytes.ok_or("The bytes lie outside the document")?);
        Ok(())
    }
}

fn image(bytes: Vec<u8>) -> Image {
    Image::read(&mut Bytes(bytes)).unwrap()
}

fn homebrew_profile() -> Profile {
    Profile::from_json(PROFILE).unwrap()
}

const UNSELECTED: Banks = Banks {
    prg: None,
    chr: None,
};

const fn prg(bank: u64) -> Banks {
    Banks {
        prg: Some(bank),
        chr: None,
    }
}

const fn chr(bank: u64) -> Banks {
    Banks {
        prg: None,
        chr: Some(bank),
    }
}

#[test]
fn nes2_homebrew_has_exact_spans_fields_and_fixed_vectors() {
    let image = image(images::homebrew());
    let nes = &image.cartridge;
    assert_eq!(nes.version, Version::Nes2);
    assert_eq!(nes.mapper, Some(0));
    assert_eq!(nes.profile, MapperProfile::Nrom);
    assert_eq!(nes.prg.start, HEADER as u64);
    assert_eq!(nes.prg.declared, (2 * PRG_BANK) as u64);
    assert_eq!(nes.prg.available, nes.prg.declared);
    assert_eq!(nes.chr.start, (HEADER + 2 * PRG_BANK) as u64);
    assert_eq!(nes.chr.declared, CHR_BANK as u64);
    assert_eq!(nes.prg_ram, Some(8192));
    assert_eq!(nes.chr_ram, None);
    assert_eq!(nes.cpu(UNSELECTED, 0x8000).file, Some(16));
    assert_eq!(nes.cpu(UNSELECTED, 0xC000).file, Some(0x4010));
    assert_eq!(nes.ppu(UNSELECTED, 0).file, Some(0x8010));
    assert_eq!(nes.ppu(UNSELECTED, 0x2000).status, MappingStatus::Ram);
    let vectors: Vec<_> = image
        .structures
        .iter()
        .filter(|row| row.vector.is_some())
        .map(|row| {
            let target = row.target(nes, UNSELECTED).unwrap();
            (row.name.as_str(), row.record.offset, target.offset)
        })
        .collect();
    assert_eq!(
        vectors,
        [
            ("NMI vector", 0x800a, 0x4210),
            ("Reset vector", 0x800c, 0x4110),
            ("IRQ/BRK vector", 0x800e, 0x4310),
        ]
    );
}

#[test]
fn disassembly_uses_cpu_addresses_and_checked_physical_banks() {
    let mut source = Bytes(images::homebrew());
    let cart = Image::read(&mut source).unwrap().cartridge;
    let rows = cpu::rows(&mut source, &cart, UNSELECTED, 0xC100, 3, Opcodes::Official).unwrap();
    let texts: Vec<_> = rows
        .iter()
        .map(|row| row.instruction.text.as_str())
        .collect();
    assert_eq!(texts, ["SEI", "CLD", "JMP $C100"]);
    assert_eq!(rows[2].instruction.branch, Some(0xC100));
    assert_eq!(rows[2].target.unwrap().file, Some(rows[0].source));
    assert_eq!(rows[0].source, 0x4110);

    let mut source = Bytes(images::uxrom(3));
    let ux = Image::read(&mut source).unwrap().cartridge;
    assert!(
        cpu::instruction_at(&mut source, &ux, UNSELECTED, 0x8000, Opcodes::Official)
            .unwrap()
            .is_none()
    );
    let row = cpu::instruction_at(&mut source, &ux, prg(1), 0x8000, Opcodes::Official).unwrap();
    assert_eq!(row.unwrap().source, 0x4010);
}

#[test]
fn an_instruction_crosses_a_bank_edge_and_stops_at_the_last_address() {
    let mut bytes = images::homebrew();
    let edge = HEADER + PRG_BANK - 1;
    bytes[edge..edge + 3].copy_from_slice(&[0x20, 0x00, 0xC1]);
    bytes[HEADER + 2 * PRG_BANK - 1] = 0x20;
    let mut source = Bytes(bytes);
    let cart = Image::read(&mut source).unwrap().cartridge;
    let row = cpu::instruction_at(&mut source, &cart, UNSELECTED, 0xBFFF, Opcodes::Official)
        .unwrap()
        .unwrap();
    assert_eq!(row.instruction.text, "JSR $C100");
    assert_eq!(row.source, edge as u64);
    let tail = cpu::instruction_at(&mut source, &cart, UNSELECTED, 0xFFFF, Opcodes::Official)
        .unwrap()
        .unwrap();
    assert_eq!(tail.instruction.status, CpuInstructionStatus::Truncated);
    assert_eq!(tail.instruction.bytes(), &[0x20]);
}

#[test]
fn trainer_trailing_and_truncation_keep_declared_and_backed_sizes_distinct() {
    let mut bytes = images::homebrew();
    bytes[6] |= 4;
    bytes[7] = 0;
    bytes.splice(HEADER..HEADER, vec![0xA5; 512]);
    bytes.extend_from_slice(&[0xFE, 0xED, 0x42]);
    let whole = image(bytes.clone());
    let nes = &whole.cartridge;
    assert_eq!(nes.version, Version::INes);
    assert_eq!(nes.trainer.unwrap().start, 16);
    assert_eq!(nes.trainer.unwrap().available, 512);
    assert_eq!(nes.prg.start, 528);
    assert_eq!(nes.chr.start, (528 + 2 * PRG_BANK) as u64);
    let trailing = nes.trailing.unwrap();
    assert_eq!(trailing.start, (528 + 2 * PRG_BANK + CHR_BANK) as u64);
    assert_eq!(trailing.available, 3);
    assert!(
        whole
            .structures
            .iter()
            .any(|row| row.name == "Unexplained trailing bytes")
    );

    bytes.truncate(HEADER + 512 + PRG_BANK + 7);
    let cut = image(bytes);
    assert_eq!(cut.cartridge.prg.declared, (2 * PRG_BANK) as u64);
    assert_eq!(cut.cartridge.prg.available, (PRG_BANK + 7) as u64);
    assert_eq!(cut.cartridge.chr.available, 0);
    assert!(cut.notes.iter().any(|note| note.contains("truncated")));
    // An incomplete bank stays in the list without a target.
    let bank = cut.structures.iter().find(|row| row.name == "PRG bank 1");
    assert_eq!(bank.unwrap().target, None);
}

#[test]
fn switched_banks_need_an_explicit_selection() {
    let ux = image(images::uxrom(3)).cartridge;
    assert_eq!(ux.profile, MapperProfile::Uxrom);
    assert_eq!(ux.switchable(), Some(Domain::Prg));
    assert_eq!(ux.selectable(Domain::Prg), 3);
    let lower = ux.cpu(UNSELECTED, 0x8000);
    assert_eq!(lower.status, MappingStatus::Unresolved);
    assert_eq!(ux.cpu(UNSELECTED, 0xC000).bank, Some(2));
    assert_eq!(ux.cpu(UNSELECTED, 0xFFFC).file, Some(0xc00c));
    let lower = ux.cpu(prg(1), 0x8000);
    assert_eq!(lower.bank, Some(1));
    assert_eq!(lower.status, MappingStatus::Selected);
    assert_eq!(lower.file, Some(0x4010));
    let vectors = ux.vectors(UNSELECTED).map(Option::unwrap);
    assert_eq!(vectors[0].address, 0x8000);
    assert_eq!(vectors[0].target.status, MappingStatus::Unresolved);
    assert_eq!(vectors[1].address, 0xC000);
    assert_eq!(vectors[1].target.status, MappingStatus::Fixed);
    assert_eq!(ux.vectors(prg(1))[0].unwrap().target.file, Some(0x4010));

    let cn = image(images::cnrom(2)).cartridge;
    assert_eq!(cn.profile, MapperProfile::Cnrom);
    assert_eq!(cn.switchable(), Some(Domain::Chr));
    assert_eq!(cn.ppu(UNSELECTED, 0).status, MappingStatus::Unresolved);
    assert_eq!(cn.ppu(chr(1), 0).file, Some(0xa010));
    assert_eq!(cn.ppu(chr(1), 0).status, MappingStatus::Selected);
    assert_eq!(cn.cpu(chr(1), 0xC000).status, MappingStatus::Fixed);
    assert!(cn.bank_range(Domain::Chr, 2).is_none());
    assert_eq!(image(images::cnrom(1)).cartridge.switchable(), None);
    assert_eq!(
        image(images::cnrom(5)).cartridge.profile,
        MapperProfile::Unqualified
    );
}

fn header(edit: impl FnOnce(&mut [u8]), extra: usize) -> Vec<u8> {
    let mut bytes = vec![0; HEADER + extra];
    bytes[..4].copy_from_slice(b"NES\x1a");
    edit(&mut bytes);
    bytes
}

#[test]
fn sizes_chr_ram_and_unqualified_legacy_padding_are_honest() {
    let exponent = header(
        |bytes| {
            bytes[4] = (14 << 2) | 1; // 2^14 * 3 = 48 KiB
            bytes[7] = 8;
            bytes[9] = 0x0F;
        },
        3 * PRG_BANK,
    );
    let nes = image(exponent).cartridge;
    assert_eq!(nes.prg.declared, (3 * PRG_BANK) as u64);
    assert_eq!(nes.profile, MapperProfile::Unqualified);

    let extended = header(
        |bytes| {
            bytes[4] = 2;
            bytes[7] = 8;
            bytes[9] = 1;
        },
        0,
    );
    let extended = image(extended);
    let nes = &extended.cartridge;
    assert_eq!(nes.prg.declared, 258 * PRG_BANK as u64);
    assert_eq!(nes.prg.available, 0);
    assert_eq!(nes.ppu(UNSELECTED, 0).status, MappingStatus::Missing);
    assert!(extended.notes[0].contains("only the first 256 have individual records"));

    let chr_ram = header(
        |bytes| {
            bytes[4] = 1;
            bytes[7] = 8;
            bytes[11] = 7;
        },
        PRG_BANK,
    );
    let nes = image(chr_ram).cartridge;
    assert_eq!(nes.chr_ram, Some(8192));
    assert_eq!(nes.ppu(UNSELECTED, 0).status, MappingStatus::Ram);

    let mut dirty = images::homebrew();
    dirty[7] = 0;
    dirty[12] = b'D';
    let nes = image(dirty).cartridge;
    assert!(nes.legacy_padding);
    assert_eq!(nes.mapper, None);
    assert_eq!(nes.profile, MapperProfile::Unqualified);
    assert_eq!(
        nes.cpu(UNSELECTED, 0xC000).status,
        MappingStatus::Unqualified
    );

    let mut vs_system = images::homebrew();
    vs_system[7] |= 1;
    let nes = image(vs_system).cartridge;
    assert_eq!(nes.console_label(), "Vs. System (variant not mapped)");
    assert_eq!(nes.profile, MapperProfile::Unqualified);
}

#[test]
fn malformed_headers_are_errors_and_never_a_mapping() {
    let overflow = header(
        |bytes| {
            bytes[4] = (63 << 2) | 3;
            bytes[7] = 8;
            bytes[9] = 0x0F;
        },
        0,
    );
    for bytes in [b"NES".to_vec(), vec![0; 64], overflow] {
        assert!(Image::read(&mut Bytes(bytes.clone())).is_err());
        assert_eq!(map::reply(&mut Bytes(bytes), None), "");
    }
}

#[test]
fn every_header_byte_gives_a_result_without_a_panic() {
    let mut original = images::homebrew();
    original.truncate(HEADER + 40);
    for at in 4..HEADER {
        for value in 0..=u8::MAX {
            let mut bytes = original.clone();
            bytes[at] = value;
            let mut source = Bytes(bytes);
            if let Ok(image) = Image::read(&mut source) {
                assert!(image.structures.len() <= 2 * 256 + 8);
            }
            for bank in [None, Some(0), Some(u64::MAX)] {
                map::reply(&mut source, bank);
            }
        }
    }
}

#[test]
fn notes_name_unknown_layouts_and_partial_vectors() {
    let mut legacy = images::uxrom(3);
    legacy[7..16].copy_from_slice(b"DiskDude!");
    let legacy = image(legacy);
    assert!(legacy.notes.iter().any(|note| note.contains("DiskDude")));
    assert_eq!(legacy.cartridge.mapper, None);
    assert_eq!(legacy.cartridge.prg_ram, None);
    assert_eq!(legacy.cartridge.timing, None);

    let mut partial = images::homebrew();
    partial[10] |= 0x70;
    partial[15] = 0x80;
    partial.truncate(HEADER + 2 * PRG_BANK - 2);
    let partial = image(partial);
    for text in ["NVRAM", "Reserved", "truncated", "not fully backed"] {
        assert!(
            partial.notes.iter().any(|note| note.contains(text)),
            "{text}"
        );
    }
    let vectors = partial.cartridge.vectors(UNSELECTED);
    assert_eq!(vectors[1].unwrap().address, 0xc100);
    assert!(vectors[2].is_none());
}

#[test]
fn a_pixel_names_both_planes_and_changes_one_bit_in_each() {
    let mut source = Bytes(images::homebrew());
    let cart = Image::read(&mut source).unwrap().cartridge;
    let (offset, tile) = Tile::read(&mut source, &cart, 0, 0).unwrap();
    assert_eq!(offset, 0x8010);
    assert_eq!(tile.pixel(0, 0), Some(1));
    assert_eq!(tile.pixel(7, 0), Some(2));
    assert_eq!(tile.pixel(8, 0), None);
    for y in 0..8 {
        for x in 0..8 {
            let at = Tile::pixel_source(0x8010, x, y).unwrap();
            assert_eq!(at.low, 0x8010 + u64::from(y));
            assert_eq!(at.high, 0x8018 + u64::from(y));
            assert_eq!(at.mask, 1 << (7 - x));
        }
    }
    assert!(Tile::pixel_source(u64::MAX - 7, 0, 0).is_none());
    assert!(Tile::pixel_source(0, 8, 0).is_none());

    let edit = TileEdit::new(offset, tile, 0, 0, 3).unwrap();
    assert_eq!(edit.after.pixel(0, 0), Some(3));
    assert_eq!(edit.row(false), (0x8010, 0xF0, 0xF0));
    assert_eq!(edit.row(true), (0x8018, 0x0F, 0x8F));
    assert_eq!(edit.first_change(), 0x8018);
    let edit = TileEdit::new(offset, tile, 0, 1, 0).unwrap();
    assert_eq!(edit.row(false), (0x8011, 0xF0, 0x70));
    assert_eq!(edit.first_change(), 0x8011);
    assert!(TileEdit::new(offset, tile, 0, 8, 0).is_err());
    assert!(TileEdit::new(offset, tile, 0, 0, 4).is_err());
    assert!(Tile::read(&mut source, &cart, 0, 512).is_err());
    assert!(Tile::read(&mut source, &cart, 1, 0).is_err());
}

#[test]
fn header_edits_keep_the_other_bits_and_refuse_unsafe_values() {
    let cart = image(images::homebrew()).cartridge;
    let edit = HeaderEdit::new(&cart, Field::Mirroring, 0).unwrap();
    assert_eq!((edit.offset, edit.before, edit.after), (6, 1, 0));
    let edit = HeaderEdit::new(&cart, Field::Timing, 3).unwrap();
    assert_eq!((edit.offset, edit.before, edit.after), (12, 0, 3));
    assert!(HeaderEdit::new(&cart, Field::Timing, 4).is_err());
    assert!(HeaderEdit::new(&cart, Field::Battery, 1).is_err());
    let mut four_screen = images::homebrew();
    four_screen[6] |= 8;
    let cart = image(four_screen).cartridge;
    assert!(HeaderEdit::new(&cart, Field::Mirroring, 0).is_err());
    let cart = image(images::uxrom(3)).cartridge;
    assert_eq!(
        HeaderEdit::new(&cart, Field::Battery, 1).unwrap().after,
        0x22
    );
    assert!(HeaderEdit::new(&cart, Field::Timing, 1).is_err());
}

#[test]
fn a_profile_resolves_quadrants_pointers_and_text() {
    let mut source = Bytes(images::homebrew());
    let cart = Image::read(&mut source).unwrap().cartridge;
    let assets = homebrew_profile().resolve(&mut source, &cart).unwrap();
    assert_eq!(assets.len(), 5);
    let cells = assets[0].read(&mut source).unwrap();
    let palettes = [(0, 0), (2, 0), (0, 2), (2, 2)]
        .map(|(x, y)| NametableCell::read(&cells, x, y).unwrap().palette);
    assert_eq!(palettes, [0, 1, 2, 3]);
    assert_eq!(NametableCell::read(&cells, 0, 0).unwrap().tile, 1);
    assert_eq!(NametableCell::read(&cells, 0, 30), None);
    let colors = assets[1].read(&mut source).unwrap();
    assert_eq!(colors[..4], [0x0F, 1, 0x11, 0x21]);
    let pointers = assets[2].pointers(&mut source, &cart, UNSELECTED).unwrap();
    assert_eq!(pointers[0].file, Some(0x4510));
    assert_eq!(assets[3].read(&mut source).unwrap(), b"HELLO\0");
    assert_eq!(assets[4].read(&mut source).unwrap(), [3, 65, 2, 66, 1, 67]);
    assert_eq!(assets[4].decoded(&mut source).unwrap(), b"AAABBC");
}

#[test]
fn a_profile_for_other_bytes_is_refused_as_a_whole() {
    let original = images::homebrew();
    let mut source = Bytes(original.clone());
    let cart = Image::read(&mut source).unwrap().cartridge;
    let mut refused = |edit: &dyn Fn(&mut Profile)| {
        let mut profile = homebrew_profile();
        edit(&mut profile);
        assert!(profile.resolve(&mut source, &cart).is_err());
    };
    refused(&|profile| profile.resources[0].prg_bank = 3);
    refused(&|profile| profile.identity.marker_bytes[0] = b'X');
    refused(&|profile| profile.identity.marker_offset = 16380);
    refused(&|profile| profile.identity.mapper = 2);
    refused(&|profile| profile.resources[0].bank_offset = 16380);
    refused(&|profile| profile.resources[1].name = "nametable".into());
    refused(&|profile| profile.resources[1].name = "a\u{202e}b".into());
    refused(&|profile| profile.version = 2);
    for (encoded_length, decoded_length) in [(6, 1025), (5, 6), (6, 5), (6, 7), (0, 6)] {
        refused(&|profile| {
            profile.resources[4].kind = AssetKind::RlePairs {
                encoded_length,
                decoded_length,
            };
        });
    }
    source.0[0x4610] = 0;
    assert!(homebrew_profile().resolve(&mut source, &cart).is_err());
}

#[test]
fn a_background_uses_the_declared_table_attribute_and_universal_color() {
    let mut bytes = images::homebrew();
    bytes[0x4c1c..0x4c20].copy_from_slice(&[0x0a, 0x41, 0x12, 0x33]);
    bytes[0x9020] = 0x80; // tile 1 in the second pattern table
    let mut source = Bytes(bytes);
    let cart = Image::read(&mut source).unwrap().cartridge;
    let mut profile = homebrew_profile();
    profile.preview_rgb = (0..64).map(|i| [i, 63 - i, 0]).collect();
    profile.backgrounds.push(BackgroundSpec {
        nametable: "nametable".into(),
        palette: "palette".into(),
        chr_bank: 0,
        pattern_table: 1,
    });
    let assets = profile.resolve(&mut source, &cart).unwrap();
    let mut background = |name: &str| profile.background(&mut source, &cart, &assets, name);
    assert!(background("message").unwrap().is_none());
    let preview = background("nametable").unwrap().unwrap();
    assert_eq!(preview.pattern_source, 0x9010);
    assert_eq!(preview.palette_source, 0x4c10);
    let cells = assets[0].read(&mut source).unwrap();
    let cell = NametableCell::read(&cells, 2, 2).unwrap();
    assert_eq!(cell.palette, 3);
    assert_eq!(preview.tile(cell.tile).pixel(0, 0), Some(1));
    assert_eq!(preview.tile(cell.tile).pixel(1, 0), Some(0));
    assert_eq!(
        preview.swatches(cell),
        [[15, 48, 0], [1, 62, 0], [18, 45, 0], [51, 12, 0]]
    );
    for invalid in 0..5 {
        let mut bad = profile.clone();
        match invalid {
            0 => bad.preview_rgb.truncate(63),
            1 => bad.backgrounds[0].chr_bank = 1,
            2 => bad.backgrounds[0].pattern_table = 2,
            3 => bad.backgrounds[0].palette = "message".into(),
            _ => bad.backgrounds.push(bad.backgrounds[0].clone()),
        }
        assert!(bad.resolve(&mut source, &cart).is_err(), "case {invalid}");
    }
}

#[test]
fn a_profile_is_strict_and_reads_back_from_its_own_json() {
    let profile = homebrew_profile();
    assert_eq!(
        Profile::from_json(profile.json().as_bytes()).unwrap(),
        profile
    );
    let shipped = include_bytes!("../profiles/void-lancer.json");
    let shipped = Profile::from_json(shipped).unwrap();
    assert_eq!(
        Profile::from_json(shipped.json().as_bytes()).unwrap(),
        shipped
    );
    let text = std::str::from_utf8(PROFILE).unwrap();
    for (from, to) in [
        ("\"version\"", "\"extra\":1,\"version\""),
        ("\"identity\"", "\"identities\""),
        ("\"mapper\": 0", "\"mapper\": -1"),
        ("\"mapper\": 0", "\"mapper\": 65536"),
        ("\"type\":\"text\"", "\"type\":\"sound\""),
    ] {
        assert!(text.contains(from), "{from}");
        assert!(
            Profile::from_json(text.replacen(from, to, 1).as_bytes()).is_err(),
            "{to}"
        );
    }
    let large = vec![b' '; 64 * 1024 + 1];
    let error = Profile::from_json(&large).unwrap_err();
    assert!(error.contains("exceeds 64 KiB"), "{error}");
}

fn mapped(bytes: Vec<u8>, bank: Option<u64>) -> Vec<String> {
    let reply = map::reply(&mut Bytes(bytes), bank);
    reply.lines().map(ToOwned::to_owned).collect()
}

#[test]
fn the_map_shows_fixed_banks_mirrors_and_vectors() {
    assert_eq!(
        mapped(images::homebrew(), None),
        [
            "R 0 8191 - - rw",
            "R 8192 24575 - - rw",
            "R 24576 32767 - - rwx",
            "R 32768 49151 - 16 rx",
            "R 49152 65535 - 16400 rx",
            "E 49664 NMI",
            "E 49408 RESET entry",
            "E 49920 IRQ",
            "N 0 16 NES header",
            "N 32784 8192 CHR-ROM",
        ]
    );
    // One 16 KiB bank shows twice, and no RAM is declared here.
    let single = header(|bytes| bytes[4] = 1, PRG_BANK);
    assert_eq!(
        mapped(single.clone(), None)[2..],
        [
            "R 32768 49151 - 16 rx",
            "M 49152 65535 32768",
            "E 0 NMI",
            "E 0 RESET entry",
            "E 0 IRQ",
            "N 0 16 NES header",
        ]
    );
    // Missing bytes stay in the map without a file range, in both windows.
    let cut = single[..HEADER + 100].to_vec();
    assert_eq!(
        mapped(cut, None)[2..6],
        [
            "R 32768 32867 - 16 rx",
            "R 32868 49151 - - rx",
            "M 49152 49251 32768",
            "M 49252 65535 32868",
        ]
    );
}

#[test]
fn the_map_has_one_slot_for_the_bank_that_the_board_switches() {
    let unselected = mapped(images::uxrom(3), None);
    assert_eq!(
        unselected[2..8],
        [
            "R 32768 49151 - - rx",
            "R 49152 65535 - 32784 rx",
            "S 0 PRG-ROM 3",
            "B 0 0 16 16384 PRG bank 0",
            "B 0 1 16400 16384 PRG bank 1",
            "B 0 2 32784 16384 PRG bank 2",
        ]
    );
    let selected = mapped(images::uxrom(3), Some(1));
    assert_eq!(selected[2], "R 32768 49151 0 16400 rx");
    assert_eq!(selected[3..], unselected[3..]);
    // The pattern tables are not in the address space of the CPU.
    let chr = mapped(images::cnrom(2), Some(1));
    assert_eq!(
        chr[2..7],
        [
            "R 32768 49151 - 16 rx",
            "R 49152 65535 - 16400 rx",
            "S 0 CHR-ROM 2",
            "B 0 0 32784 8192 CHR bank 0",
            "B 0 1 40976 8192 CHR bank 1",
        ]
    );
    // Only banks with bytes can be chosen, the last one with those it has.
    let mut cut = images::uxrom(4);
    cut.truncate(HEADER + PRG_BANK + 9);
    let cut = mapped(cut, Some(1));
    assert_eq!(
        cut[2..8],
        [
            "R 32768 32776 0 16400 rx",
            "R 32777 49151 - - rx",
            "R 49152 65535 - - rx",
            "S 0 PRG-ROM 2",
            "B 0 0 16 16384 PRG bank 0",
            "B 0 1 16400 9 PRG bank 1",
        ]
    );
}

#[test]
fn an_unqualified_board_maps_no_program_bytes() {
    let rows = mapped(images::cnrom(5), Some(0));
    assert_eq!(
        rows,
        [
            "R 0 8191 - - rw",
            "R 8192 24575 - - rw",
            "N 0 16 NES header",
            &format!(
                "N {} {} CHR-ROM",
                HEADER as u64 + 2 * PRG_BANK_LEN,
                5 * CHR_BANK_LEN
            ),
        ]
    );
}
