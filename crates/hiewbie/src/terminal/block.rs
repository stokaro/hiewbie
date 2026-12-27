use std::path::{Path, PathBuf};
use std::sync::Arc;

use hiewbie::file::{ExportFormat, ExportOffset, SaveError};
use hiewbie_core::encoding::EncodingId;
use hiewbie_core::formats::FileRange;
use hiewbie_core::strings::StringEncoding;
use hiewbie_core::translation::TranslationTable;
use hiewbie_core::{ByteSource, FileOffset, ViewMode, parse_goto};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use ratatui::layout::{Margin, Rect};
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::field::{History, TextField};
use super::modal_keys::{self, Binding};
use super::mouse::{ListGesture, ListPointer};
use super::render::{
    FOCUSED_ROW, HEADER, PANEL, dialog_surface_layout, dialog_surface_with_tinted_shadow,
    render_file_question, row, text_table_surface, visible_tail,
};
use super::save;
use super::{AnalysisDialog, Dialog, Help, HelpTopic, Ui, UiAction, escaped_text, is_control_char};
use crate::clipboard::Copied;
use crate::hiew_xlt::TextTables;
use crate::settings::cursor::CaretMode;

#[derive(Debug, Eq, PartialEq)]
pub(super) struct BlockExportRequest {
    pub(super) range: FileRange,
    pub(super) resource: bool,
    pub(super) path: PathBuf,
    pub(super) offset: ExportOffset,
    pub(super) replace_existing: bool,
    pub(super) format: ExportFormat,
    /// HIEW 8.63 copies a printed block to the clipboard for the name `*`.
    pub(super) clipboard: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BlockField {
    File,
    Offset,
    Format,
}

pub(super) struct BlockWrite {
    range: FileRange,
    file: TextField,
    offset: TextField,
    pub(super) focus: BlockField,
    message: Option<String>,
    tables: Arc<[TranslationTable]>,
    text_encoding: Option<StringEncoding>,
    oem_page: Option<EncodingId>,
    selected: usize,
    first: usize,
    /// Combine the block with the bytes of the existing file.
    xor: bool,
    pub(super) pointer: ListPointer,
    table_accepted: bool,
    confirming: bool,
    picking_output: bool,
    pub(super) help: Option<Help>,
    pub(super) resource_origin: Option<Box<AnalysisDialog>>,
    print_view: Option<ViewMode>,
    /// The working directory, shown in the lower frame of the print prompt.
    print_directory: String,
}

#[derive(Clone, Copy)]
pub(super) enum OutputCommand {
    Help,
    Browse,
    Xor,
}

const OUTPUT_HELP: Binding<OutputCommand> = Binding::help_key(OutputCommand::Help);
const UNICODE_OEM_LABEL: &str = "Unicode OEM/Even";
const OUTPUT_FILES: Binding<OutputCommand> =
    Binding::new(9, "Files", OutputCommand::Browse).documented("Choose an output file");
const OUTPUT_XOR: Binding<OutputCommand> = Binding::new(8, "Xor", OutputCommand::Xor)
    .documented("Switch XOR of the block with the bytes of the file");
const OUTPUT_KEYS: &[Binding<OutputCommand>] = &[OUTPUT_HELP, OUTPUT_XOR, OUTPUT_FILES];
/// The keys of the offset, where no file can be chosen.
const OFFSET_KEYS: &[Binding<OutputCommand>] = &[OUTPUT_HELP, OUTPUT_XOR];
/// HIEW 8.63's print prompt offers only F9 Files.
const PRINT_KEYS: &[Binding<OutputCommand>] = &[OUTPUT_FILES];

impl BlockWrite {
    pub(super) fn functions(&self) -> &'static [Binding<OutputCommand>] {
        if self.help.is_some()
            || self.picking_output
            || self
                .focused_input()
                .is_some_and(|(input, _)| input.browsing_history())
        {
            &[]
        } else if self.print_view.is_some() {
            if self.confirming { &[] } else { PRINT_KEYS }
        } else if self.focus == BlockField::File && !self.path_only() && !self.confirming {
            OUTPUT_KEYS
        } else if self.focus == BlockField::Offset && !self.path_only() && !self.confirming {
            OFFSET_KEYS
        } else {
            &[OUTPUT_HELP]
        }
    }

    pub(super) fn output_draft(&self) -> PathBuf {
        self.file.text().into()
    }

