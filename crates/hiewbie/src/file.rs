//! Bounded native reads and explicit, same-directory replacement saves.
//!
//! Byte writes use a replacement file. Pending edits remain in the portable
//! document until the caller adopts a successfully returned source.

#[cfg(test)]
mod save_faults;

pub mod annotations;
mod block_export;
mod block_import;
mod checked_rename;
pub mod masks;
mod member;
pub mod multi_search;
pub mod name_transfer;
mod patch_export;
pub mod patch_groups;
mod patch_import;
mod publication;
mod recovery;
pub mod replacement;
mod save;
mod save_metadata;
mod screen_export;
mod spill;
mod transform;

pub use block_export::{BlockExport, BlockPrinter, ExportFormat, ExportOffset, ExportProgress};
pub use block_import::{
    BlockImport, ImportBudget, ImportMode, PreparedBlockImport, PreviousBlockSource,
};
pub use member::{MemberBytes, MemberWriter};
pub use patch_export::PatchExport;
pub use patch_import::PatchImport;
pub use publication::{Publication, PublicationPhase};
pub use recovery::originals::OriginalsStore;
pub use recovery::pending::PendingJournal;
pub use recovery::{
    InPlaceReport, OriginalPlace, RangeState, Recovery, RecoveryState, ReservedOriginal,
    UnfinishedEdit, UnfinishedState, recovery_pending, set_record_aside, unfinished_files,
};
pub use save::{SaveCommit, SaveJob, SaveStart};
pub use screen_export::{MAX_SCREEN_BYTES, ScreenDestination, TextExportDestination};
pub use spill::SpillFile;

pub use transform::{
    append_to_file, read_transform_program, write_new_file, write_new_transform_file,
};

use std::{
    fmt,
    fs::{self, File, Metadata},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
#[cfg(not(unix))]
use std::{
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use hiewbie_archive::Modified;
use hiewbie_core::{
    ByteSource, Document, FileOffset, MAX_READ_BYTES,
    device::{DeviceCapabilities, DeviceRecovery},
};
use same_file::Handle;

pub use crate::device::DeviceOpenMode;
use crate::device::OpenDevice;

#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

/// Open a regular source without waiting for a writer if its path is replaced
/// by a FIFO between the metadata preflight and the open. Unix ignores
/// `O_NONBLOCK` for ordinary files; the opened handle remains authoritative.
pub(crate) fn open_regular(path: &Path) -> io::Result<File> {
    // Avoid opening known devices as well as FIFOs. The handle check below is
    // still required because the path can change after this preflight.
    Fingerprint::read(&fs::metadata(path)?)?;
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    options.custom_flags(libc::O_NONBLOCK);
    let file = options.open(path)?;
    Fingerprint::read(&file.metadata()?)?;
    Ok(file)
}

/// Whether another use of the file refuses a writer. A replacement could
/// rename a running program, but not remove it afterward.
#[cfg(windows)]
fn refuses_writers(path: &Path) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    File::options()
        .read(true)
        .write(true)
        .open(path)
        .is_err_and(|error| error.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
}

/// Metadata that must stay unchanged while a document is open.
/// Access time is deliberately excluded because reading can update it.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Fingerprint {
    len: u64,
    modified: i128,
    created: Option<i128>,
    read_only: bool,
    #[cfg(unix)]
    unix: (u64, u64, u64, u32, u32, u32, i64, i64),
}

impl Fingerprint {
    fn read(metadata: &Metadata) -> io::Result<Self> {
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "only regular files are supported in this version",
            ));
        }
        Ok(Self {
            len: metadata.len(),
            modified: epoch_nanos(metadata.modified()?),
            created: metadata.created().ok().map(epoch_nanos),
            read_only: metadata.permissions().readonly(),
            #[cfg(unix)]
            unix: (
                metadata.dev(),
                metadata.ino(),
                metadata.nlink(),
                metadata.mode(),
                metadata.uid(),
                metadata.gid(),
                metadata.ctime(),
                metadata.ctime_nsec(),
            ),
        })
    }

    /// Whether `actual` is this revision after its entry was moved and, with
    /// `extra_links`, linked again. A rename or link advances the change time
    /// and a link adds a name, so neither field can match. Every other field
    /// must, including the identity on Unix.
    fn matches_relinked(&self, actual: &Self, extra_links: u64) -> bool {
        let same = self.len == actual.len
            && self.modified == actual.modified
            && self.created == actual.created
            && self.read_only == actual.read_only;
        #[cfg(unix)]
        let same =
            same && (
                self.unix.0,
                self.unix.1,
                self.unix.3,
                self.unix.4,
                self.unix.5,
            ) == (
                actual.unix.0,
                actual.unix.1,
                actual.unix.3,
                actual.unix.4,
                actual.unix.5,
            ) && self.unix.2.checked_add(extra_links) == Some(actual.unix.2);
        #[cfg(not(unix))]
        let _ = extra_links;
        same
    }

    /// Read a revision recorded on device `recorded` as one on `current`.
    /// Only Unix fingerprints hold a device; see `recovery::Volume`.
    fn move_device(&mut self, recorded: u64, current: u64) {
        #[cfg(unix)]
        if self.unix.0 == recorded {
            self.unix.0 = current;
        }
        #[cfg(not(unix))]
        let _ = (recorded, current);
    }

    fn changed_field(&self, actual: &Self) -> Option<&'static str> {
        if self == actual {
            return None;
        }
        let basic = [
            (self.len != actual.len, "length"),
            (self.modified != actual.modified, "modification time"),
            (self.created != actual.created, "creation time"),
            (self.read_only != actual.read_only, "read-only attribute"),
        ];
        #[cfg(unix)]
        let unix = [
            (
                self.unix.0 != actual.unix.0 || self.unix.1 != actual.unix.1,
                "device or inode",
            ),
            (self.unix.2 != actual.unix.2, "link count"),
            (self.unix.3 != actual.unix.3, "mode"),
            (
                self.unix.4 != actual.unix.4 || self.unix.5 != actual.unix.5,
                "owner or group",
            ),
            (
                self.unix.6 != actual.unix.6 || self.unix.7 != actual.unix.7,
                "change time",
            ),
        ];
        #[cfg(not(unix))]
        let unix = [];
        basic
            .into_iter()
            .chain(unix)
            .find_map(|(changed, field)| changed.then_some(field))
            .or(Some("metadata"))
    }
}

