use hiewbie::file::PublicationPhase;
use hiewbie_core::formats::FileRange;
use hiewbie_core::{
    ByteSource, FileOffset, MAX_CODE_ROWS, MAX_READ_BYTES, SearchDirection, ViewMode,
};
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};

use super::block::BlockField;
use super::calculator::render_calculator;
use super::hex_view::BYTE_BODY;
use super::pe_header;
use super::save::FileWrite;
use super::search::{SearchDialog, SearchField};
use super::{
    Dialog, EntryColumn, InputDialog, ModeChoice, ModePicker, PromptKind, Ui, escaped_text,
    printable,
};

pub(super) const BASE: Style = Style::new().fg(Color::Gray).bg(Color::Blue);
const ADDRESS: Style = Style::new().fg(Color::Cyan).bg(Color::Blue);
const SELECTED: Style = Style::new().fg(Color::Black).bg(Color::Cyan);
pub(super) const MARK: Style = Style::new().fg(Color::Yellow).bg(Color::Magenta);
const ADDRESS_COLUMNS: usize = 18;
pub(super) const PANEL: Style = Style::new().fg(Color::Black).bg(Color::Gray);
pub(super) const FOCUSED_ROW: Style = Style::new().fg(Color::White).bg(Color::Black);
pub(super) const ERROR_PANEL: Style = Style::new().fg(Color::LightYellow).bg(Color::Red);
pub(super) const ACTIVE_SEARCH_FIELD: Style = Style::new().fg(Color::White).bg(Color::Cyan);
const ACTIVE: Style = Style::new().fg(Color::Black).bg(Color::Yellow);
pub(super) const HEADER: Style = Style::new().fg(Color::Black).bg(Color::Cyan);

/// Redraw the write phase without reading from the active document.
pub(super) fn render_finishing_write(
    frame: &mut Frame<'_>,
    write: FileWrite,
    phase: PublicationPhase,
) {
    let area = frame.area();
    frame.render_widget(Block::default().style(BYTE_BODY), area);
    render_finishing_dialog(frame, area, write, phase);
}

pub(super) fn render_staging(
    frame: &mut Frame<'_>,
    progress: super::staging::Progress,
    canceled: bool,
) {
    use super::staging::Progress;

    let area = frame.area();
    frame.render_widget(Block::default().style(BYTE_BODY), area);
    let (title, cancel_status) = match progress {
        Progress::Checkpoint(..) | Progress::Save(..) => (" Save ", "Canceling save"),
        Progress::Block(..) | Progress::Patch(..) => (" Export ", "Canceling export"),
        Progress::Import(..) => (" Import ", "Canceling block import"),
    };
    let mut lines = if canceled {
        vec![
            Line::raw(cancel_status),
            Line::raw("Waiting for pending file I/O"),
        ]
    } else {
        match progress {
            Progress::Checkpoint(copied, total) => vec![
                Line::raw("Recording recovery checkpoint"),
                Line::raw(format!("{copied} / {total} bytes")),
            ],
            Progress::Save(copied, total) => vec![
                Line::raw(format!("Staged: {copied} bytes")),
                Line::raw(format!("Total: {total} bytes")),
            ],
            Progress::Block(copied, total) => vec![
                Line::raw("Staging block output"),
                Line::raw(format!("{copied}/{total} bytes")),
            ],
            Progress::Patch(stage, processed, total) => vec![
                Line::raw(stage.map_or("Preparing patch", super::patches::stage_name)),
                Line::raw(format!("{processed}/{total} bytes")),
            ],
            Progress::Import(copied, total) => vec![
                Line::raw("Staging block import"),
                Line::raw(format!("{copied}/{total} bytes")),
            ],
        }
    };
    if !canceled {
        lines.push(Line::raw("Esc cancels"));
    }
    render_write_notice(frame, area, title, lines);
}

#[derive(Clone, Copy)]
pub(super) enum FilePreparation {
    Save,
    BlockExport,
    PatchExport,
    ScreenExport,
    ImportReview,
    ImportStart,
    ImportVerify,
}

pub(super) fn render_file_preparation(
    frame: &mut Frame<'_>,
    preparation: FilePreparation,
    canceled: bool,
) {
    use FilePreparation::*;

    let (title, work, cancel) = match preparation {
        Save => (
            " Save ",
            "Checking the save path and metadata",
            "Canceling save",
        ),
        BlockExport => (
            " Export ",
            "Checking the block export path",
            "Canceling block export",
        ),
        PatchExport => (
            " Export ",
            "Checking the patch export path",
            "Canceling patch export",
        ),
        ScreenExport => (
            " Export ",
            "Checking the screen export path",
            "Canceling screen export",
        ),
        ImportReview => (
            " Import ",
            "Checking the block import source",
            "Canceling block import",
        ),
        ImportStart => (
            " Import ",
            "Opening the private import snapshot",
            "Canceling block import",
        ),
        ImportVerify => (
            " Import ",
            "Verifying the block import snapshot",
            "Canceling block import",
        ),
    };
    let lines = if canceled {
        [cancel, "Waiting for pending file I/O"]
    } else {
        [work, "Esc cancels"]
    };
    let area = frame.area();
    frame.render_widget(Block::default().style(BYTE_BODY), area);
    render_write_notice(
        frame,
        area,
        title,
        lines.into_iter().map(Line::raw).collect(),
    );
}

pub(super) fn render_syncing_checkpoint(frame: &mut Frame<'_>, canceled: bool) {
    let area = frame.area();
    frame.render_widget(Block::default().style(BYTE_BODY), area);
    render_checkpoint_sync_dialog(frame, area, canceled);
}

fn render_checkpoint_sync_dialog(frame: &mut Frame<'_>, area: Rect, canceled: bool) {
    let status = if canceled {
        ["Canceling save", "Waiting for checkpoint I/O"]
    } else {
        ["Syncing recovery checkpoint", "Esc cancels"]
    };
    render_write_notice(
        frame,
        area,
        " Save ",
        status.into_iter().map(Line::raw).collect(),
    );
}

