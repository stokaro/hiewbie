//! Research-only replay of a HEM guest's reviewed bytes through the real editor.

use std::collections::BTreeMap;

use hiewbie_core::formats::FileRange;
use hiewbie_core::{
    Command, Document, DocumentRevision, Editor, Error, FileOffset, LiteralReplacement,
    MemorySource,
};
use serde::Deserialize;

const MAX_CHANGED_BYTES: usize = 64;
const STALE: Error = Error::Unavailable("HEM reply or review no longer matches the document");
const BAD_PROPOSAL: Error = Error::InvalidPattern("HEM proposal exceeds its granted write set");

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    offset: u64,
    before: u8,
    after: u8,
}

#[derive(Deserialize)]
struct Evidence {
    schema_version: u32,
    baseline: String,
    cases: BTreeMap<String, BTreeMap<String, Vec<Change>>>,
}

struct PendingReview {
    ticket: u64,
    revision: DocumentRevision,
    grant: FileRange,
    changes: Option<Vec<Change>>,
}

#[derive(Default)]
struct ResearchBridge {
    next_ticket: u64,
    active: Option<PendingReview>,
}

impl ResearchBridge {
    fn begin(&mut self, editor: &Editor<MemorySource>, grant: FileRange) -> Result<u64, Error> {
        if grant.len == 0
            || grant
                .offset
                .get()
                .checked_add(grant.len)
                .is_none_or(|end| end > editor.document().len())
        {
            return Err(BAD_PROPOSAL);
        }
        let revision = editor.document().revision()?;
        self.next_ticket = self
            .next_ticket
            .checked_add(1)
            .ok_or(Error::GenerationExhausted)?;
        self.active = Some(PendingReview {
            ticket: self.next_ticket,
            revision,
            grant,
            changes: None,
        });
        Ok(self.next_ticket)
    }

    fn receive(
        &mut self,
        editor: &Editor<MemorySource>,
        ticket: u64,
        changes: Vec<Change>,
    ) -> Result<(), Error> {
        let pending = self
            .active
            .as_mut()
            .filter(|pending| pending.ticket == ticket)
            .ok_or(STALE)?;
        if pending.changes.is_some() || !pending.revision.matches(editor.document()) {
            return Err(STALE);
        }
        let start = pending.grant.offset.get();
        let end = start + pending.grant.len;
        if changes.len() > MAX_CHANGED_BYTES
            || changes
                .iter()
                .any(|change| !(start..end).contains(&change.offset))
            || changes
                .windows(2)
                .any(|pair| pair[0].offset >= pair[1].offset)
        {
            return Err(BAD_PROPOSAL);
        }
        pending.changes = Some(changes);
        Ok(())
    }

    fn finish(
        &mut self,
        editor: &mut Editor<MemorySource>,
        ticket: u64,
        approved: bool,
    ) -> Result<bool, Error> {
        if !self
            .active
            .as_ref()
            .is_some_and(|pending| pending.ticket == ticket)
        {
            return Err(STALE);
        }
        let pending = self.active.take().ok_or(STALE)?;
        if !approved {
            return Ok(false);
        }
        let changes = pending.changes.ok_or(STALE)?;
        if !pending.revision.matches(editor.document()) {
            return Err(STALE);
        }
        if changes.is_empty() {
            return Ok(false);
        }
        if editor.is_read_only() {
            return Err(Error::ReadOnly);
        }
        let mut replacements = Vec::with_capacity(changes.len());
        for change in changes {
            let offset = FileOffset::new(change.offset);
            let mut original = [0];
            if editor.document_mut().read_at(offset, &mut original)? != 1
                || original != [change.before]
            {
                return Err(STALE);
            }
            if change.before != change.after {
                replacements.push(LiteralReplacement {
                    offset,
                    removed: 1,
                    bytes: vec![change.after],
                });
            }
        }
        if replacements.is_empty() {
            return Ok(false);
        }
        editor.replace_many_literal(&replacements)
    }
}

fn evidence() -> Evidence {
    let evidence: Evidence = serde_json::from_str(include_str!(
        "../../../experiments/hem-loader/transaction-proposals.json"
    ))
    .unwrap();
    assert_eq!(evidence.schema_version, 1);
    evidence
}

fn original(evidence: &Evidence) -> Vec<u8> {
    assert_eq!(evidence.baseline.len(), 2048);
    let (pairs, _) = evidence.baseline.as_bytes().as_chunks::<2>();
    pairs
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn editor(bytes: &[u8], read_only: bool) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), read_only);
    if !read_only {
        editor.dispatch(Command::BeginEdit).unwrap();
    }
    editor
}

fn read_all(editor: &mut Editor<MemorySource>) -> Vec<u8> {
    let mut bytes = vec![0; editor.document().len() as usize];
    assert_eq!(
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap(),
        bytes.len()
    );
    bytes
}

fn grant(start: u64, len: u64) -> FileRange {
    FileRange {
        offset: FileOffset::new(start),
        len,
    }
}

fn write(editor: &mut Editor<MemorySource>, offset: u64, value: u8) {
    editor
        .dispatch(Command::Goto(FileOffset::new(offset)))
        .unwrap();
    editor.dispatch(Command::WriteByte(value)).unwrap();
}

