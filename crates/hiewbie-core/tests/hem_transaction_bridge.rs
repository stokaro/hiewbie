//! Research-only replay of a HEM guest's reviewed bytes through the real editor.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command as Process, Stdio};

use hiewbie_core::formats::FileRange;
use hiewbie_core::{
    ByteSource, Command, Document, DocumentRevision, Editor, Error, FileOffset, LiteralReplacement,
    MemorySource,
};
use serde::Deserialize;

const MAX_CHANGED_BYTES: usize = 64;
const STALE: Error = Error::Unavailable("HEM reply or review no longer matches the document");
const BAD_PROPOSAL: Error = Error::InvalidPattern("HEM proposal exceeds its granted write set");

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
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
    fn begin(&mut self, editor: &Editor<impl ByteSource>, grant: FileRange) -> Result<u64, Error> {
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
        editor: &Editor<impl ByteSource>,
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
        editor: &mut Editor<impl ByteSource>,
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
    snapshot_bytes(&evidence.baseline)
}

fn snapshot_bytes(hex: &str) -> Vec<u8> {
    assert_eq!(hex.len(), 2048);
    let (pairs, _) = hex.as_bytes().as_chunks::<2>();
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

#[test]
fn sparse_document_review_keeps_offsets_above_four_gibibytes_and_bounded_reads() {
    struct Sparse {
        bytes_read: usize,
    }

    impl ByteSource for Sparse {
        fn len(&self) -> u64 {
            1 << 40
        }

        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            let count = self
                .len()
                .saturating_sub(offset.get())
                .min(out.len() as u64) as usize;
            out[..count].fill(0);
            self.bytes_read += count;
            Ok(count)
        }
    }

    let high = (1 << 40) - 0x210;
    let mut editor = Editor::new(Document::new(Sparse { bytes_read: 0 }), false);
    editor.dispatch(Command::BeginEdit).unwrap();
    let mut bridge = ResearchBridge::default();
    let ticket = bridge.begin(&editor, grant(high, 4)).unwrap();
    let attempted_low_alias = Change {
        offset: high & u64::from(u32::MAX),
        before: 0,
        after: 0x41,
    };
    assert!(
        bridge
            .receive(&editor, ticket, vec![attempted_low_alias])
            .is_err()
    );
    let before_reads = editor.document().source().bytes_read;
    bridge
        .receive(
            &editor,
            ticket,
            vec![Change {
                offset: high + 1,
                before: 0,
                after: 0x41,
            }],
        )
        .unwrap();
    assert!(bridge.finish(&mut editor, ticket, true).unwrap());
    assert!(editor.document().source().bytes_read - before_reads <= 64);
    assert_eq!(editor.document().len(), 1 << 40);
    let snapshot = |editor: &mut Editor<Sparse>| {
        let mut visible = [0; 6];
        assert_eq!(
            editor
                .document_mut()
                .read_at(FileOffset::new(high - 1), &mut visible)
                .unwrap(),
            6
        );
        visible
    };
    assert_eq!(snapshot(&mut editor), [0, 0, 0x41, 0, 0, 0]);
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(snapshot(&mut editor), [0; 6]);
}

#[derive(Deserialize)]
struct LiveResult {
    passed: bool,
    edit: Option<LiveEdit>,
}

#[derive(Deserialize)]
struct LiveEdit {
    baseline: String,
    changes: Vec<Change>,
}

#[derive(Deserialize)]
struct LiveReplay {
    cases: BTreeMap<String, BTreeMap<String, LiveResult>>,
    failures: BTreeMap<String, BTreeMap<String, LiveFault>>,
}

#[derive(Deserialize)]
struct LiveFault {
    #[serde(rename = "reportedProposal")]
    reported_proposal: bool,
    successor: LiveResult,
}

fn live_guest(snapshot: &[u8]) -> LiveReplay {
    let input = |name| std::env::var_os(name).unwrap_or_else(|| panic!("Set {name}"));
    let experiment = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../experiments/hem-loader");
    let faults = std::env::var_os("HIEWBIE_HEM_FAULT_GUESTS");
    let mut command = if let Some(chrome) = std::env::var_os("HIEWBIE_HEM_CHROME") {
        let mut command = Process::new("node");
        command
            .arg(experiment.join("probe_retrowin32_chrome.mjs"))
            .arg(input("HIEWBIE_HEM_BROWSER_GLUE"))
            .arg(input("HIEWBIE_HEM_GUESTS"))
            .arg(input("HIEWBIE_HEM_PE_MODULE"))
            .arg(input("HIEWBIE_HEM_XOR_MODULE"))
            .arg(chrome);
        command
    } else {
        assert!(
            faults.is_none(),
            "The live fault suites use HIEWBIE_HEM_CHROME"
        );
        let mut command = Process::new("python3");
        command
            .arg(experiment.join("probe_original_hem.py"))
            .arg(input("HIEWBIE_HEM_INTERPRETER"))
            .arg(input("HIEWBIE_HEM_GUESTS"))
            .arg(input("HIEWBIE_HEM_PE_MODULE"))
            .arg(input("HIEWBIE_HEM_XOR_MODULE"))
            .arg("--transaction-report");
        command
    };
    command.arg("--editor-document");
    if let Some(path) = &faults {
        command.arg("--fault-recovery").arg(path);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(snapshot).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "live guest replay failed: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    if faults.is_some() {
        let replay: LiveReplay = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(replay.failures.len(), 2);
        replay
    } else {
        LiveReplay {
            cases: serde_json::from_slice(&output.stdout).unwrap(),
            failures: BTreeMap::new(),
        }
    }
}

