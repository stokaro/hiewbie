//! What an interrupted fallback publication leaves in its private reservation.
//!
//! The fallback moves the source to `.hiewbie-reserve-*/original`, pins the
//! stage as `ready` beside it, and links the stage into the vacant path. A
//! stop before the link leaves the path empty and the original only in the
//! reservation. A stop after it leaves the reservation and the stage name,
//! which a completed save would have removed.
//!
//! A reservation belongs to a record only when one of its files has an
//! identity that the record names. Every file in it must then match the
//! record before recovery moves or removes anything; a mismatch refuses.

use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

use same_file::Handle;

use super::{FileId, Record, check_entry, sync_directory};
use crate::file::{Fingerprint, open_regular};

pub(in crate::file) const RESERVE_PREFIX: &str = ".hiewbie-reserve-";
pub(in crate::file) const RESERVE_RANDOM_BYTES: usize = 6;
/// The displaced source inside a reservation.
pub(in crate::file) const RESERVED_ORIGINAL: &str = "original";
/// A second link to the stage, made before the source is moved.
pub(in crate::file) const RESERVED_STAGE: &str = "ready";
/// Reservation directories inspected beside one source. Each interrupted
/// fallback save leaves at most one, so more than this is not their work.
const MAX_RESERVATIONS: usize = 256;

/// Where the original file of an interrupted fallback save is now.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OriginalPlace {
    /// Only in the reservation, and the source path is empty.
    /// [`super::Recovery::restore_original`] can move it back.
    Reserved,
    /// In the reservation while another entry holds the source path.
    ReservedPathInUse,
    /// Back at the source path; a second name for it remains in the
    /// reservation, as after an interrupted restore.
    Restored,
}

/// The original file that an interrupted fallback save set aside.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReservedOriginal {
    /// `.hiewbie-reserve-*/original` in the directory of the source.
    pub path: PathBuf,
    pub place: OriginalPlace,
}

/// An open regular file and the name it was opened by.
struct Named {
    path: PathBuf,
    file: File,
}

impl Named {
    /// Open `path` if it names a regular file. `None` covers a missing,
    /// unreadable or other kind of entry; the caller decides what that means.
    fn open(path: PathBuf) -> io::Result<Option<Self>> {
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => return Ok(None),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
                ) =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error),
        }
        let file = match open_regular(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Ok(None),
            Err(error) => return Err(error),
        };
        check_entry(&path, &file)?;
        Ok(Some(Self { path, file }))
    }

    fn id(&self) -> io::Result<FileId> {
        FileId::read(&self.file)
    }

    /// Remove this name only while it still names the checked file.
    fn remove(&self) -> io::Result<()> {
        check_entry(&self.path, &self.file)?;
        fs::remove_file(&self.path)
    }
}

/// A checked reservation that belongs to one record.
pub(super) struct Reservation {
    directory: PathBuf,
    original: Option<Named>,
    ready: Option<Named>,
    /// The original is also the file at the source path.
    original_at_source: bool,
}

fn refused(path: &Path, problem: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "{} {problem}. Inspect it before recovery continues",
            path.display()
        ),
    )
}

