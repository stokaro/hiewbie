//! Page reference candidates without building a file-wide result index.

use std::collections::VecDeque;

use crate::analysis::Analysis;
use crate::references::{ReferenceHit, ReferenceQuery, ReferenceScan};
use crate::{ByteSource, Document, DocumentRevision, Error, FileOffset, SearchProgress};

const PAGE_SIZE: usize = 64;
const PAGE_HISTORY: usize = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReferenceListProgress {
    Scanning,
    More,
    Complete,
    Incomplete,
}

/// A page belongs to one exact query and document revision. Earlier pages are
/// reconstructed from scan checkpoints rather than retained as result rows.
#[derive(Debug)]
pub struct ReferenceList {
    query: ReferenceQuery,
    revision: DocumentRevision,
    scan: ReferenceScan,
    start: ReferenceScan,
    rows: Vec<ReferenceHit>,
    history: VecDeque<ReferenceScan>,
    next: Option<(ReferenceScan, ReferenceHit)>,
    number: u64,
    progress: ReferenceListProgress,
}

impl ReferenceList {
    pub(crate) fn new(
        query: ReferenceQuery,
        scan: ReferenceScan,
        revision: DocumentRevision,
    ) -> Self {
        Self {
            query,
            revision,
            scan,
            start: scan,
            rows: Vec::with_capacity(PAGE_SIZE),
            history: VecDeque::new(),
            next: None,
            number: 1,
            progress: ReferenceListProgress::Scanning,
        }
    }

    pub const fn query(&self) -> ReferenceQuery {
        self.query
    }

    pub fn hits(&self) -> &[ReferenceHit] {
        &self.rows
    }

    pub const fn page(&self) -> u64 {
        self.number
    }

    pub const fn progress(&self) -> ReferenceListProgress {
        self.progress
    }

    pub fn has_previous_page(&self) -> bool {
        !self.history.is_empty()
    }

    pub const fn position(&self) -> FileOffset {
        self.scan.position()
    }

    pub(crate) fn is_current<S: ByteSource>(
        &self,
        analysis: &Analysis,
        document: &Document<S>,
    ) -> bool {
        self.revision.matches(document) && self.scan.is_current(analysis, document.generation())
    }

    pub(crate) fn change_page(&mut self, backward: bool) -> bool {
        if backward {
            let Some(start) = self.history.pop_back() else {
                return false;
            };
            self.scan = start;
            self.start = start;
            self.number -= 1;
            self.next = None;
            self.rows.clear();
        } else {
            let Some((start, hit)) = self.next.take() else {
                return false;
            };
            if self.history.len() == PAGE_HISTORY {
                self.history.pop_front();
            }
            self.history.push_back(self.start);
            self.start = start;
            self.number += 1;
            self.rows.clear();
            self.rows.push(hit);
        }
        self.progress = ReferenceListProgress::Scanning;
        true
    }

    pub(crate) fn step<S: ByteSource>(
        &mut self,
        analysis: &Analysis,
        document: &mut Document<S>,
        budget: usize,
    ) -> Result<ReferenceListProgress, Error> {
        if self.progress != ReferenceListProgress::Scanning {
            return Ok(self.progress);
        }
        let checkpoint = self.scan;
        match self.scan.step(analysis, document, budget) {
            Ok(SearchProgress::Found(_)) => {
                let hit = self
                    .scan
                    .hit
                    .ok_or(Error::Unavailable("Reference source bytes are unavailable"))?;
                if self.rows.len() == PAGE_SIZE {
                    self.next = Some((checkpoint, hit));
                    self.progress = ReferenceListProgress::More;
                } else {
                    self.rows.push(hit);
                }
            }
            Ok(SearchProgress::Pending { .. }) => {}
            Ok(SearchProgress::NotFound | SearchProgress::DifferentByteMiss { .. }) => {
                self.progress = ReferenceListProgress::Complete;
            }
            Err(Error::ReferenceScanIncomplete) => {
                self.progress = ReferenceListProgress::Incomplete
            }
            Err(error) => return Err(error),
        }
        Ok(self.progress)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, json};

    use super::*;
    use crate::{
        Command, Editor, Effect, MemorySource, ReferenceDomain, ReferenceKind, ReferenceScope,
        ViewMode,
    };

    fn specimen(count: usize) -> Editor<MemorySource> {
        let target = count * 5 + 16;
        let mut bytes = vec![0x90; target + 1];
        for at in (0..5 * count).step_by(5) {
            bytes[at] = 0xe9;
            bytes[at + 1..at + 5].copy_from_slice(&((target - at - 5) as i32).to_le_bytes());
        }
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor
            .dispatch(Command::Goto(FileOffset::new(target as u64)))
            .unwrap();
        editor
    }

    fn finish(editor: &mut Editor<MemorySource>) -> ReferenceListProgress {
        for _ in 0..2048 {
            let progress = editor.step_reference_list(13).unwrap();
            if progress != ReferenceListProgress::Scanning {
                return progress;
            }
        }
        panic!("reference page did not complete");
    }

