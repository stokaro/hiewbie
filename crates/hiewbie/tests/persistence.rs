use std::{
    fs,
    time::{Duration, SystemTime},
};

use hiewbie::file::{
    FileSource, Recovery, RecoveryState, SaveCommit, SaveJob, SaveStart, save_document,
};
use hiewbie_core::{ByteSource, Document, FileOffset, MAX_READ_BYTES};

#[cfg(target_os = "freebsd")]
#[path = "fixtures/freebsd_device.rs"]
mod freebsd_device;

fn fixture(bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf, Document<FileSource>) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("данные-試験.bin");
    fs::write(&path, bytes).unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    (directory, path, document)
}

fn start_save(document: &Document<FileSource>) -> SaveJob {
    match SaveJob::begin(document, false).unwrap() {
        SaveStart::Staging(job) => job,
        SaveStart::Unchanged(_) => panic!("test document has pending edits"),
    }
}

fn stage_copy(document: &mut Document<FileSource>, output: &std::path::Path) -> SaveJob {
    let mut job = SaveJob::begin_copy(document, output, false).unwrap();
    while !job.is_staged() {
        job.step(document).unwrap();
    }
    job
}

#[test]
fn recovery_copy_preserves_pending_structural_edits_from_a_read_only_file() {
    let (directory, path, document) = fixture(b"header--tail");
    drop(document);
    let permissions = fs::metadata(&path).unwrap().permissions();
    let mut read_only = permissions.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&path, read_only).unwrap();
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.delete(FileOffset::new(6), 2).unwrap();
    document.insert_fill(FileOffset::new(6), 3, 0xa5).unwrap();
    document.overwrite(FileOffset::new(9), b"T").unwrap();
    assert!(save_document(&mut document).is_err());

    let output = directory.path().join("recovered.bin");
    let job = stage_copy(&mut document, &output);
    assert!(!output.exists());
    let result = job.commit(&document);
    fs::set_permissions(&path, permissions).unwrap();
    assert!(matches!(result.unwrap(), SaveCommit::Copy(_)));
    assert_eq!(fs::read(&path).unwrap(), b"header--tail");
    assert_eq!(fs::read(&output).unwrap(), b"header\xa5\xa5\xa5Tail");
    assert!(document.is_dirty());
    assert!(document.undo().unwrap());
    assert!(document.redo().unwrap());
}

#[test]
fn recovery_copy_refuses_original_alias_and_late_output_collision() {
    let (directory, path, document) = fixture(b"original");
    drop(document);
    let alias = directory.path().join("alias.bin");
    fs::hard_link(&path, &alias).unwrap();
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.overwrite(FileOffset::new(0), b"P").unwrap();
    let dotted = directory.path().join(".").join(path.file_name().unwrap());
    assert!(SaveJob::begin_copy(&document, &dotted, false).is_err());
    assert!(SaveJob::begin_copy(&document, &alias, false).is_err());

    let output = directory.path().join("output.bin");
    let job = stage_copy(&mut document, &output);
    fs::write(&output, b"raced").unwrap();
    assert!(job.commit(&document).is_err());
    assert_eq!(fs::read(&output).unwrap(), b"raced");
    assert_eq!(fs::read(&alias).unwrap(), b"original");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 3);
    assert!(document.is_dirty());
}

#[test]
fn recovery_copy_cancels_or_refuses_a_changed_baseline_before_publication() {
    let (directory, path, mut document) = fixture(b"original");
    document.overwrite(FileOffset::new(0), b"P").unwrap();

    let output = directory.path().join("output.bin");
    drop(stage_copy(&mut document, &output));
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);

    let job = stage_copy(&mut document, &output);
    fs::write(&path, b"changed source").unwrap();
    assert!(job.commit(&document).is_err());
    assert!(SaveJob::begin_copy(&document, &output, false).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"changed source");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    assert!(document.undo().unwrap());
}

#[test]
fn canceling_save_staging_leaves_the_file_and_undo_history_intact() {
    let original = vec![0x12; MAX_READ_BYTES + 8];
    let (directory, path, mut document) = fixture(&original);
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    document.overwrite(FileOffset::new(0), &[0x34]).unwrap();
    let mut job = start_save(&document);
    job.step(&mut document).unwrap();
    assert_eq!(
        job.progress(),
        (MAX_READ_BYTES as u64, original.len() as u64)
    );
    assert!(!job.is_staged());
    assert_eq!(fs::read(&path).unwrap(), original);

    drop(job);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
    assert!(document.undo().unwrap());
    assert!(document.redo().unwrap());
    save_document(&mut document).unwrap();
    let mut expected = original;
    expected[0] = 0x34;
    assert_eq!(fs::read(&path).unwrap(), expected);
}

#[test]
fn incomplete_or_stale_save_cannot_replace_the_source() {
    let (directory, path, mut document) = fixture(b"original");
    document.overwrite(FileOffset::new(0), b"first").unwrap();
    assert!(start_save(&document).commit(&document).is_err());
    let mut job = start_save(&document);
    job.step(&mut document).unwrap();
    assert!(job.is_staged());

    let mut other = Document::new(FileSource::open(&path).unwrap());
    other.overwrite(FileOffset::new(0), b"first").unwrap();
    assert!(job.step(&mut other).is_err());
    document.overwrite(FileOffset::new(0), b"later").unwrap();
    assert!(job.commit(&document).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"original");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    assert!(document.is_dirty());
}

#[test]
fn source_change_after_staging_prevents_replacement() {
    let (directory, path, mut document) = fixture(b"original");
    document.overwrite(FileOffset::new(0), b"pending").unwrap();
    let mut job = start_save(&document);
    job.step(&mut document).unwrap();
    assert!(job.is_staged());
    fs::write(&path, b"changed externally").unwrap();
    assert!(job.commit(&document).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"changed externally");
    let recovery = Recovery::open(&path).unwrap();
    let output = directory.path().join("verified-copy");
    assert_eq!(
        recovery.copy(&output).unwrap(),
        RecoveryState::SourceChanged
    );
    assert_eq!(fs::read(&output).unwrap(), b"pendingl");
    assert_eq!(recovery.clear().unwrap(), RecoveryState::SourceChanged);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    assert!(document.undo().unwrap());
}

fn same_length_write_with_original_mtime(path: &std::path::Path) -> SystemTime {
    const BYTES: &[u8] = b"external";
    let before = fs::metadata(path).unwrap();
    assert_eq!(before.len(), BYTES.len() as u64);
    let modified = before.modified().unwrap();
    let file = fs::File::open(path).unwrap();
    #[cfg(windows)]
    let change_time = {
        use std::os::windows::io::AsHandle;
        hiewbie_windows_metadata::change_time(file.as_handle()).unwrap()
    };
    // A filesystem can report the same change time for multiple writes in a
    // clock tick. Assert that the fixture advances it before testing detection.
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(25));
        fs::write(path, BYTES).unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let after = file.metadata().unwrap();
        assert_eq!(after.len(), before.len());
        assert_eq!(after.modified().unwrap(), modified);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if (after.ctime(), after.ctime_nsec()) != (before.ctime(), before.ctime_nsec()) {
                return modified;
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsHandle;
            if hiewbie_windows_metadata::change_time(file.as_handle()).unwrap() != change_time {
                return modified;
            }
        }
    }
    panic!("the fixture filesystem did not advance its change time");
}

#[test]
fn recovery_copy_refuses_a_same_length_external_write_with_original_mtime() {
    for change_after_staging in [false, true] {
        let (directory, path, mut document) = fixture(b"original");
        let output = directory.path().join("recovered.bin");
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        let staged = change_after_staging.then(|| stage_copy(&mut document, &output));
        let original_modified = same_length_write_with_original_mtime(&path);

        let error = if let Some(job) = staged {
            job.commit(&document).err()
        } else {
            SaveJob::begin_copy(&document, &output, false).err()
        }
        .expect("recovery accepted an externally modified baseline");
        #[cfg(windows)]
        assert!(
            error.to_string().contains("Windows source change time"),
            "{error}"
        );
        #[cfg(not(windows))]
        assert!(
            error.to_string().contains("can no longer be verified"),
            "{error}"
        );
        assert_eq!(fs::read(&path).unwrap(), b"external");
        assert_eq!(
            fs::metadata(&path).unwrap().modified().unwrap(),
            original_modified
        );
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        assert!(document.is_dirty());
        assert!(document.undo().unwrap());
    }
}

#[test]
fn save_accepts_a_pre_epoch_file_timestamp() {
    let (_directory, path, document) = fixture(b"original");
    drop(document);
    let old_timestamp = std::time::UNIX_EPOCH - Duration::from_secs(42);
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(old_timestamp)
        .unwrap();
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.overwrite(FileOffset::new(0), b"O").unwrap();
    save_document(&mut document).unwrap();
    assert_eq!(fs::read(path).unwrap(), b"Original");
}

#[test]
fn save_refuses_a_same_length_external_write_with_saved_mtime() {
    let (directory, path, mut document) = fixture(b"original");
    document.overwrite(FileOffset::new(0), b"O").unwrap();
    let mut job = start_save(&document);
    job.step(&mut document).unwrap();
    assert!(job.is_staged());
    let original_modified = same_length_write_with_original_mtime(&path);

    assert!(job.commit(&document).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"external");
    assert_eq!(
        fs::metadata(&path).unwrap().modified().unwrap(),
        original_modified
    );
    assert!(document.is_dirty());
    let recovery = Recovery::open(&path).unwrap();
    let recovered = directory.path().join("recovered.bin");
    assert_eq!(
        recovery.copy(&recovered).unwrap(),
        RecoveryState::SourceChanged
    );
    assert_eq!(fs::read(recovered).unwrap(), b"Original");
    assert_eq!(fs::read(&path).unwrap(), b"external");
}