fn render_finishing_dialog(
    frame: &mut Frame<'_>,
    area: Rect,
    write: FileWrite,
    phase: PublicationPhase,
) {
    let (title, finishing, after_publish) = match write {
        FileWrite::Replace => (
            " Save ",
            "Finishing file replacement",
            "Published replacement",
        ),
        FileWrite::Copy => (
            " Save ",
            "Finishing recovery copy",
            "Published recovery copy",
        ),
        FileWrite::Block => (
            " Export ",
            "Finishing block export",
            "Published block export",
        ),
        FileWrite::Patch => (
            " Export ",
            "Finishing patch export",
            "Published patch export",
        ),
        FileWrite::Screen => (
            " Export ",
            "Finishing screen export",
            "Published screen export",
        ),
    };
    let lines = match phase {
        PublicationPhase::Preparing => [finishing, "Esc cancels"],
        PublicationPhase::Canceled => [
            match write {
                FileWrite::Replace | FileWrite::Copy => "Canceling save",
                FileWrite::Block | FileWrite::Patch | FileWrite::Screen => "Canceling export",
            },
            "Waiting for pending file I/O",
        ],
        PublicationPhase::Publishing => [finishing, "Esc cannot cancel this phase"],
        PublicationPhase::Published => [
            after_publish,
            match write {
                FileWrite::Replace | FileWrite::Copy => "Verifying saved file",
                FileWrite::Block | FileWrite::Patch | FileWrite::Screen => "Completing export",
            },
        ],
    };
    render_write_notice(
        frame,
        area,
        title,
        lines.into_iter().map(Line::raw).collect(),
    );
}

pub(super) fn render_write_notice(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &'static str,
    lines: Vec<Line<'_>>,
) {
    let surface = draw_dialog(
        frame,
        area,
        54,
        7,
        Line::raw(title),
        PANEL,
        DialogFrame::WithoutClose,
    );
    frame.render_widget(Paragraph::new(lines).style(PANEL), surface.content);
}

