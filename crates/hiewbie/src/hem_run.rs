//! Running original HEM modules through an isolated helper process.
//!
//! A HEM is a 32-bit Windows DLL. On Windows x64, the helper loads it as native
//! code; other native hosts use the restricted portable interpreter. Both
//! helpers forward gateway calls that need the editor. This module starts the
//! selected helper, answers document calls from the current logical document
//! and collects what the module writes. The writes become one proposed edit
//! that the user reviews; nothing reaches the file before that. Calls that need
//! the user (messages, menus, input) go to the frontend.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command as Process, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use hiewbie_core::extensions::{Edited, ProposedEdit};
use hiewbie_core::formats::FileRange;
use hiewbie_core::formats::{Rva, VirtualAddress};
use hiewbie_core::{
    ByteSource, Command, DocumentRevision, Editor, Error, FileOffset, LiteralReplacement,
    MAX_READ_BYTES, ViewMode,
};
use hiewbie_hem::abi::{self, Invocation, action, find, names, status};
use hiewbie_hem::portable::ResourcePolicy;
use hiewbie_hem::wire::{self, FromHelper, KeyRecord, Module, Reply, Request, ToHelper};
use same_file::Handle;

use crate::hem_labels::{Call, Existing, Labels};

/// The helper next to the editor executable.
#[cfg(windows)]
pub(crate) const HELPER_NAME: &str = "hiewbie-hem-host.exe";

/// The portable interpreter helper next to the editor executable.
#[cfg(not(windows))]
pub(crate) const HELPER_NAME: &str = "hiewbie-hem-portable-host";

/// Names another helper, for tests and for running a module from a checkout.
pub(crate) const HELPER_VARIABLE: &str = "HIEWBIE_HEM_HOST";

/// Whether one selected helper is the restricted interpreter child.
///
/// Windows normally packages the native 32-bit helper, but tests and explicit
/// checkout runs may select the portable child. Its protocol always starts
/// with the same versioned resource policy, independent of the parent OS.
pub(crate) fn is_portable_helper(path: &Path) -> bool {
    path.file_stem()
        .is_some_and(|name| name == "hiewbie-hem-portable-host")
}

/// How long a module may take to load.
const LOAD_TIME: Duration = Duration::from_secs(20);

/// How long a module may take to unload before the helper is stopped.
const UNLOAD_TIME: Duration = Duration::from_secs(5);

/// How long a module's `WriteConsoleOutputW` may take for one screen.
const SCREEN_TIME: Duration = Duration::from_secs(2);

/// The most bytes one invocation may write before the module gets an error.
pub(crate) const MAX_STAGED_BYTES: u64 = 256 << 20;

/// The most bytes the find service examines in one call.
const MAX_FIND_BYTES: u64 = 1 << 30;

/// Where the helper is, or why there is none.
pub(crate) fn helper_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os(HELPER_VARIABLE) {
        return Ok(PathBuf::from(path));
    }
    let executable = std::env::current_exe()
        .map_err(|error| format!("cannot find the editor executable: {error}"))?;
    let helper = executable
        .parent()
        .map(|directory| directory.join(HELPER_NAME))
        .ok_or("cannot find the editor directory")?;
    if helper.is_file() {
        Ok(helper)
    } else if cfg!(windows) {
        Err(format!(
            "{HELPER_NAME} is missing next to the editor; reinstall the Windows package"
        ))
    } else {
        Err(format!(
            "{HELPER_NAME} is missing next to the editor; reinstall the package for this platform"
        ))
    }
}

/// What the helper process reports.
#[derive(Debug)]
pub(crate) enum Event {
    Message(FromHelper),
    /// The helper ended: its exit status or why the pipe broke.
    Ended(String),
}

/// One helper process hosting one loaded module and its peers.
pub(crate) struct Session {
    child: Child,
    input: ChildStdin,
    events: Receiver<Event>,
    pub(crate) module: Module,
    /// The modules that serve Hem2Hem calls, in the order they were named.
    pub(crate) peers: Vec<Module>,
    /// Notes that arrived while the helper loaded the modules, such as
    /// that it turned data execution prevention off.
    pub(crate) load_notes: Vec<String>,
    /// Notes that arrived while the helper unloaded the modules.
    pub(crate) unload_notes: Vec<String>,
    /// The Hem2Hem gates the modules asked for, with the status each got.
    pub(crate) gates: Vec<(String, i32)>,
    /// Whether this helper is the restricted portable interpreter. Native
    /// helpers already share the host filesystem and must not receive the
    /// interpreter-only file-grant preamble.
    portable: bool,
    /// Host paths named explicitly by a text-dialog reply. The portable child
    /// receives only copied bytes and returns a completed output to this map.
    file_grants: BTreeMap<String, PathBuf>,
    /// The open document has a separate, editor-owned review path.
    document_grant: Option<String>,
    document_output: Option<Vec<u8>>,
    document_mtime: Option<i64>,
    /// File outputs stay private until the helper confirms that the module
    /// invocation returned successfully.
    file_outputs: Vec<(String, Vec<u8>)>,
    file_time_outputs: BTreeMap<String, i64>,
    /// Events retained while a preceding file-publication diagnostic is
    /// delivered to the frontend.
    deferred_events: VecDeque<Event>,
}

/// A helper whose module and peers are still registering.
///
/// Keeping this separate from [`Session`] lets the terminal redraw and accept
/// cancellation while legacy guest initialization is running. Dropping it
/// stops the child, so a canceled or failed load cannot publish a late reply.
pub(crate) struct LoadingSession {
    session: Option<Session>,
    peer_count: usize,
    hello: bool,
    loaded: bool,
    deadline: Instant,
}

impl LoadingSession {
    /// Starts the helper without waiting for the module to register.
    pub(crate) fn start(
        helper: &Path,
        module: &Path,
        peers: &[PathBuf],
        policy: &ResourcePolicy,
    ) -> Result<Self, String> {
        // The loader resolves the module's own DLLs next to an absolute path.
        let absolute = |path: &Path| {
            std::path::absolute(path)
                .map_err(|error| format!("cannot resolve {}: {error}", path.display()))
        };
        let module = absolute(module)?;
        let peer_paths = peers
            .iter()
            .map(|peer| absolute(peer))
            .collect::<Result<Vec<_>, _>>()?;
        let mut process = Process::new(helper);
        // Elevate starts the program a module runs in again, as administrator,
        // with HIEW's /O option; the helper names the editor to the module.
        if let Ok(editor) = std::env::current_exe() {
            process.env(wire::EDITOR_VARIABLE, editor);
        }
        if is_portable_helper(helper) {
            process
                .arg(hiewbie_hem::portable::ARGUMENT)
                .arg(policy.encode().map_err(|error| error.to_string())?);
        }
        process
            .arg(&module)
            .args(&peer_paths)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // A module shares the editor's console, as it shares HIEW's in
            // HIEW's process: some find HIEW's window through the console
            // title. Only an editor without a console keeps the helper from
            // opening a console window of its own.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let console = std::fs::OpenOptions::new().write(true).open("CONOUT$");
            if console.is_err() {
                process.creation_flags(CREATE_NO_WINDOW);
            }
        }
        let mut child = process
            .spawn()
            .map_err(|error| format!("cannot start {}: {error}", helper.display()))?;
        let (Some(input), Some(mut output)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err("the helper has no pipes".into());
        };
        let (sender, events) = mpsc::channel();
        thread::spawn(move || {
            loop {
                let event = match wire::read_frame(&mut output) {
                    Ok(Some(frame)) => match FromHelper::decode(&frame) {
                        // The helper ends right after it; every reader of
                        // events reports an end with its reason.
                        Ok(FromHelper::Crashed { code, place }) => {
                            Event::Ended(crash_text(code, Some(&place)))
                        }
                        Ok(message) => Event::Message(message),
                        Err(error) => Event::Ended(error.to_string()),
                    },
                    Ok(None) => Event::Ended(String::new()),
                    Err(error) => Event::Ended(format!("the helper pipe failed: {error}")),
                };
                let ended = matches!(event, Event::Ended(_));
                if sender.send(event).is_err() || ended {
                    return;
                }
            }
        });
        Ok(Self {
            session: Some(Session {
                child,
                input,
                events,
                module: Module::default(),
                peers: Vec::new(),
                load_notes: Vec::new(),
                unload_notes: Vec::new(),
                gates: Vec::new(),
                portable: is_portable_helper(helper),
                file_grants: BTreeMap::new(),
                document_grant: None,
                document_output: None,
                document_mtime: None,
                file_outputs: Vec::new(),
                file_time_outputs: BTreeMap::new(),
                deferred_events: VecDeque::new(),
            }),
            peer_count: peer_paths.len(),
            hello: false,
            loaded: false,
            deadline: Instant::now() + LOAD_TIME,
        })
    }

    /// A short, user-facing description of the current registration stage.
    pub(crate) fn stage(&self) -> String {
        let peers = self
            .session
            .as_ref()
            .map_or(0, |session| session.peers.len());
        if !self.hello {
            "Starting the isolated helper".into()
        } else if !self.loaded {
            "Registering the module".into()
        } else {
            format!("Loading companion modules: {peers}/{}", self.peer_count)
        }
    }

    /// Advances registration for at most `timeout` and returns a ready
    /// session. Loading requests cannot reach an editor invocation yet.
    pub(crate) fn poll(&mut self, timeout: Duration) -> Result<Option<Session>, String> {
        let until = Instant::now() + timeout;
        loop {
            let session = self.session.as_mut().ok_or("the helper was canceled")?;
            if self.loaded && session.peers.len() == self.peer_count {
                return Ok(self.session.take());
            }
            let now = Instant::now();
            if now >= self.deadline {
                return Err("the module did not finish loading in 20 seconds".into());
            }
            let left = self
                .deadline
                .saturating_duration_since(now)
                .min(until.saturating_duration_since(now));
            if left.is_zero() {
                return Ok(None);
            }
            let Some(event) = session.next(left) else {
                if Instant::now() >= self.deadline {
                    return Err("the module did not finish loading in 20 seconds".into());
                }
                return Ok(None);
            };
            match event {
                Event::Message(FromHelper::Hello {
                    protocol,
                    pointer_bits,
                }) => {
                    if protocol != wire::PROTOCOL || pointer_bits != 32 {
                        return Err(format!(
                            "the helper speaks protocol {protocol} with {pointer_bits}-bit pointers; this editor needs protocol {} with 32-bit pointers",
                            wire::PROTOCOL
                        ));
                    }
                    self.hello = true;
                }
                Event::Message(FromHelper::Loaded(module)) if self.hello && !self.loaded => {
                    session.module = module;
                    self.loaded = true;
                }
                Event::Message(FromHelper::PeerLoaded(module)) if self.loaded => {
                    session.peers.push(module);
                }
                Event::Message(FromHelper::LoadFailed { detail, .. }) => {
                    let mut detail = detail;
                    for note in &session.load_notes {
                        detail.push_str(". ");
                        detail.push_str(note);
                    }
                    return Err(detail);
                }
                Event::Message(FromHelper::Request(_)) if self.hello => {
                    session
                        .reply(Reply::Status(status::ERROR))
                        .map_err(|error| error.to_string())?;
                }
                Event::Message(FromHelper::Note(note)) => session.load_notes.push(note),
                // The hooks also come with the return.
                Event::Message(FromHelper::Hooked { .. }) => {}
                Event::Message(FromHelper::GateRequested { short_name, result }) => {
                    session.gates.push((short_name, result));
                }
                Event::Ended(reason) if reason.is_empty() => {
                    return Err(describe_exit(&mut session.child));
                }
                Event::Ended(reason) => return Err(reason),
                Event::Message(other) => {
                    return Err(format!("the helper sent {other:?} before loading"));
                }
            }
        }
    }

    /// Stops a registration that the user canceled.
    pub(crate) fn cancel(mut self) {
        if let Some(session) = &mut self.session {
            session.stop();
        }
        self.session = None;
    }
}

