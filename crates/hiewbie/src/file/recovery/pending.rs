//! A private pre-save journal for regular-file sessions (ADR 0017).
//! The small locked manifest is the commit point. An interrupted append
//! cannot invalidate the checked prefix it names.

use super::{FileId, FileSource, RecordLock, Revision, check_entry, hex, invalid, sync_directory};
use crate::file::{Fingerprint, SpillFile};
use hiewbie_core::{Document, DocumentRevision, Editor, MAX_PENDING_DELTA_BYTES, SpillLimits};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, BufWriter, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) mod storage;
#[cfg(test)]
mod tests;
use storage::{BodyWriter, Image, check_file, open_private, private_file};

const MAX_IMAGE: u64 = 2 * 1024 * 1024 * 1024;
const MAX_MANIFEST: u64 = 8192;
/// A larger draft is offered without its changes.
const MAX_PREVIEW: u64 = 8 * 1024 * 1024;
const FORMAT: u32 = 1;
const FOREIGN: &str = "Pending journal belongs to another file revision";
const DAMAGED: &str = "Pending journal is damaged";
const CHANGED: &str = "Pending journal changed. Reopen to review it";

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    key: String,
    source: Revision,
    name: String,
    id: FileId,
    base: u64,
    committed: u64,
    target_len: u64,
    digest: [u8; 32],
}

struct Active {
    lock: RecordLock,
    appendable: bool,
    header: Manifest,
    body: File,
    stamp: Fingerprint,
    hash: Sha256,
}

/// One open file's pre-save journal. Dropping this handle leaves the last
/// committed version available. Clearing requires an explicit lifecycle event.
pub struct PendingJournal {
    directory: PathBuf,
    key: String,
    path: PathBuf,
    active: Option<Active>,
    recorded: Option<DocumentRevision>,
}

impl PendingJournal {
    /// No state files are created for a clean document.
    #[must_use]
    pub fn new(directory: PathBuf, source: &FileSource) -> Self {
        let key = hex(&Sha256::digest(
            source.path().as_os_str().as_encoded_bytes(),
        ));
        let path = directory.join(format!("{key}.pending"));
        Self {
            directory,
            key,
            path,
            active: None,
            recorded: None,
        }
    }

    /// Check the locked manifest, source revision and committed payload
    /// before offering an old transaction. Refusal leaves both files alone.
    pub fn inspect(&mut self, source: &FileSource) -> io::Result<Option<u64>> {
        match fs::symlink_metadata(&self.path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
            Ok(_) => {}
        }
        let _private = crate::file::spill::create(&self.directory)?;
        let file = open_private(&self.path)?;
        let lock = RecordLock::acquire(file).map_err(|error| {
            if error.kind() == io::ErrorKind::WouldBlock {
                io::Error::new(error.kind(), "Another editor owns the pending journal")
            } else {
                error
            }
        })?;
        let header = storage::read_manifest(&lock.0)?;
        self.verify_source(&header, source)?;
        let body_path = self.body_path(&header)?;
        let mut body = open_private(&body_path).map_err(|_| invalid(DAMAGED))?;
        let hash = storage::read_body(&mut body, &header, None)?;
        let stamp = Fingerprint::read(&body.metadata()?)?;
        check_entry(&self.path, &lock.0)?;
        check_entry(&body_path, &body)?;
        source.check_unchanged()?;
        let len = header.target_len;
        self.active = Some(Active {
            lock,
            appendable: false,
            header,
            body,
            stamp,
            hash,
        });
        Ok(Some(len))
    }

    fn body_path(&self, header: &Manifest) -> io::Result<PathBuf> {
        let prefix = format!(".pending-{}-", self.key);
        if !header.name.strip_prefix(&prefix).is_some_and(|suffix| {
            suffix.len() == 12 && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
        }) {
            return Err(invalid(DAMAGED));
        }
        Ok(self.directory.join(&header.name))
    }

    fn verify_source(&self, header: &Manifest, source: &FileSource) -> io::Result<()> {
        source.check_unchanged()?;
        if header.key != self.key
            || self.key
                != hex(&Sha256::digest(
                    source.path().as_os_str().as_encoded_bytes(),
                ))
            || !header.source.matches(source)?
        {
            return Err(invalid(FOREIGN));
        }
        Ok(())
    }

    fn check_current(&self) -> io::Result<()> {
        if let Some(active) = &self.active {
            check_file(&self.path, &active.lock.0)?;
            if storage::read_manifest(&active.lock.0)? != active.header {
                return Err(invalid(CHANGED));
            }
            let path = self.body_path(&active.header)?;
            check_file(&path, &active.body)?;
            if Fingerprint::read(&active.body.metadata()?)? != active.stamp {
                return Err(invalid(CHANGED));
            }
        }
        Ok(())
    }

