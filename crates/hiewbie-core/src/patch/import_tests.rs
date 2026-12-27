use super::*;
use crate::patch::{PatchEncoder, PatchPlan, PatchProgress};
use crate::{Command, Editor, MemorySource};

fn document(bytes: &[u8]) -> Document<MemorySource> {
    Document::new(MemorySource::new(bytes.to_vec()))
}

fn contents(document: &mut Document<MemorySource>) -> Vec<u8> {
    let mut bytes = vec![0; document.len() as usize];
    for (index, part) in bytes.chunks_mut(MAX_READ_BYTES).enumerate() {
        let at = FileOffset::new((index * MAX_READ_BYTES) as u64);
        assert_eq!(document.read_at(at, part).unwrap(), part.len());
    }
    bytes
}

fn export(document: &mut Document<MemorySource>) -> Vec<u8> {
    let mut encoder = PatchEncoder::new(PatchPlan::new(document).unwrap());
    let mut out = Vec::new();
    while encoder.step(document, &mut out).unwrap() != PatchProgress::Complete {}
    out
}

fn check(patch: &[u8], document: &mut Document<MemorySource>) -> Result<PatchCheck, Error> {
    let mut check = PatchCheck::new(PatchFile::parse(patch)?, document)?;
    while check.step(document)?.is_none() {
        let (done, total) = check.progress();
        assert!(done <= total, "{done} {total}");
    }
    Ok(check)
}

/// An original file, and an edit with an overwrite, a deletion, insertions at both
/// ends and a long replacement.
fn edited() -> (Vec<u8>, Document<MemorySource>) {
    let original: Vec<u8> = (0..200_000_u32).map(|at| (at * 7 / 3) as u8).collect();
    let mut document = document(&original);
    let at = FileOffset::new;
    document.insert_fill(at(200_000), 3, 0xee).unwrap();
    document.overwrite(at(150_000), b"overwritten").unwrap();
    document.replace_literal(at(90_000), 20_000, b"").unwrap();
    document.insert_fill(at(50_000), 150_000, 0xaa).unwrap();
    document.replace_literal(at(10), 4, b"other").unwrap();
    document.replace_literal(at(0), 0, b"head").unwrap();
    (original, document)
}

#[test]
fn an_exported_patch_gives_the_same_file_as_one_step_of_undo() {
    let (original, mut changed) = edited();
    let expected = contents(&mut changed);
    let patch = export(&mut changed);
    let mut target = document(&original);
    let checked = check(&patch, &mut target).unwrap();
    assert_eq!(checked.progress().0, checked.progress().1);
    assert!(!target.is_dirty());
    let patch = checked.into_patch();
    assert_eq!(patch.target_len(), expected.len() as u64);

    let mut editor = Editor::new(target, false);
    editor.apply_patch(&patch).unwrap();
    assert!(editor.is_editing());
    assert_eq!(contents(editor.document_mut()), expected);
    let plan = PatchPlan::new(editor.document()).unwrap();
    assert_eq!(plan.ranges().len(), patch.ranges());
    editor.dispatch(Command::Undo).unwrap();
    assert!(!editor.document().is_dirty());
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(contents(editor.document_mut()), expected);
}

#[test]
fn a_patch_with_many_ranges_is_one_step_of_undo() {
    let original = vec![0; 20_000];
    let mut changed = document(&original);
    let replacements: Vec<_> = (0..4000)
        .map(|index| crate::LiteralReplacement {
            offset: FileOffset::new(index * 5),
            removed: 1,
            bytes: vec![1],
        })
        .collect();
    changed.replace_many_literal(&replacements).unwrap();
    let patch = export(&mut changed);
    let mut target = document(&original);
    let patch = check(&patch, &mut target).unwrap().into_patch();
    assert_eq!(patch.ranges(), 4000);
    let mut editor = Editor::new(target, false);
    editor.apply_patch(&patch).unwrap();
    assert_eq!(contents(editor.document_mut()), contents(&mut changed));
    editor.dispatch(Command::Undo).unwrap();
    assert!(!editor.document().is_dirty());
}

