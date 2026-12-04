//! Shared ELF64 mapping-symbol checks for native and WASM replay.

use hiewbie_core::formats::{Endian, FileRange};
use hiewbie_core::instructions::{DecodeMode, DecodeStatus};
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ReferenceKind, ReferenceListProgress,
    ReferenceScope, ViewMode,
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
        changed.dispatch(Command::DiscardEdit).unwrap();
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
