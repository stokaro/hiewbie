use hiewbie_core::patch::{PatchEncoder, PatchPlan, PatchProgress, PatchStage};

use super::*;

/// A cancellable patch export over one captured logical document revision.
///
/// The encoder writes only to a private sibling temporary. Dropping the
/// operation, or any failure before commit, removes that temporary without
/// saving the source or modifying an existing destination. The filesystem
/// replacement guarantees and metadata limits match ordinary document saves.
pub struct PatchExport {
    destination: PathBuf,
    previous: Option<FileSource>,
    temporary: Option<tempfile::NamedTempFile>,
    encoder: PatchEncoder,
    staged: bool,
}

impl PatchExport {
    /// Prepare an export. `Ok(None)` requests explicit confirmation before
    /// replacing an existing output. The document itself is always read-only
    /// to this operation, regardless of the editor's write capability.
    pub fn begin(
        document: &Document<FileSource>,
        plan: PatchPlan,
        path: &Path,
        replace_existing: bool,
    ) -> Result<Option<Self>, SaveError> {
        plan.validate(document)?;
        save_io(
            "checking the patch source",
            document.source().check_unchanged(),
        )?;
        let destination = save_io("resolving the patch output path", std::path::absolute(path))?;
        let previous = match fs::symlink_metadata(&destination) {
            Ok(entry) if !entry.is_file() => {
                return Err(SaveError::Unsupported(
                    "patch export requires a regular output path",
                ));
            }
            Ok(_) => {
                let output = save_io(
                    "opening the existing patch output",
                    FileSource::open(&destination),
                )?;
                if output.regular()?.handle == document.source().regular()?.handle {
                    return Err(SaveError::Unsupported(
                        "choose a patch output distinct from the open document",
                    ));
                }
                Some(output)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return save_io("checking the patch output path", Err(error)),
        };
        if previous.is_some() && !replace_existing {
            return Ok(None);
        }
        let metadata = previous
            .as_ref()
            .map(FileSource::check_save_policy)
            .transpose()?;
        let parent = destination.parent().ok_or(SaveError::Unsupported(
            "patch output has no parent directory",
        ))?;
        let temporary = save_io(
            "creating the temporary patch output",
            tempfile::Builder::new()
                .prefix(".hiewbie-patch-")
                .tempfile_in(parent),
        )?;
        if let Some(metadata) = &metadata {
            check_replacement_owner(&temporary, metadata)?;
        }
        Ok(Some(Self {
            destination,
            previous,
            temporary: Some(temporary),
            encoder: PatchEncoder::new(plan),
            staged: false,
        }))
    }

    /// Advance one bounded encoder step. The final stage leaves one event-loop
    /// tick for cancellation before the subsequent commit. `Complete` means
    /// the named destination has actually been published.
    pub fn step(
        &mut self,
        document: &mut Document<FileSource>,
    ) -> Result<PatchProgress, SaveError> {
        let result = self.advance(document);
        if result.is_err() {
            // A partial write cannot be retried at an unknown stream position.
            // Removing the staging file also makes a failed operation terminal.
            self.temporary = None;
        }
        result
    }

    fn advance(&mut self, document: &mut Document<FileSource>) -> Result<PatchProgress, SaveError> {
        if self.temporary.is_none() {
            return Err(SaveError::Unsupported(
                "this patch export has already finished",
            ));
        }
        if self.is_staged() {
            self.commit(document, &Publication::default())?;
            return Ok(PatchProgress::Complete);
        }
        self.encoder.plan().validate(document)?;
        save_io(
            "checking the patch source during export",
            document.source().check_unchanged(),
        )?;
        let temporary = self.temporary.as_mut().ok_or(SaveError::Unsupported(
            "patch export has no temporary output",
        ))?;
        let progress = self.encoder.step(document, temporary.as_file_mut())?;
        if progress == PatchProgress::Complete {
            self.staged = true;
            return Ok(PatchProgress::Progress {
                stage: PatchStage::TargetHash,
                completed: self.encoder.plan().target_len(),
                total: self.encoder.plan().target_len(),
            });
        }
        Ok(progress)
    }

    pub const fn work_progress(&self) -> (u128, u128) {
        self.encoder.work_progress()
    }

    /// The temporary contains the complete patch and has not been published.
    pub fn is_staged(&self) -> bool {
        self.staged && self.temporary.is_some()
    }

    /// Publish a completed stage against the same logical document revision.
    pub fn publish(self, document: &Document<FileSource>) -> Result<(), SaveError> {
        self.publish_with_publication(document, &Publication::default())
    }

    /// Notify the caller after publishing the output entry.
    pub fn publish_with_publication(
        mut self,
        document: &Document<FileSource>,
        publication: &Publication,
    ) -> Result<(), SaveError> {
        if !self.is_staged() {
            return Err(SaveError::Unsupported("patch export is not fully staged"));
        }
        self.commit(document, publication)
    }

    fn commit(
        &mut self,
        document: &Document<FileSource>,
        publication: &Publication,
    ) -> Result<(), SaveError> {
        self.encoder.plan().validate(document)?;
        save_io(
            "checking the patch source during export",
            document.source().check_unchanged(),
        )?;
        let temporary = self.temporary.take().ok_or(SaveError::Unsupported(
            "patch export has no temporary output",
        ))?;
        publication.check_canceled()?;
        if let Some(previous) = &self.previous {
            let metadata = previous.check_save_policy()?;
            save_io(
                "preserving patch output permissions",
                temporary.as_file().set_permissions(metadata.permissions()),
            )?;
        }
        #[cfg(windows)]
        let temporary = normalize_temporary_attributes(temporary)?;
        save_io(
            "syncing the temporary patch output",
            temporary.as_file().sync_all(),
        )?;
        save_io(
            "checking the patch source before commit",
            document.source().check_unchanged(),
        )?;
        save_io(
            "checking the temporary patch output",
            check_temporary_identity(&temporary),
        )?;
        if let Some(previous) = &self.previous {
            previous.check_save_policy()?;
            publication.perform(|| commit_temporary(temporary, &self.destination))?;
        } else {
            publication.perform(|| {
                save_io(
                    "creating the patch output without replacing another file",
                    temporary
                        .persist_noclobber(&self.destination)
                        .map_err(|error| error.error),
                )
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn staged_export() -> (tempfile::TempDir, Document<FileSource>, PatchExport) {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.bin");
        let output = directory.path().join("patch.jsonl");
        fs::write(&source, b"ABCD").unwrap();
        fs::write(&output, b"previous patch").unwrap();
        let mut document = Document::new(FileSource::open(&source).unwrap());
        document.overwrite(FileOffset::new(1), b"Z").unwrap();
        let mut export =
            PatchExport::begin(&document, PatchPlan::new(&document).unwrap(), &output, true)
                .unwrap()
                .unwrap();
        for _ in 0..100 {
            assert_ne!(export.step(&mut document).unwrap(), PatchProgress::Complete);
            if export.staged {
                assert_eq!(fs::read(&output).unwrap(), b"previous patch");
                return (directory, document, export);
            }
        }
        panic!("small fixture did not finish staging");
    }

    #[test]
    fn a_fully_staged_patch_can_be_canceled_before_publication() {
        let (directory, mut document, export) = staged_export();
        let generation = document.generation();
        let publication = Publication::default();
        assert!(publication.cancel());
        assert!(matches!(
            export.publish_with_publication(&document, &publication),
            Err(SaveError::Canceled)
        ));
        assert_eq!(
            fs::read(directory.path().join("patch.jsonl")).unwrap(),
            b"previous patch"
        );
        assert_eq!(
            fs::read(directory.path().join("source.bin")).unwrap(),
            b"ABCD"
        );
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
        assert_eq!(document.generation(), generation);
        assert!(document.undo().unwrap());
        assert!(!document.is_dirty());
    }

    #[test]
    fn commit_revalidates_the_exact_document_even_after_staging_finishes() {
        let (directory, document, export) = staged_export();
        let source = directory.path().join("source.bin");
        let mut replacement = Document::new(FileSource::open(&source).unwrap());
        replacement.overwrite(FileOffset::new(1), b"Z").unwrap();
        assert_eq!(replacement.generation(), document.generation());
        assert!(export.publish(&replacement).is_err());
        assert_eq!(
            fs::read(directory.path().join("patch.jsonl")).unwrap(),
            b"previous patch"
        );
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    }

    #[test]
    fn a_replaced_staging_path_is_never_published_as_the_patch() {
        let (directory, mut document, mut export) = staged_export();
        let staged = export.temporary.as_ref().unwrap().path();
        fs::remove_file(staged).unwrap();
        fs::write(staged, b"unexpected replacement").unwrap();
        assert!(export.step(&mut document).is_err());
        assert_eq!(
            fs::read(directory.path().join("patch.jsonl")).unwrap(),
            b"previous patch"
        );
        assert_eq!(
            fs::read(directory.path().join("source.bin")).unwrap(),
            b"ABCD"
        );
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    }
}
