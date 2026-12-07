use super::field::TextField;
use super::modal_keys::{self, Bar, Binding};
use std::sync::Arc;

use hiewbie_core::codepage::{LegacyCodePage, cp437, cp866, encode_cp437, pc_glyph};
use hiewbie_core::formats::Endian;
use hiewbie_core::strings::StringEncoding;
use hiewbie_core::translation::TranslationTable;
use hiewbie_core::{ByteSource, Command, EncodedCharacter, FileOffset};
use ratatui::Frame;
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Margin, Position, Rect};
use ratatui::style::Color;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::help::{Help, HelpTopic};
use super::mouse::{ListGesture, ListPointer};
use super::render::{
    ACTIVE_SEARCH_FIELD, ERROR_PANEL, FOCUSED_ROW, HEADER, PANEL, byte_chart_surface,
    lower_center_dialog_with_dimmed_shadow, row, text_table_surface,
};
use super::{Dialog, Ui, UiAction, is_control_char};
use crate::hiew_xlt::TextTables;

const DEFAULT_CHART_COLOR: u8 = 0x70;
const NO_CODE_PAGE_HISTORY: &str = "No history exists";
const AS_IS: usize = 1;
const UTF8: usize = 3;
const LEGACY_UNICODE: usize = 4;
const EXTENDED_PROFILES: [usize; 4] = [0, 2, 5, 6];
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
}

impl Default for EncodingSelection {
    fn default() -> Self {
        Self {
            index: 0,
            odd: false,
            page: OEM_PAGE,
        }
    }
}

impl EncodingSelection {
    fn page_label(self) -> String {
        if self.page == OEM_PAGE {
            "OEM".into()
        } else {
            self.page.to_string()
        }
    }

    fn alignment_label(self) -> &'static str {
        if self.odd { "Odd" } else { "Even" }
    }
}

fn code_page(number: u16) -> Option<LegacyCodePage> {
    LegacyCodePage::from_number(match number {
        0 => 1252,
        OEM_PAGE => 437,
        _ => number,
    })
}

#[derive(Clone, Copy, Default)]
pub(super) enum DetectedEncoding {
    #[default]
    Cp437,
    Utf8,
    Utf16(Endian),
}

pub(super) struct TextEncoding {
    tables: TextTables,
    selection: EncodingSelection,
    chart_color: u8,
}

impl Default for TextEncoding {
    fn default() -> Self {
        Self {
            tables: Ok(Arc::default()),
            selection: EncodingSelection::default(),
            chart_color: DEFAULT_CHART_COLOR,
        }
    }
}

