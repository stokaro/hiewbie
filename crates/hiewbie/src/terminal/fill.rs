use hiewbie_core::assembly::MAX_SOURCE_BYTES;
use hiewbie_core::codepage::{cp437, pc_glyph};
use hiewbie_core::instructions::DecodeMode;
use hiewbie_core::{BlockPattern, ByteSource, MAX_BLOCK_PATTERN_BYTES, ViewMode};
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::assembly::AssemblyField;
use super::field::{History, HistoryMenu, check_paste, toggles_insert};
use super::modal_keys::{self, Bar, Binding};
use super::render::{
    ACTIVE_SEARCH_FIELD, PANEL, dialog_surface, dialog_surface_with_bottom_title, row,
};
use super::{
    Command, Dialog, EntryColumn, FileAccess, Help, HelpTopic, KeyCode, KeyEvent, KeyModifiers, Ui,
    UiAction, is_control_char,
};

const PATTERN_PASTE_LIMIT: usize = MAX_BLOCK_PATTERN_BYTES * 3;

#[derive(Clone, Copy)]
enum FillCommand {
    Help,
    Assembly,
}

const HELP_BINDING: [Binding<FillCommand>; 1] = [Binding::new(1, "Help", FillCommand::Help)];

fn pattern_bindings(can_assemble: bool) -> [Binding<FillCommand>; 2] {
    [
        HELP_BINDING[0],
        Binding::new(7, "Asm", FillCommand::Assembly)
            .documented("Append an assembled instruction to the fill pattern")
            .disabled_if(!can_assemble, "The current decode profile has no assembler"),
    ]
}

pub(super) struct FillInput {
    bytes: Vec<u8>,
    position: usize,
    field: EntryColumn,
    insert: bool,
    interacted: bool,
    assembly: Option<PatternAssembly>,
    history: Option<HistoryMenu>,
    pub(super) help: Option<Help>,
}

