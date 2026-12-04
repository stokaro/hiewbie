//! Generated 32- and 64-bit Mach-O command tables with damaged segments.

use hiewbie_core::formats::{AddressError, Endian, StructureStatus, VirtualAddress};
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ReferenceKind, ReferenceListProgress,
    ReferenceScope, ViewMode,
};

const ENTRY: u64 = 0x500;
const CODE_VA: u64 = 0x1500;

fn push(out: &mut Vec<u8>, value: u64, width: usize, big: bool) {
    let mut encoded = value.to_le_bytes();
    if big {
        encoded[..width].reverse();
    }
    out.extend_from_slice(&encoded[..width]);
}

fn segment(
    name: &[u8],
    width: usize,
    big: bool,
    address: u64,
    offset: u64,
    length: u64,
    protection: u64,
) -> Vec<u8> {
    let header_size = if width == 8 { 72 } else { 56 };
    let mut command = Vec::new();
    push(&mut command, if width == 8 { 0x19 } else { 1 }, 4, big);
    push(&mut command, header_size, 4, big);
    command.extend_from_slice(name);
    command.resize(24, 0);
    for value in [address, length, offset, length] {
        push(&mut command, value, width, big);
    }
    for value in [protection, protection, 0, 0] {
        push(&mut command, value, 4, big);
    }
    command
}

pub fn check() -> usize {
    let mut cases = 0;
    for width in [4, 8] {
        for big in [false, true] {
            for short in [false, true] {
                let mut commands = segment(b"__TEXT", width, big, 0x1000, 0, 0x800, 5);
                let header_size = if width == 8 { 32 } else { 28 };
                let damaged_at = header_size + commands.len();
                let damaged_width = if short { width } else { 12 - width };
                let mut damaged = segment(b"__DATA", damaged_width, big, 0x3000, 0x900, 0x40, 3);
                if short {
                    damaged.truncate(damaged.len() - 8);
                    let mut size = Vec::new();
                    push(&mut size, damaged.len() as u64, 4, big);
                    damaged[4..8].copy_from_slice(&size);
                }
                let good = segment(b"__SAFE", width, big, 0x5000, 0xb00, 0x40, 3);
                commands.extend_from_slice(&damaged);
                commands.extend(segment(b"__A", width, big, 0x3010, 0x980, 0x50, 5));
                commands.extend(segment(b"__B", width, big, 0x4000, 0x9c0, 0x40, 5));
                commands.extend(good);
                for (value, field_width) in [(0x8000_0028, 4), (24, 4), (ENTRY, 8), (0, 8)] {
                    push(&mut commands, value, field_width, big);
                }
                let mut image = Vec::new();
                for value in [
                    if width == 8 { 0xfeed_facf } else { 0xfeed_face },
                    if width == 8 { 0x0100_0007 } else { 7 },
                    3,
                    2,
                    6,
                    commands.len() as u64,
                    0,
                ] {
                    push(&mut image, value, 4, big);
                }
                image.resize(header_size, 0);
                image.extend(commands);
                image.resize(0xb40, 0x90);
                image[ENTRY as usize..ENTRY as usize + 2].copy_from_slice(&[0xeb, 2]);
                for (offset, address) in [(0x980, 0x3010i32), (0x9c0, 0x4000)] {
                    image[offset] = 0xe9;
                    let delta = CODE_VA as i32 + 4 - (address + 5);
                    image[offset + 1..offset + 5].copy_from_slice(&delta.to_le_bytes());
                }

                let mut editor = Editor::new(Document::new(MemorySource::new(image)), false);
                editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
                // The synthetic big-endian metadata still contains x86 instructions.
                editor
                    .dispatch(Command::SetEndian(Some(Endian::Little)))
                    .unwrap();
                editor.dispatch(Command::GotoEntry).unwrap();
                let origin = FileOffset::new(ENTRY);
                assert_eq!(editor.cursor(), origin);
                let executable = editor.executable().unwrap();
                assert_eq!(
                    executable
                        .regions
                        .iter()
                        .map(|region| region.name.as_str())
                        .collect::<Vec<_>>(),
                    ["__TEXT", "__SAFE"],
                );
                for address in [0x3000, 0x3010, 0x4000] {
                    assert_eq!(
                        executable.va_to_file(VirtualAddress::new(address)),
                        Err(AddressError::Unmapped),
                    );
                }
                assert!(executable.file_layout().unwrap().inventory_incomplete());
                let (index, record) = executable
                    .records
                    .iter()
                    .enumerate()
                    .find(|(_, record)| record.record.offset.get() == damaged_at as u64)
                    .unwrap();
                assert_eq!(record.status, StructureStatus::Unsupported);
                assert_eq!(record.record.len, damaged.len() as u64);
                assert_eq!(record.target, None);
                let detail = if short {
                    "segment command is too short"
                } else {
                    "widths disagree"
                };
                assert!(record.detail.contains(detail), "{}", record.detail);
                let fields = executable
                    .fields
                    .iter()
                    .filter(|field| field.name.starts_with("Segment[1]."));
                for field in fields {
                    assert!(
                        field.range.offset.get() + field.range.len
                            <= (damaged_at + damaged.len()) as u64
                    );
                }
                let stored_size = executable
                    .fields
                    .iter()
                    .find(|field| field.name == "Segment[1].FileSize")
                    .unwrap();
                assert_eq!(
                    stored_size.range.offset.get() as usize,
                    damaged_at + 24 + 3 * damaged_width
                );
                assert_eq!(stored_size.range.len as usize, damaged_width);
                assert_eq!(stored_size.value, 0x40);
                assert_eq!(
                    executable
                        .fields
                        .iter()
                        .any(|field| field.name == "Segment[1].Flags"),
                    !short,
                );

                let record = executable.structure_ref(index).unwrap();
                let history = editor.navigation_order();
                assert!(editor.dispatch(Command::GotoStructure(record)).is_err());
                assert_eq!(editor.cursor(), origin);
                assert_eq!(editor.navigation_order(), history);
                editor
                    .dispatch(Command::GotoStructureRecord(record))
                    .unwrap();
                assert_eq!(editor.cursor().get() as usize, damaged_at);

                editor
                    .dispatch(Command::Goto(FileOffset::new(ENTRY + 4)))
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
                assert_eq!(hits[0].kind, ReferenceKind::Branch);
                assert_eq!(hits[0].source.offset, origin);
                assert_eq!(hits[0].bytes(), &[0xeb, 2]);
                editor.dispatch(Command::CloseReferenceList).unwrap();

                let kind_byte = damaged_at + if big { 3 } else { 0 };
                editor
                    .document_mut()
                    .overwrite(FileOffset::new(kind_byte as u64), &[0x7f])
                    .unwrap();
                let error = editor
                    .dispatch(Command::GotoStructureRecord(record))
                    .unwrap_err();
                assert!(error.to_string().contains("stale"), "{error}");
                assert_eq!(editor.executable().unwrap().regions.len(), 4);
                assert!(editor.document_mut().undo().unwrap());
                editor.dispatch(Command::GotoEntry).unwrap();
                assert_eq!(editor.executable().unwrap().regions.len(), 2);
                assert!(!editor.document().is_dirty());
                cases += 1;
            }
        }
    }
    cases
}
