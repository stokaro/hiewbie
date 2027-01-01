//! Bounded file-set planning and incremental scans over the single-file matcher.

use std::{
    collections::{HashSet, VecDeque},
    fs::{self, Metadata},
    io,
    path::{Path, PathBuf},
};

use hiewbie_core::{
    ByteSource, Command, Document, Editor, FileOffset, InstructionSearchPart,
    InstructionSearchStep, SearchDirection, SearchProgress, SearchRepeat, SearchRequest, ViewMode,
    instructions::DecodeMode,
};

use super::{FileSource, Fingerprint, recovery::FileId};

pub const MAX_SEARCH_FILES: usize = 1024;
const MAX_DIRECTORY_ENTRIES: usize = 8192;
const MAX_DIRECTORY_DEPTH: usize = 32;
const MAX_SEARCH_HITS: usize = 16_384;
const MAX_HIT_BYTES: usize = 16 * 1024 * 1024;
const MAX_SCAN_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const FIRST_STEP_BYTES: usize = 64 * 1024;
const REPEAT_STEP_BYTES: usize = 4096;

#[derive(Clone, Debug)]
pub struct DirectorySelection {
    pub root: PathBuf,
    pub mask: String,
    pub recursive: bool,
    pub include_hidden: bool,
}

#[derive(Clone, Debug)]
pub struct FileSetIssue {
    pub path: PathBuf,
    pub message: String,
    pub skipped_alias: bool,
}

#[derive(Debug)]
pub struct FileSet {
    files: Vec<Candidate>,
    issues: Vec<FileSetIssue>,
}

#[derive(Debug)]
struct Candidate {
    path: PathBuf,
    revision: SourceStamp,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceStamp {
    id: FileId,
    fingerprint: Fingerprint,
    #[cfg(windows)]
    change_time: Option<i64>,
}

impl SourceStamp {
    pub fn capture(source: &FileSource) -> io::Result<Self> {
        source.check_unchanged()?;
        let source = source.regular()?;
        Ok(Self {
            id: FileId::read(source.handle.as_file())?,
            fingerprint: source.fingerprint.clone(),
            #[cfg(windows)]
            change_time: source.change_time,
        })
    }

    pub fn same_file(&self, other: &Self) -> bool {
        self.id == other.id
    }

    pub fn check(&self, source: &FileSource) -> io::Result<()> {
        if Self::capture(source)? != *self {
            return Err(io::Error::other(
                "File changed after the file set was reviewed",
            ));
        }
        Ok(())
    }
}

impl FileSet {
    /// Build the exact set before search. Paths and files with the same ID are
    /// deduplicated deterministically. Directory discovery never follows links.
    pub fn prepare(
        paths: Vec<PathBuf>,
        selection: Option<&DirectorySelection>,
        mut canceled: impl FnMut() -> bool,
    ) -> io::Result<Self> {
        if paths.len() > MAX_DIRECTORY_ENTRIES {
            return Err(io::Error::other(
                "The explicit file set is too large to review",
            ));
        }
        let mut issues = Vec::new();
        let mut candidates = paths;
        if let Some(selection) = selection {
            enumerate(selection, &mut candidates, &mut issues, &mut canceled)?;
        }
        for path in &mut candidates {
            check_cancel(&mut canceled)?;
            *path = std::path::absolute(&*path)?;
        }
        candidates.sort_unstable();
        candidates.dedup();

        let mut seen = HashSet::new();
        let mut files = Vec::new();
        for path in candidates {
            check_cancel(&mut canceled)?;
            let result = open_candidate(&path).and_then(|source| SourceStamp::capture(&source));
            match result {
                Ok(revision) if seen.insert(revision.id) => {
                    if files.len() == MAX_SEARCH_FILES {
                        return Err(io::Error::other("The file set exceeds 1024 unique files"));
                    }
                    files.push(Candidate { path, revision });
                }
                Ok(_) => issues.push(FileSetIssue {
                    path,
                    message: "Duplicate file identity".into(),
                    skipped_alias: true,
                }),
                Err(error) => issues.push(FileSetIssue {
                    path,
                    message: error.to_string(),
                    skipped_alias: false,
                }),
            }
        }
        issues.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(Self { files, issues })
    }

