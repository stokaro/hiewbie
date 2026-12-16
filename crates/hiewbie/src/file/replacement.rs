//! Reviewed, recoverable native replacements. The commit boundary belongs to
//! each file's SaveJob. The batch tracks those independent outcomes.

use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    io,
    path::{Path, PathBuf},
};

use hiewbie_core::{ByteSource, Document, FileOffset};

use super::{
    FileSource, Publication, PublicationPhase, SaveCommit, SaveError, SaveJob, SaveStart,
    UnverifiedMetadata,
    multi_search::{FileSetScan, ScanState, SourceStamp, open_candidate},
};

pub const MAX_REPLACEMENT_BYTES: usize = 4096;
const MAX_TARGET_HITS: usize = 256;
const COMPARE_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Outcome {
    Pending,
    Unchanged,
    Applied,
    Failed(String),
    PublishedWithWarning(String),
}

impl Outcome {
    fn retryable(&self) -> bool {
        matches!(self, Self::Pending | Self::Failed(_))
    }
}

#[derive(Debug)]
pub struct MatchEdit {
    pub offset: FileOffset,
    pub original: Vec<u8>,
    pub included: bool,
    pub overlaps: bool,
}

#[derive(Debug)]
pub struct Target {
    pub path: PathBuf,
    pub hits: Vec<MatchEdit>,
    pub outcome: Outcome,
    pub blocked: Option<String>,
    metadata_risk: Option<UnverifiedMetadata>,
    stamp: SourceStamp,
    backup_path: PathBuf,
    backed_up: bool,
}

impl Target {
    pub fn backup(&self) -> Option<&Path> {
        self.backed_up.then_some(self.backup_path.as_path())
    }

    pub fn matches_source(&self, source: &SourceStamp) -> bool {
        self.stamp.same_file(source)
    }

    pub fn can_change_inclusion(&self) -> bool {
        self.blocked.is_none() && self.outcome.retryable()
    }

    pub fn set_included(&mut self, hit: usize) {
        if self.can_change_inclusion()
            && let Some(edit) = self.hits.get_mut(hit)
            && !edit.overlaps
        {
            edit.included = !edit.included;
        }
    }

    pub fn toggle_file(&mut self) {
        if self.can_change_inclusion() {
            let include = !self.hits.iter().any(|edit| edit.included);
            self.hits
                .iter_mut()
                .filter(|edit| !edit.overlaps)
                .for_each(|edit| edit.included = include);
        }
    }

    fn eligible(&self) -> bool {
        self.can_change_inclusion() && self.hits.iter().any(|edit| edit.included)
    }
}

pub struct Applied {
    pub staged: Document<FileSource>,
    pub saved: FileSource,
}

pub struct ReplacementBatch {
    pub files: Vec<Target>,
    pub replacement: Vec<u8>,
}

impl ReplacementBatch {
    pub fn review(
        scan: &FileSetScan,
        replacement: Vec<u8>,
        active_edit: Option<&SourceStamp>,
        read_only: bool,
    ) -> Result<Self, SaveError> {
        if scan.state() != ScanState::Complete {
            return Err(SaveError::Unsupported(
                "Review replacements only after a complete file-set scan",
            ));
        }
        if scan.hits().is_empty() {
            return Err(SaveError::Unsupported("The query found no matches"));
        }
        if replacement.len() > MAX_REPLACEMENT_BYTES {
            return Err(SaveError::Unsupported("Replacement exceeds 4096 bytes"));
        }
        let mut grouped: BTreeMap<&Path, (&SourceStamp, Vec<MatchEdit>)> = BTreeMap::new();
        for (path, stamp, hit) in scan.candidates() {
            let (_, edits) = grouped.entry(path).or_insert_with(|| (stamp, Vec::new()));
            edits.push(MatchEdit {
                offset: hit.offset,
                original: hit.original.clone(),
                overlaps: false,
                included: true,
            });
        }
        let mut files = Vec::with_capacity(grouped.len());
        for (path, (stamp, mut hits)) in grouped {
            hits.sort_unstable_by_key(|hit| hit.offset);
            let mut end = 0;
            let mut eligible = 0;
            for hit in &mut hits {
                let start = hit.offset.get();
                if start < end {
                    hit.overlaps = true;
                    hit.included = false;
                } else {
                    end = start
                        .checked_add(hit.original.len() as u64)
                        .ok_or(SaveError::Unsupported("A replacement range overflows"))?;
                    eligible += 1;
                }
            }
            let backup_path = recovery_path(path)?;
            let mut metadata_risk = None;
            let blocked = if read_only {
                Some("The editor was opened read-only".into())
            } else if active_edit.is_some_and(|active| active.same_file(stamp)) {
                Some("Finish the pending edit before replacing this file".into())
            } else if eligible > MAX_TARGET_HITS {
                Some("This file exceeds 256 eligible replacement ranges".into())
            } else {
                check_target(path, stamp)
                    .and_then(|(_, risk)| {
                        metadata_risk = risk;
                        require_unused_backup(&backup_path)
                    })
                    .err()
                    .map(|error| error.to_string())
            };
            files.push(Target {
                path: path.into(),
                hits,
                outcome: Outcome::Pending,
                blocked,
                metadata_risk,
                stamp: stamp.clone(),
                backup_path,
                backed_up: false,
            });
        }
        Ok(Self { files, replacement })
    }