/// Describes an exception that ended the helper, with the place the helper
/// reported when it could.
fn crash_text(code: u32, place: Option<&str>) -> String {
    let exception = match place {
        Some(place) => format!("exception {code:08X} at {place}"),
        None => format!("exception {code:08X}"),
    };
    // A breakpoint is how some modules stop when the host lacks what they
    // expect, such as a console window.
    if code == 0x8000_0003 {
        format!("the module stopped itself at a breakpoint ({exception})")
    } else {
        format!("the module crashed ({exception})")
    }
}

fn describe_exit(child: &mut Child) -> String {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(exit)) => {
                return match exit.code() {
                    // NTSTATUS exception codes have the high bit set.
                    Some(code) if code < 0 => crash_text(code as u32, None),
                    Some(code) => format!("the helper exited with status {code}"),
                    None => "the helper was stopped".into(),
                };
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            Ok(None) => return "the helper stopped answering".into(),
            Err(error) => return format!("the helper state is unknown: {error}"),
        }
    }
}

impl Session {
    /// Starts the helper and loads the module, then each peer that may serve
    /// its Hem2Hem calls. Calls during loading get an error result, because no
    /// invocation is under way.
    pub(crate) fn start(
        helper: &Path,
        module: &Path,
        peers: &[PathBuf],
        policy: &ResourcePolicy,
    ) -> Result<Self, String> {
        let mut loading = LoadingSession::start(helper, module, peers, policy)?;
        loop {
            if let Some(session) = loading.poll(LOAD_TIME)? {
                return Ok(session);
            }
        }
    }

    fn send(&mut self, message: &ToHelper) -> io::Result<()> {
        wire::write_frame(&mut self.input, &message.encode())
    }

    pub(crate) fn invoke(&mut self, call: Invocation) -> io::Result<()> {
        self.send(&ToHelper::Invoke(call))
    }

    /// Gives the portable interpreter the current logical document under the
    /// same path that `GetData` reports. The child receives a bounded copy;
    /// writes to it return for transaction review and never touch the host path.
    /// Native helpers already see the file and need no copy.
    pub(crate) fn grant_document<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        path: &str,
    ) -> Result<Option<String>, String> {
        if !self.portable {
            return Ok(None);
        }
        let grant = match document_grant(editor, path)? {
            DocumentGrant::Message(grant) => grant,
            DocumentGrant::Unavailable(note) => return Ok(Some(note)),
        };
        self.send(&grant)
            .map_err(|error| format!("cannot grant the open document to the helper: {error}"))?;
        self.document_grant = Some(path.to_owned());
        Ok(None)
    }

    pub(crate) fn reply(&mut self, reply: Reply) -> io::Result<()> {
        self.grant_reply_file(&reply)?;
        self.send(&ToHelper::Reply(reply))
    }

    fn grant_reply_file(&mut self, reply: &Reply) -> io::Result<()> {
        // Only the interpreter needs a file snapshot. The native helper sees
        // Windows files directly and does not accept FileGrant packets.
        if !self.portable {
            return Ok(());
        }
        let Reply::Text { status, text } = reply else {
            return Ok(());
        };
        if *status != status::INPUT_ENTER || text.is_empty() {
            return Ok(());
        }
        let path = PathBuf::from(text);
        if self.document_grant.as_deref() == Some(text) {
            return Ok(());
        }
        let path = match std::path::absolute(path) {
            Ok(path) => path,
            Err(_) => return Ok(()),
        };
        let (bytes, writable, exists) = match std::fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() => {
                if metadata.len() > wire::MAX_EXTERNAL_FILE_BYTES as u64 {
                    return Ok(());
                }
                let mut file = std::fs::File::open(&path)?;
                let mut bytes = Vec::with_capacity(metadata.len() as usize);
                Read::by_ref(&mut file)
                    .take(wire::MAX_EXTERNAL_FILE_BYTES as u64 + 1)
                    .read_to_end(&mut bytes)?;
                if bytes.len() > wire::MAX_EXTERNAL_FILE_BYTES {
                    return Ok(());
                }
                (bytes, false, true)
            }
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (Vec::new(), true, false),
            Err(_) => return Ok(()),
        };
        self.send(&ToHelper::FileGrant {
            path: text.clone(),
            bytes,
            writable,
            exists,
        })?;
        self.file_grants.insert(text.clone(), path);
        Ok(())
    }

    fn file_output_target(&self, path: &str) -> Result<PathBuf, String> {
        if let Some(target) = self.file_grants.get(path) {
            return Ok(target.clone());
        }
        let document = self.document_grant.as_ref().ok_or_else(|| {
            "the portable helper returned an output without an open document".to_owned()
        })?;
        sibling_output_target(document, path)
    }

    /// A completed direct write to the in-memory document, for transaction review.
    pub(crate) fn take_document_output(&mut self) -> Option<Vec<u8>> {
        self.document_output.take()
    }

    /// A completed modification-time change for the open document.
    pub(crate) fn take_document_mtime(&mut self) -> Option<i64> {
        self.document_mtime.take()
    }

    /// The next event, or `None` when nothing arrived in time.
    pub(crate) fn next(&mut self, timeout: Duration) -> Option<Event> {
        if let Some(event) = self.deferred_events.pop_front() {
            return Some(event);
        }
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(left) {
                Ok(Event::Message(FromHelper::FileOutput { path, bytes })) => {
                    if self.file_outputs.len() >= hiewbie_hem::portable::MAX_DERIVED_OUTPUTS {
                        self.file_outputs.clear();
                        self.stop();
                        return Some(Event::Ended(
                            "the portable helper returned too many files".into(),
                        ));
                    }
                    self.file_outputs.push((path, bytes));
                }
                Ok(Event::Message(FromHelper::FileTimeOutput {
                    path,
                    modified_unix_nanos,
                })) => {
                    if self.file_time_outputs.len() >= hiewbie_hem::portable::MAX_DERIVED_OUTPUTS
                        && !self.file_time_outputs.contains_key(&path)
                    {
                        self.file_time_outputs.clear();
                        self.stop();
                        return Some(Event::Ended(
                            "the portable helper returned too many file times".into(),
                        ));
                    }
                    self.file_time_outputs.insert(path, modified_unix_nanos);
                }
                Ok(event @ Event::Message(FromHelper::Returned { result, .. })) => {
                    let outputs = std::mem::take(&mut self.file_outputs);
                    let times = std::mem::take(&mut self.file_time_outputs);
                    if result >= 0 {
                        let mut document_mtime = None;
                        for (path, modified_unix_nanos) in times {
                            if self.document_grant.as_deref() == Some(path.as_str()) {
                                document_mtime = Some(modified_unix_nanos);
                            } else {
                                self.deferred_events.push_back(event);
                                return Some(Event::Message(FromHelper::Note(format!(
                                    "the portable helper returned a file time outside the open document: {path}"
                                ))));
                            }
                        }
                        let mut files = Vec::new();
                        let mut document_output = None;
                        for (path, bytes) in outputs {
                            if self.document_grant.as_deref() == Some(path.as_str()) {
                                document_output = Some(bytes);
                            } else {
                                match self.file_output_target(&path) {
                                    Ok(target) => files.push((target, bytes)),
                                    Err(note) => {
                                        self.deferred_events.push_back(event);
                                        return Some(Event::Message(FromHelper::Note(note)));
                                    }
                                }
                            }
                        }
                        if let Err(note) = persist_file_outputs(&files) {
                            self.deferred_events.push_back(event);
                            return Some(Event::Message(FromHelper::Note(note)));
                        }
                        self.document_output = document_output;
                        self.document_mtime = document_mtime;
                    }
                    return Some(event);
                }
                Ok(Event::Ended(reason)) if reason.is_empty() => {
                    self.file_outputs.clear();
                    self.file_time_outputs.clear();
                    self.document_output = None;
                    self.document_mtime = None;
                    return Some(Event::Ended(describe_exit(&mut self.child)));
                }
                Ok(event) => return Some(event),
                Err(RecvTimeoutError::Timeout) => return None,
                Err(RecvTimeoutError::Disconnected) => {
                    self.file_outputs.clear();
                    self.file_time_outputs.clear();
                    self.document_output = None;
                    self.document_mtime = None;
                    return Some(Event::Ended(describe_exit(&mut self.child)));
                }
            }
        }
    }

    /// Calls the unload callbacks of the module and its peers and ends the
    /// helper. Notes from that time stay in `unload_notes`.
    pub(crate) fn unload(&mut self) -> Result<i32, String> {
        self.send(&ToHelper::Unload)
            .map_err(|error| format!("cannot reach the helper: {error}"))?;
        let deadline = Instant::now() + UNLOAD_TIME;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.next(left) {
                Some(Event::Message(FromHelper::Unloaded { result })) => return Ok(result),
                Some(Event::Message(FromHelper::Note(note))) => self.unload_notes.push(note),
                Some(Event::Message(FromHelper::GateRequested { short_name, result })) => {
                    self.gates.push((short_name, result));
                }
                Some(Event::Message(FromHelper::Request(_))) => {
                    // Unload runs outside an invocation.
                    let _ = self.reply(Reply::Status(status::ERROR));
                }
                Some(Event::Message(_)) => {}
                Some(Event::Ended(reason)) => return Err(reason),
                None => return Err("the module did not unload in 5 seconds".into()),
            }
        }
    }

    /// Writes a screen through the module's `WriteConsoleOutputW`, as HIEW
    /// writes its screens through its import, and returns the cells as the
    /// module left them. Runs between invocations, when the module is
    /// resident and nothing else talks to the helper.
    pub(crate) fn screen(
        &mut self,
        columns: u16,
        rows: u16,
        hidden: bool,
        cells: Vec<u32>,
    ) -> Result<Vec<u32>, String> {
        self.send(&ToHelper::Screen {
            columns,
            rows,
            hidden,
            cells,
        })
        .map_err(|error| format!("cannot reach the helper: {error}"))?;
        let deadline = Instant::now() + SCREEN_TIME;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.next(left) {
                Some(Event::Message(FromHelper::Screen { cells })) if cells.is_empty() => {
                    return Err("the module's console output failed".into());
                }
                Some(Event::Message(FromHelper::Screen { cells })) => return Ok(cells),
                Some(Event::Message(FromHelper::Note(note))) => self.unload_notes.push(note),
                Some(Event::Message(FromHelper::Request(_))) => {
                    // No invocation is under way.
                    let _ = self.reply(Reply::Status(status::ERROR));
                }
                Some(Event::Message(_)) => {}
                Some(Event::Ended(reason)) => return Err(reason),
                None => return Err("the module did not write the screen in 2 seconds".into()),
            }
        }
    }

    /// Passes a key through the module's `ReadConsoleInputA`, as HIEW reads
    /// each key. Returns the key the module left, none when it swallowed the
    /// key, and the byte of its character. A note from the helper means that
    /// the module could not read the key.
    pub(crate) fn key(&mut self, key: KeyRecord) -> Result<(Option<KeyRecord>, u8), String> {
        self.send(&ToHelper::Key(key))
            .map_err(|error| format!("cannot reach the helper: {error}"))?;
        let deadline = Instant::now() + SCREEN_TIME;
        let mut refused = None;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.next(left) {
                Some(Event::Message(FromHelper::Key { record, byte })) => {
                    return match refused {
                        Some(reason) => Err(reason),
                        None => Ok((record, byte)),
                    };
                }
                Some(Event::Message(FromHelper::Note(note))) => refused = Some(note),
                Some(Event::Message(FromHelper::Request(_))) => {
                    // No invocation is under way.
                    let _ = self.reply(Reply::Status(status::ERROR));
                }
                Some(Event::Message(_)) => {}
                Some(Event::Ended(reason)) => return Err(reason),
                None => return Err("the module did not read the key in 2 seconds".into()),
            }
        }
    }

    /// Ends the helper at once, for a module that stopped answering.
    pub(crate) fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

