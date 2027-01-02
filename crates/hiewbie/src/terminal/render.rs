use hiewbie::file::PublicationPhase;
use hiewbie_core::formats::{BinaryFormat, FileRange};
use hiewbie_core::{
    ByteSource, FileOffset, MAX_CODE_ROWS, MAX_READ_BYTES, SearchDirection, ViewMode,
};
use ratatui::Frame;
use ratatui::crossterm::event::KeyModifiers;
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};

use super::calculator::render_calculator;
use super::hex_view::BYTE_BODY;
use super::modal_keys::{self, Bar};
use super::mouse::set_progress_close;
use super::save::FileWrite;
use super::search::{SearchDialog, SearchField};
use super::{
    Dialog, EntryColumn, InputDialog, ModeChoice, ModePicker, PromptKind, SaveFeedback, Ui,
    escaped_text, printable,
};
use hiewbie_core::listing::wide_display_address;

pub(super) const BASE: Style = Style::new().fg(Color::Gray).bg(Color::Blue);
const ADDRESS: Style = Style::new().fg(Color::Cyan).bg(Color::Blue);
pub(super) const SELECTED: Style = Style::new().fg(Color::Black).bg(Color::Cyan);
pub(super) const MARK: Style = Style::new().fg(Color::LightYellow).bg(Color::Magenta);
pub(super) const SEARCH_HIT: Style = Style::new().fg(Color::Blue).bg(Color::Gray);
const ADDRESS_COLUMNS: usize = 18;
pub(super) const PANEL: Style = Style::new().fg(Color::Black).bg(Color::Gray);
pub(super) const FOCUSED_ROW: Style = Style::new().fg(Color::White).bg(Color::Black);
pub(super) const YES_OR_NO: &str = "(Y)es or (N)o ?";
pub(super) const ERROR_PANEL: Style = Style::new().fg(Color::LightYellow).bg(Color::Red);
/// The console before HIEW draws a file.
const BLANK: Style = Style::new().fg(Color::Gray).bg(Color::Black);
pub(super) const ACTIVE_SEARCH_FIELD: Style = Style::new().fg(Color::White).bg(Color::Cyan);
pub(super) const ACTIVE: Style = Style::new().fg(Color::Black).bg(Color::Yellow);
pub(super) const HEADER: Style = Style::new().fg(Color::Black).bg(Color::Cyan);

/// Redraw the write phase without reading from the active document.
pub(super) fn render_finishing_write(
    frame: &mut Frame<'_>,
    feedback: Option<&SaveFeedback>,
    write: FileWrite,
    phase: PublicationPhase,
) {
    render_write_background(frame, feedback);
    render_finishing_feedback(frame, frame.area(), feedback, write, phase);
}

pub(super) fn render_staging(
    frame: &mut Frame<'_>,
    feedback: Option<&SaveFeedback>,
    progress: super::staging::Progress,
    canceled: bool,
) {
    use super::staging::Progress;

    let area = frame.area();
    render_write_background(frame, feedback);
    let cancel_status = match progress {
        Progress::Checkpoint(..) | Progress::Save(..) => "Canceling save",
        Progress::Block(..) | Progress::BlockIndex(..) | Progress::Patch(..) => "Canceling export",
        Progress::Import(..) => "Canceling block import",
        Progress::PatchCheck(..) => "Canceling the check",
    };
    let lines = if canceled {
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
                Line::raw("Staging the save"),
                Line::raw(format!("{copied} / {total} bytes")),
            ],
            Progress::Block(copied, total) => vec![
                Line::raw("Staging block output"),
                Line::raw(format!("{copied}/{total} bytes")),
            ],
            Progress::BlockIndex(position) => vec![
                Line::raw("Indexing text context"),
                Line::raw(format!(
                    "{:X} / {:X}",
                    position.indexed_until, position.target
                )),
            ],
            Progress::Patch(stage, processed, total) => vec![
                Line::raw(stage.map_or("Preparing patch", super::patches::stage_name)),
                Line::raw(format!("{processed}/{total} bytes")),
            ],
            Progress::PatchCheck(compared, total) => vec![
                Line::raw("Comparing the file with the patch"),
                Line::raw(format!("{compared}/{total} bytes")),
            ],
            Progress::Import(copied, total) => vec![
                Line::raw("Staging block import"),
                Line::raw(format!("{copied}/{total} bytes")),
            ],
        }
    };
    render_write_feedback(frame, area, feedback, lines, !canceled);
}

#[derive(Clone, Copy)]
pub(super) enum FilePreparation {
    Save,
    BlockExport,
    PatchExport,
    PatchImport,
    ScreenExport,
    StringsExport,
    ImportReview,
    ImportStart,
    ImportVerify,
    CryptLoad,
    Analysis,
    Symbols,
    Annotations,
    Replacements,
    Names,
    Compare,
}

pub(super) fn render_file_preparation(
    frame: &mut Frame<'_>,
    feedback: Option<&SaveFeedback>,
    preparation: FilePreparation,
    canceled: bool,
) {
    use FilePreparation::*;

    let (work, cancel) = match preparation {
        Save => ("Checking the save path and metadata", "Canceling save"),
        BlockExport => ("Checking the block export path", "Canceling block export"),
        PatchExport => ("Checking the patch export path", "Canceling patch export"),
        PatchImport => ("Reading the patch", "Canceling the patch"),
        ScreenExport => ("Checking the screen export path", "Canceling screen export"),
        StringsExport => (
            "Checking the Strings output path",
            "Canceling Strings Store",
        ),
        ImportReview => ("Checking the block import source", "Canceling block import"),
        ImportStart => (
            "Opening the private import snapshot",
            "Canceling block import",
        ),
        CryptLoad => ("Reading the Crypt program", "Canceling program load"),
        ImportVerify => (
            "Verifying the block import snapshot",
            "Canceling block import",
        ),
        Analysis => (
            "Inspecting executable metadata",
            "Canceling executable inspection",
        ),
        Replacements => ("Checking selected replacement files", "Canceling review"),
        Names => ("Reading the Names input", "Canceling the Names import"),
        Compare => ("Comparing both files", "Canceling the report"),
        Annotations => ("Verifying the source revision", "Canceling verification"),
        Symbols => ("Inspecting symbol metadata", "Canceling symbol inspection"),
    };
    let lines = if canceled {
        vec![cancel, "Waiting for pending file I/O"]
    } else {
        vec![work]
    };
    let area = frame.area();
    render_write_background(frame, feedback);
    render_write_feedback(
        frame,
        area,
        feedback,
        lines.into_iter().map(Line::raw).collect(),
        !canceled,
    );
}

/// `progress` is what the module last said, or empty.
pub(super) fn render_extension_run(frame: &mut Frame<'_>, progress: &str, canceled: bool) {
    let area = frame.area();
    let lines = if canceled {
        vec![
            "Canceling the analysis extension",
            "Waiting for pending file I/O",
        ]
    } else if progress.is_empty() {
        vec!["Running the analysis extension"]
    } else {
        vec!["Running the analysis extension", progress]
    };
    render_write_background(frame, None);
    let lines = lines.into_iter().map(Line::raw).collect();
    render_write_feedback(frame, area, None, lines, !canceled);
}

pub(super) fn render_syncing_checkpoint(
    frame: &mut Frame<'_>,
    feedback: Option<&SaveFeedback>,
    canceled: bool,
) {
    let area = frame.area();
    render_write_background(frame, feedback);
    render_checkpoint_sync_feedback(frame, area, feedback, canceled);
}

fn render_write_background(frame: &mut Frame<'_>, feedback: Option<&SaveFeedback>) {
    let area = frame.area();
    if let Some(feedback) = feedback.filter(|feedback| feedback.background.area == area) {
        frame.buffer_mut().clone_from(&feedback.background);
    } else {
        frame.render_widget(Block::default().style(BYTE_BODY), area);
    }
}

fn render_checkpoint_sync_feedback(
    frame: &mut Frame<'_>,
    area: Rect,
    feedback: Option<&SaveFeedback>,
    canceled: bool,
) {
    let status = if canceled {
        vec!["Canceling save", "Waiting for checkpoint I/O"]
    } else {
        vec!["Syncing recovery checkpoint"]
    };
    render_write_feedback(
        frame,
        area,
        feedback,
        status.into_iter().map(Line::raw).collect(),
        !canceled,
    );
}

fn render_finishing_feedback(
    frame: &mut Frame<'_>,
    area: Rect,
    feedback: Option<&SaveFeedback>,
    write: FileWrite,
    phase: PublicationPhase,
) {
    let (finishing, after_publish) = match write {
        FileWrite::Replace => ("Finishing file replacement", "Published replacement"),
        FileWrite::Copy => ("Finishing recovery copy", "Published recovery copy"),
        FileWrite::Device { .. } => (
            "Checking and writing device sectors",
            "Verified device write",
        ),
        FileWrite::Block => ("Finishing block export", "Published block export"),
        FileWrite::Patch => ("Finishing patch export", "Published patch export"),
        FileWrite::Screen => ("Finishing screen export", "Published screen export"),
        FileWrite::Strings => ("Collecting and storing strings", "Published Strings output"),
    };
    let lines = match phase {
        PublicationPhase::Preparing => vec![finishing],
        PublicationPhase::Canceled => vec![
            match write {
                FileWrite::Replace | FileWrite::Copy | FileWrite::Device { .. } => "Canceling save",
                FileWrite::Block | FileWrite::Patch | FileWrite::Screen | FileWrite::Strings => {
                    "Canceling export"
                }
            },
            "Waiting for pending file I/O",
        ],
        PublicationPhase::Publishing => vec![finishing],
        PublicationPhase::Published => vec![
            after_publish,
            match write {
                FileWrite::Replace | FileWrite::Copy => "Verifying saved file",
                FileWrite::Device { .. } => "Readback complete",
                FileWrite::Block | FileWrite::Patch | FileWrite::Screen | FileWrite::Strings => {
                    "Completing export"
                }
            },
        ],
    };
    render_write_feedback(
        frame,
        area,
        feedback,
        lines.into_iter().map(Line::raw).collect(),
        matches!(phase, PublicationPhase::Preparing),
    );
}

/// Show the state of a worker. `stops` tells whether Esc ends it now.
fn render_write_feedback(
    frame: &mut Frame<'_>,
    area: Rect,
    feedback: Option<&SaveFeedback>,
    lines: Vec<Line<'_>>,
    stops: bool,
) {
    if feedback.is_none() {
        render_progress(frame, area, lines, stops);
        return;
    }
    if area.is_empty() {
        return;
    }

    // Keep progress within the command bar while the save owns keyboard input.
    let mut lines = lines.into_iter();
    let mut status = lines.next().unwrap_or_default();
    for line in lines.chain(stops.then(|| Line::raw("Esc cancels"))) {
        status.spans.push(Span::raw(" | "));
        status.spans.extend(line.spans);
    }
    let footer = row(area, area.height - 1);
    frame.render_widget(Clear, footer);
    frame.render_widget(Paragraph::new(status).style(BASE.fg(Color::Yellow)), footer);
}

/// HIEW 8.63's progress window: yellow on green, without a title, 16 cells
/// wider than its text. The close box and `Esc` in the lower border are there
/// while Esc stops the work.
pub(super) fn render_progress(
    frame: &mut Frame<'_>,
    area: Rect,
    lines: Vec<Line<'_>>,
    stops: bool,
) -> Rect {
    let longest = lines.iter().map(Line::width).max().unwrap_or(0);
    let surface = draw_dialog(
        frame,
        area,
        u16::try_from(longest)
            .unwrap_or(u16::MAX)
            .saturating_add(16),
        u16::try_from(lines.len())
            .unwrap_or(u16::MAX)
            .saturating_add(4),
        Line::default(),
        PROGRESS_PANEL,
        if stops {
            DialogFrame::Stoppable
        } else {
            DialogFrame::LowerCenterWithoutClose
        },
    );
    frame.render_widget(
        Paragraph::new(lines).centered().style(PROGRESS_PANEL),
        surface.content,
    );
    set_progress_close(surface.close);
    surface.close
}

