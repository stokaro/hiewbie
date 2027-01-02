//! Versioned local preferences. Document positions belong to the separate state file.

pub(crate) mod cursor;
pub(crate) mod extension_data;
pub(crate) mod extension_grants;
pub(crate) mod hem_grants;
mod spill;
pub(crate) mod state;
mod storage;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use hiewbie_core::{
    Command, JumpTable, SearchSeed, ViewControl, ViewMode, instructions::DecodeMode,
};
use hiewbie_hem::portable::{self, ModuleOverride, ResourcePolicy};
use serde::{Deserialize, Serialize};

use self::cursor::{Cursor, LineEditMode};
use crate::hiew_ini::{self, CodeColors};

pub(crate) use storage::same_location;

const VERSION: u32 = 1;
const MAX_CONFIG_BYTES: usize = 64 * 1024;
const MAX_PROFILES: usize = 32;
const MAX_ALIASES: usize = 48;
const CLASSIC: &str = "classic";
const BUILT_INS: &[&str] = &[
    CLASSIC,
    "high-contrast",
    "monochrome",
    "forest",
    "hiew-8.63",
];

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Options {
    pub(crate) ini: Option<PathBuf>,
    pub(crate) ini_mode: Option<hiew_ini::Mode>,
    pub(crate) tab_size: Option<TabSize>,
    pub(crate) comment_color: Option<u8>,
    pub(crate) hex_line_width: Option<HexLineWidth>,
    pub(crate) later_keys: Option<bool>,
    pub(crate) save_edit_undo: Option<bool>,
    pub(crate) alert_sound: Option<bool>,
    pub(crate) config: Option<PathBuf>,
    pub(crate) state: Option<PathBuf>,
    pub(crate) profile: Option<String>,
    pub(crate) theme: Option<Theme>,
    pub(crate) wide: Option<bool>,
    pub(crate) bar: Option<PositionBar>,
    pub(crate) flush: Option<bool>,
    pub(crate) naked: Option<bool>,
    pub(crate) write: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Theme {
    #[default]
    Classic,
    HighContrast,
    Monochrome,
    Forest,
}

impl Theme {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text {
            "classic" => Some(Self::Classic),
            "high-contrast" => Some(Self::HighContrast),
            "monochrome" => Some(Self::Monochrome),
            "forest" => Some(Self::Forest),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum StartupView {
    #[default]
    Text,
    Hex,
    Code,
}

impl From<StartupView> for ViewMode {
    fn from(value: StartupView) -> Self {
        match value {
            StartupView::Text => Self::Text,
            StartupView::Hex => Self::Hex,
            StartupView::Code => Self::Code,
        }
    }
}

impl From<ViewMode> for StartupView {
    fn from(value: ViewMode) -> Self {
        match value {
            ViewMode::Text => Self::Text,
            ViewMode::Hex => Self::Hex,
            ViewMode::Code => Self::Code,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Decoder {
    #[default]
    Auto,
    X86_16,
    X86_32,
    X86_64,
    Arm,
    Thumb,
    Aarch64,
}

impl Decoder {
    pub(crate) const fn mode(self) -> Option<DecodeMode> {
        Some(match self {
            Self::Auto => return None,
            Self::X86_16 => DecodeMode::X86_16,
            Self::X86_32 => DecodeMode::X86_32,
            Self::X86_64 => DecodeMode::X86_64,
            Self::Arm => DecodeMode::Arm,
            Self::Thumb => DecodeMode::Thumb,
            Self::Aarch64 => DecodeMode::Aarch64,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Newline {
    #[default]
    Auto,
    #[serde(rename = "crlf")]
    CrLf,
    Cr,
    Lf,
    Null,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Encoding {
    #[default]
    Auto,
    Cp437,
    Cp866,
    Utf8,
    Utf16Le,
    Utf16Be,
    Native(hiewbie_core::encoding::EncodingId),
}

impl Serialize for Encoding {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(match self {
            Self::Auto => "auto",
            Self::Cp437 => "cp437",
            Self::Cp866 => "cp866",
            Self::Utf8 => "utf-8",
            Self::Utf16Le => "utf-16le",
            Self::Utf16Be => "utf-16be",
            Self::Native(id) => id.as_str(),
        })
    }
}

impl<'de> Deserialize<'de> for Encoding {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Ok(match name.as_str() {
            "auto" => Self::Auto,
            "cp437" => Self::Cp437,
            "cp866" => Self::Cp866,
            "utf-8" => Self::Utf8,
            "utf-16le" => Self::Utf16Le,
            "utf-16be" => Self::Utf16Be,
            _ => Self::Native(hiewbie_core::encoding::resolve(&name).ok_or_else(|| {
                serde::de::Error::custom(format!("unknown native text encoding: {name}"))
            })?),
        })
    }
}

/// The baseline always retains HIEW 8.63's asymmetric backward tab scan.
/// Other widths are explicitly selected hiewbie settings.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "u8")]
pub(crate) struct TabSize(u8);

impl TabSize {
    pub(crate) const MAX: usize = 32;

    pub(crate) fn columns(self) -> usize {
        usize::from(self.0)
    }

    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for TabSize {
    fn default() -> Self {
        Self(8)
    }
}

impl TryFrom<u8> for TabSize {
    type Error = &'static str;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        if (1..=Self::MAX).contains(&usize::from(value)) {
            Ok(Self(value))
        } else {
            Err("tabSize requires an integer from 1 to 32")
        }
    }
}

impl std::str::FromStr for TabSize {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.parse::<u8>()
            .map_err(|_| "tabSize requires an integer from 1 to 32")?
            .try_into()
    }
}

/// The bytes of a fixed Hex row. HIEW 8.88 names the INI key; the accepted
/// range is hiewbie's.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "u8")]
pub(crate) struct HexLineWidth(u8);

impl HexLineWidth {
    const MAX: u8 = 64;
    const RANGE: &str = "HexLineWidth requires an integer from 1 to 64";

    pub(crate) fn bytes(self) -> usize {
        usize::from(self.0)
    }
}

impl Default for HexLineWidth {
    fn default() -> Self {
        Self(16)
    }
}

impl TryFrom<u8> for HexLineWidth {
    type Error = &'static str;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        if (1..=Self::MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(Self::RANGE)
        }
    }
}

impl std::str::FromStr for HexLineWidth {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.parse::<u8>().map_err(|_| Self::RANGE)?.try_into()
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Text {
    pub(crate) encoding: Encoding,
    pub(crate) xlt_code_page: Option<u16>,
    pub(crate) newline: Newline,
    pub(crate) wrap: Option<bool>,
    pub(crate) tabs: Option<bool>,
    #[serde(skip_serializing_if = "TabSize::is_default")]
    pub(crate) tab_size: TabSize,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
struct HemResourceOverride {
    module_bytes: Option<u64>,
    total_module_bytes: Option<u64>,
    module_count: Option<u32>,
    memory_bytes: Option<u64>,
    /// Omitted when absent, so rewriting a file from before this field
    /// leaves its shape unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    address_space_bytes: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
struct PortableHemResources {
    module_bytes: Option<u64>,
    total_module_bytes: Option<u64>,
    module_count: Option<u32>,
    memory_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    address_space_bytes: Option<u64>,
    overrides: BTreeMap<String, HemResourceOverride>,
}

impl PortableHemResources {
    fn policy(&self) -> Result<ResourcePolicy, String> {
        let defaults = ResourcePolicy::default();
        let mut overrides = Vec::with_capacity(self.overrides.len());
        for (identity, limits) in &self.overrides {
            let digest = portable::parse_digest(identity)
                .map_err(|error| format!("hem.portable.overrides {identity:?}: {error}"))?;
            overrides.push(ModuleOverride {
                digest,
                module_bytes: limits.module_bytes,
                total_module_bytes: limits.total_module_bytes,
                module_count: limits.module_count,
                memory_bytes: limits.memory_bytes,
                address_space_bytes: limits.address_space_bytes,
            });
        }
        let policy = ResourcePolicy {
            module_bytes: self.module_bytes.unwrap_or(defaults.module_bytes),
            total_module_bytes: self
                .total_module_bytes
                .unwrap_or(defaults.total_module_bytes),
            module_count: self.module_count.unwrap_or(defaults.module_count),
            memory_bytes: self.memory_bytes.unwrap_or(defaults.memory_bytes),
            address_space_bytes: self
                .address_space_bytes
                .unwrap_or(defaults.address_space_bytes),
            overrides,
        };
        policy
            .validate()
            .map_err(|error| format!("hem.portable: {error}"))?;
        Ok(policy)
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Hem {
    portable: PortableHemResources,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Context {
    TextView,
    HexView,
    CodeView,
    TextEdit,
    HexEdit,
    CodeEdit,
}

impl Context {
    pub(crate) const fn for_editor(mode: ViewMode, editing: bool) -> Self {
        match (mode, editing) {
            (ViewMode::Text, false) => Self::TextView,
            (ViewMode::Text, true) => Self::TextEdit,
            (ViewMode::Hex, false) => Self::HexView,
            (ViewMode::Hex, true) => Self::HexEdit,
            (ViewMode::Code, false) => Self::CodeView,
            (ViewMode::Code, true) => Self::CodeEdit,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Key {
    context: Context,
    key: String,
    command: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Alias {
    pub(crate) context: Context,
    pub(crate) slot: u8,
    pub(crate) command: Command,
}

fn alias_command(context: Context, id: &str) -> Option<Command> {
    use Context::*;
    let viewing = matches!(context, TextView | HexView | CodeView);
    Some(match id {
        "view.help" => Command::ViewControl(ViewControl::Help),
        "file.browse" if viewing => Command::BrowseFiles,
        "navigate.open-goto" if viewing => Command::ViewControl(ViewControl::Goto),
        "search.open" if viewing => Command::ViewControl(ViewControl::Search),
        "search.open-16-bytes" if viewing => {
            Command::ViewControl(ViewControl::SearchBytes(SearchSeed::Short))
        }
        "search.open-48-bytes" if viewing => {
            Command::ViewControl(ViewControl::SearchBytes(SearchSeed::Long))
        }
        "search.repeat" if viewing => Command::ViewControl(ViewControl::RepeatSearch),
        "tools.calculator" => Command::OpenCalculator,
        "tools.strings" if viewing => Command::OpenStrings,
        "patch.review" => Command::ReviewPatches,
        "edit.undo" if !viewing => Command::Undo,
        "edit.redo" if !viewing => Command::Redo,
        "edit.open-assembly" if context == CodeEdit => Command::OpenAssembly,
        _ => return None,
    })
}

/// What opening an archive shows.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Archives {
    /// What the user answers to a question.
    #[default]
    Ask,
    /// Its members, in the list of files.
    List,
    /// Its bytes, as in HIEW 8.63.
    Bytes,
}

impl Archives {
    pub(crate) const fn purpose(self) -> hiewbie::archive::Purpose {
        match self {
            Self::Ask => hiewbie::archive::Purpose::Ask,
            Self::List => hiewbie::archive::Purpose::Browse,
            Self::Bytes => hiewbie::archive::Purpose::Bytes,
        }
    }
}

/// What opening a file without a revision-matched sidecar does with a
/// HIEW `.names` file beside it. HIEW 8.63 always loads it.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AutoloadNames {
    /// Ask whenever such a file is opened.
    #[default]
    Ask,
    /// Import it without asking.
    Always,
    Never,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Layout {
    pub(crate) wide: bool,
    /// Show the Inspector at startup when the wide view has spare columns.
    pub(crate) inspector: bool,
    pub(crate) instruction_descriptions: bool,
    /// HIEW's `Bar`: where Hex, Text and Decode show the file position.
    pub(crate) bar: PositionBar,
    /// Start Hex with this fixed row width instead of the adaptive one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) hex_line_width: Option<HexLineWidth>,
}

/// The position indicator of the document views.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum PositionBar {
    /// A bar in the first column.
    #[default]
    Left,
    /// A bar in the last column.
    Right,
    /// A number at the start of the title row.
    Percent,
}

impl PositionBar {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        [
            ("left", Self::Left),
            ("right", Self::Right),
            ("percent", Self::Percent),
        ]
        .into_iter()
        .find_map(|(name, bar)| text.eq_ignore_ascii_case(name).then_some(bar))
    }
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            wide: true,
            inspector: true,
            instruction_descriptions: true,
            bar: PositionBar::default(),
            hex_line_width: None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Profile {
    pub(crate) theme: Theme,
    pub(crate) layout: Layout,
    pub(crate) startup: Option<StartupView>,
    pub(crate) raw_decoder: Decoder,
    /// HIEW 8.63's `ArmCodeDetection`: start an unrecognized file in A32 when
    /// its first words look like ARM code (UX register RAW-01).
    pub(crate) arm_code_detection: bool,
    /// hiewbie's own detectors for raw A32, Thumb, AArch64 and RISC-V code.
    pub(crate) raw_code_detection: bool,
    pub(crate) text: Text,
    pub(crate) kbd_flush: bool,
    pub(crate) remember_position: bool,
    pub(crate) mouse: bool,
    pub(crate) cursor: Cursor,
    /// The mode in which every edit field opens. Insert switches one field.
    pub(crate) line_edit_mode: LineEditMode,
    pub(crate) autoload_ordinals: bool,
    /// What opening a file without a sidecar does with `<file>.names` (H22-17).
    pub(crate) autoload_names: AutoloadNames,
    /// The same for the linker map `<file>.map` beside a PE file (H22-20).
    pub(crate) autoload_map: AutoloadNames,
    /// Ask before an instruction that is longer than the old one overwrites
    /// the bytes after it (H20-03).
    pub(crate) confirm_longer_instruction: bool,
    /// What opening an archive shows (ARC-01).
    pub(crate) archives: Archives,
    pub(crate) restore_mtime: bool,
    /// Keep the bytes that saved edits replaced, for F3 in a later visit
    /// (SAV-02).
    pub(crate) save_edit_undo: bool,
    /// Ring the bell of the terminal when a red window opens. Alt+B switches it
    /// for the session.
    pub(crate) alert_sound: bool,
    /// The initial Alt+F11 Naked state: Decode shows encoded ARM PC-relative
    /// operands and no PE import names.
    pub(crate) naked_operands: bool,
    pub(crate) code_colors: CodeColors,
    /// Use the keys that HIEW 8.79, 8.81 and 8.89 changed instead of 8.63's.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) later_keys: bool,
    pub(crate) hem_directory: Option<PathBuf>,
    jump_table: String,
    aliases: Vec<Key>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            theme: Theme::Classic,
            layout: Layout::default(),
            startup: None,
            raw_decoder: Decoder::Auto,
            arm_code_detection: false,
            raw_code_detection: true,
            text: Text::default(),
            kbd_flush: false,
            remember_position: false,
            mouse: true,
            cursor: Cursor::default(),
            line_edit_mode: LineEditMode::default(),
            autoload_ordinals: false,
            autoload_names: AutoloadNames::Ask,
            autoload_map: AutoloadNames::Ask,
            confirm_longer_instruction: true,
            archives: Archives::Ask,
            restore_mtime: true,
            save_edit_undo: false,
            alert_sound: false,
            naked_operands: false,
            code_colors: CodeColors::default(),
            later_keys: false,
            hem_directory: None,
            jump_table: "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ".into(),
            aliases: Vec::new(),
        }
    }
}

impl Profile {
    fn builtin(name: &str) -> Option<Self> {
        let mut profile = Self::default();
        match name {
            CLASSIC => {}
            "high-contrast" => profile.theme = Theme::HighContrast,
            "monochrome" => profile.theme = Theme::Monochrome,
            "forest" => profile.theme = Theme::Forest,
            "hiew-8.63" => {
                profile.startup = Some(StartupView::Text);
                profile.raw_decoder = Decoder::X86_16;
                profile.arm_code_detection = true;
                profile.raw_code_detection = false;
                profile.autoload_names = AutoloadNames::Always;
                // HIEW 8.63 reads no map when it opens a file.
                profile.autoload_map = AutoloadNames::Never;
                profile.confirm_longer_instruction = false;
                profile.archives = Archives::Bytes;
                profile.kbd_flush = true;
                profile.code_colors.number = 0x1d;
                profile.code_colors.memory = 0x1a;
            }
            _ => return None,
        }
        Some(profile)
    }

    fn from_ini(value: hiew_ini::Settings) -> Self {
        let mut jump_table = value.jump_table.return_key().to_string();
        jump_table.extend(
            value
                .jump_table
                .target_keys()
                .iter()
                .map(|byte| char::from(*byte)),
        );
        Self {
            layout: Layout {
                bar: value.bar,
                hex_line_width: value.hex_line_width,
                ..Layout::default()
            },
            startup: value.startup,
            raw_decoder: value.raw_decoder,
            arm_code_detection: value.arm_code_detection,
            // An INI file describes HIEW, which has only the ARM rule.
            raw_code_detection: false,
            text: value.text,
            kbd_flush: value.kbd_flush,
            mouse: value.mouse,
            autoload_ordinals: value.autoload_ordinals,
            restore_mtime: value.restore_mtime_on_exit,
            save_edit_undo: value.save_edit_undo,
            cursor: value.cursor,
            line_edit_mode: value.line_edit_mode,
            code_colors: value.code_colors,
            hem_directory: value.hem_directory,
            jump_table,
            ..Self::default()
        }
    }

    fn keys(&self) -> Result<(JumpTable, Vec<Alias>), String> {
        if let Some(number) = self.text.xlt_code_page {
            let valid = hiewbie_core::encoding::resolve(&number.to_string()).is_some_and(|id| {
                matches!(
                    id.profile().backend,
                    hiewbie_core::encoding::CodecBackend::SingleByte(_)
                )
            });
            if !valid {
                return Err(format!(
                    "XLT console code page {number} is not a native single-byte mapping"
                ));
            }
        }
        let table = self
            .jump_table
            .parse()
            .map_err(|error| format!("jump_table: {error}"))?;
        if self.aliases.len() > MAX_ALIASES {
            return Err(format!("aliases exceeds the {MAX_ALIASES}-binding limit"));
        }
        let mut seen = BTreeSet::new();
        let mut aliases = Vec::new();
        for entry in &self.aliases {
            let slot = entry.key.strip_prefix("Alt+Shift+F")
                .and_then(|slot| slot.parse::<u8>().ok())
                .filter(|slot| (1..=12).contains(slot))
                .ok_or_else(|| format!("{:?}: {} conflicts with the reserved key map. Use Alt+Shift+F1 through Alt+Shift+F12", entry.context, entry.key))?;
            if !seen.insert((entry.context, slot)) {
                return Err(format!(
                    "{:?}: Alt+Shift+F{slot} is already assigned",
                    entry.context
                ));
            }
            let command = alias_command(entry.context, &entry.command).ok_or_else(|| {
                format!(
                    "{:?}: {} is not an aliasable command in this context",
                    entry.context, entry.command
                )
            })?;
            aliases.push(Alias {
                context: entry.context,
                slot,
                command,
            });
        }
        Ok((table, aliases))
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    version: u32,
    active: String,
    #[serde(default)]
    hem: Hem,
    #[serde(default)]
    spill: spill::Spill,
    #[serde(deserialize_with = "read_profiles")]
    profiles: BTreeMap<String, Profile>,
}

fn read_profiles<'de, D>(deserializer: D) -> Result<BTreeMap<String, Profile>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::{Error, MapAccess, Visitor};

    struct Profiles;
    impl<'de> Visitor<'de> for Profiles {
        type Value = BTreeMap<String, Profile>;

        fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(
                out,
                "an object of up to {MAX_PROFILES} distinct named profiles"
            )
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut profiles = BTreeMap::new();
            while let Some(name) = map.next_key::<String>()? {
                if profiles.len() == MAX_PROFILES {
                    return Err(A::Error::custom(format!(
                        "configuration exceeds the {MAX_PROFILES}-profile limit"
                    )));
                }
                if !valid_name(&name) {
                    return Err(A::Error::custom(format!("invalid profile name {name:?}")));
                }
                match profiles.entry(name) {
                    std::collections::btree_map::Entry::Vacant(slot) => {
                        slot.insert(map.next_value()?);
                    }
                    std::collections::btree_map::Entry::Occupied(slot) => {
                        return Err(A::Error::custom(format!(
                            "duplicate profile {:?}",
                            slot.key()
                        )));
                    }
                }
            }
            Ok(profiles)
        }
    }

    deserializer.deserialize_map(Profiles)
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            version: VERSION,
            active: CLASSIC.into(),
            hem: Hem::default(),
            spill: spill::Spill::default(),
            profiles: BTreeMap::new(),
        }
    }
}

impl Preferences {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        // Read the envelope before attempting to interpret a different version.
        #[derive(Deserialize)]
        struct Version {
            version: u32,
        }
        let version: Version = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        if version.version != VERSION {
            return Err(format!(
                "unsupported configuration version {}. Expected version {VERSION}",
                version.version
            ));
        }
        let config: Self = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        for (name, profile) in &config.profiles {
            profile
                .keys()
                .map_err(|error| format!("profile {name:?}: {error}"))?;
        }
        config.hem.portable.policy()?;
        config.select(&config.active)?;
        Ok(config)
    }

    fn select(&self, name: &str) -> Result<Profile, String> {
        self.profiles
            .get(name)
            .cloned()
            .or_else(|| Profile::builtin(name))
            .ok_or_else(|| {
                format!(
                    "unknown profile {name:?}. Built-in profiles are {}",
                    BUILT_INS.join(", ")
                )
            })
    }
}

/// A stored profile name. The period admits the built-in `hiew-8.63`, which
/// `--write-config` stores under its own name.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

#[derive(Default)]
pub(crate) struct Settings {
    pub(crate) profile: Profile,
    pub(crate) hem: ResourcePolicy,
    pub(crate) spill: hiewbie_core::SpillLimits,
    pub(crate) pending_journal: bool,
    pub(crate) jump_table: JumpTable,
    pub(crate) aliases: Vec<Alias>,
    pub(crate) state_path: Option<PathBuf>,
    pub(crate) ini_path: Option<PathBuf>,
    pub(crate) warnings: Vec<String>,
    /// Informational legacy-INI compatibility diagnostics. Unlike malformed
    /// configuration errors, these do not prevent `--write-config` from
    /// migrating the settings that hiewbie can represent.
    pub(crate) ini_notices: Vec<String>,
}

impl Settings {
    pub(crate) fn resolve(options: &Options) -> Self {
        resolve(options, config_path(), state_path()).0
    }

    pub(crate) fn write(options: &Options, path: &Path) -> Result<Vec<String>, String> {
        let (settings, mut config, active) = resolve(options, config_path(), state_path());
        if let Some(error) = settings.warnings.first() {
            return Err(error.clone());
        }
        if settings
            .ini_path
            .as_deref()
            .is_some_and(|ini| same_location(ini, path))
            || settings
                .state_path
                .as_deref()
                .is_some_and(|state| same_location(state, path))
        {
            return Err(
                "choose a configuration destination distinct from the INI and state files".into(),
            );
        }
        let existing = storage::read(path, MAX_CONFIG_BYTES)?;
        if let Some(bytes) = &existing {
            Preferences::parse(bytes).map_err(|error| {
                format!("cannot replace configuration {}: {error}", path.display())
            })?;
        }
        config.profiles.insert(active.clone(), settings.profile);
        config.active = active;
        let bytes = storage::json(&config, MAX_CONFIG_BYTES)?;
        Preferences::parse(&bytes)?;
        storage::write(path, &bytes, existing.is_some())?;
        Ok(settings.ini_notices)
    }
}

fn resolve(
    options: &Options,
    default_config: Option<PathBuf>,
    default_state: Option<PathBuf>,
) -> (Settings, Preferences, String) {
    let mut settings = Settings::default();
    let mut config = Preferences::default();
    let mut config_source = None;
    let requested = options.config.as_deref().or(default_config.as_deref());
    if let Some(path) = requested.filter(|_| options.ini.is_none()) {
        match storage::read(path, MAX_CONFIG_BYTES) {
            Ok(Some(bytes)) => {
                config_source = Some(path.to_path_buf());
                match Preferences::parse(&bytes) {
                    Ok(value) => config = value,
                    Err(error) => settings.warnings.push(format!(
                        "Invalid configuration {}: {error}. Using built-in settings",
                        path.display()
                    )),
                }
            }
            Ok(None) if options.config.is_some() => {
                config_source = Some(path.to_path_buf());
                settings.warnings.push(format!(
                    "Configuration {} was not found. Using built-in settings",
                    path.display()
                ));
            }
            Ok(None) => {}
            Err(error) => {
                config_source = Some(path.to_path_buf());
                settings.warnings.push(error);
            }
        }
    }
    // An unreadable or invalid configuration may contain a journal opt-out.
    // Do not write persistent draft bytes on a configuration fallback.
    settings.pending_journal = config.spill.journal && settings.warnings.is_empty();
    let mut active = options
        .profile
        .as_deref()
        .unwrap_or(&config.active)
        .to_owned();
    if config_source.is_none() {
        let later = options.ini_mode == Some(hiew_ini::Mode::Later) && options.profile.is_none();
        let fields = hiew_ini::LaterFields {
            tab_size: later && options.tab_size.is_none(),
            comment_color: later && options.comment_color.is_none(),
            hex_line_width: later && options.hex_line_width.is_none(),
            save_edit_undo: later && options.save_edit_undo.is_none(),
        };
        match hiew_ini::find_settings(options.ini.as_deref(), fields) {
            Ok(Some((path, mut value))) => {
                value.resolve_relative_paths(&path);
                settings.ini_path = Some(path);
                settings.ini_notices.extend(value.import_notices());
                if options.profile.is_none() {
                    active = "imported".into();
                    config
                        .profiles
                        .insert(active.clone(), Profile::from_ini(value));
                }
            }
            Ok(None) => {}
            Err(error) => settings
                .warnings
                .push(format!("{error}. Using built-in settings")),
        }
    }
    match config.select(&active) {
        Ok(profile) => settings.profile = profile,
        Err(error) => {
            settings
                .warnings
                .push(format!("{error}. Using the classic profile"));
            active = CLASSIC.into();
        }
    }
    settings.spill = config.spill.into();
    match config.hem.portable.policy() {
        Ok(policy) => settings.hem = policy,
        Err(error) => settings.warnings.push(format!(
            "Invalid HEM resource settings: {error}. Using built-in limits"
        )),
    }
    if let Some(theme) = options.theme {
        settings.profile.theme = theme;
    }
    if let Some(wide) = options.wide {
        settings.profile.layout.wide = wide;
    }
    if let Some(bar) = options.bar {
        settings.profile.layout.bar = bar;
    }
    if let Some(width) = options.hex_line_width {
        settings.profile.layout.hex_line_width = Some(width);
    }
    if let Some(later) = options.later_keys {
        settings.profile.later_keys = later;
    }
    if let Some(keep) = options.save_edit_undo {
        settings.profile.save_edit_undo = keep;
    }
    if let Some(sound) = options.alert_sound {
        settings.profile.alert_sound = sound;
    }
    if let Some(size) = options.tab_size {
        settings.profile.text.tab_size = size;
    }
    if let Some(color) = options.comment_color {
        settings.profile.code_colors.comment = Some(color);
    }
    if let Some(flush) = options.flush {
        settings.profile.kbd_flush = flush;
    }
    if let Some(naked) = options.naked {
        settings.profile.naked_operands = naked;
    }
    match settings.profile.keys() {
        Ok((table, aliases)) => {
            settings.jump_table = table;
            settings.aliases = aliases;
        }
        Err(error) => settings.warnings.push(error),
    }
    let state_path = options
        .state
        .clone()
        .or(default_state.filter(|_| settings.profile.remember_position));
    if let Some(path) = state_path {
        let config = config_source
            .as_deref()
            .or(requested)
            .or(settings.ini_path.as_deref());
        if config.is_some_and(|config| same_location(config, &path))
            || options
                .ini
                .as_deref()
                .or(settings.ini_path.as_deref())
                .is_some_and(|ini| same_location(ini, &path))
        {
            settings.warnings.push(format!(
                "State {} shares the configuration path. State is disabled",
                path.display()
            ));
        } else {
            settings.state_path = Some(path);
        }
    }
    (settings, config, active)
}

fn config_path() -> Option<PathBuf> {
    config_directory().map(|parent| parent.join("settings.json"))
}

fn state_path() -> Option<PathBuf> {
    state_directory().map(|directory| directory.join("session.json"))
}

/// Pending edits that a large operation keeps on disk (ADR 0017).
pub(crate) fn spill_directory() -> Option<PathBuf> {
    state_directory().map(|directory| directory.join("spill"))
}

/// Private data of extensions, one file each.
pub(crate) fn extension_data_directory() -> Option<PathBuf> {
    state_directory().map(|directory| directory.join("extensions"))
}

pub(crate) fn state_directory() -> Option<PathBuf> {
    #[cfg(windows)]
    let directory = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let directory = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")));
    Some(directory?.join("hiewbie"))
}

/// A file loads the extensions here that claim it, and the first list of
/// extensions loads all of them.
pub(crate) fn extension_directory() -> Option<PathBuf> {
    config_directory().map(|parent| parent.join("extensions"))
}

/// Saved Allow and Deny decisions for edit extensions.
pub(crate) fn extension_grants_path() -> Option<PathBuf> {
    config_directory().map(|parent| parent.join("extension-grants.json"))
}

/// Saved grants to run original HEM modules through an isolated helper.
pub(crate) fn hem_grants_path() -> Option<PathBuf> {
    config_directory().map(|parent| parent.join("hem-grants.json"))
}

fn config_directory() -> Option<PathBuf> {
    #[cfg(windows)]
    let directory = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let directory = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
    Some(directory?.join("hiewbie"))
}

#[cfg(test)]
mod tests;
