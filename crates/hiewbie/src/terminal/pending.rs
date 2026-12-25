//! Regular-file pre-save recovery. Check once per visit, before the first
//! input, and checkpoint a completed document revision once it is painted.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use hiewbie::file::{FileSource, PendingJournal};
use hiewbie_core::{Document, DocumentRevision};

use super::unfinished::{ChangeList, Review, is_same_edit};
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
    /// When the journal was last up to date with the document.
    current: Instant,
}

/// Keys that arrive without a pause cannot put off the journal for longer.
const LONGEST_DELAY: Duration = Duration::from_millis(500);

impl Session {
    pub(super) fn new(directory: PathBuf, source: &FileSource) -> Self {
        Self {
            journal: PendingJournal::new(directory, source),
            phase: Phase::Opening,
            failed: None,
            current: Instant::now(),
        }
    }
}

impl Ui<FileSource> {
    /// The steps of the main loop around one frame.
    #[cfg(test)]
    pub(super) fn update_pending(&mut self) {
        self.open_pending();
        self.record_pending();
    }

    /// Look for the draft of an earlier visit before the first screen.
    pub(super) fn open_pending(&mut self) {
        self.offer_draft(None);
    }

    /// Offer the draft, unless it is the edit in `erased`, which the user
    /// has just answered for.
    pub(super) fn offer_draft(&mut self, erased: Option<&mut Document<FileSource>>) {
        let Some(session) = self.pending_journal.as_mut() else {
            return;
        };
        if !matches!(session.phase, Phase::Opening) {
            return;
        }
        let source = self.editor.document().source();
        match session.journal.inspect(source) {
            Ok(Some(_)) => {
                let mut draft = session.journal.preview(source.path()).ok().flatten();
                if let (Some(draft), Some(erased)) = (&mut draft, erased)
                    && is_same_edit(draft.document_mut(), erased)
                    && session.journal.discard_offered(source).is_ok()
                {
                    session.phase = Phase::Active;
                    return;
                }
                session.phase = Phase::Waiting;
                let changes =
                    draft.and_then(|mut draft| ChangeList::read(draft.document_mut(), &[]).ok());
                let review = Review::draft(changes, session.journal.files());
                self.cancel_macro();
                self.save_display = Some(SaveDisplay::Unfinished(Box::new(review)));
            }
            Ok(None) => session.phase = Phase::Active,
            Err(error) => {
                self.pending_journal = None;
                self.notice(format!("{error}. Draft recovery disabled for this visit"));
            }
        }
    }

    /// Take over the draft when the changes of a save are open again. A draft
    /// of other changes stays, with a message, and this visit keeps none.
    pub(super) fn replace_draft(&mut self) -> Option<&'static str> {
        let session = self.pending_journal.as_mut()?;
        let document = self.editor.document_mut();
        let settled = match session.journal.inspect(document.source()) {
            Ok(None) => true,
            Ok(Some(_)) => {
                let path = document.source().path().to_path_buf();
                let draft = session.journal.preview(&path).ok().flatten();
                draft.is_some_and(|mut draft| is_same_edit(draft.document_mut(), document))
                    && session.journal.discard_offered(document.source()).is_ok()
            }
            Err(_) => false,
        };
        if settled {
            session.phase = Phase::Active;
            return None;
        }
        self.pending_journal = None;
        Some("Earlier edit is open again. Another draft is kept; this visit has no crash recovery")
    }

    /// Whether the journal misses a change of the document.
    pub(super) fn draft_is_behind(&self) -> bool {
        let document = self.editor.document();
        self.pending_journal.as_ref().is_some_and(|session| {
            matches!(session.phase, Phase::Active)
                && !session.failed.as_ref().is_some_and(|r| r.matches(document))
                && !session.journal.is_current(document)
        })
    }

    pub(super) fn draft_is_late(&self) -> bool {
        self.pending_journal
            .as_ref()
            .is_some_and(|session| session.current.elapsed() >= LONGEST_DELAY)
            && self.draft_is_behind()
    }

    /// Bring the journal up to date. `true` means that there is a message.
    pub(super) fn record_pending(&mut self) -> bool {
        if !self.draft_is_behind() {
            if let Some(session) = self.pending_journal.as_mut() {
                session.current = Instant::now();
            }
            return false;
        }
        let document = self.editor.document();
        let Some(session) = self.pending_journal.as_mut() else {
            return false;
        };
        session.current = Instant::now();
        if let Err(error) = session.journal.record(document) {
            session.failed = document.revision().ok();
            let reason = if document.is_dirty() {
                "Draft not updated"
            } else {
                "Draft cleanup failed"
            };
            self.notice(format!("{reason}: {error}"));
            true
        } else {
            session.failed = None;
            false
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
