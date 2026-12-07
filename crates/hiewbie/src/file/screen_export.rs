use super::*;

pub use hiewbie_core::screen::MAX_SCREEN_BYTES;

/// A resolved destination bound to the file seen when the user submitted it.
#[derive(Debug)]
pub struct ScreenDestination {
    path: PathBuf,
    previous: Option<FileSource>,
}

impl ScreenDestination {
    pub fn prepare(source: &FileSource, path: &Path) -> Result<Self, SaveError> {
        let path = save_io("resolving the output path", std::path::absolute(path))?;
        let path = resolved_entry(&path)?;
        if resolved_entry(source.path()).is_ok_and(|source| source == path) {
            return Err(SaveError::Unsupported(
                "choose an output file distinct from the open document",
            ));
        }

        let previous = match fs::symlink_metadata(&path) {
            Ok(entry) if !entry.is_file() => {
                return Err(SaveError::Unsupported(
                    "screen export requires a regular output path",
                ));
            }
            Ok(_) => {
                let output = save_io(
                    "opening the existing screen output",
                    FileSource::open(&path),
                )?;
                let output_handle = &output.regular()?.handle;
                if source
                    .regular()
                    .is_ok_and(|regular| *output_handle == regular.handle)
                {
                    return Err(SaveError::Unsupported(
                        "choose an output file distinct from the open document",
                    ));
                }
                output.check_save_policy()?;
                Some(output)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return save_io("checking the screen output path", Err(error)),
        };
        Ok(Self { path, previous })
    }

    pub fn requires_confirmation(&self) -> bool {
        self.previous.is_some()
    }

    /// Save through a sibling temporary file. A file created after preparation
    /// remains untouched. Existing outputs must still be the confirmed file.
    pub fn write(self, output: impl AsRef<[u8]>, confirmed: bool) -> Result<(), SaveError> {
        self.write_with_publication(output, confirmed, &Publication::default())
    }

    pub fn write_with_publication(
        self,
        output: impl AsRef<[u8]>,
        confirmed: bool,
        publication: &Publication,
    ) -> Result<(), SaveError> {
        publication.check_canceled()?;
        let output = output.as_ref();
        if output.is_empty() || output.len() > MAX_SCREEN_BYTES {
            return Err(SaveError::Unsupported(
                "screen output is empty or too large",
            ));
        }
        if self.requires_confirmation() && !confirmed {
            return Err(SaveError::Unsupported(
                "confirm replacement of the existing screen output",
            ));
        }
        let parent = self
            .path
            .parent()
            .ok_or(SaveError::Unsupported("output path has no parent"))?;
        let mut temporary = save_io(
            "creating the temporary screen output",
            tempfile::Builder::new()
                .prefix(".hiewbie-screen-")
                .tempfile_in(parent),
        )?;
        save_io("writing the screen output", temporary.write_all(output))?;
        if let Some(previous) = &self.previous {
            let metadata = previous.check_save_policy()?;
            check_replacement_owner(&temporary, &metadata)?;
            save_io(
                "preserving the output file permissions",
                temporary.as_file().set_permissions(metadata.permissions()),
            )?;
        }
        #[cfg(windows)]
        let temporary = normalize_temporary_attributes(temporary)?;
        save_io("syncing the screen output", temporary.as_file().sync_all())?;
        save_io(
            "checking the temporary screen output",
            check_temporary_identity(&temporary),
        )?;
        if let Some(previous) = &self.previous {
            previous.check_save_policy()?;
            publication.perform(|| commit_temporary(temporary, &self.path))?;
        } else {
            publication.perform(|| {
                save_io(
                    "creating the screen output without replacing another file",
                    temporary
                        .persist_noclobber(&self.path)
                        .map_err(|error| error.error),
                )
            })?;
        }
        Ok(())
    }
}
