use std::{cell::Cell, io, mem::size_of, rc::Rc};

use crate::extensions::{AnalysisManifest, Descriptor, Edited, ProposedEdit};
use crate::*;

mod instruction_masks;

fn offset(value: u64) -> FileOffset {
    FileOffset::new(value)
}

fn memory(bytes: &[u8]) -> Document<MemorySource> {
    Document::new(MemorySource::new(bytes.to_vec()))
}

fn logical<S: ByteSource>(document: &mut Document<S>) -> Vec<u8> {
    let mut bytes = vec![0; document.len() as usize];
    let mut start = 0;
    while start < bytes.len() {
        let end = (start + MAX_READ_BYTES).min(bytes.len());
        let read = document
            .read_at(offset(start as u64), &mut bytes[start..end])
            .unwrap();
        assert_eq!(read, end - start);
        start = end;
    }
    bytes
}

#[test]
fn bookmarks_fill_the_first_free_slot_without_replacing_or_renumbering() {
    use BookmarkCommand::*;
    use BookmarkMark::*;

    let mut editor = Editor::new(memory(&[0xA5; 64]), false);
    let viewport = BookmarkViewport {
        top: offset(1),
        column: 0,
    };
    for index in 0..BOOKMARK_SLOTS {
        editor
            .dispatch(Command::Goto(offset(index as u64 + 1)))
            .unwrap();
        editor.dispatch(Command::Bookmark(Store(viewport))).unwrap();
    }
    editor.dispatch(Command::Goto(offset(61))).unwrap();
    editor.dispatch(Command::Bookmark(Store(viewport))).unwrap();
    assert_eq!(editor.cursor(), offset(61));
    assert_eq!(editor.bookmark_marks()[7], Current);
    assert_eq!(
        editor.dispatch(Command::Bookmark(Recall)).unwrap(),
        Effect::RestoreBookmark(viewport)
    );
    assert_eq!(editor.cursor(), offset(8));
    editor.dispatch(Command::Bookmark(Select(2))).unwrap();
    assert_eq!(editor.cursor(), offset(2));

    editor.dispatch(Command::Bookmark(Delete)).unwrap();
    editor.dispatch(Command::Goto(offset(32))).unwrap();
    for action in [Recall, Select(2), Select(0), Select(9)] {
        assert_eq!(
            editor.dispatch(Command::Bookmark(action)).unwrap(),
            Effect::None
        );
        assert_eq!(editor.cursor(), offset(32));
    }
    assert_eq!(editor.bookmark_marks()[1], Empty);
    assert_eq!(editor.bookmark_marks()[2], Stored);

    editor.dispatch(Command::Bookmark(Store(viewport))).unwrap();
    assert_eq!(editor.bookmark_marks()[1], Current);
    editor.dispatch(Command::Bookmark(Select(3))).unwrap();
    assert_eq!(editor.cursor(), offset(3));
    editor.dispatch(Command::Bookmark(Select(2))).unwrap();
    assert_eq!(editor.cursor(), offset(32));
    assert_eq!(logical(editor.document_mut()), [0xA5; 64]);
    assert!(!editor.document().is_dirty());
}

#[test]
fn bookmark_recall_is_per_view_clear_is_global_and_edits_are_guarded() {
    use BookmarkCommand::*;
    use BookmarkMark::*;

    let viewport = BookmarkViewport::default();
    let mut editor = Editor::new(memory(b"0123456789"), false);
    let views = [(ViewMode::Hex, 2), (ViewMode::Text, 4), (ViewMode::Code, 6)];
    for (mode, position) in views {
        editor.dispatch(Command::SetMode(mode)).unwrap();
        assert_eq!(editor.bookmark_marks(), [Empty; BOOKMARK_SLOTS]);
        editor.dispatch(Command::Goto(offset(position))).unwrap();
        editor.dispatch(Command::Bookmark(Store(viewport))).unwrap();
    }
    for (mode, position) in views {
        editor.dispatch(Command::SetMode(mode)).unwrap();
        editor.dispatch(Command::Goto(offset(0))).unwrap();
        editor.dispatch(Command::Bookmark(Select(1))).unwrap();
        assert_eq!(editor.cursor(), offset(position));
        assert_eq!(editor.mode(), mode);
    }

    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(b'Z')).unwrap();
    for action in [Store(viewport), Recall, Select(1), Delete, Clear] {
        let command = Command::Bookmark(action);
        assert!(matches!(
            editor.dispatch(command),
            Err(Error::EditingInProgress)
        ));
    }
    assert!(editor.is_editing());
    assert!(editor.document().is_dirty());
    assert_eq!(logical(editor.document_mut()), b"012345Z789");
    editor.dispatch(Command::DiscardEdit).unwrap();
    editor.dispatch(Command::Bookmark(Clear)).unwrap();
    for (mode, _) in views {
        editor.dispatch(Command::SetMode(mode)).unwrap();
        assert_eq!(editor.bookmark_marks(), [Empty; BOOKMARK_SLOTS]);
    }
    assert_eq!(logical(editor.document_mut()), b"0123456789");
}

#[test]
fn code_bookmarks_restore_decoder_mode_without_changing_the_raw_base() {
    use instructions::DecodeMode;

    let mut editor = Editor::new(memory(&[0x90; 64]), true);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
        .unwrap();
    editor.dispatch(Command::Goto(offset(7))).unwrap();
    editor
        .dispatch(Command::Bookmark(BookmarkCommand::Store(
            BookmarkViewport::default(),
        )))
        .unwrap();
    editor
        .dispatch(Command::SetRawBase(formats::VirtualAddress::new(0x8000)))
        .unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
        .unwrap();
    editor.dispatch(Command::Goto(offset(16))).unwrap();
    editor
        .dispatch(Command::Bookmark(BookmarkCommand::Recall))
        .unwrap();

    assert_eq!(editor.cursor(), offset(7));
    assert_eq!(editor.decode_mode_override(), Some(DecodeMode::X86_32));
    assert_eq!(editor.decode_context().base.get(), 0x8000);
    assert!(editor.is_read_only());
    assert_eq!(logical(editor.document_mut()), [0x90; 64]);
}

#[test]
fn overlay_reads_patches_and_original_bytes_are_exact() {
    let mut document = memory(b"0123456789");
    document.overwrite(offset(2), b"AB").unwrap();
    document.overwrite(offset(4), b"C").unwrap();
    document.overwrite(offset(8), b"Z").unwrap();
    assert_eq!(logical(&mut document), b"01ABC567Z9");
    assert_eq!(document.source().as_slice(), b"0123456789");
    assert!(document.is_dirty());
    assert_eq!(
        document.patches().unwrap(),
        vec![
            Patch {
                offset: offset(2),
                bytes: b"ABC".to_vec()
            },
            Patch {
                offset: offset(8),
                bytes: b"Z".to_vec()
            },
        ]
    );
}

#[test]
fn overlapping_overwrites_undo_redo_and_discard_restore_exact_states() {
    let mut document = memory(b"abcdef");
    document.overwrite(offset(1), b"XYZ").unwrap();
    document.overwrite(offset(2), b"12").unwrap();
    assert_eq!(logical(&mut document), b"aX12ef");
    assert!(document.undo().unwrap());
    assert_eq!(logical(&mut document), b"aXYZef");
    assert!(document.undo().unwrap());
    assert_eq!(logical(&mut document), b"abcdef");
    assert!(!document.is_dirty());
    assert!(!document.undo().unwrap());
    assert!(document.redo().unwrap());
    assert_eq!(logical(&mut document), b"aXYZef");
    assert!(document.redo().unwrap());
    assert_eq!(logical(&mut document), b"aX12ef");
    assert!(!document.redo().unwrap());
    document.discard();
    assert_eq!(logical(&mut document), b"abcdef");
    assert!(!document.is_dirty());
    assert!(!document.undo().unwrap());
    assert!(!document.redo().unwrap());
}

#[test]
fn restoring_source_values_removes_dirty_bytes_and_remains_undoable() {
    let mut document = memory(b"abc");
    document.overwrite(offset(1), b"X").unwrap();
    document.overwrite(offset(1), b"b").unwrap();
    assert!(!document.is_dirty());
    assert!(document.patches().unwrap().is_empty());
    assert_eq!(logical(&mut document), b"abc");
    document.undo().unwrap();
    assert_eq!(logical(&mut document), b"aXc");
    document.redo().unwrap();
    assert_eq!(logical(&mut document), b"abc");
}

#[test]
fn byte_restore_uses_the_source_value_and_has_independent_undo_history() {
    let mut editor = Editor::new(memory(&[0x11, 0x22, 0x33]), false);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(0xAA)).unwrap();
    editor.dispatch(Command::Goto(offset(0))).unwrap();
    editor.dispatch(Command::WriteByte(0xBB)).unwrap();
    editor.dispatch(Command::WriteByte(0xCC)).unwrap();
    editor.dispatch(Command::Goto(offset(0))).unwrap();
    editor.dispatch(Command::RestoreByte).unwrap();
    assert_eq!(logical(editor.document_mut()), [0x11, 0xCC, 0x33]);
    assert_eq!(editor.cursor(), offset(0));
    assert!(editor.is_editing());
    assert!(editor.document().is_dirty());
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(editor.document_mut()), [0xBB, 0xCC, 0x33]);
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(logical(editor.document_mut()), [0x11, 0xCC, 0x33]);

    editor.dispatch(Command::Goto(offset(2))).unwrap();
    editor.dispatch(Command::RestorePreviousByte).unwrap();
    assert_eq!(logical(editor.document_mut()), [0x11, 0x22, 0x33]);
    assert_eq!(editor.cursor(), offset(1));
    assert!(!editor.document().is_dirty());
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(editor.document_mut()), [0x11, 0xCC, 0x33]);
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(logical(editor.document_mut()), [0x11, 0x22, 0x33]);

    editor.dispatch(Command::Goto(offset(0))).unwrap();
    let generation = editor.document().generation();
    editor.dispatch(Command::RestorePreviousByte).unwrap();
    assert_eq!(editor.cursor(), offset(0));
    assert_eq!(editor.document().generation(), generation);
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(editor.document_mut()), [0x11, 0xCC, 0x33]);
}

#[test]
fn restore_no_op_and_invalid_ranges_preserve_redo_and_generation() {
    let mut document = memory(b"abc");
    document.overwrite(offset(1), b"X").unwrap();
    document.undo().unwrap();
    let generation = document.generation();
    document.restore_byte(offset(1)).unwrap();
    for position in [3, u64::MAX] {
        assert!(matches!(
            document.restore_byte(offset(position)),
            Err(Error::OutOfBounds { .. })
        ));
    }
    assert_eq!(document.generation(), generation);
    assert_eq!(logical(&mut document), b"abc");
    assert!(!document.is_dirty());
    assert!(document.redo().unwrap());
    assert_eq!(logical(&mut document), b"aXc");

    document.rebase(MemorySource::new(b"aXc".to_vec()));
    document.overwrite(offset(1), b"Y").unwrap();
    document.restore_byte(offset(1)).unwrap();
    assert_eq!(logical(&mut document), b"aXc");
    assert!(!document.is_dirty());

    let mut empty = Editor::new(memory(b""), false);
    empty.dispatch(Command::BeginEdit).unwrap();
    assert!(matches!(
        empty.dispatch(Command::RestoreByte),
        Err(Error::OutOfBounds { .. })
    ));
    empty.dispatch(Command::RestorePreviousByte).unwrap();
    assert_eq!(empty.cursor(), offset(0));
    assert_eq!(empty.document().generation(), 0);
    assert!(!empty.document().is_dirty());
}

#[test]
fn no_op_preserves_generation_and_redo_but_real_edit_replaces_redo() {
    let mut document = memory(b"abc");
    document.overwrite(offset(1), b"X").unwrap();
    document.undo().unwrap();
    let generation = document.generation();
    document.overwrite(offset(1), b"b").unwrap();
    document.overwrite(offset(3), b"").unwrap();
    assert_eq!(document.generation(), generation);
    assert!(document.redo().unwrap());
    document.undo().unwrap();
    document.overwrite(offset(2), b"Y").unwrap();
    assert!(!document.redo().unwrap());
    assert_eq!(logical(&mut document), b"abY");
}

#[test]
fn invalid_and_overflowing_ranges_leave_bytes_and_history_unchanged() {
    let mut document = memory(b"abc");
    document.overwrite(offset(1), b"X").unwrap();
    document.undo().unwrap();
    let generation = document.generation();
    for (position, bytes) in [(2, b"XY".as_slice()), (3, b"X"), (u64::MAX, b"XY")] {
        assert!(matches!(
            document.overwrite(offset(position), bytes),
            Err(Error::OutOfBounds { .. })
        ));
    }
    assert!(matches!(
        document.read_at(offset(4), &mut []),
        Err(Error::OutOfBounds { .. })
    ));
    assert_eq!(document.generation(), generation);
    assert_eq!(logical(&mut document), b"abc");
    assert!(document.redo().unwrap());
    assert_eq!(logical(&mut document), b"aXc");
}

#[test]
fn bounded_reads_return_eof_without_filling_unrequested_bytes() {
    let mut document = memory(b"abc");
    let mut buffer = [0xFF; 8];
    assert_eq!(document.read_at(offset(1), &mut buffer).unwrap(), 2);
    assert_eq!(buffer, [b'b', b'c', 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
    assert_eq!(document.read_at(offset(3), &mut buffer).unwrap(), 0);
    let mut oversized = vec![0; MAX_READ_BYTES + 1];
    assert!(matches!(
        document.read_at(offset(0), &mut oversized),
        Err(Error::LimitExceeded { .. })
    ));
    assert!(matches!(
        document.overwrite(offset(0), &oversized),
        Err(Error::LimitExceeded { .. })
    ));
    assert!(!document.is_dirty());
}

#[test]
fn empty_document_supports_zero_position_and_rejects_append() {
    let mut document = memory(b"");
    assert!(document.is_empty());
    assert_eq!(document.read_at(offset(0), &mut [0; 1]).unwrap(), 0);
    document.overwrite(offset(0), &[]).unwrap();
    assert!(matches!(
        document.overwrite(offset(0), b"X"),
        Err(Error::OutOfBounds { .. })
    ));
    let mut editor = Editor::new(document, false);
    editor.dispatch(Command::Move(i64::MAX)).unwrap();
    editor.dispatch(Command::Goto(offset(u64::MAX))).unwrap();
    assert_eq!(editor.cursor(), offset(0));
    editor.dispatch(Command::BeginEdit).unwrap();
    assert!(editor.dispatch(Command::WriteByte(1)).is_err());
    assert_eq!(editor.cursor(), offset(0));
}

#[derive(Debug)]
struct FlakySource {
    bytes: MemorySource,
    successful_reads_left: Rc<Cell<Option<usize>>>,
    chunk: usize,
}

impl ByteSource for FlakySource {
    fn len(&self) -> u64 {
        self.bytes.len()
    }

    fn read_at(&mut self, position: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        if let Some(left) = self.successful_reads_left.get() {
            if left == 0 {
                return Err(io::Error::other("injected source failure"));
            }
            self.successful_reads_left.set(Some(left - 1));
        }
        let count = out.len().min(self.chunk);
        self.bytes.read_at(position, &mut out[..count])
    }
}

#[test]
fn source_failure_after_short_read_does_not_change_overlay_or_redo() {
    let successful_reads_left = Rc::new(Cell::new(None));
    let mut document = Document::new(FlakySource {
        bytes: MemorySource::new(b"abcdef".to_vec()),
        successful_reads_left: Rc::clone(&successful_reads_left),
        chunk: 2,
    });
    document.overwrite(offset(1), b"XY").unwrap();
    document.undo().unwrap();
    let generation = document.generation();
    successful_reads_left.set(Some(1));
    assert!(matches!(
        document.overwrite(offset(0), b"1234"),
        Err(Error::Io(_))
    ));
    assert_eq!(document.generation(), generation);
    assert!(!document.is_dirty());
    assert!(document.patches().unwrap().is_empty());
    successful_reads_left.set(None);
    assert_eq!(logical(&mut document), b"abcdef");
    assert!(document.redo().unwrap());
    assert_eq!(logical(&mut document), b"aXYdef");
    successful_reads_left.set(Some(0));
    // Undo/redo rely on stored deltas and cannot fail because the source fails.
    assert!(document.undo().unwrap());
    assert!(document.redo().unwrap());
}

#[test]
fn replacement_batch_rolls_back_after_a_later_source_failure() {
    let successful_reads_left = Rc::new(Cell::new(None));
    let mut document = Document::new(FlakySource {
        bytes: MemorySource::new(b"abcdefgh".to_vec()),
        successful_reads_left: Rc::clone(&successful_reads_left),
        chunk: 2,
    });
    document.overwrite(offset(0), b"A").unwrap();
    document.undo().unwrap();
    let generation = document.generation();
    successful_reads_left.set(Some(1));
    assert!(matches!(
        document.replace_many_literal(&[
            LiteralReplacement {
                offset: offset(1),
                removed: 2,
                bytes: b"XY".to_vec(),
            },
            LiteralReplacement {
                offset: offset(5),
                removed: 2,
                bytes: b"ZZ".to_vec(),
            },
        ]),
        Err(Error::Io(_))
    ));
    successful_reads_left.set(None);
    assert_eq!(logical(&mut document), b"abcdefgh");
    assert_eq!(document.generation(), generation);
    assert!(document.redo().unwrap());
    assert_eq!(logical(&mut document), b"Abcdefgh");
}

#[test]
fn failed_restore_keeps_cursor_bytes_generation_and_redo() {
    let successful_reads_left = Rc::new(Cell::new(None));
    let source = FlakySource {
        bytes: MemorySource::new(b"abc".to_vec()),
        successful_reads_left: Rc::clone(&successful_reads_left),
        chunk: 1,
    };
    let mut editor = Editor::new(Document::new(source), false);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(b'X')).unwrap();
    editor.dispatch(Command::WriteByte(b'Y')).unwrap();
    editor.dispatch(Command::Undo).unwrap();
    editor.dispatch(Command::Goto(offset(1))).unwrap();
    let generation = editor.document().generation();
    successful_reads_left.set(Some(0));
    assert!(matches!(
        editor.dispatch(Command::RestorePreviousByte),
        Err(Error::Io(_))
    ));
    assert_eq!(editor.cursor(), offset(1));
    editor.dispatch(Command::Goto(offset(0))).unwrap();
    assert!(matches!(
        editor.dispatch(Command::RestoreByte),
        Err(Error::Io(_))
    ));
    assert_eq!(editor.cursor(), offset(0));
    assert_eq!(editor.document().generation(), generation);
    assert!(editor.document().is_dirty());
    successful_reads_left.set(None);
    assert_eq!(logical(editor.document_mut()), b"Xbc");
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(logical(editor.document_mut()), b"XYc");
}

#[derive(Debug)]
struct BadLengthSource {
    returned: usize,
}

impl ByteSource for BadLengthSource {
    fn len(&self) -> u64 {
        8
    }
    fn read_at(&mut self, _: FileOffset, _: &mut [u8]) -> io::Result<usize> {
        Ok(self.returned)
    }
}

#[test]
fn premature_eof_and_invalid_read_counts_are_errors_without_edits() {
    for (returned, kind) in [
        (0, io::ErrorKind::UnexpectedEof),
        (9, io::ErrorKind::InvalidData),
    ] {
        let mut document = Document::new(BadLengthSource { returned });
        assert!(
            matches!(document.overwrite(offset(0), b"XY"), Err(Error::Io(error)) if error.kind() == kind)
        );
        assert!(!document.is_dirty());
        assert_eq!(document.generation(), 0);
        assert!(!document.undo().unwrap());
    }
}

#[test]
fn rebase_clears_pending_history_and_adopts_persisted_bytes() {
    let mut document = memory(b"abc");
    document.overwrite(offset(1), b"X").unwrap();
    let generation = document.generation();
    document.rebase(MemorySource::new(b"aXc".to_vec()));
    assert_eq!(logical(&mut document), b"aXc");
    assert!(!document.is_dirty());
    assert!(document.generation() > generation);
    assert!(!document.undo().unwrap());
    assert!(!document.redo().unwrap());
    document.overwrite(offset(2), b"Y").unwrap();
    document.discard();
    assert_eq!(logical(&mut document), b"aXc");
}

#[test]
fn pending_byte_limit_rejects_atomically() {
    let mut document = Document::new(MemorySource::new(vec![0; MAX_PENDING_BYTES + 1]));
    let block = vec![1; MAX_EDIT_BYTES];
    for start in (0..MAX_PENDING_BYTES).step_by(MAX_EDIT_BYTES) {
        document.overwrite(offset(start as u64), &block).unwrap();
    }
    let generation = document.generation();
    assert!(matches!(
        document.overwrite(offset(MAX_PENDING_BYTES as u64), &[1]),
        Err(Error::LimitExceeded {
            resource: "pending edited bytes",
            ..
        })
    ));
    assert_eq!(document.generation(), generation);
    assert_eq!(
        document
            .patches()
            .unwrap()
            .iter()
            .map(|patch| patch.bytes.len())
            .sum::<usize>(),
        MAX_PENDING_BYTES
    );
    let mut byte = [9];
    document
        .read_at(offset(MAX_PENDING_BYTES as u64), &mut byte)
        .unwrap();
    assert_eq!(byte, [0]);
    assert!(document.undo().unwrap());
    document
        .overwrite(offset(MAX_PENDING_BYTES as u64), &[1])
        .unwrap();
}

#[test]
fn history_payload_limit_retains_the_previous_transaction() {
    let mut document = Document::new(MemorySource::new(vec![0; MAX_EDIT_BYTES]));
    let operations = MAX_HISTORY_BYTES / (2 * MAX_EDIT_BYTES * size_of::<Option<u8>>());
    for index in 0..operations {
        document
            .overwrite(offset(0), &vec![1 + (index % 2) as u8; MAX_EDIT_BYTES])
            .unwrap();
    }
    let generation = document.generation();
    let next = 1 + (operations % 2) as u8;
    assert!(matches!(
        document.overwrite(offset(0), &vec![next; MAX_EDIT_BYTES]),
        Err(Error::LimitExceeded {
            resource: "undo/redo payload bytes",
            ..
        })
    ));
    assert_eq!(document.generation(), generation);
    assert_eq!(
        logical(&mut document),
        vec![1 + ((operations - 1) % 2) as u8; MAX_EDIT_BYTES]
    );
    assert!(document.undo().unwrap());
    // A new branch replaces the undone record and fits the same bounded budget.
    document
        .overwrite(offset(0), &vec![3; MAX_EDIT_BYTES])
        .unwrap();
    assert!(!document.redo().unwrap());
}

#[test]
fn history_record_limit_does_not_destroy_undo_or_redo() {
    let mut document = memory(&[0]);
    for index in 0..MAX_HISTORY_ENTRIES {
        document
            .overwrite(offset(0), &[1 + (index % 2) as u8])
            .unwrap();
    }
    let generation = document.generation();
    assert!(matches!(
        document.overwrite(offset(0), &[3]),
        Err(Error::LimitExceeded {
            resource: "undo/redo command count",
            ..
        })
    ));
    assert_eq!(document.generation(), generation);
    assert!(matches!(
        document.restore_byte(offset(0)),
        Err(Error::LimitExceeded {
            resource: "undo/redo command count",
            ..
        })
    ));
    assert_eq!(document.generation(), generation);
    assert!(document.undo().unwrap());
    assert!(document.redo().unwrap());
    assert_eq!(logical(&mut document), [2]);
}

#[derive(Debug)]
struct HugeSource {
    len: u64,
    reads: usize,
    bytes_read: usize,
    largest_read: usize,
}

impl HugeSource {
    fn new(len: u64) -> Self {
        Self {
            len,
            reads: 0,
            bytes_read: 0,
            largest_read: 0,
        }
    }
}

impl ByteSource for HugeSource {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, position: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        assert!(out.len() <= MAX_READ_BYTES);
        assert!(position.get() <= self.len);
        self.reads += 1;
        self.bytes_read += out.len();
        self.largest_read = self.largest_read.max(out.len());
        let count = out
            .len()
            .min((self.len - position.get()).min(MAX_READ_BYTES as u64) as usize);
        for (index, byte) in out[..count].iter_mut().enumerate() {
            *byte = position.get().wrapping_add(index as u64) as u8;
        }
        Ok(count)
    }
}

#[test]
fn huge_offsets_use_only_requested_bytes_and_undo_does_not_read_source() {
    let mut document = Document::new(HugeSource::new((1 << 34) + 17));
    assert_eq!(document.source().reads, 0);
    let position = (1 << 32) + 0xFE;
    let mut bytes = [0; 4];
    document.read_at(offset(position), &mut bytes).unwrap();
    assert_eq!(bytes, [0xFE, 0xFF, 0, 1]);
    document.overwrite(offset(position + 1), &[0x12]).unwrap();
    let reads = document.source().reads;
    document.undo().unwrap();
    document.redo().unwrap();
    assert_eq!(document.source().reads, reads);
    document.read_at(offset(position), &mut bytes).unwrap();
    assert_eq!(bytes, [0xFE, 0x12, 0, 1]);
    assert_eq!(document.source().bytes_read, 9);
    assert_eq!(document.source().largest_read, 4);
    assert_eq!(
        document.patches().unwrap(),
        vec![Patch {
            offset: offset(position + 1),
            bytes: vec![0x12]
        }]
    );
}