#[test]
fn restore_modified_on_close_uses_the_first_save_baseline_after_clean_update() {
    let (_directory, path, document) = fixture(b"original");
    drop(document);
    let original_time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_200_000_000);
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(original_time)
        .unwrap();
    let mut document = Document::new(FileSource::open(&path).unwrap());
    for (offset, byte) in [(0, b'O'), (7, b'L')] {
        document
            .overwrite(FileOffset::new(offset), &[byte])
            .unwrap();
        let replacement = save_document(&mut document).unwrap();
        document.rebase(replacement);
        assert!(!document.is_dirty());
        assert_ne!(
            fs::metadata(&path).unwrap().modified().unwrap(),
            original_time
        );
    }

    let unchanged = save_document(&mut document).unwrap();
    document.rebase(unchanged);
    document.source().restore_modified_on_close().unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().modified().unwrap(),
        original_time
    );
    assert_eq!(fs::read(&path).unwrap(), b"OriginaL");
}

#[test]
fn a_new_file_time_is_the_one_that_leaving_restores() {
    let (_directory, path, mut document) = fixture(b"original");
    let time = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
    let modified = || fs::metadata(&path).unwrap().modified().unwrap();
    document.overwrite(FileOffset::new(0), b"O").unwrap();
    let saved = save_document(&mut document).unwrap();
    document.rebase(saved);

    // The document keeps its revision, and the old source is stale.
    let revision = document.revision().unwrap();
    let (refreshed, recorded) = document.source().set_modified(time(1_200_000_000)).unwrap();
    assert_eq!(recorded, time(1_200_000_000));
    assert_eq!(modified(), recorded);
    assert!(document.source().set_modified(time(1)).is_err());
    document.refresh_source(refreshed);
    assert!(revision.matches(&document));
    let mut bytes = [0; 8];
    document.read_at(FileOffset::new(0), &mut bytes).unwrap();
    assert_eq!(&bytes, b"Original");

    // Without another save, leaving changes nothing. After one, it restores the
    // chosen time and not the one from before it.
    document.source().restore_modified_on_close().unwrap();
    assert_eq!(modified(), recorded);
    document.overwrite(FileOffset::new(7), b"L").unwrap();
    let saved = save_document(&mut document).unwrap();
    document.rebase(saved);
    assert_ne!(modified(), recorded);
    document.source().restore_modified_on_close().unwrap();
    assert_eq!(modified(), recorded);
    assert_eq!(fs::read(&path).unwrap(), b"OriginaL");
}

#[test]
fn restore_modified_on_close_refuses_an_external_write_with_saved_mtime() {
    let (_directory, path, mut document) = fixture(b"original");
    document.overwrite(FileOffset::new(0), b"O").unwrap();
    let saved = save_document(&mut document).unwrap();
    let saved_time = same_length_write_with_original_mtime(&path);

    assert!(saved.restore_modified_on_close().is_err());
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), saved_time);
    assert_eq!(fs::read(&path).unwrap(), b"external");
}

#[test]
fn save_preserves_untouched_bytes_across_copy_boundaries() {
    let original: Vec<_> = (0..MAX_READ_BYTES * 2 + 9).map(|i| i as u8).collect();
    let (_directory, path, mut document) = fixture(&original);
    let offset = MAX_READ_BYTES as u64 - 1;
    document
        .overwrite(FileOffset::new(offset), &[0xAB, 0xCD, 0xEF])
        .unwrap();
    assert_eq!(fs::read(&path).unwrap(), original);
    let replacement = save_document(&mut document).unwrap();
    // Persistence does not silently clear the caller's transaction.
    assert!(document.is_dirty());
    document.rebase(replacement);
    assert!(!document.is_dirty());
    assert!(!document.undo().unwrap());
    let mut expected = original;
    expected[offset as usize..offset as usize + 3].copy_from_slice(&[0xAB, 0xCD, 0xEF]);
    assert_eq!(fs::read(&path).unwrap(), expected);
    let mut bytes = [0; 3];
    document
        .read_at(FileOffset::new(offset), &mut bytes)
        .unwrap();
    assert_eq!(bytes, [0xAB, 0xCD, 0xEF]);
}

#[test]
fn save_replaces_the_path_while_existing_readers_retain_original_bytes() {
    use std::io::Read;

    let (_directory, path, mut document) = fixture(b"original bytes");
    let mut original_reader = fs::File::open(&path).unwrap();
    document.overwrite(FileOffset::new(0), b"EDIT").unwrap();
    let replacement = save_document(&mut document).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"EDITinal bytes");
    let mut original = Vec::new();
    original_reader.read_to_end(&mut original).unwrap();
    assert_eq!(original, b"original bytes");
    assert!(document.is_dirty());
    document.rebase(replacement);
    assert!(!document.is_dirty());
    let mut saved = [0; 4];
    document.read_at(FileOffset::new(0), &mut saved).unwrap();
    assert_eq!(&saved, b"EDIT");
}

#[cfg(target_os = "freebsd")]
#[test]
fn two_ufs_replacement_saves_keep_the_live_document_usable() {
    for _ in 0..16 {
        let (_directory, path, mut document) = fixture(b"old bytes");
        for replacement in *b"OX" {
            document
                .overwrite(FileOffset::new(0), &[replacement])
                .unwrap();
            let saved = save_document(&mut document).unwrap();
            document.rebase(saved);
            assert_eq!(fs::read(&path).unwrap()[0], replacement);
            let mut observed = [0];
            document.read_at(FileOffset::new(0), &mut observed).unwrap();
            assert_eq!(observed, [replacement]);
        }
    }
}

#[cfg(target_os = "freebsd")]
#[test]
fn ufs_refuses_external_writes_with_original_length_and_mtime() {
    use std::io::Write;

    let (_directory, path, mut document) = fixture(b"old bytes");
    document.overwrite(FileOffset::new(0), b"O").unwrap();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    let mut external = fs::OpenOptions::new().write(true).open(&path).unwrap();
    external.write_all(b"BAD bytes").unwrap();
    external.set_modified(modified).unwrap();
    drop(external);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);

    assert!(save_document(&mut document).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"BAD bytes");
    assert!(document.is_dirty());
}

#[test]
fn discard_and_clean_save_do_not_rewrite_the_original() {
    let (_directory, path, mut document) = fixture(b"original");
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    document.overwrite(FileOffset::new(0), b"O").unwrap();
    document.discard();
    let replacement = save_document(&mut document).unwrap();
    document.rebase(replacement);
    assert_eq!(fs::read(&path).unwrap(), b"original");
    assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), modified);
}

#[test]
fn external_truncation_is_not_overwritten_and_undo_survives() {
    let (_directory, path, mut document) = fixture(b"original");
    document.overwrite(FileOffset::new(0), b"O").unwrap();
    fs::write(&path, b"new").unwrap();
    assert!(save_document(&mut document).is_err());
    assert_eq!(fs::read(path).unwrap(), b"new");
    assert!(document.is_dirty());
    assert!(document.undo().unwrap());
    assert!(!document.is_dirty());
}

#[test]
fn same_length_external_write_is_detected() {
    let (_directory, path, mut document) = fixture(b"original");
    document.overwrite(FileOffset::new(0), b"O").unwrap();
    fs::write(&path, b"external").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_234_567))
        .unwrap();
    assert!(save_document(&mut document).is_err());
    assert!(document.read_at(FileOffset::new(0), &mut [0; 1]).is_err());
    assert_eq!(fs::read(path).unwrap(), b"external");
    assert!(document.is_dirty());
}

#[test]
fn external_replacement_with_the_same_length_is_detected() {
    let (directory, path, mut document) = fixture(b"original");
    document.overwrite(FileOffset::new(0), b"O").unwrap();
    let replacement = directory.path().join("replacement");
    fs::write(&replacement, b"external").unwrap();
    fs::rename(replacement, &path).unwrap();
    assert!(save_document(&mut document).is_err());
    assert_eq!(fs::read(path).unwrap(), b"external");
    assert!(document.is_dirty());
}

#[test]
fn missing_source_is_not_recreated_from_stale_data() {
    let (_directory, path, mut document) = fixture(b"original");
    document.overwrite(FileOffset::new(0), b"O").unwrap();
    fs::remove_file(&path).unwrap();
    assert!(save_document(&mut document).is_err());
    assert!(!path.exists());
    assert!(document.is_dirty());
}

#[test]
fn read_only_files_cannot_be_replaced() {
    let (_directory, path, document) = fixture(b"original");
    drop(document);
    let permissions = fs::metadata(&path).unwrap().permissions();
    let mut read_only = permissions.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&path, read_only).unwrap();
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.overwrite(FileOffset::new(0), b"O").unwrap();
    let result = save_document(&mut document);
    // Restore before assertions so Windows can clean up the temporary folder.
    fs::set_permissions(&path, permissions).unwrap();
    assert!(result.is_err());
    assert!(document.is_dirty());
    assert_eq!(fs::read(path).unwrap(), b"original");
}