    pub fn paths(&self) -> impl ExactSizeIterator<Item = &Path> {
        self.files.iter().map(|file| file.path.as_path())
    }

    #[must_use]
    pub fn issues(&self) -> &[FileSetIssue] {
        &self.issues
    }
}

fn enumerate(
    selection: &DirectorySelection,
    paths: &mut Vec<PathBuf>,
    issues: &mut Vec<FileSetIssue>,
    canceled: &mut impl FnMut() -> bool,
) -> io::Result<()> {
    if selection.mask.is_empty()
        || selection.mask.len() > 255
        || selection.mask.contains(['/', '\\'])
        || selection.mask.chars().any(char::is_control)
    {
        return Err(io::Error::other(
            "Enter a filename mask of at most 255 bytes",
        ));
    }
    let mask: Vec<char> = selection.mask.chars().collect();
    let mut directories = VecDeque::from([(std::path::absolute(&selection.root)?, 0)]);
    let mut visited = paths.len();
    while let Some((directory, depth)) = directories.pop_front() {
        check_cancel(canceled)?;
        let entries = fs::symlink_metadata(&directory).and_then(|metadata| {
            if !metadata.file_type().is_dir() || is_link(&metadata) {
                return Err(io::Error::other(
                    "Search directories must be direct directory entries",
                ));
            }
            fs::read_dir(&directory)
        });
        let entries = match entries {
            Ok(entries) => entries,
            Err(error) => {
                issues.push(FileSetIssue {
                    path: directory,
                    message: error.to_string(),
                    skipped_alias: false,
                });
                continue;
            }
        };
        for entry in entries {
            check_cancel(canceled)?;
            if visited >= MAX_DIRECTORY_ENTRIES {
                return Err(io::Error::other("Directory review exceeds 8192 entries"));
            }
            visited += 1;
            let path = match entry {
                Ok(entry) => entry.path(),
                Err(error) => {
                    issues.push(FileSetIssue {
                        path: directory.clone(),
                        message: error.to_string(),
                        skipped_alias: false,
                    });
                    continue;
                }
            };
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    issues.push(FileSetIssue {
                        path,
                        message: error.to_string(),
                        skipped_alias: false,
                    });
                    continue;
                }
            };
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if !selection.include_hidden && hidden(&name, &metadata) {
                continue;
            }
            if metadata.file_type().is_dir() && selection.recursive && !is_link(&metadata) {
                if depth == MAX_DIRECTORY_DEPTH {
                    return Err(io::Error::other("Directory review exceeds 32 levels"));
                }
                directories.push_back((path, depth + 1));
            } else if (metadata.is_file() || metadata.file_type().is_symlink())
                && glob_matches(&mask, &name)
            {
                paths.push(path);
            }
        }
    }
    Ok(())
}

fn hidden(name: &str, metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        name.starts_with('.') || metadata.file_attributes() & 0x2 != 0
    }
    #[cfg(not(windows))]
    {
        let _ = metadata;
        name.starts_with('.')
    }
}

/// A filename-only mask with exact case and two wildcard characters.
pub(super) fn glob_matches(mask: &[char], name: &str) -> bool {
    let name: Vec<char> = name.chars().collect();
    let (mut symbol, mut at) = (0, 0);
    let mut retry = None;
    while at < name.len() {
        match mask.get(symbol) {
            Some('*') => {
                symbol += 1;
                retry = Some((symbol, at));
            }
            Some(&expected) if expected == '?' || expected == name[at] => {
                at += 1;
                symbol += 1;
            }
            _ => {
                let Some((after_star, covered)) = retry else {
                    return false;
                };
                at = covered + 1;
                symbol = after_star;
                retry = Some((symbol, at));
            }
        }
    }
    mask[symbol..].iter().all(|&item| item == '*')
}

fn check_cancel(canceled: &mut impl FnMut() -> bool) -> io::Result<()> {
    if canceled() {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "File set review canceled",
        ));
    }
    Ok(())
}

