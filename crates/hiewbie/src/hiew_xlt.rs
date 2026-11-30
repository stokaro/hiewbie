//! Discover an optional user-supplied translation table file.

use std::io;
use std::path::Path;
use std::sync::Arc;

use hiewbie::file::FileSource;
use hiewbie_core::translation::{MAX_XLT_BYTES, TranslationTable, parse_xlt};
use hiewbie_core::{ByteSource, Document, FileOffset};

const XLT_NAME: &str = "hiew.xlt";
pub(crate) type TextTables = Result<Arc<[TranslationTable]>, Arc<str>>;

pub(crate) fn load(ini: Option<&Path>) -> TextTables {
    if let Some(ini) = ini {
        return Ok(read(&ini.with_file_name(XLT_NAME))?.unwrap_or_default());
    }
    if let Some(tables) = read(Path::new(XLT_NAME))? {
        return Ok(tables);
    }
    if let Ok(executable) = std::env::current_exe() {
        return Ok(read(&executable.with_file_name(XLT_NAME))?.unwrap_or_default());
    }
    Ok(Arc::default())
}

fn read(path: &Path) -> Result<Option<Arc<[TranslationTable]>>, Arc<str>> {
    let source = match FileSource::open(path) {
        Ok(source) => source,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Cannot open {}: {error}", path.display()).into()),
    };
    if source.len() > MAX_XLT_BYTES as u64 {
        return Err(format!(
            "{} exceeds the {MAX_XLT_BYTES}-byte XLT limit",
            path.display()
        )
        .into());
    }
    let mut bytes = vec![0; source.len() as usize];
    Document::new(source)
        .read_at(FileOffset::new(0), &mut bytes)
        .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    parse_xlt(&bytes)
        .map(|tables| {
            #[cfg(windows)]
            let tables = apply_console_page(tables);
            Some(tables.into())
        })
        .map_err(|reason| format!("Invalid {}: {reason}", path.display()).into())
}

#[cfg(windows)]
fn apply_console_page(mut tables: Vec<TranslationTable>) -> Vec<TranslationTable> {
    use hiewbie_core::translation::XltConsolePage;
    use winconsole::console::{CodePage, get_output_code_page};

    if get_output_code_page() == CodePage::cp866 {
        for table in &mut tables {
            table.set_console_page(XltConsolePage::Cp866);
        }
    }
    tables
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_ini_locates_optional_xlt_in_its_own_directory() {
        let directory = tempfile::tempdir().unwrap();
        let ini = directory.path().join("profile.ini");
        let path = directory.path().join(XLT_NAME);
        assert!(load(Some(&ini)).unwrap().is_empty());
        std::fs::write(&path, b"not an XLT file").unwrap();
        assert!(load(Some(&ini)).unwrap_err().contains("Invalid"));
        std::fs::File::create(path)
            .unwrap()
            .set_len((MAX_XLT_BYTES + 1) as u64)
            .unwrap();
        assert!(load(Some(&ini)).unwrap_err().contains("XLT limit"));
    }
}
