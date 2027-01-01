use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use hiewbie::file::{
    FileSource, Publication, PublicationPhase, SaveCommit, SaveError, SaveJob, SaveStart,
    UnverifiedMetadata,
};
use hiewbie_core::{ByteSource, Command, Document, DocumentRevision, SpillReview, ViewMode};
use ratatui::crossterm::event::{Event, KeyEventKind};

use super::field::COMMAND_ARGUMENT_LIMIT;
use super::input::InputEvent;
use super::modal_keys::{self, Binding, HELP_KEYS};
use super::{
    FileAccess, Help, HelpTopic, KeyCode, KeyEvent, KeyModifiers, Ui, UiAction, is_control_char,
};

mod salvage;
use salvage::DamageDialog;

#[derive(Debug, Eq, PartialEq)]
pub(super) enum SaveDestination {
    Original,
    Acknowledged(UnverifiedMetadata),
    Copy(PathBuf),
    Reviewed(Box<(Self, SpillReview)>),
}

impl SaveDestination {
    fn target(&self) -> (&Self, Option<&SpillReview>) {
        match self {
            Self::Reviewed(approved) => (&approved.0, Some(&approved.1)),
            _ => (self, None),
        }
    }

    fn is_copy(&self) -> bool {
        matches!(self.target().0, Self::Copy(_))
    }

    pub(super) fn prepare(
        &self,
        document: &Document<FileSource>,
        allow_dense: bool,
    ) -> Result<SaveStart, SaveError> {
        let (target, review) = self.target();
        match target {
            Self::Original | Self::Acknowledged(_) => SaveJob::begin_reviewed(
                document,
                allow_dense,
                |risk| *target == Self::Acknowledged(risk),
                review.cloned(),
            ),
            Self::Copy(path) => {
                SaveJob::begin_reviewed_copy(document, path, allow_dense, review.cloned())
                    .map(SaveStart::Staging)
            }
            Self::Reviewed(_) => Err(SaveError::Unsupported("Review the pending edits again.")),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum FileWrite {
    Replace,
    Device { retry: bool },
    Copy,
    Block,
    Patch,
    Screen,
    Strings,
}

pub(super) enum CompletedWrite {
    Save(Box<SaveCommit>),
    Block(u64),
    Patch,
    Screen,
    Strings(u64),
}

pub(super) struct CopyPrompt {
    pub(super) path: super::field::TextField,
    pub(super) error: Option<String>,
    pub(super) help: Option<Help>,
}

impl Default for CopyPrompt {
    fn default() -> Self {
        Self {
            path: super::field::TextField::path(),
            error: None,
            help: None,
        }
    }
}

impl CopyPrompt {
    pub(super) fn has_caret(&self) -> bool {
        self.help.is_none() && !self.path.browsing_history()
    }
}

pub(super) enum SaveDisplay {
    /// An earlier edit that never reached the file.
    Unfinished(Box<super::unfinished::Review>),
    CopyPath(Box<CopyPrompt>),
    Damage(Box<DamageDialog>),
    DeviceChoice {
        target: String,
        revision: DocumentRevision,
        advisory: bool,
    },
    DeviceRecovery {
        summary: String,
        report: Box<hiewbie_core::device::DeviceRecovery>,
        range: usize,
    },
    MetadataChoice {
        risk: UnverifiedMetadata,
        revision: DocumentRevision,
    },
    DenseChoice {
        bytes: u64,
        revision: DocumentRevision,
        destination: SaveDestination,
    },
    Checkpoint {
        copied: u64,
        total: u64,
    },
    Staging {
        copied: u64,
        total: u64,
    },
    SyncingCheckpoint,
    Finishing(FileWrite),
}

/// The answer to a `(Y)es or (N)o ?` question. Esc and Ctrl+C mean No; other
/// keys keep the question.
pub(super) fn answer(key: KeyEvent) -> Option<bool> {
    if key.kind != KeyEventKind::Press {
        return None;
    }
    let plain = matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT);
    match key.code {
        KeyCode::Char('y' | 'Y') if plain => Some(true),
        KeyCode::Char('n' | 'N') if plain => Some(false),
        KeyCode::Esc => Some(false),
        _ if is_control_char(key, 'c') => Some(false),
        _ => None,
    }
}

pub(super) fn confirms_with_y(key: KeyEvent) -> bool {
    answer(key) == Some(true)
}

/// The answer to an ordinary question, where Enter means Yes. A question about
/// lost data takes only `answer`.
pub(super) fn agrees(key: KeyEvent) -> Option<bool> {
    let enter = key.code == KeyCode::Enter && key.modifiers.is_empty();
    if enter { Some(true) } else { answer(key) }
}

/// The keys of the report about an unfinished device write.
const DEVICE_RECOVERY_KEYS: &[Binding<()>] =
    &[Binding::new(9, "Retry", ()), Binding::new(10, "Quit", ())];

impl SaveDisplay {
    pub(super) fn damage(destination: SaveDestination, review: SpillReview) -> Self {
        Self::Damage(Box::new(DamageDialog::new(destination, review)))
    }

    pub(super) fn functions(&self) -> &'static [Binding<()>] {
        match self {
            Self::CopyPath(prompt) if prompt.has_caret() => HELP_KEYS,
            Self::Unfinished(review) if review.help.is_none() => HELP_KEYS,
            Self::DeviceRecovery { .. } => DEVICE_RECOVERY_KEYS,
            _ => &[],
        }
    }
}

impl<S: ByteSource> Ui<S> {
    /// Visibility belongs to a single frame. A tiny terminal, another
    /// overlay or an early return can hide a previously complete question.
    pub(super) fn hide_recovery_review(&mut self) {
        match &mut self.save_display {
            Some(SaveDisplay::Unfinished(review)) => review.shown = false,
            Some(SaveDisplay::Damage(prompt)) => prompt.shown = false,
            _ => {}
        }
    }

