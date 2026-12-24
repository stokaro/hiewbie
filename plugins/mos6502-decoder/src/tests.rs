extern crate std;

use std::string::{String, ToString};
use std::vec::Vec;
use std::{format, vec};

use hiewbie_decoder_guest::Status;

use super::*;

const CHIPS: [Chip; 7] = [
    Chip::Nmos,
    Chip::NmosUndocumented,
    Chip::Ricoh,
    Chip::RicohUndocumented,
    Chip::Cmos,
    Chip::Rockwell,
    Chip::Wdc,
];

fn one(chip: Chip, bytes: &[u8], address: u64) -> Instruction {
    let mut out = Instruction::new();
    let code = Code {
        bytes,
        before: &[],
        previous: None,
        address,
        profile: None,
        big_endian: false,
    };
    decode(chip, &code, &mut out);
    out
}

fn text(chip: Chip, bytes: &[u8], address: u64) -> String {
    one(chip, bytes, address).text().to_string()
}

fn known(chip: Chip) -> Vec<u8> {
    (0..=255)
        .filter(|&opcode| one(chip, &[opcode, 0x12, 5], 0).status() == Status::Ok)
        .collect()
}

#[test]
fn each_chip_has_the_opcodes_of_its_manual() {
    // Transcribed from the opcode matrix of the MCS6500 Programming Manual.
    let documented = "00 01 05 06 08 09 0A 0D 0E 10 11 15 16 18 19 1D 1E \
         20 21 24 25 26 28 29 2A 2C 2D 2E 30 31 35 36 38 39 3D 3E \
         40 41 45 46 48 49 4A 4C 4D 4E 50 51 55 56 58 59 5D 5E \
         60 61 65 66 68 69 6A 6C 6D 6E 70 71 75 76 78 79 7D 7E \
         81 84 85 86 88 8A 8C 8D 8E 90 91 94 95 96 98 99 9A 9D \
         A0 A1 A2 A4 A5 A6 A8 A9 AA AC AD AE B0 B1 B4 B5 B6 B8 B9 BA BC BD BE \
         C0 C1 C4 C5 C6 C8 C9 CA CC CD CE D0 D1 D5 D6 D8 D9 DD DE \
         E0 E1 E4 E5 E6 E8 E9 EA EC ED EE F0 F1 F5 F6 F8 F9 FD FE";
    let documented: Vec<u8> = documented
        .split_ascii_whitespace()
        .map(|code| u8::from_str_radix(code, 16).unwrap())
        .collect();
    assert_eq!(documented.len(), 151);
    let counts = [
        (Chip::Nmos, 151),
        (Chip::Ricoh, 151),
        // All but the seven unstable opcodes.
        (Chip::NmosUndocumented, 249),
        (Chip::RicohUndocumented, 249),
        (Chip::Cmos, 178),
        (Chip::Rockwell, 210),
        (Chip::Wdc, 212),
    ];
    for (chip, count) in counts {
        let known = known(chip);
        assert_eq!(known.len(), count, "{chip:?}");
        assert!(documented.iter().all(|opcode| known.contains(opcode)));
    }
    assert_eq!(known(Chip::Nmos), documented);
}

#[test]
fn an_opcode_depends_on_the_chip() {
    for (bytes, chip, expected) in [
        (&[0x80, 2][..], Chip::Cmos, "BRA $0804"),
        (
            &[0x80, 2],
            Chip::NmosUndocumented,
            "NOP #$02 ; undocumented",
        ),
        (&[0x80, 2], Chip::Nmos, "undocumented"),
        (&[0x0f, 0x12, 5], Chip::Rockwell, "BBR0 $12,$0808"),
        (&[0x0f, 0x12, 5], Chip::Wdc, "BBR0 $12,$0808"),
        (&[0x0f, 0x12, 5], Chip::Cmos, "reserved NOP"),
        (
            &[0x0f, 0x12, 5],
            Chip::RicohUndocumented,
            "SLO $0512 ; ASL+ORA",
        ),
        (&[0xf7, 0x12], Chip::Rockwell, "SMB7 $12"),
        (&[0xcb], Chip::Wdc, "WAI"),
        (&[0xcb], Chip::Rockwell, "reserved NOP"),
        (&[0xf8], Chip::Nmos, "SED"),
        (&[0xf8], Chip::NmosUndocumented, "SED"),
        (&[0xf8], Chip::Ricoh, "SED"),
        (
            &[0xf8],
            Chip::RicohUndocumented,
            "SED ; ADC/SBC stay binary",
        ),
        (&[0x9b, 0, 0], Chip::NmosUndocumented, "unstable opcode"),
    ] {
        assert_eq!(text(chip, bytes, 0x800), expected, "{chip:?} {bytes:x?}");
    }
}

