//! Commands that replace ranges, change the length or work on a block, against
//! a plain byte vector. Every accepted command is one step of undo, and a
//! rejected one leaves the bytes, the history and the editor state alone.

use hiewbie_core::extensions::{Edited, ProposedEdit};
use hiewbie_core::formats::{Endian, FileRange};
use hiewbie_core::{
    BlockPattern, BlockPlacement, BlockTransfer, Command, Document, Editor, FileOffset,
    IntegerTarget, IntegerWidth, LiteralReplacement, MemorySource, ViewMode,
};

/// Copies double a block, so the model stops growing here.
const MAX_MODEL_BYTES: usize = 1024;

struct Model {
    bytes: Vec<u8>,
    undo: Vec<Vec<u8>>,
    redo: Vec<Vec<u8>>,
    editing: bool,
    /// The operation that runs, for the failure report.
    operation: [u8; 4],
}

/// What a command does to the document.
enum Expected {
    Rejected,
    Unchanged,
    /// One step of history with these bytes after it.
    Changed(Vec<u8>),
}

use Expected::{Changed, Rejected, Unchanged};

/// Replace `removed` bytes at `at`, or nothing when the range is not there.
fn splice(bytes: &[u8], at: u64, removed: u64, inserted: &[u8]) -> Option<Vec<u8>> {
    let start = usize::try_from(at).ok()?;
    let end = start.checked_add(usize::try_from(removed).ok()?)?;
    let tail = bytes.get(end..)?;
    Some([&bytes[..start], inserted, tail].concat())
}

/// An overwrite adds history only when a byte changes.
fn overwritten(bytes: &[u8], at: u64, replacement: &[u8]) -> Expected {
    match splice(bytes, at, replacement.len() as u64, replacement) {
        None => Rejected,
        Some(after) if after == bytes => Unchanged,
        Some(after) => Changed(after),
    }
}

/// A change of the length always adds history.
fn resized(bytes: &[u8], at: u64, removed: u64, inserted: &[u8]) -> Expected {
    match splice(bytes, at, removed, inserted) {
        None => Rejected,
        Some(_) if removed == 0 && inserted.is_empty() => Unchanged,
        Some(after) => Changed(after),
    }
}

fn transferred(
    bytes: &[u8],
    block: FileRange,
    at: u64,
    transfer: BlockTransfer,
    placement: BlockPlacement,
) -> Expected {
    let (start, at) = (block.offset.get() as usize, at as usize);
    let end = start + block.len as usize;
    let moved = &bytes[start..end];
    let moves = transfer == BlockTransfer::Move;
    match placement {
        BlockPlacement::Overwrite => {
            let target = at..at + moved.len();
            if target.end > bytes.len() {
                return Rejected;
            }
            if at == start {
                return Unchanged;
            }
            let after = (0..bytes.len())
                .filter(|index| target.contains(index) || !moves || !(start..end).contains(index))
                .map(|index| {
                    if target.contains(&index) {
                        moved[index - at]
                    } else {
                        bytes[index]
                    }
                })
                .collect::<Vec<_>>();
            if !moves && after == bytes {
                Unchanged
            } else {
                Changed(after)
            }
        }
        BlockPlacement::Insert if moves && (start..=end).contains(&at) => Unchanged,
        BlockPlacement::Insert => {
            let mut after = Vec::new();
            for index in 0..=bytes.len() {
                if index == at {
                    after.extend_from_slice(moved);
                }
                if index < bytes.len() && !(moves && (start..end).contains(&index)) {
                    after.push(bytes[index]);
                }
            }
            Changed(after)
        }
    }
}

impl Model {
    fn verify(&self, editor: &mut Editor<MemorySource>, original: &[u8]) {
        assert_eq!(editor.document().len(), self.bytes.len() as u64);
        let mut bytes = vec![0; self.bytes.len()];
        let document = editor.document_mut();
        let read = document.read_at(FileOffset::new(0), &mut bytes).unwrap();
        assert_eq!(read, bytes.len());
        assert_eq!(bytes, self.bytes, "after {:?}", self.operation);
        assert_eq!(editor.document().source().as_slice(), original);
        assert_eq!(editor.is_editing(), self.editing);
        assert!(editor.document().is_dirty() || self.bytes == original);
        assert!(editor.cursor().get() <= self.bytes.len() as u64);
        if let Some(block) = editor.block_selection() {
            let end = block.range.end().unwrap().get();
            assert!(end <= self.bytes.len() as u64, "a block outside the file");
        }
    }

