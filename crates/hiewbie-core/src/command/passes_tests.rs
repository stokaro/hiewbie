use super::*;
use crate::{Document, MemorySource, ViewMode};
use std::num::NonZeroU16;

fn editor(bytes: &[u8]) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false);
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor
}

fn bytes(editor: &mut Editor<MemorySource>) -> Vec<u8> {
    let mut bytes = vec![0; editor.document().len() as usize];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    bytes
}

/// Play `commands` as long as another pass can follow.
fn play(editor: &mut Editor<MemorySource>, commands: &[Command]) -> (MacroPasses, LastPass) {
    let mut run = editor.begin_macro_passes().unwrap();
    loop {
        for command in commands {
            editor.dispatch(*command).unwrap();
        }
        if let Some(last) = editor.end_macro_pass(&mut run).unwrap() {
            return (run, last);
        }
    }
}

fn down() -> Command {
    Command::MoveRows {
        rows: 1,
        width: NonZeroU16::new(4).unwrap(),
    }
}

#[test]
fn passes_to_the_end_of_the_file_are_one_step_of_undo() {
    let mut editor = editor(&[0; 18]);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(9)).unwrap();
    editor.dispatch(Command::Goto(FileOffset::new(4))).unwrap();
    let pass = [Command::WriteByte(0xff), Command::Move(-1), down()];
    let (run, last) = play(&mut editor, &pass);
    // The row at 16 has the column too, and there is no other row.
    assert_eq!((run.passes(), run.changes(), last), (4, 4, LastPass::Stays));
    let mut expected = vec![0; 18];
    expected[0] = 9;
    for row in [4, 8, 12, 16] {
        expected[row] = 0xff;
    }
    assert_eq!(bytes(&mut editor), expected);
    editor.dispatch(Command::Undo).unwrap();
    let mut before = vec![0; 18];
    before[0] = 9;
    assert_eq!(bytes(&mut editor), before);
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(bytes(&mut editor), expected);
    editor.dispatch(Command::Undo).unwrap();
    editor.dispatch(Command::Undo).unwrap();
    assert!(!editor.document().is_dirty());
}

#[test]
fn a_pass_that_makes_the_file_longer_is_taken_back() {
    let mut editor = editor(&[0; 4]);
    editor.dispatch(Command::BeginEdit).unwrap();
    let mut run = editor.begin_macro_passes().unwrap();
    editor.dispatch(Command::WriteByte(1)).unwrap();
    assert_eq!(editor.end_macro_pass(&mut run).unwrap(), None);
    editor.dispatch(Command::Goto(FileOffset::new(3))).unwrap();
    editor.dispatch(Command::WriteByte(1)).unwrap();
    editor.dispatch(Command::AppendHexByte(1)).unwrap();
    let last = editor.end_macro_pass(&mut run).unwrap();
    assert_eq!(last, Some(LastPass::TooLong));
    assert_eq!((run.passes(), run.changes()), (1, 1));
    assert_eq!(bytes(&mut editor), [1, 0, 0, 0]);
    assert_eq!(editor.cursor(), FileOffset::new(1));
    // The pass that was taken back does not come again.
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(bytes(&mut editor), [1, 0, 0, 0]);
    editor.dispatch(Command::Undo).unwrap();
    assert!(!editor.document().is_dirty());
}

#[test]
fn passes_over_a_block_start_with_it_and_change_nothing_behind_it() {
    let range = crate::formats::FileRange {
        offset: FileOffset::new(4),
        len: 7,
    };
    let block = Command::SelectFileBlock(range);
    let mut editor = editor(&[0; 16]);
    editor.dispatch(block).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::Goto(FileOffset::new(12))).unwrap();
    let pass = [Command::WriteByte(1), Command::WriteByte(2)];
    let (run, last) = play(&mut editor, &pass);
    // The fourth pass would write the first byte behind the block.
    assert_eq!((run.passes(), last), (3, LastPass::TooLong));
    let mut expected = vec![0; 16];
    expected[4..10].copy_from_slice(&[1, 2, 1, 2, 1, 2]);
    assert_eq!(bytes(&mut editor), expected);

    // Passes that insert bytes still end with the block.
    editor.dispatch(Command::DiscardEdit).unwrap();
    editor.dispatch(block).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    let pass = [Command::InsertFill { length: 1, byte: 7 }, Command::Move(2)];
    let (run, last) = play(&mut editor, &pass);
    assert_eq!((run.passes(), last), (7, LastPass::End));
    let mut expected = vec![0; 4];
    expected.extend([7, 0].repeat(7));
    expected.extend([0; 5]);
    assert_eq!(bytes(&mut editor), expected);
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut editor), [0; 16]);
}

#[test]
fn an_incomplete_pass_and_a_macro_that_stays_end_the_run() {
    let mut editor = editor(&[0; 16]);
    editor.dispatch(Command::BeginEdit).unwrap();
    let mut run = editor.begin_macro_passes().unwrap();
    editor.dispatch(Command::WriteByte(1)).unwrap();
    assert_eq!(editor.end_macro_pass(&mut run).unwrap(), None);
    editor.dispatch(Command::WriteByte(1)).unwrap();
    editor.take_back_macro_pass(&run).unwrap();
    assert_eq!(bytes(&mut editor)[..2], [1, 0]);
    assert_eq!(editor.cursor(), FileOffset::new(1));

    let pass = [Command::WriteByte(5), Command::Move(-1)];
    let (run, last) = play(&mut editor, &pass);
    assert_eq!((run.passes(), last), (1, LastPass::Stays));
}

#[test]
fn a_long_run_stops_at_the_limit_of_changes() {
    let mut editor = editor(&vec![0; MAX_CHANGES + 100]);
    editor.dispatch(Command::BeginEdit).unwrap();
    let (run, last) = play(&mut editor, &[Command::WriteByte(1)]);
    assert_eq!((run.passes(), last), (MAX_CHANGES, LastPass::Full));
    editor.dispatch(Command::Undo).unwrap();
    assert!(!editor.document().is_dirty());
}
