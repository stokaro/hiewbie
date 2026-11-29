use super::*;
use crate::{Command, Editor, MemorySource};

#[path = "../../../../tests/fixtures/pe_directories.rs"]
mod fixture;

fn parse(bytes: Vec<u8>) -> Executable {
    inspect(&mut Document::new(MemorySource::new(bytes)), None)
        .unwrap()
        .unwrap()
}

fn record<'a>(image: &'a Executable, prefix: &str) -> &'a StructureRecord {
    image
        .records
        .iter()
        .find(|row| row.name.starts_with(prefix))
        .unwrap()
}

fn range(offset: u64, len: u64) -> FileRange {
    FileRange {
        offset: FileOffset::new(offset),
        len,
    }
}

#[test]
fn pe_directories_preserve_named_ordinal_duplicate_and_language_paths() {
    let image = parse(fixture::sample(0x14c));
    assert_eq!(image.format, BinaryFormat::Pe32);
    let leaves: Vec<_> = image
        .records
        .iter()
        .filter(|row| row.name.starts_with("PE.ResourceData"))
        .collect();
    assert_eq!(leaves.len(), 4);
    assert_eq!(
        leaves[0].name,
        "PE.ResourceData type #10 / name \"Café\" / language #1033"
    );
    assert_eq!(leaves[0].name, leaves[1].name);
    assert_eq!(leaves[0].record, range(0x360, 16));
    assert_eq!(leaves[1].record, range(0x370, 16));
    assert_eq!(leaves[0].target, Some(range(0x500, 4)));
    assert_eq!(leaves[1].target, Some(range(0x504, 2)));
    assert!(leaves[0].detail.contains("code page 1200"));
    assert!(leaves[2].name.contains("name #7 / language #1033"));
    assert_eq!(leaves[2].target, leaves[0].target);

    for (name, offset, length) in [
        ("PE.Directory[3] Exception", 0x4b8, 12),
        ("PE.Directory[9] TLS", 0x490, 24),
        ("PE.Directory[10] LoadConfiguration", 0x4d0, 16),
        ("PE.Directory[16] Unknown", 0x4e0, 4),
    ] {
        let row = record(&image, name);
        assert_eq!(row.status, StructureStatus::Unsupported);
        assert_eq!(row.target, Some(range(offset, length)));
    }
    assert!(
        record(&image, "PE.Directory[8]")
            .detail
            .contains("global pointer RVA has no range")
    );
    assert_eq!(record(&image, "PE.Directory[0]").target, None);
}

#[test]
fn pe_directories_distinguish_relocation_widths_file_only_certificates_and_debug() {
    for machine in [0x14c, 0x8664, 0x1c0, 0x1c4, 0xaa64] {
        let image = parse(fixture::sample(machine));
        assert_eq!(
            record(&image, "PE.Relocation[0:0]").target,
            Some(range(0x510, 4))
        );
        let paired = record(&image, "PE.Relocation[0:1]");
        assert_eq!(paired.record, range(0x40a, 4));
        assert_eq!(paired.target, Some(range(0x514, 2)));
        assert!(paired.detail.contains("0xFEDC"));
        assert_eq!(
            record(&image, "PE.Relocation[0:3]").target,
            matches!(machine, 0x1c0 | 0x1c4).then_some(range(0x518, 8))
        );
        assert_eq!(
            record(&image, "PE.Relocation[0:4]").target,
            (machine == 0x1c4).then_some(range(0x520, 8))
        );
        assert_eq!(
            record(&image, "PE.Relocation[0:5]").target,
            Some(range(0x528, 8))
        );
        let zero_fill = record(&image, "PE.Relocation[0:6]");
        assert_eq!(zero_fill.target, None);
        assert!(zero_fill.detail.contains("zero-fill"));
        assert_eq!(record(&image, "PE.Relocation[0:7]").target, None);

        let security = record(&image, "PE.Directory[4]");
        assert_eq!(security.target, Some(range(0x780, 32)));
        assert!(security.detail.contains("file offset"));
        assert_eq!(
            image.file_to_va(FileOffset::new(0x780)),
            Err(AddressError::Unmapped)
        );
        assert_eq!(
            record(&image, "PE.Certificate[0]").target,
            Some(range(0x788, 4))
        );
        assert_eq!(record(&image, "PE.Certificate[1]").record, range(0x790, 8));
        let debug = record(&image, "PE.Debug[0]");
        assert_eq!(debug.target, Some(range(0x760, 4)));
        assert_eq!(debug.record, range(0x450, 28));
        assert!(record(&image, "PE.Debug[1]").detail.contains("disagree"));
        assert_eq!(record(&image, "PE.Debug[1]").target, None);
    }
}

#[test]
fn pe_directory_damage_preserves_raw_records_and_other_directories() {
    for (at, value, text) in [
        (0x314, 0x8000_0000, "cycle"),
        (0x354, 0x8000_0080, "three levels"),
        (0x354, 0x100, "resource metadata exceeds"),
        (0x30c, 0xffff_0000, "table entries"),
        (0x390, 65, "resource UTF-16 name units"),
        (0x404, 0, "invalid PE relocation block size"),
        (0x780, 7, "certificate length"),
    ] {
        let mut bytes = fixture::sample(0x14c);
        fixture::dword(&mut bytes, at, value);
        let image = parse(bytes);
        let index = match at {
            0x404 => 5,
            0x780 => 4,
            _ => 2,
        };
        let row = record(&image, &format!("PE.Directory[{index}]"));
        assert_eq!(row.status, StructureStatus::Unsupported);
        assert!(row.target.is_some());
        assert!(row.detail.contains(text), "{}", row.detail);
        assert_eq!(image.entry, Some(VirtualAddress::new(0x401000)));
        assert_eq!(record(&image, "PE.Debug[0]").target, Some(range(0x760, 4)));
    }
    let mut end = fixture::sample(0x14c);
    fixture::dword(&mut end, 0x98 + 96 + 4 * 8, 0x7f8);
    let image = parse(end);
    assert!(
        record(&image, "PE.Directory[4]")
            .detail
            .contains("exceeds the file")
    );
    assert_eq!(record(&image, "PE.Directory[4]").target, None);
}

#[test]
fn overlapping_middle_and_stale_generation_cannot_invent_pe_targets() {
    let mut bytes = fixture::sample(0x14c);
    fixture::word(&mut bytes, 0x86, 2);
    let second = 0x98 + 96 + 17 * 8 + 40;
    for (offset, value) in [(8, 1), (12, 0x1301), (16, 1), (20, 0x740)] {
        fixture::dword(&mut bytes, second + offset, value);
    }
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.refresh_analysis();
    let image = editor.executable().unwrap();
    let (index, row) = image
        .records
        .iter()
        .enumerate()
        .find(|(_, row)| row.name.starts_with("PE.ResourceData"))
        .unwrap();
    assert!(row.detail.contains("ambiguous"));
    assert_eq!(row.target, None);
    let selected = image.structure_ref(index).unwrap();
    assert!(editor.dispatch(Command::GotoStructure(selected)).is_err());
    assert_eq!(editor.cursor(), FileOffset::new(0));
    editor
        .dispatch(Command::GotoStructureRecord(selected))
        .unwrap();
    assert_eq!(editor.cursor().get(), 0x360);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(4)).unwrap();
    assert!(
        editor
            .dispatch(Command::GotoStructureRecord(selected))
            .is_err()
    );
}
