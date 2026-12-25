//! The archive reader, ArcForge. No other file knows its types.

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

use crate::{
    Error, MAX_DEPTH, MAX_MEMBER_BYTES, MAX_MEMBERS, Member, MemberKind, Modified, cancel,
    components,
};

/// The most bytes of names and other metadata that one archive may hold.
const MAX_METADATA_BYTES: u64 = 512 * 1024 * 1024;

/// An archive that was listed.
pub struct Reader(Arc<ArchiveSnapshot>);

impl Reader {
    pub fn open(
        path: &Path,
        password: Option<&str>,
        canceled: &AtomicBool,
    ) -> Result<(Self, Vec<Member>), Error> {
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
            Self::listed(snapshot, password.as_ref(), token)
        })
    }

    pub fn open_member(
        &self,
        member: u64,
        password: Option<&str>,
        canceled: &AtomicBool,
    ) -> Result<(Self, Vec<Member>), Error> {
        let password = secret(password);
        // The copy of a nested archive is in a private folder that a killed
        // process leaves behind. The next one removes it.
        if let Ok(session) = temporary::process_session() {
            session.clear_abandoned_work();
        }
        cancel::watch(canceled, |token| {
            let open = |choice: Option<&str>| {
                request(password.as_ref(), choice, token, |request| {
                    builtin_registry().open_nested(&self.0, member, request)
                })
            };
            let snapshot =
                after_program(open(None).map_err(open_error)?, |choice| open(Some(choice)))?;
            Self::listed(snapshot, password.as_ref(), token)
        })
    }

    fn listed(
        snapshot: ArchiveSnapshot,
        password: Option<&ArchivePassword>,
        token: &CancellationToken,
    ) -> Result<(Self, Vec<Member>), Error> {
        if let Some(password) = password
            && snapshot.password_status() == PasswordStatus::Missing
        {
            snapshot.unlock(password, None, token)?;
        }
        snapshot.require(ArchiveCapability::List)?;
        let members = snapshot.entries.iter().map(listed_member).collect();
        Ok((Self(Arc::new(snapshot)), members))
    }

    pub fn read(
        &self,
        member: u64,
        password: Option<&str>,
        output: &mut dyn Write,
        canceled: &AtomicBool,
    ) -> Result<u64, Error> {
        cancel::watch(canceled, |token| {
            if let Some(password) = secret(password) {
                self.0.unlock(&password, Some(member), token)?;
            }
            let limits = StreamLimits {
                max_entries: 1,
                max_entry_bytes: MAX_MEMBER_BYTES,
                max_total_bytes: MAX_MEMBER_BYTES,
                ..StreamLimits::user_started()
            };
            let mut stream = begin_stream(&self.0, &limits, token)?;
            let result = stream
                .copy_entry(member, output, &mut |_| {})
                .and_then(|copied| stream.finish().map(|_| copied.bytes_written));
            result.map_err(|error| {
                let error = Error::from(error);
                if error == Error::WrongPassword {
                    // The next attempt asks again.
                    self.0.forget_password();
                }
                error
            })
        })
    }
}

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

fn listed_member(entry: &ArchiveEntry) -> Member {
    let time = entry.modified_time;
    Member {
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
