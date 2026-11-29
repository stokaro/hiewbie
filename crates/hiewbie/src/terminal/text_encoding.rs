use std::sync::Arc;

use hiewbie_core::ByteSource;
use hiewbie_core::codepage::{cp866, pc_glyph};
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

const BUILT_IN: [&str; 4] = ["Auto", "As Is", "CP866", "UTF-8"];

pub(super) struct TextEncoding {
    tables: TextTables,
    current: usize,
}

impl Default for TextEncoding {
    fn default() -> Self {
        Self {
            tables: Ok(Arc::default()),
            current: 0,
        }
    }
}

impl TextEncoding {
    pub(super) fn set_tables(&mut self, tables: TextTables) {
        self.tables = tables;
        self.current = 0;
    }

    pub(super) fn copy_tables_from(&mut self, other: &Self) {
        self.set_tables(other.tables.clone());
    }

    pub(super) fn current(&self) -> usize {
        self.current
    }

    pub(super) fn select(&mut self, index: usize) {
        self.current = index.min(self.count() - 1);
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

    pub(super) fn decoder(&self, utf8_detected: bool) -> TextDecoder<'_> {
        self.decoder_at(self.current, utf8_detected)
    }

    fn decoder_at(&self, index: usize, utf8_detected: bool) -> TextDecoder<'_> {
        match index {
            0 if utf8_detected => TextDecoder::Utf8,
            0 | 1 => TextDecoder::Cp437,
            2 => TextDecoder::Cp866,
            3 => TextDecoder::Utf8,
            _ => TextDecoder::Table(&self.tables()[index - BUILT_IN.len()]),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum TextDecoder<'a> {
    Cp437,
    Cp866,
    Utf8,
    Table(&'a TranslationTable),
}

impl TextDecoder<'_> {
    pub(super) fn is_utf8(self) -> bool {
        matches!(self, Self::Utf8)
    }

    pub(super) fn glyph(self, byte: u8) -> char {
        match self {
            Self::Table(table) => table.glyph(byte),
            Self::Cp866 if byte >= 0x80 => cp866(byte),
            _ => pc_glyph(byte),
        }
    }
}

pub(super) struct EncodingPicker {
    selected: usize,
    chart: bool,
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_text_encoding(&mut self) {
        if let Err(error) = &self.text.encoding.tables {
            self.notice(Arc::clone(error));
        }
        self.dialog = Some(Dialog::TextEncoding(EncodingPicker {
            selected: self.text.encoding.current(),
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
                KeyCode::Up => picker.selected = picker.selected.saturating_sub(1),
                KeyCode::Down => picker.selected = (picker.selected + 1).min(count - 1),
                KeyCode::F(8) => picker.selected = (picker.selected + 1) % count,
                KeyCode::F(9) => picker.chart = !self.picker_decoder(&picker).is_utf8(),
                KeyCode::Home => picker.selected = 0,
                KeyCode::End => picker.selected = count - 1,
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
            .decoder_at(picker.selected, self.text.utf8_detected())
    }

    pub(super) fn text_encoding_labels(&self, picker: &EncodingPicker) -> [&'static str; 10] {
        let mut labels = [""; 10];
        if !picker.chart {
            labels[7] = "Next";
            if !self.picker_decoder(picker).is_utf8() {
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
            encoding.name(picker.selected)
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
            let first = picker.selected.saturating_sub(rows.saturating_sub(1));
            for (row, index) in (first..encoding.count()).take(rows).enumerate() {
                let style = if index == picker.selected {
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
