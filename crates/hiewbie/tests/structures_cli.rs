//! Process-level format navigation output and exact native save/reopen evidence.

use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};

use hiewbie::file::{BlockExport, ExportOffset, ExportProgress, FileSource, save_document};
use hiewbie_core::{
    Command as EditCommand, Document, Editor, Effect, FileOffset, ViewMode, formats,
};

#[path = "../../../tests/fixtures/dos_images.rs"]
mod dos;
#[path = "../../../tests/fixtures/elf_structures.rs"]
#[allow(dead_code)]
mod elf;
#[path = "../../../tests/fixtures/linear_images.rs"]
mod linear;
#[path = "../../../tests/fixtures/macho_records.rs"]
mod macho;
#[path = "../../../tests/fixtures/macho_images.rs"]
#[allow(dead_code)]
mod macho_images;
#[path = "../../../tests/fixtures/ne_images.rs"]
mod ne;
#[path = "../../../tests/fixtures/netware_images.rs"]
mod netware;
#[path = "../../../tests/fixtures/te_images.rs"]
mod te;

fn invoke(path: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .args(arguments)
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

#[test]
fn netware_replay_reports_the_loader_record_and_opens_its_stored_data() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("references.nlm");
    let commands = directory.path().join("references.json");
    let original = netware::with_code_references(0);
    fs::write(&source, &original).unwrap();
    fs::write(
        &commands,
        serde_json::json!({
            "schema_version": 1,
            "read_only": true,
            "commands": [
                {"id": "navigate.goto", "arguments": {"offset": netware::ENTRY}},
                {"id": "analysis.reference-list"},
                {"id": "navigate.reference-hit", "arguments": {"index": 2}}
            ]
        })
        .to_string(),
    )
    .unwrap();
    let result = invoke(&source, &["--replay-commands", commands.to_str().unwrap()]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let refs = &report["references"];
    assert_eq!(report["cursor"], (netware::DATA + 4).to_string());
    assert_eq!(refs["state"], "complete");
    assert_eq!(refs["domain"], "netware_code");
    assert_eq!(refs["classes"], "Near branch, local code-base fixup");
    assert_eq!(refs["target"], "4");
    assert_eq!(refs["rows"].as_array().unwrap().len(), 3);
    assert_eq!(refs["rows"][2]["kind"], "Relocated pointer");
    assert_eq!(refs["rows"][2]["bytes"], serde_json::json!([4, 0, 0, 0]));
    assert_eq!(refs["rows"][2]["record"], "388");
    assert_eq!(fs::read(&source).unwrap(), original);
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

fn range_row<'a>(ranges: &'a str, label: &str) -> &'a str {
    let line = ranges.lines().find(|line| line.contains(label)).unwrap();
    let (index, _) = line
        .trim_start()
        .strip_prefix('[')
        .unwrap()
        .split_once(']')
        .unwrap();
    index
}

fn range_bytes(path: &Path, index: &str, interpretation: &[&str]) -> Vec<u8> {
    let mut args = vec!["--range-bytes", index];
    args.extend_from_slice(interpretation);
    let output = invoke(path, &args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn assert_stale_structure(editor: &mut Editor<FileSource>, reference: formats::StructureRef) {
    editor.refresh_analysis();
    let cursor = editor.cursor();
    let context = editor.decode_context();
    let error = editor
        .dispatch(EditCommand::GotoStructure(reference))
        .unwrap_err();
    assert!(error.to_string().contains("stale"), "{error}");
    assert_eq!(editor.cursor(), cursor);
    assert_eq!(editor.decode_context(), context);
}

#[test]
fn te_headers_structures_entry_decode_and_native_save_preserve_stripped_header() {
    let directory = tempfile::tempdir().unwrap();
    for (name, mut original, format, architecture) in [
        ("te32.bin", te::te32(), "TE", "x86-32"),
        ("te64.bin", te::te64(), "TE64", "x86-64"),
        ("arm.bin", te::te(0x1c0), "TE", "arm"),
        ("mixed-arm.bin", te::te(0x1c2), "TE", "arm"),
        ("mixed-thumb.bin", te::te_mixed_thumb(), "TE", "thumb"),
        ("thumb.bin", te::te(0x1c4), "TE", "thumb"),
        ("aarch64.bin", te::te(0xaa64), "TE64", "aarch64"),
    ] {
        let path = directory.path().join(name);
        fs::write(&path, &original).unwrap();
        let headers = text(invoke(&path, &["--headers"]));
        assert!(headers.contains(&format!("Format: {format}\n")));
        let output = text(invoke(&path, &["--structures"]));
        assert!(output.contains("Record: FO 0000000000000028+28"));
        assert!(output.contains("Target: FO 0000000000000F08+100"));
        assert!(output.contains("unsupported"));
        assert!(output.contains("debug directory"));
        assert!(output.contains("RSDS"));
        let decode = text(invoke(&path, &["--disassemble", "--entry"]));
        assert!(
            decode.contains(&format!("Profile: {architecture}")),
            "{decode}"
        );
        assert!(decode.contains("0000000000000F18"));
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0xf18), &[0xcc]).unwrap();
        save_document(&mut document).unwrap();
        original[0xf18] = 0xcc;
        assert_eq!(fs::read(&path).unwrap(), original);
        let mut reopened = Document::new(FileSource::open(&path).unwrap());
        let image = formats::inspect(&mut reopened, None).unwrap().unwrap();
        let entry = formats::VirtualAddress::new(image.entry.unwrap().get() & !1);
        assert_eq!(image.va_to_file(entry).unwrap().get(), 0xf18);
        assert!(text(invoke(&path, &["--headers"])).contains("StrippedSize"));
    }
}

#[test]
fn elf_structures_and_symbol_offsets_follow_insert_undo_discard_and_saved_delete() {
    fn selections(
        editor: &mut Editor<FileSource>,
        section: usize,
        symbol: usize,
    ) -> formats::StructureRef {
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        let record = |name| {
            image
                .records
                .iter()
                .position(|row| row.name == name)
                .unwrap()
        };
        let table = record("Section[4]");
        assert_eq!(image.records[table].record.offset.get(), section as u64);
        let reference = record("Relocation[3:0].Symbol");
        assert_eq!(
            image.records[reference].target.unwrap().offset.get(),
            symbol as u64
        );
        image.structure_ref(reference).unwrap()
    }

    let directory = tempfile::tempdir().unwrap();
    for (bits, big) in [(32, false), (32, true), (64, false), (64, true)] {
        let path = directory.path().join(format!("layout-{bits}-{big}.elf"));
        let original = elf::file_tail_sample(bits, big);
        fs::write(&path, &original).unwrap();
        let mut editor = Editor::new(Document::new(FileSource::open(&path).unwrap()), false);
        editor
            .dispatch(EditCommand::SetMode(ViewMode::Hex))
            .unwrap();
        let section = elf::section_header(bits, 4);
        let symbol = elf::SYMBOLS + if bits == 64 { 24 } else { 16 };
        let shoff_field = if bits == 64 { 40 } else { 32 };
        let word_size = usize::from(bits / 8);

        let stage = |editor: &mut Editor<FileSource>, delta: isize| {
            let mut expected = original.clone();
            let boundary = elf::SYMBOLS.saturating_add_signed(delta.min(0));
            editor
                .dispatch(EditCommand::Goto(FileOffset::new(boundary as u64)))
                .unwrap();
            if delta > 0 {
                editor
                    .dispatch(EditCommand::InsertFill {
                        length: delta as u64,
                        byte: 0xa5,
                    })
                    .unwrap();
                expected.splice(
                    boundary..boundary,
                    std::iter::repeat_n(0xa5, delta as usize),
                );
            } else {
                editor.dispatch(EditCommand::BeginEdit).unwrap();
                editor
                    .dispatch(EditCommand::DeleteBytes(delta.unsigned_abs() as u64))
                    .unwrap();
                expected.drain(boundary..elf::SYMBOLS);
            }
            let shifted = |offset: usize| offset.checked_add_signed(delta).unwrap();
            let table = shifted(elf::SECTIONS);
            if bits == 64 {
                elf::put64(&mut expected, shoff_field, table as u64, big);
            } else {
                elf::put32(&mut expected, shoff_field, table as u32, big);
            }
            for (index, offset) in [
                (4, elf::SYMBOLS),
                (5, elf::STRINGS),
                (6, elf::SECTION_NAMES),
                (7, elf::EXTENDED_INDICES),
                (9, elf::RELR),
            ] {
                let field =
                    shifted(elf::section_header(bits, index)) + if bits == 64 { 24 } else { 16 };
                if bits == 64 {
                    elf::put64(&mut expected, field, shifted(offset) as u64, big);
                } else {
                    elf::put32(&mut expected, field, shifted(offset) as u32, big);
                }
            }
            editor
                .document_mut()
                .overwrite(
                    FileOffset::new(shoff_field as u64),
                    &expected[shoff_field..shoff_field + word_size],
                )
                .unwrap();
            let table_end = shifted(elf::section_header(bits, 10));
            editor
                .document_mut()
                .overwrite(FileOffset::new(table as u64), &expected[table..table_end])
                .unwrap();
            expected
        };

        let base = selections(&mut editor, section, symbol);
        editor
            .dispatch(EditCommand::SelectFileBlock(formats::FileRange {
                offset: FileOffset::new(symbol as u64),
                len: word_size as u64,
            }))
            .unwrap();
        stage(&mut editor, 0x20);
        assert!(editor.block_selection().is_none());
        assert_stale_structure(&mut editor, base);
        let inserted = selections(&mut editor, section + 0x20, symbol + 0x20);
        editor
            .dispatch(EditCommand::GotoStructure(inserted))
            .unwrap();
        assert_eq!(editor.cursor().get(), (symbol + 0x20) as u64);
        for _ in 0..3 {
            editor.dispatch(EditCommand::Undo).unwrap();
        }
        assert!(!editor.document().is_dirty());
        assert_stale_structure(&mut editor, inserted);
        let undone = selections(&mut editor, section, symbol);
        for _ in 0..3 {
            editor.dispatch(EditCommand::Redo).unwrap();
        }
        assert_stale_structure(&mut editor, undone);
        let redone = selections(&mut editor, section + 0x20, symbol + 0x20);
        editor.dispatch(EditCommand::DiscardEdit).unwrap();
        assert!(!editor.document().is_dirty());
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_stale_structure(&mut editor, redone);
        selections(&mut editor, section, symbol);

        let expected = stage(&mut editor, -0x20);
        let pending = selections(&mut editor, section - 0x20, symbol - 0x20);
        assert_eq!(editor.dispatch(EditCommand::Save).unwrap(), Effect::Save);
        let source = save_document(editor.document_mut()).unwrap();
        editor.complete_save(source);
        assert!(!editor.document().is_dirty());
        assert_eq!(fs::read(&path).unwrap(), expected);
        assert_stale_structure(&mut editor, pending);
        let persisted = selections(&mut editor, section - 0x20, symbol - 0x20);
        editor
            .dispatch(EditCommand::GotoStructure(persisted))
            .unwrap();
        assert_eq!(editor.cursor().get(), (symbol - 0x20) as u64);

        let listing = text(invoke(&path, &["--structures"]));
        assert!(listing.contains(&format!(
            "Record: FO {:016X}+{:X}",
            section - 0x20,
            elf::section_header(bits, 1) - elf::SECTIONS
        )));
        assert!(listing.contains(&format!(
            "Target: FO {:016X}+{:X}",
            symbol - 0x20,
            if bits == 64 { 24 } else { 16 }
        )));
        let tail = elf::section_header(bits, 10) - 0x20;
        let ranges = text(invoke(&path, &["--ranges"]));
        assert!(ranges.contains(&format!(
            "FO {tail:016X}+{:X}  Unclaimed image tail",
            expected.len() - tail
        )));
    }
}

#[test]
fn unknown_macho_commands_are_complete_across_pages_and_fat_offsets_are_global() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("commands.o");
    fs::write(&path, macho::unknown_commands(100)).unwrap();
    let first = text(invoke(&path, &["--structures"]));
    assert!(first.contains("Structure records (100); page 0 of 2"));
    assert_eq!(
        first.lines().filter(|line| line.starts_with("  [")).count(),
        64
    );
    assert!(first.contains("Next: --structures --structure-page 1"));
    assert!(first.contains("unsupported"));
    let last = text(invoke(&path, &["--structures", "--structure-page=1"]));
    assert_eq!(
        last.lines().filter(|line| line.starts_with("  [")).count(),
        36
    );
    assert!(last.contains("  [99] load command | unsupported"));
    assert!(last.contains("Record: FO 0000000000000334+8"));
    assert!(!last.contains("Next:"));
    for arguments in [
        vec!["--structures", "--structure-page=2"],
        vec!["--structures", "--structure-page=18446744073709551615"],
        vec!["--headers", "--structure-page=0"],
        vec!["--structures", "--structure-page=-1"],
        vec!["--structures", "--dump"],
    ] {
        assert!(!invoke(&path, &arguments).status.success());
    }
    fs::write(&path, macho::fat_records()).unwrap();
    let fat = text(invoke(&path, &["--structures", "--slice=1"]));
    assert!(fat.contains("Record: FO 000000000000021C+8"));
}

