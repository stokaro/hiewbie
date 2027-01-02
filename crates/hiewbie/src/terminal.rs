//! Thin native terminal adapter over the portable document and command model.

mod address_map;
mod analysis;
mod annotations;
#[cfg(all(test, not(target_os = "freebsd")))]
mod archive_member_tests;
mod archive_open;
mod assembly;
mod backend;
mod background;
mod base;
mod block;
mod block_read;
mod calculator;
mod code_view;
#[cfg(test)]
#[path = "../../../tests/fixtures/elf_compression.rs"]
mod compression_fixture;
mod cursor_offsets;
mod decoder_chooser;
mod differences;
mod dos_header;
mod extensions;
mod file_summary;
mod fill;
mod header_cells;
mod help;
mod hem;
#[cfg(windows)]
mod hem_console;
mod hex_clipboard;
mod hex_view;
mod highlight;
mod input;
mod integer_edit;
mod key_hints;
mod key_report;
mod legacy_exports;
mod license;
mod lifecycle;
#[cfg(test)]
#[path = "../../../tests/fixtures/linear_images.rs"]
mod linear_fixture;
mod linear_header;
mod list_scroll;
mod list_window;
mod live;
mod logical_section;
mod macro_slots;
mod macros;
mod member;
mod message_window;
mod mode_view;
mod mouse;
mod multi_search;
mod name_transfer;
mod ne_header;
mod netware_header;
mod ordinal_names;
mod palette;
mod paste_review;
mod patch_groups;
mod patches;
mod pe_checksum;
mod pe_exceptions;
mod pe_exports;
mod pe_header;
mod pe_imports;
mod pe_raw_imports;
mod pe_resources;
mod pending;
mod portable_header;
mod print;
mod references;
mod relocations;
mod render;
mod replace_run;
mod replacement;
mod restore_offer;
mod save;
mod saved_undo;
mod scan_io;
mod screen_export;
mod search;
mod staging;
mod strings;
mod structures;
mod symbol_info;
mod symbol_table_filter;
mod symbols;
mod te_header;
#[cfg(test)]
mod tests;
mod text_encoding;
mod text_native;
mod text_patch;
mod text_ruler;
mod text_view;
mod transform;
mod typeahead;
mod unfinished;
mod wildcard_filter;
#[cfg(windows)]
mod windows_cursor;
#[cfg(all(test, windows))]
mod windows_session_tests;

mod alert_sound;
mod clipboard;
mod command_index;
mod compare;
mod field;
mod file_history;
mod file_picker;
mod file_prompt;
mod modal_keys;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hiewbie::archive::{Opened, Opening};
use hiewbie::file::{
    BlockExport, BlockImport, FileSource, ImportBudget, PatchExport, PatchImport,
    PreviousBlockSource, SaveError, SaveJob, ScreenDestination, TextExportDestination,
};
use hiewbie_core::annotations::{AnnotationDialog, TextAnnotation};
use hiewbie_core::calculator::is_address_text;
use hiewbie_core::formats::{BinaryFormat, VirtualAddress};
use hiewbie_core::{
    BlockBoundary, BlockPattern, BlockPlacement, BlockTransfer, BookmarkCommand, BookmarkViewport,
    ByteSource, Command, CursorOffsetTarget, Document, Editor, Effect, FileNavigation, FileOffset,
    HeaderFieldTarget, RowKey, ViewControl, ViewMode,
};
use ratatui::Terminal;
use ratatui::backend::Backend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::widgets::Block;

use crate::clipboard::Copied;
use crate::settings::cursor::CaretMode;
use crate::startup::FileStartup;

use analysis::{AnalysisDialog, AnalysisPage};
use archive_open::Followed;
use backend::EditorBackend;
use block::{BlockExportRequest, BlockWrite};
use block_read::{BlockRead, ImportRequest, ImportSource};
use calculator::Calculator;
use field::{ADDRESS_DIGITS, Field, History, HistoryMenu, check_paste, normalize_numeric_paste};
use file_history::{FileSession, ListKind, Selection};
use file_picker::{BrowseOutcome, FilePicker};
use help::{Help, HelpTopic};
use input::InputEvent;
pub(crate) use key_report::run as key_report;
use lifecycle::TerminalGuard;
use patches::PatchExportRequest;
use render::FilePreparation;
pub(crate) use restore_offer::RestoreOffer;
use save::{CompletedWrite, DeferredInputs, FileWrite, SaveDestination, SaveDisplay};
use screen_export::{ScreenKey, ScreenPrompt};
use search::SearchDialog;
pub(crate) use text_view::{move_text_rows, text_row_start};

pub(crate) fn printable(byte: u8) -> char {
    if (b' '..=b'~').contains(&byte) {
        char::from(byte)
    } else {
        '.'
    }
}

/// Untrusted filenames and I/O errors must never become terminal instructions.
pub(crate) fn escaped_text(text: &str) -> String {
    hiewbie_core::printable_text(text).into_owned()
}

#[cfg(unix)]
fn escaped_native_name(name: &OsStr) -> String {
    use std::os::unix::ffi::OsStrExt;
    hiewbie_core::file_text(name.as_bytes())
}

/// A Windows path has backslashes of its own, so they stay single.
#[cfg(windows)]
fn escaped_native_name(name: &OsStr) -> String {
    use std::fmt::Write as _;
    use std::os::windows::ffi::OsStrExt;

    let mut result = String::new();
    for character in char::decode_utf16(name.encode_wide()) {
        match character {
            Ok(character) => {
                result.push_str(&escaped_text(character.encode_utf8(&mut [0; 4])));
            }
            Err(error) => {
                let _ = write!(result, "\\u{{{:04X}}}", error.unpaired_surrogate());
            }
        }
    }
    result
}

fn unsafe_terminal_character(character: char) -> bool {
    hiewbie_core::encoding::is_character_entry_control(character)
}

pub(crate) struct OpenedArgument<'a> {
    ui: Ui<FileSource>,
    path: &'a Path,
    startup: FileStartup,
}

impl<'a> OpenedArgument<'a> {
    pub(crate) fn new(
        editor: Editor<FileSource>,
        path: &'a Path,
        earlier: EarlierSave,
        startup: FileStartup,
    ) -> Self {
        let label = editor.document().source().path().as_os_str().to_owned();
        let mut ui = Ui::new_deferred(editor, label);
        ui.report_open_file_constraints(earlier);
        Self { ui, path, startup }
    }

    /// Apply the startup options before the terminal opens, so that an error
    /// reaches the caller as a message and not as a screen. Installed plugins
    /// load first: `--entry` and an address can need the map of one.
    pub(crate) fn apply_startup(
        &mut self,
        profile: &crate::settings::Profile,
    ) -> Result<(), String> {
        self.startup.apply_profile(profile);
        self.ui.extension_directory = crate::settings::extension_directory();
        self.ui.load_claiming_extensions();
        self.startup.apply_interactive(&mut self.ui.editor)
    }
}

/// The file named on the command line.
pub(crate) enum Start<'a> {
    Opened(Box<OpenedArgument<'a>>),
    /// The path is empty because an interrupted save reserved its original.
    /// The session offers to move it back before opening it.
    Restore(Box<RestoreOffer<'a>>),
    /// The path is an archive or leads into one.
    Archive(Box<ArchiveArgument<'a>>),
}

/// A path that the session follows, because an archive can need a password.
pub(crate) struct ArchiveArgument<'a> {
    pub(crate) path: &'a Path,
    pub(crate) opening: Opening,
    pub(crate) startup: FileStartup,
}

impl<'a> Start<'a> {
    const fn path(&self) -> &'a Path {
        match self {
            Self::Opened(argument) => argument.path,
            Self::Restore(offer) => offer.path,
            Self::Archive(archive) => archive.path,
        }
    }
}

/// Ends the session before a document opens. The message is the whole
/// report, without the generic terminal error prefix.
#[derive(Debug)]
pub(crate) struct StartupRefusal(pub(crate) String);

impl std::fmt::Display for StartupRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for StartupRefusal {}

pub(crate) fn run(
    start: Option<Start<'_>>,
    read_only: bool,
    additional_paths: Vec<PathBuf>,
    settings: crate::settings::Settings,
    text_tables: crate::hiew_xlt::TextTables,
    startup_macro: Option<StartupMacro>,
) -> io::Result<()> {
    lifecycle::finish(run_session(
        start,
        read_only,
        additional_paths,
        settings,
        text_tables,
        startup_macro,
        SessionIo {
            writer: io::stdout(),
            poll: TerminalGuard::poll_input,
        },
    ))
}

/// A recording given with `--macro` and where it starts.
pub(crate) struct StartupMacro {
    pub(crate) script: hiewbie_core::CommandScript,
    pub(crate) start: hiewbie_core::PlaybackStart,
}

struct SessionIo<Writer, Poll> {
    writer: Writer,
    poll: Poll,
}

fn redraw_terminal(terminal: &mut Terminal<impl Backend<Error = io::Error>>) -> io::Result<()> {
    // Reset both the physical viewport and Ratatui's back buffer without
    // querying the cursor position. The next frame sets its own cursor.
    terminal.resize(terminal.size()?.into())
}

fn redraw_after_worker_resume(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    resumed: &Cell<bool>,
) -> io::Result<()> {
    if resumed.replace(false) {
        redraw_terminal(terminal)?;
    }
    Ok(())
}

struct SaveFeedback {
    background: Buffer,
    show_at: Instant,
}

/// Open the file of the command line once the terminal is ready.
fn open_at_start(
    source: FileSource,
    read_only: bool,
    mut startup: FileStartup,
    settings: &crate::settings::Settings,
) -> io::Result<(Ui<FileSource>, FileStartup)> {
    let (editor, earlier) = open_document(source, read_only);
    let label = editor.document().source().path().as_os_str().to_owned();
    let mut ui = Ui::new_deferred(editor, label);
    ui.report_open_file_constraints(earlier);
    ui.extension_directory = crate::settings::extension_directory();
    ui.load_claiming_extensions();
    startup.apply_profile(&settings.profile);
    startup
        .apply_interactive(&mut ui.editor)
        .map_err(io::Error::other)?;
    Ok((ui, startup))
}

/// Show the list of files before a document is open. `None` ends the session.
fn open_from_list(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    picker: &mut Option<FilePicker>,
    settings: &crate::settings::Settings,
    read_only: bool,
) -> io::Result<Option<(Ui<FileSource>, FileStartup)>> {
    let preferences = file_picker::Preferences {
        layout: settings.profile.layout,
        read_only,
        archives: settings.profile.archives,
        // Start options need a file on the command line.
        start_options: false,
    };
    let mut held = input::HeldModifiers::default();
    let BrowseOutcome::Open { source, restored } =
        file_picker::browse(terminal, guard, picker, preferences, None, &mut held)?
    else {
        return Ok(None);
    };
    let mut ui = ui_for_picked_file(*source, read_only);
    if restored {
        ui.notice(restore_offer::RESTORED_NOTICE);
    }
    let mut startup = FileStartup::default();
    startup.apply_profile(&settings.profile);
    startup
        .apply_interactive(&mut ui.editor)
        .map_err(io::Error::other)?;
    Ok(Some((ui, startup)))
}

/// Open what the command line names, or show the list of files. `None` ends the
/// session.
fn open_start(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    picker: &mut Option<FilePicker>,
    start: Option<Start<'_>>,
    settings: &crate::settings::Settings,
    read_only: bool,
) -> io::Result<Option<(Ui<FileSource>, FileStartup)>> {
    let (source, startup) = match start {
        None => return open_from_list(terminal, guard, picker, settings, read_only),
        Some(Start::Opened(argument)) => {
            let OpenedArgument { ui, startup, .. } = *argument;
            return Ok(Some((ui, startup)));
        }
        Some(Start::Restore(offer)) => {
            let source = restore_offer::ask(terminal, guard, &offer)?;
            let (mut ui, startup) = open_at_start(source, read_only, offer.startup, settings)?;
            ui.notice(restore_offer::RESTORED_NOTICE);
            return Ok(Some((ui, startup)));
        }
        Some(Start::Archive(archive)) => {
            let mut opening = archive.opening;
            let followed = archive_open::follow(terminal, guard, &mut opening, |frame| {
                frame.render_widget(Block::default().style(render::BASE), frame.area());
            })?;
            let refusal = |message| io::Error::other(StartupRefusal(message));
            let source = match followed {
                Followed::Opened(Opened::Member(source)) => *source,
                Followed::Opened(Opened::File(file)) => {
                    FileSource::open(&file).map_err(|error| {
                        let shown = escaped_native_name(archive.path.as_os_str());
                        refusal(format!("cannot open {shown}: {error}"))
                    })?
                }
                Followed::Opened(Opened::Archive(_)) => unreachable!("the user has answered"),
                Followed::Opened(Opened::Folder(shelf)) => {
                    *picker = Some(FilePicker::listing(shelf)?);
                    return open_from_list(terminal, guard, picker, settings, read_only);
                }
                Followed::Canceled => return Ok(None),
                Followed::Failed(message) => {
                    return Err(refusal(format!("cannot open {message}")));
                }
            };
            (source, archive.startup)
        }
    };
    open_at_start(source, read_only, startup, settings).map(Some)
}

