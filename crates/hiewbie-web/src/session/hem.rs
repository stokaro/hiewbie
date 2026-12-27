//! Original HEM state owned by the browser editor worker.
//!
//! The x86 runtime lives in a child worker. It sends copied wire frames here;
//! this module applies the same gateway and proposal semantics as the native
//! editor without sharing Rust references across workers.

use hiewbie_core::extensions::ProposedEdit;
use hiewbie_core::{ByteSource, Command, FileOffset, ViewMode};
use hiewbie_hem::abi::{Invocation, Modifiers, action, function_key, status};
use hiewbie_hem::wire::{self, FromHelper, Module, Reply, Request, ToHelper};
use hiewbie_hem_editor::{Gateway, Served, path_hash, read_document, state_flags};
use serde::Serialize;

use super::Session;

pub(crate) enum HemMessage {
    /// The child worker may resume immediately with this wire frame.
    Reply(Vec<u8>),
    /// The child worker remains asleep until the page answers the request.
    Waiting,
    /// An informational frame changed the editor state.
    Notice,
}

pub(super) struct HemRun {
    ticket: u32,
    path: String,
    module: Option<Module>,
    gateway: Gateway,
    pending: Option<Request>,
    proposal: Option<ProposedEdit>,
    invalid_output: Option<String>,
    state: &'static str,
    outcome: String,
    waiting: Option<String>,
}

#[derive(Debug, Serialize)]
pub(super) struct HemFrame {
    ticket: u32,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    module: Option<String>,
    outcome: String,
    notes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    waiting: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    request: Option<HemRequestFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    proposal: Option<HemProposalFrame>,
}

#[derive(Debug, Serialize)]
struct HemProposalFrame {
    summary: String,
    before: String,
    after: String,
}

#[derive(Debug, Serialize)]
struct HemRequestFrame {
    kind: &'static str,
    title: String,
    text: String,
    lines: Vec<String>,
    initial: String,
    selected: usize,
    hex: bool,
    capacity: u32,
    keys: Vec<HemKeyFrame>,
}

#[derive(Debug, Serialize)]
struct HemKeyFrame {
    code: u32,
    label: String,
}

impl HemRequestFrame {
    fn new(request: &Request) -> Option<Self> {
        let empty = || Self {
            kind: "",
            title: String::new(),
            text: String::new(),
            lines: Vec::new(),
            initial: String::new(),
            selected: 0,
            hex: false,
            capacity: 0,
            keys: Vec::new(),
        };
        Some(match request {
            Request::Message { title, text } => Self {
                kind: "message",
                title: title.clone(),
                text: text.clone(),
                ..empty()
            },
            Request::Window {
                title, lines, keys, ..
            } => Self {
                kind: "window",
                title: title.clone(),
                lines: lines.clone(),
                keys: key_frames(keys),
                ..empty()
            },
            Request::Menu {
                title,
                lines,
                start,
                keys,
                ..
            } => Self {
                kind: "menu",
                title: title.clone(),
                lines: lines.clone(),
                selected: usize::try_from(start.saturating_sub(1))
                    .unwrap_or(0)
                    .min(lines.len().saturating_sub(1)),
                keys: key_frames(keys),
                ..empty()
            },
            Request::GetString {
                title,
                initial,
                capacity,
            } => Self {
                kind: "text",
                title: title.clone(),
                initial: initial.clone(),
                capacity: *capacity,
                ..empty()
            },
            Request::GetFilename { title, initial } => Self {
                kind: "text",
                title: title.clone(),
                initial: initial.clone(),
                capacity: 260,
                ..empty()
            },
            Request::GetStringDual {
                title,
                initial,
                capacity,
                hex,
            } => Self {
                kind: "dual",
                title: title.clone(),
                initial: if *hex {
                    initial.iter().map(|byte| format!("{byte:02X}")).collect()
                } else {
                    String::from_utf8_lossy(initial).into_owned()
                },
                hex: *hex,
                capacity: *capacity,
                ..empty()
            },
            Request::Peer { short_name } => Self {
                kind: "peer",
                text: short_name.clone(),
                ..empty()
            },
            _ => return None,
        })
    }
}