pub(super) fn render_inspector(frame: &mut Frame<'_>, body: Rect, panel: hiewbie_core::Inspector) {
    let x = body.x + panel.column as u16;
    for y in body.y..body.bottom() {
        frame.buffer_mut().set_string(x, y, "│", BYTE_BODY);
    }
    let mut byte_spans = panel.byte_spans.into_iter().peekable();
    for (row, line) in panel.lines.into_iter().enumerate() {
        let text = line.strip_prefix("│ ").unwrap_or(&line);
        let style = if row == 0 {
            BYTE_BODY.fg(Color::Yellow)
        } else {
            BYTE_BODY
        };
        let y = body.y + row as u16;
        let buffer = frame.buffer_mut();
        buffer.set_string(x + 2, y, text, style);
        if let Some((_, start, end)) = byte_spans.next_if(|span| span.0 == row)
            && let Some(bytes) = text.get(start..end)
        {
            buffer.set_string(
                x + 2 + start as u16,
                y,
                bytes,
                BYTE_BODY.add_modifier(Modifier::DIM),
            );
        }
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn inspector_visible(&self) -> bool {
        self.inspector_enabled && self.profile_layout.wide && self.extension_resident.is_none()
    }

    fn render_processing(&self, frame: &mut Frame<'_>, area: Rect) {
        let metadata = self
            .editor
            .reference_preparation_bytes_read()
            .map(|bytes| (" Reference metadata ", bytes))
            .or_else(|| {
                self.editor
                    .instruction_search_preparation_bytes_read()
                    .map(|bytes| (" Instruction mapping ", bytes))
            });
        let (title, message) = metadata.map_or_else(
            || (Line::default(), "Processing...".into()),
            |(title, bytes)| (Line::raw(title), format!("{bytes} B read")),
        );
        let content = draw_dialog(
            frame,
            Rect::new(area.x, area.y, area.width, area.height.saturating_sub(6)),
            29,
            5,
            title,
            PANEL,
            DialogFrame::WithoutClose,
        )
        .content;
        if content.height != 0 {
            frame.render_widget(Paragraph::new(message).centered().style(PANEL), content);
        }
    }

    pub(super) fn render(&mut self, frame: &mut Frame<'_>) {
        self.editor
            .set_decode_headers(self.profile_layout.wide && frame.area().width > 100);
        let area = frame.area();
        set_progress_close(Rect::default());
        self.hide_recovery_review();
        self.refresh_open_catalog();
        // A dialog belongs to the document page, so a narrow screen shows that
        // page while one is open.
        let layout = self.extension_resident.as_ref().map(|resident| {
            super::extensions::resident_layout(area, resident.focused && self.dialog.is_none())
        });
        let (document, resident) = layout.unwrap_or((Some(area), None));
        self.viewport_area = document.unwrap_or(area);
        self.place_message(self.viewport_area);
        self.mouse_map.begin(Rect::default());
        if let Some(document) = document {
            self.render_document(frame, document);
            self.capture_navigation_viewport();
        }
        if let Some(resident) = resident {
            self.render_resident_extension(frame, resident);
        } else {
            self.clear_resident_pointer();
        }
        if self.screen_export.is_some() || self.license_panel_visible() {
            self.hide_recovery_review();
        }
        if let Some(prompt) = &mut self.screen_export {
            prompt.render(
                frame,
                frame.area(),
                &self.screen_history,
                self.profile_layout,
            );
        }
        self.render_message_window(frame, area);
        // HIEW draws its Ctrl+Alt panel over every state.
        if self.license_panel_visible() {
            self.render_license_panel(frame, area, self.held_modifiers);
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
        if self.render_text_index(
            frame,
            Rect::new(area.x, area.y + 1, area.width, area.height - 2),
        ) {
            return;
        }
        if self.render_block_validation(frame, area) {
            return;
        }
        if let Some(Dialog::Crypt(panel)) = &self.dialog {
            panel.render(frame, area, &self.crypt_state(panel));
            return;
        }
        if let Some(Dialog::Strings(browser)) = &mut self.dialog {
            browser.render(
                frame,
                area,
                self.editor.strings(),
                &self.string_filter_history,
                &self.strings_store_history,
            );
        } else if let Some(Dialog::References(browser)) = &mut self.dialog {
            browser.render(
                frame,
                area,
                self.editor.reference_list(),
                self.editor.reference_preparation_bytes_read(),
            );
        } else if let Some(Dialog::LogicalSection(section)) = &self.dialog {
            self.render_logical_section(frame, area, section);
        } else {
            self.render_processing(frame, area);
        }
    }

    fn render_block_validation(&self, frame: &mut Frame<'_>, area: Rect) -> bool {
        let progress = self
            .editor
            .block_fill_position()
            .map(|position| ("Checking the block to fill", position))
            .or_else(|| {
                self.editor
                    .block_transfer_position()
                    .map(|position| ("Checking the block to copy", position))
            });
        let Some((title, (checked, total))) = progress else {
            return false;
        };
        let lines = vec![
            Line::raw(title),
            Line::raw(format!("{checked} / {total} bytes")),
        ];
        render_progress(frame, area, lines, true);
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
        let boundary = match self.dialog {
            Some(Dialog::SearchMiss(boundary)) => boundary,
            _ => None,
        };
        let other_boundary = match self.dialog {
            Some(Dialog::OtherMiss(boundary)) => boundary.map(FileOffset::get),
            _ => None,
        };
        let show_progress = (self.editor.is_searching() || reference_scan || boundary.is_some())
            && self.editor.reference_preparation_bytes_read().is_none()
            && self
                .editor
                .instruction_search_preparation_bytes_read()
                .is_none();
        let next = boundary
            .or(self.scan_position)
            .unwrap_or(self.editor.cursor())
            .get();
        if hex || text {
            let scan = show_progress.then_some(next).or(other_boundary);
            if hex {
                self.render_hex_title(frame, title, scan);
            } else {
                self.render_text_title(frame, title, scan);
            }
        }
        if show_progress {
            let width = (area.width / 3).min(18);
            let address = format!("{next:08X}│");
            let address_width = (address.chars().count() as u16).min(area.width - width);
            let title_width = area.width - width - address_width;
            if code {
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
            } else if boundary.is_some() {
                match self.editor.search_direction() {
                    SearchDirection::Forward => usize::from(width),
                    SearchDirection::Backward => 0,
                }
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
            self.render_code_title(frame, title, other_boundary);
        } else if !hex && !text {
            frame.render_widget(Paragraph::new(header).style(HEADER), title);
        }
    }

    fn render_document(&mut self, frame: &mut Frame<'_>, area: Rect) {
        if area.width < 23 || area.height < 5 {
            self.clear_dialog_pointer();
        }
        if area.width == 0 || area.height == 0 {
            return;
        }
        let hex = self.editor.mode() == ViewMode::Hex;
        let code = self.editor.mode() == ViewMode::Code;
        let text = self.text_navigation();
        if !self.cooperative_analysis
            && (code
                || ((hex || text) && !self.editor.is_editing())
                || self.hex_edit_needs_relocations()
                || matches!(self.dialog, Some(Dialog::Analysis(_))))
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
            self.editor.prepare_cursor_name();
        }
        // The keys of Names, or a loaded file, can have changed the entries.
        if matches!(
            self.dialog,
            Some(Dialog::Annotations(super::annotations::Panel::List { .. }))
        ) {
            self.read_file_names();
        }
        let mut notes = self.cursor_notes();
        if hex {
            self.render_hex(
                frame,
                self.document_rows(area),
                &self.hex_layout(area.width),
            );
        } else if text {
            self.render_text(frame, self.document_rows(area));
        } else if code {
            let body = self.document_rows(area);
            if self.cooperative_analysis && self.editor.analysis_preparation_needed(false) {
                frame.render_widget(
                    Paragraph::new("Executable analysis is not current; F8 retries")
                        .style(BYTE_BODY),
                    body,
                );
            } else {
                self.render_code(frame, body);
            }
        } else {
            self.render_status_details(frame, row(area, 1));
            self.render_bytes(frame, area);
        }
        if code {
            notes.drop_code_rows();
        }
        let annotation = notes.status_line(hex);
        if (!hex && !text && !code)
            || annotation.is_some()
            || (self.show_hex_message && self.message_window.is_none())
            || self
                .editor
                .block_selection()
                .is_some_and(|block| block.is_marking)
        {
            let last = area.height - 2;
            let mut message = row(area, last);
            if hex || text || code {
                message.x += 1;
                message.width = self.rows_width(area.width) - 1;
            }
            let lines = match annotation.filter(|_| !self.show_hex_message) {
                Some(text) => vec![text],
                None if self.message_window.is_some() => vec![Line::default()],
                None => self.message_lines(message.width),
            };
            // The title and one row of the view stay.
            let rows = (lines.len() as u16).min(last.saturating_sub(1).max(1));
            // The edited byte of Hex stays in sight. The message goes above it.
            let cursor = self.editor.cursor().get().saturating_sub(self.top);
            let edited = u16::try_from(cursor / self.bytes_per_row as u64 + 1)
                .ok()
                .filter(|y| hex && self.editing_caret_visible() && *y > rows);
            message.y = area.y
                + match edited {
                    Some(y) if (last + 1 - rows..=last).contains(&y) => y - 1,
                    _ => last,
                };
            let covered = message.y + 1 - rows..message.y + 1;
            for (y, text) in covered.clone().zip(lines) {
                if y == message.y {
                    self.render_status_message(frame, message, text);
                } else {
                    let area = Rect { y, ..message };
                    frame.render_widget(Clear, area);
                    frame.render_widget(Paragraph::new(text).style(BASE.fg(Color::Yellow)), area);
                }
            }
            self.mouse_map.cover_rows(covered);
        }
        if hex {
            let body = self.document_rows(area);
            let column = self.hex_layout(area.width).notes_column();
            self.render_hex_notes(frame, body, column, &notes);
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
        let layout = self.profile_layout;
        if let Some(help) = self.active_help() {
            render_full_function_bar(frame, row(area, area.height - 1), &[""; 12], &[]);
            help.render(frame, area, layout);
            return;
        }
        let shortcut_close = match self.dialog.as_ref() {
            Some(Dialog::KeyHints(hints)) => Some(self.render_key_hints(frame, area, hints)),
            Some(Dialog::CommandIndex(index)) => {
                render_full_function_bar(frame, row(area, area.height - 1), &[""; 12], &[]);
                Some(self.render_command_index(frame, area, index))
            }
            Some(Dialog::Macro(panel)) => Some(self.render_macros(frame, area, panel)),
            Some(Dialog::License(_)) => {
                self.render_license_panel(frame, area, self.held_modifiers);
                Some(Rect::default())
            }
            Some(Dialog::FileInformation(information)) => Some(information.render(frame, area)),
            Some(Dialog::CodeRow(row)) => Some(row.render_closable(frame, area)),
            _ => None,
        };
        if let Some(close) = shortcut_close {
            self.shortcut_pointer.frame(Rect::default(), 0, 0, close);
            if let Some(Dialog::CommandIndex(index)) = &self.dialog
                && index.has_functions()
            {
                let bar = row(area, area.height - 1);
                modal_keys::render(frame, bar, &index.functions(&self.extensions), Bar::Wide);
            }
            return;
        }
        self.render_function_bar(frame, row(area, area.height - 1));
        if let Some(save) = &mut self.save_display {
            use super::SaveDisplay;
            let lines = match save {
                SaveDisplay::Unfinished(review) => {
                    let close = review.render(frame, area);
                    self.shortcut_pointer.frame(Rect::default(), 0, 0, close);
                    return;
                }
                SaveDisplay::Damage(prompt) => {
                    let (lines, answers) = prompt.question(area);
                    let lines = lines.iter().map(String::as_str).collect::<Vec<_>>();
                    render_answers(frame, area, &lines, answers);
                    return;
                }
                SaveDisplay::CopyPath(prompt) => {
                    let body = dialog_surface(frame, area, 64, 6, " Save Copy As ", PANEL);
                    if body.height > 0 && body.width > 6 {
                        frame.render_widget(Paragraph::new("File: ").style(PANEL), row(body, 0));
                        let field = Rect::new(body.x + 6, body.y, body.width - 6, 1);
                        prompt.path.render(frame, field, true, false);
                    }
                    if let Some(error) = prompt.error.as_deref().filter(|_| body.height > 1) {
                        frame.render_widget(Paragraph::new(error).style(PANEL), row(body, 1));
                    }
                    prompt
                        .path
                        .render_history(frame, area, &self.save_copy_history);
                    return;
                }
                SaveDisplay::Checkpoint { copied, total } => {
                    let lines = vec![
                        Line::raw("Recording recovery checkpoint"),
                        Line::raw(format!("{copied} / {total} bytes")),
                    ];
                    render_progress(frame, area, lines, true);
                    return;
                }
                SaveDisplay::Staging { copied, total } => {
                    let lines = vec![
                        Line::raw("Staging the save"),
                        Line::raw(format!("{copied} / {total} bytes")),
                    ];
                    render_progress(frame, area, lines, true);
                    return;
                }
                SaveDisplay::SyncingCheckpoint => {
                    render_checkpoint_sync_feedback(frame, area, None, false);
                    return;
                }
                SaveDisplay::Finishing(write) => {
                    render_finishing_feedback(
                        frame,
                        area,
                        None,
                        *write,
                        PublicationPhase::Preparing,
                    );
                    return;
                }
                SaveDisplay::MetadataChoice { risk, .. } => {
                    let lines = [
                        "Cannot verify all file metadata.",
                        risk.warning(),
                        "Replace the original file",
                    ];
                    render_answers(frame, area, &lines, "(Y)es, (N)o or Alt+S copy ?");
                    return;
                }
                SaveDisplay::DenseChoice { bytes, .. } => {
                    let need = format!("A dense copy may need {bytes} bytes.");
                    let lines = [
                        "Sparse staging is unavailable on this volume.",
                        need.as_str(),
                        "Save a dense copy",
                    ];
                    render_plain_question(frame, area, &lines);
                    return;
                }
                SaveDisplay::DeviceChoice {
                    target, advisory, ..
                } => {
                    let lines = [
                        target.as_str(),
                        "An interrupted write can change the medium.",
                        if *advisory {
                            "Write sectors in place with an advisory lock"
                        } else {
                            "Write sectors in place"
                        },
                    ];
                    render_question(frame, area, &lines);
                    return;
                }
                SaveDisplay::DeviceRecovery {
                    summary,
                    report,
                    range,
                } => {
                    let written = report.acknowledged.len();
                    let observed = report.observed_intended.len();
                    let total = written + observed;
                    let mut lines = vec![
                        Line::raw(summary.as_str()),
                        Line::raw(format!(
                            "{written} acknowledged, {observed} already matched | Flush {}",
                            if report.flushed {
                                "verified"
                            } else {
                                "unconfirmed"
                            },
                        )),
                    ];
                    let label = if *range < written {
                        "Acknowledged"
                    } else {
                        "Already matched"
                    };
                    if let Some(span) = report
                        .acknowledged
                        .iter()
                        .chain(&report.observed_intended)
                        .nth(*range)
                    {
                        lines.push(Line::raw(format!(
                            "{label} {}/{}: {:#X}..{:#X}",
                            *range + 1,
                            total,
                            span.start,
                            span.end,
                        )));
                    }
                    if let Some(span) = &report.uncertain {
                        lines.push(Line::raw(format!(
                            "Uncertain: {:#X}..{:#X}",
                            span.start, span.end
                        )));
                    }
                    lines
                }
            };
            let height = u16::try_from(lines.len())
                .unwrap_or(u16::MAX)
                .saturating_add(4);
            let body = dialog_surface(frame, area, 64, height, " Device write ", PANEL);
            frame.render_widget(Paragraph::new(lines).style(PANEL), body);
            return;
        }
        if self.render_block_validation(frame, area) {
            return;
        }
        if self.editor.is_searching() {
            self.render_processing(frame, area);
        }
        if let Some(Dialog::References(browser)) = &mut self.dialog {
            browser.render(
                frame,
                area,
                self.editor.reference_list(),
                self.editor.reference_preparation_bytes_read(),
            );
            return;
        }
        if let Some(Dialog::Strings(browser)) = &mut self.dialog {
            browser.render(
                frame,
                area,
                self.editor.strings(),
                &self.string_filter_history,
                &self.strings_store_history,
            );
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
        if let Some(Dialog::Compare(_)) = &self.dialog
            && let Some(Dialog::Compare(mut panel)) = self.dialog.take()
        {
            self.render_compare(frame, area, &mut panel);
            self.dialog = Some(Dialog::Compare(panel));
            return;
        }
        if let Some(Dialog::Patches(browser)) = &mut self.dialog {
            let document = self.editor.document_mut();
            browser.render(frame, area, &self.patch_export_history, document);
            return;
        }
        if let Some(Dialog::PatchGroups(_)) = &self.dialog
            && let Some(Dialog::PatchGroups(mut panel)) = self.dialog.take()
        {
            self.render_patch_groups(frame, area, &mut panel);
            self.dialog = Some(Dialog::PatchGroups(panel));
            return;
        }
        if let Some(Dialog::CursorOffsets(picker)) = &mut self.dialog {
            picker.render(frame, area, &mut self.editor);
            return;
        }
        if let Some(Dialog::InstructionRelocations(panel)) = &mut self.dialog {
            panel.render(frame, area).bind(&mut self.shortcut_pointer);
            return;
        }
        if let Some(Dialog::Mode(picker)) = &mut self.dialog {
            render_mode_picker(frame, area, picker);
            return;
        }
        if let Some(Dialog::AddressMap(picker)) = &mut self.dialog {
            picker.render(frame, area);
            return;
        }
        if let Some(Dialog::BlockWrite(dialog)) = &self.dialog
            && let Some(origin) = &dialog.resource_origin
        {
            self.render_analysis_dialog(frame, area, origin);
        }
        if let Some(Dialog::BlockWrite(dialog)) = &mut self.dialog {
            if !self.export_in_progress {
                dialog.render(frame, area, &self.block_write_histories);
            }
            return;
        }
        if let Some(Dialog::Extensions(picker)) = &mut self.dialog {
            picker.render(
                frame,
                area,
                &super::extensions::Entries {
                    catalog: &self.extensions,
                    discovery: &self.extension_discovery,
                    grants: &self.extension_grants,
                    following: self
                        .extension_follower
                        .as_ref()
                        .map(hiewbie_plugin::Follower::id),
                    hem: &self.hem,
                    directory: self.extension_directory.as_deref(),
                },
                &self.extension_path_history,
                &self.extension_output_history,
            );
            return;
        }
        if let Some(Dialog::Base(base)) = &mut self.dialog {
            let cursor = self.editor.cursor();
            let wide = self
                .editor
                .executable()
                .is_some_and(|image| image.format == BinaryFormat::Pe64)
                || self.editor.document().len().saturating_sub(1) > u64::from(u32::MAX)
                || wide_display_address(self.editor.presentation_address(cursor).0);
            base.render(frame, area, &self.base_presets, wide);
            return;
        }
        if let Some(Dialog::TextPatch(panel)) = &mut self.dialog {
            let close = panel.render(frame, area);
            self.shortcut_pointer.frame(Rect::default(), 0, 0, close);
            return;
        }
        match self.dialog.as_ref() {
            Some(Dialog::NameTransfer(panel)) => panel.render(frame, area),
            Some(Dialog::Annotations(panel)) => {
                let close = self.render_annotations(frame, area, panel);
                self.shortcut_pointer.frame(Rect::default(), 0, 0, close);
            }
            Some(Dialog::Input(input)) => {
                let history = &self.prompt_histories[input.kind as usize];
                let close = render_prompt(frame, area, input, history);
                self.shortcut_pointer.frame(Rect::default(), 0, 0, close);
            }
            Some(Dialog::BlockTransfer(confirmation)) => {
                render_plain_question(frame, area, &[confirmation.message()]);
            }
            Some(Dialog::Resize(confirmation)) => {
                let close = render_question(frame, area, &[&confirmation.message]);
                self.shortcut_pointer.frame(Rect::default(), 0, 0, close);
            }
            Some(Dialog::Assembly(input)) => {
                let close = super::assembly::render_assembly(
                    frame,
                    area,
                    input,
                    self.assembly_select,
                    &self.assembly_history,
                );
                self.shortcut_pointer.frame(Rect::default(), 0, 0, close);
            }
            Some(Dialog::MultiSearch(panel)) => panel.render(frame, area),
            Some(Dialog::Replacement(panel)) => panel.render(frame, area),
            Some(Dialog::Search(search)) => {
                let table = self.text.encoding.hex_table();
                render_search(frame, area, search, &self.search_assembly_history, table);
                if let Some(history) = &search.history {
                    // HIEW 8.63 (FK-44): a 68-cell panel centered on the
                    // screen, the bare pattern on each row, and a frame even
                    // when there are no patterns yet.
                    self.search_history.render_list(
                        history,
                        frame,
                        area,
                        super::field::HistoryList {
                            width: 68,
                            margin: 1,
                            row: HEADER.fg(Color::Blue),
                            anchored: true,
                        },
                        |entry| search.history_row(entry),
                    );
                }
            }
            Some(Dialog::BlockRead(form)) => {
                form.render(
                    frame,
                    area,
                    self.import_in_progress.then_some(&self.message),
                    &self.block_read_histories,
                );
            }
            Some(Dialog::BytePattern(input)) => super::fill::render_byte_pattern(
                frame,
                area,
                input,
                if input.is_xor() {
                    &self.xor_assembly_history
                } else {
                    &self.fill_assembly_history
                },
                &self.fill_history,
            ),
            Some(Dialog::Crypt(panel)) => panel.render(frame, area, &self.crypt_state(panel)),
            Some(Dialog::SearchNotice(message)) => render_search_notice(frame, area, message),
            Some(Dialog::SearchCount(count)) => {
                render_compact_message(frame, area, &count.message(), PANEL);
            }
            Some(Dialog::MacroNotLoaded(slot)) => {
                super::macros::render_not_loaded(frame, area, *slot);
            }
            Some(Dialog::OpenAlert { alerts, reload }) => {
                if *reload {
                    // After ReLoad HIEW keeps the title row and the scroll
                    // column and clears the view in its colors (HDR-08).
                    let body = Rect::new(
                        area.x.saturating_add(1),
                        area.y.saturating_add(1),
                        area.width.saturating_sub(1),
                        area.height.saturating_sub(2),
                    );
                    frame.render_widget(Clear, body);
                    frame.render_widget(Block::default().style(BYTE_BODY), body);
                } else {
                    // On open HIEW shows the alert before it draws the file:
                    // the title row holds only the file name (HDR-08).
                    let body = Rect::new(
                        area.x,
                        area.y.saturating_add(1),
                        area.width,
                        area.height.saturating_sub(2),
                    );
                    frame.render_widget(Clear, body);
                    frame.render_widget(Block::default().style(BLANK), body);
                    let title = Rect::new(area.x, area.y, area.width, 1.min(area.height));
                    frame.render_widget(Clear, title);
                    frame.render_widget(Paragraph::new("").style(PANEL), title);
                    let label_width = self.title_label_width(area);
                    frame.render_widget(
                        Paragraph::new(self.fitted_title_label(label_width)).style(PANEL),
                        Rect::new(
                            area.x.saturating_add(5),
                            area.y,
                            label_width.min(area.width.saturating_sub(5)),
                            1.min(area.height),
                        ),
                    );
                }
                if let Some(alert) = alerts.first() {
                    render_open_alert(frame, area, alert);
                }
            }
            Some(Dialog::FileName(prompt)) => {
                let close = prompt.render(frame, area);
                self.shortcut_pointer.frame(Rect::default(), 0, 0, close);
            }
            Some(Dialog::Highlight(prompt)) => prompt.render(frame, area),
            Some(Dialog::ReplaceRun(prompt)) => {
                super::replace_run::render_prompt(frame, area, *prompt)
            }
            Some(Dialog::SearchMiss(_)) => render_search_notice(frame, area, "Target not found"),
            Some(Dialog::OtherMiss(_)) => render_search_notice(frame, area, "None"),
            Some(Dialog::ReferenceMiss) => render_search_notice(frame, area, "Target not found"),
            Some(Dialog::Integer(input)) => {
                let close = input.render(frame, area, &self.integer_value_histories);
                self.shortcut_pointer.frame(Rect::default(), 0, 0, close);
            }
            Some(Dialog::IntegerChoice(choice)) => choice.render(frame, area),
            Some(Dialog::PasteReview(review)) => {
                let close = self.render_paste_review(frame, area, review);
                self.shortcut_pointer.frame(Rect::default(), 0, 0, close);
            }
            Some(Dialog::Live(_)) => {
                let close = self.render_live(frame, area);
                self.shortcut_pointer.frame(Rect::default(), 0, 0, close);
            }
            Some(Dialog::LiveQuestion) => {
                let close = self.render_live_question(frame, area);
                self.shortcut_pointer.frame(Rect::default(), 0, 0, close);
            }
            Some(Dialog::LineFeed(selected)) => {
                super::text_view::render_line_feed(frame, area, *selected)
            }
            Some(Dialog::Analysis(dialog)) => {
                let close = self.render_analysis_dialog(frame, area, dialog);
                self.render_cut_section_name(frame, area, dialog);
                if let Some(message) = dialog.member_alert_message() {
                    render_compact_alert(frame, area, message);
                } else {
                    close.bind(&mut self.shortcut_pointer);
                }
            }
            Some(Dialog::Screen(panel)) => {
                panel.render(frame, area).bind(&mut self.shortcut_pointer)
            }
            Some(Dialog::LogicalSection(section)) => {
                self.render_logical_section(frame, area, section)
            }
            Some(
                Dialog::Calculator
                | Dialog::Help(_)
                | Dialog::KeyHints(_)
                | Dialog::CommandIndex(_)
                | Dialog::Macro(_)
                | Dialog::License(_)
                | Dialog::FileInformation(_)
                | Dialog::CodeRow(_)
                | Dialog::References(_)
                | Dialog::InstructionRelocations(_)
                | Dialog::Strings(_)
                | Dialog::Patches(_)
                | Dialog::Compare(_)
                | Dialog::PatchGroups(_)
                | Dialog::PeChecksum(_)
                | Dialog::Mode(_)
                | Dialog::AddressMap(_)
                | Dialog::CursorOffsets(_)
                | Dialog::BlockWrite(_)
                | Dialog::Base(_)
                | Dialog::TextEncoding(_)
                | Dialog::TextPatch(_)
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
            match (self.entry_column, self.editor.is_inserting()) {
                (EntryColumn::Hex, false) => " HEX ENTRY",
                (EntryColumn::Hex, true) => " HEX INSERT",
                (EntryColumn::Ascii, false) => " TEXT ENTRY",
                (EntryColumn::Ascii, true) => " TEXT INSERT",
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

    /// The rows of the message. The reason of a failure is often at its end, so
    /// nothing is cut. The length of a block in progress has the end of a row.
    /// How many rows the message takes above the function bar.
    pub(super) fn message_rows(&self, width: u16) -> usize {
        self.message_lines(self.rows_width(width).saturating_sub(1))
            .len()
    }

    fn message_lines(&self, width: u16) -> Vec<Line<'static>> {
        let counter = self
            .editor
            .block_selection()
            .filter(|block| block.is_marking)
            .map_or(0, |block| block_counter(block.range.len).len());
        let width = usize::from(width).saturating_sub(counter).max(1);
        super::symbol_info::wrap(&self.message, width)
            .into_iter()
            .map(Line::from)
            .collect()
    }

    fn render_status_message(&self, frame: &mut Frame<'_>, area: Rect, text: Line<'_>) {
        let mut message = area;
        if let Some(block) = self
            .editor
            .block_selection()
            .filter(|block| block.is_marking)
        {
            let counter = block_counter(block.range.len);
            let width = (counter.len() as u16).min(area.width);
            message.width = area.width - width;
            frame.render_widget(
                Paragraph::new(counter).style(MARK),
                Rect::new(area.x + message.width, area.y, width, 1),
            );
        }
        // Short notices share a row with document data. Erase the previous
        // glyphs so they cannot appear to be a suffix of the notice.
        if text.width() != 0 {
            frame.render_widget(Clear, message);
        }
        frame.render_widget(Paragraph::new(text).style(BASE.fg(Color::Yellow)), message);
    }

    pub(super) fn apply_startup_viewport(
        &mut self,
        startup: &crate::startup::FileStartup,
        area: Rect,
    ) {
        use crate::startup::InitialPosition;

        self.viewport_area = area;
        let position = &startup.position;
        match (self.editor.mode(), position) {
            (ViewMode::Hex, InitialPosition::Entry)
                if startup.entry_problem(&self.editor).is_some() =>
            {
                // As after Entry in Code. The last row has the reason.
                self.top = self.editor.cursor().get();
                self.hex_unaligned = true;
            }
            (ViewMode::Text, InitialPosition::TextEnd | InitialPosition::TextOffset(_)) => {
                self.apply_text_startup(position, area);
            }
            (ViewMode::Code, InitialPosition::End) => {
                self.update_viewport(area);
                self.place_code_end();
            }
            (ViewMode::Hex, InitialPosition::Offset(_)) => {
                // If the initial page had to scroll, open on the target row.
                self.update_viewport(area);
                if self.top != 0 {
                    let stride = self.bytes_per_row as u64;
                    self.top = self.editor.cursor().get() / stride * stride;
                }
            }
            _ => {}
        }
    }

    fn update_viewport(&mut self, area: Rect) {
        if self.editor.mode() == ViewMode::Code {
            self.bytes_per_row = 1;
            self.visible_rows = usize::from(area.height.saturating_sub(2)).clamp(1, MAX_CODE_ROWS);
            return;
        }
        self.bytes_per_row = match self.editor.mode() {
            ViewMode::Text if self.entry_column == EntryColumn::Hex => {
                ((usize::from(area.width).saturating_sub(ADDRESS_COLUMNS + 2)) / 4).clamp(1, 64)
            }
            ViewMode::Text => (area.width as usize)
                .saturating_sub(ADDRESS_COLUMNS)
                .clamp(1, 256),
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
        if self.editor.mode() == ViewMode::Hex {
            self.align_unicode_hex_viewport(cursor);
            if self.visible_rows > 1
                && cursor < u64::MAX
                && self.hex_eof_after_partial_word()
                && cursor - self.top + 1 == self.visible_rows as u64 * per_row
            {
                self.top += per_row;
            }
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
        if self.editor.document().is_empty() && !self.editor.is_inserting() {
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
        let hex_columns =
            self.editor.mode() != ViewMode::Text || self.entry_column == EntryColumn::Hex;
        if self.editing_caret_visible() {
            let relative = self.editor.cursor().get().saturating_sub(self.top);
            if relative < count as u64 || self.editor.is_inserting() && relative == count as u64 {
                let index = relative as usize % self.bytes_per_row;
                let row = relative as usize / self.bytes_per_row;
                let column = match (hex_columns, self.entry_column) {
                    (false, _) => ADDRESS_COLUMNS + index,
                    (true, EntryColumn::Ascii) => ascii_column(self.bytes_per_row) + index,
                    (true, EntryColumn::Hex) => {
                        hex_column(index) + usize::from(self.hex_caret_on_low_digit())
                    }
                };
                set_body_caret(frame, body, column, row);
            }
        }
        let mut lines = Vec::new();
        for (row_index, bytes) in bytes[..count].chunks(self.bytes_per_row).enumerate() {
            let offset = self.top + (row_index * self.bytes_per_row) as u64;
            for index in 0..bytes.len() {
                let position = FileOffset::new(offset + index as u64);
                let character = if hex_columns {
                    ascii_column(self.bytes_per_row)
                } else {
                    ADDRESS_COLUMNS
                } + index;
                self.mouse_map.add(
                    row_index,
                    character..character + 1,
                    position,
                    Some(EntryColumn::Ascii),
                );
                if hex_columns {
                    let column = hex_column(index);
                    self.mouse_map.add(
                        row_index,
                        column..column + 2,
                        position,
                        Some(EntryColumn::Hex),
                    );
                }
            }
            lines.push(self.byte_line(offset, bytes, hex_columns));
        }
        frame.render_widget(Paragraph::new(lines).style(BASE), body);
    }

    fn byte_line(&self, offset: u64, bytes: &[u8], hex_columns: bool) -> Line<'static> {
        let mut spans = vec![Span::styled(format!("{offset:016X}  "), ADDRESS)];
        let block = self
            .editor
            .block_selection()
            .map(|selection| selection.range);
        if hex_columns {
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
                } else if position.is_some_and(|position| {
                    self.editor
                        .document()
                        .is_byte_modified(FileOffset::new(position))
                }) {
                    BASE.fg(Color::LightYellow)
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
            } else if position.is_some_and(|position| {
                self.editor
                    .document()
                    .is_byte_modified(FileOffset::new(position))
            }) {
                BASE.fg(Color::LightYellow)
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

    fn render_function_bar(&mut self, frame: &mut Frame<'_>, area: Rect) {
        if let Some(display) = self.save_display.as_ref() {
            modal_keys::render(frame, area, display.functions(), Bar::Compact);
            return;
        }
        if matches!(self.dialog, Some(Dialog::CursorOffsets(_))) {
            modal_keys::render(frame, area, modal_keys::HELP_KEYS, Bar::Compact);
            return;
        }
        if let Some(Dialog::Base(base)) = &self.dialog {
            base.render_functions(frame, area, self.held_modifiers);
            return;
        }
        if let Some(Dialog::Annotations(panel)) = &self.dialog {
            self.render_annotation_functions(frame, area, panel);
            return;
        }
        if let Some(Dialog::NameTransfer(panel)) = &self.dialog {
            panel.render_functions(frame, area);
            return;
        }
        if let Some(Dialog::Input(input)) = &self.dialog {
            match input.kind {
                PromptKind::Goto => {
                    // HIEW 8.63 draws twelve slots in Goto above 80 columns
                    // (FK-41) and blanks them while a modifier is held (FK-37).
                    modal_keys::render_layer(
                        frame,
                        area,
                        input.functions(),
                        Bar::TwelveSlots,
                        self.held_function_layer(),
                    );
                }
                // HIEW 8.63 shows twelve blank slots under its Insert count.
                PromptKind::Insert => {
                    modal_keys::render(frame, area, input.functions(), Bar::Wide);
                }
                _ => modal_keys::render(frame, area, input.functions(), Bar::Compact),
            }
            return;
        }
        if matches!(self.dialog, Some(Dialog::BlockTransfer(_))) {
            modal_keys::render(frame, area, modal_keys::HELP_KEYS, Bar::Compact);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Resize(_))) {
            modal_keys::render::<()>(frame, area, &[], Bar::Wide);
            return;
        }
        if self.render_held_modifiers(frame, area) {
            return;
        }
        if let Some(Dialog::Screen(panel)) = self.dialog.as_ref() {
            panel.render_functions(frame, area, self.held_modifiers);
            return;
        }
        if let Some(Dialog::Analysis(dialog)) = self.dialog.as_ref() {
            self.render_analysis_functions(frame, area, dialog);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Calculator)) {
            modal_keys::render(frame, area, self.calculator.functions(), Bar::Wide);
            return;
        }
        if let Some(Dialog::Strings(browser)) = self.dialog.as_ref() {
            browser.render_functions(frame, area);
            return;
        }
        if let Some(Dialog::References(browser)) = &self.dialog {
            browser.render_functions(frame, area);
            return;
        }
        if matches!(self.dialog, Some(Dialog::InstructionRelocations(_))) {
            modal_keys::render::<()>(frame, area, &[], Bar::Wide);
            return;
        }
        if let Some(Dialog::PeChecksum(dialog)) = &self.dialog {
            modal_keys::render(frame, area, dialog.functions(), Bar::Wide);
            return;
        }
        if let Some(Dialog::LogicalSection(section)) = &self.dialog {
            modal_keys::render(frame, area, section.functions(), Bar::Wide);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Compare(_))) {
            // The comparison covers the screen and draws its own keys.
            return;
        }
        if let Some(Dialog::PatchGroups(panel)) = self.dialog.as_ref() {
            self.render_patch_groups_bar(frame, area, panel);
            return;
        }
        if let Some(Dialog::Live(window)) = self.dialog.as_ref() {
            self.render_live_bar(frame, area, window);
            return;
        }
        if matches!(self.dialog, Some(Dialog::LiveQuestion)) {
            modal_keys::render::<()>(frame, area, &[], Bar::Wide);
            return;
        }
        if let Some(Dialog::Patches(browser)) = self.dialog.as_ref() {
            browser.render_functions(frame, area, self.patch_export_in_progress);
            return;
        }
        if let Some(Dialog::Crypt(panel)) = &self.dialog {
            panel.render_functions(frame, area, self.held_modifiers);
            return;
        }
        if let Some(Dialog::BytePattern(input)) = self.dialog.as_ref() {
            input.render_functions(frame, area, input.assembly_mode(self).is_some());
            return;
        }
        if let Some(Dialog::Assembly(input)) = self.dialog.as_ref() {
            modal_keys::render(frame, area, input.functions(), Bar::Wide);
            return;
        }
        // HIEW 8.63 blanks every slot of the table chooser, its byte chart
        // and the integer editors while a modifier is held (FK-46).
        if !self.held_function_layer().is_empty()
            && matches!(
                self.dialog,
                Some(Dialog::TextEncoding(_) | Dialog::Integer(_))
            )
        {
            modal_keys::render::<()>(frame, area, &[], Bar::Wide);
            return;
        }
        if let Some(Dialog::Integer(input)) = self.dialog.as_ref() {
            modal_keys::render(frame, area, input.functions(), Bar::Wide);
            return;
        }
        if let Some(Dialog::PasteReview(review)) = self.dialog.as_ref() {
            modal_keys::render(frame, area, &review.functions(), Bar::Wide);
            return;
        }
        if let Some(Dialog::IntegerChoice(choice)) = self.dialog.as_ref() {
            modal_keys::render(frame, area, choice.functions(), Bar::Wide);
            return;
        }
        if let Some(Dialog::TextEncoding(picker)) = self.dialog.as_ref() {
            self.render_text_encoding_bar(frame, area, picker);
            return;
        }
        if let Some(Dialog::BlockWrite(dialog)) = self.dialog.as_ref()
            && !self.export_in_progress
        {
            let bar = if dialog.is_print_prompt() {
                Bar::Wide
            } else {
                Bar::Compact
            };
            modal_keys::render(frame, area, dialog.functions(), bar);
            return;
        }
        if let Some(Dialog::BlockRead(dialog)) = self.dialog.as_ref() {
            let bindings = if self.import_in_progress {
                &[]
            } else {
                dialog.functions()
            };
            modal_keys::render(frame, area, bindings, Bar::Compact);
            return;
        }
        if let Some(Dialog::Extensions(dialog)) = self.dialog.as_ref() {
            dialog.render_functions(frame, area, self.held_modifiers);
            return;
        }
        match self.dialog.as_ref() {
            Some(Dialog::MultiSearch(panel)) => {
                panel.render_functions(frame, area, self.held_modifiers);
                return;
            }
            Some(Dialog::Replacement(panel)) => {
                panel.render_functions(frame, area, self.held_modifiers);
                return;
            }
            Some(Dialog::Mode(_)) => {
                modal_keys::render(frame, area, super::MODE_KEYS, Bar::Compact);
                return;
            }
            Some(Dialog::LineFeed(_)) => {
                modal_keys::render(frame, area, super::text_view::LINE_FEED_KEYS, Bar::Compact);
                return;
            }
            Some(Dialog::Search(search)) => {
                if search.has_caret() {
                    let bindings = search.functions(self.search_actions());
                    let style = if search.is_legacy_unicode() {
                        Bar::Wide
                    } else {
                        Bar::TwelveSlots
                    };
                    // A held modifier blanks every slot, as in HIEW 8.63 (FK-37).
                    // HIEW shows the Ctrl layer for Ctrl+Shift too, and draws its
                    // slot 1 in the available color; the key does nothing.
                    let mut layer = self.held_function_layer();
                    if layer == KeyModifiers::CONTROL | KeyModifiers::SHIFT {
                        layer = KeyModifiers::CONTROL;
                    }
                    let blank = (layer == KeyModifiers::CONTROL)
                        .then(|| modal_keys::NamedKey::available_blank(1, KeyModifiers::CONTROL));
                    modal_keys::render_named(
                        frame,
                        area,
                        &bindings,
                        blank.as_slice(),
                        style,
                        layer,
                    );
                } else {
                    render_function_slots(frame, area, &[""; 12], &[]);
                }
                return;
            }
            _ => {}
        }
        if matches!(self.dialog, Some(Dialog::ReplaceRun(_))) {
            // HIEW 8.63 leaves every slot empty during the run (FK-52).
            render_function_slots(frame, area, &[""; 12], &[]);
            return;
        }
        if matches!(
            self.dialog,
            Some(Dialog::SearchMiss(_) | Dialog::OtherMiss(_))
        ) {
            render_function_slot_colors(frame, area, &[""; 10], &[], None);
            return;
        }
        let labels = if self.editor.is_searching()
            || self.editor.block_fill_position().is_some()
            || self.editor.block_transfer_position().is_some()
        {
            Some([""; 10])
        } else {
            match self.dialog.as_ref() {
                Some(
                    Dialog::SearchNotice(_)
                    | Dialog::SearchCount(_)
                    | Dialog::OpenAlert { .. }
                    | Dialog::ReferenceMiss
                    | Dialog::Highlight(_)
                    | Dialog::MacroNotLoaded(_),
                ) => Some([""; 10]),
                Some(Dialog::FileName(prompt)) => {
                    modal_keys::render(frame, area, prompt.functions(), Bar::TwelveSlots);
                    return;
                }
                _ => None,
            }
        };
        if let Some(labels) = labels {
            render_function_slots(frame, area, &labels, &[]);
            return;
        }
        let contextual = if self.reopen_required {
            Some(" File replaced | Reopen before further edits ")
        } else if self.export_in_progress {
            Some(" Staging block output ")
        } else {
            None
        };
        if let Some(text) = contextual {
            frame.render_widget(Paragraph::new(text).style(HEADER), area);
            return;
        }
        self.render_document_functions(frame, area);
    }
}

pub(super) fn render_full_function_bar(
    frame: &mut Frame<'_>,
    area: Rect,
    labels: &[&str; 12],
    disabled: &[usize],
) {
    render_function_slot_colors(frame, area, labels, disabled, None);
}

pub(super) fn render_function_slots(
    frame: &mut Frame<'_>,
    area: Rect,
    labels: &[&str],
    disabled: &[usize],
) {
    render_function_slots_with_key(frame, area, labels, disabled, None);
}

pub(super) fn render_function_slots_with_key(
    frame: &mut Frame<'_>,
    area: Rect,
    labels: &[&str],
    disabled: &[usize],
    caption: Option<(usize, &str)>,
) {
    render_function_slot_colors(frame, area, labels, disabled, caption);
}

#[derive(Clone, Copy)]
pub(super) struct FunctionSlots {
    count: usize,
    base_width: usize,
    extra: usize,
}

impl FunctionSlots {
    pub(super) fn new(columns: u16, count: usize) -> Self {
        let columns = usize::from(columns);
        if columns <= 80 || count == 0 {
            Self {
                count,
                base_width: 8,
                extra: 0,
            }
        } else {
            let count = count.min(columns / 8);
            Self {
                count,
                base_width: columns / count,
                extra: columns % count,
            }
        }
    }

    fn width(self, index: usize) -> usize {
        self.base_width + usize::from(index < self.extra)
    }

    pub(super) fn at(self, column: u16) -> Option<usize> {
        let mut end = 0;
        (0..self.count).find(|&index| {
            end += self.width(index);
            usize::from(column) < end
        })
    }
}

fn render_function_slot_colors(
    frame: &mut Frame<'_>,
    area: Rect,
    labels: &[&str],
    disabled: &[usize],
    caption: Option<(usize, &str)>,
) {
    let slots = FunctionSlots::new(area.width, labels.len());
    let mut spans = Vec::with_capacity(slots.count * 2);
    for (index, label) in labels.iter().take(slots.count).enumerate() {
        let (key, separator) =
            if let Some((_, caption)) = caption.filter(|(slot, _)| *slot == index + 1) {
                (caption.to_owned(), " ")
            } else {
                (format!("{:>2}", index + 1), "")
            };
        let width = slots
            .width(index)
            .saturating_sub(key.len() + separator.len());
        spans.push(Span::styled(
            key,
            Style::new().fg(Color::Gray).bg(Color::Black),
        ));
        let disabled = disabled.contains(&(index + 1));
        // HIEW 8.63 draws blank and inactive captions gray on cyan (37h).
        let style = if label.is_empty() || disabled {
            HEADER.fg(Color::Gray)
        } else if label.contains('-') {
            HEADER.fg(Color::DarkGray)
        } else {
            HEADER
        };
        let text = if area.width > 80 {
            format!("{separator}{label:<width$.width$}")
        } else {
            format!("{separator}{label:<width$}")
        };
        spans.push(Span::styled(text, style));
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

/// The History list frame. HIEW 8.63 dims the document glyphs under its shadow.
pub(super) fn history_surface<'a>(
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
        DialogFrame::History,
    )
}

/// Surface of a list menu such as Search history (HIEW 8.63, FK-44).
pub(super) fn list_menu_surface<'a>(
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
        DialogFrame::ListMenu,
    )
    .content
}

/// A centered window with a dimmed shadow that keeps HIEW's two-column
/// margin at any width, such as the 15-column dword field.
pub(super) fn narrow_dialog_surface<'a>(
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
        DialogFrame::Narrow,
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

pub(super) fn lower_center_dialog_with_dimmed_shadow(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    style: Style,
) -> Rect {
    dialog_surface_with_dimmed_shadow(frame, area, width, 5, Line::default(), style)
}

pub(super) fn dialog_surface_with_dimmed_shadow<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: impl Into<Line<'a>>,
    style: Style,
) -> Rect {
    dimmed_dialog_layout(frame, area, width, height, title, style).content
}

pub(super) fn dimmed_dialog_layout<'a>(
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
        DialogFrame::LowerCenterDimShadow,
    )
}

/// Draw a dialog with a dimmed shadow at a chosen position, as the editors
/// that HIEW 8.63 keeps off the selected list row.
pub(super) fn dimmed_dialog_at<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    surface: Rect,
    title: impl Into<Line<'a>>,
    style: Style,
) -> DialogSurface {
    let available = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
    draw_dialog_at(
        frame,
        available,
        surface.intersection(available),
        title.into(),
        style,
        DialogFrame::LowerCenterDimShadow,
    )
}

/// HIEW 8.63's untitled Yes or No question: one centered line in a red
/// 44 by 3 frame with the answer keys in the lower border. It is for a
/// warning and for an action that Undo does not take back, so only Y means Yes.
pub(super) fn render_question(frame: &mut Frame<'_>, area: Rect, message: &[&str]) -> Rect {
    render_answers(frame, area, message, YES_OR_NO)
}

/// The question before another content goes into an existing file. It names the
/// file, because it covers the field with the path.
pub(super) fn render_file_question(
    frame: &mut Frame<'_>,
    area: Rect,
    action: &str,
    path: &str,
    details: Option<&str>,
) -> Rect {
    let path = escaped_text(path);
    let columns = area.width.saturating_sub(8).min(70);
    let lines = [Some(action), Some(visible_tail(&path, columns)), details];
    render_question(
        frame,
        area,
        &lines.into_iter().flatten().collect::<Vec<_>>(),
    )
}

/// The same window in the colors of an ordinary one, for a question whose Yes
/// Undo takes back or that loses nothing. Enter means Yes, see `save::agrees`.
pub(super) fn render_plain_question(frame: &mut Frame<'_>, area: Rect, message: &[&str]) -> Rect {
    draw_question(frame, area, message, YES_OR_NO, PANEL)
}

/// The same window with other answers, as the `(Y)es, (N)o, (A)ll ?` of
/// Replace. Longer lines widen it.
pub(super) fn render_answers(
    frame: &mut Frame<'_>,
    area: Rect,
    message: &[&str],
    answers: &str,
) -> Rect {
    draw_question(frame, area, message, answers, ERROR_PANEL)
}

fn draw_question(
    frame: &mut Frame<'_>,
    area: Rect,
    message: &[&str],
    answers: &str,
    style: Style,
) -> Rect {
    let length = |text: &str| u16::try_from(text.chars().count()).unwrap_or(u16::MAX);
    let longest = message.iter().map(|line| length(line)).max().unwrap_or(0);
    let surface = draw_dialog(
        frame,
        area,
        longest.saturating_add(6).max(48),
        u16::try_from(message.len())
            .unwrap_or(u16::MAX)
            .saturating_add(4),
        Line::from(format!(" {answers} ")).centered(),
        style,
        DialogFrame::BottomTitle,
    );
    let body = surface.content;
    for (line, y) in message.iter().zip(body.y..body.bottom()) {
        frame.render_widget(
            Paragraph::new(*line).style(style),
            centered_cells(area, body, line, y),
        );
    }
    surface.close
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

/// A window with its name in the upper border and, in the lower one, the keys
/// that the function key row cannot show, like HIEW 8.63's
/// `Enter filename, '*' = save to clipboard`.
pub(super) fn two_title_dialog<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: Line<'a>,
    keys: Line<'a>,
) -> DialogSurface {
    draw_dialog(
        frame,
        area,
        width,
        height,
        title,
        PANEL,
        DialogFrame::DimTwoTitles(keys),
    )
}

/// A dialog with its title in the lower border, as `dialog_surface_layout`,
/// that also returns the close box.
pub(super) fn bottom_title_surface<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: Line<'a>,
    style: Style,
) -> DialogSurface {
    draw_dialog(
        frame,
        area,
        width,
        height,
        title,
        style,
        DialogFrame::BottomTitle,
    )
}

pub(super) fn file_prompt_surface(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    footer: Line<'_>,
) -> DialogSurface {
    draw_dialog(
        frame,
        area,
        width,
        5,
        footer,
        PANEL,
        DialogFrame::FilePrompt,
    )
}

/// A file prompt with a title above the field and the folder or an error
/// below it.
pub(super) fn titled_file_prompt_surface(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    title: Line<'_>,
    footer: Line<'_>,
) -> DialogSurface {
    draw_dialog(
        frame,
        area,
        width,
        5,
        title,
        PANEL,
        DialogFrame::TitledFilePrompt(footer),
    )
}

/// Header columns whose marked values fail their checks and show in red
/// (UX register HDR-05).
pub(super) fn render_marked_header_columns<const N: usize>(
    frame: &mut Frame<'_>,
    body: Rect,
    rows: [[(&str, String, bool); 2]; N],
    left_width: u16,
    right_width: u16,
) {
    if body.width >= left_width + right_width + 5 {
        let last = body.y.saturating_add(N as u16).saturating_sub(1);
        for (row, [left, right]) in rows.into_iter().take(usize::from(body.height)).enumerate() {
            let y = body.y + row as u16;
            render_header_column(frame, Rect::new(body.x + 1, y, left_width, 1), left);
            frame.render_widget(
                Paragraph::new("│").style(PANEL),
                Rect::new(body.x + left_width + 2, y, 1, 1),
            );
            render_header_column(
                frame,
                Rect::new(body.x + left_width + 4, y, right_width, 1),
                right,
            );
            if y == last {
                super::header_cells::join_column_rule(frame, body.x + left_width + 2, y);
            }
        }
    } else {
        for (row, column) in rows
            .into_iter()
            .flatten()
            .take(usize::from(body.height))
            .enumerate()
        {
            render_header_column(
                frame,
                Rect::new(body.x, body.y + row as u16, body.width, 1),
                column,
            );
        }
    }
}

fn render_header_column(
    frame: &mut Frame<'_>,
    area: Rect,
    (label, value, invalid): (&str, String, bool),
) {
    let value_width = (value.len() as u16).min(area.width);
    let label_width = area.width.saturating_sub(value_width + 1);
    frame.render_widget(
        Paragraph::new(label).style(PANEL),
        Rect::new(area.x, area.y, label_width, 1),
    );
    let style = if invalid {
        PANEL.fg(super::header_cells::INVALID)
    } else {
        PANEL
    };
    frame.render_widget(
        Paragraph::new(value).right_aligned().style(style),
        Rect::new(area.right() - value_width, area.y, value_width, 1),
    );
}

/// Center an inset HIEW list on the middle screen row. Leave one cell
/// between the selectable stripe and each vertical border.
pub(super) fn centered_table<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: Line<'a>,
    footer: Line<'a>,
) -> DialogSurface {
    let mut surface = draw_dialog(
        frame,
        area,
        width,
        height,
        title,
        HEADER,
        DialogFrame::CenteredTable(footer),
    );
    surface.content = surface.content.inner(Margin::new(1, 0));
    surface
}

