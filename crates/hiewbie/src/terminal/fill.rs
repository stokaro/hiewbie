use hiewbie_core::codepage::{cp437, pc_glyph};
use hiewbie_core::instructions::DecodeMode;
use hiewbie_core::{BlockPattern, ByteSource, MAX_BLOCK_PATTERN_BYTES, ViewMode};
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::render::{
    ACTIVE_SEARCH_FIELD, PANEL, dialog_surface, dialog_surface_with_bottom_title, row,
};
use super::{
    Command, Dialog, EntryColumn, FileAccess, KeyCode, KeyEvent, KeyModifiers, Ui, UiAction,
    is_control_char,
};

pub(super) struct FillInput {
    bytes: Vec<u8>,
    position: usize,
    field: EntryColumn,
    insert: bool,
    interacted: bool,
    assembly: Option<PatternAssembly>,
}

struct PatternAssembly {
    mode: DecodeMode,
    text: String,
    caret: usize,
}

impl FillInput {
    fn new() -> Self {
        Self {
            bytes: Vec::with_capacity(MAX_BLOCK_PATTERN_BYTES),
            position: 0,
            field: EntryColumn::Hex,
            insert: false,
            interacted: false,
            assembly: None,
        }
    }

    pub(super) fn function_labels(&self) -> [&'static str; 10] {
        let mut labels = [""; 10];
        if self.interacted && self.assembly.is_none() {
            labels[6] = "Asm";
        }
        labels
    }

    fn write_byte(&mut self, byte: u8) {
        let index = self.position / 2;
        if (self.insert || index == self.bytes.len()) && self.bytes.len() < MAX_BLOCK_PATTERN_BYTES
        {
            self.bytes.insert(index, byte);
        } else if !self.insert && index < self.bytes.len() {
            self.bytes[index] = byte;
        } else {
            return;
        }
        self.position = (index + 1) * 2;
    }

    fn write_digit(&mut self, digit: u8) {
        let index = self.position / 2;
        if self.position % 2 == 1 {
            self.bytes[index] = (self.bytes[index] & 0xf0) | digit;
            self.position += 1;
        } else if self.insert || index == self.bytes.len() {
            self.write_byte(digit << 4);
            if self.position != index * 2 {
                self.position -= 1;
            }
        } else {
            self.bytes[index] = (digit << 4) | (self.bytes[index] & 0x0f);
            self.position += 1;
        }
    }

    fn edit(&mut self, key: KeyEvent) {
        if is_control_char(key, 'u') {
            self.bytes.clear();
            self.position = 0;
            return;
        }
        let step = match self.field {
            EntryColumn::Hex => 1,
            EntryColumn::Ascii => 2,
        };
        match (key.code, key.modifiers) {
            (KeyCode::Tab | KeyCode::BackTab, KeyModifiers::NONE | KeyModifiers::SHIFT) => {
                self.field = match self.field {
                    EntryColumn::Hex => EntryColumn::Ascii,
                    EntryColumn::Ascii => EntryColumn::Hex,
                };
                // Both fields edit the same byte. In particular, a padded
                // high digit is still the byte under the ASCII caret.
                self.position -= self.position % 2;
            }
            (KeyCode::Insert, KeyModifiers::NONE) => self.insert = !self.insert,
            (KeyCode::Home, KeyModifiers::NONE) => self.position = 0,
            (KeyCode::End, KeyModifiers::NONE) => self.position = self.bytes.len() * 2,
            (KeyCode::Left, KeyModifiers::NONE) => {
                self.position = self.position.saturating_sub(step);
            }
            (KeyCode::Right, KeyModifiers::NONE) => {
                self.position = (self.position + step).min(self.bytes.len() * 2);
            }
            (KeyCode::Backspace, KeyModifiers::NONE) => {
                if self.position % 2 == 1 {
                    self.bytes.remove(self.position / 2);
                    self.position -= 1;
                } else if self.position > 0 {
                    self.position -= 2;
                    self.bytes.remove(self.position / 2);
                }
            }
            (KeyCode::Delete, KeyModifiers::NONE) if self.position < self.bytes.len() * 2 => {
                self.position -= self.position % 2;
                self.bytes.remove(self.position / 2);
            }
            (KeyCode::Char(character), KeyModifiers::NONE | KeyModifiers::SHIFT) => {
                match self.field {
                    EntryColumn::Hex => {
                        if let Some(digit) = character.to_digit(16) {
                            self.write_digit(digit as u8);
                        }
                    }
                    EntryColumn::Ascii if !character.is_control() => {
                        if let Some(byte) = (0x20..=u8::MAX).find(|byte| cp437(*byte) == character)
                        {
                            self.write_byte(byte);
                        }
                    }
                    EntryColumn::Ascii => {}
                }
            }
            _ => {}
        }
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_fill(&mut self) -> UiAction {
        if self.editor.is_read_only() {
            self.notice("The document is open read-only");
        } else if self
            .editor
            .block_selection()
            .is_some_and(|block| !block.is_marking)
        {
            self.dialog = Some(Dialog::Fill(FillInput::new()));
        } else {
            self.notice("Finish marking a block before filling it");
        }
        UiAction::Continue
    }

    pub(super) fn fill_key(&mut self, mut input: FillInput, key: KeyEvent) -> UiAction {
        input.interacted = true;
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            if input.assembly.take().is_some() {
                self.dialog = Some(Dialog::Fill(input));
            }
            return UiAction::Continue;
        }
        if let Some(assembly) = &mut input.assembly {
            if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
                let length = input.bytes.len();
                match self.editor.assemble_block_pattern(&assembly.text, length) {
                    Ok(bytes) if bytes.len() <= MAX_BLOCK_PATTERN_BYTES - length => {
                        input.bytes.extend(bytes);
                        input.position = input.bytes.len() * 2;
                        assembly.text.clear();
                        assembly.caret = 0;
                    }
                    Ok(_) => self.notice("The assembled instruction does not fit the fill pattern"),
                    Err(error) => self.notice(error.to_string()),
                }
            } else if let Err(error) =
                super::assembly::edit_source(key, &mut assembly.text, &mut assembly.caret)
            {
                self.notice(error.to_string());
            }
        } else if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
            if input.bytes.is_empty() {
                return UiAction::Continue;
            }
            match BlockPattern::new(&input.bytes) {
                Ok(pattern) => return self.dispatch(Command::FillBlock(pattern)),
                Err(error) => self.notice(error.to_string()),
            }
        } else if (key.code, key.modifiers) == (KeyCode::F(7), KeyModifiers::NONE) {
            self.editor.refresh_analysis();
            if let Some(mode) = self.editor.block_assembly_mode() {
                input.assembly = Some(PatternAssembly {
                    mode,
                    text: String::new(),
                    caret: 0,
                });
            } else {
                self.notice("No assembler is available for the current decode profile");
            }
        } else {
            input.edit(key);
        }
        self.dialog = Some(Dialog::Fill(input));
        UiAction::Continue
    }

    pub(super) fn cancel_fill(&mut self) {
        self.editor.cancel_block_fill();
        self.notice("Block fill canceled");
    }

    pub(super) fn publish_fill(&mut self) {
        let starting_format =
            (!self.editor.is_editing()).then(|| self.editor.executable().map(|image| image.format));
        match self.editor.publish_block_fill() {
            Ok(true) => {
                if let Some(format) = starting_format {
                    self.edit_format = format;
                }
                self.file_access = FileAccess::Write;
                self.clear_hex_entry();
                self.entry_column = EntryColumn::Hex;
                if self.editor.mode() == ViewMode::Code {
                    self.top = self.editor.cursor().get();
                }
                self.notice("Block fill staged | F9 saves | Esc discards");
            }
            Ok(false) => {
                self.notice("Selected bytes already match the pattern");
            }
            Err(error) => self.notice(error.to_string()),
        }
    }
}

