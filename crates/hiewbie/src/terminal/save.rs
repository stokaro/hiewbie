use std::path::PathBuf;

use hiewbie::file::{FileSource, SaveCommit, SaveError, SaveJob, SaveStart};
use hiewbie_core::{ByteSource, DocumentRevision};

use super::{FileAccess, KeyCode, KeyEvent, KeyModifiers, Ui, UiAction, is_control_char};

#[derive(Debug, Eq, PartialEq)]
pub(super) enum SaveDestination {
    Original,
    Copy(PathBuf),
}

pub(super) enum SaveDisplay {
    CopyPath(String),
    DenseChoice {
        bytes: u64,
        revision: DocumentRevision,
        destination: SaveDestination,
    },
    Staging {
        copied: u64,
        total: u64,
    },
    Finishing {
        copy: bool,
    },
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
            Some(SaveDisplay::Staging { .. }) if cancel => UiAction::CancelSave,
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
        if job.is_staged() {
            if matches!(self.save_display, Some(SaveDisplay::Finishing { .. })) {
                if let Some(staged) = save.take() {
                    let result = staged.commit(self.editor.document());
                    self.finish_save(result);
                }
            } else {
                // Draw the commit phase before entering the synchronous
                // filesystem boundary. The raw document is still untouched.
                self.save_display = Some(SaveDisplay::Finishing {
                    copy: job.is_copy(),
                });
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

    fn finish_save(&mut self, result: Result<SaveCommit, SaveError>) {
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
}

pub(super) enum SaveAdvance {
    Idle,
    Copied,
    ChangedPhase,
}
