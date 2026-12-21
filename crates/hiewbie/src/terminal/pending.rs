//! Regular-file pre-save recovery. Check once per visit, before the first
//! input, and checkpoint completed document revisions before painting them.

use std::path::PathBuf;

use hiewbie::file::{FileSource, PendingJournal};
use hiewbie_core::DocumentRevision;

use super::{SaveDisplay, Ui};

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Choice {
    Resume,
    Discard,
    Skip,
}

enum Phase {
    Opening,
    Waiting,
    Active,
}

pub(super) struct Session {
    journal: PendingJournal,
    phase: Phase,
    failed: Option<DocumentRevision>,
}

impl Session {
    pub(super) fn new(directory: PathBuf, source: &FileSource) -> Self {
        Self {
            journal: PendingJournal::new(directory, source),
            phase: Phase::Opening,
            failed: None,
        }
    }
}

impl Ui<FileSource> {
    pub(super) fn update_pending(&mut self) {
        let Some(session) = self.pending_journal.as_mut() else {
            return;
        };
        let document = self.editor.document();
        match session.phase {
            Phase::Opening => match session.journal.inspect(document.source()) {
                Ok(Some(len)) => {
                    session.phase = Phase::Waiting;
                    self.cancel_macro();
                    self.save_display = Some(SaveDisplay::Pending { len, shown: false });
                    return;
                }
                Ok(None) => session.phase = Phase::Active,
                Err(error) => {
                    self.pending_journal = None;
                    self.notice(format!("{error}. Draft recovery disabled for this visit"));
                    return;
                }
            },
            Phase::Waiting => return,
            Phase::Active => {}
        }
        if session.failed.as_ref().is_some_and(|r| r.matches(document)) {
            return;
        }
        if let Err(error) = session.journal.record(document) {
            session.failed = document.revision().ok();
            let reason = if document.is_dirty() {
                "Draft not updated"
            } else {
                "Draft cleanup failed"
            };
            self.notice(format!("{reason}: {error}"));
        } else {
            session.failed = None;
        }
    }

    pub(super) fn review_pending(&mut self, choice: Choice) {
        let Some(session) = self.pending_journal.as_mut() else {
            return;
        };
        if !matches!(session.phase, Phase::Waiting) {
            return;
        }
        self.save_display = None;
        let length = self.editor.document().len();
        let format = self.editor.executable().map(|image| image.format);
        let result = match choice {
            Choice::Resume => session.journal.restore(&mut self.editor),
            Choice::Discard => session
                .journal
                .discard_offered(self.editor.document().source()),
            Choice::Skip => {
                self.pending_journal = None;
                self.notice("Draft kept. New edits have no crash recovery during this visit");
                return;
            }
        };
        if let Err(error) = result {
            self.pending_journal = None;
            self.notice(format!("Draft recovery failed: {error}"));
            return;
        }
        session.phase = Phase::Active;
        if choice == Choice::Resume {
            self.accept_structural_edit(length, true, format);
            self.notice("Draft recovered | F9 saves | Esc discards");
        } else {
            self.notice("Draft discarded. File unchanged");
        }
    }
}