pub(super) fn render_fill(frame: &mut Frame<'_>, area: Rect, input: &FillInput) {
    let body = dialog_surface(frame, area, 75, 7, "", PANEL);
    let hex: String = input
        .bytes
        .iter()
        .map(|byte| format!("{byte:02X} "))
        .collect();
    let ascii: String = input.bytes.iter().copied().map(pc_glyph).collect();
    let hex_row = if body.height >= 3 { 2 } else { 1 };
    for (y, label, text, width, position, active) in [
        (
            0,
            " ASCII: ",
            ascii,
            20,
            input.position / 2,
            input.field == EntryColumn::Ascii,
        ),
        (
            hex_row,
            "   Hex: ",
            hex,
            60,
            input.position / 2 * 3 + input.position % 2,
            input.field == EntryColumn::Hex,
        ),
    ] {
        if y >= body.height {
            continue;
        }
        frame.render_widget(Paragraph::new(label).style(PANEL), row(body, y));
        let start = label.len() as u16;
        let field = Rect::new(
            body.x + start,
            body.y + y,
            body.width.saturating_sub(start + 1).min(width),
            1,
        );
        render_field(
            frame,
            field,
            &text,
            position,
            active,
            active && input.assembly.is_none(),
        );
    }
    if let Some(assembly) = &input.assembly {
        let code_size = match assembly.mode {
            DecodeMode::X86_16 => "16",
            DecodeMode::X86_32 => "32",
            DecodeMode::X86_64 => "64",
            DecodeMode::Aarch64 => "AArch64",
            _ => "auto",
        };
        let height = 5;
        let top = (body.y + body.height).min(area.bottom().saturating_sub(height + 1));
        let area = Rect::new(
            area.x,
            top,
            area.width,
            (height + 1).min(area.bottom() - top),
        );
        let label = format!(" CodeSize: {code_size}, CommandSelect: Off ");
        let inner = dialog_surface_with_bottom_title(
            frame,
            area,
            72,
            height,
            Line::from(label).centered(),
            PANEL,
        );
        let field = inner.inner(Margin::new(1, 0));
        if field.height != 0 {
            render_field(
                frame,
                row(field, 0),
                &assembly.text,
                assembly.caret,
                true,
                true,
            );
        }
    }
}

fn render_field(
    frame: &mut Frame<'_>,
    area: Rect,
    text: &str,
    caret: usize,
    focused: bool,
    show_caret: bool,
) {
    if area.width == 0 {
        return;
    }
    let width = usize::from(area.width);
    let characters = text.chars().count();
    let first_visible = if focused && characters > width {
        caret.saturating_sub(width - 1)
    } else {
        0
    };
    let visible: String = text
        .chars()
        .skip(first_visible)
        .chain(std::iter::repeat('░'))
        .take(width)
        .collect();
    let style = if focused { ACTIVE_SEARCH_FIELD } else { PANEL };
    frame.render_widget(Paragraph::new(visible).style(style), area);
    if show_caret {
        frame.set_cursor_position((
            area.x + (caret.saturating_sub(first_visible).min(width - 1)) as u16,
            area.y,
        ));
    }
}
