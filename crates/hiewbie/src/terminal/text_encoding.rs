use std::sync::Arc;

use hiewbie_core::ByteSource;
use hiewbie_core::codepage::{cp866, pc_glyph};
use hiewbie_core::formats::Endian;
use hiewbie_core::translation::TranslationTable;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Margin, Rect};
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::render::{FOCUSED_ROW, HEADER, dialog_surface};
use super::{Dialog, Ui, is_control_char};
use crate::hiew_xlt::TextTables;

const BUILT_IN: [&str; 6] = ["Auto", "As Is", "CP866", "UTF-8", "UTF-16LE", "UTF-16BE"];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct EncodingSelection {
    index: usize,
    odd: bool,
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
}

impl Default for TextEncoding {
    fn default() -> Self {
        Self {
            tables: Ok(Arc::default()),
            selection: EncodingSelection::default(),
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
        let utf16 = |endian| {
            TextDecoder::Utf16(Utf16Decoder {
                endian,
                odd: selection.odd,
            })
        };
        match selection.index {
            0 => match detected {
                DetectedEncoding::Cp437 => TextDecoder::Cp437,
                DetectedEncoding::Utf8 => TextDecoder::Utf8,
                DetectedEncoding::Utf16(endian) => utf16(endian),
            },
            1 => TextDecoder::Cp437,
            2 => TextDecoder::Cp866,
            3 => TextDecoder::Utf8,
            4 => utf16(Endian::Little),
            5 => utf16(Endian::Big),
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
    chart: bool,
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_text_encoding(&mut self) {
        if let Err(error) = &self.text.encoding.tables {
            self.notice(Arc::clone(error));
        }
        self.dialog = Some(Dialog::TextEncoding(EncodingPicker {
            selected: self.text.encoding.selection(),
            chart: false,
        }));
    }

    pub(super) fn text_encoding_key(&mut self, mut picker: EncodingPicker, key: KeyEvent) {
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            if picker.chart {
                picker.chart = false;
                self.dialog = Some(Dialog::TextEncoding(picker));
            }
            return;
        }
        if key.modifiers.is_empty() && !picker.chart {
            let count = self.text.encoding.count();
            match key.code {
                KeyCode::Up => picker.selected.index = picker.selected.index.saturating_sub(1),
                KeyCode::Down => picker.selected.index = (picker.selected.index + 1).min(count - 1),
                KeyCode::F(6) if matches!(self.picker_decoder(&picker), TextDecoder::Utf16(_)) => {
                    picker.selected.odd = !picker.selected.odd;
                }
                KeyCode::F(8) => picker.selected.index = (picker.selected.index + 1) % count,
                KeyCode::F(9) => picker.chart = !self.picker_decoder(&picker).is_unicode(),
                KeyCode::Home => picker.selected.index = 0,
                KeyCode::End => picker.selected.index = count - 1,
                KeyCode::Enter => {
                    self.text.encoding.select(picker.selected);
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
        if !picker.chart {
            labels[7] = "Next";
            let decoder = self.picker_decoder(picker);
            if matches!(decoder, TextDecoder::Utf16(_)) {
                labels[5] = if picker.selected.odd { "Odd" } else { "Even" };
            }
            if !decoder.is_unicode() {
                labels[8] = "Table";
            }
        }
        labels
    }

    pub(super) fn render_text_encoding(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        picker: &EncodingPicker,
    ) {
        let encoding = &self.text.encoding;
        let title = if picker.chart {
            encoding.name(picker.selected.index)
        } else {
            "Select table"
        };
        let height = if picker.chart {
            20
        } else {
            encoding.count() as u16 + 4
        };
        let content = dialog_surface(
            frame,
            area,
            if picker.chart { 47 } else { 30 },
            height,
            Line::from(format!(" {title} ")).centered(),
            HEADER,
        )
        .inner(Margin::new(1, 0));
        if picker.chart {
            let decoder = self.picker_decoder(picker);
            for row in 0..content.height.min(16) {
                let mut text = format!("{:02X} ", row * 16);
                for column in 0..16 {
                    text.push(decoder.glyph((row * 16 + column) as u8));
                    text.push(' ');
                }
                frame.render_widget(
                    Paragraph::new(text).style(HEADER.fg(Color::Blue)),
                    Rect::new(content.x, content.y + row, content.width, 1),
                );
            }
        } else {
            let rows = usize::from(content.height);
            let first = picker.selected.index.saturating_sub(rows.saturating_sub(1));
            for (row, index) in (first..encoding.count()).take(rows).enumerate() {
                let style = if index == picker.selected.index {
                    FOCUSED_ROW
                } else {
                    HEADER.fg(Color::Blue)
                };
                frame.render_widget(
                    Paragraph::new(encoding.name(index)).style(style),
                    Rect::new(content.x, content.y + row as u16, content.width, 1),
                );
            }
        }
    }
}