/// The HIEW 8.63 Alt+M palette: a centered 58 by 21 gray surface with the
/// table name above and the chosen attribute below, over a dimmed shadow.
pub(super) fn palette_surface<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    title: Line<'a>,
    footer: Line<'a>,
) -> DialogSurface {
    draw_dialog(
        frame,
        area,
        58,
        21,
        title,
        PANEL,
        DialogFrame::CenteredTable(footer),
    )
}

pub(super) fn nested_table_surface<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    surface: Rect,
    title: Line<'a>,
    footer: Line<'a>,
) -> Rect {
    let available = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
    draw_dialog_at(
        frame,
        available,
        surface.intersection(available),
        title,
        HEADER,
        DialogFrame::TwoTitles(footer),
    )
    .content
}

/// `nested_table_surface` of a HIEW list over another window, which stays
/// visible under the shadow.
pub(super) fn list_surface<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    surface: Rect,
    title: Line<'a>,
    footer: Line<'a>,
) -> Rect {
    list_surface_layout(frame, area, surface, title, footer).content
}

/// `list_surface` with the place of its close button.
pub(super) fn list_surface_layout<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    surface: Rect,
    title: Line<'a>,
    footer: Line<'a>,
) -> DialogSurface {
    two_title_surface(frame, area, surface, title, footer, HEADER)
}

