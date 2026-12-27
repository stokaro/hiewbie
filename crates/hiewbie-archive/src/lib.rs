//! Read-only access to the members of an archive.
//!
//! [ArcForge](https://github.com/stokaro/arcforge) reads the archives. This
//! crate is the only one that knows its types. A frontend lists the members,
//! reads one into a writer of its own and opens an archive inside an archive.
//! Nothing here writes to an archive.
//!
//! The calls block. Each takes a flag that another thread sets to stop it.

#[cfg(not(target_os = "freebsd"))]
mod cancel;
mod path;
#[cfg(not(target_os = "freebsd"))]
mod reader;
// ArcForge 0.2.0 calls `renameat2`, which FreeBSD has only since 15.1, so a
// program with it does not link for the supported 14.5.
#[cfg(target_os = "freebsd")]
#[path = "no_reader.rs"]
mod reader;
mod signature;

use std::fmt;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use reader::Reader;

pub use path::components;
pub use signature::PREFIX_BYTES;

/// Whether this build can read archives. Without a reader each file opens for
/// its bytes.
pub const AVAILABLE: bool = cfg!(not(target_os = "freebsd"));

/// The version of `arcforge-core` that `Cargo.toml` pins.
pub const READER_VERSION: &str = "0.2.0";
/// The most archives inside each other that open.
pub const MAX_DEPTH: usize = 8;
/// The most members that one archive may list.
pub const MAX_MEMBERS: u64 = 500_000;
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
    /// This build has no archive reader.
    Unavailable,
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
            Self::Unavailable => {
                formatter.write_str("this build of hiewbie does not read archives")
            }
            Self::Failed(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for Error {}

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

/// An archive and its members, read once.
pub struct Archive {
    reader: Reader,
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
        let (reader, members) = Reader::open(path, password, canceled)?;
        Ok(Self {
            reader,
            members,
            depth: 1,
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
        let (reader, members) = self.reader.open_member(member, password, canceled)?;
        Ok(Self {
            reader,
            members,
            depth: self.depth + 1,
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
        self.reader.read(member, password, output, canceled)
    }
}

/// Whether the start of a file is the start of an archive that this build
/// reads.
pub fn is_archive(prefix: &[u8]) -> bool {
    AVAILABLE && signature::is_archive(prefix)
}

/// How many bytes at the end of a file [`attached_archive`] looks at.
pub const TAIL_BYTES: usize = signature::TAIL_BYTES;

/// The format of the archive behind the image of a program, if this build finds
/// one there. `program` is the start of the file and `tail` its end.
pub fn attached_archive(program: &[u8], prefix: &[u8], tail: &[u8]) -> Option<&'static str> {
    signature::attached(program, prefix, tail).filter(|_| AVAILABLE)
}