impl TextEncoding {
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
        };
    }

    pub(super) fn set_tables(&mut self, tables: TextTables) {
        self.tables = tables;
        self.selection = EncodingSelection::default();
    }

    pub(super) fn loaded_tables(&self) -> TextTables {
        self.tables.clone()
    }

    pub(super) fn copy_tables_from(&mut self, other: &Self) {
        self.set_tables(other.tables.clone());
        self.chart_color = other.chart_color;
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
        }
    }

    pub(super) fn restore_annotation_profile(
        &mut self,
        profile: hiewbie::file::annotations::TextProfile,
    ) {
        self.select(EncodingSelection {
            index: usize::from(profile.mode),
            page: profile.code_page,
            odd: profile.odd,
        });
    }

    pub(super) fn uses_legacy_unicode(&self) -> bool {
        self.selection.index == LEGACY_UNICODE
    }

    pub(super) fn select(&mut self, selection: EncodingSelection) {
        self.selection = EncodingSelection {
            index: selection.index.min(self.count() - 1),
            ..selection
        };
    }

    fn tables(&self) -> &[TranslationTable] {
        self.tables.as_deref().unwrap_or_default()
    }

    fn count(&self) -> usize {
        BUILT_IN.len() + self.tables().len()
    }

    fn name(&self, index: usize) -> &str {
        BUILT_IN
            .get(index)
            .copied()
            .unwrap_or_else(|| self.tables()[index - BUILT_IN.len()].name())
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
        match selection.index {
            0 => match detected {
                DetectedEncoding::Cp437 => TextDecoder::Cp437,
                DetectedEncoding::Utf8 => TextDecoder::Utf8,
                DetectedEncoding::Utf16(endian) => utf16(endian, None),
            },
            AS_IS => TextDecoder::Cp437,
            2 => TextDecoder::Cp866,
            UTF8 => TextDecoder::Utf8,
            LEGACY_UNICODE => utf16(Endian::Little, code_page(selection.page)),
            5 => utf16(Endian::Little, None),
            6 => utf16(Endian::Big, None),
            index => TextDecoder::Table(&self.tables()[index - BUILT_IN.len()]),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum TextDecoder<'a> {
    Cp437,
    Cp866,
    Utf8,
    Utf16(Utf16Decoder),
    Table(&'a TranslationTable),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TextByteEncoding {
    Cp437,
    Cp866,
    Utf8,
    Utf16(Endian),
}

impl TextByteEncoding {
    pub(super) fn encode(self, character: char) -> Option<EncodedCharacter> {
        let byte = match self {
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
        }
    }

    pub(super) fn decode(self, bytes: &[u8]) -> Option<String> {
        match self {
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
        }
    }

    pub(super) fn byte_encoding(self) -> Option<TextByteEncoding> {
        Some(match self {
            Self::Cp437 => TextByteEncoding::Cp437,
            Self::Cp866 => TextByteEncoding::Cp866,
            Self::Utf8 => TextByteEncoding::Utf8,
            Self::Utf16(utf16) => TextByteEncoding::Utf16(utf16.endian),
            Self::Table(_) => return None,
        })
    }

    pub(super) fn encode(self, character: char) -> Option<EncodedCharacter> {
        if let Self::Table(table) = self {
            return EncodedCharacter::new(&[table.encode(character)?]);
        }
        self.byte_encoding()?.encode(character)
    }

    pub(super) fn is_unicode(self) -> bool {
        matches!(self, Self::Utf8 | Self::Utf16(_))
    }

    pub(super) fn glyph(self, byte: u8) -> char {
        match self {
            Self::Table(table) => table.glyph(byte),
            Self::Cp866 if byte >= 0x80 => cp866(byte),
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

pub(super) struct EncodingPicker {
    selected: EncodingSelection,
    choices: Vec<usize>,
    initial: usize,
    first: usize,
    extended: bool,
    pointer: ListPointer,
    help: Option<Help>,
    chart: Option<ByteChart>,
    code_page: Option<CodePageInput>,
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
            && self
                .code_page
                .as_ref()
                .is_some_and(|input| input.error.is_none())
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.code_page
            .as_ref()
            .filter(|_| self.has_caret())
            .map(|input| input.field.limit())
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.has_caret()
            && let Some(input) = &mut self.code_page
        {
            input.error = input.field.paste(data).err();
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
    }
}

#[derive(Clone, Copy)]
pub(super) enum PickerFunction {
    Help,
    CodePage,
    Alignment,
    Next,
    Table,
}

const CHART_KEYS: &[Binding<PickerFunction>] = &[Binding::new(1, "Help", PickerFunction::Help)];

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_text_encoding(&mut self, extended: bool) {
        if let Err(error) = &self.text.encoding.tables {
            self.notice(Arc::clone(error));
        }
        let choices: Vec<_> = if extended {
            EXTENDED_PROFILES.to_vec()
        } else {
            std::iter::once(AS_IS)
                .chain(BUILT_IN.len()..self.text.encoding.count())
                .chain([LEGACY_UNICODE, UTF8])
                .collect()
        };
        let mut selected = self.text.encoding.selection();
        let initial = choices
            .iter()
            .position(|&index| index == selected.index)
            .unwrap_or(0);
        selected.index = choices[initial];
        self.dialog = Some(Dialog::TextEncoding(EncodingPicker {
            selected,
            choices,
            initial,
            first: 0,
            extended,
            pointer: ListPointer::default(),
            help: None,
            chart: None,
            code_page: None,
        }));
    }

    pub(super) fn text_encoding_key(&mut self, mut picker: EncodingPicker, key: KeyEvent) {
        picker.pointer.reset();
        let Some(key) = Help::route_key(&mut picker.help, key) else {
            self.dialog = Some(Dialog::TextEncoding(picker));
            return;
        };
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        if let Some(input) = &mut picker.code_page {
            if let Some(error) = input.error {
                if error == NO_CODE_PAGE_HISTORY || cancel || key.code == KeyCode::Enter {
                    input.error = None;
                }
            } else if (key.code, key.modifiers) == (KeyCode::PageDown, KeyModifiers::NONE) {
                input.error = Some(NO_CODE_PAGE_HISTORY);
            } else if cancel {
                picker.code_page = None;
            } else if (key.code, key.modifiers) == (KeyCode::F(1), KeyModifiers::NONE) {
                picker.help = Some(Help::new(HelpTopic::CodePage));
            } else if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
                match input
                    .field
                    .text()
                    .parse::<u16>()
                    .ok()
                    .filter(|&number| code_page(number).is_some())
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
            } else if key.modifiers.is_empty() {
                let detected = self.text.detected_encoding();
                let encoding = &mut self.text.encoding;
                let is_byte_table = |&index: &usize| {
                    !encoding
                        .decoder_for(
                            EncodingSelection {
                                index,
                                ..picker.selected
                            },
                            detected,
                        )
                        .is_unicode()
                };
                let row = chart.selected;
                match key.code {
                    _ if modal_keys::action(CHART_KEYS, key).is_some() => {
                        picker.help = Some(Help::new(HelpTopic::TextChart));
                    }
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
        if key.modifiers.is_empty() {
            let row = picker.selected_row();
            let last = picker.choices.len() - 1;
            let mut highlighted = row;
            let functions = self.text_encoding_functions(&picker);
            match modal_keys::action(&functions, key) {
                Some(Ok(PickerFunction::Help)) => {
                    let topic = if picker.extended {
                        HelpTopic::TextEncoding
                    } else {
                        HelpTopic::TextTable
                    };
                    picker.help = Some(
                        Help::new(topic)
                            .with_function_rows(functions.iter().filter_map(Binding::help)),
                    );
                }
                Some(Ok(PickerFunction::CodePage)) => {
                    picker.code_page = Some(CodePageInput::new(picker.selected.page));
                }
                Some(Ok(PickerFunction::Alignment)) => picker.selected.odd = !picker.selected.odd,
                Some(Ok(PickerFunction::Next)) => {
                    picker.selected.index = picker.choices[(picker.initial + 1) % (last + 1)];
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
                    KeyCode::Enter => {
                        self.apply_text_encoding(&picker);
                        return;
                    }
                    _ => {}
                },
            }
            picker.selected.index = picker.choices[highlighted];
        }
        self.dialog = Some(Dialog::TextEncoding(picker));
    }

    fn apply_text_encoding(&mut self, picker: &EncodingPicker) {
        let selected = picker.selected;
        if self.text.encoding.selection() != selected {
            self.editor.cancel_strings();
        }
        self.text.encoding.select(selected);
        if selected.index == LEGACY_UNICODE {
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
        let code = if let Some(chart) = &picker.chart {
            (event.modifiers.is_empty()
                && event.kind == MouseEventKind::Down(MouseButton::Left)
                && chart.close.contains(Position::new(event.column, event.row)))
            .then_some(KeyCode::Esc)?
        } else {
            match picker.pointer.gesture(event, now)? {
                ListGesture::Select(row) => {
                    picker.selected.index = picker.choices[row];
                    return Some(UiAction::Continue);
                }
                ListGesture::Activate(row) => {
                    picker.selected.index = picker.choices[row];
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

    fn text_encoding_functions(&self, picker: &EncodingPicker) -> [Binding<PickerFunction>; 5] {
        use PickerFunction::*;

        let decoder = self.picker_decoder(picker);
        let legacy = picker.selected.index == LEGACY_UNICODE;
        let utf16 = matches!(decoder, TextDecoder::Utf16(_));
        let alignment = if picker.selected.odd { "Even" } else { "Odd" };
        [
            Binding::new(1, "Help", Help),
            Binding::new(4, if picker.extended { "" } else { "CodePg" }, CodePage)
                .documented("Edit the Unicode output code page")
                .disabled_if(!legacy, "Code page is available for Unicode OEM"),
            Binding::new(
                6,
                if picker.extended && !utf16 {
                    ""
                } else {
                    alignment
                },
                Alignment,
            )
            .documented("Set Unicode byte alignment")
            .disabled_if(!utf16, "Alignment is available for UTF-16"),
            Binding::new(8, "Next", Next).documented(if picker.extended {
                "Apply the encoding after the current one"
            } else {
                "Apply the table after the current one"
            }),
            Binding::new(
                9,
                if picker.extended && decoder.is_unicode() {
                    ""
                } else {
                    "Table"
                },
                Table,
            )
            .documented("Inspect a single-byte table")
            .disabled_if(
                decoder.is_unicode(),
                "The byte chart requires a single-byte table",
            ),
        ]
    }

    pub(super) fn render_text_encoding_bar(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        picker: &EncodingPicker,
    ) {
        if picker.code_page.is_some() || picker.help.is_some() {
            modal_keys::render::<PickerFunction>(frame, area, &[], Bar::WideWithGrayInactive);
        } else if picker.chart.is_some() {
            modal_keys::render(frame, area, CHART_KEYS, Bar::WideWithGrayInactive);
        } else {
            modal_keys::render(
                frame,
                area,
                &self.text_encoding_functions(picker),
                Bar::WideWithGrayInactive,
            );
        }
    }

    pub(super) fn render_text_encoding(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let Some(Dialog::TextEncoding(picker)) = &mut self.dialog else {
            return;
        };
        let encoding = &self.text.encoding;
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
        let title = if picker.extended {
            " Encoding "
        } else {
            " Select table "
        };
        let surface = text_table_surface(
            frame,
            area,
            picker.choices.len() as u16 + 4,
            Line::from(title).centered(),
        );
        let mut content = surface.content.inner(Margin::new(1, 0));
        if !picker.extended {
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