    /// Only included, writable targets participate in the final confirmation.
    pub fn metadata_risk(&self) -> Option<UnverifiedMetadata> {
        self.files
            .iter()
            .filter(|target| target.eligible())
            .find_map(|target| target.metadata_risk)
    }

    pub fn next_file(&self, start: usize) -> Option<usize> {
        self.files
            .iter()
            .enumerate()
            .skip(start)
            .find_map(|(index, file)| file.eligible().then_some(index))
    }

    pub fn apply_file(&mut self, index: usize, publication: &Publication) -> Option<Applied> {
        let file = self.files.get_mut(index)?;
        if !file.eligible() {
            return None;
        }
        match apply(file, &self.replacement, publication) {
            Ok(Some(applied)) => {
                file.outcome = Outcome::Applied;
                Some(applied)
            }
            Ok(None) => {
                file.outcome = Outcome::Unchanged;
                None
            }
            Err(SaveError::Canceled) => None,
            Err(error) => {
                file.outcome = if publication.phase() == PublicationPhase::Published
                    || matches!(
                        error,
                        SaveError::ReplacedButRefreshFailed(_)
                            | SaveError::ReplacedButRecoveryCleanupFailed(_)
                    ) {
                    Outcome::PublishedWithWarning(error.to_string())
                } else {
                    Outcome::Failed(error.to_string())
                };
                None
            }
        }
    }
}

fn recovery_path(path: &Path) -> Result<PathBuf, SaveError> {
    let name = path.file_name().ok_or(SaveError::Unsupported(
        "Replacement target needs a filename",
    ))?;
    let mut backup = OsString::from(".");
    backup.push(name);
    backup.push(OsStr::new(".hiewbie-replace-backup"));
    Ok(path.with_file_name(backup))
}

fn require_unused_backup(path: &Path) -> Result<(), SaveError> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
        Ok(_) => Err(SaveError::Unsupported(
            "A recovery copy already exists beside this file",
        )),
    }
}

fn check_target(
    path: &Path,
    stamp: &SourceStamp,
) -> Result<(FileSource, Option<UnverifiedMetadata>), SaveError> {
    let source = open_candidate(path)?;
    stamp.check(&source)?;
    let metadata = source.check_save_policy()?;
    let snapshot = super::save_metadata::ReplacementMetadata::capture(&source, &metadata)?;
    Ok((source, snapshot.unverified()))
}

