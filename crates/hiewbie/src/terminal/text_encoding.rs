use std::sync::Arc;

use hiewbie_core::codepage::{LegacyCodePage, cp866, pc_glyph};
use hiewbie_core::formats::Endian;
use hiewbie_core::translation::TranslationTable;
use hiewbie_core::{ByteSource, Command, FileOffset};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::help::{Help, HelpTopic};
use super::render::{
    ACTIVE_SEARCH_FIELD, FOCUSED_ROW, HEADER, PANEL, byte_chart_surface, dialog_surface,
    dialog_surface_with_tinted_shadow, render_search_notice, row,
};
use super::{Dialog, Ui, is_control_char};
use crate::hiew_xlt::TextTables;

const DEFAULT_CHART_COLOR: u8 = 0x70;
const LEGACY_UNICODE: usize = 4;
const OEM_PAGE: u16 = 1;
const CODE_PAGE_DIGITS: usize = 5;
const BUILT_IN: [&str; 7] = [
    "Auto", "As Is", "CP866", "UTF-8", "Unicode", "UTF-16LE", "UTF-16BE",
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
    pub(super) fn set_tables(&mut self, tables: TextTables) {
        self.tables = tables;
        self.selection = EncodingSelection::default();
    }

    pub(super) fn copy_tables_from(&mut self, other: &Self) {
        self.set_tables(other.tables.clone());
        self.chart_color = other.chart_color;
    }

    pub(super) fn selection(&self) -> EncodingSelection {
        self.selection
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
            1 => TextDecoder::Cp437,
            2 => TextDecoder::Cp866,
            3 => TextDecoder::Utf8,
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

impl TextDecoder<'_> {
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
        Some(match self.endian {
            Endian::Little => u16::from_le_bytes([*first, *second]),
            Endian::Big => u16::from_be_bytes([*first, *second]),
        })
    }
}

pub(super) struct EncodingPicker {
    selected: EncodingSelection,
    chart: Option<ByteChart>,
    code_page: Option<CodePageInput>,
}

struct CodePageInput {
    digits: String,
    replace: bool,
    invalid: bool,
}

impl CodePageInput {
    fn new(number: u16) -> Self {
        Self {
            digits: number.to_string(),
            replace: true,
            invalid: false,
        }
    }

    fn update(&mut self, key: KeyEvent) -> bool {
        if self.invalid {
            if matches!(key.code, KeyCode::Enter | KeyCode::Esc) {
                self.invalid = false;
            }
            return true;
        }
        match key.code {
            KeyCode::Esc => return false,
            KeyCode::Char(digit) if key.modifiers.is_empty() && digit.is_ascii_digit() => {
                if self.replace {
                    self.digits.clear();
                }
                self.replace = false;
                if self.digits.len() < CODE_PAGE_DIGITS {
                    self.digits.push(digit);
                }
            }
            KeyCode::Backspace => {
                self.replace = false;
                self.digits.pop();
            }
            _ => {}
        }
        true
    }

    fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let display = dialog_surface_with_tinted_shadow(frame, area, 31, 5, "", PANEL).content;
        let label = "  Unicode codepage:";
        if display.height != 0 && display.width >= (label.len() + CODE_PAGE_DIGITS + 1) as u16 {
            let content = format!("{:░<5}", self.digits);
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::raw(label),
                    Span::styled(content, ACTIVE_SEARCH_FIELD),
                ]))
                .style(PANEL),
                row(display, 0),
            );
            if !self.invalid {
                frame.set_cursor_position((
                    display.x + (label.len() + self.digits.len()) as u16,
                    display.y,
                ));
            }
        }
        if self.invalid {
            render_search_notice(frame, area, "Invalid codepage");
        }
    }
}

struct ByteChart {
    index: usize,
    close: Rect,
    help: Option<Help>,
}

impl EncodingPicker {
    pub(super) fn has_caret(&self) -> bool {
        self.code_page.as_ref().is_some_and(|input| !input.invalid)
    }

    pub(super) fn chart_help(&mut self) -> Option<&mut Help> {
        self.chart.as_mut()?.help.as_mut()
    }

    pub(super) fn clear_chart_pointer(&mut self) {
        if let Some(chart) = &mut self.chart {
            chart.close = Rect::default();
        }
    }

