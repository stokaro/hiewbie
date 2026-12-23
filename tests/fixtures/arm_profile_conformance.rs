//! Shared native and WASM checks for the AArch32 architecture versions.

use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{AddressOperand, ArmRevision, DecodeMode, DecodeStatus};
use hiewbie_core::{CodeRow, Command, Document, Editor, MemorySource, ViewMode};

const NOTE: &str = " ; UNPREDICTABLE";

/// Every instruction of the profile table in every version and byte order.
pub fn check_versions() -> usize {
    let mut cases = 0;
    for row in include_str!("arm-profiles.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = row.split('\t').collect();
        let [mode, input, _, unrestricted, versions @ ..] = fields.as_slice() else {
            panic!("malformed fixture row: {row}");
        };
        assert_eq!(versions.len(), ArmRevision::ALL.len(), "{row}");
        let mode = mode.parse::<DecodeMode>().unwrap();
        let bytes = parse(input);
        let mut previous = "";
        let versions = ArmRevision::ALL.into_iter().zip(versions).map(|cell| {
            if *cell.1 != "=" {
                previous = cell.1;
            }
            (Some(cell.0), previous)
        });
        for (revision, expected) in std::iter::once((None, *unrestricted)).chain(versions) {
            for endian in [Endian::Little, Endian::Big] {
                let stored = storage(&bytes, mode, endian);
                let row_text = format!("{row}, {endian:?} {revision:?}");
                check_cell(&stored, mode, endian, revision, expected, &row_text);
                cases += 1;
            }
        }
    }
    cases
}

fn check_cell(
    stored: &[u8],
    mode: DecodeMode,
    endian: Endian,
    revision: Option<ArmRevision>,
    expected: &str,
    context: &str,
) {
    let row = decode(stored, mode, endian, revision);
    let (expected, span) = match expected.strip_suffix("/2") {
        Some(expected) => (expected, 2),
        None => (expected, stored.len()),
    };
    let instruction = &row.instruction;
    assert_eq!(instruction.bytes(), &stored[..span], "{context}");
    match expected {
        "-" => {
            assert_eq!(instruction.status, DecodeStatus::Unsupported, "{context}");
            assert!(row.branch_target().is_none(), "{context}");
        }
        "!" => {
            assert!(
                matches!(
                    instruction.status,
                    DecodeStatus::InvalidEncoding | DecodeStatus::Unknown
                ),
                "{context}: {}",
                instruction.text
            );
            assert!(row.branch_target().is_none(), "{context}");
        }
        _ => {
            assert_eq!(instruction.status, DecodeStatus::Decoded, "{context}");
            let text = expected.strip_suffix(NOTE).unwrap_or(expected);
            assert_eq!(instruction.text, text, "{context}");
            let comment = instruction.cpu_note.map(|note| note.comment);
            let marked = expected.ends_with(NOTE).then_some("UNPREDICTABLE");
            assert_eq!(comment, marked, "{context}");
        }
    }
}

/// Generated floating-point, SIMD and system words. A version without the
/// instruction refuses it or reads the older coprocessor or MSR space.
pub fn check_floating_point_and_system() -> usize {
    let mut cases = 0;
    for row in include_str!("arm-vfp-and-system.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = row.split('\t').collect();
        let [word, first, thumb, _, text] = fields.as_slice() else {
            panic!("malformed fixture row: {row}");
        };
        let word = u32::from_str_radix(word, 16).unwrap();
        let first = first.parse::<ArmRevision>().unwrap();
        let halfwords = word.rotate_left(16).to_le_bytes();
        cases += check_word(&word.to_le_bytes(), DecodeMode::Arm, first, text, row);
        if *thumb == "yes" {
            cases += check_word(&halfwords, DecodeMode::Thumb, first, text, row);
        }
    }
    cases
}

fn check_word(
    bytes: &[u8; 4],
    mode: DecodeMode,
    first: ArmRevision,
    text: &str,
    context: &str,
) -> usize {
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        let stored = storage(bytes, mode, endian);
        for revision in std::iter::once(None).chain(ArmRevision::ALL.map(Some)) {
            let instruction = decode(&stored, mode, endian, revision).instruction;
            let context = format!("{context}, {mode:?} {endian:?} {revision:?}");
            let classic = mode == DecodeMode::Thumb
                && revision.is_some_and(|version| !version.includes(ArmRevision::V6T2));
            if revision.is_none_or(|version| version.includes(first)) && !classic {
                assert_eq!(instruction.status, DecodeStatus::Decoded, "{context}");
                assert_eq!(instruction.text, text, "{context}");
                assert_eq!(instruction.bytes(), stored, "{context}");
                assert!(instruction.cpu_note.is_none(), "{context}");
            } else if classic {
                assert_ne!(instruction.status, DecodeStatus::Decoded, "{context}");
                assert_eq!(instruction.bytes(), &stored[..2], "{context}");
            } else {
                assert_ne!(instruction.text, text, "{context}");
                assert_eq!(instruction.bytes(), stored, "{context}");
                if instruction.status == DecodeStatus::Decoded {
                    assert!(
                        [
                            "cdp", "ldc", "stc", "mcr", "mrc", "mrrc", "msr", "nop", "hint"
                        ]
                        .iter()
                        .any(|name| instruction.text.starts_with(name)),
                        "{context}: {}",
                        instruction.text
                    );
                }
            }
            cases += 1;
        }
        for length in 1..stored.len() {
            let instruction = decode(&stored[..length], mode, endian, None).instruction;
            assert_eq!(instruction.status, DecodeStatus::Truncated, "{context}");
            assert_eq!(instruction.bytes(), &stored[..length], "{context}");
            cases += 1;
        }
    }
    cases
}

