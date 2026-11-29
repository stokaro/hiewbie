use super::*;

/// Maximum encoded size of a single screen snapshot.
pub const MAX_SCREEN_BYTES: usize = 1024 * 1024;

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
                if output.handle == source.handle {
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
    pub fn write(self, text: &str, confirmed: bool) -> Result<(), SaveError> {
        if text.is_empty() || text.len() > MAX_SCREEN_BYTES {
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
        save_io(
            "writing the screen output",
            temporary.write_all(text.as_bytes()),
        )?;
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
            commit_temporary(temporary, &self.path)?;
        } else {
            save_io(
                "creating the screen output without replacing another file",
                temporary
                    .persist_noclobber(&self.path)
                    .map_err(|error| error.error),
            )?;
        }
        Ok(())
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
