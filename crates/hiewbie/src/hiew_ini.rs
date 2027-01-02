//! Read supported HIEW settings from a bounded, read-only INI file.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::settings::cursor::{Cursor, LineEditMode};
use crate::settings::{Decoder, HexLineWidth, Newline, PositionBar, StartupView, Text};

use hiewbie::file::FileSource;
use hiewbie_core::{ByteSource, Document, FileOffset, JumpTable, MAX_READ_BYTES};

const INI_NAME: &str = "hiew8.ini";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Mode {
    Baseline,
    Later,
}

/// Only consume settings for which the selected profile has an implementation.
/// An explicit profile or CLI override keeps the corresponding INI key inactive.
#[derive(Clone, Copy, Default)]
pub(crate) struct LaterFields {
    pub(crate) tab_size: bool,
    pub(crate) comment_color: bool,
    pub(crate) hex_line_width: bool,
    pub(crate) save_edit_undo: bool,
}

#[derive(Debug)]
pub(crate) struct Settings {
    pub(crate) jump_table: JumpTable,
    pub(crate) mouse: bool,
    pub(crate) autoload_ordinals: bool,
    pub(crate) code_colors: CodeColors,
    pub(crate) restore_mtime_on_exit: bool,
    pub(crate) save_edit_undo: bool,
    pub(crate) startup: Option<StartupView>,
    pub(crate) raw_decoder: Decoder,
    pub(crate) arm_code_detection: bool,
    pub(crate) text: Text,
    pub(crate) kbd_flush: bool,
    pub(crate) bar: PositionBar,
    pub(crate) hex_line_width: Option<HexLineWidth>,
    pub(crate) hem_directory: Option<PathBuf>,
    pub(crate) cursor: Cursor,
    pub(crate) line_edit_mode: LineEditMode,
    additive_equivalents: Vec<&'static str>,
    intentional_differences: Vec<&'static str>,
    later_applied: Vec<&'static str>,
    later_inactive: Vec<&'static str>,
    unknown: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            jump_table: JumpTable::default(),
            mouse: true,
            autoload_ordinals: false,
            code_colors: CodeColors::default(),
            restore_mtime_on_exit: true,
            save_edit_undo: false,
            startup: None,
            raw_decoder: Decoder::default(),
            arm_code_detection: false,
            text: Text::default(),
            kbd_flush: false,
            bar: PositionBar::default(),
            hex_line_width: None,
            hem_directory: None,
            cursor: Cursor::default(),
            line_edit_mode: LineEditMode::default(),
            additive_equivalents: Vec::new(),
            intentional_differences: Vec::new(),
            later_applied: Vec::new(),
            later_inactive: Vec::new(),
            unknown: Vec::new(),
        }
    }
}

/// HIEW 8.63 settings present in the owner's reference configuration whose
/// values do not have a one-to-one hiewbie import. Values are deliberately not
/// retained: names and decisions form the compatibility inventory, while the
/// private configuration remains outside the repository and diagnostics.
const ADDITIVE_EQUIVALENTS: &[&str] = &[
    "BgColorCodeLight",
    "BlockLengthShowAlways",
    "BlockMode",
    "CalcBaseNumber",
    "CodeHighlighting",
    "ColorBar",
    "ColorCodeMnemonic",
    "ColorCodeRegister",
    "ColorCodeRet",
    "ColorCodeString",
    "ColorCurrent",
    "ColorEdit",
    "ColorEditOut",
    "ColorError",
    "ColorFixup",
    "ColorHeaderEditBChange",
    "ColorHeaderEditBold",
    "ColorHeaderEditChange",
    "ColorHeaderEditNorm",
    "ColorHeaderEditWin",
    "ColorHelp",
    "ColorHelpBold",
    "ColorHelpText",
    "ColorInfoBar",
    "ColorJumpMarker",
    "ColorKb",
    "ColorKbNum",
    "ColorKbOff",
    "ColorMacroPlay",
    "ColorMacroRec",
    "ColorMain",
    "ColorMark",
    "ColorMarkersAutosave",
    "ColorMenu",
    "ColorMenuBold",
    "ColorMenuText",
    "ColorMsg",
    "ColorStringsAnsi",
    "ColorStringsEven",
    "ColorStringsOdd",
    "ColorTitle",
    "ColorWin",
    "ColorWinBold",
    "ColorWinInput",
    "FilelistRereadAlways",
    "FlistShowHidden",
    "FlistSizeInK",
    "FlistSort",
    "FlistSortReverse",
    "GetBlockAtCursor",
    "HexDelimiterChar",
    "KeysOtherNextSwap",
    "MacroPath",
    "MinStringLength",
    "NamesAutosave",
    "NextFileSaveState",
    "OpcodeShowBytes",
    "RunningOffsetMask",
    "ShowOffset",
    "StepCtrlRight",
    "StringsShowOffset",
    "TargetJumpMarker",
    "XlatTableIndex",
];

