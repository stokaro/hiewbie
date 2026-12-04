//! ELF32 and ELF64 with a damaged load, a chain of conflicting mappings,
//! independent code and data, and an intact dynamic table in the latter.
use hiewbie_core::formats::{
    AddressError, Endian, FileRange, FileRangeKind, ImageRange, StructureStatus, VirtualAddress,
};
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ReferenceKind, ReferenceListProgress,
    ReferenceScope, ViewMode,
};

const CODE: u64 = 0x200;
const CODE_VA: u64 = 0x401000;
const DATA: u64 = 0x440;
const DATA_VA: u64 = 0x409000;
const PAYLOAD: &[u8] = b"checked stored data";

fn put(bytes: &mut [u8], at: usize, n: usize, value: u64, endian: Endian) {
    let encoded = value.to_le_bytes();
    let dst = &mut bytes[at..at + n];
    dst.copy_from_slice(&encoded[..n]);
    if endian == Endian::Big {
        dst.reverse();
    }
}

struct LoadFixture {
    bytes: Vec<u8>,
    table: usize,
    stride: usize,
    instruction: [u8; 4],
}

fn fixture(bits: usize, endian: Endian) -> LoadFixture {
    let wide = bits == 64;
    let scalar = bits / 8;
    let (table, stride) = if wide { (64, 56) } else { (52, 32) };
    let mut bytes = vec![0; 0x490];
    bytes[..7].copy_from_slice(&[
        0x7f,
        b'E',
        b'L',
        b'F',
        if wide { 2 } else { 1 },
        if endian == Endian::Big { 2 } else { 1 },
        1,
    ]);
    for (at, width, value) in [
        (16, 2, 2),
        (18, 2, if wide { 183 } else { 40 }),
        (20, 4, 1),
        (24, scalar, CODE_VA),
        (24 + scalar, scalar, table as u64),
        (table - 12, 2, table as u64),
        (table - 10, 2, stride as u64),
        (table - 8, 2, 6),
    ] {
        put(&mut bytes, at, width, value, endian);
    }
    let dyn_len = 2 * scalar as u64;
    for (index, (kind, flags, offset, address, file_len, memory_len, alignment)) in [
        (1, 5, CODE, CODE_VA, 0x20, 0x40, 4),
        (1, 4, 0x300, 0x405000, 0x40, 0x40, 3),
        (1, 5, 0x380, 0x405020, 0x50, 0x50, 4),
        (1, 5, 0x3c0, 0x407000, 0x28, 0x28, 4),
        (1, 6, DATA, DATA_VA, 0x38, 0x40, 4),
        (2, 6, DATA + 0x20, DATA_VA + 0x20, dyn_len, dyn_len, 4),
    ]
    .into_iter()
    .enumerate()
    {
        let at = table + stride * index;
        put(&mut bytes, at, 4, kind, endian);
        put(&mut bytes, at + if wide { 4 } else { 24 }, 4, flags, endian);
        let start = at + if wide { 8 } else { 4 };
        for (index, value) in [offset, address, address, file_len, memory_len]
            .into_iter()
            .enumerate()
        {
            put(&mut bytes, start + index * scalar, scalar, value, endian);
        }
        put(&mut bytes, at + stride - scalar, scalar, alignment, endian);
    }
    for (offset, address) in [(CODE, CODE_VA), (0x380, 0x405020), (0x3c0, 0x407000)] {
        let target = (CODE_VA + 4) as i64;
        let pc = address as i64;
        let word = if wide {
            0x1400_0000 | (((target - pc) / 4) as u32 & 0x03ff_ffff)
        } else {
            0xea00_0000 | (((target - pc - 8) / 4) as u32 & 0x00ff_ffff)
        };
        let order = if wide { Endian::Little } else { endian };
        put(&mut bytes, offset as usize, 4, word as u64, order);
    }
    let instruction = bytes[CODE as usize..CODE as usize + 4].try_into().unwrap();
    bytes[DATA as usize..][..PAYLOAD.len()].copy_from_slice(PAYLOAD);
    LoadFixture {
        bytes,
        table,
        stride,
        instruction,
    }
}

