use super::modal_keys::{self, Binding};
use crate::settings::cursor::CaretMode;
use std::fmt::Write;
use std::sync::Arc;

use hiewbie_core::assembly::{self, MAX_SOURCE_BYTES};
use hiewbie_core::codepage::{cp437_case_map, cp866_case_map};
use hiewbie_core::formats::{Endian, FileRange};
use hiewbie_core::hex_text::parse_hex_mask;
use hiewbie_core::instructions::DecodeMode;
use hiewbie_core::translation::TranslationTable;
use hiewbie_core::{
    ByteSource, Command, Editor, FileOffset, HexSearchPattern, InstructionSearchPart,
    InstructionSearchStep, MAX_SEARCH_PATTERN_BYTES, ReferenceKind, SearchCase, SearchDirection,
    SearchProgress, SearchRepeat, SearchRequest, SearchSeed, SelectedInstructionSearchPart,
    Utf16Alignment, ViewMode,
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::assembly::{AssemblyField, Choices};
use super::field::{Field, HEX_PASTE_WIDTH, HistoryMenu, check_paste, pasted_hex};
use super::text_encoding::{HexTable, TextByteEncoding, TextDecoder, utf8_hex_glyphs};
use super::{Dialog, Ui, escaped_text, is_control_char, unsafe_terminal_character};

pub(super) const SEARCH_STEP_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SearchField {
    Text,
    Hex,
}

pub(super) struct SearchDialog {
    pub(super) field: SearchField,
    pub(super) direction: SearchDirection,
    pub(super) block_area: bool,
    // A missing value is a whole-byte wildcard. A typed '?' is a literal.
    input: Field<Option<char>>,
    text_profile: SearchTextProfile,
    /// Opened from Hex or Decode, where F6 picks the encoding of typed text.
    outside_text: bool,
    legacy_unicode: bool,
    translated: Option<Box<TranslatedSearch>>,
    pub(super) error: Option<String>,
    pub(super) help: Option<super::Help>,
    pub(super) history: Option<HistoryMenu>,
    pub(super) assembly: Option<SearchAssembly>,
    instruction_parts: Vec<SelectedInstructionSearchPart>,
    instruction_mode: Option<DecodeMode>,
    instruction_step: InstructionSearchStep,
    // Characters typed into the Hex field since it was empty. HIEW 8.63
    // moves them to the Text field on the third one that is not a hex digit.
    hex_typed: Option<String>,
    /// Ctrl+F3 adds HIEW's replacement fields below the search fields.
    pub(super) replacement: Option<Box<ReplacementPart>>,
}

/// The result of a count, and the Search window that started it.
pub(super) struct SearchCount {
    total: u64,
    /// Where Esc stopped the count.
    stopped: Option<FileOffset>,
    pub(super) back: Option<Box<SearchDialog>>,
}

impl SearchCount {
    pub(super) fn message(&self) -> String {
        let Self { total, stopped, .. } = self;
        match stopped {
            Some(offset) => format!("Stopped at {:08X}, matches so far: {total}", offset.get()),
            None => format!("Total matches: {total}"),
        }
    }
}

/// The lower half of HIEW's Ctrl+F3 window. It reuses the search field
/// editing, and the outer dialog keeps the search direction, area and case.
pub(super) struct ReplacementPart {
    pub(super) fields: SearchDialog,
    /// HIEW moves here after Enter in the search part and never back.
    pub(super) active: bool,
}

/// Characters other than hex digits that HIEW 8.63 accepts in the Hex field
/// before it treats the typed characters as text (FK-43).
const HEX_FIELD_TEXT_THRESHOLD: usize = 3;

const HEX_SEARCH_ONLY: &str = "Open Search in Hex to use bytes from the file";

/// Alt+S and Alt+Shift+S inside Search, as in Hiew 8.79. In the views Alt+S
/// saves a copy. Terminals report the Shift as a modifier or as a capital.
fn search_seed_key(key: KeyEvent) -> Option<SearchSeed> {
    let KeyCode::Char(letter @ ('s' | 'S')) = key.code else {
        return None;
    };
    (key.modifiers - KeyModifiers::SHIFT == KeyModifiers::ALT).then_some(
        if letter == 'S' || key.modifiers.contains(KeyModifiers::SHIFT) {
            SearchSeed::Long
        } else {
            SearchSeed::Short
        },
    )
}

fn is_hex_unit(character: char) -> bool {
    character.is_ascii_hexdigit() || character == '?'
}

pub(super) struct SearchAssembly {
    pub(super) source: AssemblyField,
    pub(super) mode: DecodeMode,
    pub(super) select: bool,
    pub(super) choices: Option<Choices>,
    pub(super) step: InstructionSearchStep,
}

impl SearchAssembly {
    fn from_mask(source: &str, mode: DecodeMode, step: InstructionSearchStep) -> Self {
        Self {
            source: AssemblyField::prefilled(source),
            mode,
            select: false,
            choices: None,
            step,
        }
    }

    fn has_caret(&self) -> bool {
        self.choices.is_none() && !self.source.browsing_history()
    }

    fn functions(&self) -> Vec<Binding<SearchFunction>> {
        use SearchFunction::*;
        if self.choices.is_some() {
            return Vec::new();
        }
        vec![
            Binding::help_key(Help),
            Binding::new(2, "OpSize", OperandSize)
                .documented("Cycle the x86 instruction mode")
                .disabled_if(
                    !self.mode.is_x86(),
                    "This instruction mode has a fixed size",
                ),
            Binding::new(4, "Select", SelectEncoding)
                .documented("Choose from the available instruction encodings"),
            Binding::new(
                6,
                match self.step {
                    InstructionSearchStep::Command => "ByCmd",
                    InstructionSearchStep::Byte => "ByByte",
                },
                InstructionStep,
            )
            .documented("Switch between instruction-boundary and byte progression"),
        ]
    }
}

struct TranslatedSearch {
    table: Arc<TranslationTable>,
    bytes: Field<Option<u8>>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct SearchTextProfile {
    encoding: TextByteEncoding,
    case: SearchCase,
    alignment: Utf16Alignment,
}

impl SearchTextProfile {
    /// Text typed in Hex or Decode. These views have no Text encoding, so
    /// UTF-16 there is looked for at even and odd offsets.
    fn outside_text(encoding: TextByteEncoding) -> Self {
        Self {
            encoding,
            case: SearchCase::AsciiInsensitive,
            alignment: Utf16Alignment::Both,
        }
    }

    /// The encodings that F6 offers outside Text, and the key's label for
    /// each. HIEW's own default comes first.
    const OUTSIDE_TEXT: [(TextByteEncoding, &'static str); 3] = [
        (TextByteEncoding::Utf8, "Utf8"),
        (TextByteEncoding::Utf16(Endian::Little), "Utf16"),
        (TextByteEncoding::Utf16(Endian::Big), "Utf16B"),
    ];

    fn offered_outside_text(self) -> bool {
        Self::OUTSIDE_TEXT
            .iter()
            .any(|(encoding, _)| *encoding == self.encoding)
    }

    /// The encoding after this one, and its label.
    fn next_outside_text(self) -> (TextByteEncoding, &'static str) {
        let current = Self::OUTSIDE_TEXT
            .iter()
            .position(|(encoding, _)| *encoding == self.encoding)
            .unwrap_or_default();
        Self::OUTSIDE_TEXT[(current + 1) % Self::OUTSIDE_TEXT.len()]
    }

    /// The alignment after this one, and its label.
    fn next_alignment(self) -> (Utf16Alignment, &'static str) {
        match self.alignment {
            Utf16Alignment::Even => (Utf16Alignment::Odd, "Odd"),
            Utf16Alignment::Odd => (Utf16Alignment::Both, "Both"),
            Utf16Alignment::Both => (Utf16Alignment::Even, "Even"),
        }
    }

    fn stateful_id(self) -> Option<hiewbie_core::encoding::EncodingId> {
        match self.encoding {
            TextByteEncoding::Native(id) if id.is_stateful() => Some(id),
            _ => None,
        }
    }

    fn has_alignment(self) -> bool {
        matches!(self.encoding, TextByteEncoding::Utf16(_))
    }

    fn byte_width(self, character: Option<char>) -> usize {
        if self.stateful_id().is_some() {
            return character.map_or(1, char::len_utf8);
        }
        character.map_or(1, |ch| self.encoding.encoded_len(ch))
    }

    fn encode(self, text: &[Option<char>]) -> Result<Vec<Option<u8>>, &'static str> {
        let mut bytes = Vec::new();
        for &character in text {
            match character {
                Some(ch) => {
                    let encoded = self.encoding.encode(ch).ok_or(UNENCODABLE)?;
                    bytes.extend(encoded.bytes().iter().copied().map(Some));
                }
                None => bytes.push(None),
            }
        }
        Ok(bytes)
    }

    fn decode(self, bytes: &[Option<u8>]) -> Result<Vec<Option<char>>, &'static str> {
        if self.has_alignment() && bytes.contains(&None) {
            return Err(UTF16_MASK);
        }
        let mut units = Vec::new();
        for run in bytes.chunk_by(|left, right| left.is_some() == right.is_some()) {
            if run[0].is_none() {
                units.extend(std::iter::repeat_n(None, run.len()));
                continue;
            }
            let literal: Vec<_> = run.iter().copied().flatten().collect();
            let text = self.encoding.decode(&literal).ok_or(match self.encoding {
                TextByteEncoding::Utf16(_) => "Hex query is not valid UTF-16; Ctrl+U clears it",
                TextByteEncoding::Native(_) => {
                    "Hex query is not valid in the selected native encoding; Ctrl+U clears it"
                }
                _ => "Hex query is not valid UTF-8; Ctrl+U clears it",
            })?;
            if text.chars().any(unsafe_terminal_character) {
                return Err("Control bytes require the Hex field; Ctrl+U clears it");
            }
            units.extend(text.chars().map(Some));
        }
        if self.encode(&units)? != bytes {
            return Err("Hex bytes do not round-trip in this Text encoding; use Hex");
        }
        Ok(units)
    }

    fn request(self, text: &[Option<char>]) -> Result<SearchRequest, String> {
        use TextByteEncoding::*;

        if matches!(self.encoding, Native(id) if !id.profile().capabilities.search) {
            return Err(UNSUPPORTED_NATIVE_SEARCH.into());
        }
        if let Some(id) = self.stateful_id() {
            let query =
                text.iter().copied().collect::<Option<String>>().ok_or(
                    "ISO-2022-JP Text search takes literal characters; use Hex for wildcards",
                )?;
            return SearchRequest::encoded(query, id, self.case).map_err(|error| error.to_string());
        }
        let bytes = self.encode(text)?;
        let case_map = match (self.encoding, self.case) {
            (Native(id), case) => {
                return SearchRequest::native_units(&bytes, id, case)
                    .map_err(|error| error.to_string());
            }
            (Utf16(endian), case) => {
                let bytes = bytes
                    .into_iter()
                    .collect::<Option<Vec<_>>>()
                    .ok_or(UTF16_MASK)?;
                return SearchRequest::utf16(bytes, endian, self.alignment, case)
                    .map_err(|error| error.to_string());
            }
            (_, SearchCase::Exact) => None,
            (Utf8, SearchCase::AsciiInsensitive) => Some(Arc::new(std::array::from_fn(|byte| {
                (byte as u8).to_ascii_lowercase()
            }))),
            (Cp437, SearchCase::AsciiInsensitive) => Some(Arc::new(cp437_case_map())),
            (Cp866, SearchCase::AsciiInsensitive) => Some(Arc::new(cp866_case_map())),
        };
        SearchRequest::byte_units(&bytes, case_map).map_err(|error| error.to_string())
    }
}

const UNENCODABLE: &str = "Character is unavailable in the selected Text encoding; use Hex bytes";
const UNSUPPORTED_NATIVE_SEARCH: &str =
    "Text search is unavailable for this native encoding; use Hex";
const UTF16_MASK: &str = "Single-byte wildcards require the Hex field for UTF-16";
const REPLACEMENT_MASK: &str = "Replacement bytes cannot contain ?? masks";

#[derive(Eq, PartialEq)]
enum SearchQuery {
    Text(Vec<Option<char>>, SearchTextProfile),
    Hex(HexSearchPattern),
    Mapped {
        bytes: Vec<Option<u8>>,
        table: Arc<TranslationTable>,
    },
    InstructionMask {
        source: String,
        mode: DecodeMode,
        step: InstructionSearchStep,
    },
    Instructions {
        parts: Vec<SelectedInstructionSearchPart>,
        mode: DecodeMode,
        step: InstructionSearchStep,
    },
}

/// Direction and area of a canceled Search. HIEW 8.63 keeps them in the
/// title and in the next Search until a query is accepted (FK-42); the
/// direction also applies to the repeat.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct SearchDraft {
    pub(super) direction: SearchDirection,
    pub(super) block_area: bool,
}

