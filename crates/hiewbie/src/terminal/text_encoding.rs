use super::field::TextField;
use super::modal_keys::{self, Bar, Binding};
use std::sync::Arc;

use hiewbie_core::codepage::{
    ConsoleCodePage, LegacyCodePage, cp437, cp866, encode_cp437, pc_glyph,
};
use hiewbie_core::encoding::{self, CodecBackend, DecodeStatus, EncodingId};
use hiewbie_core::formats::{Endian, FileRange};
use hiewbie_core::strings::StringEncoding;
use hiewbie_core::translation::{TranslationTable, XltConsolePage};
use hiewbie_core::{ByteSource, Command, EncodedCharacter, FileOffset};
use ratatui::Frame;
use ratatui::buffer::CellWidth;
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Margin, Position, Rect};
use ratatui::style::Color;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::help::{Help, HelpTopic};
use super::mouse::{ListGesture, ListPointer};
use super::render::{
    ACTIVE_SEARCH_FIELD, ERROR_PANEL, FOCUSED_ROW, HEADER, PANEL, byte_chart_surface,
    dialog_surface_layout, lower_center_dialog_with_dimmed_shadow, row, text_table_surface,
};
use super::{Dialog, Ui, UiAction, is_control_char};
use crate::hiew_xlt::TextTables;

const DEFAULT_CHART_COLOR: u8 = 0x70;
const NO_CODE_PAGE_HISTORY: &str = "No history exists";
const AS_IS: usize = 1;
const UTF8: usize = 3;
const LEGACY_UNICODE: usize = 4;
const EXTENDED_PROFILES: [usize; 4] = [0, 2, 5, 6];
const ANSI_PAGE: u16 = 0;
const OEM_PAGE: u16 = 1;
const CODE_PAGE_DIGITS: usize = 5;
const BUILT_IN: [&str; 7] = [
    "Auto", "As Is", "CP866", "Utf-8", "Unicode", "UTF-16LE", "UTF-16BE",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct EncodingSelection {
    index: usize,
    odd: bool,
    page: u16,
    xlt_target: Option<EncodingId>,
}

impl Default for EncodingSelection {
    fn default() -> Self {
        Self {
            index: 0,
            odd: false,
            page: OEM_PAGE,
            xlt_target: None,
        }
    }
}

impl EncodingSelection {
    fn page_label(self) -> String {
        match self.page {
            ANSI_PAGE => "ANSI".into(),
            OEM_PAGE => "OEM".into(),
            number => number.to_string(),
        }
    }

    fn alignment_label(self) -> &'static str {
        if self.odd { "Odd" } else { "Even" }
    }
}

struct CodePageAliases {
    ansi: u16,
    oem: u16,
    display: ConsoleCodePage,
}

impl CodePageAliases {
    const PORTABLE: Self = Self {
        ansi: 1252,
        oem: 437,
        display: ConsoleCodePage::Cp437,
    };

    fn for_host() -> Self {
        #[cfg(windows)]
        {
            let pages = hiewbie_windows_input::system_code_pages();
            Self::system(pages.ansi, pages.oem)
        }
        #[cfg(not(windows))]
        {
            Self::PORTABLE
        }
    }

    #[cfg(any(test, windows))]
    fn system(ansi: u32, oem: u32) -> Self {
        let bundled = |id| {
            u16::try_from(id)
                .ok()
                .filter(|&number| LegacyCodePage::from_number(number).is_some())
        };
        let oem = bundled(oem).unwrap_or(Self::PORTABLE.oem);
        let display = match oem {
            437 => ConsoleCodePage::Cp437,
            866 => ConsoleCodePage::Cp866,
            other => encoding::resolve(&other.to_string())
                .filter(|id| matches!(id.profile().backend, CodecBackend::SingleByte(_)))
                .map_or(ConsoleCodePage::Cp437, ConsoleCodePage::Native),
        };
        Self {
            ansi: bundled(ansi).unwrap_or(Self::PORTABLE.ansi),
            oem,
            display,
        }
    }

    fn conversion(&self, number: u16) -> Option<LegacyCodePage> {
        LegacyCodePage::from_number(match number {
            ANSI_PAGE => self.ansi,
            OEM_PAGE => self.oem,
            _ => number,
        })
        .map(|page| page.with_display(self.display))
    }
}

#[derive(Clone, Copy, Default)]
pub(super) enum DetectedEncoding {
    #[default]
    Cp437,
    Utf8,
    Utf16(Endian),
    Utf32(Endian),
    Utf16Heuristic(Endian),
    Utf32Heuristic(Endian),
    Native(EncodingId),
}

pub(super) struct TextEncoding {
    tables: TextTables,
    selection: EncodingSelection,
    code_pages: CodePageAliases,
    chart_color: u8,
    recent: Vec<EncodingId>,
    favorites: Vec<EncodingId>,
}

impl Default for TextEncoding {
    fn default() -> Self {
        Self {
            tables: Ok(Arc::default()),
            selection: EncodingSelection::default(),
            code_pages: CodePageAliases::for_host(),
            chart_color: DEFAULT_CHART_COLOR,
            recent: Vec::new(),
            favorites: Vec::new(),
        }
    }
}

impl TextEncoding {
    pub(super) fn uses_automatic_detection(&self) -> bool {
        self.selection.index == 0
    }

    #[cfg(test)]
    pub(super) fn use_portable_code_pages(&mut self) {
        self.code_pages = CodePageAliases::PORTABLE;
    }

    pub(super) fn set_profile(&mut self, encoding: crate::settings::Encoding) {
        use crate::settings::Encoding;
        self.selection = match encoding {
            Encoding::Auto => EncodingSelection::default(),
            Encoding::Cp437 => EncodingSelection {
                index: 1,
                ..EncodingSelection::default()
            },
            Encoding::Cp866 => EncodingSelection {
                index: 2,
                ..EncodingSelection::default()
            },
            Encoding::Utf8 => EncodingSelection {
                index: 3,
                ..EncodingSelection::default()
            },
            Encoding::Utf16Le => EncodingSelection {
                index: 5,
                ..EncodingSelection::default()
            },
            Encoding::Utf16Be => EncodingSelection {
                index: 6,
                ..EncodingSelection::default()
            },
            Encoding::Native(id) => EncodingSelection {
                index: self.native_start()
                    + encoding::profiles()
                        .iter()
                        .position(|profile| profile.id == id)
                        .unwrap_or(0),
                ..EncodingSelection::default()
            },
        };
    }

    pub(super) fn set_tables(&mut self, tables: TextTables) {
        self.tables = tables;
        self.selection = EncodingSelection::default();
    }

    pub(super) fn loaded_tables(&self) -> TextTables {
        self.tables.clone()
    }

    pub(super) fn oem_export_encoding(&self) -> Option<EncodingId> {
        encoding::resolve(&self.code_pages.oem.to_string())
            .filter(|id| id.profile().capabilities.encode)
    }

    pub(super) fn copy_tables_from(&mut self, other: &Self) {
        self.set_tables(other.tables.clone());
        self.chart_color = other.chart_color;
        self.selection.xlt_target = other.selection.xlt_target;
        self.recent.clone_from(&other.recent);
        self.favorites.clone_from(&other.favorites);
    }

    pub(super) fn selection(&self) -> EncodingSelection {
        self.selection
    }