pub fn check() -> usize {
    let mut cases = 0;
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            let input = fixture(bits, endian);
            let mut editor = Editor::new(Document::new(MemorySource::new(input.bytes)), false);
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            editor.dispatch(Command::GotoEntry).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(CODE));
            let image = editor.executable().unwrap();
            assert_eq!(
                image
                    .regions
                    .iter()
                    .map(|region| region.file.offset.get())
                    .collect::<Vec<_>>(),
                [CODE, DATA],
            );
            assert_eq!(
                image.va_to_file(VirtualAddress::new(DATA_VA)),
                Ok(FileOffset::new(DATA))
            );
            assert_eq!(
                image.va_to_file(VirtualAddress::new(DATA_VA + 0x38)),
                Err(AddressError::ZeroFill)
            );
            for (file, va) in [(0x300, 0x405000), (0x380, 0x405020), (0x3c0, 0x407000)] {
                assert_eq!(
                    image.file_to_va(FileOffset::new(file)),
                    Err(AddressError::Unmapped)
                );
                assert_eq!(
                    image.va_to_file(VirtualAddress::new(va)),
                    Err(AddressError::Unmapped)
                );
            }
            assert!(
                image
                    .records
                    .iter()
                    .any(|record| record.name.contains("DT_NULL"))
            );
            let layout = image.file_layout().unwrap();
            assert!(layout.inventory_incomplete());
            assert!(layout.ranges().contains(&ImageRange::File {
                range: FileRange {
                    offset: FileOffset::new(0x380),
                    len: 0x68
                },
                kind: FileRangeKind::DeclaredFileData,
            }));
            assert!(!layout.ranges().iter().any(|row| matches!(
                row,
                ImageRange::File {
                    kind: FileRangeKind::UnclaimedTail,
                    ..
                }
            )));

            let references = (1..=3)
                .map(|ordinal| {
                    let (at, record) = image
                        .records
                        .iter()
                        .enumerate()
                        .find(|(_, record)| record.name == format!("Program[{ordinal}]"))
                        .unwrap();
                    assert_eq!(
                        record.record.offset.get() as usize,
                        input.table + ordinal * input.stride
                    );
                    assert_eq!(record.status, StructureStatus::Unsupported);
                    assert!(record.target.is_none());
                    let reason = if ordinal == 1 {
                        "invalid alignment"
                    } else {
                        "overlaps an unavailable"
                    };
                    assert!(record.detail.contains(reason), "{}", record.detail);
                    image.structure_ref(at).unwrap()
                })
                .collect::<Vec<_>>();
            for (ordinal, selection) in (1..=3).zip(references.iter().copied()) {
                let origin = editor.cursor();
                let history = editor.navigation_order();
                assert!(editor.dispatch(Command::GotoStructure(selection)).is_err());
                assert_eq!(editor.cursor(), origin);
                assert_eq!(editor.navigation_order(), history);
                editor
                    .dispatch(Command::GotoStructureRecord(selection))
                    .unwrap();
                assert_eq!(
                    editor.cursor().get() as usize,
                    input.table + ordinal * input.stride
                );
                editor.dispatch(Command::ReturnNavigation).unwrap();
                assert_eq!(editor.cursor(), origin);
            }

            editor
                .dispatch(Command::Goto(FileOffset::new(CODE + 4)))
                .unwrap();
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: Some(ReferenceScope::Image),
                    raw_pointers: Some(false),
                })
                .unwrap();
            let progress = (0..256)
                .map(|_| editor.step_reference_list(64).unwrap())
                .find(|&progress| progress != ReferenceListProgress::Scanning);
            assert_eq!(progress, Some(ReferenceListProgress::Incomplete));
            let hits = editor.reference_list().unwrap().hits();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].source.offset, FileOffset::new(CODE));
            assert_eq!(hits[0].kind, ReferenceKind::Branch);
            assert_eq!(hits[0].bytes(), input.instruction);

            editor.dispatch(Command::CloseReferenceList).unwrap();
            let scalar = bits / 8;
            let alignment = input.table + 2 * input.stride - scalar;
            let low_byte = if endian == Endian::Big {
                alignment + scalar - 1
            } else {
                alignment
            };
            editor
                .document_mut()
                .overwrite(FileOffset::new(low_byte as u64), &[4])
                .unwrap();
            let error = editor
                .dispatch(Command::GotoStructureRecord(references[0]))
                .unwrap_err();
            assert!(error.to_string().contains("stale"), "{error}");
            let repaired = editor.executable().unwrap();
            assert_eq!(repaired.regions.len(), 5);
            assert_eq!(
                repaired.va_to_file(VirtualAddress::new(0x405000)),
                Ok(FileOffset::new(0x300))
            );
            assert_eq!(
                repaired.va_to_file(VirtualAddress::new(0x405020)),
                Err(AddressError::Ambiguous)
            );
            assert!(editor.document_mut().undo().unwrap());
            editor.dispatch(Command::GotoEntry).unwrap();
            assert_eq!(editor.executable().unwrap().regions.len(), 2);
            assert!(!editor.document().is_dirty());
            cases += 1;
        }
    }
    cases
}