/// The frame of a list in another color, such as red for an error.
pub(super) fn two_title_surface<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    surface: Rect,
    title: Line<'a>,
    footer: Line<'a>,
    style: Style,
) -> DialogSurface {
    let available = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
    let mut surface = draw_dialog_at(
        frame,
        available,
        surface.intersection(available),
        title,
        style,
        DialogFrame::DimTwoTitles(footer),
    );
    surface.content = surface.content.inner(Margin::new(1, 0));
    surface
}

pub(super) fn render_legacy_name_list<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &'static str,
    names: impl Iterator<Item = &'a str>,
    selected: usize,
) {
    render_name_list(frame, area, Line::from(title), 24, names, selected);
}

/// A HIEW name list four rows shorter than the screen. `width` includes the
/// two-column margin on each side of the frame.
pub(super) fn render_name_list<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    title: Line<'_>,
    width: u16,
    names: impl Iterator<Item = &'a str>,
    selected: usize,
) {
    let outer = popup(area, width, area.height.saturating_sub(4));
    let body = nested_table_surface(frame, area, outer, title, Line::default());
    let visible = usize::from(body.height);
    let first = selected.saturating_sub(visible.saturating_sub(1));
    for (row, name) in names.skip(first).take(visible).enumerate() {
        let focused = first + row == selected;
        let style = if focused {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        frame.render_widget(
            Paragraph::new(escaped_text(name)).style(style),
            Rect::new(
                body.x.saturating_add(1),
                body.y + row as u16,
                body.width.saturating_sub(1 + u16::from(focused)),
                1,
            ),
        );
    }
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
        DialogFrame::DimTwoTitles(color_label),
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
    /// The Ctrl+Alt information panel: lower-centered, without `[x]`.
    LowerCenterWithoutClose,
    /// `LowerCenterDimShadow` with `Esc` in the lower border.
    Stoppable,
    LowerCenterCyanShadow,
    LowerCenterDimShadow,
    /// A centered window that keeps the two-column margin when narrow.
    Narrow,
    BottomTitle,
    FilePrompt,
    TitledFilePrompt(Line<'a>),
    WithoutClose,
    TintedShadow,
    /// The History list: the inset of `TintedShadow` with a dimmed shadow.
    History,
    TextTable,
    TwoTitles(Line<'a>),
    /// The byte chart and the PE lists: `TwoTitles` with a dimmed shadow.
    DimTwoTitles(Line<'a>),
    CenteredTable(Line<'a>),
    /// A list such as Search history: anchored like Search, and inset with a
    /// close box even when the list is empty.
    ListMenu,
}

pub(super) fn centered_offset_menu(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: Line<'_>,
) -> DialogSurface {
    draw_dialog(
        frame,
        area,
        width,
        height,
        title,
        HEADER,
        DialogFrame::LowerCenter,
    )
}

/// HIEW's Ctrl+Alt panel: lower-centered, gray, with a dimmed shadow.
pub(super) fn information_surface<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: Line<'a>,
) -> Rect {
    draw_dialog(
        frame,
        area,
        width,
        height,
        title,
        PANEL,
        DialogFrame::LowerCenterWithoutClose,
    )
    .content
}

pub(super) fn base_surface(frame: &mut Frame<'_>, area: Rect, width: u16) -> DialogSurface {
    draw_dialog(
        frame,
        area,
        width,
        12,
        Line::from(" Base ").centered(),
        HEADER,
        DialogFrame::LowerCenterCyanShadow,
    )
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
    // The mode and Search frames use the middle screen row as their anchor.
    let surface = if matches!(
        frame_style,
        DialogFrame::LowerCenter
            | DialogFrame::LowerCenterWithoutClose
            | DialogFrame::LowerCenterCyanShadow
            | DialogFrame::LowerCenterDimShadow
            | DialogFrame::Stoppable
            | DialogFrame::CenteredTable(_)
            | DialogFrame::ListMenu
    ) {
        lower_center_surface(area, width, height)
    } else {
        popup(area, width, height.min(available.height))
    };
    draw_dialog_at(frame, available, surface, title, style, frame_style)
}

/// Where a lower-centered window of `width` by `height` cells goes: centered,
/// one row lower when the spare rows are odd and the key bar stays free.
pub(super) fn lower_center_surface(area: Rect, width: u16, height: u16) -> Rect {
    let available = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
    let mut surface = popup(area, width, height.min(available.height));
    if !(area.height - surface.height).is_multiple_of(2) && surface.bottom() < available.bottom() {
        surface.y += 1;
    }
    surface
}

fn draw_dialog_at<'a>(
    frame: &mut Frame<'_>,
    available: Rect,
    surface: Rect,
    title: Line<'a>,
    style: Style,
    frame_style: DialogFrame<'a>,
) -> DialogSurface {
    let shadow = Rect::new(
        surface.x.saturating_add(2),
        surface.y.saturating_add(1),
        surface.width,
        surface.height,
    )
    .intersection(available);
    let shadow_style = Style::new().bg(Color::Black);
    let shadow_style = if matches!(
        frame_style,
        DialogFrame::TextTable
            | DialogFrame::LowerCenterCyanShadow
            | DialogFrame::FilePrompt
            | DialogFrame::TitledFilePrompt(_)
    ) {
        shadow_style.fg(Color::Cyan)
    } else {
        shadow_style
    };
    frame.render_widget(Block::default().style(shadow_style), shadow);
    // HIEW 8.63 keeps the glyphs under a shadow and dims them.
    if !matches!(
        frame_style,
        DialogFrame::TintedShadow
            | DialogFrame::TextTable
            | DialogFrame::TwoTitles(_)
            | DialogFrame::FilePrompt
            | DialogFrame::TitledFilePrompt(_)
            | DialogFrame::LowerCenterCyanShadow
    ) {
        let buffer = frame.buffer_mut();
        for y in shadow.y..shadow.bottom() {
            for x in shadow.x..shadow.right() {
                let cell = &mut buffer[(x, y)];
                cell.fg = match cell.fg {
                    Color::DarkGray => Color::Black,
                    Color::LightBlue => Color::Blue,
                    Color::LightGreen => Color::Green,
                    Color::LightCyan => Color::Cyan,
                    Color::LightRed => Color::Red,
                    Color::LightMagenta => Color::Magenta,
                    Color::LightYellow => Color::Yellow,
                    Color::White => Color::Gray,
                    color => color,
                };
            }
        }
    }
    frame.render_widget(Clear, surface);
    frame.render_widget(Block::default().style(style), surface);
    let list_menu = matches!(frame_style, DialogFrame::ListMenu);
    let close = if !matches!(
        frame_style,
        DialogFrame::WithoutClose | DialogFrame::LowerCenterWithoutClose
    ) && surface.width >= 3
        && (surface.height >= 5 || list_menu && surface.height >= 4)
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
                    DialogFrame::TintedShadow
                        | DialogFrame::History
                        | DialogFrame::TextTable
                        | DialogFrame::LowerCenter
                        | DialogFrame::LowerCenterWithoutClose
                        | DialogFrame::LowerCenterCyanShadow
                        | DialogFrame::LowerCenterDimShadow
                        | DialogFrame::Stoppable
                        | DialogFrame::Narrow
                        | DialogFrame::CenteredTable(_)
                        | DialogFrame::TwoTitles(_)
                        | DialogFrame::DimTwoTitles(_)
                ))
        {
            2
        } else {
            1
        },
        u16::from(surface.height >= 5 || list_menu && surface.height >= 4),
    ));
    let border = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .style(style);
    let border = match frame_style {
        DialogFrame::BottomTitle | DialogFrame::FilePrompt => border.title_bottom(title),
        DialogFrame::TwoTitles(bottom)
        | DialogFrame::DimTwoTitles(bottom)
        | DialogFrame::CenteredTable(bottom)
        | DialogFrame::TitledFilePrompt(bottom) => border.title(title).title_bottom(bottom),
        DialogFrame::Stoppable => border.title_bottom(Line::raw(" Esc ").centered()),
        _ => border.title(title),
    };
    let content = border.inner(inset);
    frame.render_widget(border, inset);
    DialogSurface { content, close }
}

