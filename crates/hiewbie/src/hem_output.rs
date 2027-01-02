//! Run one original HEM module on a file without a terminal.
//!
//! On Windows x64 the module runs as native code in the 32-bit helper. Other
//! native hosts use the restricted portable interpreter in a child process.
//! Its questions take the answers given on the command line in order. What it
//! writes leaves the process only as a new file named with
//! `--extension-copy`; the input file is never written.

use std::io::{self, Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use hiewbie::file::{FileSource, SaveJob};
use hiewbie_core::{Command, Document, Editor, FileOffset};
use hiewbie_hem::abi::{self, Invocation, Modifiers, status};
use hiewbie_hem::portable::{self, ResourcePolicy};
use hiewbie_hem::qualification::Qualification;
use hiewbie_hem::wire::{FromHelper, KeyRecord, Keys, MAX_CONSOLE_KEYS, Reply, Request as Asked};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::hem_run::{self, Event, Gateway, Returned, Served, Session};

const SCHEMA_VERSION: u32 = 3;

/// The longest a module may run without a message before it is stopped.
pub(super) const QUIET_TIME: Duration = Duration::from_secs(120);

/// The longest quiet time `--hem-timeout` accepts.
pub(super) const MAX_QUIET_SECONDS: u64 = 3600;

/// Why the run ended when the module stopped answering.
fn stopped(quiet: Duration) -> String {
    format!(
        "the module did not answer for {} seconds and was stopped",
        quiet.as_secs()
    )
}

/// What `--run-hem` and the options that belong to it ask for.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Request {
    pub(super) module: PathBuf,
    pub(super) block: Option<Range<FileOffset>>,
    pub(super) copy: Option<PathBuf>,
    /// Answers to the module's questions, in order.
    pub(super) answers: Vec<String>,
    /// Modules the module may call through Hem2Hem. Each one runs as native
    /// code too, so the user names each one.
    pub(super) peers: Vec<PathBuf>,
    /// How long the module may go without a request or a return.
    pub(super) quiet: Duration,
    pub(super) json: bool,
}

/// The most peers the CLI parser accepts. The selected resource policy may
/// impose a lower effective limit before the helper opens any module.
pub(super) const MAX_PEERS: usize = portable::MAX_MODULE_COUNT as usize - 1;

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
    /// The modules loaded to serve Hem2Hem calls.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    peers: Vec<ModuleRow>,
    /// Effective portable-emulator limits for this primary artifact. Native
    /// Windows helper runs omit this field because these settings do not
    /// constrain native DLL execution.
    #[serde(skip_serializing_if = "Option::is_none")]
    portable_resources: Option<ResourceRow>,
    /// The Hem2Hem gates the modules asked for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    hem2hem: Vec<GateRow>,
    /// What the entry point returned; none when the module was stopped.
    result: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    set_offset: Option<String>,
    set_mode: Option<&'static str>,
    /// The module asked the host to read the file again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    reload: bool,
    /// The file changed on disk during the run: the module changed it itself.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    file_changed: bool,
    /// The file is too large to hash, and Windows did not watch it for
    /// writes: the module may have changed it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    file_unverified: bool,
    exchanges: Vec<Exchange>,
    /// Text that an emulated module published on its process-local clipboard.
    /// The headless command reports it instead of changing the user's desktop.
    #[serde(skip_serializing_if = "Option::is_none")]
    clipboard: Option<String>,
    /// Key records that waited in the console input when the module ended,
    /// such as keys a module typed for the editor. They are taken, so they
    /// do not reach the shell. None without a console.
    #[serde(skip_serializing_if = "Option::is_none")]
    console_keys: Option<Vec<KeyRow>>,
    /// The console functions the module replaced in the imports of the
    /// helper's program, as CURSOR and KBD_CYR do in HIEW's.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    hooks: Vec<&'static str>,
    /// For a module that replaced `WriteConsoleOutputW`: what it changed
    /// on a probe screen of 80 by 25 cells, light gray on blue (17h) with
    /// two cursor cells (71h) at row 3, columns 10 and 11. The probe goes to
    /// a console screen buffer that is never shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    screen_changes: Option<Vec<crate::hem_screen::Change>>,
    /// For a module that replaced `ReadConsoleInputA`: the probe keys that it
    /// changed or swallowed. The probe is F, then Left Ctrl with Left Shift,
    /// HIEW's usual switch of keyboard layouts, then F again, each pressed and
    /// released.
    #[serde(skip_serializing_if = "Option::is_none")]
    key_changes: Option<Vec<KeyChange>>,
    notes: Vec<String>,
    proposed_edit: Option<EditRow>,
    /// Names and comments the module proposes, in the order it left them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    labels: Vec<LabelRow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    colors: Vec<ColorRow>,
}