fn is_reservation_name(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .and_then(|name| name.strip_prefix(RESERVE_PREFIX))
        .is_some_and(|suffix| {
            suffix.len() == RESERVE_RANDOM_BYTES
                && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}

/// Find the reservation of `record` beside `source`. Reservations of other
/// saves are skipped. One that belongs to the record but holds anything else
/// than what the save put there is an error.
pub(super) fn find(source: &Path, record: &Record) -> io::Result<Option<Reservation>> {
    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("the source has no directory"))?;
    let mut inspected = 0_usize;
    let mut found: Option<Reservation> = None;
    for entry in fs::read_dir(parent)? {
        let entry = entry?;
        if !is_reservation_name(&entry.file_name()) {
            continue;
        }
        inspected += 1;
        if inspected > MAX_RESERVATIONS {
            return Err(io::Error::other(format!(
                "more than {MAX_RESERVATIONS} reservation directories are in {}",
                parent.display()
            )));
        }
        let directory = entry.path();
        if !fs::symlink_metadata(&directory)?.is_dir() {
            continue;
        }
        let Some(reservation) = Reservation::inspect(directory, record)? else {
            continue;
        };
        if let Some(previous) = found.replace(reservation) {
            return Err(refused(
                &previous.directory,
                "and another reservation both name the interrupted save",
            ));
        }
    }
    if let Some(reservation) = &mut found {
        reservation.check_original(source, record)?;
    }
    Ok(found)
}

impl Reservation {
    fn inspect(directory: PathBuf, record: &Record) -> io::Result<Option<Self>> {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            // Another account's reservation in a shared directory.
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Ok(None),
            Err(error) => return Err(error),
        };
        // Three names are enough to know that a reservation holds more than
        // the two files a save creates.
        let mut names = Vec::new();
        for entry in entries.take(3) {
            names.push(entry?.file_name());
        }
        let original = Named::open(directory.join(RESERVED_ORIGINAL))?;
        let ready = Named::open(directory.join(RESERVED_STAGE))?;
        let original_id = original.as_ref().map(Named::id).transpose()?;
        let ready_id = ready.as_ref().map(Named::id).transpose()?;
        if original_id != Some(record.source.id) && ready_id != Some(record.staged_id) {
            return Ok(None);
        }
        for name in &names {
            let (expected, opened) = if name == RESERVED_ORIGINAL {
                ("the original", original.is_some())
            } else if name == RESERVED_STAGE {
                ("the saved file", ready.is_some())
            } else {
                return Err(refused(
                    &directory.join(name),
                    "was not created by the interrupted save",
                ));
            };
            if !opened {
                return Err(refused(
                    &directory.join(name),
                    &format!("cannot be checked as {expected}"),
                ));
            }
        }
        if ready_id.is_some_and(|id| id != record.staged_id) {
            return Err(refused(
                &directory.join(RESERVED_STAGE),
                "is not the saved file",
            ));
        }
        if original_id.is_some_and(|id| id != record.source.id) {
            return Err(refused(
                &directory.join(RESERVED_ORIGINAL),
                "is not the original file",
            ));
        }
        Ok(Some(Self {
            directory,
            original,
            ready,
            original_at_source: false,
        }))
    }

    /// Check the reserved original against the recorded revision. Moving it
    /// changed its change time; any other difference means that it changed.
    fn check_original(&mut self, source: &Path, record: &Record) -> io::Result<()> {
        let Some(original) = &self.original else {
            return Ok(());
        };
        let at_source = match fs::symlink_metadata(source) {
            Ok(entry) if entry.is_file() => {
                Handle::from_file(open_regular(source)?)?
                    == Handle::from_file(original.file.try_clone()?)?
            }
            Ok(_) => false,
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(error),
        };
        let actual = Fingerprint::read(&original.file.metadata()?)?;
        if !record
            .source
            .fingerprint
            .matches_relinked(&actual, u64::from(at_source))
        {
            return Err(refused(
                &original.path,
                "changed after the interrupted save",
            ));
        }
        self.original_at_source = at_source;
        Ok(())
    }

    pub(super) fn original(&self, source: &Path) -> io::Result<Option<ReservedOriginal>> {
        let Some(original) = &self.original else {
            return Ok(None);
        };
        let place = if self.original_at_source {
            OriginalPlace::Restored
        } else if vacant(source)? {
            OriginalPlace::Reserved
        } else {
            OriginalPlace::ReservedPathInUse
        };
        Ok(Some(ReservedOriginal {
            path: original.path.clone(),
            place,
        }))
    }

    /// The original is only here, so nothing else holds its bytes.
    pub(super) const fn holds_only_original(&self) -> bool {
        self.original.is_some() && !self.original_at_source
    }

    /// Remove the stage link and, unless `keep_original`, the original's
    /// name and the directory. The caller syncs the parent directory.
    pub(super) fn remove(self, keep_original: bool) -> io::Result<()> {
        if let Some(ready) = &self.ready {
            ready.remove()?;
        }
        if keep_original && self.original.is_some() {
            return Ok(());
        }
        if let Some(original) = &self.original {
            original.remove()?;
        }
        let Self {
            directory,
            original,
            ready,
            ..
        } = self;
        // Windows removes a directory only after the handles to its former
        // entries are closed.
        drop((original, ready));
        fs::remove_dir(directory)
    }

    /// Move the original back to the empty source path, then remove the
    /// reservation. A link never replaces an entry, so a file created at the
    /// path in the meantime is kept and the original stays reserved.
    pub(super) fn restore(self, source: &Path) -> io::Result<()> {
        let Some(original) = &self.original else {
            return Err(no_reserved_original());
        };
        if !self.original_at_source {
            if !vacant(source)? {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!(
                        "{} exists, so the original stays in {}",
                        source.display(),
                        original.path.display()
                    ),
                ));
            }
            fs::hard_link(&original.path, source)
                .and_then(|()| sync_directory(source))
                .map_err(|error| {
                    io::Error::new(
                        error.kind(),
                        format!(
                            "cannot move the original back to {} ({error}). It stays in {}",
                            source.display(),
                            original.path.display()
                        ),
                    )
                })?;
        }
        // The private names are trusted not to change, but a link by name
        // is still checked before the reservation goes.
        check_entry(source, &original.file).map_err(|error| {
            refused(
                source,
                &format!("is not the reserved original after the link ({error})"),
            )
        })?;
        let directory = self.directory.clone();
        self.remove(false)
            .and_then(|()| sync_directory(source))
            .map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!(
                        "the original is back at {}, but {} could not be removed ({error})",
                        source.display(),
                        directory.display()
                    ),
                )
            })
    }
}

fn vacant(source: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(source) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}

pub(super) fn no_reserved_original() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        "the interrupted save left no reserved original",
    )
}
