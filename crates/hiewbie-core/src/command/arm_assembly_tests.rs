use crate::assembly::AssemblyError;
use crate::formats::{Endian, FileRange, VirtualAddress};
use crate::instructions::{ArmRevision, DecodeMode};
use crate::{
    AssemblyPadding, AssemblySpan, Command, CommandScript, Document, Editor, Error, FileOffset,
    InstructionSearchPart, InstructionSearchStep, MemorySource, SearchProgress, SearchRepeat,
    ViewMode,
};

fn viewer(
    bytes: &[u8],
    mode: DecodeMode,
    endian: Endian,
    revision: Option<ArmRevision>,
) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false);
    for command in [
        Command::SetRaw(true),
        Command::SetRawBase(VirtualAddress::new(0x1000)),
        Command::SetDecodeMode(Some(mode)),
        Command::SetEndian(Some(endian)),
        Command::SetArmRevision(revision),
        Command::SetMode(ViewMode::Code),
    ] {
        editor.dispatch(command).unwrap();
    }
    editor
}

fn editor(
    bytes: &[u8],
    mode: DecodeMode,
    endian: Endian,
    revision: Option<ArmRevision>,
) -> Editor<MemorySource> {
    let mut editor = viewer(bytes, mode, endian, revision);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
}

fn little(bytes: &[u8], mode: DecodeMode) -> Editor<MemorySource> {
    editor(bytes, mode, Endian::Little, None)
}

fn logical(editor: &mut Editor<MemorySource>) -> Vec<u8> {
    let mut bytes = vec![0; editor.document().len() as usize];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    bytes
}

fn apply(editor: &mut Editor<MemorySource>, source: &str, span: AssemblySpan, pad: bool) {
    let padding = if pad {
        AssemblyPadding::Nop
    } else {
        AssemblyPadding::Preserve
    };
    let patch = editor
        .preview_assembly_patch(source, 0, span, padding)
        .unwrap();
    editor.apply_assembly_patch(&patch).unwrap();
}

fn refusal(editor: &mut Editor<MemorySource>, source: &str, span: AssemblySpan) -> String {
    editor
        .preview_assembly_patch(source, 0, span, AssemblyPadding::Nop)
        .unwrap_err()
        .to_string()
}

#[test]
fn a_patch_writes_one_instruction_and_has_one_undo_step() {
    use AssemblySpan::CurrentInstruction;
    use DecodeMode::{Arm, Thumb};
    use Endian::{Big, Little};

    for (mode, endian, before, source, after) in [
        (
            Arm,
            Little,
            "0100a0e1feffffea",
            "bl 1010",
            "020000ebfeffffea",
        ),
        (Arm, Big, "e1a00001eafffffe", "bl 1010", "eb000002eafffffe"),
        (Thumb, Little, "0846fee7", "adds r0, 5", "0530fee7"),
        (Thumb, Big, "4608e7fe", "adds r0, 5", "3005e7fe"),
        (Thumb, Little, "00f000f8fee7", "nop.w", "aff30080fee7"),
        (Thumb, Big, "f000f800e7fe", "nop.w", "f3af8000e7fe"),
    ] {
        let hex = |bytes: &[u8]| -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() };
        let bytes: Vec<u8> = (0..before.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&before[at..at + 2], 16).unwrap())
            .collect();
        let mut editor = editor(&bytes, mode, endian, None);
        apply(&mut editor, source, CurrentInstruction, false);
        assert_eq!(hex(&logical(&mut editor)), after, "{mode} {source}");
        editor.dispatch(Command::Undo).unwrap();
        assert_eq!(hex(&logical(&mut editor)), before);
        assert!(!editor.document_mut().undo().unwrap());
    }
}

#[test]
fn a_short_instruction_leaves_the_rest_or_fills_it() {
    let bytes = [0x00, 0xf0, 0x00, 0xf8, 0xfe, 0xe7];
    let mut keep = little(&bytes, DecodeMode::Thumb);
    apply(
        &mut keep,
        "movs r0, 1",
        AssemblySpan::CurrentInstruction,
        false,
    );
    assert_eq!(logical(&mut keep), [0x01, 0x20, 0x00, 0xf8, 0xfe, 0xe7]);

    let mut fill = little(&bytes, DecodeMode::Thumb);
    apply(
        &mut fill,
        "movs r0, 1",
        AssemblySpan::CurrentInstruction,
        true,
    );
    assert_eq!(logical(&mut fill), [0x01, 0x20, 0x00, 0xbf, 0xfe, 0xe7]);

    let mut wide = little(&bytes[..], DecodeMode::Thumb);
    assert_eq!(
        refusal(&mut wide, "movs r0, 1", AssemblySpan::Explicit(5)),
        "Thumb NOP padding requires a two-byte-aligned span"
    );
    let mut arm = little(&[0; 8], DecodeMode::Arm);
    assert_eq!(
        refusal(&mut arm, "nop", AssemblySpan::Explicit(6)),
        "ARM NOP padding requires a four-byte-aligned span"
    );
}

