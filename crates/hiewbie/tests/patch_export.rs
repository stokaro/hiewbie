use std::{fs, path::Path};

use hiewbie::file::{BlockImport, FileSource, ImportBudget, PatchExport, SaveError};
use hiewbie_core::patch::{PatchEncoder, PatchPlan, PatchProgress, PatchStage};
use hiewbie_core::{
    BlockPlacement, Command, Document, Editor, FileOffset, MAX_READ_BYTES, MemorySource,
};

fn finish(export: &mut PatchExport, document: &mut Document<FileSource>) -> Result<(), SaveError> {
    for _ in 0..100 {
        if export.step(document)? == PatchProgress::Complete {
            return Ok(());
        }
    }
    panic!("small fixture export did not finish");
}

fn begin(document: &Document<FileSource>, destination: &Path, replace: bool) -> PatchExport {
    PatchExport::begin(
        document,
        PatchPlan::new(document).unwrap(),
        destination,
        replace,
    )
    .unwrap()
    .unwrap()
}

fn portable_patch(document: &mut Document<MemorySource>) -> Vec<u8> {
    let mut encoder = PatchEncoder::new(PatchPlan::new(document).unwrap());
    let mut output = Vec::new();
    for _ in 0..100 {
        if encoder.step(document, &mut output).unwrap() == PatchProgress::Complete {
            return output;
        }
    }
    panic!("small portable fixture did not finish");
}

#[test]
fn native_patch_contains_exact_portable_bytes_and_keeps_pending_edits() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("данные.bin");
    let output = directory.path().join("patch.jsonl");
    fs::write(&source, b"ABCDEF").unwrap();
    let original_mtime = fs::metadata(&source).unwrap().modified().unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    document.overwrite(FileOffset::new(2), b"Z").unwrap();
    let generation = document.generation();
    let mut export = begin(&document, &output, false);

    for _ in 0..100 {
        assert_ne!(export.step(&mut document).unwrap(), PatchProgress::Complete);
        if export.is_staged() {
            break;
        }
    }
    assert!(export.is_staged());
    assert!(!output.exists());
    export.publish(&document).unwrap();
    let mut reference = Document::new(MemorySource::new(b"ABCDEF".to_vec()));
    reference.overwrite(FileOffset::new(2), b"Z").unwrap();
    assert_eq!(fs::read(&output).unwrap(), portable_patch(&mut reference));
    let records: Vec<serde_json::Value> = fs::read_to_string(&output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    // Independent known SHA-256 values and exact offsets: no neighboring
    // source contents or private filesystem paths belong in this patch.
    assert_eq!(
        records,
        vec![
            serde_json::json!({
                "type": "header", "format": "hiewbie-patch", "version": 1,
                "source_length": 6, "target_length": 6,
                "source_sha256": "e9c0f8b575cbfcb42ab3b78ecc87efa3b011d9a5d10b09fa4e96f240bf6a82f5",
            }),
            serde_json::json!({
                "type": "range", "source_offset": 2, "source_length": 1,
                "target_offset": 2, "target_length": 1,
                "source_sha256": "6b23c0d5f35d1b11f9b683f0b0a617355deb11277d91ae091d399c655b87940d",
            }),
            serde_json::json!({"type": "data", "target_offset": 2, "hex": "5a"}),
            serde_json::json!({
                "type": "end", "ranges": 1,
                "target_sha256": "c19614f3de9a255f9a502af1d0c58245e019fa1e581729daf50b8d1db0aa6a10",
            }),
        ]
    );
    assert_eq!(fs::read(&source).unwrap(), b"ABCDEF");
    assert_eq!(
        fs::metadata(&source).unwrap().modified().unwrap(),
        original_mtime
    );
    assert_eq!(document.generation(), generation);
    assert!(document.is_dirty());
    assert_eq!(document.patches().unwrap()[0].bytes, b"Z");
    assert!(document.undo().unwrap());
    assert!(!document.is_dirty());
    assert!(document.redo().unwrap());
    assert_eq!(document.patches().unwrap()[0].bytes, b"Z");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
}