fn apply(
    file: &mut Target,
    replacement: &[u8],
    publication: &Publication,
) -> Result<Option<Applied>, SaveError> {
    publication.check_canceled()?;
    let (mut source, _) = check_target(&file.path, &file.stamp)?;
    let mut observed = Vec::new();
    for hit in file.hits.iter().filter(|hit| hit.included) {
        publication.check_canceled()?;
        observed.resize(hit.original.len(), 0);
        if source.read_at(hit.offset, &mut observed)? != observed.len() || observed != hit.original
        {
            return Err(SaveError::Unsupported(
                "The previewed original bytes changed",
            ));
        }
    }

    let mut staged = Document::new(source);
    // Higher offsets first leave every lower original coordinate unchanged.
    for hit in file.hits.iter().rev().filter(|hit| hit.included) {
        publication.check_canceled()?;
        staged.replace_literal(hit.offset, hit.original.len() as u64, replacement)?;
    }

    if !staged.is_dirty() {
        return Ok(None);
    }
    // Loss of visibility since review requires a new review, even if a
    // different target in this batch already carried a warning.
    let mut job = match SaveJob::begin_with_metadata_check(&staged, false, |risk| {
        file.metadata_risk == Some(risk)
    })? {
        SaveStart::Staging(job) => job,
        SaveStart::Unchanged(_) => return Ok(None),
    };
    make_backup(file, publication)?;
    while !job.is_staged() {
        publication.check_canceled()?;
        job.step(&mut staged)?;
    }
    match job.commit_with_publication(&staged, publication, || {})? {
        SaveCommit::Replacement(saved) => Ok(Some(Applied { staged, saved })),
        SaveCommit::Copy(_) | SaveCommit::Device(_) => {
            Err(SaveError::Unsupported("expected a file replacement"))
        }
    }
}

fn make_backup(file: &mut Target, publication: &Publication) -> Result<(), SaveError> {
    let (source, _) = check_target(&file.path, &file.stamp)?;
    if file.backed_up {
        check_backup(source, &file.backup_path, publication)?;
    } else {
        let mut original = Document::new(source);
        let mut backup = SaveJob::begin_copy(&original, &file.backup_path, false)?;
        while !backup.is_staged() {
            publication.check_canceled()?;
            backup.step(&mut original)?;
        }
        publication.check_canceled()?;
        let SaveCommit::Copy(_) = backup.commit(&original)? else {
            return Err(SaveError::Unsupported(
                "A backup save returned a replacement",
            ));
        };
        file.backed_up = true;
    }
    super::save_io(
        "syncing the recovery copy directory",
        super::recovery::sync_directory(&file.backup_path),
    )
}