    /// Compare one command with what the model says about it.
    fn check(
        &mut self,
        editor: &mut Editor<MemorySource>,
        original: &[u8],
        expected: Expected,
        starts_edit: bool,
        run: impl FnOnce(&mut Editor<MemorySource>) -> bool,
    ) {
        let context = format!("{:?} on {} bytes", self.operation, self.bytes.len());
        let generation = editor.document().generation();
        let state = (editor.cursor(), editor.block_selection(), editor.mode());
        let accepted = run(editor);
        match expected {
            Rejected => {
                assert!(!accepted, "accepted outside its range: {context}");
                let now = (editor.cursor(), editor.block_selection(), editor.mode());
                assert_eq!(now, state, "rejected with an effect: {context}");
                assert_eq!(editor.document().generation(), generation);
            }
            Unchanged => {
                assert!(accepted, "{context}");
                assert_eq!(editor.document().generation(), generation);
            }
            Changed(after) => {
                assert!(accepted, "{context}");
                assert_ne!(editor.document().generation(), generation);
                self.undo.push(std::mem::replace(&mut self.bytes, after));
                self.redo.clear();
                self.editing |= starts_edit;
            }
        }
        self.verify(editor, original);
    }

    fn discard(&mut self, editor: &mut Editor<MemorySource>, original: &[u8]) {
        editor.dispatch(Command::DiscardEdit).unwrap();
        self.editing = false;
        self.bytes = original.to_vec();
        self.undo.clear();
        self.redo.clear();
    }

    /// Step through the history in one direction, past its end.
    fn step(&mut self, editor: &mut Editor<MemorySource>, original: &[u8], redo: bool) {
        let command = if redo { Command::Redo } else { Command::Undo };
        assert_eq!(editor.dispatch(command).is_ok(), self.editing);
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if self.editing
            && let Some(bytes) = from.pop()
        {
            to.push(std::mem::replace(&mut self.bytes, bytes));
        }
        self.verify(editor, original);
    }
}