struct PatternAssembly {
    mode: DecodeMode,
    source: AssemblyField,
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
            history: None,
            help: None,
        }
    }

    pub(super) fn render_functions(&self, frame: &mut Frame<'_>, area: Rect, can_assemble: bool) {
        let pattern = pattern_bindings(can_assemble);
        let bindings: &[Binding<FillCommand>] = if !self.interacted || !self.has_caret() {
            &[]
        } else if self.assembly.is_some() {
            &HELP_BINDING
        } else {
            &pattern
        };
        modal_keys::render(frame, area, bindings, Bar::Compact);
    }

    pub(super) fn has_caret(&self) -> bool {
        self.help.is_none()
            && self.history.is_none()
            && self
                .assembly
                .as_ref()
                .is_none_or(|assembly| !assembly.source.browsing_history())
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.has_caret().then_some(if self.assembly.is_some() {
            MAX_SOURCE_BYTES
        } else {
            PATTERN_PASTE_LIMIT
        })
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) -> Result<(), &'static str> {
        if !self.has_caret() {
            return Ok(());
        }
        if let Some(assembly) = &mut self.assembly {
            return assembly.source.paste(data);
        }
        let text = data?;
        check_paste(text, PATTERN_PASTE_LIMIT)?;
        let saved = (self.bytes.clone(), self.position);
        let result = self.paste_pattern(text);
        if result.is_err() {
            (self.bytes, self.position) = saved;
        }
        result
    }

    fn paste_pattern(&mut self, text: &str) -> Result<(), &'static str> {
        for ch in text.chars() {
            let fits = match self.field {
                EntryColumn::Hex if ch == ' ' => continue,
                EntryColumn::Hex => {
                    let digit = ch
                        .to_digit(16)
                        .ok_or("Paste requires hex digits and spaces")?;
                    self.write_digit(digit as u8)
                }
                EntryColumn::Ascii => {
                    let byte = pattern_byte(ch).ok_or("Character is unavailable in CP437")?;
                    self.write_byte(byte)
                }
            };
            if !fits {
                return Err("Paste exceeds the fill pattern limit");
            }
        }
        Ok(())
    }

    fn write_byte(&mut self, byte: u8) -> bool {
        let index = self.position / 2;
        if (self.insert || index == self.bytes.len()) && self.bytes.len() < MAX_BLOCK_PATTERN_BYTES
        {
            self.bytes.insert(index, byte);
        } else if !self.insert && index < self.bytes.len() {
            self.bytes[index] = byte;
        } else {
            return false;
        }
        self.position = (index + 1) * 2;
        true
    }

    fn write_digit(&mut self, digit: u8) -> bool {
        let index = self.position / 2;
        if self.position % 2 == 1 {
            self.bytes[index] = (self.bytes[index] & 0xf0) | digit;
            self.position += 1;
        } else if self.insert || index == self.bytes.len() {
            if !self.write_byte(digit << 4) {
                return false;
            }
            self.position -= 1;
        } else {
            self.bytes[index] = (digit << 4) | (self.bytes[index] & 0x0f);
            self.position += 1;
        }
        true
    }

    fn edit(&mut self, key: KeyEvent) {
        if is_control_char(key, 'u')
            || (key.code, key.modifiers) == (KeyCode::PageUp, KeyModifiers::NONE)
        {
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
            _ if toggles_insert(key) => self.insert = !self.insert,
            (KeyCode::End, KeyModifiers::CONTROL)
            | (KeyCode::Char('x' | 'X'), KeyModifiers::ALT) => {
                self.bytes.truncate(self.position.div_ceil(2));
                if self.position % 2 == 1
                    && let Some(byte) = self.bytes.last_mut()
                {
                    *byte &= 0xf0;
                }
            }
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
                        if let Some(byte) = pattern_byte(character) {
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

fn pattern_byte(ch: char) -> Option<u8> {
    (0x20..=u8::MAX).find(|byte| cp437(*byte) == ch)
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
            self.editor.refresh_analysis();
            self.dialog = Some(Dialog::Fill(FillInput::new()));
        } else {
            self.notice("Finish marking a block before filling it");
        }
        UiAction::Continue
    }

    pub(super) fn fill_key(&mut self, mut input: FillInput, key: KeyEvent) -> UiAction {
        let Some(key) = Help::route_key(&mut input.help, key) else {
            self.dialog = Some(Dialog::Fill(input));
            return UiAction::Continue;
        };
        input.interacted = true;
        if input.history.is_some() {
            if let Some(pattern) = self.fill_history.pick(&mut input.history, key) {
                input.bytes = pattern.bytes().to_vec();
                input.position = input.bytes.len() * 2;
            }
            self.dialog = Some(Dialog::Fill(input));
            return UiAction::Continue;
        }
        if let Some(assembly) = &mut input.assembly
            && assembly
                .source
                .history_key(key, &self.fill_assembly_history)
        {
            self.dialog = Some(Dialog::Fill(input));
            return UiAction::Continue;
        }
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            if input.assembly.take().is_some() {
                self.dialog = Some(Dialog::Fill(input));
            }
            return UiAction::Continue;
        }
        let mode = self.editor.block_assembly_mode();
        let pattern = pattern_bindings(mode.is_some());
        let bindings: &[_] = if input.assembly.is_some() {
            &HELP_BINDING
        } else {
            &pattern
        };
        if let Some(command) = modal_keys::action(bindings, key) {
            match command {
                Ok(FillCommand::Help) => {
                    let topic = if input.assembly.is_some() {
                        HelpTopic::FillAssembly
                    } else {
                        HelpTopic::Fill
                    };
                    input.help = Some(Help::new(topic).with_bindings(bindings));
                }
                Ok(FillCommand::Assembly) => {
                    input.assembly = mode.map(|mode| PatternAssembly {
                        mode,
                        source: AssemblyField::new(""),
                    });
                }
                Err(reason) => self.notice(reason),
            }
            self.dialog = Some(Dialog::Fill(input));
            return UiAction::Continue;
        }
        if let Some(assembly) = &mut input.assembly {
            if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
                let length = input.bytes.len();
                let source = assembly.source.text();
                match self.editor.assemble_block_pattern(&source, length) {
                    Ok(bytes) if bytes.len() <= MAX_BLOCK_PATTERN_BYTES - length => {
                        input.bytes.extend(bytes);
                        input.position = input.bytes.len() * 2;
                        self.fill_assembly_history.remember(source);
                        assembly.source.clear();
                    }
                    Ok(_) => self.notice("The assembled instruction does not fit the fill pattern"),
                    Err(error) => self.notice(error.to_string()),
                }
            } else if let Err(error) = assembly.source.edit(key) {
                self.notice(error.to_string());
            }
        } else if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
            if input.bytes.is_empty() {
                return UiAction::Continue;
            }
            match BlockPattern::new(&input.bytes) {
                Ok(pattern) => match self.dispatch_checked(Command::FillBlock(pattern)) {
                    Ok(action) => {
                        self.pending_fill_pattern = Some(pattern);
                        return action;
                    }
                    Err(error) => self.notice(error.to_string()),
                },
                Err(error) => self.notice(error.to_string()),
            }
        } else if (key.code, key.modifiers) == (KeyCode::PageDown, KeyModifiers::NONE) {
            input.history = self.fill_history.menu();
        } else {
            input.edit(key);
        }
        self.dialog = Some(Dialog::Fill(input));
        UiAction::Continue
    }

    pub(super) fn cancel_fill(&mut self) {
        self.fail_fill("Block fill canceled");
    }

    pub(super) fn fail_fill(&mut self, message: impl AsRef<str>) {
        self.pending_fill_pattern = None;
        self.editor.cancel_block_fill();
        self.notice(message);
    }

    pub(super) fn publish_fill(&mut self) {
        let starting_format =
            (!self.editor.is_editing()).then(|| self.editor.executable().map(|image| image.format));
        let result = self.editor.publish_block_fill();
        let pattern = self.pending_fill_pattern.take();
        if result.is_ok()
            && let Some(pattern) = pattern
        {
            self.fill_history.remember(pattern);
        }
        match result {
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

pub(super) fn render_fill(
    frame: &mut Frame<'_>,
    area: Rect,
    input: &FillInput,
    assembly_history: &History<String>,
    fill_history: &History<BlockPattern>,
) {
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
            active && input.assembly.is_none() && input.has_caret(),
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
        let assembly_area = Rect::new(
            area.x,
            top,
            area.width,
            (height + 1).min(area.bottom() - top),
        );
        let label = format!(" CodeSize: {code_size}, CommandSelect: Off ");
        let inner = dialog_surface_with_bottom_title(
            frame,
            assembly_area,
            72,
            height,
            Line::from(label).centered(),
            PANEL,
        );
        assembly.source.render(
            frame,
            inner.inner(Margin::new(1, 0)),
            area,
            assembly_history,
        );
    }
    if let Some(menu) = &input.history {
        fill_history.render(menu, frame, area, |pattern| {
            pattern
                .bytes()
                .iter()
                .map(|byte| format!("{byte:02X} "))
                .collect()
        });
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