    pub(super) fn finish_output_choice(&mut self, path: Option<&Path>) {
        self.picking_output = false;
        let Some(path) = path else { return };
        let field = path
            .to_str()
            .ok_or("The selected path cannot be represented in the output field")
            .and_then(TextField::prefilled_path);
        match field {
            Ok(field) => {
                self.file = field;
                self.message = None;
            }
            Err(error) => self.message = Some(error.into()),
        }
    }

    pub(super) fn new(
        range: FileRange,
        tables: TextTables,
        text_encoding: Option<StringEncoding>,
        oem_page: Option<EncodingId>,
    ) -> Self {
        let (tables, message) = match tables {
            Ok(tables) => (tables, None),
            Err(error) => (Arc::default(), Some(escaped_text(&error))),
        };
        Self {
            range,
            file: TextField::path(),
            offset: TextField::number(),
            focus: BlockField::File,
            message,
            tables,
            text_encoding,
            oem_page,
            selected: 0,
            first: 0,
            xor: false,
            pointer: ListPointer::default(),
            table_accepted: false,
            confirming: false,
            picking_output: false,
            help: None,
            resource_origin: None,
            print_view: None,
            print_directory: String::new(),
        }
    }

    pub(super) fn for_resource(range: FileRange, filename: &str, origin: AnalysisDialog) -> Self {
        let mut dialog = Self::new(range, Ok(Arc::default()), None, None);
        if let Ok(field) = TextField::prefilled_path(filename) {
            dialog.file = field;
        }
        dialog.resource_origin = Some(Box::new(origin));
        dialog
    }

    pub(super) fn for_print(range: FileRange, mode: ViewMode) -> Self {
        let mut dialog = Self::new(range, Ok(Arc::default()), None, None);
        dialog.print_view = Some(mode);
        dialog.print_directory = std::env::current_dir()
            .map(|directory| escaped_text(&directory.to_string_lossy()))
            .unwrap_or_default();
        dialog
    }

    pub(super) fn is_print_prompt(&self) -> bool {
        self.print_view.is_some()
    }

    fn path_only(&self) -> bool {
        self.resource_origin.is_some() || self.print_view.is_some()
    }

    fn choosing_table(&self) -> bool {
        self.focus == BlockField::Format && !self.table_accepted
    }

    fn format_name(&self) -> &str {
        if self.selected == self.utf8_row() {
            "Utf-8"
        } else if self.selected == self.oem_row() {
            UNICODE_OEM_LABEL
        } else {
            self.selected_table()
                .map_or("As Is", TranslationTable::name)
        }
    }

    fn selected_table(&self) -> Option<&TranslationTable> {
        self.selected
            .checked_sub(1)
            .and_then(|index| self.tables.get(index))
    }

    fn oem_row(&self) -> usize {
        self.tables.len() + 1
    }

    fn utf8_row(&self) -> usize {
        self.oem_row() + 1
    }

    fn selectable(&self, row: usize) -> bool {
        row <= self.tables.len()
            || (row == self.oem_row() && self.oem_page.is_some())
            || row == self.utf8_row()
    }

    fn move_selection(&mut self, forward: bool) {
        let next = if forward {
            (self.selected + 1).min(self.utf8_row())
        } else {
            self.selected.saturating_sub(1)
        };
        self.selected = if self.selectable(next) {
            next
        } else if forward {
            self.utf8_row()
        } else {
            self.tables.len()
        };
    }

