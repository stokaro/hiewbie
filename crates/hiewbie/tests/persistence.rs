use std::{
    fs,
    time::{Duration, SystemTime},
};

use hiewbie::file::{FileSource, SaveJob, SaveStart, save_document};
use hiewbie_core::{ByteSource, Document, FileOffset, MAX_READ_BYTES};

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
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    assert!(document.undo().unwrap());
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

    #[test]
    fn existing_hardlinks_are_refused_without_detaching_an_alias() {
        let (directory, path, document) = fixture(b"original");
        drop(document);
        let alias = directory.path().join("hard-link");
        fs::hard_link(&path, &alias).unwrap();
        let mut document = Document::new(FileSource::open(&alias).unwrap());
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        assert!(matches!(
            save_document(&mut document),
            Err(SaveError::Unsupported(_))
        ));
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(fs::read(&alias).unwrap(), b"original");
        assert!(same_file::is_same_file(&path, &alias).unwrap());
        assert!(document.is_dirty());
    }

    #[test]
    fn a_hardlink_added_during_editing_prevents_replacement() {
        let (directory, path, mut document) = fixture(b"original");
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        let alias = directory.path().join("late-hard-link");
        fs::hard_link(&path, &alias).unwrap();
        assert!(save_document(&mut document).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(fs::read(&alias).unwrap(), b"original");
        assert!(same_file::is_same_file(&path, &alias).unwrap());
        assert!(document.is_dirty());
        assert!(document.undo().unwrap());
    }
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::io::{Read, Seek, SeekFrom, Write};
    use std::os::unix::fs::{PermissionsExt, symlink};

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
    fn symlink_and_hardlink_saves_leave_all_aliases_unchanged() {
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
        assert!(save_document(&mut linked).is_err());
        for name in [path, symbolic, hard] {
            assert_eq!(fs::read(name).unwrap(), b"original");
        }
    }

    #[test]
    fn sparse_save_preserves_zero_ranges_including_the_tail() {
        const MIB: u64 = 1024 * 1024;
        let (directory, path, document) = fixture(b"head");
        drop(document);
        let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_len(3 * MIB).unwrap();
        drop(file);
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document
            .overwrite(FileOffset::new(MIB + 3), b"edit")
            .unwrap();
        let sparse = allocated_bytes(&path) < 3 * MIB;
        save_document(&mut document).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().len(), 3 * MIB);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        let mut expected = vec![0; (3 * MIB) as usize];
        expected[..4].copy_from_slice(b"head");
        expected[MIB as usize + 3..MIB as usize + 7].copy_from_slice(b"edit");
        assert_eq!(fs::read(&path).unwrap(), expected);
        if sparse {
            assert!(allocated_bytes(&path) <= 256 * 1024);
        }
    }

    #[test]
    #[ignore = "requires a sparse filesystem and streams more than 4 GiB"]
    fn sparse_save_streams_a_sixteen_mib_insert_above_four_gib() {
        const MIB: u64 = 1024 * 1024;
        const INSERT: u64 = (1 << 32) + 17;
        const RUN: u64 = 16 * MIB;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("sparse.bin");
        {
            let mut file = fs::File::create(&path).unwrap();
            file.write_all(b"head").unwrap();
            file.seek(SeekFrom::Start(INSERT)).unwrap();
            file.write_all(b"tail").unwrap();
            file.set_len(INSERT + MIB).unwrap();
        }
        assert!(allocated_bytes(&path) <= MIB);
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document
            .insert_fill(FileOffset::new(INSERT), RUN, 0x5a)
            .unwrap();
        let replacement = save_document(&mut document).unwrap();
        assert!(document.is_dirty());
        document.rebase(replacement);
        assert!(!document.is_dirty());
        assert_eq!(document.len(), INSERT + RUN + MIB);
        assert!(allocated_bytes(&path) <= RUN + MIB);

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
        assert_eq!(&edge, b"tail");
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