fn epoch_nanos(time: SystemTime) -> i128 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_nanos() as i128,
        Err(error) => -(error.duration().as_nanos() as i128),
    }
}

/// A property of the open file that prevents replacement saves.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReplacementRestriction {
    SymbolicLink,
    /// The file has several names, and a new file would keep only one of them.
    HardLinked,
    ReadOnly,
    /// Windows does not let a running program be written or deleted. Another
    /// program can also refuse writers while it has the file open.
    InUse,
    /// hiewbie reads archives and never writes one.
    ArchiveMember,
}

impl ReplacementRestriction {
    fn refusal(self) -> &'static str {
        match self {
            Self::SymbolicLink => {
                "saving through a symbolic link is not supported; open its target directly"
            }
            Self::HardLinked => {
                "the file has several names, and this edit needs a new file; save a copy with Alt-S"
            }
            Self::ReadOnly => "the source file is read-only",
            Self::InUse => {
                "the file is in use; end the program and save again, or save a copy with Alt-S"
            }
            Self::ArchiveMember => {
                "a member of an archive cannot be replaced; save a copy with Alt-S"
            }
        }
    }
}

/// A selected native byte source with fixed baseline length and identity checks.
#[derive(Debug)]
pub struct FileSource {
    path: PathBuf,
    backing: Backing,
}

#[derive(Debug)]
enum Backing {
    Regular(RegularBacking),
    Device(OpenDevice),
    Member {
        bytes: MemberBytes,
        modified: Option<Modified>,
    },
}

/// How long a read relies on an earlier check of the path. Windows has to open
/// the file for it, which is far slower than reading a few bytes, and a screen
/// needs many reads.
#[cfg(not(unix))]
const NAME_CHECK_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Debug)]
struct RegularBacking {
    handle: Handle,
    fingerprint: Fingerprint,
    /// When the path last named the open file.
    #[cfg(not(unix))]
    named: Mutex<Option<Instant>>,
    restore_modified: Option<SystemTime>,
    #[cfg(windows)]
    change_time: Option<i64>,
    #[cfg(target_os = "freebsd")]
    ufs_watch: Option<hiewbie_freebsd_watch::UfsWatch>,
}