/// A chooser in the frame of HIEW 8.63's F4 Select mode window: cyan,
/// lower-centered, with a centered title.
pub(super) fn chooser_dialog(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: &str,
) -> DialogSurface {
    draw_dialog(
        frame,
        area,
        width,
        height,
        Line::from(title).centered(),
        HEADER,
        DialogFrame::LowerCenter,
    )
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

fn render_prompt(
    frame: &mut Frame<'_>,
    area: Rect,
    input: &InputDialog,
    history: &super::field::History<String>,
) -> Rect {
    let text = input.input.text();
    let caret = input.takes_text().then_some(input.input.caret());
    let close = render_prompt_field(frame, area, input, &text, caret);
    if let Some(menu) = &input.history {
        history.render(menu, frame, area, Clone::clone);
        Rect::default()
    } else {
        close
    }
}

fn render_prompt_field(
    frame: &mut Frame<'_>,
    area: Rect,
    input: &InputDialog,
    text: &str,
    caret: Option<usize>,
) -> Rect {
    if input.kind == PromptKind::HeaderField {
        let Some(header) = &input.header_field else {
            return Rect::default();
        };
        let keys = if header.preview.is_some() {
            " 'Enter' = change the field "
        } else {
            " 'Enter' = preview "
        };
        let title = " Header field edit ".into();
        let keys = Line::from(keys).centered();
        let surface = two_title_dialog(frame, area, 72, 9, title, keys);
        let content = surface.content;
        if content.height == 0 {
            return surface.close;
        }
        let detail = format!(
            "{}  FO {:X}+{:X}  {}",
            escaped_text(&header.name),
            header.target.offset.get(),
            header.target.width.bytes(),
            match header.target.order {
                hiewbie_core::formats::Endian::Little => "little endian",
                hiewbie_core::formats::Endian::Big => "big endian",
            }
        );
        frame.render_widget(Paragraph::new(detail).style(PANEL), row(content, 0));
        if content.height > 1 {
            let field = row(content, 1);
            render_edit_field(frame, field, text, caret, SELECTED, false);
        }
        if content.height > 2 {
            let message = if let Some(error) = input.error.as_deref() {
                error.to_owned()
            } else if let Some(value) = header.preview {
                format!("{:X} -> {value:X}", header.target.expected)
            } else {
                String::new()
            };
            frame.render_widget(Paragraph::new(message).style(PANEL), row(content, 2));
        }
        return surface.close;
    }
    if input.kind == PromptKind::Goto {
        let field = Rect::new(
            area.x + 1,
            area.y + 1,
            area.width.saturating_sub(1).min(24),
            1,
        );
        // HIEW 8.63 draws the field in the colors of the view under its alert.
        let style = if input.alert.is_some() {
            BYTE_BODY
        } else {
            BASE.fg(Color::LightYellow)
        };
        render_edit_field(frame, field, text, caret, style, true);
        if let Some(alert) = &input.alert {
            render_search_notice(frame, area, alert);
        } else if let Some(error) = input.error.as_deref() {
            frame.render_widget(Paragraph::new(error).style(PANEL), row(area, 2));
        }
        return Rect::default();
    }
    if input.kind == PromptKind::Insert {
        return render_insert_count(frame, area, input, text, caret);
    }
    let (width, title, label, hint) = match input.kind {
        PromptKind::RawBase => (
            66,
            " Raw virtual base ",
            " Base ",
            "Hexadecimal, or decimal with the suffix t",
        ),
        PromptKind::Goto | PromptKind::HeaderField | PromptKind::Insert => unreachable!(),
    };
    let surface = dialog_surface_layout(frame, area, width, 7, title, PANEL);
    let content = surface.content;
    if content.width <= label.len() as u16 || content.height == 0 {
        return surface.close;
    }
    let label_width = label.len() as u16;
    frame.render_widget(Paragraph::new(label).style(PANEL), row(content, 0));
    let field = Rect::new(
        content.x + label_width,
        content.y,
        content.width - label_width,
        1,
    );
    render_edit_field(frame, field, text, caret, SELECTED, false);
    if content.height > 1 {
        frame.render_widget(
            Paragraph::new(input.error.as_deref().unwrap_or(hint)).style(PANEL),
            row(content, 1),
        );
    }
    surface.close
}

/// HIEW 8.63's untitled Insert count: `Insert`, a shaded 22-cell field and
/// `byte(s)` on one row of a 46 by 3 frame, with every footer slot blank.
fn render_insert_count(
    frame: &mut Frame<'_>,
    area: Rect,
    input: &InputDialog,
    text: &str,
    caret: Option<usize>,
) -> Rect {
    const LABEL: &str = "   Insert ";
    const FIELD: u16 = 22;
    let surface = dialog_surface_layout(frame, area, 50, 5, Line::default(), PANEL);
    let content = surface.content;
    if content.height > 0 && content.width >= LABEL.len() as u16 + FIELD {
        frame.render_widget(Paragraph::new(LABEL).style(PANEL), row(content, 0));
        let field = Rect::new(content.x + LABEL.len() as u16, content.y, FIELD, 1);
        render_edit_field(frame, field, text, caret, ACTIVE_SEARCH_FIELD, true);
        frame.render_widget(
            Paragraph::new(" byte(s)").style(PANEL),
            Rect::new(field.right(), content.y, content.right() - field.right(), 1),
        );
    }
    if let Some(error) = input.error.as_deref() {
        let notice = row(area, area.height.saturating_sub(2));
        frame.render_widget(Clear, notice);
        frame.render_widget(Paragraph::new(error).style(BASE.fg(Color::Yellow)), notice);
    }
    surface.close
}

/// The length of the block in progress, at the end of the message row.
fn block_counter(length: u64) -> String {
    format!("{length:08X}/{length}")
}

pub(super) fn render_edit_field(
    frame: &mut Frame<'_>,
    field: Rect,
    input: &str,
    caret: Option<usize>,
    style: Style,
    patterned: bool,
) {
    if field.width == 0 {
        return;
    }
    let escaped = escaped_text(input);
    let (visible, caret_column) = if let Some(index) = caret {
        let at = input
            .char_indices()
            .nth(index)
            .map_or(input.len(), |(byte, _)| byte);
        let prefix = escaped_text(&input[..at]);
        let tail = visible_tail(&prefix, field.width - 1);
        let left = prefix.len() - tail.len();
        (&escaped[left..], Some(Span::raw(tail).width() as u16))
    } else {
        (visible_tail(&escaped, field.width), None)
    };
    let mut spans = vec![Span::raw(visible)];
    if patterned {
        let used = Span::raw(visible).width().min(usize::from(field.width));
        spans.push(Span::raw("░".repeat(usize::from(field.width) - used)));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)).style(style), field);
    if let Some(column) = caret_column {
        frame.set_cursor_position((field.x + column, field.y));
    }
}