#[test]
#[ignore = "requires original HEM modules, live-document PE32 fixtures, and a pinned interpreter"]
fn live_original_modules_round_trip_through_the_shared_editor() {
    let base = original(&evidence());
    let scenarios = [("pe", grant(0x80, 248)), ("xor", grant(0x210, 4))];
    let mut pending = scenarios.map(|(_, grant)| {
        let mut app = editor(&base, false);
        write(&mut app, 0x210, 0x31);
        write(&mut app, 0x220, 0x42);
        let mut bridge = ResearchBridge::default();
        let ticket = bridge.begin(&app, grant).unwrap();
        (app, bridge, ticket)
    });
    let snapshot = read_all(&mut pending[0].0);
    assert_eq!(read_all(&mut pending[1].0), snapshot);
    let LiveReplay {
        mut cases,
        mut failures,
    } = live_guest(&snapshot);
    for ((name, grant), (mut app, mut bridge, ticket)) in scenarios.into_iter().zip(pending) {
        let mut module_cases = cases.remove(name).unwrap();
        let read = |result: LiveResult, policy| {
            assert!(result.passed, "{name}/{policy}");
            let edit = result.edit.unwrap();
            assert_eq!(snapshot_bytes(&edit.baseline), snapshot, "{name}/{policy}");
            edit.changes
        };
        let changes = read(module_cases.remove("accept").unwrap(), "accept");
        for policy in ["cancel", "read-only"] {
            assert!(read(module_cases.remove(policy).unwrap(), policy).is_empty());
        }
        assert!(module_cases.is_empty());

        if let Some(mut module_faults) = failures.remove(name) {
            let generation = app.document().generation();
            let mut failed = ResearchBridge::default();
            for fault in [
                "abort",
                "spin",
                "services",
                "output",
                "illegal",
                "repeat",
                "entry",
                "read",
                "open",
                "malformed",
            ] {
                let result = module_faults.remove(fault).unwrap();
                assert!(!result.reported_proposal, "{name}/{fault}");
                let fault_ticket = failed.begin(&app, grant).unwrap();
                assert!(failed.finish(&mut app, fault_ticket, true).is_err());
                let successor = read(result.successor, fault);
                assert_eq!(successor, changes, "{name}/{fault} successor");
                assert!(failed.receive(&app, fault_ticket, successor).is_err());
                assert_eq!(read_all(&mut app), snapshot, "{name}/{fault}");
                assert_eq!(app.document().generation(), generation);
            }
            assert!(module_faults.is_empty());
            println!(
                "{name}: all ten failed workers preserved the live transaction and their successors matched"
            );
        }

        let mut read_only = editor(&snapshot, true);
        let mut denied = ResearchBridge::default();
        let denied_ticket = denied.begin(&read_only, grant).unwrap();
        denied
            .receive(&read_only, denied_ticket, changes.clone())
            .unwrap();
        assert!(matches!(
            denied.finish(&mut read_only, denied_ticket, true),
            Err(Error::ReadOnly)
        ));
        assert_eq!(read_all(&mut read_only), snapshot);

        let mut edited = editor(&snapshot, false);
        let mut stale = ResearchBridge::default();
        let stale_ticket = stale.begin(&edited, grant).unwrap();
        stale
            .receive(&edited, stale_ticket, changes.clone())
            .unwrap();
        write(&mut edited, 0x221, 0x43);
        let newer = read_all(&mut edited);
        assert!(stale.finish(&mut edited, stale_ticket, true).is_err());
        assert_eq!(read_all(&mut edited), newer);

        let mut declined = ResearchBridge::default();
        let declined_ticket = declined.begin(&app, grant).unwrap();
        let generation = app.document().generation();
        let cursor = app.cursor();
        declined
            .receive(&app, declined_ticket, changes.clone())
            .unwrap();
        assert!(!declined.finish(&mut app, declined_ticket, false).unwrap());
        assert_eq!(read_all(&mut app), snapshot);
        assert_eq!(app.document().generation(), generation);

        bridge.receive(&app, ticket, changes).unwrap();
        assert_eq!(read_all(&mut app), snapshot);
        assert!(bridge.finish(&mut app, ticket, true).unwrap());
        assert_eq!(app.document().generation(), generation + 1);
        assert_eq!(app.cursor(), cursor);
        let mut expected = snapshot.clone();
        if name == "pe" {
            expected[0xa8..0xac].copy_from_slice(&0x1010u32.to_le_bytes());
        } else {
            expected[0x210..0x214].copy_from_slice(&[0x70, 0xfa, 0x8d, 0x9c]);
        }
        assert_eq!(read_all(&mut app), expected);
        app.dispatch(Command::Undo).unwrap();
        assert_eq!(read_all(&mut app), snapshot);
        app.dispatch(Command::Redo).unwrap();
        assert_eq!(read_all(&mut app), expected);
        assert!(bridge.finish(&mut app, ticket, true).is_err());
        println!(
            "{name}: exact live snapshot, stale and read-only rejection, approval, decline, Undo and Redo"
        );
    }
    assert!(cases.is_empty() && failures.is_empty());
}
