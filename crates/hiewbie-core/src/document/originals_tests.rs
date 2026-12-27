use super::*;
use crate::{Command, Editor, MemorySource};

fn at(value: u64) -> FileOffset {
    FileOffset::new(value)
}

fn contents(document: &mut Document<MemorySource>) -> Vec<u8> {
    let mut output = vec![0; document.len() as usize];
    for (index, part) in output.chunks_mut(MAX_READ_BYTES).enumerate() {
        let start = at((index * MAX_READ_BYTES) as u64);
        document.read_at(start, part).unwrap();
    }
    output
}

/// Save as an adapter does: the bytes, and what they replaced.
fn save(document: &mut Document<MemorySource>) {
    let next = document.saved_edits_after_save().unwrap();
    let bytes = contents(document);
    document.rebase(MemorySource::new(bytes));
    assert!(document.saved_edits().unwrap().is_empty());
    document.keep_saved_edits(Some(next));
}

fn values(kept: &SavedOriginals) -> Vec<(u64, Vec<u8>)> {
    kept.ranges()
        .map(|(start, bytes)| (start.get(), bytes.to_vec()))
        .collect()
}

/// The values before the last saved edit of each byte.
fn kept(document: &Document<MemorySource>) -> Vec<(u64, Vec<u8>)> {
    values(&document.saved_edits().unwrap().previous)
}

fn first(document: &Document<MemorySource>) -> Vec<(u64, Vec<u8>)> {
    values(&document.saved_edits().unwrap().first)
}

fn document(bytes: &[u8]) -> Document<MemorySource> {
    let mut document = Document::new(MemorySource::new(bytes.to_vec()));
    document.keep_saved_edits(Some(SavedEdits::default()));
    document
}

#[test]
fn a_saved_byte_goes_back_step_by_step() {
    let mut doc = document(b"abcdef");
    doc.overwrite(at(1), b"XY").unwrap();
    save(&mut doc);
    assert_eq!(kept(&doc), [(1, b"bc".to_vec())]);

    doc.overwrite(at(1), b"!").unwrap();
    // First the value in the file, then the one from before the save.
    doc.restore_older_byte(at(1)).unwrap();
    assert_eq!(contents(&mut doc), b"aXYdef");
    assert!(!doc.is_dirty());
    doc.restore_older_byte(at(1)).unwrap();
    assert_eq!(contents(&mut doc), b"abYdef");
    // The next step leads back to the file, and Undo takes each step back.
    doc.restore_older_byte(at(1)).unwrap();
    assert_eq!(contents(&mut doc), b"aXYdef");
    assert!(!doc.is_dirty());
    doc.undo().unwrap();
    assert_eq!(contents(&mut doc), b"abYdef");
    doc.undo().unwrap();
    assert_eq!(contents(&mut doc), b"aXYdef");
    doc.restore_older_byte(at(0)).unwrap();
    assert!(!doc.is_dirty());
    // Without the setting F3 stops at the file.
    doc.keep_saved_edits(None);
    doc.restore_older_byte(at(1)).unwrap();
    assert!(!doc.is_dirty());
}

/// 74, then 75 and EB with F9 after each. The step leads to 75, and 74 has a
/// command of its own.
#[test]
fn a_step_takes_back_one_save_of_the_byte() {
    let mut doc = document(&[0x74, 0x10, 0x20, 0x30]);
    doc.overwrite(at(0), &[0x75]).unwrap();
    save(&mut doc);
    doc.overwrite(at(0), &[0xeb]).unwrap();
    save(&mut doc);
    // A save of another byte is no edit of this one.
    doc.overwrite(at(3), &[0x31]).unwrap();
    save(&mut doc);
    assert_eq!(kept(&doc), [(0, vec![0x75]), (3, vec![0x30])]);
    assert_eq!(first(&doc), [(0, vec![0x74]), (3, vec![0x30])]);

    doc.restore_older_byte(at(0)).unwrap();
    assert_eq!(contents(&mut doc)[0], 0x75);
    // A repeated step does not walk through the history.
    doc.restore_older_byte(at(0)).unwrap();
    assert_eq!(contents(&mut doc)[0], 0xeb);
    assert!(!doc.is_dirty());

    // The first value comes from the file and from a pending change.
    for pending in [None, Some(0x99)] {
        if let Some(byte) = pending {
            doc.overwrite(at(0), &[byte]).unwrap();
        }
        doc.restore_older::<1>(at(0), OlderValue::First).unwrap();
        assert_eq!(contents(&mut doc)[0], 0x74);
        doc.discard();
        assert_eq!(contents(&mut doc)[0], 0xeb);
    }

    // A saved step is an edit itself, and so is the first value.
    doc.restore_older_byte(at(0)).unwrap();
    save(&mut doc);
    assert_eq!(kept(&doc)[0], (0, vec![0xeb]));
    assert_eq!(first(&doc)[0], (0, vec![0x74]));
    doc.restore_older::<1>(at(0), OlderValue::First).unwrap();
    save(&mut doc);
    assert_eq!(contents(&mut doc)[0], 0x74);
    assert_eq!(kept(&doc)[0], (0, vec![0x75]));
    assert_eq!(first(&doc), [(3, vec![0x30])]);
    assert!(!doc.has_first_value(at(0)));
    assert!(doc.has_first_value(at(3)));
    // From there a new edit starts with 74 again.
    doc.overwrite(at(0), &[0x76]).unwrap();
    save(&mut doc);
    assert_eq!(kept(&doc)[0], (0, vec![0x74]));
    assert_eq!(first(&doc)[0], (0, vec![0x74]));
}