#[test]
fn patch_overwrite_requires_confirmation_and_preserves_output_permissions() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("patch.jsonl");
    fs::write(&source, b"ABCD").unwrap();
    fs::write(&output, b"previous patch").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&output, fs::Permissions::from_mode(0o640)).unwrap();
    }
    let mut document = Document::new(FileSource::open(&source).unwrap());
    document.insert(FileOffset::new(2), b"new").unwrap();
    assert!(
        PatchExport::begin(
            &document,
            PatchPlan::new(&document).unwrap(),
            &output,
            false,
        )
        .unwrap()
        .is_none()
    );
    assert_eq!(fs::read(&output).unwrap(), b"previous patch");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);

    let mut export = begin(&document, &output, true);
    finish(&mut export, &mut document).unwrap();
    let mut reference = Document::new(MemorySource::new(b"ABCD".to_vec()));
    reference.insert(FileOffset::new(2), b"new").unwrap();
    assert_eq!(fs::read(&output).unwrap(), portable_patch(&mut reference));
    assert_eq!(fs::read(&source).unwrap(), b"ABCD");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&output).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }
}

#[test]
fn native_import_snapshots_export_reproducible_patches_through_undo_and_redo() {
    for placement in [BlockPlacement::Overwrite, BlockPlacement::Insert] {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.bin");
        let imported = directory.path().join("import.bin");
        let patch_path = directory.path().join("import.hbp");
        let redo_path = directory.path().join("redo.hbp");
        let original: Vec<_> = (0..2 * MAX_READ_BYTES + 17)
            .map(|index| (index % 251) as u8)
            .collect();
        let import_bytes: Vec<_> = (0..MAX_READ_BYTES + 15)
            .map(|index| (index % 127 + 128) as u8)
            .collect();
        fs::write(&source, &original).unwrap();
        fs::write(&imported, &import_bytes).unwrap();
        let source_mtime = fs::metadata(&source).unwrap().modified().unwrap();
        let import_mtime = fs::metadata(&imported).unwrap().modified().unwrap();
        let mut editor = Editor::new(Document::new(FileSource::open(&source).unwrap()), false);
        let destination = 7;
        let import_start = 4;
        let import_len = MAX_READ_BYTES + 3;
        let removed = if placement == BlockPlacement::Overwrite {
            import_len
        } else {
            0
        };
        let mut expected = original.clone();
        expected.splice(
            destination..destination + removed,
            import_bytes[import_start..import_start + import_len]
                .iter()
                .copied(),
        );
        editor
            .dispatch(Command::Goto(FileOffset::new(destination as u64)))
            .unwrap();
        let before_import = PatchPlan::new(editor.document()).unwrap();
        let generation = editor.document().generation();
        let budget = ImportBudget::default();
        let mut import = BlockImport::prepare(
            &editor,
            &imported,
            FileOffset::new(import_start as u64),
            Some(import_len as u64),
            placement,
        )
        .unwrap();
        import.start(&budget).unwrap();
        while import.copied() < import_len as u64 {
            let copied = import.copied();
            assert!(!import.step(&mut editor).unwrap());
            assert!((1..=MAX_READ_BYTES as u64).contains(&(import.copied() - copied)));
            assert_eq!(editor.document().generation(), generation);
            assert!(!editor.document().is_dirty());
            before_import.validate(editor.document()).unwrap();
        }
        assert!(import.step(&mut editor).unwrap());
        drop(import);
        assert!(editor.is_editing());
        assert!(before_import.validate(editor.document()).is_err());
        let stale_path = directory.path().join("stale.hbp");
        assert!(PatchExport::begin(editor.document(), before_import, &stale_path, false).is_err());
        assert!(!stale_path.exists());

        let mut export = begin(editor.document(), &patch_path, false);
        let imported_generation = editor.document().generation();
        finish(&mut export, editor.document_mut()).unwrap();
        assert_eq!(editor.document().generation(), imported_generation);
        let encoded = fs::read(&patch_path).unwrap();
        let records: Vec<serde_json::Value> = std::str::from_utf8(&encoded)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(records[0]["source_length"], original.len());
        assert_eq!(records[0]["target_length"], expected.len());
        let range = &records[1];
        assert_eq!(range["type"], "range");
        assert_eq!(range["source_offset"], destination);
        assert_eq!(range["source_length"], removed);
        assert_eq!(range["target_offset"], destination);
        assert_eq!(range["target_length"], import_len);

        // Reproduce the exported splice independently of Document and its
        // snapshot layout. Both data chunks must use contiguous target offsets.
        let old_start = range["source_offset"].as_u64().unwrap() as usize;
        let old_end = old_start + range["source_length"].as_u64().unwrap() as usize;
        let mut reproduced = original[..old_start].to_vec();
        let data = &records[2..records.len() - 1];
        assert_eq!(data.len(), 2);
        for chunk in data {
            assert_eq!(chunk["type"], "data");
            assert_eq!(chunk["target_offset"], reproduced.len());
            let hex = chunk["hex"].as_str().unwrap();
            assert!(hex.len() <= MAX_READ_BYTES * 2);
            assert_eq!(hex.len() % 2, 0);
            let (pairs, _) = hex.as_bytes().as_chunks::<2>();
            for pair in pairs {
                reproduced
                    .push(u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap());
            }
        }
        assert_eq!(reproduced.len(), destination + import_len);
        reproduced.extend_from_slice(&original[old_end..]);
        assert_eq!(reproduced, expected, "{placement:?}");
        assert_eq!(records.last().unwrap()["type"], "end");
        assert_eq!(records.last().unwrap()["ranges"], 1);

        editor.dispatch(Command::Undo).unwrap();
        assert!(!editor.document().is_dirty());
        assert_eq!(editor.document().len(), original.len() as u64);
        assert!(
            PatchPlan::new(editor.document())
                .unwrap()
                .ranges()
                .is_empty()
        );
        editor.dispatch(Command::Redo).unwrap();
        assert!(editor.document().is_dirty());
        assert_eq!(editor.document().len(), expected.len() as u64);
        let mut redo_export = begin(editor.document(), &redo_path, false);
        finish(&mut redo_export, editor.document_mut()).unwrap();
        assert_eq!(fs::read(&redo_path).unwrap(), encoded);
        assert_eq!(fs::read(&source).unwrap(), original);
        assert_eq!(fs::read(&imported).unwrap(), import_bytes);
        assert_eq!(
            fs::metadata(&source).unwrap().modified().unwrap(),
            source_mtime
        );
        assert_eq!(
            fs::metadata(&imported).unwrap().modified().unwrap(),
            import_mtime
        );
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 4);
    }
}

