//! Format views that extensions contribute (ADR 0015, format-view point 1).
//!
//! A plugin that declares `contributes=format-view@1` shows its own pages on
//! F8 for a file that no built-in format claims, or for any file when the user
//! names it with `analysis.set-format-view`. A page is a report of view rows,
//! some of which open a child page and some of which are fields that the user
//! can edit. The host draws the pages, asks for a value in the input of the
//! field's kind and turns the value into the bytes of the field. The plugin
//! then proposes the change, which goes through the ordinary review.
//!
//! This module holds what both frontends and the plugin runtime share: the
//! choice of the view, the declared fields and the conversion of their values.
//! Nothing here runs guest code.

use std::fmt;
use std::str::FromStr;

use crate::FileOffset;
use crate::extensions::Signature;
use crate::instructions::ContributedName;

/// The most rows of a page that open a child page.
pub const MAX_PAGE_LINKS: usize = 64;
/// The most editable fields of a page.
pub const MAX_PAGE_FIELDS: usize = 256;
/// The most options of a `choice` field.
pub const MAX_FIELD_OPTIONS: usize = 16;
/// The most characters of a field name or an option label.
pub const MAX_FIELD_NAME_CHARS: usize = 40;
/// The most bytes of a number, bit or choice field.
pub const MAX_NUMBER_FIELD_BYTES: u8 = 8;
/// The most bytes of a text field.
pub const MAX_TEXT_FIELD_BYTES: u8 = 64;
/// The most ranges of one field proposal.
pub const MAX_FIELD_PATCHES: usize = 16;
/// The most bytes of one range of a field proposal.
pub const MAX_PATCH_BYTES: usize = 256;
/// The most pages open at once: the header and the child pages above it.
pub const MAX_PAGE_DEPTH: usize = 16;

/// A format view of a loaded plugin, named by the plugin id.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContributedFormatView {
    /// The plugin id.
    pub plugin: ContributedName,
    /// The plugin's name, for messages.
    pub title: String,
    /// The plugin's `format=` signatures, for the automatic choice.
    pub signatures: Vec<Signature>,
    /// Version 2 of the point: the plugin describes whole screens (see
    /// [`crate::extension_screen`]) instead of pages of rows.
    pub screens: bool,
}

/// Which extension's view F8 opens.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum ViewChoice {
    /// The view of a loaded plugin whose `format=` signature matches a file
    /// that no built-in format claims, unless the user set raw addressing or
    /// a raw base: the same rule as for address maps.
    #[default]
    Auto,
    /// No extension's view; F8 shows the editor's own page.
    Off,
    /// The view of this plugin, for any file.
    Selected(ContributedName),
}

impl fmt::Display for ViewChoice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::Off => formatter.write_str("none"),
            Self::Selected(plugin) => formatter.write_str(plugin.as_str()),
        }
    }
}

/// `auto`, `none` or a plugin id.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParseViewChoiceError;

impl fmt::Display for ParseViewChoiceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("expected auto, none, or the id of an extension")
    }
}

impl FromStr for ViewChoice {
    type Err = ParseViewChoiceError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "auto" => Ok(Self::Auto),
            "none" => Ok(Self::Off),
            _ => ContributedName::plugin_id(value)
                .map(Self::Selected)
                .ok_or(ParseViewChoiceError),
        }
    }
}

/// How the host asks for the value of a field and turns it into bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldKind {
    /// An unsigned number, least significant byte first, entered in
    /// hexadecimal or in decimal with the suffix `t`.
    UintLe,
    /// An unsigned number, most significant byte first.
    UintBe,
    /// The bits of an unsigned little-endian number, entered as binary
    /// digits, the most significant first.
    Bits,
    /// Printable ASCII, padded with zero bytes.
    Text,
    /// One of the options of the field, stored as its little-endian value.
    Choice,
}

impl FieldKind {
    pub const ALL: [Self; 5] = [
        Self::UintLe,
        Self::UintBe,
        Self::Bits,
        Self::Text,
        Self::Choice,
    ];