pub(super) fn render_search_notice(frame: &mut Frame<'_>, area: Rect, message: &str) {
    render_compact_alert(frame, area, message);
}

/// A red Yes or No question over a dimmed shadow, as in the PE editor and
/// the Names Clear question of HIEW 8.63.
pub(super) fn render_dimmed_question(frame: &mut Frame<'_>, area: Rect, question: &str) {
    let body = render_message(frame, area, question);
    let answer = " (Y)es or (N)o ? ";
    frame.render_widget(
        Paragraph::new(answer).style(ERROR_PANEL),
        centered_cells(area, body, answer, body.bottom()),
    );
}

/// A red message over a dimmed shadow, as HIEW 8.63 reports a result. A
/// message longer than HIEW's 48-cell box widens it.
pub(super) fn render_message(frame: &mut Frame<'_>, area: Rect, message: &str) -> Rect {
    let length = u16::try_from(message.chars().count()).unwrap_or(u16::MAX);
    let width = length.saturating_add(6).max(48);
    let body = dimmed_dialog_layout(frame, area, width, 5, "", ERROR_PANEL).content;
    frame.render_widget(
        Paragraph::new(message).style(ERROR_PANEL),
        centered_cells(area, body, message, body.y),
    );
    body
}

/// HIEW 8.63 leaves the odd spare cell on the right.
pub(super) fn centered_cells(area: Rect, body: Rect, text: &str, y: u16) -> Rect {
    let width = u16::try_from(text.chars().count()).unwrap_or(u16::MAX);
    let x = body.x + body.width.saturating_sub(width) / 2;
    Rect::new(x, y, width.min(body.width), 1).intersection(area)
}

