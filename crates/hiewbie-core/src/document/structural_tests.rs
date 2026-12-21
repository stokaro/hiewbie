use super::*;
use crate::{Command, Editor};

fn at(value: u64) -> FileOffset {
    FileOffset::new(value)
}

fn contents<S: ByteSource>(document: &mut Document<S>) -> Vec<u8> {
    let mut output = vec![0; document.len() as usize];
    assert_eq!(document.read_at(at(0), &mut output).unwrap(), output.len());
    output
}

#[test]
fn restoring_shifted_bytes_uses_their_saved_origin_and_survives_rebase() {
    let mut doc = Document::new(MemorySource::new(b"abcdef".to_vec()));
    doc.overwrite(at(2), b"X").unwrap();
    doc.insert(at(1), b"YZ").unwrap();
    assert_eq!(contents(&mut doc), b"aYZbXdef");
    assert!(doc.is_byte_modified(at(1)) && doc.is_byte_modified(at(4)));
    assert!(matches!(
        doc.restore_byte(at(1)),
        Err(Error::NoSourceOrigin)
    ));
    doc.restore_byte(at(4)).unwrap();
    assert_eq!(contents(&mut doc), b"aYZbcdef");
    doc.delete(at(2), 4).unwrap();
    assert_eq!(contents(&mut doc), b"aYef");
    doc.undo().unwrap();
    assert_eq!(contents(&mut doc), b"aYZbcdef");
    doc.undo().unwrap();
    assert_eq!(contents(&mut doc), b"aYZbXdef");
    doc.redo().unwrap();
    doc.redo().unwrap();
    assert_eq!(contents(&mut doc), b"aYef");

    let saved = contents(&mut doc);
    doc.rebase(MemorySource::new(saved.clone()));
    assert!(!doc.is_dirty() && !doc.has_structural_edits());
    doc.overwrite(at(1), b"!").unwrap();
    doc.restore_byte(at(1)).unwrap();
    assert_eq!(contents(&mut doc), saved);
    assert_eq!(doc.source().as_slice(), b"aYef");
}

#[test]
fn restoring_previous_byte_and_retaining_high_digit_is_one_undoable_change() {
    for structural in [false, true] {
        let mut doc = Document::new(MemorySource::new(vec![0, 1, 2, 3]));
        if structural {
            doc.stage_pattern(
                crate::formats::FileRange {
                    offset: at(1),
                    len: 1,
                },
                crate::BlockPattern::new(&[0xaa]).unwrap(),
            )
            .unwrap();
        } else {
            doc.overwrite(at(1), &[0xaa]).unwrap();
        }
        doc.overwrite(at(2), &[0x35]).unwrap();
        let before = doc.generation();
        doc.retain_high_digit_and_restore_previous(at(2), 0xf)
            .unwrap();
        assert_eq!(contents(&mut doc), [0, 1, 0xf5, 3]);
        assert_eq!(doc.generation(), before + 1);
        assert!(!doc.has_structural_edits());
        assert!(doc.undo().unwrap());
        assert_eq!(contents(&mut doc), [0, 0xaa, 0x35, 3]);
        assert_eq!(doc.has_structural_edits(), structural);
        assert!(doc.redo().unwrap());
        assert_eq!(contents(&mut doc), [0, 1, 0xf5, 3]);
    }
}

#[test]
fn reviewed_replacement_batch_is_one_atomic_undoable_change() {
    let mut doc = Document::new(MemorySource::new(b"aba---aba".to_vec()));
    let version = doc.generation();
    assert!(
        doc.replace_many_literal(&[
            LiteralReplacement {
                offset: at(0),
                removed: 3,
                bytes: b"X".to_vec(),
            },
            LiteralReplacement {
                offset: at(6),
                removed: 3,
                bytes: b"LONG".to_vec(),
            },
        ])
        .unwrap()
    );
    assert_eq!(doc.generation(), version + 1);
    assert_eq!(contents(&mut doc), b"X---LONG");
    assert!(doc.undo().unwrap());
    assert_eq!(contents(&mut doc), b"aba---aba");
    assert!(!doc.undo().unwrap());
    assert!(doc.redo().unwrap());
    assert_eq!(contents(&mut doc), b"X---LONG");
}

