use crate::annotations::{
    Annotation, AnnotationAnchor, AnnotationDomain, AnnotationValue, Annotations, KeptFindings,
    SavedColor, TextAnnotation,
};
use crate::document::DocumentRevision;
use crate::formats::FileRange;
use crate::{Bookmarks, ByteSource, Command, Editor, Effect, Error, ExtensionMark, FileOffset};

impl<S: ByteSource> Editor<S> {
    pub fn annotations(&self) -> &Annotations {
        &self.annotations
    }

    pub fn annotation_range(&self, id: u64) -> Option<FileRange> {
        if self.is_editing() {
            return None;
        }
        self.annotations
            .find(id)
            .ok()?
            .anchor
            .resolve(self.document.len(), self.executable())
    }

    /// The latest matching range takes precedence; block and cursor styling stay with the adapter.
    pub fn annotation_color(&self, offset: FileOffset) -> Option<SavedColor> {
        if self.is_editing() {
            return None;
        }
        self.annotations.colors().find_map(|(anchor, color)| {
            let range = anchor.resolve(self.document.len(), None)?;
            range.contains(offset).then_some(color)
        })
    }

    pub fn replace_annotations(&mut self, annotations: Annotations) -> Result<(), Error> {
        self.check_annotation_context()?;
        if !annotations.validate() {
            return Err(Error::Unavailable("Invalid annotation data"));
        }
        self.annotations = annotations;
        Ok(())
    }

    /// The names and comments on `range` for an extension that reads them. One
    /// line each, in file order: `N` or `C`, the offset from the start of the
    /// range, the virtual address or `-`, and the text. Numbers are decimal.
    /// Stale entries are left out.
    pub fn annotation_lines(&mut self, range: FileRange) -> String {
        let text = |entry: &Annotation| match &entry.value {
            AnnotationValue::Name(text) => Some(("N", text.clone())),
            AnnotationValue::Comment(text) => Some(("C", text.clone())),
            AnnotationValue::Color(_) => None,
        };
        if !self.annotations.entries().iter().any(|e| text(e).is_some()) {
            return String::new();
        }
        self.refresh_analysis();
        let image = self.executable();
        let mut rows: Vec<_> = self
            .annotations
            .entries()
            .iter()
            .filter_map(|entry| {
                let (kind, text) = text(entry)?;
                let at = entry.anchor.resolve(self.document.len(), image)?.offset;
                let virtual_address =
                    image.and_then(|image| Some(image.unique_file_to_va(at).ok()?.get()));
                if !range.contains(at) {
                    return None;
                }
                Some((at.get() - range.offset.get(), kind, virtual_address, text))
            })
            .collect();
        // A comment comes before the name of the same byte, as in the alphabet.
        rows.sort();
        rows.into_iter()
            .map(|(offset, kind, address, text)| {
                let address = address.map_or_else(|| "-".to_owned(), |address| address.to_string());
                format!("{kind} {offset} {address} {text}\n")
            })
            .collect()
    }

    /// Keep the findings of an extension as names, comments and colors that
    /// belong to it, or remove them if they are there already. What the user or
    /// another extension wrote stays as it is. A finding without a label, which
    /// only a HEM module's colored range is, keeps its color over its range;
    /// other findings keep their label at their first byte.
    pub fn toggle_extension_findings(
        &mut self,
        owner: &str,
        revision: DocumentRevision,
        findings: Vec<ExtensionMark>,
    ) -> Result<KeptFindings, Error> {
        self.check_annotation_context()?;
        if findings.is_empty() && !self.annotations.has_owned(owner) {
            return Err(Error::Unavailable("This report has no findings to keep"));
        }
        let findings = self.bind_marks(owner, revision, findings)?.marks;
        self.annotations.toggle_owned(
            owner,
            findings.into_iter().filter_map(
                |ExtensionMark {
                     range,
                     label,
                     is_name,
                     color,
                 }| {
                    let value = match (label.is_empty(), color) {
                        (true, Some(color)) => AnnotationValue::Color(color.into()),
                        (true, None) => return None,
                        (false, _) if is_name => AnnotationValue::Name(label),
                        (false, _) => AnnotationValue::Comment(label),
                    };
                    Some((range, value))
                },
            ),
        )
    }

