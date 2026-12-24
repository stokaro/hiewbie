//! Synthetic A64 Mach-O images with independently assembled branches and data.

use hiewbie_core::formats::{FileRange, StructureStatus, VirtualAddress};
use hiewbie_core::instructions::{DecodeMode, DecodeStatus};
use hiewbie_core::{
    Command, Document, Editor, FileOffset, InstructionSearchPart, InstructionSearchStep,
    MemorySource, ReferenceHit, ReferenceKind, ReferenceListProgress, SearchDirection,
    SearchProgress, SearchRequest, ViewMode,
};

const CODE: u64 = 0x200;
const TABLE: u64 = 0x300;
const CPU: u32 = 0x0100_000c;
const HEADER_VA: u64 = 0x1000_0000;
const LINKED_CODE_VA: u64 = HEADER_VA + 0x1000;
const OBJECT_CODE_VA: u64 = 0x400;

fn word(bytes: &mut [u8], at: usize, value: u32, big: bool) {
    let encoded = if big {
        value.to_be_bytes()
    } else {
        value.to_le_bytes()
    };
    bytes[at..at + 4].copy_from_slice(&encoded);
}

fn offset(bytes: &mut [u8], at: usize, value: u64, big: bool) {
    let encoded = if big {
        value.to_be_bytes()
    } else {
        value.to_le_bytes()
    };
    bytes[at..at + 8].copy_from_slice(&encoded);
}

fn segment(bytes: &mut [u8], at: usize, size: u32, va: u64, file: u64, len: u64, big: bool) {
    for (field, value) in [
        (0, 0x19),
        (4, size),
        (56, 5),
        (60, 5),
        (64, u32::from(size > 72)),
    ] {
        word(bytes, at + field, value, big);
    }
    for (field, value) in [(24, va), (32, len), (40, file), (48, len)] {
        offset(bytes, at + field, value, big);
    }
}

fn image(big: bool, object: bool, entries: &[(u32, u16, u16)]) -> Vec<u8> {
    let mut bytes = vec![0; 0x400];
    let (va, at) = if object {
        (OBJECT_CODE_VA, 32)
    } else {
        bytes[40..46].copy_from_slice(b"__TEXT");
        segment(&mut bytes, 32, 72, HEADER_VA, 0, CODE, big);
        (LINKED_CODE_VA, 104)
    };
    for (field, value) in [
        (0, 0xfeed_facf),
        (4, CPU),
        (12, if object { 1 } else { 2 }),
        (16, if object { 2 } else { 3 }),
        (20, (at + 152 + 16 - 32) as u32),
    ] {
        word(&mut bytes, field, value, big);
    }
    bytes[at + 8..at + 14].copy_from_slice(b"__CODE");
    segment(&mut bytes, at, 152, va, CODE, 0x30, big);
    let section = at + 72;
    bytes[section..section + 6].copy_from_slice(b"__text");
    bytes[section + 16..section + 22].copy_from_slice(b"__CODE");
    offset(&mut bytes, section + 32, va, big);
    offset(&mut bytes, section + 40, 0x30, big);
    word(&mut bytes, section + 48, CODE as u32, big);
    word(&mut bytes, section + 52, 2, big);
    word(&mut bytes, section + 64, 0x8000_0400, big);
    let command = at + 152;
    for (field, value) in [
        (0, 0x29),
        (4, 16),
        (8, TABLE as u32),
        (12, entries.len() as u32 * 8),
    ] {
        word(&mut bytes, command + field, value, big);
    }
    // LLVM MC: B #8, a word with the encoding B #4, then RET.
    // Mach-O fields use the declared byte order. A64 instructions always use LE.
    for (i, value) in [0x1400_0002, 0x1400_0001, 0xd65f_03c0]
        .into_iter()
        .enumerate()
    {
        word(&mut bytes, CODE as usize + i * 4, value, false);
    }
    for (i, &(start, length, kind)) in entries.iter().enumerate() {
        let at = TABLE as usize + 8 * i;
        word(&mut bytes, at, start, big);
        let tail = if big {
            u32::from(length) << 16 | u32::from(kind)
        } else {
            u32::from(kind) << 16 | u32::from(length)
        };
        word(&mut bytes, at + 4, tail, big);
    }
    bytes
}

