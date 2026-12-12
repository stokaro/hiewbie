//! Run one original HEM module on a file without a terminal.
//!
//! The module runs as native Windows code with the user's rights, in the
//! 32-bit helper. Its questions take the answers given on the command line in
//! order. What it writes leaves the process only as a new file named with
//! `--extension-copy`; the input file is never written.

use std::io::{self, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use hiewbie::file::{FileSource, SaveJob};
use hiewbie_core::{Command, Document, Editor, FileOffset};
use hiewbie_hem::abi::{self, Invocation, Modifiers, status};
use hiewbie_hem::wire::{FromHelper, Keys, Reply, Request as Asked};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::hem_run::{self, Event, Gateway, Returned, Served, Session};

const SCHEMA_VERSION: u32 = 1;

/// The longest a module may run without a message before it is stopped.
const QUIET_TIME: Duration = Duration::from_secs(120);

/// What `--run-hem` and the options that belong to it ask for.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Request {
    pub(super) module: PathBuf,
    pub(super) block: Option<Range<FileOffset>>,
    pub(super) copy: Option<PathBuf>,
    /// Answers to the module's questions, in order.
    pub(super) answers: Vec<String>,
    pub(super) json: bool,
}

/// One question the module asked and what it received.
#[derive(Serialize)]
struct Exchange {
    service: &'static str,
    title: String,
    text: Vec<String>,
    answer: String,
    result: i32,
}

#[derive(Serialize)]
struct Report {
    schema_version: u32,
    module: ModuleRow,
    result: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    set_offset: Option<String>,
    set_mode: Option<&'static str>,
    exchanges: Vec<Exchange>,
    notes: Vec<String>,
    proposed_edit: Option<EditRow>,
}

#[derive(Serialize)]
struct ModuleRow {
    path: String,
    sha256: String,
    name: String,
    short_name: String,
    version: String,
    sdk: String,
    flags: String,
    about: Vec<String>,
}

#[derive(Serialize)]
struct EditRow {
    summary: String,
    ranges: usize,
    changed_bytes: String,
    copied: bool,
}

fn sha256(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("cannot read the module: {error}"))?;
    Ok(Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// The key an answer names, as a module receives it from a message.
fn message_key(answer: &str) -> i32 {
    match answer.to_ascii_lowercase().as_str() {
        "enter" => 0x0D,
        "esc" | "" => 0x1B,
        _ => answer
            .chars()
            .next()
            .filter(char::is_ascii)
            .map_or(0x1B, |key| i32::from(key.to_ascii_uppercase() as u8)),
    }
}

/// A function key such as `F2`, `Alt+F3`, `Ctrl+F12` or `Shift+F10`.
fn function_key(answer: &str) -> Option<u32> {
    let lower = answer.to_ascii_lowercase();
    let (modifiers, key) = [
        ("alt+", Modifiers::Alt),
        ("ctrl+", Modifiers::Control),
        ("shift+", Modifiers::Shift),
    ]
    .into_iter()
    .find_map(|(prefix, modifiers)| lower.strip_prefix(prefix).map(|key| (modifiers, key)))
    .unwrap_or((Modifiers::None, lower.as_str()));
    let number = key.strip_prefix('f')?.parse().ok()?;
    abi::function_key(modifiers, number)
}

/// Whether a module marked the function key as one that can be pressed.
fn pressable(keys: &Keys, code: u32) -> bool {
    let rows = [
        Modifiers::None,
        Modifiers::Alt,
        Modifiers::Control,
        Modifiers::Shift,
    ];
    rows.iter().zip(keys.iter()).any(|(&modifiers, row)| {
        row.as_ref().is_some_and(|row| {
            (1..=12).any(|number| {
                abi::function_key(modifiers, number) == Some(code)
                    && row.keys[usize::from(number - 1)].0
            })
        })
    })
}

fn parse_hex(text: &str) -> Option<Vec<u8>> {
    let digits: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if !digits.len().is_multiple_of(2) {
        return None;
    }
    (0..digits.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&digits[at..at + 2], 16).ok())
        .collect()
}

