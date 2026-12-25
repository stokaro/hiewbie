//! Shared ELF64 mapping-symbol checks for native and WASM replay.

use hiewbie_core::formats::{Endian, FileRange};
use hiewbie_core::instructions::{CpuProfile, DecodeMode, DecodeStatus};
use hiewbie_core::{
    ByteSource, Command, Document, Editor, FileOffset, InstructionSearchPart,
    InstructionSearchStep, MemorySource, ReferenceKind, ReferenceListProgress, ReferenceScope,
    Search, SearchDirection, SearchProgress, SearchRequest, ViewMode,
};

use super::aarch64_images::{ARM64_BASE, ARM64_CODE_OFFSET, arm64_elf};

const CODE: u64 = ARM64_CODE_OFFSET;
const DATA: u64 = CODE + 4;
const SLOT: u64 = CODE + 8;
const BAD_BRANCH: u64 = CODE + 16;
const DESTINATION: u64 = CODE + 20;
const ADR: u64 = CODE + 24;
const SYMBOLS: usize = 0x160;
const STRINGS: usize = 0x1c0;
const RELOCATION: usize = 0x1e0;
const SECTIONS: usize = 0x200;

fn put(bytes: &mut [u8], at: usize, value: u64, width: usize, big: bool) {
    if big {
        bytes[at..at + width].copy_from_slice(&value.to_be_bytes()[8 - width..]);
    } else {
        bytes[at..at + width].copy_from_slice(&value.to_le_bytes()[..width]);
    }
}

fn file(big: bool, file_type: u16) -> Vec<u8> {
    let names = b"\0$x\0$d.literal\0$x.resume\0";
    let mut bytes = arm64_elf(big);
    bytes.resize(0x340, 0);
    bytes[CODE as usize..CODE as usize + 0x40].fill(0);
    for (offset, word) in [
        (CODE, 0x1400_0005),       // b #20 (to RET)
        (DATA, 0x1400_0004),       // Identical destination, but stored as data.
        (BAD_BRANCH, 0x17ff_fffd), // b #-12 (into marked data)
        (DESTINATION, 0xd65f_03c0),
        (ADR, 0x10ff_ff60), // adr x0, #-20 (a legitimate reference to data).
    ] {
        put(&mut bytes, offset as usize, word, 4, false);
    }

    let relocatable = file_type == 1;
    let base = if relocatable { 0 } else { ARM64_BASE };
    put(&mut bytes, 16, u64::from(file_type), 2, big);
    if relocatable {
        bytes[24..40].fill(0); // No program headers or entry in the object.
        bytes[56..58].fill(0);
    }
    put(&mut bytes, 40, SECTIONS as u64, 8, big);
    put(&mut bytes, 58, 64, 2, big);
    put(&mut bytes, 60, if relocatable { 4 } else { 5 }, 2, big);
    for (index, fields) in [
        (1, [1, 6, base, CODE, 0x1c, 0, 0, 4, 0]),
        (2, [2, 0, 0, SYMBOLS as u64, 96, 3, 4, 8, 24]),
        (3, [3, 0, 0, STRINGS as u64, names.len() as u64, 0, 0, 1, 0]),
        (4, [4, 0, 0, RELOCATION as u64, 24, 2, 0, 8, 24]),
    ] {
        let header = SECTIONS + index * 64;
        for ((at, width), value) in [
            (4, 4),
            (8, 8),
            (16, 8),
            (24, 8),
            (32, 8),
            (40, 4),
            (44, 4),
            (48, 8),
            (56, 8),
        ]
        .into_iter()
        .zip(fields)
        {
            put(&mut bytes, header + at, value, width, big);
        }
    }
    for (index, (name, value)) in [(1, 0), (4, 4), (15, 16)].into_iter().enumerate() {
        let record = SYMBOLS + (index + 1) * 24;
        put(&mut bytes, record, name, 4, big);
        put(&mut bytes, record + 6, 1, 2, big);
        put(&mut bytes, record + 8, base + value, 8, big);
    }
    bytes[STRINGS..STRINGS + names.len()].copy_from_slice(names);
    // A checked RELATIVE pointer occupies the marked data while the other
    // word in the same interval would produce a false instruction hit.
    for (at, value) in [
        (0, base + SLOT - CODE),
        (8, 1027),
        (16, base + DESTINATION - CODE),
    ] {
        put(&mut bytes, RELOCATION + at, value, 8, big);
    }
    bytes
}