impl FileSource {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = std::path::absolute(path)?;
        let file = open_regular(&path)?;
        Self::from_file(path, file)
    }

    /// Open a native device only through the explicit device selection route.
    pub fn open_device(path: impl AsRef<Path>, mode: DeviceOpenMode) -> io::Result<Self> {
        let path = std::path::absolute(path)?;
        let device = OpenDevice::open(&path, mode)?;
        Ok(Self {
            path,
            backing: Backing::Device(device),
        })
    }

    /// The bytes of an archive member. `path` is the path of the archive and
    /// the path inside it, and names no file.
    pub fn member(path: PathBuf, bytes: MemberBytes, modified: Option<Modified>) -> Self {
        Self {
            path,
            backing: Backing::Member { bytes, modified },
        }
    }

    pub const fn is_member(&self) -> bool {
        matches!(self.backing, Backing::Member { .. })
    }

    /// Whether this is a file of the host, which can have files beside it.
    pub const fn is_regular(&self) -> bool {
        matches!(self.backing, Backing::Regular(_))
    }

    /// The time that the archive records for a member.
    pub const fn member_modified(&self) -> Option<Modified> {
        match self.backing {
            Backing::Member { modified, .. } => modified,
            Backing::Regular(_) | Backing::Device(_) => None,
        }
    }

    pub fn device_capabilities(&self) -> Option<DeviceCapabilities> {
        match &self.backing {
            Backing::Device(device) => Some(device.capabilities()),
            Backing::Regular(_) | Backing::Member { .. } => None,
        }
    }

    /// Save a fixed-size edit through the original device handle. The returned
    /// source is adopted only after readback and retains the same access grant.
    pub fn save_device(
        document: &Document<Self>,
        retry: bool,
        publication: &Publication,
    ) -> Result<SaveCommit, SaveError> {
        let source = document.source();
        let Backing::Device(device) = &source.backing else {
            return Err(SaveError::Unsupported("no selected native device"));
        };
        if document.has_structural_edits() {
            return Err(SaveError::Unsupported(
                "device saves require in-place overwrites",
            ));
        }
        device.commit(&document.patches()?, retry, publication)?;
        Ok(SaveCommit::Device(Self {
            path: source.path.clone(),
            backing: Backing::Device(device.clone()),
        }))
    }

    /// Whether both have the same file of the host open. The bytes of an
    /// archive member are a copy of their own.
    fn is_same_file(&self, other: &Self) -> io::Result<bool> {
        if self.is_member() || other.is_member() {
            return Ok(false);
        }
        Ok(self.regular()?.handle == other.regular()?.handle)
    }

    fn regular(&self) -> io::Result<&RegularBacking> {
        match &self.backing {
            Backing::Regular(regular) => Ok(regular),
            Backing::Device(_) | Backing::Member { .. } => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "this operation requires an ordinary file",
            )),
        }
    }

    fn regular_mut(&mut self) -> io::Result<&mut RegularBacking> {
        match &mut self.backing {
            Backing::Regular(regular) => Ok(regular),
            Backing::Device(_) | Backing::Member { .. } => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "this operation requires an ordinary file",
            )),
        }
    }

    fn from_file(path: PathBuf, file: File) -> io::Result<Self> {
        let handle = Handle::from_file(file)?;
        #[cfg(target_os = "freebsd")]
        let ufs_watch = hiewbie_freebsd_watch::UfsWatch::open(handle.as_file())
            .ok()
            .flatten();
        let metadata = handle.as_file().metadata()?;
        let fingerprint = Fingerprint::read(&metadata)?;
        #[cfg(windows)]
        let change_time = {
            use std::os::windows::io::AsHandle;
            hiewbie_windows_metadata::change_time(handle.as_file().as_handle())
                .ok()
                .filter(|&time| time != 0)
        };
        let source = Self {
            path,
            backing: Backing::Regular(RegularBacking {
                handle,
                fingerprint,
                #[cfg(not(unix))]
                named: Mutex::new(None),
                restore_modified: None,
                #[cfg(windows)]
                change_time,
                #[cfg(target_os = "freebsd")]
                ufs_watch,
            }),
        };
        source.check_unchanged()?;
        Ok(source)
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reopen the current file object with a fresh metadata snapshot. Require
    /// explicit reload when the path points to a different object.
    pub fn reread(&self) -> io::Result<Self> {
        let regular = self.regular()?;
        let source = Self::open(&self.path)?;
        if source.regular()?.handle != regular.handle {
            return Err(io::Error::other(
                "The path names a replacement file. Use Alt+F4 to reload.",
            ));
        }
        Ok(source)
    }

    /// Return checked metadata for the open file and its displayed directory entry.
    pub fn display_metadata(&self) -> io::Result<(Metadata, Metadata)> {
        self.check_unchanged()?;
        let file = self.regular()?.handle.as_file().metadata()?;
        #[cfg(unix)]
        let entry = fs::symlink_metadata(&self.path)?;
        #[cfg(windows)]
        let entry = file.clone();
        self.check_unchanged()?;
        Ok((file, entry))
    }

    /// Restore the opening modification time after an adopted replacement.
    /// A clean visit has no timestamp to restore. This operation closes the
    /// visit because changing mtime invalidates this source's fingerprint.
    pub fn restore_modified_on_close(&self) -> Result<(), SaveError> {
        let Backing::Regular(regular) = &self.backing else {
            return Ok(());
        };
        let Some(modified) = regular.restore_modified else {
            return Ok(());
        };
        if self.write_modified(modified)? != modified {
            return Err(SaveError::Unsupported(
                "the filesystem did not retain the requested modification time",
            ));
        }
        Ok(())
    }

    /// Give the file another modification time. The result reads the same bytes
    /// and takes the place of this source, which the new time makes stale. Its
    /// time is the one that the file system keeps, which can be coarser, and
    /// leaving the file after a later save restores it.
    pub fn set_modified(&self, modified: SystemTime) -> Result<(Self, SystemTime), SaveError> {
        let recorded = self.write_modified(modified)?;
        let refreshed = save_io(
            "reading the file after the change of its time",
            self.regular()
                .and_then(|regular| regular.handle.as_file().try_clone())
                .and_then(|file| Self::from_file(self.path.clone(), file)),
        )?;
        Ok((refreshed, recorded))
    }

    /// Change the modification time of the unchanged file, and read it back.
    fn write_modified(&self, modified: SystemTime) -> Result<SystemTime, SaveError> {
        let regular = self.regular()?;
        #[cfg(windows)]
        let writer = {
            use std::os::windows::io::AsHandle;

            if regular.change_time.is_none() {
                return Err(SaveError::Unsupported(
                    "the Windows filesystem did not report a source change time",
                ));
            }
            save_io(
                "opening the saved file for a timestamp update",
                hiewbie_windows_metadata::open_for_timestamp_update(
                    regular.handle.as_file().as_handle(),
                ),
            )?
        };
        #[cfg(not(windows))]
        let writer = regular.handle.as_file();

        self.check_write_policy()?;
        save_io(
            "changing the modification time",
            writer.set_modified(modified),
        )?;
        #[cfg(windows)]
        drop(writer);
        save_io(
            "reading the changed modification time",
            regular
                .handle
                .as_file()
                .metadata()
                .and_then(|metadata| metadata.modified()),
        )
    }

    /// Check both the open handle and the file currently named by the path.
    /// Nothing changes the private copy of an archive member.
    pub fn check_unchanged(&self) -> io::Result<()> {
        if self.is_member() {
            return Ok(());
        }
        let regular = self.regular()?;
        let current = Handle::from_file(open_regular(&self.path)?)?;
        let change = if current != regular.handle {
            Some("path identity")
        } else {
            let opened = Fingerprint::read(&regular.handle.as_file().metadata()?)?;
            let named = Fingerprint::read(&current.as_file().metadata()?)?;
            regular.observed_change(&opened, &named)?
        };
        if let Some(field) = change {
            return Err(io::Error::other(format!(
                "the source file changed or was replaced ({field}); reopen it before editing or saving"
            )));
        }
        #[cfg(not(unix))]
        {
            *regular.named() = Some(Instant::now());
        }
        Ok(())
    }

    /// Check the open file, which is where a read takes its bytes from.
    fn check_opened(&self) -> io::Result<()> {
        let regular = self.regular()?;
        let opened = Fingerprint::read(&regular.handle.as_file().metadata()?)?;
        match regular.observed_change(&opened, &opened)? {
            Some(_) => self.check_unchanged(),
            None => Ok(()),
        }
    }

    /// Check before a read. The path can name another file while the open one
    /// stays as it was. The metadata has the identity of the file, so this does
    /// not open it.
    #[cfg(unix)]
    fn check_before_read(&self) -> io::Result<()> {
        let regular = self.regular()?;
        let opened = Fingerprint::read(&regular.handle.as_file().metadata()?)?;
        let named = fs::metadata(&self.path).and_then(|metadata| Fingerprint::read(&metadata));
        match named {
            Ok(named) if regular.observed_change(&opened, &named)?.is_none() => Ok(()),
            // The full check names the reason.
            _ => self.check_unchanged(),
        }
    }

    /// Check before a read. The path can name another file while the open one
    /// stays as it was, so look at it from time to time too.
    #[cfg(not(unix))]
    fn check_before_read(&self) -> io::Result<()> {
        let recent = self
            .regular()?
            .named()
            .is_some_and(|checked| checked.elapsed() < NAME_CHECK_INTERVAL);
        if recent {
            self.check_opened()
        } else {
            self.check_unchanged()
        }
    }

    /// Report the reason why no edit of this file can be saved.
    pub fn replacement_restriction(&self) -> Result<Option<ReplacementRestriction>, SaveError> {
        if self.is_member() {
            return Ok(Some(ReplacementRestriction::ArchiveMember));
        }
        let (metadata, restriction) = self.inspect_save_target()?;
        Ok(restriction.filter(|restriction| {
            *restriction != ReplacementRestriction::HardLinked
                || !recovery::in_place::accepts(self, &metadata)
        }))
    }

    /// The number of names of the file.
    pub fn link_count(&self) -> io::Result<u64> {
        let file = self.regular()?.handle.as_file();
        #[cfg(unix)]
        return Ok(file.metadata()?.nlink());
        #[cfg(windows)]
        return Ok(winapi_util::file::information(file)?.number_of_links());
        #[cfg(not(any(unix, windows)))]
        {
            let _ = file;
            Ok(1)
        }
    }

    fn inspect_save_target(&self) -> Result<(Metadata, Option<ReplacementRestriction>), SaveError> {
        let regular = self.regular()?;
        save_io(
            "checking source identity and metadata",
            self.check_unchanged(),
        )?;
        let metadata = save_io(
            "reading source permissions",
            regular.handle.as_file().metadata(),
        )?;
        let entry = save_io(
            "checking the source directory entry",
            fs::symlink_metadata(&self.path),
        )?;
        if entry.file_type().is_symlink() {
            return Ok((metadata, Some(ReplacementRestriction::SymbolicLink)));
        }
        if metadata.permissions().readonly() {
            return Ok((metadata, Some(ReplacementRestriction::ReadOnly)));
        }
        #[cfg(windows)]
        if refuses_writers(&self.path) {
            return Ok((metadata, Some(ReplacementRestriction::InUse)));
        }
        if save_io("checking the source hard-link count", self.link_count())? != 1 {
            return Ok((metadata, Some(ReplacementRestriction::HardLinked)));
        }
        Ok((metadata, None))
    }

    /// Whether a new file may take the place of this one.
    fn check_save_policy(&self) -> Result<Metadata, SaveError> {
        self.check_policy(false)
    }

    /// Whether this file may be changed. Then it keeps all its names.
    fn check_write_policy(&self) -> Result<Metadata, SaveError> {
        self.check_policy(true)
    }

    fn check_policy(&self, in_place: bool) -> Result<Metadata, SaveError> {
        if self.is_member() {
            return Err(SaveError::Unsupported(
                ReplacementRestriction::ArchiveMember.refusal(),
            ));
        }
        let (metadata, restriction) = self.inspect_save_target()?;
        if let Some(restriction) = restriction
            && !(in_place && restriction == ReplacementRestriction::HardLinked)
        {
            return Err(SaveError::Unsupported(restriction.refusal()));
        }
        #[cfg(windows)]
        {
            let regular = self.regular()?;
            save_io(
                "checking the Windows source change time",
                verify_windows_change_time(regular.handle.as_file(), regular.change_time),
            )?;
        }
        Ok(metadata)
    }
}