#[test]
fn offsets_near_u64_max_are_checked_before_source_access() {
    let mut document = Document::new(HugeSource::new(u64::MAX));
    assert!(matches!(
        document.overwrite(offset(u64::MAX - 1), &[1, 2]),
        Err(Error::OutOfBounds { .. })
    ));
    assert_eq!(document.source().reads, 0);
    document.overwrite(offset(u64::MAX - 1), &[0]).unwrap();
    let mut byte = [99];
    assert_eq!(
        document.read_at(offset(u64::MAX - 1), &mut byte).unwrap(),
        1
    );
    assert_eq!(byte, [0]);
    assert_eq!(document.read_at(offset(u64::MAX), &mut byte).unwrap(), 0);
    document.restore_byte(offset(u64::MAX - 1)).unwrap();
    document.read_at(offset(u64::MAX - 1), &mut byte).unwrap();
    assert_eq!(byte, [0xFE]);
    assert!(!document.is_dirty());
}

#[test]
fn text_eof_row_can_be_recalled_without_expanding_raw_goto_or_edit_bounds() {
    let data = b"A\r\n";
    let mut editor = Editor::new(memory(data), false);
    let eof = offset(data.len() as u64);
    assert!(editor.dispatch(Command::GotoTextEof).is_err());
    editor.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
    assert!(editor.goto_expression("3").is_err());
    editor.dispatch(Command::GotoTextEof).unwrap();
    assert_eq!(editor.cursor(), eof);

    editor
        .dispatch(Command::Bookmark(BookmarkCommand::Store(
            BookmarkViewport {
                top: eof,
                column: 0,
            },
        )))
        .unwrap();
    editor.dispatch(Command::Goto(offset(0))).unwrap();
    editor
        .dispatch(Command::Bookmark(BookmarkCommand::Recall))
        .unwrap();
    assert_eq!(editor.cursor(), eof);

    editor.dispatch(Command::BeginEdit).unwrap();
    assert!(matches!(
        editor.dispatch(Command::GotoTextEof),
        Err(Error::EditingInProgress)
    ));
    editor.dispatch(Command::DiscardEdit).unwrap();
    editor.dispatch(Command::GotoTextEof).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    assert_eq!(editor.cursor(), offset(2));
    assert_eq!(logical(editor.document_mut()), data);
    assert!(!editor.document().is_dirty());
}

#[test]
fn hex_eof_cursor_preserves_bounds_for_edits_blocks_and_other_modes() {
    let mut editor = Editor::new(memory(b"AB"), false);
    editor.dispatch(Command::ToggleBlock).unwrap();
    editor.dispatch(Command::GotoHexEof).unwrap();
    assert_eq!(editor.cursor(), offset(2));
    assert_eq!(editor.block_selection().unwrap().range.len, 2);
    editor.dispatch(Command::ToggleBlock).unwrap();
    let mark = editor.block_selection().unwrap();
    assert!(!mark.is_marking);
    assert_eq!(mark.range.len, 2);
    let viewport = BookmarkViewport::default();
    editor
        .dispatch(Command::Bookmark(BookmarkCommand::Store(viewport)))
        .unwrap();
    editor.dispatch(Command::Goto(offset(0))).unwrap();
    editor
        .dispatch(Command::Bookmark(BookmarkCommand::Recall))
        .unwrap();
    assert_eq!(editor.cursor(), offset(2));

    editor.dispatch(Command::BeginEdit).unwrap();
    let generation = editor.document().generation();
    assert!(editor.dispatch(Command::WriteByte(b'X')).is_err());
    assert!(editor.dispatch(Command::RestoreByte).is_err());
    assert_eq!(editor.document().generation(), generation);
    assert_eq!(editor.cursor(), offset(2));
    assert_eq!(logical(editor.document_mut()), b"AB");

    editor.dispatch(Command::RestorePreviousByte).unwrap();
    assert_eq!(editor.cursor(), offset(1));
    editor.dispatch(Command::WriteByte(b'Y')).unwrap();
    assert_eq!(editor.cursor(), offset(2));
    assert_eq!(logical(editor.document_mut()), b"AY");
    editor.dispatch(Command::RestorePreviousByte).unwrap();
    assert_eq!(editor.cursor(), offset(1));
    assert_eq!(logical(editor.document_mut()), b"AB");
    assert!(!editor.document().is_dirty());
    editor.dispatch(Command::DiscardEdit).unwrap();

    editor.dispatch(Command::GotoHexEof).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    assert!(editor.dispatch(Command::GotoHexEof).is_err());
    assert_eq!(editor.cursor(), offset(1));
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor.dispatch(Command::Goto(offset(2))).unwrap();
    assert_eq!(editor.cursor(), offset(1));
    assert!(editor.goto_expression("2").is_err());
}

#[test]
fn shared_commands_enforce_edit_state_read_only_and_cursor_rules() {
    let mut editor = Editor::new(memory(b"abc"), false);
    assert!(matches!(
        editor.dispatch(Command::WriteByte(b'X')),
        Err(Error::NotEditing)
    ));
    assert!(matches!(
        editor.dispatch(Command::Save),
        Err(Error::NotEditing)
    ));
    for command in [Command::RestoreByte, Command::RestorePreviousByte] {
        assert!(matches!(editor.dispatch(command), Err(Error::NotEditing)));
    }
    editor.dispatch(Command::Move(i64::MAX)).unwrap();
    assert_eq!(editor.cursor(), offset(2));
    editor.dispatch(Command::Move(i64::MIN)).unwrap();
    assert_eq!(editor.cursor(), offset(0));
    editor.dispatch(Command::Goto(offset(1))).unwrap();
    editor.dispatch(Command::CycleMode).unwrap();
    assert_eq!(editor.mode(), ViewMode::Code);
    let navigation = FileNavigation::History;
    assert_eq!(
        editor
            .dispatch(Command::FileNavigation(navigation))
            .unwrap(),
        Effect::FileNavigation(navigation)
    );
    assert_eq!(editor.cursor(), offset(1));
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(b'X')).unwrap();
    assert!(matches!(
        editor.dispatch(Command::FileNavigation(navigation)),
        Err(Error::EditingInProgress)
    ));
    assert_eq!(editor.cursor(), offset(2));
    editor.dispatch(Command::WriteByte(b'Y')).unwrap();
    assert_eq!(editor.cursor(), offset(3));
    assert!(editor.dispatch(Command::WriteByte(b'Z')).is_err());
    assert_eq!(editor.cursor(), offset(3));
    editor.dispatch(Command::BeginEdit).unwrap();
    assert_eq!(logical(editor.document_mut()), b"aXY");
    assert_eq!(editor.dispatch(Command::Save).unwrap(), Effect::Save);
    assert!(editor.is_editing());
    assert!(editor.document().is_dirty());
    editor.complete_save(MemorySource::new(b"aXY".to_vec()));
    assert_eq!(editor.cursor(), offset(2));
    assert!(editor.dispatch(Command::GotoHexEof).is_err());
    assert!(!editor.is_editing());
    assert!(!editor.document().is_dirty());
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(b'Z')).unwrap();
    editor.dispatch(Command::DiscardEdit).unwrap();
    assert_eq!(logical(editor.document_mut()), b"aXY");
    assert!(!editor.is_editing());

    let mut read_only = Editor::new(memory(b"abc"), true);
    for command in [
        Command::BeginEdit,
        Command::WriteByte(0),
        Command::AppendHexByte(0x58),
        Command::WriteHexWord {
            odd: false,
            value: 0x58,
        },
        Command::RestoreHexWord {
            odd: false,
            previous: true,
        },
        Command::WriteCharacter {
            encoded: crate::EncodedCharacter::new(b"Z").unwrap(),
            replaced: 1,
        },
        Command::ToggleInsert,
        Command::InsertFill { length: 1, byte: 0 },
        Command::DeleteBytes(1),
        Command::Truncate,
        Command::DeleteBlock,
        Command::TransferBlock {
            transfer: BlockTransfer::Copy,
            placement: BlockPlacement::Overwrite,
        },
        Command::TransferBlock {
            transfer: BlockTransfer::Move,
            placement: BlockPlacement::Insert,
        },
        Command::RestoreByte,
        Command::RestorePreviousByte,
        Command::RestorePreviousByteWithHighDigit(0xf),
        Command::Undo,
        Command::Redo,
        Command::Save,
    ] {
        assert!(matches!(read_only.dispatch(command), Err(Error::ReadOnly)));
    }
    assert!(read_only.is_read_only());
    assert!(!read_only.document().is_dirty());
}

/// One example of each command in the registry.
fn every_command() -> Vec<Command> {
    let structure = crate::formats::StructureRef {
        generation: 0,
        slice: crate::formats::FileRange {
            offset: offset(0),
            len: 0,
        },
        selected_slice: None,
        index: 0,
    };
    vec![
        Command::OpenAnnotations(crate::annotations::AnnotationDialog::List),
        Command::OpenAnnotations(crate::annotations::AnnotationDialog::Text(
            crate::annotations::TextAnnotation::Name,
        )),
        Command::OpenAnnotations(crate::annotations::AnnotationDialog::Color),
        Command::SetAnnotationText {
            kind: crate::annotations::TextAnnotation::Name,
            domain: crate::annotations::AnnotationDomain::File,
            text: crate::annotations::AnnotationText::new("entry").unwrap(),
            id: None,
        },
        Command::SetAnnotationColor(crate::annotations::MarkColor::Yellow.into()),
        Command::RemoveAnnotation(1),
        Command::RetargetAnnotation(1),
        Command::GotoAnnotation(1),
        Command::NextColorMark,
        Command::OpenExtensions,
        Command::RunExtension(crate::extensions::Operation::InvertBlock),
        Command::BeginEdit,
        Command::DiscardEdit,
        Command::WriteByte(0),
        Command::AppendHexByte(0x58),
        Command::WriteHexWord {
            odd: false,
            value: 0x58,
        },
        Command::RestoreHexWord {
            odd: false,
            previous: true,
        },
        Command::WriteCharacter {
            encoded: crate::EncodedCharacter::new(b"Z").unwrap(),
            replaced: 1,
        },
        Command::ToggleInsert,
        Command::InsertFill { length: 1, byte: 0 },
        Command::DeleteBytes(1),
        Command::Truncate,
        Command::DeleteBlock,
        Command::TransferBlock {
            transfer: BlockTransfer::Copy,
            placement: BlockPlacement::Overwrite,
        },
        Command::TransferBlock {
            transfer: BlockTransfer::Move,
            placement: BlockPlacement::Insert,
        },
        Command::RestoreByte,
        Command::RestorePreviousByte,
        Command::RestorePreviousByteWithHighDigit(0xf),
        Command::Undo,
        Command::Redo,
        Command::ToggleBlock,
        Command::ClearBlock,
        Command::SelectWholeBlock,
        Command::SelectFileBlock(crate::formats::FileRange {
            offset: offset(0),
            len: 1,
        }),
        Command::ResizeBlock,
        Command::ShiftBlock(1),
        Command::GotoBlockBoundary(BlockBoundary::First),
        Command::ExportBlock,
        Command::PrintBlock,
        Command::OpenBlockImport,
        Command::FillBlock(crate::BlockPattern::new(&[0]).unwrap()),
        Command::FillBlockRandom { seed: 7 },
        Command::XorPattern {
            pattern: crate::BlockPattern::new(&[0x5a]).unwrap(),
            high_digit: None,
        },
        Command::ExportScreen,
        Command::ReviewPatches,
        Command::ShowAddresses,
        Command::PreviewPeChecksum,
        Command::ExportPatch,
        Command::ImportPatch,
        Command::OpenCalculator,
        Command::OpenAssembly,
        Command::ReplayAssembly(
            crate::AssemblyReplay::new(
                crate::formats::FileRange {
                    offset: offset(0),
                    len: 1,
                },
                crate::formats::VirtualAddress::new(0),
                crate::instructions::DecodeMode::X86_32,
                &[0x90],
                crate::AssemblyPadding::Preserve,
                [0; 32],
            )
            .unwrap(),
        ),
        Command::NopInstruction,
        Command::OpenStrings,
        Command::GotoString(0),
        Command::FindStringReferences(0),
        Command::Bookmark(BookmarkCommand::Store(BookmarkViewport::default())),
        Command::Bookmark(BookmarkCommand::Recall),
        Command::Bookmark(BookmarkCommand::Select(1)),
        Command::Bookmark(BookmarkCommand::Delete),
        Command::Bookmark(BookmarkCommand::Clear),
        Command::Move(1),
        Command::Goto(offset(0)),
        Command::MoveRows {
            rows: 1,
            width: std::num::NonZeroU16::MIN,
        },
        Command::GotoRowStart {
            width: std::num::NonZeroU16::MIN,
            phase: 0,
        },
        Command::GotoRowEnd {
            width: std::num::NonZeroU16::MIN,
            phase: 0,
            eof: false,
        },
        Command::MoveTextRows(1),
        Command::MoveOnScreen {
            key: crate::RowKey::PageUp,
            rows: -23,
            width: None,
            inside: 0,
        },
        Command::PutInteger {
            width: crate::IntegerWidth::Word,
            order: crate::formats::Endian::Big,
            value: 0x0102,
        },
        Command::GotoHexEof,
        Command::GotoTextEof,
        Command::GotoVirtual(crate::formats::VirtualAddress::new(0)),
        Command::GotoDotted(0),
        Command::GotoPeSectionOffset(0),
        Command::GotoDos(crate::formats::DosAddress {
            segment: 0,
            offset: 0,
        }),
        Command::GotoEntry,
        Command::GotoRegion(0),
        Command::GotoFileTarget(offset(0)),
        Command::OpenCursorOffsets(crate::CursorOffsetMenu::Table),
        Command::OpenCursorOffsets(crate::CursorOffsetMenu::Absolute),
        Command::OpenCursorOffsets(crate::CursorOffsetMenu::Relative),
        Command::FollowCursorOffset {
            source: offset(0),
            target: crate::CursorOffsetTarget::Absolute {
                width: crate::IntegerWidth::Word,
                mode: ViewMode::Hex,
            },
        },
        Command::GotoLastSearchHit,
        Command::GotoInterruptedSearch,
        Command::GotoSymbol(0),
        Command::GotoSymbolRecord(0),
        Command::GotoStructure(structure),
        Command::GotoStructureInCode(structure),
        Command::GotoStructureInHex(structure),
        Command::GotoStructureRecord(structure),
        Command::OpenInstructionRelocations,
        Command::GotoInstructionRelocation(structure),
        Command::SelectSlice(0),
        Command::SetDecodeMode(None),
        Command::SetAddressMap(crate::address_map::MapChoice::Auto),
        Command::SetFormatView(crate::format_view::ViewChoice::Auto),
        Command::SetPixelView(crate::pixels::PixelChoice::Auto),
        Command::SelectBank { slot: 0, bank: 1 },
        Command::SetCpuProfile(Some(crate::instructions::CpuProfile::IntelX87)),
        Command::SetArmRevision(Some(crate::instructions::ArmRevision::V6)),
        Command::SetEndian(None),
        Command::SetRawBase(crate::formats::VirtualAddress::new(0)),
        Command::SetDosCom(true),
        Command::OpenDisplayBase,
        Command::ToggleFileOffsets,
        Command::SetDisplayBase(crate::DisplayBaseRequest::Add(0)),
        Command::SetRaw(false),
        Command::OpenReferenceList {
            scope: None,
            raw_pointers: None,
        },
        Command::ChangeReferencePage(false),
        Command::FollowReferenceHit(0),
        Command::CloseReferenceList,
        Command::FindReferences,
        Command::NextReference,
        Command::ToggleReferenceAlignment,
        Command::FollowBranch(1),
        Command::OpenBranchSlot(1),
        Command::ReturnBranch,
        Command::ReturnNavigation,
        Command::GoForward,
        Command::MoveCode(1),
        Command::ResyncCode,
        Command::SetMode(ViewMode::Hex),
        Command::CycleMode,
        Command::ViewControl(ViewControl::Help),
        Command::ViewControl(ViewControl::Mode),
        Command::ViewControl(ViewControl::Goto),
        Command::ViewControl(ViewControl::CopyAddress),
        Command::ViewControl(ViewControl::CompareFile),
        Command::ViewControl(ViewControl::ShareSession),
        Command::ViewControl(ViewControl::PasteDump),
        Command::ViewControl(ViewControl::PasteNumbers),
        Command::ViewControl(ViewControl::HighlightCode),
        Command::ViewControl(ViewControl::CopyBlockBytes),
        Command::ViewControl(ViewControl::CopyBlockText),
        Command::ViewControl(ViewControl::Search),
        Command::ViewControl(ViewControl::SearchBytes(SearchSeed::Short)),
        Command::ViewControl(ViewControl::SearchBytes(SearchSeed::Long)),
        Command::ViewControl(ViewControl::SearchFiles),
        Command::ViewControl(ViewControl::ReplaceCurrent),
        Command::ViewControl(ViewControl::RepeatSearch),
        Command::ViewControl(ViewControl::CountMatches),
        Command::ViewControl(ViewControl::Crypt(crate::TransformAction::Block)),
        Command::ViewControl(ViewControl::Crypt(crate::TransformAction::Value)),
        Command::ViewControl(ViewControl::Crypt(crate::TransformAction::Settings)),
        Command::ViewControl(ViewControl::ReverseSearch),
        Command::ViewControl(ViewControl::FindDifferentByte),
        Command::ViewControl(ViewControl::Header),
        Command::ViewControl(ViewControl::Profiles),
        Command::ViewControl(ViewControl::Bitness),
        Command::ViewControl(ViewControl::ToggleDisassembler),
        Command::ViewControl(ViewControl::NarrowOpcodeColumn),
        Command::ViewControl(ViewControl::WidenOpcodeColumn),
        Command::ViewControl(ViewControl::CodeRow),
        Command::ViewControl(ViewControl::ToggleCodeImportNames),
        Command::ViewControl(ViewControl::ToggleNeOrdinalNames),
        Command::ViewControl(ViewControl::Insert),
        Command::ViewControl(ViewControl::Quit),
        Command::ViewControl(ViewControl::TextWrap),
        Command::ViewControl(ViewControl::TextLineFeed),
        Command::ViewControl(ViewControl::TextTables),
        Command::ViewControl(ViewControl::TextEncoding),
        Command::ViewControl(ViewControl::TextTabs),
        Command::ViewControl(ViewControl::TextRuler),
        Command::ViewControl(ViewControl::TextScreenRuler),
        Command::ViewControl(ViewControl::AlertSound),
        Command::ViewControl(ViewControl::ForgetSavedEdits),
        Command::RestoreFirstValue,
        Command::ViewControl(ViewControl::Differences),
        Command::ViewControl(ViewControl::HexRowWidth),
        Command::ViewControl(ViewControl::AlignHexRow),
        Command::ViewControl(ViewControl::ShiftBlockBack),
        Command::ViewControl(ViewControl::ShiftBlockForward),
        Command::ViewControl(ViewControl::FileInformation),
        Command::ViewControl(ViewControl::RecordMacro),
        Command::ViewControl(ViewControl::Macros),
        Command::ViewControl(ViewControl::AddressMap),
        Command::OpenIntegerEdit(crate::IntegerEditor::ByteBits),
        Command::WriteInteger {
            target: crate::IntegerTarget {
                offset: offset(0),
                width: crate::IntegerWidth::Byte,
                order: crate::formats::Endian::Little,
            },
            value: 0,
        },
        Command::WriteHeaderField {
            target: crate::HeaderFieldTarget {
                index: 0,
                offset: offset(0),
                width: crate::IntegerWidth::Word,
                order: crate::formats::Endian::Little,
                expected: 0,
                generation: 0,
            },
            value: 0,
        },
        Command::BrowseFiles,
        Command::FileNavigation(FileNavigation::History),
        Command::FileNavigation(FileNavigation::NextRecent),
        Command::FileNavigation(FileNavigation::Arguments),
        Command::FileNavigation(FileNavigation::PreviousArgument),
        Command::FileNavigation(FileNavigation::NextArgument),
        Command::FileNavigation(FileNavigation::SaveState),
        Command::FileNavigation(FileNavigation::Reload),
        Command::FileNavigation(FileNavigation::Reread),
        Command::FileNavigation(FileNavigation::Close),
        Command::Save,
        Command::SaveCopy,
    ]
}

#[test]
fn command_registry_contains_every_stable_command_once() {
    let commands = every_command();
    assert_eq!(commands.len(), COMMANDS.len());
    for command in commands {
        assert_eq!(
            COMMANDS
                .iter()
                .filter(|info| info.id == command.id())
                .count(),
            1
        );
    }
    assert_eq!(Command::WriteByte(0xFF).id(), "edit.write-byte");
    assert_eq!(Command::Save.id(), "file.save");
}

#[test]
fn no_command_edits_or_saves_a_read_only_document() {
    let original: Vec<u8> = (1..=64).collect();
    let mut edits = std::collections::BTreeSet::new();
    for mode in [ViewMode::Text, ViewMode::Hex, ViewMode::Code] {
        for command in every_command() {
            let run = |read_only: bool| {
                let mut editor = Editor::new(memory(&original), read_only);
                // With a block, block commands get past their first check.
                editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
                editor.dispatch(Command::SelectWholeBlock).unwrap();
                editor.dispatch(Command::SetMode(mode)).unwrap();
                if !read_only {
                    editor.dispatch(Command::BeginEdit).unwrap();
                }
                let effect = editor.dispatch(command);
                (editor, effect)
            };
            let (mut editor, effect) = run(true);
            let id = command.id();
            assert_eq!(logical(editor.document_mut()), original, "{id}");
            assert!(!editor.document().is_dirty(), "{id}");
            assert!(!editor.is_editing(), "{id}");
            assert!(!matches!(effect, Ok(Effect::Save)), "{id}");

            let (editor, _) = run(false);
            if editor.document().is_dirty() {
                edits.insert(id);
            }
        }
    }
    // The same calls do edit a document that is not read-only. The others
    // need an earlier edit, another file format or a source of bytes.
    assert!(edits.contains("edit.write-byte"), "{edits:?}");
    assert!(edits.contains("edit.truncate"), "{edits:?}");
    assert!(edits.len() >= 6, "{edits:?}");
}

/// Edits of ranges that no document has.
fn commands_out_of_range() -> Vec<Command> {
    let far = [u64::from(u32::MAX), u64::MAX - 1, u64::MAX].map(offset);
    let mut commands = vec![
        Command::DeleteBytes(u64::MAX),
        Command::InsertFill {
            length: u64::MAX,
            byte: 1,
        },
    ];
    for at in far {
        commands.extend([
            Command::WriteInteger {
                target: crate::IntegerTarget {
                    offset: at,
                    width: crate::IntegerWidth::Qword,
                    order: crate::formats::Endian::Little,
                },
                value: 1,
            },
            Command::SelectFileBlock(crate::formats::FileRange { offset: at, len: 2 }),
            Command::SelectFileBlock(crate::formats::FileRange {
                offset: offset(1),
                len: at.get(),
            }),
        ]);
        // A range that does not end inside 64 bits has no replay at all.
        commands.extend(
            crate::AssemblyReplay::new(
                crate::formats::FileRange { offset: at, len: 1 },
                crate::formats::VirtualAddress::new(0),
                crate::instructions::DecodeMode::X86_32,
                &[0x90],
                crate::AssemblyPadding::Preserve,
                [0; 32],
            )
            .map(Command::ReplayAssembly),
        );
    }
    commands
}