fn editor(bytes: Vec<u8>) -> Editor<MemorySource> {
    Editor::new(Document::new(MemorySource::new(bytes)), false)
}

fn go(editor: &mut Editor<MemorySource>, at: u64) {
    editor.dispatch(Command::Goto(FileOffset::new(at))).unwrap();
}

fn scan(
    editor: &mut Editor<MemorySource>,
    scope: ReferenceScope,
    target: u64,
    expected: ReferenceListProgress,
) {
    go(editor, target);
    editor
        .dispatch(Command::OpenReferenceList {
            scope: Some(scope),
            raw_pointers: Some(false),
        })
        .unwrap();
    let progress = (0..512)
        .map(|_| editor.step_reference_list(3).unwrap())
        .find(|progress| *progress != ReferenceListProgress::Scanning);
    assert_eq!(progress, Some(expected));
}

pub(super) fn check_instruction_search_mapping_symbols() -> usize {
    let mut cases = 0;
    for big in [false, true] {
        for file_type in [2, 3] {
            let mut bytes = file(big, file_type);
            for offset in [CODE, DATA, DESTINATION] {
                put(&mut bytes, offset as usize, 0xd503_201f, 4, false); // nop
            }
            for step in [InstructionSearchStep::Command, InstructionSearchStep::Byte] {
                for direction in [SearchDirection::Forward, SearchDirection::Backward] {
                    let mut editor = editor(bytes.clone());
                    // Enter from Hex, before any Code rendering or F6 scan
                    // could populate the mapping inventory.
                    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
                    go(&mut editor, DATA);
                    let mut request = editor
                        .instruction_search_request(
                            &[InstructionSearchPart {
                                source: "nop".into(),
                                candidate: 0,
                            }],
                            DecodeMode::Aarch64,
                            step,
                        )
                        .unwrap();
                    request.direction = direction;
                    request.scope = Some(FileOffset::new(CODE)..FileOffset::new(DESTINATION + 4));
                    let mut standalone = Search::from_request(
                        &request,
                        FileOffset::new(DATA),
                        editor.document().generation(),
                    );
                    let standalone_result = (0..512)
                        .map(|_| standalone.step(editor.document_mut(), 2).unwrap())
                        .find(|progress| !matches!(progress, SearchProgress::Pending { .. }));
                    editor.start_search(request);
                    let result = (0..512)
                        .map(|_| editor.step_search(2).unwrap().unwrap())
                        .find(|progress| !matches!(progress, SearchProgress::Pending { .. }));
                    let expected = match direction {
                        SearchDirection::Forward => DESTINATION,
                        SearchDirection::Backward => CODE,
                    };
                    assert_eq!(
                        standalone_result,
                        Some(SearchProgress::Found(FileOffset::new(expected)))
                    );
                    assert_eq!(
                        result,
                        Some(SearchProgress::Found(FileOffset::new(expected))),
                        "ELF type={file_type}, big={big}, {step:?}, {direction:?}"
                    );
                    assert!(!editor.document().is_dirty());
                    cases += 1;
                }
            }
        }
    }
    cases
}