const INTENTIONAL_DIFFERENCES: &[&str] = &[
    "AutoCodeSize",
    "Beep",
    "ConfirmDestructiveOperations",
    "ConfirmExitByEsc",
    "DllNameInComment",
    "IgnoreDiskError",
    "MacroDelay",
    "MacroStopIfSearchFail",
    "PackInt3",
    "PackNops",
    "ReopenAfterEdit",
    "Savefile",
    "SavefileAtExit",
    "ScanStep",
    "ShortImmed",
    "SignDisplacement",
    "SignImmediate",
    "SuppressPrepareError",
    "wow64Disable",
];

impl Settings {
    pub(crate) fn import_notices(&self) -> Vec<String> {
        let mut notices = Vec::new();
        if !self.additive_equivalents.is_empty() {
            notices.push(format_names(
                "HIEW INI settings use hiewbie equivalents",
                self.additive_equivalents.iter().copied(),
            ));
        }
        if !self.intentional_differences.is_empty() {
            notices.push(format_names(
                "HIEW INI settings intentionally not applied",
                self.intentional_differences.iter().copied(),
            ));
        }
        for (heading, keys) in [
            ("Later HIEW INI settings applied", &self.later_applied),
            ("Later HIEW INI settings inactive", &self.later_inactive),
        ] {
            if !keys.is_empty() {
                notices.push(format_names(heading, keys.iter().copied()));
            }
        }
        if !self.unknown.is_empty() {
            notices.push(format_names(
                "Unknown HIEW INI settings ignored",
                self.unknown.iter().map(String::as_str),
            ));
        }
        notices
    }

    /// Puts a relative folder beside the INI file. The profile can be stored
    /// and used from another folder, so the result is absolute.
    pub(crate) fn resolve_relative_paths(&mut self, ini_path: &Path) {
        let Some(directory) = self.hem_directory.as_mut() else {
            return;
        };
        if legacy_path_is_absolute(directory) {
            return;
        }
        let ini_path = std::path::absolute(ini_path).unwrap_or_else(|_| ini_path.to_path_buf());
        let Some(parent) = ini_path.parent() else {
            return;
        };
        // The file is from Windows, where both characters separate folders.
        *directory = directory
            .to_string_lossy()
            .split(['\\', '/'])
            .filter(|name| !name.is_empty() && *name != ".")
            .fold(parent.to_path_buf(), |path, name| path.join(name));
    }
}

fn legacy_path_is_absolute(path: &Path) -> bool {
    if path.is_absolute() {
        return true;
    }
    let text = path.as_os_str().to_string_lossy();
    let bytes = text.as_bytes();
    text.starts_with(['\\', '/'])
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'\\' | b'/'))
}

fn format_names<'a>(heading: &str, names: impl Iterator<Item = &'a str>) -> String {
    const SHOWN: usize = 6;
    let names = names.collect::<Vec<_>>();
    let mut message = format!("{heading}: {}", names[..names.len().min(SHOWN)].join(", "));
    if names.len() > SHOWN {
        message.push_str(&format!(" (+{} more)", names.len() - SHOWN));
    }
    message.push_str("; see docs/settings.md");
    message
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct CodeColors {
    pub(crate) number: u8,
    pub(crate) memory: u8,
    pub(crate) name: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) comment: Option<u8>,
}

impl Default for CodeColors {
    fn default() -> Self {
        // The values of the hiew8.ini that comes with HIEW. Without that file HIEW
        // has these two the other way round.
        Self {
            number: 0x1d,
            memory: 0x1a,
            name: 0x1e,
            comment: None,
        }
    }
}