fn key_frames(keys: &hiewbie_hem::wire::Keys) -> Vec<HemKeyFrame> {
    let rows = [
        (Modifiers::None, ""),
        (Modifiers::Alt, "Alt+"),
        (Modifiers::Control, "Ctrl+"),
        (Modifiers::Shift, "Shift+"),
    ];
    rows.into_iter()
        .zip(keys.iter())
        .flat_map(|((modifiers, prefix), row)| {
            row.iter().flat_map(move |row| {
                row.keys
                    .iter()
                    .enumerate()
                    .filter(|(_, (pressable, label))| *pressable && !label.trim().is_empty())
                    .filter_map(move |(index, (_, label))| {
                        let number = u8::try_from(index + 1).ok()?;
                        Some(HemKeyFrame {
                            code: function_key(modifiers, number)?,
                            label: format!("{prefix}F{} {}", index + 1, label.trim()),
                        })
                    })
            })
        })
        .collect()
}

impl HemRun {
    fn frame(&self) -> HemFrame {
        let proposal = self.proposal.as_ref().map(|proposal| {
            let (before, after) = proposal.first_run(64);
            HemProposalFrame {
                summary: proposal.summary(),
                before: hex(before),
                after: hex(after),
            }
        });
        HemFrame {
            ticket: self.ticket,
            state: self.state,
            module: self.module.as_ref().map(|module| module.name.clone()),
            outcome: self.outcome.clone(),
            notes: self.gateway.notes.lines(),
            waiting: self.waiting.clone(),
            request: self.pending.as_ref().and_then(HemRequestFrame::new),
            proposal,
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn encoded(reply: Reply) -> Vec<u8> {
    ToHelper::Reply(reply).encode()
}

impl<S: ByteSource> Session<S> {
    pub(crate) fn reopen(&mut self, source: S) {
        let hem_ticket = self.hem_ticket;
        *self = Self::new(source);
        // A delayed answer or review action from this worker's prior file
        // must never name the next HEM run in the replacement document.
        self.hem_ticket = hem_ticket;
    }

    pub(crate) fn begin_hem(&mut self, path: String) -> (u32, Invocation) {
        // HEM registration receives the detected format, just as the native
        // editor does. Browser analysis is otherwise prepared on demand.
        self.editor.refresh_analysis();
        self.hem_ticket = self.hem_ticket.wrapping_add(1).max(1);
        self.hem = Some(HemRun {
            ticket: self.hem_ticket,
            path: path.clone(),
            module: None,
            gateway: Gateway::new(&mut self.editor, &path),
            pending: None,
            proposal: None,
            invalid_output: None,
            state: "loading",
            outcome: String::new(),
            waiting: None,
        });
        self.status = "Loading original HEM module in the portable worker".into();
        (
            self.hem_ticket,
            Invocation {
                flags: state_flags(&self.editor),
                columns: u32::try_from(self.columns).unwrap_or(u32::MAX),
                rows: u32::try_from(self.rows).unwrap_or(u32::MAX),
                file_hash: path_hash(&path),
            },
        )
    }

    /// Copies the current logical document into the guest's private file
    /// authority. This includes unsaved editor changes and grants no sibling
    /// paths or host filesystem access.
    pub(crate) fn hem_document_grant(&mut self, ticket: u32) -> Result<Vec<u8>, String> {
        let run = self
            .hem
            .as_ref()
            .filter(|run| run.ticket == ticket)
            .ok_or("the portable HEM run changed")?;
        let length = self.editor.document().len();
        if length > wire::MAX_EXTERNAL_FILE_BYTES as u64 {
            return Err(format!(
                "the open document is {length} bytes; portable direct-file snapshot limit is {} bytes",
                wire::MAX_EXTERNAL_FILE_BYTES
            ));
        }
        let expected =
            usize::try_from(length).map_err(|_| "the open document length does not fit memory")?;
        let bytes = read_document(&mut self.editor, 0, expected)
            .map_err(|error| format!("cannot snapshot the open document: {error}"))?;
        if bytes.len() != expected {
            return Err("the open document changed while it was copied".into());
        }
        Ok(ToHelper::FileGrant {
            path: run.path.clone(),
            bytes,
            writable: !self.editor.is_read_only(),
            exists: true,
        }
        .encode())
    }

    pub(super) fn hem_frame(&self) -> Option<HemFrame> {
        self.hem.as_ref().map(HemRun::frame)
    }

    pub(crate) fn hem_message(&mut self, bytes: &[u8]) -> Result<HemMessage, String> {
        let message = FromHelper::decode(bytes).map_err(|error| error.to_string())?;
        let run = self.hem.as_mut().ok_or("no portable HEM run is active")?;
        match message {
            FromHelper::Request(request) => {
                if run.pending.is_some() {
                    return Err("the module sent another request while one is pending".into());
                }
                let reply = match run.gateway.serve(&mut self.editor, request) {
                    Served::Reply(reply) => reply,
                    Served::User(Request::WaitOpen { text }) => {
                        run.waiting = Some(text);
                        Reply::Status(status::OK)
                    }
                    Served::User(Request::WaitClose) => {
                        run.waiting = None;
                        Reply::Status(status::OK)
                    }
                    Served::User(Request::KeyBreak) => Reply::Status(status::OK),
                    Served::User(Request::Peer { short_name }) => {
                        run.gateway.notes.push(format!(
                            "the browser profile cannot load the peer module {short_name:?}"
                        ));
                        Reply::Text {
                            status: status::MODULE_NOT_FOUND,
                            text: String::new(),
                        }
                    }
                    Served::User(request) if HemRequestFrame::new(&request).is_some() => {
                        run.pending = Some(request);
                        run.state = "asking";
                        self.status = "The HEM module is waiting for your answer".into();
                        return Ok(HemMessage::Waiting);
                    }
                    Served::User(other) => {
                        run.gateway
                            .notes
                            .push(format!("the browser cannot answer {other:?}"));
                        Reply::Status(status::ERROR)
                    }
                };
                Ok(HemMessage::Reply(encoded(reply)))
            }
            FromHelper::Loaded(module) => {
                run.module = Some(module);
                run.state = "running";
                self.status = "Original HEM module loaded".into();
                Ok(HemMessage::Notice)
            }
            FromHelper::PeerOnly(module) => {
                run.state = "failed";
                run.outcome = format!("{}: {}", module.short_name, wire::PEER_ONLY);
                run.module = Some(module);
                self.status = run.outcome.clone();
                Ok(HemMessage::Notice)
            }
            FromHelper::LoadFailed { detail, .. } => {
                run.state = "failed";
                run.outcome = detail.clone();
                self.status = detail;
                Ok(HemMessage::Notice)
            }
            FromHelper::Note(note) => {
                run.gateway.notes.push(note);
                Ok(HemMessage::Notice)
            }
            FromHelper::FileOutput { path, bytes } => {
                if path != run.path {
                    let error = "the module returned a file outside the open document".to_string();
                    run.invalid_output = Some(error.clone());
                    return Err(error);
                }
                if let Err(error) = run.gateway.stage_document_output(&self.editor, bytes) {
                    run.invalid_output = Some(error.clone());
                    return Err(error);
                }
                Ok(HemMessage::Notice)
            }
            FromHelper::FileTimeOutput { path, .. } => {
                if path != run.path {
                    let error =
                        "the module returned a file time outside the open document".to_string();
                    run.invalid_output = Some(error.clone());
                    return Err(error);
                }
                run.gateway
                    .notes
                    .push("browser file time changes are unavailable");
                Ok(HemMessage::Notice)
            }
            FromHelper::GateRequested { short_name, result } => {
                if result != status::OK {
                    run.gateway.notes.push(format!(
                        "it asked for the module {short_name:?}, which is not loaded here"
                    ));
                }
                Ok(HemMessage::Notice)
            }
            FromHelper::Returned {
                result,
                actions,
                offset,
                mode,
                ..
            } => {
                if let Some(error) = &run.invalid_output {
                    run.state = "failed";
                    run.outcome = format!("The module returned an invalid output: {error}");
                    self.status = run.outcome.clone();
                    return Ok(HemMessage::Notice);
                }
                run.state = if result < 0 { "failed" } else { "review" };
                run.outcome = if result < 0 {
                    format!("The module returned {result}")
                } else {
                    "Completed".into()
                };
                if result >= 0 {
                    run.proposal = run.gateway.proposal(&mut self.editor)?;
                    if actions & action::SET_MODE != 0 {
                        let mode = match mode {
                            action::MODE_TEXT => Some(ViewMode::Text),
                            action::MODE_HEX => Some(ViewMode::Hex),
                            action::MODE_CODE => Some(ViewMode::Code),
                            _ => None,
                        };
                        if let Some(mode) = mode {
                            let _ = self.editor.dispatch(Command::SetMode(mode));
                        }
                    }
                    if actions & action::SET_OFFSET != 0
                        && let Err(error) =
                            self.editor.dispatch(Command::Goto(FileOffset::new(offset)))
                    {
                        run.gateway
                            .notes
                            .push(format!("cannot go to the offset: {error}"));
                    }
                } else if run.gateway.wrote() {
                    run.gateway.notes.push("its writes were discarded");
                }
                self.status = if let Some(proposal) = &run.proposal {
                    format!(
                        "{} proposes {}; review before applying",
                        run.module
                            .as_ref()
                            .map_or("The module", |module| module.name.as_str()),
                        proposal.summary()
                    )
                } else {
                    format!("{}; the document is unchanged", run.outcome)
                };
                Ok(HemMessage::Notice)
            }
            FromHelper::Clipboard { format, .. } => {
                run.gateway.notes.push(format!(
                    "browser clipboard publication in format {format} is not available yet"
                ));
                Ok(HemMessage::Notice)
            }
            FromHelper::Unloaded { .. } => {
                run.state = "unloaded";
                Ok(HemMessage::Notice)
            }
            FromHelper::Crashed { code, place } => {
                run.state = "failed";
                run.outcome = format!("The module crashed ({code:08X} at {place})");
                self.status = run.outcome.clone();
                Ok(HemMessage::Notice)
            }
            other => Err(format!("unexpected portable HEM message: {other:?}")),
        }
    }

    pub(crate) fn answer_hem(
        &mut self,
        ticket: u32,
        status_value: i32,
        key: u32,
        text: String,
        bytes: Vec<u8>,
        hex: bool,
    ) -> Result<Vec<u8>, String> {
        let run = self
            .hem
            .as_mut()
            .filter(|run| run.ticket == ticket)
            .ok_or("the portable HEM run changed")?;
        let request = run.pending.take().ok_or("the module is not waiting")?;
        let reply = match request {
            Request::Message { .. } => Reply::Status(status_value),
            Request::Window { .. } | Request::Menu { .. } => Reply::Choice {
                status: status_value,
                key,
            },
            Request::GetString { .. } | Request::GetFilename { .. } => Reply::Text {
                status: status_value,
                text,
            },
            Request::GetStringDual { .. } => Reply::Dual {
                status: status_value,
                bytes,
                hex,
            },
            other => return Err(format!("the browser cannot answer {other:?}")),
        };
        run.state = "running";
        self.status = "The HEM module is running".into();
        Ok(encoded(reply))
    }

    pub(crate) fn apply_hem(&mut self, ticket: u32) -> Result<(), String> {
        let run = self
            .hem
            .as_mut()
            .filter(|run| run.ticket == ticket)
            .ok_or("the portable HEM review changed")?;
        let proposal = run.proposal.take().ok_or("the module proposed no edit")?;
        let staged = proposal.staged();
        self.editor
            .apply_extension_edit(&proposal)
            .map_err(|error| error.to_string())?;
        self.status = format!("{staged} · F9 saves the browser session · Undo reverts");
        run.state = "applied";
        Ok(())
    }

    pub(crate) fn discard_hem(&mut self, ticket: u32) -> Result<(), String> {
        let run = self
            .hem
            .as_mut()
            .filter(|run| run.ticket == ticket)
            .ok_or("the portable HEM review changed")?;
        run.proposal.take().ok_or("the module proposed no edit")?;
        run.state = "discarded";
        self.status = "Changes discarded; the document is unchanged".into();
        Ok(())
    }

    pub(crate) fn close_hem(&mut self, ticket: u32) -> Result<(), String> {
        if let Some(run) = self.hem.as_ref().filter(|run| run.ticket == ticket) {
            if matches!(run.state, "loading" | "running" | "asking") {
                self.status = "Portable HEM run stopped; the document is unchanged".into();
            }
            self.hem = None;
            Ok(())
        } else {
            Err("the portable HEM run changed".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use hiewbie_core::MemorySource;
    use hiewbie_hem::abi::{KeyRow, flag};

    use super::*;

    fn session() -> Session<MemorySource> {
        Session::new(MemorySource::new(b"0123456789".to_vec()))
    }

    fn message(session: &mut Session<MemorySource>, request: Request) -> Reply {
        let frame = FromHelper::Request(request).encode();
        let HemMessage::Reply(reply) = session.hem_message(&frame).unwrap() else {
            panic!("the request did not receive an immediate reply");
        };
        let ToHelper::Reply(reply) = ToHelper::decode(&reply).unwrap() else {
            panic!("the response was not a reply");
        };
        reply
    }

    fn check_review_history(mut session: Session<MemorySource>, ticket: u32, edited: &[u8]) {
        assert!(session.hem_frame().unwrap().proposal.is_some());
        assert!(!session.dirty());
        assert_eq!(
            read_document(&mut session.editor, 0, 10).unwrap(),
            b"0123456789"
        );
        session.apply_hem(ticket).unwrap();
        assert!(session.apply_hem(ticket).is_err());
        session.close_hem(ticket).unwrap();
        assert!(session.hem_frame().is_none());
        assert!(session.dirty());
        assert_eq!(read_document(&mut session.editor, 0, 10).unwrap(), edited);
        session.editor.dispatch(Command::Undo).unwrap();
        assert!(!session.dirty());
        assert_eq!(
            read_document(&mut session.editor, 0, 10).unwrap(),
            b"0123456789"
        );
        session.editor.dispatch(Command::Redo).unwrap();
        assert!(session.dirty());
        assert_eq!(read_document(&mut session.editor, 0, 10).unwrap(), edited);
    }

    #[test]
    fn immediate_calls_and_one_proposal_share_the_editor_gateway() {
        let mut session = session();
        let (ticket, _) = session.begin_hem("sample.bin".into());
        let data = message(&mut session, Request::GetData);
        assert!(matches!(
            data,
            Reply::Data {
                path,
                length: 10,
                cursor: 0,
                ..
            } if path == "sample.bin"
        ));
        assert_eq!(
            message(&mut session, Request::OpenForWrite),
            Reply::Status(status::OK)
        );
        assert_eq!(
            message(
                &mut session,
                Request::Write {
                    offset: 2,
                    bytes: b"XYZ".to_vec(),
                },
            ),
            Reply::Status(status::OK)
        );
        assert_eq!(
            message(
                &mut session,
                Request::Write {
                    offset: 3,
                    bytes: b"abZ".to_vec(),
                },
            ),
            Reply::Status(status::OK)
        );
        assert_eq!(
            message(
                &mut session,
                Request::Read {
                    offset: 2,
                    length: 4,
                },
            ),
            Reply::Read {
                status: 4,
                bytes: b"XabZ".to_vec(),
            }
        );
        let returned = FromHelper::Returned {
            result: status::OK,
            actions: 0,
            offset: 0,
            mode: 0,
            hooks: 0,
            memory: wire::MemoryStats::default(),
        }
        .encode();
        assert!(matches!(
            session.hem_message(&returned).unwrap(),
            HemMessage::Notice
        ));
        check_review_history(session, ticket, b"01XabZ6789");
    }

    #[test]
    fn read_only_denial_and_a_noop_preserve_bytes_and_history() {
        for read_only in [true, false] {
            let mut session = session();
            session.editor.set_read_only(read_only);
            let (ticket, _) = session.begin_hem("sample.bin".into());
            assert!(matches!(
                ToHelper::decode(&session.hem_document_grant(ticket).unwrap()).unwrap(),
                ToHelper::FileGrant { writable, .. } if writable != read_only
            ));
            let expected = if read_only {
                status::READ_ONLY
            } else {
                status::OK
            };
            assert_eq!(
                message(&mut session, Request::OpenForWrite),
                Reply::Status(expected)
            );
            let bytes = if read_only { b"XY" } else { b"23" };
            assert_eq!(
                message(
                    &mut session,
                    Request::Write {
                        offset: 2,
                        bytes: bytes.to_vec(),
                    },
                ),
                Reply::Status(expected)
            );
            let returned = FromHelper::Returned {
                result: status::OK,
                actions: 0,
                offset: 0,
                mode: 0,
                hooks: 0,
                memory: wire::MemoryStats::default(),
            }
            .encode();
            session.hem_message(&returned).unwrap();
            assert!(session.hem_frame().unwrap().proposal.is_none());
            assert!(session.apply_hem(ticket).is_err());
            session.close_hem(ticket).unwrap();
            assert!(!session.dirty());
            assert_eq!(
                read_document(&mut session.editor, 0, 10).unwrap(),
                b"0123456789"
            );
        }
    }

    #[test]
    fn direct_file_output_uses_only_the_granted_document_and_requires_review() {
        let mut session = session();
        let (ticket, _) = session.begin_hem("sample.bin".into());
        assert_eq!(
            ToHelper::decode(&session.hem_document_grant(ticket).unwrap()).unwrap(),
            ToHelper::FileGrant {
                path: "sample.bin".into(),
                bytes: b"0123456789".to_vec(),
                writable: true,
                exists: true,
            }
        );
        assert!(matches!(
            session
                .hem_message(
                    &FromHelper::FileOutput {
                        path: "sample.bin".into(),
                        bytes: b"0123AB6789".to_vec(),
                    }
                    .encode()
                )
                .unwrap(),
            HemMessage::Notice
        ));
        session
            .hem_message(
                &FromHelper::Returned {
                    result: status::OK,
                    actions: 0,
                    offset: 0,
                    mode: 0,
                    hooks: 0,
                    memory: wire::MemoryStats::default(),
                }
                .encode(),
            )
            .unwrap();
        check_review_history(session, ticket, b"0123AB6789");
    }

    #[test]
    fn invalid_file_output_discards_other_staged_writes() {
        let mut session = session();
        let (_ticket, _) = session.begin_hem("sample.bin".into());
        session
            .hem_message(
                &FromHelper::FileOutput {
                    path: "sample.bin".into(),
                    bytes: b"0123AB6789".to_vec(),
                }
                .encode(),
            )
            .unwrap();
        assert!(
            session
                .hem_message(
                    &FromHelper::FileOutput {
                        path: "other.bin".into(),
                        bytes: b"changed".to_vec(),
                    }
                    .encode(),
                )
                .is_err()
        );
        session
            .hem_message(
                &FromHelper::Returned {
                    result: status::OK,
                    actions: 0,
                    offset: 0,
                    mode: 0,
                    hooks: 0,
                    memory: wire::MemoryStats::default(),
                }
                .encode(),
            )
            .unwrap();
        let frame = session.hem_frame().unwrap();
        assert_eq!(frame.state, "failed");
        assert!(frame.proposal.is_none());
        assert_eq!(
            read_document(&mut session.editor, 0, 10).unwrap(),
            b"0123456789"
        );
    }

    #[test]
    fn a_user_answer_resumes_only_the_current_ticket() {
        let mut session = session();
        let (ticket, _) = session.begin_hem("sample.bin".into());
        let loaded = FromHelper::Loaded(Module {
            flags: flag::FILE | flag::HEX,
            sdk: (0, 52),
            version: (1, 0),
            short_name: "Probe".into(),
            name: "Prompt probe".into(),
            about: [String::new(), String::new(), String::new()],
            unload: false,
            hem2hem: false,
            load_address: None,
            dep: hiewbie_hem::wire::Dep::NotApplicable,
        })
        .encode();
        assert!(matches!(
            session.hem_message(&loaded).unwrap(),
            HemMessage::Notice
        ));
        let ask = FromHelper::Request(Request::Message {
            title: "Question".into(),
            text: "Continue?".into(),
        })
        .encode();
        assert!(matches!(
            session.hem_message(&ask).unwrap(),
            HemMessage::Waiting
        ));
        assert!(
            session
                .answer_hem(
                    ticket.wrapping_add(1),
                    0x0D,
                    0,
                    String::new(),
                    Vec::new(),
                    false
                )
                .is_err()
        );
        let encoded = session
            .answer_hem(ticket, 0x0D, 0, String::new(), Vec::new(), false)
            .unwrap();
        assert_eq!(
            ToHelper::decode(&encoded).unwrap(),
            ToHelper::Reply(Reply::Status(0x0D))
        );
        session.reopen(MemorySource::new(b"abcdefghij".to_vec()));
        let (replacement, _) = session.begin_hem("replacement.bin".into());
        assert_ne!(replacement, ticket);
        assert!(matches!(
            session.hem_message(&ask).unwrap(),
            HemMessage::Waiting
        ));
        assert!(
            session
                .answer_hem(ticket, 0x0D, 0, String::new(), Vec::new(), false)
                .is_err()
        );
        assert!(session.apply_hem(ticket).is_err());
        assert!(session.discard_hem(ticket).is_err());
        assert!(session.hem_frame().unwrap().request.is_some());
        assert!(!session.dirty());
        assert_eq!(
            read_document(&mut session.editor, 0, 10).unwrap(),
            b"abcdefghij"
        );
    }

    #[test]
    fn a_review_can_be_discarded_without_dirtying_the_document() {
        let mut session = session();
        let (ticket, _) = session.begin_hem("sample.bin".into());
        assert_eq!(
            message(&mut session, Request::OpenForWrite),
            Reply::Status(status::OK)
        );
        assert_eq!(
            message(
                &mut session,
                Request::Write {
                    offset: 0,
                    bytes: b"A".to_vec(),
                },
            ),
            Reply::Status(status::OK)
        );
        session
            .hem_message(
                &FromHelper::Returned {
                    result: status::OK,
                    actions: 0,
                    offset: 0,
                    mode: 0,
                    hooks: 0,
                    memory: wire::MemoryStats::default(),
                }
                .encode(),
            )
            .unwrap();
        session.discard_hem(ticket).unwrap();
        assert!(!session.dirty());
    }

    #[test]
    fn a_window_exposes_only_the_function_keys_the_module_enabled() {
        let mut row = KeyRow::default();
        row.keys[0] = (true, "Help".into());
        row.keys[1] = (false, "Hidden".into());
        let request = Request::Window {
            title: "Window".into(),
            lines: vec!["Body".into()],
            width: 20,
            keys: Box::new([Some(row), None, None, None]),
        };
        let frame = HemRequestFrame::new(&request).unwrap();
        assert_eq!(frame.kind, "window");
        assert_eq!(frame.keys.len(), 1);
        assert_eq!(frame.keys[0].label, "F1 Help");
        assert_eq!(
            frame.keys[0].code,
            function_key(Modifiers::None, 1).unwrap()
        );
    }
}