impl RegularBacking {
    #[cfg(not(unix))]
    fn named(&self) -> std::sync::MutexGuard<'_, Option<Instant>> {
        self.named.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn observed_change(
        &self,
        opened: &Fingerprint,
        named: &Fingerprint,
    ) -> io::Result<Option<&'static str>> {
        let opened = self.fingerprint.changed_field(opened);
        let named = self.fingerprint.changed_field(named);
        #[cfg(target_os = "freebsd")]
        if let Some(watch) = &self.ufs_watch {
            // UFS can advance ctime as part of deferred link bookkeeping.
            // Accept only ctime drift with no changes reported on this vnode.
            match watch.has_change() {
                Ok(false) => {
                    return Ok(opened
                        .filter(|field| *field != "change time")
                        .or_else(|| named.filter(|field| *field != "change time")));
                }
                Ok(true) => return Ok(opened.or(named).or(Some("filesystem notification"))),
                Err(error) => return Err(error),
            }
        }
        Ok(opened.or(named))
    }
}

#[cfg(windows)]
fn verify_windows_change_time(file: &File, expected: Option<i64>) -> io::Result<()> {
    use std::os::windows::io::AsHandle;

    if let Some(expected) = expected
        && hiewbie_windows_metadata::change_time(file.as_handle())? != expected
    {
        return Err(io::Error::other("the Windows source change time differs"));
    }
    Ok(())
}