#[test]
fn universal_macho_reports_skipped_member_and_keeps_raw_bytes_available() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("universal.macho");
    let mut bytes = macho::fat_records();
    bytes[0x100..0x104].copy_from_slice(&0xcafe_babe_u32.to_be_bytes());
    fs::write(&path, &bytes).unwrap();

    let headers = text(invoke(&path, &["--headers"]));
    for expected in [
        "Selected slice: 1 of 2 (zero-based)",
        "Fat[0].Offset",
        "Fat[1].Offset",
        "Coverage: universal Mach-O member 0 skipped:",
    ] {
        assert!(
            headers.contains(expected),
            "{expected:?} missing in {headers}"
        );
    }
    let structures = text(invoke(&path, &["--structures"]));
    assert!(structures.contains("Record: FO 000000000000021C+8"));
    let rejected = invoke(&path, &["--headers", "--slice=0"]);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("nested-fat"));
    let raw = text(invoke(&path, &["--dump", "--offset=0x100"]));
    assert!(raw.contains("0000000000000100  CA FE BA BE"), "{raw}");
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn dysymtab_table_navigation_and_export_preserve_selected_member_offsets() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("universal-dysymtab.macho");
    let (member, descriptor) = macho_images::dysymtab_sample(0x0100_000c, false);
    let mut bytes = macho_images::fat_objects(true, true);
    bytes[0x2000..0x2800].copy_from_slice(&member);
    fs::write(&path, &bytes).unwrap();
    let record = 0x2000 + descriptor + 40;
    let structures = text(invoke(&path, &["--structures", "--slice=1"]));
    assert!(
        structures.contains(&format!(
            "Dysymtab.Modules\n    Record: FO {record:016X}+8\n    Target: FO 0000000000002778+38"
        )),
        "{structures}"
    );
    for expected in [
        "Dysymtab.Module[0] module",
        "Record: FO 0000000000002778+38\n    Target: FO 0000000000002750+7",
        "Dysymtab.Toc[0].Module",
        "Record: FO 000000000000276C+4\n    Target: FO 0000000000002778+38",
        "Dysymtab.ExternalReference[0].Symbol",
        "Record: FO 00000000000027B4+4\n    Target: FO 0000000000002710+10",
        "reference flags=0x02",
    ] {
        assert!(structures.contains(expected), "{expected}\n{structures}");
    }
    let first = text(invoke(&path, &["--structures", "--slice=0"]));
    assert!(!first.contains("Dysymtab.Modules"));
    let ranges = text(invoke(&path, &["--ranges", "--slice=1"]));
    let index = range_row(&ranges, "FO 0000000000002778+38  Declared file data");
    assert_eq!(
        range_bytes(&path, index, &["--slice=1"]),
        member[0x778..0x7b0]
    );

    let mut editor = Editor::new(Document::new(FileSource::open(&path).unwrap()), false);
    editor.dispatch(EditCommand::SelectSlice(1)).unwrap();
    let image = editor.executable().unwrap();
    let index = image
        .records
        .iter()
        .position(|row| row.name == "Dysymtab.Modules")
        .unwrap();
    let selected = image.structure_ref(index).unwrap();
    editor
        .dispatch(EditCommand::GotoStructure(selected))
        .unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0x2778));
    editor
        .dispatch(EditCommand::GotoStructureRecord(selected))
        .unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(record as u64));

    let semantic = {
        let image = editor.executable().unwrap();
        let index = image
            .records
            .iter()
            .position(|row| row.name == "Dysymtab.ExternalReference[0].Symbol")
            .unwrap();
        image.structure_ref(index).unwrap()
    };
    editor
        .dispatch(EditCommand::GotoStructureRecord(semantic))
        .unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0x27b4));
    editor
        .dispatch(EditCommand::GotoStructure(semantic))
        .unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0x2710));

    editor.dispatch(EditCommand::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x27b4), &[7, 0, 0, 2])
        .unwrap();
    let history = editor.navigation_order();
    assert_stale_structure(&mut editor, semantic);
    assert_eq!(editor.navigation_order(), history);
    let invalid = {
        let image = editor.executable().unwrap();
        let index = image
            .records
            .iter()
            .position(|row| row.name == "Dysymtab.ExternalReference[0].Symbol")
            .unwrap();
        let row = &image.records[index];
        assert!(row.target.is_none());
        assert!(row.detail.contains("symbol index is out of bounds"));
        image.structure_ref(index).unwrap()
    };
    let cursor = editor.cursor();
    let context = editor.decode_context();
    let history = editor.navigation_order();
    let error = editor
        .dispatch(EditCommand::GotoStructure(invalid))
        .unwrap_err();
    assert!(
        error.to_string().contains("no file-backed target"),
        "{error}"
    );
    assert_eq!(editor.cursor(), cursor);
    assert_eq!(editor.decode_context(), context);
    assert_eq!(editor.navigation_order(), history);
    let mut pending = [0; 4];
    assert_eq!(
        editor
            .document_mut()
            .read_at(FileOffset::new(0x27b4), &mut pending)
            .unwrap(),
        4
    );
    assert_eq!(pending, [7, 0, 0, 2]);

    editor.dispatch(EditCommand::Undo).unwrap();
    assert_stale_structure(&mut editor, invalid);
    let restored = {
        let image = editor.executable().unwrap();
        let index = image
            .records
            .iter()
            .position(|row| row.name == "Dysymtab.ExternalReference[0].Symbol")
            .unwrap();
        image.structure_ref(index).unwrap()
    };
    editor
        .dispatch(EditCommand::GotoStructure(restored))
        .unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0x2710));
    editor.dispatch(EditCommand::SelectSlice(0)).unwrap();
    assert_stale_structure(&mut editor, selected);
    assert_stale_structure(&mut editor, restored);
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn macho_range_output_distinguishes_declared_payloads_and_raw_tail() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("tail.macho");
    let mut data = macho_images::file_tail_sample(0x0100_0007, true);
    fs::write(&path, &data).unwrap();
    let ranges = text(invoke(&path, &["--ranges"]));
    for row in [
        "FO 0000000000000740+20  Declared file data outside load map",
        "FO 0000000000000780+20  Declared file data outside load map",
        "FO 00000000000007C0+40  Unclaimed image tail",
    ] {
        assert!(ranges.contains(row), "{ranges}");
    }
    let raw = text(invoke(&path, &["--dump", "--offset=0x7f0"]));
    assert!(raw.contains("00000000000007F0  4D 5A 78 78"), "{raw}");
    assert_eq!(fs::read(&path).unwrap(), data);

    let note = 32 + 72 + 2 * 80 + 24;
    data[note + 8..note + 24].copy_from_slice(b"owner\0\xffpadding!!");
    macho_images::put64(&mut data, note + 24, u64::MAX, true);
    fs::write(&path, &data).unwrap();
    let ranges = text(invoke(&path, &["--ranges"]));
    assert!(ranges.contains("File range inventory incomplete. Unclassified bytes stay raw."));
    assert!(!ranges.contains("Unclaimed image tail"));
    let fields = text(invoke(&path, &["--headers"]));
    for (name, value, offset, width) in [
        (
            "DataOwner",
            "6F776E657200FF70616464696E672121",
            note + 8,
            16,
        ),
        ("FileOffset", "FFFFFFFFFFFFFFFF", note + 24, 8),
        ("FileSize", "20", note + 32, 8),
    ] {
        let expected = format!("Command[2].{name} = 0x{value}; FO {offset:016X}+{width}");
        assert!(fields.contains(&expected), "{expected} missing in {fields}");
    }
}

