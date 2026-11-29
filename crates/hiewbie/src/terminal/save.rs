use hiewbie::file::{FileSource, SaveError, SaveJob, SaveStart};
use hiewbie_core::{ByteSource, DocumentRevision};

use super::{FileAccess, KeyCode, KeyEvent, KeyModifiers, Ui, UiAction, is_control_char};

pub(super) enum SaveDisplay {
    DenseChoice {
        bytes: u64,
        revision: DocumentRevision,
    },
    Staging {
        copied: u64,
        total: u64,
    },
    Finishing,
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn save_key(&mut self, key: KeyEvent) -> UiAction {
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        match self.save_display.as_ref() {
            Some(SaveDisplay::Staging { .. }) if cancel => UiAction::CancelSave,
            Some(SaveDisplay::DenseChoice { .. })
                if cancel || matches!(key.code, KeyCode::Char('n' | 'N')) =>
            {
                self.save_display = None;
                self.notice("Save canceled. Pending edits retained.");
                UiAction::Continue
            }
            Some(SaveDisplay::DenseChoice { revision, .. })
                if matches!(key.code, KeyCode::Char('y' | 'Y'))
                    && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) =>
            {
                let current = revision.matches(self.editor.document());
                self.save_display = None;
                if !current {
                    self.notice("The document changed. Press F9 to review the save again.");
                    return UiAction::Continue;
                }
                // Reapply the shared editor's access and transaction checks.
                match self.dispatch(hiewbie_core::Command::Save) {
                    UiAction::Save => UiAction::SaveDense,
                    action => action,
                }
            }
            _ => UiAction::Continue,
        }
    }
}

impl Ui<FileSource> {
    pub(super) fn begin_save(&mut self, allow_dense: bool) -> Option<SaveJob> {
        match SaveJob::begin(self.editor.document(), allow_dense) {
            Ok(SaveStart::Unchanged(source)) => {
                self.finish_save(Ok(source));
            }
            Ok(SaveStart::Staging(job)) => {
                self.show_save_progress(&job);
                return Some(job);
            }
            Err(SaveError::SparseUnavailable { dense_bytes }) => {
                match self.editor.document().revision() {
                    Ok(revision) => {
                        self.save_display = Some(SaveDisplay::DenseChoice {
                            bytes: dense_bytes,
                            revision,
                        });
                    }
                    Err(error) => self.save_failed(error.into()),
                }
            }
            Err(error) => self.save_failed(error),
        }
        None
    }

    pub(super) fn progress_save(&mut self, save: &mut Option<SaveJob>) -> SaveAdvance {
        let Some(job) = save.as_mut() else {
            return SaveAdvance::Idle;
        };
        if job.is_staged() {
            if matches!(self.save_display, Some(SaveDisplay::Finishing)) {
                if let Some(staged) = save.take() {
                    let result = staged.commit(self.editor.document());
                    self.finish_save(result);
                }
            } else {
                // Draw the commit phase before entering the synchronous
                // filesystem boundary. The raw document is still untouched.
                self.save_display = Some(SaveDisplay::Finishing);
            }
            return SaveAdvance::ChangedPhase;
        }
        if let Err(error) = job.step(self.editor.document_mut()) {
            *save = None;
            self.finish_save(Err(error));
            return SaveAdvance::ChangedPhase;
        }
        self.show_save_progress(job);
        if job.is_staged() {
            SaveAdvance::ChangedPhase
        } else {
            SaveAdvance::Copied
        }
    }

    fn show_save_progress(&mut self, job: &SaveJob) {
        let (copied, total) = job.progress();
        self.save_display = Some(SaveDisplay::Staging { copied, total });
    }

    fn finish_save(&mut self, result: Result<FileSource, SaveError>) {
        self.save_display = None;
        match result {
            Ok(source) => {
                self.editor.complete_save(source);
                self.file_access = FileAccess::Updated;
                self.clear_hex_entry();
                self.hint("Saved; edit transaction completed");
            }
            Err(error) => self.save_failed(error),
        }
    }
}

pub(super) enum SaveAdvance {
    Idle,
    Copied,
    ChangedPhase,
}