/// The replacement of the last Ctrl+F3 run. HIEW 8.63 shows it in the
/// replacement part of the next Ctrl+F3 window, in the field it was typed
/// in; a replacement canceled before its run is not kept.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ReplaceDraft {
    field: SearchField,
    bytes: Vec<u8>,
}

#[derive(Eq, PartialEq)]
pub(super) struct SearchHistoryEntry {
    query: SearchQuery,
    direction: SearchDirection,
    scope: Option<FileRange>,
}

impl SearchHistoryEntry {
    /// The pattern as HIEW 8.63 lists it in Search history: the text of a
    /// text query and the bytes of a Hex query, without direction or scope.
    /// Table and instruction queries, which the reference did not show,
    /// keep their kind so that equal bytes remain distinguishable.
    pub(super) fn pattern(&self) -> String {
        match &self.query {
            SearchQuery::Text(text, _) => display_characters(text),
            SearchQuery::Hex(pattern) => pattern.to_string(),
            SearchQuery::Mapped { bytes, .. } => format!("Table  {}", format_hex(bytes)),
            SearchQuery::InstructionMask { source, .. } => format!("Asm    {source}"),
            SearchQuery::Instructions { parts, mode, step } => {
                let source = parts
                    .iter()
                    .map(SelectedInstructionSearchPart::source)
                    .collect::<Vec<_>>()
                    .join(" / ");
                let step = match step {
                    InstructionSearchStep::Command => "ByCmd",
                    InstructionSearchStep::Byte => "ByByte",
                };
                format!("Asm    [{mode} {step}] {source}")
            }
        }
    }
}

/// What the editor can offer to the keys of the Search window.
#[derive(Clone, Copy)]
pub(super) struct SearchActions {
    last_hit: bool,
    interrupted: bool,
    assembler: bool,
}

#[derive(Clone, Copy)]
pub(super) enum SearchFunction {
    Help,
    Direction,
    Area,
    LastHit,
    Interrupted,
    FileBytes,
    Case,
    Alignment,
    TextEncoding,
    Assembly,
    Files,
    Count,
    OperandSize,
    SelectEncoding,
    InstructionStep,
    Review,
}

impl SearchDialog {
    pub(super) fn functions(&self, can: SearchActions) -> Vec<Binding<SearchFunction>> {
        use SearchFunction::*;

        let active = self.active_fields();
        if let Some(input) = &active.assembly {
            return input.functions();
        }
        let mut bindings = vec![
            Binding::help_key(Help),
            Binding::new(2, "Direct", Direction).documented("Reverse the search direction"),
            Binding::new(4, "Area", Area).documented("Switch between file and block search"),
            Binding::new(5, "GoLast", LastHit)
                .documented("Jump to the most recent hit")
                .disabled_if(
                    !can.last_hit,
                    "No match recorded for the current document bytes",
                ),
            Binding::new(7, "Asm", Assembly)
                .documented("Append an assembled instruction to the Hex query")
                .disabled_if(
                    self.legacy_unicode || !can.assembler,
                    if self.legacy_unicode {
                        "Open Search in Hex to enter an instruction pattern"
                    } else {
                        "The current decode profile has no assembler"
                    },
                ),
        ];
        // HIEW's replace window shows the Search footer without file sets.
        // Slots 8 and 9 are blank in HIEW 8.63 Search (FK-59).
        if self.replacement.is_none() {
            bindings.push(
                Binding::new(8, "GoStop", Interrupted)
                    .documented("Go to where Esc stopped the last search")
                    .disabled_if(
                        !can.interrupted,
                        "No search of the current bytes was stopped with Esc",
                    ),
            );
            bindings.push(
                Binding::new(9, "Bytes", FileBytes)
                    .documented("Take 16 bytes at the cursor, then 48")
                    .disabled_if(self.legacy_unicode, HEX_SEARCH_ONLY),
            );
            bindings.push(Binding::new(10, "Files", Files).documented("Open file-set search"));
            bindings.push(
                Binding::new(11, "Count", Count)
                    .documented("Count the matches in the area and come back here"),
            );
        }
        // F9 is empty in HIEW's window; the owner chose it for the review
        // of every match (FK-52).
        if self.replacing() {
            bindings.push(
                Binding::new(9, "Review", Review)
                    .documented("Review every match before writing, as an alternative to Y/N/A"),
            );
        }
        let unicode_text = active.field == SearchField::Text && self.text_profile.has_alignment();
        bindings.push(if self.outside_text {
            Binding::new(6, self.text_profile.next_outside_text().1, TextEncoding)
                .documented("Switch the encoding of typed text: UTF-8, UTF-16LE or UTF-16BE")
                .disabled_if(
                    !active.takes_text(),
                    "The Hex field holds exact bytes; press Tab to type text",
                )
        } else {
            let label = if unicode_text {
                self.text_profile.next_alignment().1
            } else {
                "Even"
            };
            Binding::new(6, label, Alignment)
                .documented("Look for UTF-16 at even offsets, at odd ones or at both")
                .disabled_if(
                    !unicode_text,
                    "Select a UTF-16 Text encoding to change alignment",
                )
        });
        // HIEW's replace window leaves slot 3 blank; H01-01 covers F7 Search.
        if active.field == SearchField::Text
            && self.replacement.is_none()
            && !self.legacy_unicode
            && self.translated.is_none()
        {
            bindings.push(
                Binding::new(3, "Case", Case)
                    .documented("Toggle character case comparison")
                    .disabled_if(
                        self.exact_native_case(),
                        "This multibyte native profile uses exact case search",
                    ),
            );
        }
        bindings
    }

    /// Whether the next character can be text: the Text field has the caret,
    /// or the Hex field is empty or shows a query that typing replaces.
    fn takes_text(&self) -> bool {
        self.field == SearchField::Text
            || self.input.values().is_empty()
            || self.input.replaces_on_input()
    }

    /// Switch the encoding of typed text in Hex and Decode. The text stays,
    /// so both parts of a replacement keep the same encoding.
    fn switch_encoding(&mut self) {
        let (encoding, _) = self.text_profile.next_outside_text();
        self.with_active(|fields| {
            if fields.field == SearchField::Hex {
                fields.input.reset(Vec::new(), 0);
                fields.field = SearchField::Text;
                fields.hex_typed = None;
                fields.clear_instructions();
            }
            fields.error = None;
        });
        self.text_profile.encoding = encoding;
        if let Some(part) = &mut self.replacement {
            part.fields.text_profile.encoding = encoding;
        }
    }

    pub(super) fn is_legacy_unicode(&self) -> bool {
        self.legacy_unicode
    }

    /// The fields that receive typing: the replacement part once Enter moved
    /// there, otherwise the search fields.
    pub(super) fn active_fields(&self) -> &SearchDialog {
        self.replacement
            .as_deref()
            .filter(|part| part.active)
            .map_or(self, |part| &part.fields)
    }

    fn with_active(&mut self, edit: impl FnOnce(&mut SearchDialog)) {
        match self.active_replacement_mut() {
            Some(part) => edit(part),
            None => edit(self),
        }
    }

    fn active_replacement_mut(&mut self) -> Option<&mut SearchDialog> {
        self.replacement
            .as_deref_mut()
            .filter(|part| part.active)
            .map(|part| &mut part.fields)
    }

    /// True after Enter moved the caret into the replacement part.
    pub(super) fn replacing(&self) -> bool {
        self.replacement.as_ref().is_some_and(|part| part.active)
    }

    fn replacement_fields(&self) -> Self {
        Self {
            field: self.field,
            direction: self.direction,
            block_area: false,
            input: Field::default(),
            text_profile: self.text_profile,
            outside_text: self.outside_text,
            legacy_unicode: false,
            translated: self.translated.as_ref().map(|input| {
                Box::new(TranslatedSearch {
                    table: Arc::clone(&input.table),
                    bytes: Field::default(),
                })
            }),
            error: None,
            help: None,
            history: None,
            assembly: None,
            instruction_parts: Vec::new(),
            instruction_mode: None,
            instruction_step: InstructionSearchStep::Command,
            hex_typed: None,
            replacement: None,
        }
    }