#[test]
fn legacy_ranges_export_checked_metadata_packed_pages_padding_and_tails() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("image");
    let ne_packed = ne::with_iterated(false);
    let mut lx_packed = linear::lx_packed(true);
    lx_packed.extend_from_slice(b"trailer");
    let mut le = linear::sample(false);
    linear::dword(&mut le, linear::OBJECTS, 0x2020);
    let mut te = te::te64();
    let te_tail = te.len();
    te::put32(&mut te, te::DEBUG + 28 + 20, 0);
    te::put32(&mut te, te::DEBUG + 28 + 24, (te_tail + te::BIAS) as u32);
    te.extend_from_slice(b"DBUGtrailer");
    let mut netware = netware::with_auxiliary(0);
    netware[0x2f5..0x2f9].copy_from_slice(b"VEND");
    for (bytes, ranges) in [
        (
            ne_packed.as_slice(),
            [
                (0x320, 0xb, "Declared file data outside load map"),
                (0x32b, 0xd5, "Unclaimed image tail"),
            ],
        ),
        (
            lx_packed.as_slice(),
            [
                (0x1400, 0xa, "Declared file data outside load map"),
                (0x1469, 7, "Unclaimed image tail"),
            ],
        ),
        (
            le.as_slice(),
            [
                (0x420, 0xfe0, "Stored padding"),
                (0x140, 0xb0, "Declared file data outside load map"),
            ],
        ),
        (
            te.as_slice(),
            [
                (te_tail, 4, "Declared file data outside load map"),
                (te_tail + 4, 7, "Unclaimed image tail"),
            ],
        ),
        (
            netware.as_slice(),
            [
                (0x2f0, 3, "Overlapping file ranges"),
                (0x2f5, 4, "Declared file data outside load map"),
            ],
        ),
    ] {
        fs::write(&path, bytes).unwrap();
        let output = text(invoke(&path, &["--ranges"]));
        assert!(!output.contains("incomplete"), "{output}");
        for (start, len, kind) in ranges {
            let label = format!("FO {start:016X}+{len:X}  {kind}");
            assert!(output.contains(&label), "{label} missing in {output}");
            let index = range_row(&output, &label);
            assert_eq!(range_bytes(&path, index, &[]), bytes[start..start + len]);
        }
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn legacy_ranges_keep_verified_neighbors_and_refuse_allocation_exports() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("image");
    let mut ne = ne::with_iterated(false);
    ne::put16(&mut ne, ne::HEADER + 0x26, 0x200);
    let mut lx = linear::lx_packed(true);
    linear::dword(&mut lx, linear::HEADER + 0x98, u32::MAX);
    linear::dword(&mut lx, linear::HEADER + 0x9c, 0x40);
    for (bytes, start, len) in [(ne, 0x320, 0xb), (lx, 0x1400, 0xa)] {
        fs::write(&path, &bytes).unwrap();
        let output = text(invoke(&path, &["--ranges"]));
        assert!(
            output.contains("File range inventory incomplete."),
            "{output}"
        );
        assert!(!output.contains("Unclaimed image tail"), "{output}");
        let label = format!("FO {start:016X}+{len:X}  Declared file data outside load map");
        assert!(output.contains(&label), "{output}");
        let index = range_row(&output, &label);
        assert_eq!(range_bytes(&path, index, &[]), bytes[start..start + len]);
    }
    for (bytes, label) in [
        (
            dos::mz(),
            "DOS load +0100+300  Minimum allocation (no file bytes)",
        ),
        (
            netware::netware(0),
            "NetWare data +00000010+30  Uninitialized (no file bytes)",
        ),
    ] {
        fs::write(&path, &bytes).unwrap();
        let output = text(invoke(&path, &["--ranges"]));
        assert!(output.contains(label), "{output}");
        let index = range_row(&output, label);
        let export = invoke(&path, &["--range-bytes", index]);
        assert!(!export.status.success());
        assert!(export.stdout.is_empty());
        let error = String::from_utf8_lossy(&export.stderr);
        assert!(
            error.contains("declared allocation has no file bytes"),
            "{error}"
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn macho_inline_metadata_reports_global_spans_in_the_selected_member() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("inline-universal");
    let mut fat = macho::fat_records();
    let thin = macho_images::inline_metadata(0x0100_0007, true);
    fat[28..32].copy_from_slice(&0x0100_0007_u32.to_be_bytes());
    fat[32..36].fill(0);
    fat[40..44].copy_from_slice(&(thin.len() as u32).to_be_bytes());
    fat.truncate(0x200);
    fat.extend_from_slice(&thin);
    fs::write(&path, &fat).unwrap();
    let structures = text(invoke(&path, &["--structures", "--slice=1"]));
    for expected in [
        "LC_RPATH",
        "@loader_path/",
        "Record: FO 0000000000000268+20",
        "Target: FO 0000000000000278+E",
        "LC_BUILD_VERSION",
        "platform 1; minimum OS 13.0.1; SDK 14.5.0",
        "Target: FO 00000000000002C8+10",
        "01234567-89ab-cdef-fedc-ba9876543210",
    ] {
        assert!(
            structures.contains(expected),
            "{expected:?} missing in {structures}"
        );
    }
    let headers = text(invoke(&path, &["--headers", "--slice=1"]));
    assert!(headers.contains("Command[3].MinimumOS"), "{headers}");
    let dump = text(invoke(&path, &["--dump", "--slice=1", "--offset=0x278"]));
    assert!(dump.contains("40 6C 6F 61 64 65 72 5F"), "{dump}");
    assert_eq!(fs::read(path).unwrap(), fat);
}

#[test]
fn macho_headless_fields_keep_name_bytes_in_the_selected_member() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("name-fields.bin");
    let mut bytes = macho_images::fat_objects(true, true);
    let name = 0x2000 + macho_images::section_at(0x0100_000c, 1) + 16;
    bytes[name..name + 16].copy_from_slice(b"SECONDSEG\x00\x1b\x80\xff\x00\x00\x01");
    fs::write(&path, &bytes).unwrap();
    let output = text(invoke(&path, &["--headers", "--slice=1"]));
    let fields: usize = output
        .lines()
        .find_map(|line| line.strip_prefix("Fields (")?.strip_suffix("):"))
        .unwrap()
        .parse()
        .unwrap();
    let page = ((fields - 1) / 64).to_string();
    let last = text(invoke(
        &path,
        &["--headers", "--slice=1", "--header-page", &page],
    ));
    assert!(
        last.contains(&format!(
            "Section[2].SegmentName = 0x5345434F4E44534547001B80FF000001; FO {name:016X}+16"
        )),
        "{last}"
    );
    assert!(!last.contains("Next: --headers"));
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn macho_headless_pages_retain_the_last_numeric_and_raw_section_fields() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("many-sections.macho");
    let cpu = 0x0100_0007;
    let count = formats::MAX_FORMAT_RECORDS - 1;
    let bytes = macho_images::many_sections(cpu, false, count as u32, 0);
    fs::write(&path, &bytes).unwrap();
    let expected_fields = 18 + 10 * count + 1 + 2 * count;
    let output = text(invoke(&path, &["--headers"]));
    assert!(
        output.contains(&format!("Fields ({expected_fields}):")),
        "{output}"
    );
    let numeric_page = ((18 + 10 * count - 1) / 64).to_string();
    let numeric = text(invoke(
        &path,
        &["--headers", "--header-page", &numeric_page],
    ));
    let reserved = bytes.len() - 4;
    assert!(
        numeric.contains(&format!(
            "Section[{count}].Reserved3 = 0x89ABCDEF; FO {reserved:016X}+4"
        )),
        "{numeric}"
    );
    let last_page = ((expected_fields - 1) / 64).to_string();
    let last = text(invoke(&path, &["--headers", "--header-page", &last_page]));
    let name = bytes.len() - macho_images::section_size(cpu);
    assert!(
        last.contains(&format!(
            "Section[{count}].Name = 0x5F5F6C61737400800000000000000000; FO {name:016X}+16"
        )),
        "{last}"
    );
    assert!(!last.contains("Next: --headers"));
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn universal_range_output_includes_raw_container_bytes_for_each_selection() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("universal.o");
    let data = macho::fat_container_ranges_sample();
    fs::write(&path, &data).unwrap();
    for (slice, member_start) in [("--slice=0", "0100"), ("--slice=1", "0300")] {
        let ranges = text(invoke(&path, &["--ranges", slice]));
        assert!(ranges.contains(&format!("image FO 000000000000{member_start}+100")));
        for (row, span) in [
            (
                "FO 0000000000000000+30  Universal Mach-O directory",
                0..0x30,
            ),
            (
                "FO 0000000000000030+D0  Universal Mach-O member gap",
                0x30..0x100,
            ),
            (
                "FO 0000000000000200+100  Universal Mach-O member gap",
                0x200..0x300,
            ),
            (
                "FO 0000000000000400+B  Unclaimed universal Mach-O tail",
                0x400..0x40b,
            ),
        ] {
            let index = range_row(&ranges, row);
            assert_eq!(range_bytes(&path, index, &[slice]), data[span]);
        }
        let headers = text(invoke(&path, &["--headers", slice]));
        assert!(headers.contains("Fat[1].Alignment"));
        let gap = text(invoke(&path, &["--dump", "--offset=0x200", slice]));
        assert!(gap.contains("0000000000000200  47 47 47 47"), "{gap}");
        assert!(
            !invoke(&path, &["--dump", "--offset=..200", slice])
                .status
                .success()
        );
    }
    assert_eq!(fs::read(path).unwrap(), data);
}

#[test]
fn universal_member_selection_survives_native_structural_edits_and_save() {
    const FIRST: usize = 0x200;
    const SECOND: usize = 0x800;
    const BLOCK: usize = 0x200;

    fn assert_member(editor: &mut Editor<FileSource>, start: usize) -> formats::StructureRef {
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        assert_eq!(image.selected_slice, Some(1));
        assert_eq!(image.machine, formats::Machine::Aarch64);
        assert_eq!(image.slice.offset, FileOffset::new(start as u64));
        let segment_name = image
            .header_fields()
            .find(|field| field.name == "Segment[0].Name")
            .unwrap();
        assert_eq!(
            segment_name.range.offset,
            FileOffset::new((start + 0x28) as u64)
        );
        assert_eq!(segment_name.range.len, 16);
        assert_eq!(
            segment_name.value,
            formats::HeaderFieldValue::Bytes(b"__TEXT\0\0\0\0\0\0\0\0\0\0")
        );
        let address = formats::VirtualAddress::new(0x4078);
        let path = FileOffset::new((start + 0x78) as u64);
        assert_eq!(image.va_to_file(address), Ok(path));
        assert_eq!(image.file_to_slice(path).unwrap().get(), 0x78);
        assert_eq!(
            image.file_to_va(FileOffset::new((FIRST + 0x78) as u64)),
            Err(formats::AddressError::Unmapped)
        );
        let index = image
            .records
            .iter()
            .position(|row| row.name.ends_with("LC_RPATH"))
            .unwrap();
        let reference = image.structure_ref(index).unwrap();
        editor
            .dispatch(EditCommand::GotoStructureRecord(reference))
            .unwrap();
        assert_eq!(editor.cursor(), FileOffset::new((start + 0x68) as u64));
        editor
            .dispatch(EditCommand::GotoStructure(reference))
            .unwrap();
        assert_eq!(editor.cursor(), path);
        let mut bytes = [0; 14];
        assert_eq!(
            editor.document_mut().read_at(path, &mut bytes).unwrap(),
            bytes.len()
        );
        assert_eq!(&bytes, b"@loader_path/\0");
        reference
    }

    let temp = tempfile::tempdir().unwrap();
    for (fat64, big) in [(false, true), (true, false)] {
        let path = temp.path().join(format!("members-{fat64}.macho"));
        let x86 = macho_images::inline_metadata(0x0100_0007, false);
        let arm = macho_images::inline_metadata(0x0100_000c, true);
        let mut original = vec![0; SECOND];
        original[FIRST..FIRST + x86.len()].copy_from_slice(&x86);
        original.extend_from_slice(&arm);
        original.extend_from_slice(b"TAIL\0");
        macho_images::put32(
            &mut original,
            0,
            if fat64 { 0xcafe_babf } else { 0xcafe_babe },
            big,
        );
        macho_images::put32(&mut original, 4, 2, big);
        let stride = if fat64 { 32 } else { 20 };
        let write_offset = |bytes: &mut [u8], field: usize, offset: usize| {
            if fat64 {
                macho_images::put64(bytes, field, offset as u64, big);
            } else {
                macho_images::put32(bytes, field, offset as u32, big);
            }
        };
        for (index, (cpu, start, size)) in [
            (0x0100_0007, FIRST, x86.len()),
            (0x0100_000c, SECOND, arm.len()),
        ]
        .into_iter()
        .enumerate()
        {
            let entry = 8 + index * stride;
            macho_images::put32(&mut original, entry, cpu, big);
            write_offset(&mut original, entry + 8, start);
            write_offset(&mut original, entry + if fat64 { 16 } else { 12 }, size);
            macho_images::put32(&mut original, entry + if fat64 { 24 } else { 16 }, 9, big);
        }
        let field = 8 + stride + 8;
        fs::write(&path, &original).unwrap();
        let mut editor = Editor::new(Document::new(FileSource::open(&path).unwrap()), false);
        editor
            .dispatch(EditCommand::SetMode(ViewMode::Hex))
            .unwrap();
        editor.dispatch(EditCommand::SelectSlice(1)).unwrap();
        let initial = assert_member(&mut editor, SECOND);

        editor
            .dispatch(EditCommand::Goto(FileOffset::new(SECOND as u64)))
            .unwrap();
        editor
            .dispatch(EditCommand::InsertFill {
                length: BLOCK as u64,
                byte: 0x73,
            })
            .unwrap();
        editor.refresh_analysis();
        assert!(editor.executable().is_none());
        let mut inserted = original.clone();
        inserted.splice(SECOND..SECOND, [0x73; BLOCK]);
        write_offset(&mut inserted, field, SECOND + BLOCK);
        let width = if fat64 { 8 } else { 4 };
        editor
            .document_mut()
            .overwrite(
                FileOffset::new(field as u64),
                &inserted[field..field + width],
            )
            .unwrap();
        assert_stale_structure(&mut editor, initial);
        let moved = assert_member(&mut editor, SECOND + BLOCK);
        for _ in 0..2 {
            editor.dispatch(EditCommand::Undo).unwrap();
        }
        assert_stale_structure(&mut editor, moved);
        let restored = assert_member(&mut editor, SECOND);
        for _ in 0..2 {
            editor.dispatch(EditCommand::Redo).unwrap();
        }
        assert_stale_structure(&mut editor, restored);
        let redone = assert_member(&mut editor, SECOND + BLOCK);
        editor.dispatch(EditCommand::DiscardEdit).unwrap();
        assert_stale_structure(&mut editor, redone);
        assert_member(&mut editor, SECOND);
        assert_eq!(fs::read(&path).unwrap(), original);

        editor
            .dispatch(EditCommand::Goto(FileOffset::new((SECOND - BLOCK) as u64)))
            .unwrap();
        editor.dispatch(EditCommand::BeginEdit).unwrap();
        editor
            .dispatch(EditCommand::DeleteBytes(BLOCK as u64))
            .unwrap();
        let mut deleted = original.clone();
        deleted.drain(SECOND - BLOCK..SECOND);
        write_offset(&mut deleted, field, SECOND - BLOCK);
        editor
            .document_mut()
            .overwrite(
                FileOffset::new(field as u64),
                &deleted[field..field + width],
            )
            .unwrap();
        let pending = assert_member(&mut editor, SECOND - BLOCK);
        assert_eq!(editor.dispatch(EditCommand::Save).unwrap(), Effect::Save);
        let source = save_document(editor.document_mut()).unwrap();
        editor.complete_save(source);
        assert_stale_structure(&mut editor, pending);
        assert_member(&mut editor, SECOND - BLOCK);
        assert!(!editor.document().is_dirty());
        assert_eq!(fs::read(&path).unwrap(), deleted);

        let headers = text(invoke(&path, &["--headers", "--slice=1"]));
        assert!(headers.contains("Fat[1].Offset = 0x600"));
        let structures = text(invoke(&path, &["--structures", "--slice=1"]));
        assert!(structures.contains("Record: FO 0000000000000668+20"));
        assert!(structures.contains("Target: FO 0000000000000678+E"));
        let ranges = text(invoke(&path, &["--ranges", "--slice=1"]));
        assert!(ranges.contains("FO 0000000000000920+5  Unclaimed universal Mach-O tail"));
    }
}

#[test]
fn next_page_commands_keep_the_selected_macho_member() {
    let fat = range_cases::paged_fat();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("paged-fat.o");
    fs::write(&path, &fat).unwrap();

    for (mode, page_flag, selection) in [
        ("--headers", "--header-page", "Selected slice: 1 of 2"),
        ("--structures", "--structure-page", "selected slice Some(1)"),
        ("--ranges", "--range-page", "selected slice Some(1)"),
    ] {
        let first = text(invoke(&path, &[mode, "--slice=1"]));
        let next = first
            .lines()
            .find_map(|line| line.strip_prefix("Next: "))
            .unwrap();
        assert_eq!(next, format!("{mode} {page_flag} 1 --slice 1"));
        let args: Vec<_> = next.split_ascii_whitespace().collect();
        let second = text(invoke(&path, &args));
        assert!(second.contains(selection), "{second}");
        assert!(second.contains("page 1 of"), "{second}");
        if mode == "--ranges" {
            // Header and gap occupy rows 0 and 1. Segment 31 starts page 1.
            let previous = "FO 00000000000014F4+4  Outside load map";
            let current = "FO 00000000000014F8+4  Load-backed bytes";
            assert_eq!(range_row(&first, previous).parse::<usize>().unwrap(), 63);
            assert!(!first.contains(current));
            assert!(!second.contains(previous));
            assert_eq!(range_row(&second, current).parse::<usize>().unwrap(), 64);
            assert_eq!(
                range_bytes(&path, "64", &["--slice=1"]),
                fat[0x14f8..0x14fc]
            );
        }
        if mode == "--headers" {
            assert!(second.contains("--structures --structure-page 0 --slice 1"));
            assert!(first.contains("MachO.Magic = 0xFEEDFACE; FO 0000000000000200+4"));
            let pages = first
                .lines()
                .find_map(|line| {
                    line.strip_prefix("Header tables page 0 of ")?
                        .strip_suffix(" (zero-based):")
                })
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let pages: Vec<_> = (1..pages)
                .map(|page| {
                    text(invoke(
                        &path,
                        &["--headers", &format!("--header-page={page}"), "--slice=1"],
                    ))
                })
                .collect();
            assert!(
                pages
                    .iter()
                    .any(|page| page.contains("Fat.Magic = 0xCAFEBABE; FO 0000000000000000+4"))
            );
            let last_headers = pages.last().unwrap();
            assert!(last_headers.contains(
                "Segment[69].Name = 0x00000000000000000000000000000000; FO 000000000000113C+16"
            ));
            assert!(!last_headers.lines().any(|line| line.starts_with("Next: ")));
        }
    }
    assert_eq!(fs::read(path).unwrap(), fat);
}

#[test]
fn malformed_te_preserves_raw_cli_and_unknown_machine_does_not_choose_host_decoder() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("firmware.te");
    let mut bytes = te::te(0xffff);
    fs::write(&path, &bytes).unwrap();
    assert!(text(invoke(&path, &["--headers"])).contains("unknown machine width"));
    assert!(
        !invoke(&path, &["--disassemble", "--entry"])
            .status
            .success()
    );
    assert!(
        text(invoke(
            &path,
            &["--disassemble", "--entry", "--arch=x86-32"]
        ))
        .contains("explicit override")
    );
    assert!(!invoke(&path, &["--symbols"]).status.success());
    te::put16(&mut bytes, 6, 39);
    fs::write(&path, &bytes).unwrap();
    assert!(!invoke(&path, &["--structures"]).status.success());
    assert!(!text(invoke(&path, &["--dump"])).is_empty());
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

#[test]
fn malformed_macho_thread_preserves_the_checked_entry_and_viewable_raw_record() {
    let directory = tempfile::tempdir().unwrap();
    for (cpu, big) in [(7, false), (0x0100_0007, true)] {
        let path = directory.path().join(format!("damaged-{cpu:x}.macho"));
        let (original, at) = macho_images::malformed_thread_with_main(cpu, big);
        fs::write(&path, &original).unwrap();
        let structures = text(invoke(&path, &["--structures"]));
        assert!(
            structures.contains(&format!(
                "load command | unsupported | Command[2] LC_THREAD\n    Record: FO {at:016X}+18\n    Target: unavailable"
            )),
            "{structures}"
        );
        assert!(structures.contains("thread-state count exceeds its command"));
        assert!(structures.contains("Target: FO 0000000000000500+1"));
        let decode = text(invoke(&path, &["--disassemble", "--entry"]));
        assert!(decode.contains("0000000000000500"), "{decode}");
        assert_eq!(fs::read(path).unwrap(), original);
    }
}

#[test]
fn malformed_macho_segment_keeps_headers_safe_entry_and_physical_ranges() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("bad-segment.macho");
    for (cpu, big, command) in [
        (7, false, "LC_SEGMENT"),
        (0x0100_0007, true, "LC_SEGMENT_64"),
    ] {
        let (original, at) = macho_images::malformed_segment_with_main(cpu, big, 0x3000, 0x900);
        fs::write(&path, &original).unwrap();
        let size = macho_images::segment_size(cpu);
        let structures = text(invoke(&path, &["--structures"]));
        assert!(structures.contains(&format!(
            "load command | unsupported | Command[2] {command}\n    Record: FO {at:016X}+{size:X}\n    Target: unavailable"
        )), "{structures}");
        assert!(structures.contains("more file bytes than memory"));
        assert!(structures.contains("Target: FO 0000000000000500+1"));
        let headers = text(invoke(&path, &["--headers"]));
        assert!(headers.contains("Segment[2].FileSize"), "{headers}");
        let decode = text(invoke(&path, &["--disassemble", "--entry"]));
        assert!(decode.contains("FO 0000000000000500"));
        let ranges = text(invoke(&path, &["--ranges"]));
        assert!(ranges.contains("File range inventory incomplete"));
        assert!(!ranges.contains("Unclaimed image tail"));
        let raw = range_row(&ranges, "Outside load map");
        assert_eq!(range_bytes(&path, raw, &[]), original[0x800..]);
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}

#[test]
fn malformed_macho_section_preserves_exact_raw_descriptor_and_checked_mappings() {
    let directory = tempfile::tempdir().unwrap();
    let cpu = 0x0100_0007;
    let section = macho_images::section_at(cpu, 0);
    for big in [false, true] {
        let path = directory
            .path()
            .join(if big { "damaged-be" } else { "damaged-le" });
        let mut bytes = macho_images::linked_sections(cpu, big);
        macho_images::put32(&mut bytes, section + 48, u32::MAX, big);
        fs::write(&path, &bytes).unwrap();

        let structures = text(invoke(&path, &["--structures"]));
        assert!(structures.contains(&format!(
            "section | unsupported | Section[1] __TEXT,__text\n    Record: FO {section:016X}+50\n    Target: unavailable"
        )), "{structures}");
        assert!(structures.contains("section target unavailable"));
        assert!(structures.contains("Target: FO 0000000000000508+4"));
        assert!(structures.contains("Target: FO 0000000000000500+1"));
        let raw_field = text(invoke(&path, &["--dump", "--offset=0x98"]));
        assert!(
            raw_field.contains("0000000000000098  FF FF FF FF"),
            "{raw_field}"
        );
        let sibling = text(invoke(&path, &["--dump", "--offset=.3000"]));
        assert!(
            sibling.contains("0000000000000680  64 61 74 61"),
            "{sibling}"
        );
        let entry = text(invoke(&path, &["--disassemble", "--entry"]));
        assert!(entry.contains("0000000000000500"), "{entry}");
        let ranges = text(invoke(&path, &["--ranges"]));
        assert!(ranges.contains("File range inventory incomplete"));
        assert!(!ranges.contains("Unclaimed image tail"));
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[test]
fn malformed_macho_object_remains_inspectable_in_the_selected_fat_member() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("mismatch-universal");
    let mut bytes = macho_images::fat_objects(true, true);
    let slice_start = 0x2000;
    let descriptor = slice_start + macho_images::section_at(0x0100_000c, 0);
    let data = slice_start + macho_images::DATA;
    macho_images::put32(&mut bytes, descriptor + 48, u32::MAX, false);
    bytes[data..data + 4].copy_from_slice(b"peer");
    fs::write(&path, &bytes).unwrap();

    let structures = text(invoke(&path, &["--structures", "--slice", "1"]));
    assert!(structures.contains(&format!(
        "section | unsupported | Section[1] __TEXT,__text\n    Record: FO {descriptor:016X}+50\n    Target: unavailable"
    )), "{structures}");
    assert!(
        structures.contains(&format!("Target: FO {data:016X}+80")),
        "{structures}"
    );
    let policy = text(invoke(&path, &["--ranges", "--slice", "1"]));
    assert!(
        policy.contains("File range inventory incomplete"),
        "{policy}"
    );
    let sibling = text(invoke(&path, &["--dump", "--slice", "1", "--offset=.1100"]));
    assert!(
        sibling.contains(&format!("{data:016X}  70 65 65 72")),
        "{sibling}"
    );
    let other = text(invoke(&path, &["--structures", "--slice", "0"]));
    assert!(
        other.contains("section | interpreted | Section[1] __TEXT,__text"),
        "{other}"
    );
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn malformed_macho_section_table_preserves_later_segment_in_the_cli() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("mismatch.macho");
    let bytes = macho_images::linked_section_table_mismatch(0x0100_0007, false);
    fs::write(&path, &bytes).unwrap();
    let structures = text(invoke(&path, &["--structures"]));
    assert!(structures.contains(
        "section | unsupported | Command[2].Sections\n    Record: FO 0000000000000168+50\n    Target: unavailable"
    ), "{structures}");
    assert!(structures.contains("Command[3].Section[1] __MORE,__late"));
    assert!(structures.contains("section ordinal is unavailable"));
    assert!(structures.contains("n_sect=3 (ordinal unavailable"));
    let entry = text(invoke(&path, &["--disassemble", "--entry"]));
    assert!(entry.contains("FO 0000000000000500"), "{entry}");
    let later = text(invoke(&path, &["--dump", "--offset=.4000"]));
    assert!(later.contains("00000000000006C0  6C 61 74 65"), "{later}");
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn macho_thread_entry_and_object_relocation_records_are_host_independent() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("program.macho");
    for (cpu, thumb, architecture) in [
        (7, false, "x86-32"),
        (0x0100_0007, false, "x86-64"),
        (12, false, "arm"),
        (12, true, "thumb"),
        (0x0100_000c, false, "aarch64"),
    ] {
        for big in [false, true] {
            let original = macho_images::unix_thread(cpu, big, thumb);
            fs::write(&path, &original).unwrap();
            assert!(text(invoke(&path, &["--structures"])).contains("LC_UNIXTHREAD"));
            assert!(text(invoke(&path, &["--dump", "--entry"])).contains("0000000000000500"));
            if !big {
                let decode = text(invoke(&path, &["--disassemble", "--entry"]));
                assert!(
                    decode.contains(&format!("Profile: {architecture}")),
                    "{decode}"
                );
            }
            assert_eq!(fs::read(&path).unwrap(), original);
        }
    }
    let mut original = macho_images::object(0x0100_0007, false, &[[4, 0x0400_0002]]);
    fs::write(&path, &original).unwrap();
    let records = text(invoke(&path, &["--structures"]));
    assert!(records.contains("Record: FO 0000000000000600+8"));
    assert!(records.contains("Target: FO 0000000000000404+4"));
    assert!(records.contains("stored=0x12345678"));
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.overwrite(FileOffset::new(0x600), &[8]).unwrap();
    save_document(&mut document).unwrap();
    original[0x600] = 8;
    assert_eq!(fs::read(&path).unwrap(), original);
    let records = text(invoke(&path, &["--structures"]));
    assert!(records.contains("Target: FO 0000000000000408+4"));
}

#[test]
fn dos_far_pointer_listing_distinguishes_the_slot_and_code_address() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("far-slot.exe");
    let mut bytes = dos::far_slot_mz(true, true);
    for relocated in [true, false] {
        if !relocated {
            dos::put16(&mut bytes, 6, 0);
        }
        fs::write(&path, &bytes).unwrap();
        let listing = text(invoke(&path, &["--disassemble", "--entry"]));
        let row = listing
            .lines()
            .find(|line| line.starts_with("FO "))
            .unwrap();
        assert!(row.contains("2E66FF1E2000"), "{row}");
        assert!(row.contains("[slot DOS 0000000000000050+6]"), "{row}");
        assert_eq!(row.contains("-> DOS 0000000000000014 (x86-16)"), relocated);
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn dos_headers_entry_segment_goto_and_relocation_word_save() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("program.exe");
    let mut original = dos::mz();
    fs::write(&path, &original).unwrap();
    let headers = text(invoke(&path, &["--headers"]));
    for expected in [
        "Format: MZ",
        "Entry: DOS 0003:0004",
        "Stack: DOS 0040:1234",
        "DOS load module: FO 40+100",
        "DOS overlay: FO 140+10",
        "DOS.e_crlc = 0x2; FO 0000000000000006+2",
    ] {
        assert!(headers.contains(expected), "{headers}");
    }
    let structures = text(invoke(&path, &["--structures"]));
    assert!(structures.contains("Record: FO 000000000000001C+4"));
    assert!(structures.contains("Target: FO 000000000000007C+2"));
    assert!(structures.contains("no complete word in the load module"));
    let ranges = text(invoke(&path, &["--ranges"]));
    assert!(ranges.contains("FO 0000000000000140+10  DOS overlay"));
    assert!(ranges.contains("FO 0000000000000040+100  Load-backed bytes"));
    let entry = text(invoke(&path, &["--disassemble", "--entry"]));
    let explicit = text(invoke(&path, &["--disassemble", "--offset=0003:0004"]));
    assert_eq!(explicit, entry);
    assert!(entry.contains("Profile: x86-16"));
    assert!(entry.contains("0000000000000074"));
    assert!(entry.contains("jmp short 0x000a"));
    assert!(
        !invoke(&path, &["--dump", "--offset=0000:0100"])
            .status
            .success()
    );
    let offset = FileOffset::new(dos::WORD as u64);
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.overwrite(offset, &[0xef]).unwrap();
    save_document(&mut document).unwrap();
    original[dos::WORD] = 0xef;
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(text(invoke(&path, &["--headers"])), headers);
    assert!(text(invoke(&path, &["--dump", "--offset=0003:000C"])).contains("EF 9A"));

    dos::put16(&mut original, 4, 0);
    fs::write(&path, &original).unwrap();
    let headers_error = invoke(&path, &["--headers"]);
    assert!(!headers_error.status.success());
    assert!(String::from_utf8_lossy(&headers_error.stderr).contains("DOS page count"));
    assert!(!text(invoke(&path, &["--dump"])).is_empty());
}

#[test]
fn dos_mz_assembly_accepts_a_relocated_call_beyond_the_entry_segment() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("late.exe");
    let original = dos::late_call_mz();
    fs::write(&path, &original).unwrap();
    for offset in ["10074", "1003:0004"] {
        // The CLI is in view mode. The jump destination is load-relative.
        for (source, bytes) in [
            ("nop", "90"),
            ("jmp .1003A", "E9 03 00"),
            ("jmp 1003A", "E9 03 00"),
        ] {
            let assembled = text(invoke(&path, &["--assemble", source, "--offset", offset]));
            assert_eq!(assembled.trim(), bytes);
        }
    }
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn dos_mz_structure_pages_reach_the_last_relocation() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("large.exe");
    let (image, load) = dos::many_mz_relocations(12_997);
    fs::write(&path, image).unwrap();
    let page = text(invoke(&path, &["--structures", "--structure-page", "203"]));
    assert!(page.contains("Structure records (12997)"));
    assert!(page.contains("DOS relocation 12996"));
    assert!(page.contains(&format!("Record: FO {:016X}+4", 0x1c + 12996 * 4)));
    assert!(page.contains(&format!("Target: FO {:016X}+2", load + 4)));
    assert!(!page.contains("capped"));
    assert!(
        !invoke(&path, &["--structures", "--structure-page", "204"])
            .status
            .success()
    );
}

#[test]
fn dos_com_requires_an_override_and_keeps_backing_offsets_on_save() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("stub.com");
    let mut original = dos::COM_SAMPLE;
    fs::write(&path, original).unwrap();
    let raw = text(invoke(&path, &["--disassemble"]));
    assert!(raw.contains("Profile: x86-32"));
    assert!(!invoke(&path, &["--headers"]).status.success());

    let headers = text(invoke(&path, &["--dos-com", "--headers"]));
    assert!(headers.contains("Format: COM"));
    assert!(headers.contains("Entry: DOS 0000:0100 (PSP-relative)"));
    assert!(headers.contains("DOS COM program FO 0000000000000000+10 VA 0000000000000100+10"));
    assert!(!headers.contains("; header FO"));
    let entry = text(invoke(&path, &["--dos-com", "--disassemble", "--entry"]));
    assert!(entry.contains("Profile: x86-16"));
    assert!(entry.contains("FO 0000000000000000 VA 0000000000000100"));
    assert!(entry.contains("jmp short 0x0104"));
    let at_four = text(invoke(
        &path,
        &["--dos-com", "--disassemble", "--offset=0000:0104"],
    ));
    assert!(at_four.contains("FO 0000000000000004 VA 0000000000000104"));
    assert!(at_four.contains("mov ax,0x1234") || at_four.contains("mov ax, 0x1234"));
    for rejected in ["0001:00F4", "0000:00FF", "0000:10000", ".110"] {
        assert!(
            !invoke(
                &path,
                &[
                    "--dos-com",
                    "--disassemble",
                    &format!("--offset={rejected}")
                ]
            )
            .status
            .success()
        );
    }
    assert!(
        !invoke(&path, &["--dos-com", "--raw", "--disassemble"])
            .status
            .success()
    );

    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.overwrite(FileOffset::new(5), &[0x78]).unwrap();
    save_document(&mut document).unwrap();
    original[5] = 0x78;
    assert_eq!(fs::read(&path).unwrap(), original);
    let listing = text(invoke(
        &path,
        &["--dos-com", "--disassemble", "--offset=.104"],
    ));
    assert!(listing.contains("B87812") && listing.contains("0x1278"));
}