fn render_processing(frame: &mut Frame<'_>, area: Rect) {
    let content = draw_dialog(
        frame,
        Rect::new(area.x, area.y, area.width, area.height.saturating_sub(6)),
        29,
        5,
        Line::default(),
        PANEL,
        DialogFrame::WithoutClose,
    )
    .content;
    if content.height != 0 {
        frame.render_widget(
            Paragraph::new("Processing...").centered().style(PANEL),
            content,
        );
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn render(&mut self, frame: &mut Frame<'_>) {
        self.mouse_map.begin(Rect::default());
        self.render_document(frame);
        if let Some(prompt) = &self.screen_export {
            prompt.render(frame, frame.area());
        }
    }

    pub(super) fn render_scan_frame(
        &mut self,
        frame: &mut Frame<'_>,
        background: &ratatui::buffer::Buffer,
    ) {
        let area = frame.area();
        if area == background.area {
            frame.buffer_mut().clone_from(background);
        } else {
            frame.render_widget(Block::default().style(BYTE_BODY), area);
        }
        if area.is_empty() {
            return;
        }
        self.render_document_title(frame, area);
        if area.width < 23 || area.height < 5 {
            return;
        }
        self.render_function_bar(frame, row(area, area.height - 1));
        if self.render_block_validation(frame, area) {
            return;
        }
        if let Some(Dialog::Strings(browser)) = &mut self.dialog {
            browser.render(frame, area, self.editor.strings());
        } else if let Some(Dialog::LogicalSection(section)) = &self.dialog {
            self.render_logical_section(frame, area, section);
        } else {
            render_processing(frame, area);
        }
    }

    fn render_block_validation(&self, frame: &mut Frame<'_>, area: Rect) -> bool {
        let progress = self
            .editor
            .block_fill_position()
            .map(|position| (" Block fill ", position))
            .or_else(|| {
                self.editor
                    .block_transfer_position()
                    .map(|position| (" Block transfer ", position))
            });
        let Some((title, (checked, total))) = progress else {
            return false;
        };
        render_write_notice(
            frame,
            area,
            title,
            vec![
                Line::raw(format!("Checked {checked}/{total} bytes")),
                Line::raw("Esc cancels"),
            ],
        );
        true
    }

    fn render_document_title(&self, frame: &mut Frame<'_>, area: Rect) {
        let hex = self.editor.mode() == ViewMode::Hex;
        let text = self.text_navigation();
        let code = self.editor.mode() == ViewMode::Code;
        let header = format!(" hiewbie {} | {}", env!("CARGO_PKG_VERSION"), self.label);
        let title = row(area, 0);
        let reference_miss = matches!(self.dialog, Some(Dialog::ReferenceMiss));
        let reference_scan = self.editor.is_searching_references() || reference_miss;
        let show_progress = self.editor.is_searching() || reference_scan;
        if hex || text {
            let scan =
                show_progress.then(|| self.scan_position.unwrap_or(self.editor.cursor()).get());
            if hex {
                self.render_hex_title(frame, title, scan);
            } else {
                self.render_text_title(frame, title, scan);
            }
        }
        if show_progress {
            let width = (area.width / 3).min(18);
            let next = self.scan_position.unwrap_or(self.editor.cursor()).get();
            let address = format!("{next:08X}│");
            let address_width = (address.chars().count() as u16).min(area.width - width);
            let title_width = area.width - width - address_width;
            if code && reference_scan {
                self.render_code_title(frame, title, Some(next));
            } else if !hex && !text {
                frame.render_widget(
                    Paragraph::new(header).style(HEADER),
                    Rect::new(area.x, area.y, title_width, 1),
                );
                frame.render_widget(
                    Paragraph::new(address).right_aligned().style(PANEL),
                    Rect::new(area.x + title_width, area.y, address_width, 1),
                );
            }
            let len = self.editor.document().len().max(1);
            let filled = if reference_miss {
                usize::from(width)
            } else {
                (u128::from(next.min(len)) * u128::from(width) / u128::from(len)) as usize
            };
            let bar = format!(
                "{}{}",
                "▓".repeat(filled),
                "░".repeat(usize::from(width) - filled)
            );
            frame.render_widget(
                Paragraph::new(bar).style(PANEL),
                Rect::new(area.right() - width, area.y, width, 1),
            );
        } else if self.editor.mode() == ViewMode::Code {
            self.render_code_title(frame, title, None);
        } else if !hex && !text {
            frame.render_widget(Paragraph::new(header).style(HEADER), title);
        }
    }

    fn render_document(&mut self, frame: &mut Frame<'_>) {
        let area = frame.area();
        if area.width < 23 || area.height < 5 {
            self.clear_dialog_pointer();
        }
        if area.width == 0 || area.height == 0 {
            return;
        }
        let hex = self.editor.mode() == ViewMode::Hex;
        let code = self.editor.mode() == ViewMode::Code;
        let text = self.text_navigation();
        if code
            || ((hex || text) && !self.editor.is_editing())
            || matches!(self.dialog, Some(Dialog::Analysis(_)))
        {
            self.editor.refresh_analysis();
        }
        if text {
            self.prepare_text(area);
        } else {
            self.update_viewport(area);
        }
        frame.render_widget(
            Block::default().style(if hex || text || code { BYTE_BODY } else { BASE }),
            area,
        );
        self.render_document_title(frame, area);

        if area.width < 23 || area.height < 5 {
            if area.height > 1 {
                frame.render_widget(
                    Paragraph::new("Resize: at least 23 x 5").style(BASE),
                    row(area, 1),
                );
            }
            return;
        }

        if hex {
            self.render_hex(
                frame,
                Rect::new(area.x, area.y + 1, area.width, area.height - 2),
                &self.hex_layout(area.width),
            );
        } else if text {
            self.render_text(
                frame,
                Rect::new(area.x, area.y + 1, area.width, area.height - 2),
            );
        } else if code {
            self.render_code(
                frame,
                Rect::new(area.x, area.y + 1, area.width, area.height - 2),
            );
        } else {
            self.render_status_details(frame, row(area, 1));
            self.render_bytes(frame, area);
        }
        if (!hex && !text && !code)
            || self.show_hex_message
            || self
                .editor
                .block_selection()
                .is_some_and(|block| block.is_marking)
        {
            let last = area.height - 2;
            let cursor = self.editor.cursor().get().saturating_sub(self.top);
            let editing_last_row = hex
                && self.editing_caret_visible()
                && cursor / self.bytes_per_row as u64 == u64::from(last - 1);
            let mut message = row(area, last - u16::from(editing_last_row));
            if hex || text || code {
                message.x += 1;
                message.width -= 1;
            }
            self.mouse_map.cover_row(message.y);
            self.render_status_message(frame, message);
        }
        if matches!(self.dialog, Some(Dialog::Calculator)) {
            render_calculator(frame, area, &self.calculator);
        }
        if let Some(Dialog::Analysis(dialog)) = self.dialog.as_ref()
            && dialog.help.is_some()
        {
            self.render_analysis_dialog(frame, area, dialog);
        }
        self.render_text_encoding(frame, area);
        let text_picker = matches!(self.dialog, Some(Dialog::TextEncoding(_)));
        if let Some(help) = self.active_help() {
            render_wide_function_bar(
                frame,
                row(area, area.height - 1),
                &[""; 12],
                &[],
                text_picker,
            );
            help.render(frame, area);
            return;
        }
        self.render_function_bar(frame, row(area, area.height - 1));
        if let Some(save) = &self.save_display {
            use super::SaveDisplay;
            let lines = match save {
                SaveDisplay::CopyPath(path) => {
                    let body = dialog_surface(frame, area, 64, 7, " Save Copy As ", PANEL);
                    if body.height > 0 && body.width > 6 {
                        frame.render_widget(Paragraph::new("File: ").style(PANEL), row(body, 0));
                        let field = Rect::new(body.x + 6, body.y, body.width - 6, 1);
                        render_input_field(frame, field, path, true);
                    }
                    if body.height > 1 {
                        frame.render_widget(
                            Paragraph::new("Enter creates a new file | Esc cancels").style(PANEL),
                            row(body, 1),
                        );
                    }
                    return;
                }
                SaveDisplay::Checkpoint { copied, total } => vec![
                    Line::raw("Recording recovery checkpoint"),
                    Line::raw(format!("{copied} / {total} bytes")),
                    Line::raw("Esc cancels"),
                ],
                SaveDisplay::Staging { copied, total } => vec![
                    Line::raw(format!("Staged: {copied} bytes")),
                    Line::raw(format!("Total: {total} bytes")),
                    Line::raw("Esc cancels"),
                ],
                SaveDisplay::SyncingCheckpoint => {
                    render_checkpoint_sync_dialog(frame, area, false);
                    return;
                }
                SaveDisplay::Finishing(write) => {
                    render_finishing_dialog(frame, area, *write, PublicationPhase::Preparing);
                    return;
                }
                SaveDisplay::DenseChoice { bytes, .. } => vec![
                    Line::raw("Sparse staging is unavailable on this volume."),
                    Line::raw(format!("A dense copy may need {bytes} bytes.")),
                    Line::raw("Y saves a dense copy | Esc cancels"),
                ],
            };
            render_write_notice(frame, area, " Save ", lines);
            return;
        }
        if self.render_block_validation(frame, area) {
            return;
        }
        if self.editor.is_searching() {
            render_processing(frame, area);
        }
        if let Some(Dialog::Strings(browser)) = &mut self.dialog {
            browser.render(frame, area, self.editor.strings());
            return;
        }
        if let Some(Dialog::PeChecksum(dialog)) = &mut self.dialog {
            dialog.render(
                frame,
                area,
                self.editor.is_read_only(),
                self.editor.document().len(),
            );
            return;
        }
        if let Some(Dialog::Patches(browser)) = &mut self.dialog {
            browser.render(frame, area);
            return;
        }
        if let Some(Dialog::CursorOffsets(picker)) = &mut self.dialog {
            picker.render(frame, area, &mut self.editor);
            return;
        }
        if let Some(Dialog::Mode(picker)) = &mut self.dialog {
            render_mode_picker(frame, area, picker);
            return;
        }
        if let Some(Dialog::BlockWrite(dialog)) = &mut self.dialog {
            if !self.export_in_progress {
                dialog.render(frame, area);
            }
            return;
        }
        if let Some(Dialog::Extensions(picker)) = &mut self.dialog {
            picker.render(frame, area, &self.extensions);
            return;
        }
        match self.dialog.as_ref() {
            Some(Dialog::Input(input)) => render_prompt(frame, area, input),
            Some(Dialog::BlockTransfer(confirmation)) => {
                let body = dialog_surface_with_bottom_title(
                    frame,
                    area,
                    48,
                    5,
                    Line::from(" (Y)es or (N)o ? ").centered(),
                    ERROR_PANEL,
                );
                let message = confirmation.message();
                let inset = body.width.saturating_sub(message.len() as u16) / 2;
                let message_area =
                    Rect::new(body.x + inset, body.y, body.width - inset, body.height);
                frame.render_widget(Paragraph::new(message).style(ERROR_PANEL), message_area);
            }
            Some(Dialog::Resize(confirmation)) => {
                let body = dialog_surface(frame, area, 52, 6, confirmation.title, PANEL);
                if body.height > 0 {
                    frame.render_widget(
                        Paragraph::new(confirmation.detail.as_str())
                            .centered()
                            .style(PANEL),
                        row(body, 0),
                    );
                }
                if body.height > 1 {
                    frame.render_widget(
                        Paragraph::new("Enter stages | Esc cancels")
                            .centered()
                            .style(PANEL),
                        row(body, 1),
                    );
                }
            }
            Some(Dialog::Assembly(input)) => {
                super::assembly::render_assembly(frame, area, input, self.assembly_select)
            }
            Some(Dialog::Search(search)) => render_search(frame, area, search),
            Some(Dialog::BlockRead(form)) => {
                form.render(
                    frame,
                    area,
                    self.import_in_progress.then_some(&self.message),
                );
            }
            Some(Dialog::Fill(input)) => super::fill::render_fill(frame, area, input),
            Some(Dialog::SearchNotice(message)) => render_search_notice(frame, area, message),
            Some(Dialog::ReferenceMiss) => render_search_notice(frame, area, "Target not found"),
            Some(Dialog::Integer(input)) => input.render(frame, area),
            Some(Dialog::IntegerChoice(index)) => {
                super::integer_edit::render_choices(frame, area, *index)
            }
            Some(Dialog::LineFeed(selected)) => {
                super::text_view::render_line_feed(frame, area, *selected)
            }
            Some(Dialog::Analysis(dialog)) => self.render_analysis_dialog(frame, area, dialog),
            Some(Dialog::LogicalSection(section)) => {
                self.render_logical_section(frame, area, section)
            }
            Some(
                Dialog::Calculator
                | Dialog::Help(_)
                | Dialog::Strings(_)
                | Dialog::Patches(_)
                | Dialog::PeChecksum(_)
                | Dialog::Mode(_)
                | Dialog::CursorOffsets(_)
                | Dialog::BlockWrite(_)
                | Dialog::TextEncoding(_)
                | Dialog::Extensions(_),
            )
            | None => {}
        }
    }

    fn render_status_details(&self, frame: &mut Frame<'_>, area: Rect) {
        let mode = match self.editor.mode() {
            ViewMode::Hex => "HEX",
            ViewMode::Text => "TEXT",
            ViewMode::Code => "CODE",
        };
        let state = if self.reopen_required {
            "REOPEN"
        } else if self.editor.is_editing() {
            "EDIT"
        } else {
            "VIEW"
        };
        let capability = if self.editor.is_read_only() {
            "RO"
        } else {
            "RW"
        };
        let dirty = if self.editor.document().is_dirty() {
            "DIRTY"
        } else {
            "CLEAN"
        };
        let entry = if self.editor.is_editing() {
            match self.entry_column {
                EntryColumn::Hex => " HEX ENTRY",
                EntryColumn::Ascii => " ASCII ENTRY",
            }
        } else {
            ""
        };
        let status = format!(
            "{:016X} / {:016X}  {mode} {state} {capability} {dirty}{entry}",
            self.editor.cursor().get(),
            self.editor.document().len()
        );
        frame.render_widget(Paragraph::new(status).style(ADDRESS), area);
    }

    fn render_status_message(&self, frame: &mut Frame<'_>, area: Rect) {
        let mut message = area;
        if let Some(block) = self
            .editor
            .block_selection()
            .filter(|block| block.is_marking)
        {
            let counter = format!("{:08X}/{}", block.range.len, block.range.len);
            let width = (counter.len() as u16).min(area.width);
            message.width = area.width - width;
            frame.render_widget(
                Paragraph::new(counter).style(MARK),
                Rect::new(area.x + message.width, area.y, width, 1),
            );
        }
        frame.render_widget(
            Paragraph::new(self.message.as_str()).style(BASE.fg(Color::Yellow)),
            message,
        );
    }

    fn update_viewport(&mut self, area: Rect) {
        if self.editor.mode() == ViewMode::Code {
            self.bytes_per_row = 1;
            self.visible_rows = usize::from(area.height.saturating_sub(2)).clamp(1, MAX_CODE_ROWS);
            return;
        }
        self.bytes_per_row = match self.editor.mode() {
            ViewMode::Text => (area.width as usize).saturating_sub(18).clamp(1, 256),
            ViewMode::Hex => self.hex_layout(area.width).bytes_per_row,
            ViewMode::Code => 1,
        };
        let frame_rows = if self.editor.mode() == ViewMode::Hex {
            2
        } else {
            4
        };
        self.visible_rows = (area.height.saturating_sub(frame_rows) as usize)
            .min(MAX_READ_BYTES / self.bytes_per_row)
            .max(1);
        let per_row = self.bytes_per_row as u64;
        if !self.hex_unaligned || self.editor.mode() != ViewMode::Hex {
            self.top = self.top / per_row * per_row;
        }
        let cursor = self.editor.cursor().get();
        if cursor < self.top {
            let rows = (self.top - cursor).div_ceil(per_row);
            self.top = self.top.saturating_sub(rows.saturating_mul(per_row));
        } else {
            let cursor_row = (cursor - self.top) / per_row;
            let rows = cursor_row.saturating_sub(self.visible_rows as u64 - 1);
            self.top += rows * per_row;
        }
    }

    pub(super) fn render_bytes(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let body = Rect::new(area.x, area.y + 2, area.width, area.height - 4);
        self.mouse_map.begin(body);
        if self.reopen_required {
            frame.render_widget(
                Paragraph::new("<file was replaced; exit and reopen to verify its saved state>")
                    .style(BASE),
                body,
            );
            return;
        }
        if self.editor.document().is_empty() {
            frame.render_widget(
                Paragraph::new("<empty file - overwrite requires existing bytes>").style(BASE),
                body,
            );
            return;
        }
        let remaining = self.editor.document().len().saturating_sub(self.top);
        let wanted = (self.visible_rows * self.bytes_per_row).min(MAX_READ_BYTES);
        let count = remaining.min(wanted as u64) as usize;
        let mut bytes = vec![0; count];
        let count = match self
            .editor
            .document_mut()
            .read_at(FileOffset::new(self.top), &mut bytes)
        {
            Ok(count) => count,
            Err(error) => {
                self.notice_view_error(format!("Read failed: {error}"));
                frame.render_widget(Paragraph::new("<bytes unavailable>").style(BASE), body);
                return;
            }
        };
        if self.editing_caret_visible() {
            let relative = self.editor.cursor().get().saturating_sub(self.top);
            if relative < count as u64 {
                let index = relative as usize % self.bytes_per_row;
                let row = relative as usize / self.bytes_per_row;
                let column = match (self.editor.mode(), self.entry_column) {
                    (ViewMode::Text, _) => ADDRESS_COLUMNS + index,
                    (_, EntryColumn::Ascii) => ascii_column(self.bytes_per_row) + index,
                    (_, EntryColumn::Hex) => {
                        hex_column(index) + usize::from(self.hex_caret_on_low_digit())
                    }
                };
                set_body_caret(frame, body, column, row);
            }
        }
        let mut lines = Vec::new();
        let text = self.editor.mode() == ViewMode::Text;
        for (row_index, bytes) in bytes[..count].chunks(self.bytes_per_row).enumerate() {
            let offset = self.top + (row_index * self.bytes_per_row) as u64;
            for index in 0..bytes.len() {
                let position = FileOffset::new(offset + index as u64);
                let character = if text {
                    ADDRESS_COLUMNS
                } else {
                    ascii_column(self.bytes_per_row)
                } + index;
                self.mouse_map.add(
                    row_index,
                    character..character + 1,
                    position,
                    Some(EntryColumn::Ascii),
                );
                if !text {
                    let column = hex_column(index);
                    self.mouse_map.add(
                        row_index,
                        column..column + 2,
                        position,
                        Some(EntryColumn::Hex),
                    );
                }
            }
            lines.push(self.byte_line(offset, bytes));
        }
        frame.render_widget(Paragraph::new(lines).style(BASE), body);
    }

    fn byte_line(&self, offset: u64, bytes: &[u8]) -> Line<'static> {
        let mut spans = vec![Span::styled(format!("{offset:016X}  "), ADDRESS)];
        let block = self
            .editor
            .block_selection()
            .map(|selection| selection.range);
        if matches!(self.editor.mode(), ViewMode::Hex | ViewMode::Code) {
            for index in 0..self.bytes_per_row {
                if index > 0 && index % 2 == 0 {
                    spans.push(Span::raw(" "));
                }
                let position = offset.checked_add(index as u64);
                let current = position == Some(self.editor.cursor().get());
                let text = match bytes.get(index) {
                    Some(byte) => format_hex_byte(*byte, self.pending_nibble.filter(|_| current)),
                    None => "  ".into(),
                };
                let style = if current && index < bytes.len() {
                    if self.editor.is_editing() && self.entry_column == EntryColumn::Hex {
                        ACTIVE
                    } else {
                        SELECTED
                    }
                } else {
                    BASE
                };
                let style = if current || index >= bytes.len() {
                    style
                } else {
                    block_style(block, position, style)
                };
                spans.push(Span::styled(text, style));
            }
            spans.push(Span::raw("  "));
        }
        for (index, byte) in bytes.iter().enumerate() {
            let position = offset.checked_add(index as u64);
            let current = position == Some(self.editor.cursor().get());
            let style = if current {
                if self.editor.is_editing() && self.entry_column == EntryColumn::Ascii {
                    ACTIVE
                } else {
                    SELECTED
                }
            } else {
                BASE
            };
            let style = if current {
                style
            } else {
                block_style(block, position, style)
            };
            spans.push(Span::styled(printable(*byte).to_string(), style));
        }
        Line::from(spans)
    }

    fn render_function_bar(&self, frame: &mut Frame<'_>, area: Rect) {
        if matches!(self.dialog, Some(Dialog::CursorOffsets(_))) {
            render_full_function_bar(frame, area, &[""; 12], &[]);
            return;
        }
        if let Some(Dialog::Analysis(dialog)) = self.dialog.as_ref()
            && self.editor.executable().is_some_and(pe_header::is_pe)
        {
            let slots: Option<(&[&str], &[usize])> = match dialog.page {
                super::AnalysisPage::Overview => {
                    Some((&pe_header::SUMMARY_LABELS, pe_header::SUMMARY_UNAVAILABLE))
                }
                super::AnalysisPage::Regions => {
                    Some((&pe_header::SECTION_LABELS, pe_header::SECTION_UNAVAILABLE))
                }
                _ => None,
            };
            if let Some((labels, disabled)) = slots {
                render_function_slots(frame, area, labels, disabled);
                return;
            }
        }
        if matches!(self.dialog, Some(Dialog::Calculator)) {
            let mut labels = [""; 12];
            labels[0] = "Help";
            render_full_function_bar(frame, area, &labels, &[]);
            return;
        }
        if let Some(Dialog::Strings(browser)) = self.dialog.as_ref() {
            render_full_function_bar(
                frame,
                area,
                &browser.function_labels(self.editor.strings()),
                &[10],
            );
            return;
        }
        if matches!(self.dialog, Some(Dialog::Patches(_))) {
            let mut labels = [""; 12];
            if !self.patch_export_in_progress {
                labels[0] = "Help";
                labels[1] = "Export";
            }
            render_full_function_bar(frame, area, &labels, &[]);
            return;
        }
        if let Some(Dialog::Assembly(input)) = self.dialog.as_ref() {
            render_full_function_bar(frame, area, &input.function_labels(), &[]);
            return;
        }
        if let Some(Dialog::Integer(input)) = self.dialog.as_ref() {
            let mut labels = [""; 12];
            labels[0] = "Help";
            if input.is_bits() {
                labels[1] = "Not";
                labels[2] = "Undo";
            }
            labels[8] = "Update";
            render_full_function_bar(frame, area, &labels, &[]);
            return;
        }
        if matches!(self.dialog, Some(Dialog::IntegerChoice(_))) {
            render_full_function_bar(frame, area, &[""; 12], &[]);
            return;
        }
        if let Some(Dialog::TextEncoding(picker)) = self.dialog.as_ref() {
            let (labels, disabled) = self.text_encoding_labels(picker);
            render_wide_function_bar(frame, area, &labels, &disabled, true);
            return;
        }
        if let Some(Dialog::BlockWrite(dialog)) = self.dialog.as_ref()
            && !self.export_in_progress
        {
            let mut labels = [""; 10];
            if dialog.focus == BlockField::File {
                labels[8] = "Files";
            }
            render_function_slots(frame, area, &labels, &[9]);
            return;
        }
        let labels = if self.editor.is_searching()
            || self.editor.block_fill_position().is_some()
            || self.editor.block_transfer_position().is_some()
        {
            Some([""; 10])
        } else {
            match self.dialog.as_ref() {
                Some(Dialog::Extensions(_)) => Some([""; 10]),
                Some(Dialog::Mode(_)) => {
                    Some(["Text", "Hex", "Decode", "Next", "", "", "", "", "", ""])
                }
                Some(Dialog::LineFeed(_)) => {
                    Some(["CR/LF", "CR", "LF", "NULL", "", "Next", "", "", "", ""])
                }
                Some(Dialog::Fill(input)) => Some(input.function_labels()),
                Some(Dialog::Search(_)) => {
                    Some(["Help", "Direct", "", "Area", "GoLast", "", "", "", "", ""])
                }
                Some(Dialog::Analysis(dialog))
                    if dialog.page == super::AnalysisPage::Overview
                        && self
                            .editor
                            .executable()
                            .is_some_and(|image| image.ne.is_some()) =>
                {
                    Some(["", "", "", "GoHdr", "Entry", "SegTbl", "", "", "", ""])
                }
                Some(Dialog::Analysis(dialog))
                    if dialog.page == super::AnalysisPage::Overview
                        && self
                            .editor
                            .executable()
                            .is_some_and(|image| image.netware.is_some()) =>
                {
                    Some(["", "", "", "", "Entry", "Exit", "", "", "", ""])
                }
                Some(Dialog::Analysis(dialog)) if dialog.page == super::AnalysisPage::Overview => {
                    self.editor
                        .executable()
                        .and_then(|image| image.dos)
                        .map(|dos| {
                            [
                                "",
                                if dos.overlay.is_some() { "GoOvr" } else { "" },
                                "",
                                if dos.load.len != 0 { "Image" } else { "" },
                                "Entry",
                                if dos.newer_header.is_some() {
                                    "NewExe"
                                } else {
                                    ""
                                },
                                "",
                                "",
                                "",
                                "GoHdr",
                            ]
                        })
                }
                Some(
                    Dialog::SearchNotice(_)
                    | Dialog::ReferenceMiss
                    | Dialog::Resize(_)
                    | Dialog::BlockRead(_)
                    | Dialog::BlockTransfer(_),
                ) => Some([""; 10]),
                Some(Dialog::Input(input)) if input.kind == PromptKind::Goto => Some([""; 10]),
                _ => None,
            }
        };
        if let Some(labels) = labels {
            render_function_slots(frame, area, &labels, &[]);
            return;
        }
        let contextual = if self.reopen_required {
            Some(" File replaced | Esc exits | Reopen before further edits ")
        } else if self.export_in_progress {
            Some(" Staging block output | Esc cancel ")
        } else {
            match self.dialog.as_ref() {
                Some(Dialog::Analysis(dialog)) if dialog.page == super::AnalysisPage::Profiles => {
                    Some(
                        " 0..6 / Arrows select | Enter apply | L/B/E endian | R raw | V base | Esc ",
                    )
                }
                Some(Dialog::Analysis(dialog)) if dialog.page.is_symbols() => {
                    Some(" F7 imports | F9 exports | N symbols | Enter target | R record | Esc ")
                }
                Some(Dialog::Analysis(_)) => {
                    Some(" F5 entry | F6 regions | F7 imports | F9 exports | N symbols | Esc ")
                }
                Some(Dialog::Input(input)) if input.kind == PromptKind::DisplayBase => {
                    Some(" Enter apply | Ctrl+F5 zero here | Ctrl+U clear | Esc cancel ")
                }
                Some(Dialog::Input(input)) if input.kind == PromptKind::RawBase => {
                    Some(" Enter sets raw base | Ctrl+U clear | Esc cancel ")
                }
                _ => None,
            }
        };
        if let Some(text) = contextual {
            frame.render_widget(Paragraph::new(text).style(HEADER), area);
            return;
        }
        let is_code = self.editor.mode() == ViewMode::Code;
        if is_code || self.editor.mode() == ViewMode::Hex {
            let (labels, disabled): ([_; 12], &[_]) = if self.editor.is_editing() {
                (
                    [
                        "Help",
                        if is_code { "Asm" } else { "" },
                        "Undo",
                        "Byte",
                        "Word",
                        "Dword",
                        "Crypt",
                        "Xor",
                        "Update",
                        "Trunc",
                        "",
                        "",
                    ],
                    if is_code
                        && self.editor.decode_context().endian
                            == hiewbie_core::formats::Endian::Little
                        && self.editor.decode_context().mode.is_some_and(|mode| {
                            mode.is_x86() || mode == hiewbie_core::instructions::DecodeMode::Aarch64
                        })
                    {
                        &[4, 5, 6, 7, 8]
                    } else {
                        &[2, 4, 5, 6, 7, 8]
                    },
                )
            } else {
                (
                    [
                        "Help",
                        "PutBlk",
                        "Edit",
                        "Mode",
                        "Goto",
                        if is_code { "Refer" } else { "DatRef" },
                        "Search",
                        "Header",
                        "Files",
                        "Quit",
                        "Hem",
                        "Names",
                    ],
                    if self
                        .editor
                        .decode_context()
                        .mode
                        .is_some_and(|mode| mode.is_x86())
                        && !self.editor.document().is_empty()
                    {
                        &[11, 12]
                    } else {
                        &[6, 11, 12]
                    },
                )
            };
            if self.editor.is_editing() && !is_code {
                let disabled: Vec<_> = disabled
                    .iter()
                    .copied()
                    .filter(|slot| !(4..=6).contains(slot))
                    .collect();
                render_full_function_bar(frame, area, &labels, &disabled);
            } else {
                render_full_function_bar(frame, area, &labels, disabled);
            }
            return;
        }
        if self.text_navigation() {
            let labels = [
                "Help",
                self.text_wrap_label(),
                "",
                "Mode",
                "Goto",
                "LnFeed",
                "Search",
                "Table",
                "Files",
                "Quit",
                "Hem",
                "",
            ];
            render_full_function_bar(frame, area, &labels, &[]);
            return;
        }
        let labels = if self.editor.is_editing() {
            [
                "Help", "Asm-", "Rest", "--", "--", "--", "--", "--", "Save", "Trunc-",
            ]
        } else {
            let put = if self.editor.mode() != ViewMode::Text
                && self
                    .editor
                    .block_selection()
                    .is_some_and(|block| !block.is_marking)
            {
                "PutBlk"
            } else {
                "--"
            };
            [
                "Help", put, "Edit", "Mode", "Goto", "Refs-", "Search", "Header", "Files", "--",
            ]
        };
        render_function_slots(frame, area, &labels, &[]);
    }
}