impl ByteSource for FileSource {
    fn from_member(bytes: Vec<u8>) -> io::Result<Self> {
        Ok(Self::member(PathBuf::new(), bytes.into(), None))
    }

    fn len(&self) -> u64 {
        match &self.backing {
            Backing::Regular(regular) => regular.fingerprint.len,
            Backing::Device(device) => device.len(),
            Backing::Member { bytes, .. } => bytes.len(),
        }
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        match &mut self.backing {
            Backing::Device(device) => return device.read_at(offset, out),
            Backing::Member { bytes, .. } => return bytes.read_at(offset, out),
            Backing::Regular(_) => {}
        }
        let count = checked_file_read_len(self.len(), offset, out)?;
        self.check_before_read()?;
        let read = read_file_at(
            self.regular_mut()?.handle.as_file_mut(),
            offset,
            &mut out[..count],
        )?;
        self.check_opened()?;
        Ok(read)
    }

    fn supports_structural_edits(&self) -> bool {
        !matches!(&self.backing, Backing::Device(_))
    }
}

fn checked_file_read_len(len: u64, offset: FileOffset, out: &[u8]) -> io::Result<usize> {
    if offset.get() > len || out.len() > MAX_READ_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "file read exceeds its offset or buffer limit",
        ));
    }
    Ok(out
        .len()
        .min((len - offset.get()).min(MAX_READ_BYTES as u64) as usize))
}

