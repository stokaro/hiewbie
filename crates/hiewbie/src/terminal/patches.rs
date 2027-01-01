use std::collections::BTreeSet;
use std::path::PathBuf;

use hiewbie_core::instructions::DecodeMode;
use hiewbie_core::patch::{PatchFile, PatchMatch, PatchPlan, PatchRange, PatchStage};
use hiewbie_core::{ByteSource, Command, Document, FileOffset, ViewMode};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::field::{History, TextField};
use super::modal_keys::{self, Bar, Binding};
use super::render::{
    HEADER, PANEL, dialog_surface, list_surface, popup, render_file_question, row,
};
use super::save;
use super::symbol_info::wrap;
use super::symbols::render_rows;
use super::{
    Dialog, EntryColumn, Help, HelpTopic, KeyCode, KeyEvent, KeyModifiers, Ui, UiAction,
    escaped_text, is_control_char,
};
use crate::settings::cursor::CaretMode;

const PREVIEW_BYTES: usize = 16;
/// Bytes of a range in its row.
const ROW_BYTES: usize = 5;
/// The surface of HIEW's lists of 72 columns.
const WIDTH: u16 = 76;

#[derive(Clone, Copy)]
enum PatchCommand {
    Help,
    Export,
    TakeBack,
    Import,
    Groups,
}

const PATH_BINDINGS: &[Binding<PatchCommand>] = &[Binding::help_key(PatchCommand::Help)];
const REVIEW_BINDINGS: &[Binding<PatchCommand>] = &[
    Binding::help_key(PatchCommand::Help),
    Binding::new(2, "Export", PatchCommand::Export)
        .documented("Export a versioned SHA-256 checked patch"),
    Binding::new(2, "Export", PatchCommand::Export).modified(KeyModifiers::SHIFT),
    Binding::new(3, "Undo", PatchCommand::TakeBack)
        .documented("Take back the marked changes, or the selected one. Space marks it"),
    Binding::new(4, "Import", PatchCommand::Import)
        .documented("Put the changes of a patch file into the edit"),
    Binding::new(5, "Groups", PatchCommand::Groups)
        .documented("Name groups of changes and switch them on and off"),
];

#[derive(Debug, Eq, PartialEq)]
pub(super) struct PatchExportRequest {
    pub(super) path: PathBuf,
    pub(super) replace_existing: bool,
}

/// The path of a patch file to write or to read.
struct ExportPrompt {
    import: bool,
    path: TextField,
    confirming: bool,
}

pub(super) struct PatchBrowser {
    plan: PatchPlan,
    selected: usize,
    /// The changes that F3 takes back together.
    marked: BTreeSet<usize>,
    first: usize,
    rows: usize,
    before: String,
    after: String,
    message: Option<String>,
    signature: Vec<String>,
    signature_first: usize,
    signature_rows: usize,
    /// The rows whose first bytes are read, and these bytes.
    previews: (std::ops::Range<usize>, Vec<(String, String)>),
    export: Option<ExportPrompt>,
    progress: Option<String>,
    pub(super) help: Option<Help>,
}

pub(super) struct PatchReturn {
    browser: Box<PatchBrowser>,
    mode: ViewMode,
    listing: Option<DecodeMode>,
    cursor: FileOffset,
    top: u64,
    column: u16,
    entry_column: EntryColumn,
    insert_mode: bool,
    nibble: Option<u8>,
    pointed_low_nibble: bool,
}