#[test]
fn dos_overlay_cli_keeps_checked_header_offsets_and_exact_save_bytes() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("nested.exe");
    let mut expected = dos::nested_overlays(false);
    fs::write(&path, &expected).unwrap();
    let structures = text(invoke(&path, &["--structures"]));
    assert!(structures.contains("header | interpreted | DOS.Overlay[1]"));
    assert!(structures.contains("Record: FO 0000000000000140+40"));
    assert!(structures.contains("header | interpreted | DOS.Overlay[2]"));
    assert!(structures.contains("Record: FO 00000000000001D0+40"));

    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.overwrite(FileOffset::new(0x15a), &[7]).unwrap();
    save_document(&mut document).unwrap();
    expected[0x15a] = 7;
    assert_eq!(fs::read(&path).unwrap(), expected);
    let structures = text(invoke(&path, &["--structures"]));
    assert!(structures.contains("DOS overlay 7; load FO 180+50"));
    assert!(structures.contains("DOS overlay 2; load FO 210+40"));
    let headers = text(invoke(&path, &["--headers"]));
    assert!(headers.contains("DOS.Overlay[1].e_ovno"));
    assert!(headers.contains("FO 000000000000015A+2"));
}

#[test]
fn netware_cli_dispatches_by_signature_and_type_and_preserves_other_sections() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("not-a-netware-extension.bin");
    for (module_type, format) in [(0, "NLM"), (1, "LAN"), (2, "DSK")] {
        fs::write(&path, netware::with_loader(module_type)).unwrap();
        let headers = text(invoke(&path, &["--headers"]));
        assert!(headers.contains(&format!("Format: {format}")));
        assert!(headers.contains("Entry: CO 4"));
    }
    let records = text(invoke(&path, &["--structures"]));
    assert!(records.contains("Initialized data"));
    assert!(records.contains("Target: FO 0000000000000130+10"));
    assert!(records.contains("Record: FO 000000000000003A+4"));
    let imports = text(invoke(&path, &["--imports"]));
    assert!(imports.contains("TESTLIB"));
    assert!(imports.contains("Import"));
    assert!(imports.contains("FO 0000000000000198"));
    let exports = text(invoke(&path, &["--exports"]));
    assert!(exports.contains("Start"));
    assert!(exports.contains("FO 0000000000000104"));
    let code = text(invoke(&path, &["--disassemble", "--entry"]));
    assert_eq!(code, text(invoke(&path, &["--disassemble", "--offset=.4"])));
    assert!(code.contains("FO 0000000000000104 CO 0000000000000004"));
    assert!(code.contains("-> CO 000000000000000A"));

    let mut original = netware::with_loader(2);
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document
        .overwrite(FileOffset::new(netware::DATA as u64), &[0x7f])
        .unwrap();
    save_document(&mut document).unwrap();
    original[netware::DATA] = 0x7f;
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(text(invoke(&path, &["--dump", "--offset=130"])).contains("7F 00"));

    netware::put32(&mut original, 24, 0x84);
    netware::put32(&mut original, 42, 0x18800);
    netware::put32(&mut original, 50, 0x19a31);
    fs::write(&path, &original).unwrap();
    let error = invoke(&path, &["--headers"]);
    assert!(!error.status.success());
    assert!(String::from_utf8_lossy(&error.stderr).contains("packed NetWare version 4"));
    let dump = text(invoke(&path, &["--dump"]));
    assert!(dump.contains("4E 65 74 57"));
    assert!(dump.contains("84 00 00 00"));

    netware::put32(&mut original, 24, 5);
    fs::write(&path, original).unwrap();
    let error = invoke(&path, &["--headers"]);
    assert!(!error.status.success());
    assert!(String::from_utf8_lossy(&error.stderr).contains("NetWare fixed header version"));
    assert!(text(invoke(&path, &["--dump"])).contains("4E 65 74 57"));
}

