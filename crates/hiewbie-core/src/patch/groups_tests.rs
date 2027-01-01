use super::*;
use crate::{Command, Editor, MemorySource};
use sha2::{Digest, Sha256};

const SOURCE: &[u8] = b"0123456789abcdef0123456789ABCDEF";

fn editor(source: &[u8]) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(source.to_vec())), false);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
}

fn write(editor: &mut Editor<MemorySource>, offset: u64, bytes: &[u8]) {
    editor
        .document_mut()
        .overwrite(FileOffset::new(offset), bytes)
        .unwrap();
}

fn content(editor: &mut Editor<MemorySource>) -> Vec<u8> {
    let mut bytes = vec![0; editor.document().len() as usize];
    assert_eq!(
        read(editor.document_mut(), 0, &mut bytes).unwrap(),
        bytes.len()
    );
    bytes
}

/// Two groups: `first` changes 2 and 8..10, `second` changes 20..22.
fn two_groups() -> (Editor<MemorySource>, PatchGroups) {
    let mut editor = editor(SOURCE);
    let mut groups = PatchGroups::default();
    write(&mut editor, 2, b"X");
    write(&mut editor, 8, b"YZ");
    let changes = groups.ungrouped(editor.document_mut()).unwrap();
    assert_eq!(changes.len(), 2);
    groups.add("first", changes).unwrap();
    assert!(groups.ungrouped(editor.document_mut()).unwrap().is_empty());
    write(&mut editor, 20, b"!?");
    let changes = groups.ungrouped(editor.document_mut()).unwrap();
    groups.add("second", changes).unwrap();
    groups.set_note(1, "The other check").unwrap();
    (editor, groups)
}

fn base_hash(source: &[u8], groups: &PatchGroups, step: usize) -> [u8; 32] {
    let mut hash = Sha256::new();
    for (index, part) in source.chunks(step).enumerate() {
        let mut part = part.to_vec();
        groups.cover_with_base((index * step) as u64, &mut part);
        hash.update(&part);
    }
    hash.finalize().into()
}

#[test]
fn any_choice_of_groups_has_its_own_bytes_and_undo_follows() {
    let (mut editor, groups) = two_groups();
    let expected = |first: bool, second: bool| {
        let mut bytes = SOURCE.to_vec();
        if first {
            bytes[2] = b'X';
            bytes[8..10].copy_from_slice(b"YZ");
        }
        if second {
            bytes[20..22].copy_from_slice(b"!?");
        }
        bytes
    };
    let mut states = vec![(true, true)];
    for (group, on) in [(0, false), (1, false), (0, true), (1, true), (0, false)] {
        let (mut first, mut second) = *states.last().unwrap();
        if group == 0 {
            first = on
        } else {
            second = on
        }
        assert!(
            editor
                .switch_patch_group(&groups.groups()[group], on)
                .unwrap()
        );
        // A second time changes nothing and makes no step of Undo.
        assert!(
            !editor
                .switch_patch_group(&groups.groups()[group], on)
                .unwrap()
        );
        assert_eq!(content(&mut editor), expected(first, second));
        for (index, on) in [first, second].into_iter().enumerate() {
            let state = groups.groups()[index].state(editor.document_mut()).unwrap();
            assert_eq!(state == GroupState::On, on);
        }
        states.push((first, second));
    }
    // With every group off the document is the saved file again.
    editor
        .switch_patch_group(&groups.groups()[1], false)
        .unwrap();
    assert_eq!(content(&mut editor), SOURCE);
    assert!(
        PatchPlan::new(editor.document())
            .unwrap()
            .ranges()
            .is_empty()
    );
    for &(first, second) in states.iter().rev() {
        editor.dispatch(Command::Undo).unwrap();
        assert_eq!(content(&mut editor), expected(first, second));
    }
}

#[test]
fn other_edits_stay_and_an_edit_inside_a_group_stops_the_switch() {
    let (mut editor, groups) = two_groups();
    write(&mut editor, 30, b"*");
    editor
        .switch_patch_group(&groups.groups()[0], false)
        .unwrap();
    assert_eq!(content(&mut editor)[30], b'*');
    assert_eq!(content(&mut editor)[2], SOURCE[2]);

    write(&mut editor, 9, b"#");
    let before = content(&mut editor);
    assert_eq!(
        groups.groups()[0].state(editor.document_mut()).unwrap(),
        GroupState::Mixed(FileOffset::new(8))
    );
    let error = editor
        .switch_patch_group(&groups.groups()[0], true)
        .unwrap_err()
        .to_string();
    assert!(error.contains("first has other bytes at 8"), "{error}");
    assert_eq!(content(&mut editor), before);

    // Half on, half off.
    write(&mut editor, 8, b"89");
    write(&mut editor, 2, b"X");
    assert_eq!(
        groups.groups()[0].state(editor.document_mut()).unwrap(),
        GroupState::Mixed(FileOffset::new(8))
    );
}

