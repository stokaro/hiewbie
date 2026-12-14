use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use tempfile::NamedTempFile;

use crate::{RuntimeError, error};

pub(crate) fn require_hxe(path: &Path) -> Result<(), RuntimeError> {
    if path
        .extension()
        .is_some_and(|suffix| suffix.eq_ignore_ascii_case("hxe"))
    {
        Ok(())
    } else {
        Err(error(format!(
            "{}: extension artifacts use the .hxe suffix",
            path.display()
        )))
    }
}

pub(crate) fn require_output_directory(path: &Path) -> Result<(), RuntimeError> {
    // Drop trailing separators / `.` so a supplied `link/` cannot make lstat
    // follow the final symlink. Ancestors may legitimately be symlinks.
    let path: std::path::PathBuf = path.components().collect();
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(error(format!(
            "{}: refusing a symlink output directory",
            path.display()
        ))),
        Ok(metadata) if !metadata.is_dir() => Err(error(format!(
            "{}: output directory is not a directory",
            path.display()
        ))),
        Ok(_) => Ok(()),
        Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(cause) => Err(error(format!("{}: {cause}", path.display()))),
    }
}

pub(crate) fn open_regular(path: &Path) -> Result<File, RuntimeError> {
    // Check before opening so ordinary FIFOs and devices cannot block a command.
    // Recheck the opened handle as well, rather than relying on path metadata.
    let metadata =
        fs::metadata(path).map_err(|cause| error(format!("{}: {cause}", path.display())))?;
    if !metadata.is_file() {
        return Err(error(format!(
            "{}: expected a regular file",
            path.display()
        )));
    }
    let file = File::open(path).map_err(|cause| error(format!("{}: {cause}", path.display())))?;
    if !file
        .metadata()
        .map_err(|cause| error(format!("{}: {cause}", path.display())))?
        .is_file()
    {
        return Err(error(format!(
            "{}: expected a regular file",
            path.display()
        )));
    }
    Ok(file)
}

pub(crate) fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, RuntimeError> {
    let file = open_regular(path)?;
    if file
        .metadata()
        .map_err(|cause| error(format!("{}: {cause}", path.display())))?
        .len()
        > limit as u64
    {
        return Err(error(format!(
            "{} exceeds the {limit}-byte limit",
            path.display()
        )));
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|cause| error(format!("{}: {cause}", path.display())))?;
    if bytes.len() > limit {
        return Err(error(format!(
            "{} exceeds the {limit}-byte limit",
            path.display()
        )));
    }
    Ok(bytes)
}

pub(crate) fn preflight(output: &Path, inputs: &[&Path], force: bool) -> Result<(), RuntimeError> {
    let metadata = match fs::symlink_metadata(output) {
        Ok(metadata) => metadata,
        Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(cause) => return Err(error(format!("{}: {cause}", output.display()))),
    };
    if metadata.file_type().is_symlink() {
        return Err(error(format!(
            "{}: refusing a symlink destination",
            output.display()
        )));
    }
    if !metadata.is_file() {
        return Err(error(format!(
            "{}: destination is not a regular file",
            output.display()
        )));
    }
    for input in inputs {
        let same = same_file::is_same_file(input, output).map_err(|cause| {
            error(format!(
                "{}: cannot compare input {}: {cause}",
                output.display(),
                input.display()
            ))
        })?;
        if same {
            return Err(error(format!(
                "{}: destination aliases input {}",
                output.display(),
                input.display()
            )));
        }
    }
    if !force {
        return Err(error(format!(
            "{} already exists; use --force to replace it",
            output.display()
        )));
    }
    Ok(())
}

pub(crate) fn stage(output: &Path, bytes: &[u8]) -> Result<NamedTempFile, RuntimeError> {
    let parent = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary = NamedTempFile::new_in(parent).map_err(|cause| {
        error(format!(
            "{}: cannot stage output: {cause}",
            output.display()
        ))
    })?;
    temporary.write_all(bytes).map_err(|cause| {
        error(format!(
            "{}: cannot stage output: {cause}",
            output.display()
        ))
    })?;
    // Atomic replacement creates a new file. Carry the prior destination's
    // permissions to it instead of silently turning a shared file into 0600.
    // New files retain tempfile's private defaults.
    match fs::symlink_metadata(output) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(error(format!(
                "{}: destination is not a regular file",
                output.display()
            )));
        }
        Ok(metadata) => temporary
            .as_file()
            .set_permissions(metadata.permissions())
            .map_err(|cause| {
                error(format!(
                    "{}: cannot preserve permissions: {cause}",
                    output.display()
                ))
            })?,
        Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => {}
        Err(cause) => return Err(error(format!("{}: {cause}", output.display()))),
    }
    temporary.as_file().sync_all().map_err(|cause| {
        error(format!(
            "{}: cannot sync staged output: {cause}",
            output.display()
        ))
    })?;
    Ok(temporary)
}

pub(crate) fn publish(
    temporary: NamedTempFile,
    output: &Path,
    inputs: &[&Path],
    force: bool,
) -> Result<(), RuntimeError> {
    // Repeat the destination checks immediately before atomic replacement.
    // persist_noclobber also enforces the no-overwrite contract if a new entry
    // appears after preflight. persist replaces the entry without following it.
    preflight(output, inputs, force)?;
    let result = if force {
        temporary.persist(output)
    } else {
        temporary.persist_noclobber(output)
    };
    result.map_err(|cause| {
        error(format!(
            "{}: cannot publish output: {}",
            output.display(),
            cause.error
        ))
    })?;
    Ok(())
}