pub fn check_mapped_inline_data() -> usize {
    let mut cases = 0;
    for big in [false, true] {
        for object in [false, true] {
            let annotated_address = if object {
                OBJECT_CODE_VA + 4
            } else {
                LINKED_CODE_VA - HEADER_VA + 4
            };
            let bytes = image(big, object, &[(annotated_address as u32, 4, 1)]);
            let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
            let source = FileOffset::new(CODE);
            let data = FileOffset::new(CODE + 4);
            let target = FileOffset::new(CODE + 8);
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            editor.dispatch(Command::Goto(source)).unwrap();
            let rows = editor.code_rows(3).unwrap();
            assert_eq!(rows[0].branch_number, Some(1));
            assert_eq!(rows[1].offset, data);
            assert_eq!(rows[1].instruction.status, DecodeStatus::Data);
            assert_eq!(rows[1].instruction.bytes(), &[1, 0, 0, 0x14]);
            assert_eq!(rows[1].branch_number, None);
            assert_eq!(rows[1].branch_target(), None);
            assert_eq!(rows[2].offset, target);
            let va = if object {
                OBJECT_CODE_VA
            } else {
                LINKED_CODE_VA
            };
            assert_eq!(rows[1].instruction.address, VirtualAddress::new(va + 4));
            let image = editor.executable().unwrap();
            let (index, record) = image
                .records
                .iter()
                .enumerate()
                .find(|(_, record)| {
                    record.record
                        == FileRange {
                            offset: FileOffset::new(TABLE),
                            len: 8,
                        }
                })
                .unwrap();
            assert_eq!(record.status, StructureStatus::Interpreted);
            assert_eq!(
                record.target,
                Some(FileRange {
                    offset: data,
                    len: 4
                })
            );
            let selection = image.structure_ref(index).unwrap();
            editor.dispatch(Command::GotoStructure(selection)).unwrap();
            assert_eq!(editor.cursor(), data);
            editor
                .dispatch(Command::GotoStructureRecord(selection))
                .unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(TABLE));
            for bytewise in [false, true] {
                if bytewise {
                    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
                }
                references(&mut editor, target, ReferenceListProgress::Complete);
                let hits = editor.reference_list().unwrap().hits();
                assert_eq!(hits.len(), 1);
                assert_eq!(hits[0].source.offset, source);
                assert_eq!(hits[0].kind, ReferenceKind::Branch);
                assert_eq!(hits[0].bytes(), &[2, 0, 0, 0x14]);
                cases += 1;
            }
            editor
                .dispatch(Command::SetDecodeMode(Some(DecodeMode::Aarch64)))
                .unwrap();
            editor.dispatch(Command::Goto(data)).unwrap();
            assert_eq!(
                editor.code_rows(1).unwrap()[0].instruction.status,
                DecodeStatus::Data
            );
            editor.dispatch(Command::SetRaw(true)).unwrap();
            editor.dispatch(Command::Goto(data)).unwrap();
            assert_eq!(
                editor.code_rows(1).unwrap()[0].instruction.status,
                DecodeStatus::Decoded
            );
        }
    }
    cases
}

