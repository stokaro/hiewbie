use std::{fs, path::Path};

use hiewbie::file::{FileSource, PatchExport, SaveError};
use hiewbie_core::patch::{PatchEncoder, PatchPlan, PatchProgress, PatchStage};
use hiewbie_core::{Document, FileOffset, MAX_READ_BYTES, MemorySource};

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

    finish(&mut export, &mut document).unwrap();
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
    assert_eq!(document.patches()[0].bytes, b"Z");
    assert!(document.undo().unwrap());
    assert!(!document.is_dirty());
    assert!(document.redo().unwrap());
    assert_eq!(document.patches()[0].bytes, b"Z");
    assert!(export.step(&mut document).is_err());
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
    assert_eq!(document.patches()[0].bytes, b"Z");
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