fn read_file_at(
    file: &mut (impl Read + Seek),
    offset: FileOffset,
    out: &mut [u8],
) -> io::Result<usize> {
    file.seek(SeekFrom::Start(offset.get()))?;
    loop {
        match file.read(out) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => return result,
        }
    }
}

/// A namespace that the current account cannot inspect before replacement.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnverifiedMetadata {
    WindowsAudit,
    FreeBsdSystemAttributes,
}

impl UnverifiedMetadata {
    pub fn warning(self) -> &'static str {
        match self {
            Self::WindowsAudit => "Replacement may lose hidden audit policy.",
            Self::FreeBsdSystemAttributes => "Replacement may lose hidden system xattrs.",
        }
    }
}

/// A save failure. The special post-replacement variant makes the commit point
/// visible instead of incorrectly claiming that a completed write was rolled back.
#[derive(Debug)]
pub enum SaveError {
    Canceled,
    Io(io::Error),
    Document(hiewbie_core::Error),
    Unsupported(&'static str),
    MetadataApprovalRequired(UnverifiedMetadata),
    SpillDamage(hiewbie_core::SpillReview),
    SparseUnavailable {
        dense_bytes: u64,
    },
    RecoveryRetained(Box<SaveError>),
    ReplacedButRefreshFailed(io::Error),
    ReplacedButRecoveryCleanupFailed(io::Error),
    CopyPublishedButRefreshFailed(io::Error),
    DeviceWrite {
        error: io::Error,
        recovery: DeviceRecovery,
    },
}

impl fmt::Display for SaveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Canceled => formatter.write_str("file write canceled before publication"),
            Self::Io(error) => error.fmt(formatter),
            Self::Document(error) => error.fmt(formatter),
            Self::Unsupported(reason) => write!(formatter, "save refused: {reason}"),
            Self::MetadataApprovalRequired(risk) => formatter.write_str(risk.warning()),
            Self::SpillDamage(review) => {
                write!(
                    formatter,
                    "save refused: both copies of pending edits failed at"
                )?;
                for range in review.ranges() {
                    write!(formatter, " {:#X}..={:#X}", range.start, range.end - 1)?;
                }
                Ok(())
            }
            Self::SparseUnavailable { dense_bytes } => write!(
                formatter,
                "sparse staging is unavailable. A dense copy would require up to {dense_bytes} bytes"
            ),
            Self::RecoveryRetained(error) => write!(
                formatter,
                "the recovery record remains. Review it with --recovery FILE: {error}"
            ),
            Self::CopyPublishedButRefreshFailed(error) => write!(
                formatter,
                "the recovery copy was published. Its new path could not be verified: {error}"
            ),
            Self::ReplacedButRecoveryCleanupFailed(error) => write!(
                formatter,
                "the file was replaced and verified. Recovery record cleanup failed: {error}"
            ),
            Self::ReplacedButRefreshFailed(error) => write!(
                formatter,
                "file was replaced, but its new state could not be verified; reopen it: {error}"
            ),
            Self::DeviceWrite { error, .. } => write!(
                formatter,
                "in-place device write needs reconciliation. The medium may have changed: {error}"
            ),
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error)
            | Self::ReplacedButRefreshFailed(error)
            | Self::ReplacedButRecoveryCleanupFailed(error)
            | Self::CopyPublishedButRefreshFailed(error) => Some(error),
            Self::Document(error) => Some(error),
            Self::DeviceWrite { error, .. } => Some(error),
            Self::RecoveryRetained(error) => Some(error.as_ref()),
            Self::Canceled
            | Self::Unsupported(_)
            | Self::SpillDamage(_)
            | Self::MetadataApprovalRequired(_)
            | Self::SparseUnavailable { .. } => None,
        }
    }
}