#[test]
fn nop_uses_the_instruction_of_the_version_and_the_byte_order() {
    use ArmRevision::{V4T, V6, V6K, V6T2, V7};
    use DecodeMode::{Arm, Thumb};

    for (mode, revision, little, big) in [
        (
            Arm,
            None,
            &[0x00, 0xf0, 0x20, 0xe3][..],
            &[0xe3, 0x20, 0xf0, 0x00][..],
        ),
        (
            Arm,
            Some(V7),
            &[0x00, 0xf0, 0x20, 0xe3],
            &[0xe3, 0x20, 0xf0, 0x00],
        ),
        (
            Arm,
            Some(V6K),
            &[0x00, 0xf0, 0x20, 0xe3],
            &[0xe3, 0x20, 0xf0, 0x00],
        ),
        (
            Arm,
            Some(V6),
            &[0x00, 0x00, 0xa0, 0xe1],
            &[0xe1, 0xa0, 0x00, 0x00],
        ),
        (
            Arm,
            Some(V4T),
            &[0x00, 0x00, 0xa0, 0xe1],
            &[0xe1, 0xa0, 0x00, 0x00],
        ),
        (
            Thumb,
            None,
            &[0x00, 0xbf, 0x00, 0xbf],
            &[0xbf, 0x00, 0xbf, 0x00],
        ),
        (
            Thumb,
            Some(V6T2),
            &[0x00, 0xbf, 0x00, 0xbf],
            &[0xbf, 0x00, 0xbf, 0x00],
        ),
        (
            Thumb,
            Some(V6K),
            &[0xc0, 0x46, 0xc0, 0x46],
            &[0x46, 0xc0, 0x46, 0xc0],
        ),
        (
            Thumb,
            Some(V4T),
            &[0xc0, 0x46, 0xc0, 0x46],
            &[0x46, 0xc0, 0x46, 0xc0],
        ),
    ] {
        for (endian, expected) in [(Endian::Little, little), (Endian::Big, big)] {
            // BL is one row of four bytes in both instruction sets.
            let mut bytes = match mode {
                Arm => vec![0x00, 0x00, 0x00, 0xeb],
                _ => vec![0x00, 0xf0, 0x00, 0xf8],
            };
            if endian == Endian::Big {
                bytes.chunks_mut(mode.alignment()).for_each(<[u8]>::reverse);
            }
            let mut editor = editor(&bytes, mode, endian, revision);
            let row = editor.assembly_site().unwrap().1;
            assert_eq!(row.length, 4, "{mode} {revision:?} {}", row.text);
            editor.dispatch(Command::NopInstruction).unwrap();
            assert_eq!(
                logical(&mut editor),
                expected,
                "{mode} {revision:?} {endian:?}"
            );
            assert_eq!(editor.cursor(), FileOffset::new(0));
            editor.dispatch(Command::Undo).unwrap();
            assert_eq!(logical(&mut editor), bytes);
        }
    }
}

#[test]
fn the_selected_version_limits_the_source() {
    let mut old = editor(
        &[0; 4],
        DecodeMode::Arm,
        Endian::Little,
        Some(ArmRevision::V5TE),
    );
    let error = |editor: &mut Editor<MemorySource>, source: &str| match editor
        .assemble_at_cursor(source)
        .unwrap_err()
    {
        Error::Assembly(error) => error,
        error => panic!("{error}"),
    };
    assert_eq!(
        error(&mut old, "movw r0, 1"),
        AssemblyError::RequiresArm(ArmRevision::V6T2)
    );
    assert_eq!(
        error(&mut old, "movw r0, 1").to_string(),
        "Requires ARMv6T2"
    );
    old.dispatch(Command::SetArmRevision(Some(ArmRevision::V8)))
        .unwrap();
    assert_eq!(
        old.assemble_at_cursor("movw r0, 1").unwrap(),
        [[1, 0, 0, 0xe3]]
    );
    assert_eq!(
        error(&mut old, "swp r0, r1, [r2]"),
        AssemblyError::RemovedFromArm(ArmRevision::V8)
    );
}