#[derive(Serialize)]
struct ResourceRow {
    module_bytes: u64,
    total_module_bytes: u64,
    module_count: u32,
    memory_bytes: u64,
    address_space_bytes: u64,
}

impl From<portable::EffectivePolicy> for ResourceRow {
    fn from(value: portable::EffectivePolicy) -> Self {
        Self {
            module_bytes: value.module_bytes,
            total_module_bytes: value.total_module_bytes,
            module_count: value.module_count,
            memory_bytes: value.memory_bytes,
            address_space_bytes: value.address_space_bytes,
        }
    }
}

/// A probe key that a module changed: the byte of the character it got, in
/// the console's input code page, and the byte it left; none when it
/// swallowed the key.
#[derive(Serialize)]
struct KeyChange {
    index: usize,
    virtual_key: String,
    pressed: bool,
    before: String,
    after: Option<String>,
}

/// The probe keys, as a console reports them on a US keyboard.
fn key_probe() -> Vec<hiewbie_hem::wire::KeyRecord> {
    const LEFT_CTRL: u32 = 0x0008;
    const SHIFT: u32 = 0x0010;
    let key = |pressed, virtual_key, scan_code, unit, control| hiewbie_hem::wire::KeyRecord {
        pressed,
        repeat: 1,
        virtual_key,
        scan_code,
        unit,
        control,
    };
    let f = |pressed| key(pressed, 0x46, 0x21, u16::from(b'f'), 0);
    vec![
        f(true),
        f(false),
        key(true, 0x11, 0x1D, 0, LEFT_CTRL),
        key(true, 0x10, 0x2A, 0, LEFT_CTRL | SHIFT),
        key(false, 0x10, 0x2A, 0, LEFT_CTRL),
        key(false, 0x11, 0x1D, 0, 0),
        f(true),
        f(false),
    ]
}

#[derive(Serialize)]
struct LabelRow {
    kind: &'static str,
    offset: String,
    /// The local address the module gave, when it named one.
    #[serde(skip_serializing_if = "Option::is_none")]
    local: Option<String>,
    text: String,
}

#[derive(Serialize)]
struct ColorRow {
    offset: String,
    length: String,
    /// The console attribute the module gave.
    attribute: String,
    color: &'static str,
}

#[derive(Serialize)]
struct ModuleRow {
    path: String,
    sha256: String,
    /// Portable compatibility evidence for these exact bytes. This is not an
    /// execution permission and is absent for the native Windows helper.
    #[serde(skip_serializing_if = "Option::is_none")]
    portable_status: Option<PortableStatusRow>,
    name: String,
    short_name: String,
    version: String,
    sdk: String,
    flags: String,
    about: Vec<String>,
    /// Where the helper mapped the image, in hexadecimal: the Windows load
    /// address, or the guest address in the portable runtime. It was valid
    /// only while the helper ran. Absent when the helper cannot tell.
    #[serde(skip_serializing_if = "Option::is_none")]
    load_address: Option<String>,
}

#[derive(Serialize)]
struct PortableStatusRow {
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    artifact: Option<&'static str>,
}

struct ModuleIdentity {
    digest: [u8; 32],
    sha256: String,
    portable_status: Option<PortableStatusRow>,
}