#[cfg(test)]
pub(crate) fn load_settings(explicit: Option<&Path>) -> Result<Settings, String> {
    Ok(find_settings(explicit, LaterFields::default())?
        .map(|(_, settings)| settings)
        .unwrap_or_default())
}

pub(crate) fn find_settings(
    explicit: Option<&Path>,
    later: LaterFields,
) -> Result<Option<(PathBuf, Settings)>, String> {
    if let Some(path) = explicit {
        return read_settings(path, later)?
            .map(|settings| Some((path.to_path_buf(), settings)))
            .ok_or_else(|| format!("INI file {} was not found", path.display()));
    }
    let local = PathBuf::from(INI_NAME);
    if let Some(settings) = read_settings(&local, later)? {
        return Ok(Some((local, settings)));
    }
    if let Ok(executable) = std::env::current_exe() {
        let path = executable.with_file_name(INI_NAME);
        if let Some(settings) = read_settings(&path, later)? {
            return Ok(Some((path, settings)));
        }
    }
    Ok(None)
}

fn read_settings(path: &Path, later: LaterFields) -> Result<Option<Settings>, String> {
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
    parse_import(&bytes, later)
        .map(Some)
        .map_err(|error| format!("invalid INI file {}: {error}", path.display()))
}

#[cfg(test)]
fn parse_settings(bytes: &[u8]) -> Result<Settings, &'static str> {
    parse_import(bytes, LaterFields::default())
}