#[test]
fn originals_move_with_their_bytes() {
    let mut doc = document(b"abcdefgh");
    doc.overwrite(at(1), b"X").unwrap();
    doc.overwrite(at(4), b"YZ").unwrap();
    save(&mut doc);
    doc.insert(at(0), b"12").unwrap();
    doc.delete(at(6), 1).unwrap();
    save(&mut doc);
    assert_eq!(contents(&mut doc), b"12aXcdZgh");
    assert_eq!(kept(&doc), [(3, b"b".to_vec()), (6, b"f".to_vec())]);
    // An inserted byte has no original.
    assert!(matches!(
        {
            doc.insert(at(0), b"0").unwrap();
            doc.restore_older_byte(at(0))
        },
        Err(Error::NoSourceOrigin)
    ));
}

#[test]
fn a_replaced_block_keeps_the_bytes_that_changed() {
    let mut bytes = vec![0x90; 200_000];
    bytes[70_000] = 1;
    let mut doc = document(&bytes);
    let range = crate::formats::FileRange {
        offset: at(10),
        len: 150_000,
    };
    doc.stage_pattern(range, crate::BlockPattern::new(&[0x90]).unwrap())
        .unwrap();
    save(&mut doc);
    assert_eq!(kept(&doc), [(70_000, vec![1])]);
    doc.stage_pattern(range, crate::BlockPattern::new(&[0xcc]).unwrap())
        .unwrap();
    save(&mut doc);
    assert_eq!(kept(&doc), [(10, vec![0x90; 150_000])]);
    assert_eq!(first(&doc), [(10, bytes[10..150_010].to_vec())]);
}

#[test]
fn a_change_over_the_limit_is_refused() {
    let mut doc = document(&vec![0; MAX_ORIGINAL_BYTES + 1]);
    let range = crate::formats::FileRange {
        offset: at(0),
        len: MAX_ORIGINAL_BYTES as u64 + 1,
    };
    doc.stage_pattern(range, crate::BlockPattern::new(&[1]).unwrap())
        .unwrap();
    assert!(matches!(
        doc.saved_edits_after_save(),
        Err(Error::LimitExceeded {
            limit: MAX_ORIGINAL_BYTES,
            ..
        })
    ));
    let mut ranges = SavedOriginals::default();
    ranges.push(at(4), b"ab").unwrap();
    ranges.push(at(6), b"c").unwrap();
    assert_eq!(ranges.ranges().count(), 1);
    assert!(ranges.push(at(6), b"d").is_err());
    assert_eq!(ranges.get(at(6)), Some(b'c'));
    assert_eq!((ranges.get(at(3)), ranges.get(at(7))), (None, None));
}

#[test]
fn f3_and_not_backspace_reaches_the_original() {
    let mut doc = document(b"a\0b\0c\0");
    doc.overwrite(at(2), b"X\0").unwrap();
    save(&mut doc);
    let mut editor = Editor::new(doc, false);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::Goto(at(3))).unwrap();
    editor.dispatch(Command::RestorePreviousByte).unwrap();
    assert!(!editor.document().is_dirty());
    assert_eq!(editor.cursor(), at(2));
    editor.dispatch(Command::RestoreByte).unwrap();
    assert_eq!(contents(editor.document_mut()), b"a\0b\0c\0");
    editor.dispatch(Command::Undo).unwrap();
    // A character of two bytes is one step.
    editor
        .dispatch(Command::RestoreHexWord {
            odd: false,
            previous: false,
        })
        .unwrap();
    assert_eq!(contents(editor.document_mut()), b"a\0b\0c\0");
    editor.dispatch(Command::Goto(at(4))).unwrap();
    editor
        .dispatch(Command::RestoreHexWord {
            odd: false,
            previous: true,
        })
        .unwrap();
    assert!(!editor.document().is_dirty());
}