    /// The name in a `W` record.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::UintLe => "uint-le",
            Self::UintBe => "uint-be",
            Self::Bits => "bits",
            Self::Text => "text",
            Self::Choice => "choice",
        }
    }

    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// The most bytes of a field of this kind.
    #[must_use]
    pub const fn max_len(self) -> u8 {
        match self {
            Self::Text => MAX_TEXT_FIELD_BYTES,
            Self::UintLe | Self::UintBe | Self::Bits | Self::Choice => MAX_NUMBER_FIELD_BYTES,
        }
    }

    /// What to enter, for the line below the input.
    #[must_use]
    pub const fn hint(self) -> &'static str {
        match self {
            Self::UintLe | Self::UintBe => "a hexadecimal number, or decimal with the suffix t",
            Self::Bits => "binary digits, the highest bit first",
            Self::Text => "printable ASCII text",
            Self::Choice => "one of the values",
        }
    }
}

/// A value of a `choice` field and its label.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldOption {
    pub value: u64,
    pub label: String,
}

/// A field that a page declares with a `W` record and its `O` records.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormatField {
    /// The plugin's number for the field, which the edit event passes back.
    pub id: u16,
    pub offset: FileOffset,
    /// 1 to the most bytes of the kind.
    pub len: u8,
    pub kind: FieldKind,
    pub name: String,
    /// The options of a `choice` field, in the plugin's order.
    pub options: Vec<FieldOption>,
}

impl FormatField {
    /// The end of the field in the document.
    #[must_use]
    pub fn end(&self) -> u64 {
        self.offset.get().saturating_add(u64::from(self.len))
    }

    /// The largest value that fits the field.
    #[must_use]
    pub fn max_value(&self) -> u64 {
        match self.len {
            8.. => u64::MAX,
            len => (1u64 << (u32::from(len) * 8)) - 1,
        }
    }

    /// The bytes as a little-endian number.
    fn little_endian(bytes: &[u8]) -> u64 {
        bytes
            .iter()
            .take(8)
            .rev()
            .fold(0, |value, byte| (value << 8) | u64::from(*byte))
    }

    /// The current value as the input shows it at first, from the bytes of
    /// the field in the document.
    #[must_use]
    pub fn shown(&self, current: &[u8]) -> String {
        let len = usize::from(self.len);
        let current = &current[..current.len().min(len)];
        match self.kind {
            FieldKind::UintLe => {
                format!("{:0width$X}", Self::little_endian(current), width = len * 2)
            }
            FieldKind::UintBe => {
                let value = current
                    .iter()
                    .fold(0u64, |value, byte| (value << 8) | u64::from(*byte));
                format!("{value:0width$X}", width = len * 2)
            }
            FieldKind::Bits => {
                format!("{:0width$b}", Self::little_endian(current), width = len * 8)
            }
            FieldKind::Text => current
                .iter()
                .take_while(|byte| **byte != 0)
                .map(|byte| {
                    if (b' '..=b'~').contains(byte) {
                        char::from(*byte)
                    } else {
                        '.'
                    }
                })
                .collect(),
            FieldKind::Choice => {
                let value = Self::little_endian(current);
                self.options
                    .iter()
                    .find(|option| option.value == value)
                    .map(|option| option.label.clone())
                    .unwrap_or_default()
            }
        }
    }

    /// The most characters the input takes.
    #[must_use]
    pub fn max_chars(&self) -> usize {
        let len = usize::from(self.len);
        match self.kind {
            // Up to 20 decimal digits and the suffix.
            FieldKind::UintLe | FieldKind::UintBe => 21,
            FieldKind::Bits => len * 8,
            FieldKind::Text => len,
            FieldKind::Choice => MAX_FIELD_NAME_CHARS,
        }
    }

    /// The bytes of the field for the text the user entered, exactly
    /// [`Self::len`] of them, or why the text is not a value of the field.
    pub fn encode(&self, text: &str) -> Result<Vec<u8>, String> {
        let len = usize::from(self.len);
        let number = |value: u64, big_endian: bool| {
            if value > self.max_value() {
                return Err(format!(
                    "{} takes at most {:X} in {len} byte{}",
                    self.name,
                    self.max_value(),
                    if len == 1 { "" } else { "s" }
                ));
            }
            let bytes = value.to_le_bytes();
            let mut field = bytes[..len.min(8)].to_vec();
            if big_endian {
                field.reverse();
            }
            Ok(field)
        };
        match self.kind {
            FieldKind::UintLe | FieldKind::UintBe => {
                let value = parse_number(text.trim())
                    .ok_or_else(|| format!("Enter {}", self.kind.hint()))?;
                number(value, self.kind == FieldKind::UintBe)
            }
            FieldKind::Bits => {
                let digits = text.trim();
                if digits.is_empty()
                    || digits.len() > len * 8
                    || !digits.bytes().all(|digit| matches!(digit, b'0' | b'1'))
                {
                    return Err(format!("Enter up to {} binary digits", len * 8));
                }
                number(u64::from_str_radix(digits, 2).unwrap_or(0), false)
            }
            FieldKind::Text => {
                if text.len() > len || !text.bytes().all(|byte| (b' '..=b'~').contains(&byte)) {
                    return Err(format!("Enter up to {len} printable ASCII characters"));
                }
                let mut field = text.as_bytes().to_vec();
                field.resize(len, 0);
                Ok(field)
            }
            FieldKind::Choice => {
                let option = self
                    .options
                    .iter()
                    .find(|option| option.label == text)
                    .ok_or_else(|| format!("Choose one of the values of {}", self.name))?;
                number(option.value, false)
            }
        }
    }