#[test]
fn invalid_replacement_batch_preserves_revision_and_redo() {
    let mut doc = Document::new(MemorySource::new(b"abcdef".to_vec()));
    doc.overwrite(at(0), b"A").unwrap();
    doc.undo().unwrap();
    let version = doc.generation();
    assert!(
        doc.replace_many_literal(&[
            LiteralReplacement {
                offset: at(1),
                removed: 3,
                bytes: b"X".to_vec(),
            },
            LiteralReplacement {
                offset: at(3),
                removed: 1,
                bytes: b"Y".to_vec(),
            },
        ])
        .is_err()
    );
    assert_eq!(contents(&mut doc), b"abcdef");
    assert_eq!(doc.generation(), version);
    assert!(doc.redo().unwrap());
    assert_eq!(contents(&mut doc), b"Abcdef");
}

#[test]
fn replacement_batch_rejects_ambiguous_same_offset_insertions() {
    let mut doc = Document::new(MemorySource::new(b"abcdef".to_vec()));
    let version = doc.generation();
    let error = doc
        .replace_many_literal(&[
            LiteralReplacement {
                offset: at(3),
                removed: 0,
                bytes: b"X".to_vec(),
            },
            LiteralReplacement {
                offset: at(3),
                removed: 0,
                bytes: b"Y".to_vec(),
            },
        ])
        .unwrap_err();
    assert!(matches!(error, Error::Analysis(_)));
    assert_eq!(contents(&mut doc), b"abcdef");
    assert_eq!(doc.generation(), version);
    assert!(!doc.is_dirty());
}

#[test]
fn undoing_a_structural_delete_recovers_the_removed_pending_overwrite() {
    let mut doc = Document::new(MemorySource::new(b"abcdef".to_vec()));
    doc.overwrite(at(2), b"XY").unwrap();
    doc.truncate(at(3)).unwrap();
    assert_eq!(contents(&mut doc), b"abX");
    doc.undo().unwrap();
    assert_eq!(contents(&mut doc), b"abXYef");
    doc.redo().unwrap();
    assert_eq!(contents(&mut doc), b"abX");
    doc.truncate(at(0)).unwrap();
    assert!(doc.is_empty());
    doc.discard();
    assert_eq!(contents(&mut doc), b"abcdef");
    assert!(!doc.undo().unwrap());
}

struct SparseSource {
    len: u64,
    reads: usize,
}

impl ByteSource for SparseSource {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        self.reads += 1;
        assert!(out.len() <= MAX_READ_BYTES);
        assert!(offset.get() <= self.len && out.len() as u64 <= self.len - offset.get());
        for (index, byte) in out.iter_mut().enumerate() {
            *byte = (offset.get() + index as u64) as u8;
        }
        Ok(out.len())
    }
}

#[test]
fn sixteen_mib_insertion_and_deletion_above_four_gib_use_bounded_metadata() {
    const LENGTH: u64 = 16 * 1024 * 1024;
    const OFFSET: u64 = (1 << 32) + 0x19;
    let mut doc = Document::new(SparseSource {
        len: OFFSET + 4,
        reads: 0,
    });
    doc.insert_fill(at(OFFSET), LENGTH, 0xA5).unwrap();
    assert_eq!(doc.len(), OFFSET + LENGTH + 4);
    assert_eq!(doc.source().reads, 0);
    assert!(doc.history_bytes < 4096);
    let mut edge = [0; 4];
    doc.read_at(at(OFFSET - 2), &mut edge).unwrap();
    assert_eq!(edge, [0x17, 0x18, 0xA5, 0xA5]);
    doc.read_at(at(OFFSET + LENGTH - 2), &mut edge).unwrap();
    assert_eq!(edge, [0xA5, 0xA5, 0x19, 0x1A]);

    doc.delete(at(OFFSET + 1), LENGTH - 2).unwrap();
    assert_eq!(doc.len(), OFFSET + 6);
    doc.undo().unwrap();
    assert_eq!(doc.len(), OFFSET + LENGTH + 4);
    doc.redo().unwrap();
    doc.read_at(at(OFFSET), &mut edge).unwrap();
    assert_eq!(edge, [0xA5, 0xA5, 0x19, 0x1A]);
    assert!(doc.history_bytes < 4096);
    doc.discard();
    assert_eq!(doc.len(), OFFSET + 4);
    assert_eq!(doc.history_bytes, 0);
    doc.read_at(at(OFFSET), &mut edge).unwrap();
    assert_eq!(edge, [0x19, 0x1A, 0x1B, 0x1C]);
}

