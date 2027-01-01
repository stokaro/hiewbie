//! Page reference candidates without building a file-wide result index.

use std::collections::VecDeque;

use crate::analysis::Analysis;
use crate::references::{ReferenceHit, ReferenceQuery, ReferenceScan};
use crate::{ByteSource, Document, Error, FileOffset, SearchProgress};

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
    scan: ReferenceScan,
    start: ReferenceScan,
    rows: Vec<ReferenceHit>,
    history: VecDeque<ReferenceScan>,
    next: Option<(ReferenceScan, ReferenceHit)>,
    number: u64,
    progress: ReferenceListProgress,
    /// Why the extension that decodes the file ended the scan.
    failure: Option<Failure>,
}

#[derive(Debug)]
struct Failure {
    error: Error,
    text: String,
}

impl ReferenceList {
    pub(crate) fn new(query: ReferenceQuery, scan: ReferenceScan) -> Self {
        Self {
            query,
            start: scan.clone(),
            scan,
            rows: Vec::with_capacity(PAGE_SIZE),
            history: VecDeque::new(),
            next: None,
            number: 1,
            progress: ReferenceListProgress::Scanning,
            failure: None,
        }
    }

    /// The error of an extension's decoder that ended the scan.
    pub(crate) fn decoder_failure(&self) -> Option<&Error> {
        self.failure.as_ref().map(|failure| &failure.error)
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

    /// Why an exhausted list could not prove complete coverage.
    pub fn incomplete_reason(&self) -> Option<&str> {
        if let Some(failure) = &self.failure {
            return Some(&failure.text);
        }
        (self.progress == ReferenceListProgress::Incomplete).then_some(
            if self.query.arm_mappings_incomplete {
                if matches!(self.query.mode, crate::instructions::DecodeMode::Aarch64) {
                    "Incomplete AArch64 ELF mapping symbols"
                } else {
                    "Incomplete ARM ELF mapping symbols"
                }
            } else {
                "Incomplete relocation metadata"
            },
        )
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
        self.scan.is_current(analysis, document)
    }

    pub(crate) fn change_page(&mut self, backward: bool) -> bool {
        if backward {
            let Some(start) = self.history.pop_back() else {
                return false;
            };
            self.scan = start.clone();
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
            self.history
                .push_back(std::mem::replace(&mut self.start, start));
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
        let budget = if self.scan.arm_target_pending() {
            let Some(budget) = self.scan.prepare_arm_target(analysis, document, budget)? else {
                return Ok(ReferenceListProgress::Scanning);
            };
            self.query = self
                .scan
                .query(analysis, self.query.scope, self.query.domain);
            self.start = self.scan.clone();
            budget
        } else {
            budget
        };
        let checkpoint = self.scan.clone();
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
            Ok(
                SearchProgress::NotFound
                | SearchProgress::Counted(_)
                | SearchProgress::DifferentByteMiss { .. },
            ) => {
                self.progress = ReferenceListProgress::Complete;
            }
            Err(
                Error::ReferenceScanIncomplete
                | Error::ReferenceArmMappingsIncomplete
                | Error::ReferenceAarch64MappingsIncomplete,
            ) => self.progress = ReferenceListProgress::Incomplete,
            // The hits that the extension found before stay.
            Err(error @ Error::DecoderStopped { .. }) => {
                self.progress = ReferenceListProgress::Incomplete;
                self.failure = Some(Failure {
                    text: error.to_string(),
                    error,
                });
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
        finish_with_budget(editor, 13)
    }

    fn finish_with_budget(
        editor: &mut Editor<MemorySource>,
        budget: usize,
    ) -> ReferenceListProgress {
        for _ in 0..8192 {
            let progress = editor.step_reference_list(budget).unwrap();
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
    fn based_raw_indirect_slot_references_keep_both_scan_strides_and_return_state() {
        use crate::formats::VirtualAddress;
        use crate::instructions::DecodeMode;

        let slot = FileOffset::new(0x40);
        let target = FileOffset::new(0x58);
        for (mode, base, width, kind) in [
            (
                DecodeMode::X86_32,
                0x401000_u64,
                4,
                ReferenceKind::AbsoluteMemory,
            ),
            (
                DecodeMode::X86_64,
                0x1_0000_0000,
                8,
                ReferenceKind::PcRelative,
            ),
        ] {
            let mut bytes = vec![0x90; 0x60];
            for (at, opcode) in [(0, 0xff), (0x10, 0xff), (0x20, 0x8b), (0x31, 0xff)] {
                bytes[at..at + 2].copy_from_slice(&[opcode, 0x15]);
                let operand = match mode {
                    DecodeMode::X86_32 => (base + slot.get()) as u32,
                    _ => (slot.get() as i32 - at as i32 - 6) as u32,
                };
                bytes[at + 2..at + 6].copy_from_slice(&operand.to_le_bytes());
            }
            bytes[0x30] = 0x64; // FS segment state is unknown in the aligned scan.
            bytes[0x40..0x40 + width]
                .copy_from_slice(&(base + target.get()).to_le_bytes()[..width]);
            bytes[0x58] = 0xc3;
            for (bytewise, expected) in [(false, &[0, 0x10][..]), (true, &[0, 0x10, 0x31][..])] {
                let mut editor =
                    Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
                editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
                editor
                    .dispatch(Command::SetRawBase(VirtualAddress::new(base)))
                    .unwrap();
                if bytewise {
                    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
                    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
                }
                editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
                editor.dispatch(Command::Goto(slot)).unwrap();
                editor
                    .dispatch(Command::OpenReferenceList {
                        scope: None,
                        raw_pointers: None,
                    })
                    .unwrap();
                assert_eq!(
                    finish_with_budget(&mut editor, 3),
                    ReferenceListProgress::Complete
                );
                let list = editor.reference_list().unwrap();
                assert!(list.query().classes().contains("indirect slot"));
                assert_eq!(list.query().bytewise, bytewise);
                assert_eq!(list.hits().len(), expected.len());
                for (hit, &at) in list.hits().iter().zip(expected) {
                    assert_eq!(hit.source.offset, FileOffset::new(at as u64));
                    assert_eq!(hit.kind, kind);
                    assert_eq!(hit.destination.get(), base + slot.get());
                    assert_eq!(hit.bytes(), &bytes[at..at + 6]);
                }
                let selected = *list.hits().last().unwrap();
                editor
                    .dispatch(Command::FollowReferenceHit(expected.len() - 1))
                    .unwrap();
                assert_eq!(editor.mode(), ViewMode::Code);
                assert_eq!(editor.cursor(), selected.source.offset);
                editor.dispatch(Command::ReturnNavigation).unwrap();
                assert_eq!(editor.mode(), ViewMode::Hex);
                assert_eq!(editor.cursor(), slot);
                assert_eq!(
                    editor.reference_list().unwrap().hits().last(),
                    Some(&selected)
                );

                editor.dispatch(Command::FindReferences).unwrap();
                for expected in expected
                    .iter()
                    .map(|&at| SearchProgress::Found(FileOffset::new(at as u64)))
                    .chain([SearchProgress::NotFound])
                {
                    let result = (0..64)
                        .find_map(|_| match editor.step_search(3).unwrap() {
                            Some(SearchProgress::Pending { .. }) => None,
                            terminal => Some(terminal),
                        })
                        .expect("slot reference scan terminates");
                    assert_eq!(result, Some(expected));
                    if matches!(expected, SearchProgress::Found(_)) {
                        editor.dispatch(Command::NextReference).unwrap();
                    }
                }

                editor.dispatch(Command::Goto(target)).unwrap();
                editor
                    .dispatch(Command::OpenReferenceList {
                        scope: None,
                        raw_pointers: None,
                    })
                    .unwrap();
                assert_eq!(finish(&mut editor), ReferenceListProgress::Complete);
                let hits = editor.reference_list().unwrap().hits();
                assert_eq!(hits.len(), expected.len());
                for (hit, &at) in hits.iter().zip(expected) {
                    assert_eq!(hit.source.offset, FileOffset::new(at as u64));
                    assert_eq!(hit.kind, ReferenceKind::Branch);
                    assert_eq!(hit.destination.get(), base + target.get());
                    assert_eq!(hit.bytes(), &bytes[at..at + 6]);
                }
                assert_eq!(editor.cursor(), target);
                assert!(!editor.document().is_dirty());
            }
        }
    }

    #[test]
    fn indirect_reference_steps_bound_pointer_reads_and_keep_result_order() {
        use crate::formats::VirtualAddress;
        use crate::instructions::DecodeMode;
        use crate::{MAX_READ_BYTES, SearchProgress};

        const BASE: u64 = 0x1_0000_0000;
        const POINTERS: usize = 0x11000;
        const CALLS: usize = 512;
        const TARGET: FileOffset = FileOffset::new(0x1200);
        const DATA: FileOffset = FileOffset::new(0x1000);
        const HIT: FileOffset = FileOffset::new(((CALLS - 1) * 6) as u64);
        const FIRST_STEP: FileOffset = FileOffset::new(256 * 6);

        struct Source {
            memory: MemorySource,
            pointer_reads: usize,
        }
        impl ByteSource for Source {
            fn len(&self) -> u64 {
                self.memory.len()
            }

            fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
                if offset.get() >= POINTERS as u64 && out.len() == 8 {
                    self.pointer_reads += 1;
                }
                self.memory.read_at(offset, out)
            }
        }

        let mut bytes = vec![0x90; POINTERS + CALLS * 8];
        for index in 0..CALLS {
            let at = index * 6;
            let slot = POINTERS + 8 * index;
            bytes[at..at + 2].copy_from_slice(&[0xff, 0x25]);
            bytes[at + 2..at + 6].copy_from_slice(&((slot - at - 6) as u32).to_le_bytes());
            let destination = if index + 1 == CALLS {
                TARGET.get()
            } else {
                TARGET.get() + 1
            };
            bytes[slot..slot + 8].copy_from_slice(&(BASE + destination).to_le_bytes());
        }
        bytes[DATA.get() as usize..DATA.get() as usize + 8]
            .copy_from_slice(&(BASE + TARGET.get()).to_le_bytes());

        let mut editor = Editor::new(
            Document::new(Source {
                memory: MemorySource::new(bytes),
                pointer_reads: 0,
            }),
            true,
        );
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
            .unwrap();
        editor
            .dispatch(Command::SetRawBase(VirtualAddress::new(BASE)))
            .unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor.dispatch(Command::Goto(TARGET)).unwrap();

        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            editor.step_search(MAX_READ_BYTES).unwrap(),
            Some(SearchProgress::Pending { next: FIRST_STEP }),
        );
        assert_eq!(editor.document().source().pointer_reads, 256);
        editor.cancel_search();
        assert!(!editor.is_searching());
        assert_eq!(editor.cursor(), TARGET);

        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: Some(true),
            })
            .unwrap();
        assert_eq!(
            editor.step_reference_list(MAX_READ_BYTES).unwrap(),
            ReferenceListProgress::Scanning
        );
        let list = editor.reference_list().unwrap();
        assert_eq!(list.position(), FIRST_STEP);
        assert!(list.hits().is_empty());
        assert_eq!(editor.document().source().pointer_reads, 512);

        assert_eq!(
            editor.step_reference_list(MAX_READ_BYTES).unwrap(),
            ReferenceListProgress::Scanning
        );
        let list = editor.reference_list().unwrap();
        assert_eq!(
            (list.hits()[0].source.offset, list.hits()[0].kind),
            (HIT, ReferenceKind::Branch)
        );
        assert_eq!(editor.document().source().pointer_reads, 768);

        assert_eq!(
            editor.step_reference_list(MAX_READ_BYTES).unwrap(),
            ReferenceListProgress::Scanning
        );
        let list = editor.reference_list().unwrap();
        assert_eq!(
            (list.hits()[1].source.offset, list.hits()[1].kind),
            (DATA, ReferenceKind::RawPointer)
        );
        assert_eq!(editor.document().source().pointer_reads, 768);
        assert_eq!(editor.cursor(), TARGET);
        assert!(!editor.document().is_dirty());
    }

    #[test]
    fn based_raw_indirect_references_require_the_full_slot_to_fit() {
        use crate::formats::VirtualAddress;
        use crate::instructions::DecodeMode;

        for (base, size, offset) in [(0x401000_u32, 0x21, 0x20_u32), (0xffff_ffe0, 0x28, 0x1e)] {
            let mut bytes = vec![0x90; size];
            bytes[..2].copy_from_slice(&[0xff, 0x25]);
            bytes[2..6].copy_from_slice(&(base + offset).to_le_bytes());
            let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
            editor
                .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
                .unwrap();
            editor
                .dispatch(Command::SetRawBase(VirtualAddress::new(u64::from(base))))
                .unwrap();
            editor
                .dispatch(Command::Goto(FileOffset::new(u64::from(offset))))
                .unwrap();
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: None,
                    raw_pointers: None,
                })
                .unwrap();
            assert_eq!(finish(&mut editor), ReferenceListProgress::Complete);
            assert!(editor.reference_list().unwrap().hits().is_empty());
        }
    }

    #[test]
    fn overlapping_instruction_and_relocation_hits_cross_the_page_boundary() {
        use crate::formats::{FileRange, VirtualAddress};
        use crate::pe_directory_fixture::overlapping_reference_sample;

        let target = FileOffset::new(0x3f0);
        let literal = FileOffset::new(0x33b);
        let slot = FileOffset::new(0x33c);
        let record = FileRange {
            offset: FileOffset::new(0x408),
            len: 2,
        };
        for budget in [1, 3, 17, 4096] {
            for bytewise in [false, true] {
                let mut editor = Editor::new(
                    Document::new(MemorySource::new(overlapping_reference_sample())),
                    false,
                );
                if bytewise {
                    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
                    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
                    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
                }
                editor.dispatch(Command::Goto(target)).unwrap();
                editor
                    .dispatch(Command::OpenReferenceList {
                        scope: None,
                        raw_pointers: None,
                    })
                    .unwrap();
                assert_eq!(
                    finish_with_budget(&mut editor, budget),
                    ReferenceListProgress::More,
                    "budget {budget}, bytewise {bytewise}"
                );
                let first = editor.reference_list().unwrap();
                assert_eq!(first.hits().len(), PAGE_SIZE);
                let last = first.hits().last().unwrap();
                assert_eq!(last.source.offset, literal);
                assert_eq!(last.kind, ReferenceKind::AddressLiteral);
                assert_eq!(last.bytes(), &[0xb8, 0xf0, 0x11, 0x40, 0]);
                assert_eq!(editor.cursor(), target);

                editor
                    .dispatch(Command::ChangeReferencePage(false))
                    .unwrap();
                assert_eq!(
                    finish_with_budget(&mut editor, budget),
                    ReferenceListProgress::Complete
                );
                let page = editor.reference_list().unwrap();
                assert_eq!(page.page(), 2);
                assert_eq!(page.hits().len(), 1);
                let hit = page.hits()[0];
                assert_eq!(hit.source.offset, slot);
                assert_eq!(hit.kind, ReferenceKind::Relocation { record });
                assert_eq!(hit.destination, VirtualAddress::new(0x4011f0));
                assert_eq!(hit.bytes(), &0x4011f0u32.to_le_bytes());
                editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
                assert_eq!(editor.mode(), ViewMode::Hex);
                assert_eq!(editor.cursor(), slot);
                editor.dispatch(Command::ReturnNavigation).unwrap();
                assert_eq!(editor.cursor(), target);
                assert_eq!(editor.reference_list().unwrap().hits(), &[hit]);

                editor.dispatch(Command::ChangeReferencePage(true)).unwrap();
                assert_eq!(
                    finish_with_budget(&mut editor, budget),
                    ReferenceListProgress::More
                );
                let page = editor.reference_list().unwrap();
                assert_eq!(page.hits().last().unwrap().source.offset, literal);
                assert!(!editor.document().is_dirty());
            }
        }
    }

    #[test]
    fn a_code_reference_starting_inside_an_earlier_relocation_remains_visible() {
        use crate::formats::{FileRange, VirtualAddress};
        use crate::pe_directory_fixture::code_inside_relocation_sample;

        let target = FileOffset::new(0x304);
        let slot = FileOffset::new(0x300);
        let branch = FileOffset::new(0x302);
        let record = FileRange {
            offset: FileOffset::new(0x408),
            len: 2,
        };
        for budget in [1, 3, 17, 4096] {
            for bytewise in [false, true] {
                let mut editor = Editor::new(
                    Document::new(MemorySource::new(code_inside_relocation_sample())),
                    false,
                );
                if bytewise {
                    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
                    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
                }
                editor
                    .dispatch(Command::SelectFileBlock(FileRange {
                        offset: FileOffset::new(0x2f0),
                        len: 0x15,
                    }))
                    .unwrap();
                editor.dispatch(Command::Goto(target)).unwrap();
                editor
                    .dispatch(Command::OpenReferenceList {
                        scope: Some(ReferenceScope::Selection),
                        raw_pointers: None,
                    })
                    .unwrap();
                assert_eq!(
                    finish_with_budget(&mut editor, budget),
                    ReferenceListProgress::Complete
                );
                let hits = editor.reference_list().unwrap().hits();
                assert_eq!(
                    hits.len(),
                    2,
                    "budget {budget}, bytewise {bytewise}: {hits:?}"
                );
                assert_eq!(hits[0].source.offset, slot);
                assert_eq!(hits[0].bytes(), &[0x04, 0x11, 0xeb, 0]);
                assert_eq!(hits[0].kind, ReferenceKind::Relocation { record });
                assert_eq!(hits[1].source.offset, branch);
                assert_eq!(hits[1].bytes(), &[0xeb, 0]);
                assert_eq!(hits[1].kind, ReferenceKind::Branch);
                assert!(
                    hits.iter()
                        .all(|hit| hit.destination == VirtualAddress::new(0xeb1104))
                );
                editor.dispatch(Command::FollowReferenceHit(1)).unwrap();
                assert_eq!(editor.mode(), ViewMode::Code);
                assert_eq!(editor.cursor(), branch);
                editor.dispatch(Command::ReturnNavigation).unwrap();
                assert_eq!(editor.cursor(), target);
                assert_eq!(editor.reference_list().unwrap().hits().len(), 2);
                assert!(!editor.document().is_dirty());
            }
        }
    }

    #[test]
    fn a_coincident_raw_pointer_does_not_hide_the_next_pointer() {
        use crate::formats::VirtualAddress;
        use crate::instructions::DecodeMode;

        let start = 0x1700;
        let mut bytes = vec![0x90; start + 4];
        // JMP at 17e6h targets e9h. The same bytes include two naturally
        // aligned words e9h at file offsets 1700h and 1702h.
        bytes[start..].copy_from_slice(&[0xe9, 0x00, 0xe9, 0x00]);
        for budget in [1, 13, 4096] {
            let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
            editor
                .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)))
                .unwrap();
            editor
                .dispatch(Command::SetRawBase(VirtualAddress::new(0xe6)))
                .unwrap();
            let target = FileOffset::new(3);
            editor.dispatch(Command::Goto(target)).unwrap();
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: None,
                    raw_pointers: Some(true),
                })
                .unwrap();
            assert_eq!(
                finish_with_budget(&mut editor, budget),
                ReferenceListProgress::Complete
            );
            let hits = editor.reference_list().unwrap().hits();
            assert_eq!(hits.len(), 2, "budget {budget}: {hits:?}");
            assert_eq!(hits[0].kind, ReferenceKind::Branch);
            assert_eq!(hits[0].source.offset, FileOffset::new(start as u64));
            assert_eq!(hits[0].bytes(), &[0xe9, 0, 0xe9]);
            assert_eq!(hits[1].kind, ReferenceKind::RawPointer);
            assert_eq!(hits[1].source.offset, FileOffset::new(start as u64 + 2));
            assert_eq!(hits[1].bytes(), &[0xe9, 0]);
            assert_eq!(editor.cursor(), target);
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
