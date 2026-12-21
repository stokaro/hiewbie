//! The native store for pending edits kept on disk (ADR 0017).
//!
//! Each document gets one unnamed file in hiewbie's private state directory,
//! created only when the first segment is written. The file has no name on
//! Unix, and Windows deletes it when its handle closes, so a crash leaves
//! nothing behind on either. [`sweep_spill_directory`] removes what a power
//! loss can leave; the first store a process creates in a directory runs it.

use std::{
    collections::BTreeSet,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use hiewbie_core::{ByteSource, FileOffset, SPILL_SIGNATURE, SpillStore};

/// The store of one document. Clones are not possible: the file belongs to
/// exactly one document.
#[derive(Debug)]
pub struct SpillFile {
    directory: PathBuf,
    file: Option<File>,
    len: u64,
}

impl SpillFile {
    /// A store whose file will be created in `directory` on the first write.
    #[must_use]
    pub const fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            file: None,
            len: 0,
        }
    }

    fn open(&mut self) -> io::Result<&File> {
        if self.file.is_none() {
            let file = create(&self.directory)?;
            self.file = Some(file);
        }
        self.file
            .as_ref()
            .ok_or_else(|| io::Error::other("spill file unavailable"))
    }
}

impl SpillStore for SpillFile {
    fn len(&self) -> u64 {
        self.len
    }

    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        let at = self.len;
        let end = at
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "spill file too large"))?;
        write_all_at(self.open()?, bytes, at)?;
        self.len = end;
        Ok(())
    }

    fn read_exact_at(&self, offset: u64, out: &mut [u8]) -> io::Result<()> {
        let file = self
            .file
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "spill file not created"))?;
        if offset
            .checked_add(out.len() as u64)
            .is_none_or(|end| end > self.len)
        {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "read past the end of the spill file",
            ));
        }
        read_exact_at(file, out, offset)
    }

    fn truncate(&mut self, len: u64) -> io::Result<()> {
        if len == 0 {
            // Closing the unnamed file frees its blocks.
            self.file = None;
            self.len = 0;
            return Ok(());
        }
        // A failed append can leave a partial tail without advancing self.len.
        if len <= self.len
            && let Some(file) = &self.file
        {
            file.set_len(len)?;
            self.len = len;
        }
        Ok(())
    }
}

/// Directories this process has swept.
static SWEPT: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// Create the private directory if needed and an unnamed private file in it.
pub(super) fn create(directory: &Path) -> io::Result<File> {
    if let Some(parent) = directory.parent() {
        fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    let builder = {
        let mut builder = fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
    };
    #[cfg(not(unix))]
    let builder = fs::DirBuilder::new();
    match builder.create(directory) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let entry = fs::symlink_metadata(directory)?;
    if !entry.is_dir() || super::multi_search::is_link(&entry) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the spill directory is not a directory",
        ));
    }
    let file = tempfile::tempfile_in(directory)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // The new file belongs to this process's user; so must the directory.
        let metadata = file.metadata()?;
        if metadata.uid() != entry.uid() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the spill directory belongs to another user",
            ));
        }
        if entry.mode() & 0o077 != 0 {
            fs::set_permissions(directory, fs::Permissions::from_mode(0o700))?;
        }
        // A Linux O_TMPFILE takes its mode from the umask.
        if metadata.mode() & 0o077 != 0 {
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
    }
    super::save_metadata::clear_inherited_acl(&file)
        .map_err(|error| io::Error::other(error.to_string()))?;
    if SWEPT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(directory.to_path_buf())
    {
        sweep_spill_directory(directory);
    }
    Ok(file)
}

// tempfile_in uses .tmp and six random letters or digits on Windows. If
// that convention changes, leave unknown files alone. Check the contents
// through the same bounded, link-refusing reader as file set review.
fn is_leftover(entry: &fs::DirEntry) -> bool {
    let name = entry.file_name();
    let Some(suffix) = name.to_str().and_then(|name| name.strip_prefix(".tmp")) else {
        return false;
    };
    if suffix.len() != 6 || !suffix.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return false;
    }
    let Ok(mut source) = super::multi_search::open_candidate(&entry.path()) else {
        return false;
    };
    let mut prefix = [0; SPILL_SIGNATURE.len()];
    source.read_at(FileOffset::new(0), &mut prefix).ok() == Some(prefix.len())
        && prefix == SPILL_SIGNATURE
}