enum DocumentGrant {
    Message(ToHelper),
    Unavailable(String),
}

fn document_grant<S: ByteSource>(
    editor: &mut Editor<S>,
    path: &str,
) -> Result<DocumentGrant, String> {
    let length = editor.document().len();
    if length > wire::MAX_EXTERNAL_FILE_BYTES as u64 {
        return Ok(DocumentGrant::Unavailable(format!(
            "the open document is {length} bytes; portable direct-file snapshot limit is {} bytes",
            wire::MAX_EXTERNAL_FILE_BYTES
        )));
    }
    let expected = usize::try_from(length)
        .map_err(|_| "the open document length does not fit memory".to_owned())?;
    let bytes = read_document(editor, 0, expected)
        .map_err(|error| format!("cannot snapshot the open document for the module: {error}"))?;
    if bytes.len() != expected {
        return Err(format!(
            "cannot snapshot the open document for the module: read {} of {expected} bytes",
            bytes.len()
        ));
    }
    Ok(DocumentGrant::Message(ToHelper::FileGrant {
        path: path.to_owned(),
        bytes,
        writable: !editor.is_read_only(),
        exists: true,
    }))
}

/// Writes a complete helper output beside its destination and publishes it
/// without replacing anything that appeared after the user granted the path.
fn persist_new_file(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("cannot find the parent of {}", target.display()))?;
    let mut temporary = tempfile::Builder::new()
        .prefix(".hiewbie-hem-")
        .tempfile_in(parent)
        .map_err(|error| format!("cannot stage {}: {error}", target.display()))?;
    temporary
        .write_all(bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|error| format!("cannot finish {}: {error}", target.display()))?;
    temporary
        .persist_noclobber(target)
        .map(drop)
        .map_err(|error| format!("cannot create {}: {}", target.display(), error.error))
}

/// Reject an unavailable or repeated destination before publishing any output.
/// The final create remains no-clobber if another process races the preflight.
fn persist_file_outputs(outputs: &[(PathBuf, Vec<u8>)]) -> Result<(), String> {
    let mut targets = BTreeSet::new();
    for (target, _) in outputs {
        if !targets.insert(target) {
            return Err(format!(
                "the portable helper repeated output {}",
                target.display()
            ));
        }
        match std::fs::symlink_metadata(target) {
            Ok(_) => {
                return Err(format!(
                    "cannot create {}: already exists",
                    target.display()
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("cannot inspect {}: {error}", target.display())),
        }
    }
    for (target, bytes) in outputs {
        persist_new_file(target, bytes)?;
    }
    Ok(())
}

fn sibling_output_target(document: &str, name: &str) -> Result<PathBuf, String> {
    let document = std::path::absolute(document)
        .map_err(|error| format!("cannot resolve the open document: {error}"))?;
    let parent = document
        .parent()
        .ok_or_else(|| "the open document has no parent directory".to_owned())?;
    if hiewbie_hem::portable::safe_output_leaf(name) {
        return Ok(parent.join(name));
    }
    let source = document
        .to_str()
        .ok_or_else(|| "the open document path is not UTF-8".to_owned())?;
    let suffix = name
        .strip_prefix(source)
        .and_then(|rest| rest.strip_prefix('.'));
    if let Some(suffix) = suffix.filter(|suffix| hiewbie_hem::portable::safe_output_leaf(suffix)) {
        let file_name = document
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| "the open document has no file name".to_owned())?;
        return Ok(parent.join(format!("{file_name}.{suffix}")));
    }
    Err(format!(
        "the portable helper returned an unsafe output name {name}"
    ))
}

impl Drop for Session {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.stop();
        }
    }
}

/// The state flags of the editor, as a module's registration compares them.
pub(crate) fn state_flags<S: ByteSource>(editor: &Editor<S>) -> u32 {
    use hiewbie_core::formats::BinaryFormat;
    let mode = match editor.mode() {
        ViewMode::Text => abi::flag::TEXT,
        ViewMode::Hex => abi::flag::HEX,
        ViewMode::Code => abi::flag::CODE,
    };
    let file = match editor.executable().map(|image| image.format) {
        Some(BinaryFormat::Pe32) => abi::flag::PE,
        Some(BinaryFormat::Pe64) => abi::flag::PE64,
        Some(BinaryFormat::Ne) => abi::flag::NE,
        Some(BinaryFormat::Le) => abi::flag::LE,
        Some(BinaryFormat::Lx) => abi::flag::LX,
        Some(BinaryFormat::Elf32) => abi::flag::ELF,
        Some(BinaryFormat::Elf64) => abi::flag::ELF64,
        Some(BinaryFormat::MachO32) => abi::flag::MACHO,
        Some(BinaryFormat::MachO64) => abi::flag::MACHO64,
        Some(BinaryFormat::Te32) => abi::flag::TE,
        Some(BinaryFormat::Te64) => abi::flag::TE64,
        _ => abi::flag::FILE,
    };
    let block = if editor
        .block_selection()
        .is_some_and(|block| block.range.len > 0)
    {
        abi::flag::MARKED_BLOCK
    } else {
        0
    };
    mode | file | block
}

/// Why a module does not run in the state `current`, as the F11 menu of
/// HIEW leaves it out there.
pub(crate) fn inactive_reason(wanted: u32, current: u32) -> Option<String> {
    if abi::active(wanted, current) {
        return None;
    }
    let mode = ["text", "hex", "code"]
        .iter()
        .zip([abi::flag::TEXT, abi::flag::HEX, abi::flag::CODE])
        .filter(|&(_, bit)| wanted & bit != 0)
        .map(|(name, _)| *name)
        .collect::<Vec<_>>();
    Some(if wanted & abi::flag::MODE_MASK & current == 0 {
        format!("the module runs only in {} mode", mode.join(" or "))
    } else if !abi::supports_file_kind(wanted, current) {
        "the module does not support this kind of file".into()
    } else {
        "the module needs a marked block".into()
    })
}