    /// Old input may have been intended for the file behind a new prompt.
    /// Never let that input discard a draft or approve a partial save.
    pub(super) fn prepare_recovery_review(
        &mut self,
        deferred: &mut DeferredInputs,
        scanned: &mut VecDeque<Event>,
    ) -> bool {
        let needs_draw = match &self.save_display {
            // Help covers the question and takes its own keys.
            Some(SaveDisplay::Unfinished(review)) => !review.shown && review.help.is_none(),
            Some(SaveDisplay::Damage(prompt)) => !prompt.shown,
            _ => false,
        };
        if needs_draw {
            self.cancel_macro();
            self.hem.clear_console_input();
            deferred.discard_presses(scanned);
        }
        needs_draw
    }

    pub(super) fn save_key(&mut self, key: KeyEvent) -> UiAction {
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        if let Some(SaveDisplay::Unfinished(review)) = &mut self.save_display {
            return review
                .key(key)
                .map_or(UiAction::Continue, UiAction::SettleReview);
        }
        if let Some(SaveDisplay::Damage(prompt)) = self.save_display.as_mut() {
            if cancel || matches!(key.code, KeyCode::Char('n' | 'N')) {
                self.save_display = None;
                self.pending_copy_prompt = None;
                self.notice("Save canceled. Pending edits retained.");
            } else if prompt.confirms(key) {
                let Some(SaveDisplay::Damage(prompt)) = self.save_display.take() else {
                    return UiAction::Continue;
                };
                return UiAction::SaveIntact(prompt.approved());
            }
            return UiAction::Continue;
        }
        if let Some(SaveDisplay::CopyPath(prompt)) = self.save_display.as_mut() {
            let Some(key) = Help::route_key(&mut prompt.help, key) else {
                return UiAction::Continue;
            };
            if prompt.path.history_key(key, &self.save_copy_history) {
                return UiAction::Continue;
            }
            if cancel {
                self.save_display = None;
                return UiAction::Continue;
            }
            if modal_keys::action(HELP_KEYS, key).is_some() {
                prompt.help = Some(Help::new(HelpTopic::StringInput));
                return UiAction::Continue;
            }
            if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE)
                && !prompt.path.is_empty()
            {
                let path = PathBuf::from(prompt.path.text());
                if let Some(SaveDisplay::CopyPath(prompt)) = self.save_display.take() {
                    self.pending_copy_prompt = Some(prompt);
                }
                return UiAction::SaveCopy(path);
            }
            match prompt.path.edit(key) {
                Ok(true) => prompt.error = None,
                Ok(false) => {}
                Err(error) => prompt.error = Some(error.into()),
            }
            return UiAction::Continue;
        }
        match self.save_display.as_ref() {
            Some(SaveDisplay::MetadataChoice { .. }) if answer(key) == Some(false) => {
                self.save_display = None;
                self.notice("Save canceled. Pending edits retained.");
                UiAction::Continue
            }
            Some(SaveDisplay::MetadataChoice { revision, risk }) => {
                let copy = key.kind == KeyEventKind::Press
                    && matches!(key.code, KeyCode::Char('s' | 'S'))
                    && key.modifiers == KeyModifiers::ALT;
                if !copy && !confirms_with_y(key) {
                    return UiAction::Continue;
                }
                let current = revision.matches(self.editor.document());
                let risk = *risk;
                self.save_display = None;
                if !current {
                    self.notice("The document changed. Review the save again.");
                    return UiAction::Continue;
                }
                if copy {
                    return self.dispatch(Command::SaveCopy);
                }
                match self.dispatch(Command::Save) {
                    UiAction::Save => UiAction::ApproveMetadata(risk),
                    action => action,
                }
            }
            Some(SaveDisplay::DeviceChoice { .. }) if answer(key) == Some(false) => {
                self.save_display = None;
                self.notice("Device write canceled. Pending edits retained.");
                UiAction::Continue
            }
            Some(SaveDisplay::DeviceChoice { revision, .. }) if confirms_with_y(key) => {
                let current = revision.matches(self.editor.document());
                self.save_display = None;
                if current {
                    UiAction::SaveDevice { retry: false }
                } else {
                    self.notice("The device edit changed. Review it and press F9 again.");
                    UiAction::Continue
                }
            }
            Some(SaveDisplay::DeviceRecovery { .. }) => {
                if modal_keys::action(DEVICE_RECOVERY_KEYS, key).is_some() {
                    return if key.code == KeyCode::F(10) {
                        UiAction::ExitKeepTimestamp
                    } else {
                        UiAction::SaveDevice { retry: true }
                    };
                }
                if is_control_char(key, 's') {
                    return UiAction::SaveDevice { retry: true };
                }
                if key.modifiers.is_empty() {
                    match key.code {
                        KeyCode::Left | KeyCode::Right => {
                            if let Some(SaveDisplay::DeviceRecovery { report, range, .. }) =
                                self.save_display.as_mut()
                            {
                                *range = if key.code == KeyCode::Left {
                                    range.saturating_sub(1)
                                } else {
                                    (*range + 1).min(
                                        (report.acknowledged.len()
                                            + report.observed_intended.len())
                                        .saturating_sub(1),
                                    )
                                };
                            }
                        }
                        _ => {}
                    }
                }
                UiAction::Continue
            }
            Some(SaveDisplay::Checkpoint { .. } | SaveDisplay::Staging { .. }) if cancel => {
                UiAction::CancelSave
            }

            Some(SaveDisplay::DenseChoice { .. }) if answer(key) == Some(false) => {
                self.save_display = None;
                self.pending_copy_prompt = None;
                self.notice("Save canceled. Pending edits retained.");
                UiAction::Continue
            }
            Some(SaveDisplay::DenseChoice { .. }) if agrees(key) == Some(true) => {
                let Some(SaveDisplay::DenseChoice {
                    revision,
                    destination,
                    ..
                }) = self.save_display.take()
                else {
                    return UiAction::Continue;
                };
                if !revision.matches(self.editor.document()) {
                    self.report_copy_error("The document changed. Review the save again.");
                    return UiAction::Continue;
                }
                if !destination.is_copy() {
                    match self.dispatch(hiewbie_core::Command::Save) {
                        UiAction::Save => UiAction::SaveDense(destination),
                        action => action,
                    }
                } else {
                    UiAction::SaveDense(destination)
                }
            }
            _ => UiAction::Continue,
        }
    }