/// Remove files that an earlier session left in `directory`, for example
/// after a power loss. A file in use has no name on Unix, and on Windows it
/// is open without sharing, so it cannot be removed. Returns the count.
fn sweep_spill_directory(directory: &Path) -> usize {
    const MAX_ENTRIES: usize = 4096;
    let Ok(entries) = fs::read_dir(directory) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.take(MAX_ENTRIES).flatten() {
        if is_leftover(&entry) && fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(unix)]
fn write_all_at(file: &File, bytes: &[u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, bytes, at)
}

#[cfg(unix)]
fn read_exact_at(file: &File, out: &mut [u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, out, at)
}

#[cfg(windows)]
fn write_all_at(file: &File, mut bytes: &[u8], mut at: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !bytes.is_empty() {
        let written = file.seek_write(bytes, at)?;
        if written == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        bytes = &bytes[written..];
        at += written as u64;
    }
    Ok(())
}

#[cfg(windows)]
fn read_exact_at(file: &File, mut out: &mut [u8], mut at: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !out.is_empty() {
        let read = file.seek_read(out, at)?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        out = &mut out[read..];
        at += read as u64;
    }
    Ok(())
}

/// The source of the save and recovery tests with edits partly on disk.
#[cfg(test)]
pub(super) fn spill_source() -> Vec<u8> {
    (0..256 * 1024).map(|index| (index % 251) as u8).collect()
}

/// The overwrites of the save and recovery tests: 3,000 bytes every 4 KiB.
#[cfg(test)]
fn spill_plan() -> impl Iterator<Item = (usize, Vec<u8>)> {
    (0..spill_source().len())
        .step_by(4096)
        .enumerate()
        .map(|(index, start)| (start, vec![(index as u8) ^ 0x5A; 3000]))
}

/// The bytes after [`spill_edits`].
#[cfg(test)]
pub(super) fn spill_expected() -> Vec<u8> {
    let mut expected = spill_source();
    for (start, bytes) in spill_plan() {
        expected[start..start + bytes.len()].copy_from_slice(&bytes);
    }
    expected
}

/// Apply the test overwrites with a 64 KiB memory bound and a store in
/// `directory`, so that most of them end up on disk.
#[cfg(test)]
pub(super) fn spill_edits<S: hiewbie_core::ByteSource>(
    document: &mut hiewbie_core::Document<S>,
    directory: PathBuf,
) {
    let limits = hiewbie_core::SpillLimits {
        memory_entries: hiewbie_core::MAX_EDIT_BYTES,
        ..hiewbie_core::SpillLimits::default()
    };
    document
        .attach_spill(Box::new(SpillFile::new(directory)), limits)
        .unwrap();
    for (start, bytes) in spill_plan() {
        document
            .overwrite_bulk(hiewbie_core::FileOffset::new(start as u64), &bytes)
            .unwrap();
    }
    assert!(document.has_spilled_edits());
}

/// Exercise both halves of a copied disk segment and data kept in memory.
#[cfg(test)]
pub(super) fn shift_spilled_edits<S: ByteSource>(document: &mut hiewbie_core::Document<S>) {
    use hiewbie_core::{BlockPlacement, BlockTransfer, formats::FileRange};
    document.finish_bulk();
    document.insert(FileOffset::new(37), b"insert").unwrap();
    document.delete(FileOffset::new(4094), 9).unwrap();
    let block = FileRange {
        offset: FileOffset::new(33),
        len: 71_001,
    };
    document
        .transfer_block(
            block,
            FileOffset::new(94_000),
            BlockTransfer::Copy,
            BlockPlacement::Insert,
        )
        .unwrap();
    document
        .overwrite(FileOffset::new(94_004), b"CHANGE")
        .unwrap();
}

#[cfg(test)]
pub(super) fn shifted_expected() -> Vec<u8> {
    let mut expected = spill_expected();
    expected.splice(37..37, b"insert".iter().copied());
    expected.drain(4094..4103);
    let copy = expected[33..71_034].to_vec();
    expected.splice(94_000..94_000, copy);
    expected[94_004..94_010].copy_from_slice(b"CHANGE");
    expected
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{
        FileSource, recovery_pending, save_document,
        save_faults::{Fault, with_fault},
    };
    use hiewbie_core::{
        ByteSource, Command, Document, Editor, FileOffset, MAX_READ_BYTES, ViewMode,
    };

    #[test]
    fn adjacent_hem_writes_cross_one_mib_in_one_review_and_save() {
        use hiewbie_hem::{
            abi::status,
            wire::{CHUNK, Reply, Request},
        };
        use hiewbie_hem_editor::{Gateway, Served};
        for direct in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("source.bin");
            let source = vec![0x5a; hiewbie_core::MAX_PENDING_BYTES + 157];
            fs::write(&path, &source).unwrap();
            let mut document = Document::new(FileSource::open(&path).unwrap());
            document
                .attach_spill(
                    Box::new(SpillFile::new(directory.path().join("spill"))),
                    hiewbie_core::SpillLimits::default(),
                )
                .unwrap();
            let mut editor = Editor::new(document, false);
            editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
            let mut gateway = Gateway::new(&mut editor, "source.bin");
            let mut expected = source.clone();
            let end = source.len() - 13;
            expected[7..end].fill(0xc3);
            expected[CHUNK - 2..CHUNK + 3].fill(0xf1);
            if direct {
                gateway
                    .stage_document_output(&editor, expected.clone())
                    .unwrap();
            } else {
                let mut serve = |request| {
                    assert!(matches!(
                        gateway.serve(&mut editor, request),
                        Served::Reply(Reply::Status(status::OK))
                    ))
                };
                serve(Request::OpenForWrite);
                for (i, chunk) in expected[7..end].chunks(CHUNK).enumerate() {
                    serve(Request::Write {
                        offset: (7 + i * CHUNK) as u64,
                        bytes: vec![0xc3; chunk.len()],
                    });
                }
                serve(Request::Write {
                    offset: (CHUNK - 2) as u64,
                    bytes: vec![0xf1; 5],
                });
            }
            let proposal = gateway.proposal(&mut editor).unwrap().unwrap();
            assert!(!editor.document().is_dirty());
            assert_eq!(read_all(editor.document_mut()), source);
            assert_eq!(proposal.changed_bytes(), (end - 7) as u64);
            editor.apply_extension_edit(&proposal).unwrap();
            assert!(editor.document().has_spilled_edits());
            assert!(editor.document().pending_memory_entries() <= hiewbie_core::MAX_PENDING_BYTES);
            assert_eq!(read_all(editor.document_mut()), expected);
            editor.dispatch(Command::Undo).unwrap();
            assert!(!editor.document().is_dirty());
            assert_eq!(read_all(editor.document_mut()), source);
            editor.dispatch(Command::Redo).unwrap();
            assert_eq!(read_all(editor.document_mut()), expected);
            assert_eq!(fs::read(&path).unwrap(), source);
            let saved = save_document(editor.document_mut()).unwrap();
            editor.document_mut().rebase(saved);
            assert_eq!(fs::read(&path).unwrap(), expected);
            assert_eq!(fs::metadata(&path).unwrap().len(), source.len() as u64);
            assert_eq!(editor.document().spill_usage(), (0, 0));
        }
    }

    fn read_all<S: ByteSource>(document: &mut Document<S>) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut buffer = vec![0; MAX_READ_BYTES];
        while (bytes.len() as u64) < document.len() {
            let count = document
                .read_at(FileOffset::new(bytes.len() as u64), &mut buffer)
                .unwrap();
            bytes.extend_from_slice(&buffer[..count]);
        }
        bytes
    }

    /// A file with edits partly on disk; the store is under `state/spill`,
    /// away from the file.
    fn spilled_document() -> (tempfile::TempDir, PathBuf, PathBuf, Document<FileSource>) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("source.bin");
        fs::write(&path, spill_source()).unwrap();
        let spill = directory.path().join("state").join("spill");
        let mut document = Document::new(FileSource::open(&path).unwrap());
        spill_edits(&mut document, spill.clone());
        (directory, path, spill, document)
    }

    #[test]
    fn shifted_spilled_edits_survive_failed_save_undo_redo_and_reopen() {
        let (_directory, path, spill, mut document) = spilled_document();
        shift_spilled_edits(&mut document);
        let expected = shifted_expected();
        let size = document.spill_usage().1;
        with_fault(Fault::StageSync, || {
            save_document(&mut document).unwrap_err()
        });
        assert_eq!(fs::read(&path).unwrap(), spill_source());
        assert!(!recovery_pending(&path).unwrap());
        assert_eq!(read_all(&mut document), expected);
        for _ in 0..4 {
            assert!(document.undo().unwrap());
        }
        assert_eq!(read_all(&mut document), spill_expected());
        for _ in 0..4 {
            assert!(document.redo().unwrap());
        }
        assert_eq!(document.spill_usage().1, size);
        assert_eq!(read_all(&mut document), expected);
        let saved = save_document(&mut document).unwrap();
        document.rebase(saved);
        assert!(!document.is_dirty());
        assert_eq!(fs::read_dir(spill).unwrap().count(), 0);
        let mut reopened = Document::new(FileSource::open(&path).unwrap());
        assert_eq!(reopened.len(), expected.len() as u64);
        assert_eq!(read_all(&mut reopened), expected);
        assert_eq!(fs::read(&path).unwrap(), expected);
    }

    #[test]
    fn spilled_edits_reach_the_file_only_at_the_save() {
        let (directory, path, spill, mut document) = spilled_document();
        assert_eq!(fs::read(&path).unwrap(), spill_source());
        // Only the file and the state directory: nothing beside the file.
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
        assert_eq!(read_all(&mut document), spill_expected());

        let saved = save_document(&mut document).unwrap();
        document.rebase(saved);
        assert_eq!(fs::read(&path).unwrap(), spill_expected());
        assert!(!document.is_dirty());
        assert!(!document.has_spilled_edits());
        assert_eq!(document.spill_usage(), (0, 0));
        assert_eq!(fs::read_dir(&spill).unwrap().count(), 0);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    }

    #[test]
    fn a_failed_save_keeps_the_spilled_edits_and_the_retry_is_exact() {
        for point in [
            Fault::StageCreate,
            Fault::CheckpointSealed,
            Fault::PartialWrite,
            Fault::StageSync,
            Fault::RecordSync,
        ] {
            let (_directory, path, _spill, mut document) = spilled_document();
            let usage = document.spill_usage();
            let error = with_fault(point, || save_document(&mut document).unwrap_err());
            assert!(
                error.to_string().contains(&format!("injected {point:?}")),
                "{error}"
            );
            assert_eq!(fs::read(&path).unwrap(), spill_source(), "{point:?}");
            assert!(!recovery_pending(&path).unwrap());
            assert!(document.is_dirty());
            assert_eq!(document.spill_usage(), usage);
            assert_eq!(read_all(&mut document), spill_expected(), "{point:?}");

            let saved = save_document(&mut document).unwrap();
            document.rebase(saved);
            assert_eq!(fs::read(&path).unwrap(), spill_expected(), "{point:?}");
            assert!(!document.has_spilled_edits());
        }
    }

    #[test]
    fn discarding_spilled_edits_releases_the_store_and_keeps_the_file() {
        let (_directory, path, _spill, mut document) = spilled_document();
        document.discard();
        assert!(!document.is_dirty());
        assert_eq!(document.spill_usage(), (0, 0));
        assert_eq!(read_all(&mut document), spill_source());
        assert_eq!(fs::read(&path).unwrap(), spill_source());
    }

    fn spilled(directory: &Path) -> SpillFile {
        let mut store = SpillFile::new(directory.to_path_buf());
        store.append(b"first").unwrap();
        store.append(b"second").unwrap();
        store
    }

    #[test]
    fn the_store_is_private_unnamed_and_created_on_the_first_write() {
        let state = tempfile::tempdir().unwrap();
        let directory = state.path().join("hiewbie").join("spill");
        let mut store = SpillFile::new(directory.clone());
        assert_eq!(store.len(), 0);
        assert!(!directory.exists(), "no directory before the first write");
        assert_eq!(
            store.read_exact_at(0, &mut [0]).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );

        store.append(b"first").unwrap();
        store.append(b"second").unwrap();
        assert_eq!(store.len(), 11);
        let mut bytes = [0; 6];
        store.read_exact_at(5, &mut bytes).unwrap();
        assert_eq!(&bytes, b"second");
        assert_eq!(
            store.read_exact_at(6, &mut bytes).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            let mode = fs::metadata(&directory).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
            let file = store.file.as_ref().unwrap().metadata().unwrap();
            assert_eq!(file.mode() & 0o777, 0o600);
            // The file has no name, so nothing in the directory shows it.
            assert_eq!(fs::read_dir(&directory).unwrap().count(), 0);
        }

        store.truncate(5).unwrap();
        assert_eq!(store.len(), 5);
        store.append(b"third").unwrap();
        store.read_exact_at(5, &mut bytes[..5]).unwrap();
        assert_eq!(&bytes[..5], b"third");
        store.truncate(0).unwrap();
        assert_eq!(store.len(), 0);
        assert!(store.file.is_none(), "an empty store holds no file");
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 0);

        // The next move to disk opens a new file.
        store.append(b"again").unwrap();
        store.read_exact_at(0, &mut bytes[..5]).unwrap();
        assert_eq!(&bytes[..5], b"again");
        assert_eq!(store.len(), 5);
    }

    #[cfg(unix)]
    #[test]
    fn an_open_directory_is_made_private_and_a_link_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let state = tempfile::tempdir().unwrap();
        let directory = state.path().join("spill");
        fs::create_dir(&directory).unwrap();
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
        let _store = spilled(&directory);
        let mode = fs::metadata(&directory).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);

        let elsewhere = state.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        let link = state.path().join("link");
        std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
        let mut store = SpillFile::new(link);
        assert_eq!(
            store.append(b"x").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
    }

    #[test]
    fn rollback_removes_a_partial_write_even_when_logical_length_did_not_advance() {
        let state = tempfile::tempdir().unwrap();
        let mut store = spilled(&state.path().join("spill"));
        let checkpoint = store.len();
        let file = store.file.as_ref().unwrap();
        write_all_at(file, b"unfinished", checkpoint).unwrap();
        assert!(file.metadata().unwrap().len() > checkpoint);
        store.truncate(checkpoint).unwrap();
        assert_eq!(
            store.file.as_ref().unwrap().metadata().unwrap().len(),
            checkpoint
        );
        let mut bytes = [0; 11];
        store.read_exact_at(0, &mut bytes).unwrap();
        assert_eq!(&bytes, b"firstsecond");
    }

    #[test]
    fn the_sweep_removes_left_files_only() {
        let state = tempfile::tempdir().unwrap();
        let directory = state.path().join("spill");
        fs::create_dir(&directory).unwrap();
        let orphan = directory.join(".tmpAbc123");
        fs::write(&orphan, b"HBSPILL1unfinished").unwrap();
        fs::write(directory.join("kept"), b"HBSPILL1").unwrap();
        fs::write(directory.join(".tmpDef456"), b"unrelated").unwrap();
        fs::create_dir(directory.join(".tmpGhi789")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(directory.join("kept"), directory.join(".tmpLnk000")).unwrap();
        let store = spilled(&directory);
        assert!(!orphan.exists());
        assert_eq!(fs::read(directory.join("kept")).unwrap(), b"HBSPILL1");
        assert_eq!(
            fs::read(directory.join(".tmpDef456")).unwrap(),
            b"unrelated"
        );
        assert!(directory.join(".tmpGhi789").is_dir());
        // On Unix the store has no name; on Windows it is open without
        // sharing, so the sweep cannot remove it.
        #[cfg(unix)]
        assert!(directory.join(".tmpLnk000").is_symlink());
        // The store in use survives a later sweep, as in another process.
        assert_eq!(sweep_spill_directory(&directory), 0);
        let mut bytes = [0; 5];
        store.read_exact_at(0, &mut bytes).unwrap();
        assert_eq!(&bytes, b"first");
    }
}