/// A retry reuses the copy of the canceled or failed attempt if it still holds
/// the original bytes. Timestamps cannot tell: FreeBSD UFS advances the change
/// time of a published copy later, when it finishes the link bookkeeping.
fn check_backup(
    mut original: FileSource,
    backup: &Path,
    publication: &Publication,
) -> Result<(), SaveError> {
    const CHANGED: SaveError =
        SaveError::Unsupported("The recovery copy no longer matches this file");
    let mut backup = open_candidate(backup)?;
    let len = original.len();
    if backup.len() != len {
        return Err(CHANGED);
    }
    let (mut expected, mut copied) = (Vec::new(), Vec::new());
    let mut offset = 0;
    while offset < len {
        publication.check_canceled()?;
        let count = (len - offset).min(COMPARE_BYTES as u64) as usize;
        expected.resize(count, 0);
        copied.resize(count, 0);
        if original.read_at(FileOffset::new(offset), &mut expected)? != count
            || backup.read_at(FileOffset::new(offset), &mut copied)? != count
            || expected != copied
        {
            return Err(CHANGED);
        }
        offset += count as u64;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{
        multi_search::{FileSet, FileSetQuery},
        save_faults::{Fault, with_fault},
    };
    use hiewbie_core::{SearchDirection, SearchRequest};

    fn setup(
        values: &[&[u8]],
        needle: &[u8],
        backward: bool,
    ) -> (tempfile::TempDir, Vec<PathBuf>, FileSetScan) {
        let dir = tempfile::tempdir().unwrap();
        let paths: Vec<_> = values
            .iter()
            .enumerate()
            .map(|(index, bytes)| {
                let path = dir.path().join(format!("{index}.bin"));
                std::fs::write(&path, bytes).unwrap();
                path
            })
            .collect();
        let set = FileSet::prepare(paths.clone(), None, || false).unwrap();
        let mut request = SearchRequest::bytes(needle.to_vec())
            .unwrap()
            .with_non_overlapping_forward_repeat();
        if backward {
            request.direction = SearchDirection::Backward;
        }
        let mut scan = FileSetScan::new(set, FileSetQuery::Bytes(request));
        while scan.state() == ScanState::Running {
            scan.step();
        }
        assert_eq!(scan.state(), ScanState::Complete);
        (dir, paths, scan)
    }

    #[test]
    fn metadata_risk_tracks_only_included_writable_targets() {
        let (_dir, _, scan) = setup(&[b"abc", b"abc"], b"a", false);
        let mut batch = ReplacementBatch::review(&scan, b"x".to_vec(), None, false).unwrap();
        let risk = UnverifiedMetadata::WindowsAudit;
        batch.files[0].metadata_risk = Some(risk);
        batch.files[1].metadata_risk = None;
        assert_eq!(batch.metadata_risk(), Some(risk));
        batch.files[0].toggle_file();
        assert_eq!(batch.metadata_risk(), None);
        batch.files[0].toggle_file();
        batch.files[0].blocked = Some("unavailable".into());
        assert_eq!(batch.metadata_risk(), None);
    }

    #[test]
    fn keeps_earliest_overlap_and_replaces_descending_for_both_size_changes() {
        for (replacement, expected) in [
            (b"X".as_slice(), b"Xba-X".as_slice()),
            (b"LONG".as_slice(), b"LONGba-LONG".as_slice()),
            (b"".as_slice(), b"ba-".as_slice()),
        ] {
            let (_dir, paths, scan) = setup(&[b"ababa-aba"], b"aba", true);
            let mut batch =
                ReplacementBatch::review(&scan, replacement.to_vec(), None, false).unwrap();
            assert_eq!(std::fs::read(&paths[0]).unwrap(), b"ababa-aba");
            assert!(batch.files[0].hits[1].overlaps);
            assert!(!batch.files[0].hits[1].included);
            assert!(batch.apply_file(0, &Publication::default()).is_some());
            assert_eq!(std::fs::read(&paths[0]).unwrap(), expected);
            assert_eq!(
                std::fs::read(batch.files[0].backup().unwrap()).unwrap(),
                b"ababa-aba"
            );
            assert_eq!(batch.next_file(0), None);
            assert!(batch.apply_file(0, &Publication::default()).is_none());
        }
    }

    #[test]
    fn honors_hit_file_and_read_only_exclusions() {
        let (_dir, paths, scan) = setup(&[b"a.a", b"a", b"a"], b"a", false);
        let active = SourceStamp::capture(&FileSource::open(&paths[2]).unwrap()).unwrap();
        let mut batch =
            ReplacementBatch::review(&scan, b"aa".to_vec(), Some(&active), false).unwrap();
        batch.files[0].set_included(0);
        batch.files[1].toggle_file();
        assert_eq!(batch.next_file(0), Some(0));
        assert_eq!(batch.next_file(1), None);
        assert!(batch.files[2].blocked.is_some());
        assert!(batch.apply_file(1, &Publication::default()).is_none());
        assert!(batch.apply_file(0, &Publication::default()).is_some());
        assert_eq!(std::fs::read(&paths[0]).unwrap(), b"a.aa");
        assert_eq!(std::fs::read(&paths[1]).unwrap(), b"a");
        assert_eq!(std::fs::read(&paths[2]).unwrap(), b"a");
        let read_only = ReplacementBatch::review(&scan, b"x".to_vec(), None, true).unwrap();
        assert!(read_only.next_file(0).is_none());
    }

    #[test]
    fn fault_at_each_file_boundary_preserves_exact_outcomes_and_retries_once() {
        for failure in 0..3 {
            let (_dir, paths, scan) = setup(&[b"a", b"a", b"a"], b"a", false);
            let mut batch = ReplacementBatch::review(&scan, b"aa".to_vec(), None, false).unwrap();
            for index in 0..failure {
                assert!(batch.apply_file(index, &Publication::default()).is_some());
            }
            assert!(
                with_fault(Fault::StageCreate, || batch
                    .apply_file(failure, &Publication::default()))
                .is_none()
            );
            assert!(matches!(batch.files[failure].outcome, Outcome::Failed(_)));
            for (index, path) in paths.iter().enumerate() {
                if index < failure {
                    assert_eq!(std::fs::read(path).unwrap(), b"aa");
                    assert_eq!(
                        std::fs::read(batch.files[index].backup().unwrap()).unwrap(),
                        b"a"
                    );
                } else {
                    assert_eq!(std::fs::read(path).unwrap(), b"a");
                    if index > failure {
                        assert_eq!(batch.files[index].outcome, Outcome::Pending);
                    }
                }
            }
            assert_eq!(batch.next_file(0), Some(failure));
            let mut start = 0;
            while let Some(index) = batch.next_file(start) {
                assert!(batch.apply_file(index, &Publication::default()).is_some());
                start = index + 1;
            }
            assert!(
                paths
                    .iter()
                    .all(|path| std::fs::read(path).unwrap() == b"aa")
            );
            assert!(batch.next_file(0).is_none());
        }
    }

    #[test]
    fn cancellation_and_stale_identity_prevent_publication() {
        let (_dir, paths, scan) = setup(&[b"a", b"a"], b"a", false);
        let mut batch = ReplacementBatch::review(&scan, b"aa".to_vec(), None, false).unwrap();
        assert!(batch.apply_file(0, &Publication::default()).is_some());
        let publication = Publication::default();
        assert!(publication.cancel());
        assert!(batch.apply_file(1, &publication).is_none());
        assert_eq!(batch.files[1].outcome, Outcome::Pending);
        assert_eq!(std::fs::read(&paths[1]).unwrap(), b"a");
        std::fs::rename(&paths[1], paths[1].with_extension("old")).unwrap();
        std::fs::write(&paths[1], b"a").unwrap();
        assert!(batch.apply_file(1, &Publication::default()).is_none());
        assert!(matches!(batch.files[1].outcome, Outcome::Failed(_)));
        assert_eq!(std::fs::read(&paths[1]).unwrap(), b"a");
        assert!(batch.files[1].backup().is_none());
    }

    #[test]
    fn cancellation_after_backup_preserves_prior_commits_and_reuses_the_backup_on_retry() {
        let (_dir, paths, scan) = setup(&[b"a", b"a"], b"a", false);
        let mut batch = ReplacementBatch::review(&scan, b"aa".to_vec(), None, false).unwrap();
        assert!(batch.apply_file(0, &Publication::default()).is_some());

        let publication = Publication::default();
        assert!(
            with_fault(Fault::CancelBeforeRename, || batch
                .apply_file(1, &publication))
            .is_none()
        );
        assert_eq!(batch.files[0].outcome, Outcome::Applied);
        assert_eq!(batch.files[1].outcome, Outcome::Pending);
        assert_eq!(std::fs::read(&paths[0]).unwrap(), b"aa");
        assert_eq!(std::fs::read(&paths[1]).unwrap(), b"a");
        let backup = batch.files[1].backup().unwrap().to_path_buf();
        assert_eq!(std::fs::read(&backup).unwrap(), b"a");

        // A copy with other bytes must not pass for the original.
        for changed in [b"b".as_slice(), b"aa"] {
            std::fs::write(&backup, changed).unwrap();
            assert!(batch.apply_file(1, &Publication::default()).is_none());
            assert_eq!(
                batch.files[1].outcome,
                Outcome::Failed(
                    "save refused: The recovery copy no longer matches this file".into()
                )
            );
            assert_eq!(std::fs::read(&backup).unwrap(), changed);
            assert_eq!(std::fs::read(&paths[1]).unwrap(), b"a");
        }

        // Writing the bytes again moves both timestamps, as UFS does with the
        // change time on its own. The copy still holds the original.
        std::fs::write(&backup, b"a").unwrap();
        assert_eq!(batch.next_file(0), Some(1));
        assert!(
            batch.apply_file(1, &Publication::default()).is_some(),
            "{:?}",
            batch.files[1].outcome
        );
        assert_eq!(std::fs::read(&backup).unwrap(), b"a");
        assert_eq!(std::fs::read(&paths[1]).unwrap(), b"aa");
        assert!(batch.next_file(0).is_none());
    }

    #[test]
    fn once_published_a_verification_warning_can_never_retry_the_file() {
        let (_dir, paths, scan) = setup(&[b"a"], b"a", false);
        let mut batch = ReplacementBatch::review(&scan, b"aa".to_vec(), None, false).unwrap();
        assert!(
            with_fault(Fault::ReplacedSync, || batch
                .apply_file(0, &Publication::default()))
            .is_none()
        );
        assert!(matches!(
            batch.files[0].outcome,
            Outcome::PublishedWithWarning(_)
        ));
        assert_eq!(std::fs::read(&paths[0]).unwrap(), b"aa");
        assert_eq!(
            std::fs::read(batch.files[0].backup().unwrap()).unwrap(),
            b"a"
        );
        assert!(batch.apply_file(0, &Publication::default()).is_none());
        assert_eq!(std::fs::read(&paths[0]).unwrap(), b"aa");
    }
}