pub fn check_malformed_inline_data() -> usize {
    let data = (LINKED_CODE_VA - HEADER_VA + 4) as u32;
    for (second, overlap) in [
        ((data + 8, 0, 1), false),
        ((data + 0x40, 4, 1), false),
        ((data + 8, 4, 0xffff), false),
        ((data + 2, 4, 5), true),
        ((data, 4, 0xffff), true),
    ] {
        let bytes = image(false, false, &[(data, 4, 1), second]);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(CODE)))
            .unwrap();
        assert_eq!(
            editor.code_rows(3).unwrap()[1].instruction.status,
            if overlap {
                DecodeStatus::Decoded
            } else {
                DecodeStatus::Data
            }
        );
        let image = editor.executable().unwrap();
        let command = image
            .records
            .iter()
            .find(|r| r.name.ends_with("LC_DATA_IN_CODE"))
            .unwrap();
        assert_eq!(command.status, StructureStatus::Unsupported);
        assert_eq!(command.target.unwrap().offset, FileOffset::new(TABLE));
        let good = image
            .records
            .iter()
            .find(|r| r.name == "DataInCode[0]")
            .unwrap();
        let bad = image
            .records
            .iter()
            .find(|r| r.name == "DataInCode[1]")
            .unwrap();
        assert_eq!(good.target.is_some(), !overlap);
        assert_eq!(bad.record.offset, FileOffset::new(TABLE + 8));
        assert_eq!(bad.status, StructureStatus::Unsupported);
        assert!(bad.target.is_none());
        let hits = references(
            &mut editor,
            FileOffset::new(CODE + 8),
            ReferenceListProgress::Incomplete,
        );
        assert_eq!(hits[0].source.offset, FileOffset::new(CODE));
        if !overlap {
            assert_eq!(hits.len(), 1);
        }
    }
    // Commands and their checked raw tables stay reachable when the parser
    // cannot interpret the annotation set.
    let command = 104 + 152;
    for (size, duplicate) in [(7, false), (8, true), (8 * 4097, false)] {
        let mut bytes = image(false, false, &[(data, 4, 1)]);
        bytes.resize(bytes.len().max(TABLE as usize + size), 0);
        word(&mut bytes, command + 12, size as u32, false);
        if duplicate {
            bytes.copy_within(command..command + 16, command + 16);
            word(&mut bytes, 16, 4, false);
            word(&mut bytes, 20, (command + 32 - 32) as u32, false);
        }
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(CODE)))
            .unwrap();
        assert_eq!(
            editor.code_rows(3).unwrap()[1].instruction.status,
            DecodeStatus::Decoded
        );
        let image = editor.executable().unwrap();
        let commands = image
            .records
            .iter()
            .filter(|r| r.name.ends_with("LC_DATA_IN_CODE"));
        assert_eq!(commands.clone().count(), 1 + usize::from(duplicate));
        for descriptor in commands {
            assert_eq!(descriptor.status, StructureStatus::Unsupported);
            assert_eq!(descriptor.target.unwrap().len, size as u64);
        }
        assert!(
            image
                .records
                .iter()
                .all(|r| !r.name.starts_with("DataInCode["))
        );
        let hits = references(
            &mut editor,
            FileOffset::new(CODE + 8),
            ReferenceListProgress::Incomplete,
        );
        assert_eq!(hits[0].source.offset, FileOffset::new(CODE));
    }
    8
}

pub fn check_member_selection_and_edits() -> usize {
    let mark = (LINKED_CODE_VA - HEADER_VA + 4) as u32;
    let first = image(false, false, &[(mark, 4, 1)]);
    let second = image(true, false, &[]);
    let mut fat = vec![0; 0x3000];
    for (at, value) in [
        (0, 0xcafe_babe),
        (4, 2),
        (8, CPU),
        (16, 0x1000),
        (20, 0x400),
        (24, 12),
        (28, CPU),
        (36, 0x2000),
        (40, 0x400),
        (44, 12),
    ] {
        word(&mut fat, at, value, true);
    }
    fat[0x1000..0x1400].copy_from_slice(&first);
    fat[0x2000..0x2400].copy_from_slice(&second);
    let mut editor = Editor::new(Document::new(MemorySource::new(fat)), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let mut source = FileOffset::new(0);
    let mut selection = None;
    for (member, base, expected) in [
        (0, 0x1000, DecodeStatus::Data),
        (1, 0x2000, DecodeStatus::Decoded),
        (0, 0x1000, DecodeStatus::Data),
    ] {
        editor.dispatch(Command::SelectSlice(member)).unwrap();
        source = FileOffset::new(base + CODE + 4);
        editor.dispatch(Command::Goto(source)).unwrap();
        assert_eq!(editor.code_rows(1).unwrap()[0].instruction.status, expected);
        if member == 0 {
            let image = editor.executable().unwrap();
            let (index, record) = image
                .records
                .iter()
                .enumerate()
                .find(|(_, r)| r.name == "DataInCode[0]")
                .unwrap();
            assert_eq!(record.record.offset, FileOffset::new(base + TABLE));
            assert_eq!(record.target.unwrap().offset, source);
            selection = image.structure_ref(index);
        } else {
            assert!(
                editor
                    .dispatch(Command::GotoStructure(selection.unwrap()))
                    .is_err()
            );
            assert_eq!(editor.cursor(), source);
        }
    }
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x1000 + TABLE), &(mark + 8).to_le_bytes())
        .unwrap();
    assert!(
        editor
            .dispatch(Command::GotoStructure(selection.unwrap()))
            .is_err()
    );
    assert_eq!(editor.cursor(), source);
    assert_eq!(
        editor.code_rows(1).unwrap()[0].instruction.status,
        DecodeStatus::Decoded
    );
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(
        editor.code_rows(1).unwrap()[0].instruction.status,
        DecodeStatus::Data
    );
    4
}