pub(crate) fn check(data: &[u8]) {
    let body = data.get(2..).unwrap_or_default();
    let length = usize::from(data.get(1).copied().unwrap_or(0) % 65).min(body.len());
    let (original, operations) = body.split_at(length);
    let mut editor = Editor::new(Document::new(MemorySource::new(original.to_vec())), false);
    let mut model = Model {
        bytes: original.to_vec(),
        undo: Vec::new(),
        redo: Vec::new(),
        editing: false,
        operation: [0; 4],
    };
    for &[kind, at, size, value] in operations.as_chunks().0.iter().take(96) {
        model.operation = [kind % 16, at, size, value];
        // The upper values stand for positions and lengths far outside.
        let far = |small: u8| match small {
            255 => u64::MAX,
            254 => u64::from(u32::MAX) + 1,
            _ => u64::from(small % 80),
        };
        editor
            .dispatch(Command::Goto(FileOffset::new(far(at))))
            .unwrap();
        if at == 253 {
            editor.dispatch(Command::GotoHexEof).unwrap();
        }
        let cursor = editor.cursor().get();
        let len = model.bytes.len() as u64;
        let editing = model.editing;
        let only = |allowed: bool, expected: Expected| if allowed { expected } else { Rejected };
        let block = editor
            .block_selection()
            .filter(|block| !block.is_marking && !editing && !model.bytes.is_empty())
            .map(|block| block.range);
        let pattern = [value, size, value ^ size];
        let pattern = &pattern[..usize::from(size % 3) + 1];
        match kind % 16 {
            0 => {
                if value & 1 == 0 {
                    editor.dispatch(Command::BeginEdit).unwrap();
                    model.editing = true;
                } else {
                    model.discard(&mut editor, original);
                }
                model.verify(&mut editor, original);
            }
            1 => model.step(&mut editor, original, false),
            2 => model.step(&mut editor, original, true),
            3 => {
                let range = FileRange {
                    offset: FileOffset::new(far(at)),
                    len: far(size),
                };
                let inside = range.end().is_ok_and(|end| end.get() <= len);
                let accepted = editor.dispatch(Command::SelectFileBlock(range)).is_ok();
                assert_eq!(accepted, !editing && range.len != 0 && inside);
                model.verify(&mut editor, original);
            }
            4 if model.bytes.len() < MAX_MODEL_BYTES => {
                // A run that cannot end inside 64 bits; on an empty file any
                // length fits, so the model asks for a short one there.
                let length = if size == 255 && len != 0 {
                    u64::MAX
                } else {
                    u64::from(size % 32)
                };
                let expected = if length == u64::MAX {
                    Rejected
                } else {
                    resized(&model.bytes, cursor, 0, &vec![value; length as usize])
                };
                let command = Command::InsertFill {
                    length,
                    byte: value,
                };
                model.check(&mut editor, original, expected, true, |editor| {
                    editor.dispatch(command).is_ok()
                });
            }
            5 => {
                let removed = far(size);
                let expected = only(editing, resized(&model.bytes, cursor, removed, &[]));
                model.check(&mut editor, original, expected, false, |editor| {
                    editor.dispatch(Command::DeleteBytes(removed)).is_ok()
                });
            }
            6 => {
                let expected = only(editing, resized(&model.bytes, cursor, len - cursor, &[]));
                model.check(&mut editor, original, expected, false, |editor| {
                    editor.dispatch(Command::Truncate).is_ok()
                });
            }
            7 => {
                let expected = block.map_or(Rejected, |block| {
                    resized(&model.bytes, block.offset.get(), block.len, &[])
                });
                model.check(&mut editor, original, expected, true, |editor| {
                    editor.dispatch(Command::DeleteBlock).is_ok()
                });
            }
            8 | 9 if model.bytes.len() < MAX_MODEL_BYTES => {
                let transfer = [BlockTransfer::Copy, BlockTransfer::Move][usize::from(kind % 2)];
                let placement =
                    [BlockPlacement::Insert, BlockPlacement::Overwrite][usize::from(value % 2)];
                let expected = block.map_or(Rejected, |block| {
                    transferred(&model.bytes, block, cursor, transfer, placement)
                });
                let command = Command::TransferBlock {
                    transfer,
                    placement,
                };
                model.check(&mut editor, original, expected, true, |editor| {
                    editor.dispatch(command).is_ok()
                });
            }
            10 => {
                let expected = block.map_or(Rejected, |block| {
                    let fill: Vec<_> = pattern
                        .iter()
                        .copied()
                        .cycle()
                        .take(block.len as usize)
                        .collect();
                    overwritten(&model.bytes, block.offset.get(), &fill)
                });
                let pattern = BlockPattern::new(pattern).unwrap();
                model.check(&mut editor, original, expected, true, |editor| {
                    if editor.dispatch(Command::FillBlock(pattern)).is_err() {
                        return false;
                    }
                    while !editor.check_block_fill().unwrap() {}
                    editor.publish_block_fill().unwrap();
                    true
                });
            }
            11 => {
                let end = cursor as usize + pattern.len();
                let expected = match model.bytes.get(cursor as usize..end) {
                    Some(bytes) if editing => {
                        let mixed: Vec<_> = bytes.iter().zip(pattern).map(|(a, b)| a ^ b).collect();
                        overwritten(&model.bytes, cursor, &mixed)
                    }
                    _ => Rejected,
                };
                let pattern = BlockPattern::new(pattern).unwrap();
                model.check(&mut editor, original, expected, false, |editor| {
                    let high_digit = None;
                    editor
                        .dispatch(Command::XorPattern {
                            pattern,
                            high_digit,
                        })
                        .is_ok()
                });
            }
            12 => {
                let offset = far(at);
                let bytes = [value, size, at, kind];
                let expected = only(editing, overwritten(&model.bytes, offset, &bytes));
                let target = IntegerTarget {
                    offset: FileOffset::new(offset),
                    width: IntegerWidth::Dword,
                    order: Endian::Little,
                };
                let value = u32::from_le_bytes(bytes).into();
                model.check(&mut editor, original, expected, false, |editor| {
                    editor
                        .dispatch(Command::WriteInteger { target, value })
                        .is_ok()
                });
            }
            13 if model.bytes.len() < MAX_MODEL_BYTES => {
                // Two ranges that an extension replaces in one step, in any
                // order. They must not overlap or start at one place, but a
                // range that gets the bytes it has does not count.
                let mut ranges = [
                    (
                        far(at),
                        u64::from(size % 4),
                        vec![value; usize::from(size / 16 % 4)],
                    ),
                    (far(value), u64::from(size / 4 % 4), vec![at]),
                ];
                ranges.sort();
                let mut after = Some(model.bytes.clone());
                let mut next = None;
                let mut changes = 0;
                for (offset, removed, bytes) in ranges.iter().rev() {
                    let alone = splice(&model.bytes, *offset, *removed, bytes);
                    if alone.as_ref() == Some(&model.bytes) && *removed == bytes.len() as u64 {
                        continue;
                    }
                    changes += 1;
                    let apart = next.is_none_or(|next| {
                        *offset != next
                            && offset.checked_add(*removed).is_some_and(|end| end <= next)
                    });
                    after = after
                        .filter(|_| apart)
                        .and_then(|after| splice(&after, *offset, *removed, bytes));
                    next = Some(*offset);
                }
                let expected = match after {
                    Some(after) if !editing && changes != 0 => Changed(after),
                    Some(_) if !editing => Unchanged,
                    _ => Rejected,
                };
                let ranges = ranges
                    .map(|(offset, removed, bytes)| LiteralReplacement {
                        offset: FileOffset::new(offset),
                        removed,
                        bytes,
                    })
                    .to_vec();
                model.check(&mut editor, original, expected, true, |editor| {
                    let document = editor.document_mut();
                    let revision = document.revision().unwrap();
                    let start = FileOffset::new(0);
                    let edited = Edited::Ranges(ranges);
                    match ProposedEdit::new(document, start, revision, Vec::new(), edited) {
                        Ok(Some(edit)) => editor.apply_extension_edit(&edit).is_ok(),
                        Ok(None) => !editing,
                        Err(_) => false,
                    }
                });
            }
            14 => {
                let mode = [ViewMode::Hex, ViewMode::Code][usize::from(value % 2)];
                // The model has no decoder, so Decode only checks that the
                // same commands work there.
                editor.dispatch(Command::SetMode(mode)).unwrap();
                editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
                model.verify(&mut editor, original);
            }
            15 => {
                // Only a document without an edit can have a new block, so
                // this starts over with one.
                model.discard(&mut editor, original);
                let len = model.bytes.len() as u64;
                if len != 0 {
                    let start = u64::from(at) % len;
                    let range = FileRange {
                        offset: FileOffset::new(start),
                        len: 1 + u64::from(size) % (len - start),
                    };
                    editor.dispatch(Command::SelectFileBlock(range)).unwrap();
                    assert_eq!(editor.block_selection().unwrap().range, range);
                }
                model.verify(&mut editor, original);
            }
            _ => {} // The document is at its largest.
        }
    }
    if model.editing {
        for redo in [false, true, false] {
            for _ in 0..=model.undo.len().max(model.redo.len()) {
                model.step(&mut editor, original, redo);
            }
        }
        assert_eq!(model.bytes, original);
        assert!(!editor.document().is_dirty());
    }
}

#[cfg(test)]
mod tests {
    use super::check;

    #[test]
    fn generated_command_sequences_agree_with_the_byte_model() {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..4000 {
            let length = (next() % 24) as usize;
            let mut input = vec![2, length as u8];
            for _ in 0..length + (next() % 160) as usize {
                input.push((next() >> 32) as u8);
            }
            let shown = input.clone();
            if std::panic::catch_unwind(|| check(&input)).is_err() {
                panic!("input {shown:?}");
            }
        }
    }
}
