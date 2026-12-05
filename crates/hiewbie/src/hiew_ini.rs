//! Read supported HIEW settings from a bounded, read-only INI file.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::settings::{Decoder, Newline, StartupView, Text};

use hiewbie::file::FileSource;
use hiewbie_core::{ByteSource, Document, FileOffset, JumpTable, MAX_READ_BYTES};

const INI_NAME: &str = "hiew8.ini";

#[derive(Debug)]
pub(crate) struct Settings {
    pub(crate) jump_table: JumpTable,
    pub(crate) mouse: bool,
    pub(crate) autoload_ordinals: bool,
    pub(crate) code_colors: CodeColors,
    pub(crate) restore_mtime_on_exit: bool,
    pub(crate) startup: Option<StartupView>,
    pub(crate) raw_decoder: Decoder,
    pub(crate) text: Text,
    pub(crate) kbd_flush: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            jump_table: JumpTable::default(),
            mouse: true,
            autoload_ordinals: false,
            code_colors: CodeColors::default(),
            restore_mtime_on_exit: true,
            startup: None,
            raw_decoder: Decoder::default(),
            text: Text::default(),
            kbd_flush: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct CodeColors {
    pub(crate) number: u8,
    pub(crate) memory: u8,
    pub(crate) name: u8,
}

impl Default for CodeColors {
    fn default() -> Self {
        Self {
            number: 0x1a,
            memory: 0x1d,
            name: 0x1e,
        }
    }
}

#[cfg(test)]
pub(crate) fn load_settings(explicit: Option<&Path>) -> Result<Settings, String> {
    Ok(find_settings(explicit)?
        .map(|(_, settings)| settings)
        .unwrap_or_default())
}

pub(crate) fn find_settings(
    explicit: Option<&Path>,
) -> Result<Option<(PathBuf, Settings)>, String> {
    if let Some(path) = explicit {
        return read_settings(path)?
            .map(|settings| Some((path.to_path_buf(), settings)))
            .ok_or_else(|| format!("INI file {} was not found", path.display()));
    }
    let local = PathBuf::from(INI_NAME);
    if let Some(settings) = read_settings(&local)? {
        return Ok(Some((local, settings)));
    }
    if let Ok(executable) = std::env::current_exe() {
        let path = executable.with_file_name(INI_NAME);
        if let Some(settings) = read_settings(&path)? {
            return Ok(Some((path, settings)));
        }
    }
    Ok(None)
}

fn read_settings(path: &Path) -> Result<Option<Settings>, String> {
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
    parse_settings(&bytes)
        .map(Some)
        .map_err(|error| format!("invalid INI file {}: {error}", path.display()))
}

fn parse_settings(bytes: &[u8]) -> Result<Settings, &'static str> {
    // These settings use ASCII. Legacy non-UTF-8 bytes in unrelated settings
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
    let mut mouse = None;
    let mut autoload_ordinals = None;
    let mut number = None;
    let mut memory = None;
    let mut code_name = None;
    let mut restore_mtime_on_exit = None;
    let mut start = None;
    let mut decoder = None;
    let mut flush = None;
    let mut wrap = None;
    let mut tabs = None;
    let mut newline = None;
    for line in lines {
        let entry = line.split(';').next().unwrap_or_default().trim();
        let (name, value) = entry
            .split_once('=')
            .map_or((entry, ""), |(name, value)| (name.trim(), value.trim()));
        if name.eq_ignore_ascii_case("JumpTable") {
            if table.is_some() {
                return Err("JumpTable may be specified only once");
            }
            let keys = value
                .strip_prefix('"')
                .and_then(|value| value.strip_suffix('"'))
                .ok_or("JumpTable requires a quoted value")?;
            table = Some(keys.parse::<JumpTable>()?);
        } else if name.eq_ignore_ascii_case("Mouse") {
            if mouse.is_some() {
                return Err("Mouse may be specified only once");
            }
            mouse = Some(parse_toggle(value).ok_or("Mouse requires On or Off")?);
        } else if name.eq_ignore_ascii_case("AutoloadOrdinals") {
            if autoload_ordinals.is_some() {
                return Err("AutoloadOrdinals may be specified only once");
            }
            autoload_ordinals =
                Some(parse_toggle(value).ok_or("AutoloadOrdinals requires On or Off")?);
        } else if name.eq_ignore_ascii_case("RestoreMtime") {
            if restore_mtime_on_exit.is_some() {
                return Err("RestoreMtime may be specified only once");
            }
            restore_mtime_on_exit =
                Some(parse_toggle(value).ok_or("RestoreMtime requires On or Off")?);
        } else if name.eq_ignore_ascii_case("StartMode") {
            let mode = match value.to_ascii_lowercase().as_str() {
                "text" => StartupView::Text,
                "hex" => StartupView::Hex,
                "code" | "decode" => StartupView::Code,
                _ => return Err("StartMode requires Text, Hex, or Code"),
            };
            ini_once(&mut start, mode, "StartMode may be specified only once")?;
        } else if name.eq_ignore_ascii_case("DefaultCodeSize") {
            let mode = match value {
                "16" => Decoder::X86_16,
                "32" => Decoder::X86_32,
                "64" => Decoder::X86_64,
                _ => return Err("DefaultCodeSize requires 16, 32, or 64"),
            };
            ini_once(
                &mut decoder,
                mode,
                "DefaultCodeSize may be specified only once",
            )?;
        } else if name.eq_ignore_ascii_case("KbdFlush") {
            let value = parse_toggle(value).ok_or("KbdFlush requires On or Off")?;
            ini_once(&mut flush, value, "KbdFlush may be specified only once")?;
        } else if name.eq_ignore_ascii_case("Wrap") {
            ini_once(
                &mut wrap,
                parse_automatic_toggle(value)?,
                "Wrap may be specified only once",
            )?;
        } else if name.eq_ignore_ascii_case("Tab") {
            ini_once(
                &mut tabs,
                parse_automatic_toggle(value)?,
                "Tab may be specified only once",
            )?;
        } else if name.eq_ignore_ascii_case("LineFeed") {
            let mode = match value.to_ascii_lowercase().as_str() {
                "auto" => Newline::Auto,
                "crlf" | "cr/lf" => Newline::CrLf,
                "cr" => Newline::Cr,
                "lf" => Newline::Lf,
                "null" => Newline::Null,
                _ => return Err("LineFeed requires Auto, CRLF, CR, LF, or NULL"),
            };
            ini_once(&mut newline, mode, "LineFeed may be specified only once")?;
        } else if name.eq_ignore_ascii_case("ColorCodeNumber") {
            parse_color(&mut number, value)?;
        } else if name.eq_ignore_ascii_case("ColorCodeMemory") {
            parse_color(&mut memory, value)?;
        } else if name.eq_ignore_ascii_case("ColorCodeName") {
            parse_color(&mut code_name, value)?;
        }
    }
    let defaults = CodeColors::default();
    Ok(Settings {
        jump_table: table.unwrap_or_default(),
        mouse: mouse.unwrap_or_else(|| Settings::default().mouse),
        autoload_ordinals: autoload_ordinals.unwrap_or_default(),
        code_colors: CodeColors {
            number: number.unwrap_or(defaults.number),
            memory: memory.unwrap_or(defaults.memory),
            name: code_name.unwrap_or(defaults.name),
        },
        restore_mtime_on_exit: restore_mtime_on_exit
            .unwrap_or_else(|| Settings::default().restore_mtime_on_exit),
        startup: start,
        raw_decoder: decoder.unwrap_or_default(),
        kbd_flush: flush.unwrap_or(false),
        text: Text {
            wrap: wrap.flatten(),
            tabs: tabs.flatten(),
            newline: newline.unwrap_or_default(),
            ..Text::default()
        },
    })
}