    /// Start editing only after explicit acceptance and a second integrity
    /// check. Imported spans refer to an unnamed private snapshot, so changing
    /// or deleting a journal cannot alter the new transaction.
    pub fn restore(&mut self, editor: &mut Editor<FileSource>) -> io::Result<()> {
        self.load(editor)?;
        self.recorded = Some(editor.document().revision().map_err(io::Error::other)?);
        Ok(())
    }

    /// The offered edit on its own copy of the document, to show what it
    /// changed. `None` when it is too large for that.
    pub fn preview(&self, path: &Path) -> io::Result<Option<Editor<FileSource>>> {
        if self
            .active
            .as_ref()
            .is_none_or(|active| active.header.committed > MAX_PREVIEW)
        {
            return Ok(None);
        }
        let mut document = Document::new(FileSource::open(path)?);
        // The edit opens as moved bytes, which need a store of their own.
        document
            .attach_spill(
                Box::new(SpillFile::new(self.directory.clone())),
                SpillLimits::default(),
            )
            .map_err(io::Error::other)?;
        let mut editor = Editor::new(document, false);
        self.load(&mut editor)?;
        Ok(Some(editor))
    }

    /// The files of the offered draft, the manifest first.
    #[must_use]
    pub fn files(&self) -> Vec<PathBuf> {
        let body = self
            .active
            .as_ref()
            .and_then(|active| self.body_path(&active.header).ok());
        std::iter::once(self.path.clone()).chain(body).collect()
    }

    fn load(&self, editor: &mut Editor<FileSource>) -> io::Result<()> {
        self.check_current()?;
        let active = self.active.as_ref().ok_or_else(|| invalid(CHANGED))?;
        self.verify_source(&active.header, editor.document().source())?;
        let mut image = SpillFile::new(self.directory.clone());
        storage::read_body(
            &mut active.body.try_clone()?,
            &active.header,
            Some(&mut image),
        )?;
        self.check_current()?;
        editor.document().source().check_unchanged()?;
        editor
            .resume_pending(
                Arc::new(Image(image)),
                active.header.base,
                active.header.target_len,
            )
            .map_err(io::Error::other)
    }

    /// Whether [`Self::record`] has nothing to do for this document.
    #[must_use]
    pub fn is_current(&self, doc: &Document<FileSource>) -> bool {
        if doc.is_dirty() {
            self.recorded
                .as_ref()
                .is_some_and(|revision| revision.matches(doc))
        } else {
            self.active.is_none()
        }
    }

    /// Capture a completed logical change without opening the source for
    /// writing. A failed publication keeps the former manifest authoritative.
    pub fn record(&mut self, doc: &Document<FileSource>) -> io::Result<()> {
        if self.active.is_some() && self.recorded.is_none() {
            return Err(invalid(
                "Review pending edits before starting a new journal",
            ));
        }
        if !doc.is_dirty() {
            return self.clear();
        }
        if self
            .recorded
            .as_ref()
            .is_some_and(|revision| revision.matches(doc))
        {
            return Ok(());
        }
        let revision = doc.revision().map_err(io::Error::other)?;
        self.check_current()?;
        if let Some(active) = &self.active {
            self.verify_source(&active.header, doc.source())?;
        }
        if let (Some(active), Some(previous)) = (&self.active, &self.recorded)
            && active.appendable
            && let Some(delta) = doc.pending_delta(previous)
            && active.header.committed - active.header.base + delta.len() as u64
                <= MAX_PENDING_DELTA_BYTES as u64
            && active.header.committed + delta.len() as u64 <= MAX_IMAGE
            && active.body.metadata()?.len() == active.header.committed
        {
            self.append(doc.source(), &delta, revision)?;
        } else {
            self.replace(doc, revision)?;
        }
        Ok(())
    }

