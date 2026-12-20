use super::*;
use hiewbie_core::annotations::name_transfer::{
    ImportedNames, MAX_NAME_TRANSFER_BYTES, NameFormat, parse, parse_linker_map,
};

pub fn names_file_format(path: &Path) -> Result<NameFormat, SaveError> {
    let extension = path.extension().and_then(|value| value.to_str());
    match extension {
        Some(value) if value.eq_ignore_ascii_case("namet") => Ok(NameFormat::Namet),
        Some(value) if value.eq_ignore_ascii_case("names") => Ok(NameFormat::BinaryNames),
        Some(value) if value.eq_ignore_ascii_case("map") => {
            let dialect = path
                .file_stem()
                .and_then(|value| value.to_str())
                .and_then(|stem| stem.rsplit_once('.'))
                .map(|(_, suffix)| suffix);
            match dialect {
                Some(suffix) if suffix.eq_ignore_ascii_case("gnu") => Ok(NameFormat::GnuMap),
                Some(suffix) if suffix.eq_ignore_ascii_case("borland") => {
                    Ok(NameFormat::BorlandMap)
                }
                Some(suffix) if suffix.eq_ignore_ascii_case("dede") => Ok(NameFormat::DeDeMap),
                _ => Ok(NameFormat::CoffMap),
            }
        }
        Some(value) if value.eq_ignore_ascii_case("lldmap") => Ok(NameFormat::LldMap),
        _ => Err(SaveError::Unsupported(
            "Choose a .names, .namet, .map, .gnu.map, .borland.map, .dede.map, or .lldmap file",
        )),
    }
}

/// The linker map format of a path, chosen by its extension, or `None` for
/// any other path.
pub fn map_format(path: &Path) -> Option<NameFormat> {
    names_file_format(path)
        .ok()
        .filter(|format| !matches!(format, NameFormat::Namet | NameFormat::BinaryNames))
}

pub fn read_names(path: &Path) -> Result<ImportedNames, SaveError> {
    let format = names_file_format(path)?;
    let buffer = read_names_file(path)?;
    match format {
        NameFormat::Namet | NameFormat::BinaryNames => parse(&buffer, format),
        NameFormat::CoffMap
        | NameFormat::GnuMap
        | NameFormat::LldMap
        | NameFormat::BorlandMap
        | NameFormat::DeDeMap => parse_linker_map(&buffer),
    }
    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error).into())
}

/// The bytes of a Names file, at most one byte past the parsers' limit so
/// that they report an oversized file.
pub fn read_names_file(path: &Path) -> Result<Vec<u8>, SaveError> {
    let file = save_io("opening the Names input", open_regular(path))?;
    let mut buffer = Vec::new();
    save_io(
        "reading the Names input",
        file.take(MAX_NAME_TRANSFER_BYTES as u64 + 1)
            .read_to_end(&mut buffer),
    )?;
    Ok(buffer)
}

/// Write a Names file. With `replace`, an existing file is replaced by a
/// complete new file, as HIEW 8.63's F11 Store and the Overwrite answer of
/// Shift+F12 Export do. Without it, an existing file stays as it is. The open
/// document is never written.
pub fn write_names(
    source: &FileSource,
    path: &Path,
    bytes: &[u8],
    replace: bool,
) -> Result<(), SaveError> {
    source.check_unchanged()?;
    if bytes.len() > MAX_NAME_TRANSFER_BYTES {
        return Err(SaveError::Unsupported("The Names output is too large"));
    }
    let path = resolved_entry(&save_io(
        "resolving the Names output path",
        std::path::absolute(path),
    )?)?;
    if resolved_entry(source.path()).is_ok_and(|source| source == path) {
        return Err(SaveError::Unsupported("this path is the open document"));
    }
    let existing = match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return save_io("checking the Names output", Err(error)),
        Ok(entry) if !entry.is_file() => {
            return Err(SaveError::Unsupported("the output is not a regular file"));
        }
        Ok(_) if !replace => {
            return Err(SaveError::Unsupported("the file exists; choose a new path"));
        }
        Ok(_) => {
            let previous = save_io("opening the existing Names output", FileSource::open(&path))?;
            if source.regular().is_ok_and(|source| {
                previous
                    .regular()
                    .is_ok_and(|old| old.handle == source.handle)
            }) {
                return Err(SaveError::Unsupported("this path is the open document"));
            }
            let metadata = previous.check_save_policy()?;
            Some((previous, metadata))
        }
    };
    let parent = path.parent().ok_or(SaveError::Unsupported(
        "Names output needs a parent directory",
    ))?;
    let mut temporary = save_io(
        "creating the temporary Names output",
        tempfile::Builder::new()
            .prefix(".hiewbie-names-")
            .tempfile_in(parent),
    )?;
    if let Some((_, metadata)) = &existing {
        check_replacement_owner(&temporary, metadata)?;
    }
    save_io("writing the Names output", temporary.write_all(bytes))?;
    if let Some((_, metadata)) = &existing {
        save_io(
            "preserving the Names output permissions",
            temporary.as_file().set_permissions(metadata.permissions()),
        )?;
    }
    #[cfg(windows)]
    let temporary = normalize_temporary_attributes(temporary)?;
    save_io("syncing the Names output", temporary.as_file().sync_all())?;
    save_io(
        "checking the Names output",
        check_temporary_identity(&temporary),
    )?;
    source.check_unchanged()?;
    match existing {
        Some((previous, _)) => {
            // Nobody else changed the file in between.
            previous.check_save_policy()?;
            commit_temporary(temporary, &path)?;
        }
        None => save_io(
            "creating the Names output without replacing another file",
            temporary
                .persist_noclobber(&path)
                .map_err(|error| error.error),
        )
        .map(drop)?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linker_map_suffixes_select_export_format() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("example.LLDMAP");
        fs::write(
            &path,
            b"Address  Size     Align Out     In      Symbol\n00001000 00000008  4096 .text\n00001000 00000008    16         test.obj:(.text)\n00001000 00000000     0                 entry\n",
        )
        .unwrap();
        assert_eq!(read_names(&path).unwrap().omitted_map_rows, 3);
        assert_eq!(names_file_format(&path).unwrap(), NameFormat::LldMap);
        assert_eq!(
            names_file_format(&directory.path().join("generated.GNU.MAP")).unwrap(),
            NameFormat::GnuMap,
        );
        assert_eq!(
            names_file_format(&directory.path().join("generated.BORLAND.MAP")).unwrap(),
            NameFormat::BorlandMap,
        );
        assert_eq!(
            names_file_format(&directory.path().join("generated.DEDE.MAP")).unwrap(),
            NameFormat::DeDeMap,
        );
        assert_eq!(
            names_file_format(&directory.path().join("coff.map")).unwrap(),
            NameFormat::CoffMap,
        );
        assert_eq!(
            names_file_format(&directory.path().join("example.NAMES")).unwrap(),
            NameFormat::BinaryNames,
        );
    }
}