pub(super) fn render_full_function_bar(
    frame: &mut Frame<'_>,
    area: Rect,
    labels: &[&str; 12],
    disabled: &[usize],
) {
    render_wide_function_bar(frame, area, labels, disabled, false);
}

fn render_wide_function_bar(
    frame: &mut Frame<'_>,
    area: Rect,
    labels: &[&str; 12],
    disabled: &[usize],
    gray_inactive: bool,
) {
    let slots = (area.width / 8).clamp(10, 12);
    render_function_slot_colors(
        frame,
        area,
        &labels[..usize::from(slots)],
        disabled,
        gray_inactive,
    );
    let tail = area.width.saturating_sub(slots * 8);
    if tail != 0 {
        let tail_style = if gray_inactive {
            FOCUSED_ROW.fg(Color::Gray)
        } else {
            FOCUSED_ROW
        };
        frame.render_widget(
            Paragraph::new("▒".repeat(usize::from(tail))).style(tail_style),
            Rect::new(area.right() - tail, area.y, tail, 1),
        );
    }
}

fn render_function_slots(frame: &mut Frame<'_>, area: Rect, labels: &[&str], disabled: &[usize]) {
    render_function_slot_colors(frame, area, labels, disabled, false);
}

fn render_function_slot_colors(
    frame: &mut Frame<'_>,
    area: Rect,
    labels: &[&str],
    disabled: &[usize],
    gray_inactive: bool,
) {
    let mut spans = Vec::with_capacity(labels.len() * 2);
    for (index, label) in labels.iter().enumerate() {
        spans.push(Span::styled(
            format!("{:>2}", index + 1),
            Style::new().fg(Color::Gray).bg(Color::Black),
        ));
        let disabled = disabled.contains(&(index + 1));
        let style = if gray_inactive && (label.is_empty() || disabled) {
            HEADER.fg(Color::Gray)
        } else if label.contains('-') || disabled {
            HEADER.fg(Color::DarkGray)
        } else {
            HEADER
        };
        spans.push(Span::styled(format!("{label:<6}"), style));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)).style(HEADER), area);
}