pub(super) fn check_mapping_symbols() -> usize {
    let mut cases = 0;
    for big in [false, true] {
        for file_type in [1, 2, 3] {
            let mut editor = editor(file(big, file_type));
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            go(&mut editor, CODE);
            let rows = editor.code_rows(1).unwrap();
            assert_eq!(rows[0].mode, Some(DecodeMode::Aarch64));
            assert_eq!(rows[0].instruction.status, DecodeStatus::Decoded);
            go(&mut editor, DATA);
            let rows = editor.code_rows(1).unwrap();
            assert_eq!(
                rows[0].instruction.status,
                DecodeStatus::Data,
                "type={file_type}, big={big}"
            );
            assert!(rows[0].instruction.text.contains("ELF $d mapping"));
            assert_eq!(rows[0].instruction.bytes(), &[4, 0, 0, 0x14]);
            assert_eq!(editor.decode_context().endian, Endian::Little);
            assert_eq!(
                editor.executable().unwrap().endian,
                if big { Endian::Big } else { Endian::Little }
            );
            go(&mut editor, BAD_BRANCH);
            let rows = editor.code_rows(1).unwrap();
            assert_eq!(rows[0].instruction.status, DecodeStatus::Decoded);
            assert!(
                rows[0].branch_number.is_none(),
                "type={file_type}, big={big}"
            );
            cases += 1;
        }

        let mut editor = editor(file(big, 2));
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        go(&mut editor, CODE);
        let label = editor.code_rows(1).unwrap()[0].branch_number.unwrap();
        editor.dispatch(Command::FollowBranch(label)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(DESTINATION));
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(CODE));

        go(&mut editor, BAD_BRANCH);
        editor
            .code_viewport(FileOffset::new(BAD_BRANCH), 1)
            .unwrap();
        let history = editor.navigation_order();
        let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
        assert!(error.to_string().contains("intersects marked data"));
        assert_eq!(editor.cursor(), FileOffset::new(BAD_BRANCH));
        assert_eq!(editor.navigation_order(), history);

        go(&mut editor, ADR);
        let label = editor.code_rows(1).unwrap()[0].branch_number.unwrap();
        editor.dispatch(Command::FollowBranch(label)).unwrap();
        assert_eq!(
            (editor.mode(), editor.cursor()),
            (ViewMode::Hex, FileOffset::new(DATA))
        );
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(
            (editor.mode(), editor.cursor()),
            (ViewMode::Code, FileOffset::new(ADR))
        );

        // A load of the address of the marked data has a second key for it.
        let mut bytes = file(big, 2);
        let cell = CODE + 0x20;
        put(&mut bytes, ADR as usize, 0x5800_0040, 4, false); // ldr x0, #8
        put(&mut bytes, cell as usize, ARM64_BASE + DATA - CODE, 8, big);
        let mut load = self::editor(bytes);
        load.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        go(&mut load, ADR);
        let row = load.code_rows(1).unwrap().remove(0);
        assert_eq!(row.branch_number, Some(1));
        // The word is in the byte order of the data.
        assert_eq!(
            row.loaded_value.unwrap().value,
            ARM64_BASE + DATA - CODE,
            "big={big}"
        );
        for (key, destination) in [(1, cell), (2, DATA)] {
            load.dispatch(Command::FollowBranch(key)).unwrap();
            assert_eq!(
                (load.mode(), load.cursor()),
                (ViewMode::Hex, FileOffset::new(destination))
            );
            load.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(
                (load.mode(), load.cursor()),
                (ViewMode::Code, FileOffset::new(ADR))
            );
        }

        for bytewise in [false, true] {
            if bytewise {
                editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
            }
            scan(
                &mut editor,
                ReferenceScope::Image,
                DESTINATION,
                ReferenceListProgress::Complete,
            );
            let list = editor.reference_list().unwrap();
            assert_eq!(list.query().source_modes(), &[DecodeMode::Aarch64]);
            assert!(
                list.query()
                    .instruction_starts()
                    .contains("skip marked data")
            );
            let [branch, relocation] = list.hits() else {
                panic!("{:?}", list.hits());
            };
            assert_eq!(
                (branch.source.offset.get(), branch.kind),
                (CODE, ReferenceKind::Branch)
            );
            assert_eq!(relocation.source.offset.get(), SLOT);
            assert!(
                matches!(relocation.kind, ReferenceKind::Relocation { record } if record.offset.get() == RELOCATION as u64)
            );

            scan(
                &mut editor,
                ReferenceScope::Image,
                DATA,
                ReferenceListProgress::Complete,
            );
            let [adr] = editor.reference_list().unwrap().hits() else {
                panic!("expected only ADR");
            };
            assert_eq!(
                (adr.source.offset.get(), adr.kind),
                (ADR, ReferenceKind::PcRelative)
            );

            editor
                .dispatch(Command::SelectFileBlock(FileRange {
                    offset: FileOffset::new(DATA),
                    len: BAD_BRANCH - DATA,
                }))
                .unwrap();
            scan(
                &mut editor,
                ReferenceScope::Selection,
                DESTINATION,
                ReferenceListProgress::Complete,
            );
            let list = editor.reference_list().unwrap();
            assert!(list.query().source_modes().is_empty());
            assert_eq!(list.query().source_profile_label(), "data only");
            assert_eq!(list.query().classes(), "Relocation");
            assert_eq!(list.hits().len(), 1);
            assert_eq!(list.hits()[0].source.offset.get(), SLOT);
            editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
            assert_eq!(
                (editor.mode(), editor.cursor()),
                (ViewMode::Hex, FileOffset::new(SLOT))
            );
            editor.dispatch(Command::ReturnNavigation).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(DESTINATION));
            cases += 1;
        }
    }
    cases
}