#[test]
fn empty_files_open_without_inventing_bytes() {
    let (_directory, path, mut document) = fixture(b"");
    assert!(document.is_empty());
    assert_eq!(
        document.read_at(FileOffset::new(0), &mut [0; 1]).unwrap(),
        0
    );
    assert!(document.overwrite(FileOffset::new(0), b"x").is_err());
    assert_eq!(save_document(&mut document).unwrap().len(), 0);
    assert_eq!(fs::metadata(path).unwrap().len(), 0);
}

#[test]
fn nonregular_paths_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    assert!(FileSource::open(directory.path()).is_err());
}

#[cfg(windows)]
mod windows {
    use super::*;
    use hiewbie::file::SaveError;

    fn named(path: &std::path::Path, name: &str) -> std::path::PathBuf {
        let mut stream = path.as_os_str().to_os_string();
        stream.push(format!(":{name}:$DATA"));
        stream.into()
    }

    fn acl_command(path: &std::path::Path, options: &[&str]) {
        let output = std::process::Command::new("icacls.exe")
            .arg(path)
            .args(options)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "could not set the fixture DACL: {output:?}"
        );
    }

    fn acl_details(path: &std::path::Path) -> String {
        let output = std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile", "-NonInteractive", "-Command",
                "$ErrorActionPreference = 'Stop'; $a = Get-Acl -LiteralPath $env:HIEWBIE_ACL_FIXTURE; $a.AreAccessRulesProtected; $a.Access.Count; $a.Sddl",
            ])
            .env("HIEWBIE_ACL_FIXTURE", path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "could not read the fixture DACL: {output:?}"
        );
        String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n")
    }

    fn save_stage(directory: &std::path::Path) -> std::path::PathBuf {
        fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap())
            .find(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".hiewbie-save-")
            })
            .unwrap()
            .path()
    }

    #[test]
    fn windows_replacement_preserves_ownership_and_protected_or_inherited_dacl() {
        for (protected, explicit_entry) in [(false, false), (false, true), (true, true)] {
            let (directory, path, document) = fixture(b"original");
            drop(document);
            if protected {
                acl_command(&path, &["/inheritance:d"]);
            }
            if explicit_entry {
                acl_command(&path, &["/grant", "*S-1-1-0:(RA)"]);
            }
            let expected = acl_details(&path);
            assert_eq!(expected.lines().next() == Some("True"), protected);
            let mut document = Document::new(FileSource::open(&path).unwrap());
            document.overwrite(FileOffset::new(0), b"O").unwrap();
            let mut job = start_save(&document);
            let stage = save_stage(directory.path());
            assert_eq!(fs::metadata(&stage).unwrap().len(), 0);
            assert!(acl_details(&stage).starts_with("True\n1\n"));
            while !job.is_staged() {
                job.step(&mut document).unwrap();
            }
            assert!(matches!(
                job.commit(&document).unwrap(),
                SaveCommit::Replacement(_)
            ));
            assert_eq!(fs::read(&path).unwrap(), b"Original");
            assert_eq!(acl_details(&path), expected);
        }
    }

    #[test]
    fn a_windows_dacl_change_after_staging_refuses_replacement_and_retains_recovery() {
        let (directory, path, mut document) = fixture(b"original");
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        let mut job = start_save(&document);
        job.step(&mut document).unwrap();
        assert!(job.is_staged());

        acl_command(&path, &["/grant", "*S-1-1-0:(RA)"]);
        let changed = acl_details(&path);
        let error = match job.commit(&document) {
            Err(error) => error,
            Ok(_) => panic!("replacement accepted a concurrent Windows DACL change"),
        };
        assert!(matches!(error, SaveError::RecoveryRetained(_)), "{error}");
        assert!(
            error.to_string().contains("Windows access control changed"),
            "{error}"
        );
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(acl_details(&path), changed);
        let recovery = Recovery::open(&path).unwrap();
        let output = directory.path().join("recovered.bin");
        recovery.copy(&output).unwrap();
        assert_eq!(fs::read(output).unwrap(), b"Original");
        assert!(document.is_dirty());
    }

    #[test]
    fn a_windows_sharing_violation_restores_the_private_stage_acl() {
        use std::os::windows::fs::OpenOptionsExt;

        const SHARE_READ_AND_WRITE: u32 = 3;
        let (directory, path, mut document) = fixture(b"original");
        let original_acl = acl_details(&path);
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        let mut job = start_save(&document);
        job.step(&mut document).unwrap();
        assert!(job.is_staged());
        let stage = save_stage(directory.path());
        let private = acl_details(&stage);
        assert_ne!(original_acl, private);
        let reader = fs::OpenOptions::new()
            .read(true)
            .share_mode(SHARE_READ_AND_WRITE)
            .open(&stage)
            .unwrap();

        let publication = hiewbie::file::Publication::default();
        let Err(error) = job.commit_with_publication(&document, &publication, || {
            panic!("a stage sharing conflict must not announce publication");
        }) else {
            panic!("replacement bypassed the stage's deny-delete sharing mode");
        };
        assert_eq!(
            publication.phase(),
            hiewbie::file::PublicationPhase::Publishing
        );
        assert!(fs::read_dir(directory.path()).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".hiewbie-reserve-")
        }));
        assert!(matches!(error, SaveError::RecoveryRetained(_)), "{error}");
        assert!(
            error.to_string().contains("replacing the original file"),
            "{error}"
        );
        assert_eq!(acl_details(&stage), private);
        assert_eq!(acl_details(&path), original_acl);
        assert_eq!(fs::read(&path).unwrap(), b"original");
        drop(reader);
        let recovery = Recovery::open(&path).unwrap();
        let output = directory.path().join("recovered.bin");
        recovery.copy(&output).unwrap();
        assert_eq!(fs::read(output).unwrap(), b"Original");
    }

    #[test]
    fn a_windows_source_sharing_violation_preserves_recovery_and_allows_an_exact_retry() {
        use hiewbie::file::{Publication, PublicationPhase};
        use std::os::windows::fs::OpenOptionsExt;

        const SHARE_READ_AND_WRITE: u32 = 3;
        const DELETE_ACCESS: u32 = 0x0001_0000;
        const ERROR_ACCESS_DENIED: i32 = 5;
        const ERROR_SHARING_VIOLATION: i32 = 32;
        const ORIGINAL: &[u8] = b"header--tail";
        const TARGET: &[u8] = b"header!!!Tail";
        let (directory, path, mut document) = fixture(ORIGINAL);
        let identity = same_file::Handle::from_path(&path).unwrap();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        document.insert_fill(FileOffset::new(6), 3, b'!').unwrap();
        document.delete(FileOffset::new(9), 2).unwrap();
        document.overwrite(FileOffset::new(9), b"T").unwrap();
        let mut job = start_save(&document);
        while !job.is_staged() {
            job.step(&mut document).unwrap();
        }
        let open_for_delete = || {
            fs::OpenOptions::new()
                .access_mode(DELETE_ACCESS)
                .open(&path)
        };
        drop(open_for_delete().unwrap());
        let reader = fs::OpenOptions::new()
            .read(true)
            .share_mode(SHARE_READ_AND_WRITE)
            .open(&path)
            .unwrap();
        assert_eq!(
            open_for_delete().unwrap_err().raw_os_error(),
            Some(ERROR_SHARING_VIOLATION),
        );
        let publication = Publication::default();
        let Err(error) = job.commit_with_publication(&document, &publication, || {
            panic!("the locked destination was reported as published");
        }) else {
            panic!("replacement bypassed the original file's deny-delete sharing mode");
        };
        let SaveError::RecoveryRetained(inner) = &error else {
            panic!("sharing violation should retain recovery: {error}");
        };
        let SaveError::Io(io_error) = inner.as_ref() else {
            panic!("expected a native replacement error: {inner}");
        };
        let native = io_error.get_ref().unwrap().source().unwrap();
        // NTFS may report access denied from replacement with an open target.
        assert!(
            matches!(
                native
                    .downcast_ref::<std::io::Error>()
                    .unwrap()
                    .raw_os_error(),
                Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION)
            ),
            "{error}",
        );
        assert_eq!(publication.phase(), PublicationPhase::Publishing);
        assert_eq!(same_file::Handle::from_path(&path).unwrap(), identity);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
        assert_eq!(fs::read(&path).unwrap(), ORIGINAL);
        drop(identity);
        drop(reader);

        assert!(SaveJob::begin(&document, false).is_err());
        let recovery = Recovery::open(&path).unwrap();
        assert_eq!(recovery.state().unwrap(), RecoveryState::Prepared);
        let output = directory.path().join("recovered.bin");
        assert_eq!(recovery.copy(&output).unwrap(), RecoveryState::Prepared);
        assert_eq!(fs::read(&output).unwrap(), TARGET);
        assert_eq!(recovery.clear().unwrap(), RecoveryState::Prepared);
        assert_eq!(fs::read(&path).unwrap(), ORIGINAL);
        assert!(document.is_dirty());
        assert!(document.undo().unwrap());
        assert!(document.redo().unwrap());

        let replacement = save_document(&mut document).unwrap();
        document.rebase(replacement);
        assert_eq!(fs::read(&path).unwrap(), TARGET);
        assert_eq!(fs::read(&output).unwrap(), TARGET);
        assert_eq!(document.len(), TARGET.len() as u64);
        assert!(!document.is_dirty());
        assert!(!document.undo().unwrap());
        assert!(Recovery::open(&path).is_err());
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    }

    /// Whether this process's token holds SeSecurityPrivilege, which reading
    /// and setting audit entries requires. CI sets
    /// `HIEWBIE_REQUIRE_AUDIT_PRIVILEGE=1` so that a token without it fails
    /// these tests instead of skipping them.
    fn audit_privilege() -> bool {
        let output = std::process::Command::new("whoami.exe")
            .arg("/priv")
            .output()
            .unwrap();
        let held = String::from_utf8_lossy(&output.stdout).contains("SeSecurityPrivilege");
        assert!(
            held || std::env::var_os("HIEWBIE_REQUIRE_AUDIT_PRIVILEGE")
                .is_none_or(|value| value != "1"),
            "HIEWBIE_REQUIRE_AUDIT_PRIVILEGE is set, but the token lacks SeSecurityPrivilege"
        );
        held
    }

    fn audit_script(path: &std::path::Path, script: &str) -> String {
        let output = std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!("$ErrorActionPreference = 'Stop'; $a = Get-Acl -Audit -LiteralPath $env:HIEWBIE_ACL_FIXTURE; {script}"),
            ])
            .env("HIEWBIE_ACL_FIXTURE", path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "could not use the fixture SACL: {output:?}"
        );
        String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n")
    }

    fn add_audit_rule(path: &std::path::Path, rights: &str, protected: bool) {
        audit_script(
            path,
            &format!(
                "$a.AddAuditRule((New-Object System.Security.AccessControl.FileSystemAuditRule('Everyone', '{rights}', 'Success'))); $a.SetAuditRuleProtection(${protected}, $true); Set-Acl -LiteralPath $env:HIEWBIE_ACL_FIXTURE -AclObject $a"
            ),
        );
    }

    fn audit_details(path: &std::path::Path) -> String {
        audit_script(
            path,
            "$a.AreAuditRulesProtected; $a.GetAuditRules($true, $true, [System.Security.Principal.SecurityIdentifier]).Count; $a.GetSecurityDescriptorSddlForm('Audit')",
        )
    }

    #[test]
    fn windows_replacement_preserves_explicit_and_protected_audit_entries() {
        if !audit_privilege() {
            eprintln!("SKIP: audit entries require SeSecurityPrivilege");
            return;
        }
        for protected in [false, true] {
            let (directory, path, document) = fixture(b"original");
            drop(document);
            add_audit_rule(&path, "Write", protected);
            let expected = audit_details(&path);
            assert!(expected.starts_with(if protected { "True\n1\n" } else { "False\n1\n" }));
            let mut document = Document::new(FileSource::open(&path).unwrap());
            document.overwrite(FileOffset::new(0), b"O").unwrap();
            let modified = fs::metadata(&path).unwrap().modified().unwrap();
            let output = directory.path().join("separate.bin");
            let copy = stage_copy(&mut document, &output);
            assert!(matches!(
                copy.commit(&document).unwrap(),
                SaveCommit::Copy(_)
            ));
            assert_eq!(fs::read(&output).unwrap(), b"Original");
            assert_eq!(fs::read(&path).unwrap(), b"original");
            assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
            assert_eq!(audit_details(&path), expected);
            assert!(document.is_dirty());

            let replacement = save_document(&mut document).unwrap();
            document.rebase(replacement);
            assert_eq!(fs::read(&path).unwrap(), b"Original");
            assert_eq!(audit_details(&path), expected);
            assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
        }
    }

    #[test]
    fn a_windows_audit_change_after_staging_refuses_replacement_and_retains_recovery() {
        if !audit_privilege() {
            eprintln!("SKIP: audit entries require SeSecurityPrivilege");
            return;
        }
        let (directory, path, mut document) = fixture(b"original");
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        let mut job = start_save(&document);
        job.step(&mut document).unwrap();
        assert!(job.is_staged());

        add_audit_rule(&path, "Read", false);
        let changed = audit_details(&path);
        let error = match job.commit(&document) {
            Err(error) => error,
            Ok(_) => panic!("replacement accepted a concurrent Windows audit change"),
        };
        assert!(matches!(error, SaveError::RecoveryRetained(_)), "{error}");
        assert!(
            error.to_string().contains("Windows access control changed"),
            "{error}"
        );
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(audit_details(&path), changed);
        let output = directory.path().join("recovered.bin");
        Recovery::open(&path).unwrap().copy(&output).unwrap();
        assert_eq!(fs::read(output).unwrap(), b"Original");
        assert!(document.is_dirty());
    }

    #[test]
    fn windows_refuses_an_integrity_label_the_stage_cannot_preserve() {
        let (directory, path, document) = fixture(b"original");
        drop(document);
        acl_command(&path, &["/setintegritylevel", "L"]);
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        let error = match SaveJob::begin(&document, false) {
            Err(error) => error,
            Ok(_) => panic!("replacement accepted an incompatible integrity label"),
        };
        assert!(
            error
                .to_string()
                .contains("cannot preserve the Windows integrity label"),
            "{error}"
        );
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        assert_eq!(fs::read(path).unwrap(), b"original");
        assert!(document.is_dirty());
    }

    #[test]
    fn replacement_preserves_binary_unicode_and_empty_windows_named_streams() {
        let (_directory, path, document) = fixture(b"original");
        drop(document);
        let binary = named(&path, "notes-β");
        let empty = named(&path, "empty");
        fs::write(&binary, [0xff, 0, 0x7e]).unwrap();
        fs::write(&empty, []).unwrap();
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        let replacement = save_document(&mut document).unwrap();
        document.rebase(replacement);

        assert_eq!(fs::read(path).unwrap(), b"Original");
        assert_eq!(fs::read(binary).unwrap(), [0xff, 0, 0x7e]);
        assert!(fs::read(empty).unwrap().is_empty());
        assert!(!document.is_dirty());
    }

    #[test]
    fn same_length_windows_named_stream_change_refuses_replacement_and_retains_recovery() {
        let (directory, path, document) = fixture(b"original");
        drop(document);
        let stream = named(&path, "notes");
        fs::write(&stream, b"old").unwrap();
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        let mut job = start_save(&document);
        job.step(&mut document).unwrap();
        assert!(job.is_staged());

        let mut writer = fs::File::create(&stream).unwrap();
        std::io::Write::write_all(&mut writer, b"new").unwrap();
        writer.sync_all().unwrap();
        drop(writer);
        let error = match job.commit(&document) {
            Err(error) => error,
            Ok(_) => panic!("save accepted a concurrent named stream change"),
        };
        assert!(matches!(error, SaveError::RecoveryRetained(_)), "{error}");
        assert!(error.to_string().contains("named stream"), "{error}");
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(fs::read(stream).unwrap(), b"new");
        let recovery = Recovery::open(&path).unwrap();
        let output = directory.path().join("recovered.bin");
        recovery.copy(&output).unwrap();
        assert_eq!(fs::read(output).unwrap(), b"Original");
        assert!(document.is_dirty());
    }

    #[test]
    fn an_oversized_windows_named_stream_refuses_save_before_creating_a_stage() {
        let (directory, path, document) = fixture(b"original");
        drop(document);
        let stream = named(&path, "large");
        let limit = 8 * 1024 * 1024;
        fs::File::create(&stream)
            .unwrap()
            .set_len(limit + 1)
            .unwrap();
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        let error = match SaveJob::begin(&document, false) {
            Err(error) => error,
            Ok(_) => panic!("an oversized stream must be refused before staging"),
        };
        assert!(error.to_string().contains("8 MiB save budget"), "{error}");
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        assert_eq!(fs::read(path).unwrap(), b"original");
        assert_eq!(fs::metadata(stream).unwrap().len(), limit + 1);
        assert!(document.is_dirty());
    }

    /// One more byte at the end keeps a large file from being written in place.
    fn exercise_windows_sparse_save(source_len: u64) {
        use std::{
            io::{Read, Seek, SeekFrom, Write},
            os::windows::{fs::MetadataExt, io::AsHandle},
        };

        const SPARSE: u32 = 0x200;
        const MIB: u64 = 1024 * 1024;
        let (_directory, path, document) = fixture(b"header");
        drop(document);
        let mut file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        assert!(hiewbie_windows_metadata::enable_sparse(file.as_handle()).unwrap());
        let marker = source_len - MIB;
        file.seek(SeekFrom::Start(marker)).unwrap();
        file.write_all(b"tail").unwrap();
        file.set_len(source_len).unwrap();
        file.sync_all().unwrap();
        drop(file);

        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0), b"H").unwrap();
        document.overwrite(FileOffset::new(marker), b"T").unwrap();
        document
            .insert_fill(FileOffset::new(source_len), 1, 0)
            .unwrap();
        let logical_len = source_len + 1;
        let id = || same_file::Handle::from_path(&path).unwrap();
        let before = id();
        let replacement = save_document(&mut document).unwrap();
        assert_ne!(id(), before, "the file was not replaced");
        drop(before);
        document.rebase(replacement);
        assert!(!document.is_dirty());
        assert_eq!(document.len(), logical_len);

        let mut file = fs::File::open(&path).unwrap();
        let metadata = file.metadata().unwrap();
        assert_ne!(metadata.file_attributes() & SPARSE, 0);
        assert_eq!(metadata.len(), logical_len);
        let allocated = hiewbie_windows_metadata::allocated_bytes(file.as_handle()).unwrap();
        assert!(
            allocated <= MIB,
            "allocated {allocated} bytes for {logical_len} logical bytes"
        );
        let mut bytes = [0; 6];
        file.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"Header");
        file.seek(SeekFrom::Start(marker - 1)).unwrap();
        file.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"\0Tail\0");
        file.seek(SeekFrom::End(-6)).unwrap();
        file.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes, [0; 6]);
    }

    #[test]
    fn windows_sparse_save_keeps_the_middle_hole_and_zero_tail() {
        exercise_windows_sparse_save(8 * 1024 * 1024 + 19);
    }

    #[test]
    #[ignore = "streams more than 4 GiB of logical bytes"]
    fn windows_sparse_save_keeps_holes_beyond_four_gib() {
        exercise_windows_sparse_save((1 << 32) + 2 * 1024 * 1024 + 19);
    }

    #[test]
    fn a_save_changes_a_file_under_all_its_names() {
        let (directory, path, document) = fixture(b"original");
        drop(document);
        let alias = directory.path().join("hard-link");
        fs::hard_link(&path, &alias).unwrap();
        let mut document = Document::new(FileSource::open(&alias).unwrap());
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        save_document(&mut document).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"Original");
        assert_eq!(fs::read(&alias).unwrap(), b"Original");
        assert!(same_file::is_same_file(&path, &alias).unwrap());

        // An edit that needs a new file would leave the other name behind.
        let mut document = Document::new(FileSource::open(&alias).unwrap());
        document.insert(FileOffset::new(8), b"!").unwrap();
        assert!(matches!(
            save_document(&mut document),
            Err(SaveError::Unsupported(_))
        ));
        assert_eq!(fs::read(&path).unwrap(), b"Original");
        assert!(document.is_dirty());
    }

    #[test]
    fn a_name_added_during_editing_never_gets_another_file() {
        let (directory, path, mut document) = fixture(b"original");
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        let alias = directory.path().join("late-hard-link");
        fs::hard_link(&path, &alias).unwrap();
        let saved = save_document(&mut document).is_ok();
        let expected = if saved { b"Original" } else { b"original" };
        assert_eq!(fs::read(&path).unwrap(), expected);
        assert_eq!(fs::read(&alias).unwrap(), expected);
        assert!(same_file::is_same_file(&path, &alias).unwrap());
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod save_metadata {
    use super::*;
    use rustix::fs::{XattrFlags, fgetxattr, fgetxattr_query, fsetxattr};
    use std::{fs::File, os::unix::fs::PermissionsExt};

    fn get(file: &File, name: &str) -> Vec<u8> {
        let len = fgetxattr_query(file, name).unwrap();
        let mut bytes = vec![0; len.max(1)];
        assert_eq!(fgetxattr(file, name, bytes.as_mut_slice()).unwrap(), len);
        bytes.truncate(len);
        bytes
    }

    #[test]
    fn replacement_preserves_binary_and_empty_extended_attributes() {
        let (_directory, path, document) = fixture(b"original");
        drop(document);
        let source = File::options().read(true).write(true).open(&path).unwrap();
        for (name, bytes) in [
            ("user.hiewbie.binary", &[0, 0xff, 0x41, 0][..]),
            ("user.hiewbie.empty", &[][..]),
        ] {
            fsetxattr(&source, name, bytes, XattrFlags::empty()).unwrap();
        }
        source
            .set_permissions(fs::Permissions::from_mode(0o751))
            .unwrap();
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        let replacement = save_document(&mut document).unwrap();
        document.rebase(replacement);
        let reopened = File::open(&path).unwrap();
        assert_eq!(get(&reopened, "user.hiewbie.binary"), [0, 0xff, 0x41, 0]);
        assert!(get(&reopened, "user.hiewbie.empty").is_empty());
        assert_eq!(
            reopened.metadata().unwrap().permissions().mode() & 0o7777,
            0o751
        );
        assert_eq!(fs::read(&path).unwrap(), b"Original");
        assert!(!document.is_dirty());
    }

    #[test]
    fn a_metadata_only_change_after_staging_retains_original_and_recovery_bytes() {
        let (directory, path, document) = fixture(b"original");
        drop(document);
        let source = File::open(&path).unwrap();
        let name = "user.hiewbie.revision";
        fsetxattr(&source, name, b"opening", XattrFlags::empty()).unwrap();
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        let mut job = start_save(&document);
        job.step(&mut document).unwrap();
        assert!(job.is_staged());

        fsetxattr(&source, name, b"changed", XattrFlags::empty()).unwrap();
        assert!(job.commit(&document).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(get(&source, name), b"changed");
        let recovery = Recovery::open(&path).unwrap();
        let output = directory.path().join("recovered.bin");
        recovery.copy(&output).unwrap();
        assert_eq!(fs::read(output).unwrap(), b"Original");
        assert!(document.is_dirty());
    }

    #[cfg(target_os = "linux")]
    fn posix_acl() -> Vec<u8> {
        // Linux POSIX ACL xattr version two, with owner, named user,
        // owning group, mask, and other entries.
        let mut bytes = 2_u32.to_le_bytes().to_vec();
        for (tag, permission, id) in [
            (0x01_u16, 6_u16, u32::MAX),
            (0x02, 4, 65_534),
            (0x04, 0, u32::MAX),
            (0x10, 4, u32::MAX),
            (0x20, 0, u32::MAX),
        ] {
            bytes.extend(tag.to_le_bytes());
            bytes.extend(permission.to_le_bytes());
            bytes.extend(id.to_le_bytes());
        }
        bytes
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn replacement_preserves_a_linux_named_user_access_acl() {
        let (_directory, path, document) = fixture(b"original");
        drop(document);
        let source = File::open(&path).unwrap();
        let acl = posix_acl();
        fsetxattr(
            &source,
            "system.posix_acl_access",
            &acl,
            XattrFlags::empty(),
        )
        .unwrap();
        let mode = source.metadata().unwrap().permissions().mode();
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        save_document(&mut document).unwrap();
        let reopened = File::open(&path).unwrap();
        assert_eq!(get(&reopened, "system.posix_acl_access"), acl);
        assert_eq!(reopened.metadata().unwrap().permissions().mode(), mode);
        assert_eq!(fs::read(path).unwrap(), b"Original");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn replacement_removes_an_acl_inherited_only_by_the_staged_inode() {
        let (directory, path, mut document) = fixture(b"original");
        let parent = File::open(directory.path()).unwrap();
        fsetxattr(
            &parent,
            "system.posix_acl_default",
            &posix_acl(),
            XattrFlags::empty(),
        )
        .unwrap();
        let inherited = tempfile::NamedTempFile::new_in(directory.path()).unwrap();
        assert!(!get(inherited.as_file(), "system.posix_acl_access").is_empty());
        drop(inherited);
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        save_document(&mut document).unwrap();
        let replacement = File::open(&path).unwrap();
        assert_eq!(
            fgetxattr_query(&replacement, "system.posix_acl_access"),
            Err(rustix::io::Errno::NODATA),
        );
        assert_eq!(fs::read(path).unwrap(), b"Original");
    }

    #[cfg(target_os = "macos")]
    mod macos {
        use super::*;
        use std::{path::Path, process::Command};

        fn add_acl(path: &Path, entry: &str) {
            let result = Command::new("/bin/chmod")
                .args(["+a", entry])
                .arg(path)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "could not set test ACL: {result:?}"
            );
        }

        fn acl_lines(path: &Path) -> Vec<String> {
            let result = Command::new("/bin/ls")
                .arg("-lde")
                .arg(path)
                .env("LC_ALL", "C")
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "could not inspect test ACL: {result:?}"
            );
            String::from_utf8(result.stdout)
                .unwrap()
                .lines()
                .skip(1)
                .map(str::trim)
                .map(str::to_owned)
                .collect()
        }

        fn find_sibling(directory: &Path, prefix: &str) -> std::path::PathBuf {
            let paths: Vec<_> = fs::read_dir(directory)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| {
                    path.file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with(prefix)
                })
                .collect();
            assert_eq!(paths.len(), 1);
            paths.into_iter().next().unwrap()
        }

        #[test]
        fn replacement_preserves_the_ordered_macos_extended_acl() {
            let (_directory, path, document) = fixture(b"original");
            drop(document);
            add_acl(&path, "everyone deny execute");
            add_acl(&path, "everyone allow read");
            let expected = acl_lines(&path);
            assert_eq!(expected.len(), 2);
            assert!(expected.iter().any(|line| line.contains("deny execute")));
            assert!(expected.iter().any(|line| line.contains("allow read")));

            let mut document = Document::new(FileSource::open(&path).unwrap());
            document.overwrite(FileOffset::new(0), b"O").unwrap();
            let replacement = save_document(&mut document).unwrap();
            document.rebase(replacement);
            assert_eq!(fs::read(&path).unwrap(), b"Original");
            assert_eq!(acl_lines(&path), expected);
            let mut saved = [0; 8];
            assert_eq!(document.read_at(FileOffset::new(0), &mut saved).unwrap(), 8);
            assert_eq!(&saved, b"Original");
        }

        #[test]
        fn save_staging_clears_an_inherited_macos_acl_before_writing() {
            let (directory, path, mut document) = fixture(b"original");
            add_acl(directory.path(), "everyone allow read,file_inherit");
            let control = tempfile::NamedTempFile::new_in(directory.path()).unwrap();
            assert!(!acl_lines(control.path()).is_empty());
            drop(control);
            assert!(acl_lines(&path).is_empty());

            document.overwrite(FileOffset::new(0), b"O").unwrap();
            let mut job = start_save(&document);
            let staged = find_sibling(directory.path(), ".hiewbie-save-");
            assert_eq!(fs::metadata(&staged).unwrap().len(), 0);
            assert!(acl_lines(&staged).is_empty());
            job.step(&mut document).unwrap();
            assert_eq!(fs::read(&staged).unwrap(), b"Original");
            assert!(acl_lines(&staged).is_empty());
            let SaveCommit::Replacement(saved) = job.commit(&document).unwrap() else {
                panic!("ordinary save must replace the source");
            };
            document.rebase(saved);
            assert_eq!(fs::read(&path).unwrap(), b"Original");
            assert!(acl_lines(&path).is_empty());

            document.overwrite(FileOffset::new(0), b"A").unwrap();
            let output = directory.path().join("copy.bin");
            let mut copy = SaveJob::begin_copy(&document, &output, false).unwrap();
            let staged = find_sibling(directory.path(), ".hiewbie-save-");
            assert_eq!(fs::metadata(&staged).unwrap().len(), 0);
            assert!(acl_lines(&staged).is_empty());
            copy.step(&mut document).unwrap();
            assert!(matches!(
                copy.commit(&document).unwrap(),
                SaveCommit::Copy(_)
            ));
            assert_eq!(fs::read(&output).unwrap(), b"Ariginal");
            assert!(acl_lines(&output).is_empty());
        }

        #[test]
        fn a_late_macos_acl_change_preserves_original_and_private_recovery_record() {
            let (directory, path, document) = fixture(b"original");
            drop(document);
            add_acl(directory.path(), "everyone allow read,file_inherit");
            add_acl(&path, "everyone deny execute");
            let mut document = Document::new(FileSource::open(&path).unwrap());
            document.overwrite(FileOffset::new(0), b"O").unwrap();
            let mut job = start_save(&document);
            job.step(&mut document).unwrap();

            add_acl(&path, "everyone allow read");
            let changed = acl_lines(&path);
            assert_eq!(changed.len(), 2);
            let error = job.commit(&document).err().unwrap();
            assert!(error.to_string().contains("source ACL changed"));
            assert_eq!(fs::read(&path).unwrap(), b"original");
            assert_eq!(acl_lines(&path), changed);
            assert!(document.is_dirty());

            let journal = find_sibling(directory.path(), ".hiewbie-recovery-");
            assert!(acl_lines(&journal).is_empty());
            let copy = directory.path().join("recovered.bin");
            let recovery = Recovery::open(&path).unwrap();
            assert_eq!(recovery.copy(&copy).unwrap(), RecoveryState::SourceChanged);
            assert_eq!(fs::read(&copy).unwrap(), b"Original");
            assert!(acl_lines(&copy).is_empty());
            recovery.clear().unwrap();
        }
    }
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::io::{Read, Seek, SeekFrom, Write};
    use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown, symlink};

    #[test]
    fn recovery_copy_uses_the_verified_original_when_parent_path_is_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("input");
        fs::create_dir(&input).unwrap();
        let original = input.join("source.bin");
        fs::write(&original, b"original").unwrap();
        let mut document = Document::new(FileSource::open(&original).unwrap());
        document.insert_fill(FileOffset::new(2), 2, b'!').unwrap();
        document.overwrite(FileOffset::new(7), b"N").unwrap();

        let retained = directory.path().join("retained");
        fs::rename(&input, &retained).unwrap();
        fs::create_dir(&input).unwrap();
        fs::write(&original, b"replaced").unwrap();
        assert!(document.read_at(FileOffset::new(0), &mut [0; 8]).is_err());
        assert!(save_document(&mut document).is_err());

        let output = directory.path().join("recovered.bin");
        let job = stage_copy(&mut document, &output);
        assert!(matches!(
            job.commit(&document).unwrap(),
            SaveCommit::Copy(_)
        ));
        assert_eq!(fs::read(&output).unwrap(), b"or!!igiNal");
        assert_eq!(fs::read(&original).unwrap(), b"replaced");
        assert_eq!(fs::read(retained.join("source.bin")).unwrap(), b"original");
        assert!(document.is_dirty());

        let recovered = FileSource::open(&output).unwrap();
        let mut recovered = Document::new(recovered);
        let mut bytes = [0; 10];
        assert_eq!(
            recovered.read_at(FileOffset::new(0), &mut bytes).unwrap(),
            10
        );
        assert_eq!(&bytes, b"or!!igiNal");
        assert!(!recovered.is_dirty());
    }

    #[test]
    fn executable_mode_is_preserved() {
        let (_directory, path, document) = fixture(b"original");
        drop(document);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o751)).unwrap();
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        save_document(&mut document).unwrap();
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o7777,
            0o751
        );
    }

    #[test]
    fn replacement_keeps_a_group_that_differs_from_the_default_for_new_files() {
        let (directory, path, original) = fixture(b"original");
        drop(original);
        let source = fs::File::open(&path).unwrap();
        let initial = source.metadata().unwrap();
        let groups = std::process::Command::new("id").arg("-G").output().unwrap();
        assert!(groups.status.success());
        let groups = String::from_utf8(groups.stdout).unwrap();
        let group = groups
            .split_whitespace()
            .map(|group| group.parse::<u32>().unwrap())
            .find(|&group| group != initial.gid());
        let Some(group) = group else {
            eprintln!("SKIP: reproducing a permitted alternate group requires two groups");
            return;
        };
        fchown(&source, None, Some(group)).unwrap();
        source
            .set_permissions(fs::Permissions::from_mode(0o750))
            .unwrap();

        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        let mut save = start_save(&document);
        let staging = fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap())
            .find(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".hiewbie-save-")
            })
            .unwrap()
            .metadata()
            .unwrap();
        assert_eq!(staging.len(), 0);
        assert_eq!(staging.mode() & 0o077, 0);
        assert_eq!(staging.gid(), group);
        while !save.is_staged() {
            save.step(&mut document).unwrap();
        }
        assert!(matches!(
            save.commit(&document).unwrap(),
            SaveCommit::Replacement(_)
        ));

        let saved = fs::metadata(&path).unwrap();
        assert_eq!((saved.uid(), saved.gid()), (initial.uid(), group));
        assert_eq!(saved.permissions().mode() & 0o7777, 0o750);
        assert_eq!(fs::read(path).unwrap(), b"Original");
    }

    #[test]
    fn a_symlink_save_is_refused_and_a_hard_link_save_changes_all_names() {
        let (directory, path, document) = fixture(b"original");
        drop(document);
        let symbolic = directory.path().join("symbolic");
        symlink(&path, &symbolic).unwrap();
        let mut linked = Document::new(FileSource::open(&symbolic).unwrap());
        linked.overwrite(FileOffset::new(0), b"O").unwrap();
        assert!(save_document(&mut linked).is_err());
        assert!(
            fs::symlink_metadata(&symbolic)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        let hard = directory.path().join("hard");
        fs::hard_link(&path, &hard).unwrap();
        let mut linked = Document::new(FileSource::open(&hard).unwrap());
        linked.overwrite(FileOffset::new(0), b"O").unwrap();
        let saved = save_document(&mut linked);
        // A stacked file system, as in a container, does not take the write.
        let expected = if saved.is_ok() {
            b"Original"
        } else {
            b"original"
        };
        for name in [path, symbolic, hard] {
            assert_eq!(fs::read(name).unwrap(), expected);
        }
    }

    #[test]
    fn sparse_save_preserves_zero_ranges_including_the_tail() {
        const MIB: u64 = 1024 * 1024;
        const SIZE: u64 = 16 * MIB;
        let (directory, path, document) = fixture(b"head");
        drop(document);
        let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_len(SIZE).unwrap();
        drop(file);
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document
            .overwrite(FileOffset::new(MIB + 3), b"edit")
            .unwrap();
        let sparse = allocated_bytes(&path) < SIZE;
        save_document(&mut document).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().len(), SIZE);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        let mut expected = vec![0; (SIZE) as usize];
        expected[..4].copy_from_slice(b"head");
        expected[MIB as usize + 3..MIB as usize + 7].copy_from_slice(b"edit");
        assert_eq!(fs::read(&path).unwrap(), expected);
        if sparse {
            // Filesystems may allocate more than the two written chunks.
            // A dense write still fails this bound by a wide margin.
            let allocated = allocated_bytes(&path);
            assert!(
                allocated <= SIZE / 4,
                "allocated {allocated} of {SIZE} bytes"
            );
        }
    }

    #[test]
    #[ignore = "requires a sparse filesystem and streams more than 4 GiB"]
    fn sparse_save_streams_a_sixteen_mib_insert_above_four_gib() {
        const MIB: u64 = 1024 * 1024;
        const INSERT: u64 = (1 << 32) + 17;
        const RUN: u64 = 16 * MIB;
        const SOURCE_LEN: u64 = INSERT + RUN + MIB;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("sparse.bin");
        {
            let mut file = fs::File::create(&path).unwrap();
            file.write_all(b"head").unwrap();
            file.seek(SeekFrom::Start(INSERT)).unwrap();
            file.write_all(b"tail").unwrap();
            // Settle data extents before creating the trailing sparse region.
            file.sync_all().unwrap();
            file.set_len(SOURCE_LEN).unwrap();
            file.sync_all().unwrap();
        }
        let original_allocation = allocated_bytes(&path);
        assert!(
            original_allocation <= MIB,
            "fixture allocated {original_allocation} bytes"
        );
        let mut document = Document::new(FileSource::open(&path).unwrap());
        let apply = |document: &mut Document<FileSource>| {
            document
                .insert_fill(FileOffset::new(INSERT), RUN, 0x5a)
                .unwrap();
            document
                .overwrite(FileOffset::new(INSERT + RUN), b"TAIL")
                .unwrap();
            document
                .delete(FileOffset::new(INSERT + RUN + MIB), RUN)
                .unwrap();
        };
        let sample = |document: &mut Document<FileSource>, offset| {
            let mut edge = [0; 4];
            assert_eq!(
                document
                    .read_at(FileOffset::new(offset), &mut edge)
                    .unwrap(),
                4
            );
            edge
        };
        apply(&mut document);
        assert_eq!(document.len(), SOURCE_LEN);
        assert_eq!(sample(&mut document, INSERT), [0x5a; 4]);
        assert_eq!(sample(&mut document, INSERT + RUN), *b"TAIL");
        assert!(document.undo().unwrap());
        assert_eq!(document.len(), SOURCE_LEN + RUN);
        assert!(document.undo().unwrap());
        assert_eq!(sample(&mut document, INSERT + RUN), *b"tail");
        assert!(document.undo().unwrap());
        assert_eq!(sample(&mut document, INSERT), *b"tail");
        assert!(!document.undo().unwrap());
        for _ in 0..3 {
            assert!(document.redo().unwrap());
        }
        assert!(!document.redo().unwrap());
        assert_eq!(document.len(), SOURCE_LEN);
        assert_eq!(sample(&mut document, INSERT + RUN), *b"TAIL");
        document.discard();
        assert!(!document.is_dirty());
        assert!(!document.undo().unwrap());
        assert!(!document.redo().unwrap());
        assert_eq!(document.len(), SOURCE_LEN);
        assert_eq!(sample(&mut document, INSERT), *b"tail");
        assert_eq!(allocated_bytes(&path), original_allocation);

        apply(&mut document);
        let replacement = save_document(&mut document).unwrap();
        assert!(document.is_dirty());
        document.rebase(replacement);
        assert!(!document.is_dirty());
        assert_eq!(document.len(), SOURCE_LEN);
        let saved_allocation = allocated_bytes(&path);
        assert!(
            saved_allocation <= RUN + MIB,
            "save allocated {saved_allocation} bytes"
        );
        eprintln!(
            "sparse allocation: {original_allocation} source bytes, {saved_allocation} saved bytes"
        );

        let mut saved = fs::File::open(path).unwrap();
        let mut edge = [0; 4];
        saved.read_exact(&mut edge).unwrap();
        assert_eq!(&edge, b"head");
        saved.seek(SeekFrom::Start(INSERT - 4)).unwrap();
        saved.read_exact(&mut edge).unwrap();
        assert_eq!(edge, [0; 4]);
        let mut buffer = vec![0; MAX_READ_BYTES];
        for _ in 0..RUN / MAX_READ_BYTES as u64 {
            saved.read_exact(&mut buffer).unwrap();
            assert!(buffer.iter().all(|&byte| byte == 0x5a));
        }
        saved.read_exact(&mut edge).unwrap();
        assert_eq!(&edge, b"TAIL");
        saved.seek(SeekFrom::Start(document.len() - 4)).unwrap();
        saved.read_exact(&mut edge).unwrap();
        assert_eq!(edge, [0; 4]);
        assert_eq!(saved.read(&mut edge).unwrap(), 0);
    }

    fn allocated_bytes(path: &std::path::Path) -> u64 {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(path).unwrap().blocks() * 512
    }

    #[test]
    fn sparse_file_offsets_beyond_four_gib_are_read_without_a_full_file_buffer() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("large-sparse.bin");
        let offset = (1_u64 << 32) + 17;
        {
            let mut file = fs::File::create(&path).unwrap();
            file.set_len(offset + 3).unwrap();
            file.seek(SeekFrom::Start(offset)).unwrap();
            file.write_all(b"END").unwrap();
        }
        let mut document = Document::new(FileSource::open(&path).unwrap());
        let mut bytes = [0; 3];
        assert_eq!(
            document
                .read_at(FileOffset::new(offset), &mut bytes)
                .unwrap(),
            3
        );
        assert_eq!(&bytes, b"END");
        document
            .overwrite(FileOffset::new(offset + 1), b"X")
            .unwrap();
        document
            .read_at(FileOffset::new(offset), &mut bytes)
            .unwrap();
        assert_eq!(&bytes, b"EXD");
        document.discard();
        let mut file = fs::File::open(path).unwrap();
        file.seek(SeekFrom::Start(offset)).unwrap();
        file.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"END");
    }
}