#[test]
fn netware_sharelib_cli_reports_backed_ranges_and_unresolved_imports() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("sharelib-host.nlm");
    let commands = directory.path().join("sharelib-references.json");
    for embedded in [true, false] {
        let (bytes, base) = netware::with_shared(0, embedded);
        fs::write(&path, &bytes).unwrap();
        let records = text(invoke(&path, &["--structures"]));
        assert_eq!(records.contains("Embedded shared NetWare header"), embedded);
        assert!(records.contains("section | interpreted | Shared code"));
        assert!(records.contains("Record: FO 000000000000010A+8"));
        assert!(records.contains(&format!("Target: FO {:016X}+20", base + netware::CODE)));
        assert!(records.contains(&format!("Target: FO {:016X}+1", base + netware::DATA + 1)));
        let imports = text(invoke(&path, &["--imports"]));
        assert!(imports.contains("import Extern"));
        assert!(imports.contains("external destination unresolved"));
        assert!(imports.contains(&format!("Record: FO {:016X}+13", base + 0x198)));
        let exports = text(invoke(&path, &["--exports"]));
        assert!(exports.contains("export Child"));
        assert!(exports.contains(&format!("file FO {:016X}", base + netware::ENTRY)));
        fs::write(
            &commands,
            serde_json::json!({
                "schema_version": 1,
                "read_only": true,
                "commands": [
                    {"id":"navigate.goto", "arguments":{"offset":base + netware::ENTRY}},
                    {"id":"analysis.reference-list"},
                    {"id":"navigate.reference-hit", "arguments":{"index":0}}
                ]
            })
            .to_string(),
        )
        .unwrap();
        let report: serde_json::Value = serde_json::from_str(&text(invoke(
            &path,
            &["--replay-commands", commands.to_str().unwrap()],
        )))
        .unwrap();
        let references = &report["references"];
        assert_eq!(report["cursor"], (base + netware::DATA + 4).to_string());
        assert_eq!(references["domain"], "netware_file");
        assert_eq!(references["target"], (base + netware::ENTRY).to_string());
        assert_eq!(references["source_profiles"], serde_json::json!([]));
        assert_eq!(references["state"], "complete");
        assert_eq!(references["rows"].as_array().unwrap().len(), 1);
        assert_eq!(references["rows"][0]["record"], (base + 0x184).to_string());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn netware_auxiliary_cli_and_save_keep_the_actual_day_and_raw_offsets() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("auxiliary.nlm");
    let mut expected = netware::with_auxiliary(0);
    fs::write(&path, &expected).unwrap();
    let headers = text(invoke(&path, &["--headers"]));
    assert!(headers.contains("NetWare.ProductVersion.Day"));
    assert!(headers.contains("FO 00000000000000C2+4"));
    let records = text(invoke(&path, &["--structures"]));
    for name in [
        "NetWare.ProductVersion",
        "NetWare.Copyright",
        "NetWare.Extended",
        "NetWare.CustomHeader",
    ] {
        assert!(records.contains(&format!("header | interpreted | {name}")));
    }
    assert!(records.contains("12.34.56 2026-12-02"));
    assert!(records.contains("generated notice"));

    let day = netware::AUXILIARY_START + 28;
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document
        .overwrite(FileOffset::new(day as u64), &[3])
        .unwrap();
    save_document(&mut document).unwrap();
    expected[day] = 3;
    assert_eq!(fs::read(&path).unwrap(), expected);
    assert!(text(invoke(&path, &["--structures"])).contains("12.34.56 2026-12-03"));
}

#[path = "../../../tests/fixtures/pe_directories.rs"]
mod pe_directories;
use pe_directories as pe;

#[path = "../../../tests/fixtures/image_range_cases.rs"]
mod range_cases;

#[test]
fn range_inventory_matches_generated_file_and_memory_intervals() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("image");
    for case in range_cases::cases() {
        fs::write(&path, &case.bytes).unwrap();
        let selection = case.member.map(|index| format!("--slice={index}"));
        let options: Vec<_> = selection.iter().map(String::as_str).collect();
        let mut args = vec!["--ranges"];
        args.extend_from_slice(&options);
        let output = text(invoke(&path, &args));
        assert_eq!(
            output.contains("File range inventory incomplete."),
            case.incomplete,
            "{}: {output}",
            case.name
        );
        let mut document = Document::new(FileSource::open(&path).unwrap());
        let image = formats::inspect(&mut document, case.member)
            .unwrap()
            .unwrap();
        for row in case.rows {
            row.check_edges(&image);
            assert!(
                output.contains(&row.label),
                "{} missing {} in {output}",
                case.name,
                row.label
            );
            let index = range_row(&output, &row.label);
            if let Some(span) = row.stored {
                assert_eq!(
                    range_bytes(&path, index, &options),
                    case.bytes[span],
                    "{}",
                    case.name
                );
            } else {
                let mut args = vec!["--range-bytes", index];
                args.extend_from_slice(&options);
                let rejected = invoke(&path, &args);
                assert!(!rejected.status.success());
                assert!(rejected.stdout.is_empty());
                let message = String::from_utf8_lossy(&rejected.stderr);
                assert!(
                    message.contains("no file bytes") || message.contains("zero-fill"),
                    "{message}"
                );
            }
        }
        assert_eq!(fs::read(&path).unwrap(), case.bytes);
    }
}

#[test]
fn pe_structural_edits_relocate_checked_records_without_remapping_overlay_bytes() {
    const STUB: usize = 0x80;
    const BLOCK: usize = 0x200;
    const COUNT: usize = 17;
    const LAST_DEBUG_POINTER: usize = 0x484;

    fn write_file_offsets(bytes: &mut [u8], minimum: usize, delta: usize) {
        for (field, value) in [
            (0x3c, 0x80),                                     // DOS e_lfanew
            (0x8c + delta, 0x7b0),                            // COFF symbol table
            (0x98 + 60 + delta, 0x200),                       // SizeOfHeaders
            (0x98 + minimum + 4 * 8 + delta, 0x780),          // Certificate directory
            (0x98 + minimum + COUNT * 8 + 20 + delta, 0x200), // Section raw data
            (0x468 + delta, 0x760),                           // File-only debug data
            (LAST_DEBUG_POINTER + delta, 0x500),              // Mapped debug data
        ] {
            pe_directories::dword(bytes, field, (value + delta) as u32);
        }
    }

    fn assert_location(editor: &mut Editor<FileSource>, delta: usize) -> formats::StructureRef {
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        let entry_va = formats::VirtualAddress::new(0x401000);
        assert_eq!(image.entry, Some(entry_va));
        assert_eq!(
            image.va_to_file(entry_va).unwrap().get(),
            (0x200 + delta) as u64
        );
        let field = image
            .fields
            .iter()
            .find(|field| field.name == "COFF.PointerToSymbolTable")
            .unwrap();
        assert_eq!(field.range.offset.get(), (0x8c + delta) as u64);
        assert_eq!(field.value, (0x7b0 + delta) as u64);
        let index = image
            .records
            .iter()
            .position(|row| row.name == "PE.COFF.SymbolTable")
            .unwrap();
        let row = &image.records[index];
        assert_eq!(row.record.offset.get(), (0x8c + delta) as u64);
        assert_eq!(row.target.unwrap().offset.get(), (0x7b0 + delta) as u64);
        let selection = image.structure_ref(index).unwrap();
        let layout = image.file_layout().unwrap();
        assert!(!layout.inventory_incomplete());
        let overlay = formats::FileRange {
            offset: FileOffset::new((0x7ce + delta) as u64),
            len: 0x32,
        };
        assert!(layout.ranges().contains(&formats::ImageRange::File {
            range: overlay,
            kind: formats::FileRangeKind::PeOverlay
        }));
        assert_eq!(
            image.file_to_va(overlay.offset),
            Err(formats::AddressError::Unmapped)
        );

        editor
            .dispatch(EditCommand::GotoStructureRecord(selection))
            .unwrap();
        assert_eq!(editor.cursor(), FileOffset::new((0x8c + delta) as u64));
        editor
            .dispatch(EditCommand::GotoStructure(selection))
            .unwrap();
        assert_eq!(editor.cursor(), FileOffset::new((0x7b0 + delta) as u64));
        editor.refresh_symbols();
        let table = editor.symbols().unwrap();
        let symbol = table
            .entries
            .iter()
            .position(|symbol| symbol.name == "coffsym")
            .unwrap();
        editor
            .dispatch(EditCommand::GotoSymbolRecord(symbol))
            .unwrap();
        assert_eq!(editor.cursor(), FileOffset::new((0x7b0 + delta) as u64));
        editor.dispatch(EditCommand::GotoSymbol(symbol)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new((0x220 + delta) as u64));
        selection
    }

    let temp = tempfile::tempdir().unwrap();
    for (machine, minimum) in [(0x14c, 96), (0x8664, 112)] {
        let path = temp.path().join(format!("stub-layout-{machine:x}.exe"));
        let mut original = pe_directories::file_tail_sample(machine);
        for (index, byte) in original[0x680..0x700].iter_mut().enumerate() {
            *byte = 0x80 + index as u8;
        }
        let mut baseline = original.clone();
        baseline.splice(STUB..STUB, std::iter::repeat_n(0x77, BLOCK));
        write_file_offsets(&mut baseline, minimum, BLOCK);
        fs::write(&path, &baseline).unwrap();
        let mut editor = Editor::new(Document::new(FileSource::open(&path).unwrap()), false);
        editor
            .dispatch(EditCommand::SetMode(ViewMode::Hex))
            .unwrap();
        let before = assert_location(&mut editor, BLOCK);
        let layout = editor.executable().unwrap().file_layout().unwrap();

        editor
            .dispatch(EditCommand::Goto(FileOffset::new(STUB as u64)))
            .unwrap();
        editor
            .dispatch(EditCommand::InsertFill {
                length: BLOCK as u64,
                byte: 0xa5,
            })
            .unwrap();
        let mut expanded = baseline.clone();
        expanded.splice(STUB..STUB, std::iter::repeat_n(0xa5, BLOCK));
        write_file_offsets(&mut expanded, minimum, 2 * BLOCK);
        editor
            .document_mut()
            .overwrite(
                FileOffset::new(0x3c),
                &expanded[0x3c..LAST_DEBUG_POINTER + 2 * BLOCK + 4],
            )
            .unwrap();
        assert_stale_structure(&mut editor, before);
        assert!(!layout.is_current(editor.executable().unwrap()));
        let inserted = assert_location(&mut editor, 2 * BLOCK);
        for _ in 0..2 {
            editor.dispatch(EditCommand::Undo).unwrap();
        }
        assert!(!editor.document().is_dirty());
        assert_stale_structure(&mut editor, inserted);
        let undone = assert_location(&mut editor, BLOCK);
        for _ in 0..2 {
            editor.dispatch(EditCommand::Redo).unwrap();
        }
        assert_stale_structure(&mut editor, undone);
        let redone = assert_location(&mut editor, 2 * BLOCK);
        editor.dispatch(EditCommand::DiscardEdit).unwrap();
        assert_stale_structure(&mut editor, redone);
        assert!(!editor.document().is_dirty());
        assert_eq!(fs::read(&path).unwrap(), baseline);
        let restored = assert_location(&mut editor, BLOCK);

        editor
            .dispatch(EditCommand::Goto(FileOffset::new(STUB as u64)))
            .unwrap();
        editor.dispatch(EditCommand::BeginEdit).unwrap();
        editor
            .dispatch(EditCommand::DeleteBytes(BLOCK as u64))
            .unwrap();
        editor
            .document_mut()
            .overwrite(
                FileOffset::new(0x3c),
                &original[0x3c..LAST_DEBUG_POINTER + 4],
            )
            .unwrap();
        assert_stale_structure(&mut editor, restored);
        let pending = assert_location(&mut editor, 0);
        assert_eq!(editor.dispatch(EditCommand::Save).unwrap(), Effect::Save);
        let source = save_document(editor.document_mut()).unwrap();
        editor.complete_save(source);
        assert!(!editor.document().is_dirty());
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_stale_structure(&mut editor, pending);
        assert_location(&mut editor, 0);
        let saved_layout = editor.executable().unwrap().file_layout().unwrap();
        for (start, end, kind) in [
            (0x680, 0x700, formats::FileRangeKind::Padding),
            (0x7ce, 0x800, formats::FileRangeKind::PeOverlay),
        ] {
            let range = formats::FileRange {
                offset: FileOffset::new(start as u64),
                len: (end - start) as u64,
            };
            assert!(
                saved_layout
                    .ranges()
                    .contains(&formats::ImageRange::File { range, kind })
            );
            let before = editor.cursor();
            editor
                .dispatch(EditCommand::GotoFileTarget(range.offset))
                .unwrap();
            assert_eq!(editor.cursor(), range.offset);
            editor.dispatch(EditCommand::ReturnNavigation).unwrap();
            assert_eq!(editor.cursor(), before);
            editor
                .dispatch(EditCommand::SelectFileBlock(range))
                .unwrap();
            assert_eq!(
                editor.dispatch(EditCommand::ExportBlock).unwrap(),
                Effect::ExportBlock(range)
            );
            let output = temp.path().join(format!("raw-{machine:x}-{start:x}.bin"));
            let mut export = BlockExport::begin(
                editor.document(),
                range,
                &output,
                ExportOffset::Append,
                false,
            )
            .unwrap()
            .unwrap();
            assert_eq!(
                export.step(editor.document_mut()).unwrap(),
                ExportProgress::Staging {
                    done: range.len,
                    total: range.len
                }
            );
            assert_eq!(export.publish(editor.document()).unwrap(), range.len);
            assert_eq!(fs::read(output).unwrap(), original[start..end]);
            assert_eq!(fs::read(&path).unwrap(), original);
        }
        let structures = text(invoke(&path, &["--structures"]));
        assert!(structures.contains("Record: FO 000000000000008C+8"));
        assert!(structures.contains("Target: FO 00000000000007B0+12"));
        let ranges = text(invoke(&path, &["--ranges"]));
        assert!(ranges.contains("FO 00000000000007CE+32  PE overlay (unclaimed)"));
        assert!(
            text(invoke(&path, &["--dump", "--offset=0x7f0"]))
                .contains("00000000000007F0  4D 5A 78 78")
        );
    }
}