fn hex_column(index: usize) -> usize {
    ADDRESS_COLUMNS + index * 2 + index / 2
}

fn ascii_column(bytes_per_row: usize) -> usize {
    ADDRESS_COLUMNS + bytes_per_row * 2 + (bytes_per_row - 1) / 2 + 2
}

pub(super) fn set_body_caret(frame: &mut Frame<'_>, area: Rect, column: usize, row: usize) {
    if column < usize::from(area.width) && row < usize::from(area.height) {
        frame.set_cursor_position((area.x + column as u16, area.y + row as u16));
    }
}

fn block_style(block: Option<FileRange>, position: Option<u64>, fallback: Style) -> Style {
    match (block, position) {
        (Some(range), Some(position)) if range.contains(FileOffset::new(position)) => MARK,
        _ => fallback,
    }
}

fn format_hex_byte(byte: u8, pending: Option<u8>) -> String {
    match pending {
        Some(high) => format!("{high:X}_"),
        None => format!("{byte:02X}"),
    }
}

pub(super) fn row(area: Rect, relative_y: u16) -> Rect {
    Rect::new(area.x, area.y.saturating_add(relative_y), area.width, 1)
}

pub(super) fn popup(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

/// Draw an inset double frame with a shadow two columns right and one row down. Keep the
/// function bar outside the surface, including on cramped terminals.
pub(super) fn dialog_surface<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: impl Into<Line<'a>>,
    style: Style,
) -> Rect {
    dialog_surface_layout(frame, area, width, height, title, style).content
}