#[test]
fn every_edit_is_one_undo_step_and_a_rejected_command_changes_nothing() {
    let mut edits = std::collections::BTreeSet::new();
    let mut rejected = std::collections::BTreeSet::new();
    for original in [Vec::new(), vec![7], (1..=64).collect::<Vec<u8>>()] {
        let len = original.len() as u64;
        let mut positions = vec![0, len / 2, len.saturating_sub(1), len];
        positions.dedup();
        for mode in [ViewMode::Text, ViewMode::Hex, ViewMode::Code] {
            for (editing, &at) in [false, true]
                .into_iter()
                .flat_map(|editing| positions.iter().map(move |at| (editing, at)))
            {
                let out_of_range = commands_out_of_range();
                let outside = every_command().len();
                for (index, command) in every_command().into_iter().chain(out_of_range).enumerate()
                {
                    let id = command.id();
                    let mut editor = Editor::new(memory(&original), false);
                    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
                    if len != 0 {
                        let block = crate::formats::FileRange {
                            offset: offset(0),
                            len: len.div_ceil(4),
                        };
                        editor.dispatch(Command::SelectFileBlock(block)).unwrap();
                    }
                    editor.dispatch(Command::Goto(offset(at))).unwrap();
                    if editing {
                        // A changed byte at the cursor and a step to redo.
                        editor.dispatch(Command::BeginEdit).unwrap();
                        if at != len {
                            editor.dispatch(Command::WriteByte(0x80)).unwrap();
                        }
                        let insert = Command::InsertFill {
                            length: 1,
                            byte: 0x81,
                        };
                        editor.dispatch(insert).unwrap();
                        editor.dispatch(Command::Undo).unwrap();
                        editor.dispatch(Command::Goto(offset(at))).unwrap();
                    }
                    if at == len {
                        editor.dispatch(Command::GotoHexEof).unwrap();
                    }
                    editor.dispatch(Command::SetMode(mode)).unwrap();
                    let before = logical(editor.document_mut());
                    if before.is_empty() && index >= outside {
                        // A run of any length fits into an empty document.
                        continue;
                    }
                    let generation = editor.document().generation();
                    let context = format!("{id} at {at} of {len} in {mode:?}, editing: {editing}");

                    let result = editor.dispatch(command);
                    let changed = editor.document().generation() != generation;
                    assert!(index < outside || result.is_err(), "{context}");
                    if result.is_err() {
                        assert!(!changed, "{context}");
                        assert_eq!(editor.is_editing(), editing, "{context}");
                        assert_eq!(logical(editor.document_mut()), before, "{context}");
                        if editing {
                            editor.dispatch(Command::Redo).unwrap();
                            let redone = logical(editor.document_mut());
                            assert_eq!(redone.len(), before.len() + 1, "{context}");
                        }
                        rejected.insert(id);
                        continue;
                    }
                    if !changed || matches!(id, "edit.undo" | "edit.redo" | "edit.discard") {
                        continue;
                    }
                    let after = logical(editor.document_mut());
                    assert!(editor.is_editing(), "{context}");
                    editor.dispatch(Command::Undo).unwrap();
                    assert_eq!(logical(editor.document_mut()), before, "{context}");
                    editor.dispatch(Command::Redo).unwrap();
                    assert_eq!(logical(editor.document_mut()), after, "{context}");
                    edits.insert(id);
                }
            }
        }
    }
    // Both answers were seen for the commands that edit. Fills and transforms
    // finish in later calls, and a header field or an assembly replay needs a
    // matching file; their own tests cover them.
    for id in [
        "block.copy",
        "block.delete",
        "block.move",
        "edit.delete-bytes",
        "edit.insert-fill",
        "edit.restore-byte",
        "edit.truncate",
        "edit.write-byte",
        "edit.write-character",
        "edit.write-integer",
        "edit.xor-pattern",
    ] {
        assert!(edits.contains(id), "{id} edited nothing");
        assert!(rejected.contains(id), "{id} was never rejected");
    }
}

#[test]
fn block_import_can_insert_into_an_empty_document_and_refuses_read_only() {
    let mut editor = Editor::new(memory(b""), false);
    assert_eq!(
        editor.dispatch(Command::OpenBlockImport).unwrap(),
        Effect::OpenBlockImport
    );
    assert!(
        editor
            .prepare_block_import(1, BlockPlacement::Overwrite)
            .is_err()
    );
    assert_eq!(
        editor
            .prepare_block_import(1, BlockPlacement::Insert)
            .unwrap()
            .offset(),
        offset(0)
    );
    editor.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
    assert!(editor.dispatch(Command::OpenBlockImport).is_err());
    let mut readonly = Editor::new(memory(b""), true);
    assert!(matches!(
        readonly.dispatch(Command::OpenBlockImport),
        Err(Error::ReadOnly)
    ));
    assert!(!editor.document().is_dirty());
    assert!(!readonly.document().is_dirty());
}

#[test]
fn goto_supports_hex_decimal_relative_and_empty_file_zero() {
    for (input, current, expected) in [
        ("10", 0, 16),
        ("10t", 0, 10),
        ("0xFf", 0, 255),
        ("+10", 32, 48),
        ("-10", 32, 16),
        ("+10t", 32, 42),
        ("-10t", 32, 22),
        (" 0X20 ", 0, 32),
        ("15T", 0, 15),
        ("10h", 0, 16),
        ("+10H", 32, 48),
    ] {
        assert_eq!(
            parse_goto(input, offset(current), 1024).unwrap(),
            offset(expected),
            "{input}"
        );
    }
    assert_eq!(parse_goto("0", offset(0), 0).unwrap(), offset(0));
}

#[test]
fn goto_accepts_a_decimal_percentage_of_the_file() {
    // Positions measured in HIEW 8.63 on a file of 10007 bytes.
    let mut editor = Editor::new(Document::new(MemorySource::new(vec![0; 10_007])), false);
    for (input, expected) in [
        ("50%", 5003),
        ("33%", 3302),
        ("1%", 100),
        ("99%", 9906),
        ("0%", 0),
        ("100%", 10_006),
        ("050%", 5003),
        ("+10%", 6003),
        ("-10%", 5003),
        (" 50% ", 5003),
    ] {
        editor.goto_expression(input).unwrap();
        assert_eq!(editor.cursor(), offset(expected), "{input}");
    }
    for input in [
        "101%",
        "+51%",
        "-51%",
        "%",
        "+%",
        "A%",
        "10t%",
        "0x10%",
        "12.5%",
        ".50%",
        "50%%",
        "5%0",
        "99999999999999999999%",
    ] {
        assert!(editor.goto_expression(input).is_err(), "{input}");
        assert!(editor.goto_display_expression(input).is_err(), "{input}");
        assert_eq!(editor.cursor(), offset(5003), "{input}");
    }

    let mut empty = Editor::new(Document::new(MemorySource::new(Vec::new())), false);
    empty.goto_expression("50%").unwrap();
    assert_eq!(empty.cursor(), offset(0));
}

#[test]
fn a_goto_percentage_is_a_share_of_the_file_with_a_base() {
    let mut editor = Editor::new(Document::new(MemorySource::new(vec![0; 10_007])), false);
    editor
        .dispatch(Command::SetDisplayBase(DisplayBaseRequest::CurrentAt(
            0x1000,
        )))
        .unwrap();
    // H01-04: half of 10007 is 138Bh, which Base 1000h shows as 238Bh. HIEW
    // 8.63 goes to 38Bh and answers 20% with `Jump out of file`.
    for (input, expected) in [
        ("50%", 0x138B),
        ("+10%", 0x138B + 1000),
        ("20%", 2001),
        ("0%", 0),
        ("100%", 10_006),
    ] {
        editor.goto_display_expression(input).unwrap();
        assert_eq!(editor.cursor(), offset(expected), "{input}");
    }
    assert!(editor.goto_display_expression("101%").is_err());
    editor.goto_display_expression("138B").unwrap();
    assert_eq!(editor.cursor(), offset(0x38B));
}

#[test]
fn goto_rejects_ambiguity_overflow_underflow_eof_and_unmapped_virtual_addresses() {
    for input in [
        "",
        "+",
        "-",
        "0x",
        "t",
        "1 0",
        "++1",
        "-+1",
        "0x10t",
        "0x10h",
        "h",
        "10th",
        "-1",
        "10000000000000000",
        "18446744073709551616t",
    ] {
        assert!(parse_goto(input, offset(0), u64::MAX).is_err(), "{input}");
    }
    assert!(parse_goto("+2", offset(u64::MAX - 1), u64::MAX).is_err());
    assert!(matches!(
        parse_goto("20", offset(0), 32),
        Err(Error::OutOfBounds { .. })
    ));
    assert!(matches!(
        parse_goto("1", offset(0), 0),
        Err(Error::OutOfBounds { .. })
    ));
    assert!(matches!(
        parse_goto(".401000", offset(0), 1024),
        Err(Error::UnsupportedAddress)
    ));
    assert!(matches!(
        parse_goto("10.20", offset(0), 1024),
        Err(Error::UnsupportedAddress)
    ));
}

#[test]
fn incremental_search_finds_cross_chunk_match_without_losing_prefix() {
    let mut bytes = vec![0; MAX_READ_BYTES + 10];
    bytes[MAX_READ_BYTES - 2..MAX_READ_BYTES + 4].copy_from_slice(b"ABCDEF");
    let mut document = Document::new(MemorySource::new(bytes));
    let mut search = Search::new(b"ABCDEF".to_vec(), offset(0), document.generation()).unwrap();
    assert_eq!(
        search.step(&mut document, usize::MAX).unwrap(),
        SearchProgress::Pending {
            next: offset(MAX_READ_BYTES as u64)
        }
    );
    assert_eq!(
        search.step(&mut document, 2).unwrap(),
        SearchProgress::Pending {
            next: offset(MAX_READ_BYTES as u64 + 2)
        }
    );
    let found = SearchProgress::Found(offset(MAX_READ_BYTES as u64 - 2));
    assert_eq!(search.step(&mut document, 2).unwrap(), found);
    assert_eq!(search.step(&mut document, 1).unwrap(), found);
}

#[test]
fn search_handles_overlapping_prefixes_and_pending_overlay() {
    let mut document = memory(b"aaaaacaaaac");
    document.overwrite(offset(5), b"b").unwrap();
    let mut search = Search::new(b"aaaab".to_vec(), offset(0), document.generation()).unwrap();
    assert_eq!(
        search.step(&mut document, 2).unwrap(),
        SearchProgress::Pending { next: offset(2) }
    );
    assert_eq!(
        search.step(&mut document, 2).unwrap(),
        SearchProgress::Pending { next: offset(4) }
    );
    assert_eq!(
        search.step(&mut document, 2).unwrap(),
        SearchProgress::Found(offset(1))
    );
}

#[test]
fn search_rejects_empty_oversized_patterns_and_stale_results() {
    assert!(matches!(
        Search::new(vec![], offset(0), 0),
        Err(Error::InvalidPattern(_))
    ));
    assert!(matches!(
        Search::new(vec![0; MAX_SEARCH_PATTERN_BYTES + 1], offset(0), 0),
        Err(Error::LimitExceeded { .. })
    ));
    let mut document = memory(b"abcd");
    let mut search = Search::new(b"a".to_vec(), offset(0), document.generation()).unwrap();
    assert_eq!(
        search.step(&mut document, 1).unwrap(),
        SearchProgress::Found(offset(0))
    );
    document.overwrite(offset(0), b"A").unwrap();
    assert!(matches!(
        search.step(&mut document, 1),
        Err(Error::StaleSearch { .. })
    ));
    let mut search = Search::new(b"A".to_vec(), offset(0), document.generation()).unwrap();
    document.discard();
    assert!(matches!(
        search.step(&mut document, 1),
        Err(Error::StaleSearch { .. })
    ));
}

#[test]
fn search_eof_zero_budget_and_cancellation_have_no_document_effect() {
    let mut document = memory(b"abcd");
    let mut search = Search::new(b"z".to_vec(), offset(0), document.generation()).unwrap();
    assert_eq!(
        search.step(&mut document, 0).unwrap(),
        SearchProgress::Pending { next: offset(0) }
    );
    assert_eq!(
        search.step(&mut document, 2).unwrap(),
        SearchProgress::Pending { next: offset(2) }
    );
    drop(search);
    assert!(!document.is_dirty());
    assert_eq!(document.generation(), 0);
    let mut search = Search::new(b"z".to_vec(), offset(0), document.generation()).unwrap();
    assert_eq!(
        search.step(&mut document, 99).unwrap(),
        SearchProgress::NotFound
    );
    assert_eq!(
        search.step(&mut document, 1).unwrap(),
        SearchProgress::NotFound
    );
    let mut at_eof = Search::new(b"a".to_vec(), offset(4), document.generation()).unwrap();
    assert_eq!(
        at_eof.step(&mut document, 0).unwrap(),
        SearchProgress::NotFound
    );
    let mut past_eof = Search::new(b"a".to_vec(), offset(5), document.generation()).unwrap();
    assert!(matches!(
        past_eof.step(&mut document, 1),
        Err(Error::OutOfBounds { .. })
    ));
}

#[test]
fn search_at_large_offsets_and_budget_cap_never_reads_whole_file() {
    let boundary = 1 << 32;
    let mut document = Document::new(HugeSource::new(1 << 34));
    let mut search = Search::new(
        vec![0xFE, 0xFF, 0, 1],
        offset(boundary - 3),
        document.generation(),
    )
    .unwrap();
    assert_eq!(
        search.step(&mut document, 2).unwrap(),
        SearchProgress::Pending {
            next: offset(boundary - 1)
        }
    );
    assert_eq!(
        search.step(&mut document, 3).unwrap(),
        SearchProgress::Found(offset(boundary - 2))
    );
    assert_eq!(document.source().bytes_read, 5);
    let mut missing = Search::new(vec![1, 1], offset(0), document.generation()).unwrap();
    assert_eq!(
        missing.step(&mut document, usize::MAX).unwrap(),
        SearchProgress::Pending {
            next: offset(MAX_READ_BYTES as u64)
        }
    );
    assert_eq!(document.source().largest_read, MAX_READ_BYTES);
}

#[test]
fn search_source_failure_preserves_progress_for_a_retry() {
    let successful_reads_left = Rc::new(Cell::new(None));
    let mut document = Document::new(FlakySource {
        bytes: MemorySource::new(b"xxABCyy".to_vec()),
        successful_reads_left: Rc::clone(&successful_reads_left),
        chunk: 2,
    });
    let mut search = Search::new(b"ABC".to_vec(), offset(0), document.generation()).unwrap();
    assert_eq!(
        search.step(&mut document, 3).unwrap(),
        SearchProgress::Pending { next: offset(3) }
    );
    successful_reads_left.set(Some(1));
    assert!(matches!(search.step(&mut document, 4), Err(Error::Io(_))));
    successful_reads_left.set(None);
    assert_eq!(
        search.step(&mut document, 2).unwrap(),
        SearchProgress::Found(offset(2))
    );
}

#[test]
fn search_stream_yields_all_forward_and_backward_hits_without_editor_mutation() {
    let mut editor = Editor::new(memory(b"aba---aba"), false);
    editor.dispatch(Command::Goto(offset(4))).unwrap();
    let generation = editor.document().generation();
    let mut forward = SearchStream::new(
        SearchRequest::bytes(b"aba".to_vec()).unwrap(),
        editor.document().len(),
        generation,
    );
    assert_eq!(forward.match_len(), 3);
    assert_eq!(
        forward.step(editor.document_mut(), 2).unwrap(),
        SearchProgress::Pending { next: offset(2) }
    );
    assert_eq!(
        forward.step(editor.document_mut(), 2).unwrap(),
        SearchProgress::Found(offset(0))
    );
    assert_eq!(
        forward.step(editor.document_mut(), 9).unwrap(),
        SearchProgress::Found(offset(6))
    );
    assert_eq!(
        forward.step(editor.document_mut(), 9).unwrap(),
        SearchProgress::NotFound
    );

    let mut request = SearchRequest::bytes(b"aba".to_vec()).unwrap();
    request.direction = SearchDirection::Backward;
    let mut backward = SearchStream::new(request, editor.document().len(), generation);
    assert_eq!(
        backward.step(editor.document_mut(), 9).unwrap(),
        SearchProgress::Found(offset(6))
    );
    assert_eq!(
        backward.step(editor.document_mut(), 9).unwrap(),
        SearchProgress::Found(offset(0))
    );
    assert_eq!(
        backward.step(editor.document_mut(), 9).unwrap(),
        SearchProgress::NotFound
    );
    assert_eq!(editor.cursor(), offset(4));
    assert_eq!(editor.document().generation(), generation);
    assert!(!editor.document().is_dirty());
}

#[test]
fn search_stream_is_bounded_empty_safe_and_revision_pinned() {
    let mut empty = memory(b"");
    let mut empty_stream = SearchStream::new(
        SearchRequest::bytes(b"x".to_vec()).unwrap(),
        0,
        empty.generation(),
    );
    assert_eq!(
        empty_stream.step(&mut empty, usize::MAX).unwrap(),
        SearchProgress::NotFound
    );

    let mut huge = Document::new(HugeSource::new(1 << 34));
    let mut stream = SearchStream::new(
        SearchRequest::bytes(vec![1, 1]).unwrap(),
        huge.len(),
        huge.generation(),
    );
    assert_eq!(
        stream.step(&mut huge, usize::MAX).unwrap(),
        SearchProgress::Pending {
            next: offset(MAX_READ_BYTES as u64)
        }
    );
    assert_eq!(huge.source().largest_read, MAX_READ_BYTES);

    let mut changed = memory(b"abc");
    let generation = changed.generation();
    let mut stale = SearchStream::new(
        SearchRequest::bytes(b"a".to_vec()).unwrap(),
        changed.len(),
        generation,
    );
    changed.overwrite(offset(0), b"A").unwrap();
    assert!(matches!(
        stale.step(&mut changed, 1),
        Err(Error::StaleSearch {
            expected,
            actual
        }) if expected == generation && actual == changed.generation()
    ));
}

#[test]
fn editor_reviewed_replacement_requires_an_edit_and_invalidates_structural_state() {
    let replacements = [LiteralReplacement {
        offset: offset(1),
        removed: 2,
        bytes: b"LONG".to_vec(),
    }];
    let mut editor = Editor::new(memory(b"abcde"), false);
    assert!(matches!(
        editor.replace_many_literal(&replacements),
        Err(Error::NotEditing)
    ));
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.start_search(SearchRequest::bytes(b"e".to_vec()).unwrap());
    assert!(editor.replace_many_literal(&replacements).unwrap());
    assert_eq!(logical(editor.document_mut()), b"aLONGde");
    assert!(editor.is_editing());
    assert!(!editor.is_searching());
    assert!(editor.dispatch(Command::Undo).is_ok());
    assert_eq!(logical(editor.document_mut()), b"abcde");
}

#[test]
fn utf16_search_aligns_case_folded_words_across_chunks_and_scope_edges() {
    use crate::formats::Endian;

    for endian in [Endian::Little, Endian::Big] {
        let encode = |text: &str| {
            text.encode_utf16()
                .flat_map(|word| match endian {
                    Endian::Little => word.to_le_bytes(),
                    Endian::Big => word.to_be_bytes(),
                })
                .collect::<Vec<_>>()
        };
        for (alignment, other) in [
            (Utf16Alignment::Even, Utf16Alignment::Odd),
            (Utf16Alignment::Odd, Utf16Alignment::Even),
        ] {
            let padding = usize::from(alignment == Utf16Alignment::Odd);
            let mut data = vec![0x9b; padding];
            data.extend(encode("šaŁAŁa"));
            let mut document = memory(&data);
            for (first, end, exact, folded_forward, folded_backward) in [
                (0, 12, Some(8), Some(4), Some(8)),
                (0, 11, None, Some(4), Some(4)),
                (5, 12, Some(8), Some(8), Some(8)),
                (0, 7, None, None, None),
            ] {
                let first = offset((first + padding) as u64);
                let end = offset((end + padding) as u64);
                for (direction, case, found) in [
                    (SearchDirection::Forward, SearchCase::Exact, exact),
                    (SearchDirection::Backward, SearchCase::Exact, exact),
                    (
                        SearchDirection::Forward,
                        SearchCase::AsciiInsensitive,
                        folded_forward,
                    ),
                    (
                        SearchDirection::Backward,
                        SearchCase::AsciiInsensitive,
                        folded_backward,
                    ),
                ] {
                    let expected = found.map_or(SearchProgress::NotFound, |at| {
                        SearchProgress::Found(offset((at + padding) as u64))
                    });
                    let mut request =
                        SearchRequest::utf16(encode("Ła"), endian, alignment, case).unwrap();
                    request.scope = Some(first..end);
                    request.direction = direction;
                    let start = if direction == SearchDirection::Forward {
                        first
                    } else {
                        end
                    };
                    for budget in [1, 2, 3, 5, usize::MAX] {
                        let mut search = Search::from_request(&request, start, 0);
                        let actual = (0..=data.len())
                            .map(|_| search.step(&mut document, budget).unwrap())
                            .find(|progress| !matches!(progress, SearchProgress::Pending { .. }));
                        assert_eq!(actual, Some(expected), "{request:?}, budget {budget}");
                    }
                }
            }
            let request =
                SearchRequest::utf16(encode("Ła"), endian, other, SearchCase::Exact).unwrap();
            let mut search = Search::from_request(&request, offset(0), 0);
            assert_eq!(
                search.step(&mut document, usize::MAX).unwrap(),
                SearchProgress::NotFound
            );
        }
    }
}

/// A count has to agree with the repeats of a forward search, and must not
/// move anything that the search left behind.
#[test]
fn a_count_finds_what_repeated_searches_find_and_moves_nothing() {
    use crate::formats::Endian;

    let wide: Vec<u8> = "aAa.aa".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut data = b"aaaaa bbaabb".repeat(40);
    data.extend(&wide);
    data.push(0);
    data.extend(&wide);
    data.extend([0x90; 7]);
    let utf16 = |text: &str, case| {
        let bytes = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        SearchRequest::utf16(bytes, Endian::Little, Utf16Alignment::Both, case).unwrap()
    };
    let requests = [
        SearchRequest::bytes(b"aa".to_vec()).unwrap(),
        SearchRequest::bytes(b"absent".to_vec()).unwrap(),
        SearchRequest::utf8("AAB".into(), SearchCase::AsciiInsensitive).unwrap(),
        SearchRequest::hex(&HexSearchPattern::parse("6? ?? 61").unwrap()),
        utf16("aa", SearchCase::AsciiInsensitive),
        utf16("a", SearchCase::Exact),
        SearchRequest::encoded(
            "aa".into(),
            crate::encoding::resolve("whatwg-shift-jis").unwrap(),
            SearchCase::Exact,
        )
        .unwrap(),
    ];
    for request in requests {
        for scope in [
            None,
            Some(offset(3)..offset(200)),
            Some(offset(7)..offset(7)),
        ] {
            let mut request = request.clone().with_non_overlapping_forward_repeat();
            request.scope = scope;
            let mut document = memory(&data);
            let mut stream = SearchStream::new(request.clone(), data.len() as u64, 0);
            let mut expected = 0;
            loop {
                match stream.step(&mut document, 1000).unwrap() {
                    SearchProgress::Pending { .. } => {}
                    SearchProgress::Found(_) => expected += 1,
                    _ => break,
                }
            }

            let mut editor = Editor::new(memory(&data), false);
            editor.start_search(SearchRequest::bytes(b"bb".to_vec()).unwrap());
            while editor.is_searching() {
                editor.step_search(1000).unwrap();
            }
            let before = (editor.cursor(), editor.last_search_hit());
            for budget in [1, 7, MAX_READ_BYTES] {
                for backward in [false, true] {
                    let mut request = request.clone();
                    if backward {
                        request.direction = SearchDirection::Backward;
                    }
                    editor.start_search_count(request.clone());
                    let mut total = None;
                    while editor.is_searching() {
                        let (so_far, _) = editor.running_search_count().unwrap();
                        assert!(so_far <= expected);
                        if let Some(SearchProgress::Counted(counted)) =
                            editor.step_search(budget).unwrap()
                        {
                            total = Some(counted);
                        }
                    }
                    assert_eq!(total, Some(expected), "{request:?}, budget {budget}");
                    assert_eq!((editor.cursor(), editor.last_search_hit()), before);
                }
            }
            assert_eq!(editor.repeat_search(), SearchRepeat::Started);
            editor.step_search(MAX_READ_BYTES).unwrap();
            assert_eq!(editor.cursor(), offset(10), "repeat continues after 6");
        }
    }
}

#[test]
fn a_count_covers_instructions_pending_edits_and_the_last_query() {
    let mut editor = Editor::new(memory(&[0x90, 0x90, 0xC3, 0x90, 0xCC, 0x90]), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(
            crate::instructions::DecodeMode::X86_32,
        )))
        .unwrap();
    assert!(!editor.start_last_search_count(), "there is no query yet");
    let count = |editor: &mut Editor<MemorySource>| {
        while editor.is_searching() {
            if let Some(SearchProgress::Counted(total)) = editor.step_search(64).unwrap() {
                return total;
            }
        }
        unreachable!("a count ends with its total");
    };
    let nops = editor
        .instruction_pattern_request(
            "nop",
            crate::instructions::DecodeMode::X86_32,
            InstructionSearchStep::Command,
        )
        .unwrap();
    editor.start_search_count(nops.clone());
    assert_eq!(count(&mut editor), 4);
    editor.start_search(nops);
    while editor.is_searching() {
        editor.step_search(64).unwrap();
    }
    assert!(editor.start_last_search_count());
    assert_eq!(count(&mut editor), 4);

    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(0xCC)).unwrap();
    editor.start_search_count(SearchRequest::bytes(vec![0xCC]).unwrap());
    assert_eq!(count(&mut editor), 2);
    editor.start_search_count(SearchRequest::bytes(vec![0xCC]).unwrap());
    editor.cancel_search();
    assert!(!editor.is_searching() && editor.running_search_count().is_none());
}