fn parse_import(bytes: &[u8], later: LaterFields) -> Result<Settings, &'static str> {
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
    let mut arm_code_detection = None;
    let mut flush = None;
    let mut wrap = None;
    let mut tabs = None;
    let mut bar = None;
    let mut tab_size = None;
    let mut hex_line_width = None;
    let mut save_edit_undo = None;
    let mut comment = None;
    let mut later_applied = Vec::new();
    let mut later_inactive = Vec::new();
    let mut newline = None;
    let mut hem_directory = None;
    let mut cursor_invert = None;
    let mut line_edit_mode = None;
    let mut additive_equivalents = Vec::new();
    let mut intentional_differences = Vec::new();
    let mut unknown = Vec::new();
    for line in lines {
        let entry = line.split(';').next().unwrap_or_default().trim();
        if entry.is_empty() {
            continue;
        }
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
        } else if name.eq_ignore_ascii_case("ArmCodeDetection") {
            let value = parse_toggle(value).ok_or("ArmCodeDetection requires On or Off")?;
            ini_once(
                &mut arm_code_detection,
                value,
                "ArmCodeDetection may be specified only once",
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
        } else if name.eq_ignore_ascii_case("Bar") {
            let value = PositionBar::parse(value).ok_or("Bar requires Left, Right, or Percent")?;
            ini_once(&mut bar, value, "Bar may be specified only once")?;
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
        } else if name.eq_ignore_ascii_case("HemPath") {
            let path = value
                .strip_prefix('"')
                .and_then(|value| value.strip_suffix('"'))
                .unwrap_or(value);
            if path.is_empty() || path.len() > 4096 || path.contains('\0') {
                return Err("HemPath requires a nonempty path of at most 4096 bytes");
            }
            ini_once(
                &mut hem_directory,
                PathBuf::from(path),
                "HemPath may be specified only once",
            )?;
        } else if name.eq_ignore_ascii_case("CursorShapeInvert") {
            ini_once(
                &mut cursor_invert,
                parse_toggle(value).ok_or("CursorShapeInvert requires On or Off")?,
                "CursorShapeInvert may be specified only once",
            )?;
        } else if name.eq_ignore_ascii_case("LineEditMode") {
            let mode = match value.to_ascii_lowercase().as_str() {
                "overwrite" => LineEditMode::Overwrite,
                "insert" => LineEditMode::Insert,
                _ => return Err("LineEditMode requires Overwrite or Insert"),
            };
            ini_once(
                &mut line_edit_mode,
                mode,
                "LineEditMode may be specified only once",
            )?;
        } else if name.eq_ignore_ascii_case("ColorCodeNumber") {
            parse_color(&mut number, value)?;
        } else if name.eq_ignore_ascii_case("ColorCodeMemory") {
            parse_color(&mut memory, value)?;
        } else if name.eq_ignore_ascii_case("ColorCodeName") {
            parse_color(&mut code_name, value)?;
        } else if name.eq_ignore_ascii_case("tabSize") {
            if later.tab_size {
                ini_once(
                    &mut tab_size,
                    value.parse()?,
                    "tabSize may be specified only once",
                )?;
                later_applied.push("tabSize");
            } else {
                push_distinct(&mut later_inactive, "tabSize");
            }
        } else if name.eq_ignore_ascii_case("ColorCodeComment") {
            if later.comment_color {
                ini_once(
                    &mut comment,
                    color_byte(value).map_err(|_| "ColorCodeComment requires a DOS color byte")?,
                    "ColorCodeComment may be specified only once",
                )?;
                later_applied.push("ColorCodeComment");
            } else {
                push_distinct(&mut later_inactive, "ColorCodeComment");
            }
        } else if name.eq_ignore_ascii_case("SaveEditUndo") {
            if later.save_edit_undo {
                ini_once(
                    &mut save_edit_undo,
                    parse_toggle(value).ok_or("SaveEditUndo requires On or Off")?,
                    "SaveEditUndo may be specified only once",
                )?;
                later_applied.push("SaveEditUndo");
            } else {
                push_distinct(&mut later_inactive, "SaveEditUndo");
            }
        } else if name.eq_ignore_ascii_case("HexLineWidth") {
            if later.hex_line_width {
                ini_once(
                    &mut hex_line_width,
                    value.parse()?,
                    "HexLineWidth may be specified only once",
                )?;
                later_applied.push("HexLineWidth");
            } else {
                push_distinct(&mut later_inactive, "HexLineWidth");
            }
        } else if let Some(canonical) = ADDITIVE_EQUIVALENTS
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(name))
        {
            push_distinct(&mut additive_equivalents, canonical);
        } else if let Some(canonical) = INTENTIONAL_DIFFERENCES
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(name))
        {
            push_distinct(&mut intentional_differences, canonical);
        } else {
            push_distinct_string(&mut unknown, name);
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
            comment,
        },
        restore_mtime_on_exit: restore_mtime_on_exit
            .unwrap_or_else(|| Settings::default().restore_mtime_on_exit),
        save_edit_undo: save_edit_undo.unwrap_or(false),
        startup: start,
        raw_decoder: decoder.unwrap_or_default(),
        // An absent key keeps hiewbie's default, as for the other imported
        // switches; the hiew-8.63 profile carries HIEW's On.
        arm_code_detection: arm_code_detection.unwrap_or(false),
        kbd_flush: flush.unwrap_or(false),
        bar: bar.unwrap_or_default(),
        hex_line_width,
        text: Text {
            wrap: wrap.flatten(),
            tabs: tabs.flatten(),
            tab_size: tab_size.unwrap_or_default(),
            newline: newline.unwrap_or_default(),
            ..Text::default()
        },
        hem_directory,
        cursor: Cursor::from_invert(cursor_invert.unwrap_or(false)),
        line_edit_mode: line_edit_mode.unwrap_or_default(),
        additive_equivalents,
        intentional_differences,
        later_applied,
        later_inactive,
        unknown,
    })
}

fn push_distinct(target: &mut Vec<&'static str>, value: &'static str) {
    if !target.iter().any(|item| item.eq_ignore_ascii_case(value)) {
        target.push(value);
    }
}

fn push_distinct_string(target: &mut Vec<String>, value: &str) {
    if !target.iter().any(|item| item.eq_ignore_ascii_case(value)) {
        target.push(value.to_owned());
    }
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
    *target = Some(color_byte(value)?);
    Ok(())
}