    pub(super) fn annotation_profile(&self) -> hiewbie::file::annotations::TextProfile {
        let selection = self.selection;
        hiewbie::file::annotations::TextProfile {
            mode: u8::try_from(selection.index)
                .ok()
                .filter(|&index| index < BUILT_IN.len() as u8)
                .unwrap_or(0),
            code_page: selection.page,
            odd: selection.odd,
            native_encoding: self.native_id(selection.index),
        }
    }

    pub(super) fn restore_annotation_profile(
        &mut self,
        profile: hiewbie::file::annotations::TextProfile,
    ) {
        let index = profile
            .native_encoding
            .and_then(|id| {
                encoding::profiles()
                    .iter()
                    .position(|profile| profile.id == id)
            })
            .map_or(usize::from(profile.mode), |index| {
                self.native_start() + index
            });
        self.select(EncodingSelection {
            index,
            page: profile.code_page,
            odd: profile.odd,
            xlt_target: self.selection.xlt_target,
        });
    }

    pub(super) fn uses_legacy_unicode(&self) -> bool {
        self.selection.index == LEGACY_UNICODE
    }

    pub(super) fn select(&mut self, selection: EncodingSelection) {
        if selection.xlt_target != self.selection.xlt_target
            && let Some(target) = selection.xlt_target
            && let Ok(tables) = &mut self.tables
        {
            for table in Arc::make_mut(tables) {
                table.set_console_page(XltConsolePage::Native(target));
            }
        }
        if let Some(id) = self.native_id(selection.index) {
            self.recent.retain(|entry| *entry != id);
            self.recent.insert(0, id);
            self.recent.truncate(8);
        }
        self.selection = EncodingSelection {
            index: selection.index.min(self.count() - 1),
            ..selection
        };
    }

    fn tables(&self) -> &[TranslationTable] {
        self.tables.as_deref().unwrap_or_default()
    }

    fn native_start(&self) -> usize {
        BUILT_IN.len() + self.tables().len()
    }

    fn native_id(&self, index: usize) -> Option<EncodingId> {
        encoding::profiles()
            .get(index.checked_sub(self.native_start())?)
            .map(|profile| profile.id)
    }

    fn count(&self) -> usize {
        self.native_start() + encoding::profiles().len()
    }

    fn is_xlt(&self, index: usize) -> bool {
        (BUILT_IN.len()..self.native_start()).contains(&index)
    }

    pub(super) fn set_xlt_code_page(&mut self, number: Option<u16>) {
        let Some(id) = number.and_then(|number| encoding::resolve(&number.to_string())) else {
            return;
        };
        if matches!(id.profile().backend, CodecBackend::SingleByte(_)) {
            self.select(EncodingSelection {
                xlt_target: Some(id),
                ..self.selection
            });
        }
    }

    fn name(&self, index: usize) -> &str {
        if let Some(id) = self.native_id(index) {
            return id.profile().name;
        }
        BUILT_IN
            .get(index)
            .copied()
            .unwrap_or_else(|| self.tables()[index - BUILT_IN.len()].name())
    }

    pub(super) fn hex_table(&self) -> HexTable<'_> {
        match self.selection.index {
            UTF8 => HexTable::Utf8,
            LEGACY_UNICODE => HexTable::Unicode {
                page: self.code_pages.conversion(self.selection.page),
                odd: self.selection.odd,
            },
            index if self.is_xlt(index) => {
                HexTable::Mapping(&self.tables()[index - BUILT_IN.len()])
            }
            _ => HexTable::Raw,
        }
    }

    pub(super) fn decoder(&self, detected: DetectedEncoding) -> TextDecoder<'_> {
        self.decoder_for(self.selection, detected)
    }

    fn decoder_for(
        &self,
        selection: EncodingSelection,
        detected: DetectedEncoding,
    ) -> TextDecoder<'_> {
        let utf16 = |endian, page| {
            TextDecoder::Utf16(Utf16Decoder {
                endian,
                odd: selection.odd,
                page,
            })
        };
        if let Some(id) = self.native_id(selection.index) {
            // Resolve BOM policies once from the document prefix. Viewport decoding
            // never infers host endianness or treats a mid-file marker as a BOM.
            let id = match (id, detected) {
                (EncodingId::UTF16, DetectedEncoding::Utf16(Endian::Little)) => EncodingId::UTF16LE,
                (EncodingId::UTF16, _) => EncodingId::UTF16BE,
                (EncodingId::UTF32, DetectedEncoding::Utf32(Endian::Little)) => EncodingId::UTF32LE,
                (EncodingId::UTF32, _) => EncodingId::UTF32BE,
                _ => id,
            };
            return TextDecoder::Native(id);
        }
        match selection.index {
            0 => match detected {
                DetectedEncoding::Cp437 => TextDecoder::Cp437,
                DetectedEncoding::Utf8 => TextDecoder::Utf8,
                DetectedEncoding::Utf16(endian) | DetectedEncoding::Utf16Heuristic(endian) => {
                    utf16(endian, None)
                }
                DetectedEncoding::Utf32(Endian::Little)
                | DetectedEncoding::Utf32Heuristic(Endian::Little) => {
                    TextDecoder::Native(EncodingId::UTF32LE)
                }
                DetectedEncoding::Utf32(Endian::Big)
                | DetectedEncoding::Utf32Heuristic(Endian::Big) => {
                    TextDecoder::Native(EncodingId::UTF32BE)
                }
                DetectedEncoding::Native(id) => TextDecoder::Native(id),
            },
            AS_IS => TextDecoder::Cp437,
            2 => TextDecoder::Cp866,
            UTF8 => TextDecoder::Utf8,
            LEGACY_UNICODE => utf16(Endian::Little, self.code_pages.conversion(selection.page)),
            5 => utf16(Endian::Little, None),
            6 => utf16(Endian::Big, None),
            index => TextDecoder::Table(&self.tables()[index - BUILT_IN.len()]),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum HexTable<'a> {
    Raw,
    Mapping(&'a TranslationTable),
    Utf8,
    Unicode {
        page: Option<LegacyCodePage>,
        odd: bool,
    },
}

impl HexTable<'_> {
    pub(super) fn byte_glyph(self, byte: u8) -> char {
        match self {
            Self::Mapping(table) => hex_cell_character(table.glyph(byte)),
            _ => pc_glyph(byte),
        }
    }

    pub(super) fn word_glyph(self, word: u16) -> char {
        let Some(character) = char::from_u32(u32::from(word)) else {
            return '?';
        };
        if let Self::Unicode {
            page: Some(page), ..
        } = self
        {
            let mut encoded = [0; 4];
            return match page.encode(character, &mut encoded) {
                [byte] => hex_cell_character(page.glyph(*byte)),
                _ => hex_cell_character(character),
            };
        }
        hex_cell_character(character)
    }

    pub(super) fn encode_byte(self, character: char) -> Option<u8> {
        if super::unsafe_terminal_character(character) {
            return None;
        }
        match self {
            Self::Mapping(table) => table.encode(character),
            // What this table shows for the byte, it also takes.
            Self::Raw => encode_cp437(character),
            _ if character.is_ascii() => Some(character as u8),
            _ => None,
        }
    }
}