    pub(super) fn report_copy_error(&mut self, error: &str) {
        if let Some(mut prompt) = self.pending_copy_prompt.take() {
            prompt.error = Some(super::escaped_text(error));
            self.save_display = Some(SaveDisplay::CopyPath(prompt));
        } else {
            self.notice(error);
        }
    }
}

impl Ui<FileSource> {
    pub(super) fn complete_save_preparation(
        &mut self,
        destination: SaveDestination,
        started: Result<SaveStart, SaveError>,
    ) -> Option<SaveJob> {
        match started {
            Ok(SaveStart::Unchanged(source)) => {
                self.finish_save(Ok(SaveCommit::Replacement(source)));
            }
            Ok(SaveStart::Staging(job)) => {
                self.show_save_progress(&job);
                return Some(job);
            }
            Err(SaveError::SpillDamage(review)) => {
                self.save_display = Some(SaveDisplay::damage(destination, review));
            }
            Err(SaveError::MetadataApprovalRequired(risk)) => {
                match self.editor.document().revision() {
                    Ok(revision) => {
                        self.save_display = Some(SaveDisplay::MetadataChoice { risk, revision });
                    }
                    Err(error) => self.save_failed(error.into()),
                }
            }
            Err(SaveError::SparseUnavailable { dense_bytes }) => {
                match self.editor.document().revision() {
                    Ok(revision) => {
                        self.save_display = Some(SaveDisplay::DenseChoice {
                            bytes: dense_bytes,
                            revision,
                            destination,
                        });
                    }
                    Err(error) => self.save_failed(error.into()),
                }
            }
            Err(SaveError::Canceled) => {
                self.save_display = None;
                self.pending_copy_prompt = None;
                self.notice("Save canceled. Pending edits retained.");
            }
            Err(error) => self.save_failed(error),
        }
        None
    }

    pub(super) fn complete_save_staging(
        &mut self,
        save: &mut Option<SaveJob>,
        result: Result<(), SaveError>,
    ) {
        match result {
            Ok(()) => {
                let job = save.as_ref().expect("staged save");
                self.save_display = Some(if job.checkpoint_needs_sync() {
                    SaveDisplay::SyncingCheckpoint
                } else {
                    SaveDisplay::Finishing(if job.is_copy() {
                        FileWrite::Copy
                    } else {
                        FileWrite::Replace
                    })
                });
            }
            Err(SaveError::Canceled) => self.cancel_save(save),
            Err(error) => {
                *save = None;
                self.finish_save(Err(error));
            }
        }
    }

    fn show_save_progress(&mut self, job: &SaveJob) {
        self.save_display = Some(if job.checkpoint_needs_sync() {
            SaveDisplay::SyncingCheckpoint
        } else if let Some((copied, total)) = job.checkpoint_progress() {
            SaveDisplay::Checkpoint { copied, total }
        } else {
            let (copied, total) = job.progress();
            SaveDisplay::Staging { copied, total }
        });
    }

    pub(super) fn complete_checkpoint_sync(
        &mut self,
        save: &mut Option<SaveJob>,
        result: Result<(), SaveError>,
    ) {
        match result {
            Ok(()) => {
                if let Some(job) = save {
                    self.show_save_progress(job);
                }
            }
            Err(SaveError::Canceled) => self.cancel_save(save),
            Err(error) => {
                *save = None;
                self.finish_save(Err(error));
            }
        }
    }

    pub(super) fn cancel_save(&mut self, save: &mut Option<SaveJob>) {
        *save = None;
        self.save_display = None;
        self.pending_copy_prompt = None;
        self.notice("Save canceled. Pending edits retained.");
    }

    pub(super) fn finish_save(&mut self, result: Result<SaveCommit, SaveError>) {
        self.save_display = None;
        match result {
            Ok(SaveCommit::Replacement(source) | SaveCommit::Device(source)) => {
                let device = source.device_capabilities().is_some();
                let keep_hex_eof = self.editor.mode() == ViewMode::Hex
                    && self.editor.cursor().get() == self.editor.document().len()
                    && self.editor.document().len() == source.len();
                if self.editor.document().is_dirty()
                    && (!self.editor.annotations().entries().is_empty()
                        || self.editor.persistent_bookmarks().is_some())
                    && !self.annotation_visit.is_stale()
                {
                    self.annotation_visit.dirty = true;
                }
                let originals = self.originals_after_save();
                self.patch_groups_saved_document();
                self.editor.complete_save(source);
                let lost = self.adopt_originals(originals);
                self.mode_viewports = super::mode_view::ModeViewports::default();
                self.binary_edit_top = None;
                self.file_access = FileAccess::Updated;
                self.clear_hex_entry();
                if keep_hex_eof {
                    self.dispatch(Command::GotoHexEof);
                }
                // Saving the completed prefix does not resolve a replacement
                // failure. Keep its reason visible until the user dismisses
                // the abort window. A failed save still shows its own error.
                let show_stop_reason = self.show_hex_message
                    && matches!(
                        self.dialog,
                        Some(super::Dialog::ReplaceRun(
                            super::replace_run::Prompt::Aborted { .. }
                        ))
                    );
                if show_stop_reason {
                    return;
                }
                match lost {
                    Some(lost) => self.notice(lost),
                    None if device => self.hint("Device write flushed and verified"),
                    None => self.hint("Saved; edit transaction completed"),
                }
            }
            Ok(SaveCommit::Copy(path)) => {
                if let Some(prompt) = self.pending_copy_prompt.take() {
                    prompt.path.remember(&mut self.save_copy_history);
                }
                self.notice(format!("Recovery copy saved to {}", path.display()));
            }
            Err(error @ SaveError::CopyPublishedButRefreshFailed(_)) => {
                self.pending_copy_prompt = None;
                self.notice(error.to_string());
            }
            Err(error) => self.save_failed(error),
        }
    }

