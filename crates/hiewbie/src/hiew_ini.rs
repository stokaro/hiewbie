//! Read the original JumpTable format from a bounded, read-only INI file.

use std::io;
use std::path::Path;

use hiewbie::file::FileSource;
use hiewbie_core::{ByteSource, Document, FileOffset, JumpTable, MAX_READ_BYTES};

const INI_NAME: &str = "hiew8.ini";

pub(crate) fn load_jump_table(explicit: Option<&Path>) -> Result<JumpTable, String> {
    if let Some(path) = explicit {
        return read_table(path)?
            .ok_or_else(|| format!("INI file {} was not found", path.display()));
    }
    if let Some(table) = read_table(Path::new(INI_NAME))? {
        return Ok(table);
    }
    if let Ok(executable) = std::env::current_exe()
        && let Some(table) = read_table(&executable.with_file_name(INI_NAME))?
    {
        return Ok(table);
    }
    Ok(JumpTable::default())
}

fn read_table(path: &Path) -> Result<Option<JumpTable>, String> {
    let source = match FileSource::open(path) {
        Ok(source) => source,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot open INI file {}: {error}", path.display())),
    };
    if source.len() > MAX_READ_BYTES as u64 {
        return Err(format!(
            "INI file {} exceeds the {MAX_READ_BYTES}-byte limit",
            path.display()
        ));
    }
    let mut bytes = vec![0; source.len() as usize];
    Document::new(source)
        .read_at(FileOffset::new(0), &mut bytes)
        .map_err(|error| format!("cannot read INI file {}: {error}", path.display()))?;
    parse_table(&bytes)
        .map(Some)
        .map_err(|error| format!("invalid INI file {}: {error}", path.display()))
}

fn parse_table(bytes: &[u8]) -> Result<JumpTable, &'static str> {
    // The setting uses ASCII. Legacy non-UTF-8 bytes in unrelated settings
    // and comments do not prevent reading it.
    let text = String::from_utf8_lossy(bytes);
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    let mut header = lines.next().unwrap_or_default().split_ascii_whitespace();
    if !header
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("[HiewIni"))
        || header.next() != Some("5.03]")
        || header.next().is_some()
    {
        return Err("expected [HiewIni 5.03] on the first line");
    }

    let mut table = None;
    for line in lines {
        let entry = line.split(';').next().unwrap_or_default().trim();
        let (name, value) = entry
            .split_once('=')
            .map_or((entry, ""), |(name, value)| (name.trim(), value.trim()));
        if !name.eq_ignore_ascii_case("JumpTable") {
            continue;
        }
        if table.is_some() {
            return Err("JumpTable may be specified only once");
        }
        let keys = value
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .ok_or("JumpTable requires a quoted value")?;
        table = Some(keys.parse::<JumpTable>()?);
    }
    Ok(table.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_original_header_and_ascii_value_amid_legacy_bytes() {
        let ini = b" [HiewIni  5.03]\r\n; \x8e\x8f\r\nStartMode = Text\r\n  JuMpTaBlE = \"Zq2\" ; \xff\r\n";
        let table = parse_table(ini).unwrap();
        assert_eq!(table.return_key(), 'Z');
        assert_eq!(table.target_keys(), b"Q2");
        assert_eq!(
            parse_table(b"[HiewIni 5.03]\nStartMode = Hex\n").unwrap(),
            JumpTable::default()
        );
    }

    #[test]
    fn rejects_an_invalid_header_or_setting_instead_of_silently_remapping_keys() {
        for ini in [
            "[Other]\nJumpTable = \"ZQ\"",
            "[HiewIni 5.03]\nJumpTable",
            "[HiewIni 5.03]\nJumpTable = ZQ",
            "[HiewIni 5.03]\nJumpTable = \"Zz\"",
            "[HiewIni 5.03]\nJumpTable = \"ZQ\"\nJumpTable = \"12\"",
        ] {
            assert!(parse_table(ini.as_bytes()).is_err(), "{ini}");
        }
    }

    #[test]
    fn explicit_config_reports_a_missing_or_oversized_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("different.ini");
        assert!(
            load_jump_table(Some(&path))
                .unwrap_err()
                .contains("not found")
        );
        std::fs::File::create(&path)
            .unwrap()
            .set_len(MAX_READ_BYTES as u64 + 1)
            .unwrap();
        assert!(
            load_jump_table(Some(&path))
                .unwrap_err()
                .contains("exceeds")
        );
    }
}
