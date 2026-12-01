// The same generated ARM/Thumb branch checks run in native and WASM replay.
use hiewbie_core::formats::Endian;
use hiewbie_core::instructions::{DecodeMode, DecodeStatus};
use hiewbie_core::{Command, Document, Editor, FileOffset, MemorySource, ViewMode};

pub fn check() -> usize {
    let mut cases = 0;
    let mut differences = Vec::new();
    for row in include_str!("arm-pc-write.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let [mode, class, encoding, source]: [&str; 4] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let mode = mode.parse::<DecodeMode>().unwrap();
        let input: Vec<u8> = encoding
            .as_bytes()
            .chunks_exact(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();

        for endian in [Endian::Little, Endian::Big] {
            let storage = |bytes: &mut [u8]| {
                if endian == Endian::Big {
                    let unit = if mode == DecodeMode::Thumb { 2 } else { 4 };
                    for part in bytes.chunks_exact_mut(unit) {
                        part.reverse();
                    }
                }
            };
            let mut bytes = input.clone();
            storage(&mut bytes);
            let mut editor = code_editor(bytes.clone(), mode, endian);
            let row = &editor.code_rows(1).unwrap()[0];
            assert_eq!(row.instruction.bytes(), bytes, "{source} at {endian:?}");
            let status = if class == "invalid-table" {
                DecodeStatus::InvalidEncoding
            } else {
                DecodeStatus::Decoded
            };
            assert_eq!(
                row.instruction.status, status,
                "{source}: {}",
                row.instruction.text
            );
            assert!(row.branch_target().is_none(), "{source}");
            assert!(row.branch_number.is_none(), "{source}");
            assert!(row.operand.is_none(), "{source}");
            let reason = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
            if reason.to_string().contains("runtime register state") != (class == "branch") {
                differences.push(format!("{source} {endian:?}: {reason}"));
            }
            assert_eq!(editor.cursor(), FileOffset::new(0));
            assert_eq!(editor.mode(), ViewMode::Code);
            assert!(editor.dispatch(Command::ReturnBranch).is_err());
            assert!(!editor.document().is_dirty());
            cases += 1;

            if mode != DecodeMode::Thumb || !matches!(class, "branch" | "outside-it") {
                continue;
            }
            for (mask, final_slot) in [(0x04, false), (0x08, true)] {
                let mut stream = vec![mask, 0xbf];
                stream.extend_from_slice(&input);
                stream.extend_from_slice(&[0x01, 0x37]); // adds r7, #1
                storage(&mut stream);
                let mut editor = code_editor(stream, mode, endian);
                let rows = editor.code_rows(3).unwrap();
                let row = &rows[1];
                assert_eq!(row.instruction.bytes(), bytes, "{source} at {endian:?}");
                assert!(row.branch_target().is_none(), "{source}");
                assert_eq!(rows[2].offset.get() as usize, input.len() + 2, "{source}");
                let expected_status = if final_slot && class == "branch" {
                    DecodeStatus::Decoded
                } else {
                    DecodeStatus::InvalidEncoding
                };
                let expected_unknown = expected_status == DecodeStatus::InvalidEncoding;
                if row.instruction.status != expected_status
                    || rows[2].thumb_it_unknown != expected_unknown
                {
                    differences.push(format!(
                        "{source} {endian:?}, final={final_slot}: {} (following IT unknown={})",
                        row.instruction.text, rows[2].thumb_it_unknown,
                    ));
                }
                if row.instruction.status == DecodeStatus::InvalidEncoding {
                    let reason = if class == "outside-it" {
                        "not permitted in a Thumb IT block"
                    } else {
                        "before the final instruction"
                    };
                    assert!(
                        row.instruction.text.contains(reason),
                        "{source}: {}",
                        row.instruction.text
                    );
                    assert!(row.branch_number.is_none(), "{source}");
                }
                cases += 1;
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
    cases
}

fn code_editor(bytes: Vec<u8>, mode: DecodeMode, endian: Endian) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
    editor.dispatch(Command::SetEndian(Some(endian))).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}