    pub(super) fn finish_write(
        &mut self,
        write: FileWrite,
        result: Result<CompletedWrite, SaveError>,
    ) {
        self.save_display = None;
        match result {
            Ok(CompletedWrite::Save(saved)) => self.finish_save(Ok(*saved)),
            Ok(CompletedWrite::Block(bytes)) => self.report_export_success(bytes),
            Ok(CompletedWrite::Patch) => self.complete_patch_export(),
            Ok(CompletedWrite::Strings(rows)) => self.complete_strings_store(rows),
            Ok(CompletedWrite::Screen) => {
                if let Some(prompt) = self.screen_export.take() {
                    self.screen_history.remember(prompt.destination_path());
                }
            }
            Err(SaveError::Canceled) => match write {
                FileWrite::Replace | FileWrite::Copy | FileWrite::Device { .. } => {
                    self.pending_copy_prompt = None;
                    self.notice("Save canceled. Pending edits retained.");
                }
                FileWrite::Block => self.report_export_failure("Block export canceled."),
                FileWrite::Patch => self.report_patch_export("Patch export canceled."),
                FileWrite::Strings => self.report_strings_store_failure("Strings Store canceled"),
                FileWrite::Screen => {
                    self.screen_export = None;
                    self.notice("Screen export canceled");
                }
            },
            Err(error @ SaveError::DeviceWrite { .. }) => {
                let summary = error.to_string();
                if let SaveError::DeviceWrite { recovery, .. } = error {
                    self.save_display = Some(SaveDisplay::DeviceRecovery {
                        summary: super::escaped_text(&summary),
                        report: Box::new(recovery),
                        range: 0,
                    });
                }
            }
            Err(error) => match write {
                FileWrite::Replace | FileWrite::Copy => self.finish_save(Err(error)),
                FileWrite::Device { .. } => self.notice(error.to_string()),
                FileWrite::Block => self.report_export_failure(error.to_string()),
                FileWrite::Patch => self.patch_export_failed(error),
                FileWrite::Strings => self.report_strings_store_failure(error.to_string()),
                FileWrite::Screen => {
                    if let Some(prompt) = &mut self.screen_export {
                        prompt.report_failure(error);
                    }
                }
            },
        }
    }
}

/// Finish one staged write while continuing to consume terminal events. Keep
/// the document borrowed until reconciliation finishes, including on UI I/O
/// failure, so no worker can outlive its session or adopt a different file.
pub(super) fn commit_with_events<T: Send>(
    commit: impl FnOnce(&Publication) -> Result<T, SaveError> + Send,
    next_event: impl FnMut(Duration) -> io::Result<Option<InputEvent>>,
    mut redraw: impl FnMut(PublicationPhase) -> io::Result<()>,
    deferred: &mut DeferredInputs,
    show_at: Option<Instant>,
) -> io::Result<Result<T, SaveError>> {
    let publication = Publication::default();
    let mut displayed = show_at.is_none().then_some(PublicationPhase::Preparing);
    let result = file_write_with_events(
        || commit(&publication),
        next_event,
        |event, active| {
            let resized = matches!(event, Some(InputEvent::Terminal(Event::Resize(_, _))));
            match event {
                Some(InputEvent::Terminal(Event::Key(key))) if cancels_worker(key) => {
                    if active {
                        publication.cancel();
                    }
                }
                Some(event) => deferred.defer(event),
                None => {}
            }
            let current = publication.phase();
            let ready = show_at.is_none_or(|deadline| active && Instant::now() >= deadline);
            if resized || (ready && displayed != Some(current)) {
                displayed = Some(current);
                redraw(current)?;
            }
            Ok(())
        },
    );
    if !matches!(result, Ok(Ok(_))) {
        deferred.clear();
    }
    result
}

/// Keep polling input while the worker prepares a private file or validates
/// a source. The result is adopted only if cancellation was not requested.
pub(super) fn prepare_with_events<T: Send>(
    prepare: impl FnOnce() -> Result<T, SaveError> + Send,
    next_event: impl FnMut(Duration) -> io::Result<Option<Event>>,
    mut redraw: impl FnMut(bool) -> io::Result<()>,
    show_at: Option<Instant>,
) -> io::Result<Result<T, SaveError>> {
    let mut canceled = false;
    let mut displayed = show_at.is_none();
    let result = file_write_with_events(prepare, next_event, |event, active| {
        let resized = matches!(event, Some(Event::Resize(_, _)));
        let cancel = !canceled
            && matches!(event, Some(Event::Key(key))
            if key.kind != KeyEventKind::Release
                && (key.code == KeyCode::Esc || is_control_char(key, 'c')));
        canceled |= cancel;
        let ready = show_at.is_some_and(|deadline| active && Instant::now() >= deadline);
        if resized || cancel || (ready && !displayed) {
            displayed = true;
            redraw(canceled)?;
        }
        Ok(())
    })?;
    if canceled {
        Ok(Err(SaveError::Canceled))
    } else {
        Ok(result)
    }
}

