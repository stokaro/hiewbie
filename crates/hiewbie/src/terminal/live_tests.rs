//! The tools of `hiewbie --mcp` in a real session, through its socket.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::structures::corpus::elf;
use super::*;
use crate::live::{self, Answer, Connection, Refusal, Request};

struct Client {
    connection: Connection,
    answers: std::sync::mpsc::Receiver<Answer>,
    next: u64,
    _folder: tempfile::TempDir,
}

fn share(app: &mut Ui<MemorySource>) -> Client {
    let folder = tempfile::tempdir().unwrap();
    app.live_directory = Some(folder.path().join("sessions"));
    app.dispatch(Command::ViewControl(ViewControl::ShareSession));
    assert!(screen(app, 80, 25).contains("State    off"));
    key(app, KeyCode::F(2));
    assert!(screen(app, 80, 25).contains("State    waiting for a program"));
    key(app, KeyCode::Esc);
    let [session] = &live::sessions(&folder.path().join("sessions"))[..] else {
        panic!("the session is shared");
    };
    let (connection, mut next) = Connection::open(session, "Test client").unwrap();
    let (sender, answers) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        while let Some(answer) = next() {
            if sender.send(answer).is_err() {
                return;
            }
        }
    });
    let mut client = Client {
        connection,
        answers,
        next: 1,
        _folder: folder,
    };
    // The answer shows that the editor has seen the client.
    client.call(app, "session_state", json!({})).unwrap();
    client
}

impl Client {
    fn send(&mut self, tool: &str, arguments: Value) -> u64 {
        let id = self.next;
        self.next += 1;
        let Value::Object(arguments) = arguments else {
            panic!("arguments are an object");
        };
        self.connection
            .request(&Request {
                id,
                tool: tool.into(),
                arguments,
            })
            .unwrap();
        id
    }

    /// Let the editor work until this answer came.
    fn wait(&self, app: &mut Ui<MemorySource>, id: u64) -> Result<Value, Refusal> {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            app.step_live();
            if let Ok(answer) = self.answers.recv_timeout(Duration::from_millis(2)) {
                assert_eq!(answer.id, id);
                return match answer.error {
                    Some(refusal) => Err(refusal),
                    None => Ok(answer.result.unwrap()),
                };
            }
        }
        panic!("no answer came");
    }

    fn call(
        &mut self,
        app: &mut Ui<MemorySource>,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, Refusal> {
        let id = self.send(tool, arguments);
        self.wait(app, id)
    }

    fn refused(&mut self, app: &mut Ui<MemorySource>, tool: &str, arguments: Value) -> String {
        self.call(app, tool, arguments).unwrap_err().code
    }

    /// Propose a change, and wait for the question.
    fn propose(&mut self, app: &mut Ui<MemorySource>, arguments: Value) -> u64 {
        let id = self.send("propose_edit", arguments);
        let end = Instant::now() + Duration::from_secs(20);
        while !matches!(app.dialog, Some(Dialog::LiveQuestion)) {
            assert!(Instant::now() < end, "the editor did not ask");
            app.step_live();
            std::thread::sleep(Duration::from_millis(1));
        }
        id
    }
}

#[test]
fn a_program_reads_pending_bytes_searches_and_moves_the_cursor() {
    let mut bytes = vec![0; 70_000];
    bytes[0x100..0x106].copy_from_slice(b"Needle");
    bytes[0x10F00..0x10F06].copy_from_slice(b"needle");
    let mut app = ui(&bytes);
    let mut client = share(&mut app);
    let title = screen(&mut app, 80, 25);
    assert!(title.contains("│MCP connected"), "{title}");

    // A change that is not saved is in the answers.
    app.dispatch(Command::Goto(FileOffset::new(0x20)));
    key(&mut app, KeyCode::F(3));
    type_text(&mut app, "AB");
    let read = json!({"offset": "0x1F", "length": 3});
    let answer = client.call(&mut app, "read_bytes", read).unwrap();
    assert_eq!(answer["hex"], "00AB00");
    assert_eq!(answer["offset"], "0x1F");
    let state = client.call(&mut app, "session_state", json!({})).unwrap();
    assert_eq!(state["unsaved_changes"], true);
    assert_eq!(state["length"], 70_000);
    assert_eq!(state["revision"], answer["revision"]);

    // The search leaves the cursor alone and goes on behind its limit.
    let cursor = app.editor.cursor();
    let find = json!({"text": "needle", "ignore_case": true, "limit": 1});
    let found = client.call(&mut app, "find", find).unwrap();
    assert_eq!(found["hits"], json!([{"offset": "0x100", "length": 6}]));
    assert_eq!(found["next"], "0x10F00");
    let find = json!({"hex": "6E 65 ?? 64", "from": found["next"]});
    let found = client.call(&mut app, "find", find).unwrap();
    assert_eq!(found["hits"][0]["offset"], "0x10F00");
    assert_eq!(found["next"], Value::Null);
    assert_eq!(app.editor.cursor(), cursor);

    // The user sees a move, and Backspace returns.
    let moved = json!({"offset": 0x10F00, "view": "hex"});
    let state = client.call(&mut app, "go_to", moved).unwrap();
    assert_eq!(state["cursor"]["offset"], "0x10F00");
    let shown = screen(&mut app, 80, 25);
    assert!(shown.contains("00010F00"), "{shown}");
    assert!(shown.contains("The program went to 00010F00"), "{shown}");
    // HIEW marks no block in an edit.
    let marked = json!({"offset": "0x100", "length": 6});
    assert_eq!(client.refused(&mut app, "select", marked.clone()), "failed");
    key(&mut app, KeyCode::Esc);
    let state = client.call(&mut app, "select", marked).unwrap();
    assert_eq!(state["block"], json!({"offset": "0x100", "length": 6}));

    // Wrong arguments change nothing.
    for (tool, arguments, code) in [
        (
            "read_bytes",
            json!({"offset": 70_000, "length": 1}),
            "out_of_bounds",
        ),
        (
            "read_bytes",
            json!({"offset": "0x10000000000000000", "length": 1}),
            "invalid",
        ),
        ("read_bytes", json!({"offset": -1, "length": 1}), "invalid"),
        (
            "read_bytes",
            json!({"offset": "1F", "length": 1}),
            "invalid",
        ),
        (
            "read_bytes",
            json!({"offset": 0, "length": 65_537}),
            "invalid",
        ),
        (
            "read_bytes",
            json!({"offset": 0, "length": 1, "revision": "1.0"}),
            "stale",
        ),
        ("find", json!({"hex": "0"}), "invalid"),
        ("find", json!({}), "invalid"),
        ("sections", json!({}), "no_format"),
        (
            "go_to",
            json!({"offset": "18446744073709551615"}),
            "out_of_bounds",
        ),
        ("save", json!({}), "unknown"),
    ] {
        let name = format!("{tool} {arguments}");
        assert_eq!(client.refused(&mut app, tool, arguments), code, "{name}");
    }
    // The user's window has priority over a move, and not over reading.
    key(&mut app, KeyCode::F(5));
    let moved = json!({"offset": 0});
    assert_eq!(client.refused(&mut app, "go_to", moved), "busy");
    assert!(client.call(&mut app, "session_state", json!({})).unwrap()["window_open"] == true);
}