/// The expected hits come from comparing whole words at every offset, so the
/// two passes of the search cannot agree with each other by mistake.
#[test]
fn utf16_search_at_both_alignments_finds_the_nearest_word_match() {
    use crate::formats::Endian;

    for endian in [Endian::Little, Endian::Big] {
        let word = |pair: &[u8]| match endian {
            Endian::Little => u16::from_le_bytes([pair[0], pair[1]]),
            Endian::Big => u16::from_be_bytes([pair[0], pair[1]]),
        };
        let encode = |text: &str| -> Vec<u8> {
            text.encode_utf16()
                .flat_map(|unit| match endian {
                    Endian::Little => unit.to_le_bytes(),
                    Endian::Big => unit.to_be_bytes(),
                })
                .collect()
        };
        // U+4141 and U+6161 have letters in both bytes. Folding such a byte
        // would join different characters.
        let mut data = encode("xHi");
        data.push(0);
        data.extend(encode("hI䅁愀HihiHI慡"));
        data.push(b'h');
        data.extend(encode("Hi"));
        let mut document = memory(&data);
        for query in ["hi", "Hi", "h", "䅁", "愀H"] {
            let pattern = encode(query);
            for case in [SearchCase::Exact, SearchCase::AsciiInsensitive] {
                let fold = |unit: u16| match u8::try_from(unit) {
                    Ok(byte) if case == SearchCase::AsciiInsensitive => {
                        u16::from(byte.to_ascii_lowercase())
                    }
                    _ => unit,
                };
                let matches = |at: usize| {
                    data[at..at + pattern.len()]
                        .chunks(2)
                        .zip(pattern.chunks(2))
                        .all(|(found, wanted)| fold(word(found)) == fold(word(wanted)))
                };
                for (first, end) in [(0, data.len()), (3, data.len() - 1), (4, 9)] {
                    for direction in [SearchDirection::Forward, SearchDirection::Backward] {
                        for start in first..end {
                            let mut hits = (first..(end + 1).saturating_sub(pattern.len()))
                                .filter(|&at| matches(at));
                            let expected = match direction {
                                SearchDirection::Forward => hits.find(|&at| at >= start),
                                SearchDirection::Backward => hits.rfind(|&at| at <= start),
                            }
                            .map_or(SearchProgress::NotFound, |at| {
                                SearchProgress::Found(offset(at as u64))
                            });
                            let mut request = SearchRequest::utf16(
                                pattern.clone(),
                                endian,
                                Utf16Alignment::Both,
                                case,
                            )
                            .unwrap();
                            request.direction = direction;
                            request.scope = Some(offset(first as u64)..offset(end as u64));
                            for budget in [1, 2, 3, usize::MAX] {
                                let mut search =
                                    Search::from_request(&request, offset(start as u64), 0);
                                let actual = (0..=data.len())
                                    .map(|_| search.step(&mut document, budget).unwrap())
                                    .find(|progress| {
                                        !matches!(progress, SearchProgress::Pending { .. })
                                    });
                                assert_eq!(
                                    actual,
                                    Some(expected),
                                    "{query} {request:?}, start {start}, budget {budget}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn scoped_literal_search_matches_reference_windows_at_each_budget_and_direction() {
    let bytes = b"AaaaAAaBA";
    let mut document = memory(bytes);
    for direction in [SearchDirection::Forward, SearchDirection::Backward] {
        for case in [SearchCase::Exact, SearchCase::AsciiInsensitive] {
            for even in [false, true] {
                for first in 0..=bytes.len() {
                    for end in first..=bytes.len() {
                        for start in 0..=bytes.len() {
                            let mut candidates = bytes[first..end]
                                .windows(3)
                                .enumerate()
                                .map(|(delta, window)| (first + delta, window))
                                .filter(|(at, window)| {
                                    (!even || at % 2 == 0)
                                        && match case {
                                            SearchCase::Exact => *window == b"aAA",
                                            SearchCase::AsciiInsensitive => {
                                                window.eq_ignore_ascii_case(b"aAA")
                                            }
                                        }
                                })
                                .map(|(at, _)| at);
                            let expected = match direction {
                                SearchDirection::Forward => candidates.find(|at| *at >= start),
                                SearchDirection::Backward => candidates.rfind(|at| *at <= start),
                            }
                            .map_or(SearchProgress::NotFound, |at| {
                                SearchProgress::Found(offset(at as u64))
                            });
                            let mut request = SearchRequest::utf8("aAA".into(), case).unwrap();
                            request.direction = direction;
                            request.even = even;
                            request.scope = Some(offset(first as u64)..offset(end as u64));
                            for budget in [1, 2, usize::MAX] {
                                let mut search =
                                    Search::from_request(&request, offset(start as u64), 0);
                                let actual = (0..=bytes.len())
                                    .map(|_| search.step(&mut document, budget).unwrap())
                                    .find(|progress| {
                                        !matches!(progress, SearchProgress::Pending { .. })
                                    })
                                    .expect("scan terminates within the fixture length");
                                assert_eq!(
                                    actual, expected,
                                    "{request:?}, origin {start}, budget {budget}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn hex_search_pattern_is_canonical_and_bounded() {
    let literal = HexSearchPattern::parse("aB 01\tFF").unwrap();
    assert_eq!(literal.exact_bytes().unwrap(), [0xAB, 1, 0xFF]);
    assert_eq!(literal.to_string(), "AB 01 FF");
    assert_eq!(HexSearchPattern::parse("0xab, 0x1, 0xFF").unwrap(), literal);
    let masked = HexSearchPattern::parse("a? ?? ?f").unwrap();
    assert_eq!(masked.to_string(), "A? ?? ?F");
    assert_eq!(
        HexSearchPattern::parse(&masked.to_string()).unwrap(),
        masked
    );
    assert_eq!(masked.exact_bytes(), None);
    for invalid in [
        "",
        "?",
        "???",
        "0",
        "xx",
        "0x",
        "0x1234",
        "1 23",
        "1 2",
        "\u{ff11}\u{ff12}",
    ] {
        assert!(
            HexSearchPattern::parse(invalid).is_err(),
            "accepted {invalid}"
        );
    }
    assert!(matches!(
        HexSearchPattern::parse(&"??".repeat(MAX_SEARCH_PATTERN_BYTES + 1)),
        Err(Error::LimitExceeded { .. })
    ));
}

#[test]
fn masked_search_matches_naive_windows_in_both_directions_and_block_scopes() {
    let bytes = [0xA0, 0xA1, 0xA1, 0xA1, 0xBF, 0xB1, 0xA2, 0];
    let mut document = memory(&bytes);
    let pattern = HexSearchPattern::parse("A? ?? ?1").unwrap();
    for direction in [SearchDirection::Forward, SearchDirection::Backward] {
        for even in [false, true] {
            for first in 0..=bytes.len() {
                for end in first..=bytes.len() {
                    for start in 0..=bytes.len() {
                        let mut candidates = bytes[first..end]
                            .windows(3)
                            .enumerate()
                            .map(|(delta, window)| (first + delta, window))
                            .filter(|(at, window)| {
                                (!even || at % 2 == 0)
                                    && matches!(window[0], 0xA0..=0xAF)
                                    && matches!(window[2], 0xA1 | 0xB1)
                            })
                            .map(|(at, _)| at);
                        let expected = match direction {
                            SearchDirection::Forward => candidates.find(|at| *at >= start),
                            SearchDirection::Backward => candidates.rfind(|at| *at <= start),
                        }
                        .map_or(SearchProgress::NotFound, |at| {
                            SearchProgress::Found(offset(at as u64))
                        });
                        let mut request = SearchRequest::hex(&pattern);
                        request.direction = direction;
                        request.even = even;
                        request.scope = Some(offset(first as u64)..offset(end as u64));
                        for budget in [1, 2, usize::MAX] {
                            let mut search =
                                Search::from_request(&request, offset(start as u64), 0);
                            let actual = (0..=bytes.len())
                                .map(|_| search.step(&mut document, budget).unwrap())
                                .find(|progress| {
                                    !matches!(progress, SearchProgress::Pending { .. })
                                })
                                .expect("scan terminates within the fixture length");
                            assert_eq!(
                                actual, expected,
                                "{direction:?} {first}..{end} from {start}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn max_width_masked_search_carries_state_and_bounds_work_between_reads() {
    let width = MAX_SEARCH_PATTERN_BYTES;
    let mut bytes = vec![0x11; width + 8];
    let hit = 3;
    bytes[hit] = 0xAB;
    bytes[hit + width - 1] = 0xDF;
    let mut document = memory(&bytes);
    let pattern = HexSearchPattern::parse(&format!("A?{}?F", "??".repeat(width - 2))).unwrap();
    let mut request = SearchRequest::hex(&pattern);

    for (direction, start, first_step) in [
        (SearchDirection::Forward, 0, 1024),
        (
            SearchDirection::Backward,
            bytes.len() as u64,
            bytes.len() as u64 - 1024,
        ),
    ] {
        request.direction = direction;
        let mut search = Search::from_request(&request, offset(start), 0);
        assert_eq!(
            search.step(&mut document, usize::MAX).unwrap(),
            SearchProgress::Pending {
                next: offset(first_step)
            }
        );
        let result = (0..5)
            .map(|_| search.step(&mut document, usize::MAX).unwrap())
            .find(|progress| !matches!(progress, SearchProgress::Pending { .. }));
        assert_eq!(result, Some(SearchProgress::Found(offset(hit as u64))));
    }
}

#[test]
fn mapped_search_folds_each_side_once_across_chunks_and_in_both_directions() {
    let mut map = std::array::from_fn(|index| index as u8);
    for byte in [0x80, 0x81, 0x82] {
        map[byte] = 0x90;
    }
    map[0x90] = 0x91;
    map[b'Q' as usize] = 0xA0;
    map[b'q' as usize] = 0xA0;
    let mut document = memory(&[0x90, b'Q', 0x81, b'q', 0x82, b'Q']);
    let mut request = SearchRequest::mapped_bytes(vec![0x80, b'Q'], map.into()).unwrap();

    for (direction, start, expected) in [
        (SearchDirection::Forward, 0, 2),
        (SearchDirection::Backward, 5, 4),
    ] {
        request.direction = direction;
        for budget in [1, 2, 6] {
            let mut search = Search::from_request(&request, offset(start), document.generation());
            let result = (0..document.len())
                .map(|_| search.step(&mut document, budget).unwrap())
                .find(|progress| !matches!(progress, SearchProgress::Pending { .. }));
            assert_eq!(result, Some(SearchProgress::Found(offset(expected))));
        }
    }
}

#[test]
fn mapped_whole_byte_masks_fold_exact_bytes_once_in_each_direction() {
    let mut map = std::array::from_fn(|byte| byte as u8);
    map[usize::from(b'A')] = b'B';
    map[usize::from(b'a')] = b'B';
    map[usize::from(b'B')] = b'C';
    let units = [Some(b'A'), None, Some(b'A')];
    let pattern = HexSearchPattern::from_whole_bytes(&units).unwrap();
    assert_eq!(pattern.to_string(), "41 ?? 41");
    assert_eq!(pattern.whole_bytes().unwrap(), units);
    assert!(
        HexSearchPattern::parse("A? ?? 41")
            .unwrap()
            .whole_bytes()
            .is_none()
    );

    let bytes = b"xa\0aB\0BA\0Az".to_vec();
    for (direction, expected) in [
        (SearchDirection::Forward, 1),
        (SearchDirection::Backward, 7),
    ] {
        let mut document = Document::new(MemorySource::new(bytes.clone()));
        let mut request =
            SearchRequest::byte_units(&units, Some(std::sync::Arc::new(map))).unwrap();
        request.direction = direction;
        request.scope = Some(FileOffset::new(1)..FileOffset::new(10));
        let start = FileOffset::new(if direction == SearchDirection::Forward {
            0
        } else {
            10
        });
        let mut search = Search::from_request(&request, start, document.generation());
        let hit = loop {
            match search.step(&mut document, 1).unwrap() {
                SearchProgress::Pending { .. } => {}
                SearchProgress::Found(offset) => break offset,
                SearchProgress::NotFound
                | SearchProgress::Counted(_)
                | SearchProgress::DifferentByteMiss { .. } => {
                    panic!("expected a whole-byte mask match");
                }
            }
        };
        assert_eq!(hit, FileOffset::new(expected));
    }
}

#[test]
fn reverse_search_retains_prefix_across_bounded_reads_at_large_offsets() {
    let boundary = 1 << 32;
    let mut document = Document::new(HugeSource::new(u64::MAX));
    let mut request = SearchRequest::bytes(vec![0xFE, 0xFF, 0, 1]).unwrap();
    request.direction = SearchDirection::Backward;
    request.scope = Some(offset(boundary - 5)..offset(boundary + 5));
    let mut search = Search::from_request(&request, offset(boundary + 4), document.generation());
    assert_eq!(
        search.step(&mut document, 0).unwrap(),
        SearchProgress::Pending {
            next: offset(boundary + 5)
        }
    );
    assert_eq!(
        search.step(&mut document, 4).unwrap(),
        SearchProgress::Pending {
            next: offset(boundary + 1)
        }
    );
    assert_eq!(
        search.step(&mut document, 4).unwrap(),
        SearchProgress::Found(offset(boundary - 2))
    );
    assert_eq!(document.source().bytes_read, 8);

    request.scope = None;
    let mut near_end = Search::from_request(&request, offset(u64::MAX - 2), document.generation());
    assert_eq!(
        near_end.step(&mut document, 3).unwrap(),
        SearchProgress::Pending {
            next: offset(u64::MAX - 3)
        }
    );
    assert_eq!(document.source().largest_read, 4);
}

#[test]
fn search_resume_survives_canceled_replacement_and_resets_after_edit() {
    let mut editor = Editor::new(memory(b"a----a----a"), false);
    editor.start_search(SearchRequest::bytes(vec![b'a']).unwrap());
    assert_eq!(
        editor.step_search(99).unwrap(),
        Some(SearchProgress::Found(offset(0)))
    );
    editor.dispatch(Command::Move(7)).unwrap();
    editor.start_search(SearchRequest::bytes(vec![b'b']).unwrap());
    assert!(matches!(
        editor.step_search(1).unwrap(),
        Some(SearchProgress::Pending { .. })
    ));
    editor.cancel_search();
    assert_eq!(editor.cursor(), offset(7));
    assert_eq!(editor.last_search_hit(), Some(offset(0)));
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(99).unwrap(),
        Some(SearchProgress::Found(offset(5)))
    );
    assert_eq!(editor.cursor(), offset(5));

    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(b'x')).unwrap();
    assert_eq!(editor.last_search_hit(), None);
    editor.goto_expression("0").unwrap();
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(99).unwrap(),
        Some(SearchProgress::Found(offset(0)))
    );
    assert_eq!(logical(editor.document_mut()), b"a----x----a");
    assert!(editor.document().is_dirty());
}

fn assembled(source: &str, mode: instructions::DecodeMode, address: u64) -> Vec<u8> {
    assembly::assemble(
        source,
        mode,
        formats::Endian::Little,
        formats::VirtualAddress::new(address),
        |_| None,
    )
    .unwrap()
    .remove(0)
}

fn raw_code_editor(bytes: &[u8], mode: instructions::DecodeMode) -> Editor<MemorySource> {
    let mut editor = Editor::new(memory(bytes), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .dispatch(Command::SetRawBase(formats::VirtualAddress::new(0x1000)))
        .unwrap();
    editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
    editor.refresh_analysis();
    editor
}

fn finish_instruction_search(editor: &mut Editor<MemorySource>) -> Option<SearchProgress> {
    for _ in 0..512 {
        let progress = editor.step_search(1024).unwrap();
        if !matches!(progress, Some(SearchProgress::Pending { .. })) {
            return progress;
        }
    }
    panic!("instruction search did not settle");
}

#[test]
fn h19_instruction_selection_checks_both_edges_and_keeps_scope_after_a_mode_change() {
    use instructions::DecodeMode;
    let bytes: Vec<u8> =
        serde_json::from_str(include_str!("../../../tests/fixtures/h19-search.json")).unwrap();
    let mode = DecodeMode::X86_32;
    for (direction, origin, expected) in [
        (SearchDirection::Forward, 0, [12, 28, 44]),
        (SearchDirection::Backward, 127, [44, 28, 12]),
    ] {
        for step in [InstructionSearchStep::Command, InstructionSearchStep::Byte] {
            for (start, end) in [(0, 128), (12, 46), (12, 45), (13, 46)] {
                let mut editor = raw_code_editor(&bytes, mode);
                let mut request = editor
                    .instruction_search_request(
                        &[InstructionSearchPart {
                            source: "mov al,cl".into(),
                            candidate: 1,
                        }],
                        mode,
                        step,
                    )
                    .unwrap();
                request.direction = direction;
                if end != 128 {
                    request.scope = Some(offset(start)..offset(end));
                }
                editor.start_search_at(request, offset(origin));
                for hit in expected
                    .into_iter()
                    .filter(|&hit| hit >= start && hit + 2 <= end)
                {
                    assert_eq!(
                        finish_instruction_search(&mut editor),
                        Some(SearchProgress::Found(offset(hit))),
                        "{direction:?} {step:?} {start}..{end}"
                    );
                    assert_eq!(editor.last_search_match().unwrap().len, 2);
                    assert_eq!(editor.search_direction(), direction);
                    assert_eq!(editor.search_uses_block(), end != 128);
                    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
                    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
                }
                assert_eq!(
                    finish_instruction_search(&mut editor),
                    Some(SearchProgress::NotFound)
                );
                assert_eq!(logical(editor.document_mut()), bytes);
            }
        }
    }
}

#[test]
fn instruction_search_reassembles_x86_relative_targets_at_each_candidate_address() {
    use instructions::DecodeMode;

    let first = assembled("jmp 1010", DecodeMode::X86_32, 0x1000);
    let second = assembled("jmp 1010", DecodeMode::X86_32, 0x1008);
    assert_ne!(first, second);
    let mut bytes = first.clone();
    bytes.resize(8, 0x90);
    bytes.extend_from_slice(&second);
    let mut editor = raw_code_editor(&bytes, DecodeMode::X86_32);
    let request = editor
        .instruction_search_request(
            &[InstructionSearchPart {
                source: "jmp 1010".into(),
                candidate: 0,
            }],
            DecodeMode::X86_32,
            InstructionSearchStep::Command,
        )
        .unwrap();
    editor.start_search(request);
    assert_eq!(
        editor.step_search(first.len()).unwrap(),
        Some(SearchProgress::Found(offset(0)))
    );
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(64).unwrap(),
        Some(SearchProgress::Found(offset(8)))
    );
    assert_eq!(editor.last_search_match().unwrap().len, second.len() as u64);
}

#[test]
fn instruction_search_keeps_the_selected_near_branch_past_short_range() {
    use instructions::DecodeMode;

    // Both near JZ encodings target VA 1010h. The short JZ targets the same
    // address and is followed by RET, so changing the chosen form is observable.
    let mut bytes = vec![0xcc; 0x10b];
    bytes[8..15].copy_from_slice(&[0x0f, 0x84, 2, 0, 0, 0, 0xc3]);
    bytes[0x20..0x23].copy_from_slice(&[0x74, 0xee, 0xc3]);
    bytes[0x100..0x107].copy_from_slice(&[0x0f, 0x84, 0x0a, 0xff, 0xff, 0xff, 0xc3]);
    let near_then_ret = [
        InstructionSearchPart {
            source: "jz 1010".into(),
            candidate: 1,
        },
        InstructionSearchPart {
            source: "ret".into(),
            candidate: 0,
        },
    ];
    for (direction, start, hits) in [
        (SearchDirection::Forward, 0, [8, 0x100]),
        (SearchDirection::Backward, 0x10a, [0x100, 8]),
    ] {
        for step in [InstructionSearchStep::Command, InstructionSearchStep::Byte] {
            let mut editor = raw_code_editor(&bytes, DecodeMode::X86_32);
            let mut request = editor
                .instruction_search_request(&near_then_ret, DecodeMode::X86_32, step)
                .unwrap();
            request.direction = direction;
            editor.dispatch(Command::Goto(offset(start))).unwrap();
            editor.start_search(request);
            for hit in hits {
                assert_eq!(
                    finish_instruction_search(&mut editor),
                    Some(SearchProgress::Found(offset(hit))),
                    "{direction:?} {step:?}"
                );
                assert_eq!(editor.last_search_match().unwrap().len, 7);
                assert_eq!(editor.repeat_search(), SearchRepeat::Started);
            }
            assert_eq!(
                finish_instruction_search(&mut editor),
                Some(SearchProgress::NotFound)
            );
        }
    }
}

#[test]
fn instruction_search_uses_only_the_predicate_bits_for_named_comparisons() {
    use instructions::DecodeMode;

    // Each case has a canonical match, a different predicate, a different
    // register, and a match with nonzero ignored bits in its immediate.
    let cases = [
        (
            DecodeMode::X86_16,
            "cmpnltps xmm1,xmm2",
            "cmpps xmm1,xmm2,5",
            [
                &[0x0f, 0xc2, 0xca, 0x05][..],
                &[0x0f, 0xc2, 0xca, 0xfc],
                &[0x0f, 0xc2, 0xc9, 0xfd],
                &[0x0f, 0xc2, 0xca, 0xfd],
            ],
        ),
        (
            DecodeMode::X86_64,
            "vcmpge_oqps xmm1,xmm2,xmm3",
            "vcmpps xmm1,xmm2,xmm3,1d",
            [
                &[0xc5, 0xe8, 0xc2, 0xcb, 0x1d][..],
                &[0xc5, 0xe8, 0xc2, 0xcb, 0x2d],
                &[0xc5, 0xe8, 0xc2, 0xca, 0x3d],
                &[0xc5, 0xe8, 0xc2, 0xcb, 0x3d],
            ],
        ),
    ];
    for (mode, named, numeric, rows) in cases {
        let bytes = rows.concat();
        let width = rows[0].len() as u64;
        let mut editor = raw_code_editor(&bytes, mode);
        let query = |source: &str| {
            [InstructionSearchPart {
                source: source.into(),
                candidate: 0,
            }]
        };
        assert_eq!(
            editor
                .instruction_search_preview(&query(named), mode)
                .unwrap(),
            rows[0]
        );

        for (source, step, expected) in [
            (named, InstructionSearchStep::Command, &[0, 3 * width][..]),
            (named, InstructionSearchStep::Byte, &[0, 3 * width][..]),
            (numeric, InstructionSearchStep::Command, &[0][..]),
        ] {
            editor.dispatch(Command::Goto(offset(0))).unwrap();
            let request = editor
                .instruction_search_request(&query(source), mode, step)
                .unwrap();
            editor.start_search(request);
            for (index, hit) in expected.iter().enumerate() {
                if index != 0 {
                    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
                }
                assert_eq!(
                    editor.step_search(128).unwrap(),
                    Some(SearchProgress::Found(offset(*hit)))
                );
                assert_eq!(editor.last_search_match().unwrap().len, width);
            }
            if source == numeric {
                assert_eq!(editor.repeat_search(), SearchRepeat::Started);
                assert_eq!(
                    editor.step_search(128).unwrap(),
                    Some(SearchProgress::NotFound)
                );
            } else {
                assert_eq!(editor.repeat_search(), SearchRepeat::Exhausted);
            }
        }

        editor.dispatch(Command::Goto(offset(0))).unwrap();
        editor.start_search(SearchRequest::bytes(rows[3].to_vec()).unwrap());
        assert_eq!(
            editor.step_search(128).unwrap(),
            Some(SearchProgress::Found(offset(3 * width)))
        );
        assert_eq!(logical(editor.document_mut()), bytes);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn instruction_search_distinguishes_command_and_byte_progression() {
    use instructions::DecodeMode;

    // The immediate contains 90h, but the next instruction is also a NOP.
    let bytes = [0xB8, 0x90, 0, 0, 0, 0x90];
    for (step, expected) in [
        (InstructionSearchStep::Command, 5),
        (InstructionSearchStep::Byte, 1),
    ] {
        let mut editor = raw_code_editor(&bytes, DecodeMode::X86_32);
        let request = editor
            .instruction_search_request(
                &[InstructionSearchPart {
                    source: "nop".into(),
                    candidate: 0,
                }],
                DecodeMode::X86_32,
                step,
            )
            .unwrap();
        editor.start_search(request);
        assert_eq!(
            editor.step_search(8).unwrap(),
            Some(SearchProgress::Found(offset(expected)))
        );
    }
}

#[test]
fn instruction_search_backward_skips_a_short_tail_and_repeats_on_aarch64() {
    use instructions::DecodeMode;

    // Two NOP/RET pairs followed by a short tail. The active block ends
    // inside that tail and the initial cursor lies outside the block.
    let bytes = [
        0x1f, 0x20, 0x03, 0xd5, 0xc0, 0x03, 0x5f, 0xd6, 0x1f, 0x20, 0x03, 0xd5, 0xc0, 0x03, 0x5f,
        0xd6, 0xcc, 0xcc, 0xcc,
    ];
    for step in [InstructionSearchStep::Command, InstructionSearchStep::Byte] {
        let mut editor = raw_code_editor(&bytes, DecodeMode::Aarch64);
        let mut request = editor
            .instruction_search_request(
                &[
                    InstructionSearchPart {
                        source: "nop".into(),
                        candidate: 0,
                    },
                    InstructionSearchPart {
                        source: "ret".into(),
                        candidate: 0,
                    },
                ],
                DecodeMode::Aarch64,
                step,
            )
            .unwrap();
        request.direction = SearchDirection::Backward;
        request.scope = Some(offset(0)..offset(18));
        editor.dispatch(Command::Goto(offset(18))).unwrap();
        editor.start_search(request);
        assert!(matches!(
            editor.step_search(0).unwrap(),
            Some(SearchProgress::Pending { .. })
        ));
        let mut scan = || {
            for _ in 0..96 {
                let progress = editor.step_search(1).unwrap().unwrap();
                if !matches!(progress, SearchProgress::Pending { .. }) {
                    return progress;
                }
            }
            panic!("backward scan did not finish in 96 steps");
        };
        assert_eq!(scan(), SearchProgress::Found(offset(8)), "{step:?}");
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        assert_eq!(
            editor.step_search(128).unwrap(),
            Some(SearchProgress::Found(offset(0))),
            "{step:?}"
        );
        assert_eq!(editor.repeat_search(), SearchRepeat::Exhausted);
    }
}

#[test]
fn instruction_search_backward_command_repeat_avoids_the_previous_immediate() {
    use instructions::DecodeMode;

    // MOV EAX,0x90000000; NOP. The final immediate byte resembles a NOP.
    let bytes = [0xB8, 0, 0, 0, 0x90, 0x90];
    for (step, expected) in [
        (InstructionSearchStep::Command, SearchProgress::NotFound),
        (
            InstructionSearchStep::Byte,
            SearchProgress::Found(offset(4)),
        ),
    ] {
        let mut editor = raw_code_editor(&bytes, DecodeMode::X86_32);
        let request = editor
            .instruction_search_request(
                &[InstructionSearchPart {
                    source: "nop".into(),
                    candidate: 0,
                }],
                DecodeMode::X86_32,
                step,
            )
            .unwrap();
        editor.dispatch(Command::Goto(offset(5))).unwrap();
        editor.start_search(request);
        assert_eq!(
            editor.step_search(8).unwrap(),
            Some(SearchProgress::Found(offset(5)))
        );
        assert_eq!(editor.reverse_search_direction(), SearchDirection::Backward);
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        assert_eq!(editor.step_search(8).unwrap(), Some(expected), "{step:?}");
    }
}

#[test]
fn instruction_search_template_skips_file_and_address_aliases() {
    use crate::search::InstructionSearchMapping;
    use formats::{FileRange, VirtualAddress};

    let mapping = |file, len, address, executable| InstructionSearchMapping {
        file: FileRange {
            offset: offset(file),
            len,
        },
        address: VirtualAddress::new(address),
        executable,
        origin: 0,
    };
    let executable = mapping(0x100, 24, 0x1001, true);
    let file_alias = mapping(0x100, 4, 0x3000, false);
    let address_alias = mapping(0x200, 8, 0x1005, false);
    let independent = mapping(0x300, 8, 0x4000, true);
    let first = |mappings: &[_], alignment| {
        InstructionSearchMapping::first_template_address(mappings, alignment).map(|a| a.get())
    };
    let regions = [address_alias, independent, file_alias, executable];
    assert_eq!(first(&regions, 1), Some(0x100d));
    assert_eq!(first(&regions, 4), Some(0x1010));
    let remaining_alias = mapping(0x208, 12, 0x100d, false);
    assert_eq!(
        first(&[executable, file_alias, address_alias, remaining_alias], 4),
        None
    );
    assert_eq!(
        first(
            &[
                executable,
                file_alias,
                address_alias,
                remaining_alias,
                independent
            ],
            4
        ),
        Some(0x4000)
    );
    assert_eq!(
        first(&[mapping(0x20, 1, u64::MAX, true)], 1),
        Some(u64::MAX)
    );
}

#[test]
fn instruction_search_respects_complete_mapped_instruction_spans() {
    use crate::assembly::CompiledInstruction;
    use crate::search::{
        InstructionPatternPlan, InstructionSearchContext, InstructionSearchData,
        InstructionSearchMapping, InstructionSearchRevision,
    };
    use formats::{Endian, FileRange, VirtualAddress};
    use instructions::DecodeMode;

    let mapping = |start, len, address| InstructionSearchMapping {
        file: FileRange {
            offset: offset(start),
            len,
        },
        address: VirtualAddress::new(address),
        executable: true,
        origin: 0,
    };
    let run = |sources: &[&str], mappings, bytes: &[u8]| {
        let parts = sources
            .iter()
            .map(|source| {
                let (instruction, mut candidates) = CompiledInstruction::new(
                    source,
                    DecodeMode::X86_32,
                    Endian::Little,
                    None,
                    VirtualAddress::new(0x1000),
                    |_: &str| None,
                )
                .unwrap();
                instruction
                    .select_encoding(VirtualAddress::new(0x1000), candidates.remove(0))
                    .unwrap()
            })
            .collect();
        let mut document = memory(bytes);
        let request = SearchRequest::instructions(InstructionPatternPlan {
            parts,
            revision: InstructionSearchRevision {
                document: document.revision().unwrap(),
                context: InstructionSearchContext {
                    interpretation_revision: 0,
                    hiew_x86: false,
                },
            },
            mode: DecodeMode::X86_32,
            endian: Endian::Little,
            cpu: None,
            arm_revision: None,
            mappings,
            data: InstructionSearchData::checked(Vec::new(), false),
            raw_base: None,
            object: None,
            step: InstructionSearchStep::Command,
        })
        .unwrap();
        let mut search = Search::from_request(&request, offset(0), document.generation());
        search.step(&mut document, 16).unwrap()
    };
    assert_eq!(
        run(
            &["nop", "nop"],
            vec![mapping(0, 1, 0x1000), mapping(1, 1, 0x1001)],
            &[0x90, 0x90]
        ),
        SearchProgress::Found(offset(0))
    );
    assert_eq!(
        run(
            &["nop", "nop"],
            vec![mapping(0, 1, 0x1000), mapping(1, 1, 0x2000)],
            &[0x90, 0x90]
        ),
        SearchProgress::NotFound
    );
    // The MOV endpoints are mapped, but the middle is absent or doubly mapped.
    for mappings in [
        vec![mapping(0, 1, 0x1000), mapping(4, 1, 0x1004)],
        vec![mapping(0, 5, 0x1000), mapping(2, 1, 0x2000)],
        vec![mapping(0, 5, 0x1000), mapping(5, 1, 0x1002)],
        vec![
            mapping(0, 5, 0x1000),
            InstructionSearchMapping {
                executable: false,
                ..mapping(5, 1, 0x1002)
            },
        ],
    ] {
        assert_eq!(
            run(
                &["mov eax,012345678"],
                mappings,
                &[0xb8, 0x78, 0x56, 0x34, 0x12, 0xcc]
            ),
            SearchProgress::NotFound
        );
    }
    // The one-byte first region must not consume the next region as a MOV immediate.
    assert_eq!(
        run(
            &["nop"],
            vec![mapping(0, 1, 0x1000), mapping(1, 5, 0x2000)],
            &[0xb8, 0x90, 0, 0, 0, 0xcc]
        ),
        SearchProgress::Found(offset(1))
    );
}

#[test]
fn instruction_search_crosses_sparse_gaps_and_aliases_within_its_budget() {
    use crate::assembly::CompiledInstruction;
    use crate::search::{
        InstructionPatternPlan, InstructionSearchContext, InstructionSearchData,
        InstructionSearchMapping, InstructionSearchRevision,
    };
    use formats::{Endian, FileRange, VirtualAddress};
    use instructions::DecodeMode;

    const FAR: u64 = 1 << 33;

    struct SparseCode;

    impl ByteSource for SparseCode {
        fn len(&self) -> u64 {
            FAR * 2
        }

        fn read_at(&mut self, start: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            let start = start.get();
            let end = start + out.len() as u64;
            match start {
                0..=3 if end <= 4 => {
                    out.copy_from_slice(&[0xcc, 0xcc, 0x90, 0xc3][start as usize..end as usize]);
                }
                FAR.. if end <= FAR + 4 => out.copy_from_slice(
                    &[0x90, 0xc3, 0xcc, 0xcc][(start - FAR) as usize..(end - FAR) as usize],
                ),
                _ => return Err(io::Error::other("search read a gap or ambiguous mapping")),
            }
            Ok(out.len())
        }
    }

    let mode = DecodeMode::X86_64;
    let endian = Endian::Little;
    let template = VirtualAddress::new(0x1000);
    let parts: Vec<_> = ["nop", "ret"]
        .iter()
        .map(|source| {
            let (compiled, candidates) =
                CompiledInstruction::new(source, mode, endian, None, template, |_: &str| None)
                    .unwrap();
            compiled
                .select_encoding(template, candidates.into_iter().next().unwrap())
                .unwrap()
        })
        .collect();
    let range = |start, len| FileRange {
        offset: offset(start),
        len,
    };
    let mapping = |start, len, address, executable| InstructionSearchMapping {
        file: range(start, len),
        address: VirtualAddress::new(address),
        executable,
        origin: 0,
    };
    let gap = FAR - 4;
    for (middle, inline_data) in [
        (vec![], vec![]),
        (vec![mapping(4, gap, 0x1004, false)], vec![]),
        (
            vec![
                mapping(4, gap, 0x1004, true),
                mapping(4, gap, FAR * 2, false),
            ],
            vec![],
        ),
        (
            vec![
                mapping(4, gap, 0x1004, true),
                mapping(FAR + 4, gap, 0x1004, false),
            ],
            vec![],
        ),
        (vec![mapping(4, gap, 0x1004, true)], vec![range(4, gap)]),
    ] {
        let mut document = Document::new(SparseCode);
        let mut mappings = vec![
            mapping(FAR, 4, 0x1000 + FAR, true),
            mapping(0, 4, 0x1000, true),
        ];
        mappings.extend(middle);
        for step in [InstructionSearchStep::Byte, InstructionSearchStep::Command] {
            let mut request = SearchRequest::instructions(InstructionPatternPlan {
                parts: parts.clone(),
                revision: InstructionSearchRevision {
                    document: document.revision().unwrap(),
                    context: InstructionSearchContext {
                        interpretation_revision: 0,
                        hiew_x86: false,
                    },
                },
                mode,
                endian,
                cpu: None,
                arm_revision: None,
                mappings: mappings.clone(),
                data: InstructionSearchData::checked(inline_data.clone(), false),
                raw_base: None,
                object: None,
                step,
            })
            .unwrap();
            for (direction, start, scope, expected) in [
                (SearchDirection::Forward, 3, 2..FAR + 2, Some(FAR)),
                (SearchDirection::Backward, FAR - 1, 2..FAR + 2, Some(2)),
                (SearchDirection::Forward, FAR / 2, 3..FAR + 1, None),
                (SearchDirection::Backward, FAR / 2, 3..FAR + 2, None),
            ] {
                request.direction = direction;
                request.scope = Some(offset(scope.start)..offset(scope.end));
                let mut search =
                    Search::from_request(&request, offset(start), document.generation());
                let finished = (0..32)
                    .map(|_| search.step(&mut document, 1).unwrap())
                    .find(|progress| !matches!(progress, SearchProgress::Pending { .. }));
                assert_eq!(
                    finished,
                    Some(
                        expected.map_or(SearchProgress::NotFound, |hit| SearchProgress::Found(
                            offset(hit)
                        ))
                    ),
                    "{direction:?} {step:?} from {start:x}"
                );
            }
        }
    }
}

#[test]
fn instruction_search_rejects_ready_and_pending_results_after_decode_changes() {
    use formats::{Endian, VirtualAddress};
    use instructions::DecodeMode;

    for (change, restore) in [
        (
            Command::SetRawBase(VirtualAddress::new(0x2000)),
            Command::SetRawBase(VirtualAddress::new(0x1000)),
        ),
        (
            Command::SetDecodeMode(Some(DecodeMode::X86_16)),
            Command::SetDecodeMode(Some(DecodeMode::X86_32)),
        ),
        (
            Command::SetEndian(Some(Endian::Big)),
            Command::SetEndian(None),
        ),
    ] {
        for ready in [false, true] {
            let mut editor = raw_code_editor(&[0xcc, 0x90, 0xcc], DecodeMode::X86_32);
            editor.start_search(SearchRequest::bytes(vec![0xcc]).unwrap());
            assert_eq!(
                editor.step_search(8).unwrap(),
                Some(SearchProgress::Found(offset(0)))
            );
            let request = editor
                .instruction_search_request(
                    &[InstructionSearchPart {
                        source: "nop".into(),
                        candidate: 0,
                    }],
                    DecodeMode::X86_32,
                    InstructionSearchStep::Command,
                )
                .unwrap();
            editor.start_search(request);
            let progress = editor.scan_search(if ready { 8 } else { 1 }).unwrap();
            if ready {
                assert_eq!(progress, Some(SearchProgress::Found(offset(1))));
            } else {
                assert!(matches!(progress, Some(SearchProgress::Pending { .. })));
            }
            editor.dispatch(change).unwrap();
            editor.dispatch(restore).unwrap();
            let stale = if ready {
                editor.accept_search_result()
            } else {
                editor.scan_search(8)
            };
            assert!(
                matches!(stale, Err(Error::Analysis(_))),
                "{change:?}: {stale:?}"
            );
            assert_eq!(editor.cursor(), offset(0));
            assert_eq!(editor.last_search_hit(), Some(offset(0)));
            assert_eq!(editor.repeat_search(), SearchRepeat::Started);
            assert_eq!(
                editor.step_search(8).unwrap(),
                Some(SearchProgress::Found(offset(2)))
            );
            assert!(!editor.document().is_dirty());
        }
    }
}

#[test]
fn instruction_search_repeat_and_highlight_expire_after_edits_or_replacement() {
    use formats::VirtualAddress;
    use instructions::DecodeMode;

    for changed in ["edit", "replacement", "base"] {
        let mut editor = raw_code_editor(&[0x90, 0x90, 0xcc], DecodeMode::X86_32);
        let request = editor
            .instruction_search_request(
                &[InstructionSearchPart {
                    source: "nop".into(),
                    candidate: 0,
                }],
                DecodeMode::X86_32,
                InstructionSearchStep::Command,
            )
            .unwrap();
        editor.start_search(request.clone());
        assert_eq!(
            editor.step_search(8).unwrap(),
            Some(SearchProgress::Found(offset(0)))
        );
        match changed {
            "edit" => editor.document_mut().overwrite(offset(1), &[0xc3]).unwrap(),
            "replacement" => *editor.document_mut() = memory(&[0x90, 0x90, 0xcc]),
            "base" => {
                editor
                    .dispatch(Command::SetRawBase(VirtualAddress::new(0x2000)))
                    .unwrap();
            }
            _ => unreachable!(),
        }
        assert_eq!(editor.highlighted_search_match(), None, "{changed}");
        editor.reset_search_origin();
        editor.restart_search_at_boundary();
        assert_eq!(editor.repeat_search(), SearchRepeat::NoQuery, "{changed}");
        editor.start_search(request);
        assert!(editor.step_search(8).is_err(), "{changed}");
        assert_eq!(editor.cursor(), offset(0));
    }
}

#[test]
fn instruction_search_obeys_read_budget_in_both_directions() {
    use formats::VirtualAddress;
    use instructions::DecodeMode;

    struct Counted {
        bytes: MemorySource,
        read: usize,
    }

    impl ByteSource for Counted {
        fn len(&self) -> u64 {
            self.bytes.len()
        }

        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            self.read += out.len();
            self.bytes.read_at(offset, out)
        }
    }

    // MOV EAX,12345678h; RET. The two-instruction match must cross
    // several read steps even when its first instruction starts at the cursor.
    let mut fixture = vec![0xcc; 70];
    fixture[32..38].copy_from_slice(&[0xb8, 0x78, 0x56, 0x34, 0x12, 0xc3]);
    let parts = [
        InstructionSearchPart {
            source: "mov eax,012345678".into(),
            candidate: 0,
        },
        InstructionSearchPart {
            source: "ret".into(),
            candidate: 0,
        },
    ];
    for (direction, start) in [
        (SearchDirection::Forward, 32),
        (SearchDirection::Backward, 69),
    ] {
        for step in [InstructionSearchStep::Command, InstructionSearchStep::Byte] {
            for budget in [1, 3] {
                let mut editor = Editor::new(
                    Document::new(Counted {
                        bytes: MemorySource::new(fixture.clone()),
                        read: 0,
                    }),
                    false,
                );
                editor
                    .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
                    .unwrap();
                editor
                    .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
                    .unwrap();
                editor.dispatch(Command::Goto(offset(start))).unwrap();
                let mut request = editor
                    .instruction_search_request(&parts, DecodeMode::X86_32, step)
                    .unwrap();
                request.direction = direction;
                request.scope = Some(offset(8)..offset(70));
                editor.start_search(request);
                let initial = editor.document().source().read;
                assert!(matches!(
                    editor.step_search(0).unwrap(),
                    Some(SearchProgress::Pending { .. })
                ));
                assert_eq!(editor.document().source().read, initial);
                let result = (0..20_000).find_map(|_| {
                    let before = editor.document().source().read;
                    let progress = editor.step_search(budget).unwrap().unwrap();
                    let read = editor.document().source().read - before;
                    assert!(
                        read <= budget,
                        "{direction:?} {step:?} read {read} bytes with budget {budget}"
                    );
                    (!matches!(progress, SearchProgress::Pending { .. })).then_some(progress)
                });
                assert_eq!(
                    result,
                    Some(SearchProgress::Found(offset(32))),
                    "{direction:?} {step:?} budget {budget}"
                );
                assert_eq!(editor.last_search_match().unwrap().len, 6);
                assert!(!editor.document().is_dirty());
            }
        }
    }
}

#[test]
fn instruction_search_reassembles_aarch64_and_preserves_a_canceled_query() {
    use instructions::DecodeMode;

    let first = assembled("b 1010", DecodeMode::Aarch64, 0x1000);
    let second = assembled("b 1010", DecodeMode::Aarch64, 0x1008);
    assert_ne!(first, second);
    let mut bytes = first;
    bytes.extend_from_slice(&assembled("nop", DecodeMode::Aarch64, 0x1004));
    bytes.extend_from_slice(&second);
    let mut editor = raw_code_editor(&bytes, DecodeMode::Aarch64);
    let part = InstructionSearchPart {
        source: "b 1010".into(),
        candidate: 0,
    };
    let request = editor
        .instruction_search_request(
            std::slice::from_ref(&part),
            DecodeMode::Aarch64,
            InstructionSearchStep::Command,
        )
        .unwrap();
    editor.start_search(request);
    assert_eq!(
        editor.step_search(4).unwrap(),
        Some(SearchProgress::Found(offset(0)))
    );
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert!(matches!(
        editor.step_search(1).unwrap(),
        Some(SearchProgress::Pending { .. })
    ));
    editor.cancel_search();
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(16).unwrap(),
        Some(SearchProgress::Found(offset(8)))
    );
}

#[test]
fn reversing_search_keeps_scope_and_overlaps_after_a_boundary_miss() {
    let mut editor = Editor::new(memory(b"aaaaaa"), false);
    let mut request = SearchRequest::bytes(b"aa".to_vec()).unwrap();
    request.scope = Some(offset(1)..offset(5));
    editor.start_search(request);
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::Found(offset(1)))
    );
    for expected in [2, 3] {
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        assert_eq!(
            editor.step_search(9).unwrap(),
            Some(SearchProgress::Found(offset(expected)))
        );
    }
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::NotFound)
    );
    assert_eq!(editor.repeat_search(), SearchRepeat::Exhausted);

    // Ordinary navigation preserves the previous hit as the reverse anchor.
    editor.dispatch(Command::Move(2)).unwrap();
    assert_eq!(editor.reverse_search_direction(), SearchDirection::Backward);
    assert_eq!(editor.cursor(), offset(5));
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::Found(offset(2)))
    );
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::Found(offset(1)))
    );
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::NotFound)
    );

    editor.goto_expression("1").unwrap();
    assert_eq!(editor.reverse_search_direction(), SearchDirection::Forward);
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::Found(offset(2)))
    );
    assert!(!editor.document().is_dirty());
}

#[test]
fn closing_search_with_the_same_area_keeps_the_accepted_block_bounds() {
    let source = b"aa--aa--aa";
    let mut editor = Editor::new(memory(source), false);
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    // The visible mark is now 8..10, but the saved query owns 0..6.
    for position in [8, 9] {
        editor.dispatch(Command::Goto(offset(position))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
    }
    let selection = editor.block_selection().unwrap();
    assert_eq!(
        (selection.range.offset, selection.range.len),
        (offset(8), 2)
    );
    editor.dispatch(Command::Goto(offset(0))).unwrap();
    let mut query = SearchRequest::bytes(b"aa".to_vec())
        .unwrap()
        .with_non_overlapping_forward_repeat();
    query.scope = Some(offset(0)..offset(6));
    editor.start_search(query);
    assert_eq!(
        editor.step_search(32).unwrap(),
        Some(SearchProgress::Found(offset(0)))
    );
    editor
        .dismiss_search_prompt(SearchDirection::Forward, true)
        .unwrap();
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(32).unwrap(),
        Some(SearchProgress::Found(offset(4)))
    );
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(32).unwrap(),
        Some(SearchProgress::NotFound)
    );
    editor
        .dismiss_search_prompt(SearchDirection::Backward, true)
        .unwrap();
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(32).unwrap(),
        Some(SearchProgress::Found(offset(0)))
    );
    assert_eq!(editor.block_selection(), Some(selection));
    assert!(!editor.document().is_dirty());
    assert_eq!(editor.document().source().as_slice(), source);
}

#[test]
fn repeat_uses_a_new_fixed_block_from_its_directional_boundary() {
    let data = b"ABAB---ABAB---ABAB";
    let block = |start, len| {
        Command::SelectFileBlock(formats::FileRange {
            offset: offset(start),
            len,
        })
    };
    for (direction, origin, first, second, next_start, next_hit) in [
        (SearchDirection::Forward, 7, 7, 9, 0, 0),
        (SearchDirection::Backward, 10, 9, 7, 14, 16),
    ] {
        let mut editor = Editor::new(memory(data), false);
        editor.dispatch(block(7, 4)).unwrap();
        let mut request = SearchRequest::bytes(b"AB".to_vec()).unwrap();
        request.direction = direction;
        request.scope = Some(offset(7)..offset(11));
        editor.start_search_at(request, offset(origin));
        let hit = |at| Some(SearchProgress::Found(offset(at)));
        assert_eq!(editor.step_search(32).unwrap(), hit(first));

        // Clearing and reselecting the same bounds keeps the resume point.
        editor.dispatch(Command::ClearBlock).unwrap();
        editor.dispatch(block(7, 4)).unwrap();
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        assert_eq!(editor.step_search(32).unwrap(), hit(second));
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        assert_eq!(
            editor.step_search(32).unwrap(),
            Some(SearchProgress::NotFound)
        );
        assert_eq!(editor.repeat_search(), SearchRepeat::Exhausted);

        // A single marked byte cannot admit a two-byte match even if it
        // starts on a matching A. A new complete mark revives repeat.
        editor.dispatch(block(next_start, 1)).unwrap();
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        assert_eq!(
            editor.step_search(32).unwrap(),
            Some(SearchProgress::NotFound)
        );
        assert_eq!(editor.search_miss_boundary(), Some(offset(next_start)));
        editor.dispatch(block(next_start, 4)).unwrap();
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        assert_eq!(editor.step_search(32).unwrap(), hit(next_hit));
        assert_eq!(editor.search_direction(), direction);
        assert_eq!(editor.last_search_hit(), Some(offset(next_hit)));
        assert_eq!(editor.document().generation(), 0);
        assert_eq!(logical(editor.document_mut()), data);
    }
}

#[test]
fn a_new_search_scope_applies_to_the_repeat() {
    use crate::formats::FileRange;
    let mut editor = Editor::new(memory(b"aa--aa--aa"), false);
    assert!(!editor.set_search_scope(None).unwrap());
    editor.start_search(SearchRequest::bytes(b"aa".to_vec()).unwrap());
    assert_eq!(
        editor.step_search(16).unwrap(),
        Some(SearchProgress::Found(offset(0)))
    );
    let block = |start, len| FileRange {
        offset: offset(start),
        len,
    };
    assert!(editor.set_search_scope(Some(block(8, 3))).is_err());
    assert!(editor.set_search_scope(Some(block(u64::MAX, 2))).is_err());
    assert!(!editor.search_uses_block());

    // Limited to 0..4, the repeat after 0 finds nothing.
    assert!(editor.set_search_scope(Some(block(0, 4))).unwrap());
    assert!(!editor.set_search_scope(Some(block(0, 4))).unwrap());
    assert!(editor.search_uses_block());
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(16).unwrap(),
        Some(SearchProgress::NotFound)
    );
    assert_eq!(editor.repeat_search(), SearchRepeat::Exhausted);

    // Widened to the file, it continues after the last hit.
    assert!(editor.set_search_scope(None).unwrap());
    assert!(!editor.search_uses_block());
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(16).unwrap(),
        Some(SearchProgress::Found(offset(4)))
    );
    assert!(!editor.document().is_dirty());
}

#[test]
fn restarting_a_saved_search_uses_its_direction_and_keeps_scope() {
    let source = b"A--A--A--A---ABABA";
    let mut editor = Editor::new(memory(source), false);

    for (scope, forward, backward) in [(None, 0, 0x11), (Some(offset(3)..offset(7)), 3, 6)] {
        let mut request = SearchRequest::bytes(vec![b'A']).unwrap();
        request.scope = scope;
        editor.dispatch(Command::Goto(offset(6))).unwrap();
        editor.start_search(request);
        assert_eq!(
            editor.step_search(32).unwrap(),
            Some(SearchProgress::Found(offset(6)))
        );

        editor.dispatch(Command::Goto(offset(0x11))).unwrap();
        editor.restart_search_at_boundary();
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        assert_eq!(
            editor.step_search(32).unwrap(),
            Some(SearchProgress::Found(offset(forward)))
        );

        editor.dispatch(Command::Goto(offset(0))).unwrap();
        editor.restart_search_at_boundary();
        assert_eq!(editor.reverse_search_direction(), SearchDirection::Backward);
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        assert_eq!(
            editor.step_search(32).unwrap(),
            Some(SearchProgress::Found(offset(backward)))
        );
    }
    assert_eq!(logical(editor.document_mut()), source);
}

#[test]
fn goto_expressions_preserve_the_search_origin_until_an_explicit_reset() {
    let source = b"A--A--A--A---ABABA";
    let mut editor = Editor::new(memory(source), false);
    editor.start_search(SearchRequest::bytes(vec![b'A']).unwrap());
    assert_eq!(
        editor.step_search(32).unwrap(),
        Some(SearchProgress::Found(offset(0)))
    );
    for hit in [3, 6, 9] {
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        assert_eq!(
            editor.step_search(32).unwrap(),
            Some(SearchProgress::Found(offset(hit)))
        );
    }
    editor.goto_expression("2").unwrap();
    assert_eq!(editor.cursor(), offset(2));
    assert!(editor.goto_expression("200").is_err());
    assert_eq!(editor.cursor(), offset(2));
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(32).unwrap(),
        Some(SearchProgress::Found(offset(0xD)))
    );

    editor.dispatch(Command::Goto(offset(0))).unwrap();
    editor.reset_search_origin();
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(32).unwrap(),
        Some(SearchProgress::Found(offset(0)))
    );
    assert_eq!(logical(editor.document_mut()), source);
    assert!(!editor.document().is_dirty());
}

#[test]
fn different_byte_search_crosses_a_mark_and_preserves_the_saved_pattern() {
    let fixture = b"BAAACAD";
    let mut editor = Editor::new(memory(fixture), false);
    editor.start_search(SearchRequest::bytes(b"A".to_vec()).unwrap());
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::Found(offset(1)))
    );
    editor.dispatch(Command::ToggleBlock).unwrap();
    editor.dispatch(Command::Goto(offset(4))).unwrap();
    editor.dispatch(Command::ToggleBlock).unwrap();
    editor.dispatch(Command::Goto(offset(1))).unwrap();

    assert!(editor.start_different_byte_search().unwrap());
    assert!(editor.is_searching_different_byte());
    assert!(matches!(
        editor.step_search(2).unwrap(),
        Some(SearchProgress::Pending { .. })
    ));
    editor.cancel_search();
    assert_eq!(editor.cursor(), offset(1));
    assert_eq!(editor.last_search_hit(), Some(offset(1)));

    assert!(editor.start_different_byte_search().unwrap());
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::Found(offset(4)))
    );
    assert_eq!(editor.last_search_hit(), Some(offset(1)));
    assert!(editor.highlighted_search_match().is_none());
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::Found(offset(2)))
    );

    editor.reverse_search_direction();
    assert!(editor.start_different_byte_search().unwrap());
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::Found(offset(0)))
    );
    assert_eq!(editor.block_selection().unwrap().range.offset, offset(1));
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::Found(offset(1)))
    );

    editor.dispatch(Command::Goto(offset(0))).unwrap();
    assert!(editor.start_different_byte_search().unwrap());
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::DifferentByteMiss { boundary: None })
    );
    editor.reverse_search_direction();
    editor.dispatch(Command::Goto(offset(6))).unwrap();
    assert!(editor.start_different_byte_search().unwrap());
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::NotFound)
    );
    assert_eq!(logical(editor.document_mut()), fixture);
    assert!(!editor.document().is_dirty());

    let mut empty = Editor::new(memory(b""), true);
    assert!(empty.start_different_byte_search().unwrap());
    assert_eq!(
        empty.step_search(9).unwrap(),
        Some(SearchProgress::DifferentByteMiss {
            boundary: Some(offset(0))
        })
    );
    assert_eq!(empty.repeat_search(), SearchRepeat::NoQuery);
}