#[test]
fn structural_save_streams_a_sixteen_mib_run_and_untouched_bytes() {
    use std::io::Read;

    const RUN: u64 = 16 * 1024 * 1024;
    let (_directory, path, mut document) = fixture(b"prefix--suffix");
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    document.delete(FileOffset::new(6), 2).unwrap();
    document.insert_fill(FileOffset::new(6), RUN, 0xa5).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"prefix--suffix");
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
    let replacement = save_document(&mut document).unwrap();
    assert_eq!(replacement.len(), RUN + 12);
    document.rebase(replacement);
    assert!(!document.is_dirty());
    let mut saved = fs::File::open(&path).unwrap();
    let mut end = [0; 6];
    saved.read_exact(&mut end).unwrap();
    assert_eq!(&end, b"prefix");
    let mut buffer = vec![0; MAX_READ_BYTES];
    for _ in 0..RUN / MAX_READ_BYTES as u64 {
        saved.read_exact(&mut buffer).unwrap();
        assert!(buffer.iter().all(|&byte| byte == 0xa5));
    }
    saved.read_exact(&mut end).unwrap();
    assert_eq!(&end, b"suffix");
    assert_eq!(saved.read(&mut end).unwrap(), 0);
}

#[test]
fn structural_save_conflict_retains_the_transaction_and_unedited_source() {
    let (_directory, path, mut document) = fixture(b"original");
    document.truncate(FileOffset::new(4)).unwrap();
    fs::write(&path, b"another writer").unwrap();
    assert!(save_document(&mut document).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"another writer");
    assert_eq!(document.len(), 4);
    assert!(document.undo().unwrap());
    assert_eq!(document.len(), 8);
    assert!(!document.is_dirty());
}

