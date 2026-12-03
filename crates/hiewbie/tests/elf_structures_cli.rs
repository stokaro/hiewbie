//! ELF structure output and real native persistence use the same checked spans.

use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};

use hiewbie::file::{FileSource, save_document};
use hiewbie_core::formats::{FileRange, StructureRef};
use hiewbie_core::{Command as EditorCommand, Document, Editor, FileOffset};

#[path = "../../../tests/fixtures/elf_structures.rs"]
#[allow(dead_code)]
mod fixtures;

fn invoke(path: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .args(arguments)
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn text(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!output.stdout.contains(&0x1b));
    String::from_utf8(output.stdout).unwrap()
}

fn row<'a>(output: &'a str, name: &str) -> &'a str {
    let start = output
        .find(&format!(" | {name}\n"))
        .unwrap_or_else(|| panic!("missing {name}: {output}"));
    let remaining = &output[start..];
    &remaining[..remaining.find("\n  [").unwrap_or(remaining.len())]
}

fn selection(editor: &mut Editor<FileSource>, name: &str) -> StructureRef {
    editor.refresh_analysis();
    let image = editor.executable().unwrap();
    let index = image
        .records
        .iter()
        .position(|record| record.name == name)
        .unwrap();
    image.structure_ref(index).unwrap()
}

#[test]
fn elf_headers_and_records_in_all_profiles_separate_metadata_from_affected_bytes() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("sections.o");
    for (bits, big, format, record, target, symbol, section) in [
        (32, false, "ELF32", "0300+8", "0208+4", "0390+10", "0528+28"),
        (32, true, "ELF32", "0300+8", "0208+4", "0390+10", "0528+28"),
        (
            64, false, "ELF64", "0300+18", "0208+8", "0398+18", "0540+40",
        ),
        (64, true, "ELF64", "0300+18", "0208+8", "0398+18", "0540+40"),
    ] {
        let mut original = fixtures::elf(bits, big, 1);
        original[7..9].copy_from_slice(&[9, 3]);
        fs::write(&path, &original).unwrap();
        let headers = text(invoke(&path, &["--headers"]));
        assert!(headers.contains("ELF.OsAbi = 0x9; FO 0000000000000007+1"));
        assert!(headers.contains("ELF.AbiVersion = 0x3; FO 0000000000000008+1"));
        let section_stride = if bits == 64 {
            "ELF.SectionHeaderEntrySize = 0x40; FO 000000000000003A+2"
        } else {
            "ELF.SectionHeaderEntrySize = 0x28; FO 000000000000002E+2"
        };
        assert!(headers.contains(section_stride), "{headers}");
        assert!(
            headers.contains(&format!("Format: {format}\n")),
            "{headers}"
        );
        assert!(
            headers.contains("ELF.SectionHeaderCount = 0xA"),
            "{headers}"
        );
        let structures = text(invoke(&path, &["--structures", "--structure-page", "0"]));
        let relocation = row(&structures, "Relocation[3:0]");
        assert!(
            relocation.contains(&format!("Record: FO 000000000000{record}")),
            "{relocation}"
        );
        assert!(
            relocation.contains(&format!("Target: FO 000000000000{target}")),
            "{relocation}"
        );
        let reference = row(&structures, "Relocation[3:0].Symbol");
        assert!(
            reference.contains(&format!("Record: FO 000000000000{record}")),
            "{reference}"
        );
        assert!(
            reference.contains(&format!("Target: FO 000000000000{symbol}")),
            "{reference}"
        );
        assert!(
            row(&structures, "Section[1]").contains(&format!("Record: FO 000000000000{section}"))
        );
        assert!(row(&structures, "Relocation[3:1]").contains("Target: unavailable"));
        assert!(
            !invoke(&path, &["--structures", "--structure-page=1"])
                .status
                .success()
        );
        let bytes = text(invoke(&path, &["--dump", "--offset=0x208"]));
        assert!(bytes.contains("0000000000000208"));
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}

#[test]
fn linked_elf_reports_a_bad_section_table_while_retaining_program_and_raw_access() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("malformed-sections.elf");
    let mut original = fixtures::elf(64, true, 2);
    fixtures::put16(&mut original, 60, 100, true);
    fs::write(&path, &original).unwrap();

    let headers = text(invoke(&path, &["--headers"]));
    assert!(headers.contains("Format: ELF64"));
    assert!(headers.contains("ELF.SectionHeaderCount = 0x64"));
    assert!(headers.contains("ELF.SectionHeaderEntrySize = 0x40; FO 000000000000003A+2"));
    let structures = text(invoke(&path, &["--structures"]));
    assert!(structures.contains("ELF section inventory unavailable:"));
    assert!(structures.contains("invalid ELF header table extent or stride"));
    assert!(row(&structures, "Program[0]").contains("Target: FO 0000000000000000+800"));
    assert!(row(&structures, "ELF.SectionTable").contains("Record: FO 0000000000000028+8"));
    assert!(row(&structures, "ELF.SectionTable").contains("Target: unavailable"));
    assert!(!structures.contains(" | Section["));
    let dump = text(invoke(&path, &["--dump", "--offset=0x200"]));
    assert!(dump.contains("0000000000000200"));
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn elf_mapped_relocations_and_packed_relr_keep_virtual_and_file_offsets_distinct() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("mapped.elf");
    for (bits, big, file_type, bitmap_target) in [(32, true, 2, "0224+4"), (64, false, 3, "0228+8")]
    {
        let original = fixtures::elf(bits, big, file_type);
        fs::write(&path, &original).unwrap();
        let structures = text(invoke(&path, &["--structures"]));
        assert!(row(&structures, "Relocation[3:0]").contains("Target: FO 0000000000000208+"));
        assert!(row(&structures, "Relr[9:0:0]").contains("Record: FO 00000000000004D0+"));
        assert!(row(&structures, "Relr[9:0:0]").contains("Target: FO 0000000000000220+"));
        assert!(
            row(&structures, "Relr[9:1:1]")
                .contains(&format!("Target: FO 000000000000{bitmap_target}"))
        );
        assert!(row(&structures, "Section[8]").contains("Target: unavailable"));
        let virtual_address = text(invoke(&path, &["--dump", "--offset=.400208"]));
        let file_offset = text(invoke(&path, &["--dump", "--offset=0x208"]));
        assert_eq!(virtual_address, file_offset);
        assert!(
            !invoke(&path, &["--dump", "--offset=.400900"])
                .status
                .success()
        );
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}