pub(super) fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Directory junctions and other reparse points are excluded as well.
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    metadata.file_type().is_symlink()
}

pub(super) fn open_candidate(path: &Path) -> io::Result<FileSource> {
    let entry = fs::symlink_metadata(path)?;
    if !entry.is_file() || is_link(&entry) {
        return Err(io::Error::other(
            "Search paths must be regular files without symbolic links",
        ));
    }
    let mut options = fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let opened = options.open(path)?;
    let named = fs::symlink_metadata(path)?;
    if is_link(&opened.metadata()?) || is_link(&named) {
        return Err(io::Error::other("Search path changed while opening"));
    }
    FileSource::from_file(path.to_owned(), opened)
}

#[derive(Clone, Debug)]
pub enum FileSetQuery {
    Bytes(SearchRequest),
    Instructions {
        parts: Vec<InstructionSearchPart>,
        mode: Option<DecodeMode>,
        step: InstructionSearchStep,
        direction: SearchDirection,
    },
}

impl FileSetQuery {
    fn request(
        &self,
        editor: &mut Editor<FileSource>,
    ) -> Result<SearchRequest, hiewbie_core::Error> {
        match self {
            Self::Bytes(request) => Ok(request.clone()),
            Self::Instructions {
                parts,
                mode,
                step,
                direction,
            } => {
                editor.refresh_analysis();
                let mode = mode.or(editor.decode_context().mode).ok_or(
                    hiewbie_core::Error::InvalidPattern("Choose an instruction mode for raw data"),
                )?;
                let mut request = editor.instruction_search_request(parts, mode, *step)?;
                request.direction = *direction;
                Ok(request)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScanState {
    Running,
    Complete,
    Partial,
    Canceled,
}

#[derive(Debug)]
pub struct FileHit {
    file: usize,
    pub offset: FileOffset,
    pub original: Vec<u8>,
}

struct ActiveFile {
    editor: Editor<FileSource>,
    has_hits: bool,
}

pub struct FileSetScan {
    set: FileSet,
    query: FileSetQuery,
    active: Option<ActiveFile>,
    next_file: usize,
    hits: Vec<FileHit>,
    issues: Vec<FileSetIssue>,
    hit_bytes: usize,
    remaining_scan_bytes: u64,
    state: ScanState,
}

impl FileSetScan {
    pub fn new(set: FileSet, query: FileSetQuery) -> Self {
        Self {
            set,
            query,
            active: None,
            next_file: 0,
            hits: Vec::new(),
            issues: Vec::new(),
            hit_bytes: 0,
            remaining_scan_bytes: MAX_SCAN_BYTES,
            state: ScanState::Running,
        }
    }

    #[must_use]
    pub fn state(&self) -> ScanState {
        self.state
    }

    #[must_use]
    pub fn progress(&self) -> (usize, usize) {
        (self.next_file, self.set.files.len())
    }

    #[must_use]
    pub fn hits(&self) -> &[FileHit] {
        &self.hits
    }

    pub fn issues(&self) -> impl Iterator<Item = &FileSetIssue> {
        self.set.issues.iter().chain(&self.issues)
    }

    pub fn rows(&self) -> impl ExactSizeIterator<Item = (&Path, &FileHit)> {
        self.hits
            .iter()
            .map(|hit| (self.set.files[hit.file].path.as_path(), hit))
    }

    pub(super) fn candidates(&self) -> impl Iterator<Item = (&Path, &SourceStamp, &FileHit)> {
        self.hits.iter().map(|hit| {
            let item = &self.set.files[hit.file];
            (item.path.as_path(), &item.revision, hit)
        })
    }

    pub fn cancel(&mut self) {
        if self.state == ScanState::Running {
            self.active = None;
            self.state = ScanState::Canceled;
        }
    }

    /// One file open, bounded scan, or transition. The caller can yield
    /// between steps and present the rows accumulated so far.
    pub fn step(&mut self) {
        if self.state != ScanState::Running {
            return;
        }
        let Some(file) = self.set.files.get(self.next_file) else {
            self.state = if self.issues.is_empty()
                && self.set.issues.iter().all(|issue| issue.skipped_alias)
            {
                ScanState::Complete
            } else {
                ScanState::Partial
            };
            return;
        };
        let result = if self.active.is_some() {
            self.step_active()
        } else {
            Self::start_file(file, &self.query).map(|active| {
                self.active = Some(active);
                false
            })
        };
        match result {
            Ok(true) => {
                self.active = None;
                self.next_file += 1;
            }
            Ok(false) => {}
            Err(error) => {
                self.issues.push(FileSetIssue {
                    path: self.set.files[self.next_file].path.clone(),
                    message: error.to_string(),
                    skipped_alias: false,
                });
                self.active = None;
                self.next_file += 1;
            }
        }
    }

    fn start_file(
        file: &Candidate,
        query: &FileSetQuery,
    ) -> Result<ActiveFile, hiewbie_core::Error> {
        let source = open_candidate(&file.path)?;
        file.revision.check(&source)?;
        let mut editor = Editor::new(Document::new(source), true);
        let request = query.request(&mut editor)?;
        if request.direction == SearchDirection::Backward {
            editor.dispatch(Command::SetMode(ViewMode::Hex))?;
            editor.dispatch(Command::Goto(FileOffset::new(editor.document().len())))?;
        }
        editor.start_search(request);
        Ok(ActiveFile {
            editor,
            has_hits: false,
        })
    }

    fn step_active(&mut self) -> Result<bool, hiewbie_core::Error> {
        let Some(active) = &mut self.active else {
            return Ok(true);
        };
        let desired = if active.has_hits {
            REPEAT_STEP_BYTES
        } else {
            FIRST_STEP_BYTES
        };
        let budget = desired.min(self.remaining_scan_bytes as usize);
        let Some(progress) = (budget != 0).then(|| active.editor.step_search(budget)) else {
            self.stop_at_limit();
            return Ok(false);
        };
        self.remaining_scan_bytes -= budget as u64;
        match progress? {
            Some(SearchProgress::Pending { .. }) => Ok(false),
            Some(SearchProgress::Found(offset)) => {
                let span = active.editor.last_search_match().ok_or_else(|| {
                    io::Error::other("Search engine returned a hit without a file range")
                })?;
                let width = usize::try_from(span.len)
                    .map_err(|_| io::Error::other("Search range exceeds the byte budget"))?;
                if self.hits.len() == MAX_SEARCH_HITS || width > MAX_HIT_BYTES - self.hit_bytes {
                    self.stop_at_limit();
                    return Ok(false);
                }
                let mut original = vec![0; width];
                if active
                    .editor
                    .document_mut()
                    .read_at(offset, &mut original)?
                    != original.len()
                {
                    return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
                }
                self.hit_bytes += original.len();
                self.hits.push(FileHit {
                    file: self.next_file,
                    offset,
                    original,
                });
                active.has_hits = true;
                Ok(active.editor.repeat_search() != SearchRepeat::Started)
            }
            _ => Ok(true),
        }
    }

    fn stop_at_limit(&mut self) {
        self.issues.push(FileSetIssue {
            path: self.set.files[self.next_file].path.clone(),
            message: "Search reached its work or result budget".into(),
            skipped_alias: false,
        });
        self.active = None;
        self.state = ScanState::Partial;
    }

    /// Reopen the exact file revision and check the captured match before use.
    pub fn open_hit(&self, index: usize) -> io::Result<(FileSource, FileOffset)> {
        let hit = self
            .hits
            .get(index)
            .ok_or_else(|| io::Error::other("Unknown file-set hit"))?;
        let file = &self.set.files[hit.file];
        let mut source = open_candidate(&file.path)?;
        file.revision.check(&source)?;
        let mut bytes = vec![0; hit.original.len()];
        if source.read_at(hit.offset, &mut bytes)? != bytes.len() || bytes != hit.original {
            return Err(io::Error::other("The previewed hit bytes changed"));
        }
        Ok((source, hit.offset))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::{HexSearchPattern, SearchCase, Utf16Alignment, formats::Endian};

    fn hex(input: &str) -> FileSetQuery {
        FileSetQuery::Bytes(
            SearchRequest::hex(&HexSearchPattern::parse(input).unwrap())
                .with_non_overlapping_forward_repeat(),
        )
    }

    fn finish(scan: &mut FileSetScan) {
        while scan.state() == ScanState::Running {
            scan.step();
        }
    }

    fn write(directory: &Path, name: &str, data: &[u8]) -> PathBuf {
        let path = directory.join(name);
        fs::write(&path, data).unwrap();
        path
    }

    #[test]
    fn reviews_mask_recursion_and_hard_link_identity_in_path_order() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("sub")).unwrap();
        write(root, "first.bin", b"ABC");
        let nested = write(root, "sub/second.bin", b"BCD");
        let alias = root.join("alias.bin");
        fs::hard_link(root.join("first.bin"), &alias).unwrap();
        write(root, ".hidden.bin", b"hidden");
        write(root, "skip.txt", b"skip");
        let mut selection = DirectorySelection {
            root: root.into(),
            mask: "*.bin".into(),
            recursive: true,
            include_hidden: false,
        };
        let set = FileSet::prepare(vec![alias.clone()], Some(&selection), || false).unwrap();
        assert_eq!(set.paths().collect::<Vec<_>>(), [&alias, &nested]);
        assert_eq!(set.issues().len(), 1);
        assert!(set.issues()[0].skipped_alias);
        let mut scan = FileSetScan::new(set, hex("4?"));
        finish(&mut scan);
        assert_eq!(scan.state(), ScanState::Complete);
        assert_eq!(scan.progress(), (2, 2));
        assert_eq!(scan.hits().len(), 6);

        selection.include_hidden = true;
        selection.recursive = false;
        let set = FileSet::prepare(vec![], Some(&selection), || false).unwrap();
        assert_eq!(
            set.paths().collect::<Vec<_>>(),
            [&root.join(".hidden.bin"), &alias]
        );
    }

    #[cfg(unix)]
    #[test]
    fn never_recurses_into_symlinks_or_opens_a_link_as_a_candidate() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let real = write(root, "real.bin", b"\xAA");
        let link = root.join("link.bin");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        std::os::unix::fs::symlink(root, root.join("loop")).unwrap();
        let selection = DirectorySelection {
            root: root.into(),
            mask: "*.bin".into(),
            recursive: true,
            include_hidden: true,
        };
        let set = FileSet::prepare(vec![], Some(&selection), || false).unwrap();
        assert_eq!(set.paths().collect::<Vec<_>>(), [&real]);
        assert_eq!(
            set.issues()
                .iter()
                .map(|issue| &issue.path)
                .collect::<Vec<_>>(),
            [&link]
        );
        let mut scan = FileSetScan::new(set, hex("AA"));
        finish(&mut scan);
        assert_eq!(scan.state(), ScanState::Partial);
        assert_eq!(scan.hits().len(), 1);
    }

    #[test]
    fn matches_the_single_file_engine_in_both_directions() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let ascii = write(root, "ascii.bin", b"ababa\x00ABA");
        let utf8 = write(root, "utf8.bin", "hiÉ É".as_bytes());
        let utf16 = write(root, "utf16.bin", b"\xFF\xFEA\x00a\x00");
        let asm = write(root, "x86.bin", b"\xCC\x90\x90\xCC");
        let paths = vec![utf16, asm, utf8, ascii];

        let queries = [
            hex("4?"),
            FileSetQuery::Bytes(SearchRequest::utf8("É".into(), SearchCase::Exact).unwrap()),
            FileSetQuery::Bytes(
                SearchRequest::utf16(
                    b"a\x00".to_vec(),
                    Endian::Little,
                    Utf16Alignment::Both,
                    SearchCase::AsciiInsensitive,
                )
                .unwrap(),
            ),
            FileSetQuery::Instructions {
                parts: InstructionSearchPart::parse_sequence("nop").unwrap(),
                mode: Some(DecodeMode::X86_32),
                step: InstructionSearchStep::Byte,
                direction: SearchDirection::Forward,
            },
        ];
        for query in &queries {
            let set = FileSet::prepare(paths.clone(), None, || false).unwrap();
            let mut scan = FileSetScan::new(set, query.clone());
            finish(&mut scan);
            assert!(scan.hits().len() >= 2, "{query:?}");
            let mut sorted = paths.clone();
            sorted.sort();
            let mut expected = Vec::new();
            for path in &sorted {
                let mut editor = Editor::new(Document::new(FileSource::open(path).unwrap()), true);
                let mut request = query.request(&mut editor).unwrap();
                // Check the forward stream using the normal adapter's repeat path.
                request.direction = SearchDirection::Forward;
                editor.start_search(request);
                loop {
                    match editor.step_search(1024).unwrap() {
                        Some(SearchProgress::Pending { .. }) => {}
                        Some(SearchProgress::Found(offset)) => {
                            expected.push((path.as_path(), offset));
                            if editor.repeat_search() != SearchRepeat::Started {
                                break;
                            }
                        }
                        _ => break,
                    }
                }
            }
            assert_eq!(
                scan.rows()
                    .map(|(path, hit)| (path, hit.offset))
                    .collect::<Vec<_>>(),
                expected
            );
        }

        let set = FileSet::prepare(vec![root.join("ascii.bin")], None, || false).unwrap();
        let FileSetQuery::Bytes(mut backward) = hex("61 62 61") else {
            unreachable!();
        };
        backward.direction = SearchDirection::Backward;
        let mut scan = FileSetScan::new(set, FileSetQuery::Bytes(backward));
        finish(&mut scan);
        assert_eq!(
            scan.hits()
                .iter()
                .map(|hit| hit.offset.get())
                .collect::<Vec<_>>(),
            [2, 0]
        );
    }

    #[test]
    fn reports_removed_and_replaced_paths_and_rejects_an_old_hit() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let removed = write(root, "removed.bin", b"\xAA");
        let replaced = write(root, "replaced.bin", b"\xAA");
        let kept = write(root, "kept.bin", b"\x00\xAA");
        let missing = root.join("missing.bin");
        let set = FileSet::prepare(
            vec![
                removed.clone(),
                replaced.clone(),
                kept.clone(),
                missing.clone(),
            ],
            None,
            || false,
        )
        .unwrap();
        fs::remove_file(&removed).unwrap();
        fs::rename(&replaced, root.join("moved.bin")).unwrap();
        write(root, "replaced.bin", b"\xAA");
        let mut scan = FileSetScan::new(set, hex("AA"));
        finish(&mut scan);
        assert_eq!(scan.state(), ScanState::Partial);
        assert_eq!(
            scan.issues().map(|issue| &issue.path).collect::<Vec<_>>(),
            [&missing, &removed, &replaced],
        );
        let (source, offset) = scan.open_hit(0).unwrap();
        assert_eq!(source.path(), &kept);
        assert_eq!(offset.get(), 1);
        drop(source);
        write(root, "kept.bin", b"\x00\xBB");
        assert!(scan.open_hit(0).is_err());
    }

    #[test]
    fn leaves_sources_untouched_when_canceled_or_hits_are_capped() {
        let temp = tempfile::tempdir().unwrap();
        let bytes = vec![0xAA; MAX_SEARCH_HITS + 1];
        let path = write(temp.path(), "dense.bin", &bytes);
        let canceled = FileSet::prepare(vec![path.clone()], None, || true).unwrap_err();
        assert_eq!(canceled.kind(), io::ErrorKind::Interrupted);
        let prepare = || FileSet::prepare(vec![path.clone()], None, || false).unwrap();
        let mut scan = FileSetScan::new(prepare(), hex("AA"));
        scan.step();
        scan.step();
        scan.cancel();
        scan.step();
        assert_eq!(scan.state(), ScanState::Canceled);
        assert_eq!(scan.hits().len(), 1);

        let mut scan = FileSetScan::new(prepare(), hex("AA"));
        finish(&mut scan);
        assert_eq!(scan.state(), ScanState::Partial);
        assert_eq!(scan.hits().len(), MAX_SEARCH_HITS);
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}