    fn is_empty(&self) -> bool {
        match (self.field, &self.translated) {
            (SearchField::Text, Some(input)) => input.bytes.values().is_empty(),
            _ => self.input.values().is_empty(),
        }
    }

    /// Show the replacement of the last run, which the first typed
    /// character replaces as in the search part.
    fn prefill_replacement(&mut self, draft: &ReplaceDraft) {
        let bytes: Vec<Option<u8>> = draft.bytes.iter().copied().map(Some).collect();
        let text = match (draft.field, &mut self.translated) {
            (SearchField::Hex, _) => None,
            (SearchField::Text, Some(input)) => {
                input.bytes.set(bytes);
                input.bytes.replace_on_next_input();
                self.field = SearchField::Text;
                return;
            }
            (SearchField::Text, None) => self.text_profile.decode(&bytes).ok(),
        };
        match text {
            Some(units) => {
                self.input.set(units);
                self.field = SearchField::Text;
            }
            None => {
                self.input.set(hex_field_units(&format_hex(&bytes)));
                self.field = SearchField::Hex;
            }
        }
        self.input.replace_on_next_input();
    }

    /// Concrete bytes from the replacement part. HIEW overwrites each match
    /// with these bytes, so masks have no meaning here.
    fn replacement_bytes(&self) -> Result<Vec<u8>, String> {
        let units = match (self.field, &self.translated) {
            (SearchField::Text, Some(input)) => input.bytes.values().to_vec(),
            (SearchField::Text, None) if self.text_profile.stateful_id().is_some() => {
                return Err("Enter replacement bytes for this encoding in Hex".into());
            }
            (SearchField::Text, None) => self.text_profile.encode(self.input.values())?,
            (SearchField::Hex, _) => HexSearchPattern::parse(&self.hex_input())
                .map_err(|error| error.to_string())?
                .whole_bytes()
                .ok_or(REPLACEMENT_MASK)?,
        };
        units
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| REPLACEMENT_MASK.into())
    }

    fn exact_native_case(&self) -> bool {
        matches!(self.text_profile.encoding, TextByteEncoding::Native(id) if matches!(id.profile().backend,
            hiewbie_core::encoding::CodecBackend::MultiByte(_) | hiewbie_core::encoding::CodecBackend::EncodingRs(_)))
    }

    fn toggle_case(&mut self) {
        if self.exact_native_case() {
            return;
        }
        self.text_profile.case = match self.text_profile.case {
            SearchCase::Exact => SearchCase::AsciiInsensitive,
            SearchCase::AsciiInsensitive => SearchCase::Exact,
        };
        self.error = None;
    }

    pub(super) fn case_label(&self) -> &'static str {
        match (self.active_fields().field, self.text_profile.case) {
            (SearchField::Text, SearchCase::AsciiInsensitive)
                if matches!(self.text_profile.encoding, TextByteEncoding::Native(_)) =>
            {
                "ASCII "
            }
            (SearchField::Text, SearchCase::AsciiInsensitive) => "noCase",
            _ => "Case  ",
        }
    }

    pub(super) fn alignment_label(&self) -> &'static str {
        if self.outside_text {
            return match self.text_profile.encoding {
                TextByteEncoding::Utf16(Endian::Little) => "U16L",
                TextByteEncoding::Utf16(Endian::Big) => "U16B",
                _ => "UTF8",
            };
        }
        if self.active_fields().field == SearchField::Hex {
            return "Even";
        }
        match (self.text_profile.encoding, self.text_profile.alignment) {
            (TextByteEncoding::Utf16(_), Utf16Alignment::Both) => "Both",
            (_, Utf16Alignment::Odd) if self.legacy_unicode => "Odd ",
            (_, Utf16Alignment::Odd) => "Odd",
            _ => "Even",
        }
    }

    fn submitted_mask(&self, key: KeyEvent, mode: ViewMode) -> Option<SearchQuery> {
        if mode != ViewMode::Code
            || self.replacement.is_some()
            || self.error.is_some()
            || (key.code, key.modifiers) != (KeyCode::Enter, KeyModifiers::NONE)
        {
            return None;
        }
        let input = self.assembly.as_ref().filter(|input| input.has_caret())?;
        let source = input.source.text();
        InstructionSearchPart::is_mask(&source, input.mode).then_some(
            SearchQuery::InstructionMask {
                source,
                mode: input.mode,
                step: input.step,
            },
        )
    }

    fn request<S: ByteSource>(
        &self,
        editor: &mut Editor<S>,
        scope: Option<FileRange>,
    ) -> Result<(SearchRequest, SearchHistoryEntry), String> {
        let query = if let Some(mode) = self
            .instruction_mode
            .filter(|_| !self.instruction_parts.is_empty() && self.field == SearchField::Hex)
        {
            SearchQuery::Instructions {
                parts: self.instruction_parts.clone(),
                mode,
                step: self.instruction_step,
            }
        } else {
            match (self.field, &self.translated) {
                (SearchField::Text, Some(input)) => SearchQuery::Mapped {
                    bytes: input.bytes.values().to_vec(),
                    table: Arc::clone(&input.table),
                },
                (SearchField::Text, None) => {
                    SearchQuery::Text(self.input.values().to_vec(), self.text_profile)
                }
                (SearchField::Hex, _) => SearchQuery::Hex(
                    HexSearchPattern::parse(&self.hex_input())
                        .map_err(|error| error.to_string())?,
                ),
            }
        };
        self.request_for(query, editor, scope)
    }

    fn request_for<S: ByteSource>(
        &self,
        query: SearchQuery,
        editor: &mut Editor<S>,
        scope: Option<FileRange>,
    ) -> Result<(SearchRequest, SearchHistoryEntry), String> {
        let mut request = match &query {
            SearchQuery::InstructionMask { source, mode, step } => editor
                .instruction_mask_request(source, *mode, *step)
                .map_err(|error| error.to_string())?,
            SearchQuery::Text(text, profile) => profile.request(text)?,
            SearchQuery::Hex(pattern) => SearchRequest::hex(pattern),
            SearchQuery::Mapped { bytes, table } => {
                SearchRequest::byte_units(bytes, Some(table.search_case()))
                    .map_err(|error| error.to_string())?
            }
            SearchQuery::Instructions { parts, mode, step } => editor
                .selected_instruction_search_request(parts, *mode, *step)
                .map_err(|error| error.to_string())?,
        }
        .with_non_overlapping_forward_repeat();
        request.direction = self.direction;
        if let Some(scope) = scope {
            request.scope = Some(scope.offset..scope.end().map_err(|error| error.to_string())?);
        }
        Ok((
            request,
            SearchHistoryEntry {
                query,
                direction: self.direction,
                scope,
            },
        ))
    }

    pub(super) fn input(&self) -> String {
        match (self.field, &self.translated) {
            (SearchField::Text, Some(input)) => input.display(input.bytes.values()),
            (SearchField::Text, None) => display_characters(self.input.values()),
            (SearchField::Hex, _) => {
                let mut cells = String::new();
                for (index, digit) in self.hex_input().chars().enumerate() {
                    cells.push(digit);
                    if index % 2 == 1 {
                        cells.push(' ');
                    }
                }
                cells
            }
        }
    }

    fn hex_input(&self) -> String {
        let mut input = display_characters(self.input.values());
        // HIEW previews an unset final low digit as zero and searches that
        // byte on Enter. Keep the actual input open for another digit.
        if !self.input.values().len().is_multiple_of(2)
            && input.as_bytes().last().is_some_and(u8::is_ascii_hexdigit)
        {
            input.push('0');
        }
        input
    }

    pub(super) fn caret(&self) -> usize {
        match (self.field, &self.translated) {
            (SearchField::Text, Some(input)) => input.bytes.caret(),
            (SearchField::Text, None) => self.input.caret(),
            (SearchField::Hex, _) => {
                let digit = self.input.caret();
                digit + digit / 2
            }
        }
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        let active = self.active_fields();
        match &active.assembly {
            Some(assembly) => assembly.source.caret_mode(),
            None => active.input.caret_mode(),
        }
    }

    pub(super) fn has_caret(&self) -> bool {
        let active = self.active_fields();
        self.help.is_none()
            && self.history.is_none()
            && active
                .assembly
                .as_ref()
                .is_none_or(|input| active.error.is_none() && input.has_caret())
    }

    pub(super) fn alternate_input(&self) -> Result<String, String> {
        if self.text_profile.stateful_id().is_some() && !self.input.values().is_empty() {
            return Err(
                "Clear the query before switching between decoded Text and Hex bytes".into(),
            );
        }
        match (self.field, &self.translated) {
            (SearchField::Text, Some(input)) => Ok(format_hex(input.bytes.values())),
            (SearchField::Text, None) => {
                Ok(format_hex(&self.text_profile.encode(self.input.values())?))
            }
            (SearchField::Hex, Some(input)) => Ok(input.display(&self.hex_units()?)),
            (SearchField::Hex, None) => Ok(display_characters(
                &self.text_profile.decode(&self.hex_units()?)?,
            )),
        }
    }

    /// The Text field while the Hex field is active. HIEW 8.63 shows every
    /// byte as the glyph the Hex view gives it, control and non-ASCII bytes
    /// included (FK-51); a byte with a wildcard nibble shows as `?`.
    pub(super) fn hex_preview(&self, table: HexTable<'_>) -> String {
        let digits: Vec<char> = self
            .hex_input()
            .chars()
            .filter(|digit| !digit.is_ascii_whitespace())
            .collect();
        let bytes: Vec<Option<u8>> = digits
            .chunks(2)
            .map(|pair| match pair {
                [high, low] => Some(high.to_digit(16)? << 4 | low.to_digit(16)?)
                    .and_then(|value| u8::try_from(value).ok()),
                _ => None,
            })
            .collect();
        let utf8 = matches!(table, HexTable::Utf8).then(|| {
            let known: Vec<u8> = bytes.iter().map(|byte| byte.unwrap_or(b'?')).collect();
            utf8_hex_glyphs(&known)
        });
        bytes
            .iter()
            .enumerate()
            .map(|(index, byte)| match (byte, &utf8) {
                (None, _) => '?',
                (Some(_), Some(glyphs)) => glyphs[index],
                (Some(byte), None) => table.byte_glyph(*byte),
            })
            .collect()
    }

    /// A Search history row as HIEW 8.63 lists it: every entry in the
    /// representation of the field that opened the list (FK-44). Entries
    /// that do not convert keep their own form.
    pub(super) fn history_row(&self, entry: &SearchHistoryEntry) -> String {
        let bytes = match (&entry.query, self.field) {
            (SearchQuery::Text(text, _), SearchField::Text) => return display_characters(text),
            (SearchQuery::Text(text, profile), SearchField::Hex) => profile.encode(text).ok(),
            (SearchQuery::Hex(pattern), SearchField::Hex) => return pattern.to_string(),
            (SearchQuery::Hex(pattern), SearchField::Text) => pattern.whole_bytes(),
            (SearchQuery::Mapped { bytes, .. }, _) => Some(bytes.clone()),
            (SearchQuery::Instructions { .. } | SearchQuery::InstructionMask { .. }, _) => None,
        };
        let converted = bytes.and_then(|bytes| match self.field {
            SearchField::Hex => Some(format_hex(&bytes)),
            SearchField::Text if self.translated.is_none() && !self.legacy_unicode => self
                .text_profile
                .decode(&bytes)
                .ok()
                .map(|text| display_characters(&text)),
            SearchField::Text => None,
        });
        converted.unwrap_or_else(|| entry.pattern())
    }

    fn hex_units(&self) -> Result<Vec<Option<u8>>, String> {
        if self.input.values().is_empty() {
            return Ok(Vec::new());
        }
        HexSearchPattern::parse(&self.hex_input())
            .map_err(|error| error.to_string())?
            .whole_bytes()
            .ok_or_else(|| "Wildcard masks require the Hex field; Ctrl+U clears it".into())
    }

    fn switch_field(&mut self) -> Result<(), String> {
        if self.text_profile.stateful_id().is_some() && !self.input.values().is_empty() {
            return Err(
                "Clear the query before switching between decoded Text and Hex bytes".into(),
            );
        }
        // HIEW 8.63 keeps a recalled query replaceable across Tab: the first
        // character typed in the other field still replaces it (#920).
        let replacing = match (&self.translated, self.field) {
            (Some(input), SearchField::Text) => input.bytes.replaces_on_input(),
            _ => self.input.replaces_on_input(),
        };
        match self.field {
            SearchField::Text => {
                let display = self.alternate_input()?;
                let offset = match &mut self.translated {
                    Some(input) => {
                        let offset = input.bytes.caret();
                        input.bytes.reset(Vec::new(), 0);
                        offset
                    }
                    None => self.input.values()[..self.input.caret()]
                        .iter()
                        .map(|&ch| self.text_profile.byte_width(ch))
                        .sum(),
                };
                self.input.reset(hex_field_units(&display), offset * 2);
                self.field = SearchField::Hex;
            }
            SearchField::Hex => {
                let bytes = self.hex_units()?;
                let offset = self.input.values()[..self.input.caret()]
                    .iter()
                    .flatten()
                    .filter(|&&ch| ch.is_ascii_hexdigit() || ch == '?')
                    .count()
                    / 2;
                if let Some(input) = &mut self.translated {
                    // Keep original bytes even when multiple bytes share a glyph.
                    input.bytes.reset(bytes, offset);
                    self.input.reset(Vec::new(), 0);
                } else {
                    let units = self.text_profile.decode(&bytes)?;
                    let mut end = 0;
                    let caret = units
                        .iter()
                        .take_while(|&&ch| {
                            end += self.text_profile.byte_width(ch);
                            end <= offset
                        })
                        .count();
                    self.input.reset(units, caret);
                }
                self.field = SearchField::Text;
            }
        }
        if replacing {
            match (&mut self.translated, self.field) {
                (Some(input), SearchField::Text) => input.bytes.replace_on_next_input(),
                _ => self.input.replace_on_next_input(),
            }
        }
        self.clear_instructions();
        Ok(())
    }

    fn prefill<S: ByteSource>(
        &mut self,
        entry: &SearchHistoryEntry,
        current_block: Option<FileRange>,
        editor: &mut Editor<S>,
    ) {
        let direction = self.direction;
        if matches!(entry.query, SearchQuery::InstructionMask { .. }) {
            // F7 opens a blank Hex draft. The last mask belongs to F7 Asm.
            self.block_area = entry.scope.is_some() && entry.scope == current_block;
            return;
        }
        if let SearchQuery::Mapped { bytes, .. } = &entry.query {
            if self.field != SearchField::Text
                || (entry.scope.is_some() && entry.scope != current_block)
            {
                return;
            }
            if let Some(input) = &mut self.translated {
                input.bytes.set(bytes.clone());
            } else if matches!(
                self.text_profile.encoding,
                TextByteEncoding::Cp437 | TextByteEncoding::Cp866
            ) {
                let Ok(characters) = self.text_profile.decode(bytes) else {
                    return;
                };
                self.input.set(characters);
            } else {
                return;
            }
            self.block_area = entry.scope.is_some();
        } else if self.recall(entry, current_block, editor).is_err() {
            return;
        }
        self.direction = direction;
        match (self.field, &mut self.translated) {
            (SearchField::Text, Some(input)) => input.bytes.replace_on_next_input(),
            _ => self.input.replace_on_next_input(),
        }
    }

    fn recall<S: ByteSource>(
        &mut self,
        entry: &SearchHistoryEntry,
        current_block: Option<FileRange>,
        editor: &mut Editor<S>,
    ) -> Result<(), String> {
        if entry.scope.is_some() && entry.scope != current_block {
            return Err("Mark the same block to recall this scoped query".into());
        }
        match &entry.query {
            SearchQuery::Text(value, profile) => {
                let offered = self.outside_text && profile.offered_outside_text();
                if self.translated.is_some()
                    || !offered && self.text_profile.encoding != profile.encoding
                {
                    return Err("Switch to the same Text encoding to recall this input".into());
                }
                self.input.set(value.clone());
                self.text_profile = *profile;
                if self.outside_text {
                    self.text_profile.alignment = Utf16Alignment::Both;
                }
                self.field = SearchField::Text;
            }
            SearchQuery::Hex(pattern) => {
                if self.legacy_unicode {
                    return Err("Open Search in Hex to recall this byte query".into());
                }
                self.input.set(hex_field_units(&pattern.to_string()));
                self.field = SearchField::Hex;
            }
            SearchQuery::Mapped { bytes, table } => {
                let input = self
                    .translated
                    .as_mut()
                    .filter(|input| &input.table == table)
                    .ok_or("Switch to the same translation table to recall this input")?;
                input.bytes.set(bytes.clone());
                self.input.reset(Vec::new(), 0);
                self.field = SearchField::Text;
            }
            SearchQuery::InstructionMask { source, mode, step } => {
                if editor.mode() != ViewMode::Code || self.replacement.is_some() {
                    return Err("Open Search in Decode to recall this instruction mask".into());
                }
                self.assembly = Some(SearchAssembly::from_mask(source, *mode, *step));
            }
            SearchQuery::Instructions { parts, mode, step } => {
                if self.legacy_unicode {
                    return Err("Open Search in Hex to recall this instruction query".into());
                }
                let mut parts = parts.clone();
                let preview = editor
                    .preview_selected_instruction_search(&mut parts, *mode)
                    .map_err(search_assembly_error)?;
                self.set_instruction_preview(parts, *mode, *step, &preview);
            }
        }
        if !matches!(&entry.query, SearchQuery::Instructions { .. }) {
            self.clear_instructions();
        }
        self.direction = entry.direction;
        self.block_area = entry.scope.is_some();
        Ok(())
    }

    /// Replace the draft with exact bytes from the file. The caret stays at
    /// the end, so that Backspace shortens the pattern.
    fn set_file_bytes(&mut self, bytes: &[u8]) {
        self.clear_instructions();
        self.input.set(Self::file_bytes_units(bytes));
        self.field = SearchField::Hex;
        self.hex_typed = None;
        self.error = None;
    }

    fn shows_file_bytes(&self, bytes: &[u8]) -> bool {
        self.field == SearchField::Hex && self.input.values() == Self::file_bytes_units(bytes)
    }

    fn file_bytes_units(bytes: &[u8]) -> Vec<Option<char>> {
        let bytes: Vec<_> = bytes.iter().copied().map(Some).collect();
        hex_field_units(&format_hex(&bytes))
    }

    fn edits(&mut self, key: KeyEvent) -> bool {
        if self.field == SearchField::Hex
            && (key.code, key.modifiers) == (KeyCode::Backspace, KeyModifiers::NONE)
            && let Some(typed) = self.tracked_hex_typing()
            && let Some(last) = typed.pop()
            && !is_hex_unit(last)
        {
            // The character never reached the Hex digits; only forget it.
            // A popped digit is deleted from the field by the code below.
            return true;
        }
        let changed = match (self.field, &mut self.translated) {
            (SearchField::Text, Some(input)) => input.bytes.edits(key),
            _ => self.input.edits(key),
        };
        if changed {
            self.clear_instructions();
            if self.field == SearchField::Hex && self.input.values().is_empty() {
                self.hex_typed = Some(String::new());
            }
        }
        changed
    }

    /// The typed Hex text, while it still matches the digits in the field.
    fn tracked_hex_typing(&mut self) -> Option<&mut String> {
        let caret_at_end = self.input.caret() == self.input.values().len();
        let matches = self.hex_typed.as_ref().is_some_and(|typed| {
            caret_at_end
                && typed
                    .chars()
                    .filter(|&ch| is_hex_unit(ch))
                    .map(|ch| Some(ch.to_ascii_uppercase()))
                    .eq(self.input.values().iter().copied())
        });
        if !matches {
            self.hex_typed = None;
        }
        self.hex_typed.as_mut()
    }

    /// Types one character. In the Hex field HIEW 8.63 shows only hex
    /// digits; the third other character moves everything typed since the
    /// field was empty to the Text field as text (FK-43).
    fn type_char(&mut self, character: char) -> Result<(), &'static str> {
        if self.field != SearchField::Hex
            || self.legacy_unicode
            || !self.instruction_parts.is_empty()
        {
            let mut utf8 = [0; 4];
            return self.put(character.encode_utf8(&mut utf8));
        }
        if self.input.replaces_on_input()
            || self.input.values().is_empty() && self.tracked_hex_typing().is_none()
        {
            self.hex_typed = Some(String::new());
        }
        if is_hex_unit(character) {
            let mut utf8 = [0; 4];
            let tracked = self.tracked_hex_typing().is_some();
            self.put(character.encode_utf8(&mut utf8))?;
            if tracked && let Some(typed) = &mut self.hex_typed {
                typed.push(character);
            }
            return Ok(());
        }
        if self.input.replaces_on_input() {
            self.input.reset(Vec::new(), 0);
        }
        let Some(typed) = self.tracked_hex_typing() else {
            return Ok(());
        };
        typed.push(character);
        if typed.chars().filter(|&ch| !is_hex_unit(ch)).count() < HEX_FIELD_TEXT_THRESHOLD {
            return Ok(());
        }
        let text = std::mem::take(typed);
        self.hex_typed = None;
        self.input.reset(Vec::new(), 0);
        self.switch_field()
            .map_err(|_| "Clear the query before switching between decoded Text and Hex bytes")?;
        self.put(&text)
    }

    fn put(&mut self, text: &str) -> Result<(), &'static str> {
        let result = match (self.field, &mut self.translated) {
            (SearchField::Text, Some(input)) => {
                let bytes = text
                    .chars()
                    .map(|character| {
                        input
                            .table
                            .encode(character)
                            .map(Some)
                            .ok_or("Character is outside the PC console map; use Hex bytes")
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                input.bytes.put(bytes, MAX_SEARCH_PATTERN_BYTES, |_| 1)
            }
            (SearchField::Text, None) => {
                let encoding = self.text_profile.encoding;
                if matches!(encoding, TextByteEncoding::Native(id) if !id.profile().capabilities.search)
                {
                    return Err(UNSUPPORTED_NATIVE_SEARCH);
                }
                if self.text_profile.stateful_id().is_some() {
                    return self
                        .input
                        .put(
                            text.chars().map(Some).collect(),
                            MAX_SEARCH_PATTERN_BYTES,
                            |&ch| self.text_profile.byte_width(ch),
                        )
                        .inspect(|()| self.clear_instructions());
                }
                let characters = text
                    .chars()
                    .map(|ch| encoding.encode(ch).map(|_| Some(ch)).ok_or(UNENCODABLE))
                    .collect::<Result<Vec<_>, _>>()?;
                self.input.put(characters, MAX_SEARCH_PATTERN_BYTES, |&ch| {
                    self.text_profile.byte_width(ch)
                })
            }
            (SearchField::Hex, _) => {
                self.input
                    .put(hex_field_units(text), MAX_SEARCH_PATTERN_BYTES * 2, |&ch| {
                        ch.map_or(1, char::len_utf8)
                    })
            }
        };
        if result.is_ok() {
            self.clear_instructions();
        }
        result
    }

    fn put_wildcard(&mut self) -> Result<(), &'static str> {
        if self.legacy_unicode {
            return Err("Open Search in Hex to enter a byte wildcard");
        }
        let result = match (self.field, &mut self.translated) {
            (SearchField::Hex, _) => self.put("??"),
            (SearchField::Text, Some(input)) => {
                input.bytes.put(vec![None], MAX_SEARCH_PATTERN_BYTES, |_| 1)
            }
            (SearchField::Text, None) if self.text_profile.has_alignment() => Err(UTF16_MASK),
            (SearchField::Text, None) => {
                self.input.put(vec![None], MAX_SEARCH_PATTERN_BYTES, |&ch| {
                    self.text_profile.byte_width(ch)
                })
            }
        };
        if result.is_ok() {
            self.clear_instructions();
        }
        result
    }

    fn clear_instructions(&mut self) {
        self.instruction_parts.clear();
        self.instruction_mode = None;
        self.instruction_step = InstructionSearchStep::Command;
    }

    pub(super) fn paste_limit(&self) -> usize {
        if self.replacing() {
            return self.active_fields().paste_limit();
        }
        if self.assembly.is_some() {
            return MAX_SOURCE_BYTES;
        }
        if self.field == SearchField::Text && self.text_profile.stateful_id().is_some() {
            return MAX_SEARCH_PATTERN_BYTES;
        }
        match (
            self.field,
            self.text_profile.encoding,
            self.translated.is_some(),
        ) {
            (SearchField::Text, TextByteEncoding::Utf8, false) => MAX_SEARCH_PATTERN_BYTES,
            (SearchField::Text, TextByteEncoding::Utf16(_), _) => MAX_SEARCH_PATTERN_BYTES * 2,
            (SearchField::Hex, ..) => MAX_SEARCH_PATTERN_BYTES * HEX_PASTE_WIDTH,
            _ => MAX_SEARCH_PATTERN_BYTES * 3,
        }
    }

    fn append_instruction(&mut self, bytes: &[Option<u8>]) -> Result<(), String> {
        let mut query = if self.field == SearchField::Hex {
            self.hex_input()
        } else {
            self.alternate_input()?
        };
        if !query.is_empty() {
            query.push(' ');
        }
        query.push_str(&format_hex(bytes));
        HexSearchPattern::parse(&query).map_err(|error| error.to_string())?;
        self.input.set(hex_field_units(&query));
        self.field = SearchField::Hex;
        Ok(())
    }

    fn set_instruction_preview(
        &mut self,
        parts: Vec<SelectedInstructionSearchPart>,
        mode: DecodeMode,
        step: InstructionSearchStep,
        bytes: &[Option<u8>],
    ) {
        let hex = format_hex(bytes);
        self.input.set(hex_field_units(&hex));
        self.field = SearchField::Hex;
        self.instruction_parts = parts;
        self.instruction_mode = Some(mode);
        self.instruction_step = step;
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if let Some(part) = self.active_replacement_mut() {
            if part.field == SearchField::Hex && data.is_ok_and(|text| text.contains('?')) {
                part.error = Some(REPLACEMENT_MASK.into());
                return;
            }
            part.paste(data);
            return;
        }
        if let Some(input) = &mut self.assembly {
            if input.has_caret() {
                self.error = input.source.paste(data).err().map(str::to_owned);
            }
            return;
        }
        self.error = data
            .map_err(str::to_owned)
            .and_then(|text| self.paste_query(text))
            .err();
    }

    fn paste_query(&mut self, text: &str) -> Result<(), String> {
        let limit = self.paste_limit();
        if self.field == SearchField::Text || text.is_empty() {
            check_paste(text, limit)?;
            return self.put(text).map_err(str::to_owned);
        }
        let inside_byte = !self.input.caret().is_multiple_of(2) && !self.input.replaces_on_input();
        let digits = pasted_hex(text, limit, inside_byte, parse_hex_mask)?
            .into_iter()
            .flatten()
            .map(|digit| {
                digit.map_or('?', |digit| {
                    char::from(b"0123456789ABCDEF"[usize::from(digit)])
                })
            })
            .collect::<String>();
        self.put(&digits).map_err(str::to_owned)
    }
}

