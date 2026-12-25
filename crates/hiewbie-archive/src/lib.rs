//! Read-only access to the members of an archive.
//!
//! [ArcForge](https://github.com/stokaro/arcforge) reads the archives. This
//! crate is the only one that knows its types. A frontend lists the members,
//! reads one into a writer of its own and opens an archive inside an archive.
//! Nothing here writes to an archive.
//!
//! The calls block. Each takes a flag that another thread sets to stop it.

mod cancel;
mod path;
mod signature;

use std::fmt;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use arcforge_core::archive::source::{OpenRequest, TraversalBudget, TraversalLimits};
use arcforge_core::archive::{
    ArchiveCapability, ArchiveEntry, ArchiveError, ArchiveLimits, ArchivePassword, ArchiveSnapshot,
    CancellationToken, EntryKind, FilenamePolicy, OpenProgressSink, PasswordStatus, StreamLimits,
    begin_stream, builtin_registry, open_archive_with_progress, temporary,
};

pub use path::components;
pub use signature::{PREFIX_BYTES, is_archive};

/// The version of `arcforge-core` that `Cargo.toml` pins.
pub const READER_VERSION: &str = "0.2.0";
/// The most archives inside each other that open.
pub const MAX_DEPTH: usize = 8;
/// The most members that one archive may list.
pub const MAX_MEMBERS: u64 = 500_000;
/// The most bytes of names and other metadata that one archive may hold.
const MAX_METADATA_BYTES: u64 = 512 * 1024 * 1024;
/// The most bytes that one member may give.
pub const MAX_MEMBER_BYTES: u64 = 64 * 1024 * 1024 * 1024;

