//! Paths that lead into an archive, such as `games.zip/ROGUE.EXE`.
//!
//! [`Opening`] follows such a path, also through archives inside archives, and
//! gives the bytes of the member or the folder that it names. It stops when an
//! archive needs a password and goes on from there with one. [`Shelf`] is an
//! open archive and a folder in it, for a list of files.

use std::collections::HashMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hiewbie_archive::{Archive, Member, MemberKind};
use hiewbie_core::formats;
use hiewbie_core::{ByteSource, Document, FileOffset};

pub use hiewbie_archive::{Error, Modified};
use hiewbie_archive::{PREFIX_BYTES, TAIL_BYTES, is_archive, is_attached_archive};

use crate::file::{FileSource, MemberWriter};

/// What to do with a file that is an archive.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Purpose {
    /// Stop at whatever starts as an archive and at a program with an archive
    /// behind it, for the user's choice.
    Ask,
    /// List an archive. A file that only uses an archive format, such as a
    /// JAR or a DOCX, and a program with an archive after it give their bytes.
    Browse,
    /// List whatever has an archive in it.
    List,
    /// Give the bytes.
    Bytes,
}

/// How a file holds an archive.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Holder {
    /// The file is the archive.
    Archive,
    /// The file is a program, and the archive is behind its image.
    Program,
}

/// Where a path led.
#[derive(Debug)]
pub enum Opened {
    /// The path leads to an archive, and [`Opening::choose`] says what to do
    /// with it. Only with [`Purpose::Ask`].
    Archive(Holder),
    /// The file of the host itself, to open for its bytes.
    File(PathBuf),
    Member(Box<FileSource>),
    Folder(Shelf),
}

/// An open archive and the member of the outer archive that it is.
#[derive(Clone, Debug)]
struct Level {
    archive: Arc<Archive>,
    /// Empty for the archive that is a file of the host.
    member: Vec<String>,
}

/// A password that no debug output shows.
struct Password(String);

impl std::fmt::Debug for Password {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("<password>")
    }
}

/// A path being followed.
#[derive(Debug)]
pub struct Opening {
    file: PathBuf,
    levels: Vec<Level>,
    /// The part that the innermost open archive has to resolve.
    rest: Vec<String>,
    purpose: Purpose,
    password: Option<Password>,
    /// The bytes of the last member, while the archive in it is opened.
    member: Option<FileSource>,
}

impl Opening {
    /// Follow `file` itself.
    pub fn file(file: PathBuf, purpose: Purpose) -> Self {
        Self {
            file,
            levels: Vec::new(),
            rest: Vec::new(),
            purpose,
            password: None,
            member: None,
        }
    }