#[test]
fn a_program_reads_the_structure_and_the_code_of_an_executable() {
    let image = elf::elf(64, false, 2);
    let mut app = ui(&image);
    let mut client = share(&mut app);
    let sections = client.call(&mut app, "sections", json!({})).unwrap();
    assert_eq!(sections["bits"], 64);
    let entry = sections["entry"]["offset"].clone();
    assert!(entry.is_string(), "{sections:#}");
    assert!(!sections["sections"].as_array().unwrap().is_empty());
    let rows = json!({"offset": entry, "count": 3});
    let code = client.call(&mut app, "disassemble", rows).unwrap();
    let rows = code["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["offset"], entry);
    assert_eq!(rows[0]["address"], sections["entry"]["address"]);
    assert!(
        rows.iter()
            .all(|row| !row["text"].as_str().unwrap().is_empty())
    );
    assert!(
        client
            .call(&mut app, "symbols", json!({"limit": 1}))
            .is_ok()
    );
}

#[test]
fn a_change_asks_the_user_and_is_one_step_of_undo() {
    let source: Vec<u8> = (0..64).collect();
    let mut app = ui(&source);
    let mut client = share(&mut app);
    let state = client.call(&mut app, "session_state", json!({})).unwrap();
    let change = |revision: &Value| {
        json!({
            "offset": "0x10", "old": "10 11", "new": "90 90",
            "reason": "Skip the check", "revision": revision,
        })
    };

    // The user refuses.
    let id = client.propose(&mut app, change(&state["revision"]));
    let question = screen(&mut app, 80, 25);
    for text in [
        "Test client changes 2 bytes at 00000010",
        "10 11 → 90 90",
        "Skip the check",
        "(Y)es",
    ] {
        assert!(question.contains(text), "{text}: {question}");
    }
    assert_eq!(
        client.refused(&mut app, "read_bytes", json!({"offset": 0, "length": 1})),
        "busy"
    );
    key(&mut app, KeyCode::Char('n'));
    assert_eq!(client.wait(&mut app, id).unwrap_err().code, "denied");
    assert_eq!(bytes(&mut app), source);

    // The user accepts.
    let id = client.propose(&mut app, change(&state["revision"]));
    key(&mut app, KeyCode::Char('y'));
    let answer = client.wait(&mut app, id).unwrap();
    assert_eq!(answer["applied"], true);
    assert_ne!(answer["revision"], state["revision"]);
    let mut changed = source.clone();
    changed[0x10..0x12].fill(0x90);
    assert_eq!(bytes(&mut app), changed);

    // The same call again meets another revision, and other bytes.
    assert_eq!(
        client.refused(&mut app, "propose_edit", change(&state["revision"])),
        "stale"
    );
    assert_eq!(
        client.refused(&mut app, "propose_edit", change(&answer["revision"])),
        "stale"
    );
    control(&mut app, KeyCode::Char('z'));
    assert_eq!(bytes(&mut app), source);

    // A program that takes its question back, or leaves, closes it.
    let state = client.call(&mut app, "session_state", json!({})).unwrap();
    let id = client.propose(&mut app, change(&state["revision"]));
    client.connection.cancel(id).unwrap();
    while app.dialog.is_some() {
        app.step_live();
    }
    assert_eq!(bytes(&mut app), source);

    // F3 in the window refuses all changes without a question.
    app.dispatch(Command::ViewControl(ViewControl::ShareSession));
    key(&mut app, KeyCode::F(3));
    assert!(screen(&mut app, 80, 25).contains("Edits    refuse all"));
    key(&mut app, KeyCode::Esc);
    assert_eq!(
        client.refused(&mut app, "propose_edit", change(&state["revision"])),
        "denied"
    );

    // F2 ends the session, and its file is gone.
    app.dispatch(Command::ViewControl(ViewControl::ShareSession));
    key(&mut app, KeyCode::F(2));
    assert!(screen(&mut app, 80, 25).contains("State    off"));
    assert!(live::sessions(app.live_directory.as_ref().unwrap()).is_empty());
}