/// A short hash of the path, which changes when another file is open.
pub(crate) fn path_hash(path: &str) -> u32 {
    // FNV-1a: modules compare it, nothing depends on its distribution.
    path.bytes().fold(0x811C_9DC5, |hash: u32, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

/// One write the module made, in the order it made it.
struct Staged {
    offset: u64,
    bytes: Vec<u8>,
}

/// Problems found during a run. A module may call an unsupported service
/// thousands of times, so a repeated note is counted, not repeated.
#[derive(Default)]
pub(crate) struct Notes(Vec<(String, u32)>);

impl Notes {
    pub(crate) fn push(&mut self, note: impl Into<String>) {
        let note = note.into();
        match self.0.iter_mut().find(|(text, _)| *text == note) {
            Some((_, count)) => *count = count.saturating_add(1),
            None => self.0.push((note, 1)),
        }
    }

    /// One line per note, with the number of times it happened.
    pub(crate) fn lines(&self) -> Vec<String> {
        self.0
            .iter()
            .map(|(text, count)| match count {
                1 => text.clone(),
                count => format!("{text} ({count} times)"),
            })
            .collect()
    }
}

/// The last pattern of the find service, for a search that continues.
struct LastFind {
    flags: i32,
    data: Vec<u8>,
    mask: Option<Vec<u8>>,
    found: u64,
}

/// What one invocation did to the document, kept until it returns.
pub(crate) struct Gateway {
    path: String,
    revision: Option<DocumentRevision>,
    writable: bool,
    staged: Vec<Staged>,
    staged_bytes: u64,
    document_output: Option<Vec<u8>>,
    /// What the module set with SetErrorMsg.
    pub(crate) error: Option<String>,
    /// Problems the helper or this gateway found in the module's calls.
    pub(crate) notes: Notes,
    last_find: Option<LastFind>,
    /// The names, comments and colors the module proposes.
    pub(crate) labels: Labels,
}

/// Returns how a gateway call that needs the user is answered.
pub(crate) enum Served {
    Reply(Reply),
    /// The frontend answers.
    User(Request),
}

impl Gateway {
    pub(crate) fn new<S: ByteSource>(editor: &mut Editor<S>, path: &str) -> Self {
        Self {
            path: path.to_owned(),
            revision: editor.document().revision().ok(),
            writable: false,
            staged: Vec::new(),
            staged_bytes: 0,
            document_output: None,
            error: None,
            notes: Notes::default(),
            last_find: None,
            labels: Labels::default(),
        }
    }

    /// Reads the logical document with what the module wrote so far.
    fn read<S: ByteSource>(
        &self,
        editor: &mut Editor<S>,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>, Error> {
        let mut bytes = read_document(editor, offset, length)?;
        let end = offset + bytes.len() as u64;
        for write in &self.staged {
            let write_end = write.offset + write.bytes.len() as u64;
            let start = write.offset.max(offset);
            let stop = write_end.min(end);
            if start < stop {
                let source = (start - write.offset) as usize..(stop - write.offset) as usize;
                let target = (start - offset) as usize;
                bytes[target..target + source.len()].copy_from_slice(&write.bytes[source]);
            }
        }
        Ok(bytes)
    }

    /// Answers a call from the document, or passes it to the frontend.
    pub(crate) fn serve<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        request: Request,
    ) -> Served {
        let reply = match request {
            Request::GetData => Reply::Data {
                path: self.path.clone(),
                length: editor.document().len(),
                cursor: editor.cursor().get(),
                block: editor
                    .block_selection()
                    .filter(|block| block.range.len > 0)
                    .map(|block| {
                        let first = block.range.offset.get();
                        (first, first + block.range.len - 1)
                    }),
            },
            Request::OpenForWrite if editor.is_read_only() => Reply::Status(status::READ_ONLY),
            Request::OpenForWrite => {
                self.writable = true;
                Reply::Status(status::OK)
            }
            Request::Read { offset, length } => {
                match self.read(editor, offset, length.min(wire::CHUNK as u32) as usize) {
                    Ok(bytes) => Reply::Read {
                        status: bytes.len() as i32,
                        bytes,
                    },
                    Err(error) => {
                        self.notes.push(format!("FileRead failed: {error}"));
                        Reply::Status(status::ERROR)
                    }
                }
            }
            Request::Write { offset, bytes } => self.write(editor, offset, bytes),
            Request::SetError { text } => {
                self.error = Some(text);
                Reply::Status(status::ERROR)
            }
            Request::MarkBlock { start, end } => mark_block(editor, start, end),
            // HIEW answers an address it cannot map with the offset -1 and
            // a status of 0, not an error.
            Request::GlobalToLocal { offset } => Reply::Offset {
                status: status::OK,
                offset: file_to_local(editor, offset).unwrap_or(abi::OFFSET_NOT_FOUND),
            },
            Request::LocalToGlobal { offset } => Reply::Offset {
                status: status::OK,
                offset: local_to_file(editor, offset).unwrap_or(abi::OFFSET_NOT_FOUND),
            },
            Request::Find {
                flags,
                offset,
                data,
                mask,
            } => self.find(editor, flags, offset, data, mask),
            Request::Names {
                function,
                offset,
                comment,
                name,
                ..
            } => self.names(editor, function, offset, comment, &name),
            Request::ColorMarker {
                offset,
                length,
                color,
            } => {
                let length_of_file = editor.document().len();
                let result = self.labels.color(offset, length, color, length_of_file);
                for refused in std::mem::take(&mut self.labels.refused) {
                    self.notes.push(format!("ColorMarker: {refused}"));
                }
                Reply::Status(result)
            }
            request => return Served::User(request),
        };
        Served::Reply(reply)
    }

    fn names<S: ByteSource>(
        &mut self,
        editor: &Editor<S>,
        function: i32,
        offset: u64,
        comment: bool,
        name: &str,
    ) -> Reply {
        let local = matches!(
            function,
            names::ADD_LOCAL | names::DELETE_LOCAL | names::GET_LOCAL
        );
        let file_offset = if local {
            local_to_file(editor, offset)
        } else {
            Some(offset)
        };
        let existing = Existing::from_values(
            editor
                .annotations()
                .entries()
                .iter()
                .filter(|entry| !entry.anchor.stale)
                .map(|entry| (entry.anchor.offset, &entry.value)),
        );
        let call = Call {
            function,
            offset: file_offset,
            local: local.then_some(offset),
            comment,
            text: name,
        };
        let answer = self
            .labels
            .names(&call, editor.document().len(), &existing, |offset| {
                file_to_local(editor, offset)
            });
        for refused in std::mem::take(&mut self.labels.refused) {
            self.notes.push(format!("Names: {refused}"));
        }
        let (offset, local) = answer.found.unwrap_or((abi::OFFSET_NOT_FOUND, false));
        Reply::Name {
            status: answer.status,
            name: answer.text,
            offset,
            local,
        }
    }

    fn write<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        offset: u64,
        bytes: Vec<u8>,
    ) -> Reply {
        if !self.writable || editor.is_read_only() {
            return Reply::Status(status::READ_ONLY);
        }
        let length = bytes.len() as u64;
        let fits = offset
            .checked_add(length)
            .is_some_and(|end| end <= editor.document().len());
        if !fits {
            self.notes
                .push("the module wrote past the end of the file; hiewbie keeps the file length");
            return Reply::Status(status::ERROR);
        }
        if self.staged_bytes + length > MAX_STAGED_BYTES {
            self.notes.push(format!(
                "the module wrote more than {} MiB in one run",
                MAX_STAGED_BYTES >> 20
            ));
            return Reply::Status(status::ERROR);
        }
        if !bytes.is_empty() {
            self.staged_bytes += length;
            self.staged.push(Staged { offset, bytes });
        }
        // The module expects zero for a write that succeeded.
        Reply::Status(status::OK)
    }

    fn find<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        flags: i32,
        offset: u64,
        data: Vec<u8>,
        mask: Option<Vec<u8>>,
    ) -> Reply {
        let (flags, data, mask, from) = if flags & find::NEXT != 0 && data.is_empty() {
            let Some(last) = &self.last_find else {
                return not_found();
            };
            let from = if last.flags & find::BACKWARD != 0 {
                match last.found.checked_sub(1) {
                    Some(from) => from,
                    None => return not_found(),
                }
            } else {
                last.found + 1
            };
            (last.flags, last.data.clone(), last.mask.clone(), from)
        } else {
            (flags, data, mask, offset)
        };
        if data.is_empty() || mask.as_ref().is_some_and(|mask| mask.len() != data.len()) {
            return Reply::Offset {
                status: status::PARAMETER_INVALID,
                offset: abi::OFFSET_NOT_FOUND,
            };
        }
        let (low, high) = match editor
            .block_selection()
            .filter(|_| flags & find::IN_BLOCK != 0)
        {
            Some(block) => (
                block.range.offset.get(),
                block.range.offset.get() + block.range.len,
            ),
            None => (0, editor.document().len()),
        };
        let found = match self.scan(editor, &data, mask.as_deref(), flags, from, (low, high)) {
            Ok(found) => found,
            Err(error) => {
                self.notes.push(format!("Find failed: {error}"));
                return not_found();
            }
        };
        match found {
            Some(found) => {
                self.last_find = Some(LastFind {
                    flags,
                    data,
                    mask,
                    found,
                });
                Reply::Offset {
                    status: status::OK,
                    offset: found,
                }
            }
            None => not_found(),
        }
    }

    fn scan<S: ByteSource>(
        &self,
        editor: &mut Editor<S>,
        data: &[u8],
        mask: Option<&[u8]>,
        flags: i32,
        from: u64,
        (low, high): (u64, u64),
    ) -> Result<Option<u64>, Error> {
        let exact = flags & find::CASE_SENSITIVE != 0;
        let matches = |window: &[u8]| {
            window
                .iter()
                .zip(data)
                .enumerate()
                .all(|(index, (&byte, &wanted))| {
                    let keep = mask.map_or(0xFF, |mask| mask[index]);
                    let (byte, wanted) = (byte & keep, wanted & keep);
                    byte == wanted || (!exact && byte.eq_ignore_ascii_case(&wanted))
                })
        };
        let width = data.len() as u64;
        if high < low + width {
            return Ok(None);
        }
        let last_start = high - width;
        let chunk = wire::CHUNK as u64;
        let mut examined = 0;
        if flags & find::BACKWARD == 0 {
            let mut start = from.max(low);
            while start <= last_start && examined < MAX_FIND_BYTES {
                let count = chunk.min(last_start - start + 1);
                let bytes = self.read(editor, start, (count + width - 1) as usize)?;
                if let Some(found) = bytes.windows(data.len()).position(matches) {
                    return Ok(Some(start + found as u64));
                }
                start += count;
                examined += count;
            }
        } else {
            let mut end = from.min(last_start) + 1;
            while end > low && examined < MAX_FIND_BYTES {
                let start = end.saturating_sub(chunk).max(low);
                let bytes = self.read(editor, start, (end - start + width - 1) as usize)?;
                if let Some(found) = bytes.windows(data.len()).rposition(matches) {
                    return Ok(Some(start + found as u64));
                }
                examined += end - start;
                end = start;
            }
        }
        Ok(None)
    }

    /// Whether the module wrote anything in this invocation.
    pub(crate) fn wrote(&self) -> bool {
        !self.staged.is_empty() || self.document_output.is_some()
    }

    /// Holds a completed write to the child's in-memory copy until review.
    pub(crate) fn stage_document_output<S: ByteSource>(
        &mut self,
        editor: &Editor<S>,
        bytes: Vec<u8>,
    ) -> Result<(), String> {
        if editor.is_read_only() {
            return Err("the module tried to change a read-only document".into());
        }
        if bytes.len() > wire::MAX_EXTERNAL_FILE_BYTES {
            return Err("the portable document output exceeds the grant limit".into());
        }
        if !self.staged.is_empty() || self.document_output.is_some() {
            return Err("the module mixed direct file changes with gateway writes".into());
        }
        self.document_output = Some(bytes);
        Ok(())
    }

    /// The writes as one proposed edit of the document the invocation read.
    pub(crate) fn proposal<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
    ) -> Result<Option<ProposedEdit>, String> {
        if let Some(after) = self.document_output.take() {
            let revision = self
                .revision
                .clone()
                .ok_or("the document changed while the module ran")?;
            let length = usize::try_from(editor.document().len())
                .map_err(|_| "the document length does not fit memory".to_owned())?;
            if length > wire::MAX_EXTERNAL_FILE_BYTES {
                return Err("the document now exceeds the portable grant limit".into());
            }
            let before = read_document(editor, 0, length).map_err(|error| error.to_string())?;
            if before.len() != length {
                return Err("cannot read the full document for direct-write review".into());
            }
            let prefix = before
                .iter()
                .zip(&after)
                .take_while(|(a, b)| a == b)
                .count();
            if prefix == before.len() && prefix == after.len() {
                self.notes
                    .push("the module wrote the bytes that were already there");
                return Ok(None);
            }
            let suffix = before[prefix..]
                .iter()
                .rev()
                .zip(after[prefix..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            return ProposedEdit::new(
                editor.document_mut(),
                FileOffset::new(0),
                revision,
                Vec::new(),
                Edited::Ranges(vec![LiteralReplacement {
                    offset: FileOffset::new(prefix as u64),
                    removed: (before.len() - prefix - suffix) as u64,
                    bytes: after[prefix..after.len() - suffix].to_vec(),
                }]),
            )
            .map_err(|error| error.to_string());
        }
        if self.staged.is_empty() {
            return Ok(None);
        }
        let revision = self
            .revision
            .clone()
            .ok_or("the document changed while the module ran")?;
        let mut spans: Vec<(u64, u64)> = self
            .staged
            .iter()
            .map(|write| (write.offset, write.offset + write.bytes.len() as u64))
            .collect();
        spans.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::new();
        for (start, end) in spans {
            match merged.last_mut() {
                // Close writes are diffed together, so that their changes
                // can share a range.
                Some(last) if start.saturating_sub(last.1) < DIFFERENCE_GAP as u64 => {
                    last.1 = last.1.max(end);
                }
                _ => merged.push((start, end)),
            }
        }
        // Modules often write back a whole header to change one field; the
        // review shows only the bytes that change.
        let mut ranges = Vec::new();
        for (start, end) in merged {
            let length = (end - start) as usize;
            let old = read_document(editor, start, length).map_err(|error| error.to_string())?;
            let new = self
                .read(editor, start, length)
                .map_err(|error| error.to_string())?;
            for run in differences(&old, &new) {
                ranges.push(LiteralReplacement {
                    offset: FileOffset::new(start + run.start as u64),
                    removed: run.len() as u64,
                    bytes: new[run].to_vec(),
                });
            }
        }
        if ranges.is_empty() {
            self.notes
                .push("the module wrote the bytes that were already there");
            return Ok(None);
        }
        ProposedEdit::new(
            editor.document_mut(),
            FileOffset::new(0),
            revision,
            Vec::new(),
            Edited::Ranges(ranges),
        )
        .map_err(|error| error.to_string())
    }
}

/// Reads the document without the module's writes, in the pieces the
/// document allows.
fn read_document<S: ByteSource>(
    editor: &mut Editor<S>,
    offset: u64,
    length: usize,
) -> Result<Vec<u8>, Error> {
    let total = editor.document().len();
    let available = total.saturating_sub(offset).min(length as u64) as usize;
    let mut bytes = vec![0; available];
    let mut done = 0;
    while done < available {
        let piece = (available - done).min(MAX_READ_BYTES);
        let read = editor.document_mut().read_at(
            FileOffset::new(offset + done as u64),
            &mut bytes[done..done + piece],
        )?;
        if read == 0 {
            break;
        }
        done += read;
    }
    bytes.truncate(done);
    Ok(bytes)
}

/// Unchanged bytes shorter than this between two changes stay inside one
/// range, so a review does not list every other byte separately.
const DIFFERENCE_GAP: usize = 16;

/// The runs of `new` that differ from `old`, as offsets into both.
fn differences(old: &[u8], new: &[u8]) -> Vec<std::ops::Range<usize>> {
    let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
    for (index, _) in old.iter().zip(new).enumerate().filter(|(_, (a, b))| a != b) {
        match runs.last_mut() {
            Some(run) if index - run.end < DIFFERENCE_GAP => run.end = index + 1,
            _ => runs.push(index..index + 1),
        }
    }
    runs
}

/// The file offset of a local address, as LocalToGlobal answers it. In an
/// executable with an image base, HIEW takes an address below the base as
/// relative to it, so a module can pass an RVA from a PE header as it is.
fn local_to_file<S: ByteSource>(editor: &Editor<S>, local: u64) -> Option<u64> {
    match editor.executable() {
        Some(image) => {
            let address = match image.image_base {
                Some(base) if local < base.get() => image.rva_to_va(Rva::new(local)).ok()?,
                _ => VirtualAddress::new(local),
            };
            image.va_to_file(address).ok().map(FileOffset::get)
        }
        None => (local <= editor.document().len()).then_some(local),
    }
}

/// The local address of a file offset, as GlobalToLocal answers it.
fn file_to_local<S: ByteSource>(editor: &Editor<S>, offset: u64) -> Option<u64> {
    match editor.executable() {
        Some(image) => image
            .file_view_va(FileOffset::new(offset))
            .ok()
            .map(VirtualAddress::get),
        None => (offset <= editor.document().len()).then_some(offset),
    }
}

fn not_found() -> Reply {
    Reply::Offset {
        status: status::ERROR,
        offset: abi::OFFSET_NOT_FOUND,
    }
}

fn mark_block<S: ByteSource>(editor: &mut Editor<S>, start: u64, end: u64) -> Reply {
    if start == abi::OFFSET_NOT_FOUND && end == abi::OFFSET_NOT_FOUND {
        return match editor.dispatch(Command::ClearBlock) {
            Ok(_) => Reply::Status(status::OK),
            Err(_) => Reply::Status(status::ERROR),
        };
    }
    let (first, last) = (start.min(end), start.max(end));
    if last >= editor.document().len() {
        return Reply::Status(status::ARGUMENT_INVALID);
    }
    let range = FileRange {
        offset: FileOffset::new(first),
        len: last - first + 1,
    };
    match editor.dispatch(Command::SelectFileBlock(range)) {
        Ok(_) => Reply::Status(status::OK),
        Err(_) => Reply::Status(status::ERROR),
    }
}

/// What the module asked for when it returned.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Returned {
    pub(crate) result: i32,
    pub(crate) actions: u32,
    pub(crate) offset: u64,
    pub(crate) mode: u8,
    /// The console functions the module hooked in the helper's imports.
    pub(crate) hooks: u32,
}