#[derive(Serialize)]
struct GateRow {
    requested: String,
    result: i32,
}

impl GateRow {
    fn outcome(&self) -> &'static str {
        match self.result {
            status::OK => "served",
            status::MODULE_NOT_FOUND => "not loaded; name its module with --hem-peer",
            _ => status::describe(self.result).unwrap_or("refused"),
        }
    }
}

#[derive(Serialize)]
struct EditRow {
    summary: String,
    ranges: usize,
    changed_bytes: String,
    copied: bool,
}

impl ModuleRow {
    fn new(path: &Path, identity: ModuleIdentity, module: hiewbie_hem::wire::Module) -> Self {
        Self {
            path: path.to_string_lossy().into_owned(),
            sha256: identity.sha256,
            portable_status: identity.portable_status,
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
            load_address: module.load_address.map(|address| format!("{address:08X}")),
        }
    }
}

#[derive(Serialize)]
struct KeyRow {
    pressed: bool,
    repeat: u16,
    virtual_key: String,
    scan_code: String,
    character: String,
    control: String,
}

impl From<KeyRecord> for KeyRow {
    fn from(key: KeyRecord) -> Self {
        Self {
            pressed: key.pressed,
            repeat: key.repeat,
            virtual_key: format!("{:02X}", key.virtual_key),
            scan_code: format!("{:02X}", key.scan_code),
            character: format!("{:04X}", key.unit),
            control: format!("{:04X}", key.control),
        }
    }
}

/// The most key records a run reports.
#[cfg(windows)]
const MAX_KEYS: usize = 256;

#[cfg(windows)]
fn waiting_keys(notes: &mut hem_run::Notes) -> Option<Vec<KeyRow>> {
    match hiewbie_windows_input::take_waiting_keys(MAX_KEYS) {
        Ok(keys) => keys.map(|keys| {
            keys.into_iter()
                .map(|key| KeyRow {
                    pressed: key.pressed,
                    repeat: key.repeat,
                    virtual_key: format!("{:02X}", key.virtual_key),
                    scan_code: format!("{:02X}", key.scan_code),
                    character: format!("{:04X}", key.unit),
                    control: format!("{:04X}", key.control),
                })
                .collect()
        }),
        Err(error) => {
            notes.push(format!("console input: {error}"));
            None
        }
    }
}

#[cfg(not(windows))]
fn waiting_keys(_notes: &mut hem_run::Notes) -> Option<Vec<KeyRow>> {
    None
}

