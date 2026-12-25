//! Optional native display names for checked external NE ordinal operands.

use std::{collections::BTreeMap, io, path::Path};

use hiewbie::file::FileSource;
use hiewbie_core::formats::BinaryFormat;
use hiewbie_core::{ByteSource, Document, FileOffset, MAX_READ_BYTES};

use super::Ui;

const TABLE_NAME: &str = "hiew7.ord";
const MAX_TABLE_BYTES: usize = 512 * 1024;
const MAX_ENTRIES: usize = 16_384;
const MAX_NAME_BYTES: usize = 255;

#[derive(Default)]
pub(super) struct OrdinalView {
    pub(super) autoload: bool,
    visible: bool,
    table: Option<OrdinalNames>,
}

impl OrdinalView {
    pub(super) fn autoload(&mut self) -> Result<(), String> {
        if std::mem::take(&mut self.autoload) && self.table.is_none() {
            self.toggle()?;
        }
        Ok(())
    }

    pub(super) fn toggle(&mut self) -> Result<(), String> {
        if self.table.is_none() {
            self.table = Some(OrdinalNames::load()?);
        }
        self.visible = !self.visible;
        Ok(())
    }

    /// Load an empty table and leave it hidden, as after a second Alt+F5.
    #[cfg(test)]
    pub(super) fn table_for_test(&mut self) {
        self.table = Some(OrdinalNames(BTreeMap::new()));
        self.visible = false;
    }

    /// The Alt+F5 caption: HIEW 8.63 names the next step, on any file.
    pub(super) fn label(&self) -> &'static str {
        match (&self.table, self.visible) {
            (None, _) => "OrdLdr",
            (Some(_), true) => "OrdOff",
            (Some(_), false) => "OrdOn",
        }
    }
}

impl hiewbie_core::listing::OrdinalNames for OrdinalView {
    fn ordinal_name(&self, module: &str, ordinal: u16) -> Option<&str> {
        if !self.visible {
            return None;
        }
        self.table.as_ref()?.get(module, ordinal)
    }
}

impl<S: ByteSource> Ui<S> {
    /// Read the names of NE ordinals when the view first needs them.
    pub(super) fn load_ne_ordinals(&mut self) -> Result<(), String> {
        let named = !self.editor.is_editing()
            && !self.editor.shows_file_offsets()
            && self.editor.display_base().delta() == 0
            && !self.editor.decode_context().raw
            && self
                .editor
                .executable()
                .is_some_and(|image| image.format == BinaryFormat::Ne);
        if named {
            self.ne_ordinals.autoload()?;
        }
        Ok(())
    }
}

struct OrdinalNames(BTreeMap<String, BTreeMap<u16, String>>);

impl OrdinalNames {
    fn load() -> Result<Self, String> {
        if let Some(table) = Self::read(Path::new(TABLE_NAME))? {
            return Ok(table);
        }
        if let Ok(executable) = std::env::current_exe()
            && let Some(table) = Self::read(&executable.with_file_name(TABLE_NAME))?
        {
            return Ok(table);
        }
        Err(format!("{TABLE_NAME} was not found"))
    }

