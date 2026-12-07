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

pub fn read_names(path: &Path) -> Result<ImportedNames, SaveError> {
    let format = names_file_format(path)?;
    let file = save_io("opening the Names input", open_regular(path))?;
    let mut buffer = Vec::new();
    save_io(
        "reading the Names input",
        file.take(MAX_NAME_TRANSFER_BYTES as u64 + 1)
            .read_to_end(&mut buffer),
    )?;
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

pub fn write_names(source: &FileSource, path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
    names_file_format(path)?;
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