#[test]
fn invalid_structural_ranges_preserve_redo_and_document_generation() {
    let mut doc = Document::new(SparseSource {
        len: u64::MAX - 2,
        reads: 0,
    });
    doc.delete(at(3), 1).unwrap();
    doc.undo().unwrap();
    let version = doc.generation();
    assert!(doc.insert_fill(at(0), 3, 0).is_err());
    assert!(doc.delete(at(u64::MAX - 1), 5).is_err());
    assert!(doc.truncate(at(u64::MAX)).is_err());
    assert_eq!(doc.len(), u64::MAX - 2);
    assert_eq!(doc.generation(), version);
    assert!(!doc.is_dirty());
    assert_eq!(doc.source().reads, 0);
    assert!(doc.redo().unwrap());
    assert_eq!(doc.len(), u64::MAX - 3);
}

#[test]
fn hex_append_restoration_never_truncates_other_insertions_or_a_split_cell() {
    let mut doc = Document::new(MemorySource::new(b"AB".to_vec()));
    doc.insert(at(2), b"X\0").unwrap();
    assert!(!doc.retract_hex_cell(2, 2).unwrap());
    doc.append_hex_cell(b"Y\0").unwrap();
    let before = doc.generation();
    assert!(!doc.retract_hex_cell(5, 1).unwrap());
    assert!(!doc.retract_hex_cell(2, 2).unwrap());
    assert_eq!(doc.generation(), before);
    doc.insert_fill(at(0), 1, b'~').unwrap();
    assert!(!doc.retract_hex_cell(5, 2).unwrap());
    assert_eq!(contents(&mut doc), b"~ABX\0Y\0");
    doc.undo().unwrap();
    doc.delete(at(5), 1).unwrap();
    assert!(!doc.retract_hex_cell(4, 1).unwrap());
    assert_eq!(contents(&mut doc), b"ABX\0Y");
    doc.undo().unwrap();
    assert!(doc.retract_hex_cell(4, 2).unwrap());
    assert!(!doc.retract_hex_cell(2, 2).unwrap());
    assert_eq!(contents(&mut doc), b"ABX\0");
    doc.undo().unwrap();
    assert_eq!(contents(&mut doc), b"ABX\0Y\0");
    doc.redo().unwrap();
    assert_eq!(contents(&mut doc), b"ABX\0");
}

#[test]
fn hex_word_entry_rejects_an_unrepresentable_half_word_or_invalid_context() {
    let mut editor = Editor::new(Document::new(MemorySource::new(b"A".to_vec())), false);
    let word = Command::WriteHexWord {
        odd: false,
        value: 0x0102,
    };
    assert!(matches!(editor.dispatch(word), Err(Error::NotEditing)));
    editor.dispatch(Command::BeginEdit).unwrap();
    let before = editor.document().generation();
    for rejected in [
        word,
        Command::AppendHexByte(33),
        Command::WriteHexWord {
            odd: true,
            value: 0x0058,
        },
        Command::RestoreHexWord {
            odd: true,
            previous: false,
        },
    ] {
        assert!(editor.dispatch(rejected).is_err());
        assert_eq!(editor.cursor(), at(0));
        assert_eq!(editor.document().generation(), before);
        assert_eq!(contents(editor.document_mut()), b"A");
    }
    editor.dispatch(Command::DiscardEdit).unwrap();
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Text))
        .unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    assert!(
        editor
            .dispatch(Command::WriteHexWord {
                odd: false,
                value: 33
            })
            .is_err()
    );
    assert!(!editor.document().is_dirty());
}