#[test]
fn cancellation_removes_staging_and_preserves_source_destination_and_history() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("patch.jsonl");
    fs::write(&source, vec![0x41; MAX_READ_BYTES * 3]).unwrap();
    fs::write(&output, b"previous patch").unwrap();
    let source_mtime = fs::metadata(&source).unwrap().modified().unwrap();
    let output_mtime = fs::metadata(&output).unwrap().modified().unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    document.overwrite(FileOffset::new(1), b"Z").unwrap();
    let generation = document.generation();
    let mut export = begin(&document, &output, true);
    assert!(matches!(
        export.step(&mut document).unwrap(),
        PatchProgress::Progress {
            stage: PatchStage::SourceHash,
            completed,
            ..
        } if completed <= MAX_READ_BYTES as u64
    ));
    drop(export);
    assert_eq!(fs::read(&output).unwrap(), b"previous patch");
    assert_eq!(
        fs::metadata(&source).unwrap().modified().unwrap(),
        source_mtime
    );
    assert_eq!(
        fs::metadata(&output).unwrap().modified().unwrap(),
        output_mtime
    );
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    assert_eq!(document.generation(), generation);
    assert!(document.undo().unwrap());
    assert!(!document.is_dirty());

    let new_output = directory.path().join("new.jsonl");
    let mut export = begin(&document, &new_output, false);
    export.step(&mut document).unwrap();
    drop(export);
    assert!(!new_output.exists());
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
}

#[test]
fn stale_reviews_and_edits_during_export_fail_without_publishing() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("patch.jsonl");
    fs::write(&source, b"ABCDEF").unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    let stale = PatchPlan::new(&document).unwrap();
    document.overwrite(FileOffset::new(2), b"Z").unwrap();
    assert!(PatchExport::begin(&document, stale, &output, false).is_err());
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);

    let mut export = begin(&document, &output, false);
    export.step(&mut document).unwrap();
    document.insert(FileOffset::new(0), b"new").unwrap();
    assert!(export.step(&mut document).is_err());
    assert!(export.step(&mut document).is_err());
    assert!(!output.exists());
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    assert_eq!(fs::read(&source).unwrap(), b"ABCDEF");
    assert!(document.undo().unwrap());
    assert_eq!(document.patches().unwrap()[0].bytes, b"Z");
}

#[test]
fn a_review_cannot_be_reused_with_another_document_at_the_same_generation() {
    let directory = tempfile::tempdir().unwrap();
    let first = directory.path().join("first.bin");
    let second = directory.path().join("second.bin");
    let output = directory.path().join("patch.jsonl");
    fs::write(&first, b"ABCD").unwrap();
    fs::write(&second, b"1234").unwrap();
    let mut document = Document::new(FileSource::open(&first).unwrap());
    let mut other = Document::new(FileSource::open(&second).unwrap());
    document.overwrite(FileOffset::new(0), b"Z").unwrap();
    other.overwrite(FileOffset::new(2), b"Z").unwrap();
    assert_eq!(document.generation(), other.generation());
    assert!(
        PatchExport::begin(&other, PatchPlan::new(&document).unwrap(), &output, false,).is_err()
    );
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
}