pub fn check_x86_boundary() -> usize {
    let mut bytes = image(
        false,
        false,
        &[((LINKED_CODE_VA - HEADER_VA + 4) as u32, 4, 1)],
    );
    word(&mut bytes, 4, 0x0100_0007, false); // x86-64.
    // The true JMP targets the RET. The E9 at CODE+3 must not consume
    // marked bytes, even though decode can see all four displacement bytes.
    bytes[CODE as usize..CODE as usize + 9]
        .copy_from_slice(&[0xeb, 6, 0x90, 0xe9, 0xeb, 2, 0x90, 0x90, 0xc3]);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(CODE)))
        .unwrap();
    let rows = editor.code_rows(5).unwrap();
    assert_eq!(rows[2].instruction.status, DecodeStatus::Truncated);
    assert_eq!(rows[2].instruction.bytes(), &[0xe9]);
    assert_eq!(rows[3].instruction.status, DecodeStatus::Data);
    assert_eq!(rows[4].offset, FileOffset::new(CODE + 8));
    let hits = references(
        &mut editor,
        FileOffset::new(CODE + 8),
        ReferenceListProgress::Complete,
    );
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].source.offset, FileOffset::new(CODE));
    assert_eq!(hits[0].bytes(), &[0xeb, 6]);
    1
}

pub fn check_instruction_search_data_boundaries() -> usize {
    let mark = (LINKED_CODE_VA - HEADER_VA + 4) as u32;
    let mut bytes = image(false, false, &[(mark, 4, 1)]);
    word(&mut bytes, 4, 0x0100_0007, false);
    // The apparent MOV overlaps the first byte of inline data. The two
    // duplicate RET bytes in the data range precede a real RET.
    bytes[CODE as usize..CODE as usize + 9]
        .copy_from_slice(&[0xb8, 0x11, 0x22, 0x33, 0xc3, 0xc3, 0xcc, 0xcc, 0xc3]);
    let start = FileOffset::new(CODE);
    let ret = FileOffset::new(CODE + 8);
    let mut cases = 0;
    for step in [InstructionSearchStep::Command, InstructionSearchStep::Byte] {
        for direction in [SearchDirection::Forward, SearchDirection::Backward] {
            let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), true);
            editor.dispatch(Command::Goto(start)).unwrap();
            for (source, expected) in [
                ("ret", SearchProgress::Found(ret)),
                ("mov eax,0xc3332211", SearchProgress::NotFound),
            ] {
                let mut request = editor
                    .instruction_search_request(
                        &[InstructionSearchPart {
                            source: source.into(),
                            candidate: 0,
                        }],
                        DecodeMode::X86_64,
                        step,
                    )
                    .unwrap();
                request.scope = Some(start..FileOffset::new(CODE + 9));
                request.direction = direction;
                editor
                    .dispatch(Command::Goto(match direction {
                        SearchDirection::Forward => start,
                        SearchDirection::Backward => ret,
                    }))
                    .unwrap();
                editor.start_search(request);
                let result = (0..256)
                    .map(|_| editor.step_search(1).unwrap().unwrap())
                    .find(|progress| !matches!(progress, SearchProgress::Pending { .. }));
                assert_eq!(result, Some(expected), "{step:?} {direction:?} {source}");
                cases += 1;
            }
            editor.dispatch(Command::Goto(start)).unwrap();
            editor.start_search(SearchRequest::bytes(vec![0xc3]).unwrap());
            assert_eq!(
                editor.step_search(32).unwrap(),
                Some(SearchProgress::Found(FileOffset::new(CODE + 4)))
            );
            assert!(!editor.document().is_dirty());
            cases += 1;
        }
    }
    cases
}