    #[test]
    fn reference_list_named_commands_page_without_moving_and_rebuild_previous_rows() {
        let mut editor = specimen(PAGE_SIZE + 1);
        let cursor = editor.cursor();
        assert_eq!(
            editor
                .dispatch_named("analysis.reference-list", &Map::new())
                .unwrap(),
            Effect::OpenReferenceList,
        );
        assert_eq!(finish(&mut editor), ReferenceListProgress::More);
        let first = editor.reference_list().unwrap();
        assert_eq!(first.query().domain, ReferenceDomain::Raw);
        assert_eq!(first.query().destination.get(), cursor.get());
        assert_eq!(first.hits().len(), PAGE_SIZE);
        assert!(
            first
                .hits()
                .iter()
                .all(|hit| hit.kind == ReferenceKind::Branch && hit.bytes().len() == 5)
        );
        assert_eq!(editor.cursor(), cursor);
        let rows = first.hits().to_vec();

        editor
            .dispatch_named(
                "analysis.reference-page",
                json!({"backward": false}).as_object().unwrap(),
            )
            .unwrap();
        assert_eq!(finish(&mut editor), ReferenceListProgress::Complete);
        let list = editor.reference_list().unwrap();
        assert_eq!(list.page(), 2);
        assert_eq!(list.hits().len(), 1);
        let last = list.hits()[0].source.offset;
        editor
            .dispatch_named(
                "navigate.reference-hit",
                json!({"index": 0}).as_object().unwrap(),
            )
            .unwrap();
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(editor.cursor(), last);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.mode(), ViewMode::Hex);
        assert_eq!(editor.cursor(), cursor);

        editor.dispatch(Command::ChangeReferencePage(true)).unwrap();
        assert_eq!(finish(&mut editor), ReferenceListProgress::More);
        assert_eq!(editor.reference_list().unwrap().hits(), rows);
        assert!(!editor.document().is_dirty());
    }

    #[test]
    fn reference_list_scan_scope_excludes_a_cross_boundary_instruction() {
        let mut editor = specimen(3);
        let target = editor.cursor();
        editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
        editor.dispatch(Command::Goto(FileOffset::new(7))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
        editor.dispatch(Command::Goto(target)).unwrap();
        editor
            .dispatch(Command::OpenReferenceList {
                scope: Some(ReferenceScope::Selection),
                raw_pointers: None,
            })
            .unwrap();
        assert_eq!(finish(&mut editor), ReferenceListProgress::Complete);
        let list = editor.reference_list().unwrap();
        assert_eq!(list.query().range.len, 8);
        assert_eq!(list.hits().len(), 1);
        assert_eq!(list.hits()[0].source.offset, FileOffset::new(0));
        assert!(
            editor
                .dispatch(Command::ChangeReferencePage(false))
                .is_err()
        );

        editor.dispatch(Command::CloseReferenceList).unwrap();
        assert!(editor.reference_list().is_none());
        assert_eq!(editor.cursor(), target);
    }

    #[test]
    fn reference_list_does_not_expose_rows_after_edit_or_interpretation_change() {
        let mut editor = specimen(2);
        editor
            .dispatch(Command::SetDecodeMode(Some(
                crate::instructions::DecodeMode::X86_32,
            )))
            .unwrap();
        let cursor = editor.cursor();
        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: None,
            })
            .unwrap();
        assert_eq!(finish(&mut editor), ReferenceListProgress::Complete);
        editor
            .dispatch(Command::SetRawBase(crate::formats::VirtualAddress::new(
                0x1000,
            )))
            .unwrap();
        assert!(editor.reference_list().is_none());
        assert!(editor.dispatch(Command::FollowReferenceHit(0)).is_err());
        assert_eq!(editor.cursor(), cursor);

        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: None,
            })
            .unwrap();
        editor.step_reference_list(64).unwrap();
        editor
            .document_mut()
            .overwrite(FileOffset::new(0), &[0x90])
            .unwrap();
        assert!(editor.reference_list().is_none());
        assert!(editor.step_reference_list(64).is_err());
        assert_eq!(editor.cursor(), cursor);
    }

    #[test]
    fn raw_pointer_candidates_are_opt_in_and_respect_the_search_stride() {
        let target = FileOffset::new(0x40);
        let mut bytes = vec![0x90; 0x41];
        for at in [0, 5] {
            bytes[at..at + 4].copy_from_slice(&0x40u32.to_le_bytes());
        }
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.dispatch(Command::Goto(target)).unwrap();
        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: None,
            })
            .unwrap();
        assert_eq!(finish(&mut editor), ReferenceListProgress::Complete);
        assert!(editor.reference_list().unwrap().hits().is_empty());
        for bytewise in [false, true] {
            if bytewise {
                editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
                editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
            }
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: None,
                    raw_pointers: Some(true),
                })
                .unwrap();
            assert_eq!(finish(&mut editor), ReferenceListProgress::Complete);
            let page = editor.reference_list().unwrap();
            assert_eq!(page.query().bytewise, bytewise);
            assert_eq!(page.hits().len(), if bytewise { 2 } else { 1 });
            for (hit, at) in page.hits().iter().zip([0, 5]) {
                assert_eq!(hit.source.offset, FileOffset::new(at));
                assert_eq!(hit.bytes(), &0x40u32.to_le_bytes());
                assert_eq!(hit.kind, ReferenceKind::RawPointer);
            }
            if bytewise {
                editor.dispatch(Command::FollowReferenceHit(1)).unwrap();
                assert_eq!(editor.mode(), ViewMode::Hex);
                assert_eq!(editor.cursor(), FileOffset::new(5));
            }
        }
    }

    #[test]
    fn reference_list_reports_incomplete_without_fabricating_a_next_page() {
        let mut bytes = crate::pe_directory_fixture::sample(0x14c);
        crate::pe_directory_fixture::dword(&mut bytes, 0x404, 7);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor
            .dispatch(Command::Goto(FileOffset::new(0x2a0)))
            .unwrap();
        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: None,
            })
            .unwrap();
        assert_eq!(finish(&mut editor), ReferenceListProgress::Incomplete);
        assert!(editor.reference_list().unwrap().hits().is_empty());
        assert!(
            editor
                .dispatch(Command::ChangeReferencePage(false))
                .is_err()
        );
    }
}