impl TranslatedSearch {
    fn display(&self, bytes: &[Option<u8>]) -> String {
        bytes
            .iter()
            .map(|&byte| byte.map_or('?', |byte| self.table.glyph(byte)))
            .collect()
    }
}

fn display_characters(units: &[Option<char>]) -> String {
    units.iter().map(|&ch| ch.unwrap_or('?')).collect()
}

fn hex_field_units(text: &str) -> Vec<Option<char>> {
    // HIEW 8.63 displays typed hex digits in uppercase.
    text.chars()
        .filter(|digit| !digit.is_ascii_whitespace())
        .map(|digit| Some(digit.to_ascii_uppercase()))
        .collect()
}

fn format_hex(bytes: &[Option<u8>]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 3);
    for byte in bytes {
        if !hex.is_empty() {
            hex.push(' ');
        }
        if let Some(byte) = byte {
            let _ = write!(hex, "{byte:02X}");
        } else {
            hex.push_str("??");
        }
    }
    hex
}

fn search_assembly_error(error: hiewbie_core::Error) -> String {
    match error {
        hiewbie_core::Error::Assembly(hiewbie_core::assembly::AssemblyError::UnknownMnemonic(
            _,
        )) => "Illegal instruction".into(),
        _ => escaped_text(&error.to_string()),
    }
}