pub fn check_marked_branch_destination() -> usize {
    let mark = (LINKED_CODE_VA - HEADER_VA + 4) as u32;
    let mut bytes = image(false, false, &[(mark, 4, 1)]);
    word(&mut bytes, CODE as usize, 0x1400_0001, false); // B #4
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
    let origin = FileOffset::new(CODE);
    let data = FileOffset::new(CODE + 4);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(origin)).unwrap();
    assert_eq!(editor.code_rows(1).unwrap()[0].branch_number, Some(1));
    let history = editor.navigation_order();
    let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
    assert!(error.to_string().contains("intersects marked data"));
    assert_eq!(editor.cursor(), origin);
    assert_eq!(editor.navigation_order(), history);
    assert!(references(&mut editor, data, ReferenceListProgress::Complete).is_empty());
    1
}

fn x86_inline_targets(object: bool) -> Vec<u8> {
    let address = if object {
        OBJECT_CODE_VA
    } else {
        LINKED_CODE_VA
    };
    let mark = if object { address } else { address - HEADER_VA };
    let mut bytes = image(
        false,
        object,
        &[((mark + 0x18) as u32, 4, 1), ((mark + 0x20) as u32, 16, 1)],
    );
    word(&mut bytes, 4, 0x0100_0007, false); // x86-64.
    let code = CODE as usize;
    bytes[code..code + 0x20].fill(0x90);
    // LLVM MC verifies the two branches and the RIP-relative LEA to
    // the marked data at +18h, plus the two branches to RET at +1Ch.
    bytes[code..code + 23].copy_from_slice(&[
        0xff, 0x25, 0x1a, 0, 0, 0, 0xeb, 0x10, 0x48, 0x8d, 0x05, 0x09, 0, 0, 0, 0xeb, 0x0b, 0xff,
        0x25, 0x11, 0, 0, 0,
    ]);
    bytes[code + 0x1c] = 0xc3;
    offset(&mut bytes, code + 0x20, address + 0x18, false);
    offset(&mut bytes, code + 0x28, address + 0x1c, false);
    bytes
}

pub fn check_x86_marked_branch_navigation() -> usize {
    for object in [false, true] {
        let bytes = x86_inline_targets(object);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        let origin = FileOffset::new(CODE);
        let code = FileOffset::new(CODE + 0x1c);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(origin)).unwrap();
        let rows = editor.code_rows(6).unwrap();
        assert_eq!(rows[0].branch_number, Some(1));
        assert_eq!(rows[1].branch_number, Some(2));
        let history = editor.navigation_order();
        let profile = editor.decode_context();
        let error = editor.dispatch(Command::FollowBranch(2)).unwrap_err();
        assert!(error.to_string().contains("marked data"), "{error}");
        assert_eq!(editor.cursor(), origin);
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(editor.decode_context(), profile);
        assert_eq!(editor.navigation_order(), history);
        // The slot of a jump to marked data stays available on its key.
        let problem = rows[0].branch_problem().unwrap();
        assert!(problem.contains("marked data"), "{problem}");
        for command in [Command::FollowBranch(1), Command::OpenBranchSlot(1)] {
            editor.dispatch(command).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(CODE + 0x20));
            assert_eq!(editor.mode(), ViewMode::Hex);
            editor.dispatch(Command::ReturnNavigation).unwrap();
            assert_eq!(editor.cursor(), origin);
            assert_eq!(editor.mode(), ViewMode::Code);
        }
        // The direct and the indirect jump to RET share the key.
        assert_eq!(rows[3].branch_number, Some(4));
        assert_eq!(rows[4].branch_number, Some(4));
        editor.dispatch(Command::FollowBranch(4)).unwrap();
        assert_eq!(editor.cursor(), code);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), origin);
        assert!(editor.code_rows(1).unwrap()[0].indirect_target.is_none());
    }
    2
}