pub(super) fn check_mapping_changes() -> usize {
    let mut cases = 0;
    for big in [false, true] {
        let mut changed = editor(file(big, 2));
        changed.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        scan(
            &mut changed,
            ReferenceScope::Image,
            DESTINATION,
            ReferenceListProgress::Complete,
        );
        changed.dispatch(Command::BeginEdit).unwrap();
        // Keep the address checked but change the data marker to a code marker.
        changed
            .document_mut()
            .overwrite(FileOffset::new((STRINGS + 5) as u64), b"x")
            .unwrap();
        assert!(changed.reference_list().is_none());
        go(&mut changed, DATA);
        assert_eq!(
            changed.code_rows(1).unwrap()[0].instruction.status,
            DecodeStatus::Decoded
        );
        changed.dispatch(Command::Undo).unwrap();
        assert_eq!(
            changed.code_rows(1).unwrap()[0].instruction.status,
            DecodeStatus::Data
        );
        // The cursor returns to the byte where the edit began.
        changed.dispatch(Command::DiscardEdit).unwrap();
        go(&mut changed, DATA);
        changed
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::Aarch64)))
            .unwrap();
        assert_eq!(
            changed.code_rows(1).unwrap()[0].instruction.status,
            DecodeStatus::Decoded
        );
        changed.dispatch(Command::SetDecodeMode(None)).unwrap();
        assert_eq!(
            changed.code_rows(1).unwrap()[0].instruction.status,
            DecodeStatus::Data
        );

        let mut split = file(big, 2);
        // A data marker has byte alignment and can split an apparent word.
        put(&mut split, SYMBOLS + 48 + 8, ARM64_BASE + 2, 8, big);
        put(&mut split, BAD_BRANCH as usize, 0x17ff_fffc, 4, false); // b #-16
        let mut split = self::editor(split);
        split.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        go(&mut split, CODE);
        let rows = split.code_rows(1).unwrap();
        assert_eq!(rows[0].instruction.status, DecodeStatus::Truncated);
        assert_eq!(rows[0].instruction.bytes(), &[5, 0]);
        go(&mut split, BAD_BRANCH);
        assert!(split.code_rows(1).unwrap()[0].branch_number.is_none());
        scan(
            &mut split,
            ReferenceScope::Image,
            CODE,
            ReferenceListProgress::Complete,
        );
        assert!(split.reference_list().unwrap().hits().is_empty());
        cases += 1;

        for (at, value, width) in [
            (SECTIONS + 128 + 56, 8, 8),
            (SYMBOLS + 72 + 8, ARM64_BASE + 17, 8),
            (SYMBOLS + 48 + 6, 0, 2),
        ] {
            let mut malformed = file(big, 2);
            put(&mut malformed, at, value, width, big);
            let mut editor = self::editor(malformed);
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            scan(
                &mut editor,
                ReferenceScope::Image,
                DESTINATION,
                ReferenceListProgress::Incomplete,
            );
            let list = editor.reference_list().unwrap();
            assert_eq!(
                list.incomplete_reason(),
                Some("Incomplete AArch64 ELF mapping symbols")
            );
            assert!(list.query().source_modes().is_empty());
            assert_eq!(list.hits().len(), 1);
            assert!(matches!(
                list.hits()[0].kind,
                ReferenceKind::Relocation { .. }
            ));
            go(&mut editor, CODE);
            assert!(editor.code_rows(1).unwrap()[0].branch_number.is_none());
            go(&mut editor, DATA);
            editor.dispatch(Command::FindReferences).unwrap();
            let terminal = (0..512).find_map(|_| match editor.step_search(3) {
                Ok(Some(hiewbie_core::SearchProgress::Pending { .. })) => None,
                result => Some(result),
            });
            assert!(matches!(
                terminal,
                Some(Err(hiewbie_core::Error::ReferenceAarch64MappingsIncomplete))
            ));
            assert_eq!(editor.cursor(), FileOffset::new(DATA));
            cases += 1;
        }

        let mut stripped = file(big, 2);
        stripped[40..48].fill(0);
        stripped[60..62].fill(0);
        let mut editor = self::editor(stripped);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        scan(
            &mut editor,
            ReferenceScope::Image,
            DESTINATION,
            ReferenceListProgress::Complete,
        );
        assert!(editor.symbols().is_none());
        let list = editor.reference_list().unwrap();
        assert_eq!(list.query().source_modes(), &[DecodeMode::Aarch64]);
        assert!(
            list.hits()
                .iter()
                .any(|hit| hit.source.offset.get() == DATA)
        );
        let mut malformed = file(big, 2);
        malformed[60..62].fill(0); // Keep e_shoff and declare an invalid extended count.
        let mut editor = self::editor(malformed);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        scan(
            &mut editor,
            ReferenceScope::Image,
            DESTINATION,
            ReferenceListProgress::Incomplete,
        );
        let list = editor.reference_list().unwrap();
        assert_eq!(
            list.incomplete_reason(),
            Some("Incomplete AArch64 ELF mapping symbols")
        );
        assert!(list.query().source_modes().is_empty());
        cases += 3;
    }
    cases
}