    fn loss_warning(&self) -> Option<&'static str> {
        self.selected_table()
            .filter(|table| !table.output_is_reversible())
            .map(|_| "This XLT can map distinct source bytes to the same byte.")
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.focused_input()
            .map_or(CaretMode::Overwrite, |(input, _)| input.caret_mode())
    }

    pub(super) fn has_caret(&self) -> bool {
        self.help.is_none()
            && !self.confirming
            && !self.picking_output
            && self
                .focused_input()
                .is_some_and(|(input, _)| !input.browsing_history())
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.focused_input()
            .filter(|_| self.has_caret())
            .map(|(input, _)| input.limit())
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.has_caret()
            && let Some((input, _)) = self.input()
        {
            self.message = input.paste(data).err().map(str::to_owned);
        }
    }

    pub(super) fn render(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        histories: &[History<String>; 2],
    ) {
        if self.print_view.is_some() {
            self.render_print_prompt(frame, area, &histories[0]);
            return;
        }
        if self.path_only() {
            let title = " Store resource ";
            let surface = dialog_surface_with_tinted_shadow(
                frame,
                area,
                70,
                7,
                Line::from(title).centered(),
                PANEL,
            );
            let content = surface.content;
            self.pointer.frame(Rect::default(), 0, 0, surface.close);
            if content.height > 0 {
                frame.render_widget(
                    Paragraph::new(format!(
                        "File offset {:X} · {} bytes",
                        self.range.offset.get(),
                        self.range.len,
                    ))
                    .style(PANEL),
                    row(content, 0),
                );
            }
            if content.height > 1 {
                self.file
                    .render(frame, row(content, 1), !self.confirming, true);
            }
            if let Some(message) = self.message.as_deref() {
                frame.render_widget(
                    Paragraph::new(message).style(PANEL),
                    row(area, area.height.saturating_sub(1)),
                );
            }
            self.file.render_history(frame, area, &histories[0]);
            self.render_replace_question(frame, area);
            return;
        }
        let surface = dialog_surface_with_tinted_shadow(
            frame,
            area,
            70,
            9,
            Line::from(" Write block ").centered(),
            PANEL,
        );
        let content = surface.content;
        let first = self.range.offset.get();
        let last = first + self.range.len - 1;
        let length = self.range.len;
        let format = self.format_name();
        for (index, label) in [
            format!("  Block: {first:08X}-{last:08X}"),
            format!(" BlkLen: {length:08X}/{length}"),
            "   File:".into(),
            " Offset:".into(),
            format!("  Table: {format}"),
        ]
        .into_iter()
        .take(usize::from(content.height))
        .enumerate()
        {
            frame.render_widget(
                Paragraph::new(label).style(PANEL),
                row(content, index as u16),
            );
        }
        if content.height >= 4 && content.width > 31 {
            let hint = if self.xor {
                "XOR with the bytes of the file"
            } else {
                "('*' = append)"
            };
            frame.render_widget(
                Paragraph::new(hint).style(PANEL),
                Rect::new(content.x + 31, content.y + 3, content.width - 31, 1),
            );
        }
        for (index, input, field, width) in [
            (2, &self.file, BlockField::File, 54),
            (3, &self.offset, BlockField::Offset, 21),
        ] {
            let active = self.focus == field && !self.confirming && !self.picking_output;
            if index < content.height
                && (index == 2 || self.focus != BlockField::File || !input.is_empty())
            {
                let field = Rect::new(
                    content.x + 9,
                    content.y + index,
                    content.width.saturating_sub(10).min(width),
                    1,
                );
                input.render(frame, field, active, true);
            }
        }
        if self.choosing_table() {
            self.render_tables(frame, area);
        } else {
            self.pointer.frame(Rect::default(), 0, 0, surface.close);
        }
        if let Some((input, index)) = self.focused_input() {
            input.render_history(frame, area, &histories[index]);
        }
        if let Some(message) = self.message.as_deref().or_else(|| self.loss_warning()) {
            frame.render_widget(
                Paragraph::new(message).centered().style(PANEL),
                row(area, area.height - 1),
            );
        }
        self.render_replace_question(frame, area);
    }

    fn render_replace_question(&mut self, frame: &mut Frame<'_>, area: Rect) {
        if self.confirming {
            let table = format!("Table: {}", self.format_name());
            let (action, details) = if self.resource_origin.is_some() || self.print_view.is_some() {
                ("Replace the existing file", None)
            } else if self.xor {
                ("XOR into the existing file", None)
            } else {
                ("Write into the existing file", Some(table.as_str()))
            };
            let close = render_file_question(frame, area, action, &self.file.text(), details);
            self.pointer.frame(Rect::default(), 0, 0, close);
        }
    }

    fn render_tables(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let count = self.tables.len() + 3;
        let surface = text_table_surface(frame, area, count as u16 + 4, Line::default());
        let mut content = surface.content.inner(Margin::new(1, 0));
        let height = content.height.min(area.height.saturating_sub(8).max(3));
        content.y += (content.height - height) / 2;
        content.height = height;
        let visible = usize::from(height).max(1);
        self.first = self
            .first
            .clamp(self.selected.saturating_sub(visible - 1), self.selected)
            .min(count.saturating_sub(visible));
        self.pointer
            .frame(content, self.first, self.utf8_row() + 1, surface.close);
        for (visible_row, index) in (self.first..count).take(usize::from(height)).enumerate() {
            let (label, disabled) = match index {
                0 => ("As Is", false),
                index if index <= self.tables.len() => (self.tables[index - 1].name(), false),
                index if index == self.oem_row() => (UNICODE_OEM_LABEL, self.oem_page.is_none()),
                _ => ("Utf-8", false),
            };
            let style = if index == self.selected {
                FOCUSED_ROW
            } else if disabled {
                HEADER.fg(Color::Gray)
            } else {
                HEADER.fg(Color::Blue)
            };
            frame.render_widget(
                Paragraph::new(label).style(style),
                row(content, visible_row as u16),
            );
        }
    }

    fn parse_offset(&self) -> Result<ExportOffset, String> {
        match self.offset.text().trim() {
            "" => Ok(ExportOffset::Absolute(FileOffset::new(0))),
            "*" if self.xor => {
                Err("XOR has no bytes to combine with at the end of the file".into())
            }
            "*" => Ok(ExportOffset::Append),
            value if value.starts_with(['+', '-', '.']) => {
                Err("Use an absolute file offset or * to append".into())
            }
            value => parse_goto(value, FileOffset::new(0), u64::MAX)
                .map(ExportOffset::Absolute)
                .map_err(|error| error.to_string()),
        }
    }

    /// HIEW 8.63's one-line print prompt: a 66 by 3 frame titled with the
    /// clipboard choice, the working directory in its lower frame, a shaded
    /// 62-cell field and a dimmed shadow.
    fn render_print_prompt(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        history: &History<String>,
    ) {
        let surface = dialog_surface_layout(
            frame,
            area,
            70,
            5,
            Line::from(" Enter filename, '*' = save to clipboard ").centered(),
            PANEL,
        );
        let content = surface.content;
        self.pointer.frame(Rect::default(), 0, 0, surface.close);
        if content.height > 0 {
            self.file.render(
                frame,
                row(content, 0).inner(Margin::new(1, 0)),
                !self.confirming && !self.picking_output,
                true,
            );
            if content.bottom() < area.bottom() {
                // Centered like HIEW: the odd cell goes to the right.
                let directory = visible_tail(&self.print_directory, content.width);
                let width = Line::raw(directory).width() as u16;
                let inset = (content.width - width) / 2;
                frame.render_widget(
                    Paragraph::new(directory).style(PANEL),
                    Rect::new(content.x + inset, content.bottom(), width, 1),
                );
            }
        }
        if let Some(message) = self.message.as_deref() {
            frame.render_widget(
                Paragraph::new(message).style(PANEL),
                row(area, area.height.saturating_sub(1)),
            );
        }
        self.file.render_history(frame, area, history);
        self.render_replace_question(frame, area);
    }

    fn request(&self) -> Result<BlockExportRequest, String> {
        if self.file.is_empty() {
            return Err("Enter an output file path".into());
        }
        Ok(BlockExportRequest {
            clipboard: self.print_view.is_some() && self.file.text() == "*",
            range: self.range,
            resource: self.resource_origin.is_some(),
            path: PathBuf::from(self.file.text()),
            offset: self.parse_offset()?,
            replace_existing: self.confirming,
            format: if self.print_view.is_some() {
                ExportFormat::Print
            } else if self.xor {
                ExportFormat::Xor
            } else if self.selected == self.oem_row() {
                ExportFormat::UnicodeOem(self.oem_page.ok_or("The OEM code page is unavailable")?)
            } else if self.selected == self.utf8_row() {
                // H13 keeps the selected binary bytes intact in Hex and Decode.
                // Only Text supplies a source profile for transcoding.
                self.text_encoding
                    .clone()
                    .map_or(ExportFormat::Raw, ExportFormat::Utf8Text)
            } else {
                self.selected_table().map_or(ExportFormat::Raw, |table| {
                    ExportFormat::Xlt(Box::new(*table.output_map()))
                })
            },
        })
    }

    fn focused_input(&self) -> Option<(&TextField, usize)> {
        match self.focus {
            BlockField::File => Some((&self.file, 0)),
            BlockField::Offset => Some((&self.offset, 1)),
            BlockField::Format => None,
        }
    }

    fn input(&mut self) -> Option<(&mut TextField, usize)> {
        match self.focus {
            BlockField::File => Some((&mut self.file, 0)),
            BlockField::Offset => Some((&mut self.offset, 1)),
            BlockField::Format => None,
        }
    }

    fn change_field(&mut self, backward: bool) {
        if self.path_only() {
            return;
        }
        self.focus = match (self.focus, backward) {
            (BlockField::File, false) | (BlockField::Format, true) => BlockField::Offset,
            // XOR uses the raw bytes, so there is no table to choose.
            (BlockField::Offset, false) if self.xor => BlockField::File,
            (BlockField::File, true) if self.xor => BlockField::Offset,
            (BlockField::Offset, false) | (BlockField::File, true) => BlockField::Format,
            (BlockField::Format, false) | (BlockField::Offset, true) => BlockField::File,
        };
    }

    fn confirm_field(&mut self) -> Result<Option<BlockExportRequest>, String> {
        if self.path_only() {
            return self.request().map(Some);
        }
        match self.focus {
            BlockField::File => {
                if self.file.is_empty() {
                    return Err("Enter an output file path".into());
                }
                self.focus = BlockField::Offset;
            }
            BlockField::Offset if self.xor => return self.request().map(Some),
            BlockField::Offset => {
                self.parse_offset()?;
                self.focus = BlockField::Format;
            }
            BlockField::Format => {
                let request = self.request()?;
                self.table_accepted = true;
                return Ok(Some(request));
            }
        }
        self.message = None;
        Ok(None)
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn block_write_key(&mut self, mut dialog: BlockWrite, key: KeyEvent) -> UiAction {
        let Some(key) = Help::route_key(&mut dialog.help, key) else {
            self.dialog = Some(Dialog::BlockWrite(dialog));
            return UiAction::Continue;
        };
        dialog.pointer.reset();
        if !dialog.confirming
            && let Some((input, index)) = dialog.input()
            && input.history_key(key, &self.block_write_histories[index])
        {
            self.dialog = Some(Dialog::BlockWrite(dialog));
            return UiAction::Continue;
        }
        if dialog.confirming
            && let Some(false) = save::answer(key)
        {
            dialog.confirming = false;
            self.dialog = Some(Dialog::BlockWrite(dialog));
            return UiAction::Continue;
        }
        if key.code == KeyCode::Esc && dialog.choosing_table() {
            dialog.focus = BlockField::Offset;
            dialog.selected = 0;
            dialog.first = 0;
            dialog.message = None;
            self.dialog = Some(Dialog::BlockWrite(dialog));
            return UiAction::Continue;
        }
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            if let Some(origin) = dialog.resource_origin.take() {
                self.dialog = Some(Dialog::Analysis(*origin));
                self.hint("Resource export canceled");
            } else {
                self.notice("Block export dialog canceled");
            }
            return UiAction::Continue;
        }
        if let Some(command) = modal_keys::action(dialog.functions(), key) {
            match command {
                Ok(OutputCommand::Help) => {
                    let topic = if dialog.confirming {
                        HelpTopic::BlockWriteReplace
                    } else if dialog.choosing_table() {
                        HelpTopic::BlockWriteFormat
                    } else {
                        HelpTopic::BlockWrite
                    };
                    dialog.help = Some(Help::new(topic).with_bindings(dialog.functions()));
                }
                Ok(OutputCommand::Browse) => {
                    dialog.picking_output = true;
                    self.dialog = Some(Dialog::BlockWrite(dialog));
                    return UiAction::BrowseBlockOutput;
                }
                Ok(OutputCommand::Xor) => {
                    dialog.xor = !dialog.xor;
                    dialog.message = None;
                }
                Err(reason) => dialog.message = Some(reason.into()),
            }
            self.dialog = Some(Dialog::BlockWrite(dialog));
            return UiAction::Continue;
        }
        let accepted = if dialog.confirming {
            if save::answer(key).is_none() {
                self.dialog = Some(Dialog::BlockWrite(dialog));
                return UiAction::Continue;
            }
            true
        } else {
            key.code == KeyCode::Enter && key.modifiers.is_empty()
        };
        if accepted {
            if dialog
                .resource_origin
                .as_ref()
                .is_some_and(|origin| origin.rows_stale(self.editor.executable()))
            {
                dialog.confirming = false;
                dialog.message =
                    Some("Resource selection is stale. Reopen the resource list.".into());
                self.dialog = Some(Dialog::BlockWrite(dialog));
                return UiAction::Continue;
            }
            match dialog.confirm_field() {
                Ok(Some(request)) => {
                    self.dialog = Some(Dialog::BlockWrite(dialog));
                    return UiAction::ExportBlock(request);
                }
                Ok(None) => {}
                Err(error) => dialog.message = Some(escaped_text(&error)),
            }
        } else {
            dialog.table_accepted = false;
            dialog.message = None;
            match (key.code, key.modifiers) {
                (KeyCode::Up | KeyCode::Left, KeyModifiers::NONE) if dialog.choosing_table() => {
                    dialog.move_selection(false);
                }
                (KeyCode::Down | KeyCode::Right, KeyModifiers::NONE) if dialog.choosing_table() => {
                    dialog.move_selection(true);
                }
                (KeyCode::Home | KeyCode::PageUp, KeyModifiers::NONE)
                    if dialog.choosing_table() =>
                {
                    dialog.selected = 0;
                }
                (KeyCode::End | KeyCode::PageDown, KeyModifiers::NONE)
                    if dialog.choosing_table() =>
                {
                    dialog.selected = dialog.utf8_row();
                }
                (KeyCode::Tab | KeyCode::Down, KeyModifiers::NONE) => dialog.change_field(false),
                (KeyCode::Up, KeyModifiers::NONE) | (KeyCode::BackTab, KeyModifiers::SHIFT) => {
                    dialog.change_field(true);
                }
                _ => {
                    if let Some((input, _)) = dialog.input()
                        && let Err(error) = input.edit(key)
                    {
                        dialog.message = Some(error.into());
                    }
                }
            }
        }
        self.dialog = Some(Dialog::BlockWrite(dialog));
        UiAction::Continue
    }

    pub(super) fn block_write_mouse(
        &mut self,
        event: MouseEvent,
        now: std::time::Instant,
    ) -> Option<UiAction> {
        let Some(Dialog::BlockWrite(dialog)) = &mut self.dialog else {
            return None;
        };
        let code = match dialog.pointer.gesture(event, now)? {
            ListGesture::Select(row) if dialog.selectable(row) => {
                dialog.selected = row;
                return Some(UiAction::Continue);
            }
            ListGesture::Activate(row) if dialog.selectable(row) => {
                dialog.selected = row;
                KeyCode::Enter
            }
            ListGesture::Scroll(true) => KeyCode::Down,
            ListGesture::Scroll(false) => KeyCode::Up,
            ListGesture::Close => KeyCode::Esc,
            ListGesture::Select(_) | ListGesture::Activate(_) => return None,
        };
        Some(self.key(KeyEvent::new(code, KeyModifiers::NONE)))
    }

    pub(super) fn confirm_block_output(&mut self) {
        if let Some(Dialog::BlockWrite(dialog)) = &mut self.dialog {
            dialog.confirming = true;
            dialog.message = None;
        }
    }

    pub(super) fn report_export_success(&mut self, bytes: u64) {
        self.export_in_progress = false;
        if let Some(Dialog::BlockWrite(mut dialog)) = self.dialog.take() {
            dialog.file.remember(&mut self.block_write_histories[0]);
            if let Some(origin) = dialog.resource_origin.take() {
                self.dialog = Some(Dialog::Analysis(*origin));
                self.notice(format!("Exported {bytes} resource bytes"));
                return;
            }
            dialog.offset.remember(&mut self.block_write_histories[1]);
        }
        self.notice(format!("Exported {bytes} block bytes"));
    }

    /// Close the print prompt after `*` put the printed block on the clipboard.
    pub(super) fn report_block_copy(&mut self, copied: Result<Copied, SaveError>) {
        match copied {
            Ok(copied) => {
                self.export_in_progress = false;
                if let Some(Dialog::BlockWrite(dialog)) = self.dialog.take() {
                    dialog.file.remember(&mut self.block_write_histories[0]);
                }
                self.notice(match copied {
                    Copied::Clipboard => "Block copied to the clipboard",
                    Copied::Terminal => "Block sent to the terminal's clipboard",
                });
            }
            Err(error) => self.report_export_failure(error.to_string()),
        }
    }

    pub(super) fn report_export_failure(&mut self, error: impl AsRef<str>) {
        self.export_in_progress = false;
        if let Some(Dialog::BlockWrite(dialog)) = &mut self.dialog {
            dialog.confirming = false;
            dialog.message = Some(escaped_text(error.as_ref()));
        }
    }
}