#[test]
fn hex_word_append_overflow_preserves_a_sparse_source_and_cursor() {
    for len in [u64::MAX - 1, u64::MAX] {
        let mut editor = Editor::new(Document::new(SparseSource { len, reads: 0 }), false);
        editor.dispatch(Command::GotoHexEof).unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();
        assert!(matches!(
            editor.dispatch(Command::WriteHexWord {
                odd: false,
                value: 88
            }),
            Err(Error::OutOfBounds { .. })
        ));
        assert_eq!(editor.cursor(), at(len));
        assert_eq!(editor.document().len(), len);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn failed_shifted_source_restore_preserves_pending_bytes_cursor_and_redo() {
    struct InterruptedSource {
        bytes: MemorySource,
        unavailable: std::rc::Rc<std::cell::Cell<bool>>,
    }

    impl ByteSource for InterruptedSource {
        fn len(&self) -> u64 {
            self.bytes.len()
        }

        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            if self.unavailable.get() && offset == at(1) {
                return Ok(0);
            }
            self.bytes.read_at(offset, out)
        }
    }

    let unavailable = std::rc::Rc::new(std::cell::Cell::new(false));
    let source = InterruptedSource {
        bytes: MemorySource::new(b"ABC".to_vec()),
        unavailable: unavailable.clone(),
    };
    let mut editor = Editor::new(Document::new(source), false);
    editor
        .dispatch(Command::InsertFill {
            length: 1,
            byte: b'~',
        })
        .unwrap();
    editor.dispatch(Command::Goto(at(2))).unwrap();
    editor.dispatch(Command::WriteByte(b'X')).unwrap();
    editor.dispatch(Command::WriteByte(b'Y')).unwrap();
    editor.dispatch(Command::Undo).unwrap();
    editor.dispatch(Command::Goto(at(2))).unwrap();
    let version = editor.document().generation();
    unavailable.set(true);
    // The aligned word at one has a readable first byte. Failure at the
    // second must preserve the whole word, the undo chain and the cursor.
    let result = editor.dispatch(Command::RestoreHexWord {
        odd: true,
        previous: false,
    });
    assert!(
        matches!(result, Err(Error::Io(error)) if error.kind() == io::ErrorKind::UnexpectedEof)
    );
    assert_eq!(editor.cursor(), at(2));
    assert_eq!(editor.document().generation(), version);
    let result = editor.dispatch(Command::RestoreByte);
    assert!(
        matches!(result, Err(Error::Io(error)) if error.kind() == io::ErrorKind::UnexpectedEof)
    );
    assert_eq!(editor.cursor(), at(2));
    assert_eq!(editor.document().len(), 4);
    assert_eq!(editor.document().generation(), version);
    assert!(editor.document().is_dirty());

    editor.dispatch(Command::Goto(at(3))).unwrap();
    let result = editor.dispatch(Command::RestorePreviousByteWithHighDigit(0xf));
    assert!(
        matches!(result, Err(Error::Io(error)) if error.kind() == io::ErrorKind::UnexpectedEof)
    );
    assert_eq!(editor.cursor(), at(3));
    assert_eq!(editor.document().generation(), version);

    unavailable.set(false);
    assert_eq!(contents(editor.document_mut()), b"~AXC");
    editor.dispatch(Command::Goto(at(2))).unwrap();
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(contents(editor.document_mut()), b"~AXY");
    editor.dispatch(Command::RestoreByte).unwrap();
    assert_eq!(contents(editor.document_mut()), b"~ABY");
}

#[test]
fn editor_eof_insert_delete_block_and_readonly_guards() {
    let mut editor = Editor::new(Document::new(MemorySource::default()), false);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::ToggleInsert).unwrap();
    editor.dispatch(Command::WriteByte(b'A')).unwrap();
    assert_eq!(editor.cursor(), at(1));
    editor.dispatch(Command::WriteByte(b'B')).unwrap();
    assert_eq!(editor.cursor(), at(2));
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(editor.cursor(), at(1));
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(contents(editor.document_mut()), b"AB");
    editor.complete_save(MemorySource::new(b"AB".to_vec()));
    assert!(!editor.is_inserting());
    editor.dispatch(Command::SelectWholeBlock).unwrap();
    editor.dispatch(Command::DeleteBlock).unwrap();
    assert!(editor.is_editing() && editor.document().is_empty());
    assert!(editor.block_selection().is_none());
    editor.dispatch(Command::DiscardEdit).unwrap();
    assert_eq!(contents(editor.document_mut()), b"AB");

    let mut readonly = Editor::new(Document::new(MemorySource::new(vec![1])), true);
    assert!(matches!(
        readonly.dispatch(Command::InsertFill { length: 1, byte: 2 }),
        Err(Error::ReadOnly)
    ));
    assert!(matches!(
        readonly.dispatch(Command::DeleteBlock),
        Err(Error::ReadOnly)
    ));
    assert!(!readonly.is_editing() && !readonly.document().is_dirty());
}