// Add an ordinary static symbol inventory without moving the existing mapping
// symbols, code, relocation slot, or section directory.
fn with_ordinary_symbols(big: bool) -> Vec<u8> {
    const ORDINARY: u64 = 400;
    const NAME: &[u8] = b"ordinary\0";
    let mut bytes = file(big, 2);
    let symbols_at = bytes.len();
    bytes.extend_from_within(SYMBOLS..SYMBOLS + 96);
    let entry = bytes.len();
    bytes.resize(entry + ORDINARY as usize * 24, 0);
    let strings_at = bytes.len();
    let original_names = b"\0$x\0$d.literal\0$x.resume\0";
    bytes.extend_from_slice(original_names);
    bytes.extend_from_slice(NAME);
    for index in 0..ORDINARY as usize {
        let at = entry + index * 24;
        put(&mut bytes, at, original_names.len() as u64, 4, big);
        bytes[at + 4] = 0x10; // STB_GLOBAL | STT_NOTYPE
        put(&mut bytes, at + 6, 1, 2, big);
        put(&mut bytes, at + 8, ARM64_BASE, 8, big);
    }
    let section_at = SECTIONS + 2 * 64;
    put(&mut bytes, section_at + 24, symbols_at as u64, 8, big);
    put(&mut bytes, section_at + 32, (4 + ORDINARY) * 24, 8, big);
    let section_at = SECTIONS + 3 * 64;
    put(&mut bytes, section_at + 24, strings_at as u64, 8, big);
    put(
        &mut bytes,
        section_at + 32,
        (original_names.len() + NAME.len()) as u64,
        8,
        big,
    );
    bytes
}

struct CountedSource {
    source: MemorySource,
    read: usize,
}

impl ByteSource for CountedSource {
    fn len(&self) -> u64 {
        self.source.len()
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
        let count = self.source.read_at(offset, out)?;
        self.read += count;
        Ok(count)
    }
}

pub(super) fn check_bounded_instruction_search_preparation() -> usize {
    const BUDGET: usize = 3;
    for big in [false, true] {
        let document = Document::new(CountedSource {
            source: MemorySource::new(with_ordinary_symbols(big)),
            read: 0,
        });
        let mut editor = Editor::new(document, false);
        let inline = FileOffset::new(DATA);
        editor.dispatch(Command::Goto(inline)).unwrap();
        editor.start_search(SearchRequest::bytes(vec![4, 0, 0, 0x14]).unwrap());
        assert_eq!(
            editor.step_search(8).unwrap(),
            Some(SearchProgress::Found(inline))
        );
        editor.refresh_analysis();
        let before = editor.document().source().read;
        let request = editor
            .instruction_search_request(
                &[InstructionSearchPart {
                    source: "ret".into(),
                    candidate: 0,
                }],
                DecodeMode::Aarch64,
                InstructionSearchStep::Command,
            )
            .unwrap();
        editor.start_search(request.clone());
        assert_eq!(editor.document().source().read, before);
        assert_eq!(
            editor.step_search(BUDGET).unwrap(),
            Some(SearchProgress::Pending { next: inline })
        );
        assert!(editor.instruction_search_preparation_bytes_read().is_some());
        assert!(editor.document().source().read - before <= BUDGET);
        editor.cancel_search();
        assert_eq!(editor.instruction_search_preparation_bytes_read(), None);
        assert_eq!(editor.cursor(), inline);
        assert_eq!(editor.last_search_hit(), Some(inline));

        editor.start_search(request);
        let result = (0..8192).find_map(|_| {
            let before = editor.document().source().read;
            let progress = editor.step_search(BUDGET).unwrap().unwrap();
            assert!(editor.document().source().read - before <= BUDGET);
            (!matches!(progress, SearchProgress::Pending { .. })).then_some(progress)
        });
        assert_eq!(
            result,
            Some(SearchProgress::Found(FileOffset::new(DESTINATION)))
        );
        assert!(!editor.document().is_dirty());
    }
    2
}