pub(super) const fn stage_name(stage: PatchStage) -> &'static str {
    match stage {
        PatchStage::SourceHash => "Hashing source",
        PatchStage::Preconditions => "Checking original ranges",
        PatchStage::Replacement => "Writing replacements",
        PatchStage::TargetHash => "Hashing result",
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_patches(&mut self) {
        if self.return_to_patches() {
            return;
        }
        self.show_patches(0);
    }

    fn show_patches(&mut self, selected: usize) {
        match PatchPlan::new(self.editor.document()) {
            Ok(plan) => {
                let signature = match plan.signature_assessment(self.editor.document_mut()) {
                    Ok(Some(assessment)) => assessment.lines(),
                    Ok(None) => Vec::new(),
                    Err(_) => vec!["Signature impact is unavailable for the source.".into()],
                };
                let mut browser = PatchBrowser {
                    selected: selected.min(plan.ranges().len().saturating_sub(1)),
                    plan,
                    marked: BTreeSet::new(),
                    first: 0,
                    rows: 1,
                    before: String::new(),
                    after: String::new(),
                    message: None,
                    signature,
                    signature_first: 0,
                    signature_rows: 1,
                    previews: Default::default(),
                    export: None,
                    progress: None,
                    help: None,
                };
                browser.refresh_preview(self.editor.document_mut());
                self.dialog = Some(Dialog::Patches(Box::new(browser)));
            }
            Err(error) => self.notice(error.to_string()),
        }
    }

    pub(super) fn open_patch_prompt(&mut self, import: bool) {
        if !matches!(self.dialog, Some(Dialog::Patches(_))) {
            self.open_patches();
        }
        if let Some(Dialog::Patches(browser)) = &mut self.dialog {
            if let Err(error) = browser.plan.validate(self.editor.document()) {
                browser.message = Some(escaped_text(&error.to_string()));
                return;
            }
            browser.message = None;
            browser.export = Some(ExportPrompt {
                import,
                path: TextField::path(),
                confirming: false,
            });
        }
    }

    pub(super) fn patch_plan(&self) -> Option<PatchPlan> {
        match self.dialog.as_ref()? {
            Dialog::Patches(browser) => Some(browser.plan.clone()),
            _ => None,
        }
    }

    pub(super) fn confirm_patch_output(&mut self) {
        if let Some(Dialog::Patches(browser)) = &mut self.dialog
            && let Some(prompt) = &mut browser.export
        {
            prompt.confirming = true;
        }
    }

    pub(super) fn patch_export_progress(&mut self, text: impl AsRef<str>) {
        if let Some(Dialog::Patches(browser)) = &mut self.dialog {
            browser.progress = Some(escaped_text(text.as_ref()));
            browser.message = None;
        }
    }

    pub(super) fn report_patch_export(&mut self, text: impl AsRef<str>) {
        self.patch_export_in_progress = false;
        if let Some(Dialog::Patches(browser)) = &mut self.dialog {
            browser.progress = None;
            browser.export = None;
            browser.message = Some(escaped_text(text.as_ref()));
        }
        self.notice(text);
    }

    pub(super) fn complete_patch_export(&mut self) {
        if let Some(Dialog::Patches(browser)) = &self.dialog
            && let Some(prompt) = &browser.export
        {
            prompt.path.remember(&mut self.patch_export_history);
        }
        self.report_patch_export("Patch exported; source unchanged");
    }

    /// Put the changes of a checked patch into the edit and show them in the list.
    pub(super) fn complete_patch_import(
        &mut self,
        checked: Result<(PatchFile, PatchMatch), hiewbie::file::SaveError>,
    ) {
        let applied = checked
            .map_err(|error| super::staging::failure(error, "Canceled. The file did not change."))
            .and_then(|(patch, matched)| {
                self.stage_edit(|editor| editor.apply_patch(&patch))?;
                Ok((patch.ranges(), matched))
            });
        let Some(Dialog::Patches(mut browser)) = self.dialog.take() else {
            return;
        };
        match applied {
            Ok((ranges, matched)) => {
                if let Some(prompt) = &browser.export {
                    prompt.path.remember(&mut self.patch_export_history);
                }
                self.show_patches(0);
                let (changes, them) = match ranges {
                    0 => ("The patch has no changes.".to_owned(), "it"),
                    1 => ("1 change is in the edit.".to_owned(), "it"),
                    count => (format!("{count} changes are in the edit."), "them"),
                };
                let text = match matched {
                    PatchMatch::RangesOnly => {
                        format!("{changes} Other bytes differ from the original.")
                    }
                    PatchMatch::Exact if ranges == 0 => changes,
                    PatchMatch::Exact => format!("{changes} F9 saves {them}."),
                };
                if let Some(Dialog::Patches(browser)) = &mut self.dialog {
                    browser.message = Some(text);
                }
            }
            Err(error) => {
                browser.message = Some(escaped_text(&error));
                self.dialog = Some(Dialog::Patches(browser));
            }
        }
    }

    pub(super) fn patch_export_failed(&mut self, error: hiewbie::file::SaveError) {
        if matches!(error, hiewbie::file::SaveError::Canceled) {
            self.report_patch_export("Patch export canceled; source unchanged");
            return;
        }
        self.patch_export_in_progress = false;
        if let Some(Dialog::Patches(browser)) = &mut self.dialog
            && let Some(prompt) = &mut browser.export
        {
            prompt.confirming = false;
            browser.progress = None;
            browser.message = Some(escaped_text(&error.to_string()));
        }
    }

    pub(super) fn return_to_patches(&mut self) -> bool {
        let Some(origin) = self.patch_return.take() else {
            return false;
        };
        if origin
            .browser
            .plan
            .validate(self.editor.document())
            .is_err()
        {
            self.notice("Patch review is stale. Ctrl+U reviews the current changes.");
            return true;
        }
        let restored = (|| {
            self.editor.dispatch(Command::SetMode(origin.mode))?;
            // Restore placement before Goto: an EOF insertion position would
            // otherwise be clamped to the last byte in overwrite mode.
            if self.editor.is_inserting() != origin.insert_mode {
                self.editor.dispatch(Command::ToggleInsert)?;
            }
            self.editor.dispatch(Command::Goto(origin.cursor))?;
            self.editor.keep_listing_mode(origin.listing);
            Ok::<(), hiewbie_core::Error>(())
        })();
        if restored.is_err() || self.editor.cursor() != origin.cursor {
            self.clear_hex_entry();
            self.notice("Patch context could not be restored; pending Hex digit canceled");
            self.dialog = Some(Dialog::Patches(origin.browser));
            return true;
        }
        self.top = origin.top;
        if origin.mode == ViewMode::Text {
            self.text.restore_horizontal(origin.column);
        }
        self.entry_column = origin.entry_column;
        self.pending_nibble = origin.nibble;
        self.pointed_low_nibble = origin.pointed_low_nibble;
        self.dialog = Some(Dialog::Patches(origin.browser));
        true
    }

    pub(super) fn patches_key(
        &mut self,
        mut browser: Box<PatchBrowser>,
        key: KeyEvent,
    ) -> UiAction {
        let Some(key) = Help::route_key(&mut browser.help, key) else {
            self.dialog = Some(Dialog::Patches(browser));
            return UiAction::Continue;
        };
        let undo = is_control_char(key, 'z');
        if (undo || is_control_char(key, 'y')) && browser.export.is_none() {
            let selected = browser.selected;
            let action = self.dispatch(if undo { Command::Undo } else { Command::Redo });
            self.show_patches(selected);
            return action;
        }
        if let Some(prompt) = &mut browser.export
            && !prompt.confirming
            && prompt.path.history_key(key, &self.patch_export_history)
        {
            self.dialog = Some(Dialog::Patches(browser));
            return UiAction::Continue;
        }
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            if let Some(prompt) = &mut browser.export {
                if prompt.confirming {
                    prompt.confirming = false;
                } else {
                    browser.export = None;
                }
                browser.message = None;
                self.dialog = Some(Dialog::Patches(browser));
            }
            return UiAction::Continue;
        }
        if let Some(Ok(command)) = modal_keys::action(browser.bindings(), key) {
            return match command {
                PatchCommand::Help => {
                    let topic = match browser.export.as_ref() {
                        None => HelpTopic::Patches,
                        Some(prompt) if prompt.confirming => HelpTopic::PatchReplace,
                        Some(_) => HelpTopic::StringInput,
                    };
                    browser.help = Some(Help::new(topic).with_bindings(browser.bindings()));
                    self.dialog = Some(Dialog::Patches(browser));
                    UiAction::Continue
                }
                PatchCommand::Export => {
                    self.dialog = Some(Dialog::Patches(browser));
                    self.dispatch(Command::ExportPatch)
                }
                PatchCommand::Import => {
                    self.dialog = Some(Dialog::Patches(browser));
                    self.dispatch(Command::ImportPatch)
                }
                PatchCommand::Groups => UiAction::OpenPatchGroups,
                PatchCommand::TakeBack => {
                    self.take_back_changes(browser);
                    UiAction::Continue
                }
            };
        }
        if browser.export.is_some() {
            let action = match browser.export_key(key, self.editor.document()) {
                Ok(Some(request))
                    if browser.export.as_ref().is_some_and(|prompt| prompt.import) =>
                {
                    UiAction::ImportPatch(request.path)
                }
                Ok(Some(request)) => UiAction::ExportPatch(request),
                Ok(None) => UiAction::Continue,
                Err(message) => {
                    browser.message = Some(escaped_text(&message));
                    UiAction::Continue
                }
            };
            self.dialog = Some(Dialog::Patches(browser));
            return action;
        }
        if key.modifiers == KeyModifiers::SHIFT && !browser.signature.is_empty() {
            // Drawing keeps the last page full.
            match key.code {
                KeyCode::Home => browser.signature_first = 0,
                KeyCode::End => browser.signature_first = browser.signature.len(),
                KeyCode::PageUp => {
                    browser.signature_first = browser
                        .signature_first
                        .saturating_sub(browser.signature_rows);
                }
                KeyCode::PageDown => {
                    browser.signature_first = browser
                        .signature_first
                        .saturating_add(browser.signature_rows);
                }
                _ => {}
            }
            if matches!(
                key.code,
                KeyCode::Home | KeyCode::End | KeyCode::PageUp | KeyCode::PageDown
            ) {
                self.dialog = Some(Dialog::Patches(browser));
                return UiAction::Continue;
            }
        }
        if matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) {
            let previous = browser.selected;
            let last = browser.plan.ranges().len().saturating_sub(1);
            match key.code {
                KeyCode::Up => browser.selected = browser.selected.saturating_sub(1),
                KeyCode::Down => browser.selected = (browser.selected + 1).min(last),
                KeyCode::Home => browser.selected = 0,
                KeyCode::End => browser.selected = last,
                KeyCode::PageUp => {
                    browser.selected = browser.selected.saturating_sub(browser.rows);
                }
                KeyCode::PageDown => {
                    browser.selected = browser.selected.saturating_add(browser.rows).min(last);
                }
                KeyCode::Char(' ') if !browser.plan.ranges().is_empty() => {
                    if !browser.marked.remove(&browser.selected) {
                        browser.marked.insert(browser.selected);
                    }
                    browser.selected = (browser.selected + 1).min(last);
                }
                KeyCode::Char('e' | 'E') => {
                    self.dialog = Some(Dialog::Patches(browser));
                    return self.dispatch(Command::ExportPatch);
                }
                KeyCode::Enter | KeyCode::Char('g' | 'G') => {
                    match browser.goto_target(self.editor.document_mut()) {
                        Ok(Some(offset)) => {
                            let mode = self.editor.mode();
                            let listing = self.editor.listing_mode();
                            let cursor = self.editor.cursor();
                            let top = self.top;
                            let column = self.text.horizontal().unwrap_or(0) as u16;
                            match self.editor.dispatch(Command::GotoFileTarget(offset)) {
                                Ok(_) => {
                                    self.patch_return = Some(PatchReturn {
                                        browser,
                                        mode,
                                        listing,
                                        cursor,
                                        top,
                                        column,
                                        entry_column: self.entry_column,
                                        insert_mode: self.editor.is_inserting(),
                                        nibble: self.pending_nibble.take(),
                                        pointed_low_nibble: self.pointed_low_nibble,
                                    });
                                    self.pointed_low_nibble = false;
                                    self.top = offset.get();
                                    self.notice("Patch range | Ctrl+U returns to the review");
                                    return UiAction::Continue;
                                }
                                Err(error) => {
                                    browser.message = Some(escaped_text(&error.to_string()));
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(error) => browser.message = Some(escaped_text(&error.to_string())),
                    }
                }
                _ => {}
            }
            if previous != browser.selected {
                browser.refresh_preview(self.editor.document_mut());
            }
        }
        self.dialog = Some(Dialog::Patches(browser));
        UiAction::Continue
    }
}

impl<S: ByteSource> Ui<S> {
    /// F3 in the list. The other changes stay in the edit.
    fn take_back_changes(&mut self, mut browser: Box<PatchBrowser>) {
        if browser.plan.ranges().is_empty() {
            self.dialog = Some(Dialog::Patches(browser));
            return;
        }
        let mut chosen = std::mem::take(&mut browser.marked);
        if chosen.is_empty() {
            chosen.insert(browser.selected);
        }
        let length = self.editor.document().len();
        match self.editor.take_back_changes(&browser.plan, &chosen) {
            Ok(_) => {
                self.clear_hex_entry();
                if self.editor.document().len() != length {
                    self.reset_structural_view();
                }
                self.show_patches(browser.selected);
                if let Some(Dialog::Patches(browser)) = &mut self.dialog {
                    browser.message = Some(match chosen.len() {
                        1 => "Took back 1 change. Ctrl+Z brings it again.".into(),
                        count => format!("Took back {count} changes. Ctrl+Z brings them again."),
                    });
                }
            }
            Err(error) => {
                browser.message = Some(escaped_text(&error.to_string()));
                browser.marked = chosen;
                self.dialog = Some(Dialog::Patches(browser));
            }
        }
    }
}

impl PatchBrowser {
    fn bindings(&self) -> &'static [Binding<PatchCommand>] {
        if self.help.is_some() || self.progress.is_some() {
            &[]
        } else if let Some(prompt) = &self.export {
            if prompt.path.browsing_history() {
                &[]
            } else {
                PATH_BINDINGS
            }
        } else {
            REVIEW_BINDINGS
        }
    }

    pub(super) fn render_functions(&self, frame: &mut Frame<'_>, area: Rect, exporting: bool) {
        let bindings = if exporting { &[] } else { self.bindings() };
        modal_keys::render(frame, area, bindings, Bar::Wide);
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.export
            .as_ref()
            .map_or(CaretMode::Overwrite, |prompt| prompt.path.caret_mode())
    }

    pub(super) fn has_caret(&self) -> bool {
        self.help.is_none()
            && self.progress.is_none()
            && self
                .export
                .as_ref()
                .is_some_and(|prompt| !prompt.confirming && !prompt.path.browsing_history())
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.export
            .as_ref()
            .filter(|_| self.has_caret())
            .map(|prompt| prompt.path.limit())
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.has_caret()
            && let Some(prompt) = &mut self.export
        {
            self.message = prompt.path.paste(data).err().map(str::to_owned);
        }
    }

    fn selected_range(&self) -> Option<PatchRange> {
        self.plan.ranges().get(self.selected).copied()
    }

    /// What F3 does to the other bytes of the file.
    fn shift(&self) -> Option<String> {
        let range = self.selected_range()?;
        let delta = i128::from(range.original.len) - i128::from(range.current.len);
        (delta != 0).then(|| {
            let bytes = if delta.abs() == 1 { "byte" } else { "bytes" };
            format!("F3 moves everything behind this change by {delta:+} {bytes}")
        })
    }

    fn refresh_preview<S: ByteSource>(&mut self, document: &mut Document<S>) {
        self.before.clear();
        self.after.clear();
        self.message = None;
        let result = (|| {
            self.plan.validate(document)?;
            let Some(range) = self.selected_range() else {
                return Ok(());
            };
            let mut bytes = [0; PREVIEW_BYTES];
            let count = range.original.len.min(PREVIEW_BYTES as u64) as usize;
            document.read_source_at(range.original.offset, &mut bytes[..count])?;
            self.before = hex_preview(&bytes[..count], range.original.len);
            let count = range.current.len.min(PREVIEW_BYTES as u64) as usize;
            document.read_at(range.current.offset, &mut bytes[..count])?;
            self.after = hex_preview(&bytes[..count], range.current.len);
            Ok::<(), hiewbie_core::Error>(())
        })();
        if let Err(error) = result {
            self.before.clear();
            self.after.clear();
            self.message = Some(escaped_text(&error.to_string()));
        }
    }

    fn goto_target<S: ByteSource>(
        &self,
        document: &mut Document<S>,
    ) -> Result<Option<FileOffset>, hiewbie_core::Error> {
        self.plan.validate(document)?;
        let Some(range) = self.selected_range() else {
            return Ok(None);
        };
        // A deleted EOF range has no surviving byte at its original boundary.
        // Visit the preceding byte, or the sole empty-document position zero.
        let target = FileOffset::new(
            range
                .current
                .offset
                .get()
                .min(document.len().saturating_sub(1)),
        );
        if !document.is_empty() {
            document.read_at(target, &mut [0])?;
        } else if self.plan.source_len() != 0 {
            document.read_source_at(FileOffset::new(0), &mut [0])?;
        }
        Ok(Some(target))
    }

    fn export_key<S: ByteSource>(
        &mut self,
        key: KeyEvent,
        document: &Document<S>,
    ) -> Result<Option<PatchExportRequest>, String> {
        let Some(prompt) = &mut self.export else {
            return Ok(None);
        };
        let submit = if prompt.confirming {
            let answer = save::answer(key);
            if answer == Some(false) {
                prompt.confirming = false;
            }
            answer == Some(true)
        } else {
            if prompt.path.edit(key).map_err(str::to_owned)? {
                self.message = None;
            }
            key.code == KeyCode::Enter && key.modifiers.is_empty()
        };
        if !submit {
            return Ok(None);
        }
        self.plan
            .validate(document)
            .map_err(|error| error.to_string())?;
        if prompt.path.is_empty() {
            return Err(if prompt.import {
                "Enter the path of a patch file".into()
            } else {
                "Enter an output file path".into()
            });
        }
        Ok(Some(PatchExportRequest {
            path: PathBuf::from(prompt.path.text()),
            replace_existing: prompt.confirming,
        }))
    }

    /// Read the first bytes of the ranges on the screen, before and after.
    fn read_rows<S: ByteSource>(&mut self, document: &mut Document<S>) {
        let shown = self.first..self.first.saturating_add(self.rows.max(1));
        if self.previews.0 == shown {
            return;
        }
        let ranges = self
            .plan
            .ranges()
            .iter()
            .skip(shown.start)
            .take(shown.len());
        let previews = ranges
            .map(|range| {
                let mut bytes = [0; ROW_BYTES];
                let count = range.original.len.min(ROW_BYTES as u64) as usize;
                let before = document.read_source_at(range.original.offset, &mut bytes[..count]);
                let before = before.map(|_| cell_preview(&bytes[..count], range.original.len));
                let count = range.current.len.min(ROW_BYTES as u64) as usize;
                let after = document.read_at(range.current.offset, &mut bytes[..count]);
                let after = after.map(|_| cell_preview(&bytes[..count], range.current.len));
                (before.unwrap_or_default(), after.unwrap_or_default())
            })
            .collect();
        self.previews = (shown, previews);
    }

    /// The lines under the rows: what the selected row cannot hold, and the checks of the
    /// signature.
    fn notes(&mut self, rows: usize, width: usize) -> Vec<String> {
        let mut notes = Vec::new();
        let count = self.signature.len();
        // Whole outcomes in the lines that the list can spare.
        let room = rows.saturating_sub(6).min(8);
        let fitting = |outcomes: &mut dyn Iterator<Item = &String>| {
            let mut lines = 0;
            let fits = |outcome: &&String| {
                lines += wrap(outcome, width).len();
                lines <= room
            };
            outcomes.take_while(fits).count()
        };
        let last_page = count - fitting(&mut self.signature.iter().rev());
        self.signature_first = self.signature_first.min(last_page);
        self.signature_rows = fitting(&mut self.signature.iter().skip(self.signature_first));
        if count > 1 && self.signature_rows > 0 {
            notes.push(format!(
                "Signature outcomes {}-{}/{count} | Shift+PgUp/PgDn",
                self.signature_first + 1,
                self.signature_first + self.signature_rows,
            ));
        }
        let signature = self.signature.iter().skip(self.signature_first);
        for outcome in signature.take(self.signature_rows) {
            notes.extend(wrap(outcome, width));
        }
        let long = self
            .selected_range()
            .is_some_and(|range| range.original.len.max(range.current.len) > ROW_BYTES as u64);
        if long {
            notes.push(format!("Before: {}", self.before));
            notes.push(format!("After:  {}", self.after));
        }
        notes.extend(self.shift());
        notes.extend(self.message.clone());
        notes
    }

    pub(super) fn render<S: ByteSource>(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        history: &History<String>,
        document: &mut Document<S>,
    ) {
        let count = self.plan.ranges().len();
        let state = format!(
            " {count} {}, {} -> {} bytes, 'Space' = mark ",
            if count == 1 { "range" } else { "ranges" },
            self.plan.source_len(),
            self.plan.target_len(),
        );
        let below_title = Rect::new(
            area.x,
            area.y.saturating_add(1),
            area.width,
            area.height.saturating_sub(1),
        );
        let body = list_surface(
            frame,
            area,
            popup(below_title, WIDTH, area.height.saturating_sub(4)),
            Line::from("═ Was at   Now at       Length  Before          After "),
            Line::from(state).centered(),
        );
        if body.height == 0 || body.width == 0 {
            return;
        }
        let notes = self.notes(usize::from(body.height), usize::from(body.width));
        let below = notes.len().min(usize::from(body.height) - 1);
        self.rows = (usize::from(body.height) - below).max(1);
        self.first = self.first.min(self.selected);
        self.first = self.first.max(self.selected.saturating_sub(self.rows - 1));
        self.read_rows(document);
        let list = Rect {
            height: self.rows as u16,
            ..body
        };
        if count == 0 {
            render_rows(frame, list, 0, usize::MAX, 1, |_| {
                "No pending changes".into()
            });
        }
        let (shown, previews) = &self.previews;
        render_rows(frame, list, self.first, self.selected, count, |index| {
            let range = self.plan.ranges()[index];
            let length = if range.original.len == range.current.len {
                format!("{:X}", range.original.len)
            } else {
                format!("{:X}>{:X}", range.original.len, range.current.len)
            };
            let preview = index
                .checked_sub(shown.start)
                .and_then(|index| previews.get(index));
            let (before, after) = preview.map_or(("", ""), |(before, after)| (before, after));
            format!(
                "{}{:08X} {:08X} {length:>10}  {before:<15} {after}",
                if self.marked.contains(&index) {
                    '*'
                } else {
                    ' '
                },
                range.original.offset.get(),
                range.current.offset.get(),
            )
        });
        for (line, note) in notes.iter().take(below).enumerate() {
            let line = row(body, (self.rows + line) as u16);
            frame.render_widget(Paragraph::new(note.as_str()).style(HEADER), line);
        }
        if let Some(progress) = &self.progress {
            render_message(frame, area, " Export patch ", progress);
        } else if let Some(prompt) = &self.export {
            let title = if prompt.import {
                " Import patch "
            } else {
                " Export patch "
            };
            let field = dialog_surface(frame, area, 78, 8, title, PANEL);
            if field.height > 0 {
                frame.render_widget(Paragraph::new("File:").style(PANEL), row(field, 0));
                if field.width > 6 {
                    prompt.path.render(
                        frame,
                        Rect::new(field.x + 6, field.y, field.width - 6, 1),
                        !prompt.confirming,
                        false,
                    );
                }
            }
            if let Some(message) = self.message.as_deref().filter(|_| field.height > 1) {
                frame.render_widget(Paragraph::new(message).style(PANEL), row(field, 1));
            }
            if field.height > 2 {
                frame.render_widget(
                    Paragraph::new(if prompt.import {
                        "The original bytes are compared first; F9 saves the changes"
                    } else {
                        "SHA-256 source precondition; the source is not saved"
                    })
                    .style(PANEL),
                    row(field, 2),
                );
            }
            prompt.path.render_history(frame, area, history);
            if prompt.confirming {
                let path = prompt.path.text();
                render_file_question(frame, area, "Replace the existing file", &path, None);
            }
        }
    }
}

/// The first bytes in a column of the list, with an arrow when there are more.
fn cell_preview(bytes: &[u8], full_length: u64) -> String {
    let digits: Vec<_> = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    let more = if full_length > bytes.len() as u64 {
        "→"
    } else {
        ""
    };
    if full_length == 0 {
        "none".into()
    } else {
        digits.join(" ") + more
    }
}

fn hex_preview(bytes: &[u8], full_length: u64) -> String {
    if full_length == 0 {
        return "(empty)".into();
    }
    let mut result = bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ");
    if full_length > bytes.len() as u64 {
        result.push_str(" ...");
    }
    result
}

fn render_message(frame: &mut Frame<'_>, area: Rect, title: &'static str, message: &str) {
    let body = dialog_surface(frame, area, 78, 6, title, PANEL);
    if body.height > 0 {
        frame.render_widget(Paragraph::new(message).style(PANEL), row(body, 0));
    }
}