pub(super) struct DialogSurface {
    pub(super) content: Rect,
    pub(super) close: Rect,
}

pub(super) fn dialog_surface_layout<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: impl Into<Line<'a>>,
    style: Style,
) -> DialogSurface {
    draw_dialog(
        frame,
        area,
        width,
        height,
        title.into(),
        style,
        DialogFrame::Default,
    )
}

pub(super) fn dialog_surface_with_tinted_shadow<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: impl Into<Line<'a>>,
    style: Style,
) -> DialogSurface {
    draw_dialog(
        frame,
        area,
        width,
        height,
        title.into(),
        style,
        DialogFrame::TintedShadow,
    )
}

pub(super) fn dialog_surface_with_bottom_title<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: impl Into<Line<'a>>,
    style: Style,
) -> Rect {
    draw_dialog(
        frame,
        area,
        width,
        height,
        title.into(),
        style,
        DialogFrame::BottomTitle,
    )
    .content
}

pub(super) fn byte_chart_surface<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    title: Line<'a>,
    color_label: Line<'a>,
) -> DialogSurface {
    draw_dialog(
        frame,
        area,
        58,
        21,
        title,
        PANEL,
        DialogFrame::ByteChart(color_label),
    )
}

pub(super) fn text_table_surface<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    height: u16,
    title: Line<'a>,
) -> DialogSurface {
    let center = Rect::new(
        area.x,
        area.y.saturating_add(1),
        area.width,
        area.height.saturating_sub(1),
    );
    draw_dialog(
        frame,
        center,
        26,
        height,
        title,
        HEADER,
        DialogFrame::TextTable,
    )
}