    fn replace(
        &mut self,
        doc: &Document<FileSource>,
        revision: DocumentRevision,
    ) -> io::Result<()> {
        let _private = crate::file::spill::create(&self.directory)?;
        let mut stage = private_file(&self.directory, &format!(".pending-{}-", self.key))?;
        let (base, hash) = {
            let mut writer = BodyWriter::new(stage.as_file_mut());
            let mut buffer = BufWriter::with_capacity(hiewbie_core::MAX_READ_BYTES, &mut writer);
            doc.write_pending(&mut buffer).map_err(io::Error::other)?;
            buffer.flush()?;
            drop(buffer);
            writer.finish()
        };
        stage.as_file().sync_all()?;
        let header = Manifest {
            version: FORMAT,
            key: self.key.clone(),
            source: Revision::capture(doc.source())?,
            name: stage
                .path()
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| invalid(DAMAGED))?
                .to_owned(),
            id: FileId::read(stage.as_file())?,
            base,
            committed: base,
            target_len: doc.len(),
            digest: hash.clone().finalize().into(),
        };
        self.verify_source(&header, doc.source())?;
        self.check_current()?;
        let path = self.body_path(&header)?;
        check_file(&path, stage.as_file())?;
        let (body, _) = stage.keep().map_err(|error| error.error)?;
        let stamp = Fingerprint::read(&body.metadata()?)?;
        let lock = match self.publish(&header) {
            Ok(lock) => lock,
            Err(error) => {
                if check_file(&path, &body).is_ok() {
                    let _ = fs::remove_file(path);
                }
                return Err(error);
            }
        };
        let old = self.active.replace(Active {
            lock,
            appendable: true,
            header,
            body,
            stamp,
            hash,
        });
        // The atomic rename succeeded. Even a later directory sync or
        // cleanup error must not cause another delta against the old base.
        self.recorded = Some(revision);
        sync_directory(&self.path)?;
        if let Some(previous) = old {
            let path = self.body_path(&previous.header)?;
            check_file(&path, &previous.body)?;
            fs::remove_file(path)?;
        }
        Ok(())
    }

    fn append(
        &mut self,
        source: &FileSource,
        delta: &[u8],
        revision: DocumentRevision,
    ) -> io::Result<()> {
        let active = self.active.as_mut().ok_or_else(|| invalid(CHANGED))?;
        let mut header = active.header.clone();
        let mut hash = active.hash.clone();
        active.body.seek(SeekFrom::Start(header.committed))?;
        let result = active
            .body
            .write_all(delta)
            .and_then(|()| active.body.sync_data());
        active.stamp = Fingerprint::read(&active.body.metadata()?)?;
        result?;
        hash.update(delta);
        header.committed += delta.len() as u64;
        header.digest = hash.clone().finalize().into();
        self.verify_source(&header, source)?;
        self.check_current()?;
        let lock = self.publish(&header)?;
        let active = self.active.as_mut().ok_or_else(|| invalid(CHANGED))?;
        active.lock = lock;
        active.header = header;
        active.hash = hash;
        self.recorded = Some(revision);
        sync_directory(&self.path)
    }

    fn publish(&self, header: &Manifest) -> io::Result<RecordLock> {
        let mut stage = private_file(&self.directory, ".pending-head-")?;
        let data = serde_json::to_vec(header).map_err(io::Error::other)?;
        if data.len() as u64 + 32 > MAX_MANIFEST {
            return Err(invalid("Pending journal header is too large"));
        }
        stage.write_all(&Sha256::digest(&data))?;
        stage.write_all(&data)?;
        #[cfg(windows)]
        let stage = crate::file::normalize_temporary_attributes(stage).map_err(io::Error::other)?;
        stage.as_file().sync_all()?;
        check_file(stage.path(), stage.as_file())?;
        let lock = RecordLock::acquire(stage.as_file().try_clone()?)?;
        #[cfg(test)]
        super::fail_at(super::Fault::PendingPublish)?;
        if self.active.is_some() {
            self.check_current()?;
            // Use the save checkpoint's replacement path. On Windows,
            // replacing the open, locked header through persist can fail
            // with access denied. Keep both locks through the rename.
            fs::rename(stage.path(), &self.path)?;
            let (_, mut old_name) = stage.into_parts();
            old_name.disable_cleanup(true);
        } else {
            stage
                .persist_noclobber(&self.path)
                .map_err(|error| error.error)?;
        }
        Ok(lock)
    }

    /// Delete an offered draft only while it still belongs to this visit.
    pub fn discard_offered(&mut self, source: &FileSource) -> io::Result<()> {
        let active = self.active.as_ref().ok_or_else(|| invalid(CHANGED))?;
        if self.recorded.is_some() {
            return Err(invalid(CHANGED));
        }
        self.verify_source(&active.header, source)?;
        self.clear()
    }

    /// Clear only the entries still held by this session. A save, a discard
    /// or a complete Undo is the terminal's decision to retire this draft.
    fn clear(&mut self) -> io::Result<()> {
        self.check_current()?;
        if let Some(active) = &self.active {
            let data = self.body_path(&active.header)?;
            fs::remove_file(&self.path)?;
            let old = self.active.take().ok_or_else(|| invalid(CHANGED))?;
            self.recorded = None;
            sync_directory(&self.path)?;
            check_file(&data, &old.body)?;
            fs::remove_file(data)?;
            sync_directory(&self.path)?;
        }
        Ok(())
    }
}