pub(super) fn check_bounded_preparation() -> usize {
    const BUDGET: usize = 3;
    for big in [false, true] {
        for list in [false, true] {
            let document = Document::new(CountedSource {
                source: MemorySource::new(with_ordinary_symbols(big)),
                read: 0,
            });
            let mut editor = Editor::new(document, false);
            let target = FileOffset::new(DESTINATION);
            editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
            editor.dispatch(Command::Goto(target)).unwrap();
            editor.refresh_analysis();
            let command = if list {
                Command::OpenReferenceList {
                    scope: Some(ReferenceScope::Image),
                    raw_pointers: Some(false),
                }
            } else {
                Command::FindReferences
            };
            for _ in 0..2 {
                let before = editor.document().source().read;
                editor.dispatch(command).unwrap();
                assert_eq!(
                    editor.document().source().read - before,
                    0,
                    "opening read metadata; big={big}, list={list}"
                );
                assert!(editor.symbols().is_none());
                for _ in 0..3 {
                    let before = editor.document().source().read;
                    if list {
                        assert_eq!(
                            editor.step_reference_list(BUDGET).unwrap(),
                            ReferenceListProgress::Scanning
                        );
                        assert!(editor.reference_list().unwrap().hits().is_empty());
                    } else {
                        assert!(matches!(
                            editor.step_search(BUDGET).unwrap(),
                            Some(SearchProgress::Pending { .. })
                        ));
                        assert!(editor.reference_hit().is_none());
                    }
                    let actual = editor.document().source().read - before;
                    assert!(
                        actual <= BUDGET,
                        "read {actual} bytes with a budget of {BUDGET}"
                    );
                    assert!(editor.reference_preparation_bytes_read().is_some());
                }
                if list {
                    editor.dispatch(Command::CloseReferenceList).unwrap();
                    assert!(editor.reference_list().is_none());
                } else {
                    editor.cancel_search();
                    assert!(!editor.is_searching_references());
                }
                assert!(editor.reference_preparation_bytes_read().is_none());
                assert_eq!(editor.cursor(), target);
            }
            editor.dispatch(command).unwrap();
            if list {
                assert_eq!(
                    editor.step_reference_list(BUDGET).unwrap(),
                    ReferenceListProgress::Scanning
                );
            } else {
                assert!(matches!(
                    editor.step_search(BUDGET).unwrap(),
                    Some(SearchProgress::Pending { .. })
                ));
            }
            let ordinary_name = editor.document().len() - 2;
            editor
                .document_mut()
                .overwrite(FileOffset::new(ordinary_name), b"e")
                .unwrap();
            if list {
                assert!(editor.reference_list().is_none());
                assert!(editor.step_reference_list(BUDGET).is_err());
                editor.dispatch(Command::CloseReferenceList).unwrap();
            } else {
                assert!(editor.step_search(BUDGET).is_err());
                assert!(editor.reference_hit().is_none());
            }
            assert_eq!(editor.cursor(), target);
            editor.refresh_analysis();
            editor.dispatch(command).unwrap();
            if list {
                let finished = (0..4096)
                    .map(|_| editor.step_reference_list(64).unwrap())
                    .find(|progress| *progress != ReferenceListProgress::Scanning);
                assert_eq!(finished, Some(ReferenceListProgress::Complete));
                let hits = editor.reference_list().unwrap().hits();
                assert_eq!(hits.len(), 2);
                assert_eq!(hits[0].source.offset, FileOffset::new(CODE));
                assert_eq!(hits[1].source.offset, FileOffset::new(SLOT));
            } else {
                for (offset, start) in [(CODE, None), (SLOT, Some(Command::NextReference))] {
                    if let Some(start) = start {
                        editor.dispatch(start).unwrap();
                    }
                    let hit = (0..4096).find_map(|_| match editor.step_search(64).unwrap() {
                        Some(SearchProgress::Pending { .. }) => None,
                        result => Some(result),
                    });
                    assert_eq!(
                        hit,
                        Some(Some(SearchProgress::Found(FileOffset::new(offset))))
                    );
                }
            }
        }
    }
    4
}