#[test]
fn external_source_changes_abort_and_clean_up_the_export() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("patch.jsonl");
    fs::write(&source, b"ABCDEF").unwrap();
    fs::write(&output, b"previous patch").unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    document.overwrite(FileOffset::new(2), b"Z").unwrap();
    let mut export = begin(&document, &output, true);
    export.step(&mut document).unwrap();
    fs::write(&source, b"external edit with a different length").unwrap();
    assert!(export.step(&mut document).is_err());
    assert_eq!(
        fs::read(&source).unwrap(),
        b"external edit with a different length"
    );
    assert_eq!(fs::read(&output).unwrap(), b"previous patch");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    assert!(document.is_dirty());
    assert!(document.undo().unwrap());
}

#[test]
fn changed_existing_destinations_and_late_creations_are_not_overwritten() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("patch.jsonl");
    fs::write(&source, b"ABCD").unwrap();
    fs::write(&output, b"previous patch").unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    document.delete(FileOffset::new(1), 2).unwrap();
    let mut export = begin(&document, &output, true);
    export.step(&mut document).unwrap();
    fs::write(&output, b"external replacement").unwrap();
    assert!(finish(&mut export, &mut document).is_err());
    assert_eq!(fs::read(&output).unwrap(), b"external replacement");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);

    let new_output = directory.path().join("new.jsonl");
    let mut export = begin(&document, &new_output, false);
    export.step(&mut document).unwrap();
    fs::write(&new_output, b"external creation").unwrap();
    assert!(finish(&mut export, &mut document).is_err());
    assert_eq!(fs::read(&new_output).unwrap(), b"external creation");
    assert_eq!(fs::read(&source).unwrap(), b"ABCD");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 3);
    assert!(document.is_dirty());
}

#[test]
fn source_aliases_and_nonregular_destinations_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let alias = directory.path().join("source-alias.bin");
    fs::write(&source, b"ABCD").unwrap();
    fs::hard_link(&source, &alias).unwrap();
    // Open after creating the hard link so its link count is captured.
    let document = Document::new(FileSource::open(&source).unwrap());
    for output in [&source, &alias] {
        assert!(
            PatchExport::begin(&document, PatchPlan::new(&document).unwrap(), output, true,)
                .is_err()
        );
    }
    assert!(
        PatchExport::begin(
            &document,
            PatchPlan::new(&document).unwrap(),
            directory.path(),
            true,
        )
        .is_err()
    );
    assert_eq!(fs::read(&source).unwrap(), b"ABCD");
    assert_eq!(fs::read(&alias).unwrap(), b"ABCD");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
}

#[test]
fn read_only_sources_allow_distinct_patch_outputs() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("readonly.bin");
    let output = directory.path().join("patch.jsonl");
    fs::write(&source, b"ABCD").unwrap();
    let permissions = fs::metadata(&source).unwrap().permissions();
    let mut read_only = permissions.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&source, read_only).unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    let result = finish(&mut begin(&document, &output, false), &mut document);
    // Restore permissions even on error so Windows can clean up this fixture.
    fs::set_permissions(&source, permissions).unwrap();
    result.unwrap();
    assert_eq!(fs::read(&source).unwrap(), b"ABCD");
    assert!(output.exists());
    assert!(!document.is_dirty());
    assert!(!document.undo().unwrap());
}

#[test]
fn read_only_and_hard_linked_existing_outputs_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("patch.jsonl");
    fs::write(&source, b"ABCD").unwrap();
    fs::write(&output, b"previous patch").unwrap();
    let document = Document::new(FileSource::open(&source).unwrap());
    let permissions = fs::metadata(&output).unwrap().permissions();
    let mut read_only = permissions.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&output, read_only).unwrap();
    let result = PatchExport::begin(&document, PatchPlan::new(&document).unwrap(), &output, true);
    fs::set_permissions(&output, permissions).unwrap();
    assert!(result.is_err());

    fs::hard_link(&output, directory.path().join("patch-alias.jsonl")).unwrap();
    assert!(
        PatchExport::begin(&document, PatchPlan::new(&document).unwrap(), &output, true,).is_err()
    );
    assert_eq!(fs::read(&output).unwrap(), b"previous patch");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 3);
}