enum DialogFrame<'a> {
    Default,
    LowerCenter,
    BottomTitle,
    WithoutClose,
    TintedShadow,
    TextTable,
    ByteChart(Line<'a>),
}

pub(super) fn centered_offset_menu(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: Line<'_>,
) -> Rect {
    draw_dialog(
        frame,
        area,
        width,
        height,
        title,
        HEADER,
        DialogFrame::LowerCenter,
    )
    .content
}

fn draw_dialog<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: Line<'a>,
    style: Style,
    frame_style: DialogFrame<'a>,
) -> DialogSurface {
    let available = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
    let mut surface = popup(area, width, height.min(available.height));
    // The mode and Search frames use the middle screen row as their anchor.
    if matches!(frame_style, DialogFrame::LowerCenter)
        && !(area.height - surface.height).is_multiple_of(2)
        && surface.bottom() < available.bottom()
    {
        surface.y += 1;
    }
    let shadow = Rect::new(
        surface.x.saturating_add(2),
        surface.y.saturating_add(1),
        surface.width,
        surface.height,
    )
    .intersection(available);
    if !matches!(
        frame_style,
        DialogFrame::TintedShadow | DialogFrame::TextTable | DialogFrame::ByteChart(_)
    ) {
        frame.render_widget(Clear, shadow);
    }
    let shadow_style = Style::new().bg(Color::Black);
    let shadow_style = if matches!(frame_style, DialogFrame::TextTable) {
        shadow_style.fg(Color::Cyan)
    } else {
        shadow_style
    };
    frame.render_widget(Block::default().style(shadow_style), shadow);
    frame.render_widget(Clear, surface);
    frame.render_widget(Block::default().style(style), surface);
    let close = if !matches!(frame_style, DialogFrame::WithoutClose)
        && surface.width >= 3
        && surface.height >= 5
    {
        let close = Rect::new(surface.right() - 3, surface.y, 3, 1);
        frame.render_widget(
            Paragraph::new("[x]").style(style.fg(Color::DarkGray)),
            close,
        );
        close
    } else {
        Rect::default()
    };

    let inset = surface.inner(Margin::new(
        if surface.width >= 27
            || (surface.width >= 6
                && matches!(
                    frame_style,
                    DialogFrame::TintedShadow | DialogFrame::TextTable | DialogFrame::LowerCenter
                ))
        {
            2
        } else {
            1
        },
        u16::from(surface.height >= 5),
    ));
    let border = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .style(style);
    let border = match frame_style {
        DialogFrame::BottomTitle => border.title_bottom(title),
        DialogFrame::ByteChart(bottom) => border.title(title).title_bottom(bottom),
        _ => border.title(title),
    };
    let content = border.inner(inset);
    frame.render_widget(border, inset);
    DialogSurface { content, close }
}