/// Answers a question with the next answer, and records the exchange.
fn answer(request: Asked, answers: &mut std::vec::IntoIter<String>) -> (Reply, Option<Exchange>) {
    let (service, title, text, given, reply) = match request {
        Asked::Message { title, text } => {
            let given = answers.next().unwrap_or_default();
            let key = message_key(&given);
            ("Message", title, vec![text], given, Reply::Status(key))
        }
        Asked::Window {
            title, lines, keys, ..
        } => {
            let given = answers.next().unwrap_or_default();
            let key = function_key(&given).filter(|&code| pressable(&keys, code));
            let reply = Reply::Choice {
                status: status::OK,
                key: key.unwrap_or(0),
            };
            ("Window", title, lines, given, reply)
        }
        Asked::Menu {
            title,
            lines,
            start,
            keys,
            ..
        } => {
            let given = answers.next().unwrap_or_default();
            let reply = match (given.parse::<i32>(), function_key(&given)) {
                (Ok(item), _) if (1..=lines.len() as i32).contains(&item) => Reply::Choice {
                    status: item,
                    key: 0,
                },
                (_, Some(code)) if pressable(&keys, code) => Reply::Choice {
                    status: start.clamp(1, (lines.len() as i32).max(1)),
                    key: code,
                },
                _ => Reply::Choice {
                    status: status::INPUT_ESC,
                    key: 0,
                },
            };
            ("Menu", title, lines, given, reply)
        }
        Asked::GetString { title, initial, .. } | Asked::GetFilename { title, initial } => {
            let given = answers.next();
            let reply = match &given {
                Some(text) if text != "Esc" => Reply::Text {
                    status: status::INPUT_ENTER,
                    text: text.strip_prefix("text:").unwrap_or(text).to_owned(),
                },
                _ => Reply::Text {
                    status: status::INPUT_ESC,
                    text: initial.clone(),
                },
            };
            (
                "GetString",
                title,
                vec![initial],
                given.unwrap_or_default(),
                reply,
            )
        }
        Asked::GetStringDual {
            title,
            initial,
            capacity,
            hex,
        } => {
            let given = answers.next().unwrap_or_default();
            let entered = if let Some(digits) = given.strip_prefix("hex:") {
                parse_hex(digits).map(|bytes| (bytes, true))
            } else {
                given
                    .strip_prefix("text:")
                    .map(|text| (text.as_bytes().to_vec(), false))
            };
            let reply = match entered {
                Some((mut bytes, hex)) if !bytes.is_empty() => {
                    bytes.truncate(capacity as usize);
                    Reply::Dual {
                        status: bytes.len() as i32,
                        bytes,
                        hex,
                    }
                }
                _ => Reply::Dual {
                    status: status::INPUT_ESC,
                    bytes: initial.clone(),
                    hex,
                },
            };
            let shown = initial.iter().map(|byte| format!("{byte:02X}")).collect();
            ("GetStringDual", title, vec![shown], given, reply)
        }
        Asked::WaitOpen { .. } | Asked::WaitClose => {
            return (Reply::Status(status::OK), None);
        }
        // A module polls this often, so only an answer of `Break` that is
        // next in line stops it; other answers stay for later questions.
        Asked::KeyBreak => {
            let stop = answers
                .as_slice()
                .first()
                .is_some_and(|next| next == "Break");
            if stop {
                answers.next();
            }
            let result = if stop { status::KEY_BREAK } else { status::OK };
            return (Reply::Status(result), None);
        }
        other => return (Reply::Status(status::ERROR), Some(unexpected(&other))),
    };
    let result = match &reply {
        Reply::Status(result) => *result,
        Reply::Choice { status, .. } | Reply::Text { status, .. } | Reply::Dual { status, .. } => {
            *status
        }
        _ => status::ERROR,
    };
    let exchange = Exchange {
        service,
        title,
        text,
        answer: given,
        result,
    };
    (reply, Some(exchange))
}

fn unexpected(request: &Asked) -> Exchange {
    Exchange {
        service: "unexpected",
        title: format!("{request:?}"),
        text: Vec::new(),
        answer: String::new(),
        result: status::ERROR,
    }
}

fn write_copy(document: &mut Document<FileSource>, path: &Path) -> Result<(), String> {
    let mut job = SaveJob::begin_copy(document, path, false)
        .map_err(|error| format!("cannot write the copy: {error}"))?;
    while !job.is_staged() {
        job.step(document)
            .map_err(|error| format!("cannot write the copy: {error}"))?;
    }
    job.commit(document)
        .map(|_| ())
        .map_err(|error| format!("cannot write the copy: {error}"))
}