#[test]
fn different_byte_forward_miss_selects_eof_and_keeps_the_captured_query() {
    let fixture = b"AAAAAAAA";
    let mut editor = Editor::new(memory(fixture), false);
    let mut request = SearchRequest::bytes(b"A".to_vec()).unwrap();
    request.scope = Some(offset(2)..offset(5));
    editor.start_search(request);
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::Found(offset(2)))
    );
    assert!(editor.start_different_byte_search().unwrap());
    assert!(editor.search_uses_block());
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::NotFound)
    );
    assert_eq!(editor.cursor(), offset(7));
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(9).unwrap(),
        Some(SearchProgress::Found(offset(3)))
    );
    assert_eq!(logical(editor.document_mut()), fixture);
    assert!(!editor.document().is_dirty());
}

#[test]
fn different_byte_zero_miss_keeps_cursor_history_and_captured_pattern() {
    let source = b"A\0\0\0";
    for mode in [ViewMode::Hex, ViewMode::Text, ViewMode::Code] {
        let mut editor = Editor::new(memory(source), false);
        editor.dispatch(Command::SetMode(mode)).unwrap();
        let mut request = SearchRequest::bytes(vec![0]).unwrap();
        request.scope = Some(offset(1)..offset(3));
        editor.start_search(request);
        assert_eq!(
            editor.step_search(9).unwrap(),
            Some(SearchProgress::Found(offset(1)))
        );
        let hit = editor.highlighted_search_match();
        let history = editor.navigation_order();
        editor.dispatch(Command::Goto(offset(2))).unwrap();
        for accept in [false, true] {
            assert!(editor.start_different_byte_search().unwrap());
            assert_eq!(
                editor.scan_search(9).unwrap(),
                Some(SearchProgress::NotFound)
            );
            if accept {
                assert_eq!(
                    editor.accept_search_result().unwrap(),
                    Some(SearchProgress::DifferentByteMiss {
                        boundary: Some(offset(4))
                    })
                );
            } else {
                editor.cancel_search();
                assert_eq!(editor.accept_search_result().unwrap(), None);
            }
            assert_eq!(editor.cursor(), offset(2));
            assert_eq!(editor.highlighted_search_match(), hit);
            assert_eq!(editor.navigation_order(), history);
            assert!(editor.search_uses_block());
        }
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        assert_eq!(
            editor.step_search(9).unwrap(),
            Some(SearchProgress::Found(offset(2)))
        );
        assert_eq!(logical(editor.document_mut()), source);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn different_byte_search_backward_from_eof_skips_zero_bytes() {
    for (fixture, hit) in [
        (b"AB".as_slice(), Some(1)),
        (b"A\0", Some(0)),
        (b"\0\0", None),
    ] {
        let mut editor = Editor::new(memory(fixture), true);
        editor.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
        editor.dispatch(Command::GotoTextEof).unwrap();
        assert!(editor.start_different_byte_search().unwrap());
        assert_eq!(
            editor.step_search(9).unwrap(),
            Some(SearchProgress::DifferentByteMiss {
                boundary: Some(offset(2))
            })
        );
        editor.reverse_search_direction();
        assert!(editor.start_different_byte_search().unwrap());
        assert_eq!(
            editor.step_search(9).unwrap(),
            Some(hit.map_or(
                SearchProgress::DifferentByteMiss { boundary: None },
                |hit| { SearchProgress::Found(offset(hit)) }
            ))
        );
        assert_eq!(editor.cursor(), offset(hit.unwrap_or(2)));
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn interrupt_search_preserves_the_original_request_without_accepting_provisional_results() {
    let data = b"a--X----X--a";
    for budget in [0, 1, 64] {
        let mut editor = Editor::new(memory(data), false);
        editor.start_search(SearchRequest::bytes(b"a".to_vec()).unwrap());
        assert_eq!(
            editor.step_search(32).unwrap(),
            Some(SearchProgress::Found(offset(0)))
        );
        let mut query = SearchRequest::hex(&HexSearchPattern::parse("5?").unwrap());
        query.direction = SearchDirection::Backward;
        query.scope = Some(offset(1)..offset(8));
        editor.start_search_at(query, offset(data.len() as u64));
        let staged = editor.scan_search(budget).unwrap();
        if budget == 64 {
            assert_eq!(staged, Some(SearchProgress::Found(offset(3))));
        } else {
            assert!(matches!(staged, Some(SearchProgress::Pending { .. })));
        }
        editor.interrupt_search();
        assert!(!editor.is_searching());
        assert_eq!(editor.accept_search_result().unwrap(), None);
        assert_eq!(editor.cursor(), offset(0));
        assert_eq!(editor.last_search_hit(), Some(offset(0)));
        assert_eq!(editor.search_direction(), SearchDirection::Backward);
        assert!(editor.search_uses_block());
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        assert_eq!(
            editor.step_search(32).unwrap(),
            Some(SearchProgress::Found(offset(3)))
        );

        // Interrupting a repeat must not skip the next candidate, publish
        // a provisional miss or replace the accepted hit.
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        assert_eq!(
            editor.scan_search(32).unwrap(),
            Some(SearchProgress::NotFound)
        );
        editor.interrupt_search();
        assert_eq!(editor.search_miss_boundary(), None);
        assert_eq!(editor.last_search_hit(), Some(offset(3)));
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        assert_eq!(
            editor.step_search(32).unwrap(),
            Some(SearchProgress::NotFound)
        );
        assert_eq!(editor.search_miss_boundary(), Some(offset(1)));
        assert_eq!(editor.document().generation(), 0);
        assert_eq!(logical(editor.document_mut()), data);
    }
}

fn interrupt_after(editor: &mut Editor<MemorySource>, request: SearchRequest, budget: usize) {
    editor.start_search(request);
    if budget != 0 {
        editor.scan_search(budget).unwrap();
    }
    editor.interrupt_search();
}

#[test]
fn interrupted_position_is_separate_from_the_hit_the_cursor_and_repeat() {
    let mut data = vec![b'-'; 64];
    for at in [4, 60] {
        data[at] = b'a';
    }
    let forward = || SearchRequest::bytes(b"a".to_vec()).unwrap();
    let backward = || {
        let mut request = forward();
        request.direction = SearchDirection::Backward;
        request
    };
    let mut editor = Editor::new(memory(&data), false);
    let go = |editor: &mut Editor<MemorySource>| {
        editor.dispatch(Command::GotoInterruptedSearch).map(|_| ())
    };
    assert!(go(&mut editor).is_err());
    assert_eq!(editor.cursor(), offset(0));

    // A finished search leaves nothing to return to.
    editor.start_search(forward());
    editor.step_search(64).unwrap();
    assert_eq!(editor.last_search_hit(), Some(offset(4)));
    assert_eq!(editor.interrupted_search_position(), None);

    // Forward from the hit, stopped with the end of the file in sight.
    editor.dispatch(Command::Goto(offset(5))).unwrap();
    interrupt_after(&mut editor, forward(), 20);
    assert_eq!(editor.cursor(), offset(5));
    assert_eq!(editor.last_search_hit(), Some(offset(4)));
    assert_eq!(editor.interrupted_search_position(), Some(offset(25)));
    go(&mut editor).unwrap();
    assert_eq!(editor.cursor(), offset(25));
    assert_eq!(editor.last_search_hit(), Some(offset(4)));
    // Repeat still starts at the origin of the stopped query.
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(editor.interrupted_search_position(), None);
    editor.scan_search(10).unwrap();
    editor.interrupt_search();
    assert_eq!(editor.interrupted_search_position(), Some(offset(15)));
    editor.dispatch(Command::GotoLastSearchHit).unwrap();
    assert_eq!(editor.cursor(), offset(4));
    assert_eq!(editor.interrupted_search_position(), Some(offset(15)));

    // Other has no pattern. It neither replaces nor discards the position.
    assert!(editor.start_different_byte_search().unwrap());
    editor.interrupt_search();
    assert_eq!(editor.interrupted_search_position(), Some(offset(15)));

    // Backward, before the first read, after a part and over a ready result.
    editor.dispatch(Command::Goto(offset(50))).unwrap();
    for (budget, stopped) in [(0, 50), (10, 41), (64, 4)] {
        interrupt_after(&mut editor, backward(), budget);
        assert_eq!(editor.interrupted_search_position(), Some(offset(stopped)));
        assert_eq!(editor.cursor(), offset(50));
    }
    // An unpublished miss has read its whole area.
    editor.dispatch(Command::Goto(offset(3))).unwrap();
    interrupt_after(&mut editor, backward(), 64);
    assert_eq!(editor.interrupted_search_position(), Some(offset(0)));
    assert_eq!(editor.document().generation(), 0);
    assert_eq!(logical(editor.document_mut()), data);

    let mut empty = Editor::new(memory(b""), false);
    interrupt_after(&mut empty, forward(), 0);
    assert_eq!(empty.interrupted_search_position(), None);
}

#[test]
fn edits_areas_profiles_and_new_scans_discard_the_interrupted_position() {
    let request = |scope: Option<std::ops::Range<u64>>| {
        let mut request = SearchRequest::bytes(b"zz".to_vec()).unwrap();
        request.scope = scope.map(|range| offset(range.start)..offset(range.end));
        request
    };
    let stopped = |scope: Option<std::ops::Range<u64>>| {
        let mut editor = Editor::new(memory(&[b'-'; 64]), false);
        interrupt_after(&mut editor, request(scope), 8);
        assert!(editor.interrupted_search_position().is_some());
        editor
    };
    let block = |start, len| {
        Some(crate::formats::FileRange {
            offset: offset(start),
            len,
        })
    };

    // The position comes back neither after an edit nor after its undo.
    let mut editor = stopped(None);
    editor.document_mut().overwrite(offset(2), b"b").unwrap();
    assert_eq!(editor.interrupted_search_position(), None);
    let cursor = editor.cursor();
    assert!(editor.dispatch(Command::GotoInterruptedSearch).is_err());
    assert_eq!(editor.cursor(), cursor);
    editor.document_mut().undo().unwrap();
    assert_eq!(editor.interrupted_search_position(), None);

    // The area belongs to the stopped query.
    let mut editor = stopped(None);
    editor.set_search_scope(None).unwrap();
    assert!(editor.interrupted_search_position().is_some());
    editor.set_search_scope(block(8, 16)).unwrap();
    assert_eq!(editor.interrupted_search_position(), None);
    let mut editor = stopped(Some(8..40));
    assert_eq!(editor.interrupted_search_position(), Some(offset(16)));
    editor.set_search_scope(block(8, 32)).unwrap();
    assert!(editor.interrupted_search_position().is_some());
    editor.set_search_scope(None).unwrap();
    assert_eq!(editor.interrupted_search_position(), None);

    // The direction can change without another scan.
    let mut editor = stopped(None);
    editor.reverse_search_direction();
    assert!(editor.interrupted_search_position().is_some());

    // A new scan replaces it even if that scan fails or is discarded.
    editor.start_search(request(None));
    editor.cancel_search();
    assert_eq!(editor.interrupted_search_position(), None);

    // Reopened files start without a position.
    let mut editor = stopped(None);
    let visit = editor.take_file_visit_state().unwrap();
    let mut reopened = Editor::new(memory(&[b'-'; 64]), false);
    reopened.restore_file_visit_state(visit);
    assert_eq!(reopened.interrupted_search_position(), None);
}

#[test]
fn search_seed_reads_current_bytes_up_to_the_end() {
    let data: Vec<u8> = (0..=63).collect();
    let mut editor = Editor::new(memory(&data), false);
    for (at, short, long) in [(0, 16, 48), (16, 16, 48), (17, 16, 47), (60, 4, 4)] {
        editor.dispatch(Command::Goto(offset(at))).unwrap();
        for (seed, count) in [(SearchSeed::Short, short), (SearchSeed::Long, long)] {
            let start = at as usize;
            assert_eq!(
                editor.search_seed(seed).unwrap(),
                &data[start..start + count]
            );
        }
        assert_eq!(editor.cursor(), offset(at));
    }
    editor.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
    editor.dispatch(Command::GotoTextEof).unwrap();
    assert!(editor.search_seed(SearchSeed::Long).unwrap().is_empty());
    editor.document_mut().overwrite(offset(60), b"!").unwrap();
    editor.dispatch(Command::Goto(offset(60))).unwrap();
    assert_eq!(editor.search_seed(SearchSeed::Short).unwrap(), b"!=>?");
    assert!(!editor.is_searching());
}

#[test]
fn first_interrupted_search_can_repeat_but_stale_work_cannot() {
    for budget in [1, 32] {
        let mut editor = Editor::new(memory(b"xxa--a"), false);
        editor.start_search_at(SearchRequest::bytes(b"a".to_vec()).unwrap(), offset(3));
        editor.scan_search(budget).unwrap();
        editor.interrupt_search();
        assert_eq!(editor.last_search_hit(), None);
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        assert_eq!(
            editor.step_search(32).unwrap(),
            Some(SearchProgress::Found(offset(5)))
        );

        let mut editor = Editor::new(memory(b"xxa--a"), false);
        editor.start_search(SearchRequest::bytes(b"a".to_vec()).unwrap());
        editor.scan_search(budget).unwrap();
        editor.document_mut().overwrite(offset(2), b"b").unwrap();
        editor.interrupt_search();
        assert_eq!(editor.accept_search_result().unwrap(), None);
        assert_eq!(editor.repeat_search(), SearchRepeat::NoQuery);
        assert_eq!(editor.last_search_hit(), None);
    }
}

#[test]
fn discarding_a_ready_byte_search_preserves_the_prior_repeat_and_cursor() {
    let mut editor = Editor::new(memory(b"x--y--x"), false);
    editor.start_search(SearchRequest::bytes(b"x".to_vec()).unwrap());
    assert_eq!(
        editor.step_search(32).unwrap(),
        Some(SearchProgress::Found(offset(0)))
    );
    editor.start_search(SearchRequest::bytes(b"y".to_vec()).unwrap());
    assert_eq!(
        editor.scan_search(32).unwrap(),
        Some(SearchProgress::Found(offset(3)))
    );
    assert_eq!(editor.last_search_hit(), Some(offset(0)));
    assert_eq!(editor.cursor(), offset(0));
    editor.cancel_search();
    assert_eq!(editor.accept_search_result().unwrap(), None);
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        editor.step_search(32).unwrap(),
        Some(SearchProgress::Found(offset(6)))
    );
}

#[test]
fn accepting_a_ready_byte_search_rejects_a_changed_generation() {
    let mut editor = Editor::new(memory(b"x--y"), false);
    editor.start_search(SearchRequest::bytes(b"y".to_vec()).unwrap());
    assert_eq!(
        editor.scan_search(32).unwrap(),
        Some(SearchProgress::Found(offset(3)))
    );
    editor.document_mut().overwrite(offset(3), b"z").unwrap();
    assert!(matches!(
        editor.accept_search_result(),
        Err(Error::StaleSearch { .. })
    ));
    assert_eq!(editor.cursor(), offset(0));
    assert_eq!(editor.last_search_hit(), None);
    assert_eq!(editor.repeat_search(), SearchRepeat::NoQuery);
}

#[test]
fn accepting_a_ready_search_rejects_a_different_document_with_the_same_generation() {
    let mut editor = Editor::new(memory(b"x--y"), false);
    editor.start_search(SearchRequest::bytes(b"y".to_vec()).unwrap());
    assert_eq!(
        editor.scan_search(32).unwrap(),
        Some(SearchProgress::Found(offset(3)))
    );
    *editor.document_mut() = memory(b"x--z");
    assert!(matches!(
        editor.accept_search_result(),
        Err(Error::Analysis(_))
    ));
    assert_eq!(editor.cursor(), offset(0));
    assert_eq!(editor.last_search_hit(), None);
}

#[test]
fn block_tracks_reverse_and_crossing_motion_then_freezes_inclusive_boundaries() {
    let mut editor = Editor::new(memory(b"0123456789"), true);
    editor.dispatch(Command::Goto(offset(5))).unwrap();
    editor.dispatch(Command::ToggleBlock).unwrap();
    let block = editor.block_selection().unwrap();
    assert!(block.is_marking);
    assert_eq!((block.range.offset, block.range.len), (offset(5), 1));
    editor.dispatch(Command::Move(-3)).unwrap();
    let block = editor.block_selection().unwrap();
    assert_eq!((block.range.offset, block.range.len), (offset(2), 4));
    editor.dispatch(Command::Move(5)).unwrap();
    let block = editor.block_selection().unwrap();
    assert_eq!((block.range.offset, block.range.len), (offset(5), 3));

    assert!(matches!(
        editor.dispatch(Command::ExportBlock),
        Err(Error::Block(_))
    ));
    editor.dispatch(Command::ToggleBlock).unwrap();
    editor.dispatch(Command::Move(-7)).unwrap();
    let block = editor.block_selection().unwrap();
    assert!(!block.is_marking);
    assert_eq!((block.range.offset, block.range.len), (offset(5), 3));
    assert_eq!(
        editor.dispatch(Command::ExportBlock).unwrap(),
        Effect::ExportBlock(block.range)
    );
    editor
        .dispatch(Command::GotoBlockBoundary(BlockBoundary::Last))
        .unwrap();
    assert_eq!(editor.cursor(), offset(7));
    editor
        .dispatch(Command::GotoBlockBoundary(BlockBoundary::First))
        .unwrap();
    assert_eq!(editor.cursor(), offset(5));
    editor.dispatch(Command::Goto(offset(1))).unwrap();
    editor.dispatch(Command::ResizeBlock).unwrap();
    let resized = editor.block_selection().unwrap().range;
    assert_eq!((resized.offset, resized.len), (offset(1), 7));
    editor.dispatch(Command::ToggleBlock).unwrap();
    assert!(editor.block_selection().is_none());
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.document().is_dirty());
}

/// Mark from `from` to `to`, optionally fix the block, then move to `cursor`.
fn marked_block(from: u64, to: u64, fixed: bool, cursor: u64) -> Editor<MemorySource> {
    let bytes: Vec<u8> = (0x41..=0x50).collect();
    let mut editor = Editor::new(memory(&bytes), true);
    editor.dispatch(Command::Goto(offset(from))).unwrap();
    editor.dispatch(Command::ToggleBlock).unwrap();
    editor.dispatch(Command::Goto(offset(to))).unwrap();
    if fixed {
        editor.dispatch(Command::ToggleBlock).unwrap();
    }
    editor.dispatch(Command::Goto(offset(cursor))).unwrap();
    editor
}

fn block_bounds(editor: &Editor<MemorySource>) -> (u64, u64, bool) {
    let block = editor.block_selection().unwrap();
    let first = block.range.offset.get();
    (first, first + block.range.len - 1, block.is_marking)
}

#[test]
fn alt_star_moves_the_nearer_fixed_endpoint_like_hiew() {
    // (mark from, mark to, cursor) -> inclusive endpoints measured in HIEW 8.63.
    let cases = [
        (3, 5, 8, (3, 8)),
        (5, 3, 8, (3, 8)),
        (3, 5, 0, (0, 5)),
        (5, 3, 0, (0, 5)),
        (3, 8, 5, (5, 8)),
        (8, 3, 5, (5, 8)),
        (3, 8, 7, (3, 7)),
        (3, 7, 5, (3, 5)),
        (7, 3, 5, (3, 5)),
        (3, 8, 3, (3, 8)),
        (3, 8, 8, (3, 8)),
    ];
    for (from, to, cursor, expected) in cases {
        let mut editor = marked_block(from, to, true, cursor);
        editor.dispatch(Command::ResizeBlock).unwrap();
        let (first, last, marking) = block_bounds(&editor);
        assert_eq!(
            (first, last),
            expected,
            "mark {from}..{to}, cursor {cursor}"
        );
        assert!(!marking);
        assert_eq!(editor.cursor(), offset(cursor));
    }

    let mut editor = marked_block(3, 5, true, 8);
    editor.dispatch(Command::ResizeBlock).unwrap();
    editor.dispatch(Command::Goto(offset(1))).unwrap();
    editor.dispatch(Command::ResizeBlock).unwrap();
    assert_eq!(block_bounds(&editor), (1, 8, false));
    assert_eq!(editor.document().generation(), 0);
}

#[test]
fn alt_star_leaves_an_active_mark_tracking_the_cursor() {
    let mut editor = marked_block(3, 5, false, 5);
    editor.dispatch(Command::ResizeBlock).unwrap();
    assert_eq!(block_bounds(&editor), (3, 5, true));
    editor.dispatch(Command::Goto(offset(6))).unwrap();
    assert_eq!(block_bounds(&editor), (3, 6, true));
    editor.dispatch(Command::ToggleBlock).unwrap();
    assert_eq!(block_bounds(&editor), (3, 6, false));
}

#[test]
fn brackets_jump_to_the_mark_start_and_cursor_while_marking() {
    // HIEW 8.63 jumps to where marking started, even when that is the last byte.
    let mut editor = marked_block(5, 3, false, 3);
    editor
        .dispatch(Command::GotoBlockBoundary(BlockBoundary::First))
        .unwrap();
    assert_eq!(editor.cursor(), offset(5));
    assert_eq!(block_bounds(&editor), (5, 5, true));

    let mut editor = marked_block(5, 3, false, 3);
    editor
        .dispatch(Command::GotoBlockBoundary(BlockBoundary::Last))
        .unwrap();
    assert_eq!(editor.cursor(), offset(3));
    editor.dispatch(Command::Move(-1)).unwrap();
    assert_eq!(block_bounds(&editor), (2, 5, true));

    let mut editor = marked_block(3, 5, false, 5);
    editor
        .dispatch(Command::GotoBlockBoundary(BlockBoundary::First))
        .unwrap();
    assert_eq!(block_bounds(&editor), (3, 3, true));

    // A fixed block is normalized whichever way it was marked.
    let mut editor = marked_block(5, 3, true, 4);
    editor
        .dispatch(Command::GotoBlockBoundary(BlockBoundary::Last))
        .unwrap();
    assert_eq!(editor.cursor(), offset(5));
    editor
        .dispatch(Command::GotoBlockBoundary(BlockBoundary::First))
        .unwrap();
    assert_eq!(editor.cursor(), offset(3));
}

#[test]
fn block_resize_preserves_live_marks_and_adjusts_fixed_boundaries() {
    for (anchor, edge, direction) in [(3, 5, 1), (5, 3, -1)] {
        let start = || {
            let mut editor = Editor::new(memory(b"abcdefghijkl"), true);
            editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
            editor.dispatch(Command::Goto(offset(anchor))).unwrap();
            editor.dispatch(Command::ToggleBlock).unwrap();
            editor.dispatch(Command::Goto(offset(edge))).unwrap();
            editor
        };
        let mut live = start();
        let initial_mark = live.block_selection().unwrap();
        live.dispatch(Command::ResizeBlock).unwrap();
        assert_eq!(live.block_selection(), Some(initial_mark));
        assert_eq!(live.cursor(), offset(edge));
        live.dispatch(Command::Move(direction)).unwrap();
        let extended = live.block_selection().unwrap();
        assert!(extended.is_marking);
        assert_eq!(extended.range.len, 4);
        assert_eq!(live.document().generation(), 0);

        for (cursor, first, last) in [
            (0, 0, 5),
            (2, 2, 5),
            (3, 3, 5),
            (4, 3, 4),
            (5, 3, 5),
            (7, 3, 7),
            (11, 3, 11),
        ] {
            let mut fixed = start();
            fixed.dispatch(Command::ToggleBlock).unwrap();
            fixed.dispatch(Command::Goto(offset(cursor))).unwrap();
            fixed.dispatch(Command::ResizeBlock).unwrap();
            let mark = fixed.block_selection().unwrap();
            assert!(!mark.is_marking);
            assert_eq!(mark.range.offset, offset(first));
            assert_eq!(mark.range.len, last - first + 1);
            assert_eq!(fixed.cursor(), offset(cursor));
            assert_eq!(fixed.document().generation(), 0);
            assert!(!fixed.document().is_dirty());
        }
    }
}

#[test]
fn block_shift_moves_the_mark_and_never_the_bytes() {
    let start = |cursor| {
        let mut editor = Editor::new(memory(b"abcdefghijkl"), false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor.dispatch(Command::Goto(offset(3))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
        editor.dispatch(Command::Goto(offset(5))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
        editor.dispatch(Command::Goto(offset(cursor))).unwrap();
        editor
    };
    // The cursor stays on its byte of the block, or where it was outside it.
    for (cursor, delta, first, moved) in [
        (5, 4, 7, 9),
        (3, -3, 0, 0),
        (4, 6, 9, 10),
        (0, 6, 9, 0),
        (11, -3, 0, 11),
        (5, 0, 3, 5),
    ] {
        let mut editor = start(cursor);
        editor.dispatch(Command::ShiftBlock(delta)).unwrap();
        let mark = editor.block_selection().unwrap();
        assert_eq!((mark.range.offset, mark.range.len), (offset(first), 3));
        assert!(!mark.is_marking);
        assert_eq!(editor.cursor(), offset(moved));
        assert_eq!(editor.document().generation(), 0);
        assert!(!editor.document().is_dirty());
        assert!(!editor.is_editing());
        assert!(matches!(
            editor.dispatch(Command::Undo),
            Err(_) | Ok(Effect::None)
        ));
        assert_eq!(editor.block_selection(), Some(mark));
    }
    // A shift that crosses either end of the file changes nothing.
    for delta in [-4, 7, i64::MIN, i64::MAX] {
        let mut editor = start(5);
        let mark = editor.block_selection();
        assert!(matches!(
            editor.dispatch(Command::ShiftBlock(delta)),
            Err(Error::Block(_))
        ));
        assert_eq!(editor.block_selection(), mark);
        assert_eq!(editor.cursor(), offset(5));
    }
    // An unfinished mark, no mark and Text have no block to shift.
    let mut editor = start(5);
    editor.dispatch(Command::ClearBlock).unwrap();
    assert!(editor.dispatch(Command::ShiftBlock(1)).is_err());
    editor.dispatch(Command::ToggleBlock).unwrap();
    let mark = editor.block_selection();
    assert!(editor.dispatch(Command::ShiftBlock(1)).is_err());
    assert_eq!(editor.block_selection(), mark);
    for control in [ViewControl::ShiftBlockBack, ViewControl::ShiftBlockForward] {
        assert!(editor.view_control_unavailable(control).is_some());
        assert_eq!(start(5).view_control_unavailable(control), None);
    }
    let mut text = start(5);
    text.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
    assert!(text.dispatch(Command::ShiftBlock(1)).is_err());
}

#[test]
fn block_select_all_can_span_the_full_u64_file_domain_without_reads() {
    let mut empty = Editor::new(memory(b""), true);
    assert!(matches!(
        empty.dispatch(Command::ToggleBlock),
        Err(Error::Block(_))
    ));
    assert!(matches!(
        empty.dispatch(Command::SelectWholeBlock),
        Err(Error::Block(_))
    ));
    assert!(empty.block_selection().is_none());

    let mut editor = Editor::new(Document::new(HugeSource::new(u64::MAX)), true);
    editor.dispatch(Command::SelectWholeBlock).unwrap();
    let range = editor.block_selection().unwrap().range;
    assert_eq!(range.offset, offset(0));
    assert_eq!(range.end().unwrap(), offset(u64::MAX));
    editor
        .dispatch(Command::GotoBlockBoundary(BlockBoundary::Last))
        .unwrap();
    assert_eq!(editor.cursor(), offset(u64::MAX - 1));
    assert_eq!(editor.document().source().reads, 0);
}

#[test]
fn editor_retains_a_fixed_block_across_mode_and_edit_transactions() {
    let mut editor = Editor::new(memory(b"01234"), false);
    editor.dispatch(Command::ToggleBlock).unwrap();
    editor.dispatch(Command::Move(2)).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
    let block = editor.block_selection().unwrap();
    assert!(!block.is_marking);
    assert!(matches!(
        editor.dispatch(Command::ToggleBlock),
        Err(Error::Block(_))
    ));
    editor.dispatch(Command::Move(1)).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(b'X')).unwrap();
    assert_eq!(editor.block_selection(), Some(block));
    editor.dispatch(Command::DiscardEdit).unwrap();
    assert_eq!(editor.block_selection(), Some(block));
    assert_eq!(logical(editor.document_mut()), b"01234");
    editor.complete_save(MemorySource::new(vec![0]));
    assert!(editor.block_selection().is_none());
}

#[test]
fn browsing_files_preserves_the_document_and_is_unavailable_during_editing() {
    let mut editor = Editor::new(memory(b"abc"), false);
    editor.dispatch(Command::Goto(offset(1))).unwrap();
    assert_eq!(
        editor.dispatch(Command::BrowseFiles).unwrap(),
        Effect::BrowseFiles
    );
    assert_eq!(editor.cursor(), offset(1));
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(b'X')).unwrap();
    assert!(matches!(
        editor.dispatch(Command::BrowseFiles),
        Err(Error::EditingInProgress)
    ));
    assert!(editor.is_editing());
    assert_eq!(logical(editor.document_mut()), b"aXc");
    assert_eq!(editor.dispatch(Command::Save).unwrap(), Effect::Save);
}

#[test]
fn screen_export_requests_the_frontend_without_mutating_an_edit() {
    let mut editor = Editor::new(Document::new(MemorySource::new(vec![1, 2, 3])), false);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(0xa5)).unwrap();
    let cursor = editor.cursor();
    let generation = editor.document().generation();
    assert_eq!(
        editor.dispatch(Command::ExportScreen).unwrap(),
        Effect::ExportScreen
    );
    assert_eq!(editor.cursor(), cursor);
    assert_eq!(editor.document().generation(), generation);
    assert!(editor.is_editing());
    assert!(editor.document().is_dirty());
    let mut bytes = [0; 3];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    assert_eq!(bytes, [0xa5, 2, 3]);
}

#[test]
fn block_fill_is_one_reversible_edit_with_original_byte_provenance() {
    let mut editor = Editor::new(memory(b"0123456789"), false);
    editor.dispatch(Command::Goto(offset(6))).unwrap();
    editor.dispatch(Command::ToggleBlock).unwrap();
    editor.dispatch(Command::Goto(offset(2))).unwrap();
    editor.dispatch(Command::ToggleBlock).unwrap();
    let selection = editor.block_selection();
    let pattern = BlockPattern::new(&[0xAB, 0xCD]).unwrap();

    assert_eq!(
        editor.dispatch(Command::FillBlock(pattern)).unwrap(),
        Effect::None
    );
    assert_eq!(editor.block_fill_position(), Some((0, 5)));
    assert!(!editor.is_editing());
    assert_eq!(logical(editor.document_mut()), b"0123456789");
    assert_eq!(
        editor.advance_block_fill().unwrap(),
        BlockFillProgress::Complete { changed: true }
    );
    assert!(editor.is_editing());
    assert_eq!(editor.block_selection(), selection);
    assert_eq!(logical(editor.document_mut()), b"01\xAB\xCD\xAB\xCD\xAB789");

    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(editor.document_mut()), b"0123456789");
    editor.dispatch(Command::Redo).unwrap();
    editor.dispatch(Command::Goto(offset(3))).unwrap();
    assert!(editor.document().is_byte_modified(offset(3)));
    editor.dispatch(Command::RestoreByte).unwrap();
    assert!(!editor.document().is_byte_modified(offset(3)));
    assert_eq!(logical(editor.document_mut()), b"01\xAB3\xAB\xCD\xAB789");
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(editor.document_mut()), b"01\xAB\xCD\xAB\xCD\xAB789");
    editor.dispatch(Command::DiscardEdit).unwrap();
    assert_eq!(logical(editor.document_mut()), b"0123456789");
}