#[test]
fn another_original_is_refused_with_the_place_and_other_differences_are_told() {
    let (original, mut changed) = edited();
    let patch = export(&mut changed);
    // A byte that the patch replaces.
    let mut other = original.clone();
    other[150_003] ^= 1;
    let mut target = document(&other);
    let error = check(&patch, &mut target).err().unwrap().to_string();
    assert_eq!(
        error,
        "The 11 bytes at 249F0h are not the ones that the patch replaces"
    );
    assert!(!target.is_dirty());
    // A byte that it does not replace.
    let mut other = original.clone();
    other[60_000] ^= 1;
    let mut target = document(&other);
    let mut check = PatchCheck::new(PatchFile::parse(&patch).unwrap(), &target).unwrap();
    let matched = loop {
        if let Some(matched) = check.step(&mut target).unwrap() {
            break matched;
        }
    };
    assert_eq!(matched, PatchMatch::RangesOnly);
    // Another length, and an edit that is not saved.
    let short = document(&original[1..]);
    let error = PatchCheck::new(PatchFile::parse(&patch).unwrap(), &short);
    let error = error.err().unwrap().to_string();
    assert_eq!(
        error,
        "The patch is for a file of 200000 bytes. This one has 199999."
    );
    let mut dirty = document(&original);
    dirty.overwrite(FileOffset::new(0), b"zz").unwrap();
    assert!(PatchCheck::new(PatchFile::parse(&patch).unwrap(), &dirty).is_err());
}

#[test]
fn a_damaged_patch_is_refused_with_its_line() {
    let mut changed = document(b"ABC");
    changed.overwrite(FileOffset::new(1), b"X").unwrap();
    let good = String::from_utf8(export(&mut changed)).unwrap();
    assert!(PatchFile::parse(good.as_bytes()).is_ok());
    let parse = |text: &str| {
        let error = PatchFile::parse(text.as_bytes()).err();
        error.map_or_else(String::new, |error| error.to_string())
    };
    for (from, to, expected) in [
        (
            r#""version":1"#,
            r#""version":2"#,
            "Line 1 of the patch: this is not",
        ),
        (
            r#""version":1"#,
            r#""version":1,"more":0"#,
            "Line 1 of the patch: unknown field",
        ),
        (
            r#""version":1"#,
            r#""version":1.0"#,
            "Line 1 of the patch: invalid type",
        ),
        (
            r#""version":1"#,
            r#""version":1,"version":1"#,
            "Line 1 of the patch: duplicate",
        ),
        (
            r#""hex":"58""#,
            r#""hex":"5G""#,
            "Line 3 of the patch: a data record",
        ),
        (
            r#""hex":"58""#,
            r#""hex":"5858""#,
            "Line 3 of the patch: the data does not",
        ),
        (
            r#""hex":"58""#,
            r#""hex":"""#,
            "Line 3 of the patch: a data record",
        ),
        (
            r#""ranges":1"#,
            r#""ranges":2"#,
            "Line 4 of the patch: the number of ranges",
        ),
        (
            r#""source_offset":1"#,
            r#""source_offset":2"#,
            "Line 2 of the patch: the range is empty",
        ),
        (
            r#""source_offset":1,"source_length":1"#,
            r#""source_offset":1,"source_length":9"#,
            "Line 2 of the patch: the range ends behind",
        ),
        (
            r#""source_length":3"#,
            r#""source_length":4"#,
            "Line 4 of the patch: the lengths",
        ),
        ("\n{\"type\":\"end\"", "\n{\"type\":\"end\" ", ""),
    ] {
        assert_eq!(good.matches(from).count(), 1, "{from}");
        let error = parse(&good.replace(from, to));
        assert!(error.starts_with(expected), "{from}: {error}");
        assert_eq!(error.is_empty(), expected.is_empty(), "{from}: {error}");
    }
    // Every cut, and bytes after the end.
    for length in 0..good.len() {
        assert!(!parse(&good[..length]).is_empty(), "{length}");
    }
    assert!(parse(&format!("{good}\n")).contains("goes on after"));
    // The hash of the result is checked before the edit.
    let line = good.lines().last().unwrap();
    let digest = &line[line.len() - 66..line.len() - 2];
    let wrong = good.replace(digest, &"0".repeat(64));
    let error = check(wrong.as_bytes(), &mut document(b"ABC")).err();
    assert!(error.unwrap().to_string().contains("The patch is damaged"));
}