pub(super) fn run(
    editor: &mut Editor<FileSource>,
    file: &Path,
    request: &Request,
    output: &mut impl Write,
) -> Result<(), String> {
    let helper = hem_run::helper_path()?;
    let digest = sha256(&request.module)?;
    // The state flags and the address services need the file format.
    editor.refresh_analysis();
    if let Some(block) = &request.block {
        let range = hiewbie_core::formats::FileRange {
            offset: block.start,
            len: block.end.get().saturating_sub(block.start.get()),
        };
        editor
            .dispatch(Command::SelectFileBlock(range))
            .map_err(|error| format!("--extension-block: {error}"))?;
    }
    let path = std::path::absolute(file)
        .unwrap_or_else(|_| file.to_owned())
        .to_string_lossy()
        .into_owned();
    let mut session = Session::start(&helper, &request.module)?;
    let module = session.module.clone();
    let flags = hem_run::state_flags(editor);
    if let Some(reason) = hem_run::inactive_reason(module.flags, flags) {
        let _ = session.unload();
        return Err(format!("{}: {reason}", module.name));
    }
    let mut gateway = Gateway::new(editor, &path);
    session
        .invoke(Invocation {
            flags,
            columns: 80,
            rows: 25,
            file_hash: hem_run::path_hash(&path),
        })
        .map_err(|error| format!("cannot reach the helper: {error}"))?;
    let mut answers = request.answers.clone().into_iter();
    let mut exchanges = Vec::new();
    let returned = loop {
        let Some(event) = session.next(QUIET_TIME) else {
            session.stop();
            return Err("the module did not answer for two minutes and was stopped".into());
        };
        match event {
            Event::Message(FromHelper::Request(request)) => {
                let reply = match gateway.serve(editor, request) {
                    Served::Reply(reply) => reply,
                    Served::User(request) => {
                        let (reply, exchange) = answer(request, &mut answers);
                        exchanges.extend(exchange);
                        reply
                    }
                };
                session
                    .reply(reply)
                    .map_err(|error| format!("cannot reach the helper: {error}"))?;
            }
            Event::Message(FromHelper::Note(note)) => gateway.notes.push(note),
            Event::Message(FromHelper::Returned {
                result,
                actions,
                offset,
                mode,
            }) => {
                break Returned {
                    result,
                    actions,
                    offset,
                    mode,
                };
            }
            Event::Message(other) => {
                return Err(format!("the helper sent {other:?} during the run"));
            }
            Event::Ended(reason) => return Err(reason),
        }
    };
    let unloaded = session.unload();
    if let Err(reason) = unloaded {
        gateway.notes.push(format!("unload: {reason}"));
    }
    if answers.len() > 0 {
        gateway
            .notes
            .push(format!("{} answers were not used", answers.len()));
    }
    let proposal = if returned.result >= 0 {
        gateway.proposal(editor)?
    } else {
        if gateway.wrote() {
            gateway
                .notes
                .push("the module failed, so its writes were discarded");
        }
        None
    };
    let unchanged = proposal.is_none() && request.copy.is_some();
    let edit = match (&proposal, &request.copy) {
        (None, _) => None,
        (Some(proposal), copy) => {
            if let Some(path) = copy {
                editor
                    .apply_extension_edit(proposal)
                    .map_err(|error| error.to_string())?;
                write_copy(editor.document_mut(), path)?;
            }
            Some(EditRow {
                summary: proposal.summary(),
                ranges: proposal.ranges(),
                changed_bytes: proposal.changed_bytes().to_string(),
                copied: copy.is_some(),
            })
        }
    };
    let report = Report {
        schema_version: SCHEMA_VERSION,
        module: ModuleRow {
            path: request.module.to_string_lossy().into_owned(),
            sha256: digest,
            name: module.name,
            short_name: module.short_name,
            version: format!("{}.{:02}", module.version.0, module.version.1),
            sdk: format!("{}.{:02}", module.sdk.0, module.sdk.1),
            flags: format!("{:08X}", module.flags),
            about: module
                .about
                .into_iter()
                .filter(|line| !line.is_empty())
                .collect(),
        },
        result: returned.result,
        error: (returned.result < 0)
            .then(|| hem_run::failure(returned.result, gateway.error.as_deref()))
            .or(gateway.error.clone()),
        set_offset: returned
            .offset()
            .map(|offset| format!("{:X}", offset.get())),
        set_mode: returned.mode().map(|mode| match mode {
            hiewbie_core::ViewMode::Text => "text",
            hiewbie_core::ViewMode::Hex => "hex",
            hiewbie_core::ViewMode::Code => "code",
        }),
        exchanges,
        notes: gateway.notes.lines(),
        proposed_edit: edit,
    };
    let written = if request.json {
        serde_json::to_writer_pretty(&mut *output, &report)
            .map_err(io::Error::from)
            .and_then(|()| writeln!(output))
    } else {
        write_text(&report, output)
    };
    match written {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
            Err(format!("cannot print the module report: {error}"))
        }
        _ if unchanged => Err("the module proposed no change; no copy written".into()),
        _ => Ok(()),
    }
}