fn module_identity(
    path: &Path,
    policy: &ResourcePolicy,
    primary: bool,
    portable_helper: bool,
) -> Result<ModuleIdentity, String> {
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let length = file
        .metadata()
        .map_err(|error| format!("cannot inspect {}: {error}", path.display()))?
        .len();
    if length > portable::MAX_MODULE_BYTES {
        return Err(format!(
            "{} is {length} bytes; supported implementation limit is {} bytes",
            path.display(),
            portable::MAX_MODULE_BYTES
        ));
    }
    let mut hash = Sha256::new();
    let mut copied = 0;
    let mut buffer = [0; 64 * 1024];
    let mut limited = Read::by_ref(&mut file).take(portable::MAX_MODULE_BYTES + 1);
    loop {
        let read = limited
            .read(&mut buffer)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        copied += read as u64;
        hash.update(&buffer[..read]);
    }
    if copied != length {
        return Err(format!("{} changed while it was inspected", path.display()));
    }
    let digest: [u8; 32] = hash.finalize().into();
    let effective = policy.effective(&digest, primary);
    if length > effective.module_bytes {
        return Err(format!(
            "{} is {length} bytes; effective per-module limit is {} bytes",
            path.display(),
            effective.module_bytes
        ));
    }
    let sha256 = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    let portable_status = portable_helper.then(|| match Qualification::from_digest(&digest) {
        Qualification::Qualified(artifact) => PortableStatusRow {
            status: "Qualified",
            artifact: Some(artifact.name()),
        },
        Qualification::BestEffort => PortableStatusRow {
            status: "Best effort",
            artifact: None,
        },
    });
    Ok(ModuleIdentity {
        digest,
        sha256,
        portable_status,
    })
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
pub(crate) fn pressable(keys: &Keys, code: u32) -> bool {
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
    if text.trim().is_empty() {
        return Some(Vec::new());
    }
    hiewbie_core::hex_text::parse_hex_text(text).ok()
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
            let reply = match given.as_deref() {
                // Enter keeps the offered text, as in the dialog.
                Some("Enter") => Reply::Text {
                    status: status::INPUT_ENTER,
                    text: initial.clone(),
                },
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
            let entered = if given == "Enter" {
                // The offered bytes, in the form the dialog shows them.
                Some((initial.clone(), hex))
            } else if let Some(digits) = given.strip_prefix("hex:") {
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
        // Peers come only from --hem-peer, which the helper loaded at start.
        Asked::Peer { .. } => {
            return (
                Reply::Text {
                    status: status::MODULE_NOT_FOUND,
                    text: String::new(),
                },
                None,
            );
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

/// Loads the names and comments of the annotation sidecar into the editor.
fn user_names(editor: &mut Editor<FileSource>) -> Result<(), String> {
    let loaded = hiewbie::file::annotations::load(editor.document().source(), &|| false).map_err(
        |error| format!("Names lookups did not see your names: cannot read the sidecar: {error}"),
    )?;
    let Some(loaded) = loaded else {
        return Ok(());
    };
    if loaded.stale {
        return Err(
            "Names lookups did not see your names: the annotation sidecar \
                    belongs to another revision of the file"
                .into(),
        );
    }
    editor
        .replace_annotations(loaded.metadata.annotations)
        .map_err(|error| format!("Names lookups did not see your names: {error}"))
}

pub(super) fn run(
    editor: &mut Editor<FileSource>,
    file: &Path,
    request: &Request,
    policy: &ResourcePolicy,
    settings_warnings: &[String],
    output: &mut impl Write,
) -> Result<(), String> {
    let rebuilt = std::fs::read(&request.module)
        .is_ok_and(|bytes| crate::native_plugin::is_rebuilt_hem(&bytes));
    if rebuilt && !request.peers.is_empty() {
        return Err("--hem-peer: a module built for this system sees no other modules".into());
    }
    let helper = hem_run::Helper::of(rebuilt)?;
    let portable_helper = helper.is_portable();
    let identity = module_identity(&request.module, policy, true, portable_helper)?;
    let peer_identities = request
        .peers
        .iter()
        .map(|peer| module_identity(peer, policy, false, portable_helper))
        .collect::<Result<Vec<_>, _>>()?;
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
    // Taken before the module loads, since its load code runs too.
    let stamp = hem_run::FileStamp::read(file);
    let mut session = Session::start(&helper, &request.module, &request.peers, policy)?;
    let module = session.module.clone();
    if session.peer_only {
        let mut reason = format!(
            "{}: {}; name it with --hem-peer for a module that calls it",
            module.short_name,
            hiewbie_hem::wire::PEER_ONLY
        );
        for note in std::mem::take(&mut session.load_notes) {
            reason.push_str(". ");
            reason.push_str(&note);
        }
        let _ = session.unload();
        return Err(reason);
    }
    let flags = hem_run::state_flags(editor);
    if let Some(reason) = hem_run::inactive_reason(module.flags, flags) {
        let _ = session.unload();
        return Err(format!("{}: {reason}", module.name));
    }
    // Names lookups see the user's names and comments, as in the editor. A
    // sidecar the run cannot use leaves the lookups with the module's own.
    let sidecar = user_names(editor);
    let mut gateway = Gateway::new(editor, &path);
    if let Some(note) = session.grant_document(editor, &path)? {
        gateway.notes.push(note);
    }
    for warning in settings_warnings {
        gateway.notes.push(warning);
    }
    for note in std::mem::take(&mut session.load_notes) {
        gateway.notes.push(note);
    }
    if let Err(note) = sidecar {
        gateway.notes.push(note);
    }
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
    let mut clipboard: Option<(u8, String)> = None;
    let mut portable_keys = Vec::new();
    // Why the helper ended before the module returned, such as a crash. The
    // report still shows what the module did until then.
    let mut ended: Option<String> = None;
    let returned = loop {
        let Some(event) = session.next(request.quiet) else {
            // A module that waits for something the run cannot give, such as
            // a window of its own, still gets a report of what it did.
            session.stop();
            break None;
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
            Event::Message(FromHelper::Clipboard { format, bytes }) => {
                match hem_run::clipboard_text(format, &bytes) {
                    Ok(text) => {
                        let priority = match format {
                            13 => 3,
                            7 => 2,
                            _ => 1,
                        };
                        if clipboard
                            .as_ref()
                            .is_none_or(|(current, _)| priority > *current)
                        {
                            clipboard = Some((priority, text));
                        }
                    }
                    Err(note) => gateway.notes.push(note),
                }
            }
            Event::Message(FromHelper::ConsoleInput { records }) if portable_helper => {
                if records.len() > MAX_CONSOLE_KEYS.saturating_sub(portable_keys.len()) {
                    return Err("the portable helper sent too many console keys".into());
                }
                portable_keys.extend(records);
            }
            // The answers are given here, so nothing passes through the
            // hooks during the call; the return lists them.
            Event::Message(FromHelper::Hooked { .. }) => {}
            Event::Message(FromHelper::GateRequested { short_name, result }) => {
                session.gates.push((short_name, result));
            }
            Event::Message(FromHelper::Returned {
                result,
                actions,
                offset,
                mode,
                hooks,
                ..
            }) => {
                break Some(Returned {
                    result,
                    actions,
                    offset,
                    mode,
                    hooks,
                });
            }
            Event::Message(other) => {
                return Err(format!("the helper sent {other:?} during the run"));
            }
            Event::Ended(reason) => {
                ended = Some(reason);
                break None;
            }
        }
    };
    let hooks = returned.map_or(0, |returned| returned.hooks);
    if returned.is_some_and(|returned| returned.result >= 0)
        && let Some(bytes) = session.take_document_output()
    {
        gateway.stage_document_output(editor, bytes)?;
    }
    let document_mtime = returned
        .is_some_and(|returned| returned.result >= 0)
        .then(|| session.take_document_mtime())
        .flatten();
    let key_changes = (hooks & hiewbie_hem::wire::HOOK_READ_INPUT_A != 0).then(|| {
        let mut changes = Vec::new();
        for (index, key) in key_probe().into_iter().enumerate() {
            let before = key.unit as u8;
            match session.key(key) {
                Ok((Some(passed), byte)) if byte == before && passed == key => {}
                Ok((passed, byte)) => changes.push(KeyChange {
                    index,
                    virtual_key: format!("{:02X}", key.virtual_key),
                    pressed: key.pressed,
                    before: format!("{before:02X}"),
                    after: passed.map(|_| format!("{byte:02X}")),
                }),
                Err(reason) => {
                    gateway.notes.push(format!("probe keys: {reason}"));
                    break;
                }
            }
        }
        changes
    });
    let screen_changes = (hooks & hiewbie_hem::wire::HOOK_WRITE_OUTPUT_W != 0).then(|| {
        use crate::hem_screen::{PROBE_COLUMNS, PROBE_ROWS, changes, probe};
        match session.screen(PROBE_COLUMNS, PROBE_ROWS, true, probe()) {
            Ok(after) => changes(&probe(), &after, PROBE_COLUMNS),
            Err(reason) => {
                gateway.notes.push(format!("probe screen: {reason}"));
                Vec::new()
            }
        }
    });
    if returned.is_some() {
        let unloaded = session.unload();
        for note in std::mem::take(&mut session.unload_notes) {
            gateway.notes.push(note);
        }
        if let Err(reason) = unloaded {
            gateway.notes.push(format!("unload: {reason}"));
        }
    }
    let console_keys = if portable_helper {
        (!portable_keys.is_empty()).then(|| portable_keys.into_iter().map(KeyRow::from).collect())
    } else {
        waiting_keys(&mut gateway.notes)
    };
    let peers = std::mem::take(&mut session.peers);
    if answers.len() > 0 {
        gateway
            .notes
            .push(format!("{} answers were not used", answers.len()));
    }
    let completed = returned.is_some_and(|returned| returned.result >= 0);
    let labels = std::mem::take(&mut gateway.labels);
    let labeled = !labels.labels.is_empty() || !labels.colors.is_empty();
    if labeled && !completed {
        gateway
            .notes
            .push("the module did not complete, so its names and colors were discarded");
    }
    let (labels, colors) = if completed {
        (labels.labels, labels.colors)
    } else {
        (Vec::new(), Vec::new())
    };
    let check = stamp
        .as_ref()
        .map_or(hem_run::FileCheck::Unchanged, |stamp| stamp.check(file));
    let mut changed = check == hem_run::FileCheck::Changed;
    let unverified = check == hem_run::FileCheck::Unknown;
    let on_disk = check.outcome(gateway.wrote());
    for note in on_disk.notes {
        gateway.notes.push(note);
    }
    let proposal = if on_disk.stale {
        None
    } else if completed {
        gateway.proposal(editor)?
    } else {
        if gateway.wrote() {
            gateway.notes.push(if returned.is_some() {
                "the module failed, so its writes were discarded"
            } else if ended.is_some() {
                "the helper ended, so the module's writes were discarded"
            } else {
                "the module was stopped, so its writes were discarded"
            });
        }
        None
    };
    if let Some(modified_unix_nanos) = document_mtime {
        if proposal.is_some() {
            return Err("the module combined a file-time change with a byte edit".into());
        }
        hem_run::apply_document_mtime(file, stamp.as_ref(), modified_unix_nanos)?;
        changed = true;
        gateway
            .notes
            .push("the file's modification time was updated".to_owned());
    }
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
    let portable_resources =
        portable_helper.then(|| policy.effective(&identity.digest, true).into());
    let report = Report {
        schema_version: SCHEMA_VERSION,
        module: ModuleRow::new(&request.module, identity, module),
        peers: request
            .peers
            .iter()
            .zip(peer_identities)
            .zip(peers)
            .map(|((path, identity), peer)| ModuleRow::new(path, identity, peer))
            .collect(),
        portable_resources,
        hem2hem: std::mem::take(&mut session.gates)
            .into_iter()
            .map(|(requested, result)| GateRow { requested, result })
            .collect(),
        result: returned.map(|returned| returned.result),
        error: match returned {
            None => Some(ended.clone().unwrap_or_else(|| stopped(request.quiet))),
            Some(returned) if returned.result < 0 => {
                Some(hem_run::failure(returned.result, gateway.error.as_deref()))
            }
            Some(_) => gateway.error.clone(),
        },
        set_offset: returned
            .and_then(|returned| returned.offset())
            .map(|offset| format!("{:X}", offset.get())),
        set_mode: returned
            .and_then(|returned| returned.mode())
            .map(|mode| match mode {
                hiewbie_core::ViewMode::Text => "text",
                hiewbie_core::ViewMode::Hex => "hex",
                hiewbie_core::ViewMode::Code => "code",
            }),
        reload: returned.is_some_and(|returned| returned.reload()),
        file_changed: changed,
        file_unverified: unverified,
        exchanges,
        clipboard: clipboard.map(|(_, text)| text),
        console_keys,
        hooks: hiewbie_hem::wire::hook_names(hooks),
        screen_changes,
        key_changes,
        notes: gateway.notes.lines(),
        proposed_edit: edit,
        labels: labels
            .into_iter()
            .map(|label| LabelRow {
                kind: if label.comment { "comment" } else { "name" },
                offset: format!("{:X}", label.offset),
                local: label.local.map(|local| format!("{local:X}")),
                text: label.text,
            })
            .collect(),
        colors: colors
            .into_iter()
            .map(|colored| ColorRow {
                offset: format!("{:X}", colored.offset),
                length: format!("{:X}", colored.length),
                attribute: format!("{:02X}", colored.attribute),
                color: colored.color.name(),
            })
            .collect(),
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
        _ if returned.is_none() => Err(ended.unwrap_or_else(|| stopped(request.quiet))),
        _ if changed && request.copy.is_some() => {
            Err("the module changed the file itself; no copy written".into())
        }
        _ if unverified && request.copy.is_some() => {
            Err("the module may have changed the file itself; no copy written".into())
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
    for peer in &report.peers {
        writeln!(
            output,
            "Peer: {} {} (\"{}\", SHA-256 {})",
            peer.name, peer.version, peer.short_name, peer.sha256
        )?;
    }
    for exchange in &report.exchanges {
        writeln!(
            output,
            "{} {:?}: {:?} -> {:?} ({})",
            exchange.service, exchange.title, exchange.text, exchange.answer, exchange.result
        )?;
    }
    if let Some(text) = &report.clipboard {
        writeln!(output, "Clipboard: {} bytes of text", text.len())?;
    }
    for gate in &report.hem2hem {
        writeln!(output, "Hem2Hem {:?}: {}", gate.requested, gate.outcome())?;
    }
    for key in report.console_keys.iter().flatten() {
        writeln!(
            output,
            "Console key: {} {} (character {}, control {})",
            key.virtual_key,
            if key.pressed { "down" } else { "up" },
            key.character,
            key.control
        )?;
    }
    for hook in &report.hooks {
        writeln!(output, "Hooked: {hook}")?;
    }
    for change in report.screen_changes.iter().flatten() {
        writeln!(
            output,
            "Screen change: row {}, columns {}-{}, attribute {:02X}{}",
            change.row,
            change.first,
            change.last,
            change.attribute,
            change
                .text
                .as_ref()
                .map_or_else(String::new, |text| format!(", text {text:?}"))
        )?;
    }
    for change in report.key_changes.iter().flatten() {
        writeln!(
            output,
            "Key change: probe key {} ({} {}), byte {} -> {}",
            change.index,
            change.virtual_key,
            if change.pressed { "down" } else { "up" },
            change.before,
            change.after.as_deref().unwrap_or("swallowed")
        )?;
    }
    match report.result {
        Some(result) => writeln!(output, "Result: {result}")?,
        None => writeln!(output, "Result: none")?,
    }
    if let Some(error) = &report.error {
        writeln!(output, "Error: {error}")?;
    }
    if let Some(offset) = &report.set_offset {
        writeln!(output, "Goes to: {offset}")?;
    }
    if let Some(mode) = report.set_mode {
        writeln!(output, "Mode: {mode}")?;
    }
    if report.reload {
        writeln!(output, "Reload: requested")?;
    }
    if report.file_changed {
        writeln!(output, "File: changed on disk by the module")?;
    }
    if report.file_unverified {
        writeln!(
            output,
            "File: not watched; the module may have changed it on disk"
        )?;
    }
    for label in &report.labels {
        writeln!(
            output,
            "{} {}: {:?}",
            if label.kind == "name" {
                "Name"
            } else {
                "Comment"
            },
            label.offset,
            label.text
        )?;
    }
    for colored in &report.colors {
        writeln!(
            output,
            "Color {}+{}: {} (attribute {})",
            colored.offset, colored.length, colored.color, colored.attribute
        )?;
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
        assert_eq!(parse_hex("0xaa, 0x5"), Some(vec![0xAA, 0x05]));
        assert_eq!(parse_hex("a"), None);
        assert_eq!(parse_hex("a a"), None);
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

    #[test]
    fn enter_keeps_the_text_or_bytes_the_module_offers() {
        let text = |answer: &str| {
            let mut answers = vec![answer.to_owned()].into_iter();
            answer_menu(
                Asked::GetString {
                    title: " Save result as ".into(),
                    initial: "orig.bin.CRK".into(),
                    capacity: 64,
                },
                &mut answers,
            )
        };
        let entered = |text: &str| Reply::Text {
            status: status::INPUT_ENTER,
            text: text.into(),
        };
        assert_eq!(text("Enter"), entered("orig.bin.CRK"));
        assert_eq!(text("text:Enter"), entered("Enter"));
        assert_eq!(text("out.crk"), entered("out.crk"));
        assert_eq!(
            text("Esc"),
            Reply::Text {
                status: status::INPUT_ESC,
                text: "orig.bin.CRK".into(),
            }
        );
        let mut answers = vec!["Enter".to_owned()].into_iter();
        assert_eq!(
            answer_menu(
                Asked::GetFilename {
                    title: " Output file ".into(),
                    initial: "00000000".into(),
                },
                &mut answers,
            ),
            entered("00000000")
        );
        let bytes = |initial: &[u8], answer: &str| {
            let mut answers = vec![answer.to_owned()].into_iter();
            answer_menu(
                Asked::GetStringDual {
                    title: "Enter Xor mask".into(),
                    initial: initial.to_vec(),
                    capacity: 2,
                    hex: true,
                },
                &mut answers,
            )
        };
        assert_eq!(
            bytes(&[0xAA, 0x55, 0x01], "Enter"),
            Reply::Dual {
                status: 2,
                bytes: vec![0xAA, 0x55],
                hex: true,
            }
        );
        // The dialog refuses an empty answer; the runner cannot ask again.
        assert_eq!(
            bytes(&[], "Enter"),
            Reply::Dual {
                status: status::INPUT_ESC,
                bytes: Vec::new(),
                hex: true,
            }
        );
    }

    fn answer_menu(request: Asked, answers: &mut std::vec::IntoIter<String>) -> Reply {
        answer(request, answers).0
    }

    #[test]
    fn a_module_row_names_its_load_address_only_when_the_helper_reported_one() {
        let row = |load_address| {
            let identity = ModuleIdentity {
                digest: [0; 32],
                sha256: String::new(),
                portable_status: None,
            };
            let module = hiewbie_hem::wire::Module {
                load_address,
                ..hiewbie_hem::wire::Module::default()
            };
            serde_json::to_value(ModuleRow::new(Path::new("x.hem"), identity, module)).unwrap()
        };
        assert_eq!(row(Some(0x2600_0000))["load_address"], "26000000");
        assert_eq!(row(Some(0x00A1_6000))["load_address"], "00A16000");
        assert!(row(None).get("load_address").is_none());
    }

    #[test]
    fn portable_resource_report_uses_stable_field_names_and_exact_values() {
        let row: ResourceRow = portable::EffectivePolicy {
            module_bytes: 32 << 20,
            total_module_bytes: 96 << 20,
            module_count: 12,
            memory_bytes: 128 << 20,
            address_space_bytes: 512 << 20,
        }
        .into();
        assert_eq!(
            serde_json::to_value(row).unwrap(),
            serde_json::json!({
                "module_bytes": 32 << 20,
                "total_module_bytes": 96 << 20,
                "module_count": 12,
                "memory_bytes": 128 << 20,
                "address_space_bytes": 512 << 20,
            })
        );
    }

    #[test]
    fn helper_kind_decides_whether_the_report_has_portable_qualification() {
        let directory = tempfile::tempdir().unwrap();
        let module = directory.path().join("probe.hem");
        std::fs::write(&module, b"unqualified test bytes").unwrap();
        let policy = ResourcePolicy::default();

        let native = module_identity(&module, &policy, true, false).unwrap();
        assert!(native.portable_status.is_none());

        let portable = module_identity(&module, &policy, true, true).unwrap();
        let status = portable.portable_status.unwrap();
        assert_eq!(status.status, "Best effort");
        assert_eq!(status.artifact, None);
    }
}