fn ini_once<T>(slot: &mut Option<T>, value: T, error: &'static str) -> Result<(), &'static str> {
    if slot.replace(value).is_some() {
        Err(error)
    } else {
        Ok(())
    }
}

fn parse_automatic_toggle(value: &str) -> Result<Option<bool>, &'static str> {
    if value.eq_ignore_ascii_case("Auto") {
        Ok(None)
    } else {
        parse_toggle(value)
            .map(Some)
            .ok_or("Wrap and Tab require Auto, On, or Off")
    }
}

fn parse_color(target: &mut Option<u8>, value: &str) -> Result<(), &'static str> {
    if target.is_some() {
        return Err("each Decode color may be specified only once");
    }
    let value = if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        u8::from_str_radix(hex, 16)
    } else {
        value.parse()
    };
    *target = Some(value.map_err(|_| "Decode colors require a DOS color byte")?);
    Ok(())
}

fn parse_toggle(value: &str) -> Option<bool> {
    if value.eq_ignore_ascii_case("On") {
        Some(true)
    } else if value.eq_ignore_ascii_case("Off") {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_original_header_and_ascii_value_amid_legacy_bytes() {
        let ini = b" [HiewIni  5.03]\r\n; \x8e\x8f\r\nStartMode = Text\r\n  JuMpTaBlE = \"Zq2\" ; \xff\r\n";
        let table = parse_settings(ini).unwrap().jump_table;
        assert_eq!(table.return_key(), 'Z');
        assert_eq!(table.target_keys(), b"Q2");
        assert_eq!(
            parse_settings(b"[HiewIni 5.03]\nStartMode = Hex\n")
                .unwrap()
                .jump_table,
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
            assert!(parse_settings(ini.as_bytes()).is_err(), "{ini}");
        }
    }

    #[test]
    fn enables_mouse_by_default_and_reads_the_original_toggle() {
        for (ini, enabled) in [
            ("[HiewIni 5.03]\n", true),
            ("[HiewIni 5.03]\nMouse = On\n", true),
            (
                "[HiewIni 5.03]\r\n mOuSe = off ; disable tracking\r\n",
                false,
            ),
        ] {
            assert_eq!(parse_settings(ini.as_bytes()).unwrap().mouse, enabled);
        }
        for ini in [
            "[HiewIni 5.03]\nMouse = no",
            "[HiewIni 5.03]\nMouse = On\nMouse = Off",
        ] {
            assert!(parse_settings(ini.as_bytes()).is_err(), "{ini}");
        }
    }

    #[test]
    fn restores_mtime_by_default_and_accepts_an_explicit_choice() {
        for (ini, enabled) in [
            ("[HiewIni 5.03]\n", true),
            ("[HiewIni 5.03]\nRestoreMtime = On\n", true),
            (
                "[HiewIni 5.03]\r\n restoremTIME = off ; keep saved mtime\r\n",
                false,
            ),
        ] {
            assert_eq!(
                parse_settings(ini.as_bytes())
                    .unwrap()
                    .restore_mtime_on_exit,
                enabled
            );
        }
        for ini in [
            "[HiewIni 5.03]\nRestoreMtime = yes",
            "[HiewIni 5.03]\nRestoreMtime = On\nRestoreMtime = Off",
        ] {
            assert!(parse_settings(ini.as_bytes()).is_err(), "{ini}");
        }
    }

    #[test]
    fn explicit_config_reports_a_missing_or_oversized_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("different.ini");
        assert!(
            load_settings(Some(&path))
                .unwrap_err()
                .contains("not found")
        );
        std::fs::File::create(&path)
            .unwrap()
            .set_len(MAX_READ_BYTES as u64 + 1)
            .unwrap();
        assert!(load_settings(Some(&path)).unwrap_err().contains("exceeds"));
    }
}