/// HIEW 8.63's `Replace` question at each match of a Ctrl+F3 run (FK-52).
/// It uses the alert window with a caption. The frame starts at least two
/// rows below the match; when that would move it more than three rows below
/// its centered place, it goes above the match, ending three rows above it.
pub(super) fn render_replace_question(frame: &mut Frame<'_>, area: Rect, match_row: Option<u16>) {
    const WIDTH: u16 = 48;
    const HEIGHT: u16 = 5;
    let available = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
    let mut surface = popup(area, WIDTH, HEIGHT.min(available.height));
    if !(area.height - surface.height).is_multiple_of(2) && surface.bottom() < available.bottom() {
        surface.y += 1;
    }
    if let Some(row) = match_row {
        let centered = surface.y + 1;
        let top = if row + 2 > centered + 3 {
            row.saturating_sub(5)
        } else {
            centered.max(row + 2)
        };
        let lowest = available.bottom().saturating_sub(surface.height);
        surface.y = top.saturating_sub(1).clamp(area.y, lowest.max(area.y));
    }
    let content = draw_dialog_at(
        frame,
        available,
        surface,
        Line::from(" Replace ").centered(),
        ERROR_PANEL,
        DialogFrame::LowerCenterDimShadow,
    )
    .content;
    let offset = content.height.saturating_sub(1) / 2;
    frame.render_widget(
        Paragraph::new("(Y)es, (N)o, (A)ll ?")
            .centered()
            .style(ERROR_PANEL),
        row(content, offset),
    );
}