/// Turn a bounded Windows text clipboard payload into text for the editor.
/// Portable profiles currently qualify ASCII output for the byte-oriented
/// formats; Unicode payloads use CF_UNICODETEXT's UTF-16LE representation.
pub(crate) fn clipboard_text(format: u32, bytes: &[u8]) -> Result<String, String> {
    match format {
        1 | 7 => {
            let bytes = bytes.split(|byte| *byte == 0).next().unwrap_or_default();
            if !bytes.is_ascii() {
                return Err(format!(
                    "clipboard format {format} contains non-ASCII text that this portable profile cannot decode"
                ));
            }
            String::from_utf8(bytes.to_vec()).map_err(|_| "invalid clipboard text".into())
        }
        13 => {
            if !bytes.len().is_multiple_of(2) {
                return Err("CF_UNICODETEXT has an incomplete UTF-16 code unit".into());
            }
            let units = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .take_while(|unit| *unit != 0)
                .collect::<Vec<_>>();
            String::from_utf16(&units).map_err(|_| "CF_UNICODETEXT is not valid UTF-16".into())
        }
        _ => Err(format!("unsupported clipboard format {format}")),
    }
}

impl Returned {
    /// The view mode to switch to, when the module set one.
    pub(crate) fn mode(&self) -> Option<ViewMode> {
        if self.result < 0 || self.actions & action::SET_MODE == 0 {
            return None;
        }
        match self.mode {
            action::MODE_TEXT => Some(ViewMode::Text),
            action::MODE_HEX => Some(ViewMode::Hex),
            action::MODE_CODE => Some(ViewMode::Code),
            _ => None,
        }
    }

    /// The file offset to go to, when the module set one.
    pub(crate) fn offset(&self) -> Option<FileOffset> {
        (self.result >= 0 && self.actions & action::SET_OFFSET != 0)
            .then(|| FileOffset::new(self.offset))
    }

    /// Whether the module asked the host to read the file again, as a module
    /// that changed the file itself does.
    pub(crate) fn reload(&self) -> bool {
        self.result >= 0 && self.actions & action::RELOAD != 0
    }
}

/// Files up to this size are hashed for a [`FileStamp`]. A larger file is
/// watched for writes instead, where Windows grants the watch.
const HASHED_BYTES: u64 = 64 << 20;

/// The open file before a run: its length and modification time, and either
/// its SHA-256, for files up to [`HASHED_BYTES`], or a watch that sees any
/// write. A module is native code and can change the file itself; comparing
/// with the file after the run shows that it did. Length and time are not
/// enough: Windows does not update the modification time for writes through a
/// mapped view, which is how CheckSumAdjust writes.
#[derive(Debug)]
pub(crate) struct FileStamp {
    identity: Handle,
    len: u64,
    modified: Option<SystemTime>,
    digest: Option<[u8; 32]>,
    watch: Option<WriteWatch>,
}

/// What comparing a [`FileStamp`] with the file shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FileCheck {
    Unchanged,
    /// The length, the time or the hash differ, a handle wrote the file or
    /// mapped it for writing, or the file is gone.
    Changed,
    /// The file is too large to hash, Windows did not watch it, and its length
    /// and time are the same: its bytes may have changed.
    Unknown,
}

impl FileStamp {
    /// None when the path names no regular file, such as a device.
    pub(crate) fn read(path: &Path) -> Option<Self> {
        let identity = Handle::from_file(std::fs::File::open(path).ok()?).ok()?;
        let (len, modified) = file_times(path)?;
        let (digest, watch) = if len <= HASHED_BYTES {
            (Some(digest(path).ok()?), None)
        } else {
            (None, WriteWatch::start(path).ok())
        };
        Some(Self {
            identity,
            len,
            modified,
            digest,
            watch,
        })
    }

    /// Compares the file at `path` with this stamp.
    pub(crate) fn check(&self, path: &Path) -> FileCheck {
        let Ok(current) = std::fs::File::open(path).and_then(Handle::from_file) else {
            return FileCheck::Changed;
        };
        if current != self.identity {
            return FileCheck::Changed;
        }
        let Some((len, modified)) = file_times(path) else {
            return FileCheck::Changed;
        };
        let written = self.watch.as_ref().is_some_and(WriteWatch::written);
        if written || (len, modified) != (self.len, self.modified) {
            return FileCheck::Changed;
        }
        match self.digest {
            Some(before) if digest(path).ok() != Some(before) => FileCheck::Changed,
            Some(_) => FileCheck::Unchanged,
            None if self.watch.is_some() => FileCheck::Unchanged,
            None => FileCheck::Unknown,
        }
    }
}

