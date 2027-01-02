//! The editor side of `hiewbie --mcp`: the window that shares a session, and the
//! tools that a program uses in it. Every change of the bytes asks the user.

use std::time::{Duration, Instant};

use hiewbie_core::extensions::{Edited, ProposedEdit};
use hiewbie_core::formats::{Endian, FileRange};
use hiewbie_core::hex_text::parse_hex_text;
use hiewbie_core::symbols::SymbolTarget;
use hiewbie_core::{
    ByteSource, Command, DocumentRevision, FileOffset, HexSearchPattern, MAX_READ_BYTES,
    SearchCase, SearchProgress, SearchRequest, SearchStream, Utf16Alignment, ViewMode,
};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::text::Line;
use serde_json::{Map, Value, json};

use super::help::{Help, HelpTopic};
use super::modal_keys::{self, Bar, Binding};
use super::render::{list_surface_layout, popup, render_plain_question};
use super::symbols::{arrowed, render_rows};
use super::{Dialog, Ui, UiAction, escaped_text, is_control_char};
use crate::live::{self, Answer, Endpoint, Event, Refusal, Request};

/// The work of one slice, so that keys still arrive.
const SLICE: Duration = Duration::from_millis(15);
const MAX_HITS: u64 = 1000;
const MAX_ROWS: u64 = 512;
/// Rows that the decoder gives at once.
const ROWS: usize = 64;
const MAX_SYMBOLS: u64 = 500;
/// Bytes of one proposed change, which the user has to be able to read.
const MAX_EDIT: usize = 4096;
const MAX_REASON: usize = 160;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Action {
    Help,
    Share,
    Edits,
    Disconnect,
}

/// The window of the command `session.share`.
#[derive(Default)]
pub(super) struct Window {
    pub(super) help: Option<Help>,
}

struct Find {
    id: u64,
    stream: SearchStream,
    limit: u64,
    hits: Vec<Value>,
}

/// A change that waits for the user.
struct Proposal {
    id: u64,
    edit: ProposedEdit,
    lines: [String; 3],
}

pub(super) struct Live {
    endpoint: Endpoint,
    client: Option<String>,
    /// Calls of the client, done and asked.
    calls: u64,
    find: Option<Find>,
    proposal: Option<Proposal>,
    /// Two states with the same number are not the same when another file is open.
    epoch: u64,
}

fn refuse(code: &str, message: impl Into<String>) -> Refusal {
    Refusal::new(code, message)
}

fn failed(error: &impl std::fmt::Display) -> Refusal {
    refuse("failed", escaped_text(&error.to_string()))
}

/// The arguments of a call, which are checked one by one.
struct Arguments<'a>(&'a Map<String, Value>);

impl Arguments<'_> {
    fn text(&self, name: &str) -> Option<&str> {
        self.0.get(name).and_then(Value::as_str)
    }

    fn number(
        &self,
        name: &str,
        range: std::ops::RangeInclusive<u64>,
    ) -> Result<Option<u64>, Refusal> {
        match self.0.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_u64()
                .filter(|number| range.contains(number))
                .map(Some)
                .ok_or_else(|| {
                    refuse(
                        "invalid",
                        format!("{name} has to be from {} to {}", range.start(), range.end()),
                    )
                }),
        }
    }

    /// A file offset as a number or as text, which keeps its precision.
    fn offset(&self, name: &str) -> Result<Option<u64>, Refusal> {
        let invalid = || refuse("invalid", format!("{name} is no file offset"));
        match self.0.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Number(number)) => number.as_u64().map(Some).ok_or_else(invalid),
            Some(Value::String(text)) => {
                let digits = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"));
                let number = match digits {
                    Some(digits) if digits.bytes().all(|byte| byte.is_ascii_hexdigit()) => {
                        u64::from_str_radix(digits, 16).ok()
                    }
                    Some(_) => None,
                    None if text.bytes().all(|byte| byte.is_ascii_digit()) => text.parse().ok(),
                    None => None,
                };
                number.map(Some).ok_or_else(invalid)
            }
            Some(_) => Err(invalid()),
        }
    }

    fn required(&self, name: &str) -> Result<u64, Refusal> {
        self.offset(name)?
            .ok_or_else(|| refuse("invalid", format!("{name} is missing")))
    }
}