pub(crate) fn color_byte(value: &str) -> Result<u8, &'static str> {
    let value = if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        u8::from_str_radix(hex, 16)
    } else {
        value.parse()
    };
    value.map_err(|_| "Decode colors require a DOS color byte")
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
    use hiewbie_core::instructions::DecodeMode;

    const APPLIED_REFERENCE_KEYS: &[(&str, &str)] = &[
        ("ArmCodeDetection", "On"),
        ("AutoloadOrdinals", "Off"),
        ("Bar", "Percent"),
        ("ColorCodeMemory", "0x1A"),
        ("ColorCodeName", "0x1E"),
        ("ColorCodeNumber", "0x1D"),
        ("CursorShapeInvert", "Off"),
        ("DefaultCodesize", "16"),
        ("JumpTable", "\"ZQS\""),
        ("KbdFlush", "Off"),
        ("LineEditMode", "Overwrite"),
        ("LineFeed", "Auto"),
        ("Mouse", "On"),
        ("StartMode", "Text"),
        ("Tab", "Auto"),
        ("Wrap", "Auto"),
    ];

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
    fn imports_the_edit_mode_and_the_cursor_exchange() {
        let parse = |text: &str| parse_settings(format!("[HiewIni 5.03]\n{text}").as_bytes());
        let settings = parse("CursorShapeInvert = On\nLineEditMode = insert\n").unwrap();
        assert_eq!(settings.cursor, Cursor::from_invert(true));
        assert_ne!(settings.cursor, Cursor::default());
        assert_eq!(settings.line_edit_mode, LineEditMode::Insert);
        for wrong in [
            "CursorShapeInvert = 1",
            "LineEditMode = On",
            "LineEditMode = Insert\nLineEditMode = Insert",
            "CursorShapeInvert = On\nCursorShapeInvert = On",
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn inventories_every_key_name_in_the_owner_hiew_863_configuration() {
        let mut ini = String::from("[HiewIni 5.03]\n");
        for (name, value) in APPLIED_REFERENCE_KEYS {
            ini.push_str(&format!("{name} = {value}\n"));
        }
        for name in ADDITIVE_EQUIVALENTS {
            ini.push_str(&format!("{name} = private-value-not-retained\n"));
        }
        for name in INTENTIONAL_DIFFERENCES {
            ini.push_str(&format!("{name} = private-value-not-retained\n"));
        }
        let settings = parse_settings(ini.as_bytes()).unwrap();
        assert_eq!(APPLIED_REFERENCE_KEYS.len(), 16);
        assert_eq!(settings.additive_equivalents, ADDITIVE_EQUIVALENTS);
        assert_eq!(settings.intentional_differences, INTENTIONAL_DIFFERENCES);
        assert_eq!(
            APPLIED_REFERENCE_KEYS.len()
                + settings.additive_equivalents.len()
                + settings.intentional_differences.len(),
            98
        );
        assert!(settings.unknown.is_empty());
        assert!(!settings.autoload_ordinals);
        assert_eq!(settings.cursor, Cursor::default());
        assert_eq!(settings.line_edit_mode, LineEditMode::Overwrite);
        assert_eq!(settings.code_colors.number, 0x1D);
        assert_eq!(settings.code_colors.memory, 0x1A);
        assert_eq!(settings.code_colors.name, 0x1E);
        assert_eq!(settings.raw_decoder.mode(), Some(DecodeMode::X86_16));
        assert!(settings.arm_code_detection);
        assert_eq!(settings.jump_table.return_key(), 'Z');
        assert_eq!(settings.jump_table.target_keys(), b"QS");
        assert!(!settings.kbd_flush);
        assert_eq!(settings.bar, PositionBar::Percent);
        assert_eq!(settings.text.newline, Newline::Auto);
        assert_eq!(settings.text.tabs, None);
        assert_eq!(settings.text.wrap, None);
        assert!(settings.mouse);
        assert_eq!(settings.startup, Some(StartupView::Text));
    }

    #[test]
    fn bar_is_imported_as_the_position_indicator() {
        for (ini, expected) in [
            (&b"[HiewIni 5.03]\nBar = Left\n"[..], PositionBar::Left),
            (b"[HiewIni 5.03]\nbar = right\n", PositionBar::Right),
            (
                b"[HiewIni 5.03]\nBar = Percent ; title\n",
                PositionBar::Percent,
            ),
            (b"[HiewIni 5.03]\nStartMode = Text\n", PositionBar::Left),
        ] {
            let settings = parse_settings(ini).unwrap();
            assert_eq!(settings.bar, expected);
            assert!(settings.import_notices().is_empty());
        }
        assert!(parse_settings(b"[HiewIni 5.03]\nBar = Top\n").is_err());
        assert!(parse_settings(b"[HiewIni 5.03]\nBar = Left\nBar = Right\n").is_err());
    }

    #[test]
    fn arm_code_detection_is_imported_as_hiews_switch() {
        for (ini, expected) in [
            (&b"[HiewIni 5.03]\nArmCodeDetection = On\n"[..], true),
            (b"[HiewIni 5.03]\narmcodedetection = off\n", false),
            // An absent key keeps hiewbie's default; the hiew-8.63 profile is On.
            (b"[HiewIni 5.03]\nStartMode = Text\n", false),
        ] {
            let settings = parse_settings(ini).unwrap();
            assert_eq!(settings.arm_code_detection, expected);
            assert!(settings.import_notices().is_empty());
        }
        assert!(parse_settings(b"[HiewIni 5.03]\nArmCodeDetection = Yes\n").is_err());
        assert!(
            parse_settings(b"[HiewIni 5.03]\nArmCodeDetection = On\nArmCodeDetection = Off\n")
                .is_err()
        );
    }

    #[test]
    fn hem_path_is_imported_without_granting_or_loading_any_module() {
        let settings =
            parse_settings(b"[HiewIni 5.03]\nHemPath = \"C:\\reference\\Hem\"\n").unwrap();
        assert_eq!(
            settings.hem_directory,
            Some(PathBuf::from(r"C:\reference\Hem"))
        );
        assert!(settings.import_notices().is_empty());
    }

    #[test]
    fn a_relative_hem_path_becomes_an_absolute_folder_beside_the_ini() {
        let resolved = |value: &str, ini: &Path| {
            let source = format!("[HiewIni 5.03]\nHemPath = {value}\n");
            let mut settings = parse_settings(source.as_bytes()).unwrap();
            settings.resolve_relative_paths(ini);
            settings.hem_directory.unwrap()
        };
        let here = std::env::current_dir().unwrap();
        let tools = here.join("tools");
        for (value, expected) in [
            ("Hem", tools.join("Hem")),
            (r".\Hem", tools.join("Hem")),
            (r"Modules\Hem\", tools.join("Modules").join("Hem")),
            ("Modules/Hem", tools.join("Modules").join("Hem")),
            (r"..\Hem", tools.join("..").join("Hem")),
            (r".\", tools.clone()),
        ] {
            assert_eq!(
                resolved(value, &tools.join("hiew8.ini")),
                expected,
                "{value}"
            );
        }
        assert_eq!(resolved(r".\Hem", Path::new("hiew8.ini")), here.join("Hem"));
        assert_eq!(
            resolved(r"D:\Hiew\Hem", &tools.join("hiew8.ini")),
            PathBuf::from(r"D:\Hiew\Hem")
        );
    }

    #[test]
    fn windows_absolute_hem_paths_remain_absolute_on_every_build_host() {
        for path in [
            r"C:\reference\Hem",
            r"\\server\share\Hem",
            r"\Hem",
            "/Hem",
            "//server/share/Hem",
        ] {
            assert!(legacy_path_is_absolute(Path::new(path)), "{path}");
        }
        assert!(!legacy_path_is_absolute(Path::new("Hem")));
    }

    #[test]
    fn reports_equivalent_intentional_and_unknown_names_without_their_values() {
        let settings = parse_settings(
            b"[HiewIni 5.03]\nColorMain = secret-color\nAutoCodeSize = secret-size\nDllNameInComment = secret-name\nMacroStopIfSearchFail = secret-search\nMacroDelay = secret-delay\nFutureSetting = secret-future\n",
        )
        .unwrap();
        let notices = settings.import_notices();
        assert_eq!(notices.len(), 3);
        assert!(notices[0].contains("hiewbie equivalents"));
        assert!(notices[0].contains("ColorMain"));
        assert!(notices[1].contains("intentionally not applied"));
        assert!(notices[1].contains("AutoCodeSize"));
        assert!(notices[1].contains("DllNameInComment"));
        assert!(notices[1].contains("MacroStopIfSearchFail"));
        assert!(notices[1].contains("MacroDelay"));
        assert!(notices[2].contains("FutureSetting"));
        assert!(!notices.join(" ").contains("secret"));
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