#[cfg(target_os = "freebsd")]
mod freebsd_metadata {
    use super::{
        Document, FileOffset, FileSource, SaveCommit, SaveJob, fs, save_document, stage_copy,
        start_save,
    };
    use hiewbie::file::SaveError;
    use hiewbie_freebsd_metadata::{AclSnapshot, xattr};
    use std::{
        ffi::OsStr,
        os::{
            fd::AsFd,
            unix::fs::{MetadataExt, PermissionsExt},
        },
        path::Path,
        process::Command,
    };

    const POSIX_FIXTURE: &str = "HIEWBIE_FREEBSD_POSIX_FIXTURE";
    const NFS4_FIXTURE: &str = "HIEWBIE_FREEBSD_NFS4_FIXTURE";

    fn fixture(variable: &str) -> Option<tempfile::TempDir> {
        let Some(root) = std::env::var_os(variable) else {
            eprintln!("SKIP: {variable} requires a UFS filesystem with the requested ACL brand");
            return None;
        };
        Some(tempfile::tempdir_in(root).unwrap())
    }

    fn acl_tool(command: &str, options: &[&str], path: &Path) -> Vec<u8> {
        let output = Command::new(command)
            .args(options)
            .arg(path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{command} {options:?}: {}",
            String::from_utf8_lossy(&output.stderr),
        );
        output.stdout
    }