/// Why an archive or a member did not open.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    /// The bytes are not an archive that can be read.
    NotArchive,
    /// The data is encrypted and no password was given.
    PasswordRequired,
    WrongPassword,
    Canceled,
    /// The archive is inside more than [`MAX_DEPTH`] others.
    TooDeep,
    /// The words of the archive reader: damage, an unsupported method, a
    /// limit or a failed read.
    Failed(String),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotArchive => formatter.write_str("this is not an archive that hiewbie reads"),
            Self::PasswordRequired => formatter.write_str("the archive needs a password"),
            Self::WrongPassword => formatter.write_str("the password is wrong"),
            Self::Canceled => formatter.write_str("canceled"),
            Self::TooDeep => write!(
                formatter,
                "more than {MAX_DEPTH} archives inside each other"
            ),
            Self::Failed(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for Error {}

impl From<ArchiveError> for Error {
    fn from(error: ArchiveError) -> Self {
        match error {
            ArchiveError::PasswordRequired { .. } => Self::PasswordRequired,
            ArchiveError::WrongPassword { .. } => Self::WrongPassword,
            ArchiveError::Cancelled => Self::Canceled,
            error => Self::Failed(error.to_string()),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemberKind {
    File,
    Directory,
    /// A link, a device or another record without bytes to show.
    Other,
}

/// When a member was modified.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Modified {
    /// Seconds since 1970 in UTC.
    Utc(i64),
    /// The clock of the computer that made the archive, which does not record
    /// its time zone. The seconds since 1970 count as if that clock were UTC.
    Clock(i64),
}

impl Modified {
    /// The recorded seconds, for sorting.
    pub const fn seconds(self) -> i64 {
        match self {
            Self::Utc(seconds) | Self::Clock(seconds) => seconds,
        }
    }
}

/// One record of an archive.
#[derive(Clone, Debug)]
pub struct Member {
    /// Its number in the archive, for [`Archive::read`].
    pub id: u64,
    /// The folders and the name. No component leads out of the archive.
    pub path: Vec<String>,
    pub kind: MemberKind,
    pub size: Option<u64>,
    /// The bytes that it takes in the archive.
    pub packed: Option<u64>,
    pub modified: Option<Modified>,
    pub encrypted: bool,
}

impl Member {
    fn new(entry: &ArchiveEntry) -> Self {
        let time = entry.modified_time;
        Self {
            id: entry.id,
            path: components(&entry.name.display),
            kind: match entry.kind {
                EntryKind::File => MemberKind::File,
                EntryKind::Directory => MemberKind::Directory,
                EntryKind::Symlink | EntryKind::Special => MemberKind::Other,
            },
            size: entry.container.size,
            packed: entry.container.packed_size,
            modified: time
                .utc_seconds
                .map(Modified::Utc)
                .or(time.dos_seconds.map(Modified::Clock)),
            encrypted: entry.encrypted,
        }
    }
}

/// An archive and its members, read once.
pub struct Archive {
    snapshot: Arc<ArchiveSnapshot>,
    members: Vec<Member>,
    depth: usize,
}

impl fmt::Debug for Archive {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Archive")
            .field("members", &self.members.len())
            .field("depth", &self.depth)
            .finish()
    }
}

impl Archive {
    /// Read the members of the archive at `path`. A program with an archive
    /// after it counts as one.
    pub fn open(path: &Path, password: Option<&str>, canceled: &AtomicBool) -> Result<Self, Error> {
        let password = secret(password);
        cancel::watch(canceled, |token| {
            let snapshot = open_archive_with_progress(
                path,
                &FilenamePolicy::default(),
                &open_limits(),
                token,
                password.as_ref(),
                &OpenProgressSink::default(),
            )
            .map_err(open_error)?;
            let snapshot = after_program(snapshot, |choice| {
                request(password.as_ref(), Some(choice), token, |request| {
                    builtin_registry().open_request(path, request)
                })
            })?;
            Self::listed(snapshot, password.as_ref(), 1, token)
        })
    }

    /// Read the members of an archive that is a member of this one.
    pub fn open_member(
        &self,
        member: u64,
        password: Option<&str>,
        canceled: &AtomicBool,
    ) -> Result<Self, Error> {
        if self.depth >= MAX_DEPTH {
            return Err(Error::TooDeep);
        }
        let password = secret(password);
        // The copy of a nested archive is in a private folder that a killed
        // process leaves behind. The next one removes it.
        if let Ok(session) = temporary::process_session() {
            session.clear_abandoned_work();
        }
        cancel::watch(canceled, |token| {
            let open = |choice: Option<&str>| {
                request(password.as_ref(), choice, token, |request| {
                    builtin_registry().open_nested(&self.snapshot, member, request)
                })
            };
            let snapshot =
                after_program(open(None).map_err(open_error)?, |choice| open(Some(choice)))?;
            Self::listed(snapshot, password.as_ref(), self.depth + 1, token)
        })
    }

    fn listed(
        snapshot: ArchiveSnapshot,
        password: Option<&ArchivePassword>,
        depth: usize,
        token: &CancellationToken,
    ) -> Result<Self, Error> {
        if let Some(password) = password
            && snapshot.password_status() == PasswordStatus::Missing
        {
            snapshot.unlock(password, None, token)?;
        }
        snapshot.require(ArchiveCapability::List)?;
        let members = snapshot.entries.iter().map(Member::new).collect();
        Ok(Self {
            snapshot: Arc::new(snapshot),
            members,
            depth,
        })
    }

    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// Whether the archive is the file format of a program, such as a JAR, an
    /// Android package or an office document. A user expects its bytes.
    pub fn is_document(&self) -> bool {
        const MARKS: [&[&str]; 4] = [
            &["META-INF", "MANIFEST.MF"],
            &["[Content_Types].xml"],
            &["AndroidManifest.xml"],
            &["mimetype"],
        ];
        self.members
            .iter()
            .any(|member| MARKS.iter().any(|mark| member.path == *mark))
    }

    /// The member at `path`. The last one counts if several have the path, as
    /// it does when the archive is unpacked.
    pub fn find(&self, path: &[String]) -> Option<&Member> {
        self.members
            .iter()
            .rev()
            .find(|member| member.kind == MemberKind::File && member.path == path)
    }

    /// Whether a member is below the folder `path`.
    pub fn has_folder(&self, path: &[String]) -> bool {
        path.is_empty()
            || self.members.iter().any(|member| {
                member.path.starts_with(path)
                    && (member.path.len() > path.len() || member.kind == MemberKind::Directory)
            })
    }

    /// Write the bytes of a member to `output` and return their number. The
    /// checksum of the archive is checked at the end, so `output` is only
    /// complete and correct after a success.
    pub fn read(
        &self,
        member: u64,
        password: Option<&str>,
        output: &mut dyn Write,
        canceled: &AtomicBool,
    ) -> Result<u64, Error> {
        cancel::watch(canceled, |token| {
            if let Some(password) = secret(password) {
                self.snapshot.unlock(&password, Some(member), token)?;
            }
            let limits = StreamLimits {
                max_entries: 1,
                max_entry_bytes: MAX_MEMBER_BYTES,
                max_total_bytes: MAX_MEMBER_BYTES,
                ..StreamLimits::user_started()
            };
            let mut stream = begin_stream(&self.snapshot, &limits, token)?;
            let result = stream
                .copy_entry(member, output, &mut |_| {})
                .and_then(|copied| stream.finish().map(|_| copied.bytes_written));
            result.map_err(|error| {
                let error = Error::from(error);
                if error == Error::WrongPassword {
                    // The next attempt asks again.
                    self.snapshot.forget_password();
                }
                error
            })
        })
    }
}

/// The provider that lists the sections and the resources of a program.
const PROGRAM_VIEW: &str = "object-views-rs";

/// The archive that follows a program, when `snapshot` lists the program
/// itself. hiewbie has its own views for a program without one.
fn after_program(
    snapshot: ArchiveSnapshot,
    reopen: impl FnOnce(&str) -> Result<ArchiveSnapshot, ArchiveError>,
) -> Result<ArchiveSnapshot, Error> {
    let Some(layer) = snapshot
        .location
        .as_ref()
        .and_then(|location| location.current())
        .filter(|layer| layer.interpretation.provider == PROGRAM_VIEW)
    else {
        return Ok(snapshot);
    };
    let archive = layer
        .alternatives
        .iter()
        .find(|other| other.provider != PROGRAM_VIEW && other.offset != 0)
        .ok_or(Error::NotArchive)?;
    reopen(&archive.id).map_err(open_error)
}

fn request<T>(
    password: Option<&ArchivePassword>,
    choice: Option<&str>,
    token: &CancellationToken,
    open: impl FnOnce(&OpenRequest<'_>) -> T,
) -> T {
    let limits = open_limits();
    let policy = FilenamePolicy::default();
    let budget = TraversalBudget::new(
        TraversalLimits {
            max_depth: MAX_DEPTH as u32,
            max_decoded_bytes: MAX_MEMBER_BYTES,
            max_metadata_bytes: MAX_METADATA_BYTES,
            max_temp_bytes: MAX_MEMBER_BYTES,
            ..TraversalLimits::default()
        },
        token,
    );
    let mut request = OpenRequest::new(&policy, &limits, &budget);
    request.password = password;
    request.open_as = choice;
    open(&request)
}

fn secret(text: Option<&str>) -> Option<ArchivePassword> {
    text.and_then(|text| ArchivePassword::new(text.to_owned()))
}

fn open_limits() -> ArchiveLimits {
    ArchiveLimits {
        max_entries: MAX_MEMBERS,
        max_central_directory_bytes: MAX_METADATA_BYTES,
        max_metadata_bytes: MAX_METADATA_BYTES,
        operation_timeout: Duration::MAX,
        ..ArchiveLimits::user_started()
    }
}

/// Bytes that no reader knows are not a failure of an archive.
fn open_error(error: ArchiveError) -> Error {
    match error {
        ArchiveError::Unsupported(message) if message.starts_with("no registered provider") => {
            Error::NotArchive
        }
        error => error.into(),
    }
}
