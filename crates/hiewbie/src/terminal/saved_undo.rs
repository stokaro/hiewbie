//! Undo for edits that are already saved (`save_edit_undo`).

use std::path::PathBuf;

use hiewbie::file::{FileSource, OriginalsStore};
use hiewbie_core::{Document, DocumentRevision, SavedOriginals};

use super::Ui;

pub(super) struct SavedUndo {
    store: OriginalsStore,
    /// What a save of this revision leaves.
    next: Option<(DocumentRevision, Result<SavedOriginals, String>)>,
}

impl Ui<FileSource> {
    /// Keep the bytes that saves of this file replace, and take over those of
    /// earlier visits.
    pub(super) fn attach_originals(&mut self, directory: PathBuf) {
        let document = self.editor.document_mut();
        let store = OriginalsStore::new(directory, document.source());
        let originals = store.load(document);
        let damage = originals.as_ref().err().map(ToString::to_string);
        document.keep_originals(Some(originals.unwrap_or_default()));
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
    pub(super) fn originals_after_save(&mut self) -> Option<Result<SavedOriginals, String>> {
        let next = self.saved_undo.as_mut()?.next.take();
        let document = self.editor.document_mut();
        Some(match next {
            Some((revision, next)) if revision.matches(document) => next,
            _ => document
                .originals_after_save()
                .map_err(|error| error.to_string()),
        })
    }

    /// Take over the originals of a completed save. The answer says why there
    /// are none.
    pub(super) fn adopt_originals(
        &mut self,
        originals: Option<Result<SavedOriginals, String>>,
    ) -> Option<String> {
        let undo = self.saved_undo.as_mut()?;
        let document = self.editor.document_mut();
        let (originals, mut failure) = match originals? {
            Ok(originals) => (originals, None),
            Err(error) => (SavedOriginals::default(), Some(error)),
        };
        document.keep_originals(Some(originals));
        if let Err(error) = undo.store.after_save(document) {
            failure.get_or_insert(error.to_string());
        }
        failure.map(|error| format!("Saved, but Undo cannot keep the old bytes: {error}"))
    }

    /// Put the staged document of another operation in the place of the open one.
    pub(super) fn replace_document(&mut self, mut staged: Document<FileSource>) {
        let document = self.editor.document_mut();
        staged.keep_originals(document.originals().cloned());
        *document = staged;
    }
}
