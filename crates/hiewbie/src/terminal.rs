//! Thin native terminal adapter over the portable document and command model.

mod analysis;
mod assembly;
mod block;
mod block_read;
mod calculator;
mod code_view;
#[cfg(test)]
#[path = "../../../tests/fixtures/elf_compression.rs"]
mod compression_fixture;
mod cursor_offsets;
mod extensions;
mod fill;
mod help;
mod hex_view;
mod integer_edit;
mod logical_section;
mod mouse;
mod patches;
mod pe_checksum;
mod pe_header;
mod render;
mod save;
mod scan_io;
mod screen_export;
mod search;
mod staging;
mod strings;
mod structures;
mod symbols;
#[cfg(test)]
mod tests;
mod text_encoding;
mod text_view;
#[cfg(windows)]
mod windows_cursor;

mod file_history;
mod file_picker;

use std::collections::VecDeque;
use std::io::{self, Stdout};
use std::path::{Path, PathBuf};
use std::time::Duration;

use hiewbie::file::{
    BlockExport, BlockImport, FileSource, ImportBudget, PatchExport, SaveError, SaveJob,
    ScreenDestination,
};
use hiewbie_core::formats::{BinaryFormat, VirtualAddress};
use hiewbie_core::{
    BlockBoundary, BlockPlacement, BlockTransfer, BookmarkCommand, BookmarkViewport, ByteSource,
    Command, CursorOffsetMenu, CursorOffsetTarget, Document, Editor, Effect, FileNavigation,
    FileOffset, IntegerEditor, ViewMode,
};
use ratatui::Terminal;
use ratatui::backend::{Backend, CrosstermBackend};
use ratatui::crossterm::{
    cursor::{Hide, SetCursorStyle, Show},
    event::{
        self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyEventKind,
        KeyModifiers,
    },
    execute,
    style::ResetColor,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};

use analysis::{AnalysisDialog, AnalysisPage};
use block::{BlockExportRequest, BlockWrite};
use block_read::{BlockRead, ImportRequest};
use calculator::Calculator;
use file_history::{FileSession, ListKind, Selection};
use file_picker::BrowseOutcome;
use help::{Help, HelpTopic};
use patches::PatchExportRequest;
use render::FilePreparation;
use save::{CompletedWrite, FileWrite, SaveDestination, SaveDisplay};
use screen_export::{ScreenKey, ScreenPrompt};
use search::SearchDialog;

pub(crate) fn printable(byte: u8) -> char {
    if (b' '..=b'~').contains(&byte) {
        char::from(byte)
    } else {
        '.'
    }
}

/// Untrusted filenames and I/O errors must never become terminal instructions.
pub(crate) fn escaped_text(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for character in text.chars() {
        if unsafe_terminal_character(character) {
            result.extend(character.escape_default());
        } else {
            result.push(character);
        }
    }
    result
}