#[test]
fn captured_original_module_proposals_use_one_undoable_editor_write() {
    let evidence = evidence();
    let base = original(&evidence);
    let mut pe_expected = base.clone();
    pe_expected[0xa8..0xac].copy_from_slice(&0x1010u32.to_le_bytes());
    let mut xor_expected = base.clone();
    xor_expected[0x210..0x214].copy_from_slice(&[0xeb, 0xfa, 0x8d, 0x9c]);

    for (name, grant, expected) in [
        ("pe", grant(0x80, 248), pe_expected),
        ("xor", grant(0x210, 4), xor_expected),
    ] {
        let mut editor = editor(&base, false);
        let mut bridge = ResearchBridge::default();
        write(&mut editor, 0x220, 0x42);
        let before = read_all(&mut editor);
        let generation = editor.document().generation();
        let cursor = editor.cursor();
        let ticket = bridge.begin(&editor, grant).unwrap();
        bridge
            .receive(&editor, ticket, evidence.cases[name]["accept"].clone())
            .unwrap();
        assert_eq!(read_all(&mut editor), before);
        assert!(bridge.finish(&mut editor, ticket, true).unwrap());
        assert_eq!(editor.document().generation(), generation + 1);
        assert_eq!(editor.cursor(), cursor);
        let mut expected = expected;
        expected[0x220] = 0x42;
        assert_eq!(read_all(&mut editor), expected);
        editor.dispatch(Command::Undo).unwrap();
        assert_eq!(read_all(&mut editor), before);
        editor.dispatch(Command::Redo).unwrap();
        assert_eq!(read_all(&mut editor), expected);
        assert!(bridge.finish(&mut editor, ticket, true).is_err());
    }
}

#[test]
fn decline_guest_cancel_and_read_only_preserve_the_editor() {
    let evidence = evidence();
    let base = original(&evidence);
    for (name, grant) in [("pe", grant(0x80, 248)), ("xor", grant(0x210, 4))] {
        let mut bridge = ResearchBridge::default();
        let mut editable = editor(&base, false);
        write(&mut editable, 0x220, 0x42);
        write(&mut editable, 0x221, 0x43);
        editable.dispatch(Command::Undo).unwrap();
        let before = read_all(&mut editable);
        let generation = editable.document().generation();
        for (case, approved) in [("accept", false), ("cancel", true), ("read-only", true)] {
            let ticket = bridge.begin(&editable, grant).unwrap();
            bridge
                .receive(&editable, ticket, evidence.cases[name][case].clone())
                .unwrap();
            assert!(!bridge.finish(&mut editable, ticket, approved).unwrap());
            assert_eq!(read_all(&mut editable), before);
            assert_eq!(editable.document().generation(), generation);
        }
        editable.dispatch(Command::Redo).unwrap();
        assert_eq!(read_all(&mut editable)[0x221], 0x43);

        let mut read_only = editor(&base, true);
        let ticket = bridge.begin(&read_only, grant).unwrap();
        bridge
            .receive(&read_only, ticket, evidence.cases[name]["accept"].clone())
            .unwrap();
        assert!(matches!(
            bridge.finish(&mut read_only, ticket, true),
            Err(Error::ReadOnly)
        ));
        assert_eq!(read_all(&mut read_only), base);
        assert!(!read_only.is_editing() && !read_only.document().is_dirty());
    }
}

#[test]
fn late_replies_cannot_replace_or_consume_the_active_review() {
    let evidence = evidence();
    let base = original(&evidence);
    let bytes = || evidence.cases["xor"]["accept"].clone();
    let mut first = editor(&base, false);
    let mut replacement = editor(&base, false);
    let mut bridge = ResearchBridge::default();
    let grant = grant(0x210, 4);
    let ticket = bridge.begin(&first, grant).unwrap();
    assert!(bridge.receive(&replacement, ticket, bytes()).is_err());
    bridge.receive(&first, ticket, bytes()).unwrap();
    assert!(bridge.finish(&mut replacement, ticket, true).is_err());
    assert_eq!(read_all(&mut replacement), base);

    let old = bridge.begin(&first, grant).unwrap();
    let new = bridge.begin(&first, grant).unwrap();
    assert!(bridge.receive(&first, old, bytes()).is_err());
    assert!(bridge.finish(&mut first, old, false).is_err());
    bridge.receive(&first, new, bytes()).unwrap();
    assert!(bridge.receive(&first, new, bytes()).is_err());
    write(&mut first, 0x220, 0x42);
    let changed = read_all(&mut first);
    assert!(bridge.finish(&mut first, new, true).is_err());
    assert_eq!(read_all(&mut first), changed);

    let successor = bridge.begin(&first, grant).unwrap();
    bridge.receive(&first, successor, bytes()).unwrap();
    assert!(bridge.finish(&mut first, successor, true).unwrap());
}

#[test]
fn malformed_grants_duplicate_offsets_and_wrong_original_bytes_do_not_mutate() {
    let mut editor = editor(&[0; 128], false);
    let mut bridge = ResearchBridge::default();
    assert!(bridge.begin(&editor, grant(u64::MAX, 2)).is_err());
    let ticket = bridge.begin(&editor, grant(0, 128)).unwrap();
    let byte = |offset, before, after| Change {
        offset,
        before,
        after,
    };
    for changes in [
        vec![byte(0, 0, 1), byte(0, 0, 2)],
        vec![byte(128, 0, 1)],
        (0..65).map(|offset| byte(offset, 0, 1)).collect(),
    ] {
        assert!(bridge.receive(&editor, ticket, changes).is_err());
    }
    bridge
        .receive(&editor, ticket, vec![byte(0, 0, 1), byte(1, 2, 3)])
        .unwrap();
    assert!(bridge.finish(&mut editor, ticket, true).is_err());
    assert_eq!(read_all(&mut editor), [0; 128]);
    let next = bridge.begin(&editor, grant(0, 2)).unwrap();
    bridge.receive(&editor, next, vec![byte(0, 0, 0)]).unwrap();
    assert!(!bridge.finish(&mut editor, next, true).unwrap());
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.document().is_dirty());
}