/// One of HIEW's alerts on opening a file, below the progress window that
/// HIEW leaves on the screen while it reads the table the alert is about.
/// The progress window is green, as wide as its text plus 16 cells, centered,
/// and three rows above the alert, which covers its bottom rows.
fn render_open_alert(frame: &mut Frame<'_>, area: Rect, alert: &hiewbie_core::formats::OpenAlert) {
    if let Some(progress) = alert.progress {
        let alert = lower_center_surface(area, 48, 5);
        let width = u16::try_from(progress.chars().count())
            .unwrap_or(u16::MAX)
            .saturating_add(16)
            .min(area.width);
        let surface = Rect::new(
            area.x + (area.width - width) / 2,
            alert.y.saturating_sub(3).max(area.y),
            width,
            5.min(area.height),
        );
        let available = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
        let content = draw_dialog_at(
            frame,
            available,
            surface,
            Line::default(),
            PROGRESS_PANEL,
            DialogFrame::LowerCenterDimShadow,
        )
        .content;
        frame.render_widget(
            Paragraph::new(Line::from(progress).centered()).style(PROGRESS_PANEL),
            Rect::new(content.x, content.y, content.width, 1.min(content.height)),
        );
    }
    render_compact_alert(frame, area, &alert.message);
}

/// The yellow on green of HIEW's progress windows.
const PROGRESS_PANEL: Style = Style::new().fg(Color::LightYellow).bg(Color::Green);

/// HIEW 8.63's red window with one line of up to 42 cells. A longer line
/// widens it, with two blank cells on each side.
pub(super) fn render_compact_alert(frame: &mut Frame<'_>, area: Rect, message: &str) -> Rect {
    render_compact_message(frame, area, message, ERROR_PANEL)
}

/// The same window in another color. Red is for errors and losses (WIN-01).
fn render_compact_message(frame: &mut Frame<'_>, area: Rect, message: &str, style: Style) -> Rect {
    let lines = message.lines().count().max(1);
    let longest = message.lines().map(|line| line.chars().count()).max();
    let width = match longest.unwrap_or_default() {
        0..=42 => 48,
        cells => (cells + 10).min(200) as u16,
    };
    let surface = draw_dialog(
        frame,
        area,
        width,
        4 + lines.min(8) as u16,
        Line::default(),
        style,
        DialogFrame::LowerCenterDimShadow,
    );
    let content = surface.content;
    let offset = content.height.saturating_sub(lines as u16) / 2;
    // HIEW 8.63 leaves the odd spare cell on the right: `Aborted by hacker`
    // starts one column left of where centered text would.
    for (line, y) in message.lines().zip(content.y + offset..content.bottom()) {
        frame.render_widget(
            Paragraph::new(line).style(style),
            centered_cells(area, content, line, y),
        );
    }
    surface.close
}

fn search_title(search: &SearchDialog) -> String {
    let direction = match search.direction {
        SearchDirection::Forward => "Forward",
        SearchDirection::Backward => "Backward",
    };
    let scope = if search.block_area { "Block" } else { "File" };
    let case = search.case_label();
    let alignment = search.alignment_label();
    format!("══[{direction:<8}•{scope:<5}•{case}•{alignment}]")
}

/// One Text or Hex row of a search part. The field with the caret shows the
/// typed input and the other shows the same bytes in its representation.
struct SearchRow<'a> {
    index: u16,
    field: SearchField,
    label: &'a str,
    /// Cells kept free between the field and the right frame.
    margin: u16,
}

fn render_search_rows(
    frame: &mut Frame<'_>,
    content: Rect,
    search: &SearchDialog,
    rows: &[SearchRow<'_>],
    active: bool,
    caret: bool,
    table: super::text_encoding::HexTable<'_>,
) {
    let mut alternate = String::new();
    if rows.len() > 1 {
        alternate = match search.field {
            SearchField::Hex => search.hex_preview(table),
            SearchField::Text => {
                let mut bytes = search
                    .alternate_input()
                    .unwrap_or_else(|_| "<unavailable>".into());
                if !bytes.is_empty() {
                    bytes.push(' ');
                }
                bytes
            }
        };
    }
    let active_input = search.input();
    for row_spec in rows {
        if row_spec.index >= content.height {
            break;
        }
        let typed = row_spec.field == search.field;
        let input = if typed {
            active_input.as_str()
        } else {
            &alternate
        };
        let label_width = row_spec.label.len() as u16;
        frame.render_widget(
            Paragraph::new(row_spec.label).style(PANEL),
            row(content, row_spec.index),
        );
        let preferred_width = match row_spec.field {
            SearchField::Text => 20,
            SearchField::Hex => 60,
        };
        let width = content
            .width
            .saturating_sub(label_width + row_spec.margin)
            .min(preferred_width);
        let field = Rect::new(
            content.x + label_width,
            content.y + row_spec.index,
            width,
            1,
        );
        let focused = active && typed;
        let style = if focused { ACTIVE_SEARCH_FIELD } else { PANEL };
        render_edit_field(
            frame,
            field,
            input,
            (focused && caret && search.assembly.is_none()).then_some(search.caret()),
            style,
            true,
        );
    }
}

fn render_search(
    frame: &mut Frame<'_>,
    area: Rect,
    search: &SearchDialog,
    assembly_history: &super::field::History<String>,
    table: super::text_encoding::HexTable<'_>,
) {
    if search.replacement.is_some() {
        render_replace(frame, area, search, assembly_history, table);
        return;
    }
    let panel = PANEL;
    let title = search_title(search);
    let unicode = search.is_legacy_unicode();
    let content = draw_dialog(
        frame,
        area,
        75,
        if unicode { 5 } else { 7 },
        title.into(),
        panel,
        // HIEW 8.63 keeps the dimmed document under the two-field shadow.
        if unicode {
            DialogFrame::LowerCenterCyanShadow
        } else {
            DialogFrame::LowerCenterDimShadow
        },
    )
    .content;

    let hex_row = if content.height >= 3 { 2 } else { 1 };
    let rows: &[_] = if unicode {
        &[SearchRow {
            index: 0,
            field: SearchField::Text,
            label: "  Unic: ",
            margin: 1,
        }]
    } else {
        &[
            SearchRow {
                index: 0,
                field: SearchField::Text,
                label: "  Text: ",
                margin: 1,
            },
            SearchRow {
                index: hex_row,
                field: SearchField::Hex,
                label: "   Hex: ",
                margin: 1,
            },
        ]
    };
    render_search_rows(
        frame,
        content,
        search,
        rows,
        true,
        search.has_caret(),
        table,
    );

    if search.assembly.is_some() {
        let available = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
        let width = available.width.min(72);
        let x = content
            .x
            .saturating_sub(1)
            .clamp(available.x, available.right() - width);
        render_search_assembly(
            frame,
            area,
            search,
            (x, content.y.saturating_add(3)),
            assembly_history,
        );
        return;
    }

    if let Some(error) = search.error.as_deref() {
        let row_index = if unicode { 2 } else { 1 };
        let status = row(content, row_index);
        if (!unicode && content.height >= 3)
            || (unicode && status.y < area.bottom().saturating_sub(1))
        {
            frame.render_widget(Paragraph::new(error).style(panel), status);
        }
    }
}

/// HIEW 8.63 Ctrl+F3: the Search window with a replacement part below a
/// `Replace` separator. Only the field with the caret uses the active color.
fn render_replace(
    frame: &mut Frame<'_>,
    area: Rect,
    search: &SearchDialog,
    assembly_history: &super::field::History<String>,
    table: super::text_encoding::HexTable<'_>,
) {
    let Some(replacement) = search.replacement.as_deref() else {
        return;
    };
    let content = draw_dialog(
        frame,
        area,
        74,
        11,
        search_title(search).into(),
        PANEL,
        DialogFrame::LowerCenterDimShadow,
    )
    .content;
    let rows = |first: u16| {
        [
            SearchRow {
                index: first,
                field: SearchField::Text,
                label: "  Text: ",
                margin: 0,
            },
            SearchRow {
                index: first + 2,
                field: SearchField::Hex,
                label: "   Hex: ",
                margin: 0,
            },
        ]
    };
    let caret = search.has_caret();
    render_search_rows(
        frame,
        content,
        search,
        &rows(0),
        !replacement.active,
        caret,
        table,
    );
    if content.height > 3 {
        let label = " Replace ";
        let width = usize::from(content.width.saturating_sub(2)).saturating_sub(label.len());
        let left = width.div_ceil(2);
        let separator = format!(" {}{label}{} ", "─".repeat(left), "─".repeat(width - left));
        frame.render_widget(Paragraph::new(separator).style(PANEL), row(content, 3));
    }
    render_search_rows(
        frame,
        content,
        &replacement.fields,
        &rows(4),
        replacement.active,
        caret,
        table,
    );

    let active = search.active_fields();
    if active.assembly.is_some() {
        // HIEW opens the assembler at the same place for both parts.
        let width = area.width.min(72);
        let x = area.x + (area.width - width) / 2;
        render_search_assembly(
            frame,
            area,
            active,
            (x, content.y.saturating_add(5)),
            assembly_history,
        );
        return;
    }
    if let Some(error) = active.error.as_deref() {
        let status = row(content, if replacement.active { 5 } else { 1 });
        frame.render_widget(Paragraph::new(error).style(PANEL), status);
    }
}

/// The instruction prompt of Search Asm. `origin` is the preferred top-left
/// corner of its surface; the prompt stays above the function bar.
fn render_search_assembly(
    frame: &mut Frame<'_>,
    area: Rect,
    search: &SearchDialog,
    origin: (u16, u16),
    assembly_history: &super::field::History<String>,
) {
    let Some(input) = &search.assembly else {
        return;
    };
    if let Some(error) = search.error.as_deref() {
        render_search_notice(frame, area, error);
        return;
    }
    if let Some(choices) = &input.choices {
        super::assembly::render_choices(frame, super::assembly::assembly_area(area), choices);
        return;
    }
    let available = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
    let width = available.width.min(72);
    let height = available.height.min(5);
    let surface = Rect::new(
        origin.0,
        origin.1.min(available.bottom() - height),
        width,
        height,
    );
    let selection = if input.select { "On " } else { "Off" };
    let title = format!(
        " CodeSize: {}, CommandSelect: {selection} ",
        input.mode.bitness()
    );
    let body = draw_dialog_at(
        frame,
        available,
        surface,
        Line::from(title).centered(),
        PANEL,
        DialogFrame::BottomTitle,
    )
    .content;
    input
        .source
        .render(frame, body.inner(Margin::new(1, 0)), area, assembly_history);
}

pub(super) fn visible_tail(input: &str, columns: u16) -> &str {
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