impl<S: ByteSource> Ui<S> {
    /// Hex marks the first byte in both columns. Decode does so during a
    /// replace prompt. Navigation and repeat still use the full source span.
    pub(super) fn view_search_match(&self) -> Option<FileRange> {
        let mut range = self.editor.highlighted_search_match()?;
        let first_only = match self.editor.mode() {
            ViewMode::Hex => true,
            ViewMode::Code => matches!(self.dialog, Some(Dialog::ReplaceRun(_))),
            ViewMode::Text => false,
        };
        if first_only {
            range.len = range.len.min(1);
        }
        Some(range)
    }

    pub(super) fn open_search_prompt(&mut self) {
        let mut text_profile = SearchTextProfile::outside_text(TextByteEncoding::Utf8);
        let (field, translated) = if self.editor.mode() == ViewMode::Text {
            self.prepare_text_options();
            let decoder = self.text.encoding.decoder(self.text.detected_encoding());
            let translated = match decoder {
                TextDecoder::Table(table) => Some(Box::new(TranslatedSearch {
                    table: Arc::new(table.clone()),
                    bytes: Field::default(),
                })),
                _ => {
                    if let Some(encoding) = decoder.byte_encoding() {
                        text_profile.encoding = encoding;
                    }
                    if let TextDecoder::Utf16(utf16) = decoder {
                        text_profile.alignment = if utf16.aligned(1) {
                            Utf16Alignment::Odd
                        } else {
                            Utf16Alignment::Even
                        };
                    }
                    if matches!(decoder, TextDecoder::Native(id) if matches!(id.profile().backend,
                        hiewbie_core::encoding::CodecBackend::MultiByte(_) | hiewbie_core::encoding::CodecBackend::EncodingRs(_)))
                    {
                        text_profile.case = SearchCase::Exact;
                    }
                    None
                }
            };
            (SearchField::Text, translated)
        } else {
            (SearchField::Hex, None)
        };
        let mut dialog = SearchDialog {
            field,
            direction: self.editor.search_direction(),
            block_area: false,
            input: Field::default(),
            text_profile,
            outside_text: self.editor.mode() != ViewMode::Text,
            legacy_unicode: field == SearchField::Text && self.text.encoding.uses_legacy_unicode(),
            translated,
            error: None,
            help: None,
            history: None,
            assembly: None,
            instruction_parts: Vec::new(),
            instruction_mode: None,
            instruction_step: InstructionSearchStep::Command,
            hex_typed: None,
            replacement: None,
        };
        if let Some(entry) = self.search_history.latest() {
            let block = self
                .editor
                .block_selection()
                .filter(|block| !block.is_marking)
                .map(|block| block.range);
            dialog.prefill(entry, block, &mut self.editor);
        }
        if let Some(draft) = self.search_draft {
            dialog.direction = draft.direction;
            dialog.block_area = draft.block_area;
        }
        self.dialog = Some(Dialog::Search(dialog));
    }