#[test]
fn elf_headless_last_header_page_keeps_the_final_retained_section_field() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("many-sections.elf");
    // Two program-header records precede the section records.
    let index = formats::MAX_FORMAT_RECORDS - 3;
    for (bits, big) in [(32, true), (64, false)] {
        let bytes = elf::many_sections(bits, big, 5000);
        fs::write(&path, &bytes).unwrap();
        let first = text(invoke(&path, &["--headers"]));
        let fields: usize = first
            .lines()
            .find_map(|line| line.strip_prefix("Fields (")?.strip_suffix("):"))
            .unwrap()
            .parse()
            .unwrap();
        let page = ((fields - 1) / 64).to_string();
        let last = text(invoke(&path, &["--headers", "--header-page", &page]));
        let width = if bits == 64 { 8 } else { 4 };
        let offset = elf::section_header(bits, index) + if bits == 64 { 56 } else { 36 };
        assert!(
            last.contains(&format!(
                "Section[{index}].EntrySize = 0x20; FO {offset:016X}+{width}"
            )),
            "{last}"
        );
        assert!(!last.contains("Next: --headers"));
        let raw = text(invoke(
            &path,
            &["--dump", "--offset", &format!("{offset:X}")],
        ));
        let prefix = if big { "00 00 00 20" } else { "20 00 00 00" };
        assert!(
            raw.starts_with(&format!("{offset:016X}  {prefix}")),
            "{raw}"
        );
    }
}

#[test]
fn pe_headless_last_header_page_keeps_exact_section_fields() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("many-sections.exe");
    let count = formats::MAX_FORMAT_ENTRIES - 1;
    for machine in [0x14c, 0x8664] {
        let (bytes, last) = pe_directories::many_sections_sample(machine, count as u16);
        fs::write(&path, &bytes).unwrap();
        let first = text(invoke(&path, &["--headers"]));
        assert!(first.contains("Next: --headers --header-page 1"));
        let fields: usize = first
            .lines()
            .find_map(|line| line.strip_prefix("Fields (")?.strip_suffix("):"))
            .unwrap()
            .parse()
            .unwrap();
        let page = ((fields - 1) / 64).to_string();
        let final_page = text(invoke(&path, &["--headers", "--header-page", &page]));
        let prefix = format!("Section[{}].", count - 1);
        for (name, value, offset, width) in [
            ("Name", u64::from_be_bytes(*b".last\0\0\0"), 0, 8),
            ("PointerToRelocations", (bytes.len() - 16) as u64, 24, 4),
            ("PointerToLinenumbers", (bytes.len() - 6) as u64, 28, 4),
            ("NumberOfLinenumbers", 1, 34, 2),
        ] {
            let expected = format!(
                "{prefix}{name} = 0x{value:X}; FO {:016X}+{width}",
                last + offset
            );
            assert!(
                final_page.contains(&expected),
                "{expected} missing from {final_page}"
            );
        }
        assert!(!final_page.contains("Next: --headers"));
        let dumped = text(invoke(&path, &["--dump", "--offset", &format!("{last:X}")]));
        assert!(dumped.starts_with(&format!("{last:016X}  2E 6C 61 73 74 00 00 00")));
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn pe_headless_coff_section_payloads_keep_physical_ranges() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("coff-section-tables.exe");
    let bytes = pe_directories::section_coff_sample(0x8664);
    fs::write(&path, &bytes).unwrap();
    let ranges = text(invoke(&path, &["--ranges"]));
    assert!(ranges.contains("FO 0000000000000730+14  PE file metadata"));
    assert!(ranges.contains("FO 0000000000000748+C  PE file metadata"));
    assert!(ranges.contains("FO 0000000000000744+4  PE overlay (unclaimed)"));
    let records = text(invoke(&path, &["--structures"]));
    for (name, field, data) in [
        ("Relocations", "00000000000001A8+4", "0000000000000730+14"),
        ("LineNumbers", "00000000000001AC+4", "0000000000000748+C"),
    ] {
        let (_, row) = records
            .split_once(&format!("PE.Section[0].COFF.{name}"))
            .unwrap();
        let row: Vec<_> = row.lines().take(3).collect();
        assert!(row[1].contains(&format!("Record: FO {field}")));
        assert!(row[2].contains(&format!("Target: FO {data}")));
    }
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn pe_headless_ranges_preserve_metadata_boundaries_and_raw_overlays() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tail.exe");
    let original = pe_directories::file_tail_sample(0x8664);
    fs::write(&path, &original).unwrap();
    let ranges = text(invoke(&path, &["--ranges"]));
    for (expected, span) in [
        ("FO 0000000000000680+80  Stored padding", 0x680..0x700),
        ("FO 0000000000000760+4  PE file metadata", 0x760..0x764),
        (
            "FO 0000000000000764+1C  PE overlay (unclaimed)",
            0x764..0x780,
        ),
        ("FO 0000000000000780+20  PE file metadata", 0x780..0x7a0),
        ("FO 00000000000007C2+C  PE file metadata", 0x7c2..0x7ce),
        (
            "FO 00000000000007CE+32  PE overlay (unclaimed)",
            0x7ce..0x800,
        ),
    ] {
        let index = range_row(&ranges, expected);
        assert_eq!(range_bytes(&path, index, &[]), original[span]);
    }
    let structures = text(invoke(&path, &["--structures"]));
    assert!(structures.contains("PE.COFF.StringTable"));
    assert!(structures.contains("Target: FO 00000000000007C2+C"));
    let raw = text(invoke(&path, &["--dump", "--offset=0x7f0"]));
    assert!(raw.contains("00000000000007F0  4D 5A 78 78"), "{raw}");
    assert_eq!(fs::read(&path).unwrap(), original);

    let mut damaged = original;
    pe_directories::dword(&mut damaged, 0x7c2, u32::MAX);
    fs::write(&path, &damaged).unwrap();
    let ranges = text(invoke(&path, &["--ranges"]));
    assert!(ranges.contains("File range inventory incomplete. Unclassified bytes stay raw."));
    assert!(ranges.contains("FO 0000000000000780+20  PE file metadata"));
    assert!(ranges.contains("FO 00000000000007C6+3A  Outside load map"));
    assert!(!ranges.contains("PE overlay (unclaimed)"));
    let index = range_row(&ranges, "FO 00000000000007C6+3A  Outside load map");
    assert_eq!(range_bytes(&path, index, &[]), damaged[0x7c6..]);
    assert_eq!(raw, text(invoke(&path, &["--dump", "--offset=0x7f0"])));
    assert_eq!(fs::read(path).unwrap(), damaged);
}

#[test]
fn headless_range_export_streams_multiple_chunks_and_rejects_virtual_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("range-bytes.bin");
    let mut pe = pe_directories::file_tail_sample(0x14c);
    pe.extend((0..=u16::MAX).map(|value| value.to_le_bytes()[0]));
    fs::write(&path, &pe).unwrap();
    let ranges = text(invoke(&path, &["--ranges"]));
    let overlay = range_row(&ranges, "FO 00000000000007CE+10032  PE overlay (unclaimed)");
    assert_eq!(range_bytes(&path, overlay, &[]), pe[0x7ce..]);
    assert_eq!(fs::read(&path).unwrap(), pe);

    let te = te::te64();
    fs::write(&path, &te).unwrap();
    let ranges = text(invoke(&path, &["--ranges"]));
    let virtual_row = range_row(&ranges, "Zero-fill in region");
    for (index, reason) in [(virtual_row, "zero-fill memory"), ("999", "no such row")] {
        let output = invoke(&path, &["--range-bytes", index]);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(&format!("image range {index}")), "{error}");
        assert!(error.contains(reason), "{error}");
    }
    assert_eq!(fs::read(&path).unwrap(), te);
}

#[test]
fn pe_headless_retains_damaged_section_and_exports_its_raw_tail() {
    let dir = tempfile::tempdir().unwrap();
    for machine in [0x14c, 0x8664] {
        let path = dir.path().join(format!("{machine:x}.exe"));
        let (bytes, damaged) = pe_directories::damaged_section_sample(machine);
        fs::write(&path, &bytes).unwrap();
        let records = text(invoke(&path, &["--structures"]));
        assert!(records.contains(&format!(
            "section | unsupported | PE.Section[1] .broken\n    Record: FO {damaged:016X}+28\n    Target: unavailable"
        )), "{records}");
        let entry = text(invoke(&path, &["--disassemble", "--entry"]));
        assert!(entry.contains("FO 0000000000000200"), "{entry}");
        let valid = text(invoke(&path, &["--dump", "--offset=.402000"]));
        assert!(valid.contains("0000000000000420  A5 A5 A5 A5"), "{valid}");
        let rejected = invoke(&path, &["--dump", "--offset=.403000"]);
        assert!(!rejected.status.success());
        assert!(rejected.stdout.is_empty());
        let ranges = text(invoke(&path, &["--ranges"]));
        assert!(ranges.contains("File range inventory incomplete"));
        assert!(!ranges.contains("PE overlay (unclaimed)"));
        let line = range_row(&ranges, "FO 0000000000000440+40  Outside load map");
        assert_eq!(range_bytes(&path, line, &[]), bytes[0x440..]);
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[test]
fn pe_headless_keeps_sections_and_symbols_after_directory_count_damage() {
    let dir = tempfile::tempdir().unwrap();
    for (machine, minimum) in [(0x14c, 96), (0x8664, 112)] {
        let path = dir.path().join(format!("{machine:x}.exe"));
        let bytes = pe_directories::overstated_directory_count_sample(machine);
        let count = 0x98 + minimum - 4;
        fs::write(&path, &bytes).unwrap();
        let records = text(invoke(&path, &["--structures"]));
        assert!(records.contains("unsupported | PE.DirectoryTable.Count"));
        assert!(records.contains(&format!("Record: FO {count:016X}+4")));
        assert!(records.contains("18 declared; 17 complete"));
        assert!(records.contains("PE.Certificate[1]"));
        let symbols = text(invoke(&path, &["--symbols"]));
        assert!(symbols.contains("coffsym"));
        assert!(symbols.contains("18 declared; 17 complete"));
        let entry = text(invoke(&path, &["--disassemble", "--entry"]));
        assert!(entry.contains("ret"));
        let ranges = text(invoke(&path, &["--ranges"]));
        assert!(ranges.contains("File range inventory incomplete"));
        assert!(ranges.contains("FO 00000000000007CE+32  Outside load map"));
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[test]
fn pe_headless_global_pointer_labels_the_checked_position_without_a_size() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("global-pointer.exe");
    for (machine, record) in [(0x14c, 0x138), (0x8664, 0x148)] {
        let original = pe_directories::sample(machine);
        fs::write(&path, &original).unwrap();
        let output = text(invoke(&path, &["--structures"]));
        let point = format!(
            "PE.Directory[8] GlobalPointer\n    Record: FO {record:016X}+8\n    Target: FO 0000000000000200 (address only)"
        );
        assert!(output.contains(&point), "{output}");
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}

#[test]
fn pe_directory_paging_exposes_bounded_suffix_without_hiding_certificates() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("many-directories.exe");
    let count = formats::MAX_FORMAT_RECORDS + 10;
    for machine in [0x14c, 0x8664] {
        let bytes = pe_directories::many_directory_entries_sample(machine, count);
        fs::write(&path, &bytes).unwrap();
        let first = text(invoke(&path, &["--structures"]));
        assert!(first.contains("PE.Certificate[1]"));
        assert!(first.contains("Next: --structures --structure-page 1"));
        let page = ((formats::MAX_FORMAT_RECORDS - 1) / 64).to_string();
        let last = text(invoke(&path, &["--structures", "--structure-page", &page]));
        assert!(last.contains("PE.DirectoryTable.RawSuffix"));
        assert!(last.contains(&format!("through {} retained as raw bytes", count - 1)));
        assert!(!last.contains("Next:"));
    }
}

#[test]
fn pe_rt_string_raw_save_preserves_the_directory_and_invalid_payload() {
    for machine in [0x14c, 0x8664] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("resource-strings.exe");
        let mut expected = pe_directories::string_table_sample(machine);
        pe_directories::word(&mut expected, 0x502, 0xd800);
        fs::write(&path, &expected).unwrap();

        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0x542), b"Z").unwrap();
        save_document(&mut document).unwrap();
        expected[0x542] = b'Z';
        assert_eq!(fs::read(&path).unwrap(), expected);

        let mut reopened = Document::new(FileSource::open(&path).unwrap());
        let image = formats::inspect(&mut reopened, None).unwrap().unwrap();
        let invalid = image
            .records
            .iter()
            .find(|row| row.name == "PE.ResourceString ID 0 / language #1033")
            .unwrap();
        assert_eq!(invalid.status, formats::StructureStatus::Unsupported);
        assert!(invalid.target.is_none());
        let raw = image
            .records
            .iter()
            .find(|row| row.name == "PE.ResourceData type #6 / name #1 / language #1033")
            .unwrap();
        assert_eq!(
            raw.target,
            Some(formats::FileRange {
                offset: FileOffset::new(0x500),
                len: 50
            })
        );
        let other_language = image
            .records
            .iter()
            .find(|row| row.name == "PE.ResourceString ID 0 / language #1041")
            .unwrap();
        assert_eq!(other_language.detail, "Zeta");
    }
}