    pub fn persistent_bookmarks(&self) -> Option<&Bookmarks> {
        self.persist_bookmarks.then_some(&self.bookmarks)
    }

    /// Toggle persistence without changing the slots from this visit.
    pub fn set_bookmark_persistence(&mut self, enabled: bool) {
        self.persist_bookmarks = enabled;
    }

    pub fn restore_bookmarks(&mut self, bookmarks: Bookmarks) -> Result<(), Error> {
        self.check_annotation_context()?;
        if !bookmarks.validate(self.document.len()) {
            return Err(Error::Unavailable("Invalid saved bookmark slots"));
        }
        self.bookmarks = bookmarks;
        self.persist_bookmarks = true;
        Ok(())
    }

    pub(super) fn check_annotation_context(&self) -> Result<(), Error> {
        if self.is_editing() || self.document.is_dirty() {
            return Err(Error::EditingInProgress);
        }
        Ok(())
    }

    fn annotation_anchor(
        &mut self,
        domain: AnnotationDomain,
        use_block: bool,
    ) -> Result<AnnotationAnchor, Error> {
        self.check_annotation_context()?;
        let point = FileRange {
            offset: self.cursor,
            len: 1,
        };
        let range = if use_block {
            self.block_selection()
                .filter(|selection| !selection.is_marking)
                .map_or(point, |selection| selection.range)
        } else {
            point
        };
        if !range
            .end()
            .is_ok_and(|end| end.get() <= self.document.len())
        {
            return Err(Error::Unavailable(
                "Select a backed byte or a completed block",
            ));
        }
        if domain != AnnotationDomain::File {
            self.refresh_analysis();
        }
        AnnotationAnchor::at(range, domain, self.executable())
    }

    pub(super) fn set_annotation_text(
        &mut self,
        kind: TextAnnotation,
        domain: AnnotationDomain,
        text: &str,
        id: Option<u64>,
    ) -> Result<(), Error> {
        if text.is_empty() {
            return Err(Error::Unavailable("Enter text or use Delete in Names"));
        }
        let (anchor, value) = match id {
            Some(id) => {
                self.check_annotation_context()?;
                let entry = self.annotations.find(id)?;
                let same_kind = matches!(
                    (kind, &entry.value),
                    (TextAnnotation::Name, AnnotationValue::Name(_))
                        | (TextAnnotation::Comment, AnnotationValue::Comment(_))
                );
                if !same_kind {
                    return Err(Error::Unavailable("The annotation kind changed"));
                }
                (entry.anchor, text.to_owned())
            }
            None => (self.annotation_anchor(domain, false)?, text.to_owned()),
        };
        let value = match kind {
            TextAnnotation::Name => AnnotationValue::Name(value),
            TextAnnotation::Comment => AnnotationValue::Comment(value),
        };
        self.annotations.put(id, anchor, value)
    }

    pub(super) fn set_annotation_color(&mut self, color: SavedColor) -> Result<(), Error> {
        let anchor = self.annotation_anchor(AnnotationDomain::File, true)?;
        self.annotations
            .put(None, anchor, AnnotationValue::Color(color.canonical()))?;
        // Release only the completed selection that supplied the range.
        if self
            .block_selection()
            .is_some_and(|block| !block.is_marking)
        {
            self.block = None;
        }
        Ok(())
    }

    pub(super) fn retarget_annotation(&mut self, id: u64) -> Result<(), Error> {
        let entry = self.annotations.find(id)?;
        let value = entry.value.clone();
        let domain = entry.anchor.domain;
        let anchor = self.annotation_anchor(domain, matches!(value, AnnotationValue::Color(_)))?;
        self.annotations.put(Some(id), anchor, value)
    }