    /// Check a field as a `W` record and its `O` records declare it, inside a
    /// document of `document_len` bytes.
    pub fn check(&self, document_len: u64) -> Result<(), &'static str> {
        if self.len == 0 || self.len > self.kind.max_len() {
            return Err("a number, bits or choice field has 1 to 8 bytes, a text field 1 to 64");
        }
        if self.end() > document_len || self.offset.get().checked_add(u64::from(self.len)).is_none()
        {
            return Err("a field lies outside the document");
        }
        if !valid_name(&self.name) {
            return Err("a field name has 1 to 40 printable characters");
        }
        match self.kind {
            FieldKind::Choice if self.options.is_empty() => {
                Err("a choice field needs at least one O record after it")
            }
            FieldKind::Choice => Ok(()),
            _ if !self.options.is_empty() => Err("only a choice field has O records"),
            _ => Ok(()),
        }
    }

    /// Check one more option of a `choice` field.
    pub fn add_option(&mut self, option: FieldOption) -> Result<(), &'static str> {
        if self.kind != FieldKind::Choice {
            return Err("only a choice field has O records");
        }
        if self.options.len() == MAX_FIELD_OPTIONS {
            return Err("a choice field has at most 16 options");
        }
        if option.value > self.max_value() {
            return Err("an option value does not fit the bytes of its field");
        }
        if !valid_name(&option.label) {
            return Err("an option label has 1 to 40 printable characters");
        }
        if self
            .options
            .iter()
            .any(|other| other.value == option.value || other.label == option.label)
        {
            return Err("two options of a field have the same value or label");
        }
        self.options.push(option);
        Ok(())
    }
}

/// A name or a label: printable, without a leading or trailing space.
fn valid_name(text: &str) -> bool {
    let count = text.chars().count();
    (1..=MAX_FIELD_NAME_CHARS).contains(&count)
        && text.trim() == text
        && text.chars().all(crate::extensions::is_printable)
}

/// Hexadecimal, or decimal with the suffix `t`.
fn parse_number(text: &str) -> Option<u64> {
    if let Some(decimal) = text.strip_suffix(['t', 'T']) {
        return (!decimal.is_empty() && decimal.bytes().all(|digit| digit.is_ascii_digit()))
            .then(|| decimal.parse().ok())
            .flatten();
    }
    (!text.is_empty() && text.bytes().all(|digit| digit.is_ascii_hexdigit()))
        .then(|| u64::from_str_radix(text, 16).ok())
        .flatten()
}

/// The format views of the loaded extensions and the user's choice.
#[derive(Clone, Debug, Default)]
pub(crate) struct FormatViews {
    pub views: Vec<ContributedFormatView>,
    pub choice: ViewChoice,
}

/// A row of a page that opens a child page.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PageLink {
    /// The index of the row in the page.
    pub row: usize,
    pub page: u16,
}

/// A row of a page that is an editable field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldRow {
    /// The index of the row in the page.
    pub row: usize,
    pub field: FormatField,
}

/// What a page adds to its view rows.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FormatPage {
    /// In row order.
    pub links: Vec<PageLink>,
    /// In row order.
    pub fields: Vec<FieldRow>,
}

impl FormatPage {
    /// The page that a row opens.
    #[must_use]
    pub fn link(&self, row: usize) -> Option<u16> {
        self.links
            .iter()
            .find(|link| link.row == row)
            .map(|link| link.page)
    }

    /// The field of a row.
    #[must_use]
    pub fn field(&self, row: usize) -> Option<&FormatField> {
        self.fields
            .iter()
            .find(|field| field.row == row)
            .map(|field| &field.field)
    }
}

#[cfg(test)]
mod tests;