// A single stored DEFLATE block with its zlib header and Adler-32 trailer.
fn zlib_stored(input: &[u8]) -> Vec<u8> {
    let len = u16::try_from(input.len()).unwrap();
    let mut bytes = vec![0x78, 0x01, 0x01];
    bytes.extend(len.to_le_bytes());
    bytes.extend((!len).to_le_bytes());
    bytes.extend_from_slice(input);
    let (a, b) = input.iter().fold((1_u32, 0_u32), |(a, b), &byte| {
        let a = (a + u32::from(byte)) % 65521;
        (a, (b + a) % 65521)
    });
    bytes.extend(((b << 16) | a).to_be_bytes());
    bytes
}

fn file_with_compressed_symbols(big: bool, legacy: bool) -> Vec<u8> {
    let mut bytes = file(big, 2);
    let symbols = zlib_stored(&bytes[SYMBOLS..SYMBOLS + 96]);
    let strings_len = b"\0$x\0$d.literal\0$x.resume\0".len();
    let strings = zlib_stored(&bytes[STRINGS..STRINGS + strings_len]);
    if legacy {
        let name_index = 5;
        let headers = SECTIONS + (name_index + 1) * 64;
        bytes.resize(headers, 0);
        let names = b"\0.zdebug_symbols\0.zdebug_strings\0";
        bytes.extend_from_slice(names);
        put(&mut bytes, 60, (name_index + 1) as u64, 2, big);
        put(&mut bytes, 62, name_index as u64, 2, big);
        let names_section = SECTIONS + name_index * 64;
        put(&mut bytes, names_section + 4, 3, 4, big);
        put(&mut bytes, names_section + 24, headers as u64, 8, big);
        put(&mut bytes, names_section + 32, names.len() as u64, 8, big);
    }
    for (index, (encoded, size, name)) in [(symbols, 96, 1), (strings, strings_len, 17)]
        .into_iter()
        .enumerate()
    {
        let section = SECTIONS + (index + 2) * 64;
        let at = bytes.len();
        if legacy {
            put(&mut bytes, section, name, 4, big);
            bytes.extend_from_slice(b"ZLIB");
            bytes.extend((size as u64).to_be_bytes());
        } else {
            put(&mut bytes, section + 8, 0x800, 8, big);
            bytes.resize(at + 24, 0);
            put(&mut bytes, at, 1, 4, big);
            put(&mut bytes, at + 8, size as u64, 8, big);
            put(&mut bytes, at + 16, 1, 8, big);
        }
        bytes.extend(encoded);
        let len = bytes.len() - at;
        put(&mut bytes, section + 24, at as u64, 8, big);
        put(&mut bytes, section + 32, len as u64, 8, big);
    }
    bytes
}

pub(super) fn check_bounded_compressed_preparation() -> usize {
    for big in [false, true] {
        for legacy in [false, true] {
            let document = Document::new(CountedSource {
                source: MemorySource::new(file_with_compressed_symbols(big, legacy)),
                read: 0,
            });
            let mut editor = Editor::new(document, false);
            editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
            editor
                .dispatch(Command::Goto(FileOffset::new(DESTINATION)))
                .unwrap();
            editor.refresh_analysis();
            let before = editor.document().source().read;
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: Some(ReferenceScope::Image),
                    raw_pointers: Some(false),
                })
                .unwrap();
            assert_eq!(editor.document().source().read, before);
            let mut finished = None;
            for _ in 0..2048 {
                let before = editor.document().source().read;
                let progress = editor.step_reference_list(3).unwrap();
                if editor.reference_preparation_bytes_read().is_some() {
                    assert!(editor.document().source().read - before <= 3);
                }
                if progress != ReferenceListProgress::Scanning {
                    finished = Some(progress);
                    break;
                }
            }
            assert_eq!(
                finished,
                Some(ReferenceListProgress::Complete),
                "big={big}, legacy={legacy}"
            );
            let list = editor.reference_list().unwrap();
            assert_eq!(
                list.hits()
                    .iter()
                    .map(|hit| hit.source.offset.get())
                    .collect::<Vec<_>>(),
                [CODE, SLOT]
            );
            assert!(editor.symbols().is_none());
        }
    }
    4
}