    /// Follow a path that names no file of the host, when a part of it is a
    /// file. `None` leaves the path to the error of the host.
    pub fn inside(path: &Path, purpose: Purpose) -> Option<Self> {
        let path: PathBuf = std::path::absolute(path).ok()?.components().collect();
        for file in path.ancestors() {
            let Ok(metadata) = file.metadata() else {
                continue;
            };
            if !metadata.is_file() {
                return None;
            }
            let rest = path.strip_prefix(file).ok()?;
            let rest = rest
                .iter()
                .map(|part| part.to_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()?;
            return Some(Self {
                rest,
                ..Self::file(file.to_owned(), purpose)
            });
        }
        None
    }

    /// The path of the archive that is opened or read now.
    pub fn archive_path(&self) -> PathBuf {
        let mut path = join(&self.file, &self.levels);
        if self.member.is_some() {
            path.extend(&self.rest);
        }
        path
    }

    pub fn purpose(&self) -> Purpose {
        self.purpose
    }

    /// What the next [`run`](Self::run) does with the archive.
    pub fn choose(&mut self, purpose: Purpose) {
        self.purpose = purpose;
    }

    /// The whole path that is followed.
    pub fn path(&self) -> PathBuf {
        let mut path = join(&self.file, &self.levels);
        path.extend(&self.rest);
        path
    }

    /// The password for the next [`run`](Self::run).
    pub fn set_password(&mut self, password: String) {
        self.password = Some(Password(password));
    }

    /// Follow the path to its end. After [`Error::PasswordRequired`] and
    /// [`Error::WrongPassword`] another call goes on with a new password.
    pub fn run(&mut self, canceled: &AtomicBool) -> Result<Opened, Error> {
        // One password opens one archive.
        let mut password = self.password.take().map(|password| password.0);
        if self.levels.is_empty() {
            if self.rest.is_empty() {
                // The caller opens a file for its bytes and reports the error.
                let lists = match self.purpose {
                    Purpose::Ask => match holder_at(&self.file) {
                        Ok(Some(holder)) => return Ok(Opened::Archive(holder)),
                        _ => false,
                    },
                    Purpose::Bytes => false,
                    Purpose::List => true,
                    Purpose::Browse => starts_archive(&self.file).unwrap_or(false),
                };
                if !lists {
                    return Ok(Opened::File(self.file.clone()));
                }
            }
            match Archive::open(&self.file, password.as_deref(), canceled) {
                Ok(archive) => {
                    if self.rest.is_empty()
                        && self.purpose == Purpose::Browse
                        && archive.is_document()
                    {
                        return Ok(Opened::File(self.file.clone()));
                    }
                    self.levels.push(Level {
                        archive: Arc::new(archive),
                        member: Vec::new(),
                    });
                }
                Err(Error::NotArchive)
                    if self.rest.is_empty() && self.purpose == Purpose::Browse =>
                {
                    return Ok(Opened::File(self.file.clone()));
                }
                Err(error) => return Err(error),
            }
            password = None;
        }
        loop {
            let archive = Arc::clone(&self.innermost().archive);
            // A file whose name is the start of a longer one can only be an
            // archive when the longer one does not exist.
            let found = (1..=self.rest.len()).rev().find_map(|count| {
                archive
                    .find(&self.rest[..count])
                    .map(|member| (count, member.id, member.modified))
            });
            let Some((count, id, modified)) = found else {
                if archive.has_folder(&self.rest) {
                    return Ok(Opened::Folder(Shelf {
                        file: self.file.clone(),
                        levels: self.levels.clone(),
                        folder: std::mem::take(&mut self.rest),
                    }));
                }
                return Err(Error::Failed(format!(
                    "the archive has no {}",
                    self.rest.join("/")
                )));
            };
            if count == self.rest.len() {
                let source = match self.member.take() {
                    Some(source) => source,
                    None => {
                        let mut writer = MemberWriter::default();
                        archive.read(id, password.take().as_deref(), &mut writer, canceled)?;
                        let bytes = writer.finish().map_err(failed)?;
                        let mut path = join(&self.file, &self.levels);
                        path.extend(&self.rest);
                        FileSource::member(path, bytes, modified)
                    }
                };
                let source = self.member.insert(source);
                let lists = match self.purpose {
                    Purpose::Ask => {
                        let mut document = Document::new(Borrowed(source));
                        if let Some(holder) = holder(&mut document).map_err(failed)? {
                            return Ok(Opened::Archive(holder));
                        }
                        false
                    }
                    Purpose::Bytes => false,
                    Purpose::List => true,
                    Purpose::Browse => holds_archive(source).map_err(failed)?,
                };
                if !lists {
                    return Ok(self.finish_member());
                }
            }
            match archive.open_member(id, password.take().as_deref(), canceled) {
                Ok(inner) => {
                    let last = count == self.rest.len();
                    if last && self.purpose == Purpose::Browse && inner.is_document() {
                        return Ok(self.finish_member());
                    }
                    self.member = None;
                    self.levels.push(Level {
                        archive: Arc::new(inner),
                        member: self.rest.drain(..count).collect(),
                    });
                }
                Err(Error::NotArchive)
                    if count == self.rest.len() && self.purpose == Purpose::Browse =>
                {
                    return Ok(self.finish_member());
                }
                Err(error) => return Err(error),
            }
        }
    }

    fn innermost(&self) -> &Level {
        self.levels.last().expect("an archive is open")
    }

    fn finish_member(&mut self) -> Opened {
        Opened::Member(Box::new(self.member.take().expect("the member was read")))
    }
}

/// Whether the first bytes of a file are those of an archive.
pub fn starts_archive(path: &Path) -> io::Result<bool> {
    Ok(is_archive(&start_of(path)?))
}

fn start_of(path: &Path) -> io::Result<Vec<u8>> {
    let mut start = Vec::new();
    crate::file::open_regular(path)?
        .take(PREFIX_BYTES as u64)
        .read_to_end(&mut start)?;
    Ok(start)
}

/// How the file at `path` holds an archive.
pub fn holder_at(path: &Path) -> io::Result<Option<Holder>> {
    let start = start_of(path)?;
    if is_archive(&start) {
        return Ok(Some(Holder::Archive));
    }
    if !hiewbie_archive::AVAILABLE || !starts_program(&start) {
        return Ok(None);
    }
    let mut document = Document::new(FileSource::open(path)?);
    let attached = follows_program(&start, &mut document)?;
    Ok(attached.then_some(Holder::Program))
}

/// How `document` holds an archive.
pub fn holder<S: ByteSource>(document: &mut Document<S>) -> io::Result<Option<Holder>> {
    let start = read_start(document, FileOffset::new(0))?;
    if is_archive(&start) {
        return Ok(Some(Holder::Archive));
    }
    let program = hiewbie_archive::AVAILABLE && starts_program(&start);
    let attached = program && follows_program(&start, document)?;
    Ok(attached.then_some(Holder::Program))
}

/// Whether a file starts as a DOS or Windows program, as ELF or as Mach-O. The
/// headers of other files stay unread.
fn starts_program(start: &[u8]) -> bool {
    const MAGIC: [&[u8]; 8] = [
        b"MZ",
        b"\x7fELF",
        b"\xfe\xed\xfa\xce",
        b"\xfe\xed\xfa\xcf",
        b"\xce\xfa\xed\xfe",
        b"\xcf\xfa\xed\xfe",
        b"\xca\xfe\xba\xbe",
        b"\xca\xfe\xba\xbf",
    ];
    MAGIC.iter().any(|magic| start.starts_with(magic))
}

/// Whether the bytes behind the image of a program are an archive. A program
/// that the reader refuses has no known end.
fn follows_program<S: ByteSource>(start: &[u8], document: &mut Document<S>) -> io::Result<bool> {
    let overlay = formats::inspect(document, None)
        .ok()
        .flatten()
        .and_then(|image| image.file_layout().ok())
        .and_then(|layout| layout.overlay());
    match overlay {
        Some(range) => {
            let archive = read_start(document, range.offset)?;
            let end = document.len().saturating_sub(TAIL_BYTES as u64);
            let tail = read(document, FileOffset::new(end), TAIL_BYTES)?;
            Ok(is_attached_archive(start, &archive, &tail))
        }
        None => Ok(false),
    }
}

fn read_start<S: ByteSource>(document: &mut Document<S>, at: FileOffset) -> io::Result<Vec<u8>> {
    read(document, at, PREFIX_BYTES)
}

fn read<S: ByteSource>(
    document: &mut Document<S>,
    at: FileOffset,
    length: usize,
) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; length];
    let count = document.read_at(at, &mut bytes).map_err(io::Error::other)?;
    bytes.truncate(count);
    Ok(bytes)
}

