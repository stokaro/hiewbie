// The same generated ARM/Thumb branch checks run in native and WASM replay.
use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{BranchTarget, DecodeMode, DecodeStatus};
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ReferenceListProgress, ViewMode,
};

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
            let status = if class.starts_with("invalid-") {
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
    cases + check_static_bx()
}

fn check_static_bx() -> usize {
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        let thumb = |word: u16| match endian {
            Endian::Little => word.to_le_bytes(),
            Endian::Big => word.to_be_bytes(),
        };
        let arm = |word: u32| match endian {
            Endian::Little => word.to_le_bytes(),
            Endian::Big => word.to_be_bytes(),
        };
        // MOVS, IT EQ, BX PC, NOP, then an ARM instruction at offset 8.
        let mut stream = Vec::new();
        for word in [0x2001, 0xbf08, 0x4778, 0xbf00] {
            stream.extend_from_slice(&thumb(word));
        }
        stream.extend_from_slice(&arm(0xe1a0_0000));
        let target = BranchTarget {
            address: VirtualAddress::new(8),
            mode: DecodeMode::Arm,
        };
        let mut editor = code_editor(stream.clone(), DecodeMode::Thumb, endian);
        let rows = editor.code_rows(4).unwrap();
        assert_eq!(rows[2].instruction.text, "bxeq pc");
        assert_eq!(rows[2].branch_target(), Some(target));
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(8));
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));

        let mut changed = code_editor(stream.clone(), DecodeMode::Thumb, endian);
        changed.code_rows(4).unwrap();
        changed.dispatch(Command::FollowBranch(1)).unwrap();
        let other_order = match endian {
            Endian::Little => Endian::Big,
            Endian::Big => Endian::Little,
        };
        changed
            .dispatch(Command::SetEndian(Some(other_order)))
            .unwrap();
        assert!(changed.dispatch(Command::ReturnBranch).is_err());
        assert_eq!(
            changed.dispatch(Command::ReturnNavigation).unwrap(),
            hiewbie_core::Effect::None
        );
        assert_eq!(changed.cursor(), FileOffset::new(8));
        assert_eq!(changed.decode_context().endian, other_order);

        // The aligned scanner also finds the statically resolved target.
        editor.dispatch(Command::Goto(FileOffset::new(8))).unwrap();
        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: Some(false),
            })
            .unwrap();
        let progress = (0..stream.len())
            .map(|_| editor.step_reference_list(64).unwrap())
            .find(|progress| *progress != ReferenceListProgress::Scanning);
        assert_eq!(progress, Some(ReferenceListProgress::Complete));
        let page = editor.reference_list().unwrap();
        assert_eq!(page.hits().len(), 1);
        assert_eq!(page.hits()[0].source.offset, FileOffset::new(4));
        assert_eq!(page.hits()[0].bytes(), thumb(0x4778));

        // The same valid branch must fail before navigation when the ARM
        // word is truncated. A nonfinal IT slot also cannot be followed.
        let mut truncated = stream.clone();
        truncated.pop();
        let mut editor = code_editor(truncated, DecodeMode::Thumb, endian);
        editor.code_rows(4).unwrap();
        assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert!(editor.dispatch(Command::ReturnBranch).is_err());
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));

        stream[2..4].copy_from_slice(&thumb(0xbf04));
        let mut editor = code_editor(stream, DecodeMode::Thumb, endian);
        let rows = editor.code_rows(4).unwrap();
        assert_eq!(rows[2].instruction.status, DecodeStatus::InvalidEncoding);
        assert!(rows[2].branch_target().is_none());

        // Rejected fixed bits and the M-profile form preserve the following row.
        for (word, status) in [
            (0x4719, DecodeStatus::InvalidEncoding),
            (0x471c, DecodeStatus::Unsupported),
        ] {
            let bytes = [thumb(word), thumb(0x2001)].concat();
            let mut editor = code_editor(bytes, DecodeMode::Thumb, endian);
            let rows = editor.code_rows(2).unwrap();
            assert_eq!(rows[0].instruction.status, status);
            assert_eq!(rows[1].offset.get(), 2);
            assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
            assert_eq!(editor.cursor(), FileOffset::new(0));
            assert!(editor.dispatch(Command::ReturnBranch).is_err());
        }

        // A32 reads PC with +8, and Thumb BX PC at 2 mod 4 is unpredictable.
        let bytes = [arm(0xe12f_ff1f), arm(0xe1a0_0000), arm(0xe1a0_0000)].concat();
        let mut editor = code_editor(bytes, DecodeMode::Arm, endian);
        let rows = editor.code_rows(1).unwrap();
        assert_eq!(rows[0].branch_target(), Some(target));
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(8));

        let bytes = [thumb(0xbf00), thumb(0x4778), thumb(0x2001)].concat();
        let mut editor = code_editor(bytes, DecodeMode::Thumb, endian);
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[1].instruction.status, DecodeStatus::InvalidEncoding);
        assert!(rows[1].branch_target().is_none());
        assert_eq!(rows[2].offset.get(), 4);
        cases += 9;
    }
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