/// Run a private preparation while polling terminal input. Cancellation is
/// visible to bounded worker steps and suppresses even a concurrently finished
/// result, so callers can publish only a complete uncanceled value.
pub(super) fn prepare_cancellable_with_events<T: Send, E: From<io::Error> + Send>(
    prepare: impl FnOnce(&AtomicBool) -> Result<T, E> + Send,
    next_event: impl FnMut(Duration) -> io::Result<Option<InputEvent>>,
    redraw: impl FnMut(bool) -> io::Result<()>,
    deferred: &mut DeferredInputs,
) -> io::Result<Option<Result<T, E>>> {
    let (result, _) = prepare_cancellable_with_cancel_event(
        Completion::AwaitCancel,
        prepare,
        next_event,
        redraw,
        deferred,
    )?;
    Ok(result)
}

type CancellablePreparation<T, E> = (Option<Result<T, E>>, Option<KeyEvent>);

#[derive(Clone, Copy)]
pub(super) enum Completion {
    /// Honor delayed cancellation of an explicit operation.
    AwaitCancel,
    /// Drain pending input without waiting for the next command to arrive.
    Drain,
}

/// Like [`prepare_cancellable_with_events`], while retaining the key that
/// requested cancellation so the caller can honor its surrounding UI action.
pub(super) fn prepare_cancellable_with_cancel_event<T: Send, E: From<io::Error> + Send>(
    completion: Completion,
    prepare: impl FnOnce(&AtomicBool) -> Result<T, E> + Send,
    next_event: impl FnMut(Duration) -> io::Result<Option<InputEvent>>,
    redraw: impl FnMut(bool) -> io::Result<()>,
    deferred: &mut DeferredInputs,
) -> io::Result<CancellablePreparation<T, E>> {
    prepare_cancellable_when(
        || completion,
        prepare,
        next_event,
        cancels_worker,
        redraw,
        deferred,
    )
}

/// Like [`prepare_cancellable_with_cancel_event`], where `cancels` tells the
/// keys that end the worker from those that wait for its result. A waiting key
/// ends the worker too, once `cancels` accepts it: the window that names Esc
/// can appear after Esc was pressed. `completion` is read once the worker is
/// done.
pub(super) fn prepare_cancellable_when<T: Send, E: From<io::Error> + Send>(
    completion: impl Fn() -> Completion,
    prepare: impl FnOnce(&AtomicBool) -> Result<T, E> + Send,
    next_event: impl FnMut(Duration) -> io::Result<Option<InputEvent>>,
    cancels: impl Fn(KeyEvent) -> bool,
    mut redraw: impl FnMut(bool) -> io::Result<()>,
    deferred: &mut DeferredInputs,
) -> io::Result<CancellablePreparation<T, E>> {
    let canceled = AtomicBool::new(false);
    let mut canceled_by = None;
    let waiting = deferred.entries.len();
    let result = file_write_with_events_inner(
        || prepare(&canceled),
        next_event,
        |event, running| {
            let resized = matches!(event, Some(InputEvent::Terminal(Event::Resize(_, _))));
            let cancel = match event {
                Some(InputEvent::Terminal(Event::Key(key))) if cancels(key) => Some(key),
                Some(event) => {
                    deferred.defer(event);
                    None
                }
                None if running && deferred.entries.len() > waiting => {
                    deferred.take_last_key(&cancels)
                }
                None => None,
            };
            if let Some(key) = cancel {
                canceled_by.get_or_insert(key);
                canceled.store(true, Ordering::Release);
            }
            if resized || cancel.is_some() {
                redraw(canceled.load(Ordering::Acquire))?;
            }
            Ok(())
        },
        completion,
    )?;
    Ok((
        (!canceled.load(Ordering::Acquire)).then_some(result),
        canceled_by,
    ))
}

/// Escape and Ctrl+C cancel a worker; deferred input never replays them.
pub(super) fn cancels_worker(key: KeyEvent) -> bool {
    key.kind != KeyEventKind::Release && (key.code == KeyCode::Esc || is_control_char(key, 'c'))
}

/// The entries that deferred input keeps, and the events read after a worker
/// ends before control returns to the editor.
pub(super) const FINISHING_INPUT_LIMIT: usize = 32;

/// The bytes of paste text that deferred input keeps. No field accepts a
/// longer paste.
pub(super) const DEFERRED_PASTE_LIMIT: usize = COMMAND_ARGUMENT_LIMIT;

/// Input read while a worker owns the terminal.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum DeferredInput {
    Key(KeyEvent),
    Paste(String),
    /// A paste refused before replay. The reason reaches the field that the
    /// preceding keys open, as it would for a paste read at once.
    PasteRejected(&'static str),
}

impl DeferredInput {
    /// The event to replay, or the reason the paste was refused.
    pub(super) fn into_event(self) -> Result<Event, &'static str> {
        match self {
            Self::Key(key) => Ok(Event::Key(key)),
            Self::Paste(text) => Ok(Event::Paste(text)),
            Self::PasteRejected(reason) => Err(reason),
        }
    }
}

/// Keys and pastes read while a worker owns the terminal, replayed in the
/// order they arrived once the editor reads input again. The queue keeps at
/// most [`FINISHING_INPUT_LIMIT`] entries and [`DEFERRED_PASTE_LIMIT`] bytes
/// of paste text.
#[derive(Debug, Default)]
pub(super) struct DeferredInputs {
    entries: VecDeque<DeferredInput>,
    paste_bytes: usize,
}