#[cfg(unix)]
#[test]
fn symlink_destinations_are_rejected_including_links_to_the_source() {
    use std::os::unix::fs::symlink;

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let existing = directory.path().join("existing.bin");
    let link = directory.path().join("link.jsonl");
    fs::write(&source, b"ABCD").unwrap();
    fs::write(&existing, b"previous patch").unwrap();
    let document = Document::new(FileSource::open(&source).unwrap());
    for target in [&source, &existing] {
        symlink(target, &link).unwrap();
        assert!(
            PatchExport::begin(&document, PatchPlan::new(&document).unwrap(), &link, true,)
                .is_err()
        );
        fs::remove_file(&link).unwrap();
    }
    assert_eq!(fs::read(&source).unwrap(), b"ABCD");
    assert_eq!(fs::read(&existing).unwrap(), b"previous patch");
}

#[cfg(unix)]
#[test]
fn a_sparse_source_above_four_gib_can_start_and_cancel_with_bounded_steps() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("sparse.bin");
    let output = directory.path().join("patch.jsonl");
    let file = fs::File::create(&source).unwrap();
    let length = (1_u64 << 32) + 17;
    file.set_len(length).unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    document
        .overwrite(FileOffset::new(length - 1), &[0xA5])
        .unwrap();
    let mut export = begin(&document, &output, false);
    for step in 1..=2 {
        assert_eq!(
            export.step(&mut document).unwrap(),
            PatchProgress::Progress {
                stage: PatchStage::SourceHash,
                completed: MAX_READ_BYTES as u64 * step,
                total: length,
            }
        );
    }
    drop(export);
    assert!(!output.exists());
    assert_eq!(fs::metadata(&source).unwrap().len(), length);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    assert!(document.is_dirty());
    assert!(document.undo().unwrap());
    assert!(!document.is_dirty());
}

fn apply_patch(arguments: &[&Path]) -> (bool, String) {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .arg("--apply-patch")
        .args(arguments)
        .output()
        .unwrap();
    let text = [output.stdout, output.stderr].concat();
    (output.status.success(), String::from_utf8(text).unwrap())
}

#[test]
fn the_command_applies_a_patch_to_a_copy_or_to_the_file() {
    let directory = tempfile::tempdir().unwrap();
    let [source, patch, copy] =
        ["source.bin", "changes.hbp", "copy.bin"].map(|name| directory.path().join(name));
    let mut changed = Document::new(MemorySource::new(b"ABCDEF".to_vec()));
    changed.overwrite(FileOffset::new(1), b"xy").unwrap();
    changed.insert(FileOffset::new(6), b"!!").unwrap();
    fs::write(&patch, portable_patch(&mut changed)).unwrap();
    let listed = || fs::read_dir(directory.path()).unwrap().count();

    fs::write(&source, b"ABCDEF").unwrap();
    let (done, text) = apply_patch(&[&patch, &source, &copy]);
    assert!(done && text.starts_with("2 changes written to"), "{text}");
    assert_eq!(fs::read(&copy).unwrap(), b"AxyDEF!!");
    assert_eq!(fs::read(&source).unwrap(), b"ABCDEF");
    // An existing copy stays as it is.
    let (done, text) = apply_patch(&[&patch, &source, &copy]);
    assert!(!done && text.contains("already exists"), "{text}");
    fs::remove_file(&copy).unwrap();
    let (done, text) = apply_patch(&[&patch, &source]);
    assert!(done, "{text}");
    assert_eq!(fs::read(&source).unwrap(), b"AxyDEF!!");
    assert_eq!(listed(), 2);

    for (bytes, reason) in [
        (&b"AxyDEF!!"[..], "for a file of 6 bytes"),
        (b"AbCDEF", "2 bytes at 1h are not the ones"),
        (b"ABCDEf", "others differ. Nothing was written"),
    ] {
        fs::write(&source, bytes).unwrap();
        for output in [None, Some(&copy)] {
            let mut arguments = vec![patch.as_path(), source.as_path()];
            arguments.extend(output.map(std::path::PathBuf::as_path));
            let (done, text) = apply_patch(&arguments);
            assert!(!done && text.contains(reason), "{text}");
            assert_eq!(fs::read(&source).unwrap(), bytes);
            assert_eq!(listed(), 2);
        }
    }
    let (done, text) = apply_patch(&[&patch]);
    assert!(!done && text.contains("requires PATCH and FILE"), "{text}");
    fs::write(&patch, b"not a patch\n").unwrap();
    let (done, text) = apply_patch(&[&patch, &source]);
    assert!(!done && text.contains("Line 1 of the patch"), "{text}");
}