/// Arm core notes never reach `$d` data, keep four-byte rows and leave
/// every PC-relative field to the decoder, in both ELF byte orders.
pub(super) fn check_cpu_notes() -> usize {
    let mut cases = 0;
    let profile = |cpu: &str| Some(cpu.parse::<CpuProfile>().unwrap());
    let unnoted = |row: &hiewbie_core::CodeRow| {
        let mut instruction = row.instruction.clone();
        instruction.cpu_note = None;
        (
            row.offset,
            row.mode,
            row.branch_number,
            row.operand,
            instruction,
        )
    };
    for big in [false, true] {
        let mut bytes = file(big, 2);
        put(&mut bytes, DATA as usize, 0xd503_233f, 4, false); // paciasp as data
        put(&mut bytes, DESTINATION as usize, 0xd503_245f, 4, false); // bti c
        let rows = |cpu: Option<CpuProfile>| {
            let mut editor = editor(bytes.clone());
            editor.dispatch(Command::SetCpuProfile(cpu)).unwrap();
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            go(&mut editor, CODE);
            let mut rows = editor.code_rows(16).unwrap();
            rows.retain(|row| row.offset.get() < CODE + 0x1c);
            rows
        };
        let plain = rows(None);
        for (cpu, noted) in [("cortex-a53-r0p4", true), ("cortex-a710-r2p1", false)] {
            let rows = rows(profile(cpu));
            assert_eq!(rows.len(), plain.len());
            for (row, plain) in rows.iter().zip(&plain) {
                assert_eq!(unnoted(row), unnoted(plain), "{cpu} big={big}");
                let expected =
                    (noted && row.offset == FileOffset::new(DESTINATION)).then_some("A64-BTI-HINT");
                assert_eq!(row.instruction.cpu_note.map(|note| note.entry), expected);
            }
            let data = rows
                .iter()
                .find(|row| row.offset == FileOffset::new(DATA))
                .unwrap();
            assert_eq!(data.instruction.status, DecodeStatus::Data);
            assert_eq!(data.instruction.bytes(), &[0x3f, 0x23, 0x03, 0xd5]);
            cases += 1;
        }
    }
    // Move the code so that ADRP x1 sits at page offset 0xff8.
    let base = ARM64_BASE - 0xc;
    for big in [false, true] {
        let mut bytes = arm64_elf(big);
        for at in [24, 80, 88] {
            put(&mut bytes, at, base, 8, big);
        }
        let rows = |cpu: Option<CpuProfile>| {
            let mut editor = editor(bytes.clone());
            editor.dispatch(Command::SetCpuProfile(cpu)).unwrap();
            editor.dispatch(Command::GotoEntry).unwrap();
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            assert_eq!(editor.decode_context().endian, Endian::Little);
            editor.code_rows(7).unwrap()
        };
        let plain = rows(None);
        assert_eq!(plain[1].instruction.text, "adrp x1, 0x140001000");
        for (cpu, affected) in [
            ("cortex-a53-r0p4", true),
            ("cortex-a53-r1p0", false),
            ("cortex-a710-r2p0", false),
        ] {
            let rows = rows(profile(cpu));
            for (index, (row, plain)) in rows.iter().zip(&plain).enumerate() {
                assert_eq!(row.offset.get(), CODE + 4 * index as u64);
                assert_eq!(unnoted(row), unnoted(plain), "{cpu} big={big}");
                let expected = (affected && index == 1).then_some("A53-843419");
                assert_eq!(
                    row.instruction.cpu_note.map(|note| note.entry),
                    expected,
                    "{cpu}"
                );
            }
            cases += 1;
        }
    }
    cases
}