    pub(super) fn goto_annotation(&mut self, id: u64) -> Result<Effect, Error> {
        self.check_annotation_context()?;
        self.refresh_analysis();
        let offset = self
            .annotation_range(id)
            .ok_or(Error::Unavailable(
                "Stale annotation or inactive address domain",
            ))?
            .offset;
        self.dispatch(Command::GotoFileTarget(offset))
    }

    pub(super) fn next_color_mark(&mut self) -> Result<Effect, Error> {
        self.check_annotation_context()?;
        let offset = self
            .annotations
            .colors()
            .filter_map(|(anchor, _)| anchor.resolve(self.document.len(), None))
            .map(|range| range.offset)
            .min_by_key(|&offset| (offset <= self.cursor, offset))
            .ok_or(Error::Unavailable("No active color marks"))?;
        self.dispatch(Command::GotoFileTarget(offset))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::{AnnotationText, MarkColor};
    use crate::{
        BookmarkCommand, BookmarkMark, BookmarkViewport, Document, MemorySource, ViewMode,
    };

    fn tag(editor: &mut Editor<MemorySource>, offset: u64, domain: AnnotationDomain, name: &str) {
        editor
            .dispatch(Command::Goto(FileOffset::new(offset)))
            .unwrap();
        editor
            .dispatch(Command::SetAnnotationText {
                kind: TextAnnotation::Name,
                domain,
                text: AnnotationText::new(name).unwrap(),
                id: None,
            })
            .unwrap();
    }

    #[test]
    fn refusing_a_color_keeps_the_completed_block_and_previous_marks() {
        use crate::annotations::MAX_COLOR_MARKS;
        let mut editor = Editor::new(
            Document::new(MemorySource::new(vec![b'A'; MAX_COLOR_MARKS + 2])),
            false,
        );
        for offset in 0..MAX_COLOR_MARKS as u64 {
            editor
                .dispatch(Command::Goto(FileOffset::new(offset)))
                .unwrap();
            editor
                .dispatch(Command::SetAnnotationColor(MarkColor::Green.into()))
                .unwrap();
        }
        let before = editor.annotations().clone();
        editor
            .dispatch(Command::SelectFileBlock(FileRange {
                offset: FileOffset::new(MAX_COLOR_MARKS as u64),
                len: 2,
            }))
            .unwrap();
        let selection = editor.block_selection().unwrap();
        let cursor = editor.cursor();
        assert!(
            editor
                .dispatch(Command::SetAnnotationColor(MarkColor::Cyan.into()))
                .is_err()
        );
        assert_eq!(editor.block_selection(), Some(selection));
        assert_eq!(editor.annotations(), &before);
        assert_eq!(editor.cursor(), cursor);
    }

    #[test]
    fn annotation_rebase_uses_surviving_provenance_after_save_only() {
        let mut editor = Editor::new(
            Document::new(MemorySource::new(b"abcdefgh".to_vec())),
            false,
        );
        tag(&mut editor, 6, AnnotationDomain::File, "survivor");
        tag(&mut editor, 3, AnnotationDomain::File, "deleted");
        editor
            .dispatch(Command::SelectFileBlock(FileRange {
                offset: FileOffset::new(1),
                len: 2,
            }))
            .unwrap();
        editor
            .dispatch(Command::SetAnnotationColor(MarkColor::Cyan.into()))
            .unwrap();
        editor.dispatch(Command::Goto(FileOffset::new(6))).unwrap();
        editor.set_bookmark_persistence(true);
        editor
            .dispatch(Command::Bookmark(BookmarkCommand::Store(
                BookmarkViewport {
                    top: FileOffset::new(1),
                    column: 0,
                },
            )))
            .unwrap();

        editor.dispatch(Command::BeginEdit).unwrap();
        editor
            .document_mut()
            .insert(FileOffset::new(2), b"!")
            .unwrap();
        editor.document_mut().delete(FileOffset::new(4), 1).unwrap();
        assert!(editor.annotation_range(1).is_none());
        editor.dispatch(Command::Undo).unwrap();
        editor.dispatch(Command::Redo).unwrap();
        editor.dispatch(Command::DiscardEdit).unwrap();
        assert_eq!(editor.annotation_range(1).unwrap().offset.get(), 6);
        assert!(editor.annotation_range(2).is_some());
        assert_eq!(
            editor.annotation_color(FileOffset::new(2)),
            Some(MarkColor::Cyan.into())
        );
        assert_eq!(editor.bookmark_marks()[0], BookmarkMark::Current);

        editor.dispatch(Command::BeginEdit).unwrap();
        editor
            .document_mut()
            .insert(FileOffset::new(0), b"++")
            .unwrap();
        editor
            .document_mut()
            .insert(FileOffset::new(4), b"!")
            .unwrap();
        editor.document_mut().delete(FileOffset::new(6), 1).unwrap();
        editor.complete_save(MemorySource::new(b"++ab!cefgh".to_vec()));
        assert_eq!(editor.annotation_range(1).unwrap().offset.get(), 8);
        assert!(editor.annotations().entries()[1].anchor.stale);
        assert!(editor.annotations().entries()[2].anchor.stale);
        let effect = editor
            .dispatch(Command::Bookmark(BookmarkCommand::Select(1)))
            .unwrap();
        assert_eq!(
            effect,
            Effect::RestoreBookmark(BookmarkViewport {
                top: FileOffset::new(3),
                column: 0
            })
        );
        assert_eq!(editor.cursor().get(), 8);
    }

    #[test]
    fn bookmark_snapshot_round_trips_slots_and_viewport_for_each_view() {
        let mut editor = Editor::new(Document::new(MemorySource::new(vec![0x90; 100])), true);
        for (index, view) in [ViewMode::Text, ViewMode::Hex, ViewMode::Code]
            .into_iter()
            .enumerate()
        {
            editor.dispatch(Command::SetMode(view)).unwrap();
            editor
                .dispatch(Command::Goto(FileOffset::new(index as u64 + 2)))
                .unwrap();
            for _ in 0..8 {
                editor
                    .dispatch(Command::Bookmark(BookmarkCommand::Store(
                        BookmarkViewport {
                            top: FileOffset::new(1),
                            column: if view == ViewMode::Text { 9 } else { 0 },
                        },
                    )))
                    .unwrap();
            }
            editor
                .dispatch(Command::Bookmark(BookmarkCommand::Select(2)))
                .unwrap();
            editor
                .dispatch(Command::Bookmark(BookmarkCommand::Delete))
                .unwrap();
        }
        assert!(editor.persistent_bookmarks().is_none());
        editor.set_bookmark_persistence(true);
        let encoded = serde_json::to_vec(editor.persistent_bookmarks().unwrap()).unwrap();
        let restored: Bookmarks = serde_json::from_slice(&encoded).unwrap();
        let mut other = Editor::new(Document::new(MemorySource::new(vec![0x90; 100])), true);
        other.restore_bookmarks(restored).unwrap();
        for (index, view) in [ViewMode::Text, ViewMode::Hex, ViewMode::Code]
            .into_iter()
            .enumerate()
        {
            other.dispatch(Command::SetMode(view)).unwrap();
            assert_eq!(other.bookmark_marks()[1], BookmarkMark::Empty);
            assert_eq!(
                other
                    .dispatch(Command::Bookmark(BookmarkCommand::Select(8)))
                    .unwrap(),
                Effect::RestoreBookmark(BookmarkViewport {
                    top: FileOffset::new(1),
                    column: if view == ViewMode::Text { 9 } else { 0 },
                })
            );
            assert_eq!(other.cursor().get(), index as u64 + 2);
        }
    }
}