#[test]
fn pe_directory_cli_and_native_save_preserve_certificates_and_overlay() {
    for (machine, name) in [(0x14c, "pe32.exe"), (0x8664, "pe64.exe")] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        let mut expected = pe_directories::runtime_sample(machine);
        fs::write(&path, &expected).unwrap();
        let output = text(invoke(&path, &["--structures"]));
        assert!(output.contains("PE.Directory[4] Security"));
        assert!(output.contains("PE.ResourceData type #10 / name \"Café\" / language #1033"));
        assert!(output.contains("PE.Relocation[0:1] HIGHADJ"));
        assert!(output.contains("PE.Certificate[1]"));
        assert!(output.contains("PE.TLS.Callback[0]"));
        assert!(output.contains("Next: --structures --structure-page 1"));
        let remaining = text(invoke(&path, &["--structures", "--structure-page=1"]));
        assert!(remaining.contains("PE.LoadConfig.GuardLongJumpTargetCount"));
        let all = format!("{output}\n{remaining}");
        assert!(all.contains("PE.LoadConfig.SecurityCookie"));
        assert!(all.contains("Target: FO 0000000000000680+"));
        assert!(output.contains("signature not verified"));
        assert!(output.contains("debug RVA and file pointer disagree"));
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0x500), b"Z").unwrap();
        document.overwrite(FileOffset::new(0x680), b"Y").unwrap();
        save_document(&mut document).unwrap();
        expected[0x500] = b'Z';
        expected[0x680] = b'Y';
        assert_eq!(fs::read(&path).unwrap(), expected);
        assert_eq!(text(invoke(&path, &["--structures"])), output);
        assert_eq!(
            text(invoke(&path, &["--structures", "--structure-page=1"])),
            remaining
        );
    }
}

#[test]
fn modern_pe_load_config_fields_are_paged_and_rechecked_after_save() {
    let dir = tempfile::tempdir().unwrap();
    for machine in [0x14c, 0x8664] {
        let path = dir.path().join(format!("config-{machine:x}.exe"));
        let mut expected = pe_directories::modern_load_config_sample(machine);
        fs::write(&path, &expected).unwrap();
        let mut editor = Editor::new(Document::new(FileSource::open(&path).unwrap()), false);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        let page_for = |name| {
            let at = image
                .records
                .iter()
                .position(|row| row.name == name)
                .unwrap();
            (at / 64).to_string()
        };
        let modern_page = page_for("PE.LoadConfig.UmaFunctionPointers");
        assert_ne!(modern_page, "0");
        let later = text(invoke(
            &path,
            &["--structures", "--structure-page", &modern_page],
        ));
        assert!(later.contains("PE.LoadConfig.UmaFunctionPointers"));
        assert!(later.contains("PE.LoadConfig.RawLayoutTail"));

        let name = "PE.LoadConfig.GuardEHContinuation[0]";
        let entry_page = page_for(name);
        let index = image
            .records
            .iter()
            .position(|row| row.name == name)
            .unwrap();
        let entry = image.structure_ref(index).unwrap();
        let output = || {
            text(invoke(
                &path,
                &["--structures", "--structure-page", &entry_page],
            ))
        };
        let targets = |rendered: &str, file_byte| {
            let after_name = rendered.split_once(name).unwrap().1;
            let block = after_name.lines().take(5).collect::<Vec<_>>().join("\n");
            assert!(block.contains("Record: FO 0000000000000650+4"));
            assert!(
                block.contains(&format!("Target: FO {file_byte:016X}+1")),
                "{block}"
            );
        };
        targets(&output(), 0x210);
        editor
            .document_mut()
            .overwrite(FileOffset::new(0x650), &0x1020_u32.to_le_bytes())
            .unwrap();
        assert_stale_structure(&mut editor, entry);
        save_document(editor.document_mut()).unwrap();
        pe_directories::dword(&mut expected, 0x650, 0x1020);
        assert_eq!(fs::read(&path).unwrap(), expected);
        targets(&output(), 0x220);
    }
}

#[test]
fn ne_cli_reports_segment_domains_and_preserves_bytes_after_edit() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("segmented.exe");
    let mut original = ne::ne();
    fs::write(&path, &original).unwrap();
    let headers = text(invoke(&path, &["--headers"]));
    for expected in [
        "Format: NE",
        "NE header: FO 80",
        "Entry: NE 0001:0004",
        "Stack: NE 0003:0028",
        "NE.InitialIP = 0x4; FO 0000000000000094+2",
    ] {
        assert!(headers.contains(expected), "{expected}\n{headers}");
    }
    let structures = text(invoke(&path, &["--structures"]));
    for expected in [
        "Record: FO 00000000000000C0+8",
        "Target: FO 0000000000000200+20",
        "allocation only",
        "iterated data",
    ] {
        assert!(structures.contains(expected), "{expected}\n{structures}");
    }
    let entry = text(invoke(&path, &["--disassemble", "--entry"]));
    assert_eq!(
        entry,
        text(invoke(&path, &["--disassemble", "--offset=.10004"]))
    );
    assert!(entry.contains("jmp short 0x000a"));
    assert!(entry.contains("-> NE 000000000001000A"));
    let failure = invoke(&path, &["--dump", "--offset=.30000"]);
    assert!(!failure.status.success());
    assert!(String::from_utf8_lossy(&failure.stderr).contains("zero-fill"));
    assert!(text(invoke(&path, &["--dump", "--offset=0002:0000"])).contains("42 00"));

    let mut document = Document::new(FileSource::open(&path).unwrap());
    document
        .overwrite(FileOffset::new(ne::DATA as u64), &[0x7f])
        .unwrap();
    save_document(&mut document).unwrap();
    original[ne::DATA] = 0x7f;
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(text(invoke(&path, &["--headers"])), headers);
}

#[path = "../../../tests/fixtures/macho_signature.rs"]
mod macho_signature;

#[test]
fn checksum_preview_is_read_only_and_macho_save_preserves_signature_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let pe = dir.path().join("signed.exe");
    let mut original = pe_directories::sample(0x8664);
    original.push(0xa9);
    pe_directories::dword(&mut original, 0xd8, 0x1234_5678);
    fs::write(&pe, &original).unwrap();
    let before = fs::metadata(&pe).unwrap().modified().unwrap();
    let output = text(invoke(&pe, &["--pe-checksum", "--read-only"]));
    assert!(output.contains("PE32+ CheckSum"), "{output}");
    assert!(output.contains("FO 00000000000000D8+4 | 12345678 ->"));
    assert!(output.contains("PE certificate table declared"));
    assert_eq!(fs::read(&pe).unwrap(), original);
    assert_eq!(fs::metadata(&pe).unwrap().modified().unwrap(), before);

    let mach = dir.path().join("signed.macho");
    let mut original = macho_signature::signed_macho(0);
    fs::write(&mach, &original).unwrap();
    assert!(!invoke(&mach, &["--pe-checksum"]).status.success());
    let output = text(invoke(&mach, &["--headers"]));
    assert!(
        output.contains("Signature blob: FO 0000000000000400+80"),
        "{output}"
    );
    assert!(output.contains("Declared code coverage: FO 0000000000000000+380"));
    let mut document = Document::new(FileSource::open(&mach).unwrap());
    document.overwrite(FileOffset::new(0x300), b"X").unwrap();
    save_document(&mut document).unwrap();
    original[0x300] = b'X';
    assert_eq!(fs::read(&mach).unwrap(), original);
    assert_eq!(text(invoke(&mach, &["--headers"])), output);
}

#[test]
fn linear_headers_structures_and_entry_survive_an_exact_native_save() {
    let directory = tempfile::tempdir().unwrap();
    for (lx, family) in [(false, "LE"), (true, "LX")] {
        let path = directory.path().join(format!("{family}.exe"));
        let mut original = linear::with_fixups(lx);
        fs::write(&path, &original).unwrap();
        let headers = text(invoke(&path, &["--headers"]));
        assert!(headers.contains(&format!("Format: {family}\n")));
        let records = text(invoke(&path, &["--structures"]));
        for row in [
            "Page[1]",
            "Resource[0]",
            "Entry[3]",
            "ImportModule[1] DOS1",
            "FixupPage[1].Record[0].Source[0]",
            "FixupPage[1].Record[4].Link[1]",
        ] {
            assert!(records.contains(&format!("{family}.{row}")), "{records}");
        }
        let entry = text(invoke(&path, &["--disassemble", "--entry"]));
        assert!(entry.contains("Profile: x86-32"));
        assert!(entry.contains("FO 0000000000001410 VA 0000000000010010"));
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document
            .overwrite(FileOffset::new(linear::ENTRY as u64), &[0x90])
            .unwrap();
        let chain_byte = linear::SECOND_PAGE + 0x22;
        document
            .overwrite(FileOffset::new(chain_byte as u64), &[0])
            .unwrap();
        save_document(&mut document).unwrap();
        original[chain_byte] = 0;
        let updated = text(invoke(&path, &["--structures"]));
        assert!(updated.contains("cycle in linear fixup chain"));
        assert!(!updated.contains(".Link[1]"));
        original[linear::ENTRY] = 0x90;
        assert_eq!(fs::read(&path).unwrap(), original);
        let reopened = text(invoke(&path, &["--disassemble", "--entry"]));
        let row = reopened
            .lines()
            .find(|line| line.contains("0000000000001410"))
            .unwrap();
        assert!(row.contains("nop"), "{reopened}");
        let updated_headers = text(invoke(&path, &["--headers"]));
        let fields_end = "Structure records:";
        assert_eq!(
            updated_headers.split_once(fields_end).unwrap().0,
            headers.split_once(fields_end).unwrap().0,
        );
    }
}

#[test]
fn legacy_export_targets_follow_entry_edits_undo_and_exact_save() {
    let directory = tempfile::tempdir().unwrap();
    for (family, mut original, name, entry_record, target) in [
        ("NE", ne::with_named_exports(), "Zebra", 0x102, ne::DATA + 2),
        (
            "LE",
            linear::with_tables(false),
            "Run",
            linear::ENTRY_TABLE + 4,
            linear::ENTRY,
        ),
        (
            "LX",
            linear::with_tables(true),
            "Run",
            linear::ENTRY_TABLE + 4,
            linear::ENTRY,
        ),
    ] {
        let path = directory.path().join(format!("{family}.exe"));
        fs::write(&path, &original).unwrap();
        let mut editor = Editor::new(Document::new(FileSource::open(&path).unwrap()), false);
        let export_record = if family == "NE" { 0xe7 } else { entry_record };
        let select = |editor: &mut Editor<FileSource>, target: usize| {
            editor.refresh_analysis();
            let image = editor.executable().unwrap();
            let index = if family == "NE" {
                image
                    .ne_exports()
                    .iter()
                    .find(|row| row.name == name)
                    .unwrap()
                    .record_index
            } else {
                image
                    .linear_exports()
                    .iter()
                    .find(|row| row.name == name)
                    .unwrap()
                    .record_index
            };
            let record = &image.records[index];
            assert_eq!(record.record.offset.get(), export_record as u64);
            assert_eq!(record.target.unwrap().offset.get(), target as u64);
            image.structure_ref(index).unwrap()
        };
        let follow = |editor: &mut Editor<FileSource>, reference, target: usize| {
            editor
                .dispatch(EditCommand::GotoStructureInCode(reference))
                .unwrap();
            assert_eq!(editor.mode(), ViewMode::Code);
            assert_eq!(editor.cursor().get(), target as u64);
        };

        let before = select(&mut editor, target);
        follow(&mut editor, before, target);
        editor.dispatch(EditCommand::BeginEdit).unwrap();
        let edit_offset = entry_record + 1;
        let changed = original[edit_offset] + 1;
        editor
            .document_mut()
            .overwrite(FileOffset::new(edit_offset as u64), &[changed])
            .unwrap();
        let history = editor.navigation_order();
        assert_stale_structure(&mut editor, before);
        assert_eq!(editor.navigation_order(), history);
        let edited = select(&mut editor, target + 1);
        editor
            .dispatch(EditCommand::GotoStructureRecord(edited))
            .unwrap();
        assert_eq!(editor.cursor().get(), export_record as u64);
        follow(&mut editor, edited, target + 1);

        editor.dispatch(EditCommand::Undo).unwrap();
        assert!(!editor.document().is_dirty());
        assert_stale_structure(&mut editor, edited);
        let undone = select(&mut editor, target);
        follow(&mut editor, undone, target);
        editor.dispatch(EditCommand::Redo).unwrap();
        assert_stale_structure(&mut editor, undone);
        let pending = select(&mut editor, target + 1);

        assert_eq!(editor.dispatch(EditCommand::Save).unwrap(), Effect::Save);
        let source = save_document(editor.document_mut()).unwrap();
        editor.complete_save(source);
        original[edit_offset] = changed;
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(!editor.document().is_dirty());
        assert_stale_structure(&mut editor, pending);
        let persisted = select(&mut editor, target + 1);
        follow(&mut editor, persisted, target + 1);

        let listing = text(invoke(&path, &["--structures"]));
        let name_row = listing
            .split_once(&format!("ResidentName {name}\n"))
            .unwrap()
            .1;
        assert_eq!(
            name_row.lines().nth(1).unwrap().trim(),
            format!("Target: FO {:016X}+1", target + 1),
        );
    }
}

#[test]
fn linear_cli_reports_source_spans_for_unbacked_and_forwarded_exports() {
    let directory = tempfile::tempdir().unwrap();
    for (lx, family) in [(false, "LE"), (true, "LX")] {
        let path = directory.path().join(format!("{family}.exe"));
        let original = linear::with_export_variants(lx);
        fs::write(&path, &original).unwrap();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        let output = text(invoke(&path, &["--structures"]));
        for (ordinal, range, meaning) in [
            (3, "000000000000028E+5", "object 1:1000"),
            (5, "000000000000029C+7", "module 1, ordinal 22"),
            (6, "00000000000002A3+7", "module 1, name offset 1"),
        ] {
            let mut record = output
                .split_once(&format!("{family}.Entry[{ordinal}]\n"))
                .unwrap()
                .1
                .lines();
            assert_eq!(record.next().unwrap().trim(), format!("Record: FO {range}"));
            assert!(record.next().unwrap().contains("Target: unavailable"));
            assert!(record.next().unwrap().contains(meaning));
        }
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
    }
}

#[test]
fn malformed_linear_page_records_remain_inspectable_and_repairable_as_raw_bytes() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("bad-page.exe");
    for (lx, format, width) in [(false, "LE", 4), (true, "LX", 8)] {
        let broken = linear::with_bad_first_page(lx, false);
        fs::write(&path, &broken).unwrap();
        let records = text(invoke(&path, &["--structures"]));
        assert!(records.contains(&format!("page | unsupported | {format}.Page[1]")));
        assert!(records.contains(&format!("Record: FO 0000000000000234+{width}")));
        assert!(records.contains(&format!(
            "import | interpreted | {format}.ImportModule[1] DOS1"
        )));
        assert!(
            !invoke(&path, &["--disassemble", "--entry"])
                .status
                .success()
        );

        let repaired = linear::with_fixups(lx);
        let descriptor = linear::PAGES..linear::PAGES + width;
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document
            .overwrite(FileOffset::new(linear::PAGES as u64), &repaired[descriptor])
            .unwrap();
        save_document(&mut document).unwrap();
        assert_eq!(fs::read(&path).unwrap(), repaired);
        assert!(
            text(invoke(&path, &["--disassemble", "--entry"]))
                .contains("FO 0000000000001410 VA 0000000000010010")
        );
    }
}