#[test]
fn an_edit_that_moves_bytes_has_no_groups() {
    let (mut editor, groups) = two_groups();
    editor.document_mut().delete(FileOffset::new(0), 1).unwrap();
    let before = content(&mut editor);
    for error in [
        groups
            .ungrouped(editor.document_mut())
            .unwrap_err()
            .to_string(),
        editor
            .switch_patch_group(&groups.groups()[0], false)
            .unwrap_err()
            .to_string(),
    ] {
        assert!(error.contains("inserts or deletes bytes"), "{error}");
    }
    assert_eq!(content(&mut editor), before);
}

/// The file was saved with a group on. It can still be switched off, and the base is the
/// same file as before.
#[test]
fn a_save_with_a_group_on_keeps_its_base() {
    let (_, groups) = two_groups();
    let base = base_hash(SOURCE, &groups, 5);
    assert_eq!(base, <[u8; 32]>::from(Sha256::digest(SOURCE)));
    let mut saved = SOURCE.to_vec();
    saved[20..22].copy_from_slice(b"!?");
    for step in [1, 7, 21, 64] {
        assert_eq!(base_hash(&saved, &groups, step), base);
    }
    let mut editor = editor(&saved);
    let state = |editor: &mut Editor<MemorySource>, index: usize| {
        groups.groups()[index].state(editor.document_mut()).unwrap()
    };
    assert_eq!(state(&mut editor, 0), GroupState::Off);
    assert_eq!(state(&mut editor, 1), GroupState::On);
    editor
        .switch_patch_group(&groups.groups()[1], false)
        .unwrap();
    assert_eq!(content(&mut editor), SOURCE);
    assert!(editor.document().is_dirty());
    // And on again: that is the saved file, without a change.
    editor
        .switch_patch_group(&groups.groups()[1], true)
        .unwrap();
    assert!(
        PatchPlan::new(editor.document())
            .unwrap()
            .ranges()
            .is_empty()
    );

    // Another file has another base.
    saved[0] = b'-';
    assert_ne!(base_hash(&saved, &groups, 7), base);
}

#[test]
fn a_new_group_takes_only_bytes_that_no_group_has() {
    let (mut editor, mut groups) = two_groups();
    // Around and inside the first group.
    write(&mut editor, 6, b"abcdef");
    let changes = groups.ungrouped(editor.document_mut()).unwrap();
    let places: Vec<_> = changes.iter().map(GroupChange::range).collect();
    assert_eq!(places, [6..8, 10..12]);
    assert!(
        groups
            .add("second", changes.clone())
            .unwrap_err()
            .to_string()
            .contains("there is a group second already")
    );
    assert_eq!(groups.groups().len(), 2);
    groups.add(" third ", changes.clone()).unwrap();
    assert_eq!(groups.groups()[2].name(), "third");

    let error = groups.add("fourth", changes).unwrap_err().to_string();
    assert!(error.contains("fourth and third both change 6"), "{error}");
    assert!(groups.add("none", Vec::new()).is_err());
    for name in ["", " ", "a\nb", &"x".repeat(61)] {
        assert!(groups.rename(0, name).is_err(), "{name:?}");
    }
    assert!(groups.rename(0, "first").is_ok());
    assert!(groups.rename(0, "third").is_err());
    assert_eq!(groups.remove(1).unwrap().name(), "second");
    assert!(groups.remove(5).is_none());
}

#[test]
fn the_file_gives_back_everything_and_damage_is_refused() {
    let (_, mut groups) = two_groups();
    groups.set_enabled(0, false);
    let base = GroupBase {
        length: SOURCE.len() as u64,
        sha256: base_hash(SOURCE, &groups, 9),
    };
    let text = String::from_utf8(groups.encode(base).unwrap()).unwrap();
    assert_eq!(
        PatchGroups::decode(text.as_bytes()).unwrap(),
        (groups, base)
    );
    assert!(text.contains(r#""note": "The other check""#), "{text}");

    for (from, to) in [
        ("\"version\": 1", "\"version\": 2"),
        ("hiewbie-patch-groups", "hiewbie-patch"),
        ("\"note\"", "\"comment\""),
        ("\"enabled\": true", "\"enabled\": 1"),
        ("\"offset\": 2,", "\"offset\": 2, \"offset\": 3,"),
        // Beyond the end, upside down, other lengths, and no change at all.
        ("\"offset\": 20", "\"offset\": 31"),
        ("\"offset\": 20", "\"offset\": 18446744073709551615"),
        ("\"base\": \"32\"", "\"base\": \"3\""),
        ("\"base\": \"32\"", "\"base\": \"3G\""),
        ("\"base\": \"32\"", "\"base\": \"3232\""),
        ("\"base\": \"32\"", "\"base\": \"58\""),
        // Two groups for the same byte, and two with the same name.
        ("\"offset\": 20", "\"offset\": 9"),
        ("\"second\"", "\"first\""),
        ("\"base_length\": 32", "\"base_length\": 8"),
    ] {
        assert!(text.contains(from), "{from}");
        let damaged = text.replacen(from, to, 1);
        assert!(PatchGroups::decode(damaged.as_bytes()).is_err(), "{to}");
    }
    assert!(PatchGroups::decode(&text.as_bytes()[..text.len() / 2]).is_err());
    assert!(PatchGroups::decode(b"").is_err());
}