    /// Open Search with the bytes at the cursor in the Hex field.
    pub(super) fn open_search_with_bytes(&mut self, seed: SearchSeed) {
        self.open_search_prompt();
        if let Some(Dialog::Search(mut dialog)) = self.dialog.take() {
            self.fill_search_bytes(&mut dialog, seed);
            self.dialog = Some(Dialog::Search(dialog));
        }
    }

    fn fill_search_bytes(&mut self, dialog: &mut SearchDialog, seed: SearchSeed) {
        if dialog.legacy_unicode {
            dialog.error = Some(HEX_SEARCH_ONLY.into());
            return;
        }
        match self.editor.search_seed(seed) {
            Ok(bytes) if bytes.is_empty() => {
                dialog.error = Some("No bytes at the end of the file".into());
            }
            Ok(bytes) => dialog.set_file_bytes(&bytes),
            Err(error) => dialog.error = Some(error.to_string()),
        }
    }

    pub(super) fn search_actions(&self) -> SearchActions {
        SearchActions {
            last_hit: self.editor.last_search_hit().is_some(),
            interrupted: self.editor.interrupted_search_position().is_some(),
            assembler: self.search_assembly_available(),
        }
    }

    /// Ctrl+F3: HIEW's Search window with a replacement part below the
    /// search fields. The search part starts like F7 Search.
    pub(super) fn open_replace_prompt(&mut self) {
        self.open_search_prompt();
        if let Some(Dialog::Search(dialog)) = &mut self.dialog {
            // HIEW keeps an ASCII and a Hex field in both parts.
            dialog.legacy_unicode = false;
            let mut fields = dialog.replacement_fields();
            if let Some(draft) = &self.replace_draft {
                fields.prefill_replacement(draft);
                // HIEW opens both parts in the field of the last replacement.
                if dialog.field != fields.field && dialog.switch_field().is_err() {
                    let _ = fields.switch_field();
                }
            }
            dialog.replacement = Some(Box::new(ReplacementPart {
                fields,
                active: false,
            }));
        }
    }

    pub(super) fn search_key(
        &mut self,
        mut dialog: SearchDialog,
        key: KeyEvent,
    ) -> super::UiAction {
        let block = self
            .editor
            .block_selection()
            .filter(|block| !block.is_marking);
        let last_hit = self.editor.last_search_hit();
        let Some(mut key) = super::Help::route_key(&mut dialog.help, key) else {
            self.dialog = Some(Dialog::Search(dialog));
            return super::UiAction::Continue;
        };
        // As in the views, for a desktop that keeps F11 for itself.
        if is_control_char(key, 'n') {
            key = KeyEvent::new(KeyCode::F(11), KeyModifiers::NONE);
        }
        if let Some(part) = dialog
            .active_replacement_mut()
            .filter(|part| part.assembly.is_some())
        {
            self.search_assembly_key(part, key);
            // The window shows one Help layer, owned by the outer dialog.
            let help = part.help.take();
            if help.is_some() {
                dialog.help = help;
            }
        } else if let Some(query) = dialog.submitted_mask(key, self.editor.mode()) {
            if dialog.block_area && block.is_none() {
                self.dialog = Some(Dialog::SearchNotice("Block not marked"));
                return super::UiAction::Continue;
            }
            let scope = block.filter(|_| dialog.block_area).map(|block| block.range);
            match dialog.request_for(query, &mut self.editor, scope) {
                Ok((request, entry)) => {
                    self.begin_search(request, entry);
                    return super::UiAction::Continue;
                }
                Err(error) => dialog.error = Some(escaped_text(&error)),
            }
        } else if dialog.assembly.is_some() {
            self.search_assembly_key(&mut dialog, key);
        } else if dialog.history.is_some() {
            if let Some(entry) = self.search_history.pick(&mut dialog.history, key) {
                dialog.error = dialog
                    .recall(entry, block.map(|block| block.range), &mut self.editor)
                    .err();
            }
        } else if is_control_char(key, 'c') || key.code == KeyCode::Esc && key.modifiers.is_empty()
        {
            let draft = SearchDraft {
                direction: dialog.direction,
                block_area: dialog.block_area,
            };
            // History still has the original area, even when the repeat
            // can use the new block immediately.
            self.search_draft =
                (draft.block_area != self.editor.search_uses_block()).then_some(draft);
            self.hint(if dialog.replacement.is_some() {
                "Replace canceled"
            } else {
                "Search dialog canceled"
            });
            if let Err(error) = self
                .editor
                .dismiss_search_prompt(draft.direction, draft.block_area)
            {
                self.notice(error.to_string());
            }
            return super::UiAction::Continue;
        } else if let Some(seed) = search_seed_key(key).filter(|_| dialog.replacement.is_none()) {
            self.fill_search_bytes(&mut dialog, seed);
        } else if let Some(action) =
            modal_keys::action(&dialog.functions(self.search_actions()), key)
        {
            match action {
                Ok(SearchFunction::Help) => {
                    let topic = if dialog.replacement.is_some() {
                        super::HelpTopic::Replace
                    } else if dialog.legacy_unicode {
                        super::HelpTopic::UnicodeSearch
                    } else {
                        super::HelpTopic::Search
                    };
                    dialog.help = Some(
                        super::Help::new(topic)
                            .with_bindings(&dialog.functions(self.search_actions())),
                    );
                }
                Ok(SearchFunction::Direction) => {
                    dialog.direction = dialog.direction.reversed();
                }
                Ok(SearchFunction::Area) => {
                    dialog.block_area = !dialog.block_area;
                    dialog.error = None;
                }
                Ok(SearchFunction::LastHit) => {
                    self.dispatch(Command::GotoLastSearchHit);
                    if let Some(offset) = last_hit {
                        if self.editor.mode() == ViewMode::Text {
                            self.place_text_search_hit(offset, false);
                        }
                        self.notice(format!("Last match at {:016X}", offset.get()));
                    }
                    return super::UiAction::Continue;
                }
                Ok(SearchFunction::Interrupted) => {
                    let position = self.editor.interrupted_search_position();
                    self.dispatch(Command::GotoInterruptedSearch);
                    if let Some(offset) = position {
                        if self.editor.mode() == ViewMode::Text {
                            self.place_text_search_hit(offset, false);
                        }
                        self.notice(format!("The search stopped at {:016X}", offset.get()));
                    }
                    return super::UiAction::Continue;
                }
                Ok(SearchFunction::FileBytes) => {
                    let short = self.editor.search_seed(SearchSeed::Short);
                    let seed = if short.is_ok_and(|bytes| dialog.shows_file_bytes(&bytes)) {
                        SearchSeed::Long
                    } else {
                        SearchSeed::Short
                    };
                    self.fill_search_bytes(&mut dialog, seed);
                }
                Ok(SearchFunction::Case) => dialog.toggle_case(),
                Ok(SearchFunction::Alignment) => {
                    dialog.text_profile.alignment = dialog.text_profile.next_alignment().0;
                    dialog.error = None;
                }
                Ok(SearchFunction::TextEncoding) => dialog.switch_encoding(),
                Ok(SearchFunction::Assembly) => {
                    let mode = self.editor.decode_context().mode;
                    let previous = self.search_history.latest().filter(|_| {
                        self.editor.mode() == ViewMode::Code && dialog.replacement.is_none()
                    });
                    // HIEW appends the instruction to the part with the caret.
                    let open = |fields: &mut SearchDialog| {
                        fields.assembly = mode.map(|mode| {
                            if let Some(SearchQuery::InstructionMask {
                                source,
                                mode: previous_mode,
                                step,
                            }) = previous.map(|entry| &entry.query)
                                && (mode == *previous_mode
                                    || mode.is_x86() && previous_mode.is_x86())
                            {
                                return SearchAssembly::from_mask(source, *previous_mode, *step);
                            }
                            SearchAssembly {
                                source: AssemblyField::new(""),
                                mode: fields.instruction_mode.unwrap_or(mode),
                                select: false,
                                choices: None,
                                step: fields.instruction_step,
                            }
                        });
                        fields.error = None;
                    };
                    match dialog.active_replacement_mut() {
                        Some(part) => open(part),
                        None => open(&mut dialog),
                    }
                }
                Ok(SearchFunction::Files) => {
                    self.dispatch(Command::ViewControl(hiewbie_core::ViewControl::SearchFiles));
                    return super::UiAction::Continue;
                }
                Ok(SearchFunction::Count) => {
                    let scope = block.map(|block| block.range);
                    if dialog.block_area && scope.is_none() {
                        self.dialog = Some(Dialog::SearchNotice("Block not marked"));
                        return super::UiAction::Continue;
                    }
                    let scope = scope.filter(|_| dialog.block_area);
                    match dialog.request(&mut self.editor, scope) {
                        Ok((request, _)) => {
                            self.editor.start_search_count(request);
                            self.show_count_progress(Some(Box::new(dialog)));
                            return super::UiAction::Continue;
                        }
                        Err(error) => dialog.error = Some(escaped_text(&error)),
                    }
                }
                Ok(SearchFunction::Review) => {
                    if let Some(action) =
                        self.replace_matches(&mut dialog, block.map(|block| block.range), true)
                    {
                        return action;
                    }
                }
                Ok(
                    SearchFunction::OperandSize
                    | SearchFunction::SelectEncoding
                    | SearchFunction::InstructionStep,
                ) => {}

                Err(_)
                    if matches!(key.code, KeyCode::F(5 | 6 | 8))
                        || (key.code == KeyCode::F(7) && dialog.legacy_unicode) => {}

                Err(reason) => dialog.error = Some(reason.into()),
            }
        } else {
            match (key.code, key.modifiers) {
                (KeyCode::Enter, KeyModifiers::NONE) if dialog.replacement.is_some() => {
                    if let Some(action) =
                        self.replace_enter(&mut dialog, block.map(|block| block.range))
                    {
                        return action;
                    }
                }
                (KeyCode::Enter, KeyModifiers::NONE) if dialog.block_area && block.is_none() => {
                    self.dialog = Some(Dialog::SearchNotice("Block not marked"));
                    return super::UiAction::Continue;
                }
                (KeyCode::Enter, KeyModifiers::NONE) => match dialog.request(
                    &mut self.editor,
                    block.filter(|_| dialog.block_area).map(|block| block.range),
                ) {
                    Ok((request, entry)) => {
                        self.begin_search(request, entry);
                        return super::UiAction::Continue;
                    }
                    Err(error) => dialog.error = Some(escaped_text(&error)),
                },
                (KeyCode::Tab | KeyCode::Up | KeyCode::Down, KeyModifiers::NONE)
                | (KeyCode::BackTab, KeyModifiers::SHIFT) => {
                    if dialog.legacy_unicode {
                        dialog.toggle_case();
                    } else {
                        dialog.with_active(|fields| fields.error = fields.switch_field().err());
                    }
                }
                // HIEW 8.63 opens the window with no patterns as well. It
                // recalls search patterns only, so not in the replacement part.
                (KeyCode::PageDown, KeyModifiers::NONE) if !dialog.replacing() => {
                    dialog.history = Some(HistoryMenu::paged());
                }
                (KeyCode::Char('?'), modifiers)
                    if modifiers - KeyModifiers::SHIFT == KeyModifiers::ALT =>
                {
                    let replacing = dialog.replacing();
                    dialog.with_active(|fields| {
                        fields.error = if replacing {
                            Some(REPLACEMENT_MASK.into())
                        } else {
                            fields.put_wildcard().err().map(str::to_owned)
                        };
                    });
                }
                (KeyCode::Char(character), KeyModifiers::NONE | KeyModifiers::SHIFT)
                    if !unsafe_terminal_character(character) =>
                {
                    dialog.with_active(|fields| {
                        fields.error = fields.type_char(character).err().map(str::to_owned);
                    });
                }
                _ => dialog.with_active(|fields| {
                    if fields.edits(key) {
                        fields.error = None;
                    }
                }),
            }
        }
        self.dialog = Some(Dialog::Search(dialog));
        super::UiAction::Continue
    }