#[test]
fn only_a_known_destination_is_a_target() {
    for (chip, bytes, address, targets) in [
        (
            Chip::Nmos,
            &[0x20, 6, 8][..],
            0x800,
            vec![(Kind::Call, 0x806)],
        ),
        (Chip::Nmos, &[0x4c, 6, 8], 0x800, vec![(Kind::Jump, 0x806)]),
        (
            Chip::Nmos,
            &[0xd0, 0xfe],
            0x806,
            vec![(Kind::Branch, 0x806)],
        ),
        // The program counter wraps at 64 KiB.
        (Chip::Nmos, &[0x10, 2], 0xfffe, vec![(Kind::Branch, 2)]),
        (Chip::Nmos, &[0x10, 0x80], 0, vec![(Kind::Branch, 0xff82)]),
        // The word with the destination can be in the file.
        (
            Chip::Nmos,
            &[0x6c, 6, 8],
            0x800,
            vec![(Kind::Vector, 0x806)],
        ),
        (Chip::Cmos, &[0x7c, 6, 8], 0x800, vec![]),
        // A byte at a known address, and one that depends on X.
        (Chip::Nmos, &[0xad, 6, 8], 0x800, vec![(Kind::Read, 0x806)]),
        (Chip::Nmos, &[0x8d, 6, 8], 0x800, vec![(Kind::Write, 0x806)]),
        (Chip::Nmos, &[0xee, 6, 8], 0x800, vec![(Kind::Write, 0x806)]),
        (Chip::Nmos, &[0xbd, 6, 8], 0x800, vec![]),
        (Chip::NmosUndocumented, &[0x0c, 6, 8], 0x800, vec![]),
        (Chip::Nmos, &[0xa5, 6], 0x800, vec![]),
        (
            Chip::Rockwell,
            &[0xff, 0x12, 0xfd],
            0x800,
            vec![(Kind::Branch, 0x800)],
        ),
    ] {
        let row = one(chip, bytes, address);
        assert_eq!(row.targets(), targets, "{bytes:x?}");
    }
}

#[test]
fn a_reserved_opcode_has_the_length_that_the_chip_skips() {
    let long = |chip| -> Vec<(u8, usize)> {
        (0..=255)
            .map(|opcode| (opcode, one(chip, &[opcode, 0, 0], 0)))
            .filter(|(_, row)| row.status() == Status::Undefined && row.length() > 1)
            .map(|(opcode, row)| (opcode, row.length()))
            .collect()
    };
    let expected = [
        (0x02, 2),
        (0x22, 2),
        (0x42, 2),
        (0x44, 2),
        (0x54, 2),
        (0x5c, 3),
        (0x62, 2),
        (0x82, 2),
        (0xc2, 2),
        (0xd4, 2),
        (0xdc, 3),
        (0xe2, 2),
        (0xf4, 2),
        (0xfc, 3),
    ];
    for chip in [Chip::Cmos, Chip::Rockwell, Chip::Wdc] {
        assert_eq!(long(chip), expected, "{chip:?}");
    }
    assert_eq!(long(Chip::Nmos), []);
    assert_eq!(long(Chip::NmosUndocumented), []);
}

#[test]
fn a_cut_instruction_takes_the_bytes_that_are_left() {
    for chip in CHIPS {
        for opcode in 0..=255 {
            let whole = one(chip, &[opcode, 1, 2, 3], 0).length();
            assert!((1..=LONGEST).contains(&whole));
            for length in 1..whole {
                let row = one(chip, &[opcode, 1, 2][..length], 0);
                let place = format!("{chip:?} {opcode:x}");
                assert_eq!(row.status(), Status::Truncated, "{place}");
                assert_eq!((row.length(), row.text()), (length, ""), "{place}");
            }
        }
    }
}