#[test]
fn a_random_fill_is_one_edit_with_the_bytes_of_its_seed() {
    let mut editor = Editor::new(memory(&[0x5a; 24]), false);
    let fill = Command::FillBlockRandom { seed: 1_234_567 };
    assert!(editor.dispatch(fill).is_err());
    editor.dispatch(Command::Goto(offset(3))).unwrap();
    editor.dispatch(Command::ToggleBlock).unwrap();
    assert!(editor.dispatch(fill).is_err());
    editor.dispatch(Command::Goto(offset(18))).unwrap();
    editor.dispatch(Command::ToggleBlock).unwrap();
    assert_eq!(editor.dispatch(fill).unwrap(), Effect::None);
    assert!(editor.is_editing());

    // The first two outputs of SplitMix64 for this seed.
    let mut expected = vec![0x5a; 24];
    expected[3..11].copy_from_slice(&6_457_827_717_110_365_317_u64.to_le_bytes());
    expected[11..19].copy_from_slice(&3_203_168_211_198_807_973_u64.to_le_bytes());
    assert_eq!(logical(editor.document_mut()), expected);
    for _ in 0..2 {
        editor.dispatch(Command::Undo).unwrap();
        assert_eq!(logical(editor.document_mut()), [0x5a; 24]);
        editor.dispatch(Command::Redo).unwrap();
        assert_eq!(logical(editor.document_mut()), expected);
    }
    // F3 finds the original byte under a random one.
    editor.dispatch(Command::Goto(offset(5))).unwrap();
    editor.dispatch(Command::RestoreByte).unwrap();
    expected[5] = 0x5a;
    assert_eq!(logical(editor.document_mut()), expected);
}

