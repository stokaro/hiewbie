//! Real command boundaries over a pending disk tier.

use super::*;
use crate::{
    BlockFillProgress, BlockPattern, Command, Editor, TransformAction, ViewMode,
    transform::{TransformDirection, TransformProgram, TransformWidth},
};

#[test]
fn crypt_preview_cancel_and_apply_over_a_full_memory_tier() {
    let (mut doc, store) = spilling(vec![0; MEMORY + 4]);
    doc.overwrite(at(0), &vec![0x42; MEMORY]).unwrap();
    let mut editor = Editor::new(doc, false);
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor.begin_edit_with_pending().unwrap();
    let before = read_all(editor.document_mut());
    for apply in [false, true] {
        let program = TransformProgram::parse("ADD AL,1\nLOOP 1").unwrap();
        editor
            .start_transform(
                TransformAction::Value,
                FileRange {
                    offset: at(MEMORY - 1),
                    len: 3,
                },
                program,
                TransformWidth::Byte,
                TransformDirection::Forward,
            )
            .unwrap();
        assert!(editor.advance_transform().unwrap());
        assert_eq!(editor.transform_output(), Some(&[0x43, 1, 1][..]));
        assert_eq!(read_all(editor.document_mut()), before);
        assert_eq!(store.len(), 0);
        if apply {
            editor.apply_transform().unwrap();
        } else {
            editor.cancel_transform();
        }
    }
    let mut expected = before.clone();
    expected[MEMORY - 1..MEMORY + 2].copy_from_slice(&[0x43, 1, 1]);
    assert!(editor.document().has_spilled_edits());
    assert_eq!(read_all(editor.document_mut()), expected);
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(read_all(editor.document_mut()), before);
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(read_all(editor.document_mut()), expected);
    assert_eq!(editor.document().source().as_slice(), vec![0; MEMORY + 4]);
}

fn editor_with_spill() -> Editor<MemorySource> {
    let (mut doc, _) = spilling(source(MEMORY * 3));
    spill_from(&mut doc, 0, &[0x5a; 2048]);
    doc.finish_bulk();
    let mut editor = Editor::new(doc, false);
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor
}

#[test]
fn block_fill_cancel_and_commit_cover_memory_disk_and_untouched_source() {
    let mut editor = editor_with_spill();
    let before = read_all(editor.document_mut());
    for offset in [13, MEMORY * 2] {
        editor.dispatch(Command::Goto(at(offset))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
    }
    let mark = editor.block_selection();
    let pattern = BlockPattern::new(&[0x03, 0x04, 0x05]).unwrap();
    editor.dispatch(Command::FillBlock(pattern)).unwrap();
    assert!(matches!(
        editor.advance_block_fill().unwrap(),
        BlockFillProgress::Checking { .. }
    ));
    editor.cancel_block_fill();
    assert_eq!(read_all(editor.document_mut()), before);
    editor.dispatch(Command::FillBlock(pattern)).unwrap();
    while matches!(
        editor.advance_block_fill().unwrap(),
        BlockFillProgress::Checking { .. }
    ) {}
    let mut after = before.clone();
    for (i, byte) in after[13..=MEMORY * 2].iter_mut().enumerate() {
        *byte = [3, 4, 5][i % 3];
    }
    assert!(editor.is_editing());
    assert_eq!(editor.block_selection(), mark);
    assert_eq!(read_all(editor.document_mut()), after);
    assert!(editor.document().pending_memory_entries() <= MEMORY);
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(read_all(editor.document_mut()), before);
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(read_all(editor.document_mut()), after);
}

#[derive(Debug)]
struct Imported(Vec<u8>);

impl EditSnapshot for Imported {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_exact_at(&self, offset: FileOffset, out: &mut [u8]) -> io::Result<()> {
        let start = offset.get() as usize;
        out.copy_from_slice(&self.0[start..start + out.len()]);
        Ok(())
    }
}

#[test]
fn snapshot_import_overwrites_or_inserts_without_changing_the_other_pending_bytes() {
    for placement in [BlockPlacement::Overwrite, BlockPlacement::Insert] {
        let mut editor = editor_with_spill();
        let before = read_all(editor.document_mut());
        let input = source(MEMORY + 3001);
        editor.dispatch(Command::Goto(at(105))).unwrap();
        let plan = editor
            .prepare_block_import(input.len() as u64, placement)
            .unwrap();
        editor
            .apply_block_import(plan, Arc::new(Imported(input.clone())))
            .unwrap();
        let mut after = before.clone();
        let end = if placement == BlockPlacement::Insert {
            105
        } else {
            105 + input.len()
        };
        after.splice(105..end, input);
        assert_eq!(read_all(editor.document_mut()), after);
        editor.dispatch(Command::Undo).unwrap();
        assert_eq!(read_all(editor.document_mut()), before);
        editor.dispatch(Command::Redo).unwrap();
        assert_eq!(read_all(editor.document_mut()), after);
    }
}