impl DeferredInputs {
    /// Forget the keys and pastes typed before a question was on the screen,
    /// here and in `scanned`. Escape and Ctrl+C stay: they never confirm.
    pub(super) fn discard_presses(&mut self, scanned: &mut VecDeque<Event>) {
        let cancel = |key: KeyEvent| key.code == KeyCode::Esc || is_control_char(key, 'c');
        self.entries
            .retain(|entry| matches!(entry, DeferredInput::Key(key) if cancel(*key)));
        self.paste_bytes = 0;
        scanned.retain(|event| !matches!(event, Event::Key(key) if !cancel(*key)));
    }

    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.paste_bytes = 0;
    }

    /// Take the last key back if `wanted` accepts it.
    fn take_last_key(&mut self, wanted: impl Fn(KeyEvent) -> bool) -> Option<KeyEvent> {
        let Some(&DeferredInput::Key(key)) = self.entries.back() else {
            return None;
        };
        wanted(key).then(|| {
            self.entries.pop_back();
            key
        })
    }

    pub(super) fn pop_front(&mut self) -> Option<DeferredInput> {
        let input = self.entries.pop_front()?;
        if let DeferredInput::Paste(text) = &input {
            self.paste_bytes = self.paste_bytes.saturating_sub(text.len());
        }
        Some(input)
    }

    /// Keep a key press or a paste. Input past the entry limit is dropped. A
    /// paste past the byte limit keeps only a rejection, so the editor still
    /// reports it.
    pub(super) fn defer(&mut self, event: InputEvent) {
        if self.entries.len() >= FINISHING_INPUT_LIMIT {
            return;
        }
        let input = match event {
            InputEvent::Terminal(Event::Key(key)) if key.kind != KeyEventKind::Release => {
                DeferredInput::Key(key)
            }
            InputEvent::Terminal(Event::Paste(text)) => {
                match self.paste_bytes.checked_add(text.len()) {
                    Some(total) if total <= DEFERRED_PASTE_LIMIT => {
                        self.paste_bytes = total;
                        DeferredInput::Paste(text)
                    }
                    _ if text.len() > DEFERRED_PASTE_LIMIT => {
                        DeferredInput::PasteRejected("Paste exceeds the field limit")
                    }
                    _ => DeferredInput::PasteRejected("Paste exceeds the typeahead limit"),
                }
            }
            #[cfg(windows)]
            InputEvent::PasteRejected(reason) => DeferredInput::PasteRejected(reason),
            _ => return,
        };
        self.entries.push_back(input);
    }
}

pub(super) fn file_write_with_events<T: Send, E: From<io::Error> + Send, V>(
    write: impl FnOnce() -> Result<T, E> + Send,
    next_event: impl FnMut(Duration) -> io::Result<Option<V>>,
    update: impl FnMut(Option<V>, bool) -> io::Result<()>,
) -> io::Result<Result<T, E>> {
    file_write_with_events_inner(write, next_event, update, || Completion::Drain)
}