/// Applies a portable guest's completed modification-time change only while
/// the granted document is still the file that the editor inspected.
pub(crate) fn apply_document_mtime(
    path: &Path,
    stamp: Option<&FileStamp>,
    modified_unix_nanos: i64,
) -> Result<(), String> {
    let stamp = stamp.ok_or("the open file has no verified revision")?;
    if stamp.check(path) != FileCheck::Unchanged {
        return Err("the open file changed before its time could be updated".into());
    }
    let duration = Duration::from_nanos(modified_unix_nanos.unsigned_abs());
    let modified = if modified_unix_nanos >= 0 {
        SystemTime::UNIX_EPOCH.checked_add(duration)
    } else {
        SystemTime::UNIX_EPOCH.checked_sub(duration)
    }
    .ok_or("the requested file time is out of range")?;
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(|error| format!("cannot open the file to update its time: {error}"))?;
    let current =
        Handle::from_file(file.try_clone().map_err(|error| {
            format!("cannot verify the file before updating its time: {error}")
        })?)
        .map_err(|error| format!("cannot verify the file before updating its time: {error}"))?;
    if current != stamp.identity {
        return Err("the open file was replaced before its time could be updated".into());
    }
    file.set_times(std::fs::FileTimes::new().set_modified(modified))
        .map_err(|error| format!("cannot update the file's modification time: {error}"))
}

impl FileCheck {
    /// What the end of a run does about the file on disk, given whether the
    /// module wrote through the gateway. Unless the file is unchanged, the
    /// editor reads it again and drops those writes, which describe the bytes
    /// before the change, or may.
    pub(crate) fn outcome(self, wrote: bool) -> Stale {
        let (note, dropped) = match self {
            Self::Unchanged => return Stale::default(),
            Self::Changed => (
                CHANGED_ON_DISK,
                "its writes were dropped, because they describe the file before that change",
            ),
            Self::Unknown => (
                UNVERIFIED_ON_DISK,
                "its writes were dropped, because they may describe the file before a change",
            ),
        };
        let mut notes = vec![note];
        if wrote {
            notes.push(dropped);
        }
        Stale { stale: true, notes }
    }
}

/// See [`FileCheck::outcome`].
#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Stale {
    pub(crate) stale: bool,
    pub(crate) notes: Vec<&'static str>,
}

/// The length and modification time of a regular file.
fn file_times(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    let metadata = std::fs::metadata(path).ok()?;
    metadata
        .is_file()
        .then(|| (metadata.len(), metadata.modified().ok()))
}

#[cfg(windows)]
use hiewbie_windows_metadata::WriteWatch;

/// Elsewhere no module runs natively, and nothing watches a file.
#[cfg(not(windows))]
#[derive(Debug)]
struct WriteWatch;

#[cfg(not(windows))]
impl WriteWatch {
    fn start(_path: &Path) -> io::Result<Self> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }

    fn written(&self) -> bool {
        true
    }
}

/// Reads at most [`HASHED_BYTES`] of a file in chunks and hashes them.
fn digest(path: &Path) -> io::Result<[u8; 32]> {
    use io::Read;
    use sha2::{Digest, Sha256};
    let file = std::fs::File::open(path)?;
    let mut limited = file.take(HASHED_BYTES + 1);
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; 64 * 1024];
    loop {
        let read = limited.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        hasher.update(&chunk[..read]);
    }
    Ok(hasher.finalize().into())
}

/// The note for a module that changed the open file on disk.
pub(crate) const CHANGED_ON_DISK: &str =
    "the module changed the file on disk itself, outside hiewbie's review";

/// The note for a file whose change on disk hiewbie cannot rule out.
pub(crate) const UNVERIFIED_ON_DISK: &str = "the file is larger than 64 MiB and Windows did not watch it for writes, so the module may have changed it on disk itself";