fn write_text(report: &Report, output: &mut impl Write) -> io::Result<()> {
    let module = &report.module;
    writeln!(
        output,
        "Module: {} {} (SDK {}, flags {})",
        module.name, module.version, module.sdk, module.flags
    )?;
    writeln!(output, "SHA-256: {}", module.sha256)?;
    for exchange in &report.exchanges {
        writeln!(
            output,
            "{} {:?}: {:?} -> {:?} ({})",
            exchange.service, exchange.title, exchange.text, exchange.answer, exchange.result
        )?;
    }
    writeln!(output, "Result: {}", report.result)?;
    if let Some(error) = &report.error {
        writeln!(output, "Error: {error}")?;
    }
    if let Some(offset) = &report.set_offset {
        writeln!(output, "Goes to: {offset}")?;
    }
    if let Some(mode) = report.set_mode {
        writeln!(output, "Mode: {mode}")?;
    }
    for note in &report.notes {
        writeln!(output, "Note: {note}")?;
    }
    match &report.proposed_edit {
        Some(edit) if edit.copied => writeln!(output, "Edit: {} (copy written)", edit.summary),
        Some(edit) => writeln!(output, "Edit: {}", edit.summary),
        None => writeln!(output, "Edit: none"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_hem::abi::KeyRow;

    #[test]
    fn answers_name_keys_menu_items_and_bytes() {
        assert_eq!(message_key("y"), i32::from(b'Y'));
        assert_eq!(message_key("Enter"), 0x0D);
        assert_eq!(message_key(""), 0x1B);
        assert_eq!(function_key("F2"), Some(0xFF3C));
        assert_eq!(function_key("shift+f10"), Some(0xFF5D));
        assert_eq!(function_key("Alt+F13"), None);
        assert_eq!(parse_hex("aa 55"), Some(vec![0xAA, 0x55]));
        assert_eq!(parse_hex("a"), None);
        let mut row = KeyRow::default();
        row.keys[1].0 = true;
        let keys: Keys = [Some(row), None, None, None];
        let menu = |answer: &str| {
            let mut answers = vec![answer.to_owned()].into_iter();
            answer_menu(
                Asked::Menu {
                    title: " Menu ".into(),
                    lines: vec!["one".into(), "two".into()],
                    width: 20,
                    start: 2,
                    keys: Box::new(keys.clone()),
                },
                &mut answers,
            )
        };
        assert_eq!(menu("1"), Reply::Choice { status: 1, key: 0 });
        assert_eq!(menu("3"), Reply::Choice { status: 0, key: 0 });
        assert_eq!(
            menu("F2"),
            Reply::Choice {
                status: 2,
                key: 0xFF3C
            }
        );
        // F3 is not pressable here.
        assert_eq!(menu("F3"), Reply::Choice { status: 0, key: 0 });
        let mut answers = vec!["hex:FF".to_owned()].into_iter();
        let (reply, exchange) = answer(
            Asked::GetStringDual {
                title: "Enter Xor mask".into(),
                initial: Vec::new(),
                capacity: 20,
                hex: false,
            },
            &mut answers,
        );
        assert_eq!(
            reply,
            Reply::Dual {
                status: 1,
                bytes: vec![0xFF],
                hex: true,
            }
        );
        assert_eq!(exchange.map(|exchange| exchange.result), Some(1));
    }

    fn answer_menu(request: Asked, answers: &mut std::vec::IntoIter<String>) -> Reply {
        answer(request, answers).0
    }
}