fn file_write_with_events_inner<T: Send, E: From<io::Error> + Send, V>(
    write: impl FnOnce() -> Result<T, E> + Send,
    mut next_event: impl FnMut(Duration) -> io::Result<Option<V>>,
    mut update: impl FnMut(Option<V>, bool) -> io::Result<()>,
    completion: impl Fn() -> Completion,
) -> io::Result<Result<T, E>> {
    const CHECK_INTERVAL: Duration = Duration::from_millis(16);
    const FINISHING_CANCEL_GRACE: Duration = Duration::from_millis(40);

    thread::scope(|scope| {
        let worker = match thread::Builder::new()
            .name("hiewbie-file-write".into())
            .spawn_scoped(scope, write)
        {
            Ok(worker) => worker,
            Err(error) => return Ok(Err(error.into())),
        };
        // Most workers are done within a few milliseconds, and one key can
        // start several. Poll shortly at first, then back off.
        let mut interval = Duration::from_millis(1);
        while !worker.is_finished() {
            let event = next_event(interval)?;
            interval = (interval * 2).min(CHECK_INTERVAL);
            update(event, !worker.is_finished())?;
        }
        let finishing_grace = match completion() {
            Completion::Drain => Duration::ZERO,
            Completion::AwaitCancel => FINISHING_CANCEL_GRACE,
        };
        // Collect pending events before handing control back. A continuous
        // input stream cannot postpone that handoff indefinitely.
        let finishing_poll_limit = usize::from(!finishing_grace.is_zero()) * 2;
        let mut finishing_polls = finishing_poll_limit;
        for _ in 0..FINISHING_INPUT_LIMIT {
            let timeout = if finishing_polls > 0 {
                finishing_grace
            } else {
                Duration::ZERO
            };
            let event = next_event(timeout)?;
            if event.is_none() {
                finishing_polls = finishing_polls.saturating_sub(1);
                if finishing_polls > 0 {
                    continue;
                }
                break;
            };
            finishing_polls = finishing_poll_limit;
            update(event, false)?;
        }
        Ok(worker
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
    })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    fn key(ch: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE)
    }

    fn entries(deferred: &mut DeferredInputs) -> Vec<DeferredInput> {
        std::iter::from_fn(|| deferred.pop_front()).collect()
    }

    #[test]
    fn implicit_refresh_drains_queued_keys_without_waiting_for_more() {
        let mut deferred = DeferredInputs::default();
        let mut polls = Vec::new();
        let mut queued = [key('x'), key('y')].into_iter();
        let (result, canceled_by) = prepare_cancellable_with_cancel_event(
            Completion::Drain,
            |_| Ok::<_, io::Error>(7),
            |timeout| {
                polls.push(timeout);
                if timeout.is_zero() {
                    return Ok(queued
                        .next()
                        .map(|key| InputEvent::Terminal(Event::Key(key))));
                }
                thread::sleep(timeout);
                Ok(None)
            },
            |_| panic!("a quiet refresh requested a progress frame"),
            &mut deferred,
        )
        .unwrap();
        assert_eq!(result.unwrap().unwrap(), 7);
        assert_eq!(canceled_by, None);
        assert_eq!(
            entries(&mut deferred),
            [DeferredInput::Key(key('x')), DeferredInput::Key(key('y'))]
        );
        assert!(polls.ends_with(&[Duration::ZERO; 3]));
        assert!(polls[0] <= Duration::from_millis(1));
    }

    #[test]
    fn only_a_worker_with_a_window_waits_for_a_late_escape() {
        let wait_for = |delay: Duration, shows: bool| {
            let shown = std::cell::Cell::new(false);
            let mut longest = Duration::ZERO;
            let (result, _) = prepare_cancellable_when(
                || {
                    if shown.get() {
                        Completion::AwaitCancel
                    } else {
                        Completion::Drain
                    }
                },
                |_| {
                    thread::sleep(delay);
                    Ok::<_, io::Error>(())
                },
                |timeout| {
                    shown.set(shows);
                    longest = longest.max(timeout);
                    thread::sleep(timeout.min(Duration::from_millis(1)));
                    Ok(None)
                },
                |_| shown.get(),
                |_| Ok(()),
                &mut DeferredInputs::default(),
            )
            .unwrap();
            result.unwrap().unwrap();
            longest
        };
        // Each typed byte can start a worker, so one without a window must not
        // hold the next frame back once it is done.
        assert!(wait_for(Duration::ZERO, false) <= Duration::from_millis(16));
        assert_eq!(
            wait_for(Duration::from_millis(30), true),
            Duration::from_millis(40)
        );
    }

    #[test]
    fn an_escape_before_the_window_cancels_only_a_worker_that_shows_one() {
        let escape = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
        let earlier = DeferredInput::Key(KeyEvent::from(KeyCode::Esc));
        for shows in [true, false] {
            let shown = std::cell::Cell::new(false);
            let mut keys = VecDeque::from([key('a'), escape]);
            let mut deferred = DeferredInputs::default();
            deferred.defer(InputEvent::Terminal(Event::Key(escape)));
            let (result, by) = prepare_cancellable_when(
                || Completion::Drain,
                |canceled| {
                    let started = std::time::Instant::now();
                    while !canceled.load(Ordering::Acquire)
                        && started.elapsed() < Duration::from_millis(if shows { 5000 } else { 50 })
                    {
                        thread::sleep(Duration::from_millis(1));
                    }
                    Ok::<_, io::Error>(())
                },
                |timeout| {
                    if let Some(key) = keys.pop_front() {
                        return Ok(Some(InputEvent::Terminal(Event::Key(key))));
                    }
                    shown.set(shows);
                    thread::sleep(timeout);
                    Ok(None)
                },
                |key| shown.get() && cancels_worker(key),
                |_| Ok(()),
                &mut deferred,
            )
            .unwrap();
            assert_eq!(result.is_none(), shows);
            assert_eq!(by, shows.then_some(escape));
            // A key from before the worker still belongs to the screen.
            assert_eq!(deferred.pop_front().as_ref(), Some(&earlier));
            assert_eq!(deferred.pop_front(), Some(DeferredInput::Key(key('a'))));
            assert_eq!(deferred.is_empty(), shows);
        }
    }

    #[test]
    fn a_new_recovery_question_rejects_worker_and_scan_typeahead_but_keeps_cancel() {
        use hiewbie_core::{Editor, MemorySource};

        let doc = Document::new(MemorySource::new(vec![0]));
        let mut ui = Ui::new(Editor::new(doc, false), "fixture.bin".into());
        let mut deferred = DeferredInputs::default();
        let escape = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
        for event in [
            Event::Key(key('n')),
            Event::Paste("y".into()),
            Event::Key(escape),
            Event::Key(key('y')),
        ] {
            deferred.defer(InputEvent::Terminal(event));
        }
        let resize = Event::Resize(80, 25);
        let mut scanned = VecDeque::from([
            Event::Key(key('y')),
            resize.clone(),
            Event::Key(key('n')),
            Event::Key(escape),
        ]);
        assert!(!ui.prepare_recovery_review(&mut deferred, &mut scanned));
        assert_eq!(
            (deferred.entries.len(), deferred.paste_bytes, scanned.len()),
            (4, 1, 4)
        );
        let review = super::super::unfinished::Review::draft(None, Vec::new());
        ui.save_display = Some(SaveDisplay::Unfinished(Box::new(review)));
        assert!(ui.prepare_recovery_review(&mut deferred, &mut scanned));
        assert_eq!(entries(&mut deferred), [DeferredInput::Key(escape)]);
        assert_eq!(deferred.paste_bytes, 0);
        assert_eq!(scanned, [resize, Event::Key(escape)]);
        let Some(SaveDisplay::Unfinished(review)) = &mut ui.save_display else {
            panic!("no question")
        };
        review.shown = true;
        deferred.defer(InputEvent::Terminal(Event::Key(key('y'))));
        assert!(!ui.prepare_recovery_review(&mut deferred, &mut scanned));
        assert_eq!(entries(&mut deferred), [DeferredInput::Key(key('y'))]);
    }

    /// A paste typed ahead of a worker keeps its place among the keys (#1031).
    #[test]
    fn preparation_defers_a_paste_in_order_with_keys() {
        let (release, blocked) = mpsc::channel();
        let mut release = Some(release);
        let mut events = [
            Event::Key(key('a')),
            Event::Paste("pasted".into()),
            Event::Key(KeyEvent::new_with_kind(
                KeyCode::Char('a'),
                KeyModifiers::NONE,
                KeyEventKind::Release,
            )),
            Event::Key(key('b')),
        ]
        .into_iter();
        let mut deferred = DeferredInputs::default();
        let result = prepare_cancellable_with_events(
            move |_| -> io::Result<u8> {
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(7)
            },
            |timeout| {
                if let Some(event) = events.next() {
                    return Ok(Some(InputEvent::Terminal(event)));
                }
                if let Some(release) = release.take() {
                    release.send(()).unwrap();
                }
                thread::sleep(timeout);
                Ok(None)
            },
            |_| Ok(()),
            &mut deferred,
        )
        .unwrap();
        assert!(matches!(result, Some(Ok(7))));
        assert_eq!(
            entries(&mut deferred),
            [
                DeferredInput::Key(key('a')),
                DeferredInput::Paste("pasted".into()),
                DeferredInput::Key(key('b')),
            ]
        );
    }

    #[test]
    fn commit_defers_a_paste_in_order_with_keys() {
        let (release, blocked) = mpsc::channel();
        let mut release = Some(release);
        let mut events = [
            Event::Key(key('a')),
            Event::Paste("pasted".into()),
            Event::Key(key('b')),
        ]
        .into_iter();
        let mut deferred = DeferredInputs::default();
        let result = commit_with_events(
            move |_| {
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(())
            },
            |timeout| {
                if let Some(event) = events.next() {
                    return Ok(Some(InputEvent::Terminal(event)));
                }
                if let Some(release) = release.take() {
                    release.send(()).unwrap();
                }
                thread::sleep(timeout);
                Ok(None)
            },
            |_| Ok(()),
            &mut deferred,
            None,
        )
        .unwrap();
        assert!(result.is_ok());
        assert_eq!(
            entries(&mut deferred),
            [
                DeferredInput::Key(key('a')),
                DeferredInput::Paste("pasted".into()),
                DeferredInput::Key(key('b')),
            ]
        );
    }

    #[test]
    fn deferred_paste_text_is_bounded_and_refusals_keep_their_place() {
        let mut deferred = DeferredInputs::default();
        let half = DEFERRED_PASTE_LIMIT / 2;
        deferred.defer(InputEvent::Terminal(Event::Paste("a".repeat(half))));
        deferred.defer(InputEvent::Terminal(Event::Paste(
            "b".repeat(DEFERRED_PASTE_LIMIT - half),
        )));
        deferred.defer(InputEvent::Terminal(Event::Paste("c".into())));
        deferred.defer(InputEvent::Terminal(Event::Key(key('k'))));
        deferred.defer(InputEvent::Terminal(Event::Paste(
            "d".repeat(DEFERRED_PASTE_LIMIT + 1),
        )));
        assert_eq!(
            entries(&mut deferred),
            [
                DeferredInput::Paste("a".repeat(half)),
                DeferredInput::Paste("b".repeat(DEFERRED_PASTE_LIMIT - half)),
                DeferredInput::PasteRejected("Paste exceeds the typeahead limit"),
                DeferredInput::Key(key('k')),
                DeferredInput::PasteRejected("Paste exceeds the field limit"),
            ]
        );
        // Replayed text no longer counts against the limit.
        deferred.defer(InputEvent::Terminal(Event::Paste(
            "e".repeat(DEFERRED_PASTE_LIMIT),
        )));
        assert_eq!(
            entries(&mut deferred),
            [DeferredInput::Paste("e".repeat(DEFERRED_PASTE_LIMIT))]
        );
    }

    #[test]
    fn deferred_input_keeps_at_most_the_entry_limit() {
        let mut deferred = DeferredInputs::default();
        for _ in 0..FINISHING_INPUT_LIMIT {
            deferred.defer(InputEvent::Terminal(Event::Key(key('k'))));
        }
        deferred.defer(InputEvent::Terminal(Event::Paste("late".into())));
        deferred.defer(InputEvent::Terminal(Event::FocusLost));
        let kept = entries(&mut deferred);
        assert_eq!(kept.len(), FINISHING_INPUT_LIMIT);
        assert!(
            kept.iter()
                .all(|entry| *entry == DeferredInput::Key(key('k')))
        );
        deferred.defer(InputEvent::Terminal(Event::Paste("later".into())));
        assert_eq!(
            entries(&mut deferred),
            [DeferredInput::Paste("later".into())]
        );
    }

    #[test]
    fn clearing_deferred_input_releases_its_paste_budget() {
        let mut deferred = DeferredInputs::default();
        deferred.defer(InputEvent::Terminal(Event::Paste(
            "a".repeat(DEFERRED_PASTE_LIMIT),
        )));
        deferred.clear();
        assert!(deferred.is_empty());
        deferred.defer(InputEvent::Terminal(Event::Paste("b".into())));
        assert_eq!(entries(&mut deferred), [DeferredInput::Paste("b".into())]);
    }

    /// Windows refuses an oversized or malformed paste before the editor sees
    /// its text. The refusal keeps its place among deferred keys.
    #[cfg(windows)]
    #[test]
    fn deferred_input_keeps_a_windows_paste_refusal_in_order() {
        let mut deferred = DeferredInputs::default();
        deferred.defer(InputEvent::Terminal(Event::Key(key('a'))));
        deferred.defer(InputEvent::PasteRejected("Paste contains invalid UTF-16"));
        deferred.defer(InputEvent::Terminal(Event::Key(key('b'))));
        assert_eq!(
            entries(&mut deferred),
            [
                DeferredInput::Key(key('a')),
                DeferredInput::PasteRejected("Paste contains invalid UTF-16"),
                DeferredInput::Key(key('b')),
            ]
        );
    }
}