fn run_session(
    start: Option<Start<'_>>,
    read_only: bool,
    additional_paths: Vec<PathBuf>,
    settings: crate::settings::Settings,
    text_tables: crate::hiew_xlt::TextTables,
    startup_macro: Option<StartupMacro>,
    transport: SessionIo<
        impl Write,
        impl FnMut(&mut TerminalGuard, Duration) -> io::Result<Option<InputEvent>>,
    >,
) -> io::Result<()> {
    let SessionIo { writer, mut poll } = transport;
    for warning in settings.warnings.iter().chain(&settings.ini_notices) {
        eprintln!("hiewbie: {}", escaped_text(warning));
    }
    let mut guard = TerminalGuard::enter(settings.profile.mouse)?;
    guard.set_keyboard_flush(settings.profile.kbd_flush);
    guard.set_cursor(settings.profile.cursor);
    field::set_line_edit_mode(settings.profile.line_edit_mode);
    let mut terminal = Terminal::new(EditorBackend::new(writer, guard.synchronized_output()))?;
    terminal.backend_mut().set_theme(settings.profile.theme);
    // Both buffers are empty. Clear the alternate screen without querying
    // cursor position from terminals that cannot answer the report request.
    terminal.backend_mut().clear()?;
    let mut picker = None;
    let first_argument = start.as_ref().map(Start::path);
    let Some((mut ui, startup)) = open_start(
        &mut terminal,
        &mut guard,
        &mut picker,
        start,
        &settings,
        read_only,
    )?
    else {
        return Ok(());
    };
    ui.editor.set_jump_table(settings.jump_table);
    ui.control_digits_differ = guard.distinguishes_control_digits();
    ui.alert_sound = alert_sound::AlertSound::new(settings.profile.alert_sound);
    ui.apply_decode_profile(&settings.profile);
    ui.theme = settings.profile.theme;
    ui.profile_layout = settings.profile.layout;
    ui.hex_rows = hex_view::HexRows::from_layout(ui.profile_layout);
    ui.inspector_enabled = ui.profile_layout.inspector;
    ui.later_keys = settings.profile.later_keys;
    ui.profile_text = settings.profile.text;
    ui.profile_startup = settings.profile.startup.map(ViewMode::from);
    ui.hem.policy_warning = settings
        .warnings
        .iter()
        .find(|warning| {
            warning.contains("HEM resource settings") || warning.contains("hem.portable")
        })
        .cloned();
    ui.hem.policy = settings.hem;
    ui.aliases = settings.aliases;
    ui.extension_directory = crate::settings::extension_directory();
    ui.extension_grants_path = crate::settings::extension_grants_path();
    ui.extension_data_directory = crate::settings::extension_data_directory();
    ui.autoload_names = settings.profile.autoload_names;
    ui.autoload_map = settings.profile.autoload_map;
    ui.confirm_longer_instruction = settings.profile.confirm_longer_instruction;
    ui.hem.directory = settings
        .profile
        .hem_directory
        .clone()
        .or_else(hem::default_directory);
    ui.hem.grants_path = crate::settings::hem_grants_path();
    ui.text.encoding.set_tables(text_tables);
    ui.text.set_profile(ui.profile_text);
    ui.apply_startup_viewport(&startup, terminal.size()?.into());
    let entry_problem = startup.entry_problem(&ui.editor);
    let mut files = FileSession::new(&ui, first_argument, additional_paths, read_only, startup);
    files.set_archives(settings.profile.archives);
    if let Some(directory) = crate::settings::spill_directory() {
        let records = file_history::Records {
            drafts: settings.pending_journal,
            originals: settings.profile.save_edit_undo,
        };
        files.configure_spill(&mut ui, directory, settings.spill, records)?;
    }
    let mut state_path = settings.state_path;
    if let Some(path) = &state_path {
        match files.load_state(&mut ui, path) {
            Ok(()) => {}
            Err(error) => {
                let warning = format!("{error}. State is disabled for this session");
                eprintln!("hiewbie: {}", escaped_text(&warning));
                ui.notice(escaped_text(&warning));
                state_path = None;
            }
        }
    }
    ui.use_state_file(state_path.as_deref());
    let startup_notices = settings
        .warnings
        .iter()
        .chain(&settings.ini_notices)
        .cloned()
        .chain(entry_problem.map(str::to_owned))
        .collect::<Vec<_>>();
    if !startup_notices.is_empty() {
        ui.notice(escaped_text(&startup_notices.join(" | ")));
    }
    if let Some(startup) = startup_macro {
        ui.start_macro_replay(Some(startup.script), startup.start)
            .map_err(|error| io::Error::other(format!("startup macro: {error}")))?;
    }
    let mut export: Option<BlockExport> = None;
    let mut import: Option<BlockImport> = None;
    let import_budget = ImportBudget::default();
    let mut patch_export: Option<PatchExport> = None;
    let mut patch_import: Option<PatchImport> = None;
    let mut screen_destination: Option<(ScreenDestination, bool)> = None;
    let mut strings_destination: Option<(TextExportDestination, bool)> = None;
    let mut save: Option<SaveJob> = None;
    let mut save_feedback: Option<SaveFeedback> = None;
    let mut deferred_input = DeferredInputs::default();
    let mut scan_events = VecDeque::new();
    let mut file_search_return: Option<Ui<FileSource>> = None;
    let mut scan_background = None;
    let mut held_key = HeldKey::default();

    #[cfg(windows)]
    let mut hem_loan = None;
    #[cfg(windows)]
    let mut hem_typed = Vec::new();
    'draw: loop {
        if let Some(error) = ui.startup_macro_error.take() {
            return Err(io::Error::other(format!("startup macro: {error}")));
        }
        if ui.member_parent.is_none() {
            ui.file_choices = files.choices(&ui);
            ui.open_reviews(&files);
        }
        ui.load_claiming_extensions();
        if !ui.annotation_visit.checked {
            annotations::load(&mut ui, &mut terminal, &mut guard, &mut deferred_input)?;
        }
        if ui.patch_groups.store_after_save && !ui.editor.document().is_dirty() {
            patch_groups::store(&mut ui, &mut terminal, &mut guard, &mut deferred_input)?;
        }
        let generation = ui.editor.document().generation();
        if ui.cooperative_analysis
            && ui.analysis_preparation.is_none()
            && ui.editor.analysis_preparation_needed(false)
            && ui.analysis_canceled_generation != Some(generation)
            && (ui.editor.mode() == ViewMode::Code
                || !ui.editor.is_editing()
                || ui.hex_edit_needs_relocations())
        {
            ui.analysis_preparation = Some(AnalysisPreparation::Refresh);
        }
        if ui.analysis_preparation.is_none() {
            ui.prepare_open_names();
        }
        if let Some(preparation) = ui.analysis_preparation.take() {
            prepare_native_analysis(
                &mut ui,
                &mut terminal,
                &mut guard,
                preparation,
                &mut deferred_input,
            )?;
            continue 'draw;
        }
        ui.refresh_plugin_map();
        ui.fit_extension_view(terminal.size()?.into());
        ui.schedule_resident_extension();
        if let Some(run) = ui.take_extension_run() {
            extensions::run(&mut ui, &mut terminal, &mut guard, run, &mut deferred_input)?;
            continue 'draw;
        }
        if ui.checksum_scanning() {
            pe_checksum::scan(&mut ui, &mut terminal, &mut guard)?;
            continue 'draw;
        }
        if matches!(ui.save_display, Some(SaveDisplay::SyncingCheckpoint)) {
            if save_feedback.is_none() {
                terminal.draw(|frame| render::render_syncing_checkpoint(frame, None, false))?;
                guard.set_input_caret(None)?;
            }
            let document = ui.editor.document();
            let resumed = Cell::new(false);
            let result = save::prepare_with_events(
                || {
                    save.as_mut()
                        .ok_or(SaveError::Unsupported("no active save"))?
                        .sync_checkpoint(document)
                },
                |timeout| guard.poll_worker_event(timeout, &resumed),
                |canceled| {
                    redraw_after_worker_resume(&mut terminal, &resumed)?;
                    terminal.draw(|frame| {
                        render::render_syncing_checkpoint(frame, save_feedback.as_ref(), canceled)
                    })?;
                    Ok(())
                },
                save_feedback.as_ref().map(|feedback| feedback.show_at),
            )?;
            redraw_after_worker_resume(&mut terminal, &resumed)?;
            ui.complete_checkpoint_sync(&mut save, result);
            continue 'draw;
        }
        if let Some(SaveDisplay::Finishing(write)) = ui.save_display {
            ui.clear_held_modifiers();
            if save_feedback.is_none() {
                terminal.draw(|frame| {
                    render::render_finishing_write(
                        frame,
                        None,
                        write,
                        hiewbie::file::PublicationPhase::Preparing,
                    )
                })?;
                guard.set_input_caret(None)?;
            }
            if matches!(write, FileWrite::Replace) {
                ui.record_originals();
            }
            let redraw_after_resume = Cell::new(false);
            let result = save::commit_with_events(
                |publication| match write {
                    FileWrite::Replace | FileWrite::Copy => save
                        .take()
                        .ok_or(SaveError::Unsupported("no staged save"))?
                        .commit_with_publication(ui.editor.document(), publication, || {})
                        .map(Box::new)
                        .map(CompletedWrite::Save),
                    FileWrite::Device { retry } => {
                        FileSource::save_device(ui.editor.document(), retry, publication)
                            .map(Box::new)
                            .map(CompletedWrite::Save)
                    }
                    FileWrite::Block => export
                        .take()
                        .ok_or(SaveError::Unsupported("no staged block export"))?
                        .publish_with_publication(ui.editor.document(), publication)
                        .map(CompletedWrite::Block),
                    FileWrite::Patch => patch_export
                        .take()
                        .ok_or(SaveError::Unsupported("no staged patch export"))?
                        .publish_with_publication(ui.editor.document(), publication)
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
                            prompt.bytes()?,
                            confirmed,
                            publication,
                        )?;
                        Ok(CompletedWrite::Screen)
                    }
                    FileWrite::Strings => {
                        let (destination, confirmed) = strings_destination
                            .take()
                            .ok_or(SaveError::Unsupported("no checked Strings destination"))?;
                        destination
                            .write_strings_with_publication(&mut ui.editor, confirmed, publication)
                            .map(CompletedWrite::Strings)
                    }
                },
                |timeout| guard.poll_worker_input(timeout, &redraw_after_resume),
                |phase| {
                    if redraw_after_resume.replace(false) {
                        redraw_terminal(&mut terminal)?;
                    }
                    terminal.draw(|frame| {
                        render::render_finishing_write(frame, save_feedback.as_ref(), write, phase)
                    })?;
                    Ok(())
                },
                &mut deferred_input,
                save_feedback.as_ref().map(|feedback| feedback.show_at),
            )?;
            if redraw_after_resume.replace(false) {
                redraw_terminal(&mut terminal)?;
            }
            ui.clear_dialog_pointer();
            ui.finish_write(write, result);
            continue 'draw;
        }
        let importing = ui.import_in_progress;
        let (editor, printer) = ui.printer();
        let staging = if let Some(job) = &mut save {
            Some(staging::Job::Save(job))
        } else if let Some(job) = &mut export {
            Some(staging::Job::Block(job, printer))
        } else if let Some(job) = &mut patch_export {
            Some(staging::Job::Patch(job))
        } else if let Some(job) = &mut patch_import {
            Some(staging::Job::PatchCheck(job))
        } else if importing {
            import.as_mut().map(staging::Job::Import)
        } else {
            None
        };
        if let Some(mut job) = staging {
            use staging::Progress;

            let initial = job.progress();
            if save_feedback.is_none() {
                terminal.draw(|frame| render::render_staging(frame, None, initial, false))?;
                guard.set_input_caret(None)?;
            }
            let resumed = Cell::new(false);
            let result = staging::with_events(
                initial,
                || job.step(editor),
                |timeout| guard.poll_worker_event(timeout, &resumed),
                |progress, canceled| {
                    redraw_after_worker_resume(&mut terminal, &resumed)?;
                    terminal.draw(|frame| {
                        render::render_staging(frame, save_feedback.as_ref(), progress, canceled)
                    })?;
                    Ok(())
                },
                save_feedback.as_ref().map(|feedback| feedback.show_at),
            )?;
            redraw_after_worker_resume(&mut terminal, &resumed)?;
            ui.clear_dialog_pointer();
            match initial {
                Progress::Checkpoint(..) | Progress::Save(..) => {
                    ui.complete_save_staging(&mut save, result);
                }
                Progress::Block(..) | Progress::BlockIndex(..) => match result {
                    Ok(()) if export.as_ref().is_some_and(BlockExport::is_clipboard) => {
                        let copied = export
                            .take()
                            .ok_or(SaveError::Unsupported("no staged block export"))
                            .and_then(|job| job.take_text(ui.editor.document()))
                            .and_then(|text| Ok(crate::clipboard::write(&text)?));
                        ui.report_block_copy(copied);
                    }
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
                        ui.patch_export_failed(error);
                    }
                },
                Progress::PatchCheck(..) => {
                    let checked = patch_import
                        .take()
                        .ok_or(SaveError::Unsupported("no patch to check"))
                        .and_then(PatchImport::finish);
                    ui.complete_patch_import(result.and(checked));
                }
                Progress::Import(..) => {
                    let mut operation = import.take().expect("staged block import");
                    let verified = match result {
                        Ok(()) => prepare_file(
                            &mut terminal,
                            &mut guard,
                            FilePreparation::ImportVerify,
                            None,
                            || operation.prepare_apply(&ui.editor),
                        )?,
                        Err(error) => Err(error),
                    };
                    ui.complete_block_import(verified);
                }
            }
            continue 'draw;
        }
        if matches!(&ui.dialog, Some(Dialog::MultiSearch(panel))
            if panel.scan().is_some_and(|scan| scan.state() == hiewbie::file::multi_search::ScanState::Running))
        {
            multi_search::advance(&mut ui, &mut terminal, &mut guard)?;
            continue 'draw;
        }
        if ui.continue_current_replacement() {
            replacement::review(&mut ui, &mut terminal, &mut guard)?;
            continue 'draw;
        }
        if matches!(&ui.dialog, Some(Dialog::Replacement(panel)) if panel.working.is_some()) {
            replacement::advance(&mut ui, &mut terminal, &mut guard)?;
            continue 'draw;
        }
        if let Some(scan) = ready_to_scan(&ui, &deferred_input, &scan_events) {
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
        save_feedback = None;
        #[cfg(windows)]
        if hem_console::serve(
            &mut ui,
            &mut terminal,
            &mut guard,
            &mut hem_loan,
            &mut hem_typed,
        )? {
            continue 'draw;
        }
        let unsent = if held_key.frame_can_wait(&ui)
            && (!deferred_input.is_empty()
                || !scan_events.is_empty()
                || guard.has_waiting_event()?)
        {
            Some(TerminalGuard::prepare_frame(&mut terminal, |frame| {
                ui.render(frame)
            })?)
        } else {
            None
        };
        let input_caret = unsent.is_none() && ui.has_input_caret();
        // Set the shape before showing the cursor. Keep it on the old
        // frame until the replacement frame has hidden the cursor, even when
        // a save or a metadata refresh runs between the two frames.
        if input_caret {
            guard.set_input_caret(Some(ui.caret_mode()))?;
        }
        if unsent.is_none()
            && !input_caret
            && (ui.screen_export.is_some() || ui.license_hides_caret())
        {
            // The capture and the Ctrl+Alt panel can overlay a dialog that
            // also draws its own cursor.
            terminal.backend_mut().suppress_caret_for_frame();
        }
        if std::mem::take(&mut ui.hem.repaint) {
            terminal.clear()?;
        }
        if ui.prepare_recovery_review(&mut deferred_input, &mut scan_events) {
            guard.require_fresh_key();
        }
        if ui.screen_asks() {
            deferred_input.discard_presses(&mut scan_events);
            guard.require_fresh_key();
        }
        let frame = if let Some(frame) = &unsent {
            frame
        } else {
            let completed = guard.draw(&mut terminal, |frame| ui.render(frame))?;
            held_key.sent = Instant::now();
            // A skipped frame is not on the screen, so it does not ring.
            if ui.alert_sound.rings(completed.buffer) {
                guard.ring()?;
            }
            completed.buffer
        };
        if unsent.is_none() && !input_caret {
            guard.set_input_caret(None)?;
        }
        if ui.passes_screens() {
            // HIEW writes each screen through its WriteConsoleOutputW import,
            // which a module such as CURSOR replaces; the editor's screens
            // pass through such a module in the same form.
            let cells = frame
                .content()
                .iter()
                .map(|cell| crate::hem_screen::console_cell(&palette::adapted(ui.theme, cell)))
                .collect();
            let area = frame.area;
            if let Some(failure) = ui.pass_screen(area.width, area.height, cells) {
                ui.notice(failure);
            }
        }
        let action = loop {
            if let Some(action) = ui.take_replace_save() {
                break action;
            }
            let macro_wait = ui
                .macro_wait(Instant::now())
                .filter(|_| ui.screen_export.is_none());
            let timeout = if ui.compare_pending()
                || ui.follow_pending()
                || ui.text_patch_pending()
                || ui.hem_pending()
                || ui.draft_is_behind()
                || unsent.is_some()
            {
                // Advance incremental work as soon as no input is waiting.
                Duration::ZERO
            } else {
                // A macro delay waits for its slot's pause between commands.
                let pause = Duration::from_millis(if ui.live_connected() { 10 } else { 100 });
                macro_wait.map_or(pause, |wait| wait.min(pause))
            };
            #[cfg(unix)]
            let resumed =
                (!deferred_input.is_empty() || !scan_events.is_empty()) && guard.check_signals()?;
            #[cfg(unix)]
            let resume_event = resumed.then_some(InputEvent::Resumed);
            #[cfg(windows)]
            let resume_event = None;
            let next = if let Some(event) = resume_event {
                Some(event)
            } else if let Some(input) = deferred_input.pop_front() {
                match input.into_event() {
                    Ok(event) => Some(InputEvent::Terminal(event)),
                    Err(reason) => {
                        #[cfg(windows)]
                        ui.clear_held_modifiers();
                        ui.paste_data(Err(reason));
                        continue 'draw;
                    }
                }
            } else if let Some(event) = scan_events.pop_front() {
                Some(InputEvent::Terminal(event))
            } else if let Some(key) = ui.take_hem_console_key() {
                #[cfg(windows)]
                {
                    guard.decode_record(console_key(key))
                }
                #[cfg(unix)]
                {
                    portable_console_key(key).map(|key| InputEvent::Terminal(Event::Key(key)))
                }
            } else {
                // HIEW reads each key with ReadConsoleInputA, which a module
                // such as KBD_CYR replaces; the editor's keys pass through
                // such a module before the editor decodes them.
                #[cfg(windows)]
                guard.pass_keys(ui.passes_keys());
                let polled = poll(&mut guard, timeout);
                #[cfg(windows)]
                guard.pass_keys(false);
                polled?
            };
            #[cfg(windows)]
            let next = match next {
                Some(InputEvent::Record(key)) => {
                    let (passed, failure) = ui.pass_key(wire_key(key));
                    if let Some(failure) = failure {
                        ui.notice(failure);
                    }
                    passed.and_then(|key| guard.decode_record(console_key(key)))
                }
                other => other,
            };
            // The new bytes are on the screen. Keep them for a crash before
            // the next wait, or between keys that arrive without a pause.
            if (next.is_none() || ui.draft_is_late()) && ui.record_pending() && next.is_none() {
                continue 'draw;
            }
            if next.is_none() && (unsent.is_some() || ui.follow_file_in_use(Instant::now())) {
                continue 'draw;
            }
            let event = match next {
                Some(InputEvent::Terminal(event)) if guard.mouse_enabled => {
                    Some(mouse::progress_click(event))
                }
                Some(InputEvent::Terminal(event)) => Some(event),
                #[cfg(unix)]
                Some(InputEvent::Resumed) => {
                    redraw_terminal(&mut terminal)?;
                    ui.clear_held_modifiers();
                    ui.clear_dialog_pointer();
                    ui.mouse_map.reset_gestures();
                    continue 'draw;
                }
                #[cfg(windows)]
                Some(InputEvent::PasteRejected(error)) => {
                    ui.clear_held_modifiers();
                    ui.paste_data(Err(error));
                    continue 'draw;
                }
                #[cfg(windows)]
                Some(InputEvent::Modifier { held, pressed }) => {
                    ui.update_held_modifiers(held, pressed);
                    continue 'draw;
                }
                // Records passed through modules above; decoding gives none.
                #[cfg(windows)]
                Some(InputEvent::Record(_)) => None,
                None => None,
            };
            if let Some(event) = event {
                if matches!(event, Event::Resize(_, _)) {
                    ui.mouse_map.reset_gestures();
                }
                held_key.moves = HeldKey::is_move(&event);
                let action = match event {
                    Event::Key(key) => ui.key(key),
                    Event::Mouse(event) => {
                        let action = guard.mouse_enabled.then(|| ui.mouse(event)).flatten();
                        if let Some(action) = action {
                            action
                        } else {
                            if ready_to_scan(&ui, &deferred_input, &scan_events).is_some() {
                                continue 'draw;
                            }
                            continue;
                        }
                    }
                    Event::Paste(text) => {
                        #[cfg(windows)]
                        ui.clear_held_modifiers();
                        ui.paste(&text);
                        UiAction::Continue
                    }
                    Event::FocusLost => {
                        ui.clear_held_modifiers();
                        UiAction::Continue
                    }
                    Event::Resize(_, _) => {
                        ui.clear_dialog_pointer();
                        UiAction::Continue
                    }
                    _ => UiAction::Continue,
                };
                if matches!(
                    action,
                    UiAction::Save
                        | UiAction::ApproveMetadata(_)
                        | UiAction::SaveDense(
                            SaveDestination::Original | SaveDestination::Acknowledged(_)
                        )
                        | UiAction::SaveDevice { .. }
                ) {
                    save_feedback = Some(SaveFeedback {
                        background: frame.clone(),
                        show_at: Instant::now() + Duration::from_millis(300),
                    });
                }
                let bar = ui.profile_layout.bar;
                let snapshot = match action {
                    UiAction::CaptureScreen => Some(screen_export::snapshot(frame, bar)),
                    UiAction::CaptureEditorScreen => {
                        let view = terminal.draw(|frame| ui.render(frame))?;
                        Some(screen_export::snapshot(view.buffer, bar))
                    }
                    _ => None,
                };
                match snapshot {
                    Some(Ok(snapshot)) => ui.screen_export = Some(ScreenPrompt::new(snapshot)),
                    Some(Err(error)) => ui.notice(error),
                    None => {}
                }
                break action;
            }
            if ready_to_scan(&ui, &deferred_input, &scan_events).is_some() {
                continue 'draw;
            }
            if ui.macro_replay.is_some() && ui.screen_export.is_none() {
                ui.advance_macro();
                continue 'draw;
            }
            if ui.step_compare() {
                continue 'draw;
            }
            if ui.step_live() {
                continue 'draw;
            }
            if ui.step_follower() {
                continue 'draw;
            }
            if ui.hem_pending() && ui.step_hem() {
                continue 'draw;
            }
            if ui.step_native() {
                continue 'draw;
            }
            if ui.text_patch_pending() {
                ui.step_text_patch();
                continue 'draw;
            }
        };
        // A pathless member cannot use the parent's visits, sidecar or save
        // destination. Resolve file actions here before any disk operation.
        if ui.member_parent.is_some() && ui.handle_member_action(&action) {
            continue 'draw;
        }
        let (action, allow_leave) = match action {
            UiAction::SaveAnnotationsAndLeave(next) => {
                match annotations::save(&mut ui, &mut terminal, &mut guard, &mut deferred_input)? {
                    Ok(()) => (*next, true),
                    Err(error) => {
                        ui.annotation_save_message(error);
                        continue 'draw;
                    }
                }
            }
            UiAction::DiscardAnnotations(next) => (*next, true),
            action => (action, false),
        };
        if !matches!(action, UiAction::Continue) {
            // The visit can end here, so the draft must match the document.
            ui.record_pending();
        }
        if !allow_leave
            && ui.annotation_visit.dirty
            && matches!(
                action,
                UiAction::Exit
                    | UiAction::ExitKeepTimestamp
                    | UiAction::BrowseFiles
                    | UiAction::NavigateFile(
                        FileNavigation::Reload
                            | FileNavigation::Reread
                            | FileNavigation::NextArgument
                            | FileNavigation::PreviousArgument
                            | FileNavigation::NextRecent
                            | FileNavigation::Close
                            | FileNavigation::History
                            | FileNavigation::Arguments
                    )
            )
        {
            ui.dialog = Some(Dialog::Annotations(annotations::Panel::Leave(Box::new(
                action,
            ))));
            continue 'draw;
        }
        if file_search_return.is_some() {
            if matches!(
                action,
                UiAction::Exit
                    | UiAction::ExitKeepTimestamp
                    | UiAction::NavigateFile(FileNavigation::Close)
            ) {
                if let Some(mut origin) = file_search_return.take() {
                    origin.alert_sound = ui.alert_sound;
                    ui = origin;
                }
                continue 'draw;
            }
            if !matches!(
                action,
                UiAction::Continue
                    | UiAction::FileInformation
                    | UiAction::CaptureScreen
                    | UiAction::SaveScreen
                    | UiAction::SaveStrings
            ) {
                ui.notice("Search result is read-only. Esc returns to the preserved visit.");
                continue 'draw;
            }
        }
        let allow_dense = matches!(action, UiAction::SaveDense(_));
        match action {
            UiAction::Exit => {
                if !settings.profile.restore_mtime || ui.reopen_required || ui.editor.is_read_only()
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
            UiAction::ReviewMultiFiles => {
                let Some(Dialog::MultiSearch(panel)) = &ui.dialog else {
                    continue 'draw;
                };
                let paths = if matches!(panel.scope(), multi_search::Scope::Current) {
                    vec![ui.editor.document().source().path().to_path_buf()]
                } else {
                    files.search_paths(panel.scope())
                };
                let selection = panel.directory();
                let query = panel.query();
                match query {
                    Ok(query) => multi_search::review(
                        &mut ui,
                        &mut terminal,
                        &mut guard,
                        &mut deferred_input,
                        paths,
                        selection,
                        query,
                    )?,
                    Err(error) => {
                        if let Some(Dialog::MultiSearch(panel)) = &mut ui.dialog {
                            panel.error(error);
                        }
                    }
                }
            }
            UiAction::OpenReplace => ui.open_replacement_from_results(),
            UiAction::ReviewReplacement => replacement::review(&mut ui, &mut terminal, &mut guard)?,
            UiAction::OpenMultiSearchHit(index) => {
                let hit = match &ui.dialog {
                    Some(Dialog::MultiSearch(panel)) => {
                        panel.scan().map(|scan| scan.open_hit(index))
                    }
                    _ => None,
                };
                match hit {
                    Some(Ok((source, offset))) => {
                        let mut result = ui_for_picked_file(source, true);
                        result.theme = ui.theme;
                        result.code_colors = ui.code_colors;
                        result.control_digits_differ = ui.control_digits_differ;
                        result.alert_sound = ui.alert_sound;
                        result.dispatch(Command::SetMode(ViewMode::Hex));
                        result.dispatch(Command::Goto(offset));
                        result.notice("Search result is read-only. Esc returns to the results.");
                        file_search_return = Some(std::mem::replace(&mut ui, result));
                    }
                    Some(Err(error)) => {
                        if let Some(Dialog::MultiSearch(panel)) = &mut ui.dialog {
                            panel.error(error);
                        }
                    }
                    None => {}
                }
            }
            UiAction::FileInformation => {
                show_file_information(&mut ui, &mut terminal, &mut guard)?;
            }
            UiAction::BrowseFiles => {
                let held = ui.take_held_modifiers();
                choose_file(
                    &mut terminal,
                    &mut guard,
                    &mut picker,
                    &mut ui,
                    &mut files,
                    None,
                    held,
                )?;
            }
            UiAction::NavigateFile(
                navigation @ (FileNavigation::Reload | FileNavigation::Reread),
            ) => {
                files.read_member(&mut terminal, &mut guard, &mut ui, navigation)?;
                files.refresh(&mut ui, navigation == FileNavigation::Reread);
            }
            UiAction::NavigateFile(FileNavigation::SaveState) | UiAction::SaveStateAs(_) => {
                let chosen = match &action {
                    UiAction::SaveStateAs(path) => Some(path.as_path()),
                    _ => None,
                };
                let save_annotations =
                    ui.annotation_visit.needs_save() || ui.editor.persistent_bookmarks().is_some();
                let mut messages = Vec::new();
                if save_annotations {
                    messages.push(
                        match annotations::save(
                            &mut ui,
                            &mut terminal,
                            &mut guard,
                            &mut deferred_input,
                        )? {
                            Ok(()) => "Annotation sidecar saved".into(),
                            Err(error) => error,
                        },
                    );
                }
                if let Some(path) = chosen.or(state_path.as_deref()) {
                    match files.save_state(&ui, path) {
                        // HIEW 8.63 writes the state file without a message.
                        Ok(()) if chosen.is_some() => {}
                        Ok(()) => messages.push("Session positions saved".into()),
                        // A name typed in the prompt is offered again with the reason.
                        Err(error) if chosen.is_some() => ui.open_state_prompt(Some(error)),
                        Err(error) => messages.push(error),
                    }
                }
                if !messages.is_empty() {
                    ui.annotation_save_message(messages.join(" | "));
                }
            }
            UiAction::SaveAnnotationsAndLeave(_) | UiAction::DiscardAnnotations(_) => {
                unreachable!()
            }
            UiAction::NavigateFile(FileNavigation::Close) => {
                ui.clear_held_modifiers();
                files.read_member(&mut terminal, &mut guard, &mut ui, FileNavigation::Close)?;
                files.close(&mut ui);
            }
            UiAction::NavigateFile(navigation) => {
                let list = match navigation {
                    FileNavigation::History => Some(ListKind::Recent),
                    FileNavigation::Arguments => Some(ListKind::Arguments),
                    _ => None,
                };
                if let Some(list) = list {
                    let held = ui.take_held_modifiers();
                    choose_file(
                        &mut terminal,
                        &mut guard,
                        &mut picker,
                        &mut ui,
                        &mut files,
                        Some(list),
                        held,
                    )?;
                } else {
                    files.set_keep_state(picker.as_ref().is_some_and(FilePicker::keeps_state));
                    files.read_member(&mut terminal, &mut guard, &mut ui, navigation)?;
                    files.advance(&mut ui, navigation);
                }
            }
            UiAction::Save | UiAction::ApproveMetadata(_) => {
                ui.clear_held_modifiers();
                let document = ui.editor.document();
                if let Some(device) = document.source().device_capabilities() {
                    match document.revision() {
                        Ok(revision) => {
                            ui.save_display = Some(SaveDisplay::DeviceChoice {
                                target: escaped_native_name(document.source().path().as_os_str()),
                                revision,
                                advisory: device.access
                                    == hiewbie_core::device::DeviceAccess::AdvisoryWrite,
                            });
                        }
                        Err(error) => ui.notice(error.to_string()),
                    }
                } else {
                    save = prepare_save(
                        &mut ui,
                        &mut terminal,
                        &mut guard,
                        match action {
                            UiAction::ApproveMetadata(risk) => SaveDestination::Acknowledged(risk),
                            _ => SaveDestination::Original,
                        },
                        false,
                        save_feedback.as_ref(),
                    )?;
                }
            }
            UiAction::SaveDevice { retry } => {
                ui.save_display = Some(SaveDisplay::Finishing(FileWrite::Device { retry }));
            }
            UiAction::SaveCopy(path) => {
                ui.clear_held_modifiers();
                save = prepare_save(
                    &mut ui,
                    &mut terminal,
                    &mut guard,
                    SaveDestination::Copy(path),
                    false,
                    None,
                )?;
            }
            UiAction::SaveDense(destination) | UiAction::SaveIntact(destination) => {
                ui.clear_held_modifiers();
                save = prepare_save(
                    &mut ui,
                    &mut terminal,
                    &mut guard,
                    destination,
                    allow_dense,
                    save_feedback.as_ref(),
                )?;
            }
            UiAction::CancelSave => ui.cancel_save(&mut save),
            UiAction::SettleReview(choice) => ui.settle_review(choice, &files),
            UiAction::BrowseMacroFile => {
                if let Some(Dialog::Macro(panel)) = &ui.dialog
                    && let Some(draft) = panel.path_draft()
                {
                    ui.clear_held_modifiers();
                    let chosen = file_picker::browse_output(
                        &mut terminal,
                        &mut guard,
                        &mut ui,
                        Path::new(&draft),
                    )?;
                    if let Some(Dialog::Macro(panel)) = &mut ui.dialog {
                        panel.finish_path_choice(chosen.as_deref());
                    }
                }
            }
            UiAction::BrowseNamesFile => {
                if let Some(Dialog::Annotations(panel)) = &mut ui.dialog
                    && let Some(prompt) = panel.file_prompt()
                {
                    let mut draft = prompt.draft();
                    // HIEW 8.63 starts on the document when the typed file
                    // does not exist in the same folder.
                    let document = std::path::absolute(&ui.source_path)
                        .ok()
                        .map(|path| hiewbie::archive::beside(&path));
                    if let Some(document) = document
                        && !std::path::absolute(&draft).is_ok_and(|path| path.exists())
                        && std::path::absolute(&draft)
                            .is_ok_and(|path| path.parent() == document.parent())
                    {
                        draft = document;
                    }
                    ui.clear_held_modifiers();
                    let chosen =
                        file_picker::browse_output(&mut terminal, &mut guard, &mut ui, &draft)?;
                    if let Some(Dialog::Annotations(panel)) = &mut ui.dialog
                        && let Some(prompt) = panel.file_prompt()
                    {
                        prompt.finish_browsing(chosen.as_deref());
                    }
                }
            }
            UiAction::BrowseFileName => {
                if let Some(Dialog::FileName(prompt)) = &ui.dialog {
                    let draft = PathBuf::from(prompt.name());
                    ui.clear_held_modifiers();
                    let chosen =
                        file_picker::browse_output(&mut terminal, &mut guard, &mut ui, &draft)?;
                    if let Some(Dialog::FileName(prompt)) = &mut ui.dialog {
                        prompt.finish_browsing(chosen.as_deref());
                    }
                }
            }
            UiAction::BrowseBlockOutput => {
                if let Some(Dialog::BlockWrite(dialog)) = &ui.dialog {
                    let draft = dialog.output_draft();
                    ui.clear_held_modifiers();
                    let chosen =
                        file_picker::browse_output(&mut terminal, &mut guard, &mut ui, &draft)?;
                    if let Some(Dialog::BlockWrite(dialog)) = &mut ui.dialog {
                        dialog.finish_output_choice(chosen.as_deref());
                    }
                }
            }
            UiAction::ExportBlock(request) => {
                let prepared = prepare_file(
                    &mut terminal,
                    &mut guard,
                    FilePreparation::BlockExport,
                    None,
                    || {
                        if request.clipboard {
                            return BlockExport::begin_clipboard(
                                ui.editor.document(),
                                request.range,
                                request.format,
                                crate::clipboard::MAX_TEXT_BYTES as u64,
                            )
                            .map(Some);
                        }
                        if request.resource {
                            return BlockExport::begin_range_copy(
                                ui.editor.document(),
                                request.range,
                                &request.path,
                                request.replace_existing,
                            );
                        }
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
                    None,
                    || match request.source {
                        ImportSource::Path { path, start, len } => {
                            BlockImport::prepare(&ui.editor, &path, start, len, request.mode)
                        }
                        ImportSource::Previous => match &ui.previous_block {
                            Some(source) => {
                                BlockImport::prepare_previous(&ui.editor, source, request.mode)
                            }
                            None => Err(SaveError::Unsupported("No captured previous block")),
                        },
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
                        None,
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
                        None,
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
                        Err(error) => ui.patch_export_failed(error),
                    }
                }
            }
            UiAction::OpenCompare => {
                let current = ui.editor.document().source().path().to_path_buf();
                let proposal = files.other_argument(&current);
                ui.open_compare_prompt(proposal.as_deref());
            }
            UiAction::RefreshCompare => {
                if let Some(Dialog::Compare(panel)) = ui.dialog.take() {
                    if !ui.editor.document().is_dirty() && !ui.editor.is_editing() {
                        files.refresh(&mut ui, false);
                    }
                    ui.resume_compare(panel);
                }
            }
            UiAction::ExportCompare(path) => {
                compare::export(
                    &mut ui,
                    &mut terminal,
                    &mut guard,
                    &mut deferred_input,
                    &path,
                )?;
            }
            UiAction::OpenPatchGroups => {
                patch_groups::open(&mut ui, &mut terminal, &mut guard, &mut deferred_input)?;
            }
            UiAction::StorePatchGroups => {
                patch_groups::store(&mut ui, &mut terminal, &mut guard, &mut deferred_input)?;
            }
            UiAction::ImportPatch(path) => {
                let opened = prepare_file(
                    &mut terminal,
                    &mut guard,
                    FilePreparation::PatchImport,
                    None,
                    || PatchImport::open(&path, ui.editor.document()),
                )?;
                match opened {
                    Ok(job) => patch_import = Some(job),
                    Err(error) => ui.complete_patch_import(Err(error)),
                }
            }
            UiAction::CancelPatchExport => {
                patch_export = None;
                ui.report_patch_export("Patch export canceled; source unchanged");
            }
            UiAction::NamesFile(request) => {
                let read = match request.transfer {
                    name_transfer::Transfer::Load | name_transfer::Transfer::Import => {
                        Some(prepare_file(
                            &mut terminal,
                            &mut guard,
                            FilePreparation::Names,
                            None,
                            || hiewbie::file::name_transfer::read_names_file(&request.path),
                        )?)
                    }
                    name_transfer::Transfer::Store | name_transfer::Transfer::Export => None,
                };
                ui.names_file(request, read);
            }
            UiAction::ImportNames(delta) => ui.import_names(delta),
            UiAction::KeepImportedNames => ui.keep_imported_names(),
            UiAction::ImportSiblingNames(path) => annotations::import_sibling_names(
                &mut ui,
                &mut terminal,
                &mut guard,
                &mut deferred_input,
                &path,
            )?,
            UiAction::ApplyNames(choice) => {
                if let Some(Dialog::NameTransfer(panel)) = &mut ui.dialog {
                    let preview = panel.apply_preview();
                    let result = ui
                        .editor
                        .document()
                        .source()
                        .check_unchanged()
                        .map_err(|error| error.to_string())
                        .and_then(|_| {
                            ui.editor
                                .apply_name_transfer(preview, choice)
                                .map_err(|error| error.to_string())
                        });
                    match result {
                        Ok(changed) => {
                            ui.annotation_visit.dirty |= changed;
                            ui.dialog = Some(Dialog::Annotations(annotations::Panel::list(0)));
                        }
                        Err(error) => panel.error(error),
                    }
                }
            }
            UiAction::CryptFile(transform::FileOperation::Load, path) => {
                let result = prepare_file(
                    &mut terminal,
                    &mut guard,
                    FilePreparation::CryptLoad,
                    None,
                    || Ui::load_transform_file(&path),
                )?;
                ui.report_transform_load(result);
            }
            UiAction::CryptFile(operation, path) => ui.write_transform_file(operation, &path),
            UiAction::SaveExtensionOutput { path, append } => {
                ui.save_extension_output(&path, append);
            }
            UiAction::CarryOutRow => ui.carry_out_row(),
            UiAction::SaveStrings => {
                let Some(path) = ui.strings_store_path() else {
                    continue;
                };
                let confirmed = ui.take_strings_destination();
                let already_confirmed = confirmed.is_some();
                let prepared = match confirmed {
                    Some(destination) => Ok(destination),
                    None => prepare_file(
                        &mut terminal,
                        &mut guard,
                        FilePreparation::StringsExport,
                        None,
                        || TextExportDestination::prepare(ui.editor.document().source(), &path),
                    )?,
                };
                match prepared {
                    Ok(destination)
                        if destination.requires_confirmation() && !already_confirmed =>
                    {
                        ui.confirm_strings_destination(destination);
                    }
                    Ok(destination) => {
                        strings_destination = Some((destination, already_confirmed));
                        ui.save_display = Some(SaveDisplay::Finishing(FileWrite::Strings));
                    }
                    Err(error) => {
                        ui.report_strings_store_failure(staging::failure(
                            error,
                            "Strings Store canceled",
                        ));
                    }
                }
            }
            UiAction::SaveScreen => {
                if let Some(prompt) = &mut ui.screen_export {
                    if prompt.clipboard_destination() {
                        match prompt.copy_snapshot() {
                            Ok(copied) => {
                                ui.screen_export = None;
                                ui.notice(match copied {
                                    Copied::Clipboard => "Screen copied to the clipboard",
                                    Copied::Terminal => "Screen sent to the terminal's clipboard",
                                });
                            }
                            Err(error) => prompt.report_failure(error),
                        }
                        continue;
                    }
                    let confirmed = prompt.take_confirmed_destination();
                    let already_confirmed = confirmed.is_some();
                    let prepared = match confirmed {
                        Some(destination) => Ok(destination),
                        None => prepare_file(
                            &mut terminal,
                            &mut guard,
                            FilePreparation::ScreenExport,
                            None,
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
            UiAction::Continue | UiAction::CaptureScreen | UiAction::CaptureEditorScreen => {}
        }
    }
    drop(guard);
    if let Some(path) = state_path
        && let Err(error) = files.save_state(&ui, &path)
    {
        eprintln!("hiewbie: {}", escaped_text(&error));
    }
    Ok(())
}

fn prepare_file<T: Send>(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    preparation: FilePreparation,
    feedback: Option<&SaveFeedback>,
    work: impl FnOnce() -> Result<T, SaveError> + Send,
) -> io::Result<Result<T, SaveError>> {
    if feedback.is_none() {
        terminal.draw(|frame| render::render_file_preparation(frame, None, preparation, false))?;
        guard.set_input_caret(None)?;
    }
    let resumed = Cell::new(false);
    let result = save::prepare_with_events(
        work,
        |timeout| guard.poll_worker_event(timeout, &resumed),
        |canceled| {
            redraw_after_worker_resume(terminal, &resumed)?;
            terminal.draw(|frame| {
                render::render_file_preparation(frame, feedback, preparation, canceled)
            })?;
            Ok(())
        },
        feedback.map(|feedback| feedback.show_at),
    )?;
    redraw_after_worker_resume(terminal, &resumed)?;
    Ok(result)
}

/// A preparation shows its window when it takes longer.
const PREPARATION_WINDOW_DELAY: Duration = Duration::from_millis(150);

fn prepare_native_analysis(
    ui: &mut Ui<FileSource>,
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    preparation: AnalysisPreparation,
    deferred_input: &mut DeferredInputs,
) -> io::Result<()> {
    let include_symbols = preparation.needs_symbols();
    let display = if include_symbols {
        FilePreparation::Symbols
    } else {
        FilePreparation::Analysis
    };
    // Most files are ready before anybody could read the window. Esc stops the
    // work only once the window says that it runs; if the work ends earlier,
    // Esc is a key for the screen that comes next.
    let started = Instant::now();
    let shown = Cell::new(false);
    let resumed = Cell::new(false);
    let terminal = RefCell::new(terminal);
    let guard = RefCell::new(guard);
    let show = |canceled| {
        if !shown.replace(true) {
            guard.borrow_mut().set_input_caret(None)?;
        }
        terminal.borrow_mut().draw(|frame| {
            render::render_file_preparation(frame, None, display, canceled);
        })?;
        io::Result::Ok(())
    };
    let (result, _) = save::prepare_cancellable_when(
        || {
            if shown.get() {
                save::Completion::AwaitCancel
            } else {
                save::Completion::Drain
            }
        },
        |canceled| match preparation {
            AnalysisPreparation::PeSummary => ui.editor.prepare_pe_summary(canceled),
            _ => ui.editor.prepare_analysis(include_symbols, canceled),
        },
        |timeout| {
            if !shown.get() && started.elapsed() >= PREPARATION_WINDOW_DELAY {
                show(false)?;
            }
            guard.borrow_mut().poll_worker_input(timeout, &resumed)
        },
        |key| shown.get() && save::cancels_worker(key),
        |canceled| {
            redraw_after_worker_resume(&mut terminal.borrow_mut(), &resumed)?;
            if shown.get() {
                show(canceled)?;
            }
            Ok(())
        },
        deferred_input,
    )?;
    redraw_after_worker_resume(&mut terminal.borrow_mut(), &resumed)?;
    match result {
        Some(Ok(prepared)) => match ui.editor.apply_analysis(prepared) {
            Ok(()) => {
                ui.analysis_canceled_generation = None;
                ui.complete_preparation(preparation);
            }
            Err(error) => {
                ui.analysis_canceled_generation = Some(ui.editor.document().generation());
                ui.notice(error.to_string());
            }
        },
        None | Some(Err(hiewbie_core::Error::Canceled(_))) => {
            ui.analysis_canceled_generation = Some(ui.editor.document().generation());
            ui.notice(if include_symbols {
                "Symbol inspection canceled; current document and selections retained"
            } else {
                "Executable inspection canceled; current document and selections retained"
            });
        }
        Some(Err(error)) => {
            ui.analysis_canceled_generation = Some(ui.editor.document().generation());
            ui.notice(error.to_string());
        }
    }
    Ok(())
}

fn prepare_save(
    ui: &mut Ui<FileSource>,
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    destination: SaveDestination,
    allow_dense: bool,
    feedback: Option<&SaveFeedback>,
) -> io::Result<Option<SaveJob>> {
    let document = ui.editor.document();
    let result = prepare_file(terminal, guard, FilePreparation::Save, feedback, || {
        destination.prepare(document, allow_dense)
    })?;
    Ok(ui.complete_save_preparation(destination, result))
}

/// A console key record as the HEM protocol carries it.
#[cfg(windows)]
fn wire_key(key: hiewbie_windows_input::EncodedKey) -> hiewbie_hem::wire::KeyRecord {
    hiewbie_hem::wire::KeyRecord {
        pressed: key.pressed(),
        repeat: key.repeat(),
        virtual_key: key.virtual_key(),
        scan_code: key.scan_code(),
        unit: key.unit(),
        control: key.control_flags(),
    }
}

#[cfg(windows)]
fn console_key(key: hiewbie_hem::wire::KeyRecord) -> hiewbie_windows_input::EncodedKey {
    hiewbie_windows_input::EncodedKey::from_fields(
        key.pressed,
        key.repeat,
        key.virtual_key,
        key.scan_code,
        key.unit,
        key.control,
    )
}

/// Decode a guest console key after the portable HEM dialog closes. The
/// portable helper accepts ANSI key records, so the printable fallback is
/// limited to ASCII while the virtual keys cover navigation and function keys.
#[cfg(unix)]
fn portable_console_key(key: hiewbie_hem::wire::KeyRecord) -> Option<KeyEvent> {
    use ratatui::crossterm::event::KeyEventKind;

    let mut modifiers = KeyModifiers::NONE;
    if key.control & 0x03 != 0 {
        modifiers |= KeyModifiers::ALT;
    }
    if key.control & 0x0c != 0 {
        modifiers |= KeyModifiers::CONTROL;
    }
    if key.control & 0x10 != 0 {
        modifiers |= KeyModifiers::SHIFT;
    }
    let code = match key.virtual_key {
        0x08 => KeyCode::Backspace,
        0x09 if modifiers.contains(KeyModifiers::SHIFT) => KeyCode::BackTab,
        0x09 => KeyCode::Tab,
        0x0d => KeyCode::Enter,
        0x1b => KeyCode::Esc,
        0x21 => KeyCode::PageUp,
        0x22 => KeyCode::PageDown,
        0x23 => KeyCode::End,
        0x24 => KeyCode::Home,
        0x25 => KeyCode::Left,
        0x26 => KeyCode::Up,
        0x27 => KeyCode::Right,
        0x28 => KeyCode::Down,
        0x2d => KeyCode::Insert,
        0x2e => KeyCode::Delete,
        0x70..=0x87 => KeyCode::F((key.virtual_key - 0x6f) as u8),
        0x41..=0x5a if modifiers.contains(KeyModifiers::CONTROL) && key.unit < 0x20 => {
            KeyCode::Char((key.virtual_key as u8 as char).to_ascii_lowercase())
        }
        _ => KeyCode::Char(char::from_u32(u32::from(key.unit)).filter(char::is_ascii_graphic)?),
    };
    Some(KeyEvent::new_with_kind(
        code,
        modifiers,
        if key.pressed {
            KeyEventKind::Press
        } else {
            KeyEventKind::Release
        },
    ))
}

/// A key that is held in a terminal that is slower than the key. The frames
/// that the next press replaces are not sent, or the view would go on after the
/// key is released.
struct HeldKey {
    /// The last event was a press of a key that only moves.
    moves: bool,
    /// When the terminal took the last frame.
    sent: Instant,
}

impl Default for HeldKey {
    fn default() -> Self {
        Self {
            moves: false,
            sent: Instant::now(),
        }
    }
}

impl HeldKey {
    /// The screen changes at least this often while presses wait.
    const LONGEST_WAIT: Duration = Duration::from_millis(100);

    fn is_move(event: &Event) -> bool {
        matches!(event, Event::Key(key) if key.kind != KeyEventKind::Release
        && matches!(
            key.code,
            KeyCode::Up
                | KeyCode::Down
                | KeyCode::Left
                | KeyCode::Right
                | KeyCode::PageUp
                | KeyCode::PageDown
                | KeyCode::Home
                | KeyCode::End
        ))
    }

    /// Whether the user can miss the next frame if another event waits.
    fn frame_can_wait(&self, ui: &Ui<FileSource>) -> bool {
        self.moves
            && self.sent.elapsed() < Self::LONGEST_WAIT
            // A question, or the view of an extension that can ask one.
            && ui.save_display.is_none()
            && !matches!(ui.dialog, Some(Dialog::Screen(_)))
            && ui.screen_export.is_none()
            && !ui.license_hides_caret()
            && !ui.hem.repaint
            && !ui.passes_screens()
    }
}

fn ready_to_scan(
    ui: &Ui<FileSource>,
    deferred_input: &DeferredInputs,
    scan_events: &VecDeque<Event>,
) -> Option<scan_io::Scan> {
    if ui.screen_export.is_some() || !deferred_input.is_empty() || !scan_events.is_empty() {
        return None;
    }
    scan_io::Scan::active(ui)
}

fn choose_file(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    picker: &mut Option<file_picker::FilePicker>,
    ui: &mut Ui<FileSource>,
    files: &mut FileSession,
    list: Option<ListKind>,
    mut held: input::HeldModifiers,
) -> io::Result<()> {
    let result = choose_file_from(terminal, guard, picker, ui, files, list, &mut held);
    // A modifier still held when the list closes keeps its layer in the view.
    ui.restore_held_modifiers(held);
    result
}

fn choose_file_from(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    picker: &mut Option<file_picker::FilePicker>,
    ui: &mut Ui<FileSource>,
    files: &mut FileSession,
    mut list: Option<ListKind>,
    held: &mut input::HeldModifiers,
) -> io::Result<()> {
    loop {
        list = if let Some(kind) = list {
            match files.pick(terminal, guard, ui, kind, held)? {
                Selection::Close => return Ok(()),
                Selection::Files => None,
            }
        } else {
            match file_picker::browse(
                terminal,
                guard,
                picker,
                file_picker::Preferences {
                    layout: ui.profile_layout,
                    read_only: files.is_read_only(),
                    archives: files.archives(),
                    start_options: files.has_options(),
                },
                Some(ui),
                held,
            )? {
                BrowseOutcome::Close => return Ok(()),
                BrowseOutcome::History => Some(ListKind::Recent),
                BrowseOutcome::Open { source, restored } => {
                    files.set_keep_state(picker.as_ref().is_some_and(FilePicker::keeps_state));
                    files
                        .set_reuse_options(picker.as_ref().is_some_and(FilePicker::reuses_options));
                    match files.open_source(ui, *source) {
                        Ok(()) if restored => ui.notice(restore_offer::RESTORED_NOTICE),
                        Ok(()) => {}
                        Err(error) => ui.notice(error),
                    }
                    return Ok(());
                }
            }
        };
    }
}

/// What an interrupted or refused save means for the session of its file.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum EarlierSave {
    #[default]
    None,
    /// The first attempt to edit asks about it.
    Ask,
    /// The session is read-only, so there is nothing to ask.
    ReadOnly,
}

pub(crate) fn open_document(
    source: FileSource,
    read_only: bool,
) -> (Editor<FileSource>, EarlierSave) {
    if let Some(device) = source.device_capabilities() {
        let write_granted = device.access.writable();
        return (
            Editor::new(Document::new(source), read_only || !write_granted),
            EarlierSave::None,
        );
    }
    let earlier = match hiewbie::file::recovery_pending(source.path()) {
        Ok(true) if read_only => EarlierSave::ReadOnly,
        Ok(true) => EarlierSave::Ask,
        Ok(false) | Err(_) => EarlierSave::None,
    };
    let editor = Editor::new(
        Document::new(source),
        read_only || earlier != EarlierSave::None,
    );
    (editor, earlier)
}

impl Ui<FileSource> {
    fn report_open_file_constraints(&mut self, earlier: EarlierSave) {
        if let Some(device) = self.editor.document().source().device_capabilities() {
            self.annotation_visit.checked = true;
            self.source_label = Some(if self.editor.is_read_only() {
                "Device RO"
            } else if device.access == hiewbie_core::device::DeviceAccess::AdvisoryWrite {
                "Device RW shared"
            } else {
                "Device RW"
            });
            let kind = match device.kind {
                hiewbie_core::device::DeviceKind::Physical => "Physical device",
                hiewbie_core::device::DeviceKind::Logical => "Logical device",
            };
            let access = match (self.editor.is_read_only(), device.access) {
                (true, _) | (_, hiewbie_core::device::DeviceAccess::ReadOnly) => "read-only",
                (_, hiewbie_core::device::DeviceAccess::ExclusiveWrite) => "write enabled",
                (_, hiewbie_core::device::DeviceAccess::AdvisoryWrite) => {
                    "write enabled (advisory lock)"
                }
            };
            self.notice(format!(
                "{kind} ({access}) | {} bytes | {}-byte alignment",
                device.geometry.length(),
                device.geometry.transfer_alignment(),
            ));
            return;
        }
        let source = self.editor.document().source();
        if source.is_member() {
            // No sidecar or names file can be beside a member.
            self.annotation_visit.checked = true;
            self.source_label = Some("Archive RO");
            self.member_label = hiewbie::archive::beside(source.path())
                .parent()
                .and_then(|folder| source.path().strip_prefix(folder).ok())
                .map(|path| escaped_native_name(path.as_os_str()));
        }
        self.recovery_on_open = earlier == EarlierSave::Ask;
        self.save_restriction = replacement_notice;
        self.names_notice = names_notice;
        if self.recovery_on_open {
            self.notice(unfinished::NOTICE);
        } else if earlier == EarlierSave::ReadOnly {
            self.notice(unfinished::READ_ONLY_NOTICE);
        } else if let Some(message) = (self.save_restriction)(self.editor.document().source())
            // The title says it for as long as the member is open.
            && self.member_label.is_none()
        {
            self.notice(message);
        }
        let alerts = self.editor.open_alerts();
        if !alerts.is_empty() {
            self.dialog = Some(Dialog::OpenAlert {
                alerts,
                reload: false,
            });
        }
    }
}

const IN_USE: &str = "File in use. Alt-S saves a copy. F9 works after its program ends.";

/// Why F9 cannot save this file, for the message line.
fn replacement_notice(source: &FileSource) -> Option<&'static str> {
    use hiewbie::file::ReplacementRestriction as Restriction;
    Some(match source.replacement_restriction().ok()?? {
        Restriction::SymbolicLink => {
            "Symbolic link. Alt-S saves a copy. F9 cannot replace this entry."
        }
        Restriction::HardLinked => {
            "The file has several names. Alt-S saves a copy. F9 cannot replace it."
        }
        Restriction::ReadOnly => {
            "Read-only file. Alt-S saves a copy. F9 cannot replace this entry."
        }
        Restriction::InUse => IN_USE,
        Restriction::ArchiveMember => {
            "Archive member. Alt-S saves a copy. F9 cannot replace this entry."
        }
    })
}

/// An edit of a file with several names is an edit under all of them.
fn names_notice(source: &FileSource) -> Option<&'static str> {
    source
        .link_count()
        .is_ok_and(|count| count > 1)
        .then_some("The file has several names. F9 changes it under all of them.")
}

impl Ui<FileSource> {
    /// Look once a second whether a file that was in use is free, as long as the
    /// message line says that it is not. Returns whether the message changed.
    fn follow_file_in_use(&mut self, now: Instant) -> bool {
        const INTERVAL: Duration = Duration::from_secs(1);
        if self.message != IN_USE {
            self.in_use_checked = None;
            return false;
        }
        if now.duration_since(*self.in_use_checked.get_or_insert(now)) < INTERVAL {
            return false;
        }
        self.in_use_checked = Some(now);
        let source = self.editor.document().source();
        match source.replacement_restriction() {
            Ok(Some(hiewbie::file::ReplacementRestriction::InUse)) => return false,
            Ok(None) if self.editor.is_editing() => {
                self.notice("The file is free again. F9 saves the edit.");
            }
            Ok(None) => self.notice("The file is free again."),
            // The program can have changed its file before it ended.
            Ok(Some(_)) => {
                let message = replacement_notice(source).unwrap_or_default();
                self.notice(message);
            }
            Err(error) => self.notice(error.to_string()),
        }
        true
    }

    fn open_file_information(&mut self, summary: Option<Vec<(&'static str, String)>>) {
        let origin = match self.dialog.take() {
            Some(Dialog::License(origin)) => Some(origin),
            None => None,
            dialog => {
                self.dialog = dialog;
                return;
            }
        };
        let information = file_picker::FileInformation::new(self, origin, summary);
        self.dialog = Some(Dialog::FileInformation(Box::new(information)));
    }
}

/// Read what the open file is, and show it with its place and its size. After Esc
/// the window has only these.
fn show_file_information(
    ui: &mut Ui<FileSource>,
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
) -> io::Result<()> {
    guard.set_input_caret(None)?;
    let document = ui.editor.document_mut();
    let summary = background::run(
        terminal,
        guard,
        file_summary::READING,
        &mut |frame| frame.render_widget(Block::default().style(render::BASE), frame.area()),
        |canceled| file_summary::rows(document, canceled),
    )?;
    ui.open_file_information(summary);
    Ok(())
}

fn ui_for_picked_file(source: FileSource, read_only: bool) -> Ui<FileSource> {
    let label = source.path().as_os_str().to_owned();
    let (editor, earlier) = open_document(source, read_only);
    let mut ui = Ui::new_deferred(editor, label);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    ui.report_open_file_constraints(earlier);
    ui
}

#[derive(Debug, Eq, PartialEq)]
enum UiAction {
    Continue,
    BrowseFiles,
    /// F9 in the Store or Load prompt of the macro list.
    BrowseMacroFile,
    ReviewMultiFiles,
    OpenReplace,
    ReviewReplacement,
    OpenMultiSearchHit(usize),
    FileInformation,
    NavigateFile(FileNavigation),
    /// Enter in the path prompt of a Names file key.
    NamesFile(name_transfer::Request),
    /// F9 in the path prompt of a Names file key.
    BrowseNamesFile,
    /// The Shift offsets of F12 Import: move the records of the file in the
    /// Names window and add them.
    ImportNames(i64),
    /// The F12 Import count closed: add the records it counted.
    KeepImportedNames,
    /// Y at the question about a `.names` file or a linker map beside a
    /// document without a sidecar (H22-17, H22-20).
    ImportSiblingNames(PathBuf),
    ApplyNames(hiewbie_core::annotations::name_transfer::ImportChoice),
    /// Ctrl+F10 named a state file in the prompt.
    SaveStateAs(PathBuf),
    SaveAnnotationsAndLeave(Box<UiAction>),
    DiscardAnnotations(Box<UiAction>),
    Save,
    SaveDevice {
        retry: bool,
    },
    SaveCopy(std::path::PathBuf),
    ApproveMetadata(hiewbie::file::UnverifiedMetadata),
    SaveDense(SaveDestination),
    SaveIntact(SaveDestination),
    SettleReview(pending::Choice),
    CancelSave,
    BrowseBlockOutput,
    BrowseFileName,
    ExportBlock(BlockExportRequest),
    CancelBlockExport,
    ReviewBlockImport(ImportRequest),
    StartBlockImport,
    CancelBlockImport,
    ExportPatch(PatchExportRequest),
    /// Compare the file with this patch and put its changes into the edit.
    ImportPatch(PathBuf),
    OpenCompare,
    RefreshCompare,
    ExportCompare(PathBuf),
    OpenPatchGroups,
    StorePatchGroups,
    CancelPatchExport,
    CaptureScreen,
    CaptureEditorScreen,
    SaveScreen,
    SaveStrings,
    CryptFile(transform::FileOperation, PathBuf),
    SaveExtensionOutput {
        path: PathBuf,
        append: bool,
    },
    /// Do what the row of an extension asks for.
    CarryOutRow,
    Exit,
    ExitKeepTimestamp,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AnalysisPreparation {
    Initial,
    Refresh,
    /// The header command: an extension may show a file without a header.
    Header,
    /// Check the two symbol keys only after F8 has selected a PE header.
    PeSummary,
    Page(analysis::AnalysisPage),
    /// Read the symbol tables for the names of the file.
    Names(NamesFor),
}

impl AnalysisPreparation {
    fn needs_symbols(self) -> bool {
        match self {
            Self::Page(page) => page.needs_symbols(),
            Self::Names(_) => true,
            Self::Initial | Self::Refresh | Self::Header | Self::PeSummary => false,
        }
    }
}

/// What waits for the names of the file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NamesFor {
    /// F12.
    List,
    /// The list is open, and a key gave it another name.
    OpenList,
    /// Shift+F12.
    Name,
    /// Enter in the F5 prompt.
    Goto,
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
    HeaderField,
}

const PROMPT_LIMIT: usize = 64;
/// The longest name of a symbol in double quotes.
const GOTO_LIMIT: usize = hiewbie_core::symbols::MAX_SYMBOL_NAME_BYTES + 2;

impl PromptKind {
    const fn limit(self) -> usize {
        match self {
            Self::Goto => GOTO_LIMIT,
            Self::RawBase | Self::Insert | Self::HeaderField => PROMPT_LIMIT,
        }
    }
}

struct InputDialog {
    kind: PromptKind,
    analysis_origin: Option<Box<AnalysisDialog>>,
    input: Field<char>,
    history: Option<HistoryMenu>,
    help: Option<Help>,
    error: Option<String>,
    /// HIEW's answer to a Goto entry that leads nowhere. Any key closes it and
    /// leaves the field open for a correction (H01-06).
    alert: Option<String>,
    header_field: Option<HeaderFieldPrompt>,
}

/// The text of HIEW 8.63 for an address outside the file, and ours for input
/// that its field does not take. A second line says why an address has no byte
/// in the file.
fn goto_alert(error: &hiewbie_core::Error) -> String {
    use hiewbie_core::Error;
    match error {
        Error::OutOfBounds { .. } | Error::GotoOutside(_) => "Jump out of file".into(),
        Error::Analysis(reason) => format!("Offset is out of file\n{}", escaped_text(reason)),
        Error::InvalidGoto(hiewbie_core::NO_SUCH_NAME) => "The file has no such name".into(),
        Error::InvalidGoto(hiewbie_core::STALE_NAME) => {
            "The name is stale: the file has changed".into()
        }
        Error::InvalidGoto(_) | Error::UnsupportedAddress => "This is not an address".into(),
        error => escaped_text(&error.to_string()),
    }
}

struct HeaderFieldPrompt {
    target: HeaderFieldTarget,
    name: String,
    preview: Option<u64>,
}

impl InputDialog {
    /// Whether keys go to the field and not to a window over it.
    fn takes_text(&self) -> bool {
        self.help.is_none() && self.history.is_none() && self.alert.is_none()
    }

    fn functions(&self) -> &'static [modal_keys::Binding<()>] {
        // HIEW 8.63 leaves every slot of its untitled Insert count blank.
        if self.history.is_some() || self.alert.is_some() || self.kind == PromptKind::Insert {
            &[]
        } else {
            modal_keys::HELP_KEYS
        }
    }

    fn help_topic(&self) -> Option<HelpTopic> {
        match self.kind {
            PromptKind::Goto => Some(HelpTopic::GotoInput),
            PromptKind::RawBase => Some(HelpTopic::RawBaseInput),
            PromptKind::Insert => None,
            PromptKind::HeaderField => Some(HelpTopic::HeaderFieldInput),
        }
    }

    /// `last` is the last Calculator result, the value of `$` in Goto. In a
    /// name `$` is a character like any other.
    fn put(&mut self, text: &str, last: u64) -> Result<(), &'static str> {
        if text.is_empty() {
            return Ok(());
        }
        let limit = self.kind.limit();
        let is_address = |input: &Field<char>| {
            is_address_text(text) && (input.replaces_on_input() || is_address_text(&input.text()))
        };
        if self.kind == PromptKind::Goto && is_address(&self.input) {
            self.input.put_address(text, limit, last, ADDRESS_DIGITS)?;
        } else {
            self.input.put_text(text, limit)?;
        }
        if let Some(header) = &mut self.header_field {
            header.preview = None;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ModeChoice {
    Text,
    Hex,
    Code,
}

const MODE_KEYS: &[modal_keys::Binding<Command>] = &[
    modal_keys::Binding::new(1, "Text", Command::SetMode(ViewMode::Text)),
    modal_keys::Binding::new(2, "Hex", Command::SetMode(ViewMode::Hex)),
    modal_keys::Binding::new(3, "Decode", Command::SetMode(ViewMode::Code)),
    modal_keys::Binding::new(4, "Next", Command::CycleMode),
];

impl ModeChoice {
    const ALL: [Self; 3] = [Self::Text, Self::Hex, Self::Code];
}

struct ModePicker {
    selected: ModeChoice,
    pointer: mouse::ListPointer,
}

/// HIEW 8.63's one-line Yes or No question before a structural edit.
struct ResizeConfirmation {
    command: Command,
    message: String,
}

struct BlockTransferConfirmation {
    transfer: BlockTransfer,
    placement: BlockPlacement,
    help: Option<Help>,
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
    Annotations(annotations::Panel),
    NameTransfer(Box<name_transfer::Panel>),
    Input(InputDialog),
    TextPatch(Box<text_patch::Panel>),
    Base(base::BaseDialog),
    Resize(ResizeConfirmation),
    Search(SearchDialog),
    MultiSearch(Box<multi_search::Panel>),
    Replacement(Box<replacement::Panel>),
    BytePattern(fill::BytePatternInput),
    Crypt(Box<transform::Panel>),
    Strings(Box<strings::StringBrowser>),
    References(Box<references::ReferenceBrowser>),
    InstructionRelocations(Box<relocations::Panel>),
    Patches(Box<patches::PatchBrowser>),
    Compare(Box<compare::Panel>),
    PatchGroups(Box<patch_groups::Panel>),
    Live(Box<live::Window>),
    /// A program proposed a change of the bytes.
    LiveQuestion,
    PeChecksum(Box<pe_checksum::ChecksumDialog>),
    SearchNotice(&'static str),
    SearchCount(search::SearchCount),
    /// `Macro N: not loaded` after Ctrl+N on an empty slot (MAC-06).
    MacroNotLoaded(usize),
    /// HIEW's alerts on opening a file, before its first screen, or over the
    /// cleared view after Alt+F4 ReLoad (HDR-08 and the open alerts after
    /// it). The first one shows; a key closes it and shows the next.
    OpenAlert {
        alerts: Vec<hiewbie_core::formats::OpenAlert>,
        reload: bool,
    },
    FileName(Box<file_prompt::FilePrompt>),
    PasteReview(Box<paste_review::PasteReview>),
    Highlight(highlight::HighlightPrompt),
    /// A window of the Ctrl+F3 run (FK-52).
    ReplaceRun(replace_run::Prompt),
    SearchMiss(Option<FileOffset>),
    OtherMiss(Option<FileOffset>),
    ReferenceMiss,
    BlockWrite(BlockWrite),
    BlockRead(BlockRead),
    BlockTransfer(BlockTransferConfirmation),
    Calculator,
    Assembly(Box<assembly::AssemblyInput>),
    Integer(Box<integer_edit::IntegerPanel>),
    IntegerChoice(integer_edit::IntegerChoice),
    CursorOffsets(cursor_offsets::OffsetDialog),
    Extensions(extensions::ExtensionPicker),
    Screen(Box<extensions::screen::ScreenPanel>),
    Help(Help),
    KeyHints(key_hints::KeyHints),
    CommandIndex(Box<command_index::CommandIndex>),
    Macro(macros::MacroPanel),
    License(key_hints::LicenseReturn),
    FileInformation(Box<file_picker::FileInformation>),
    /// The complete text of the current Decode row.
    CodeRow(Box<symbol_info::SymbolInfo>),
    Mode(ModePicker),
    LineFeed(text_view::LineFeed),
    TextEncoding(text_encoding::EncodingPicker),
    Analysis(AnalysisDialog),
    LogicalSection(Box<logical_section::LogicalSectionDialog>),
    AddressMap(address_map::MapPicker),
}

impl Dialog {
    fn confirmation_help(&mut self) -> Option<(HelpTopic, &mut Option<Help>)> {
        match self {
            Self::BlockTransfer(confirmation) => {
                Some((HelpTopic::BlockTransfer, &mut confirmation.help))
            }
            _ => None,
        }
    }
}

struct Ui<S: ByteSource> {
    editor: Editor<S>,
    member_parent: Option<Box<Self>>,
    /// The path the document was opened from, unescaped.
    source_path: PathBuf,
    label: String,
    short_label: String,
    /// The path of an archive member from the name of its archive on.
    member_label: Option<String>,
    /// What the title says in place of the version about a document that is no
    /// ordinary file.
    source_label: Option<&'static str>,
    top: u64,
    hex_unaligned: bool,
    mode_viewports: mode_view::ModeViewports,
    binary_edit_top: Option<u64>,
    bytes_per_row: usize,
    profile_layout: crate::settings::Layout,
    // F1, End, Space in Hex changes only the byte limit for this session.
    hex_rows: hex_view::HexRows,
    inspector_enabled: bool,
    hex_alignment: Option<hex_view::HexAlignment>,
    /// The keys of later HIEW versions replace those of 8.63.
    later_keys: bool,
    visible_rows: usize,
    viewport_area: Rect,
    code_viewport: code_view::CodeViewport,
    edit_rows: code_view::EditRows,
    /// The opcode column that the user set, in bytes.
    code_opcode_bytes: Option<usize>,
    /// Decode shows PE import names and resolved ARM PC-relative operands;
    /// Alt+F11 Naked switches to numeric operands.
    symbolic_operands: bool,
    /// The PE export list shows decorated C++ names as declarations.
    undecorated_exports: bool,
    /// The Shift+F1 and Ctrl+F1 state while its decoder is selected.
    decoder_cycle: Option<analysis::DecoderCycle>,
    ne_ordinals: ordinal_names::OrdinalView,
    code_colors: crate::hiew_ini::CodeColors,
    theme: crate::settings::Theme,
    profile_text: crate::settings::Text,
    profile_startup: Option<ViewMode>,
    state_enabled: bool,
    /// The last name accepted in the Ctrl+F10 state prompt.
    state_file_name: Option<String>,
    /// The file entered last for each decoder that needs one.
    decoder_files: Vec<(hiewbie_core::instructions::ContributedName, String)>,
    /// What the file session offers the held-layer file commands.
    file_choices: file_history::FileChoices,
    annotation_visit: annotations::Visit,
    /// The comparison that Alt+D opens again.
    compare_return: Option<Box<compare::Panel>>,
    /// The session that a program can work in.
    live: Option<live::Live>,
    /// Ask about the changes that the program proposes, and do not refuse them.
    live_edits: bool,
    live_epoch: u64,
    /// Another place for the file about the session, in tests.
    live_directory: Option<PathBuf>,
    patch_groups: patch_groups::Visit,
    names_view: annotations::NamesView,
    /// The console attribute the Alt+M palette starts at: the last one chosen.
    mark_attribute: u8,
    aliases: Vec<crate::settings::Alias>,
    text: text_view::TextView,
    entry_column: EntryColumn,
    pending_nibble: Option<u8>,
    macros: macro_slots::MacroSlots,
    /// The terminal tells Ctrl+7 apart from Ctrl+/, so Ctrl+7 plays slot 7.
    control_digits_differ: bool,
    alert_sound: alert_sound::AlertSound,
    message_window: Option<message_window::MessageWindow>,
    macro_replay: Option<macros::Replay>,
    startup_macro_error: Option<String>,
    pointed_low_nibble: bool,
    mouse_map: mouse::MouseMap,
    held_modifiers: KeyModifiers,
    /// I hid the Ctrl+Alt panel until the next key.
    license_hidden: bool,
    #[cfg(unix)]
    modifier_keys: input::ModifierKeys,
    shortcut_pointer: mouse::ListPointer,
    message: String,
    show_hex_message: bool,
    file_access: FileAccess,
    edit_format: Option<BinaryFormat>,
    calculator: Calculator,
    /// How Paste numbers read its last text.
    number_format: hiewbie_core::number_text::NumberFormat,
    /// The text that Alt+L highlights in Decode.
    code_highlight: String,
    crypt: hiewbie_core::transform::TransformSource,
    prompt_histories: [History<String>; 4],
    base_presets: base::BasePresets,
    search_history: History<search::SearchHistoryEntry>,
    search_assembly_history: History<String>,
    pending_search_history: Option<search::SearchHistoryEntry>,
    search_draft: Option<search::SearchDraft>,
    /// The Search window to return to after a count.
    count_back: Option<Box<SearchDialog>>,
    replace_draft: Option<search::ReplaceDraft>,
    replace_run: Option<Box<replace_run::Run>>,
    /// The Ctrl+F3 run ended with replacements that are not written yet.
    replace_save: bool,
    screen_history: History<String>,
    save_copy_history: History<String>,
    pending_copy_prompt: Option<Box<save::CopyPrompt>>,
    block_read_histories: [History<String>; 3],
    previous_block: Option<PreviousBlockSource>,
    block_write_histories: [History<String>; 2],
    patch_export_history: History<String>,
    string_filter_history: History<String>,
    strings_store_history: History<String>,
    extension_path_history: History<String>,
    extension_output_history: History<String>,
    integer_value_histories: [History<String>; 2],
    macro_histories: [History<String>; 3],
    command_index_history: command_index::CommandHistory,
    assembly_history: History<String>,
    fill_assembly_history: History<String>,
    fill_history: History<BlockPattern>,
    pending_fill_pattern: Option<BlockPattern>,
    xor_pattern: Option<BlockPattern>,
    xor_assembly_history: History<String>,
    extensions: hiewbie_core::extensions::Catalog,
    extension_plugins: Vec<extensions::LoadedPlugin>,
    /// The module of a closed F8 screen, for the next F8 on this document.
    extension_screen: Option<extensions::screen::KeptScreen>,
    extension_screen_size: hiewbie_plugin::ViewSize,
    extension_directory: Option<PathBuf>,
    /// How much of the view of an extension fits into the terminal.
    extension_view: hiewbie_plugin::ViewSize,
    /// Stateful plugin view shown beside, not instead of, the document.
    extension_resident: Option<Box<extensions::ResidentExtension>>,
    /// Where saved extension edit decisions live; `None` keeps them for the
    /// session only.
    extension_grants_path: Option<PathBuf>,
    extension_data_directory: Option<PathBuf>,
    /// What opening a file without a sidecar does with `<file>.names`.
    autoload_names: crate::settings::AutoloadNames,
    /// The same for `<file>.map` beside a PE file.
    autoload_map: crate::settings::AutoloadNames,
    /// Ask before an assembled instruction overwrites the bytes after the old
    /// one.
    confirm_longer_instruction: bool,
    extension_discovery: extensions::Discovery,
    /// For which machine the installed plugins were compared with this file.
    extension_claims: Option<extensions::Checked>,
    /// Original HEM modules in the `Hem` folder, and the grants to run them.
    hem: hem::HemModules,
    /// Runs again after each cursor move and marks its findings.
    extension_follower: Option<hiewbie_plugin::Follower>,
    /// Session decisions about edit proposals, per module artifact.
    extension_grants: hiewbie_core::extensions::Grants,
    assembly_select: bool,
    cooperative_analysis: bool,
    analysis_preparation: Option<AnalysisPreparation>,
    analysis_canceled_generation: Option<u64>,
    dialog: Option<Dialog>,
    reopen_required: bool,
    recovery_on_open: bool,
    /// An edit was refused because of the earlier one. The main loop asks.
    review_requested: Option<unfinished::Attempt>,
    /// Why the last save left its files beside the document.
    stopped_save: Option<String>,
    /// Why F9 cannot save the source now. A file can come out of use.
    save_restriction: fn(&S) -> Option<&'static str>,
    /// When the file of the message [`IN_USE`] was looked at.
    in_use_checked: Option<Instant>,
    names_notice: fn(&S) -> Option<&'static str>,
    save_display: Option<SaveDisplay>,
    pending_journal: Option<pending::Session>,
    saved_undo: Option<saved_undo::SavedUndo>,
    export_in_progress: bool,
    import_in_progress: bool,
    patch_export_in_progress: bool,
    screen_export: Option<ScreenPrompt>,
    scan_position: Option<FileOffset>,
    string_return: Option<strings::StringReturn>,
    reference_return: Option<references::ReferenceReturn>,
    patch_return: Option<patches::PatchReturn>,
}

#[derive(Clone, Copy)]
enum FileAccess {
    Read,
    Write,
    Updated,
}

impl<S: ByteSource> Ui<S> {
    /// Decode colors, names and operand forms from the active profile.
    fn apply_decode_profile(&mut self, profile: &crate::settings::Profile) {
        self.code_colors = profile.code_colors;
        self.symbolic_operands = !profile.naked_operands;
        self.ne_ordinals.autoload = profile.autoload_ordinals;
    }
}

impl<S: ByteSource> Ui<S> {
    #[cfg(test)]
    fn new(editor: Editor<S>, label: OsString) -> Self {
        Self::new_inner(editor, label, true)
    }

    fn new_deferred(editor: Editor<S>, label: OsString) -> Self {
        Self::new_inner(editor, label, false)
    }

    fn new_inner(editor: Editor<S>, label: OsString, eager_analysis: bool) -> Self {
        let mut editor = editor.with_hiew_x86_decode();
        if eager_analysis {
            editor.refresh_analysis();
        }
        let short_label = Path::new(&label).file_name().unwrap_or(&label);
        editor.set_file_name(&short_label.to_string_lossy());
        Self {
            editor,
            member_parent: None,
            source_path: PathBuf::from(&label),
            label: escaped_native_name(&label),
            short_label: escaped_native_name(short_label),
            member_label: None,
            source_label: None,
            top: 0,
            hex_unaligned: false,
            mode_viewports: mode_view::ModeViewports::default(),
            binary_edit_top: None,
            bytes_per_row: 16,
            profile_layout: crate::settings::Layout::default(),
            hex_rows: hex_view::HexRows::from_layout(crate::settings::Layout::default()),
            inspector_enabled: false,
            hex_alignment: None,
            later_keys: false,
            visible_rows: 21,
            viewport_area: Rect::new(0, 0, 80, 25),
            code_viewport: code_view::CodeViewport::default(),
            edit_rows: code_view::EditRows::default(),
            code_opcode_bytes: None,
            symbolic_operands: true,
            undecorated_exports: false,
            decoder_cycle: None,
            ne_ordinals: ordinal_names::OrdinalView::default(),
            code_colors: crate::hiew_ini::CodeColors::default(),
            theme: Default::default(),
            profile_text: Default::default(),
            profile_startup: None,
            state_enabled: false,
            state_file_name: None,
            decoder_files: Vec::new(),
            file_choices: file_history::FileChoices::default(),
            annotation_visit: annotations::Visit::default(),
            compare_return: None,
            live: None,
            live_edits: true,
            live_epoch: 0,
            live_directory: None,
            patch_groups: patch_groups::Visit::default(),
            names_view: annotations::NamesView::default(),
            mark_attribute: 0x70,
            aliases: Vec::new(),
            text: text_view::TextView::default(),
            entry_column: EntryColumn::Hex,
            pending_nibble: None,
            macros: macro_slots::MacroSlots::default(),
            control_digits_differ: false,
            alert_sound: alert_sound::AlertSound::default(),
            message_window: None,
            macro_replay: None,
            startup_macro_error: None,
            pointed_low_nibble: false,
            mouse_map: mouse::MouseMap::default(),
            held_modifiers: KeyModifiers::empty(),
            license_hidden: false,
            #[cfg(unix)]
            modifier_keys: input::ModifierKeys::default(),
            shortcut_pointer: mouse::ListPointer::default(),
            message: "F1 help | Enter cycle | F4 select mode | F8 headers | Esc quit".into(),
            show_hex_message: false,
            file_access: FileAccess::Read,
            edit_format: None,
            calculator: Calculator::default(),
            number_format: paste_review::DEFAULT_FORMAT,
            code_highlight: String::new(),
            crypt: Default::default(),
            prompt_histories: Default::default(),
            base_presets: Default::default(),
            search_history: History::default(),
            search_assembly_history: History::default(),
            pending_search_history: None,
            search_draft: None,
            count_back: None,
            replace_draft: None,
            replace_run: None,
            replace_save: false,
            screen_history: History::default(),
            save_copy_history: History::default(),
            pending_copy_prompt: None,
            block_read_histories: Default::default(),
            previous_block: None,
            block_write_histories: Default::default(),
            patch_export_history: History::default(),
            string_filter_history: History::default(),
            strings_store_history: History::default(),
            extension_path_history: History::default(),
            extension_output_history: History::default(),
            integer_value_histories: Default::default(),
            macro_histories: Default::default(),
            command_index_history: Default::default(),
            assembly_history: History::default(),
            fill_assembly_history: History::default(),
            fill_history: History::default(),
            pending_fill_pattern: None,
            xor_pattern: None,
            xor_assembly_history: History::default(),
            extensions: hiewbie_core::extensions::Catalog::default(),
            extension_plugins: Vec::new(),
            extension_screen: None,
            extension_screen_size: hiewbie_plugin::ViewSize {
                columns: 80,
                rows: 25,
            },
            extension_directory: None,
            extension_view: hiewbie_plugin::ViewSize::default(),
            extension_resident: None,
            extension_grants_path: None,
            extension_data_directory: None,
            autoload_names: crate::settings::AutoloadNames::Ask,
            autoload_map: crate::settings::AutoloadNames::Ask,
            confirm_longer_instruction: true,
            extension_discovery: extensions::Discovery::default(),
            extension_claims: None,
            hem: hem::HemModules::default(),
            extension_follower: None,
            extension_grants: hiewbie_core::extensions::Grants::default(),
            assembly_select: false,
            cooperative_analysis: !eager_analysis,
            analysis_preparation: (!eager_analysis).then_some(AnalysisPreparation::Initial),
            analysis_canceled_generation: None,
            dialog: None,
            reopen_required: false,
            recovery_on_open: false,
            review_requested: None,
            stopped_save: None,
            save_restriction: |_| None,
            in_use_checked: None,
            names_notice: |_| None,
            save_display: None,
            pending_journal: None,
            saved_undo: None,
            export_in_progress: false,
            import_in_progress: false,
            patch_export_in_progress: false,
            screen_export: None,
            scan_position: None,
            string_return: None,
            reference_return: None,
            patch_return: None,
        }
    }

    fn notice(&mut self, text: impl AsRef<str>) {
        // While an earlier edit waits for an answer, the question takes the
        // place of every refusal to change the document.
        if self.recovery_on_open && unfinished::is_read_only_refusal(text.as_ref()) {
            self.review_requested
                .get_or_insert(unfinished::Attempt::Command);
            return;
        }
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

    /// Close HIEW's last open alert. Any key closes an alert and does nothing
    /// else; after the last one the parser's message about the file stays on
    /// the status row (UX register HDR-08), unless a save recovery record
    /// needs it.
    fn close_open_alert(&mut self) {
        if self.recovery_on_open {
            return;
        }
        if let Some(problem) = self.editor.open_alert_problem() {
            self.notice(problem);
        }
    }

    fn dispatch(&mut self, command: Command) -> UiAction {
        if self.recovery_on_open && command == Command::BeginEdit {
            self.review_requested = Some(unfinished::Attempt::Edit);
            return UiAction::Continue;
        }
        match self.dispatch_checked(command) {
            Ok(action) => action,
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
                } else if command == Command::NextReference
                    && matches!(
                        error,
                        hiewbie_core::Error::Unavailable(reason)
                            if reason == hiewbie_core::NO_REFERENCE_SEARCH
                    )
                {
                    // HIEW 8.63 answers Ctrl+F6 before any F6 search with a
                    // message window (FK-17).
                    self.dialog = Some(Dialog::SearchNotice("No target"));
                } else {
                    self.notice(error.to_string());
                }
                UiAction::Continue
            }
        }
    }

    fn dispatch_checked(&mut self, command: Command) -> Result<UiAction, hiewbie_core::Error> {
        if matches!(
            command,
            Command::Save
                | Command::SaveCopy
                | Command::Move(_)
                | Command::Goto(_)
                | Command::MoveRows { .. }
                | Command::MoveOnScreen { .. }
                | Command::GotoRowStart { .. }
                | Command::GotoRowEnd { .. }
                | Command::GotoHexEof
                | Command::Undo
                | Command::Redo
        ) {
            self.commit_pending_overwrite()?;
        }
        if !matches!(
            command,
            Command::OpenCalculator
                | Command::ViewControl(_)
                | Command::OpenAssembly
                | Command::OpenIntegerEdit(_)
                | Command::WriteInteger { .. }
                | Command::PutInteger { .. }
                | Command::WriteByte(_)
                | Command::XorPattern { .. }
                | Command::NopInstruction
                | Command::ExportScreen
                | Command::OpenExtensions
                | Command::ReviewPatches
                | Command::PreviewPeChecksum
                | Command::ExportPatch
                | Command::ImportPatch
                | Command::SaveCopy
                | Command::ExportBlock
                | Command::PrintBlock
                | Command::OpenBlockImport
        ) {
            self.pointed_low_nibble = false;
            if self.pending_nibble.take().is_some() {
                self.notice("Pending hex digit cancelled; no partial byte was applied");
            }
        }
        let previous_mode = self.editor.mode();
        let previous_cursor = self.editor.cursor();
        let previous_len = self.editor.document().len();
        let previous_generation = self.editor.document().generation();
        let random_fill =
            matches!(command, Command::FillBlockRandom { .. }).then(|| self.starting_format());
        let effect = if command == Command::ReturnNavigation
            && !self.editor.is_editing()
            && let Some(origin) = &self.string_return
        {
            let Some(effect) = self
                .editor
                .return_navigation_after(origin.navigation_order, origin.reference_order)?
            else {
                self.return_to_strings();
                return Ok(UiAction::Continue);
            };
            effect
        } else if command == Command::ReturnNavigation && self.member_parent.is_some() {
            let Some(effect) = self.editor.return_navigation_after(0, 0)? else {
                self.return_from_member();
                return Ok(UiAction::Continue);
            };
            effect
        } else {
            self.editor.dispatch(command)?
        };
        if command == Command::GotoEntry
            && previous_mode == ViewMode::Code
            && let Some(problem) = self.editor.entry_problem()
        {
            self.notice(problem);
        }
        if matches!(
            command,
            Command::SetAnnotationText { .. }
                | Command::SetAnnotationColor(_)
                | Command::RemoveAnnotation(_)
                | Command::RetargetAnnotation(_)
        ) || self.editor.persistent_bookmarks().is_some()
            && matches!(
                command,
                Command::Bookmark(
                    BookmarkCommand::Store(_)
                        | BookmarkCommand::Delete
                        | BookmarkCommand::Clear
                        | BookmarkCommand::Select(_)
                )
            )
        {
            self.annotation_visit.dirty = true;
        }
        if matches!(command, Command::WriteByte(_)) {
            self.clear_hex_entry();
        }
        let changed_document = self.editor.document().generation() != previous_generation
            || matches!(command, Command::SelectSlice(_));
        let moved_text_cursor = previous_mode == ViewMode::Text
            && self.editor.mode() == ViewMode::Text
            && (self.editor.cursor() != previous_cursor
                || matches!(
                    command,
                    Command::Goto(_)
                        | Command::GotoTextEof
                        | Command::MoveTextRows(_)
                        | Command::GotoFileTarget(_)
                        | Command::Move(_)
                ));
        if self.text.end_search_anchor.is_some()
            && (!self.text_navigation()
                || changed_document
                || moved_text_cursor
                || matches!(
                    effect,
                    Effect::RestoreBookmark(_) | Effect::RestoreNavigation(_)
                ))
        {
            self.text.end_search_anchor = None;
        }
        if changed_document {
            self.mode_viewports = mode_view::ModeViewports::default();
        } else if matches!(command, Command::GotoStructureInCode(_)) || moved_text_cursor {
            self.mode_viewports.forget_text_entry();
        }
        if previous_mode == ViewMode::Code
            && (self.editor.mode() == ViewMode::Code && self.editor.cursor() != previous_cursor
                || matches!(
                    effect,
                    Effect::RestoreBookmark(_) | Effect::RestoreNavigation(_)
                ))
        {
            self.mode_viewports.reference_cursor = None;
        }
        Ok(match effect {
            Effect::None => {
                let changed_mode = previous_mode != self.editor.mode();
                if changed_mode && !self.editor.is_editing() {
                    self.switch_viewport(previous_mode, previous_cursor);
                } else if changed_mode {
                    self.hex_unaligned = false;
                }
                if self.editor.document().len() != previous_len {
                    self.reset_structural_view();
                }
                if command == Command::NopInstruction {
                    self.clear_hex_entry();
                }
                if matches!(command, Command::XorPattern { .. }) {
                    let low = self.hex_caret_on_low_digit();
                    self.clear_hex_entry();
                    self.pointed_low_nibble =
                        low && self.editor.cursor().get() < self.editor.document().len();
                    self.hint("XOR applied. F9 saves. Esc discards.");
                }
                if matches!(
                    command,
                    Command::WriteInteger { .. } | Command::PutInteger { .. }
                ) && self.editor.document().generation() != previous_generation
                {
                    self.clear_hex_entry();
                    self.hint("Integer edit applied; F9 saves; Esc discards");
                }
                if let Some(starting_format) = random_fill {
                    self.show_fill(starting_format);
                    self.notice("Random bytes staged | F9 saves | Esc discards");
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
                    if (changed_mode && self.editor.is_editing())
                        || matches!(
                            command,
                            Command::ResyncCode
                                | Command::GotoStructureInCode(_)
                                | Command::SelectSlice(_)
                        )
                    {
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
            Effect::RestoreBookmark(viewport) | Effect::RestoreNavigation(viewport) => {
                self.mode_viewports.forget_text_entry();
                self.hex_unaligned = self.editor.mode() == ViewMode::Hex;
                self.top = viewport.top.get().min(self.editor.cursor().get());
                if self.editor.mode() == ViewMode::Text {
                    self.text.place(self.editor.cursor().get(), self.top);
                    self.text.restore_horizontal(viewport.column);
                }
                if command == Command::ReturnNavigation {
                    self.reopen_reference_list_at_origin();
                }
                UiAction::Continue
            }
            Effect::PositionViewport(offset) => {
                self.hex_unaligned = false;
                self.top = offset.get().min(self.editor.cursor().get());
                UiAction::Continue
            }
            Effect::MoveTextRows(rows) => {
                self.move_text_rows(rows)?;
                UiAction::Continue
            }
            Effect::BrowseFiles => UiAction::BrowseFiles,
            // HIEW 8.63 always asks for the state file name.
            Effect::FileNavigation(FileNavigation::SaveState) => {
                self.open_state_prompt(None);
                UiAction::Continue
            }
            Effect::FileNavigation(navigation) => UiAction::NavigateFile(navigation),
            Effect::Save => UiAction::Save,
            Effect::SaveCopy => {
                self.clear_dialog_pointer();
                self.save_display = Some(SaveDisplay::CopyPath(Box::default()));
                UiAction::Continue
            }
            Effect::ExportBlock(range) => {
                let text_encoding = self.text_navigation().then(|| self.current_text_profile());
                self.dialog = Some(Dialog::BlockWrite(BlockWrite::new(
                    range,
                    self.text.encoding.loaded_tables(),
                    text_encoding,
                    self.text.encoding.oem_export_encoding(),
                )));
                UiAction::Continue
            }
            Effect::PrintBlock(range) => {
                self.dialog = Some(Dialog::BlockWrite(BlockWrite::for_print(
                    range,
                    self.editor.mode(),
                )));
                UiAction::Continue
            }
            Effect::OpenBlockImport => {
                self.dialog = Some(Dialog::BlockRead(BlockRead::new(
                    self.editor.cursor(),
                    self.editor.is_inserting(),
                    self.previous_block.as_ref().map(PreviousBlockSource::path),
                )));
                UiAction::Continue
            }
            Effect::ExportScreen => UiAction::CaptureScreen,
            Effect::PreviewPeChecksum => {
                self.open_checksum(None);
                UiAction::Continue
            }
            Effect::ShowAddresses => {
                let window =
                    symbol_info::SymbolInfo::new(" Addresses ", self.editor.cursor_addresses());
                self.dialog = Some(Dialog::CodeRow(Box::new(window)));
                UiAction::Continue
            }
            Effect::ReviewPatches => {
                self.open_patches();
                UiAction::Continue
            }
            Effect::ImportPatch => {
                self.open_patch_prompt(true);
                UiAction::Continue
            }
            Effect::ExportPatch => {
                self.open_patch_prompt(false);
                UiAction::Continue
            }
            Effect::OpenCalculator => {
                self.calculator.reopen();
                self.dialog = Some(Dialog::Calculator);
                UiAction::Continue
            }
            Effect::OpenDisplayBase => {
                self.dialog = Some(Dialog::Base(self.base_presets.open()));
                UiAction::Continue
            }
            Effect::ViewControl(control) => self.run_view_control(control),
            Effect::OpenAnnotations(dialog) => {
                self.open_annotations(dialog);
                UiAction::Continue
            }
            Effect::OpenExtensions => {
                self.discover_extensions_once();
                let mut picker = extensions::ExtensionPicker::default();
                picker.error = self.letter_problem();
                self.dialog = Some(Dialog::Extensions(picker));
                UiAction::Continue
            }
            Effect::OpenInstructionRelocations(query) => {
                let rows = self.editor.instruction_relocation_rows(query).collect();
                self.dialog = Some(Dialog::InstructionRelocations(Box::new(
                    relocations::Panel::new(query, rows),
                )));
                UiAction::Continue
            }
            Effect::OpenReferenceList => {
                self.reference_return = None;
                self.dialog = Some(Dialog::References(Box::default()));
                UiAction::Continue
            }
            Effect::OpenStrings => {
                self.open_strings();
                UiAction::Continue
            }
            Effect::OpenIntegerEdit {
                kind,
                target,
                value,
            } => {
                // Native integer panels are little endian. Include the visible
                // high digit without committing it until the field is accepted.
                let value = match self.pending_nibble {
                    Some(high) if !self.editor.is_inserting() => {
                        (value & !0xf0) | (u64::from(high) << 4)
                    }
                    _ => value,
                };
                self.dialog = Some(Dialog::Integer(Box::new(integer_edit::IntegerPanel::new(
                    kind, target, value,
                ))));
                UiAction::Continue
            }
            Effect::OpenCursorOffsets(menu) => {
                let dialog = cursor_offsets::OffsetDialog::new(&mut self.editor, menu);
                self.dialog = Some(Dialog::CursorOffsets(dialog));
                UiAction::Continue
            }
            Effect::OpenAssembly => {
                match assembly::AssemblyInput::at(&mut self.editor) {
                    Ok(input) => self.dialog = Some(Dialog::Assembly(Box::new(input))),
                    Err(error) => self.notice(error.to_string()),
                }
                UiAction::Continue
            }
        })
    }

    fn reset_structural_view(&mut self) {
        self.top = self.top.min(self.editor.cursor().get());
        self.mode_viewports = mode_view::ModeViewports::default();
        self.string_return = None;
        self.patch_return = None;
        self.scan_position = None;
    }

    fn apply_structural_edit(&mut self, command: Command) -> Result<(), String> {
        self.stage_edit(|editor| editor.dispatch(command).map(|_| ()))
    }

    /// Run one editor change that may start an edit transaction, and enter
    /// edit mode when it changed the document.
    fn stage_edit(
        &mut self,
        change: impl FnOnce(&mut Editor<S>) -> Result<(), hiewbie_core::Error>,
    ) -> Result<(), String> {
        let length = self.editor.document().len();
        let generation = self.editor.document().generation();
        let starting = !self.editor.is_editing();
        let format = if starting {
            self.editor.refresh_analysis();
            self.editor.executable().map(|image| image.format)
        } else {
            self.edit_format
        };
        change(&mut self.editor).map_err(|error| error.to_string())?;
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
            message: "Truncate file".into(),
        }));
        UiAction::Continue
    }

    fn confirm_delete_block(&mut self) -> UiAction {
        if self.editor.is_read_only() {
            self.notice("The document is open read-only");
        } else if self
            .editor
            .block_selection()
            .is_some_and(|block| !block.is_marking)
        {
            self.dialog = Some(Dialog::Resize(ResizeConfirmation {
                command: Command::DeleteBlock,
                message: "Delete block".into(),
            }));
        } else {
            self.notice("Finish marking a block before deleting it");
        }
        UiAction::Continue
    }

    fn confirm_block_transfer(&mut self, transfer: BlockTransfer) -> UiAction {
        let placement = if self.editor.is_inserting() {
            BlockPlacement::Insert
        } else {
            BlockPlacement::Overwrite
        };
        self.confirm_block_transfer_at(transfer, placement)
    }

    fn confirm_block_transfer_at(
        &mut self,
        transfer: BlockTransfer,
        placement: BlockPlacement,
    ) -> UiAction {
        if self.editor.is_read_only() {
            self.notice("The document is open read-only");
        } else if self
            .editor
            .block_selection()
            .is_some_and(|block| !block.is_marking)
        {
            self.dialog = Some(Dialog::BlockTransfer(BlockTransferConfirmation {
                transfer,
                placement,
                help: None,
            }));
        } else {
            self.notice("Finish marking a block before transferring it");
        }
        UiAction::Continue
    }

    fn clipboard_key(
        &mut self,
        key: KeyEvent,
        read: impl FnOnce(usize) -> Result<String, &'static str>,
    ) -> bool {
        if self.reopen_required
            || self.export_in_progress
            || self.import_in_progress
            || self.patch_export_in_progress
            // Any key closes the red window over a field.
            || matches!(&self.dialog, Some(Dialog::Input(prompt)) if prompt.alert.is_some())
        {
            return false;
        }
        let limit = if let Some(SaveDisplay::CopyPath(prompt)) = &self.save_display {
            prompt.has_caret().then(|| prompt.path.limit())
        } else if self.save_display.is_some() {
            None
        } else if let Some(prompt) = &self.screen_export {
            prompt.paste_limit()
        } else {
            match &self.dialog {
                Some(Dialog::Input(prompt))
                    if prompt.help.is_none() && prompt.history.is_none() =>
                {
                    Some(prompt.kind.limit())
                }
                Some(Dialog::Base(base)) if base.help.is_none() => Some(PROMPT_LIMIT),
                Some(Dialog::Annotations(panel)) => panel.paste_limit(),
                Some(Dialog::NameTransfer(_)) => None,
                Some(Dialog::Search(prompt)) if prompt.has_caret() => Some(prompt.paste_limit()),
                Some(Dialog::MultiSearch(panel)) => panel.paste_limit(),
                Some(Dialog::Replacement(panel)) => panel.paste_limit(),
                Some(Dialog::Calculator) if self.calculator.has_caret() => {
                    Some(hiewbie_core::calculator::MAX_EXPRESSION_BYTES)
                }
                Some(Dialog::CommandIndex(index)) => index.paste_limit(),
                Some(Dialog::Macro(panel)) => panel.paste_limit(),
                Some(Dialog::Assembly(input)) => input.paste_limit(),
                Some(Dialog::BytePattern(input)) => input.paste_limit(),
                Some(Dialog::Crypt(panel)) => panel.paste_limit(),
                Some(Dialog::BlockRead(form)) => form.paste_limit(),
                Some(Dialog::BlockWrite(form)) => form.paste_limit(),
                Some(Dialog::Patches(browser)) => browser.paste_limit(),
                Some(Dialog::Compare(panel)) => panel.paste_limit(),
                Some(Dialog::PatchGroups(panel)) => panel.paste_limit(),
                Some(Dialog::TextEncoding(picker)) => picker.paste_limit(),
                Some(Dialog::TextPatch(panel)) => panel.paste_limit(),
                Some(Dialog::Analysis(dialog)) => dialog.paste_limit(),
                Some(Dialog::Strings(browser)) => browser.paste_limit(),
                Some(Dialog::Extensions(picker)) => picker.paste_limit(),
                Some(Dialog::Screen(panel)) => panel.paste_limit(),
                Some(Dialog::Integer(panel)) => panel.paste_limit(),
                Some(Dialog::FileName(prompt)) => prompt.paste_limit(),
                Some(Dialog::PasteReview(review)) if review.help.is_none() => Some(review.limit()),
                Some(Dialog::Highlight(prompt)) => Some(prompt.limit()),
                None if self.pastes_bytes() => Some(hiewbie_core::hex_text::HEX_TEXT_LIMIT),
                _ => None,
            }
        };
        let Some(result) = clipboard::request(key, limit, read) else {
            return false;
        };
        self.paste_data(result.as_deref().map_err(|&error| error));
        true
    }

    fn paste(&mut self, text: &str) {
        self.paste_data(Ok(text));
    }

    fn paste_data(&mut self, data: Result<&str, &'static str>) {
        if self.macro_replay.is_some()
            || self.text_index_seek().is_some()
            || self.message_window.is_some()
        {
            return;
        }
        self.mouse_map.reset_gestures();
        if self.export_in_progress || self.import_in_progress || self.patch_export_in_progress {
            return;
        }
        if let Some(SaveDisplay::CopyPath(prompt)) = &mut self.save_display
            && !self.reopen_required
        {
            if prompt.has_caret() {
                prompt.error = prompt.path.paste(data).err().map(str::to_owned);
            }
            return;
        }
        if self.save_display.is_some() || self.reopen_required {
            self.reject_paste();
            return;
        }
        if let Some(prompt) = &mut self.screen_export {
            prompt.paste(data);
            return;
        }
        if self.dialog.is_none() && self.pastes_bytes() {
            self.paste_into_hex(data);
            return;
        }
        let last = self.calculator.last_result();
        match &mut self.dialog {
            Some(Dialog::Input(prompt)) if prompt.takes_text() => {
                prompt.error = data
                    .and_then(|text| {
                        let limit = prompt.kind.limit();
                        check_paste(text, limit + 2)?;
                        // Goto also takes the name of a symbol, in any script.
                        if prompt.kind != PromptKind::Goto && !text.is_ascii() {
                            return Err("Paste requires ASCII address or length input");
                        }
                        let normalized = normalize_numeric_paste(text);
                        check_paste(&normalized, limit)?;
                        prompt.put(&normalized, last)
                    })
                    .err()
                    .map(str::to_owned);
            }
            Some(Dialog::NameTransfer(_)) => {}
            Some(Dialog::Annotations(panel)) => panel.paste(data),
            Some(Dialog::Base(base)) => base.paste(data, last),
            Some(Dialog::CommandIndex(index)) => index.paste(data),
            Some(Dialog::Macro(panel)) => panel.paste(data),
            Some(Dialog::Assembly(input)) => input.paste(data),
            Some(Dialog::BlockRead(form)) => form.paste(data),
            Some(Dialog::BlockWrite(form)) => form.paste(data),
            Some(Dialog::Patches(browser)) => browser.paste(data),
            Some(Dialog::Compare(panel)) => panel.paste(data),
            Some(Dialog::PatchGroups(panel)) => panel.paste(data),
            Some(Dialog::TextEncoding(picker)) => picker.paste(data, &self.text.encoding),
            Some(Dialog::TextPatch(panel)) => panel.paste(data),
            Some(Dialog::Analysis(dialog)) if dialog.has_filter_prompt() => {
                if let Err(error) = dialog.paste(data) {
                    self.notice(error);
                }
            }
            Some(Dialog::Strings(browser)) => browser.paste(data, last),
            Some(Dialog::Crypt(panel)) => panel.paste(data),
            Some(Dialog::Extensions(picker)) => picker.paste(data),
            Some(Dialog::Screen(panel)) => panel.paste(data),
            Some(Dialog::Integer(panel)) => panel.paste(data),
            Some(Dialog::FileName(prompt)) => prompt.paste(data),
            Some(Dialog::PasteReview(_)) => self.paste_into_review(data),
            Some(Dialog::Highlight(prompt)) => {
                if let Err(error) = prompt.paste(data) {
                    self.notice(error);
                }
            }
            Some(Dialog::BytePattern(input)) => {
                if let Err(error) = input.paste(data) {
                    self.notice(error);
                }
            }
            Some(Dialog::Search(prompt)) if prompt.has_caret() => prompt.paste(data),
            Some(Dialog::MultiSearch(panel)) => panel.paste(data),
            Some(Dialog::Replacement(panel)) => panel.paste(data),
            Some(Dialog::Calculator) if self.calculator.has_caret() => self.calculator.paste(data),
            Some(Dialog::Input(_) | Dialog::Search(_) | Dialog::Calculator) => {}
            _ => self.reject_paste(),
        }
    }

    fn reject_paste(&mut self) {
        self.mouse_map.reset_gestures();
        if self.dialog.is_some()
            || self.save_display.is_some()
            || self.editor.block_transfer_position().is_some()
        {
            return;
        }
        if self.reopen_required {
            return;
        }
        self.notice("Paste rejected: bytes can be pasted in Hex edit (F3); no pasted commands ran");
    }

    fn save_failed(&mut self, error: SaveError) {
        if self.pending_copy_prompt.is_some() {
            self.report_copy_error(&error.to_string());
            return;
        }
        match error {
            SaveError::RecoveryRetained(error) => {
                self.notice(format!(
                    "Save needs review. Run hiewbie --recovery FILE. {error}"
                ));
                self.stopped_save = Some(error.to_string());
            }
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
            SaveError::Unsupported(_)
                if let Some(reason) = (self.save_restriction)(self.editor.document().source()) =>
            {
                // The whole reason fits a narrow screen.
                self.notice(reason);
            }
            error => self.notice(format!("Save failed; pending edits retained: {error}")),
        }
    }

    fn capture_navigation_viewport(&mut self) {
        self.editor.set_navigation_viewport(BookmarkViewport {
            top: if self.editor.mode() == ViewMode::Text {
                FileOffset::new(self.text.top(self.editor.cursor().get()))
            } else {
                FileOffset::new(self.top.min(self.editor.cursor().get()))
            },
            column: self.text.horizontal().unwrap_or(0) as u16,
        });
    }

    fn key(&mut self, mut key: KeyEvent) -> UiAction {
        #[cfg(unix)]
        if let KeyCode::Modifier(modifier) = key.code {
            if let Some(held) = self.modifier_keys.update(modifier, key.kind) {
                self.update_held_modifiers(held, key.kind == KeyEventKind::Press);
            }
            return UiAction::Continue;
        }
        // A terminal can report Shift separately or encode a shifted function
        // key with an extended number, such as F19 for Shift+F7.
        let explicit_shift = key.modifiers == KeyModifiers::SHIFT;
        let held_shift = key.modifiers.is_empty() && self.held_modifiers == KeyModifiers::SHIFT;
        if let KeyCode::F(slot @ 1..=24) = key.code
            && (explicit_shift || held_shift)
        {
            if slot > 12 {
                key.code = KeyCode::F(slot - 12);
            }
            key.modifiers.insert(KeyModifiers::SHIFT);
        }
        #[cfg(windows)]
        {
            // Shift can be consumed when a console record is converted to a
            // character such as '*'. Its standalone transitions track release.
            let reported = if matches!(key.code, KeyCode::Char(_)) {
                key.modifiers | KeyModifiers::SHIFT
            } else {
                key.modifiers
            };
            self.held_modifiers &= reported;
        }
        if key.kind == KeyEventKind::Release {
            return UiAction::Continue;
        }
        if self.license_key(key) {
            return UiAction::Continue;
        }
        self.mouse_map.reset_gestures();
        self.shortcut_pointer.reset();
        if self.message_window_key(key) {
            return UiAction::Continue;
        }
        if self.text_index_seek().is_some() {
            if (key.code == KeyCode::Esc && key.modifiers.is_empty()) || is_control_char(key, 'c') {
                self.leave_text_index("Text indexing canceled · Showing raw bytes");
            }
            return UiAction::Continue;
        }
        if self.reopen_required {
            return if key.code == KeyCode::Esc || is_control_char(key, 'c') {
                UiAction::Exit
            } else {
                UiAction::Continue
            };
        }
        // The Ctrl+F3 run takes only Esc while it scans (FK-52).
        if self.replacing_matches() && !matches!(self.dialog, Some(Dialog::ReplaceRun(_))) {
            if key.code == KeyCode::Esc || is_control_char(key, 'c') {
                self.abort_replace_run();
            }
            return UiAction::Continue;
        }
        if self.macro_replay.is_some() {
            if key.code == KeyCode::Esc || is_control_char(key, 'c') {
                self.cancel_macro();
            }
            return UiAction::Continue;
        }
        if self.save_display.is_some() || self.screen_export.is_some() {
            // These overlays are routed separately from ordinary dialogs.
            if key.code == KeyCode::Esc && !key.modifiers.is_empty() {
                return UiAction::Continue;
            }
            if self.clipboard_key(key, clipboard::read) {
                return UiAction::Continue;
            }
            if self.save_display.is_some() {
                return self.save_key(key);
            }
        }
        if let Some(prompt) = &mut self.screen_export {
            return match prompt.key(key, &self.screen_history) {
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
        if matches!(
            (key.code, key.modifiers),
            (KeyCode::Char('b' | 'B'), KeyModifiers::ALT)
        ) && self.dialog.is_none()
        {
            return self.dispatch(Command::ViewControl(ViewControl::AlertSound));
        }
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
        if let Some(dialog) = &self.dialog {
            // Patches pages its signature outcomes with Shift, and an
            // extension or HEM window reads the chord itself.
            if !matches!(dialog, Dialog::Patches(_) | Dialog::Extensions(_)) {
                key = input::movement_key(key);
            }
            return if self.clipboard_key(key, clipboard::read) {
                UiAction::Continue
            } else {
                self.dialog_key(key)
            };
        }
        if self.pastes_bytes() && self.clipboard_key(key, clipboard::read) {
            return UiAction::Continue;
        }
        if let Some(action) = self.resident_key(key) {
            return action;
        }
        if let Some(command) = self.aliased_command(key) {
            return self.dispatch(command);
        }
        // Command-arrow is the macOS alias for document navigation. Keep
        // dialog input ahead of this mapping because Ctrl-End can trim a field.
        if cfg!(target_os = "macos")
            && (key.modifiers == KeyModifiers::SUPER
                || key.modifiers.is_empty() && self.held_modifiers == KeyModifiers::SUPER)
        {
            match key.code {
                KeyCode::Up => key = KeyEvent::new(KeyCode::Home, KeyModifiers::CONTROL),
                KeyCode::Down => key = KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL),
                _ => {}
            }
        }
        if is_control_char(key, '.') {
            self.toggle_recording();
            return UiAction::Continue;
        }
        if is_control_char(key, '-') {
            self.open_macro_list();
            return UiAction::Continue;
        }
        if let Some(slot) = macros::slot_key(key, self.control_digits_differ) {
            // HIEW 8.63 reports an empty slot in a window that the next key
            // closes (MAC-06).
            if !self.macros.get(slot).is_loaded() {
                self.dialog = Some(Dialog::MacroNotLoaded(slot));
            } else if let Err(error) = self.play_slot(slot) {
                self.notice(error);
            }
            return UiAction::Continue;
        }
        let plain_key = match (key.code, key.modifiers) {
            // Legacy VT encodes Ctrl+/ as 0x1f, decoded as Ctrl+7. Where the
            // keys differ, Ctrl+7 plays slot 7 above and never gets here.
            (KeyCode::Char('/' | '_' | '7'), KeyModifiers::CONTROL) => Some(KeyCode::F(1)),
            (code, KeyModifiers::NONE) => Some(code),
            _ => None,
        };
        if let Some(action) = plain_key.and_then(|code| self.plain_function(code)) {
            return action;
        }
        if key.modifiers == KeyModifiers::CONTROL && is_control_char(key, 'n') {
            return self
                .plain_function(KeyCode::F(11))
                .unwrap_or(UiAction::Continue);
        }
        if matches!(
            (key.code, key.modifiers),
            (KeyCode::Char('s' | 'S'), KeyModifiers::ALT)
        ) {
            if self.pending_nibble.is_some() && self.editor.is_inserting() {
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
        if matches!(
            (key.code, key.modifiers),
            (KeyCode::Char('a' | 'A'), KeyModifiers::ALT)
        ) {
            return self.dispatch(Command::ShowAddresses);
        }
        if matches!(
            (key.code, key.modifiers),
            (KeyCode::Char('d' | 'D'), KeyModifiers::ALT)
        ) {
            return self.dispatch(Command::ViewControl(ViewControl::CompareFile));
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
        if !self.editor.is_editing()
            && (key.code, key.modifiers) == (KeyCode::Backspace, KeyModifiers::ALT)
        {
            return self.dispatch(Command::GoForward);
        }
        if self.editor.is_editing()
            && self.editor.mode() == ViewMode::Hex
            && is_control_char(key, 't')
        {
            self.dialog = Some(Dialog::IntegerChoice(Default::default()));
            return UiAction::Continue;
        }
        // HIEW 8.63 has this key in Decode only.
        if self.editor.mode() == ViewMode::Code
            && matches!(
                (key.code, key.modifiers),
                (KeyCode::Char('l' | 'L'), KeyModifiers::ALT)
            )
        {
            return self.dispatch(Command::ViewControl(ViewControl::HighlightCode));
        }
        if matches!(
            (key.code, key.modifiers),
            (KeyCode::Char('='), KeyModifiers::ALT)
        ) || is_control_char(key, 'l')
        {
            return self.dispatch(Command::OpenCalculator);
        }
        if !self.editor.is_editing() {
            if key.code == KeyCode::Char('$')
                && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
            {
                return self.dispatch(Command::ViewControl(ViewControl::CopyAddress));
            }
            match (key.code, key.modifiers) {
                (KeyCode::Delete, KeyModifiers::SHIFT) => {
                    return self.dispatch(Command::ViewControl(ViewControl::CopyBlockText));
                }
                (KeyCode::Insert, KeyModifiers::CONTROL) => {
                    return self.dispatch(Command::ViewControl(ViewControl::CopyBlockBytes));
                }
                _ => {}
            }
            let annotation = match (key.code, key.modifiers) {
                (KeyCode::Char(';'), KeyModifiers::NONE)
                    if self.editor.mode() != ViewMode::Text =>
                {
                    Some(Command::OpenAnnotations(AnnotationDialog::Text(
                        TextAnnotation::Comment,
                    )))
                }
                (KeyCode::Char('m' | 'M'), KeyModifiers::ALT)
                    if self.editor.mode() == ViewMode::Hex =>
                {
                    Some(Command::OpenAnnotations(AnnotationDialog::Color))
                }
                (KeyCode::Char('n' | 'N'), KeyModifiers::ALT)
                    if self.editor.mode() == ViewMode::Hex =>
                {
                    Some(Command::NextColorMark)
                }
                _ => None,
            };
            if let Some(command) = annotation {
                return self.dispatch(command);
            }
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
        if !self.editor.is_editing() && is_control_char(key, 'w') {
            return self.dispatch(Command::OpenStrings);
        }
        if let Some(action) = self.modified_function(key.code, key.modifiers) {
            return action;
        }
        if let Some(action) = self.extension_shortcut(key) {
            return action;
        }
        if key.modifiers == KeyModifiers::SHIFT && self.shifts_hex_block() {
            let control = match key.code {
                KeyCode::Up => Some(ViewControl::ShiftBlockBack),
                KeyCode::Down => Some(ViewControl::ShiftBlockForward),
                _ => None,
            };
            if let Some(control) = control {
                return self.dispatch(Command::ViewControl(control));
            }
        }
        key = input::movement_key(key);
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return self.control_key(key);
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
        if matches!(key.code, KeyCode::Left | KeyCode::Right)
            && let Some(odd) = self.hex_character_alignment()
        {
            return self.move_hex_character(odd, key.code == KeyCode::Right);
        }

        match key.code {
            KeyCode::Esc => self.cancel_or_exit(),
            KeyCode::Left if self.hex_digit_navigation() => self.move_hex_digit(false),
            KeyCode::Right if self.hex_digit_navigation() => self.move_hex_digit(true),
            KeyCode::Right if self.editor.mode() == ViewMode::Hex => self.move_hex_byte(true),
            KeyCode::Left => self.dispatch(Command::Move(-1)),
            KeyCode::Right => self.dispatch(Command::Move(1)),
            KeyCode::Up => self.press_row_key(RowKey::Up),
            KeyCode::Down => self.press_row_key(RowKey::Down),
            KeyCode::PageUp => self.press_row_key(RowKey::PageUp),
            KeyCode::PageDown => self.press_row_key(RowKey::PageDown),
            KeyCode::Home => self.press_row_key(RowKey::FirstRow),
            KeyCode::End => self.press_row_key(RowKey::LastRow),
            _ if self.editor.is_editing() => self.edit_key(key.code),
            _ => self.view_key(key.code),
        }
    }

    fn has_input_caret(&self) -> bool {
        if self.license_hides_caret() || self.message_window.is_some() {
            return false;
        }
        if let Some(SaveDisplay::CopyPath(prompt)) = &self.save_display {
            return prompt.has_caret();
        }
        if let Some(prompt) = &self.screen_export {
            return prompt.paste_limit().is_some();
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
            Some(Dialog::Annotations(panel)) => panel.has_caret(),
            Some(Dialog::NameTransfer(_)) => false,
            Some(Dialog::BytePattern(input)) => input.has_caret(),
            Some(Dialog::Crypt(panel)) => panel.has_caret(),
            Some(Dialog::FileName(prompt)) => prompt.has_caret(),
            Some(Dialog::Highlight(_)) => true,
            Some(Dialog::Input(prompt)) => prompt.takes_text(),
            Some(Dialog::TextPatch(panel)) => panel.paste_limit().is_some(),
            Some(Dialog::Base(base)) => base.has_caret(),
            Some(Dialog::Search(search)) => search.has_caret(),
            Some(Dialog::MultiSearch(panel)) => panel.has_input(),
            Some(Dialog::Replacement(panel)) => panel.has_caret(),
            Some(Dialog::TextEncoding(picker)) => picker.has_caret(),
            Some(Dialog::Strings(strings)) => strings.has_caret(),
            Some(Dialog::Patches(patches)) => patches.has_caret(),
            Some(Dialog::Compare(panel)) => panel.has_caret(),
            Some(Dialog::PatchGroups(panel)) => panel.has_caret(),
            Some(Dialog::CommandIndex(index)) => index.paste_limit().is_some(),
            Some(Dialog::Macro(panel)) => panel.paste_limit().is_some(),
            Some(Dialog::Calculator) => self.calculator.has_caret(),
            Some(Dialog::Assembly(input)) => input.has_caret(),
            Some(Dialog::Integer(input)) => input.has_caret(),
            Some(Dialog::Extensions(picker)) => picker.paste_limit().is_some(),
            Some(Dialog::Screen(panel)) => panel.paste_limit().is_some(),
            Some(Dialog::BlockWrite(dialog)) => dialog.has_caret(),
            Some(Dialog::BlockRead(form)) => form.has_caret(),
            Some(Dialog::Analysis(dialog)) => dialog.caret().is_some(),
            None => {
                self.editor.is_editing()
                    && (!self.editor.document().is_empty() || self.editor.is_inserting())
            }
            _ => false,
        }
    }

    /// The mode of the caret that `has_input_caret` reports.
    fn caret_mode(&self) -> CaretMode {
        if let Some(SaveDisplay::CopyPath(prompt)) = &self.save_display {
            return prompt.path.caret_mode();
        }
        if let Some(prompt) = &self.screen_export {
            return prompt.caret_mode();
        }
        match self.dialog.as_ref() {
            Some(Dialog::Annotations(panel)) => panel.caret_mode(),
            Some(Dialog::BytePattern(input)) => input.caret_mode(),
            Some(Dialog::Crypt(panel)) => panel.caret_mode(),
            Some(Dialog::FileName(prompt)) => prompt.caret_mode(),
            Some(Dialog::Highlight(prompt)) => prompt.caret_mode(),
            Some(Dialog::Input(prompt)) => prompt.input.caret_mode(),
            Some(Dialog::TextPatch(panel)) => panel.caret_mode(),
            Some(Dialog::Base(base)) => base.caret_mode(),
            Some(Dialog::Search(search)) => search.caret_mode(),
            Some(Dialog::MultiSearch(panel)) => panel.caret_mode(),
            Some(Dialog::Replacement(panel)) => panel.caret_mode(),
            Some(Dialog::TextEncoding(picker)) => picker.caret_mode(),
            Some(Dialog::Strings(strings)) => strings.caret_mode(),
            Some(Dialog::Patches(patches)) => patches.caret_mode(),
            Some(Dialog::Compare(panel)) => panel.caret_mode(),
            Some(Dialog::PatchGroups(panel)) => panel.caret_mode(),
            Some(Dialog::CommandIndex(index)) => index.caret_mode(),
            Some(Dialog::Macro(panel)) => panel.caret_mode(),
            Some(Dialog::Calculator) => self.calculator.caret_mode(),
            Some(Dialog::Assembly(input)) => input.caret_mode(),
            Some(Dialog::Integer(input)) => input.caret_mode(),
            Some(Dialog::Extensions(picker)) => picker.caret_mode(),
            Some(Dialog::Screen(panel)) => panel.caret_mode(),
            Some(Dialog::BlockWrite(dialog)) => dialog.caret_mode(),
            Some(Dialog::BlockRead(form)) => form.caret_mode(),
            Some(Dialog::Analysis(dialog)) => dialog.caret().unwrap_or(CaretMode::Edit),
            None if self.editor.is_inserting() => CaretMode::Insert,
            _ => CaretMode::Edit,
        }
    }

    #[cfg(test)]
    fn input_caret(&self) -> Option<CaretMode> {
        self.has_input_caret().then(|| self.caret_mode())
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

    fn press_row_key(&mut self, key: RowKey) -> UiAction {
        if matches!(key, RowKey::PageUp | RowKey::PageDown)
            && self.editor.is_inserting()
            && self.pending_nibble.is_some()
        {
            self.notice("Complete the hex byte or press Backspace to cancel it.");
            return UiAction::Continue;
        }
        let result = self.row_key(key);
        self.report(result)
    }

    /// Finish a key that can fail.
    fn report(&mut self, result: Result<(), hiewbie_core::Error>) -> UiAction {
        if let Err(error) = result {
            self.notice(error.to_string());
        }
        UiAction::Continue
    }

    /// Do what the key does on this screen. A macro in a slot presses the key
    /// again, and an error has to stop it.
    fn row_key(&mut self, key: RowKey) -> Result<(), hiewbie_core::Error> {
        if self.text_navigation() {
            return self.text_row_key(key);
        }
        let forward = matches!(key, RowKey::Down | RowKey::PageDown | RowKey::LastRow);
        match (self.editor.mode(), key) {
            (ViewMode::Code, RowKey::PageUp | RowKey::PageDown) if self.editor.is_editing() => {
                self.move_code_edit_row(key)
            }
            (ViewMode::Code, _) if self.hex_digit_navigation() => match key {
                RowKey::Up | RowKey::Down => self.move_code_edit_row(key),
                _ => Ok(()),
            },
            (ViewMode::Code, _) if self.code_navigation() => match key {
                RowKey::Up | RowKey::Down => self.move_code_row(forward),
                RowKey::PageUp => self.page_code_up(),
                RowKey::PageDown => self.page_code_down(),
                // The keys do nothing in HIEW 8.63 (DEC-16).
                RowKey::FirstRow | RowKey::LastRow => self.go_to_code_edge(forward),
            },
            (ViewMode::Hex, RowKey::Up | RowKey::Down) => self.move_hex_row(forward),
            (ViewMode::Hex, RowKey::PageUp | RowKey::PageDown) => self.page_hex(forward),
            (ViewMode::Hex, RowKey::FirstRow | RowKey::LastRow) => self.hex_row_edge(forward),
            (_, RowKey::Up | RowKey::Down) => {
                let row = self.bytes_per_row as i64;
                self.dispatch_checked(Command::Move(if forward { row } else { -row }))
                    .map(drop)
            }
            (_, RowKey::PageUp | RowKey::PageDown) => {
                let page = self.page_step();
                self.dispatch_checked(Command::Move(if forward { page } else { -page }))
                    .map(drop)
            }
            (_, RowKey::FirstRow) => self
                .dispatch_checked(Command::GotoRowStart {
                    width: self.row_width(),
                    phase: self.row_phase(),
                })
                .map(drop),
            (_, RowKey::LastRow) => self
                .dispatch_checked(Command::GotoRowEnd {
                    width: self.row_width(),
                    phase: self.row_phase(),
                    eof: false,
                })
                .map(drop),
        }
    }

    fn code_navigation(&self) -> bool {
        self.editor.mode() == ViewMode::Code && !self.editor.is_editing()
    }

    fn cancel_or_exit(&mut self) -> UiAction {
        if self.editor.is_editing() {
            let action = self.dispatch(Command::DiscardEdit);
            // The command has put the cursor back.
            if let Some(top) = self.binary_edit_top.take() {
                self.top = top;
                self.hex_unaligned = self.editor.mode() == ViewMode::Hex;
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
        if self.member_parent.is_some() {
            self.return_from_member();
            return UiAction::Continue;
        }
        if self.editor.document().is_dirty() {
            // No frontend path should create this state. Retain a defensive
            // barrier if a future command leaves an overlay outside edit mode.
            self.notice("Pending edits exist; resolve the edit transaction before exiting");
            UiAction::Continue
        } else {
            match action {
                UiAction::Exit => self.leave_with_macros(macros::Leave::Exit),
                UiAction::ExitKeepTimestamp => self.leave_with_macros(macros::Leave::KeepTimestamp),
                action => action,
            }
        }
    }

    fn begin_edit(&mut self) -> UiAction {
        if self.editor.mode() == ViewMode::Text && !self.editor.is_editing() {
            self.prepare_text_options();
        }
        let binary_top = (matches!(self.editor.mode(), ViewMode::Hex | ViewMode::Code)
            && !self.editor.is_editing())
        .then_some(self.top);
        self.entry_column = match self.editor.mode() {
            ViewMode::Hex | ViewMode::Code => EntryColumn::Hex,
            ViewMode::Text => EntryColumn::Ascii,
        };
        self.editor.refresh_analysis();
        self.edit_format = self.editor.executable().map(|image| image.format);
        self.hint("Editing: F9 saves; Esc discards; F3 restores byte; Backspace restores previous");
        let action = self.dispatch(Command::BeginEdit);
        if self.editor.is_editing() {
            if binary_top.is_some() {
                self.binary_edit_top = binary_top;
            }
            if matches!(self.file_access, FileAccess::Read) {
                self.file_access = FileAccess::Write;
            }
            let source = self.editor.document().source();
            if let Some(message) =
                (self.save_restriction)(source).or_else(|| (self.names_notice)(source))
            {
                self.notice(message);
            }
        }
        action
    }

    fn save(&mut self) -> UiAction {
        if self.pending_nibble.is_some() && self.editor.is_inserting() {
            self.notice(
                "Incomplete hex byte: enter its second digit, or Backspace to cancel the digit",
            );
            return UiAction::Continue;
        }
        self.dispatch(Command::Save)
    }

    fn view_key(&mut self, code: KeyCode) -> UiAction {
        match code {
            KeyCode::Enter => {
                self.hint("Mode changed; Ctrl+A selects the Code architecture");
                self.dispatch(Command::CycleMode)
            }
            KeyCode::Backspace => self.dispatch(Command::ReturnNavigation),
            KeyCode::Char('/') if self.code_navigation() => self.dispatch(Command::ResyncCode),
            KeyCode::Char('/') if self.later_keys && self.editor.mode() == ViewMode::Hex => {
                self.dispatch(Command::ViewControl(ViewControl::AlignHexRow))
            }
            KeyCode::Char(' ')
                if self.code_navigation() && self.editor.jump_table().command(' ').is_none() =>
            {
                self.dispatch(Command::ViewControl(ViewControl::CodeRow))
            }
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
            KeyCode::Insert if matches!(self.editor.mode(), ViewMode::Hex | ViewMode::Text) => {
                self.dispatch(Command::ToggleInsert)
            }
            KeyCode::Delete
                if self.editor.is_inserting()
                    && self.editor.mode() != ViewMode::Text
                    && self.editor.cursor().get() < self.editor.document().len() =>
            {
                self.dispatch(Command::DeleteBytes(1))
            }
            KeyCode::Enter if self.editor.mode() == ViewMode::Code => {
                self.dispatch(Command::OpenAssembly)
            }
            KeyCode::Tab => {
                let low = self.hex_caret_on_low_digit();
                if let Err(error) = self.commit_pending_overwrite() {
                    self.notice(error.to_string());
                    return UiAction::Continue;
                }
                if self.editor.mode() == ViewMode::Code {
                    self.pointed_low_nibble = low;
                    return self.dispatch(Command::OpenAssembly);
                }
                self.clear_hex_entry();
                self.entry_column = match self.entry_column {
                    EntryColumn::Hex => EntryColumn::Ascii,
                    EntryColumn::Ascii => EntryColumn::Hex,
                };
                self.hint(match self.entry_column {
                    EntryColumn::Hex => {
                        "Hex entry: Left/Right selects a digit; F9 saves; Esc discards"
                    }
                    EntryColumn::Ascii if self.editor.mode() == ViewMode::Text => {
                        "Text entry uses the selected encoding. Insert switches entry mode"
                    }
                    EntryColumn::Ascii => {
                        "Character entry uses the current byte table. F9 saves; Esc discards"
                    }
                });
                UiAction::Continue
            }
            KeyCode::Backspace
                if self.editor.mode() != ViewMode::Text && self.hex_digit_navigation() =>
            {
                self.restore_edit_byte(true)
            }
            KeyCode::Backspace if self.pending_nibble.is_some() => {
                self.clear_hex_entry();
                self.hint("Pending hex digit cancelled; document unchanged");
                UiAction::Continue
            }
            KeyCode::Backspace => self.restore_edit_byte(true),
            KeyCode::Char(character) => self.enter_character(character),
            _ => {
                self.clear_hex_entry();
                self.notice("Edit binding unavailable; F1 help, F9 save, Esc discard");
                UiAction::Continue
            }
        }
    }

    fn restore_edit_byte(&mut self, previous: bool) -> UiAction {
        if let Some(odd) = self.hex_character_alignment() {
            return self.dispatch(Command::RestoreHexWord { odd, previous });
        }
        if !previous
            && self.editor.mode() != ViewMode::Text
            && !self.editor.is_inserting()
            && self.editor.cursor().get() == self.editor.document().len()
        {
            return UiAction::Continue;
        }
        let at_start = self.editor.cursor().get() == 0;
        let hex_overwrite = self.editor.mode() != ViewMode::Text && self.hex_digit_navigation();
        if previous && hex_overwrite && at_start {
            return UiAction::Continue;
        }
        let low = self.hex_digit_navigation()
            && self.hex_caret_on_low_digit()
            && (previous || self.editor.mode() == ViewMode::Code);
        let command = match (previous, self.pending_nibble.filter(|_| hex_overwrite)) {
            (true, Some(digit)) => Command::RestorePreviousByteWithHighDigit(digit),
            (true, None) => Command::RestorePreviousByte,
            (false, _) => Command::RestoreByte,
        };
        let length = self.editor.document().len();
        match self.editor.dispatch(command) {
            Ok(_) => {
                self.clear_hex_entry();
                if self.editor.document().len() < length {
                    self.reset_structural_view();
                    self.hint("Append removed. F9 saves. Esc discards.");
                    return UiAction::Continue;
                }
                if previous {
                    self.hint(if at_start {
                        "No previous byte at start of file"
                    } else {
                        "Previous byte restored; F9 saves; Esc discards"
                    });
                } else {
                    if self.editor.mode() != ViewMode::Text && !self.editor.is_inserting() {
                        self.move_hex_byte(true);
                    }
                    self.hint("Original byte restored; F9 saves; Esc discards");
                }
                self.pointed_low_nibble = low;
            }
            Err(error) => self.notice(error.to_string()),
        }
        UiAction::Continue
    }

    fn commit_pending_overwrite(&mut self) -> Result<(), hiewbie_core::Error> {
        let Some(high) = self.pending_nibble.filter(|_| !self.editor.is_inserting()) else {
            return Ok(());
        };
        let offset = self.editor.cursor();
        let mut byte = [0];
        if self.editor.document_mut().read_at(offset, &mut byte)? != 1 {
            return Err(hiewbie_core::Error::OutOfBounds {
                offset: offset.get(),
                length: 1,
                document_len: self.editor.document().len(),
            });
        }
        self.editor
            .dispatch(Command::WriteByte((high << 4) | (byte[0] & 15)))?;
        self.pending_nibble = None;
        let ahead = self.editor.cursor().get() - offset.get();
        self.editor.dispatch(Command::Move(-(ahead as i64)))?;
        Ok(())
    }

    fn enter_character(&mut self, character: char) -> UiAction {
        let extending_hex = self.editor.mode() != ViewMode::Text
            && !self.editor.is_inserting()
            && self.editor.cursor().get() == self.editor.document().len();
        match self.entry_column {
            EntryColumn::Hex => {
                let Some(digit) = character.to_digit(16).filter(|_| character.is_ascii()) else {
                    return UiAction::Continue;
                };
                if extending_hex {
                    if self.pointed_low_nibble {
                        return self.append_hex_edit_byte(digit as u8, false);
                    }
                    return self.append_hex_edit_byte((digit as u8) << 4, true);
                }
                let mut high = self.pending_nibble;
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
                    self.hint(if self.editor.is_inserting() {
                        "Enter the second digit to insert the new byte"
                    } else {
                        "F9 saves the changed high digit; Esc discards it"
                    });
                    UiAction::Continue
                }
            }
            EntryColumn::Ascii => {
                let character = self.extensions.typed(character);
                if self.editor.mode() == ViewMode::Text {
                    return self.enter_text_character(character);
                }
                if let Some(odd) = self.hex_character_alignment() {
                    return self.enter_hex_word(odd, character);
                }
                let Some(byte) = self.text.encoding.hex_table().encode_byte(character) else {
                    self.notice("The current table cannot encode this character as one byte");
                    return UiAction::Continue;
                };
                if extending_hex {
                    self.append_hex_edit_byte(byte, false)
                } else {
                    self.hint(if self.editor.is_inserting() {
                        "Byte inserted; F9/Ctrl+S saves; Esc discards"
                    } else {
                        "Byte overwrite applied; F9/Ctrl+S saves; Esc discards"
                    });
                    self.dispatch(Command::WriteByte(byte))
                }
            }
        }
    }

    fn append_hex_edit_byte(&mut self, byte: u8, low_caret: bool) -> UiAction {
        let command = if self.editor.mode() == ViewMode::Hex {
            Command::AppendHexByte(byte)
        } else {
            Command::InsertFill { length: 1, byte }
        };
        if let Err(error) = self.dispatch_checked(command) {
            self.notice(error.to_string());
            return UiAction::Continue;
        }
        self.hint("Byte appended; F9 saves; Esc discards");
        if low_caret {
            self.pointed_low_nibble = true;
            UiAction::Continue
        } else {
            self.dispatch(Command::GotoHexEof)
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
                ViewMode::Code if matches!(key.code, KeyCode::Left | KeyCode::Right) => {
                    if self.editor.is_editing() {
                        return UiAction::Continue;
                    }
                    let control = if key.code == KeyCode::Left {
                        ViewControl::NarrowOpcodeColumn
                    } else {
                        ViewControl::WidenOpcodeColumn
                    };
                    return self.dispatch(Command::ViewControl(control));
                }
                _ => {}
            }
        }
        if key.modifiers == KeyModifiers::CONTROL
            && !self.editor.is_editing()
            && matches!(key.code, KeyCode::Backspace | KeyCode::Char('h'))
        {
            return self.dispatch(Command::FileNavigation(FileNavigation::History));
        }
        if key.modifiers.intersects(
            KeyModifiers::ALT | KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META,
        ) {
            self.clear_hex_entry();
            self.notice("This modifier combination is not implemented");
            return UiAction::Continue;
        }
        match key.code {
            KeyCode::Char('x' | 'X') if key.modifiers == KeyModifiers::CONTROL => {
                self.dispatch(Command::OpenDisplayBase)
            }
            KeyCode::Char('t' | 'T')
                if key.modifiers == KeyModifiers::CONTROL
                    && (self.code_navigation()
                        || (!self.editor.is_editing()
                            && self.editor.mode() == ViewMode::Hex
                            && self.editor.reference_relocation().is_some())) =>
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
            KeyCode::Char('b' | 'B') if !self.editor.is_editing() => {
                self.dispatch(Command::ViewControl(ViewControl::Bitness))
            }
            KeyCode::Char('b' | 'B')
                if matches!(self.editor.mode(), ViewMode::Hex | ViewMode::Text) =>
            {
                self.dispatch(Command::ToggleInsert)
            }
            KeyCode::Char('a' | 'A') if !self.editor.is_editing() => {
                self.dispatch(Command::ViewControl(ViewControl::Profiles))
            }
            KeyCode::Char('o' | 'O') if !self.editor.is_editing() => {
                self.dispatch(Command::ViewControl(ViewControl::Header))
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
                if key.code == KeyCode::End && self.code_navigation() {
                    self.place_code_end();
                }
                self.editor.restart_search_at_boundary();
                action
            }
            KeyCode::Char('e' | 'E') => self.begin_edit_or_text_patch(),
            KeyCode::Char('s' | 'S') => self.save(),
            KeyCode::Char('z' | 'Z') => self.dispatch(Command::Undo),
            KeyCode::Char('y' | 'Y') => self.dispatch(Command::Redo),
            KeyCode::Char('g' | 'G') if !self.editor.is_editing() => {
                self.dispatch(Command::ViewControl(ViewControl::Goto))
            }
            KeyCode::Char('f' | 'F') if !self.editor.is_editing() => {
                self.dispatch(Command::ViewControl(ViewControl::Search))
            }
            KeyCode::Enter | KeyCode::Char('j' | 'J')
                if key.modifiers == KeyModifiers::CONTROL
                    && self.code_navigation()
                    && self.editor.can_continue_pe_references() =>
            {
                self.dispatch(Command::NextReference)
            }
            KeyCode::Enter | KeyCode::Char('r' | 'R') if !self.editor.is_editing() => {
                self.dispatch(Command::ViewControl(ViewControl::RepeatSearch))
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

    /// Opens the Ctrl+F10 state file prompt, with `error` from a failed save.
    /// Saves the state at exit and proposes the file in the Ctrl+F10 prompt,
    /// as HIEW 8.63 does with `/SAV`.
    fn use_state_file(&mut self, path: Option<&Path>) {
        self.state_enabled = path.is_some();
        self.state_file_name = path.and_then(Path::to_str).map(str::to_owned);
    }

    fn open_state_prompt(&mut self, error: Option<String>) {
        let folder = std::env::current_dir().ok();
        let name = self.state_file_name.as_deref();
        let prompt = match error {
            Some(error) => file_prompt::FilePrompt::with_error(
                name.unwrap_or(file_prompt::DEFAULT_STATE_FILE),
                folder,
                error,
            ),
            None => file_prompt::FilePrompt::new(name, folder),
        };
        self.dialog = Some(Dialog::FileName(Box::new(prompt)));
    }

    fn open_prompt(&mut self, kind: PromptKind) {
        self.open_prompt_from_analysis(kind, None);
    }

    fn open_prompt_from_analysis(&mut self, kind: PromptKind, origin: Option<AnalysisDialog>) {
        let prefill = match kind {
            PromptKind::Goto => self.prompt_histories[kind as usize]
                .latest()
                .map(String::as_str),
            // HIEW 8.63 offers one byte; the first character replaces it.
            PromptKind::Insert => Some("1"),
            PromptKind::RawBase | PromptKind::HeaderField => None,
        };
        let mut input = Field::new(prefill.unwrap_or_default().chars().collect());
        input.replace_on_next_input();
        self.dialog = Some(Dialog::Input(InputDialog {
            kind,
            analysis_origin: origin.map(Box::new),
            input,
            history: None,
            help: None,
            error: None,
            alert: None,
            header_field: None,
        }));
    }

    fn dialog_key(&mut self, key: KeyEvent) -> UiAction {
        // A terminal that distinguishes modified Escape must not cancel an
        // editor dialog or discard its draft when that chord arrives.
        if key.code == KeyCode::Esc && !key.modifiers.is_empty() {
            return UiAction::Continue;
        }
        let Some(mut dialog) = self.dialog.take() else {
            return UiAction::Continue;
        };
        if let Some((topic, help)) = dialog.confirmation_help() {
            if Help::route_key(help, key).is_none() {
                self.dialog = Some(dialog);
                return UiAction::Continue;
            }
            if modal_keys::action(modal_keys::HELP_KEYS, key).is_some() {
                *help = Some(Help::new(topic));
                self.dialog = Some(dialog);
                return UiAction::Continue;
            }
        }
        match dialog {
            Dialog::Annotations(panel) => self.annotation_key(panel, key),
            Dialog::NameTransfer(panel) => self.name_transfer_key(*panel, key),
            Dialog::Calculator => {
                self.calculator_key(key);
                UiAction::Continue
            }
            Dialog::BlockWrite(dialog) => self.block_write_key(dialog, key),
            Dialog::Extensions(picker) => self.extension_key(picker, key),
            Dialog::Screen(panel) => self.screen_key(panel, key),
            Dialog::BlockRead(dialog) => self.block_read_key(dialog, key),
            Dialog::BytePattern(input) => self.byte_pattern_key(input, key),
            Dialog::Crypt(panel) => self.transform_key(panel, key),
            Dialog::Integer(panel) => self.integer_key(panel, key),
            Dialog::IntegerChoice(choice) => self.integer_choice_key(choice, key),
            Dialog::Assembly(input) => {
                self.assembly_key(input, key);
                UiAction::Continue
            }
            Dialog::Replacement(panel) => self.replacement_key(*panel, key),
            Dialog::MultiSearch(mut panel) => {
                let action = panel.key(key);
                if action.is_some() {
                    self.dialog = Some(Dialog::MultiSearch(panel));
                }
                action.unwrap_or(UiAction::Continue)
            }
            Dialog::Search(search) => self.search_key(search, key),
            Dialog::Input(input) => self.prompt_key(input, key),
            Dialog::TextPatch(panel) => self.text_patch_key(panel, key),
            Dialog::Base(base) => self.base_key(base, key),
            Dialog::Analysis(dialog) => {
                self.analysis_key(dialog, key);
                UiAction::Continue
            }
            Dialog::Strings(strings) => self.strings_key(strings, key),
            Dialog::References(browser) => self.reference_list_key(browser, key),
            Dialog::InstructionRelocations(mut panel) => {
                if key.modifiers.is_empty() {
                    match key.code {
                        KeyCode::Esc => return UiAction::Continue,
                        KeyCode::Enter => {
                            if let Some(selection) = panel.selection() {
                                return self
                                    .dispatch(Command::GotoInstructionRelocation(selection));
                            }
                        }
                        code => panel.move_selection(code),
                    }
                }
                self.dialog = Some(Dialog::InstructionRelocations(panel));
                UiAction::Continue
            }
            Dialog::Patches(patches) => self.patches_key(patches, key),
            Dialog::Compare(panel) => self.compare_key(panel, key),
            Dialog::PatchGroups(panel) => self.patch_groups_key(panel, key),
            Dialog::Live(window) => self.live_key(window, key),
            Dialog::LiveQuestion => self.live_question_key(key),
            Dialog::PeChecksum(dialog) => {
                self.checksum_key(dialog, key);
                UiAction::Continue
            }
            Dialog::LogicalSection(section) => {
                self.logical_section_key(section, key);
                UiAction::Continue
            }
            Dialog::TextEncoding(picker) => {
                self.text_encoding_key(picker, key);
                UiAction::Continue
            }
            Dialog::Macro(panel) => {
                self.shortcut_pointer.reset();
                self.macro_key(panel, key)
            }
            Dialog::CommandIndex(index) => {
                self.shortcut_pointer.reset();
                self.command_index_key(index, key)
            }
            Dialog::KeyHints(hints) => {
                self.shortcut_pointer.reset();
                self.key_hints_key(hints, key)
            }
            Dialog::License(origin) => {
                // Without release events the panel cannot follow held keys,
                // so this fallback closes on the next key. F2 and I keep the
                // F1 → I → I route to File information.
                self.shortcut_pointer.reset();
                if matches!(
                    (key.code, key.modifiers),
                    (KeyCode::F(2) | KeyCode::Char('i' | 'I'), KeyModifiers::NONE)
                        | (KeyCode::Char('I'), KeyModifiers::SHIFT)
                ) {
                    self.dialog = Some(Dialog::License(origin));
                    return UiAction::FileInformation;
                }
                self.dialog = origin.restore();
                UiAction::Continue
            }
            Dialog::FileInformation(information) => {
                self.shortcut_pointer.reset();
                self.dialog = information.key(key);
                UiAction::Continue
            }
            Dialog::CodeRow(row) => {
                self.dialog = row.key(key).map(|row| Dialog::CodeRow(Box::new(row)));
                UiAction::Continue
            }
            Dialog::ReferenceMiss if self.return_from_string_reference() => UiAction::Continue,
            Dialog::SearchMiss(_) | Dialog::OtherMiss(_) | Dialog::MacroNotLoaded(_) => {
                UiAction::Continue
            }
            Dialog::ReplaceRun(prompt) => self.replace_run_key(prompt, key),
            Dialog::OpenAlert { mut alerts, reload } => {
                if !alerts.is_empty() {
                    alerts.remove(0);
                }
                if alerts.is_empty() {
                    self.close_open_alert();
                } else {
                    self.dialog = Some(Dialog::OpenAlert { alerts, reload });
                }
                UiAction::Continue
            }
            Dialog::CursorOffsets(dialog) => self.cursor_offset_key(dialog, key),
            Dialog::PasteReview(review) => self.paste_review_key(review, key),
            Dialog::Highlight(prompt) => self.highlight_key(prompt, key),
            Dialog::FileName(mut prompt) => match prompt.key(key) {
                file_prompt::Action::Continue => {
                    self.dialog = Some(Dialog::FileName(prompt));
                    UiAction::Continue
                }
                file_prompt::Action::Cancel => {
                    self.hint("Dialog canceled");
                    if let file_prompt::Purpose::Decoder { origin, .. } = prompt.purpose {
                        self.dialog = Some(Dialog::Analysis(*origin));
                    }
                    UiAction::Continue
                }
                file_prompt::Action::Accept(path)
                    if matches!(prompt.purpose, file_prompt::Purpose::Compare) =>
                {
                    self.open_compare(path, prompt);
                    UiAction::Continue
                }
                file_prompt::Action::Accept(path) => match prompt.purpose {
                    file_prompt::Purpose::Compare => UiAction::Continue,
                    file_prompt::Purpose::State => {
                        self.state_file_name = Some(prompt.name());
                        UiAction::SaveStateAs(path)
                    }
                    file_prompt::Purpose::Decoder { decoder, .. } => {
                        self.configure_decoder(decoder, prompt);
                        UiAction::Continue
                    }
                },
                file_prompt::Action::Browse => {
                    self.dialog = Some(Dialog::FileName(prompt));
                    UiAction::BrowseFileName
                }
            },
            Dialog::Help(mut help) if help.filters() => {
                help.clear_pointer();
                self.dialog = match help.action(key) {
                    help::HelpAction::Close => help.into_below().map(Dialog::Help),
                    _ => Some(Dialog::Help(help)),
                };
                UiAction::Continue
            }
            Dialog::SearchCount(count) => {
                let close = key.code == KeyCode::Esc
                    || is_control_char(key, 'c')
                    || (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE);
                self.dialog = if close {
                    count.back.map(|search| Dialog::Search(*search))
                } else {
                    Some(Dialog::SearchCount(count))
                };
                UiAction::Continue
            }
            _ if key.code == KeyCode::Esc || is_control_char(key, 'c') => {
                if matches!(dialog, Dialog::Mode(_)) {
                    self.mode_viewports.reference_cursor = None;
                }
                self.hint("Dialog canceled");
                UiAction::Continue
            }
            Dialog::SearchNotice(message) => {
                if key.code != KeyCode::Enter || !key.modifiers.is_empty() {
                    self.dialog = Some(Dialog::SearchNotice(message));
                }
                UiAction::Continue
            }
            Dialog::ReferenceMiss => UiAction::Continue,
            Dialog::BlockTransfer(mut confirmation) => {
                let answer = save::agrees(key);
                match (key.code, key.modifiers) {
                    _ if answer == Some(true) => {
                        if let Err(error) = self
                            .editor
                            .start_block_transfer(confirmation.transfer, confirmation.placement)
                        {
                            self.notice(error.to_string());
                        }
                    }
                    _ if answer == Some(false) => {}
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
                UiAction::Continue
            }
            Dialog::Resize(confirmation) => {
                // As in HIEW, only Y and N answer; other keys keep the question.
                match (key.code, key.modifiers) {
                    (KeyCode::Char('n' | 'N'), KeyModifiers::NONE)
                    | (KeyCode::Char('N'), KeyModifiers::SHIFT) => {}
                    (KeyCode::Char('y' | 'Y'), KeyModifiers::NONE)
                    | (KeyCode::Char('Y'), KeyModifiers::SHIFT) => {
                        if confirmation.command
                            == Command::ViewControl(ViewControl::ForgetSavedEdits)
                        {
                            self.forget_saved_edits();
                        } else if let Err(error) = self.apply_structural_edit(confirmation.command)
                        {
                            self.notice(error);
                        }
                    }
                    _ => self.dialog = Some(Dialog::Resize(confirmation)),
                }
                UiAction::Continue
            }
            Dialog::Help(mut help) => {
                help.clear_pointer();
                match (key.code, key.modifiers) {
                    (KeyCode::Tab, KeyModifiers::NONE) => self.open_key_hints(help),
                    (KeyCode::Char('.'), KeyModifiers::NONE) => self.toggle_recording(),
                    (KeyCode::Char('-'), KeyModifiers::NONE) => self.open_macro_list(),
                    (KeyCode::Char('/'), KeyModifiers::NONE) => {
                        self.dialog = Some(Dialog::CommandIndex(Box::new(
                            command_index::CommandIndex::new(
                                self,
                                command_index::IndexReturn::Help(help),
                            ),
                        )));
                    }
                    (KeyCode::Char('d' | 'D'), KeyModifiers::NONE) => {
                        self.dialog = Some(Dialog::Help(Help::differences(Some(help))));
                    }
                    (KeyCode::Char('i' | 'I'), KeyModifiers::NONE) => {
                        self.dialog = Some(Dialog::License(key_hints::LicenseReturn::Help(help)));
                    }
                    _ => match help.action(key) {
                        help::HelpAction::Continue => self.dialog = Some(Dialog::Help(help)),
                        help::HelpAction::Close => {}
                        help::HelpAction::ToggleInspector => {
                            self.inspector_enabled = !self.inspector_enabled;
                        }
                        help::HelpAction::ToggleHexRows if self.hex_rows.fixed => {
                            self.hex_rows.fixed = false;
                        }
                        help::HelpAction::ToggleHexRows => {
                            self.hex_rows.wide = !self.hex_rows.wide;
                        }
                        help::HelpAction::Run(command) => return self.key(command),
                    },
                }
                UiAction::Continue
            }
            Dialog::LineFeed(selected) => {
                self.text_line_feed_key(selected, key);
                UiAction::Continue
            }
            Dialog::AddressMap(picker) => self.address_map_key(picker, key),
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
                    let command = if key.code == KeyCode::Enter {
                        Some(Command::SetMode(match picker.selected {
                            ModeChoice::Text => ViewMode::Text,
                            ModeChoice::Hex => ViewMode::Hex,
                            ModeChoice::Code => ViewMode::Code,
                        }))
                    } else {
                        modal_keys::action(MODE_KEYS, key).and_then(Result::ok)
                    };
                    if let Some(command) = command {
                        self.dispatch(command);
                        let mode = self.editor.mode();
                        if command == Command::CycleMode {
                            self.hint(format!("{mode} view selected"));
                        } else {
                            self.hint(format!("{mode} view selected; cursor unchanged"));
                        }
                        return UiAction::Continue;
                    }
                }
                self.dialog = Some(Dialog::Mode(picker));
                UiAction::Continue
            }
        }
    }

    /// Go where the entry of the F5 prompt leads, or say why it leads nowhere.
    fn submit_goto(&mut self, mut input: InputDialog) {
        let entry = input.input.text();
        let result = match self.editor.goto_entry_address(&entry) {
            Err(error) if error.is_no_address() => {
                if self.wait_for_names(NamesFor::Goto) {
                    self.dialog = Some(Dialog::Input(input));
                    return;
                }
                self.editor.goto_entry(&entry)
            }
            result => result,
        };
        self.prompt_histories[input.kind as usize].remember(entry);
        match result {
            Ok(effect) => self.show_goto_target(&effect),
            Err(error) => {
                input.alert = Some(goto_alert(&error));
                self.dialog = Some(Dialog::Input(input));
            }
        }
    }

    fn prompt_key(&mut self, mut input: InputDialog, key: KeyEvent) -> UiAction {
        if input.alert.take().is_some() {
            input.input.keep_on_input();
            self.dialog = Some(Dialog::Input(input));
            return UiAction::Continue;
        }
        let index = input.kind as usize;
        if let Some(help) = &mut input.help {
            if help.closes(key) {
                input.help = None;
            }
        } else if input.history.is_some() {
            if let Some(value) = self.prompt_histories[index].pick(&mut input.history, key) {
                input.input.set(value.chars().collect());
                input.error = None;
            }
        } else if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            self.dialog = input
                .analysis_origin
                .map(|dialog| Dialog::Analysis(*dialog));
            self.hint("Dialog canceled");
            return UiAction::Continue;
        } else if modal_keys::action(input.functions(), key).is_some() {
            input.help = input.help_topic().map(Help::new);
        } else {
            match (key.code, key.modifiers) {
                (KeyCode::Enter, KeyModifiers::NONE) => {
                    let value = input.input.text();
                    if input.kind == PromptKind::HeaderField {
                        let Some(header) = &mut input.header_field else {
                            self.notice("Header field selection is unavailable");
                            return UiAction::Continue;
                        };
                        match header.target.width.parse(&value) {
                            Ok(value) if header.preview == Some(value) => {
                                let target = header.target;
                                match self
                                    .dispatch_checked(Command::WriteHeaderField { target, value })
                                {
                                    Ok(_) => {
                                        self.editor.refresh_analysis();
                                        if let Some(mut origin) = input.analysis_origin {
                                            if origin.refresh_field_rows(self.editor.executable()) {
                                                self.dialog = Some(Dialog::Analysis(*origin));
                                                self.hint(
                                                    "Header field staged as one edit; Esc returns to the editor",
                                                );
                                            } else {
                                                self.hint(
                                                    "Header field staged; the edited format is now raw until corrected",
                                                );
                                            }
                                        }
                                        return UiAction::Continue;
                                    }
                                    Err(error) => input.error = Some(error.to_string()),
                                }
                            }
                            Ok(value) => {
                                header.preview = Some(value);
                                input.error = None;
                            }
                            Err(error) => {
                                header.preview = None;
                                input.error = Some(error.to_string());
                            }
                        }
                        self.dialog = Some(Dialog::Input(input));
                        return UiAction::Continue;
                    }
                    if input.kind == PromptKind::Goto {
                        self.submit_goto(input);
                        return UiAction::Continue;
                    }
                    match self.apply_prompt(input.kind, &value) {
                        Ok(()) => {
                            self.prompt_histories[index].remember(value);
                            if input.kind != PromptKind::Insert {
                                self.clear_hex_entry();
                            }
                            if let Some(origin) = input.analysis_origin {
                                self.dialog = Some(Dialog::Analysis(*origin));
                            }
                            return UiAction::Continue;
                        }
                        Err(error) => input.error = Some(escaped_text(&error)),
                    }
                }
                (KeyCode::PageDown, KeyModifiers::NONE)
                    if input.kind != PromptKind::HeaderField =>
                {
                    input.history = self.prompt_histories[index].menu();
                }
                (KeyCode::Char(character), KeyModifiers::NONE | KeyModifiers::SHIFT)
                    if !unsafe_terminal_character(character) =>
                {
                    let mut utf8 = [0; 4];
                    input.error = input
                        .put(
                            character.encode_utf8(&mut utf8),
                            self.calculator.last_result(),
                        )
                        .err()
                        .map(str::to_owned);
                }
                _ if input.input.edits(key) => {
                    input.error = None;
                    if let Some(header) = &mut input.header_field {
                        header.preview = None;
                    }
                }
                _ => {}
            }
        }
        self.dialog = Some(Dialog::Input(input));
        UiAction::Continue
    }

    fn apply_prompt(&mut self, kind: PromptKind, value: &str) -> Result<(), String> {
        match kind {
            PromptKind::Insert => {
                let mut fields = value.split_whitespace();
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
            PromptKind::RawBase => {
                let base = analysis::parse_base(value)?;
                self.editor
                    .dispatch(Command::SetRawBase(VirtualAddress::new(base)))
                    .map_err(|error| error.to_string())?;
                self.notice(format!(
                    "Raw address base {base:016X}; decoder selection is independent"
                ));
                Ok(())
            }
            PromptKind::Goto | PromptKind::HeaderField => {
                unreachable!("these prompts apply their own values")
            }
        }
    }

    /// Place the page around the byte that Goto reached. A name starts Decode,
    /// as Enter in Names does, so no earlier instruction covers its row.
    fn show_goto_target(&mut self, effect: &Effect) {
        self.clear_hex_entry();
        let target = self.editor.cursor();
        if self.text_navigation() {
            self.place_text_goto(target);
        } else if self.editor.mode() == ViewMode::Hex {
            self.center_hex_position(target);
        } else if self.code_navigation() {
            let named = matches!(effect, Effect::PositionViewport(_));
            self.place_code_context(if named { 0 } else { self.visible_rows / 2 });
        }
        self.hint(format!("File offset {:016X}", target.get()));
    }
}

fn is_control_char(key: KeyEvent, expected: char) -> bool {
    key.modifiers.contains(KeyModifiers::CONTROL)
        && !key.modifiers.contains(KeyModifiers::ALT)
        && matches!(key.code, KeyCode::Char(character) if character.eq_ignore_ascii_case(&expected))
}
