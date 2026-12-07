use super::*;
use hiewbie_core::annotations::name_transfer::{
    ImportedNames, MAX_NAME_TRANSFER_BYTES, NameFormat, parse,
};

pub fn read_names(path: &Path) -> Result<ImportedNames, SaveError> {
    let extension = path.extension().and_then(|value| value.to_str());
    let format = match extension {
        Some(value) if value.eq_ignore_ascii_case("namet") => NameFormat::Namet,
        Some(value) if value.eq_ignore_ascii_case("map") => NameFormat::CoffMap,
        _ => {
            return Err(SaveError::Unsupported(
                "Choose an ASCII .namet or PE COFF .map file",
            ));
        }
    };
    let file = save_io("opening the Names input", open_regular(path))?;
    let mut buffer = Vec::new();
    save_io(
        "reading the Names input",
        file.take(MAX_NAME_TRANSFER_BYTES as u64 + 1)
            .read_to_end(&mut buffer),
    )?;
    parse(&buffer, format).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error).into())
}

pub fn write_names(source: &FileSource, path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
    if !path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("namet"))
    {
        return Err(SaveError::Unsupported(
            "Use the .namet extension for the Names output",
        ));
    }
    source.check_unchanged()?;
    if bytes.is_empty() || bytes.len() > MAX_NAME_TRANSFER_BYTES {
        return Err(SaveError::Unsupported(
            "The Names output is empty or too large",
        ));
    }
    let path = resolved_entry(&std::path::absolute(path)?)?;
    let parent = path.parent().ok_or(SaveError::Unsupported(
        "Names output needs a parent directory",
    ))?;
    let mut temporary = tempfile::Builder::new()
        .prefix(".hiewbie-names-")
        .tempfile_in(parent)?;
    temporary.write_all(bytes)?;
    #[cfg(windows)]
    let temporary = normalize_temporary_attributes(temporary)?;
    temporary.as_file().sync_all()?;
    check_temporary_identity(&temporary)?;
    source.check_unchanged()?;
    save_io(
        "creating the Names output without replacing another file",
        temporary
            .persist_noclobber(path)
            .map_err(|error| error.error),
    )?;
    Ok(())
}