fn hex_cell_character(character: char) -> char {
    if super::unsafe_terminal_character(character)
        || character.encode_utf8(&mut [0; 4]).cell_width() != 1
    {
        '?'
    } else {
        character
    }
}

pub(super) fn utf8_hex_glyphs(bytes: &[u8]) -> Vec<char> {
    let mut glyphs = vec!['.'; bytes.len()];
    let mut offset = 0;
    while let Some(&first) = bytes.get(offset) {
        if first.is_ascii() {
            glyphs[offset] = pc_glyph(first);
            offset += 1;
            continue;
        }
        let width = match first {
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => 1,
        };
        if let Some(character) = bytes
            .get(offset..offset + width)
            .and_then(|scalar| std::str::from_utf8(scalar).ok())
            .and_then(|scalar| scalar.chars().next())
        {
            glyphs[offset] = hex_cell_character(character);
            offset += width;
        } else {
            offset += 1;
        }
    }
    glyphs
}

#[derive(Clone, Copy)]
pub(super) enum TextDecoder<'a> {
    Cp437,
    Cp866,
    Utf8,
    Utf16(Utf16Decoder),
    Table(&'a TranslationTable),
    Native(EncodingId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TextByteEncoding {
    Cp437,
    Cp866,
    Utf8,
    Utf16(Endian),
    Native(EncodingId),
}

impl TextByteEncoding {
    pub(super) fn encode(self, character: char) -> Option<EncodedCharacter> {
        let byte = match self {
            Self::Native(id) => {
                if !id.profile().capabilities.encode {
                    return None;
                }
                let mut utf8 = [0; 4];
                let bytes = encoding::encode(id, character.encode_utf8(&mut utf8)).ok()?;
                return EncodedCharacter::new(&bytes);
            }
            Self::Utf8 => {
                return EncodedCharacter::new(character.encode_utf8(&mut [0; 4]).as_bytes());
            }
            Self::Utf16(endian) => {
                let mut words = [0; 2];
                let words = character.encode_utf16(&mut words);
                let mut bytes = [0; 4];
                let (pairs, _) = bytes.as_chunks_mut::<2>();
                for (pair, word) in pairs.iter_mut().zip(words.iter().copied()) {
                    pair.copy_from_slice(&match endian {
                        Endian::Little => word.to_le_bytes(),
                        Endian::Big => word.to_be_bytes(),
                    });
                }
                return EncodedCharacter::new(&bytes[..words.len() * 2]);
            }
            Self::Cp437 => encode_cp437(character),
            Self::Cp866 if character.is_ascii() => Some(character as u8),
            Self::Cp866 => (0x80..=u8::MAX).find(|&byte| cp866(byte) == character),
        }?;
        EncodedCharacter::new(&[byte])
    }

    pub(super) fn encoded_len(self, character: char) -> usize {
        match self {
            Self::Cp437 | Self::Cp866 => 1,
            Self::Utf8 => character.len_utf8(),
            Self::Utf16(_) => character.len_utf16() * 2,
            Self::Native(_) => self
                .encode(character)
                .map_or(1, |encoded| encoded.bytes().len()),
        }
    }

    pub(super) fn decode(self, bytes: &[u8]) -> Option<String> {
        match self {
            Self::Native(id) => {
                let units = encoding::decode(id, bytes, 0).ok()?;
                if units.iter().any(|unit| {
                    !matches!(
                        unit.status,
                        DecodeStatus::Valid | DecodeStatus::Bom | DecodeStatus::Control
                    )
                }) {
                    return None;
                }
                Some(units.into_iter().fold(String::new(), |mut text, unit| {
                    text.push_str(&unit.text);
                    text
                }))
            }
            Self::Cp437 => Some(bytes.iter().copied().map(cp437).collect()),
            Self::Cp866 => Some(bytes.iter().copied().map(cp866).collect()),
            Self::Utf8 => std::str::from_utf8(bytes).ok().map(str::to_owned),
            Self::Utf16(endian) if bytes.len().is_multiple_of(2) => {
                let (words, _) = bytes.as_chunks::<2>();
                let words = words.iter().map(|&pair| utf16_word(endian, pair));
                char::decode_utf16(words).collect::<Result<_, _>>().ok()
            }
            Self::Utf16(_) => None,
        }
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn current_text_profile(&mut self) -> StringEncoding {
        self.prepare_text_options();
        self.text
            .encoding
            .decoder(self.text.detected_encoding())
            .string_encoding()
    }
}

impl TextDecoder<'_> {
    fn string_encoding(self) -> StringEncoding {
        match self {
            Self::Cp437 => StringEncoding::Cp437,
            Self::Cp866 => StringEncoding::Cp866,
            Self::Utf8 => StringEncoding::Utf8,
            Self::Utf16(decoder) => StringEncoding::AlignedUtf16 {
                endian: decoder.endian,
                odd: decoder.odd,
                output_page: decoder.page,
            },
            Self::Table(table) => StringEncoding::Xlt(Arc::new(table.clone())),
            Self::Native(id) => StringEncoding::Native(id),
        }
    }

    pub(super) fn byte_encoding(self) -> Option<TextByteEncoding> {
        Some(match self {
            Self::Cp437 => TextByteEncoding::Cp437,
            Self::Cp866 => TextByteEncoding::Cp866,
            Self::Utf8 => TextByteEncoding::Utf8,
            Self::Utf16(utf16) => TextByteEncoding::Utf16(utf16.endian),
            Self::Table(_) => return None,
            Self::Native(id) => TextByteEncoding::Native(id),
        })
    }

    pub(super) fn encode(self, character: char) -> Option<EncodedCharacter> {
        if matches!(self, Self::Native(id) if !id.supports_character_edit()) {
            return None;
        }
        if let Self::Table(table) = self {
            return EncodedCharacter::new(&[table.encode(character)?]);
        }
        self.byte_encoding()?.encode(character)
    }

    pub(super) fn is_byte_table(self) -> bool {
        match self {
            Self::Cp437 | Self::Cp866 | Self::Table(_) => true,
            Self::Native(id) => matches!(id.profile().backend, CodecBackend::SingleByte(_)),
            _ => false,
        }
    }

    pub(super) fn unit_alignment(self) -> u64 {
        match self {
            Self::Utf16(_) => 2,
            Self::Native(EncodingId::UTF16LE | EncodingId::UTF16BE | EncodingId::UTF16) => 2,
            Self::Native(EncodingId::UTF32LE | EncodingId::UTF32BE | EncodingId::UTF32) => 4,
            _ => 1,
        }
    }

    pub(super) fn is_unicode(self) -> bool {
        matches!(self, Self::Utf8 | Self::Utf16(_) | Self::Native(_))
    }

    pub(super) fn glyph(self, byte: u8) -> char {
        match self {
            Self::Table(table) => table.glyph(byte),
            Self::Cp866 if byte >= 0x80 => cp866(byte),
            Self::Native(id) => encoding::decode_first(id, &[byte], 0)
                .filter(|unit| unit.status == DecodeStatus::Valid)
                .and_then(|unit| unit.text.chars().next())
                .filter(|character| !super::unsafe_terminal_character(*character))
                .unwrap_or('�'),
            _ => pc_glyph(byte),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Utf16Decoder {
    endian: Endian,
    odd: bool,
    pub(super) page: Option<LegacyCodePage>,
}

impl Utf16Decoder {
    pub(super) fn aligned(self, offset: u64) -> bool {
        (offset & 1 == 1) == self.odd
    }

    pub(super) fn word(self, bytes: &[u8]) -> Option<u16> {
        let [first, second, ..] = bytes else {
            return None;
        };
        Some(utf16_word(self.endian, [*first, *second]))
    }
}

fn utf16_word(endian: Endian, pair: [u8; 2]) -> u16 {
    match endian {
        Endian::Little => u16::from_le_bytes(pair),
        Endian::Big => u16::from_be_bytes(pair),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PickerKind {
    Text,
    Extended,
    Catalog,
    BinaryView,
    BinaryEdit,
}

impl PickerKind {
    fn extended(self) -> bool {
        matches!(self, Self::Extended | Self::Catalog)
    }

    fn binary(self) -> bool {
        matches!(self, Self::BinaryView | Self::BinaryEdit)
    }
}

pub(super) struct EncodingPicker {
    selected: EncodingSelection,
    choices: Vec<usize>,
    all_choices: Vec<usize>,
    filter: TextField,
    preview: Vec<u8>,
    preview_offset: u64,
    filter_favorites: bool,
    filter_recent: bool,
    initial: usize,
    first: usize,
    kind: PickerKind,
    pointer: ListPointer,
    help: Option<Help>,
    chart: Option<ByteChart>,
    code_page: Option<CodePageInput>,
    detection: Option<DetectionReview>,
}

struct DetectionReview {
    report: encoding::ScopedDetection,
    selection: EncodingSelection,
    marked: bool,
    close: Rect,
}

struct CodePageInput {
    field: TextField,
    error: Option<&'static str>,
}

impl CodePageInput {
    fn new(number: u16) -> Self {
        Self {
            field: TextField::code_page(number),
            error: None,
        }
    }

    fn render(&self, frame: &mut Frame<'_>, area: Rect, has_caret: bool) {
        let display = lower_center_dialog_with_dimmed_shadow(frame, area, 31, PANEL);
        let label = "  Unicode codepage:";
        if display.height != 0 && display.width >= (label.len() + CODE_PAGE_DIGITS + 1) as u16 {
            let content = format!("{:░<CODE_PAGE_DIGITS$}", self.field.text());
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::raw(label),
                    Span::styled(content, ACTIVE_SEARCH_FIELD),
                ]))
                .style(PANEL),
                row(display, 0),
            );
            if has_caret && let Some(caret) = self.field.active_caret() {
                frame.set_cursor_position((display.x + (label.len() + caret) as u16, display.y));
            }
        }
        if let Some(error) = self.error {
            let notice = lower_center_dialog_with_dimmed_shadow(frame, area, 48, ERROR_PANEL);
            let middle = notice.height.saturating_sub(1) / 2;
            let message = Line::from(error);
            let padding = notice.width.saturating_sub(message.width() as u16) / 2;
            frame.render_widget(
                Paragraph::new(message).style(ERROR_PANEL),
                row(notice, middle).inner(Margin::new(padding, 0)),
            );
        }
    }
}

struct ByteChart {
    close: Rect,
    selected: usize,
}

impl EncodingPicker {
    fn selected_row(&self) -> usize {
        self.choices
            .iter()
            .position(|&index| index == self.selected.index)
            .unwrap_or(0)
    }

    pub(super) fn has_caret(&self) -> bool {
        self.help.is_none()
            && self.chart.is_none()
            && self.detection.is_none()
            && self
                .code_page
                .as_ref()
                .map_or(self.kind == PickerKind::Catalog, |input| {
                    input.error.is_none()
                })
    }

    fn refilter(&mut self, encoding: &TextEncoding) {
        let query = self.filter.text().to_ascii_lowercase();
        let exact = encoding::resolve(&query);
        self.choices = self
            .all_choices
            .iter()
            .copied()
            .filter(|&index| {
                let id = encoding.native_id(index);
                if self.filter_favorites && !id.is_some_and(|id| encoding.favorites.contains(&id)) {
                    return false;
                }
                if self.filter_recent && !id.is_some_and(|id| encoding.recent.contains(&id)) {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                if let Some(exact) = exact {
                    return id == Some(exact);
                }
                if let Some(id) = id {
                    let profile = id.profile();
                    id.as_str().contains(&query)
                        || profile.name.to_ascii_lowercase().contains(&query)
                        || profile
                            .aliases
                            .iter()
                            .any(|alias| alias.to_ascii_lowercase().contains(&query))
                        || family_name(profile.family)
                            .to_ascii_lowercase()
                            .contains(&query)
                } else {
                    encoding.name(index).to_ascii_lowercase().contains(&query)
                }
            })
            .collect();
        if self.filter_recent {
            self.choices.sort_by_key(|&index| {
                encoding
                    .native_id(index)
                    .and_then(|id| encoding.recent.iter().position(|entry| *entry == id))
                    .unwrap_or(usize::MAX)
            });
        }
        if !self.choices.contains(&self.selected.index)
            && let Some(&index) = self.choices.first()
        {
            self.selected.index = index;
        }
        self.first = 0;
        // A click can arrive before the first repaint of the filtered rows.
        self.clear_pointer();
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.has_caret().then(|| {
            self.code_page
                .as_ref()
                .map_or_else(|| self.filter.limit(), |input| input.field.limit())
        })
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>, encoding: &TextEncoding) {
        if !self.has_caret() {
            return;
        }
        if let Some(input) = &mut self.code_page {
            input.error = input.field.paste(data).err();
        } else if self.kind == PickerKind::Catalog && self.filter.paste(data).is_ok() {
            self.refilter(encoding);
        }
    }

    pub(super) fn help(&mut self) -> Option<&mut Help> {
        self.help.as_mut()
    }

    pub(super) fn clear_pointer(&mut self) {
        self.pointer = ListPointer::default();
        if let Some(chart) = &mut self.chart {
            chart.close = Rect::default();
        }
        if let Some(review) = &mut self.detection {
            review.close = Rect::default();
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum PickerFunction {
    Help,
    Native,
    Favorite,
    Favorites,
    Recent,
    CodePage,
    Alignment,
    Detect,
    Next,
    Table,
}

const CHART_KEYS: &[Binding<PickerFunction>] = &[Binding::help_key(PickerFunction::Help)];

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_text_encoding(&mut self, extended: bool) {
        let kind = if self
            .text
            .encoding
            .native_id(self.text.encoding.selection.index)
            .is_some()
        {
            PickerKind::Catalog
        } else if extended {
            PickerKind::Extended
        } else {
            PickerKind::Text
        };
        self.open_encoding_picker(kind);
    }

    pub(super) fn open_binary_table(&mut self) {
        let kind = if self.editor.is_editing() {
            PickerKind::BinaryEdit
        } else {
            PickerKind::BinaryView
        };
        self.open_encoding_picker(kind);
    }

    fn open_encoding_picker(&mut self, kind: PickerKind) {
        if let Err(error) = &self.text.encoding.tables {
            self.notice(Arc::clone(error));
        }
        let table_choices =
            || std::iter::once(AS_IS).chain(BUILT_IN.len()..self.text.encoding.native_start());
        let mut choices: Vec<_> = match kind {
            PickerKind::Catalog => (0..self.text.encoding.count()).collect(),
            PickerKind::Extended => EXTENDED_PROFILES.to_vec(),
            PickerKind::Text | PickerKind::BinaryView => {
                table_choices().chain([LEGACY_UNICODE, UTF8]).collect()
            }
            PickerKind::BinaryEdit => table_choices().collect(),
        };
        if kind == PickerKind::Catalog {
            choices[self.text.encoding.native_start()..].sort_by_key(|&index| {
                let id = self
                    .text
                    .encoding
                    .native_id(index)
                    .expect("native catalog index");
                (family_order(id.profile().family), id.profile().name)
            });
        }
        let mut selected = self.text.encoding.selection();
        let initial = choices
            .iter()
            .position(|&index| index == selected.index)
            .unwrap_or(0);
        selected.index = choices[initial];
        let preview_offset = self.editor.cursor().get();
        let mut preview = Vec::new();
        if !kind.binary() {
            self.prepare_text_options();
            preview.resize(48, 0);
            let count = self
                .editor
                .document_mut()
                .read_at(FileOffset::new(preview_offset), &mut preview)
                .unwrap_or(0);
            preview.truncate(count);
        }
        self.dialog = Some(Dialog::TextEncoding(EncodingPicker {
            selected,
            all_choices: choices.clone(),
            choices,
            filter: TextField::command_filter(),
            preview,
            preview_offset,
            filter_favorites: false,
            filter_recent: false,
            initial,
            first: 0,
            kind,
            pointer: ListPointer::default(),
            help: None,
            chart: None,
            code_page: None,
            detection: None,
        }));
    }

    pub(super) fn text_encoding_key(&mut self, mut picker: EncodingPicker, key: KeyEvent) {
        picker.pointer.reset();
        let Some(key) = Help::route_key(&mut picker.help, key) else {
            self.dialog = Some(Dialog::TextEncoding(picker));
            return;
        };
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        if picker.detection.is_some() {
            if cancel || key.code == KeyCode::Enter && key.modifiers.is_empty() {
                picker.detection = None;
            }
            self.dialog = Some(Dialog::TextEncoding(picker));
            return;
        }
        if let Some(input) = &mut picker.code_page {
            if let Some(error) = input.error {
                if error == NO_CODE_PAGE_HISTORY || cancel || key.code == KeyCode::Enter {
                    input.error = None;
                }
            } else if (key.code, key.modifiers) == (KeyCode::PageDown, KeyModifiers::NONE) {
                input.error = Some(NO_CODE_PAGE_HISTORY);
            } else if cancel {
                picker.code_page = None;
            } else if modal_keys::action(modal_keys::HELP_KEYS, key).is_some() {
                picker.help = Some(Help::new(HelpTopic::CodePage));
            } else if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
                match input
                    .field
                    .text()
                    .parse::<u16>()
                    .ok()
                    .filter(|&number| self.text.encoding.code_pages.conversion(number).is_some())
                {
                    Some(number) => {
                        picker.selected.page = number;
                        picker.code_page = None;
                    }
                    None => input.error = Some("Invalid codepage"),
                }
            } else if let Err(error) = input.field.edit(key) {
                input.error = Some(error);
            }
            self.dialog = Some(Dialog::TextEncoding(picker));
            return;
        }
        if let Some(chart) = &mut picker.chart {
            if cancel || key.modifiers.is_empty() && key.code == KeyCode::Enter {
                picker.chart = None;
            } else if modal_keys::action(CHART_KEYS, key).is_some() {
                picker.help = Some(Help::new(HelpTopic::TextChart));
            } else if key.modifiers.is_empty() {
                let detected = self.text.detected_encoding();
                let encoding = &mut self.text.encoding;
                let is_byte_table = |&index: &usize| {
                    encoding
                        .decoder_for(
                            EncodingSelection {
                                index,
                                ..picker.selected
                            },
                            detected,
                        )
                        .is_byte_table()
                };
                let row = chart.selected;
                match key.code {
                    KeyCode::PageUp => {
                        if let Some(index) = picker.choices[..row].iter().rposition(is_byte_table) {
                            chart.selected = index;
                        }
                    }
                    KeyCode::PageDown => {
                        if let Some(index) =
                            picker.choices[row + 1..].iter().position(is_byte_table)
                        {
                            chart.selected = row + 1 + index;
                        }
                    }
                    _ => encoding.chart_color = adjust_chart_color(encoding.chart_color, key.code),
                }
            }
            self.dialog = Some(Dialog::TextEncoding(picker));
            return;
        }
        if cancel {
            return;
        }
        if picker.kind == PickerKind::Catalog
            && matches!(
                key.code,
                KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Delete
            )
            && (key.modifiers.is_empty()
                || key.modifiers == KeyModifiers::SHIFT
                || is_control_char(key, 'u'))
        {
            let _ = picker.filter.edit(key);
            picker.refilter(&self.text.encoding);
            self.dialog = Some(Dialog::TextEncoding(picker));
            return;
        }
        if key.modifiers.is_empty() || modal_keys::action(modal_keys::HELP_KEYS, key).is_some() {
            let row = picker.selected_row();
            let last = picker.choices.len().saturating_sub(1);
            let mut highlighted = row;
            let functions = self.text_encoding_functions(&picker);
            match modal_keys::action(&functions, key) {
                Some(Ok(PickerFunction::Help)) => {
                    let topic = if picker.kind.extended() {
                        HelpTopic::TextEncoding {
                            catalog: picker.kind == PickerKind::Catalog,
                        }
                    } else {
                        HelpTopic::TextTable {
                            compact: self.profile_layout.wide,
                            text_mode: picker.kind == PickerKind::Text,
                        }
                    };
                    picker.help = Some(
                        Help::new(topic)
                            .with_function_rows(functions.iter().filter_map(Binding::help)),
                    );
                }
                Some(Ok(PickerFunction::Native)) => {
                    self.open_encoding_picker(PickerKind::Catalog);
                    return;
                }
                Some(Ok(PickerFunction::Favorite)) => {
                    if let Some(id) = self.text.encoding.native_id(picker.selected.index) {
                        let favorites = &mut self.text.encoding.favorites;
                        if let Some(at) = favorites.iter().position(|entry| *entry == id) {
                            favorites.remove(at);
                        } else {
                            favorites.push(id);
                        }
                        picker.refilter(&self.text.encoding);
                    }
                }
                Some(Ok(PickerFunction::Favorites)) => {
                    picker.filter_favorites = !picker.filter_favorites;
                    picker.filter_recent = false;
                    picker.refilter(&self.text.encoding);
                }
                Some(Ok(PickerFunction::Recent)) => {
                    picker.filter_recent = !picker.filter_recent;
                    picker.filter_favorites = false;
                    picker.refilter(&self.text.encoding);
                }
                Some(Ok(PickerFunction::CodePage)) => {
                    picker.code_page = Some(CodePageInput::new(picker.selected.page));
                }
                Some(Ok(PickerFunction::Alignment)) => picker.selected.odd = !picker.selected.odd,
                Some(Ok(PickerFunction::Detect)) => match self.detect_text_encoding() {
                    Ok(review) => picker.detection = Some(review),
                    Err(error) => self.notice(format!("Cannot detect Text encoding: {error}")),
                },
                Some(Ok(PickerFunction::Next)) => {
                    let Some(&next) = picker.choices.get((picker.initial + 1) % (last + 1)) else {
                        self.dialog = Some(Dialog::TextEncoding(picker));
                        return;
                    };
                    picker.selected.index = next;
                    self.apply_text_encoding(&picker);
                    return;
                }
                Some(Ok(PickerFunction::Table)) => {
                    picker.chart = Some(ByteChart {
                        close: Rect::default(),
                        selected: row,
                    });
                }
                Some(Err(reason)) => self.notice(reason),
                None => match key.code {
                    KeyCode::Up => highlighted = row.saturating_sub(1),
                    KeyCode::Down => highlighted = (row + 1).min(last),
                    KeyCode::PageUp | KeyCode::Home => highlighted = 0,
                    KeyCode::PageDown | KeyCode::End => highlighted = last,
                    KeyCode::Enter if !picker.choices.is_empty() => {
                        self.apply_text_encoding(&picker);
                        return;
                    }
                    _ => {}
                },
            }
            if let Some(&index) = picker.choices.get(highlighted) {
                picker.selected.index = index;
            }
        }
        self.dialog = Some(Dialog::TextEncoding(picker));
    }

    fn detect_text_encoding(&mut self) -> Result<DetectionReview, hiewbie_core::Error> {
        let block = self
            .editor
            .block_selection()
            .filter(|block| !block.is_marking);
        let scope = block.map_or(
            FileRange {
                offset: FileOffset::new(0),
                len: self.editor.document().len(),
            },
            |block| block.range,
        );
        Ok(DetectionReview {
            report: encoding::detect_range(
                self.editor.document_mut(),
                scope,
                encoding::MAX_DETECTION_BYTES,
            )?,
            selection: self.text.encoding.selection(),
            marked: block.is_some(),
            close: Rect::default(),
        })
    }

    fn apply_text_encoding(&mut self, picker: &EncodingPicker) {
        let selected = picker.selected;
        if self.text.encoding.selection() != selected {
            self.editor.cancel_strings();
        }
        self.text.encoding.select(selected);
        if selected.index == LEGACY_UNICODE && picker.kind != PickerKind::BinaryEdit {
            let offset = self.editor.cursor().get();
            let aligned = (offset & !1) | u64::from(selected.odd);
            if aligned != offset && aligned < self.editor.document().len() {
                self.dispatch(Command::Goto(FileOffset::new(aligned)));
            }
        }
    }

    pub(super) fn text_encoding_mouse(
        &mut self,
        event: MouseEvent,
        now: std::time::Instant,
    ) -> Option<UiAction> {
        let Some(Dialog::TextEncoding(picker)) = &mut self.dialog else {
            return None;
        };
        if picker.code_page.is_some() {
            return None;
        }
        let code = if let Some(close) = picker
            .detection
            .as_ref()
            .map(|review| review.close)
            .or_else(|| picker.chart.as_ref().map(|chart| chart.close))
        {
            (event.modifiers.is_empty()
                && event.kind == MouseEventKind::Down(MouseButton::Left)
                && close.contains(Position::new(event.column, event.row)))
            .then_some(KeyCode::Esc)?
        } else {
            match picker.pointer.gesture(event, now)? {
                ListGesture::Select(row) => {
                    picker.selected.index = *picker.choices.get(row)?;
                    return Some(UiAction::Continue);
                }
                ListGesture::Activate(row) => {
                    picker.selected.index = *picker.choices.get(row)?;
                    KeyCode::Enter
                }
                ListGesture::Scroll(true) => KeyCode::Down,
                ListGesture::Scroll(false) => KeyCode::Up,
                ListGesture::Close => KeyCode::Esc,
            }
        };
        Some(self.key(KeyEvent::new(code, KeyModifiers::NONE)))
    }

    fn picker_decoder(&self, picker: &EncodingPicker) -> TextDecoder<'_> {
        self.text
            .encoding
            .decoder_for(picker.selected, self.text.detected_encoding())
    }

    fn text_encoding_functions(&self, picker: &EncodingPicker) -> Vec<Binding<PickerFunction>> {
        use PickerFunction::*;

        let decoder = self.picker_decoder(picker);
        let has_row = !picker.choices.is_empty();
        let legacy = has_row && picker.selected.index == LEGACY_UNICODE;
        let utf16 = has_row && matches!(decoder, TextDecoder::Utf16(_));
        let alignment = if picker.selected.odd { "Even" } else { "Odd" };
        let mut bindings = vec![
            Binding::help_key(Help),
            Binding::new(
                4,
                if picker.kind.extended() && !legacy {
                    ""
                } else {
                    "CodePg"
                },
                CodePage,
            )
            .documented("Edit the Unicode output code page")
            // HIEW 8.63 keeps CodePg unavailable on a translation table
            // (FK-45); `text.xlt_code_page` still sets its console page.
            .disabled_if(!legacy, "Code page is available for Unicode OEM"),
            Binding::new(
                6,
                if picker.kind.extended() && !utf16 {
                    ""
                } else {
                    alignment
                },
                Alignment,
            )
            .documented("Set Unicode byte alignment")
            .disabled_if(!utf16, "Alignment is available for UTF-16"),
            Binding::new(8, "Next", Next)
                .disabled_if(picker.choices.is_empty(), "No matching encoding")
                .documented(if picker.kind.extended() {
                    "Apply the encoding after the current one"
                } else {
                    "Apply the table after the current one"
                }),
            Binding::new(
                9,
                if picker.kind.extended() && !decoder.is_byte_table() {
                    ""
                } else {
                    "Table"
                },
                Table,
            )
            .documented("Inspect a single-byte table")
            .disabled_if(
                !decoder.is_byte_table() || picker.choices.is_empty(),
                "The byte chart requires a single-byte table",
            ),
        ];
        if matches!(picker.kind, PickerKind::Text | PickerKind::Extended) {
            bindings.push(
                Binding::new(2, "Native", Native).documented("Browse the native encoding catalog"),
            );
        }
        if !picker.kind.binary() {
            bindings.push(
                Binding::new(7, "Detect", Detect)
                    .documented("Detect encoding in block or file prefix"),
            );
        }
        if picker.kind == PickerKind::Catalog {
            bindings.push(
                Binding::new(2, "Star", Favorite)
                    .documented("Toggle the selected favorite")
                    .disabled_if(
                        !has_row
                            || self
                                .text
                                .encoding
                                .native_id(picker.selected.index)
                                .is_none(),
                        "Select a native encoding to star",
                    ),
            );
            bindings.push(
                Binding::new(3, "Stars", Favorites).documented("Show favorites from this session"),
            );
            bindings
                .push(Binding::new(5, "Recent", Recent).documented("Show recent native encodings"));
        }
        bindings
    }

    pub(super) fn render_text_encoding_bar(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        picker: &EncodingPicker,
    ) {
        if picker.help.is_some() || picker.detection.is_some() {
            modal_keys::render::<()>(frame, area, &[], Bar::Wide);
        } else if let Some(input) = &picker.code_page {
            let bindings = if input.error.is_none() {
                modal_keys::HELP_KEYS
            } else {
                &[]
            };
            modal_keys::render(frame, area, bindings, Bar::Wide);
        } else if picker.chart.is_some() {
            modal_keys::render(frame, area, CHART_KEYS, Bar::Wide);
        } else {
            modal_keys::render(
                frame,
                area,
                &self.text_encoding_functions(picker),
                Bar::Wide,
            );
        }
    }

    pub(super) fn render_text_encoding(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let Some(Dialog::TextEncoding(picker)) = &mut self.dialog else {
            return;
        };
        let encoding = &self.text.encoding;
        if let Some(review) = &mut picker.detection {
            if review.report.revision.matches(self.editor.document())
                && review.selection == encoding.selection()
            {
                render_detection_review(frame, area, review);
                return;
            }
            picker.detection = None;
        }
        if let Some(chart) = &mut picker.chart {
            let selection = EncodingSelection {
                index: picker.choices[chart.selected],
                ..picker.selected
            };
            chart.close = render_byte_chart(
                frame,
                area,
                encoding.name(selection.index.max(AS_IS)),
                encoding.decoder_for(selection, self.text.detected_encoding()),
                encoding.chart_color,
            );
            return;
        }
        if picker.kind == PickerKind::Catalog {
            render_native_picker(frame, area, picker, encoding, self.text.detected_encoding());
            return;
        }
        let title = match picker.kind {
            PickerKind::Extended => " Encoding ",
            PickerKind::BinaryEdit => "",
            _ => " Select table ",
        };
        let surface = text_table_surface(
            frame,
            area,
            picker.choices.len() as u16 + 4,
            Line::from(title).centered(),
        );
        let mut content = surface.content.inner(Margin::new(1, 0));
        if !picker.kind.extended() {
            // The reference reserves eight console rows outside the scrolling
            // list, even when the fixed frame has room for another row.
            let height = content.height.min(area.height.saturating_sub(8).max(3));
            content.y += (content.height - height) / 2;
            content.height = height;
        }
        let visible = usize::from(content.height).max(1);
        let selected = picker.selected_row();
        let first = selected.saturating_sub(visible - 1);
        picker.first = picker
            .first
            .clamp(first, selected)
            .min(picker.choices.len().saturating_sub(visible));
        picker
            .pointer
            .frame(content, picker.first, picker.choices.len(), surface.close);
        for (row, &index) in picker
            .choices
            .iter()
            .skip(picker.first)
            .take(usize::from(content.height))
            .enumerate()
        {
            let style = if index == picker.selected.index {
                FOCUSED_ROW
            } else {
                HEADER.fg(Color::Blue)
            };
            let label = if index == LEGACY_UNICODE {
                format!(
                    "Unicode {}/{}",
                    picker.selected.page_label(),
                    picker.selected.alignment_label()
                )
            } else if encoding.is_xlt(index)
                && let Some(target) = picker.selected.xlt_target
            {
                format!("{} / {}", encoding.name(index), target.as_str())
            } else {
                encoding.name(index).to_owned()
            };
            frame.render_widget(
                Paragraph::new(label).style(style),
                Rect::new(content.x, content.y + row as u16, content.width, 1),
            );
        }
        if let Some(input) = &picker.code_page {
            input.render(frame, area, picker.has_caret());
        }
    }
}

fn render_byte_chart(
    frame: &mut Frame<'_>,
    area: Rect,
    name: &str,
    decoder: TextDecoder<'_>,
    color: u8,
) -> Rect {
    let preview = super::render::dos_style(color);
    let surface = byte_chart_surface(
        frame,
        area,
        Line::from(name).centered(),
        Line::from(Span::styled(format!("Color: {color:02X}"), preview)).centered(),
    );
    let content = surface.content;
    if content.is_empty() {
        return surface.close;
    }

    frame.render_widget(
        Paragraph::new("    00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F ").style(PANEL),
        row(content, 0),
    );
    for high in 0..content.height.saturating_sub(1).min(16) {
        let base = (high * 16) as u8;
        let mut text = format!(" {base:02X}  ");
        for low in 0..16 {
            text.push(decoder.glyph(base + low));
            text.push_str("  ");
        }
        text.pop();
        frame.render_widget(Paragraph::new(text).style(PANEL), row(content, high + 1));
    }
    surface.close
}

fn adjust_chart_color(color: u8, key: KeyCode) -> u8 {
    match key {
        KeyCode::Left => (color & 0xf0) | (color.wrapping_sub(1) & 0xf),
        KeyCode::Right => (color & 0xf0) | (color.wrapping_add(1) & 0xf),
        KeyCode::Up => color.wrapping_sub(0x10),
        KeyCode::Down => color.wrapping_add(0x10),
        _ => color,
    }
}

fn family_name(family: encoding::EncodingFamily) -> &'static str {
    family.label()
}

fn family_order(family: encoding::EncodingFamily) -> encoding::EncodingFamily {
    family
}

fn render_detection_review(frame: &mut Frame<'_>, area: Rect, review: &mut DetectionReview) {
    let surface = dialog_surface_layout(frame, area, 72, 10, " Detect encoding ", PANEL);
    review.close = surface.close;
    let report = &review.report;
    let detected = report
        .result
        .encoding
        .map_or("No encoding proposed", |id| id.profile().name);
    let scope = if review.marked { "Selection" } else { "File" };
    let extent = if report.complete {
        "complete"
    } else {
        "prefix"
    };
    let lines = vec![
        Line::from(detected),
        Line::from(report.result.explanation()),
        Line::from(format!(
            "{scope} 0x{:X} + 0x{:X} · {} bytes sampled ({extent})",
            report.scope.offset.get(),
            report.scope.len,
            report.sample.len
        )),
        Line::from("Enter or Esc returns to the encoding picker"),
    ];
    frame.render_widget(
        Paragraph::new(lines).style(PANEL).wrap(Wrap { trim: true }),
        surface.content,
    );
}

fn render_native_picker(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: &mut EncodingPicker,
    encoding: &TextEncoding,
    detected: DetectedEncoding,
) {
    let surface = dialog_surface_layout(frame, area, 76, 22, " Native encodings ", PANEL);
    let content = surface.content;
    if content.is_empty() {
        picker.pointer.frame(Rect::default(), 0, 0, surface.close);
        return;
    }
    let filter = row(content, 0);
    let label_width = 8.min(filter.width);
    frame.render_widget(Paragraph::new("Search: ").style(PANEL), filter);
    picker.filter.render(
        frame,
        Rect::new(
            filter.x + label_width,
            filter.y,
            filter.width - label_width,
            filter.height,
        ),
        picker.has_caret(),
        false,
    );
    if content.height < 2 {
        picker.pointer.frame(Rect::default(), 0, 0, surface.close);
        return;
    }
    // Always leave one selectable row. A short frame cannot fit all four
    // lines of the preview without overwriting the filter or the selection.
    let header = if content.height >= 3 {
        let mode = if picker.filter_favorites {
            "favorites"
        } else if picker.filter_recent {
            "recent"
        } else {
            "catalog"
        };
        frame.render_widget(
            Paragraph::new(format!(
                "{} matches · {mode} · aliases / numeric code pages",
                picker.choices.len()
            ))
            .style(PANEL),
            row(content, 1),
        );
        2
    } else {
        1
    };
    let show_preview = content.height >= header + 5;
    let height = content.height - header - if show_preview { 4 } else { 0 };
    let list = Rect::new(content.x, content.y + header, content.width, height);
    let visible = usize::from(height).max(1);
    let selected = picker.selected_row();
    picker.first = picker
        .first
        .clamp(selected.saturating_sub(visible - 1), selected)
        .min(picker.choices.len().saturating_sub(visible));
    picker
        .pointer
        .frame(list, picker.first, picker.choices.len(), surface.close);
    if picker.choices.is_empty() {
        frame.render_widget(
            Paragraph::new("No matching encodings; Ctrl+U clears the filter").style(PANEL),
            row(list, 0),
        );
        return;
    }
    for (row_index, &index) in picker
        .choices
        .iter()
        .skip(picker.first)
        .take(usize::from(height))
        .enumerate()
    {
        let id = encoding.native_id(index);
        let label = match id {
            Some(id) => format!(
                "{} {:<16} {}",
                if encoding.favorites.contains(&id) {
                    '*'
                } else {
                    ' '
                },
                family_name(id.profile().family),
                id.profile().name
            ),
            None if encoding.is_xlt(index) => {
                format!("  User XLT         {}", encoding.name(index))
            }
            None => format!("  Quick choice     {}", encoding.name(index)),
        };
        let style = if index == picker.selected.index {
            FOCUSED_ROW
        } else {
            PANEL
        };
        frame.render_widget(
            Paragraph::new(label).style(style),
            row(list, row_index as u16),
        );
    }
    if !show_preview {
        return;
    }
    let decoder = encoding.decoder_for(picker.selected, detected);
    let id = if let TextDecoder::Native(id) = decoder {
        Some(id)
    } else {
        None
    };
    let footer = row(content, content.height.saturating_sub(4));
    let capabilities = id.map_or_else(
        || "Legacy view profile · Enter applies · Esc cancels".to_owned(),
        |id| {
            let caps = id.profile().capabilities;
            format!(
                "{} · decode {} encode {} search {} edit {} export {}",
                id.as_str(),
                yes(caps.decode),
                yes(caps.encode),
                yes(caps.search),
                yes(caps.edit),
                yes(caps.export)
            )
        },
    );
    frame.render_widget(Paragraph::new(capabilities).style(PANEL), footer);
    let hex = picker
        .preview
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ");
    frame.render_widget(
        Paragraph::new(format!("@{:X}: {hex}", picker.preview_offset)).style(PANEL),
        row(content, content.height.saturating_sub(3)),
    );
    let (preview, warning) = if let Some(id) = id {
        match encoding::decode(id, &picker.preview, picker.preview_offset) {
            Ok(units) => {
                let warning = units.iter().any(|unit| {
                    !matches!(
                        unit.status,
                        DecodeStatus::Valid | DecodeStatus::Bom | DecodeStatus::Control
                    )
                });
                let text = units.into_iter().fold(String::new(), |mut text, unit| {
                    text.push_str(&unit.text);
                    text
                });
                (super::escaped_text(&text), warning)
            }
            Err(error) => (super::escaped_text(&error.to_string()), true),
        }
    } else {
        (
            super::escaped_text(
                &picker
                    .preview
                    .iter()
                    .copied()
                    .map(|byte| decoder.glyph(byte))
                    .collect::<String>(),
            ),
            false,
        )
    };
    frame.render_widget(
        Paragraph::new(format!("Preview: {preview}")).style(PANEL),
        row(content, content.height.saturating_sub(2)),
    );
    let rationale = if warning {
        "Malformed, conflicting BOM, or truncated preview; source bytes are unchanged"
    } else if picker.selected.index == 0 {
        match detected {
            DetectedEncoding::Utf32(_) => "Auto: UTF-32 BOM at file start",
            DetectedEncoding::Utf16(_) => "Auto: UTF-16 BOM at file start",
            DetectedEncoding::Utf8 => "Auto: valid UTF-8 sample; ASCII-only text is ambiguous",
            DetectedEncoding::Utf16Heuristic(_) => {
                "Auto: likely UTF-16 from byte-position structure; heuristic, no BOM"
            }
            DetectedEncoding::Utf32Heuristic(_) => {
                "Auto: likely UTF-32 from byte-position structure; heuristic, no BOM"
            }
            DetectedEncoding::Native(_) => {
                "Auto: statistical legacy suggestion passed native code-page checks"
            }
            DetectedEncoding::Cp437 => {
                "Auto: unknown legacy encoding; CP437 fallback, manual override available"
            }
        }
    } else {
        "Manual view selection · source bytes and undo history stay unchanged"
    };
    frame.render_widget(
        Paragraph::new(rationale).style(PANEL),
        row(content, content.height.saturating_sub(1)),
    );
}

fn yes(enabled: bool) -> &'static str {
    if enabled { "+" } else { "-" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_raw_hex_table_takes_the_characters_it_shows() {
        for byte in 0x20..0x7f {
            let shown = char::from(byte);
            assert_eq!(HexTable::Raw.encode_byte(shown), Some(byte));
        }
        for byte in 0x80..=0xfe {
            assert_eq!(HexTable::Raw.encode_byte(cp437(byte)), Some(byte));
        }
        assert_eq!(HexTable::Raw.encode_byte('Ж'), None);
        assert_eq!(HexTable::Utf8.encode_byte('é'), None);
    }

    #[test]
    fn h25_central_european_aliases_and_explicit_pages_render_the_same_rows() {
        let aliases = CodePageAliases::system(1250, 852);
        for (number, expected) in [
            (OEM_PAGE, "ROW|Č|ř|Ž|é|?|?|?|Z"),
            (852, "ROW|Č|ř|Ž|é|?|?|?|Z"),
            (ANSI_PAGE, "ROW|╚|°|Ä|Ú|Ç|?|?|Z"),
            (1250, "ROW|╚|°|Ä|Ú|Ç|?|?|Z"),
        ] {
            let page = aliases.conversion(number).unwrap();
            let mut row = String::new();
            for character in "ROW|Č|ř|Ž|é|€|Ж|引|Z".chars() {
                for &byte in page.encode(character, &mut [0; 4]) {
                    row.push(page.glyph(byte));
                }
            }
            assert_eq!(row, expected, "CodePg {number}");
        }
    }

    #[test]
    fn unicode_code_page_aliases_separate_conversion_and_system_oem_glyphs() {
        for (aliases, number, character, byte, glyph) in [
            (CodePageAliases::system(1251, 866), OEM_PAGE, 'Ж', 0x86, 'Ж'),
            (
                CodePageAliases::system(1251, 866),
                ANSI_PAGE,
                '€',
                0x88,
                'И',
            ),
            (CodePageAliases::system(1251, 866), 1252, '€', 0x80, 'А'),
            (CodePageAliases::PORTABLE, ANSI_PAGE, '€', 0x80, 'Ç'),
            (
                CodePageAliases::system(u32::MAX, 9999),
                OEM_PAGE,
                'é',
                0x82,
                'é',
            ),
        ] {
            let page = aliases.conversion(number).unwrap();
            assert_eq!(page.encode(character, &mut [0; 4]), &[byte]);
            assert_eq!(page.glyph(byte), glyph);
            assert_eq!(page.glyph(1), '☺');
        }
        assert!(CodePageAliases::PORTABLE.conversion(9999).is_none());
        for (page, label) in [(ANSI_PAGE, "ANSI"), (OEM_PAGE, "OEM"), (1252, "1252")] {
            assert_eq!(
                EncodingSelection {
                    page,
                    ..EncodingSelection::default()
                }
                .page_label(),
                label
            );
        }
    }
}
