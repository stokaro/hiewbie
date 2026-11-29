use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use hiewbie::file::{
    FileSource, Publication, PublicationPhase, SaveCommit, SaveError, SaveJob, SaveStart,
};
use hiewbie_core::{ByteSource, DocumentRevision};
use ratatui::crossterm::event::{Event, KeyEventKind};

use super::{FileAccess, KeyCode, KeyEvent, KeyModifiers, Ui, UiAction, is_control_char};

#[derive(Debug, Eq, PartialEq)]
pub(super) enum SaveDestination {
    Original,
    Copy(PathBuf),
}

#[derive(Clone, Copy)]
pub(super) enum FileWrite {
    Replace,
    Copy,
    Block,
    Patch,
}

pub(super) enum CompletedWrite {
    Save(SaveCommit),
    Block(u64),
    Patch,
}

pub(super) enum SaveDisplay {
    CopyPath(String),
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

impl<S: ByteSource> Ui<S> {
    pub(super) fn save_key(&mut self, key: KeyEvent) -> UiAction {
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        if let Some(SaveDisplay::CopyPath(path)) = self.save_display.as_mut() {
            if cancel {
                self.save_display = None;
                return UiAction::Continue;
            }
            if matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) {
                match key.code {
                    KeyCode::Enter if !path.is_empty() => {
                        let path = PathBuf::from(std::mem::take(path));
                        self.save_display = None;
                        return UiAction::SaveCopy(path);
                    }
                    KeyCode::Backspace => {
                        path.pop();
                    }
                    KeyCode::Char(ch) if !ch.is_control() && path.len() + ch.len_utf8() <= 4096 => {
                        path.push(ch);
                    }
                    _ => {}
                }
            }
            return UiAction::Continue;
        }
        match self.save_display.as_ref() {
            Some(SaveDisplay::Checkpoint { .. } | SaveDisplay::Staging { .. }) if cancel => {
                UiAction::CancelSave
            }

            Some(SaveDisplay::DenseChoice { .. })
                if cancel || matches!(key.code, KeyCode::Char('n' | 'N')) =>
            {
                self.save_display = None;
                self.notice("Save canceled. Pending edits retained.");
                UiAction::Continue
            }
            Some(SaveDisplay::DenseChoice { .. })
                if matches!(key.code, KeyCode::Char('y' | 'Y'))
                    && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) =>
            {
                let Some(SaveDisplay::DenseChoice {
                    revision,
                    destination,
                    ..
                }) = self.save_display.take()
                else {
                    return UiAction::Continue;
                };
                if !revision.matches(self.editor.document()) {
                    self.notice("The document changed. Review the save again.");
                    return UiAction::Continue;
                }
                if destination == SaveDestination::Original {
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
}

impl Ui<FileSource> {
    pub(super) fn begin_save(
        &mut self,
        destination: SaveDestination,
        allow_dense: bool,
    ) -> Option<SaveJob> {
        let document = self.editor.document();
        let started = match &destination {
            SaveDestination::Original => SaveJob::begin(document, allow_dense),
            SaveDestination::Copy(path) => {
                SaveJob::begin_copy(document, path, allow_dense).map(SaveStart::Staging)
            }
        };
        match started {
            Ok(SaveStart::Unchanged(source)) => {
                self.finish_save(Ok(SaveCommit::Replacement(source)));
            }
            Ok(SaveStart::Staging(job)) => {
                self.show_save_progress(&job);
                return Some(job);
            }
            Err(SaveError::SparseUnavailable { dense_bytes }) => match document.revision() {
                Ok(revision) => {
                    self.save_display = Some(SaveDisplay::DenseChoice {
                        bytes: dense_bytes,
                        revision,
                        destination,
                    });
                }
                Err(error) => self.save_failed(error.into()),
            },
            Err(error) => self.save_failed(error),
        }
        None
    }

    pub(super) fn progress_save(&mut self, save: &mut Option<SaveJob>) -> SaveAdvance {
        let Some(job) = save.as_mut() else {
            return SaveAdvance::Idle;
        };
        if job.checkpoint_needs_sync() {
            self.save_display = Some(SaveDisplay::SyncingCheckpoint);
            return SaveAdvance::ChangedPhase;
        }
        if job.is_staged() {
            self.save_display = Some(SaveDisplay::Finishing(if job.is_copy() {
                FileWrite::Copy
            } else {
                FileWrite::Replace
            }));
            return SaveAdvance::ChangedPhase;
        }
        if let Err(error) = job.stage_step(self.editor.document_mut()) {
            *save = None;
            self.finish_save(Err(error));
            return SaveAdvance::ChangedPhase;
        }
        self.show_save_progress(job);
        if job.is_staged() || job.checkpoint_needs_sync() {
            SaveAdvance::ChangedPhase
        } else {
            SaveAdvance::Copied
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
        result: Option<Result<(), SaveError>>,
    ) {
        match result {
            Some(Ok(())) => {
                if let Some(job) = save {
                    self.show_save_progress(job);
                }
            }
            Some(Err(error)) => {
                *save = None;
                self.finish_save(Err(error));
            }
            None => self.cancel_save(save),
        }
    }

    pub(super) fn cancel_save(&mut self, save: &mut Option<SaveJob>) {
        *save = None;
        self.save_display = None;
        self.notice("Save canceled. Pending edits retained.");
    }

    pub(super) fn finish_save(&mut self, result: Result<SaveCommit, SaveError>) {
        self.save_display = None;
        match result {
            Ok(SaveCommit::Replacement(source)) => {
                self.editor.complete_save(source);
                self.file_access = FileAccess::Updated;
                self.clear_hex_entry();
                self.hint("Saved; edit transaction completed");
            }
            Ok(SaveCommit::Copy(path)) => {
                self.notice(format!("Recovery copy saved to {}", path.display()));
            }
            Err(error @ SaveError::CopyPublishedButRefreshFailed(_)) => {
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
            Ok(CompletedWrite::Save(saved)) => self.finish_save(Ok(saved)),
            Ok(CompletedWrite::Block(bytes)) => self.report_export_success(bytes),
            Ok(CompletedWrite::Patch) => {
                self.report_patch_export("Patch exported; source unchanged")
            }
            Err(SaveError::Canceled) => match write {
                FileWrite::Replace | FileWrite::Copy => {
                    self.notice("Save canceled. Pending edits retained.");
                }
                FileWrite::Block => self.report_export_failure("Block export canceled."),
                FileWrite::Patch => self.report_patch_export("Patch export canceled."),
            },
            Err(error) => match write {
                FileWrite::Replace | FileWrite::Copy => self.finish_save(Err(error)),
                FileWrite::Block => self.report_export_failure(error.to_string()),
                FileWrite::Patch => self.report_patch_export(error.to_string()),
            },
        }
    }
}

/// Finish one staged write while continuing to consume terminal events. Keep
/// the document borrowed until reconciliation finishes, including on UI I/O
/// failure, so no worker can outlive its session or adopt a different file.
pub(super) fn commit_with_events<T: Send>(
    commit: impl FnOnce(&Publication) -> Result<T, SaveError> + Send,
    next_event: impl FnMut(Duration) -> io::Result<Option<Event>>,
    mut redraw: impl FnMut(PublicationPhase) -> io::Result<()>,
    deferred_keys: &mut VecDeque<KeyEvent>,
) -> io::Result<Result<T, SaveError>> {
    let publication = Publication::default();
    let mut displayed = PublicationPhase::Preparing;
    let result = file_write_with_events(
        || commit(&publication),
        next_event,
        |event, active| {
            let resized = matches!(event, Some(Event::Resize(_, _)));
            if let Some(Event::Key(key)) = event
                && key.kind != KeyEventKind::Release
            {
                if key.code == KeyCode::Esc || is_control_char(key, 'c') {
                    if active {
                        publication.cancel();
                    }
                } else if deferred_keys.len() < FINISHING_INPUT_LIMIT {
                    deferred_keys.push_back(key);
                }
            }
            let current = publication.phase();
            if resized || current != displayed {
                displayed = current;
                redraw(current)?;
            }
            Ok(())
        },
    );
    if !matches!(result, Ok(Ok(_))) {
        deferred_keys.clear();
    }
    result
}

/// Honor cancellation while the filesystem finishes syncing a private
/// checkpoint. The caller discards the job after joining the worker.
pub(super) fn checkpoint_sync_with_events(
    sync: impl FnOnce() -> Result<(), SaveError> + Send,
    next_event: impl FnMut(Duration) -> io::Result<Option<Event>>,
    mut redraw: impl FnMut(bool) -> io::Result<()>,
) -> io::Result<Option<Result<(), SaveError>>> {
    let mut canceled = false;
    let result = file_write_with_events(sync, next_event, |event, _| match event {
        Some(Event::Resize(_, _)) => redraw(canceled),
        Some(Event::Key(key))
            if !canceled
                && key.kind != KeyEventKind::Release
                && (key.code == KeyCode::Esc || is_control_char(key, 'c')) =>
        {
            canceled = true;
            redraw(true)
        }
        _ => Ok(()),
    })?;
    Ok((!canceled).then_some(result))
}

const FINISHING_INPUT_LIMIT: usize = 32;

fn file_write_with_events<T: Send>(
    write: impl FnOnce() -> Result<T, SaveError> + Send,
    mut next_event: impl FnMut(Duration) -> io::Result<Option<Event>>,
    mut update: impl FnMut(Option<Event>, bool) -> io::Result<()>,
) -> io::Result<Result<T, SaveError>> {
    const CHECK_INTERVAL: Duration = Duration::from_millis(16);

    thread::scope(|scope| {
        let worker = match thread::Builder::new()
            .name("hiewbie-file-write".into())
            .spawn_scoped(scope, write)
        {
            Ok(worker) => worker,
            Err(error) => return Ok(Err(error.into())),
        };
        while !worker.is_finished() {
            let event = next_event(CHECK_INTERVAL)?;
            update(event, !worker.is_finished())?;
        }
        // Collect pending events before handing control back. A continuous
        // input stream cannot postpone that handoff indefinitely.
        for _ in 0..FINISHING_INPUT_LIMIT {
            let Some(event) = next_event(Duration::ZERO)? else {
                break;
            };
            update(Some(event), false)?;
        }
        Ok(worker
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
    })
}

pub(super) enum SaveAdvance {
    Idle,
    Copied,
    ChangedPhase,
}