#[test]
fn le_iterated_page_cli_uses_the_checked_map_and_keeps_lx_selection_separate() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("le-iterated.exe");
    let original = linear::le_iterated(false);
    fs::write(&path, &original).unwrap();
    let dump = text(invoke(&path, &["--le-page", "1"]));
    assert!(dump.contains("LE page [1], read-only logical bytes (LE iteration records)"));
    assert!(dump.contains("page map record FO 0000000000000234+4"));
    assert!(dump.contains("payload FO 000000000000146C+A"));
    assert!(dump.contains("L +00000010  C3 90 90 90"));
    let records = text(invoke(&path, &["--structures"]));
    assert!(records.contains("Logical target: --le-page 1 L+10+1"));
    assert!(!invoke(&path, &["--lx-page", "1"]).status.success());
    assert!(!invoke(&path, &["--le-page", "0"]).status.success());
    assert_eq!(fs::read(&path).unwrap(), original);
    let inline = linear::le_iterated_slot(false);
    fs::write(&path, &inline).unwrap();
    let last = text(invoke(&path, &["--le-page", "1", "--section-page", "15"]));
    assert!(last.contains("payload FO 0000000000001400+8"));
    assert!(last.contains("L +00000FF0  CC 90 90 C3"));
    assert_eq!(fs::read(path).unwrap(), inline);
}

#[test]
fn lx_packed_page_output_marks_page_relative_targets_and_stored_provenance() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lx-packed.exe");
    for (exepack2, encoding) in [(false, "EXEPACK:1"), (true, "EXEPACK:2")] {
        let original = linear::lx_packed(exepack2);
        fs::write(&path, &original).unwrap();
        let dump = text(invoke(&path, &["--lx-page", "1"]));
        assert!(dump.contains(&format!(
            "LX page [1], read-only logical bytes ({encoding})"
        )));
        assert!(dump.contains("page map record FO 0000000000000234+8"));
        assert!(dump.contains("payload FO 0000000000001400+A"));
        assert!(dump.contains("L +00000010  C3 90 90 90"));
        let page = text(invoke(&path, &["--lx-page", "1", "--section-page", "15"]));
        assert!(page.contains("L +00000FF0  00 00 00 00"));
        assert!(!invoke(&path, &["--lx-page", "2"]).status.success());
        assert!(!invoke(&path, &["--elf-section", "1"]).status.success());
        assert!(!invoke(&path, &["--lx-page", "0"]).status.success());
        assert!(
            !invoke(&path, &["--lx-page", "1", "--offset", "0"])
                .status
                .success()
        );
        let records = text(invoke(&path, &["--structures"]));
        assert!(records.contains("Logical target: --lx-page 1 L+10+1"));
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}

#[test]
fn linear_range_cli_paginates_checked_bytes_with_per_page_provenance() {
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("cross-page.lx");
    let original = linear::cross_page_ranges(true);
    fs::write(&path, &original).unwrap();
    let records = text(invoke(&path, &["--structures"]));
    let index = |name| {
        records
            .lines()
            .find(|row| row.ends_with(name))
            .unwrap()
            .trim_start()
            .strip_prefix('[')
            .unwrap()
            .split_once(']')
            .unwrap()
            .0
            .to_owned()
    };
    let resource = index("LX.Resource[0] type 9 ID 1");
    assert!(records.contains(&format!("--linear-range {resource} P1+FFC+100C")));
    let first = text(invoke(&path, &["--linear-range", &resource]));
    assert!(first.contains("Logical page 0 of 17"));
    assert!(first.contains("EXEPACK:1 FO 1400+5"));
    assert!(first.contains("EXEPACK:2 FO 1500+5"));
    assert!(first.contains("R +00000000  A1 A1 A1 A1 A2 A2 A2 A2"));
    let last = text(invoke(
        &path,
        &["--linear-range", &resource, "--section-page", "16"],
    ));
    assert!(last.contains("stored FO 400+8"));
    assert!(last.contains("R +00001000  00 00 00 00 B0 B1 B2 B3 B4 B5 B6 B7"));
    assert!(
        !invoke(
            &path,
            &["--linear-range", &resource, "--section-page", "17"]
        )
        .status
        .success()
    );
    let source = index("LX.FixupPage[2].Record[0].Source[0]");
    let dump = text(invoke(&path, &["--linear-source-range", &source]));
    assert!(dump.contains("Page 1 +FFE, 4 bytes"));
    assert!(dump.contains("R +00000000  A1 A1 A2 A2"));
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn lx_packed_fixup_metadata_tracks_exact_raw_saves() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lx-packed-chain.exe");
    let mut original = linear::lx_with_packed_chain(true, false);
    fs::write(&path, &original).unwrap();
    let inspect_link = |target| {
        let output = text(invoke(&path, &["--structures"]));
        let link = output
            .split_once("LX.FixupPage[1].Record[4].Link[1]")
            .unwrap()
            .1;
        let link = link.split_once("LX.FixupPage[1].Record[5]").unwrap().0;
        assert!(link.contains("Record: FO 0000000000001400+2F"), "{link}");
        assert!(
            link.contains("Logical record: --lx-page 1 L+28+4"),
            "{link}"
        );
        assert!(
            link.contains(&format!("Logical target: --lx-page 1 L+{target:X}+1")),
            "{link}"
        );
    };
    inspect_link(0x14);
    let at = linear::SECOND_PAGE + 1 + 0x28;
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document
        .overwrite(FileOffset::new(at as u64), &[0x35])
        .unwrap();
    save_document(&mut document).unwrap();
    original[at] = 0x35;
    assert_eq!(fs::read(&path).unwrap(), original);
    inspect_link(0x15);
}

#[test]
fn ne_cli_lists_loader_records_and_save_only_edits_requested_byte() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("loader.exe");
    let mut original = ne::with_loader();
    fs::write(&path, &original).unwrap();
    let structures = text(invoke(&path, &["--structures"]));
    for expected in [
        "Entry #4",
        "Record: FO 0000000000000109+6",
        "Target: FO 0000000000000302+1",
        "NonresidentName Movable",
        "Record: FO 0000000000000357+A",
        "ModuleRef #2 IO",
        "Target: FO 00000000000000FD+3",
    ] {
        assert!(structures.contains(expected), "{expected}\n{structures}");
    }
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document
        .overwrite(FileOffset::new((ne::DATA + 2) as u64), &[0x7f])
        .unwrap();
    save_document(&mut document).unwrap();
    original[ne::DATA + 2] = 0x7f;
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(text(invoke(&path, &["--structures"])), structures);
    for (os2, target) in [(false, "0000000000000390+8"), (true, "0000000000000300+10")] {
        fs::write(&path, ne::with_resources(os2)).unwrap();
        let inspected = text(invoke(&path, &["--structures"]));
        assert!(inspected.contains("Resource type"));
        assert!(inspected.contains(&format!("Target: FO {target}")));
    }
}

#[test]
fn compact_ne_cli_preserves_segment_descriptors_on_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("link4.exe");
    let mut original = ne::with_link4(0x36, false);
    fs::write(&path, &original).unwrap();
    let headers = text(invoke(&path, &["--headers"]));
    for absent in [
        "TargetOS",
        "AdditionalFlags",
        "ResourceCount",
        "ExpectedVersion",
    ] {
        assert!(!headers.contains(absent), "{headers}");
    }
    let structures = text(invoke(&path, &["--structures"]));
    for expected in [
        "ModuleRef #1 KERNEL",
        "Entry #4",
        "Record: FO 00000000000000B6+8",
    ] {
        assert!(structures.contains(expected), "{expected}\n{structures}");
    }
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document
        .overwrite(FileOffset::new(ne::DATA as u64), &[0x7f])
        .unwrap();
    save_document(&mut document).unwrap();
    original[ne::DATA] = 0x7f;
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(text(invoke(&path, &["--structures"])), structures);
}

#[test]
fn compact_ne_cli_repairs_one_module_offset_without_renumbering_records() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("link4.exe");
    let mut expected = ne::with_damaged_module_reference();
    fs::write(&path, &expected).unwrap();
    let before = text(invoke(&path, &["--structures"]));
    for label in [
        "ModuleRef #1",
        "ModuleRef #2 KERNEL",
        "external KERNEL.#7",
        "Resource type #10 / id #3",
    ] {
        assert!(before.contains(label), "{before}");
    }
    assert!(!before.contains("ModuleRef #1 KERNEL"), "{before}");

    let mut document = Document::new(FileSource::open(&path).unwrap());
    document
        .overwrite(FileOffset::new(0x134), &1u16.to_le_bytes())
        .unwrap();
    save_document(&mut document).unwrap();
    ne::put16(&mut expected, 0x134, 1);
    assert_eq!(fs::read(&path).unwrap(), expected);
    let after = text(invoke(&path, &["--structures"]));
    assert!(after.contains("ModuleRef #1 KERNEL"), "{after}");
    assert!(after.contains("ModuleRef #2 KERNEL"), "{after}");
    // Each fixup has its own record and its decoded source-site row.
    assert_eq!(after.matches("external KERNEL.#7").count(), 4, "{after}");
    assert!(after.contains("Resource type #10 / id #3"), "{after}");
}

#[test]
fn short_ne_cli_preserves_padding_and_segment_descriptors_on_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("link3.exe");
    let mut original = ne::with_early_linker(2, 0x32);
    original[ne::HEADER + 0x30..ne::HEADER + 0x32].copy_from_slice(&[0x5a, 0xa5]);
    fs::write(&path, &original).unwrap();
    let headers = text(invoke(&path, &["--headers"]));
    assert!(
        headers.contains("NE.Flags = 0x321; FO 000000000000008C+2"),
        "{headers}"
    );
    for absent in ["SectorShift", "MovableEntryCount", "TargetOS"] {
        assert!(!headers.contains(absent), "{headers}");
    }
    let structures = text(invoke(&path, &["--structures"]));
    for expected in [
        "ModuleRef #1 KERNEL",
        "Record: FO 00000000000000B2+8",
        "Target: FO 0000000000000402+1",
    ] {
        assert!(structures.contains(expected), "{expected}\n{structures}");
    }
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.overwrite(FileOffset::new(0x400), &[0x7f]).unwrap();
    document
        .overwrite(FileOffset::new((ne::HEADER + 0x0c) as u64), &[0x25])
        .unwrap();
    save_document(&mut document).unwrap();
    original[0x400] = 0x7f;
    original[ne::HEADER + 0x0c] = 0x25;
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(text(invoke(&path, &["--structures"])), structures);
    let updated = text(invoke(&path, &["--headers"]));
    assert!(updated.contains("NE.Flags = 0x325; FO 000000000000008C+2"));
    for absent in ["SectorShift", "MovableEntryCount", "TargetOS"] {
        assert!(!updated.contains(absent), "{updated}");
    }
}

#[test]
fn ne_cli_retains_fixup_provenance_after_an_exact_chain_byte_edit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ne-fixups.exe");
    let mut original = ne::with_fixups();
    fs::write(&path, &original).unwrap();
    let structures = text(invoke(&path, &["--structures"]));
    for expected in [
        "Record: FO 0000000000000222+8",
        "Record: FO 0000000000000210+2",
        "Target: FO 0000000000000304+1",
        "external GDI.Foreign, unresolved",
        "ImportedName Foreign",
        "Record: FO 0000000000000100+8",
    ] {
        assert!(structures.contains(expected), "{expected}\n{structures}");
    }
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document
        .overwrite(FileOffset::new((ne::CODE + 8) as u64), &[8])
        .unwrap();
    save_document(&mut document).unwrap();
    original[ne::CODE + 8] = 8;
    assert_eq!(fs::read(&path).unwrap(), original);
    let structures = text(invoke(&path, &["--structures"]));
    assert!(structures.contains("cycle in NE fixup source chain"));
    assert!(!structures.contains("NE.Fixup[1:1].Source"));
    assert!(structures.contains("Record: FO 0000000000000222+8"));
}

#[test]
fn ne_self_loader_cli_recovers_raw_bytes_after_a_version_edit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("self-loader.exe");
    let mut original = ne::with_self_loader();
    fs::write(&path, &original).unwrap();
    let structures = text(invoke(&path, &["--structures"]));
    for expected in [
        "NE.SelfLoader.BootApp",
        "Record: FO 0000000000000204+4",
        "Target: FO 0000000000000230+1",
        "NE.SelfLoader.SetOwner",
        "supplied by the Windows kernel at runtime",
    ] {
        assert!(structures.contains(expected), "{expected}\n{structures}");
    }
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document
        .overwrite(FileOffset::new(ne::CODE as u64), b"B")
        .unwrap();
    save_document(&mut document).unwrap();
    original[ne::CODE] = b'B';
    assert_eq!(fs::read(&path).unwrap(), original);
    let structures = text(invoke(&path, &["--structures"]));
    assert!(structures.contains("Unsupported Win16 self-loader version 3042"));
    assert!(structures.contains("Record: FO 0000000000000200+28"));
    assert!(!structures.contains("NE.SelfLoader.BootApp"));
    assert!(structures.contains("NE.Fixup[1:1]"));
}

#[test]
fn ne_iterated_cli_labels_stored_and_logical_coordinates() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ne-iterated.exe");
    let original = ne::with_iterated_fixups();
    fs::write(&path, &original).unwrap();
    let dump = text(invoke(&path, &["--ne-segment", "4"]));
    for expected in [
        "NE segment [4], read-only logical bytes",
        "Source segment descriptor FO 00000000000000D8+8, packed bytes FO 0000000000000320+E",
        "Logical page 0 of 1",
        "L +00000000  04 00 90 C3 FF FF C3 90 90 00",
    ] {
        assert!(dump.contains(expected), "{expected}\n{dump}");
    }
    assert!(!invoke(&path, &["--ne-segment", "0"]).status.success());
    assert!(!invoke(&path, &["--ne-segment", "3"]).status.success());
    assert!(
        !invoke(&path, &["--ne-segment", "4", "--section-page", "1"])
            .status
            .success()
    );
    let records = text(invoke(&path, &["--structures"]));
    assert!(records.contains("Logical target: --ne-segment 4 L+6+1"));
    assert!(records.contains("Logical record: --ne-segment 4 L+4+2"));
    assert_eq!(fs::read(path).unwrap(), original);
}