/// The message for a module result below zero.
pub(crate) fn failure(result: i32, error: Option<&str>) -> String {
    match error {
        Some(error) if !error.is_empty() => error.to_owned(),
        _ => match status::describe(result) {
            Some(reason) => format!("{reason} ({result})"),
            None => format!("the module returned {result}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::formats::FileRange;
    use hiewbie_core::{Command, MAX_READ_BYTES, MemorySource};
    use hiewbie_hem::abi::{find, names};
    use hiewbie_hem::wire::Request;

    #[test]
    fn a_portable_helper_always_gets_the_portable_policy_preamble() {
        assert!(is_portable_helper(Path::new(
            "hiewbie-hem-portable-host.exe"
        )));
        assert!(is_portable_helper(Path::new(
            "/package/hiewbie-hem-portable-host"
        )));
        assert!(!is_portable_helper(Path::new("hiewbie-hem-host.exe")));
    }

    #[test]
    fn portable_file_output_is_complete_and_never_replaces_a_racing_file() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("report.txt");

        persist_new_file(&target, b"complete report\r\n").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"complete report\r\n");

        let error = persist_new_file(&target, b"replacement").unwrap_err();
        assert!(error.contains("cannot create"), "{error}");
        assert_eq!(std::fs::read(&target).unwrap(), b"complete report\r\n");
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn derived_output_stays_beside_the_open_document() {
        let directory = tempfile::tempdir().unwrap();
        let document = directory.path().join("pe.exe");
        let target = sibling_output_target(document.to_str().unwrap(), "dosstub.bin").unwrap();
        assert_eq!(target, directory.path().join("dosstub.bin"));
        let map_name = format!("{}.pe", document.display());
        assert_eq!(
            sibling_output_target(document.to_str().unwrap(), &map_name).unwrap(),
            directory.path().join("pe.exe.pe")
        );
        for name in [
            "../escape.bin",
            "sub\\escape.bin",
            "C:escape.bin",
            "CON.txt",
        ] {
            assert!(sibling_output_target(document.to_str().unwrap(), name).is_err());
        }
        persist_new_file(&target, b"stub").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"stub");
        assert!(persist_new_file(&target, b"overwritten").is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"stub");
    }

    #[test]
    fn existing_later_output_prevents_publishing_earlier_outputs() {
        let directory = tempfile::tempdir().unwrap();
        let first = directory.path().join("dosstub.bin");
        let second = directory.path().join("section0.bin");
        std::fs::write(&second, b"existing").unwrap();
        let error = persist_file_outputs(&[
            (first.clone(), b"new stub".to_vec()),
            (second.clone(), b"new section".to_vec()),
        ])
        .unwrap_err();
        assert!(error.contains("already exists"), "{error}");
        assert!(!first.exists());
        assert_eq!(std::fs::read(second).unwrap(), b"existing");
    }

    #[cfg(unix)]
    #[test]
    fn canceling_a_loading_session_stops_the_child_without_waiting_for_it() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().unwrap();
        let helper = directory.path().join("slow-helper");
        let module = directory.path().join("module.hem");
        std::fs::write(&helper, "#!/bin/sh\nexec sleep 60\n").unwrap();
        let mut permissions = std::fs::metadata(&helper).unwrap().permissions();
        permissions.set_mode(0o700);
        std::fs::set_permissions(&helper, permissions).unwrap();
        std::fs::write(&module, b"fixture").unwrap();

        let loading =
            LoadingSession::start(&helper, &module, &[], &ResourcePolicy::default()).unwrap();
        assert_eq!(loading.stage(), "Starting the isolated helper");
        let started = Instant::now();
        loading.cancel();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "cancel waited for the helper instead of stopping it"
        );
    }

    fn editor(bytes: &[u8]) -> Editor<MemorySource> {
        Editor::new(
            hiewbie_core::Document::new(MemorySource::new(bytes.to_vec())),
            false,
        )
    }

    #[test]
    fn portable_document_grant_is_exact_writable_when_allowed_and_bounded() {
        let mut small = editor(b"document");
        small.dispatch(hiewbie_core::Command::BeginEdit).unwrap();
        small
            .dispatch(hiewbie_core::Command::WriteByte(b'D'))
            .unwrap();
        let grant = document_grant(&mut small, "C:\\work\\open.bin").unwrap();
        assert!(matches!(
            grant,
            DocumentGrant::Message(ToHelper::FileGrant {
                path,
                bytes,
                writable: true,
                exists: true,
            }) if path == "C:\\work\\open.bin" && bytes == b"Document"
        ));

        let mut read_only = Editor::new(
            hiewbie_core::Document::new(MemorySource::new(b"document".to_vec())),
            true,
        );
        assert!(matches!(
            document_grant(&mut read_only, "C:\\work\\open.bin").unwrap(),
            DocumentGrant::Message(ToHelper::FileGrant {
                writable: false,
                ..
            })
        ));

        let mut large = editor(&vec![0; wire::MAX_EXTERNAL_FILE_BYTES + 1]);
        assert!(matches!(
            document_grant(&mut large, "large.bin").unwrap(),
            DocumentGrant::Unavailable(note)
                if note.contains("portable direct-file snapshot limit")
        ));
    }

    #[test]
    fn a_portable_direct_truncate_is_reviewed_and_undoable() {
        let mut editor = editor(b"MZ-content-overlay");
        let mut gateway = Gateway::new(&mut editor, "open.exe");
        gateway
            .stage_document_output(&editor, b"MZ-content".to_vec())
            .unwrap();
        assert_eq!(editor.document().len(), 18);
        let proposal = gateway.proposal(&mut editor).unwrap().unwrap();
        assert_eq!(proposal.ranges(), 1);
        assert_eq!(proposal.length_change(), -8);
        editor.apply_extension_edit(&proposal).unwrap();
        assert_eq!(editor.document().len(), 10);
        let mut bytes = vec![0; 10];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, b"MZ-content");
        editor.dispatch(Command::Undo).unwrap();
        assert_eq!(editor.document().len(), 18);

        let mut read_only = Editor::new(
            hiewbie_core::Document::new(MemorySource::new(b"MZ-content-overlay".to_vec())),
            true,
        );
        let mut gateway = Gateway::new(&mut read_only, "open.exe");
        assert!(
            gateway
                .stage_document_output(&read_only, b"MZ-content".to_vec())
                .unwrap_err()
                .contains("read-only")
        );
        assert!(!gateway.wrote());
    }

    fn reply(served: Served) -> Reply {
        match served {
            Served::Reply(reply) => reply,
            Served::User(request) => panic!("{request:?} needs the user"),
        }
    }

    fn names(function: i32, offset: u64, comment: bool, name: &str) -> Request {
        Request::Names {
            function,
            offset,
            local: false,
            comment,
            name: name.to_owned(),
            capacity: 64,
        }
    }

    #[test]
    fn names_see_the_users_entries_and_keep_them() {
        use hiewbie_core::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};

        let mut editor = editor(&[0; 0x40]);
        editor
            .dispatch(hiewbie_core::Command::SetAnnotationText {
                kind: TextAnnotation::Name,
                domain: AnnotationDomain::File,
                text: AnnotationText::new("start").unwrap(),
                id: None,
            })
            .unwrap();
        let mut gateway = Gateway::new(&mut editor, "x");
        let get = reply(gateway.serve(&mut editor, names(names::GET_GLOBAL, 0, false, "")));
        assert!(matches!(get, Reply::Name { status: status::OK, ref name, .. } if name == "start"));
        let find = reply(gateway.serve(&mut editor, names(names::FIND_NAME, 0, false, "start")));
        assert!(matches!(
            find,
            Reply::Name {
                status: status::OK,
                offset: 0,
                local: false,
                ..
            }
        ));
        let delete = reply(gateway.serve(&mut editor, names(names::DELETE_GLOBAL, 0, false, "")));
        assert!(matches!(
            delete,
            Reply::Name {
                status: status::ERROR,
                ..
            }
        ));
        // A local address in a raw file is its offset; past the end is none.
        let add = Request::Names {
            function: names::ADD_LOCAL,
            offset: 0x40,
            local: true,
            comment: false,
            name: "end".into(),
            capacity: 0,
        };
        let add = reply(gateway.serve(&mut editor, add));
        assert!(matches!(
            add,
            Reply::Name {
                status: status::ERROR,
                ..
            }
        ));
        let colored = reply(gateway.serve(
            &mut editor,
            Request::ColorMarker {
                offset: 4,
                length: 4,
                color: 0x2F,
            },
        ));
        assert!(matches!(colored, Reply::Status(status::OK)));
        assert_eq!(gateway.notes.lines(), ["Names: kept your name at 0"]);
        assert_eq!(gateway.labels.colors.len(), 1);
        assert!(gateway.labels.labels.is_empty());
        assert_eq!(editor.annotations().entries().len(), 1);
    }

    #[test]
    fn reads_see_earlier_writes_and_the_writes_become_one_proposal() {
        let mut editor = editor(b"0123456789");
        let mut gateway = Gateway::new(&mut editor, "C:\\x.bin");
        assert_eq!(
            reply(gateway.serve(
                &mut editor,
                Request::Write {
                    offset: 2,
                    bytes: b"ab".to_vec(),
                }
            )),
            Reply::Status(status::READ_ONLY)
        );
        assert_eq!(
            reply(gateway.serve(&mut editor, Request::OpenForWrite)),
            Reply::Status(status::OK)
        );
        for (offset, bytes) in [(2, b"ab".to_vec()), (3, b"XY".to_vec()), (8, b"z".to_vec())] {
            assert_eq!(
                reply(gateway.serve(&mut editor, Request::Write { offset, bytes })),
                Reply::Status(status::OK)
            );
        }
        assert_eq!(
            reply(gateway.serve(
                &mut editor,
                Request::Read {
                    offset: 1,
                    length: 100,
                }
            )),
            Reply::Read {
                status: 9,
                bytes: b"1aXY567z9".to_vec(),
            }
        );
        // Nothing changed in the editor yet.
        let mut original = [0; 10];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut original)
            .unwrap();
        assert_eq!(&original, b"0123456789");
        let proposal = gateway.proposal(&mut editor).unwrap().unwrap();
        // Changes 2..5 and 8 are close enough to review as one range.
        assert_eq!(proposal.ranges(), 1);
        assert_eq!(proposal.length_change(), 0);
        editor.apply_extension_edit(&proposal).unwrap();
        let mut edited = [0; 10];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut edited)
            .unwrap();
        assert_eq!(&edited, b"01aXY567z9");
        // One undo step restores the file.
        editor.dispatch(Command::Undo).unwrap();
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut edited)
            .unwrap();
        assert_eq!(&edited, b"0123456789");
    }

    /// Writes `byte` at `offset` and puts the modification time back, as a
    /// write through a mapped view leaves it.
    fn write_keeping_the_time(path: &Path, offset: u64, byte: u8) {
        use std::io::{Seek, SeekFrom, Write};
        let modified = std::fs::metadata(path).unwrap().modified().unwrap();
        let mut file = std::fs::File::options().write(true).open(path).unwrap();
        file.seek(SeekFrom::Start(offset)).unwrap();
        file.write_all(&[byte]).unwrap();
        file.set_modified(modified).unwrap();
    }

    #[test]
    fn a_stamp_sees_a_change_that_keeps_the_length_and_the_time() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("open.bin");
        std::fs::write(&path, b"0123456789abcdef").unwrap();
        let stamp = FileStamp::read(&path).unwrap();
        assert_eq!(stamp.check(&path), FileCheck::Unchanged);
        write_keeping_the_time(&path, 0, b'x');
        assert_eq!(stamp.check(&path), FileCheck::Changed);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(stamp.check(&path), FileCheck::Changed);
        assert!(FileStamp::read(directory.path()).is_none());
    }

    #[test]
    fn a_portable_file_time_updates_metadata_only_after_revision_check() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("open.bin");
        std::fs::write(&path, b"unchanged bytes").unwrap();
        let stamp = FileStamp::read(&path).unwrap();
        let requested = 1_700_000_000_000_000_000;
        apply_document_mtime(&path, Some(&stamp), requested).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"unchanged bytes");
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            SystemTime::UNIX_EPOCH + Duration::from_nanos(requested as u64)
        );

        let current = FileStamp::read(&path).unwrap();
        std::fs::write(&path, b"racing writer").unwrap();
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert!(apply_document_mtime(&path, Some(&current), 1).is_err());
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            before
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_replacement_with_the_same_bytes_and_time_cannot_receive_metadata() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("open.bin");
        std::fs::write(&path, b"identical").unwrap();
        let stamp = FileStamp::read(&path).unwrap();
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        let replacement = directory.path().join("replacement.bin");
        std::fs::write(&replacement, b"identical").unwrap();
        std::fs::File::open(&replacement)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        std::fs::rename(&replacement, &path).unwrap();
        assert_eq!(stamp.check(&path), FileCheck::Changed);
        assert!(apply_document_mtime(&path, Some(&stamp), 1).is_err());
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            modified
        );
    }

    #[test]
    fn a_change_or_an_unknown_file_drops_the_writes_and_reads_the_file_again() {
        assert_eq!(FileCheck::Unchanged.outcome(true), Stale::default());
        let changed = FileCheck::Changed.outcome(true);
        assert!(changed.stale);
        assert_eq!(changed.notes[0], CHANGED_ON_DISK);
        assert!(changed.notes[1].contains("describe the file before that change"));
        let unknown = FileCheck::Unknown.outcome(true);
        assert!(unknown.stale);
        assert_eq!(unknown.notes[0], UNVERIFIED_ON_DISK);
        assert!(unknown.notes[1].contains("may describe"));
        // Without writes there is nothing to drop.
        assert_eq!(
            FileCheck::Unknown.outcome(false).notes,
            [UNVERIFIED_ON_DISK]
        );
    }

    #[test]
    fn a_large_file_is_watched_on_windows_and_unknown_elsewhere() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("large.bin");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(HASHED_BYTES + 1).unwrap();
        drop(file);
        // The editor keeps its own handle open during a run.
        let _editor = std::fs::File::open(&path).unwrap();
        let stamp = FileStamp::read(&path).unwrap();
        assert!(stamp.digest.is_none());
        let quiet = if cfg!(windows) {
            assert!(stamp.watch.is_some());
            FileCheck::Unchanged
        } else {
            FileCheck::Unknown
        };
        // Reading does not count as a change.
        assert_eq!(std::fs::read(&path).unwrap().len() as u64, HASHED_BYTES + 1);
        assert_eq!(stamp.check(&path), quiet);
        // Past the hashed part, with the time put back, only the watch sees it.
        write_keeping_the_time(&path, HASHED_BYTES, 0x5A);
        let changed = if cfg!(windows) {
            FileCheck::Changed
        } else {
            FileCheck::Unknown
        };
        assert_eq!(stamp.check(&path), changed);
        // Another length always shows.
        let stamp = FileStamp::read(&path).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(HASHED_BYTES + 2)
            .unwrap();
        assert_eq!(stamp.check(&path), FileCheck::Changed);
    }

    #[test]
    fn writes_outside_the_file_or_to_a_read_only_file_fail() {
        let mut editor = editor(b"0123");
        let mut gateway = Gateway::new(&mut editor, "x");
        reply(gateway.serve(&mut editor, Request::OpenForWrite));
        assert_eq!(
            reply(gateway.serve(
                &mut editor,
                Request::Write {
                    offset: 3,
                    bytes: b"ab".to_vec(),
                }
            )),
            Reply::Status(status::ERROR)
        );
        assert!(!gateway.wrote());
        assert_eq!(gateway.notes.lines().len(), 1);
        let mut read_only = Editor::new(
            hiewbie_core::Document::new(MemorySource::new(b"0123".to_vec())),
            true,
        );
        let mut gateway = Gateway::new(&mut read_only, "x");
        assert_eq!(
            reply(gateway.serve(&mut read_only, Request::OpenForWrite)),
            Reply::Status(status::READ_ONLY)
        );
    }

    /// A PE32 file: headers in 0x200 bytes, then one section of 0x200 bytes
    /// at RVA 0x1000 with a virtual size of 0x10, image base 0x400000.
    fn pe_file() -> Vec<u8> {
        let mut bytes = vec![0u8; 0x400];
        let mut put = |at: usize, value: &[u8]| bytes[at..at + value.len()].copy_from_slice(value);
        put(0, b"MZ");
        put(0x3C, &0x40u32.to_le_bytes());
        put(0x40, b"PE\0\0");
        put(0x44, &0x014Cu16.to_le_bytes());
        put(0x46, &1u16.to_le_bytes());
        put(0x54, &0xE0u16.to_le_bytes());
        put(0x56, &0x0102u16.to_le_bytes());
        let optional = 0x58;
        for (at, value) in [
            (0, 0x010B),
            (4, 0x200),
            (16, 0x1000),
            (20, 0x1000),
            (28, 0x0040_0000),
            (32, 0x1000),
            (36, 0x200),
            (40, 4),
            (48, 4),
            (56, 0x2000),
            (60, 0x200),
            (92, 16),
        ] {
            put(optional + at, &u32::to_le_bytes(value));
        }
        put(optional + 68, &3u16.to_le_bytes());
        let section = optional + 0xE0;
        put(section, b".text\0\0\0");
        for (at, value) in [
            (8, 0x10),
            (12, 0x1000),
            (16, 0x200),
            (20, 0x200),
            (36, 0x6000_0020),
        ] {
            put(section + at, &u32::to_le_bytes(value));
        }
        bytes
    }

    fn offset_reply(served: Served) -> (i32, u64) {
        match reply(served) {
            Reply::Offset { status, offset } => (status, offset),
            other => panic!("{other:?}"),
        }
    }

    // HIEW 8.63 answers Local2Global for an RVA as for the virtual address,
    // and an address it cannot map with the offset -1 and status 0. PE_HINTS
    // passes the RVA of the import directory and stops on an error.
    #[test]
    fn local_addresses_below_the_image_base_are_relative_to_it() {
        let mut editor = editor(&pe_file());
        editor.refresh_analysis();
        assert!(editor.executable().is_some());
        let mut gateway = Gateway::new(&mut editor, "C:\\a.exe");
        let mut local =
            |offset| offset_reply(gateway.serve(&mut editor, Request::LocalToGlobal { offset }));
        assert_eq!(local(0x0040_1004), (status::OK, 0x204));
        assert_eq!(local(0x1004), (status::OK, 0x204));
        assert_eq!(local(0x0040_0010), (status::OK, 0x10));
        assert_eq!(local(0x10), (status::OK, 0x10));
        for unmapped in [0x9000, 0x0040_9000, 0x003F_F000, 0x1FFF] {
            assert_eq!(
                local(unmapped),
                (status::OK, abi::OFFSET_NOT_FOUND),
                "{unmapped:X}"
            );
        }
        let mut global =
            |offset| offset_reply(gateway.serve(&mut editor, Request::GlobalToLocal { offset }));
        assert_eq!(global(0x204), (status::OK, 0x0040_1004));
        assert_eq!(global(0x10), (status::OK, 0x0040_0010));
        assert_eq!(global(0x400), (status::OK, abi::OFFSET_NOT_FOUND));
    }

    #[test]
    fn a_raw_file_maps_local_to_global_one_to_one_within_its_length() {
        let mut editor = editor(&[0; 0x40]);
        let mut gateway = Gateway::new(&mut editor, "C:\\a.bin");
        for request in [
            Request::LocalToGlobal { offset: 0x20 },
            Request::GlobalToLocal { offset: 0x20 },
        ] {
            assert_eq!(
                offset_reply(gateway.serve(&mut editor, request)),
                (status::OK, 0x20)
            );
        }
        let beyond = Request::LocalToGlobal { offset: 0x41 };
        assert_eq!(
            offset_reply(gateway.serve(&mut editor, beyond)),
            (status::OK, abi::OFFSET_NOT_FOUND)
        );
    }

    #[test]
    fn get_data_reports_the_block_as_first_and_last_offset() {
        let mut editor = editor(&[0; 64]);
        editor
            .dispatch(Command::SelectFileBlock(FileRange {
                offset: FileOffset::new(0x10),
                len: 0x10,
            }))
            .unwrap();
        let mut gateway = Gateway::new(&mut editor, "C:\\a.exe");
        let Reply::Data {
            path,
            length,
            block,
            ..
        } = reply(gateway.serve(&mut editor, Request::GetData))
        else {
            panic!("data");
        };
        assert_eq!(
            (path.as_str(), length, block),
            ("C:\\a.exe", 64, Some((0x10, 0x1F)))
        );
        assert_ne!(state_flags(&editor) & abi::flag::MARKED_BLOCK, 0);
        assert_eq!(
            reply(gateway.serve(
                &mut editor,
                Request::MarkBlock {
                    start: abi::OFFSET_NOT_FOUND,
                    end: abi::OFFSET_NOT_FOUND,
                }
            )),
            Reply::Status(status::OK)
        );
        assert_eq!(state_flags(&editor) & abi::flag::MARKED_BLOCK, 0);
    }

    #[test]
    fn find_continues_masks_and_ignores_case_unless_asked() {
        let mut editor = editor(b"xxABxxabxxAc");
        let mut gateway = Gateway::new(&mut editor, "x");
        let found = |gateway: &mut Gateway, editor: &mut Editor<MemorySource>, request| match reply(
            gateway.serve(editor, request),
        ) {
            Reply::Offset { offset, .. } => offset,
            other => panic!("{other:?}"),
        };
        let request = |flags, offset| Request::Find {
            flags,
            offset,
            data: b"ab".to_vec(),
            mask: None,
        };
        assert_eq!(found(&mut gateway, &mut editor, request(0, 0)), 2);
        let next = Request::Find {
            flags: find::NEXT,
            offset: 0,
            data: Vec::new(),
            mask: None,
        };
        assert_eq!(found(&mut gateway, &mut editor, next.clone()), 6);
        assert_eq!(
            found(&mut gateway, &mut editor, next),
            abi::OFFSET_NOT_FOUND
        );
        assert_eq!(
            found(&mut gateway, &mut editor, request(find::CASE_SENSITIVE, 0)),
            6
        );
        assert_eq!(
            found(&mut gateway, &mut editor, request(find::BACKWARD, 11)),
            6
        );
        let masked = Request::Find {
            flags: find::USE_MASK | find::CASE_SENSITIVE,
            offset: 7,
            data: b"A?".to_vec(),
            mask: Some(vec![0xFF, 0]),
        };
        assert_eq!(found(&mut gateway, &mut editor, masked), 10);
    }

    #[test]
    fn user_requests_go_to_the_frontend() {
        let mut editor = editor(b"0");
        let mut gateway = Gateway::new(&mut editor, "x");
        assert!(matches!(
            gateway.serve(
                &mut editor,
                Request::Message {
                    title: String::new(),
                    text: "Do it?".into(),
                }
            ),
            Served::User(Request::Message { .. })
        ));
        assert_eq!(
            reply(gateway.serve(
                &mut editor,
                Request::SetError {
                    text: "Block too big".into(),
                }
            )),
            Reply::Status(status::ERROR)
        );
        assert_eq!(gateway.error.as_deref(), Some("Block too big"));
    }

    #[test]
    fn return_actions_apply_only_after_success() {
        let returned = Returned {
            result: 0,
            actions: action::SET_OFFSET | action::SET_MODE,
            offset: 0x40,
            mode: action::MODE_CODE,
            hooks: 0,
        };
        assert_eq!(returned.offset(), Some(FileOffset::new(0x40)));
        assert_eq!(returned.mode(), Some(ViewMode::Code));
        let failed = Returned {
            result: -1,
            ..returned
        };
        assert_eq!((failed.offset(), failed.mode()), (None, None));
        assert_eq!(failure(-17, None), "the file is read-only (-17)");
        assert_eq!(failure(-1, Some("Block too big")), "Block too big");
    }

    #[test]
    fn inactive_modules_name_what_they_need() {
        use abi::flag::{CODE, FILE, HEX, MARKED_BLOCK, PE, TEXT};
        // XorBlock: hex or code mode, any file, a marked block.
        let xor = 0x8000_1FDE;
        assert_eq!(inactive_reason(xor, HEX | FILE | MARKED_BLOCK), None);
        assert_eq!(
            inactive_reason(xor, HEX | FILE).as_deref(),
            Some("the module needs a marked block")
        );
        assert_eq!(
            inactive_reason(xor, TEXT | FILE | MARKED_BLOCK).as_deref(),
            Some("the module runs only in hex or code mode")
        );
        assert_eq!(
            inactive_reason(HEX | CODE | PE, HEX | FILE).as_deref(),
            Some("the module does not support this kind of file")
        );
        let all_sdk_050 = HEX | 0x0000_ffd8;
        assert_eq!(inactive_reason(all_sdk_050, HEX | abi::flag::TE64), None);
        assert_eq!(
            inactive_reason(all_sdk_050 | MARKED_BLOCK, HEX | abi::flag::TE64).as_deref(),
            Some("the module needs a marked block")
        );
    }

    #[test]
    fn proposals_keep_only_changed_bytes_and_reads_cross_the_document_limit() {
        let size = 3 * MAX_READ_BYTES + 7;
        let original: Vec<u8> = (0..size).map(|index| index as u8).collect();
        let mut editor = editor(&original);
        let mut gateway = Gateway::new(&mut editor, "x");
        let Reply::Read { status, bytes } = reply(gateway.serve(
            &mut editor,
            Request::Read {
                offset: 5,
                length: size as u32,
            },
        )) else {
            panic!("read");
        };
        assert_eq!((status as usize, &bytes[..]), (size - 5, &original[5..]));
        reply(gateway.serve(&mut editor, Request::OpenForWrite));
        // A header written back with one field changed.
        let mut header = original[0x78..0x170].to_vec();
        header[0x28..0x2B].copy_from_slice(&[0, 0x11, 0]);
        reply(gateway.serve(
            &mut editor,
            Request::Write {
                offset: 0x78,
                bytes: header,
            },
        ));
        let mut far = original[0x20000..0x20100].to_vec();
        far[0x80] ^= 0xFF;
        far[0xB0] ^= 0xFF;
        reply(gateway.serve(
            &mut editor,
            Request::Write {
                offset: 0x20000,
                bytes: far,
            },
        ));
        let proposal = gateway.proposal(&mut editor).unwrap().unwrap();
        assert_eq!(proposal.ranges(), 3);
        assert_eq!(proposal.changed_bytes(), 5);
        let mut unchanged = Gateway::new(&mut editor, "x");
        reply(unchanged.serve(&mut editor, Request::OpenForWrite));
        reply(unchanged.serve(
            &mut editor,
            Request::Write {
                offset: 0x78,
                bytes: original[0x78..0x170].to_vec(),
            },
        ));
        assert!(unchanged.proposal(&mut editor).unwrap().is_none());
        assert_eq!(unchanged.notes.lines().len(), 1);
    }

    #[test]
    fn repeated_notes_are_counted() {
        let mut notes = Notes::default();
        for _ in 0..3 {
            notes.push("the module used the Names service");
        }
        notes.push("unload: gone");
        assert_eq!(
            notes.lines(),
            [
                "the module used the Names service (3 times)",
                "unload: gone"
            ]
        );
    }

    #[test]
    fn portable_clipboard_text_is_bounded_to_qualified_encodings() {
        assert_eq!(
            clipboard_text(7, b"unsigned char x[] = { 0x00 };\0junk"),
            Ok("unsigned char x[] = { 0x00 };".into())
        );
        assert_eq!(
            clipboard_text(13, &[b'A', 0, 0xA9, 0x03, 0, 0]),
            Ok("AΩ".into())
        );
        assert!(clipboard_text(7, &[0x80, 0]).is_err());
        assert!(clipboard_text(99, b"x\0").is_err());
    }
}