#[test]
fn a_random_fill_needs_a_writable_document() {
    let mut editor = Editor::new(memory(b"ABCD"), true);
    editor.dispatch(Command::SelectWholeBlock).unwrap();
    assert!(matches!(
        editor.dispatch(Command::FillBlockRandom { seed: 1 }),
        Err(Error::ReadOnly)
    ));
    assert_eq!(logical(editor.document_mut()), b"ABCD");
}

#[test]
fn checked_block_edits_reject_stale_interpretation_before_publication() {
    for transfer in [None, Some(BlockTransfer::Copy), Some(BlockTransfer::Move)] {
        let original = b"ABCDEFGHIJKL";
        let mut editor = Editor::new(memory(original), false);
        editor.dispatch(Command::Goto(offset(2))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
        editor.dispatch(Command::Goto(offset(4))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
        editor.dispatch(Command::Goto(offset(8))).unwrap();
        let revision = editor.document().revision().unwrap();
        if let Some(transfer) = transfer {
            editor
                .start_block_transfer(transfer, BlockPlacement::Overwrite)
                .unwrap();
            assert!(editor.publish_block_transfer().is_err());
            assert!(editor.check_block_transfer().unwrap());
        } else {
            editor
                .dispatch(Command::FillBlock(BlockPattern::new(&[0xfa]).unwrap()))
                .unwrap();
            assert!(editor.publish_block_fill().is_err());
            assert!(editor.check_block_fill().unwrap());
        }
        assert!(revision.matches(editor.document()));
        let selection = editor.block_selection();
        editor
            .dispatch(Command::SetDecodeMode(Some(
                crate::instructions::DecodeMode::X86_16,
            )))
            .unwrap();
        let publication = if transfer.is_some() {
            editor.publish_block_transfer()
        } else {
            editor.publish_block_fill()
        };
        assert!(publication.is_err());
        assert!(revision.matches(editor.document()));
        assert_eq!(editor.block_selection(), selection);
        assert_eq!(editor.cursor(), offset(8));
        assert!(!editor.is_editing());
        assert_eq!(logical(editor.document_mut()), original);
    }
}

#[test]
fn block_fill_checks_one_chunk_at_a_time_and_publishes_only_after_success() {
    struct SparseSource {
        len: u64,
        failure: Rc<Cell<Option<u64>>>,
        largest_read: Rc<Cell<usize>>,
    }

    impl ByteSource for SparseSource {
        fn len(&self) -> u64 {
            self.len
        }

        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            self.largest_read
                .set(self.largest_read.get().max(out.len()));
            if self
                .failure
                .get()
                .is_some_and(|failure| offset.get() >= failure)
            {
                return Err(io::Error::other("late block read failed"));
            }
            out.fill(0xEE);
            Ok(out.len())
        }
    }

    let first = (1 << 32) - 17;
    let span = 16 * 1024 * 1024 + 1;
    let failure = Rc::new(Cell::new(None));
    let largest_read = Rc::new(Cell::new(0));
    let source = SparseSource {
        len: first + span + 1,
        failure: Rc::clone(&failure),
        largest_read: Rc::clone(&largest_read),
    };
    let mut editor = Editor::new(Document::new(source), false);
    editor.dispatch(Command::Goto(offset(first))).unwrap();
    editor.dispatch(Command::ToggleBlock).unwrap();
    editor
        .dispatch(Command::Goto(offset(first + span - 1)))
        .unwrap();
    editor.dispatch(Command::ToggleBlock).unwrap();
    let original_generation = editor.document().generation();
    let pattern = BlockPattern::new(&[1, 2, 3]).unwrap();
    editor.dispatch(Command::FillBlock(pattern)).unwrap();
    assert_eq!(
        editor.advance_block_fill().unwrap(),
        BlockFillProgress::Checking {
            checked: MAX_READ_BYTES as u64,
            total: span
        }
    );
    editor.cancel_block_fill();
    assert!(editor.block_fill_position().is_none());
    assert_eq!(editor.document().generation(), original_generation);

    failure.set(Some(first + MAX_READ_BYTES as u64));
    editor.dispatch(Command::FillBlock(pattern)).unwrap();
    editor.advance_block_fill().unwrap();
    assert!(editor.advance_block_fill().is_err());
    assert!(editor.block_fill_position().is_none());
    assert_eq!(editor.document().generation(), original_generation);
    assert!(!editor.is_editing());
    assert!(!editor.document().is_dirty());

    failure.set(None);
    editor.dispatch(Command::FillBlock(pattern)).unwrap();
    while matches!(
        editor.advance_block_fill().unwrap(),
        BlockFillProgress::Checking { .. }
    ) {}
    assert_eq!(largest_read.get(), MAX_READ_BYTES);
    let mut bytes = [0; 4];
    let tail = first + span - 3;
    editor
        .document_mut()
        .read_at(offset(tail), &mut bytes)
        .unwrap();
    let phase = ((span - 3) % 3) as usize;
    assert_eq!(
        bytes,
        [
            pattern.bytes()[phase],
            pattern.bytes()[(phase + 1) % 3],
            pattern.bytes()[(phase + 2) % 3],
            0xEE
        ]
    );
    editor.dispatch(Command::Undo).unwrap();
    editor
        .document_mut()
        .read_at(offset(tail), &mut bytes)
        .unwrap();
    assert_eq!(bytes, [0xEE; 4]);
}

#[test]
fn block_fill_requires_a_finished_writable_mark_and_ignores_an_unchanged_pattern() {
    let zero = BlockPattern::new(&[0]).unwrap();
    assert!(BlockPattern::new(&[]).is_err());
    assert!(BlockPattern::new(&[0; MAX_BLOCK_PATTERN_BYTES + 1]).is_err());
    let mut readonly = Editor::new(memory(&[0; 5]), true);
    readonly.dispatch(Command::SelectWholeBlock).unwrap();
    assert!(matches!(
        readonly.dispatch(Command::FillBlock(zero)),
        Err(Error::ReadOnly)
    ));

    let mut editor = Editor::new(memory(&[0; 5]), false);
    assert!(editor.dispatch(Command::FillBlock(zero)).is_err());
    editor.dispatch(Command::ToggleBlock).unwrap();
    assert!(editor.dispatch(Command::FillBlock(zero)).is_err());
    editor.dispatch(Command::SelectWholeBlock).unwrap();
    let original_generation = editor.document().generation();
    editor.dispatch(Command::FillBlock(zero)).unwrap();
    assert_eq!(
        editor.advance_block_fill().unwrap(),
        BlockFillProgress::Complete { changed: false }
    );
    assert_eq!(editor.document().generation(), original_generation);
    assert!(!editor.is_editing());

    editor.dispatch(Command::FillBlock(zero)).unwrap();
    editor.dispatch(Command::ClearBlock).unwrap();
    assert!(editor.advance_block_fill().is_err());
    assert!(editor.block_fill_position().is_none());
}

fn file_range(at: u64, len: u64) -> crate::formats::FileRange {
    crate::formats::FileRange {
        offset: offset(at),
        len,
    }
}

/// A manifest with this capability.
fn edits(capability: &str) -> AnalysisManifest {
    let text = format!(
        "hiewbie-extension 4\nkind=plugin\nid=edits\nname=Edits\nversion=1.0.0\ninput=block\ncapability={capability}\n"
    );
    let Descriptor::Analysis(manifest) = Descriptor::parse(&text).unwrap() else {
        panic!("a plugin source declares its capability");
    };
    *manifest
}

fn proposal(editor: &mut Editor<MemorySource>, base: u64, edited: &[u8]) -> ProposedEdit {
    let mut original = vec![0; edited.len()];
    editor
        .document_mut()
        .read_at(offset(base), &mut original)
        .unwrap();
    let revision = editor.document().revision().unwrap();
    ProposedEdit::new(
        editor.document_mut(),
        offset(base),
        revision,
        original,
        Edited::Input(edited.to_vec()),
    )
    .unwrap()
    .unwrap()
}

#[test]
fn a_confirmed_extension_edit_stages_one_undoable_overwrite() {
    let mut editor = Editor::new(memory(&[0xcc; 16]), false);
    let edit = proposal(&mut editor, 4, &[0x90, 0x90, 0xcc, 0x90, 0xcc, 0xcc]);
    assert_eq!(edit.changed_bytes(), 3);
    assert_eq!(edit.ranges(), 2);
    assert_eq!(edit.range(), file_range(4, 4));
    assert_eq!(edit.length_change(), 0);
    assert_eq!(edit.movement(), None);
    assert_eq!(edit.first_run(8), (&[0xcc, 0xcc][..], &[0x90, 0x90][..]));
    assert_eq!(edit.first_run(1), (&[0xcc][..], &[0x90][..]));
    assert_eq!(edit.summary(), "3 bytes in 2 ranges, 00000004-00000007");
    assert_eq!(edit.preview(8), "00000004: CC CC → 90 90");
    assert_eq!(edit.preview(1), "00000004: CC … → 90 …");
    assert_eq!(editor.extension_edit_blocker(&edits("edit")), None);

    editor.apply_extension_edit(&edit).unwrap();
    assert!(editor.is_editing());
    let mut bytes = [0; 16];
    editor
        .document_mut()
        .read_at(offset(0), &mut bytes)
        .unwrap();
    assert_eq!(&bytes[3..9], &[0xcc, 0x90, 0x90, 0xcc, 0x90, 0xcc]);
    // The unchanged byte inside the span is not a pending edit.
    assert!(editor.document().is_byte_modified(offset(5)));
    assert!(!editor.document().is_byte_modified(offset(6)));
    // The same proposal cannot apply twice: the revision moved.
    assert!(editor.apply_extension_edit(&edit).is_err());
    editor.dispatch(Command::Undo).unwrap();
    assert!(!editor.document().is_dirty());
    editor.dispatch(Command::DiscardEdit).unwrap();
    assert!(editor.apply_extension_edit(&edit).is_err());
    assert!(!editor.document().is_dirty());

    // Nothing to propose.
    let same = editor.document().revision().unwrap();
    let mut propose = |edited| {
        let document = editor.document_mut();
        ProposedEdit::new(document, offset(0), same.clone(), vec![1], edited)
    };
    assert!(propose(Edited::Input(vec![1])).unwrap().is_none());
    assert!(propose(Edited::Input(vec![])).is_err());
}

#[test]
fn a_field_proposal_overwrites_its_ranges_in_one_undo_step() {
    let mut editor = Editor::new(memory(&[0x11; 32]), false);
    let revision = editor.document().revision().unwrap();
    let propose = |editor: &mut Editor<MemorySource>, revision, patches: Vec<(u64, &[u8])>| {
        let patches = patches
            .into_iter()
            .map(|(at, bytes)| (offset(at), bytes.to_vec()))
            .collect();
        ProposedEdit::new(
            editor.document_mut(),
            offset(0),
            revision,
            Vec::new(),
            Edited::Fields(patches),
        )
    };
    // A field and a checksum far from it, with an unchanged byte between.
    let edit = propose(
        &mut editor,
        revision.clone(),
        vec![(4, &[0x22, 0x11]), (30, &[0x33, 0x44])],
    )
    .unwrap()
    .unwrap();
    assert_eq!(edit.changed_bytes(), 3);
    assert_eq!(edit.ranges(), 2);
    assert_eq!(edit.summary(), "3 bytes in 2 ranges, 00000004-0000001F");
    // The review names each run of changed bytes that fits, and counts the rest.
    let runs = "00000004: 11 -> 22   0000001E: 1111 -> 3344";
    assert_eq!(edit.changed_runs(runs.len()), runs);
    assert_eq!(
        edit.changed_runs(runs.len() - 1),
        "00000004: 11 -> 22   2 more"
    );
    assert_eq!(edit.changed_runs(26), edit.summary());
    // A run too long for the line still shows its first bytes.
    let long = propose(&mut editor, revision.clone(), vec![(7, &[0xAA; 20])]);
    assert_eq!(
        long.unwrap().unwrap().changed_runs(44),
        "00000007: 111111... -> AAAAAA...   17 more"
    );
    assert_eq!(edit.movement(), None);
    editor.apply_extension_edit(&edit).unwrap();
    let bytes = logical(editor.document_mut());
    assert_eq!(&bytes[3..6], &[0x11, 0x22, 0x11]);
    assert_eq!(&bytes[30..], &[0x33, 0x44]);
    assert!(!editor.document().is_byte_modified(offset(5)));
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(editor.document_mut()), [0x11; 32]);
    editor.dispatch(Command::DiscardEdit).unwrap();

    let revision = editor.document().revision().unwrap();
    // The same bytes propose nothing.
    assert!(
        propose(&mut editor, revision.clone(), vec![(0, &[0x11])])
            .unwrap()
            .is_none()
    );
    assert!(
        propose(&mut editor, revision.clone(), Vec::new())
            .unwrap()
            .is_none()
    );
    for patches in [
        vec![(4, &[1u8, 2][..]), (5, &[3][..])],
        vec![(8, &[1][..]), (4, &[2][..])],
        vec![(4, &[][..])],
        vec![(31, &[1, 2][..])],
    ] {
        assert!(propose(&mut editor, revision.clone(), patches).is_err());
    }
    let mut large = Editor::new(memory(&vec![0; 0x2_0000]), false);
    let revision = large.document().revision().unwrap();
    let error = propose(&mut large, revision, vec![(0, &[1]), (0x1_0000, &[1])]).unwrap_err();
    assert!(
        error.to_string().contains("spans more than 64 KiB"),
        "{error}"
    );
    // A proposal for an older revision does not apply.
    let old = editor.document().revision().unwrap();
    let edit = propose(&mut editor, old.clone(), vec![(0, &[9])])
        .unwrap()
        .unwrap();
    editor.apply_extension_edit(&edit).unwrap();
    assert!(propose(&mut editor, old, vec![(4, &[1])]).is_err());

    // A second field joins the open transaction as one more undo step,
    // as the editor's own header fields do.
    let second = editor.document().revision().unwrap();
    let edit = propose(&mut editor, second.clone(), vec![(1, &[7])])
        .unwrap()
        .unwrap();
    assert!(editor.apply_extension_edit(&edit).is_err());
    editor.apply_extension_field_edit(&edit).unwrap();
    assert!(editor.apply_extension_field_edit(&edit).is_err());
    assert_eq!(&logical(editor.document_mut())[..2], &[9, 7]);
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(&logical(editor.document_mut())[..2], &[9, 0x11]);
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(editor.document_mut()), [0x11; 32]);
    editor.dispatch(Command::DiscardEdit).unwrap();
    // Text view and a read-only document refuse it.
    let current = editor.document().revision().unwrap();
    let edit = propose(&mut editor, current, vec![(1, &[7])])
        .unwrap()
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
    assert!(editor.apply_extension_field_edit(&edit).is_err());
    let mut read_only = Editor::new(memory(&[0x11; 32]), true);
    let revision = read_only.document().revision().unwrap();
    let edit = propose(&mut read_only, revision, vec![(1, &[7])])
        .unwrap()
        .unwrap();
    assert!(read_only.apply_extension_field_edit(&edit).is_err());
}