impl From<io::Error> for SaveError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<hiewbie_core::Error> for SaveError {
    fn from(error: hiewbie_core::Error) -> Self {
        Self::Document(error)
    }
}

#[derive(Debug)]
struct SaveIoContext {
    operation: &'static str,
    error: io::Error,
}

impl fmt::Display for SaveIoContext {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.operation, self.error)
    }
}

impl std::error::Error for SaveIoContext {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

fn resolved_entry(path: &Path) -> Result<PathBuf, SaveError> {
    let name = path
        .file_name()
        .ok_or(SaveError::Unsupported("enter an output file name"))?;
    let parent = path
        .parent()
        .ok_or(SaveError::Unsupported("output path has no parent"))?;
    let directory = save_io("resolving the output directory", fs::canonicalize(parent))?;
    Ok(directory.join(name))
}

fn save_io<T>(operation: &'static str, result: io::Result<T>) -> Result<T, SaveError> {
    result.map_err(|error| {
        SaveError::Io(io::Error::new(
            error.kind(),
            SaveIoContext { operation, error },
        ))
    })
}

/// Stage and commit synchronously for headless callers. Native terminals drive
/// the same save job incrementally. The caller adopts only a verified source.
/// Like [`SaveJob::begin`], this accepts loss of unobservable metadata.
/// Use [`SaveJob::begin_with_metadata_check`] for an interactive decision.
pub fn save_document(document: &mut Document<FileSource>) -> Result<FileSource, SaveError> {
    let mut job = match SaveJob::begin(document, false)? {
        SaveStart::Unchanged(source) => return Ok(source),
        SaveStart::Staging(job) => job,
    };
    while !job.is_staged() {
        job.step(document)?;
    }
    match job.commit(document)? {
        SaveCommit::Replacement(source) => Ok(source),
        SaveCommit::Copy(_) | SaveCommit::Device(_) => {
            Err(SaveError::Unsupported("expected replacement output"))
        }
    }
}

fn check_replacement_owner(
    temporary: &tempfile::NamedTempFile,
    metadata: &Metadata,
) -> Result<(), SaveError> {
    #[cfg(unix)]
    {
        let staged = save_io(
            "checking temporary file ownership",
            temporary.as_file().metadata(),
        )?;
        if staged.uid() != metadata.uid() || staged.gid() != metadata.gid() {
            return Err(SaveError::Unsupported(
                "replacement would change file ownership; this strategy cannot preserve it",
            ));
        }
    }
    #[cfg(not(unix))]
    let _ = (temporary, metadata);
    Ok(())
}

#[cfg(windows)]
fn normalize_temporary_attributes(
    temporary: tempfile::NamedTempFile,
) -> Result<tempfile::NamedTempFile, SaveError> {
    save_io(
        "checking temporary file identity before clearing its attribute",
        check_temporary_identity(&temporary),
    )?;
    // Keep removes FILE_ATTRIBUTE_TEMPORARY on Windows. Restore automatic
    // cleanup immediately; it must remain enabled until replacement succeeds.
    let (file, path) = save_io(
        "clearing the temporary file attribute",
        temporary.keep().map_err(|error| error.error),
    )?;
    let path = save_io(
        "restoring the cleanup of the temporary file",
        tempfile::TempPath::try_from_path(path),
    )?;
    Ok(tempfile::NamedTempFile::from_parts(file, path))
}

fn commit_temporary(temporary: tempfile::NamedTempFile, path: &Path) -> Result<File, SaveError> {
    #[cfg(windows)]
    {
        // tempfile 3.27 uses MoveFileExW alone, which cannot replace our open
        // source. Rust 1.90 fs::rename retries access-denied with POSIX rename
        // semantics while retaining existing handles to the original bytes.
        let (file, mut cleanup) = temporary.into_parts();
        save_io("replacing the original file", fs::rename(&cleanup, path))?;
        cleanup.disable_cleanup(true);
        Ok(file)
    }
    #[cfg(not(windows))]
    save_io(
        "replacing the original file",
        temporary.persist(path).map_err(|error| error.error),
    )
}

fn check_temporary_identity(temporary: &tempfile::NamedTempFile) -> io::Result<()> {
    // Persist renames this directory entry. A symlink to the correct inode is
    // insufficient: it would replace the original with the symlink itself.
    Fingerprint::read(&fs::symlink_metadata(temporary.path())?)?;
    let written = Handle::from_file(temporary.as_file().try_clone()?)?;
    let named = Handle::from_file(open_regular(temporary.path())?)?;
    if written != named {
        return Err(io::Error::other(
            "the temporary save file entry was replaced",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_io_errors_retain_the_operation_kind_and_original_error() {
        let error = save_io::<()>(
            "replacing the original file",
            Err(io::Error::from(io::ErrorKind::PermissionDenied)),
        )
        .unwrap_err();
        assert!(error.to_string().contains("replacing the original file"));
        let SaveError::Io(error) = error else {
            panic!("expected an I/O error")
        };
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        let context = error.get_ref().unwrap();
        assert!(context.source().unwrap().is::<io::Error>());
    }

    #[cfg(windows)]
    #[test]
    fn failed_windows_replacement_cleans_up_the_normalized_temporary() {
        let directory = tempfile::tempdir().unwrap();
        let temporary = tempfile::NamedTempFile::new_in(directory.path()).unwrap();
        let original_path = temporary.path().to_path_buf();
        let destination = directory.path().join("nonempty-directory");
        fs::create_dir(&destination).unwrap();
        fs::write(destination.join("original"), b"untouched").unwrap();
        let temporary = normalize_temporary_attributes(temporary).unwrap();
        assert!(commit_temporary(temporary, &destination).is_err());
        assert!(!original_path.exists());
        assert_eq!(
            fs::read(destination.join("original")).unwrap(),
            b"untouched"
        );
    }

    #[test]
    fn replaced_temporary_path_is_rejected_before_commit() {
        let directory = tempfile::tempdir().unwrap();
        let temporary = tempfile::NamedTempFile::new_in(directory.path()).unwrap();
        check_temporary_identity(&temporary).unwrap();
        fs::remove_file(temporary.path()).unwrap();
        fs::write(temporary.path(), b"unexpected").unwrap();
        assert!(check_temporary_identity(&temporary).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn temporary_symlink_to_the_written_inode_is_rejected() {
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir().unwrap();
        let temporary = tempfile::NamedTempFile::new_in(directory.path()).unwrap();
        let alias = directory.path().join("written-inode");
        fs::hard_link(temporary.path(), &alias).unwrap();
        fs::remove_file(temporary.path()).unwrap();
        symlink(&alias, temporary.path()).unwrap();
        assert!(check_temporary_identity(&temporary).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn fifo_initial_source_and_temporary_paths_are_refused() {
        use std::{
            os::unix::fs::FileTypeExt,
            process::{Command, Stdio},
            thread,
            time::{Duration, Instant},
        };

        const CHILD_ENV: &str = "HIEWBIE_FIFO_REGRESSION_CHILD";
        if std::env::var_os(CHILD_ENV).is_none() {
            // A future blocking-open regression fails within a deadline rather
            // than hanging the test runner on a FIFO with no connected writer.
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "file::tests::fifo_initial_source_and_temporary_paths_are_refused",
                    "--nocapture",
                ])
                .env(CHILD_ENV, "1")
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                if child.try_wait().unwrap().is_some() {
                    let output = child.wait_with_output().unwrap();
                    assert!(
                        output.status.success(),
                        "FIFO child failed: {}{}",
                        String::from_utf8_lossy(&output.stdout),
                        String::from_utf8_lossy(&output.stderr)
                    );
                    return;
                }
                if Instant::now() >= deadline {
                    child.kill().unwrap();
                    child.wait().unwrap();
                    panic!("regular-file validation blocked while opening a FIFO");
                }
                thread::sleep(Duration::from_millis(10));
            }
        }

        fn fifo(path: &Path) {
            let result = Command::new("mkfifo").arg(path).status().unwrap();
            assert!(result.success());
        }

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("source");
        fifo(&path);
        assert!(FileSource::open(&path).is_err());
        fs::remove_file(&path).unwrap();

        fs::write(&path, b"original").unwrap();
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0), b"O").unwrap();
        fs::remove_file(&path).unwrap();
        fifo(&path);
        assert!(document.read_at(FileOffset::new(0), &mut [0; 1]).is_err());
        assert!(save_document(&mut document).is_err());
        assert!(fs::symlink_metadata(&path).unwrap().file_type().is_fifo());
        assert!(document.is_dirty());
        assert!(document.undo().unwrap());

        let temporary = tempfile::NamedTempFile::new_in(directory.path()).unwrap();
        fs::remove_file(temporary.path()).unwrap();
        fifo(temporary.path());
        assert!(check_temporary_identity(&temporary).is_err());
    }
}