    fn read(path: &Path) -> Result<Option<Self>, String> {
        let source = match FileSource::open(path) {
            Ok(source) => source,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("cannot open {TABLE_NAME}: {error}")),
        };
        if source.len() > MAX_TABLE_BYTES as u64 {
            return Err(format!(
                "{TABLE_NAME} exceeds the {MAX_TABLE_BYTES}-byte limit"
            ));
        }
        let mut bytes = vec![0; source.len() as usize];
        let mut document = Document::new(source);
        for (index, chunk) in bytes.chunks_mut(MAX_READ_BYTES).enumerate() {
            let offset = FileOffset::new((index * MAX_READ_BYTES) as u64);
            let count = document
                .read_at(offset, chunk)
                .map_err(|error| format!("cannot read {TABLE_NAME}: {error}"))?;
            if count != chunk.len() {
                return Err(format!("{TABLE_NAME} ended before the reported length"));
            }
        }
        Self::parse(&bytes)
            .map(Some)
            .map_err(|error| format!("invalid {TABLE_NAME}: {error}"))
    }

    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let text = String::from_utf8_lossy(bytes);
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        if !lines
            .next()
            .is_some_and(|header| header.trim().eq_ignore_ascii_case("[HiewOrd 5.30]"))
        {
            return Err("expected [HiewOrd 5.30] on the first line".into());
        }
        let mut modules = BTreeMap::<String, BTreeMap<u16, String>>::new();
        let mut names = None;
        let mut entries = 0;
        for (index, raw) in lines.enumerate() {
            let line = raw.split(';').next().unwrap_or_default().trim_ascii();
            if line.is_empty() {
                continue;
            }
            let at = index + 2;
            if let Some(section) = line.strip_prefix('[') {
                let module = section
                    .strip_suffix(']')
                    .filter(|name| valid_name(name))
                    .ok_or_else(|| format!("invalid module section on line {at}"))?;
                if modules.len() == MAX_ENTRIES {
                    return Err(format!("more than {MAX_ENTRIES} modules"));
                }
                names = Some(modules.entry(module.to_ascii_uppercase()).or_default());
                continue;
            }
            let names = names
                .as_deref_mut()
                .ok_or_else(|| format!("ordinal outside a module section on line {at}"))?;
            let (number, name) = line
                .split_once(|value: char| value.is_ascii_whitespace())
                .map(|(number, name)| (number, name.trim_ascii_start()))
                .filter(|(number, name)| {
                    number.bytes().all(|byte| byte.is_ascii_digit()) && valid_name(name)
                })
                .ok_or_else(|| format!("expected a decimal ordinal and name on line {at}"))?;
            let ordinal = number
                .parse::<u16>()
                .ok()
                .filter(|&value| value != 0)
                .ok_or_else(|| format!("invalid ordinal on line {at}"))?;
            if entries == MAX_ENTRIES {
                return Err(format!("more than {MAX_ENTRIES} ordinal names"));
            }
            if names.insert(ordinal, name.to_owned()).is_some() {
                return Err(format!("duplicate ordinal on line {at}"));
            }
            entries += 1;
        }
        Ok(Self(modules))
    }

    fn get(&self, module: &str, ordinal: u16) -> Option<&str> {
        self.0
            .get(&module.to_ascii_uppercase())?
            .get(&ordinal)
            .map(String::as_str)
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_BYTES
        && name
            .bytes()
            .all(|byte| byte == b' ' || byte.is_ascii_graphic())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinal_table_uses_module_and_ordinal_with_decimal_input() {
        let table = OrdinalNames::parse(
            b"\xef\xbb\xbf[HiewOrd 5.30]\r\n; legacy comment \xff\r\n[GDI]\r\n7  Name One ; description\r\n[IO]\n7\tDifferent\n65535 Last",
        )
        .unwrap();
        assert_eq!(table.get("gdi", 7), Some("Name One"));
        assert_eq!(table.get("IO", 7), Some("Different"));
        assert_eq!(table.get("Io", u16::MAX), Some("Last"));
        assert_eq!(table.get("GDI", u16::MAX), None);
        assert_eq!(table.get("KERNEL", 7), None);
    }

    #[test]
    fn ordinal_table_rejects_ambiguous_malformed_or_unsafe_names() {
        for bytes in [
            b"[GDI]\n7 One".as_slice(),
            b"[HiewOrd 5.30]\n7 One",
            b"[HiewOrd 5.30]\n[GDI]\n0 Zero",
            b"[HiewOrd 5.30]\n[GDI]\n65536 TooHigh",
            b"[HiewOrd 5.30]\n[GDI]\n+7 Plus",
            b"[HiewOrd 5.30]\n[GDI]\n7 escape\x1b[2J",
            b"[HiewOrd 5.30]\n[GDI]\n7 First\n[gdi]\n7 Second",
        ] {
            assert!(OrdinalNames::parse(bytes).is_err());
        }
    }
}