fn hex(value: u64) -> Value {
    format!("0x{value:X}").into()
}

fn digits(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_live(&mut self) {
        self.dialog = Some(Dialog::Live(Box::default()));
    }

    /// Whether a program is connected, so that the loop should not sleep long.
    pub(super) fn live_connected(&self) -> bool {
        self.live.as_ref().is_some_and(|live| live.client.is_some())
    }

    /// The text in the place of the version in the title.
    pub(super) fn live_caption(&self) -> Option<&'static str> {
        let live = self.live.as_ref()?;
        Some(if live.client.is_some() {
            "MCP connected"
        } else {
            "MCP waiting"
        })
    }

    fn live_functions(&self, window: &Window) -> Vec<Binding<Action>> {
        if window.help.is_some() {
            return Vec::new();
        }
        let shared = self.live.is_some();
        vec![
            Binding::help_key(Action::Help),
            Binding::new(2, if shared { "Stop" } else { "Share" }, Action::Share)
                .documented("Let one program of yours work in this session, or end it"),
            Binding::new(3, "Edits", Action::Edits)
                .documented("Ask about each change that the program proposes, or refuse all"),
            Binding::new(4, "Discon", Action::Disconnect)
                .documented("End the connection; the program can connect again")
                .disabled_if(!self.live_connected(), "No program is connected"),
        ]
    }

    pub(super) fn live_key(&mut self, mut window: Box<Window>, key: KeyEvent) -> UiAction {
        let Some(key) = Help::route_key(&mut window.help, key) else {
            self.dialog = Some(Dialog::Live(window));
            return UiAction::Continue;
        };
        if is_control_char(key, 'c')
            || matches!(
                (key.code, key.modifiers),
                (KeyCode::Esc | KeyCode::Enter, KeyModifiers::NONE)
            )
        {
            return UiAction::Continue;
        }
        let functions = self.live_functions(&window);
        if let Some(Ok(action)) = modal_keys::action(&functions, key) {
            match action {
                Action::Help => {
                    window.help = Some(Help::new(HelpTopic::Live).with_bindings(&functions));
                }
                Action::Share if self.live.take().is_some() => {}
                Action::Share => {
                    if let Err(error) = self.share_session() {
                        self.notice(format!("The session is not shared: {error}"));
                        return UiAction::Continue;
                    }
                }
                Action::Edits => self.live_edits = !self.live_edits,
                Action::Disconnect => {
                    if let Some(live) = &self.live {
                        live.endpoint.disconnect();
                    }
                }
            }
        }
        self.dialog = Some(Dialog::Live(window));
        UiAction::Continue
    }

    fn share_session(&mut self) -> std::io::Result<()> {
        let directory = self
            .live_directory
            .clone()
            .or_else(live::directory)
            .ok_or_else(|| std::io::Error::other("there is no private directory"))?;
        let name = self.source_path.file_name().unwrap_or_default();
        self.live_epoch += 1;
        self.live = Some(Live {
            endpoint: Endpoint::open(&directory, &name.to_string_lossy())?,
            client: None,
            calls: 0,
            find: None,
            proposal: None,
            epoch: self.live_epoch,
        });
        Ok(())
    }

    pub(super) fn render_live(&self, frame: &mut Frame<'_>, area: Rect) -> Rect {
        let state = match &self.live {
            None => "off".to_owned(),
            Some(Live {
                client: Some(client),
                calls,
                ..
            }) => format!("{} is connected, {calls} calls", escaped_text(client)),
            Some(_) => "waiting for a program".to_owned(),
        };
        let edits = if self.live_edits {
            "ask about each one"
        } else {
            "refuse all"
        };
        let rows = [
            format!("State    {state}"),
            format!("Edits    {edits}"),
            format!("Client   hiewbie --mcp --session {}", std::process::id()),
        ];
        let surface = list_surface_layout(
            frame,
            area,
            popup(area, 76, rows.len() as u16 + 4),
            Line::from(" Share this session with a program ").centered(),
            Line::from(" It reads and moves here as you do. Only you save ").centered(),
        );
        let width = usize::from(surface.content.width);
        render_rows(frame, surface.content, 0, usize::MAX, rows.len(), |row| {
            arrowed(&rows[row], width)
        });
        surface.close
    }

    pub(super) fn render_live_bar(&self, frame: &mut Frame<'_>, area: Rect, window: &Window) {
        modal_keys::render(frame, area, &self.live_functions(window), Bar::Wide);
    }

    /// The question about a proposed change. Returns its close mark.
    pub(super) fn render_live_question(&self, frame: &mut Frame<'_>, area: Rect) -> Rect {
        let Some(proposal) = self.live.as_ref().and_then(|live| live.proposal.as_ref()) else {
            return Rect::default();
        };
        let lines: Vec<&str> = proposal.lines.iter().map(String::as_str).collect();
        render_plain_question(frame, area, &lines)
    }

    pub(super) fn live_question_key(&mut self, key: KeyEvent) -> UiAction {
        let yes = match (key.code, key.modifiers) {
            (KeyCode::Char('y' | 'Y'), KeyModifiers::NONE | KeyModifiers::SHIFT)
            | (KeyCode::Enter, KeyModifiers::NONE) => true,
            (KeyCode::Char('n' | 'N'), KeyModifiers::NONE | KeyModifiers::SHIFT)
            | (KeyCode::Esc, KeyModifiers::NONE) => false,
            _ if is_control_char(key, 'c') => false,
            _ => {
                self.dialog = Some(Dialog::LiveQuestion);
                return UiAction::Continue;
            }
        };
        let Some(proposal) = self.live.as_mut().and_then(|live| live.proposal.take()) else {
            return UiAction::Continue;
        };
        let result = if yes {
            match self.editor.apply_extension_field_edit(&proposal.edit) {
                Ok(()) => {
                    self.notice("The change is in the edit; Ctrl+Z undoes; F9 saves");
                    Ok(json!({"applied": true}))
                }
                Err(error) => {
                    self.notice(error.to_string());
                    Err(failed(&error))
                }
            }
        } else {
            self.notice("The change was refused");
            Err(refuse("denied", "the user refused the change"))
        };
        self.answer_live(proposal.id, result);
        UiAction::Continue
    }

    fn answer_live(&mut self, id: u64, result: Result<Value, Refusal>) {
        let result = result.map(|mut value| {
            if let (Some(revision), Some(object)) = (self.live_revision(), value.as_object_mut()) {
                object.insert("revision".into(), revision.into());
            }
            value
        });
        let (result, error) = match result {
            Ok(value) => (Some(value), None),
            Err(refusal) => (None, Some(refusal)),
        };
        if let Some(live) = &self.live {
            live.endpoint.answer(&Answer { id, result, error });
        }
    }

    /// Names the bytes that an answer describes.
    fn live_revision(&self) -> Option<String> {
        let live = self.live.as_ref()?;
        let generation = self.editor.document().generation();
        Some(format!("{}.{generation}", live.epoch))
    }

    /// Serve the program for a moment. Returns whether to draw again.
    pub(super) fn step_live(&mut self) -> bool {
        let started = Instant::now();
        let mut draw = false;
        while started.elapsed() < SLICE {
            let Some(live) = &mut self.live else {
                return draw;
            };
            if live.find.is_some() {
                self.step_live_find();
                continue;
            }
            // The user decides first.
            let waiting = live.proposal.as_ref().map(|proposal| proposal.id);
            let Some(event) = live.endpoint.next() else {
                return draw;
            };
            match event {
                Event::Connected(client) => {
                    self.notice(format!("{} works in this session", escaped_text(&client)));
                    if let Some(live) = &mut self.live {
                        live.client = Some(client);
                        live.calls = 0;
                    }
                }
                Event::Disconnected => {
                    if waiting.is_some() {
                        self.dialog = None;
                    }
                    if let Some(live) = &mut self.live {
                        (live.client, live.find, live.proposal) = (None, None, None);
                    }
                    self.notice("The program left this session");
                }
                Event::Canceled(id) => {
                    if waiting == Some(id) {
                        self.dialog = None;
                        if let Some(live) = &mut self.live {
                            live.proposal = None;
                        }
                        self.notice("The program took its question back");
                    }
                }
                Event::Request(request) if waiting.is_some() => {
                    let busy = refuse("busy", "the user decides about a change first");
                    self.answer_live(request.id, Err(busy));
                }
                Event::Request(request) => {
                    if let Some(live) = &mut self.live {
                        live.calls += 1;
                    }
                    if let Some(result) = self.live_call(&request).transpose() {
                        self.answer_live(request.id, result);
                    }
                }
            }
            draw = true;
        }
        draw
    }

    /// Run a tool. `None` has its answer later.
    fn live_call(&mut self, request: &Request) -> Result<Option<Value>, Refusal> {
        let arguments = Arguments(&request.arguments);
        if let Some(wanted) = arguments.text("revision")
            && self.live_revision().as_deref() != Some(wanted)
        {
            return Err(refuse(
                "stale",
                "the bytes changed since that revision; read them again",
            ));
        }
        let moves = matches!(&*request.tool, "go_to" | "select" | "propose_edit");
        if moves
            && (self.dialog.is_some()
                || self.screen_export.is_some()
                || self.save_display.is_some())
        {
            return Err(refuse("busy", "the user has a window open in the editor"));
        }
        if self.editor.is_searching() {
            return Err(refuse("busy", "the editor searches for the user"));
        }
        match &*request.tool {
            "session_state" => Ok(Some(self.live_state())),
            "read_bytes" => self.live_read(&arguments).map(Some),
            "disassemble" => self.live_rows(&arguments).map(Some),
            "find" => self.live_find(request.id, &arguments).map(|()| None),
            "sections" => self.live_sections().map(Some),
            "symbols" => self.live_symbols(&arguments).map(Some),
            "go_to" => {
                let offset = self.live_place(arguments.required("offset")?)?;
                let view = match arguments.text("view") {
                    None => None,
                    Some("text") => Some(ViewMode::Text),
                    Some("hex") => Some(ViewMode::Hex),
                    Some("code") => Some(ViewMode::Code),
                    Some(_) => return Err(refuse("invalid", "view is text, hex or code")),
                };
                if let Some(view) = view
                    && view != self.editor.mode()
                {
                    self.dispatch_checked(Command::SetMode(view))
                        .map_err(|error| failed(&error))?;
                }
                self.dispatch_checked(Command::GotoFileTarget(offset))
                    .map_err(|error| failed(&error))?;
                self.top = self.editor.cursor().get();
                self.hex_unaligned = false;
                self.notice(format!("The program went to {:08X}", offset.get()));
                Ok(Some(self.live_state()))
            }
            "select" => {
                let offset = self.live_place(arguments.required("offset")?)?;
                let len = arguments
                    .number("length", 1..=u64::MAX)?
                    .ok_or_else(|| refuse("invalid", "length is missing"))?;
                self.dispatch_checked(Command::SelectFileBlock(FileRange { offset, len }))
                    .map_err(|error| failed(&error))?;
                self.notice(format!(
                    "The program marked {len:X} bytes at {:08X}",
                    offset.get()
                ));
                Ok(Some(self.live_state()))
            }
            "propose_edit" => self.live_proposal(request.id, &arguments).map(|()| None),
            other => Err(refuse("unknown", format!("there is no tool {other}"))),
        }
    }

    fn live_decoder(&self) -> Option<String> {
        self.editor
            .decode_context()
            .mode
            .map(|mode| mode.to_string())
    }

    fn live_place(&self, offset: u64) -> Result<FileOffset, Refusal> {
        let length = self.editor.document().len();
        if offset < length {
            Ok(FileOffset::new(offset))
        } else {
            Err(refuse(
                "out_of_bounds",
                format!("the file has 0x{length:X} bytes"),
            ))
        }
    }

    fn live_state(&mut self) -> Value {
        self.editor.refresh_analysis();
        let cursor = self.editor.cursor();
        let mode = match self.editor.mode() {
            ViewMode::Text => "text",
            ViewMode::Hex => "hex",
            ViewMode::Code => "code",
        };
        let image = self.editor.executable();
        let address = image
            .and_then(|image| image.file_to_va(cursor).ok())
            .map(|address| hex(address.get()));
        let format = image.map(|image| image.format.to_string());
        let block = self.editor.block_selection().map(
            |block| json!({"offset": hex(block.range.offset.get()), "length": block.range.len}),
        );
        json!({
            "file": self.source_path.to_string_lossy(),
            "length": self.editor.document().len(),
            "cursor": {"offset": hex(cursor.get()), "address": address},
            "block": block,
            "view": mode,
            "decoder": self.live_decoder(),
            "format": format,
            "unsaved_changes": self.editor.document().is_dirty(),
            "read_only": self.editor.is_read_only(),
            "edits": if self.editor.is_read_only() || !self.live_edits { "refused" } else { "the user is asked" },
            "window_open": self.dialog.is_some(),
        })
    }

    fn live_read(&mut self, arguments: &Arguments<'_>) -> Result<Value, Refusal> {
        let offset = self.live_place(arguments.required("offset")?)?;
        let length = arguments
            .number("length", 1..=MAX_READ_BYTES as u64)?
            .ok_or_else(|| refuse("invalid", "length is missing"))?;
        let bytes = self.live_bytes(offset, length as usize)?;
        Ok(json!({
            "offset": hex(offset.get()),
            "length": bytes.len(),
            "hex": digits(&bytes),
            "end_of_file": offset.get() + bytes.len() as u64 == self.editor.document().len(),
        }))
    }

    fn live_bytes(&mut self, offset: FileOffset, length: usize) -> Result<Vec<u8>, Refusal> {
        let mut bytes = vec![0; length.min(MAX_READ_BYTES)];
        let count = self
            .editor
            .document_mut()
            .read_at(offset, &mut bytes)
            .map_err(|error| failed(&error))?;
        bytes.truncate(count);
        Ok(bytes)
    }

    fn live_rows(&mut self, arguments: &Arguments<'_>) -> Result<Value, Refusal> {
        let mut at = self.live_place(arguments.required("offset")?)?;
        let count = arguments.number("count", 1..=MAX_ROWS)?.unwrap_or(32) as usize;
        self.editor.refresh_analysis();
        let length = self.editor.document().len();
        let mut rows = Vec::new();
        while rows.len() < count && at.get() < length {
            let part = self
                .editor
                .code_viewport(at, (count - rows.len()).min(ROWS))
                .map_err(|error| failed(&error))?;
            let Some(last) = part.last() else { break };
            let next = last.offset.get() + last.instruction.length.max(1) as u64;
            for row in &part {
                let instruction = &row.instruction;
                let target = row.branch_target().map(|branch| {
                    let image = self.editor.executable();
                    let offset = image.and_then(|image| image.va_to_file(branch.address).ok());
                    json!({
                        "address": hex(branch.address.get()),
                        "offset": offset.map(|offset| hex(offset.get())),
                    })
                });
                rows.push(json!({
                    "offset": hex(row.offset.get()),
                    "address": row.mapped.then(|| hex(instruction.address.get())),
                    "bytes": digits(&instruction.bytes[..instruction.length.min(instruction.bytes.len())]),
                    "text": instruction.text,
                    "branch": target,
                }));
            }
            at = FileOffset::new(next);
        }
        Ok(json!({
            "decoder": self.live_decoder(),
            "rows": rows,
            "next": (at.get() < length).then(|| hex(at.get())),
        }))
    }

    fn live_find(&mut self, id: u64, arguments: &Arguments<'_>) -> Result<(), Refusal> {
        let invalid = |message: String| refuse("invalid", message);
        let case = if arguments.0.get("ignore_case") == Some(&Value::Bool(true)) {
            SearchCase::AsciiInsensitive
        } else {
            SearchCase::Exact
        };
        let mut request = match (arguments.text("hex"), arguments.text("text")) {
            (Some(pattern), None) => HexSearchPattern::parse(pattern)
                .map(|pattern| SearchRequest::hex(&pattern))
                .map_err(|error| invalid(error.to_string()))?,
            (None, Some("")) => return Err(invalid("text is empty".into())),
            (None, Some(text)) => match arguments.text("encoding") {
                None | Some("utf-8") => SearchRequest::utf8(text.to_owned(), case),
                Some(name @ ("utf-16le" | "utf-16be")) => {
                    let endian = if name == "utf-16le" {
                        Endian::Little
                    } else {
                        Endian::Big
                    };
                    let units = text.encode_utf16();
                    let bytes = units
                        .flat_map(|unit| match endian {
                            Endian::Little => unit.to_le_bytes(),
                            Endian::Big => unit.to_be_bytes(),
                        })
                        .collect();
                    SearchRequest::utf16(bytes, endian, Utf16Alignment::Both, case)
                }
                Some(other) => return Err(invalid(format!("there is no encoding {other}"))),
            }
            .map_err(|error| invalid(error.to_string()))?,
            _ => return Err(invalid("give either hex or text".into())),
        };
        let length = self.editor.document().len();
        let from = arguments.offset("from")?.unwrap_or(0).min(length);
        request.scope = Some(FileOffset::new(from)..FileOffset::new(length));
        let limit = arguments.number("limit", 1..=MAX_HITS)?.unwrap_or(100);
        let generation = self.editor.document().generation();
        if let Some(live) = &mut self.live {
            live.find = Some(Find {
                id,
                stream: SearchStream::new(request, length, generation),
                limit,
                hits: Vec::new(),
            });
        }
        Ok(())
    }

    fn step_live_find(&mut self) {
        let Some(live) = &mut self.live else { return };
        let Some(mut find) = live.find.take() else {
            return;
        };
        let progress = find.stream.step(self.editor.document_mut(), MAX_READ_BYTES);
        let result = match progress {
            Ok(SearchProgress::Pending { .. }) => {
                live.find = Some(find);
                return;
            }
            Ok(SearchProgress::Found(offset)) => {
                let length = find.stream.last_match_range().map_or(0, |range| range.len);
                if (find.hits.len() as u64) < find.limit {
                    find.hits
                        .push(json!({"offset": hex(offset.get()), "length": length}));
                    live.find = Some(find);
                    return;
                }
                Ok(json!({"hits": find.hits, "next": hex(offset.get())}))
            }
            Ok(_) => Ok(json!({"hits": find.hits, "next": null})),
            Err(error) => Err(failed(&error)),
        };
        self.answer_live(find.id, result);
    }

    fn live_sections(&mut self) -> Result<Value, Refusal> {
        self.editor.refresh_analysis();
        let Some(image) = self.editor.executable() else {
            return Err(refuse(
                "no_format",
                "the file has no program format that the editor knows",
            ));
        };
        let sections: Vec<_> = image
            .regions
            .iter()
            .take(1000)
            .map(|region| {
                json!({
                    "name": escaped_text(&region.name),
                    "offset": hex(region.file.offset.get()),
                    "length": region.file.len,
                    "address": hex(region.address.get()),
                    "memory_length": region.memory_size,
                    "access": format!(
                        "{}{}{}",
                        if region.readable { "r" } else { "-" },
                        if region.writable { "w" } else { "-" },
                        if region.executable { "x" } else { "-" },
                    ),
                })
            })
            .collect();
        let entry = image.entry.map(|entry| {
            let offset = image.va_to_file(entry).ok();
            json!({"address": hex(entry.get()), "offset": offset.map(|offset| hex(offset.get()))})
        });
        Ok(json!({
            "format": image.format.to_string(),
            "machine": image.machine.to_string(),
            "bits": image.bitness,
            "image_base": image.image_base.map(|base| hex(base.get())),
            "entry": entry,
            "sections": sections,
        }))
    }

    fn live_symbols(&mut self, arguments: &Arguments<'_>) -> Result<Value, Refusal> {
        let skip = arguments.number("skip", 0..=u64::MAX)?.unwrap_or(0);
        let limit = arguments.number("limit", 1..=MAX_SYMBOLS)?.unwrap_or(100);
        let contains = arguments
            .text("contains")
            .unwrap_or_default()
            .to_lowercase();
        self.editor.refresh_symbols();
        let problem = self.editor.symbol_problem().map(escaped_text);
        let Some(table) = self.editor.symbols() else {
            let reason = problem.unwrap_or_else(|| "the file has no names".into());
            return Err(refuse("no_format", reason));
        };
        let image = self.editor.executable();
        let found: Vec<_> = table
            .entries
            .iter()
            .filter(|symbol| contains.is_empty() || symbol.name.to_lowercase().contains(&contains))
            .collect();
        let names: Vec<_> = found
            .iter()
            .skip(usize::try_from(skip).unwrap_or(usize::MAX))
            .take(limit as usize)
            .map(|symbol| {
                let address = match symbol.target {
                    SymbolTarget::Virtual(address)
                    | SymbolTarget::Arm(address)
                    | SymbolTarget::Thumb(address)
                    | SymbolTarget::State { address, .. } => Some(address),
                    _ => None,
                };
                let offset = address
                    .zip(image)
                    .and_then(|(address, image)| image.va_to_file(address).ok());
                json!({
                    "name": escaped_text(&symbol.name),
                    "kind": symbol.kind.to_string(),
                    "library": symbol.library.as_deref().map(escaped_text),
                    "address": address.map(|address| hex(address.get())),
                    "offset": offset.map(|offset| hex(offset.get())),
                })
            })
            .collect();
        let end = skip + names.len() as u64;
        Ok(json!({
            "names": names,
            "total": found.len(),
            "next_skip": (end < found.len() as u64).then_some(end),
        }))
    }

    fn live_proposal(&mut self, id: u64, arguments: &Arguments<'_>) -> Result<(), Refusal> {
        if self.editor.is_read_only() {
            return Err(refuse("read_only", "the file is open read-only"));
        }
        if !self.live_edits {
            return Err(refuse(
                "denied",
                "the user does not allow edits in this session",
            ));
        }
        if self.editor.mode() == ViewMode::Text {
            return Err(refuse(
                "busy",
                "the editor shows text; go_to with the view hex first",
            ));
        }
        let bytes = |name: &str| {
            let text = arguments
                .text(name)
                .ok_or_else(|| refuse("invalid", format!("{name} is missing")))?;
            parse_hex_text(text).map_err(|error| refuse("invalid", format!("{name}: {error}")))
        };
        let (old, new) = (bytes("old")?, bytes("new")?);
        if arguments.text("revision").is_none() {
            return Err(refuse("invalid", "revision is missing"));
        }
        if old.len() != new.len() || old.is_empty() || old.len() > MAX_EDIT {
            return Err(refuse(
                "invalid",
                format!("old and new need the same length, from 1 to {MAX_EDIT} bytes"),
            ));
        }
        let offset = self.live_place(arguments.required("offset")?)?;
        if self.live_bytes(offset, old.len())? != old {
            return Err(refuse("stale", "the file has other bytes there than `old`"));
        }
        let revision: DocumentRevision = self
            .editor
            .document()
            .revision()
            .map_err(|error| failed(&error))?;
        let edit = ProposedEdit::new(
            self.editor.document_mut(),
            offset,
            revision,
            old.clone(),
            Edited::Input(new.clone()),
        )
        .map_err(|error| failed(&error))?
        .ok_or_else(|| refuse("invalid", "the new bytes are the present ones"))?;
        let shown = |bytes: &[u8]| {
            let mut text: Vec<_> = bytes
                .iter()
                .take(8)
                .map(|byte| format!("{byte:02X}"))
                .collect();
            if bytes.len() > 8 {
                text.push("…".into());
            }
            text.join(" ")
        };
        let count = old.len();
        let bytes = if count == 1 { "byte" } else { "bytes" };
        let reason: String = escaped_text(arguments.text("reason").unwrap_or_default())
            .chars()
            .take(MAX_REASON)
            .collect();
        let Some(live) = &mut self.live else {
            return Ok(());
        };
        let client = escaped_text(live.client.as_deref().unwrap_or_default());
        live.proposal = Some(Proposal {
            id,
            edit,
            lines: [
                format!("{client} changes {count} {bytes} at {:08X}", offset.get()),
                format!("{} → {}", shown(&old), shown(&new)),
                arrowed(&reason, 68),
            ],
        });
        // The user sees the place behind the question.
        let _ = self.dispatch_checked(Command::GotoFileTarget(offset));
        self.top = self.editor.cursor().get();
        self.dialog = Some(Dialog::LiveQuestion);
        Ok(())
    }
}
