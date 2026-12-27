//! Undo for edits that are already saved (`save_edit_undo`).

use std::path::PathBuf;

use hiewbie::file::{FileSource, OriginalsStore};
use hiewbie_core::{ByteSource, Command, Document, DocumentRevision, SavedEdits, ViewControl};

use super::{Dialog, ResizeConfirmation, Ui};

pub(super) struct SavedUndo {
    store: OriginalsStore,
    /// What a save of this revision leaves.
    next: Option<(DocumentRevision, Result<SavedEdits, String>)>,
}

impl<S: ByteSource> Ui<S> {
    /// Undo cannot bring the values back, so the question is a red one.
    pub(super) fn ask_to_forget_saved_edits(&mut self) {
        let document = self.editor.document();
        if self.saved_undo.is_none() {
            self.notice("The setting save_edit_undo is off for this file");
        } else if document.saved_edits().is_none_or(SavedEdits::is_empty) {
            self.notice("This file has no saved edits to forget");
        } else {
            self.dialog = Some(Dialog::Resize(ResizeConfirmation {
                command: Command::ViewControl(ViewControl::ForgetSavedEdits),
                message: "Forget the saved edits of this file".into(),
            }));
        }
    }

    pub(super) fn forget_saved_edits(&mut self) {
        let Some(undo) = &mut self.saved_undo else {
            return;
        };
        undo.next = None;
        match undo.store.clear() {
            Ok(()) => {
                let document = self.editor.document_mut();
                document.keep_saved_edits(Some(SavedEdits::default()));
                self.notice("The saved edits of this file are forgotten");
            }
            Err(error) => self.notice(format!("Cannot delete the saved edits: {error}")),
        }
    }
}

impl Ui<FileSource> {
    /// Keep the values that saves of this file replace, and take over those of
    /// earlier visits.
    pub(super) fn attach_originals(&mut self, directory: PathBuf) {
        let document = self.editor.document_mut();
        let store = OriginalsStore::new(directory, document.source());
        let originals = store.load(document);
        let damage = originals.as_ref().err().map(ToString::to_string);
        document.keep_saved_edits(Some(originals.unwrap_or_default()));
        self.saved_undo = Some(SavedUndo { store, next: None });
        if let Some(error) = damage {
            self.notice(format!("{error}. F3 stops at the saved file"));
        }
    }

    /// Store the bytes that the staged save replaces, before it does.
    pub(super) fn record_originals(&mut self) {
        if let Some(undo) = &mut self.saved_undo {
            let document = self.editor.document_mut();
            let next = undo.store.before_save(document);
            let next = next.map_err(|error| error.to_string());
            undo.next = document.revision().ok().map(|revision| (revision, next));
        }
    }

    /// The originals of the document once its save is complete.
    pub(super) fn originals_after_save(&mut self) -> Option<Result<SavedEdits, String>> {
        let next = self.saved_undo.as_mut()?.next.take();
        let document = self.editor.document_mut();
        Some(match next {
            Some((revision, next)) if revision.matches(document) => next,
            _ => document
                .saved_edits_after_save()
                .map_err(|error| error.to_string()),
        })
    }

    /// Take over the originals of a completed save. The answer says why there
    /// are none.
    pub(super) fn adopt_originals(
        &mut self,
        originals: Option<Result<SavedEdits, String>>,
    ) -> Option<String> {
        let undo = self.saved_undo.as_mut()?;
        let document = self.editor.document_mut();
        let (originals, mut failure) = match originals? {
            Ok(originals) => (originals, None),
            Err(error) => (SavedEdits::default(), Some(error)),
        };
        document.keep_saved_edits(Some(originals));
        if let Err(error) = undo.store.after_save(document) {
            failure.get_or_insert(error.to_string());
        }
        failure.map(|error| format!("Saved, but Undo cannot keep the old bytes: {error}"))
    }

    /// Put the staged document of another operation in the place of the open one.
    pub(super) fn replace_document(&mut self, mut staged: Document<FileSource>) {
        let document = self.editor.document_mut();
        staged.keep_saved_edits(document.saved_edits().cloned());
        *document = staged;
    }
}
