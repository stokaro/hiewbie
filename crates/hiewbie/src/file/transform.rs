use super::*;

/// Open a bounded, regular text file containing Crypt settings.
pub fn read_transform_program(
    path: &Path,
) -> Result<hiewbie_core::transform::TransformSource, SaveError> {
    use hiewbie_core::transform::{MAX_TRANSFORM_SOURCE, TransformSource};

    let file = save_io("opening the Crypt program", open_regular(path))?;
    let mut buffer = String::new();
    save_io(
        "reading the Crypt program",
        file.take(MAX_TRANSFORM_SOURCE as u64 + 1)
            .read_to_string(&mut buffer),
    )?;
    TransformSource::load(&buffer).map_err(|error| SaveError::Document(error.into()))
}

pub fn write_new_transform_file(
    source: &FileSource,
    path: &Path,
    bytes: &[u8],
) -> Result<(), SaveError> {
    if bytes.is_empty() || bytes.len() > hiewbie_core::transform::MAX_TRANSFORM_BYTES {
        return Err(SaveError::Unsupported("Crypt output is empty or too large"));
    }
    let path = save_io("resolving the Crypt output path", std::path::absolute(path))?;
    let path = resolved_entry(&path)?;
    if resolved_entry(source.path()).is_ok_and(|source| source == path) {
        return Err(SaveError::Unsupported(
            "Choose an output path distinct from the open document",
        ));
    }
    let parent = path.parent().ok_or(SaveError::Unsupported(
        "Crypt output needs a parent directory",
    ))?;
    let mut temporary = save_io(
        "creating Crypt output",
        tempfile::Builder::new()
            .prefix(".hiewbie-crypt-")
            .tempfile_in(parent),
    )?;
    save_io("writing Crypt output", temporary.write_all(bytes))?;
    #[cfg(windows)]
    let temporary = normalize_temporary_attributes(temporary)?;
    save_io("syncing Crypt output", temporary.as_file().sync_all())?;
    save_io(
        "checking Crypt output",
        check_temporary_identity(&temporary),
    )?;
    save_io(
        "creating Crypt output without replacing another file",
        temporary
            .persist_noclobber(path)
            .map_err(|error| error.error),
    )?;
    Ok(())
}