#[test]
fn structural_history_matches_an_independent_byte_and_origin_model() {
    let seed = b"012345abcdef";
    let initial: Vec<_> = seed
        .iter()
        .enumerate()
        .map(|(i, &b)| (Some(i), b))
        .collect();
    let mut state = initial.clone();
    let mut undo = Vec::new();
    let mut redo = Vec::new();
    let mut doc = Document::new(MemorySource::new(seed.to_vec()));
    let mut random = 0x5EED_4519_u64;
    for step in 0..700 {
        random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
        let op = ((random >> 28) % 11) as usize;
        let index = ((random >> 35) as usize) % (state.len() + 1);
        let mut changed = state.clone();
        match op {
            0 | 1 if state.len() < 60 => {
                let data = [step as u8, (step as u8).wrapping_add(5)];
                if op == 0 {
                    doc.insert(at(index as u64), &data).unwrap();
                    changed.splice(index..index, data.map(|b| (None, b)));
                } else {
                    doc.insert_fill(at(index as u64), 2, data[0]).unwrap();
                    changed.splice(index..index, [(None, data[0]); 2]);
                }
            }
            2 if index < state.len() => {
                let end = (index + 3).min(state.len());
                doc.delete(at(index as u64), (end - index) as u64).unwrap();
                changed.drain(index..end);
            }
            3 if state.len() > 5 => {
                doc.truncate(at(index as u64)).unwrap();
                changed.truncate(index);
            }
            4 | 5 if index < state.len() => {
                let value = step as u8;
                doc.overwrite(at(index as u64), &[value]).unwrap();
                changed[index].1 = value;
            }
            6 if index < state.len() => {
                if let Some(origin) = state[index].0 {
                    doc.restore_byte(at(index as u64)).unwrap();
                    changed[index].1 = seed[origin];
                } else {
                    assert!(matches!(
                        doc.restore_byte(at(index as u64)),
                        Err(Error::NoSourceOrigin)
                    ));
                }
            }
            7 => {
                let previous = undo.pop();
                assert_eq!(doc.undo().unwrap(), previous.is_some());
                if let Some(previous) = previous {
                    redo.push(std::mem::replace(&mut state, previous));
                }
                changed = state.clone();
            }
            8 => {
                let next = redo.pop();
                assert_eq!(doc.redo().unwrap(), next.is_some());
                if let Some(next) = next {
                    undo.push(std::mem::replace(&mut state, next));
                }
                changed = state.clone();
            }
            9 if step % 13 == 0 => {
                doc.discard();
                state.clone_from(&initial);
                changed.clone_from(&initial);
                undo.clear();
                redo.clear();
            }
            _ => {}
        }
        if changed != state {
            undo.push(std::mem::replace(&mut state, changed));
            redo.clear();
        }
        assert_eq!(
            contents(&mut doc),
            state.iter().map(|(_, byte)| *byte).collect::<Vec<_>>(),
            "step {step}"
        );
        assert_eq!(doc.is_dirty(), state != initial, "step {step}");
    }
}