#[test]
fn elf_compressed_records_and_extended_indices_are_inspectable_without_decompression() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("metadata.o");
    for original in [
        fixtures::compressed(32, true),
        fixtures::legacy_compressed(64, false),
    ] {
        fs::write(&path, &original).unwrap();
        let structures = text(invoke(&path, &["--structures"]));
        assert!(row(&structures, "Section[1]").contains("Target: unavailable"));
        assert!(row(&structures, "Relocation[3:0]").contains("Target: unavailable"));
        assert!(row(&structures, "Relocation[3:0].Symbol").contains("Target: FO "));
        assert!(text(invoke(&path, &["--dump", "--offset=0x200"])).contains("0000000000000200"));
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    let original = fixtures::extended(64, true, 1);
    fs::write(&path, &original).unwrap();
    let headers = text(invoke(&path, &["--headers"]));
    assert!(
        headers.contains("ELF.SectionHeaderCount = 0xFF02"),
        "{headers}"
    );
    assert!(
        headers.contains("ELF.SectionNameIndex = 0xFF01"),
        "{headers}"
    );
    assert!(headers.contains("ELF.SectionHeaderCountEncoded = 0x0; FO 000000000000003C+2"));
    assert!(headers.contains("ELF.SectionNameIndexEncoded = 0xFFFF; FO 000000000000003E+2"));
    let structures = text(invoke(&path, &["--structures"]));
    let section = row(&structures, "Section[65280]");
    assert!(
        section.contains("Record: FO 00000000003FC500+40"),
        "{section}"
    );
    assert!(
        section.contains("Target: FO 0000000000000280+40"),
        "{section}"
    );
    assert!(row(&structures, "Relocation[3:0].Symbol").contains("Target: FO 0000000000000398+18"));
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn elf_target_patch_undo_redo_save_and_reopen_preserve_every_other_byte() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("patched.o");
    for (bits, big, width) in [(32, false, 4), (64, true, 8)] {
        let original = fixtures::elf(bits, big, 1);
        fs::write(&path, &original).unwrap();
        let mut editor = Editor::new(Document::new(FileSource::open(&path).unwrap()), false);
        let relocation = selection(&mut editor, "Relocation[3:0]");
        assert_eq!(
            editor.executable().unwrap().records[relocation.index].target,
            Some(FileRange {
                offset: FileOffset::new(0x208),
                len: width
            })
        );
        editor
            .dispatch(EditorCommand::GotoStructureRecord(relocation))
            .unwrap();
        assert_eq!(editor.cursor().get(), 0x300);
        editor
            .dispatch(EditorCommand::GotoStructure(relocation))
            .unwrap();
        assert_eq!(editor.cursor().get(), 0x208);
        editor.dispatch(EditorCommand::BeginEdit).unwrap();
        editor.dispatch(EditorCommand::WriteByte(0xcc)).unwrap();
        assert!(editor.document().is_dirty());
        assert_eq!(fs::read(&path).unwrap(), original);
        editor.dispatch(EditorCommand::Undo).unwrap();
        let mut logical = vec![0; original.len()];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut logical)
            .unwrap();
        assert_eq!(logical, original);
        assert!(!editor.document().is_dirty());
        editor.dispatch(EditorCommand::Redo).unwrap();
        let mut expected = original.clone();
        expected[0x208] = 0xcc;
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut logical)
            .unwrap();
        assert_eq!(logical, expected);
        let before_save = selection(&mut editor, "Relocation[3:0]");
        let source = save_document(editor.document_mut()).unwrap();
        editor.complete_save(source);
        assert!(!editor.document().is_dirty());
        assert!(!editor.is_editing());
        assert_eq!(fs::read(&path).unwrap(), expected);
        editor.refresh_analysis();
        let cursor = editor.cursor();
        let context = editor.decode_context();
        assert!(
            editor
                .dispatch(EditorCommand::GotoStructure(before_save))
                .is_err()
        );
        assert_eq!(editor.cursor(), cursor);
        assert_eq!(editor.decode_context(), context);
        let mut reopened = Editor::new(Document::new(FileSource::open(&path).unwrap()), false);
        let current = selection(&mut reopened, "Relocation[3:0]");
        reopened
            .dispatch(EditorCommand::GotoStructure(current))
            .unwrap();
        assert_eq!(reopened.cursor().get(), 0x208);
        reopened
            .dispatch(EditorCommand::GotoStructureRecord(current))
            .unwrap();
        assert_eq!(reopened.cursor().get(), 0x300);
        reopened
            .document_mut()
            .read_at(FileOffset::new(0), &mut logical)
            .unwrap();
        assert_eq!(logical, expected);
        let structures = text(invoke(&path, &["--structures"]));
        assert!(row(&structures, "Relocation[3:0]").contains("Target: FO 0000000000000208+"));
        assert_eq!(&expected[0x300..0x330], &original[0x300..0x330]);
    }
}