    #[test]
    fn a_save_keeps_a_foreign_owner_and_group_or_refuses() {
        let Some(root) = std::env::var_os(POSIX_FIXTURE) else {
            eprintln!("SKIP: the fixture requires root to set up foreign ownership");
            return;
        };
        let directory = Path::new(&root).join("ownership");
        let probe = tempfile::NamedTempFile::new_in(&directory).unwrap();
        let stage_owner = probe.as_file().metadata().unwrap();
        drop(probe);
        assert_ne!(
            fs::metadata(directory.join("foreign-owner.bin"))
                .unwrap()
                .uid(),
            stage_owner.uid(),
        );
        assert_ne!(
            fs::metadata(directory.join("foreign-group.bin"))
                .unwrap()
                .gid(),
            stage_owner.gid(),
        );
        for (name, expected_reason) in [
            ("foreign-owner.bin", "would change the original owner"),
            ("foreign-group.bin", "cannot preserve the original group"),
        ] {
            let path = directory.join(name);
            let metadata = fs::metadata(&path).unwrap();
            let mut document = Document::new(FileSource::open(&path).unwrap());
            // Only a new file can get another length.
            document.delete(FileOffset::new(0), 1).unwrap();
            let error = match SaveJob::begin(&document, false) {
                Err(error) => error,
                Ok(_) => panic!("replacement unexpectedly accepted {name}"),
            };
            assert!(
                matches!(&error, SaveError::Unsupported(reason) if reason.contains(expected_reason)),
                "unexpected error for {name}: {error}",
            );
            assert_eq!(fs::read(&path).unwrap(), b"original");
            assert!(!fs::read_dir(&directory).unwrap().any(|entry| {
                entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".hiewbie-save-")
            }));
            assert!(document.is_dirty());

            let output = directory.join(format!("{name}.copy"));
            let save = stage_copy(&mut document, &output);
            assert!(matches!(
                save.commit(&document).unwrap(),
                SaveCommit::Copy(_)
            ));
            assert_eq!(fs::read(output).unwrap(), b"riginal");
            let unchanged = fs::metadata(&path).unwrap();
            assert_eq!(
                (unchanged.uid(), unchanged.gid()),
                (metadata.uid(), metadata.gid())
            );
            assert_eq!(fs::read(&path).unwrap(), b"original");
            assert!(document.is_dirty());

            // An edit of the same length goes into the file, which stays.
            assert!(document.undo().unwrap());
            document.overwrite(FileOffset::new(0), b"O").unwrap();
            let saved = save_document(&mut document).unwrap();
            document.rebase(saved);
            assert_eq!(fs::read(&path).unwrap(), b"Original");
            let saved = fs::metadata(&path).unwrap();
            assert_eq!(
                (saved.uid(), saved.gid(), saved.ino(), saved.mode()),
                (
                    metadata.uid(),
                    metadata.gid(),
                    metadata.ino(),
                    metadata.mode()
                )
            );
        }
    }

    #[test]
    fn replacement_preserves_binary_and_empty_user_xattrs() {
        let directory = match std::env::var_os(POSIX_FIXTURE) {
            Some(root) => tempfile::tempdir_in(root).unwrap(),
            None => tempfile::tempdir().unwrap(),
        };
        let path = directory.path().join("source.bin");
        fs::write(&path, b"original").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        let attrs: [(&str, &[u8]); 2] = [("hiewbie.binary", b"\xff\0meta"), ("empty", b"")];
        let original = fs::File::open(&path).unwrap();
        for (name, value) in attrs {
            let result = xattr::set(original.as_fd(), OsStr::new(name), value);
            if matches!(&result, Err(error) if error.kind() == std::io::ErrorKind::Unsupported)
                && std::env::var_os(POSIX_FIXTURE).is_none()
            {
                eprintln!("SKIP: the temporary filesystem does not support user xattrs");
                return;
            }
            result.unwrap();
        }

        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        save_document(&mut document).unwrap();

        assert_eq!(fs::read(&path).unwrap(), b"Original");
        let saved = fs::File::open(path).unwrap();
        assert_eq!(
            saved.metadata().unwrap().permissions().mode() & 0o777,
            0o640
        );
        for (name, expected) in attrs {
            let mut buffer = [0; 32];
            let length = xattr::get(saved.as_fd(), OsStr::new(name), &mut buffer).unwrap();
            assert_eq!(&buffer[..length], expected);
        }
    }

    #[test]
    #[ignore = "requires the privileged UFS fixture used by FreeBSD guest qualification"]
    fn replacement_refuses_unhandled_system_attributes_before_staging() {
        let directory = fixture(POSIX_FIXTURE).expect("missing privileged FreeBSD fixture");
        let path = directory.path().join("source.bin");
        fs::write(&path, b"original").unwrap();
        let attribute = "hiewbie.system-policy";
        acl_tool("setextattr", &["system", attribute, "opaque"], &path);
        let original_attribute = acl_tool("getextattr", &["system", attribute], &path);
        let original = fs::metadata(&path).unwrap();
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0), b"O").unwrap();

        let error = match SaveJob::begin(&document, false) {
            Err(error) => error,
            Ok(_) => panic!("replacement accepted an unhandled system attribute"),
        };
        let message = error.to_string();
        assert!(
            message.contains("cannot preserve FreeBSD system extended attribute"),
            "{message}"
        );
        assert!(message.contains(attribute), "{message}");
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);

        let output = directory.path().join("recovery.bin");
        let copy = stage_copy(&mut document, &output);
        assert!(matches!(
            copy.commit(&document).unwrap(),
            SaveCommit::Copy(_)
        ));
        assert_eq!(fs::read(output).unwrap(), b"Original");
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(fs::metadata(&path).unwrap().ino(), original.ino());
        assert_eq!(
            acl_tool("getextattr", &["system", attribute], &path),
            original_attribute
        );
        assert!(document.is_dirty());
        assert!(document.undo().unwrap());
        assert!(!document.is_dirty());
    }

    #[test]
    #[ignore = "requires a root-prepared file with a system attribute and an unprivileged user"]
    fn an_unprivileged_save_cannot_see_system_attributes() {
        // A privileged observer checks the hidden and visible attributes
        // before and after the ordinary user's save and separate copy.
        let path = std::env::var_os("HIEWBIE_FREEBSD_HIDDEN_ATTRIBUTE")
            .expect("missing hidden system attribute fixture");
        let source = Path::new(&path);
        let control = source.with_file_name("control.bin");
        let keep = source.with_file_name("keep.bin");
        for path in [source, &control, &keep] {
            let file = fs::File::open(path).unwrap();
            assert_eq!(xattr::system_names(file.as_fd(), 4096).unwrap(), None);
            let original = file.metadata().unwrap();
            drop(file);
            let mut document = Document::new(FileSource::open(path).unwrap());
            document.overwrite(FileOffset::new(0), b"O").unwrap();
            let entries = fs::read_dir(path.parent().unwrap()).unwrap().count();
            let revision = document.revision().unwrap();
            assert!(matches!(
                SaveJob::begin_with_metadata_check(&document, false, |_| false),
                Err(hiewbie::file::SaveError::MetadataApprovalRequired(
                    hiewbie::file::UnverifiedMetadata::FreeBsdSystemAttributes
                ))
            ));
            assert!(revision.matches(&document) && document.is_dirty());
            assert_eq!(fs::read(path).unwrap(), b"original");
            assert_eq!(fs::metadata(path).unwrap().ino(), original.ino());
            assert_eq!(
                fs::metadata(path).unwrap().modified().unwrap(),
                original.modified().unwrap()
            );
            assert_eq!(
                fs::read_dir(path.parent().unwrap()).unwrap().count(),
                entries
            );
            if path == keep {
                let output = path.with_file_name("separate.bin");
                let job = stage_copy(&mut document, &output);
                assert!(matches!(
                    job.commit(&document).unwrap(),
                    SaveCommit::Copy(_)
                ));
                assert_eq!(fs::read(output).unwrap(), b"Original");
                assert_eq!(fs::read(path).unwrap(), b"original");
                let after = fs::metadata(path).unwrap();
                assert_eq!(after.ino(), original.ino());
                assert_eq!(after.modified().unwrap(), original.modified().unwrap());
                assert!(document.is_dirty());
                assert!(document.undo().unwrap());
            } else {
                let hiewbie::file::SaveStart::Staging(mut job) =
                    SaveJob::begin_with_metadata_check(&document, false, |risk| {
                        risk == hiewbie::file::UnverifiedMetadata::FreeBsdSystemAttributes
                    })
                    .unwrap()
                else {
                    panic!("expected a pending edit")
                };
                while !job.is_staged() {
                    job.step(&mut document).unwrap();
                }
                let SaveCommit::Replacement(replacement) = job.commit(&document).unwrap() else {
                    panic!("expected a replacement")
                };
                document.rebase(replacement);
                assert_eq!(fs::read(path).unwrap(), b"Original");
                assert_ne!(fs::metadata(path).unwrap().ino(), original.ino());
            }
            assert!(!document.is_dirty());
        }
    }

    fn exercise_acl(directory: &Path, entry: &[&str], inherit: &[&str]) {
        let path = directory.join("source.bin");
        fs::write(&path, b"original").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        acl_tool("setfacl", entry, &path);
        let expected_acl = acl_tool("getfacl", &["-qn"], &path);
        let expected_mode = fs::metadata(&path).unwrap().permissions();
        let original = fs::File::open(&path).unwrap();
        assert!(AclSnapshot::read(original.as_fd()).unwrap() != AclSnapshot::default());

        acl_tool("setfacl", inherit, directory);
        let control = tempfile::NamedTempFile::new_in(directory).unwrap();
        assert!(
            AclSnapshot::read(control.as_file().as_fd()).unwrap() != AclSnapshot::default(),
            "the UFS fixture must actually inherit an ACL",
        );
        drop(control);

        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        let mut job = start_save(&document);
        let staged = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(".hiewbie-save-")
            })
            .unwrap();
        let temporary = fs::File::open(staged).unwrap();
        let metadata = temporary.metadata().unwrap();
        assert_eq!(metadata.len(), 0);
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        assert!(AclSnapshot::read(temporary.as_fd()).unwrap() == AclSnapshot::default());

        while !job.is_staged() {
            job.step(&mut document).unwrap();
        }
        assert!(matches!(
            job.commit(&document).unwrap(),
            SaveCommit::Replacement(_)
        ));
        assert_eq!(fs::read(&path).unwrap(), b"Original");
        assert_eq!(fs::metadata(&path).unwrap().permissions(), expected_mode);
        assert_eq!(acl_tool("getfacl", &["-qn"], &path), expected_acl);
    }

    #[test]
    fn replacement_preserves_freebsd_posix_acl_and_clears_staging_inheritance() {
        if let Some(directory) = fixture(POSIX_FIXTURE) {
            exercise_acl(
                directory.path(),
                &["-m", "u:1:r--"],
                &["-d", "-m", "u::rwx,u:2:r--,g::rwx,m::rwx,o::---"],
            );
        }
    }

    #[test]
    fn replacement_preserves_freebsd_nfsv4_acl_and_clears_staging_inheritance() {
        if let Some(directory) = fixture(NFS4_FIXTURE) {
            exercise_acl(
                directory.path(),
                &["-a", "0", "user:1:r::allow,user:2:w::deny"],
                &["-m", "user:2:r:f:allow"],
            );
        }
    }
}