    fn begin_search(&mut self, request: SearchRequest, entry: SearchHistoryEntry) {
        self.search_draft = None;
        self.pending_search_history = Some(entry);
        let cursor = self.editor.cursor();
        // Ctrl+End displays the last Text page. A new
        // backward query still includes the whole page.
        let origin = if request.direction == SearchDirection::Backward
            && self.text_navigation()
            && self.text.end_search_anchor == Some(cursor)
        {
            FileOffset::new(self.editor.document().len())
        } else {
            cursor
        };
        self.editor.start_search_at(request, origin);
        self.scan_position = None;
        self.hint("Searching; Esc cancels");
    }

    /// Enter in HIEW's replace window. The first Enter checks the search
    /// pattern and moves to the replacement part. The second starts the run
    /// that asks at each match (FK-52). `Some` closes the window.
    fn replace_enter(
        &mut self,
        dialog: &mut SearchDialog,
        block: Option<FileRange>,
    ) -> Option<super::UiAction> {
        let scope = block.filter(|_| dialog.block_area);
        if !dialog.replacing() {
            // HIEW closes the window when Enter finds no search pattern.
            if dialog.is_empty() {
                self.hint("Replace canceled");
                return Some(super::UiAction::Continue);
            }
            match dialog.request(&mut self.editor, scope) {
                Ok(_) => {
                    let field = dialog.field;
                    let empty = dialog.replacement_fields();
                    dialog.error = None;
                    if let Some(part) = dialog.replacement.as_deref_mut() {
                        // Tab may have changed the search field; a prefilled
                        // replacement follows it with its bytes.
                        if part.fields.field != field && part.fields.switch_field().is_err() {
                            part.fields = empty;
                        }
                        part.active = true;
                    }
                }
                Err(error) => dialog.error = Some(escaped_text(&error)),
            }
            return None;
        }
        self.replace_matches(dialog, block, false)
    }

    /// Check both parts, then start the run or, for F9 Review, hiewbie's
    /// review of every match in the current file. `Some` closes the window.
    fn replace_matches(
        &mut self,
        dialog: &mut SearchDialog,
        block: Option<FileRange>,
        review: bool,
    ) -> Option<super::UiAction> {
        let scope = block.filter(|_| dialog.block_area);
        let part = dialog.active_fields();
        // HIEW ignores Enter while the replacement is empty.
        if part.is_empty() {
            return None;
        }
        let field = part.field;
        let replacement = part.replacement_bytes();
        let request = replacement.and_then(|bytes| {
            dialog
                .request(&mut self.editor, scope)
                .map(|(request, entry)| (request, entry, bytes))
        });
        match request {
            Ok(_) if dialog.block_area && block.is_none() => {
                self.dialog = Some(Dialog::SearchNotice("Block not marked"));
                Some(super::UiAction::Continue)
            }
            Ok(_)
                if !review
                    && (self.editor.is_read_only()
                        || self.recovery_on_open
                        || self.editor.document().is_dirty()) =>
            {
                let error = if self.recovery_on_open {
                    super::unfinished::NOTICE.into()
                } else if self.editor.is_read_only() {
                    hiewbie_core::Error::ReadOnly.to_string()
                } else {
                    "Save or discard the pending edits first".into()
                };
                dialog.with_active(|fields| fields.error = Some(error));
                None
            }
            Ok((request, entry, bytes)) if !review => {
                self.search_history.remember(entry);
                self.search_draft = None;
                self.replace_draft = Some(ReplaceDraft {
                    field,
                    bytes: bytes.clone(),
                });
                self.start_replace_run(request, bytes);
                Some(super::UiAction::Continue)
            }
            Ok((request, entry, bytes)) => {
                self.search_history.remember(entry);
                self.replace_draft = Some(ReplaceDraft {
                    field,
                    bytes: bytes.clone(),
                });
                self.dialog = Some(Dialog::MultiSearch(Box::new(
                    super::multi_search::Panel::replace_current(
                        hiewbie::file::multi_search::FileSetQuery::Bytes(request),
                        bytes,
                    ),
                )));
                Some(super::UiAction::ReviewMultiFiles)
            }
            Err(error) => {
                dialog.with_active(|fields| fields.error = Some(escaped_text(&error)));
                None
            }
        }
    }

    pub(super) fn search_assembly_available(&self) -> bool {
        let context = self.editor.decode_context();
        context
            .mode
            .is_some_and(|mode| assembly::supports(mode, context.endian))
    }

    fn search_assembly_key(&mut self, dialog: &mut SearchDialog, key: KeyEvent) {
        let Some(mut input) = dialog.assembly.take() else {
            return;
        };
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        // Windows VT can deliver Ctrl+Enter as LF (Ctrl+J).
        let confirm = matches!(
            (key.code, key.modifiers),
            (KeyCode::Enter, KeyModifiers::NONE | KeyModifiers::CONTROL)
        ) || is_control_char(key, 'j');
        if let Some(choices) = &mut input.choices {
            if cancel {
                input.choices = None;
            } else if confirm {
                let part = InstructionSearchPart {
                    source: input.source.text(),
                    candidate: choices.selected,
                };
                input.choices = None;
                self.append_search_parts(dialog, &mut input, vec![part]);
            } else if key.modifiers.is_empty() {
                choices.navigate(key.code);
            }
            dialog.assembly = Some(input);
            return;
        }
        if dialog.error.is_some() {
            if cancel || confirm {
                dialog.error = None;
            }
            dialog.assembly = Some(input);
            return;
        }
        let bindings = input.functions();
        if input.source.history_key(key, &self.search_assembly_history) {
            dialog.assembly = Some(input);
            return;
        }
        if cancel {
            return;
        }
        match modal_keys::action(&bindings, key) {
            Some(Ok(SearchFunction::Help)) => {
                dialog.help = Some(
                    super::Help::new(super::HelpTopic::SearchAssembly).with_bindings(&bindings),
                );
            }
            Some(Ok(SearchFunction::OperandSize)) => {
                input.mode = match input.mode {
                    DecodeMode::X86_16 => DecodeMode::X86_32,
                    DecodeMode::X86_32 => DecodeMode::X86_64,
                    DecodeMode::X86_64 => DecodeMode::X86_16,
                    mode => mode,
                };
                dialog.error = None;
            }
            Some(Ok(SearchFunction::SelectEncoding)) => {
                input.select = !input.select;
                dialog.error = None;
            }
            Some(Ok(SearchFunction::InstructionStep)) => {
                input.step = match input.step {
                    InstructionSearchStep::Command => InstructionSearchStep::Byte,
                    InstructionSearchStep::Byte => InstructionSearchStep::Command,
                };
                dialog.error = None;
            }
            Some(Err(error)) => dialog.error = Some(error.into()),
            None if confirm => {
                let source = input.source.text();
                if dialog
                    .instruction_mode
                    .is_some_and(|mode| mode != input.mode)
                {
                    dialog.error = Some("Use one instruction mode per search pattern".into());
                } else if source.contains('/') {
                    if input.select {
                        dialog.error = Some(
                            "Select each encoding before adding it to a slash sequence".into(),
                        );
                    } else {
                        match InstructionSearchPart::parse_sequence(&source) {
                            Ok(parts) => self.append_search_parts(dialog, &mut input, parts),
                            Err(error) => dialog.error = Some(search_assembly_error(error)),
                        }
                    }
                } else if input.select {
                    match self.editor.assemble_search_instruction_after_selected(
                        &dialog.instruction_parts,
                        &source,
                        input.mode,
                    ) {
                        Ok(bytes) if bytes.len() > 1 => {
                            input.choices = Some(Choices { bytes, selected: 0 });
                            dialog.error = None;
                        }
                        Ok(_) => self.append_search_parts(
                            dialog,
                            &mut input,
                            vec![InstructionSearchPart {
                                source,
                                candidate: 0,
                            }],
                        ),
                        Err(error) => dialog.error = Some(search_assembly_error(error)),
                    }
                } else {
                    self.append_search_parts(
                        dialog,
                        &mut input,
                        vec![InstructionSearchPart {
                            source,
                            candidate: 0,
                        }],
                    );
                }
            }
            None => {
                dialog.error = input
                    .source
                    .edit(key)
                    .err()
                    .map(|error| escaped_text(&error.to_string()));
            }
            Some(Ok(_)) => {}
        }
        dialog.assembly = Some(input);
    }