fn render_mode_picker(frame: &mut Frame<'_>, area: Rect, picker: &mut ModePicker) {
    let surface = draw_dialog(
        frame,
        area,
        29,
        7,
        Line::from(" Select mode ").centered(),
        HEADER,
        DialogFrame::LowerCenter,
    );
    let content = surface.content.inner(Margin::new(1, 0));
    let selected: usize = match picker.selected {
        ModeChoice::Text => 0,
        ModeChoice::Hex => 1,
        ModeChoice::Code => 2,
    };
    let height = usize::from(content.height);
    let first = selected.saturating_sub(height.saturating_sub(1));
    picker
        .pointer
        .frame(content, first, ModeChoice::ALL.len(), surface.close);
    for (line, label) in ["Text", "Hex", "Decode"]
        .iter()
        .enumerate()
        .skip(first)
        .take(height)
    {
        let style = if line == selected {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        let label_column = content.width.saturating_sub(5) / 2;
        frame.render_widget(
            Paragraph::new(format!(
                "{:width$}{label}",
                "",
                width = usize::from(label_column)
            ))
            .style(style),
            row(content, (line - first) as u16),
        );
    }
}

fn render_prompt(frame: &mut Frame<'_>, area: Rect, input: &InputDialog) {
    if input.kind == PromptKind::Goto {
        let field = Rect::new(
            area.x + 1,
            area.y + 1,
            area.width.saturating_sub(1).min(24),
            1,
        );
        render_patterned_field(
            frame,
            field,
            &input.input,
            BASE.fg(Color::LightYellow),
            true,
        );
        if let Some(error) = input.error.as_deref() {
            frame.render_widget(Paragraph::new(error).style(PANEL), row(area, 2));
        }
        return;
    }
    let (width, title, label, hint) = match input.kind {
        PromptKind::Insert => (
            66,
            " Insert ",
            " Count ",
            "Hex count and optional fill byte (00).",
        ),
        PromptKind::DisplayBase => (50, " Base ", " Base ", "Signed hex or *address at cursor"),
        PromptKind::RawBase => (
            66,
            " Raw virtual base ",
            " Base ",
            "Absolute hexadecimal or decimal with suffix t.",
        ),
        PromptKind::Goto => unreachable!(),
    };
    let content = dialog_surface(frame, area, width, 7, title, PANEL);
    if content.width <= label.len() as u16 || content.height == 0 {
        return;
    }
    let label_width = label.len() as u16;
    frame.render_widget(Paragraph::new(label).style(PANEL), row(content, 0));
    let field = Rect::new(
        content.x + label_width,
        content.y,
        content.width - label_width,
        1,
    );
    if input.kind == PromptKind::DisplayBase {
        render_patterned_field(frame, field, &input.input, ACTIVE_SEARCH_FIELD, true);
    } else {
        render_input_field(frame, field, &input.input, true);
    }
    if content.height > 1 {
        frame.render_widget(
            Paragraph::new(input.error.as_deref().unwrap_or(hint)).style(PANEL),
            row(content, 1),
        );
    }
}

pub(super) fn render_input_field(frame: &mut Frame<'_>, field: Rect, input: &str, active: bool) {
    if field.width == 0 {
        return;
    }
    let entry = escaped_text(input);
    let tail = visible_tail(&entry, field.width.saturating_sub(u16::from(active)));
    let style = if active { SELECTED } else { PANEL };
    frame.render_widget(Paragraph::new(tail).style(style), field);
    if active {
        frame.set_cursor_position((field.x + Span::raw(tail).width() as u16, field.y));
    }
}

pub(super) fn render_search_notice(frame: &mut Frame<'_>, area: Rect, message: &str) {
    let content = dialog_surface(frame, area, 48, 5, "", ERROR_PANEL);
    let offset = content.height.saturating_sub(1) / 2;
    frame.render_widget(
        Paragraph::new(message).centered().style(ERROR_PANEL),
        row(content, offset),
    );
}

fn render_search(frame: &mut Frame<'_>, area: Rect, search: &SearchDialog) {
    let direction = match search.direction {
        SearchDirection::Forward => "Forward",
        SearchDirection::Backward => "Backward",
    };
    let panel = PANEL;
    let title = {
        let scope = if search.scope.is_some() {
            "Block"
        } else {
            "File"
        };
        let case = match search.field {
            SearchField::Text => "noCase",
            SearchField::Hex => "Case  ",
        };
        format!("══[{direction} •{scope} •{case}•Even]")
    };
    let content = draw_dialog(
        frame,
        area,
        75,
        7,
        title.into(),
        panel,
        DialogFrame::LowerCenter,
    )
    .content;

    let alternate = search
        .alternate_input()
        .unwrap_or_else(|_| "<unavailable>".into());
    let active_input = search.input();
    let hex_row = if content.height >= 3 { 2 } else { 1 };
    for (index, field, label) in [
        (0, SearchField::Text, " ASCII: "),
        (hex_row, SearchField::Hex, "   Hex: "),
    ] {
        if index >= content.height {
            break;
        }
        let active = field == search.field;
        let input = if active {
            active_input.as_ref()
        } else {
            &alternate
        };
        let label_width = label.len() as u16;
        frame.render_widget(Paragraph::new(label).style(panel), row(content, index));
        let preferred_width = match field {
            SearchField::Text => 20,
            SearchField::Hex => 60,
        };
        let width = content
            .width
            .saturating_sub(label_width + 1)
            .min(preferred_width);
        let field = Rect::new(content.x + label_width, content.y + index, width, 1);
        let style = if active { ACTIVE_SEARCH_FIELD } else { PANEL };
        render_patterned_field(frame, field, input, style, active);
    }

    if let Some(error) = search.error.as_deref().filter(|_| content.height >= 3) {
        frame.render_widget(Paragraph::new(error).style(panel), row(content, 1));
    }
}

pub(super) fn render_patterned_field(
    frame: &mut Frame<'_>,
    field: Rect,
    input: &str,
    style: Style,
    active: bool,
) {
    if field.width == 0 {
        return;
    }
    let entry = escaped_text(input);
    let tail = visible_tail(&entry, field.width.saturating_sub(u16::from(active)));
    let width = Span::raw(tail).width() as u16;
    let fill = "░".repeat(usize::from(field.width - width));
    frame.render_widget(
        Paragraph::new(Line::from(vec![Span::raw(tail), Span::raw(fill)])).style(style),
        field,
    );
    if active {
        frame.set_cursor_position((field.x + width, field.y));
    }
}

fn visible_tail(input: &str, columns: u16) -> &str {
    let mut available = usize::from(columns);
    let mut start = input.len();
    for (index, character) in input.char_indices().rev() {
        let mut utf8 = [0; 4];
        let width = Span::raw(character.encode_utf8(&mut utf8) as &str).width();
        let Some(remaining) = available.checked_sub(width) else {
            break;
        };
        available = remaining;
        start = index;
    }
    &input[start..]
}

pub(super) fn dos_style(color: u8) -> Style {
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
    Style::new()
        .fg(palette[usize::from(color & 0xf)])
        .bg(palette[usize::from(color >> 4)])
}