/// ITE EQ with the same instruction in both slots, then `movs r0, #1`.
pub fn check_thumb_it_blocks() -> usize {
    let refused = "not permitted in a Thumb IT block";
    let v7 = ArmRevision::V7;
    let v8 = ArmRevision::V8;
    let mut cases = 0;
    for (code, revision, then, otherwise) in [
        // vadd.f32 s0, s1, s2; vldr s0, [pc, #8]; vpush {d8, d9}.
        (
            "30EE810A",
            v7,
            "vaddeq.f32 s0, s1, s2",
            "vaddne.f32 s0, s1, s2",
        ),
        (
            "9FED020A",
            v7,
            "vldreq s0, [pc, 0x8]",
            "vldrne s0, [pc, 0x8]",
        ),
        ("2DED048B", v7, "vpusheq {d8-d9}", "vpushne {d8-d9}"),
        // vmrs apsr_nzcv, fpscr; sdiv r0, r1, r2; dmb sy.
        (
            "F1EE10FA",
            v7,
            "vmrseq apsr_nzcv, fpscr",
            "vmrsne apsr_nzcv, fpscr",
        ),
        ("91FBF2F0", v7, "sdiveq.w r0, r1, r2", "sdivne.w r0, r1, r2"),
        ("BFF35F8F", v7, "dmbeq.w sy", "dmbne.w sy"),
        // vrintz.f32 s0, s1 has a condition; vrinta.f32 s0, s1 has none.
        ("B6EEE00A", v8, "vrintzeq.f32 s0, s1", "vrintzne.f32 s0, s1"),
        ("B8FE600A", v8, refused, refused),
        // vseleq.f32, vmaxnm.f32, vadd.f16, vldr.16, vsdot.s8, vcmla.f32.
        ("00FE810A", v8, refused, refused),
        ("80FE810A", v8, refused, refused),
        ("30EE8109", v8, refused, refused),
        ("91ED0009", v8, refused, refused),
        ("22FC440D", v8, refused, refused),
        ("B2FC4408", v8, refused, refused),
        // sb; setpan #1; hlt #1 stays unconditional.
        ("BFF3708F", v8, refused, refused),
        ("18B6", v8, refused, refused),
        ("81BA", v8, "hlt 0x1", "hlt 0x1"),
    ] {
        let code = parse(code);
        let bytes = [&[0x0c, 0xbf][..], &code, &code, &[0x01, 0x20]].concat();
        for endian in [Endian::Little, Endian::Big] {
            let stored = storage(&bytes, DecodeMode::Thumb, endian);
            let mut editor = code_editor(&stored, DecodeMode::Thumb, endian, Some(revision));
            let rows = editor.code_rows(4).unwrap();
            assert_eq!(rows.len(), 4);
            if then == refused {
                // A refused instruction also ends the IT state of the listing.
                let instruction = &rows[1].instruction;
                assert_eq!(instruction.status, DecodeStatus::InvalidEncoding);
                assert!(instruction.text.contains(refused), "{}", instruction.text);
                assert_eq!(
                    instruction.bytes(),
                    storage(&code, DecodeMode::Thumb, endian)
                );
                cases += 1;
                continue;
            }
            for (row, expected) in rows[1..].iter().zip([then, otherwise, "movs r0, 0x1"]) {
                assert_eq!(row.instruction.status, DecodeStatus::Decoded);
                assert_eq!(row.instruction.text, expected);
                assert!(!row.thumb_it_unknown);
                cases += 1;
            }
        }
    }
    cases
}

/// A VLDR literal names the slot that it reads, as an integer load does.
pub fn check_literal_loads() -> usize {
    let mut cases = 0;
    for (mode, code, text, slot) in [
        (DecodeMode::Arm, "010A9FED", "vldr s0, [pc, 0x4]", 12),
        (DecodeMode::Arm, "001B9FED", "vldr d1, [pc]", 8),
        (DecodeMode::Thumb, "9FED010A", "vldr s0, [pc, 0x4]", 8),
        (DecodeMode::Thumb, "9FED020B", "vldr d0, [pc, 0x8]", 12),
    ] {
        for endian in [Endian::Little, Endian::Big] {
            let mut stored = storage(&parse(code), mode, endian);
            stored.resize(24, 0);
            let row = decode(&stored, mode, endian, Some(ArmRevision::V7));
            assert_eq!(row.instruction.text, text, "{mode:?} {endian:?}");
            assert_eq!(
                row.operand,
                Some(AddressOperand::Memory(VirtualAddress::new(slot))),
                "{text}"
            );
            cases += 1;
        }
    }
    cases
}

fn decode(
    stored: &[u8],
    mode: DecodeMode,
    endian: Endian,
    revision: Option<ArmRevision>,
) -> CodeRow {
    let mut editor = code_editor(stored, mode, endian, revision);
    editor.code_rows(1).unwrap().remove(0)
}

fn code_editor(
    stored: &[u8],
    mode: DecodeMode,
    endian: Endian,
    revision: Option<ArmRevision>,
) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(stored.to_vec())), false);
    for command in [
        Command::SetRaw(true),
        Command::SetDecodeMode(Some(mode)),
        Command::SetEndian(Some(endian)),
        Command::SetArmRevision(revision),
        Command::SetMode(ViewMode::Code),
    ] {
        editor.dispatch(command).unwrap();
    }
    editor
}

fn parse(digits: &str) -> Vec<u8> {
    (0..digits.len())
        .step_by(2)
        .map(|column| u8::from_str_radix(&digits[column..column + 2], 16).unwrap())
        .collect()
}

fn storage(bytes: &[u8], mode: DecodeMode, endian: Endian) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    if endian == Endian::Big {
        for unit in bytes.chunks_exact_mut(mode.alignment()) {
            unit.reverse();
        }
    }
    bytes
}