#[test]
fn f8_opens_an_extension_view_by_the_rules_of_address_maps() {
    use crate::format_view::{ContributedFormatView, ViewChoice};
    let mut bytes = b"HDF1".to_vec();
    bytes.resize(64, 0);
    let view = |plugin: &str, signature: &str| {
        let manifest = format!(
            "hiewbie-extension 4\nkind=plugin\nid={plugin}\nname=Fields\nversion=1.0.0\n\
             input=document\nformat=0:{signature}\ncontributes=format-view@2\n"
        );
        let Ok(crate::extensions::Descriptor::Analysis(manifest)) =
            crate::extensions::Descriptor::parse(&manifest)
        else {
            panic!("the manifest parses");
        };
        manifest.format_view().unwrap()
    };
    let views: Vec<ContributedFormatView> =
        vec![view("other", "4F544852"), view("header-fields", "48444631")];
    let mut editor = Editor::new(memory(&bytes), false);
    assert_eq!(editor.format_view(), Ok(None));
    editor.set_format_views(views.clone());
    let opened = |editor: &mut Editor<MemorySource>| {
        editor
            .format_view()
            .map(|view| view.map(|view| view.plugin.to_string()))
    };
    assert_eq!(
        opened(&mut editor).unwrap().as_deref(),
        Some("header-fields")
    );
    // Forced raw addressing keeps the editor's own page.
    editor.dispatch(Command::SetRaw(true)).unwrap();
    assert_eq!(opened(&mut editor), Ok(None));
    editor.dispatch(Command::SetRaw(false)).unwrap();
    assert_eq!(
        opened(&mut editor).unwrap().as_deref(),
        Some("header-fields")
    );
    editor
        .dispatch(Command::SetFormatView(ViewChoice::Off))
        .unwrap();
    assert_eq!(opened(&mut editor), Ok(None));
    let other = ViewChoice::Selected(views[0].plugin);
    editor.dispatch(Command::SetFormatView(other)).unwrap();
    assert_eq!(editor.format_view_choice(), other);
    assert_eq!(opened(&mut editor).unwrap().as_deref(), Some("other"));
    // A view that is no longer loaded says so.
    editor.set_format_views(Vec::new());
    assert_eq!(
        opened(&mut editor),
        Err("No loaded extension shows the format view other".into())
    );
    let unknown = "unknown".parse().unwrap();
    assert!(editor.dispatch(Command::SetFormatView(unknown)).is_err());
    assert_eq!(editor.format_view_choice(), other);

    // A built-in format claims a PE file, even when a signature matches;
    // the view opens there only by name.
    let mut image = Editor::new(memory(&crate::symbol_fixtures::pe64()), false);
    let mut claimed = views[1].clone();
    claimed.signatures = vec![crate::extensions::Signature {
        offset: offset(0),
        bytes: b"MZ".to_vec(),
        any: 0,
    }];
    image.set_format_views(vec![claimed.clone()]);
    assert_eq!(opened(&mut image), Ok(None));
    image
        .dispatch(Command::SetFormatView(ViewChoice::Selected(claimed.plugin)))
        .unwrap();
    assert_eq!(
        opened(&mut image).unwrap().as_deref(),
        Some("header-fields")
    );
}

#[test]
fn a_pixel_view_opens_by_the_rules_of_address_maps_or_by_name() {
    use crate::pixels::{ContributedPixelView, PixelChoice};
    let mut bytes = b"PXT1".to_vec();
    bytes.resize(64, 0);
    let view = |plugin: &str, signature: &str| -> ContributedPixelView {
        let manifest = format!(
            "hiewbie-extension 4\nkind=plugin\nid={plugin}\nname=Tiles\nversion=1.0.0\n\
             input=document\nformat=0:{signature}\ncontributes=pixels@1\n\
             command=show:-:Tiles:Show the tiles\nplacement=show:index\n\
             applies=show:document\nview=tiles:show:CHR tiles:pixels\n\
             subscribe=tiles:revision\n"
        );
        let Ok(crate::extensions::Descriptor::Analysis(manifest)) =
            crate::extensions::Descriptor::parse(&manifest)
        else {
            panic!("the manifest parses");
        };
        manifest.pixel_views().remove(0)
    };
    let views = vec![view("other", "4F544852"), view("tile-pixels", "50585431")];
    let (other, tiles) = (views[0].name, views[1].name);
    let mut editor = Editor::new(memory(&bytes), false);
    assert_eq!(
        editor.pixel_view_applies(tiles),
        Err("No loaded extension shows the pixel view tile-pixels.tiles".into())
    );
    editor.set_pixel_views(views.clone());
    assert_eq!(editor.pixel_views().len(), 2);
    assert_eq!(editor.pixel_view_applies(tiles), Ok(()));
    let refused = "CHR tiles does not apply to this file; see analysis.set-pixel-view";
    assert_eq!(editor.pixel_view_applies(other), Err(refused.into()));
    // Forced raw addressing keeps the automatic choice away.
    editor.dispatch(Command::SetRaw(true)).unwrap();
    assert!(editor.pixel_view_applies(tiles).is_err());
    editor.dispatch(Command::SetRaw(false)).unwrap();
    editor
        .dispatch(Command::SetPixelView(PixelChoice::Off))
        .unwrap();
    assert_eq!(
        editor.pixel_view_applies(tiles),
        Err("Pixel views of extensions are off; see analysis.set-pixel-view".into())
    );
    // A view named by the user opens for any file; the others keep the rule.
    editor
        .dispatch(Command::SetPixelView(PixelChoice::Selected(other)))
        .unwrap();
    assert_eq!(editor.pixel_view_choice(), PixelChoice::Selected(other));
    assert_eq!(editor.pixel_view_applies(other), Ok(()));
    assert_eq!(editor.pixel_view_applies(tiles), Ok(()));
    let unknown = "unknown.tiles".parse().unwrap();
    assert!(editor.dispatch(Command::SetPixelView(unknown)).is_err());
    assert_eq!(editor.pixel_view_choice(), PixelChoice::Selected(other));

    // A built-in format claims a PE file, even when a signature matches.
    let mut image = Editor::new(memory(&crate::symbol_fixtures::pe64()), false);
    let mut claimed = views[1].clone();
    claimed.signatures = vec![crate::extensions::Signature {
        offset: offset(0),
        bytes: b"MZ".to_vec(),
        any: 0,
    }];
    image.set_pixel_views(vec![claimed]);
    assert!(image.pixel_view_applies(tiles).is_err());
    image
        .dispatch(Command::SetPixelView(PixelChoice::Selected(tiles)))
        .unwrap();
    assert_eq!(image.pixel_view_applies(tiles), Ok(()));

    // A view whose plugin failed stays stopped while the plugin is loaded.
    image.stop_pixel_view(tiles, "module trapped".into());
    image.stop_pixel_view(tiles, "again".into());
    let stopped = Err("tile-pixels.tiles stopped for this document: module trapped".into());
    assert_eq!(image.pixel_view_applies(tiles), stopped);
    image.set_pixel_views(views.clone());
    assert_eq!(image.pixel_view_applies(tiles), stopped);
    image.set_pixel_views(Vec::new());
    image.set_pixel_views(views);
    assert_eq!(image.pixel_view_applies(tiles), Ok(()));
}

#[test]
fn a_confirmed_resize_replaces_ranges_as_one_undoable_command() {
    let mut editor = Editor::new(memory(b"0123456789"), false);
    editor.dispatch(Command::Goto(offset(9))).unwrap();
    let revision = editor.document().revision().unwrap();
    let range = |at: u64, removed: u64, bytes: &[u8]| LiteralReplacement {
        offset: offset(at),
        removed,
        bytes: bytes.to_vec(),
    };
    let propose = |editor: &mut Editor<MemorySource>, revision, ranges: &[LiteralReplacement]| {
        let edited = Edited::Ranges(ranges.to_vec());
        ProposedEdit::new(
            editor.document_mut(),
            offset(1),
            revision,
            Vec::new(),
            edited,
        )
    };
    // Ranges count from the input, which starts at 1. The range that gets
    // the bytes it has is left out.
    let ranges = [range(0, 3, b"X"), range(4, 1, b"5"), range(6, 0, b"yz")];
    let edit = propose(&mut editor, revision.clone(), &ranges)
        .unwrap()
        .unwrap();
    assert_eq!(edit.ranges(), 2);
    assert_eq!(edit.changed_bytes(), 3);
    assert_eq!(edit.length_change(), 0);
    assert_eq!(edit.range(), file_range(1, 6));
    assert_eq!(edit.summary(), "-3 +3 bytes in 2 ranges, 00000001-00000006");
    assert_eq!(edit.preview(2), "00000001: 31 32 … → 58");
    assert_eq!(
        edit.movement().unwrap(),
        "The file keeps its length, but bytes move in it"
    );
    editor.apply_extension_edit(&edit).unwrap();
    assert!(editor.is_editing());
    let bytes = |editor: &mut Editor<MemorySource>| logical(editor.document_mut());
    assert_eq!(bytes(&mut editor), b"0X456yz789");
    assert!(editor.apply_extension_edit(&edit).is_err());
    // One command took all ranges, so one undo puts them back.
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut editor), b"0123456789");
    assert!(!editor.document().is_dirty());
    editor.dispatch(Command::DiscardEdit).unwrap();

    // Removing the end moves the cursor into the file again.
    let revision = editor.document().revision().unwrap();
    let edit = propose(&mut editor, revision.clone(), &[range(4, 5, b"")])
        .unwrap()
        .unwrap();
    assert_eq!(edit.summary(), "-5 +0 bytes in 1 range, 00000005-00000009");
    assert_eq!(edit.preview(8), "00000005: 35 36 37 38 39 → nothing");
    assert_eq!(
        edit.movement().unwrap(),
        "The file gets 5 bytes shorter; what follows moves"
    );
    editor.apply_extension_edit(&edit).unwrap();
    assert_eq!(bytes(&mut editor), b"01234");
    assert!(editor.cursor().get() <= 5);
    editor.dispatch(Command::DiscardEdit).unwrap();

    let revision = editor.document().revision().unwrap();
    let insertion = propose(&mut editor, revision.clone(), &[range(0, 0, b"!")])
        .unwrap()
        .unwrap();
    assert_eq!(insertion.summary(), "-0 +1 bytes in 1 range, 00000001");
    assert_eq!(insertion.preview(8), "00000001: nothing → 21");
    // Nothing to do, outside the file, or for another revision.
    let same = [range(0, 1, b"1"), range(2, 0, b"")];
    assert!(
        propose(&mut editor, revision.clone(), &same)
            .unwrap()
            .is_none()
    );
    assert!(propose(&mut editor, revision.clone(), &[range(8, 4, b"")]).is_err());
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(0)).unwrap();
    assert!(propose(&mut editor, revision, &[range(0, 1, b"")]).is_err());
}

#[test]
fn a_device_refuses_an_edit_that_could_change_its_length() {
    struct FixedSource;

    impl ByteSource for FixedSource {
        fn len(&self) -> u64 {
            512
        }

        fn read_at(&mut self, _: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            out.fill(0);
            Ok(out.len())
        }

        fn supports_structural_edits(&self) -> bool {
            false
        }
    }

    let mut device = Editor::new(Document::new(FixedSource), false);
    assert_eq!(device.extension_edit_blocker(&edits("edit")), None);
    assert_eq!(
        device.extension_edit_blocker(&edits("resize")),
        Some("a device keeps its length")
    );
    device.dispatch(Command::BeginEdit).unwrap();
    device.dispatch(Command::GotoHexEof).unwrap();
    for command in [
        Command::AppendHexByte(0x58),
        Command::WriteHexWord {
            odd: false,
            value: 0x58,
        },
    ] {
        assert!(matches!(
            device.dispatch(command),
            Err(Error::Unavailable(_))
        ));
        assert_eq!(device.cursor(), offset(512));
        assert!(!device.document().is_dirty());
    }
    device.dispatch(Command::Goto(offset(510))).unwrap();
    device
        .dispatch(Command::WriteHexWord {
            odd: false,
            value: 0x58,
        })
        .unwrap();
    assert_eq!(device.document().len(), 512);
    assert_eq!(device.cursor(), offset(512));
    device
        .dispatch(Command::RestoreHexWord {
            odd: false,
            previous: true,
        })
        .unwrap();
    assert!(!device.document().is_dirty());
}

#[test]
fn a_rejected_extension_edit_leaves_bytes_history_and_state_alone() {
    let mut read_only = Editor::new(memory(&[0xcc; 8]), true);
    assert!(read_only.extension_edit_blocker(&edits("edit")).is_some());
    let edit = proposal(&mut read_only, 0, &[0x90]);
    assert!(matches!(
        read_only.apply_extension_edit(&edit),
        Err(Error::ReadOnly)
    ));
    assert!(!read_only.is_editing());
    assert!(!read_only.document().is_dirty());

    // A replacement document with the same bytes is a different revision.
    let mut editor = Editor::new(memory(&[0xcc; 8]), false);
    let stale = proposal(&mut editor, 0, &[0x90]);
    let mut replacement = Editor::new(memory(&[0xcc; 8]), false);
    assert!(replacement.apply_extension_edit(&stale).is_err());
    assert!(!replacement.document().is_dirty());

    // Text view has its own edit encodings, so it does not apply proposals.
    let mut text = Editor::new(memory(&[0xcc; 8]), false);
    text.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
    let in_text = proposal(&mut text, 0, &[0x90]);
    assert!(text.extension_edit_blocker(&edits("edit")).is_some());
    assert!(text.apply_extension_edit(&in_text).is_err());
    assert!(!text.is_editing());
    assert!(!text.document().is_dirty());

    // An edit in progress blocks the proposal.
    editor.dispatch(Command::BeginEdit).unwrap();
    assert!(matches!(
        editor.apply_extension_edit(&stale),
        Err(Error::EditingInProgress)
    ));
    assert!(!editor.document().is_dirty());
    assert!(!editor.document_mut().undo().unwrap());
}

#[test]
fn stale_extension_proposal_preserves_marks_and_redo_before_a_fresh_invocation() {
    let mut editor = Editor::new(memory(b"abcdefgh"), false);
    let stale = proposal(&mut editor, 2, b"XY");
    editor.document_mut().overwrite(offset(6), b"78").unwrap();
    assert!(editor.document_mut().undo().unwrap());
    assert!(!editor.document().is_dirty());
    for at in [1, 4] {
        editor.dispatch(Command::Goto(offset(at))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
    }
    let block = editor.block_selection().unwrap();
    let revision = editor.document().revision().unwrap();
    let mark = crate::ExtensionMark {
        range: file_range(2, 2),
        label: "pair".into(),
        is_name: false,
        color: None,
    };
    editor
        .set_extension_marks("demo", revision, vec![mark])
        .unwrap();
    let generation = editor.document().generation();
    let check = |editor: &mut Editor<MemorySource>, expected: &[u8; 8]| {
        let mut bytes = [0; 8];
        editor
            .document_mut()
            .read_at(offset(0), &mut bytes)
            .unwrap();
        assert_eq!(&bytes, expected);
    };

    // Undo restored identical input bytes, but a stale reply still cannot apply.
    assert!(editor.apply_extension_edit(&stale).is_err());
    check(&mut editor, b"abcdefgh");
    assert_eq!(editor.document().generation(), generation);
    assert!(!editor.is_editing());
    assert!(!editor.document().is_dirty());
    assert_eq!(editor.block_selection(), Some(block));
    assert_eq!(editor.extension_label(offset(3)), Some(("demo", "pair")));
    assert!(editor.document_mut().redo().unwrap());
    check(&mut editor, b"abcdef78");
    assert!(editor.document_mut().undo().unwrap());

    let fresh = proposal(&mut editor, 2, b"XY");
    editor.apply_extension_edit(&fresh).unwrap();
    assert!(editor.document().is_dirty());
    check(&mut editor, b"abXYefgh");
    editor.dispatch(Command::Undo).unwrap();
    check(&mut editor, b"abcdefgh");
    assert!(!editor.document().is_dirty());
    editor.dispatch(Command::Redo).unwrap();
    check(&mut editor, b"abXYefgh");
}

#[test]
fn extension_marks_show_until_the_document_changes_and_leave_annotations_alone() {
    use crate::annotations::{AnnotationDialog, MarkColor};
    let mut editor = Editor::new(memory(&[0x90; 16]), false);
    let mark = |offset: u64, len: u64, label: &str| crate::ExtensionMark {
        range: crate::formats::FileRange {
            offset: crate::FileOffset::new(offset),
            len,
        },
        label: label.into(),
        is_name: false,
        color: None,
    };
    let revision = editor.document().revision().unwrap();
    // Out-of-file and empty ranges are refused.
    assert!(
        editor
            .set_extension_marks("demo", revision.clone(), vec![mark(12, 8, "demo")])
            .is_err()
    );
    assert!(
        editor
            .set_extension_marks("demo", revision.clone(), vec![mark(0, 0, "demo")])
            .is_err()
    );
    editor
        .set_extension_marks(
            "demo",
            revision.clone(),
            vec![
                crate::ExtensionMark {
                    color: Some(MarkColor::Cyan),
                    ..mark(2, 2, "pair")
                },
                mark(8, 1, "single"),
                mark(2, 8, "outer"),
            ],
        )
        .unwrap();
    assert_eq!(editor.extension_marks_owner(), Some("demo"));
    assert!(editor.extension_mark(offset(3)));
    assert!(editor.extension_mark(offset(8)));
    assert!(!editor.extension_mark(offset(10)));
    // The shortest mark names a byte that several cover.
    assert_eq!(editor.extension_label(offset(3)), Some(("demo", "pair")));
    assert_eq!(editor.extension_label(offset(4)), Some(("demo", "outer")));
    assert_eq!(editor.extension_label(offset(8)), Some(("demo", "single")));
    assert_eq!(editor.extension_label(offset(10)), None);
    // The color comes from the same mark as the label.
    assert_eq!(editor.extension_color(offset(3)), Some(MarkColor::Cyan));
    assert_eq!(editor.extension_color(offset(4)), None);

    // A user color on the same byte is untouched; marks are a separate layer.
    editor.dispatch(Command::Goto(offset(2))).unwrap();
    editor
        .dispatch(Command::OpenAnnotations(AnnotationDialog::Color))
        .unwrap();
    editor
        .dispatch(Command::SetAnnotationColor(MarkColor::Green.into()))
        .unwrap();
    assert_eq!(
        editor.annotation_color(offset(2)),
        Some(MarkColor::Green.into())
    );
    assert!(editor.extension_mark(offset(2)));
    assert_eq!(editor.annotations().entries().len(), 1);

    // Another owner's clear leaves them; the owner's clear removes them.
    assert!(!editor.clear_extension_marks(Some("other")));
    assert!(editor.clear_extension_marks(Some("demo")));
    assert!(!editor.extension_mark(offset(3)));

    // A change to the document hides marks from the earlier revision, and
    // marks cannot be set from a stale revision.
    editor
        .set_extension_marks("demo", revision.clone(), vec![mark(2, 2, "demo")])
        .unwrap();
    editor.dispatch(Command::Goto(offset(10))).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(0x41)).unwrap();
    assert!(!editor.extension_mark(offset(3)));
    editor.dispatch(Command::Undo).unwrap();
    editor.dispatch(Command::DiscardEdit).unwrap();
    assert!(!editor.extension_mark(offset(3)));
    assert_eq!(editor.extension_label(offset(3)), None);
    assert_eq!(editor.extension_marks_owner(), None);
    assert!(
        editor
            .set_extension_marks("demo", revision, vec![mark(2, 2, "demo")])
            .is_err()
    );
}

#[test]
fn empty_extension_results_only_offer_cleanup_for_the_same_owner() {
    let mut editor = Editor::new(memory(&[0x90; 16]), false);
    let mark = crate::ExtensionMark {
        range: crate::formats::FileRange {
            offset: crate::FileOffset::new(2),
            len: 2,
        },
        label: "pair".into(),
        is_name: false,
        color: None,
    };
    let revision = editor.document().revision().unwrap();

    assert_eq!(
        editor.extension_finding_actions("demo", false),
        crate::ExtensionFindingActions {
            marked: false,
            kept: false,
            can_mark: false,
            can_keep: false,
        }
    );
    assert!(
        editor
            .set_extension_marks("demo", revision.clone(), Vec::new())
            .is_err()
    );

    editor
        .set_extension_marks("other", revision.clone(), vec![mark.clone()])
        .unwrap();
    assert!(!editor.extension_finding_actions("demo", false).can_mark);
    assert_eq!(editor.extension_marks_owner(), Some("other"));

    editor
        .toggle_extension_findings("demo", revision.clone(), vec![mark.clone()])
        .unwrap();
    let cleanup = editor.extension_finding_actions("demo", false);
    assert!(!cleanup.marked && cleanup.kept);
    assert!(!cleanup.can_mark && cleanup.can_keep);
    editor
        .toggle_extension_findings("demo", revision.clone(), Vec::new())
        .unwrap();
    assert!(!editor.extension_finding_actions("demo", false).can_keep);
    assert!(
        editor
            .toggle_extension_findings("demo", revision, Vec::new())
            .is_err()
    );
}