fn unsafe_terminal_character(character: char) -> bool {
    character.is_control()
        || matches!(character, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

enum ActiveCaret {
    Ansi,
    #[cfg(windows)]
    Native(windows_cursor::ConsoleCursor),
}

/// Each acquisition is marked before writing, because a terminal command can
/// take effect even when the subsequent flush reports an error. Drop also runs
/// during partial initialization and ordinary Rust unwinding.
struct TerminalGuard {
    raw: bool,
    alternate: bool,
    paste: bool,
    mouse: bool,
    mouse_enabled: bool,
    cursor_hidden: bool,
    caret: Option<ActiveCaret>,
}

impl TerminalGuard {
    fn enter() -> io::Result<Self> {
        let mut guard = Self {
            raw: true,
            alternate: false,
            paste: false,
            mouse: false,
            mouse_enabled: false,
            cursor_hidden: false,
            caret: None,
        };
        enable_raw_mode()?;
        guard.alternate = true;
        execute!(io::stdout(), EnterAlternateScreen)?;
        guard.paste = true;
        execute!(io::stdout(), EnableBracketedPaste)?;
        guard.cursor_hidden = true;
        execute!(io::stdout(), Hide)?;
        Ok(guard)
    }

    fn set_input_caret(&mut self, visible: bool) -> io::Result<()> {
        if self.caret.is_some() == visible {
            return Ok(());
        }
        if !visible {
            return self.restore_caret();
        }
        #[cfg(windows)]
        if let Some(cursor) = windows_cursor::ConsoleCursor::underline() {
            self.caret = Some(ActiveCaret::Native(cursor));
            return Ok(());
        }
        // The terminal may receive the style before a flush error occurs.
        self.caret = Some(ActiveCaret::Ansi);
        execute!(io::stdout(), SetCursorStyle::SteadyUnderScore)
    }

    fn restore_caret(&mut self) -> io::Result<()> {
        match self.caret.take() {
            Some(ActiveCaret::Ansi) => {
                self.caret = Some(ActiveCaret::Ansi);
                execute!(io::stdout(), SetCursorStyle::DefaultUserShape)?;
                self.caret = None;
            }
            #[cfg(windows)]
            Some(ActiveCaret::Native(cursor)) => drop(cursor),
            None => {}
        }
        Ok(())
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        // Continue restoring independent modes after an individual I/O failure.
        if self.alternate {
            let _ = execute!(io::stdout(), ResetColor);
        }
        let _ = self.restore_caret();
        if self.cursor_hidden {
            let _ = execute!(io::stdout(), Show);
        }
        if self.mouse {
            let _ = mouse::capture(false);
        }
        if self.paste {
            let _ = execute!(io::stdout(), DisableBracketedPaste);
        }
        if self.alternate {
            let _ = execute!(io::stdout(), LeaveAlternateScreen);
        }
        if self.raw {
            let _ = disable_raw_mode();
        }
    }
}

pub(crate) fn run(
    start: Option<(Editor<FileSource>, &Path, bool)>,
    read_only: bool,
    additional_paths: Vec<PathBuf>,
    settings: crate::hiew_ini::Settings,
    text_tables: crate::hiew_xlt::TextTables,
) -> io::Result<()> {
    let mut guard = TerminalGuard::enter()?;
    if settings.mouse {
        guard.mouse = true;
        guard.mouse_enabled = mouse::capture(true).is_ok();
    }
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal: Terminal<CrosstermBackend<Stdout>> = Terminal::new(backend)?;
    // Both buffers are empty. Clear the alternate screen without querying
    // cursor position from terminals that cannot answer the report request.
    terminal.backend_mut().clear()?;
    let mut picker = None;
    let first_argument = start.as_ref().map(|(_, path, _)| *path);
    let mut ui = match start {
        Some((editor, _, recovery_pending)) => {
            let label = editor
                .document()
                .source()
                .path()
                .to_string_lossy()
                .into_owned();
            let mut ui = Ui::new(editor, label);
            ui.report_open_file_constraints(recovery_pending);
            ui
        }
        None => match file_picker::browse(&mut terminal, &mut guard, &mut picker, None)? {
            BrowseOutcome::Open(source) => ui_for_picked_file(source, read_only),
            BrowseOutcome::Close | BrowseOutcome::History => return Ok(()),
        },
    };
    ui.editor.set_jump_table(settings.jump_table);
    ui.code_colors = settings.code_colors;
    ui.text.encoding.set_tables(text_tables);
    let mut files = FileSession::new(&ui, first_argument, additional_paths, read_only);
    let mut export: Option<BlockExport> = None;
    let mut import: Option<BlockImport> = None;
    let import_budget = ImportBudget::default();
    let mut patch_export: Option<PatchExport> = None;
    let mut screen_destination: Option<(ScreenDestination, bool)> = None;
    let mut save: Option<SaveJob> = None;
    let mut deferred_keys = VecDeque::new();
    let mut scan_events = VecDeque::new();
    let mut scan_background = None;

    'draw: loop {
        if ui.checksum_scanning() {
            pe_checksum::scan(&mut ui, &mut terminal, &mut guard)?;
            continue 'draw;
        }
        if matches!(ui.save_display, Some(SaveDisplay::SyncingCheckpoint)) {
            guard.set_input_caret(false)?;
            terminal.draw(|frame| render::render_syncing_checkpoint(frame, false))?;
            let document = ui.editor.document();
            let result = save::prepare_with_events(
                || {
                    save.as_mut()
                        .ok_or(SaveError::Unsupported("no active save"))?
                        .sync_checkpoint(document)
                },
                |timeout| event::poll(timeout)?.then(event::read).transpose(),
                |canceled| {
                    terminal.draw(|frame| render::render_syncing_checkpoint(frame, canceled))?;
                    Ok(())
                },
            )?;
            ui.complete_checkpoint_sync(&mut save, result);
            continue 'draw;
        }
        if let Some(SaveDisplay::Finishing(write)) = ui.save_display {
            guard.set_input_caret(false)?;
            terminal.draw(|frame| {
                render::render_finishing_write(
                    frame,
                    write,
                    hiewbie::file::PublicationPhase::Preparing,
                )
            })?;
            let document = ui.editor.document();
            let result = save::commit_with_events(
                |publication| match write {
                    FileWrite::Replace | FileWrite::Copy => save
                        .take()
                        .ok_or(SaveError::Unsupported("no staged save"))?
                        .commit_with_publication(document, publication, || {})
                        .map(CompletedWrite::Save),
                    FileWrite::Block => export
                        .take()
                        .ok_or(SaveError::Unsupported("no staged block export"))?
                        .publish_with_publication(document, publication)
                        .map(CompletedWrite::Block),
                    FileWrite::Patch => patch_export
                        .take()
                        .ok_or(SaveError::Unsupported("no staged patch export"))?
                        .publish_with_publication(document, publication)
                        .map(|()| CompletedWrite::Patch),
                    FileWrite::Screen => {
                        let (destination, confirmed) = screen_destination
                            .take()
                            .ok_or(SaveError::Unsupported("no checked screen destination"))?;
                        let prompt = ui
                            .screen_export
                            .as_ref()
                            .ok_or(SaveError::Unsupported("no screen snapshot"))?;
                        destination.write_with_publication(
                            prompt.text(),
                            confirmed,
                            publication,
                        )?;
                        Ok(CompletedWrite::Screen)
                    }
                },
                |timeout| event::poll(timeout)?.then(event::read).transpose(),
                |phase| {
                    terminal.draw(|frame| render::render_finishing_write(frame, write, phase))?;
                    Ok(())
                },
                &mut deferred_keys,
            )?;
            ui.clear_dialog_pointer();
            ui.finish_write(write, result);
            continue 'draw;
        }
        let staging = if let Some(job) = &mut save {
            Some(staging::Job::Save(job))
        } else if let Some(job) = &mut export {
            Some(staging::Job::Block(job))
        } else if let Some(job) = &mut patch_export {
            Some(staging::Job::Patch(job))
        } else if ui.import_in_progress {
            import.as_mut().map(staging::Job::Import)
        } else {
            None
        };
        if let Some(mut job) = staging {
            use staging::Progress;

            let initial = job.progress();
            guard.set_input_caret(false)?;
            terminal.draw(|frame| render::render_staging(frame, initial, false))?;
            let result = staging::with_events(
                initial,
                || job.step(&mut ui.editor),
                |timeout| event::poll(timeout)?.then(event::read).transpose(),
                |progress, canceled| {
                    terminal.draw(|frame| render::render_staging(frame, progress, canceled))?;
                    Ok(())
                },
            )?;
            ui.clear_dialog_pointer();
            match initial {
                Progress::Checkpoint(..) | Progress::Save(..) => {
                    ui.complete_save_staging(&mut save, result);
                }
                Progress::Block(..) => match result {
                    Ok(()) => ui.save_display = Some(SaveDisplay::Finishing(FileWrite::Block)),
                    Err(error) => {
                        export = None;
                        ui.report_export_failure(staging::failure(error, "Block export canceled"));
                    }
                },
                Progress::Patch(..) => match result {
                    Ok(()) => ui.save_display = Some(SaveDisplay::Finishing(FileWrite::Patch)),
                    Err(error) => {
                        patch_export = None;
                        ui.report_patch_export(staging::failure(
                            error,
                            "Patch export canceled; source unchanged",
                        ));
                    }
                },
                Progress::Import(..) => {
                    let mut operation = import.take().expect("staged block import");
                    let verified = match result {
                        Ok(()) => prepare_file(
                            &mut terminal,
                            &mut guard,
                            FilePreparation::ImportVerify,
                            || operation.prepare_apply(&ui.editor),
                        )?,
                        Err(error) => Err(error),
                    };
                    ui.complete_block_import(verified);
                }
            }
            continue 'draw;
        }
        if let Some(scan) = ready_to_scan(&ui, &deferred_keys, &scan_events) {
            scan.advance(
                &mut ui,
                &mut terminal,
                &mut guard,
                &mut scan_events,
                &mut scan_background,
            )?;
            continue 'draw;
        }
        scan_background = None;
        guard.set_input_caret(ui.has_input_caret())?;
        let completed = terminal.draw(|frame| ui.render(frame))?;
        let action = loop {
            let event = if let Some(key) = deferred_keys.pop_front() {
                Some(Event::Key(key))
            } else if let Some(event) = scan_events.pop_front() {
                Some(event)
            } else {
                event::poll(Duration::from_millis(100))?
                    .then(event::read)
                    .transpose()?
            };
            if let Some(event) = event {
                if matches!(event, Event::Resize(_, _)) {
                    ui.mouse_map.reset_block_clicks();
                }
                let action = match event {
                    Event::Key(key) => ui.key(key),
                    Event::Mouse(event) => {
                        let action = guard.mouse_enabled.then(|| ui.mouse(event)).flatten();
                        if let Some(action) = action {
                            action
                        } else {
                            if ready_to_scan(&ui, &deferred_keys, &scan_events).is_some() {
                                continue 'draw;
                            }
                            continue;
                        }
                    }
                    Event::Paste(_) => {
                        ui.reject_paste();
                        UiAction::Continue
                    }
                    Event::Resize(_, _) => {
                        ui.clear_dialog_pointer();
                        UiAction::Continue
                    }
                    _ => UiAction::Continue,
                };
                if action == UiAction::CaptureScreen {
                    match screen_export::snapshot(completed.buffer) {
                        Ok(text) => ui.screen_export = Some(ScreenPrompt::new(text)),
                        Err(error) => ui.notice(error),
                    }
                }
                break action;
            }
            if ready_to_scan(&ui, &deferred_keys, &scan_events).is_some() {
                continue 'draw;
            }
        };
        match action {
            UiAction::Exit => {
                if !settings.restore_mtime_on_exit || ui.reopen_required || ui.editor.is_read_only()
                {
                    break;
                }
                match ui.editor.document().source().restore_modified_on_close() {
                    Ok(()) => break,
                    Err(error) => ui.notice(format!(
                        "Could not restore modification time: {error}. F10 quits with the current timestamp."
                    )),
                }
            }
            UiAction::ExitKeepTimestamp => break,
            UiAction::BrowseFiles => {
                choose_file(
                    &mut terminal,
                    &mut guard,
                    &mut picker,
                    &mut ui,
                    &mut files,
                    None,
                )?;
            }
            UiAction::NavigateFile(navigation) => {
                let list = match navigation {
                    FileNavigation::History => Some(ListKind::Recent),
                    FileNavigation::Arguments => Some(ListKind::Arguments),
                    _ => None,
                };
                if let Some(list) = list {
                    choose_file(
                        &mut terminal,
                        &mut guard,
                        &mut picker,
                        &mut ui,
                        &mut files,
                        Some(list),
                    )?;
                } else {
                    files.advance(&mut ui, navigation);
                }
            }
            UiAction::Save => {
                save = prepare_save(
                    &mut ui,
                    &mut terminal,
                    &mut guard,
                    SaveDestination::Original,
                    false,
                )?;
            }
            UiAction::SaveCopy(path) => {
                save = prepare_save(
                    &mut ui,
                    &mut terminal,
                    &mut guard,
                    SaveDestination::Copy(path),
                    false,
                )?;
            }
            UiAction::SaveDense(destination) => {
                save = prepare_save(&mut ui, &mut terminal, &mut guard, destination, true)?;
            }
            UiAction::CancelSave => ui.cancel_save(&mut save),
            UiAction::ExportBlock(request) => {
                let prepared = prepare_file(
                    &mut terminal,
                    &mut guard,
                    FilePreparation::BlockExport,
                    || {
                        BlockExport::begin_with_format(
                            ui.editor.document(),
                            request.range,
                            &request.path,
                            request.offset,
                            request.replace_existing,
                            request.format,
                        )
                    },
                )?;
                match prepared {
                    Ok(Some(operation)) => {
                        export = Some(operation);
                        ui.export_in_progress = true;
                        ui.notice("Staging block export | Esc cancels");
                    }
                    Ok(None) => ui.confirm_block_output(),
                    Err(error) => {
                        ui.report_export_failure(staging::failure(error, "Block export canceled"))
                    }
                }
            }
            UiAction::CancelBlockExport => {
                export = None;
                ui.report_export_failure("Block export canceled");
            }
            UiAction::ReviewBlockImport(request) => {
                let prepared = prepare_file(
                    &mut terminal,
                    &mut guard,
                    FilePreparation::ImportReview,
                    || {
                        BlockImport::prepare(
                            &ui.editor,
                            &request.path,
                            request.start,
                            request.len,
                            request.placement,
                        )
                    },
                )?;
                match prepared {
                    Ok(operation) => {
                        ui.review_block_import(
                            operation.source_range(),
                            operation.source_len(),
                            operation.destination(),
                        );
                        import = Some(operation);
                    }
                    Err(error) => {
                        import = None;
                        ui.block_import_failed(staging::failure(error, "Block import canceled"));
                    }
                }
            }
            UiAction::StartBlockImport => {
                if let Some(operation) = &mut import {
                    let prepared = prepare_file(
                        &mut terminal,
                        &mut guard,
                        FilePreparation::ImportStart,
                        || operation.start(&import_budget),
                    )?;
                    match prepared {
                        Ok(()) => {
                            ui.edit_format = ui.editor.executable().map(|image| image.format);
                            ui.import_in_progress = true;
                            ui.notice("Staging block import | Esc cancels");
                        }
                        Err(error) => {
                            import = None;
                            ui.block_import_failed(staging::failure(
                                error,
                                "Block import canceled",
                            ));
                        }
                    }
                }
            }
            UiAction::CancelBlockImport => {
                import = None;
                ui.import_in_progress = false;
                ui.dialog = None;
                ui.notice("Block import canceled");
            }
            UiAction::ExportPatch(request) => {
                if let Some(plan) = ui.patch_plan() {
                    let prepared = prepare_file(
                        &mut terminal,
                        &mut guard,
                        FilePreparation::PatchExport,
                        || {
                            PatchExport::begin(
                                ui.editor.document(),
                                plan,
                                &request.path,
                                request.replace_existing,
                            )
                        },
                    )?;
                    match prepared {
                        Ok(Some(operation)) => {
                            patch_export = Some(operation);
                            ui.patch_export_in_progress = true;
                            ui.patch_export_progress("Preparing patch | Esc cancels");
                        }
                        Ok(None) => ui.confirm_patch_output(),
                        Err(error) => ui.report_patch_export(staging::failure(
                            error,
                            "Patch export canceled; source unchanged",
                        )),
                    }
                }
            }
            UiAction::CancelPatchExport => {
                patch_export = None;
                ui.report_patch_export("Patch export canceled; source unchanged");
            }
            UiAction::SaveScreen => {
                if let Some(prompt) = &mut ui.screen_export {
                    let confirmed = prompt.take_confirmed_destination();
                    let already_confirmed = confirmed.is_some();
                    let prepared = match confirmed {
                        Some(destination) => Ok(destination),
                        None => prepare_file(
                            &mut terminal,
                            &mut guard,
                            FilePreparation::ScreenExport,
                            || prompt.prepare_destination(ui.editor.document().source()),
                        )?,
                    };
                    match prepared {
                        Ok(destination)
                            if destination.requires_confirmation() && !already_confirmed =>
                        {
                            prompt.confirm_destination(destination);
                        }
                        Ok(destination) => {
                            screen_destination = Some((destination, already_confirmed));
                            ui.save_display = Some(SaveDisplay::Finishing(FileWrite::Screen));
                        }
                        Err(SaveError::Canceled) => {
                            ui.screen_export = None;
                            ui.notice("Screen export canceled");
                        }
                        Err(error) => prompt.report_failure(error),
                    }
                }
            }
            UiAction::Continue | UiAction::CaptureScreen => {}
        }
    }
    Ok(())
}

fn prepare_file<T: Send>(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    guard: &mut TerminalGuard,
    preparation: FilePreparation,
    work: impl FnOnce() -> Result<T, SaveError> + Send,
) -> io::Result<Result<T, SaveError>> {
    guard.set_input_caret(false)?;
    terminal.draw(|frame| render::render_file_preparation(frame, preparation, false))?;
    save::prepare_with_events(
        work,
        |timeout| event::poll(timeout)?.then(event::read).transpose(),
        |canceled| {
            terminal.draw(|frame| render::render_file_preparation(frame, preparation, canceled))?;
            Ok(())
        },
    )
}

fn prepare_save(
    ui: &mut Ui<FileSource>,
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    guard: &mut TerminalGuard,
    destination: SaveDestination,
    allow_dense: bool,
) -> io::Result<Option<SaveJob>> {
    let document = ui.editor.document();
    let result = prepare_file(terminal, guard, FilePreparation::Save, || {
        destination.prepare(document, allow_dense)
    })?;
    Ok(ui.complete_save_preparation(destination, result))
}

fn ready_to_scan(
    ui: &Ui<FileSource>,
    deferred_keys: &VecDeque<KeyEvent>,
    scan_events: &VecDeque<Event>,
) -> Option<scan_io::Scan> {
    if ui.screen_export.is_some() || !deferred_keys.is_empty() || !scan_events.is_empty() {
        return None;
    }
    scan_io::Scan::active(ui)
}

fn choose_file(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    guard: &mut TerminalGuard,
    picker: &mut Option<file_picker::FilePicker>,
    ui: &mut Ui<FileSource>,
    files: &mut FileSession,
    mut list: Option<ListKind>,
) -> io::Result<()> {
    loop {
        list = if let Some(kind) = list {
            match files.pick(terminal, guard, ui, kind)? {
                Selection::Close => return Ok(()),
                Selection::Files => None,
            }
        } else {
            match file_picker::browse(terminal, guard, picker, Some(ui))? {
                BrowseOutcome::Close => return Ok(()),
                BrowseOutcome::History => Some(ListKind::Recent),
                BrowseOutcome::Open(source) => {
                    files.open_source(ui, source);
                    return Ok(());
                }
            }
        };
    }
}

pub(crate) fn open_document(source: FileSource, read_only: bool) -> (Editor<FileSource>, bool) {
    let pending = hiewbie::file::recovery_pending(source.path()).unwrap_or(false);
    (
        Editor::new(Document::new(source), read_only || pending),
        pending,
    )
}

impl Ui<FileSource> {
    fn report_open_file_constraints(&mut self, pending: bool) {
        self.recovery_on_open = pending;
        self.replacement_notice = match self.editor.document().source().replacement_restriction() {
            Ok(Some(hiewbie::file::ReplacementRestriction::SymbolicLink)) => {
                Some("Symbolic link. Alt-S saves a copy. F9 cannot replace this entry.")
            }
            Ok(Some(hiewbie::file::ReplacementRestriction::HardLinked)) => {
                Some("Hard-linked file. Alt-S saves a copy. F9 cannot replace this entry.")
            }
            Ok(Some(hiewbie::file::ReplacementRestriction::ReadOnly)) => {
                Some("Read-only file. Alt-S saves a copy. F9 cannot replace this entry.")
            }
            Ok(None) | Err(_) => None,
        };
        if self.recovery_on_open {
            self.notice("Save recovery record found. Run hiewbie --recovery FILE.");
        } else if let Some(message) = self.replacement_notice {
            self.notice(message);
        }
    }
}

fn ui_for_picked_file(source: FileSource, read_only: bool) -> Ui<FileSource> {
    let label = source.path().to_string_lossy().into_owned();
    let (editor, recovery_pending) = open_document(source, read_only);
    let mut ui = Ui::new(editor, label);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    ui.report_open_file_constraints(recovery_pending);
    ui
}

#[derive(Debug, Eq, PartialEq)]
enum UiAction {
    Continue,
    BrowseFiles,
    NavigateFile(FileNavigation),
    Save,
    SaveCopy(std::path::PathBuf),
    SaveDense(SaveDestination),
    CancelSave,
    ExportBlock(BlockExportRequest),
    CancelBlockExport,
    ReviewBlockImport(ImportRequest),
    StartBlockImport,
    CancelBlockImport,
    ExportPatch(PatchExportRequest),
    CancelPatchExport,
    CaptureScreen,
    SaveScreen,
    Exit,
    ExitKeepTimestamp,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EntryColumn {
    Hex,
    Ascii,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PromptKind {
    Goto,
    RawBase,
    Insert,
    DisplayBase,
}

struct InputDialog {
    kind: PromptKind,
    input: String,
    error: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ModeChoice {
    Text,
    Hex,
    Code,
}

impl ModeChoice {
    const ALL: [Self; 3] = [Self::Text, Self::Hex, Self::Code];
}

struct ModePicker {
    selected: ModeChoice,
    pointer: mouse::ListPointer,
}

struct ResizeConfirmation {
    command: Command,
    title: &'static str,
    detail: String,
}

struct BlockTransferConfirmation {
    transfer: BlockTransfer,
    placement: BlockPlacement,
}

impl BlockTransferConfirmation {
    const fn message(&self) -> &'static str {
        match (self.transfer, self.placement) {
            (BlockTransfer::Copy, BlockPlacement::Overwrite) => "Copy and overwrite block",
            (BlockTransfer::Copy, BlockPlacement::Insert) => "Copy and insert block",
            (BlockTransfer::Move, BlockPlacement::Overwrite) => "Move and overwrite block",
            (BlockTransfer::Move, BlockPlacement::Insert) => "Move and insert block",
        }
    }
}

enum Dialog {
    Input(InputDialog),
    Resize(ResizeConfirmation),
    Search(SearchDialog),
    Fill(fill::FillInput),
    Strings(Box<strings::StringBrowser>),
    Patches(Box<patches::PatchBrowser>),
    PeChecksum(Box<pe_checksum::ChecksumDialog>),
    SearchNotice(&'static str),
    ReferenceMiss,
    BlockWrite(BlockWrite),
    BlockRead(BlockRead),
    BlockTransfer(BlockTransferConfirmation),
    Calculator,
    Assembly(Box<assembly::AssemblyInput>),
    Integer(Box<integer_edit::IntegerPanel>),
    IntegerChoice(usize),
    CursorOffsets(cursor_offsets::OffsetDialog),
    Extensions(extensions::ExtensionPicker),
    Help(Help),
    Mode(ModePicker),
    LineFeed(text_view::LineFeed),
    TextEncoding(text_encoding::EncodingPicker),
    Analysis(AnalysisDialog),
    LogicalSection(Box<logical_section::LogicalSectionDialog>),
}

struct Ui<S: ByteSource> {
    editor: Editor<S>,
    label: String,
    short_label: String,
    top: u64,
    hex_unaligned: bool,
    hex_edit_origin: Option<(FileOffset, u64)>,
    bytes_per_row: usize,
    visible_rows: usize,
    code_viewport: code_view::CodeViewport,
    code_colors: crate::hiew_ini::CodeColors,
    text: text_view::TextView,
    entry_column: EntryColumn,
    pending_nibble: Option<u8>,
    pointed_low_nibble: bool,
    mouse_map: mouse::MouseMap,
    message: String,
    show_hex_message: bool,
    file_access: FileAccess,
    edit_format: Option<BinaryFormat>,
    calculator: Calculator,
    extensions: hiewbie_core::extensions::Catalog,
    assembly_select: bool,
    dialog: Option<Dialog>,
    reopen_required: bool,
    recovery_on_open: bool,
    replacement_notice: Option<&'static str>,
    save_display: Option<SaveDisplay>,
    export_in_progress: bool,
    import_in_progress: bool,
    patch_export_in_progress: bool,
    screen_export: Option<ScreenPrompt>,
    scan_position: Option<FileOffset>,
    string_return: Option<strings::StringReturn>,
    patch_return: Option<patches::PatchReturn>,
}

#[derive(Clone, Copy)]
enum FileAccess {
    Read,
    Write,
    Updated,
}

impl<S: ByteSource> Ui<S> {
    fn new(editor: Editor<S>, label: String) -> Self {
        let mut editor = editor.with_hiew_x86_decode();
        editor.refresh_analysis();
        let short_label = Path::new(&label)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&label);
        Self {
            editor,
            label: escaped_text(&label),
            short_label: escaped_text(short_label),
            top: 0,
            hex_unaligned: false,
            hex_edit_origin: None,
            bytes_per_row: 16,
            visible_rows: 21,
            code_viewport: code_view::CodeViewport::default(),
            code_colors: crate::hiew_ini::CodeColors::default(),
            text: text_view::TextView::default(),
            entry_column: EntryColumn::Hex,
            pending_nibble: None,
            pointed_low_nibble: false,
            mouse_map: mouse::MouseMap::default(),
            message: "F1 help | Enter cycle | F4 select mode | F8 headers | Esc quit".into(),
            show_hex_message: false,
            file_access: FileAccess::Read,
            edit_format: None,
            calculator: Calculator::default(),
            extensions: hiewbie_core::extensions::Catalog::default(),
            assembly_select: false,
            dialog: None,
            reopen_required: false,
            recovery_on_open: false,
            replacement_notice: None,
            save_display: None,
            export_in_progress: false,
            import_in_progress: false,
            patch_export_in_progress: false,
            screen_export: None,
            scan_position: None,
            string_return: None,
            patch_return: None,
        }
    }

    fn notice(&mut self, text: impl AsRef<str>) {
        self.message = escaped_text(text.as_ref());
        self.show_hex_message = true;
    }

    fn notice_view_error(&mut self, text: impl AsRef<str>) {
        // Keep an operation's result visible when the next viewport read also fails.
        if !self.show_hex_message {
            self.notice(text);
        }
    }

    fn hint(&mut self, text: impl AsRef<str>) {
        self.message = escaped_text(text.as_ref());
        self.show_hex_message = false;
    }

    fn dispatch(&mut self, command: Command) -> UiAction {
        if self.recovery_on_open && command == Command::BeginEdit {
            self.notice("Review the save with hiewbie --recovery FILE, then reopen.");
            return UiAction::Continue;
        }
        if !matches!(
            command,
            Command::OpenCalculator
                | Command::OpenAssembly
                | Command::OpenIntegerEdit(_)
                | Command::NopInstruction
                | Command::ExportScreen
                | Command::OpenExtensions
                | Command::ReviewPatches
                | Command::PreviewPeChecksum
                | Command::ExportPatch
        ) {
            self.pointed_low_nibble = false;
            if self.pending_nibble.take().is_some() {
                self.notice("Pending hex digit cancelled; no partial byte was applied");
            }
        }
        let previous_mode = self.editor.mode();
        let previous_len = self.editor.document().len();
        match self.editor.dispatch(command) {
            Ok(Effect::None) => {
                if previous_mode != self.editor.mode() {
                    self.hex_unaligned = false;
                }
                if self.editor.document().len() != previous_len {
                    self.reset_structural_view();
                }
                if command == Command::NopInstruction {
                    self.clear_hex_entry();
                }
                if matches!(command, Command::FindReferences | Command::NextReference) {
                    self.scan_position = self.editor.reference_scan_position();
                    if command == Command::FindReferences
                        && let Some(origin) = &mut self.string_return
                    {
                        origin.references = false;
                    }
                }
                if self.editor.mode() == ViewMode::Code {
                    let cursor = self.editor.cursor().get();
                    if previous_mode != ViewMode::Code || matches!(command, Command::ResyncCode) {
                        self.top = cursor;
                    } else if matches!(command, Command::MoveCode(1))
                        && cursor >= self.code_viewport.end
                        && let Some(top) = self.code_viewport.next_top
                    {
                        self.top = top.get();
                    }
                }
                UiAction::Continue
            }
            Ok(Effect::RestoreBookmark(viewport) | Effect::RestoreNavigation(viewport)) => {
                self.hex_unaligned = self.editor.mode() == ViewMode::Hex;
                self.top = viewport.top.get().min(self.editor.cursor().get());
                if self.editor.mode() == ViewMode::Text {
                    self.text.restore_horizontal(viewport.column);
                }
                UiAction::Continue
            }
            Ok(Effect::PositionViewport(offset)) => {
                self.hex_unaligned = false;
                self.top = offset.get().min(self.editor.cursor().get());
                UiAction::Continue
            }
            Ok(Effect::BrowseFiles) => UiAction::BrowseFiles,
            Ok(Effect::FileNavigation(navigation)) => UiAction::NavigateFile(navigation),
            Ok(Effect::Save) => UiAction::Save,
            Ok(Effect::SaveCopy) => {
                self.clear_dialog_pointer();
                self.save_display = Some(SaveDisplay::CopyPath(String::new()));
                UiAction::Continue
            }
            Ok(Effect::ExportBlock(range)) => {
                self.dialog = Some(Dialog::BlockWrite(BlockWrite::new(
                    range,
                    self.text.encoding.loaded_tables(),
                )));
                UiAction::Continue
            }
            Ok(Effect::OpenBlockImport) => {
                self.dialog = Some(Dialog::BlockRead(BlockRead::new(
                    self.editor.cursor(),
                    self.editor.is_inserting(),
                )));
                UiAction::Continue
            }
            Ok(Effect::ExportScreen) => UiAction::CaptureScreen,
            Ok(Effect::PreviewPeChecksum) => {
                self.open_checksum(None);
                UiAction::Continue
            }
            Ok(Effect::ReviewPatches) => {
                self.open_patches();
                UiAction::Continue
            }
            Ok(Effect::ExportPatch) => {
                self.open_patch_export();
                UiAction::Continue
            }
            Ok(Effect::OpenCalculator) => {
                self.calculator.reopen();
                self.dialog = Some(Dialog::Calculator);
                UiAction::Continue
            }
            Ok(Effect::OpenDisplayBase) => {
                self.open_prompt(PromptKind::DisplayBase);
                UiAction::Continue
            }
            Ok(Effect::OpenExtensions) => {
                self.dialog = Some(Dialog::Extensions(extensions::ExtensionPicker::default()));
                UiAction::Continue
            }
            Ok(Effect::OpenStrings) => {
                self.open_strings();
                UiAction::Continue
            }
            Ok(Effect::OpenIntegerEdit {
                kind,
                target,
                value,
            }) => {
                self.dialog = Some(Dialog::Integer(Box::new(integer_edit::IntegerPanel::new(
                    kind, target, value,
                ))));
                UiAction::Continue
            }
            Ok(Effect::OpenCursorOffsets(menu)) => {
                let dialog = cursor_offsets::OffsetDialog::new(&mut self.editor, menu);
                self.dialog = Some(Dialog::CursorOffsets(dialog));
                UiAction::Continue
            }
            Ok(Effect::OpenAssembly) => {
                match assembly::AssemblyInput::at(&mut self.editor) {
                    Ok(input) => self.dialog = Some(Dialog::Assembly(Box::new(input))),
                    Err(error) => self.notice(error.to_string()),
                }
                UiAction::Continue
            }
            Err(error) => {
                if let Command::FollowCursorOffset { target, .. } = command
                    && matches!(
                        error,
                        hiewbie_core::Error::Analysis(_) | hiewbie_core::Error::OutOfBounds { .. }
                    )
                {
                    self.dialog = Some(Dialog::SearchNotice(match target {
                        CursorOffsetTarget::Absolute { .. } => "Offset is out of file",
                        CursorOffsetTarget::Relative { .. } => "Jump out of file",
                    }));
                } else {
                    self.notice(error.to_string());
                }
                UiAction::Continue
            }
        }
    }

    fn reset_structural_view(&mut self) {
        self.top = self.top.min(self.editor.cursor().get());
        self.string_return = None;
        self.patch_return = None;
        self.scan_position = None;
    }

    fn apply_structural_edit(&mut self, command: Command) -> Result<(), String> {
        let length = self.editor.document().len();
        let generation = self.editor.document().generation();
        let starting = !self.editor.is_editing();
        let format = if starting {
            self.editor.refresh_analysis();
            self.editor.executable().map(|image| image.format)
        } else {
            self.edit_format
        };
        self.editor
            .dispatch(command)
            .map_err(|error| error.to_string())?;
        if self.editor.document().generation() != generation {
            self.accept_structural_edit(length, starting, format);
        }
        Ok(())
    }

    fn accept_structural_edit(
        &mut self,
        length: u64,
        starting: bool,
        format: Option<BinaryFormat>,
    ) {
        self.clear_hex_entry();
        if starting {
            self.entry_column = EntryColumn::Hex;
            self.edit_format = format;
            self.file_access = FileAccess::Write;
        }
        self.reset_structural_view();
        let next = self.editor.document().len();
        if next == length {
            self.notice("Block staged | F9 saves | Esc discards");
        } else {
            self.notice(format!(
                "Length {length:X} → {next:X}h | F9 saves | Esc discards"
            ));
        }
    }

    fn cancel_transfer(&mut self) {
        self.editor.cancel_block_transfer();
        self.notice("Block transfer canceled");
    }

    fn publish_transfer(&mut self) {
        let length = self.editor.document().len();
        let starting = !self.editor.is_editing();
        let format = if starting {
            self.editor.executable().map(|image| image.format)
        } else {
            self.edit_format
        };
        match self.editor.publish_block_transfer() {
            Ok(true) => self.accept_structural_edit(length, starting, format),
            Ok(false) => {}
            Err(error) => self.notice(error.to_string()),
        }
    }

    fn confirm_truncate(&mut self) -> UiAction {
        self.dialog = Some(Dialog::Resize(ResizeConfirmation {
            command: Command::Truncate,
            title: " Trunc ",
            detail: format!("Shorten to {:X}h bytes?", self.editor.cursor().get()),
        }));
        UiAction::Continue
    }

    fn confirm_delete_block(&mut self) -> UiAction {
        if self.editor.is_read_only() {
            self.notice("The document is open read-only");
        } else if let Some(block) = self
            .editor
            .block_selection()
            .filter(|block| !block.is_marking)
        {
            self.dialog = Some(Dialog::Resize(ResizeConfirmation {
                command: Command::DeleteBlock,
                title: " DelBlk ",
                detail: format!(
                    "Delete {:X}h bytes at {:X}h?",
                    block.range.len,
                    block.range.offset.get()
                ),
            }));
        } else {
            self.notice("Finish marking a block before deleting it");
        }
        UiAction::Continue
    }

    fn confirm_block_transfer(&mut self, transfer: BlockTransfer) -> UiAction {
        if self.editor.is_read_only() {
            self.notice("The document is open read-only");
        } else if self
            .editor
            .block_selection()
            .is_some_and(|block| !block.is_marking)
        {
            let placement = if self.editor.is_inserting() {
                BlockPlacement::Insert
            } else {
                BlockPlacement::Overwrite
            };
            self.dialog = Some(Dialog::BlockTransfer(BlockTransferConfirmation {
                transfer,
                placement,
            }));
        } else {
            self.notice("Finish marking a block before transferring it");
        }
        UiAction::Continue
    }

    fn reject_paste(&mut self) {
        self.mouse_map.reset_block_clicks();
        if self.save_display.is_some() || self.editor.block_transfer_position().is_some() {
            return;
        }
        if let Some(prompt) = &mut self.screen_export {
            prompt.reject_paste();
            return;
        }
        if matches!(self.dialog, Some(Dialog::PeChecksum(_))) {
            return;
        }
        if matches!(self.dialog, Some(Dialog::Patches(_))) {
            self.reject_patch_paste();
            return;
        }
        if !matches!(self.dialog, Some(Dialog::Calculator | Dialog::Assembly(_))) {
            self.clear_hex_entry();
        }
        if self.reopen_required {
            return;
        }
        self.notice(
            "Paste rejected: this version accepts typed byte edits only; no pasted commands ran",
        );
    }

    fn save_failed(&mut self, error: SaveError) {
        match error {
            SaveError::RecoveryRetained(error) => self.notice(format!(
                "Save needs review. Run hiewbie --recovery FILE. {error}"
            )),
            SaveError::ReplacedButRefreshFailed(error) => {
                // The replacement happened. Stop writes through the stale source.
                self.reopen_required = true;
                self.notice(format!(
                    "File replaced; reopen required. Esc exits. Verification failed: {error}"
                ));
            }
            SaveError::ReplacedButRecoveryCleanupFailed(error) => {
                self.reopen_required = true;
                self.notice(format!(
                    "File saved and verified. Recovery record remains. Esc exits. {error}"
                ));
            }
            error => self.notice(format!("Save failed; pending edits retained: {error}")),
        }
    }

    fn capture_navigation_viewport(&mut self) {
        self.editor.set_navigation_viewport(BookmarkViewport {
            top: if self.editor.mode() == ViewMode::Text {
                self.editor.cursor()
            } else {
                FileOffset::new(self.top.min(self.editor.cursor().get()))
            },
            column: self.text.horizontal().unwrap_or(0) as u16,
        });
    }

    fn key(&mut self, key: KeyEvent) -> UiAction {
        if key.kind == KeyEventKind::Release {
            return UiAction::Continue;
        }
        self.mouse_map.reset_block_clicks();
        if self.reopen_required {
            return if key.code == KeyCode::Esc || is_control_char(key, 'c') {
                UiAction::Exit
            } else {
                UiAction::Continue
            };
        }
        if self.save_display.is_some() {
            return self.save_key(key);
        }
        if let Some(prompt) = &mut self.screen_export {
            return match prompt.key(key) {
                ScreenKey::Continue => UiAction::Continue,
                ScreenKey::Cancel => {
                    self.screen_export = None;
                    UiAction::Continue
                }
                ScreenKey::Save => UiAction::SaveScreen,
            };
        }
        if self.editor.block_fill_position().is_some() {
            if key.code == KeyCode::Esc || is_control_char(key, 'c') {
                self.cancel_fill();
            }
            return UiAction::Continue;
        }
        if self.editor.block_transfer_position().is_some() {
            if key.code == KeyCode::Esc || is_control_char(key, 'c') {
                self.cancel_transfer();
            }
            return UiAction::Continue;
        }
        let export_screen = matches!(
            (key.code, key.modifiers),
            (KeyCode::Char('p' | 'P'), KeyModifiers::ALT)
        ) || (is_control_char(key, 'p')
            && !matches!(self.dialog, Some(Dialog::Assembly(_))));
        if export_screen
            && !self.export_in_progress
            && !self.import_in_progress
            && !self.patch_export_in_progress
        {
            self.clear_dialog_pointer();
            return self.dispatch(Command::ExportScreen);
        }
        self.show_hex_message = false;
        self.capture_navigation_viewport();
        if self.editor.is_searching() {
            if key.code == KeyCode::Esc || is_control_char(key, 'c') {
                self.cancel_active_search(self.editor.is_searching_references());
            }
            return UiAction::Continue;
        }
        if self.export_in_progress {
            return if key.code == KeyCode::Esc || is_control_char(key, 'c') {
                UiAction::CancelBlockExport
            } else {
                UiAction::Continue
            };
        }
        if self.import_in_progress {
            return if key.code == KeyCode::Esc || is_control_char(key, 'c') {
                UiAction::CancelBlockImport
            } else {
                UiAction::Continue
            };
        }
        if self.patch_export_in_progress {
            return if key.code == KeyCode::Esc || is_control_char(key, 'c') {
                UiAction::CancelPatchExport
            } else {
                UiAction::Continue
            };
        }
        if self.dialog.is_some() {
            return self.dialog_key(key);
        }
        if (key.code, key.modifiers) == (KeyCode::F(11), KeyModifiers::NONE)
            || (key.modifiers == KeyModifiers::CONTROL && is_control_char(key, 'n'))
        {
            return self.dispatch(Command::OpenExtensions);
        }
        if matches!(
            (key.code, key.modifiers),
            (KeyCode::Char('s' | 'S'), KeyModifiers::ALT)
        ) {
            if self.pending_nibble.is_some() {
                self.notice("Complete the hex byte or press Backspace to cancel it.");
                return UiAction::Continue;
            }
            return self.dispatch(Command::SaveCopy);
        }
        if matches!(
            (key.code, key.modifiers),
            (KeyCode::Char('k' | 'K'), KeyModifiers::ALT)
        ) {
            return self.dispatch(Command::PreviewPeChecksum);
        }
        if is_control_char(key, 'u')
            || matches!(
                (key.code, key.modifiers),
                (KeyCode::Char('j' | 'J'), KeyModifiers::ALT)
            )
        {
            return self.dispatch(Command::ReviewPatches);
        }
        if !self.editor.is_editing()
            && (key.code, key.modifiers) == (KeyCode::Backspace, KeyModifiers::NONE)
            && self.return_to_patches()
        {
            return UiAction::Continue;
        }
        if self.editor.is_editing() && self.editor.mode() == ViewMode::Hex {
            let kind = match (key.code, key.modifiers) {
                (KeyCode::F(4), KeyModifiers::NONE) => Some(IntegerEditor::ByteBits),
                (KeyCode::F(5), KeyModifiers::NONE) => Some(IntegerEditor::WordBits),
                (KeyCode::F(6), KeyModifiers::NONE) => Some(IntegerEditor::DwordBits),
                (KeyCode::F(3), KeyModifiers::ALT) => Some(IntegerEditor::DwordValue),
                (KeyCode::F(4), KeyModifiers::ALT) => Some(IntegerEditor::QwordValue),
                _ => None,
            };
            if let Some(kind) = kind {
                return self.dispatch(Command::OpenIntegerEdit(kind));
            }
            if is_control_char(key, 't') {
                self.dialog = Some(Dialog::IntegerChoice(0));
                return UiAction::Continue;
            }
        }
        if matches!(
            (key.code, key.modifiers),
            (KeyCode::Char('='), KeyModifiers::ALT)
        ) || is_control_char(key, 'l')
        {
            return self.dispatch(Command::OpenCalculator);
        }
        if (key.code, key.modifiers) == (KeyCode::F(1), KeyModifiers::ALT) {
            if !self.editor.is_editing() && self.editor.mode() != ViewMode::Text {
                return self.dispatch(Command::ToggleFileOffsets);
            }
            return UiAction::Continue;
        }
        if key.code == KeyCode::F(1)
            && key.modifiers == KeyModifiers::SHIFT
            && !self.editor.is_editing()
        {
            self.open_analysis(AnalysisPage::Profiles);
            return UiAction::Continue;
        }
        if !self.editor.is_editing() {
            let bookmark = match (key.code, key.modifiers) {
                (KeyCode::Char('+'), KeyModifiers::NONE | KeyModifiers::SHIFT) => {
                    Some(BookmarkCommand::Store(BookmarkViewport {
                        top: if self.editor.mode() == ViewMode::Hex {
                            FileOffset::new(self.top.min(self.editor.cursor().get()))
                        } else {
                            self.editor.cursor()
                        },
                        column: if self.editor.mode() == ViewMode::Text {
                            self.text.horizontal().unwrap_or(0) as u16
                        } else {
                            0
                        },
                    }))
                }
                (KeyCode::Char('-'), KeyModifiers::NONE) => Some(BookmarkCommand::Recall),
                (KeyCode::Char('-'), KeyModifiers::ALT) => Some(BookmarkCommand::Delete),
                (KeyCode::Char('0'), KeyModifiers::ALT) => Some(BookmarkCommand::Clear),
                (KeyCode::Char(slot @ '1'..='8'), KeyModifiers::ALT) => {
                    Some(BookmarkCommand::Select(slot as u8 - b'0'))
                }
                _ => None,
            };
            if let Some(command) = bookmark {
                return self.dispatch(Command::Bookmark(command));
            }
        }
        if !self.editor.is_editing() && self.editor.mode() != ViewMode::Text {
            let block_command = match (key.code, key.modifiers) {
                (KeyCode::Char('*'), KeyModifiers::NONE | KeyModifiers::SHIFT) => {
                    // Enhanced keyboard protocols can report auto-repeat separately.
                    if key.kind == KeyEventKind::Repeat {
                        return UiAction::Continue;
                    }
                    Some(Command::ToggleBlock)
                }
                (KeyCode::Char('['), KeyModifiers::NONE) => {
                    Some(Command::GotoBlockBoundary(BlockBoundary::First))
                }
                (KeyCode::Char(']'), KeyModifiers::NONE) => {
                    Some(Command::GotoBlockBoundary(BlockBoundary::Last))
                }
                (KeyCode::Char('*'), mods) if mods - KeyModifiers::SHIFT == KeyModifiers::ALT => {
                    Some(Command::ResizeBlock)
                }
                (KeyCode::Char('*' | 'k' | 'K'), mods)
                    if mods - KeyModifiers::SHIFT == KeyModifiers::CONTROL =>
                {
                    Some(Command::SelectWholeBlock)
                }
                _ => None,
            };
            if let Some(command) = block_command {
                let previous = self.editor.block_selection();
                let action = self.dispatch(command);
                if self.editor.block_selection() != previous {
                    self.notice(match self.editor.block_selection() {
                        Some(block) if block.is_marking => "Marking block | * finish | Esc cancel",
                        Some(_) => "Block marked | [ first | ] last | * clear",
                        None => "Block cleared",
                    });
                }
                return action;
            }
        }
        if !self.editor.is_editing()
            && ((key.code, key.modifiers) == (KeyCode::F(6), KeyModifiers::ALT)
                || is_control_char(key, 'w'))
        {
            return self.dispatch(Command::OpenStrings);
        }
        if !self.editor.is_editing()
            && (key.code, key.modifiers) == (KeyCode::Backspace, KeyModifiers::NONE)
            && self.return_to_strings()
        {
            return UiAction::Continue;
        }
        if self.editor.mode() != ViewMode::Text && key.modifiers == KeyModifiers::SHIFT {
            match key.code {
                KeyCode::F(9) if !self.editor.is_editing() => {
                    return self.dispatch(Command::OpenCursorOffsets(CursorOffsetMenu::Table));
                }
                KeyCode::F(10) if !self.editor.is_editing() => {
                    return self.dispatch(Command::OpenCursorOffsets(CursorOffsetMenu::Absolute));
                }
                KeyCode::F(11)
                    if !self.editor.is_editing() && self.editor.mode() == ViewMode::Hex =>
                {
                    return self.dispatch(Command::OpenCursorOffsets(CursorOffsetMenu::Relative));
                }
                KeyCode::F(2) if !self.editor.is_editing() => return self.confirm_delete_block(),
                KeyCode::F(5) if !self.editor.is_editing() => {
                    return self.confirm_block_transfer(BlockTransfer::Copy);
                }
                KeyCode::F(6) if !self.editor.is_editing() => {
                    return self.confirm_block_transfer(BlockTransfer::Move);
                }
                KeyCode::F(3) => {
                    if self.editor.is_read_only() {
                        self.notice("The document is open read-only");
                    } else {
                        self.open_prompt(PromptKind::Insert);
                    }
                    return UiAction::Continue;
                }
                _ => {}
            }
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return self.control_key(key);
        }
        if key.code == KeyCode::F(7)
            && key.modifiers == KeyModifiers::SHIFT
            && !self.editor.is_editing()
        {
            self.repeat_search();
            return UiAction::Continue;
        }
        if key.code == KeyCode::F(9) && key.modifiers == KeyModifiers::ALT && self.code_navigation()
        {
            return self.dispatch(Command::ToggleReferenceAlignment);
        }
        if (key.code, key.modifiers) == (KeyCode::F(2), KeyModifiers::ALT)
            && self.editor.is_editing()
            && self.editor.mode() == ViewMode::Code
        {
            return self.dispatch(Command::NopInstruction);
        }
        if (key.code, key.modifiers) == (KeyCode::F(2), KeyModifiers::ALT)
            && !self.editor.is_editing()
            && self.editor.mode() != ViewMode::Text
        {
            return self.open_fill();
        }
        if key.modifiers.contains(KeyModifiers::ALT)
            || (!matches!(key.code, KeyCode::Char(_)) && !key.modifiers.is_empty())
        {
            self.clear_hex_entry();
            self.notice("This modified binding is not implemented; F1 lists available commands");
            return UiAction::Continue;
        }

        if self.text_navigation()
            && let Some(action) = self.text_key(key.code)
        {
            return action;
        }

        match key.code {
            KeyCode::Esc => self.cancel_or_exit(),
            KeyCode::F(1) => {
                let topic = if self.editor.is_editing() {
                    HelpTopic::Edit(self.editor.mode())
                } else {
                    HelpTopic::View(self.editor.mode())
                };
                self.dialog = Some(Dialog::Help(
                    Help::new(topic).with_jump_table(self.editor.jump_table()),
                ));
                UiAction::Continue
            }
            KeyCode::Left if self.hex_digit_navigation() => self.move_hex_digit(false),
            KeyCode::Right if self.hex_digit_navigation() => self.move_hex_digit(true),
            KeyCode::Right if self.editor.mode() == ViewMode::Hex => self.move_hex_byte(true),
            KeyCode::Left => self.dispatch(Command::Move(-1)),
            KeyCode::Right => self.dispatch(Command::Move(1)),
            KeyCode::Up if self.code_navigation() => self.dispatch(Command::MoveCode(-1)),
            KeyCode::Down if self.code_navigation() => self.dispatch(Command::MoveCode(1)),
            KeyCode::PageUp if self.code_navigation() => self.page_code(false),
            KeyCode::PageDown if self.code_navigation() => self.page_code(true),
            KeyCode::Home if self.code_navigation() => self.dispatch(Command::ResyncCode),
            KeyCode::End if self.code_navigation() => {
                self.dispatch(Command::MoveCode(self.visible_rows.saturating_sub(1) as i32))
            }
            KeyCode::Up if self.editor.mode() == ViewMode::Hex => self.move_hex_row(false),
            KeyCode::Down if self.editor.mode() == ViewMode::Hex => self.move_hex_row(true),
            KeyCode::Home if self.editor.mode() == ViewMode::Hex => self.hex_row_edge(false),
            KeyCode::End if self.editor.mode() == ViewMode::Hex => self.hex_row_edge(true),
            KeyCode::Up => self.dispatch(Command::Move(-(self.bytes_per_row as i64))),
            KeyCode::Down => self.dispatch(Command::Move(self.bytes_per_row as i64)),
            KeyCode::PageUp if self.editor.mode() == ViewMode::Hex => self.page_hex(false),
            KeyCode::PageDown if self.editor.mode() == ViewMode::Hex => self.page_hex(true),
            KeyCode::PageUp => self.dispatch(Command::Move(-self.page_step())),
            KeyCode::PageDown => self.dispatch(Command::Move(self.page_step())),
            KeyCode::Home => {
                let cursor = self.editor.cursor().get();
                let column = cursor.saturating_sub(self.top) % self.bytes_per_row as u64;
                self.dispatch(Command::Goto(FileOffset::new(cursor - column)))
            }
            KeyCode::End => {
                let offset = self.editor.cursor().get();
                let column = offset.saturating_sub(self.top) % self.bytes_per_row as u64;
                let remaining = self.bytes_per_row as u64 - 1 - column;
                self.dispatch(Command::Goto(FileOffset::new(
                    offset.saturating_add(remaining),
                )))
            }
            _ if self.editor.is_editing() => self.edit_key(key.code),
            _ => self.view_key(key.code),
        }
    }

    fn has_input_caret(&self) -> bool {
        if self.screen_export.is_some()
            || matches!(self.save_display, Some(SaveDisplay::CopyPath(_)))
        {
            return true;
        }
        if self.reopen_required
            || self.save_display.is_some()
            || self.export_in_progress
            || self.import_in_progress
            || self.patch_export_in_progress
            || self.editor.is_searching()
            || self.editor.block_fill_position().is_some()
            || self.editor.block_transfer_position().is_some()
        {
            return false;
        }
        match self.dialog.as_ref() {
            Some(Dialog::Input(_) | Dialog::Fill(_)) => true,
            Some(Dialog::Search(search)) => search.help.is_none(),
            Some(Dialog::TextEncoding(picker)) => picker.has_caret(),
            Some(Dialog::Strings(strings)) => strings.has_caret(),
            Some(Dialog::Patches(patches)) => patches.has_caret(),
            Some(Dialog::Calculator) => self.calculator.help.is_none(),
            Some(Dialog::Assembly(input)) => input.has_caret(),
            Some(Dialog::Integer(input)) => input.help.is_none(),
            Some(Dialog::BlockWrite(dialog)) => dialog.focus != block::BlockField::Format,
            Some(Dialog::BlockRead(form)) => !form.reviewing(),
            None => {
                self.editor.is_editing()
                    && (!self.editor.document().is_empty() || self.editor.is_inserting())
            }
            _ => false,
        }
    }

    fn clear_hex_entry(&mut self) {
        self.pending_nibble = None;
        self.pointed_low_nibble = false;
    }

    fn hex_caret_on_low_digit(&self) -> bool {
        self.pending_nibble.is_some() || self.pointed_low_nibble
    }

    fn editing_caret_visible(&self) -> bool {
        self.editor.is_editing()
            && self.dialog.is_none()
            && self.screen_export.is_none()
            && self.save_display.is_none()
    }

    fn page_step(&self) -> i64 {
        (self.visible_rows.max(1) * self.bytes_per_row) as i64
    }

    fn page_code(&mut self, forward: bool) -> UiAction {
        let selected = self.code_viewport.selected_line.min(self.visible_rows - 1) as i32;
        let page = self.visible_rows as i32;
        if forward {
            let origin = self.editor.cursor();
            let action = self.dispatch(Command::MoveCode(page - selected));
            if self.editor.cursor() != origin {
                self.top = self.editor.cursor().get();
            }
            return action;
        }
        if selected > 0 {
            self.dispatch(Command::MoveCode(-selected));
        }
        let origin = self.editor.cursor().get();
        if origin == 0 {
            self.top = 0;
            return UiAction::Continue;
        }
        self.dispatch(Command::MoveCode(-page));
        self.top = self.editor.cursor().get();
        // Page Up lands at the end of the preceding page. Retain the
        // preceding page's origin while walking back to its last full row.
        self.dispatch(Command::MoveCode(page - 1));
        if self.editor.cursor().get() >= origin {
            self.dispatch(Command::Goto(FileOffset::new(self.top)));
        }
        UiAction::Continue
    }

    fn code_navigation(&self) -> bool {
        self.editor.mode() == ViewMode::Code && !self.editor.is_editing()
    }

    fn cancel_or_exit(&mut self) -> UiAction {
        if self.editor.is_editing() {
            let action = self.dispatch(Command::DiscardEdit);
            if let Some((offset, top)) = self.hex_edit_origin.take() {
                let restore = if offset.get() == self.editor.document().len() {
                    Command::GotoHexEof
                } else {
                    Command::Goto(offset)
                };
                self.dispatch(restore);
                self.top = top;
                self.hex_unaligned = true;
            }
            self.hint("Pending edits discarded; viewing original bytes. Esc quits");
            action
        } else if self
            .editor
            .block_selection()
            .is_some_and(|block| block.is_marking)
        {
            let action = self.dispatch(Command::ClearBlock);
            self.notice("Block marking canceled");
            action
        } else {
            self.request_exit(UiAction::Exit)
        }
    }

    fn request_exit(&mut self, action: UiAction) -> UiAction {
        if self.editor.document().is_dirty() {
            // No frontend path should create this state. Retain a defensive
            // barrier if a future command leaves an overlay outside edit mode.
            self.notice("Pending edits exist; resolve the edit transaction before exiting");
            UiAction::Continue
        } else {
            action
        }
    }

    fn begin_edit(&mut self) -> UiAction {
        let hex_origin = (self.editor.mode() == ViewMode::Hex && !self.editor.is_editing())
            .then(|| (self.editor.cursor(), self.top));
        self.entry_column = match self.editor.mode() {
            ViewMode::Hex | ViewMode::Code => EntryColumn::Hex,
            ViewMode::Text => EntryColumn::Ascii,
        };
        self.editor.refresh_analysis();
        self.edit_format = self.editor.executable().map(|image| image.format);
        self.hint("Editing: F9 saves; Esc discards; F3 restores byte; Backspace restores previous");
        let action = self.dispatch(Command::BeginEdit);
        if self.editor.is_editing() {
            if hex_origin.is_some() {
                self.hex_edit_origin = hex_origin;
            }
            self.file_access = FileAccess::Write;
            if let Some(message) = self.replacement_notice {
                self.notice(message);
            }
        }
        action
    }

    fn save(&mut self) -> UiAction {
        if self.pending_nibble.is_some() {
            self.notice(
                "Incomplete hex byte: enter its second digit, or Backspace to cancel the digit",
            );
            return UiAction::Continue;
        }
        self.dispatch(Command::Save)
    }

    fn view_key(&mut self, code: KeyCode) -> UiAction {
        match code {
            KeyCode::F(2) if self.editor.mode() != ViewMode::Text => {
                self.dispatch(Command::ExportBlock)
            }
            KeyCode::Enter => {
                self.hint("Mode changed; Shift+F1/Ctrl+A selects the Code architecture");
                self.dispatch(Command::CycleMode)
            }
            KeyCode::F(4) => {
                let selected = match self.editor.mode() {
                    ViewMode::Text => ModeChoice::Text,
                    ViewMode::Hex => ModeChoice::Hex,
                    ViewMode::Code => ModeChoice::Code,
                };
                self.dialog = Some(Dialog::Mode(ModePicker {
                    selected,
                    pointer: mouse::ListPointer::default(),
                }));
                UiAction::Continue
            }
            KeyCode::F(3) => self.begin_edit(),
            KeyCode::F(5) => {
                self.open_prompt(PromptKind::Goto);
                UiAction::Continue
            }
            KeyCode::F(6) if self.editor.mode() != ViewMode::Text => {
                self.dispatch(Command::FindReferences)
            }
            KeyCode::F(7) => {
                self.open_search_prompt();
                UiAction::Continue
            }
            KeyCode::F(8) => {
                self.open_analysis(AnalysisPage::Overview);
                UiAction::Continue
            }
            KeyCode::Backspace => self.dispatch(Command::ReturnNavigation),
            KeyCode::Char('/') if self.code_navigation() => self.dispatch(Command::ResyncCode),
            KeyCode::Char(label) => match self.editor.jump_table().command(label) {
                Some(command) if self.code_navigation() => self.dispatch(command),
                Some(Command::ReturnBranch)
                    if self.editor.mode() == ViewMode::Hex
                        && self.editor.has_data_operand_return() =>
                {
                    self.dispatch(Command::ReturnBranch)
                }
                _ => UiAction::Continue,
            },
            KeyCode::Insert if self.editor.mode() != ViewMode::Text => {
                self.dispatch(Command::ToggleInsert)
            }
            KeyCode::F(9) => self.dispatch(Command::BrowseFiles),
            KeyCode::F(10) => self.request_exit(UiAction::ExitKeepTimestamp),
            KeyCode::Tab => self.dispatch(Command::FileNavigation(FileNavigation::NextRecent)),
            KeyCode::F(_) | KeyCode::Insert | KeyCode::Delete => {
                self.notice(
                    "This command is not implemented; F1 lists the available raw-byte commands",
                );
                UiAction::Continue
            }
            _ => UiAction::Continue,
        }
    }

    fn edit_key(&mut self, code: KeyCode) -> UiAction {
        match code {
            KeyCode::F(9) => self.save(),
            KeyCode::F(10) if self.editor.mode() != ViewMode::Text => self.confirm_truncate(),
            KeyCode::Insert if self.editor.mode() == ViewMode::Hex => {
                self.dispatch(Command::ToggleInsert)
            }
            KeyCode::Delete
                if self.editor.is_inserting()
                    && self.editor.cursor().get() < self.editor.document().len() =>
            {
                self.dispatch(Command::DeleteBytes(1))
            }
            KeyCode::Enter | KeyCode::F(2) if self.editor.mode() == ViewMode::Code => {
                self.dispatch(Command::OpenAssembly)
            }
            KeyCode::Tab => {
                self.clear_hex_entry();
                self.entry_column = match self.entry_column {
                    EntryColumn::Hex => EntryColumn::Ascii,
                    EntryColumn::Ascii => EntryColumn::Hex,
                };
                self.hint(match self.entry_column {
                    EntryColumn::Hex => {
                        "Hex entry: type two digits per byte; F9 saves; Esc discards"
                    }
                    EntryColumn::Ascii => {
                        "ASCII entry: type printable ASCII bytes; F9 saves; Esc discards"
                    }
                });
                UiAction::Continue
            }
            KeyCode::Backspace if self.pending_nibble.is_some() => {
                self.clear_hex_entry();
                self.hint("Pending hex digit cancelled; document unchanged");
                UiAction::Continue
            }
            KeyCode::Backspace => self.restore_edit_byte(true),
            KeyCode::Char(character) => self.enter_character(character),
            KeyCode::F(3) => self.restore_edit_byte(false),
            _ => {
                self.clear_hex_entry();
                self.notice(
                    "Edit binding unavailable; F1 help, F9 save, Esc discard, Tab hex/ASCII",
                );
                UiAction::Continue
            }
        }
    }

    fn restore_edit_byte(&mut self, previous: bool) -> UiAction {
        if !previous
            && self.editor.mode() == ViewMode::Hex
            && !self.editor.is_inserting()
            && self.editor.cursor().get() == self.editor.document().len()
        {
            return UiAction::Continue;
        }
        let at_start = self.editor.cursor().get() == 0;
        let low = previous && self.hex_digit_navigation() && self.pointed_low_nibble;
        let command = if previous {
            Command::RestorePreviousByte
        } else {
            Command::RestoreByte
        };
        match self.editor.dispatch(command) {
            Ok(_) => {
                self.clear_hex_entry();
                self.pointed_low_nibble = low;
                if previous {
                    self.hint(if at_start {
                        "No previous byte at start of file"
                    } else {
                        "Previous byte restored; F9 saves; Esc discards"
                    });
                } else {
                    if self.editor.mode() == ViewMode::Hex && !self.editor.is_inserting() {
                        self.move_hex_byte(true);
                    }
                    self.hint("Original byte restored; F9 saves; Esc discards");
                }
            }
            Err(error) => self.notice(error.to_string()),
        }
        UiAction::Continue
    }

    fn enter_character(&mut self, character: char) -> UiAction {
        if self.editor.mode() == ViewMode::Hex
            && !self.editor.is_inserting()
            && self.editor.cursor().get() == self.editor.document().len()
        {
            self.notice("End of file; use Insert to append bytes");
            return UiAction::Continue;
        }
        match self.entry_column {
            EntryColumn::Hex => {
                let Some(digit) = character.to_digit(16).filter(|_| character.is_ascii()) else {
                    self.clear_hex_entry();
                    self.notice("Hex entry requires digits 0-9 or A-F; Tab selects ASCII entry");
                    return UiAction::Continue;
                };
                let mut high = self.pending_nibble.take();
                if self.pointed_low_nibble {
                    let offset = self.editor.cursor();
                    let mut byte = [0];
                    match self.editor.document_mut().read_at(offset, &mut byte) {
                        Ok(1) => high = Some(byte[0] >> 4),
                        Ok(_) => {
                            self.notice("The selected byte is unavailable");
                            return UiAction::Continue;
                        }
                        Err(error) => {
                            self.notice(format!("Cannot read the selected byte: {error}"));
                            return UiAction::Continue;
                        }
                    }
                }
                if let Some(high) = high {
                    self.hint(if self.editor.is_inserting() {
                        "Byte inserted; F9/Ctrl+S saves; Esc discards"
                    } else {
                        "Byte overwrite applied; F9/Ctrl+S saves; Esc discards"
                    });
                    self.dispatch(Command::WriteByte((high << 4) | digit as u8))
                } else {
                    self.pending_nibble = Some(digit as u8);
                    self.hint(format!(
                        "Pending hex {digit:X}_: enter the second digit; document is unchanged"
                    ));
                    UiAction::Continue
                }
            }
            EntryColumn::Ascii => {
                if !character.is_ascii() || character.is_ascii_control() {
                    self.notice(
                        "ASCII entry accepts printable bytes only; use hex for other bytes",
                    );
                    UiAction::Continue
                } else {
                    self.hint(if self.editor.is_inserting() {
                        "Byte inserted; F9/Ctrl+S saves; Esc discards"
                    } else {
                        "Byte overwrite applied; F9/Ctrl+S saves; Esc discards"
                    });
                    self.dispatch(Command::WriteByte(character as u8))
                }
            }
        }
    }

    fn control_key(&mut self, key: KeyEvent) -> UiAction {
        if key.modifiers == KeyModifiers::CONTROL
            && matches!(
                key.code,
                KeyCode::Left | KeyCode::Right | KeyCode::PageUp | KeyCode::PageDown
            )
        {
            match self.editor.mode() {
                ViewMode::Hex => return self.shift_hex_view(key.code),
                ViewMode::Text if self.text_navigation() => return self.shift_text_view(key.code),
                _ => {}
            }
        }
        if key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::F(2) {
            return self.dispatch(Command::OpenBlockImport);
        }
        if key.modifiers == KeyModifiers::CONTROL && !self.editor.is_editing() {
            let navigation = match key.code {
                KeyCode::Backspace | KeyCode::Char('h') => Some(FileNavigation::History),
                KeyCode::F(9) => Some(FileNavigation::Arguments),
                KeyCode::F(11) => Some(FileNavigation::PreviousArgument),
                KeyCode::F(12) => Some(FileNavigation::NextArgument),
                _ => None,
            };
            if let Some(navigation) = navigation {
                return self.dispatch(Command::FileNavigation(navigation));
            }
        }
        if key.modifiers.intersects(
            KeyModifiers::ALT | KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META,
        ) {
            self.clear_hex_entry();
            self.notice("This modifier combination is not implemented");
            return UiAction::Continue;
        }
        match key.code {
            KeyCode::F(5) | KeyCode::Char('x' | 'X') if key.modifiers == KeyModifiers::CONTROL => {
                self.dispatch(Command::OpenDisplayBase)
            }
            KeyCode::F(1)
                if key.modifiers == KeyModifiers::CONTROL && !self.editor.is_editing() =>
            {
                self.cycle_bitness()
            }
            KeyCode::F(8) if key.modifiers == KeyModifiers::CONTROL && self.text_navigation() => {
                self.open_text_encoding(true);
                UiAction::Continue
            }
            KeyCode::F(6) if key.modifiers == KeyModifiers::CONTROL && self.text_navigation() => {
                self.toggle_text_tabs()
            }
            KeyCode::F(6) | KeyCode::Char('t' | 'T')
                if key.modifiers == KeyModifiers::CONTROL && self.code_navigation() =>
            {
                self.dispatch(Command::NextReference)
            }
            KeyCode::Char('d' | 'D')
                if key.modifiers == KeyModifiers::CONTROL
                    && !self.editor.is_editing()
                    && self.editor.mode() != ViewMode::Text =>
            {
                self.dispatch(Command::FindReferences)
            }
            KeyCode::Char('b' | 'B') if !self.editor.is_editing() => self.cycle_bitness(),
            KeyCode::Char('b' | 'B') if self.editor.mode() == ViewMode::Hex => {
                self.dispatch(Command::ToggleInsert)
            }
            KeyCode::Char('a' | 'A') if !self.editor.is_editing() => {
                self.open_analysis(AnalysisPage::Profiles);
                UiAction::Continue
            }
            KeyCode::Char('o' | 'O') if !self.editor.is_editing() => {
                self.open_analysis(AnalysisPage::Overview);
                UiAction::Continue
            }
            KeyCode::End if key.modifiers == KeyModifiers::CONTROL && self.text_navigation() => {
                self.text_end()
            }
            KeyCode::Home | KeyCode::End => {
                let offset = if key.code == KeyCode::Home {
                    0
                } else {
                    let len = self.editor.document().len();
                    if self.editor.is_inserting() {
                        len
                    } else {
                        len.saturating_sub(1)
                    }
                };
                if self.editor.mode() == ViewMode::Hex && !self.editor.is_editing() {
                    let stride = self.bytes_per_row as u64;
                    let target_row = offset / stride;
                    self.top = target_row.saturating_sub(self.visible_rows as u64 - 1) * stride;
                    self.hex_unaligned = false;
                }
                let action = self.dispatch(Command::Goto(FileOffset::new(offset)));
                self.editor.reset_search_origin();
                action
            }
            KeyCode::Char('e' | 'E') => self.begin_edit(),
            KeyCode::Char('s' | 'S') => self.save(),
            KeyCode::Char('z' | 'Z') => self.dispatch(Command::Undo),
            KeyCode::Char('y' | 'Y') => self.dispatch(Command::Redo),
            KeyCode::Char('g' | 'G') if !self.editor.is_editing() => {
                self.open_prompt(PromptKind::Goto);
                UiAction::Continue
            }
            KeyCode::Char('f' | 'F') if !self.editor.is_editing() => {
                self.open_search_prompt();
                UiAction::Continue
            }
            KeyCode::Enter | KeyCode::Char('r' | 'R') if !self.editor.is_editing() => {
                self.repeat_search();
                UiAction::Continue
            }
            KeyCode::Char('c' | 'C') if !self.editor.is_editing() => self.cancel_or_exit(),
            _ => {
                self.clear_hex_entry();
                self.notice(
                    "Binding unavailable in this context; F1 help; Esc cancels or discards editing",
                );
                UiAction::Continue
            }
        }
    }

    fn open_prompt(&mut self, kind: PromptKind) {
        if kind != PromptKind::Insert {
            self.clear_hex_entry();
        }
        self.dialog = Some(Dialog::Input(InputDialog {
            kind,
            input: String::new(),
            error: None,
        }));
    }

    fn dialog_key(&mut self, key: KeyEvent) -> UiAction {
        let Some(dialog) = self.dialog.take() else {
            return UiAction::Continue;
        };
        let mut input = match dialog {
            Dialog::Calculator => {
                self.calculator_key(key);
                return UiAction::Continue;
            }
            Dialog::BlockWrite(dialog) => return self.block_write_key(dialog, key),
            Dialog::Extensions(picker) => return self.extension_key(picker, key),
            Dialog::BlockRead(dialog) => return self.block_read_key(dialog, key),
            Dialog::Fill(input) => return self.fill_key(input, key),
            Dialog::Integer(panel) => return self.integer_key(panel, key),
            Dialog::IntegerChoice(index) => return self.integer_choice_key(index, key),
            Dialog::Assembly(input) => {
                self.assembly_key(input, key);
                return UiAction::Continue;
            }
            Dialog::Search(search) => {
                self.search_key(search, key);
                return UiAction::Continue;
            }
            Dialog::Analysis(dialog) => {
                self.analysis_key(dialog, key);
                return UiAction::Continue;
            }
            Dialog::Strings(strings) => {
                self.strings_key(strings, key);
                return UiAction::Continue;
            }
            Dialog::Patches(patches) => return self.patches_key(patches, key),
            Dialog::PeChecksum(dialog) => {
                self.checksum_key(dialog, key);
                return UiAction::Continue;
            }
            Dialog::LogicalSection(section) => {
                self.logical_section_key(section, key);
                return UiAction::Continue;
            }
            Dialog::TextEncoding(picker) => {
                self.text_encoding_key(picker, key);
                return UiAction::Continue;
            }
            Dialog::ReferenceMiss if self.return_from_string_reference() => {
                return UiAction::Continue;
            }
            _ if key.code == KeyCode::Esc || is_control_char(key, 'c') => {
                self.hint("Dialog canceled");
                return UiAction::Continue;
            }
            Dialog::SearchNotice(message) => {
                if key.code != KeyCode::Enter || !key.modifiers.is_empty() {
                    self.dialog = Some(Dialog::SearchNotice(message));
                }
                return UiAction::Continue;
            }
            Dialog::ReferenceMiss => return UiAction::Continue,
            Dialog::BlockTransfer(mut confirmation) => {
                match (key.code, key.modifiers) {
                    (KeyCode::Esc | KeyCode::Char('n' | 'N'), KeyModifiers::NONE)
                    | (KeyCode::Char('N'), KeyModifiers::SHIFT) => {}
                    (KeyCode::Char('y' | 'Y'), KeyModifiers::NONE)
                    | (KeyCode::Char('Y'), KeyModifiers::SHIFT) => {
                        if let Err(error) = self
                            .editor
                            .start_block_transfer(confirmation.transfer, confirmation.placement)
                        {
                            self.notice(error.to_string());
                        }
                    }
                    (KeyCode::Insert, KeyModifiers::NONE)
                    | (KeyCode::Char('b' | 'B'), KeyModifiers::CONTROL) => {
                        confirmation.placement = match confirmation.placement {
                            BlockPlacement::Insert => BlockPlacement::Overwrite,
                            BlockPlacement::Overwrite => BlockPlacement::Insert,
                        };
                        self.dialog = Some(Dialog::BlockTransfer(confirmation));
                    }
                    _ => self.dialog = Some(Dialog::BlockTransfer(confirmation)),
                }
                return UiAction::Continue;
            }
            Dialog::Resize(confirmation) => {
                if key.code == KeyCode::Enter && key.modifiers.is_empty() {
                    if let Err(error) = self.apply_structural_edit(confirmation.command) {
                        self.notice(error);
                    }
                } else {
                    self.dialog = Some(Dialog::Resize(confirmation));
                }
                return UiAction::Continue;
            }
            Dialog::CursorOffsets(dialog) => return self.cursor_offset_key(dialog, key),
            Dialog::Input(input) => input,
            Dialog::Help(mut help) => {
                if !help.closes(key) {
                    self.dialog = Some(Dialog::Help(help));
                }
                return UiAction::Continue;
            }
            Dialog::LineFeed(selected) => {
                self.text_line_feed_key(selected, key);
                return UiAction::Continue;
            }
            Dialog::Mode(mut picker) => {
                picker.pointer.reset();
                if key.modifiers.is_empty() {
                    picker.selected = match (key.code, picker.selected) {
                        (KeyCode::Up, ModeChoice::Code) => ModeChoice::Hex,
                        (KeyCode::Up, ModeChoice::Hex) => ModeChoice::Text,
                        (KeyCode::Down, ModeChoice::Text) => ModeChoice::Hex,
                        (KeyCode::Down, ModeChoice::Hex) => ModeChoice::Code,
                        _ => picker.selected,
                    };
                    if key.code == KeyCode::F(4) {
                        self.dispatch(Command::CycleMode);
                        self.hint(format!("{} view selected", self.editor.mode()));
                        return UiAction::Continue;
                    }
                    let mode = match key.code {
                        KeyCode::F(1) => Some(ViewMode::Text),
                        KeyCode::F(2) => Some(ViewMode::Hex),
                        KeyCode::F(3) => Some(ViewMode::Code),
                        KeyCode::Enter => Some(match picker.selected {
                            ModeChoice::Text => ViewMode::Text,
                            ModeChoice::Hex => ViewMode::Hex,
                            ModeChoice::Code => ViewMode::Code,
                        }),
                        _ => None,
                    };
                    if let Some(mode) = mode {
                        self.dispatch(Command::SetMode(mode));
                        self.hint(format!("{mode} view selected; cursor unchanged"));
                        return UiAction::Continue;
                    }
                }
                self.dialog = Some(Dialog::Mode(picker));
                return UiAction::Continue;
            }
        };
        match key.code {
            KeyCode::F(5) | KeyCode::Char('x' | 'X')
                if input.kind == PromptKind::DisplayBase
                    && key.modifiers == KeyModifiers::CONTROL =>
            {
                return self.dispatch(Command::SetDisplayBase(
                    hiewbie_core::DisplayBaseRequest::CurrentAt(0),
                ));
            }
            KeyCode::Enter => match self.apply_prompt(&input) {
                Ok(()) => return UiAction::Continue,
                Err(error) => input.error = Some(escaped_text(&error)),
            },
            KeyCode::Backspace => {
                input.input.pop();
                input.error = None;
            }
            _ if is_control_char(key, 'u') => {
                input.input.clear();
                input.error = None;
            }
            KeyCode::Char(character)
                if !character.is_control()
                    && !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                if input.input.len() + character.len_utf8() <= 64 {
                    input.input.push(character);
                    input.error = None;
                } else {
                    input.error = Some("Input limit reached".into());
                }
            }
            _ => {}
        }
        self.dialog = Some(Dialog::Input(input));
        UiAction::Continue
    }

    fn apply_prompt(&mut self, prompt: &InputDialog) -> Result<(), String> {
        match prompt.kind {
            PromptKind::Insert => {
                let mut fields = prompt.input.split_whitespace();
                let count = fields.next().ok_or("Enter an insertion length in hex")?;
                let digits = count
                    .strip_prefix("0x")
                    .or_else(|| count.strip_prefix("0X"))
                    .unwrap_or(count);
                let length =
                    u64::from_str_radix(digits, 16).map_err(|_| "Invalid insertion length")?;
                let byte = if let Some(value) = fields.next() {
                    if value.len() != 2 {
                        return Err("The fill byte needs two hex digits".into());
                    }
                    u8::from_str_radix(value, 16).map_err(|_| "Invalid fill byte")?
                } else {
                    0
                };
                if length == 0 || fields.next().is_some() {
                    return Err("Enter a nonzero length and an optional fill byte".into());
                }
                self.apply_structural_edit(Command::InsertFill { length, byte })
            }
            PromptKind::Goto => {
                self.editor
                    .goto_expression(&prompt.input)
                    .map_err(|error| error.to_string())?;
                if self.editor.mode() == ViewMode::Hex {
                    let stride = self.bytes_per_row as u64;
                    let half_page = self.page_step() as u64 / 2;
                    let first = self.editor.cursor().get().saturating_sub(half_page);
                    self.top = first - first % stride;
                    self.hex_unaligned = false;
                }
                self.hint(format!("File offset {:016X}", self.editor.cursor().get()));
                Ok(())
            }
            PromptKind::DisplayBase => {
                let request =
                    hiewbie_core::DisplayBaseRequest::parse(&prompt.input).map_err(|error| {
                        match error {
                            hiewbie_core::Error::InvalidGoto(reason) => reason.to_owned(),
                            error => error.to_string(),
                        }
                    })?;
                self.editor
                    .dispatch(Command::SetDisplayBase(request))
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            }
            PromptKind::RawBase => {
                let base = analysis::parse_base(&prompt.input)?;
                self.editor
                    .dispatch(Command::SetRawBase(VirtualAddress::new(base)))
                    .map_err(|error| error.to_string())?;
                self.notice(format!(
                    "Raw address base {base:016X}; decoder selection is independent"
                ));
                Ok(())
            }
        }
    }
}

fn is_control_char(key: KeyEvent, expected: char) -> bool {
    key.modifiers.contains(KeyModifiers::CONTROL)
        && !key.modifiers.contains(KeyModifiers::ALT)
        && matches!(key.code, KeyCode::Char(character) if character.eq_ignore_ascii_case(&expected))
}