pub fn check_x86_marked_branch_references() -> usize {
    for object in [false, true] {
        let bytes = x86_inline_targets(object);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let data = FileOffset::new(CODE + 0x18);
        let lea = FileOffset::new(CODE + 8);
        editor.dispatch(Command::Goto(data)).unwrap();
        for (command, expected) in [
            (Command::FindReferences, SearchProgress::Found(lea)),
            (Command::NextReference, SearchProgress::NotFound),
        ] {
            editor.dispatch(command).unwrap();
            let result = (0..1024)
                .filter_map(|_| editor.step_search(64).unwrap())
                .find(|progress| !matches!(progress, SearchProgress::Pending { .. }));
            assert_eq!(result, Some(expected));
            assert_eq!(editor.cursor(), lea);
        }
        let hits = references(&mut editor, data, ReferenceListProgress::Complete);
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].source.offset, lea);
        assert_eq!(hits[0].kind, ReferenceKind::PcRelative);
        assert_eq!(hits[0].bytes(), &[0x48, 0x8d, 5, 9, 0, 0, 0]);
        assert!(
            !editor
                .reference_list()
                .unwrap()
                .query()
                .classes()
                .contains("Branch")
        );

        let hits = references(
            &mut editor,
            FileOffset::new(CODE + 0x20),
            ReferenceListProgress::Complete,
        );
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].source.offset, FileOffset::new(CODE));
        assert_eq!(hits[0].kind, ReferenceKind::PcRelative);
        assert_eq!(hits[0].bytes(), &[0xff, 0x25, 0x1a, 0, 0, 0]);

        let hits = references(
            &mut editor,
            FileOffset::new(CODE + 0x1c),
            ReferenceListProgress::Complete,
        );
        assert_eq!(hits.len(), 2, "{hits:?}");
        assert_eq!(hits[0].source.offset, FileOffset::new(CODE + 15));
        assert_eq!(hits[1].source.offset, FileOffset::new(CODE + 17));
        assert!(hits.iter().all(|hit| hit.kind == ReferenceKind::Branch));

        editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
        let hits = references(&mut editor, data, ReferenceListProgress::Complete);
        assert!(hits.iter().any(|hit| hit.source.offset == lea));
        assert!(hits.iter().all(|hit| hit.kind != ReferenceKind::Branch));
        editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
        references(&mut editor, data, ReferenceListProgress::Complete);

        // Move the marker four bytes forward. The same pointer and direct
        // displacement now identify code, while the old result list is stale.
        let mark = if object {
            OBJECT_CODE_VA
        } else {
            LINKED_CODE_VA - HEADER_VA
        };
        editor
            .document_mut()
            .overwrite(
                FileOffset::new(TABLE),
                &((mark + 0x1c) as u32).to_le_bytes(),
            )
            .unwrap();
        assert!(editor.reference_list().is_none());
        let hits = references(&mut editor, data, ReferenceListProgress::Complete);
        assert_eq!(hits.len(), 3, "{hits:?}");
        assert_eq!(hits[0].source.offset, FileOffset::new(CODE));
        assert_eq!(hits[1].source.offset, FileOffset::new(CODE + 6));
        assert!(
            hits[..2]
                .iter()
                .all(|hit| hit.kind == ReferenceKind::Branch)
        );
        assert!(editor.document_mut().undo().unwrap());
        assert!(editor.reference_list().is_none());
        assert_eq!(
            references(&mut editor, data, ReferenceListProgress::Complete).len(),
            1
        );
    }
    2
}

fn references(
    editor: &mut Editor<MemorySource>,
    target: FileOffset,
    expected: ReferenceListProgress,
) -> &[ReferenceHit] {
    editor.dispatch(Command::Goto(target)).unwrap();
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: Some(false),
        })
        .unwrap();
    let progress = (0..1024)
        .map(|_| editor.step_reference_list(64).unwrap())
        .find(|&progress| progress != ReferenceListProgress::Scanning);
    assert_eq!(progress, Some(expected));
    editor.reference_list().unwrap().hits()
}