    fn append_search_parts(
        &mut self,
        dialog: &mut SearchDialog,
        input: &mut SearchAssembly,
        new_parts: Vec<InstructionSearchPart>,
    ) {
        let empty = match (dialog.field, &dialog.translated) {
            (SearchField::Text, Some(input)) => input.bytes.values().is_empty(),
            _ => dialog.input.values().is_empty(),
        };
        let semantic = !dialog.instruction_parts.is_empty() || empty;
        let mut parts = dialog.instruction_parts.clone();
        parts.extend(
            new_parts
                .into_iter()
                .map(SelectedInstructionSearchPart::from),
        );
        let computed = self
            .editor
            .preview_selected_instruction_search(&mut parts, input.mode);
        match computed {
            Ok(bytes) => {
                if semantic {
                    dialog.set_instruction_preview(parts, input.mode, input.step, &bytes);
                } else if let Err(error) = dialog.append_instruction(&bytes) {
                    dialog.error = Some(escaped_text(&error));
                    return;
                }
                self.search_assembly_history.remember(input.source.text());
                input.source.clear();
                dialog.error = None;
            }
            Err(error) => dialog.error = Some(search_assembly_error(error)),
        }
    }

    pub(super) fn reverse_search(&mut self) {
        self.search_draft = None;
        let direction = match self.editor.reverse_search_direction() {
            SearchDirection::Forward => "Forward",
            SearchDirection::Backward => "Backward",
        };
        self.hint(format!("Search direction: {direction}"));
    }

    pub(super) fn find_different_byte(&mut self) {
        match self.editor.start_different_byte_search() {
            Ok(true) => {
                self.scan_position = None;
                self.hint("Searching for a different byte; Esc cancels");
            }
            Ok(false) if self.editor.search_direction() == SearchDirection::Backward => {
                self.dialog = Some(Dialog::OtherMiss(None));
            }
            Ok(false) => {}
            Err(error) => self.notice(format!("Search stopped: {error}")),
        }
    }

    fn show_count_progress(&mut self, back: Option<Box<SearchDialog>>) {
        self.count_back = back;
        self.scan_position = None;
        self.hint("Counting; Esc stops");
    }

    /// Count the pattern that Shift+F7 repeats.
    pub(super) fn count_last_pattern(&mut self) {
        if self.editor.start_last_search_count() {
            self.show_count_progress(None);
        } else {
            self.open_search_prompt();
        }
    }

    fn finish_count(&mut self, total: u64, stopped: Option<FileOffset>) {
        self.scan_position = None;
        self.hint("");
        self.dialog = Some(Dialog::SearchCount(SearchCount {
            total,
            stopped,
            back: self.count_back.take(),
        }));
    }

    pub(super) fn repeat_search(&mut self) {
        match self.editor.repeat_search() {
            SearchRepeat::Started => {
                self.scan_position = None;
                self.hint("Searching; Esc cancels");
            }
            // HIEW 8.63 opens Search when there is nothing to repeat.
            SearchRepeat::NoQuery => self.open_search_prompt(),
            SearchRepeat::AtLastRow => {}
            SearchRepeat::Exhausted => {
                self.hint("No further match; search does not wrap");
                self.dialog = Some(Dialog::SearchMiss(self.editor.search_miss_boundary()));
            }
        }
    }

    pub(super) fn cancel_active_search(&mut self, references: bool) {
        if let Some((total, reached)) = self.editor.running_search_count() {
            self.editor.cancel_search();
            self.finish_count(total, Some(reached));
            return;
        }
        if self.replacing_matches() {
            self.pending_search_history = None;
            self.abort_replace_run();
            return;
        }
        self.editor.interrupt_search();
        self.pending_search_history = None;
        self.scan_position = None;
        if !references || !self.return_from_string_reference() {
            self.hint("Search canceled; cursor unchanged");
            self.dialog = Some(Dialog::SearchNotice("Aborted by hacker"));
        }
    }

    #[cfg(test)]
    pub(super) fn advance_search(&mut self) {
        let references = self.editor.is_searching_references();
        let previous_mode = self.editor.mode();
        let different_byte = self.editor.is_searching_different_byte();
        let result = self.editor.step_search(SEARCH_STEP_BYTES);
        self.report_search_progress(
            references,
            different_byte,
            previous_mode,
            result.map_err(Into::into),
        );
    }

    pub(super) fn report_search_progress(
        &mut self,
        references: bool,
        different_byte: bool,
        previous_mode: ViewMode,
        progress: Result<Option<SearchProgress>, hiewbie::file::SaveError>,
    ) {
        let from_text_end = self.text.end_search_anchor.is_some();
        if progress.is_err() {
            self.count_back = None;
        }
        let repeat = self.pending_search_history.is_none();
        if matches!(progress, Ok(Some(SearchProgress::Found(_)))) {
            self.text.end_search_anchor = None;
        }
        if !matches!(progress, Ok(Some(SearchProgress::Pending { .. }))) {
            let entry = self.pending_search_history.take();
            if matches!(
                progress,
                Ok(Some(SearchProgress::Found(_) | SearchProgress::NotFound))
            ) && let Some(entry) = entry
            {
                if let SearchQuery::InstructionMask { source, .. } = &entry.query {
                    self.search_assembly_history.remember(source.clone());
                }
                self.search_history.remember(entry);
            }
        }
        match progress {
            Ok(Some(SearchProgress::Pending { .. }))
                if references && self.editor.reference_preparation_bytes_read().is_some() =>
            {
                self.scan_position = None;
                self.hint("Preparing references; Esc cancels");
            }
            Ok(Some(SearchProgress::Pending { .. }))
                if self
                    .editor
                    .instruction_search_preparation_bytes_read()
                    .is_some() =>
            {
                self.scan_position = None;
                self.hint("Preparing instruction mapping; Esc cancels");
            }
            Ok(Some(SearchProgress::Pending { next })) => {
                if let Some(position) = self.editor.search_decoder_index_position() {
                    self.scan_position = None;
                    self.hint(format!(
                        "Indexing search context {:X}/{:X}; Esc cancels",
                        position.indexed_until, position.target
                    ));
                } else {
                    self.scan_position = Some(next);
                    self.hint(format!("Scanning {:016X}; Esc cancels", next.get()));
                }
            }
            Ok(Some(SearchProgress::Found(offset))) if references => {
                self.mode_viewports.reference_cursor = None;
                if let Some(origin) = &mut self.string_return
                    && origin.references
                {
                    origin.reference_order = self.editor.navigation_order();
                }
                if let Some(hit) = self.editor.reference_hit()
                    && let Some(record) = hit.kind.relocation_record()
                {
                    self.center_hex_position(offset);
                    self.notice(format!(
                        "{} at {:X} (record {:X}). Ctrl+F6 finds the next",
                        hit.kind,
                        offset.get(),
                        record.offset.get()
                    ));
                } else {
                    if previous_mode == ViewMode::Hex {
                        self.top = offset.get();
                    }
                    if self
                        .editor
                        .decode_context()
                        .mode
                        .is_some_and(DecodeMode::is_x86)
                    {
                        self.place_code_context(self.visible_rows / 2);
                        self.mode_viewports.reference_cursor = Some(offset);
                        self.editor
                            .set_reference_viewport_top(FileOffset::new(self.top));
                    }
                    let hit = self.editor.reference_hit().map(|hit| hit.kind);
                    self.hint(if hit == Some(ReferenceKind::ResourceId) {
                        format!(
                            "{:016X} passes this number, perhaps not as an ID; Ctrl+F6 finds the next",
                            offset.get()
                        )
                    } else {
                        format!(
                            "Reference at {:016X}; Ctrl+F6 finds the next",
                            offset.get()
                        )
                    });
                }
            }
            Ok(Some(SearchProgress::Found(offset))) if different_byte => {
                if previous_mode == ViewMode::Hex {
                    self.center_hex_position(offset);
                } else if previous_mode == ViewMode::Code {
                    self.place_code_context(self.visible_rows / 2);
                } else {
                    self.mode_viewports.forget_text_entry();
                }
                self.hint(format!("Different byte at {:016X}", offset.get()));
            }
            Ok(Some(SearchProgress::Found(offset))) => {
                if previous_mode == ViewMode::Text {
                    let center = (from_text_end || repeat)
                        && self.editor.search_direction() == SearchDirection::Backward;
                    self.place_text_search_hit(offset, center);
                } else if previous_mode == ViewMode::Hex {
                    self.center_hex_position(offset);
                } else if previous_mode == ViewMode::Code {
                    self.place_code_context(self.visible_rows / 2);
                }
                if self.replacing_matches() {
                    self.replace_run_found();
                    return;
                }
                self.hint(format!(
                    "Found at {:016X}; Shift+F7/Ctrl+R repeats",
                    offset.get()
                ));
            }
            Ok(Some(SearchProgress::Counted(total))) => self.finish_count(total, None),
            Ok(Some(SearchProgress::DifferentByteMiss { boundary })) => {
                self.dialog = Some(Dialog::OtherMiss(boundary));
            }
            Ok(Some(SearchProgress::NotFound)) if different_byte => {
                if previous_mode == ViewMode::Hex {
                    self.center_hex_position(self.editor.cursor());
                } else if previous_mode == ViewMode::Code {
                    self.place_code_context(self.visible_rows / 2);
                }
            }
            Ok(Some(SearchProgress::NotFound)) if self.replacing_matches() => {
                self.replace_run_exhausted();
            }
            Ok(Some(SearchProgress::NotFound)) => {
                self.hint("No match; search does not wrap");
                self.dialog = Some(if references {
                    self.scan_position = self.editor.reference_scan_position();
                    Dialog::ReferenceMiss
                } else {
                    Dialog::SearchMiss(self.editor.search_miss_boundary())
                });
            }
            Ok(None) => {}
            Err(error) => {
                if self.replacing_matches() {
                    self.abort_replace_run();
                }
                self.editor.cancel_search();
                self.notice(format!("Search stopped: {error}"));
            }
        }
    }
}