#[test]
fn the_source_of_a_row_gives_its_own_bytes() {
    // LSL by 16 has a decimal amount, and the second MVN has bits that the
    // architecture ignores.
    let words = [
        0xe1a0_0801_u32,
        0xe3e1_0001,
        0xe59f_0010,
        0xe8bd_8010,
        0xf57f_f05f,
    ];
    let bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
    let mut arm = editor(
        &bytes,
        DecodeMode::Arm,
        Endian::Little,
        Some(ArmRevision::V7),
    );
    for (index, word) in words.into_iter().enumerate() {
        arm.dispatch(Command::Goto(FileOffset::new(index as u64 * 4)))
            .unwrap();
        let Ok((_, row)) = arm.assembly_site() else {
            continue;
        };
        if let Ok(candidates) = arm.assemble_patch_candidates(&row.text) {
            assert_eq!(candidates[0], word.to_le_bytes(), "{}", row.text);
        } else {
            assert_eq!(row.text, "", "the version does not have {word:08x}");
        }
    }

    // MOVS in an IT block is MOVNE there. The row and its source agree.
    let mut thumb = little(&[0x18, 0xbf, 0x01, 0x20, 0x01, 0x21], DecodeMode::Thumb);
    thumb.code_rows(3).unwrap();
    for (offset, text, bytes) in [
        (0, "it ne", [0x18, 0xbf]),
        (2, "movne r0, 0x1", [0x01, 0x20]),
        (4, "movs r1, 0x1", [0x01, 0x21]),
    ] {
        thumb
            .dispatch(Command::Goto(FileOffset::new(offset)))
            .unwrap();
        assert_eq!(thumb.assembly_site().unwrap().1.text, text);
        assert_eq!(thumb.assemble_patch_candidates(text).unwrap()[0], bytes);
    }
    thumb.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
    assert!(matches!(
        thumb.assemble_at_cursor("moveq r0, 1"),
        Err(Error::Assembly(AssemblyError::UnsupportedForm(
            "The condition differs from the IT block"
        )))
    ));
}

#[test]
fn a_recorded_patch_replays_on_the_same_instruction_only() {
    let bytes = [0x00, 0xf0, 0x00, 0xf8, 0xfe, 0xe7];
    let mut source = viewer(&bytes, DecodeMode::Thumb, Endian::Little, None);
    source.begin_recording().unwrap();
    source.dispatch(Command::BeginEdit).unwrap();
    apply(
        &mut source,
        "movs r0, 1",
        AssemblySpan::CurrentInstruction,
        true,
    );
    let recording = source.finish_recording().unwrap();
    let script = CommandScript::decode(&serde_json::to_vec(&recording).unwrap()).unwrap();
    let [_, replay]: [_; 2] = script.prepare().unwrap().try_into().unwrap();

    let mut same = little(&bytes, DecodeMode::Thumb);
    same.dispatch(replay).unwrap();
    assert_eq!(logical(&mut same), logical(&mut source));
    let mut other = little(&bytes, DecodeMode::Arm);
    assert!(other.dispatch(replay).is_err());
    assert_eq!(logical(&mut other), bytes);
}

#[test]
fn fill_and_xor_patterns_take_arm_instructions() {
    let mut fill = viewer(&[0; 8], DecodeMode::Arm, Endian::Little, None);
    fill.dispatch(Command::SelectFileBlock(FileRange {
        offset: FileOffset::new(0),
        len: 8,
    }))
    .unwrap();
    assert_eq!(fill.block_assembly_mode(), Some(DecodeMode::Arm));
    assert_eq!(
        fill.assemble_block_pattern("b 1000", 0).unwrap(),
        [0xfe, 0xff, 0xff, 0xea]
    );
    assert_eq!(
        fill.assemble_block_pattern("b 1000", 4).unwrap(),
        [0xfd, 0xff, 0xff, 0xea]
    );

    let mut xor = little(&[0; 8], DecodeMode::Thumb);
    assert_eq!(xor.xor_assembly_mode(), Some(DecodeMode::Thumb));
    assert_eq!(xor.assemble_xor_pattern("nop", 2).unwrap(), [0x00, 0xbf]);
}

#[test]
fn a_search_encodes_relative_operands_at_each_address() {
    let arm: Vec<u8> = [0xea00_0002_u32, 0xe1a0_0000, 0xea00_0000, 0xea00_0002]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let thumb: Vec<u8> = [0xe006_u16, 0x46c0, 0xe004, 0xe006]
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    for (bytes, mode, endian, hits) in [
        (&arm, DecodeMode::Arm, Endian::Little, [0, 8]),
        (&arm, DecodeMode::Arm, Endian::Big, [0, 8]),
        (&thumb, DecodeMode::Thumb, Endian::Little, [0, 4]),
        (&thumb, DecodeMode::Thumb, Endian::Big, [0, 4]),
    ] {
        let mut bytes = bytes.clone();
        if endian == Endian::Big {
            bytes.chunks_mut(mode.alignment()).for_each(<[u8]>::reverse);
        }
        let mut editor = editor(&bytes, mode, endian, None);
        let request = editor
            .instruction_search_request(
                &[InstructionSearchPart {
                    source: "b 1010".into(),
                    candidate: 0,
                }],
                mode,
                InstructionSearchStep::Command,
            )
            .unwrap();
        editor.start_search(request);
        for hit in hits {
            assert_eq!(
                editor.step_search(64).unwrap(),
                Some(SearchProgress::Found(FileOffset::new(hit))),
                "{mode} {endian:?}"
            );
            assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        }
        assert_eq!(
            editor.step_search(64).unwrap(),
            Some(SearchProgress::NotFound)
        );
    }
}