    pub(super) fn chart_close_at(&self, position: ratatui::layout::Position) -> bool {
        self.chart
            .as_ref()
            .is_some_and(|chart| chart.close.contains(position))
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_text_encoding(&mut self) {
        if let Err(error) = &self.text.encoding.tables {
            self.notice(Arc::clone(error));
        }
        self.dialog = Some(Dialog::TextEncoding(EncodingPicker {
            selected: self.text.encoding.selection(),
            chart: None,
            code_page: None,
        }));
    }

    pub(super) fn text_encoding_key(&mut self, mut picker: EncodingPicker, key: KeyEvent) {
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        if let Some(input) = &mut picker.code_page {
            if key.modifiers.is_empty() && key.code == KeyCode::Enter && !input.invalid {
                match input
                    .digits
                    .parse::<u16>()
                    .ok()
                    .filter(|&number| code_page(number).is_some())
                {
                    Some(number) => {
                        picker.selected.page = number;
                        picker.code_page = None;
                    }
                    None => input.invalid = true,
                }
            } else if is_control_char(key, 'c') || !input.update(key) {
                picker.code_page = None;
            }
            self.dialog = Some(Dialog::TextEncoding(picker));
            return;
        }
        if let Some(chart) = &mut picker.chart {
            if let Some(help) = &mut chart.help {
                if help.closes(key) {
                    chart.help = None;
                }
            } else if cancel || key.modifiers.is_empty() && key.code == KeyCode::Enter {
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
                match key.code {
                    KeyCode::F(1) => chart.help = Some(Help::new(HelpTopic::TextChart)),
                    KeyCode::PageUp => {
                        if let Some(index) = (1..chart.index).rev().find(is_byte_table) {
                            chart.index = index;
                        }
                    }
                    KeyCode::PageDown => {
                        if let Some(index) = (chart.index + 1..encoding.count()).find(is_byte_table)
                        {
                            chart.index = index;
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
            let count = self.text.encoding.count();
            match key.code {
                KeyCode::Up => picker.selected.index = picker.selected.index.saturating_sub(1),
                KeyCode::Down => picker.selected.index = (picker.selected.index + 1).min(count - 1),
                KeyCode::F(4) if picker.selected.index == LEGACY_UNICODE => {
                    picker.code_page = Some(CodePageInput::new(picker.selected.page));
                }
                KeyCode::F(6) if matches!(self.picker_decoder(&picker), TextDecoder::Utf16(_)) => {
                    picker.selected.odd = !picker.selected.odd;
                }
                KeyCode::F(8) => picker.selected.index = (picker.selected.index + 1) % count,
                KeyCode::F(9) if !self.picker_decoder(&picker).is_unicode() => {
                    picker.chart = Some(ByteChart {
                        index: picker.selected.index.max(1),
                        close: Rect::default(),
                        help: None,
                    });
                }
                KeyCode::Home => picker.selected.index = 0,
                KeyCode::End => picker.selected.index = count - 1,
                KeyCode::Enter => {
                    self.text.encoding.select(picker.selected);
                    if picker.selected.index == LEGACY_UNICODE {
                        let offset = self.editor.cursor().get();
                        let aligned = (offset & !1) | u64::from(picker.selected.odd);
                        if aligned != offset && aligned < self.editor.document().len() {
                            self.dispatch(Command::Goto(FileOffset::new(aligned)));
                        }
                    }
                    return;
                }
                _ => {}
            }
        }
        self.dialog = Some(Dialog::TextEncoding(picker));
    }

    fn picker_decoder(&self, picker: &EncodingPicker) -> TextDecoder<'_> {
        self.text
            .encoding
            .decoder_for(picker.selected, self.text.detected_encoding())
    }

    pub(super) fn text_encoding_labels(&self, picker: &EncodingPicker) -> [&'static str; 10] {
        let mut labels = [""; 10];
        if picker.code_page.is_some() {
            return labels;
        }
        if picker.chart.is_some() {
            labels[0] = "Help";
        } else {
            labels[7] = "Next";
            let decoder = self.picker_decoder(picker);
            if matches!(decoder, TextDecoder::Utf16(_)) {
                if picker.selected.index == LEGACY_UNICODE {
                    labels[3] = "CodePg";
                    labels[5] = if picker.selected.odd { "Even" } else { "Odd" };
                } else {
                    labels[5] = picker.selected.alignment_label();
                }
            }
            if !decoder.is_unicode() {
                labels[8] = "Table";
            }
        }
        labels
    }

    pub(super) fn render_text_encoding(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let Some(Dialog::TextEncoding(picker)) = &mut self.dialog else {
            return;
        };
        let encoding = &self.text.encoding;
        if let Some(chart) = &mut picker.chart {
            let selection = EncodingSelection {
                index: chart.index,
                ..picker.selected
            };
            chart.close = render_byte_chart(
                frame,
                area,
                encoding.name(chart.index),
                encoding.decoder_for(selection, self.text.detected_encoding()),
                encoding.chart_color,
            );
            return;
        }
        let content = dialog_surface(
            frame,
            area,
            30,
            encoding.count() as u16 + 4,
            Line::from(" Select table ").centered(),
            HEADER,
        )
        .inner(Margin::new(1, 0));
        let rows = usize::from(content.height);
        let first = picker.selected.index.saturating_sub(rows.saturating_sub(1));
        for (row, index) in (first..encoding.count()).take(rows).enumerate() {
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
            input.render(frame, area);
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
    let palette = [
        Color::Black,
        Color::Blue,
        Color::Green,
        Color::Cyan,
        Color::Red,
        Color::Magenta,
        Color::Yellow,
        Color::Gray,
        Color::DarkGray,
        Color::LightBlue,
        Color::LightGreen,
        Color::LightCyan,
        Color::LightRed,
        Color::LightMagenta,
        Color::LightYellow,
        Color::White,
    ];
    let preview = Style::new()
        .fg(palette[usize::from(color & 0xf)])
        .bg(palette[usize::from(color >> 4)]);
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