/// A member that is only looked at, so that it can be opened afterwards.
struct Borrowed<'a>(&'a mut FileSource);

impl ByteSource for Borrowed<'_> {
    fn len(&self) -> u64 {
        self.0.len()
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        self.0.read_at(offset, out)
    }
}

/// Open a file, or a member of an archive that no password protects. For
/// callers that cannot ask for one.
pub fn open_source(path: &Path) -> io::Result<FileSource> {
    let error = match FileSource::open(path) {
        Ok(source) => return Ok(source),
        Err(error) => error,
    };
    if !leads_nowhere(&error) {
        return Err(error);
    }
    let Some(mut opening) = Opening::inside(path, Purpose::Bytes) else {
        return Err(error);
    };
    match opening.run(&AtomicBool::new(false)) {
        Ok(Opened::Member(source)) => Ok(*source),
        Ok(_) => Err(io::Error::other("this is a folder")),
        Err(error) => Err(io::Error::other(error)),
    }
}

/// Whether the host reports that no file has the path. The path can still lead
/// into an archive.
pub fn leads_nowhere(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

/// Where a file that goes beside the document belongs. A file for an archive
/// member goes beside the archive.
pub fn beside(document: &Path) -> PathBuf {
    let archive = document
        .ancestors()
        .skip(1)
        .find(|path| !path.metadata().is_err_and(|error| leads_nowhere(&error)))
        .filter(|path| path.is_file());
    match (archive.and_then(Path::parent), document.file_name()) {
        (Some(folder), Some(name)) => folder.join(name),
        _ => document.to_owned(),
    }
}

fn failed(error: io::Error) -> Error {
    Error::Failed(error.to_string())
}

fn holds_archive(source: &mut FileSource) -> io::Result<bool> {
    let mut start = vec![0; PREFIX_BYTES];
    let count = source.read_at(FileOffset::new(0), &mut start)?;
    Ok(is_archive(&start[..count]))
}

fn join(file: &Path, levels: &[Level]) -> PathBuf {
    let mut path = file.to_owned();
    for level in levels {
        path.extend(&level.member);
    }
    path
}

/// A folder of an open archive.
#[derive(Clone, Debug)]
pub struct Shelf {
    file: PathBuf,
    levels: Vec<Level>,
    folder: Vec<String>,
}

/// One entry of a folder in an archive.
#[derive(Clone, Debug)]
pub struct Row {
    pub name: String,
    pub kind: RowKind,
    pub size: Option<u64>,
    /// The bytes that it takes in the archive.
    pub packed: Option<u64>,
    pub modified: Option<Modified>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RowKind {
    File,
    Folder,
    /// A link, a device or another record without bytes.
    Other,
}

impl Row {
    fn new(name: &str, member: &Member) -> Self {
        Self {
            name: name.to_owned(),
            kind: match member.kind {
                MemberKind::File => RowKind::File,
                MemberKind::Directory => RowKind::Folder,
                MemberKind::Other => RowKind::Other,
            },
            size: member.size,
            packed: member.packed,
            modified: member.modified,
        }
    }

    /// A folder that only the names of its members show.
    fn implied(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            kind: RowKind::Folder,
            size: None,
            packed: None,
            modified: None,
        }
    }
}

impl Shelf {
    /// The file of the host that holds the outermost archive.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The path of the folder, as [`Opening::inside`] takes it.
    pub fn path(&self) -> PathBuf {
        let mut path = join(&self.file, &self.levels);
        path.extend(&self.folder);
        path
    }

    /// The entries of the folder in the order of the archive. Of several files
    /// with one name only the last is listed, as it replaces the others when
    /// the archive is unpacked.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = Vec::new();
        let mut places = HashMap::new();
        for member in self.innermost().archive.members() {
            let Some((name, below)) = member
                .path
                .strip_prefix(self.folder.as_slice())
                .and_then(<[String]>::split_first)
            else {
                continue;
            };
            let row = if below.is_empty() {
                Row::new(name, member)
            } else {
                Row::implied(name)
            };
            let folder = row.kind == RowKind::Folder;
            match places.get(&(name, folder)) {
                None => {
                    places.insert((name, folder), rows.len());
                    rows.push(row);
                }
                Some(&place) if below.is_empty() => rows[place] = row,
                Some(_) => {}
            }
        }
        rows
    }

    /// Go into a folder of the list.
    pub fn enter(&mut self, folder: &str) {
        self.folder.push(folder.to_owned());
    }

    /// Go to the folder around this one, and give the name to select there.
    /// `None` means that the list leaves the archive.
    pub fn leave(&mut self) -> Option<String> {
        if self.folder.is_empty() {
            let inner = self.levels.pop_if(|level| !level.member.is_empty())?;
            self.folder = inner.member;
        }
        self.folder.pop()
    }

    /// Follow an entry of the list.
    pub fn open(&self, name: &str, purpose: Purpose) -> Opening {
        let mut rest = self.folder.clone();
        rest.push(name.to_owned());
        Opening {
            file: self.file.clone(),
            levels: self.levels.clone(),
            rest,
            purpose,
            password: None,
            member: None,
        }
    }

    fn innermost(&self) -> &Level {
        self.levels.last().expect("a shelf has an open archive")
    }
}

/// The time of a member as the host counts it.
pub fn system_time(modified: Modified) -> Option<SystemTime> {
    let seconds = modified.seconds();
    let distance = Duration::from_secs(seconds.unsigned_abs());
    if seconds < 0 {
        UNIX_EPOCH.checked_sub(distance)
    } else {
        UNIX_EPOCH.checked_add(distance)
    }
}

#[cfg(all(test, not(target_os = "freebsd")))]
#[path = "archive_tests.rs"]
mod tests;
