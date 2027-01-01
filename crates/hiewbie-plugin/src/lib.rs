//! Bounded WebAssembly analysis plugins, plugin ABIs 1 and 2.
//!
//! A plugin is one Core Wasm module without a start function. The host
//! copies a read-only byte range into guest memory, runs one analysis call in
//! a fresh instance, and validates the returned report. The guest sees no
//! path and no file. Each analysis has one instruction budget that runs in
//! slices. [`Analysis::step`] runs one slice, so a host without threads stays
//! responsive; between slices the caller checks for cancellation and passes
//! the elapsed time for the deadline.
//!
//! A module whose manifest says `input=document` receives no bytes up front.
//! It imports `hiewbie.read` instead and reads any part of the open document.
//! Each read suspends the guest while the caller's [`Reader`] fills a bounded
//! buffer, and costs fuel by its size.
//!
//! A module whose manifest says `storage=private` may import `hiewbie.load`
//! and `hiewbie.store`. They copy one block of at most [`MAX_STATE_BYTES`]
//! that the host keeps for the extension. The guest works on a copy, and
//! [`Report::stored`] returns it only when the call succeeded.
//!
//! A module whose manifest has an `output=` line imports `hiewbie.emit` and
//! builds up to [`MAX_DERIVED_BYTES`] of derived data, such as source code or
//! unpacked bytes. [`Report::derived`] returns it. The user decides whether
//! and where to save it, so the module needs no access to files.
//!
//! A module whose manifest says `reads=names` imports `hiewbie.names` and copies
//! the user's names and comments on its input, as text. It gets them as they
//! were when the run started and cannot change them. With `reads=image` it
//! imports `hiewbie.image` and gets the file's name, the view, and the sections
//! and addresses of an executable in the same way.
//!
//! A module whose manifest has `argument=` lines imports `hiewbie.argument` and
//! reads the values the user entered before the run.
//!
//! A module whose manifest says `capability=edit` may change its copy of the
//! input, and the host reads that copy back. One with `capability=resize`
//! calls `hiewbie.replace` for each range it wants to change, also with more or
//! fewer bytes. [`Report::edited`] returns either as a proposal, which needs
//! the user's consent.
//!
//! A module whose manifest says `run=long` imports `hiewbie.progress` to say
//! how far it is. It may also import `hiewbie.show` and pass a report of what it
//! found so far. [`Analysis::take_news`] returns both between the steps.
//!
//! A module whose manifest has `http=` lines imports `hiewbie.request` and
//! `hiewbie.response`. A request suspends the guest until the caller answers it.
//! [`Analysis::wanted`] says what the caller has to do, and [`Analysis::answer`]
//! passes the answer on. The caller asks the user before it sends anything.
//! `program=` lines and `hiewbie.execute` work in the same way: the guest names
//! a line of the manifest, and the caller runs that program.
//!
//! A module that also exports `hiewbie_event` can redraw its view. The host
//! then keeps the instance while the view is open, and [`Analysis::event`]
//! starts one more bounded call that returns a new report.
//!
//! A module whose manifest says `contributes=decoder@1` exports
//! `hiewbie_decode` and decodes instructions for the Code view. Each batch runs
//! in a fresh instance with the smaller budget of [`MAX_DECODE_FUEL`]; see
//! [`Plugin::decode`] and [`PluginDecoders`].
//!
//! A module whose manifest says `contributes=address-map` exports
//! `hiewbie_map` and maps the addresses of one address space to the document.
//! A call runs in a fresh instance with [`MAX_MAP_FUEL`] and can only read the
//! document; see [`Plugin::map`] and [`PluginAddressMaps`].
//!
//! A module whose manifest says `contributes=format-view` exports
//! `hiewbie_screen` and draws the screens of F8. The instance stays while the
//! document is open, and each call has [`MAX_SCREEN_FUEL`]. Keys and the
//! answers of prompts go to `hiewbie_event`, whose reply may propose bytes with
//! `capability=edit`; see [`Analysis::screen_key`] and
//! [`Analysis::screen_answer`].
//!
//! Guests may use the Wasm 1.0 instruction set plus the mutable-global,
//! sign-extension, saturating float-to-int, multi-value, bulk-memory, and
//! reference-types proposals. Other proposals, including SIMD, memory64,
//! multi-memory, and tail calls, are rejected at load.

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use std::collections::HashSet;
use std::{fmt, time::Duration};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use hiewbie_core::address_map::{
    AddressMap, BankSelection, ContributedAddressSpace, MAX_MAP_SLOTS,
};
use hiewbie_core::annotations::MarkColor;
use hiewbie_core::extensions::{
    ActionKey, AnalysisManifest, ArgumentKind, ContextEvent, DOCUMENT_WORD, EditCapability, Edited,
    Input, OutputKind, RowCommand, Service, is_printable,
};
use hiewbie_core::formats::Endian;
use hiewbie_core::instructions::{
    AssemblyReply, ContributedArchitecture, ContributedInstruction, DecodeRequest, MachineFacts,
    RecordWindow,
};
use hiewbie_core::{FileOffset, LiteralReplacement, MAX_EDIT_BYTES};
use wasmi::{
    Caller, Config, EnforcedLimits, Engine, Instance, Linker, Memory, Module, Store,
    StoreLimitsBuilder, TrapCode, TypedFunc, TypedResumableCall, TypedResumableCallHostTrap,
    TypedResumableCallOutOfFuel, Val, ValType,
};

mod address_map;
mod assembler;
mod decoder;
mod format_view;
mod host;
mod limits;
mod network;
mod pixels;
mod probe;
mod screen;

use network::Asked;

pub use address_map::PluginAddressMaps;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub use decoder::monotonic;
pub use decoder::{MAX_DECODE_WINDOW, PluginDecoders};
pub use host::{FollowStep, Follower, Given, StartError, Started, context, marks, services, start};
pub use network::{Answer, Failure, Job, MAX_REQUESTS, Method, Request, Wanted};
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub use network::{Exchanged, Network, NoNetwork};
pub use probe::{AbiProbeError, MAX_ABI_PROBE_TABLE_ELEMENTS};
pub use screen::ScreenKeyPress;

/// The original analysis ABI version. Version 1 remains supported unchanged.
pub const ABI: i32 = 1;
/// The integrated-command and resident-view ABI version.
pub const INTEGRATED_ABI: i32 = 2;

/// Numeric constants shared with ABI 2 guests.
///
/// Keep these values independent of Rust enum layout. A guest may be written
/// in any language and only sees the numeric Wasm boundary.
pub mod abi2 {
    pub const CONTEXT_SEQUENCE: i32 = 0;
    pub const CONTEXT_REVISION: i32 = 1;
    pub const CONTEXT_CURSOR: i32 = 2;
    pub const CONTEXT_SELECTION_START: i32 = 3;
    pub const CONTEXT_SELECTION_END: i32 = 4;
    pub const CONTEXT_MODE: i32 = 5;
    pub const CONTEXT_FOCUS: i32 = 6;
    pub const CONTEXT_VIEW_COLUMNS: i32 = 7;
    pub const CONTEXT_VIEW_ROWS: i32 = 8;
    pub const CONTEXT_VIEW_ROW: i32 = 9;
    pub const CONTEXT_VIEW_COLUMN: i32 = 10;
    pub const CONTEXT_ACTION: i32 = 11;
    /// During `hiewbie_map` and the calls of a format view, kind
    /// `CONTEXT_BANK + slot` returns the bank
    /// the user selected for slots 0 to 15, or -1 without a selection.
    pub const CONTEXT_BANK: i32 = 16;

    /// The keys of a format view that have no character code:
    /// `hiewbie_event(value, key)`. The value is 0 except for the last four.
    pub const KEY_UP: i32 = 4097;
    pub const KEY_DOWN: i32 = 4098;
    pub const KEY_LEFT: i32 = 4099;
    pub const KEY_RIGHT: i32 = 4100;
    pub const KEY_PAGE_UP: i32 = 4101;
    pub const KEY_PAGE_DOWN: i32 = 4102;
    pub const KEY_HOME: i32 = 4103;
    pub const KEY_END: i32 = 4104;
    /// A click or a double click on the line of item `value`.
    pub const KEY_SELECT: i32 = 4105;
    pub const KEY_OPEN: i32 = 4106;
    /// The answer of prompt `value` is where `hiewbie_input` said.
    pub const KEY_ANSWER: i32 = 4107;
    /// The derived data of prompt `value` was written to its new file.
    pub const KEY_STORED: i32 = 4108;

    pub const MODE_HEX: i64 = 0;
    pub const MODE_TEXT: i64 = 1;
    pub const MODE_CODE: i64 = 2;

    pub const FOCUS_EDITOR: i64 = 0;
    pub const FOCUS_RESIDENT_VIEW: i64 = 1;

    pub const EVENT_CURSOR: u32 = 1 << 0;
    pub const EVENT_SELECTION: u32 = 1 << 1;
    pub const EVENT_REVISION: u32 = 1 << 2;
    pub const EVENT_MODE: u32 = 1 << 3;
    pub const EVENT_FOCUS: u32 = 1 << 4;
    pub const EVENT_SIZE: u32 = 1 << 5;
    pub const EVENT_INITIAL: u32 = 1 << 6;
    pub const EVENT_ACTION: u32 = 1 << 7;
    pub const EVENT_DOCUMENT_CLOSED: u32 = 1 << 8;
    pub const EVENT_UNLOADED: u32 = 1 << 9;
    pub const EVENT_ALL: u32 = (1 << 10) - 1;
}
pub const MAX_MODULE_BYTES: usize = hiewbie_core::extensions::MAX_MODULE_BYTES;
pub const MAX_MEMORY_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_INPUT_BYTES: usize = 64 * 1024;
/// The most bytes of a report.
pub const MAX_OUTPUT_BYTES: usize = 256 * 1024;
/// The most bytes one `hiewbie.read` returns. A longer request is short.
pub const MAX_GUEST_READ_BYTES: usize = 64 * 1024;
/// The most characters that say why a key does nothing in a view.
pub const MAX_REASON_CHARS: usize = 48;
/// The last second of the year 9999, the latest file time a row can offer.
pub const MAX_MODIFIED: u64 = 253_402_300_799;
/// The most private data the host keeps for one extension.
pub const MAX_STATE_BYTES: usize = 64 * 1024;
/// The most data one call may derive from its input.
pub const MAX_DERIVED_BYTES: usize = 16 * 1024 * 1024;
/// The most ranges one analysis may propose to replace.
pub const MAX_REPLACED_RANGES: usize = 256;
/// The most bytes it may put there in all. One range takes at most
/// [`MAX_EDIT_BYTES`], as in any other edit.
pub const MAX_REPLACEMENT_BYTES: usize = 1024 * 1024;
/// Fuel for one host call that copies bytes, in addition to one unit per byte.
pub const READ_FUEL: u64 = 1_000;
/// Bytes of a service's memory that cost one unit of fuel for each call.
const MEMORY_BYTES_PER_FUEL: u64 = 64;
pub const MAX_FINDINGS: usize = 4096;
pub const MAX_LABEL_CHARS: usize = 64;
pub const MAX_MESSAGE_CHARS: usize = 120;
pub const MAX_VIEW_ROWS: usize = 4096;
pub const MAX_VIEW_ROW_CHARS: usize = 120;
/// Characters in the path of a parsed field.
pub const MAX_FIELD_PATH_CHARS: usize = 200;
/// Fuel for one analysis call, including instantiation and the ABI probes.
pub const MAX_FUEL: u64 = 200_000_000;
/// Maximum fuel for instantiation and the ABI probe at the start of an
/// invocation. Catalog discovery compiles the module without running this probe.
pub const LOAD_FUEL: u64 = 10_000_000;
/// The deadline of one call, checked between fuel slices. The smaller calls
/// below have it too. Their fuel limits the work, and a shorter time would
/// stop a correct plugin when the computer is slow or busy.
pub const MAX_RUN_TIME: Duration = Duration::from_secs(10);
/// The limits of an analysis whose manifest says `run=long`. The user sees
/// its progress and can cancel it, so they only end a run that nobody watches.
pub const MAX_LONG_FUEL: u64 = 200_000_000_000;
pub const MAX_LONG_RUN_TIME: Duration = Duration::from_secs(600);
/// Characters in one `hiewbie.progress` text.
pub const MAX_PROGRESS_CHARS: usize = 40;
/// Fuel per slice. One slice takes a few milliseconds in an interpreter.
pub const FUEL_SLICE: u64 = 1_000_000;
/// Fuel for one decoder batch, including instantiation. Code calls a decoder
/// while the user scrolls, so it gets a tenth of an analysis.
pub const MAX_DECODE_FUEL: u64 = 20_000_000;
/// Fuel for one address map call, including instantiation. The editor waits
/// for the map when a document opens and after a bank switch.
pub const MAX_MAP_FUEL: u64 = 50_000_000;
/// Fuel for one screen of a format view or one grid of a pixels view. The
/// user waits for it after each key.
pub const MAX_SCREEN_FUEL: u64 = 50_000_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Rejection {
    ModuleSize,
    InvalidModule,
    Artifact(String),
    Import {
        module: String,
        name: String,
    },
    /// The module's imports and the manifest disagree.
    Manifest(&'static str),
    /// The guest stored more than [`MAX_STATE_BYTES`].
    StateSize,
    /// The guest derived more than [`MAX_DERIVED_BYTES`].
    DerivedSize,
    /// The guest replaced too many ranges or put too many bytes there.
    ReplacementSize,
    /// The host could not read the document.
    Read(String),
    InvalidExports,
    UnsupportedVersion(i32),
    MemoryLimit,
    InputSize,
    Output(&'static str),
    Trap,
    Fuel,
    /// The call took longer than this.
    Deadline(Duration),
    /// A service that the guest called failed.
    Service(String, Box<Rejection>),
    /// The guest asked for a request that its manifest does not cover. Nothing
    /// was sent.
    Request(String),
    /// The guest asked for a program that its manifest does not have, or gave
    /// it too much input. Nothing was started.
    Program(String),
    /// The module cannot answer for this input and gives the reason.
    Refused(String),
    /// A decoder's reply broke a rule of the decoder point.
    Decoded(&'static str),
    /// An assembler's reply broke a rule of the assembler point.
    Assembled(&'static str),
    /// An address map broke a rule of the address-map point.
    Mapped(&'static str),
    Canceled,
}

impl fmt::Display for Rejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ModuleSize => write!(formatter, "module exceeds the {} KiB limit", MAX_MODULE_BYTES / 1024),
            Self::Artifact(reason) => formatter.write_str(reason),
            Self::InvalidModule => formatter.write_str(
                "expected a valid Core Wasm module with supported features and no start function",
            ),
            Self::Import { module, name } => write!(
                formatter,
                "module imports {module}.{name}, which plugin ABIs {ABI} and {INTEGRATED_ABI} do not provide"
            ),
            Self::Manifest(problem) => formatter.write_str(problem),
            Self::StateSize => write!(
                formatter,
                "module stored more than {} KiB of private data",
                MAX_STATE_BYTES / 1024
            ),
            Self::DerivedSize => write!(
                formatter,
                "module output exceeds {} MiB",
                MAX_DERIVED_BYTES / (1024 * 1024)
            ),
            Self::ReplacementSize => write!(
                formatter,
                "module replaced more than {MAX_REPLACED_RANGES} ranges, or put over {} KiB in one or {} MiB in all",
                MAX_EDIT_BYTES / 1024,
                MAX_REPLACEMENT_BYTES / (1024 * 1024)
            ),
            Self::Read(error) => write!(formatter, "cannot read the document: {error}"),
            Self::InvalidExports => formatter.write_str(
                "module must export memory, hiewbie_abi, hiewbie_input when required, hiewbie_analyze, and hiewbie_output",
            ),
            Self::UnsupportedVersion(version) => {
                write!(formatter, "module requests plugin ABI {version}; this editor supports ABIs {ABI} and {INTEGRATED_ABI}")
            }
            Self::MemoryLimit => write!(
                formatter,
                "module memory exceeds {} MiB or a guest pointer is out of bounds",
                MAX_MEMORY_BYTES / (1024 * 1024)
            ),
            Self::InputSize => write!(formatter, "analysis input must be 1 to {MAX_INPUT_BYTES} bytes"),
            Self::Output(problem) => write!(formatter, "invalid analysis report: {problem}"),
            Self::Trap => formatter.write_str("module trapped"),
            Self::Fuel => formatter.write_str("module exceeded its instruction budget"),
            Self::Deadline(limit) => write!(
                formatter,
                "module exceeded its {}-second time limit",
                limit.as_secs()
            ),
            Self::Service(service, reason) => write!(formatter, "service {service}: {reason}"),
            Self::Request(reason) => write!(formatter, "invalid request: {reason}"),
            Self::Program(reason) => write!(formatter, "cannot run a program: {reason}"),
            Self::Refused(reason) => formatter.write_str(reason),
            Self::Decoded(problem) => write!(formatter, "invalid decoder reply: {problem}"),
            Self::Assembled(problem) => write!(formatter, "invalid assembler reply: {problem}"),
            Self::Mapped(problem) => write!(formatter, "invalid address map: {problem}"),
            Self::Canceled => formatter.write_str("analysis canceled"),
        }
    }
}

impl std::error::Error for Rejection {}

impl Rejection {
    /// The host ended the call, and the module did nothing wrong. What an
    /// analysis showed before is still right, only not complete.
    pub fn is_stop(&self) -> bool {
        matches!(self, Self::Canceled | Self::Deadline(_) | Self::Fuel)
    }
}

/// The open document, as a module with `input=document` sees it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentInfo {
    pub len: u64,
    pub cursor: u64,
}

/// One immutable ABI 2 editor snapshot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ContextSnapshot {
    pub sequence: u64,
    pub revision: u64,
    pub document: DocumentInfo,
    /// Both ends are inclusive. `None` means no completed selection.
    pub selection: Option<(u64, u64)>,
    /// One of the `MODE_*` constants in [`abi2`].
    pub mode: i64,
    /// One of the `FOCUS_*` constants in [`abi2`].
    pub focus: i64,
    pub view: ViewSize,
    /// Current host-owned selection in a resident view.
    pub view_row: u32,
    pub view_column: u32,
    /// Printable byte or host action code; -1 outside an action update.
    pub action: i64,
}

impl ContextSnapshot {
    fn value(self, kind: i32) -> i64 {
        use abi2::*;
        let unsigned = match kind {
            CONTEXT_SEQUENCE => self.sequence,
            CONTEXT_REVISION => self.revision,
            CONTEXT_CURSOR => self.document.cursor,
            CONTEXT_SELECTION_START => return self.selection.map_or(-1, |range| range.0 as i64),
            CONTEXT_SELECTION_END => return self.selection.map_or(-1, |range| range.1 as i64),
            CONTEXT_MODE => return self.mode,
            CONTEXT_FOCUS => return self.focus,
            CONTEXT_VIEW_COLUMNS => return i64::from(self.view.columns),
            CONTEXT_VIEW_ROWS => return i64::from(self.view.rows),
            CONTEXT_VIEW_ROW => return i64::from(self.view_row),
            CONTEXT_VIEW_COLUMN => return i64::from(self.view_column),
            CONTEXT_ACTION => return self.action,
            _ => return -1,
        };
        i64::try_from(unsigned).unwrap_or(i64::MAX)
    }
}

impl Default for ContextSnapshot {
    fn default() -> Self {
        Self {
            sequence: 0,
            revision: 0,
            document: DocumentInfo { len: 0, cursor: 0 },
            selection: None,
            mode: abi2::MODE_HEX,
            focus: abi2::FOCUS_EDITOR,
            view: ViewSize::default(),
            view_row: 0,
            view_column: 0,
            action: -1,
        }
    }
}

/// ABI 2 event bits for subscribed context fields that changed. Frontends use
/// one shared comparison so native and browser views coalesce the same update.
#[must_use]
pub fn context_events(
    old: ContextSnapshot,
    new: ContextSnapshot,
    subscriptions: &[ContextEvent],
) -> u32 {
    let subscribed = |event| subscriptions.contains(&event);
    let mut events = 0;
    if subscribed(ContextEvent::Cursor) && old.document.cursor != new.document.cursor {
        events |= abi2::EVENT_CURSOR;
    }
    if subscribed(ContextEvent::Selection) && old.selection != new.selection {
        events |= abi2::EVENT_SELECTION;
    }
    if subscribed(ContextEvent::Revision)
        && (old.revision != new.revision || old.document.len != new.document.len)
    {
        events |= abi2::EVENT_REVISION;
    }
    if subscribed(ContextEvent::Mode) && old.mode != new.mode {
        events |= abi2::EVENT_MODE;
    }
    if subscribed(ContextEvent::Focus) && old.focus != new.focus {
        events |= abi2::EVENT_FOCUS;
    }
    if subscribed(ContextEvent::Size) && old.view != new.view {
        events |= abi2::EVENT_SIZE;
    }
    events
}

/// Fills a buffer with document bytes from an offset. The range is nonempty,
/// inside the document, and at most [`MAX_GUEST_READ_BYTES`] long.
pub type Reader<'a> = dyn FnMut(u64, &mut [u8]) -> Result<(), String> + 'a;

/// One range the plugin reports, relative to the start of its input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    pub offset: u64,
    pub len: u64,
    pub label: String,
    /// The label is a name for the first byte. When the user keeps the
    /// findings, it becomes a name and not a comment.
    pub is_name: bool,
    /// The color of the range when the user marks the findings.
    pub color: Option<MarkColor>,
}

impl Finding {
    /// The label for a list, which says that it is a name.
    #[must_use]
    pub fn listed(&self) -> String {
        let suffix = if self.is_name { " · name" } else { "" };
        format!("{}{suffix}", self.label)
    }
}

/// What a row can do outside of the editor. The manifest declares it, and the
/// host asks every time.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RowEffect {
    /// Show this URL in the web browser of the user.
    OpenLink(String),
    /// Give the open file this modification time, in seconds since 1970.
    SetModified(u64),
}

impl RowEffect {
    /// Read `link.open=URL` or `file.set-modified=SECONDS`. Any other text is
    /// no effect.
    fn parse(text: &str, rights: &Rights) -> Result<Option<Self>, Rejection> {
        if let Some(url) = text.strip_prefix("link.open=") {
            network::declared(url, &rights.links)?;
            return Ok(Some(Self::OpenLink(url.into())));
        }
        let Some(seconds) = text.strip_prefix("file.set-modified=") else {
            return Ok(None);
        };
        if !rights.modified_time {
            return Err(Rejection::Output(
                "a row with a file time needs writes=modified-time in the manifest",
            ));
        }
        decimal(seconds)
            .filter(|&seconds| seconds <= MAX_MODIFIED)
            .map(|seconds| Some(Self::SetModified(seconds)))
            .ok_or(Rejection::Output(
                "a file time needs the seconds since 1970, before the year 10000",
            ))
    }

    /// The text that [`Self::parse`] reads.
    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::OpenLink(url) => format!("link.open={url}"),
            Self::SetModified(seconds) => format!("file.set-modified={seconds}"),
        }
    }

    /// What accepting the row does, beside the text of the module.
    #[must_use]
    pub const fn description(&self) -> &'static str {
        match self {
            Self::OpenLink(_) => "asks to open a link",
            Self::SetModified(_) => "asks to set the time of the file",
        }
    }
}

/// What the manifest lets a report say.
#[derive(Clone, Debug, Default)]
struct Rights {
    /// Only read-only document commands can identify an embedded document.
    members: bool,
    actions: Vec<ActionKey>,
    links: Vec<String>,
    modified_time: bool,
    /// The reply to a key of a format view may propose bytes:
    /// `capability=edit` with `contributes=format-view@2`.
    screens: bool,
    /// The module declares `contributes=pixels@1`.
    pixels: bool,
    /// The reply to a key on a cell may propose bytes: `capability=edit`
    /// with `contributes=pixels@1`.
    cells: bool,
}

/// One row of the view a plugin builds, optionally tied to a range of its
/// input that the host can navigate to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ViewRow {
    pub text: String,
    /// Offset and length relative to the start of the input.
    pub link: Option<(u64, u64)>,
    /// The command the host runs on the range once the user accepts the row.
    /// A linked row without one only goes to the range.
    pub command: Option<RowCommand>,
    /// What the host does after the user accepts the row and answers a
    /// question about it. A row has this or a command.
    pub effect: Option<RowEffect>,
    /// Parts of the text with a role, in order and without overlap.
    pub styles: Vec<StyledSpan>,
    /// Parts of the text with a range of their own, in order and without
    /// overlap.
    pub parts: Vec<LinkedPart>,
    /// The parsed field that the row shows.
    pub field: Option<Field>,
}

/// What a parser found at the range of a row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Field {
    /// The place in the structure, such as `sections[2].name`. No two fields
    /// of a report have the same one.
    pub path: String,
    /// The type in the words of the parser, such as `u4le`.
    pub kind: String,
    /// The value as text, empty for a structure.
    pub value: String,
}

/// The row of the innermost field with this byte of the input: the one with
/// the fewest bytes, and the later one of two with the same number.
#[must_use]
pub fn field_at(rows: &[ViewRow], offset: u64) -> Option<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| row.field.is_some())
        .filter_map(|(index, row)| row.link.map(|link| (index, link)))
        .filter(|(_, (start, len))| offset.checked_sub(*start).is_some_and(|at| at < *len))
        .min_by_key(|(index, (_, len))| (*len, std::cmp::Reverse(*index)))
        .map(|(index, _)| index)
}

/// The row to select in a report that replaces `old`: the field at the cursor
/// after the cursor moved, and otherwise the same field, which an edit can
/// have moved to another row. Reports without fields keep the row number.
#[must_use]
pub fn field_row(
    old: &[ViewRow],
    selected: usize,
    new: &[ViewRow],
    moved_to: Option<u64>,
) -> usize {
    let path = |row: &ViewRow| row.field.as_ref().map(|field| field.path.clone());
    moved_to
        .and_then(|offset| field_at(new, offset))
        .or_else(|| {
            let kept = old.get(selected).and_then(path)?;
            new.iter().position(|row| path(row).as_ref() == Some(&kept))
        })
        .unwrap_or_else(|| selected.min(new.len().saturating_sub(1)))
}

/// A paged directory can link to ordinary editor modes and read-only
/// documents without claiming the file's header on F8. Keep richer reports
/// in the general view so every command and confirmation stays visible.
#[must_use]
pub fn document_directory(manifest: &AnalysisManifest, rows: &[ViewRow]) -> bool {
    manifest.input == Input::Document
        && manifest.formats.is_empty()
        && manifest.image
        && manifest.edits.is_none()
        && !manifest.view
        && manifest.actions.is_empty()
        && rows.iter().all(|row| {
            row.effect.is_none()
                && row.parts.is_empty()
                && row.styles.is_empty()
                && matches!(
                    row.command,
                    None | Some(
                        RowCommand::View(_) | RowCommand::CodeOrHex | RowCommand::Member(_)
                    )
                )
        })
        && rows.iter().any(|row| row.link.is_some())
}

impl ViewRow {
    /// Index of the part at a column, else of the closest one before it, else
    /// of the first one.
    pub fn part_at(&self, column: usize) -> Option<usize> {
        let after = self.parts.partition_point(|part| part.start <= column);
        (!self.parts.is_empty()).then(|| after.saturating_sub(1))
    }

    /// The text split where its role changes.
    pub fn segments(&self) -> Vec<(&str, Option<RowStyle>)> {
        let mut segments = Vec::new();
        let (mut rest, mut column) = (self.text.as_str(), 0);
        let mut take = |count: usize, style| {
            let end = rest
                .char_indices()
                .nth(count)
                .map_or(rest.len(), |(end, _)| end);
            let (segment, after) = rest.split_at(end);
            if !segment.is_empty() {
                segments.push((segment, style));
            }
            rest = after;
        };
        for span in &self.styles {
            take(span.start - column, None);
            take(span.len, Some(span.style));
            column = span.start + span.len;
        }
        take(usize::MAX, None);
        segments
    }
}

/// Columns of a view row, in characters, and their role.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StyledSpan {
    pub start: usize,
    pub len: usize,
    pub style: RowStyle,
}

/// Columns of a view row, in characters, that go to a range.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LinkedPart {
    pub start: usize,
    pub len: usize,
    /// Offset and length relative to the start of the input.
    pub link: (u64, u64),
}

/// How much of a view a frontend shows at once.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ViewSize {
    /// Characters of a row, without the address before it.
    pub columns: u16,
    pub rows: u16,
}

impl Default for ViewSize {
    /// For a report that is printed or shown later.
    fn default() -> Self {
        Self {
            columns: 80,
            rows: 20,
        }
    }
}

/// What a part of a view row is. The frontend chooses the color.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RowStyle {
    Heading,
    Dim,
    Good,
    Warning,
    Error,
}

impl RowStyle {
    pub const ALL: [Self; 5] = [
        Self::Heading,
        Self::Dim,
        Self::Good,
        Self::Warning,
        Self::Error,
    ];

    /// The name in a report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Heading => "heading",
            Self::Dim => "dim",
            Self::Good => "good",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Report {
    pub message: Option<String>,
    pub findings: Vec<Finding>,
    /// Rows of the plugin's own view, in order.
    pub view: Vec<ViewRow>,
    /// What the guest proposes to change, if its manifest allows that. The
    /// host decides whether to apply it.
    pub edited: Option<Edited>,
    /// The extension's private data, when this call changed it. The host
    /// replaces what it keeps for the extension; empty data removes it.
    pub stored: Option<Vec<u8>>,
    /// Data this call derived from the input, when it derived any.
    pub derived: Option<Vec<u8>>,
    /// The guest can redraw this view; see [`Analysis::event`].
    pub interactive: bool,
    /// The keys of the manifest that do nothing in this view, and why.
    pub unavailable: Vec<(ActionKey, String)>,
    /// Why the last request or program of the call failed. The guest knows only
    /// the kind of the failure.
    pub problem: Option<String>,
    /// The grid of a pixels view, checked against the limits of
    /// [`hiewbie_core::pixels`]. `None` for any other report.
    pub pixels: Option<hiewbie_core::pixels::PixelGrid>,
    /// The screen of a format view. `None` for any other report.
    pub screen: Option<hiewbie_core::extension_screen::Screen>,
}

impl Report {
    fn check_members(&self, rights: &Rights, output: Option<OutputKind>) -> Result<(), Rejection> {
        let mut logical = false;
        for row in &self.view {
            let Some(RowCommand::Member(view)) = row.command else {
                continue;
            };
            if !rights.members || self.edited.is_some() {
                return Err(Rejection::Output(
                    "a member needs input=document without edit capability",
                ));
            }
            if view.logical() {
                if logical || output != Some(OutputKind::Bytes) || self.derived.is_none() {
                    return Err(Rejection::Output(
                        "one logical member needs its own bytes in the same report",
                    ));
                }
                logical = true;
            }
        }
        Ok(())
    }

    /// The last report an analysis showed before the host ended it. The
    /// message says that it does not cover the whole input.
    #[must_use]
    pub fn incomplete(mut self) -> Self {
        self.message = Some(match self.message {
            Some(message) => format!("Not complete: {message}"),
            None => "Not complete".into(),
        });
        self
    }
}

/// What a running analysis told the host since it was last asked.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct News {
    /// How far it is, in at most [`MAX_PROGRESS_CHARS`] characters.
    pub progress: Option<String>,
    /// What it found so far. It replaces what the analysis showed before, and
    /// the report at the end replaces it. Only the message, the findings and
    /// the view can be set.
    pub report: Option<Report>,
}

/// What the host does with the guest's input buffer after a run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Access {
    /// The buffer is discarded; the guest can only report.
    Read,
    /// The buffer is read back, and changed bytes become a proposed edit.
    Edit,
}

/// What the user did on a row of an interactive view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ViewEvent {
    /// Index of the selected row in the last report.
    pub row: usize,
    /// The selected column of that row, in characters.
    pub column: usize,
    pub key: ViewKey,
}

/// The keys a view receives. The host keeps every other key for itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewKey {
    /// No key: the size of the view is another one now. Only for a module
    /// that declares `reads=view`.
    Resized,
    /// Enter on a row without a range.
    Enter,
    /// A printable ASCII character, including Space.
    Char(char),
    /// A function key that the manifest names.
    Action(ActionKey),
}

impl ViewKey {
    /// The key for a character the host read, if views receive it.
    pub fn from_char(character: char) -> Option<Self> {
        (' '..='~')
            .contains(&character)
            .then_some(Self::Char(character))
    }

    fn code(self) -> i32 {
        match self {
            Self::Resized => 0,
            Self::Enter => 13,
            Self::Char(character) => character as i32,
            Self::Action(key) => key.code(),
        }
    }
}

/// A validated module. Each analysis uses a fresh instance, so no guest state
/// survives from one analysis to the next. A clone shares the module.
#[derive(Clone)]
pub struct Plugin {
    engine: Engine,
    module: Module,
    abi: i32,
    abi_contract: AbiContract,
    input: Input,
    output: Option<OutputKind>,
    resizes: bool,
    /// The analysis, but not an event, has the larger limits.
    long: bool,
    /// What the module does for others, when it has no analysis of its own.
    provides: Option<Service>,
    /// The servers it can send requests to.
    origins: Vec<String>,
    /// The programs it can run, with their arguments.
    programs: Vec<String>,
    rights: Rights,
    fuel: u64,
    run_time: Duration,
    /// What the `decoder=` lines declare, in their order.
    decoders: Vec<ContributedArchitecture>,
    /// The module exports `hiewbie_profile`.
    chooses_profile: bool,
    /// The manifest declares `contributes=assembler@1`.
    assembles: bool,
    /// What the `address-space=` line declares.
    space: Option<ContributedAddressSpace>,
    /// The F8 view of a `contributes=format-view` line.
    view: Option<hiewbie_core::format_view::ContributedFormatView>,
}

/// Conditions checked after an invocation or explicit probe reports its ABI.
#[derive(Clone, Copy)]
struct AbiContract {
    needs_two: bool,
    integrated: bool,
    imports_two: bool,
    /// The manifest has `contributes=` lines.
    contributes: bool,
}

impl AbiContract {
    fn check(self, abi: i32) -> Result<(), Rejection> {
        if !matches!(abi, ABI | INTEGRATED_ABI) {
            return Err(Rejection::UnsupportedVersion(abi));
        }
        if self.needs_two && abi != INTEGRATED_ABI {
            return Err(Rejection::Manifest(
                "integrated commands and resident views require plugin ABI 2",
            ));
        }
        if self.contributes && abi != INTEGRATED_ABI {
            return Err(Rejection::Manifest(
                "contribution points require plugin ABI 2",
            ));
        }
        if abi == INTEGRATED_ABI && !self.integrated && !self.contributes {
            return Err(Rejection::Manifest(
                "plugin ABI 2 needs contributed command declarations",
            ));
        }
        if self.imports_two && abi != INTEGRATED_ABI {
            return Err(Rejection::Manifest(
                "hiewbie.invocation and hiewbie.context require plugin ABI 2",
            ));
        }
        Ok(())
    }
}

struct Exports {
    memory: Memory,
    version: TypedFunc<(), i32>,
    /// Absent when the module reads the document itself.
    input: Option<TypedFunc<i32, i32>>,
    analyze: TypedFunc<i32, i32>,
    output: TypedFunc<(), i32>,
    /// Optional: redraws the view after a [`ViewEvent`].
    event: Option<TypedFunc<(i32, i32), i32>>,
    /// Optional in ABI 2: replaces a resident view after context changes.
    update: Option<TypedFunc<i32, i32>>,
    /// With a decoder: `hiewbie_decode(length, address, count, decoder,
    /// profile)`, and `before` and `order` in version 2.
    decode: Option<DecodeFunc>,
    describe: Option<TypedFunc<DescriptionArguments, i32>>,
    /// With `config=` lines: `hiewbie_configure(length, decoder)`.
    configure: Option<TypedFunc<(i32, i32), i32>>,
    /// With `machine=` lines: `hiewbie_profile(decoder, format, machine,
    /// subtype, flags, layout)`.
    profile: Option<TypedFunc<ProfileArguments, i32>>,
    /// With `contributes=assembler`: `hiewbie_assemble(length, address,
    /// decoder, profile, order, destination)`.
    assemble: Option<TypedFunc<AssembleArguments, i32>>,
    /// With `contributes=address-map`: `hiewbie_map(document length)`.
    map: Option<TypedFunc<i64, i32>>,
    /// With `contributes=format-view`: `hiewbie_screen(document length)`.
    screen: Option<TypedFunc<i64, i32>>,
}

/// The arguments of `hiewbie_assemble`.
type AssembleArguments = (i32, i64, i32, i32, i32, i64);

/// `hiewbie_profile(decoder, format, machine, subtype, flags, layout)`.
type ProfileArguments = (i32, i32, i32, i32, i32, i32);
/// `hiewbie_decode` of version 2: the length, address, count, decoder and
/// profile of version 1, then the context bytes and the byte order.
type DecodeArguments = (i32, i64, i32, i32, i32, i32, i32);
/// The same, then the length of the state in front of the records and the
/// number of the first one.
type DescriptionArguments = (i32, i64, i32, i32, i32, i32, i64);

type RecordArguments = (i32, i64, i32, i32, i32, i32, i32, i32, i64);

/// `hiewbie_decode` returns the length of its reply.
enum DecodeFunc {
    /// `(length, address, count, decoder, profile)`.
    One(TypedFunc<(i32, i64, i32, i32, i32), i32>),
    /// `(length, address, count, decoder, profile, before, order)`.
    Two(TypedFunc<DecodeArguments, i32>),
    /// With `config=` lines: `(length, address, count, decoder, profile,
    /// before, order, state, first)`.
    Records(TypedFunc<RecordArguments, i32>),
}

/// The arguments of one `hiewbie_decode` call.
#[derive(Clone, Copy, Debug)]
struct DecodeCall {
    address: i64,
    count: i32,
    decoder: i32,
    profile: i32,
    /// Bytes of the window that precede `address`.
    before: usize,
    endian: Endian,
    /// The bytes of the state in front of the window and the number of the
    /// first record, for a configured decoder.
    records: Option<(usize, u64)>,
}

/// The arguments of one `hiewbie_profile` call.
#[derive(Clone, Copy, Debug)]
struct ProfileCall {
    decoder: i32,
    facts: MachineFacts,
}

/// The arguments of one `hiewbie_assemble` call.
#[derive(Clone, Copy, Debug)]
struct AssembleCall {
    /// Bytes of the source.
    length: i32,
    address: i64,
    decoder: i32,
    profile: i32,
    /// 0 for little-endian and 1 for big-endian data.
    order: i32,
    /// The address of the number that the guest asked for, or `i64::MIN`.
    destination: i64,
}

/// One call of the decoder point or of the assembler point.
#[derive(Clone, Debug)]
enum DecoderCall {
    /// A batch, and the declaration its reply is checked against.
    Decode(DecodeCall, Box<ContributedArchitecture>),
    Describe(DecodeCall),
    Profile(ProfileCall),
    /// The user's file for the decoder at this position.
    Configure(i32),
    /// One instruction for the assembler.
    Assemble(AssembleCall),
}

/// One `hiewbie_map` call and what its reply is checked against.
#[derive(Clone, Debug)]
struct MapCall {
    length: i64,
    space: ContributedAddressSpace,
    banks: BankSelection,
}

/// One analysis in a fresh instance, and the view it opened.
pub struct Analysis {
    store: Store<Host>,
    exports: Exports,
    input: Vec<u8>,
    abi: i32,
    abi_contract: AbiContract,
    /// Full contributed command or resident-view identity in ABI 2.
    invocation: String,
    /// Bytes the ranges of a report must stay inside.
    extent: u64,
    /// Guest address of the input, once written.
    input_at: usize,
    access: Access,
    /// The private data as the guest sees it.
    state: Vec<u8>,
    /// The private data the host has.
    saved_state: Vec<u8>,
    output: Option<OutputKind>,
    /// What the current call derived so far.
    derived: Vec<u8>,
    /// What the analysis wants to replace so far; `None` when the guest may
    /// not replace anything.
    replaced: Option<Vec<LiteralReplacement>>,
    /// What the user entered, in manifest order.
    arguments: Vec<Vec<u8>>,
    /// The names and comments on the input.
    names: String,
    image: String,
    /// The modules of the services the guest can call, in manifest order.
    services: Vec<Plugin>,
    /// The result of the last service call, or of this call if it serves one.
    reply: Vec<u8>,
    serves: bool,
    rights: Rights,
    /// The servers and the programs of the manifest.
    origins: Vec<String>,
    programs: Vec<String>,
    network: Exchange,
    /// What the guest last said about its progress, until the host takes it.
    progress: Option<String>,
    /// The last report the guest showed early, until the host takes it.
    shown: Option<Report>,
    used: u64,
    budget: u64,
    run_time: Duration,
    long: bool,
    phase: Phase,
    pending: Option<Pending>,
    /// A call of the decoder point instead of the analysis.
    decode: Option<DecoderCall>,
    /// The checked reply of a decoder batch.
    decoded: Option<Vec<ContributedInstruction>>,
    /// What `hiewbie_profile` returned.
    chosen: Option<i32>,
    /// What a decoder made of the user's file.
    configured: Option<decoder::ConfigureReply>,
    /// The checked reply of an assembler.
    assembled: Option<AssemblyReply>,
    /// An address map call.
    map: Option<MapCall>,
    /// The checked reply of an address map call.
    mapped: Option<AddressMap>,
    /// The calls draw the screens of a format view.
    draws: bool,
    /// The answer of a prompt that the current call passes.
    answer: Option<Vec<u8>>,
    /// The module reads the document itself; `hiewbie_input` then only takes
    /// the answers of prompts.
    reads_document: bool,
    /// The calls draw a pixels view, whose replies are grids.
    pixels: bool,
    /// The current update passes a key, so a pixels view may propose bytes.
    acting: bool,
}

/// The last request or program of a call and its answer.
#[derive(Default)]
struct Exchange {
    /// Requests and programs of the whole run so far.
    sent: u32,
    /// What `hiewbie.request` or `hiewbie.execute` returns, once the host knows it.
    status: Option<i32>,
    /// Bytes of the answer that the guest has not read, from this index on.
    body: Vec<u8>,
    read: usize,
    /// What `hiewbie.response` returns after the last byte: 0, or a failure.
    /// `None` while the host can still get more.
    end: Option<i32>,
    /// Why the last one failed, for the user.
    problem: Option<String>,
}

impl Exchange {
    /// Forget an answer. Without a request there is nothing to read.
    fn reset(&mut self) {
        *self = Self {
            sent: self.sent,
            end: Some(0),
            ..Self::default()
        };
    }

    /// Whether only the host can tell what the guest reads next.
    fn waits(&self) -> bool {
        self.read == self.body.len() && self.end.is_none()
    }

    fn fail(&mut self, failure: Failure, problem: String) {
        self.reset();
        self.status = Some(failure.code());
        self.end = Some(failure.code());
        self.problem = Some(problem);
    }
}

/// Store data: the guest's limits and what its imports return.
struct Host {
    limits: limits::GrowthLimits,
    document: DocumentInfo,
    view: ViewSize,
    context: ContextSnapshot,
    /// The selected column when the last event started.
    column: usize,
    /// The banks of an address map call, -1 for none.
    banks: [i64; MAX_MAP_SLOTS],
}

/// A suspended guest call.
enum Pending {
    OutOfFuel(TypedResumableCallOutOfFuel<i32>),
    /// A host call that is done, and the value it returns, if any.
    Host(TypedResumableCallHostTrap<i32>, Option<i32>),
    /// A service call that still runs in an instance of its own.
    Service(TypedResumableCallHostTrap<i32>, String, Box<Analysis>),
    /// The guest waits for the status of this request or program.
    Answer(TypedResumableCallHostTrap<i32>, Box<Asked>),
    /// The guest waits for bytes of an answer, with the buffer for them.
    Body(TypedResumableCallHostTrap<i32>, i32, i32),
}

/// A call that copies bytes. The host function raises it to suspend the guest.
#[derive(Clone, Copy, Debug)]
enum HostCall {
    /// `hiewbie.read(offset, to, len)`
    Read { offset: i64, to: i32, len: i32 },
    /// `hiewbie.load(to, len)`
    Load { to: i32, len: i32 },
    /// `hiewbie.store(from, len)`
    Store { from: i32, len: i32 },
    /// `hiewbie.emit(from, len)`
    Emit { from: i32, len: i32 },
    /// `hiewbie.replace(offset, removed, from, len)`
    Replace {
        offset: i64,
        removed: i64,
        from: i32,
        len: i32,
    },
    /// `hiewbie.names(from, to, len) -> length`
    Names { from: i32, to: i32, len: i32 },
    /// `hiewbie.image(from, to, len) -> length`
    Image { from: i32, to: i32, len: i32 },
    /// `hiewbie.argument(index, to, len) -> length`
    Argument { index: i32, to: i32, len: i32 },
    /// `hiewbie.read_argument(index, offset, to, len) -> count`
    ReadArgument {
        index: i32,
        offset: i64,
        to: i32,
        len: i32,
    },
    /// `hiewbie.progress(from, len)`
    Progress { from: i32, len: i32 },
    /// `hiewbie.show(from, len)`
    Show { from: i32, len: i32 },
    /// `hiewbie.call(service, from, len) -> length`
    Call { service: i32, from: i32, len: i32 },
    /// `hiewbie.reply(to, len) -> length`
    Reply { to: i32, len: i32 },
    /// `hiewbie.request(from, len) -> status`
    Request { from: i32, len: i32 },
    /// `hiewbie.execute(program, from, len) -> status`
    Execute { program: i32, from: i32, len: i32 },
    /// `hiewbie.response(to, len) -> count`
    Response { to: i32, len: i32 },
    /// `hiewbie.invocation(to, len) -> length`
    Invocation { to: i32, len: i32 },
}

impl fmt::Display for HostCall {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("host call")
    }
}

impl std::error::Error for HostCall {}

impl wasmi::errors::HostError for HostCall {}

/// The guest call an analysis is in. Each runs to completion, possibly over
/// several slices, before the next starts.
#[derive(Clone, Copy)]
enum Phase {
    Version,
    Input,
    Analyze,
    Event(ViewEvent),
    Update(u32),
    Decode(DecodeCall),
    Describe(DecodeCall),
    Profile(ProfileCall),
    /// `hiewbie_configure(length, decoder)`.
    Configure(i32),
    Assemble(AssembleCall),
    Map,
    /// `hiewbie_screen(document length)`.
    Screen,
    /// `hiewbie_input(length)` for the answer of a prompt.
    AnswerInput(u16),
    /// `hiewbie_event(prompt, KEY_ANSWER)`.
    Answer(u16),
    /// `hiewbie_event(value, key)` for a key on a screen.
    ScreenKey(i32, i32),
    Output(usize),
    /// The last call returned a report.
    Finished,
    /// A call failed, so the guest's state is unknown.
    Failed,
}

fn check_exports(
    module: &Module,
    input: Input,
    decoders: &[ContributedArchitecture],
    assembles: bool,
    maps: bool,
    draws: bool,
) -> Result<(), Rejection> {
    let decodes = !decoders.is_empty();
    let signature =
        |name: &str, params: &[ValType], results: &[ValType], required: bool| match module
            .exports()
            .find(|export| export.name() == name)
        {
            Some(export) => match export.ty() {
                wasmi::ExternType::Func(ty) if ty.params() == params && ty.results() == results => {
                    Ok(())
                }
                _ => Err(Rejection::InvalidExports),
            },
            None if !required => Ok(()),
            None => Err(Rejection::InvalidExports),
        };
    signature("hiewbie_abi", &[], &[ValType::I32], true)?;
    signature(
        "hiewbie_input",
        &[ValType::I32],
        &[ValType::I32],
        input != Input::Document || decodes || draws,
    )?;
    signature("hiewbie_analyze", &[ValType::I32], &[ValType::I32], true)?;
    signature("hiewbie_output", &[], &[ValType::I32], true)?;
    signature(
        "hiewbie_event",
        &[ValType::I32, ValType::I32],
        &[ValType::I32],
        false,
    )?;
    signature("hiewbie_update", &[ValType::I32], &[ValType::I32], false)?;
    format_view::check_exports(module, draws)?;
    decoder::check_exports(module, decoders)?;
    assembler::check_exports(module, assembles)?;
    match module
        .exports()
        .find(|export| export.name() == "hiewbie_map")
    {
        Some(_) if !maps => {
            return Err(Rejection::Manifest(
                "hiewbie_map needs contributes=address-map and an address-space= line",
            ));
        }
        Some(export) => match export.ty() {
            wasmi::ExternType::Func(ty)
                if ty.params() == [ValType::I64] && ty.results() == [ValType::I32] => {}
            _ => {
                return Err(Rejection::Manifest(
                    "hiewbie_map takes (i64) and returns i32",
                ));
            }
        },
        None if maps => {
            return Err(Rejection::Manifest(
                "an address-space= line needs a module that exports hiewbie_map",
            ));
        }
        None => {}
    }
    match module.exports().find(|export| export.name() == "memory") {
        Some(export) => match export.ty() {
            wasmi::ExternType::Memory(memory)
                if memory.minimum() <= MAX_MEMORY_BYTES as u64 / 65536 =>
            {
                Ok(())
            }
            wasmi::ExternType::Memory(_) => Err(Rejection::MemoryLimit),
            _ => Err(Rejection::InvalidExports),
        },
        None => Err(Rejection::InvalidExports),
    }
}

impl Plugin {
    /// Prepare one complete `.hxe` artifact without instantiating or executing
    /// guest code. The first real invocation checks the guest-reported ABI.
    pub fn load(bytes: &[u8], manifest: &AnalysisManifest) -> Result<Self, Rejection> {
        if bytes.len() > hiewbie_core::extensions::MAX_ARTIFACT_BYTES {
            return Err(Rejection::ModuleSize);
        }
        let artifact = hiewbie_core::extensions::Artifact::parse(bytes)
            .map_err(|error| Rejection::Artifact(error.to_string()))?;
        match &artifact.descriptor {
            hiewbie_core::extensions::Descriptor::Analysis(found) if found.as_ref() == manifest => {
            }
            _ => {
                return Err(Rejection::Manifest(
                    "artifact declarations or identity do not match",
                ));
            }
        }
        Self::prepare_validated(bytes, manifest)
    }

    /// Explicit execution used by the hand-encoded runtime fixtures. Installed
    /// artifacts only enter through `load`, which never performs this probe.
    #[cfg(test)]
    fn load_validated(bytes: &[u8], manifest: &AnalysisManifest) -> Result<Self, Rejection> {
        if bytes.len() > MAX_MODULE_BYTES {
            return Err(Rejection::ModuleSize);
        }
        let mut plugin = Self::prepare_validated(bytes, manifest)?;
        let empty = DocumentInfo { len: 0, cursor: 0 };
        let mut probe = plugin.begin(Vec::new(), empty, Access::Read, LOAD_FUEL, false)?;
        while matches!(probe.phase, Phase::Version) {
            probe.advance(Duration::ZERO, &mut no_document)?;
        }
        plugin.abi = probe.abi;
        Ok(plugin)
    }

    fn prepare_validated(bytes: &[u8], manifest: &AnalysisManifest) -> Result<Self, Rejection> {
        let mut config = Config::default();
        config
            .consume_fuel(true)
            .allow_start_fn(false)
            .enforced_limits(EnforcedLimits::strict())
            .wasm_mutable_global(true)
            .wasm_sign_extension(true)
            .wasm_saturating_float_to_int(true)
            .wasm_multi_value(true)
            .wasm_bulk_memory(true)
            .wasm_reference_types(true)
            .floats(true)
            .wasm_multi_memory(false)
            .wasm_tail_call(false)
            .wasm_extended_const(false)
            .wasm_custom_page_sizes(false)
            .wasm_wide_arithmetic(false);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, bytes).map_err(|_| Rejection::InvalidModule)?;
        if let Some(import) = module.imports().find(|import| !provided(import)) {
            return Err(Rejection::Import {
                module: printable(import.module()),
                name: printable(import.name()),
            });
        }
        let imports = |names: &[&str]| {
            module
                .imports()
                .any(|import| names.contains(&import.name()))
        };
        match (imports(&DOCUMENT_IMPORTS), manifest.input) {
            (true, Input::Block | Input::Window | Input::Request) => {
                return Err(Rejection::Manifest(
                    "the module reads the document, so its manifest needs input=document",
                ));
            }
            (false, Input::Document)
                if !manifest
                    .programs
                    .iter()
                    .any(|command| command.contains(DOCUMENT_WORD)) =>
            {
                return Err(Rejection::Manifest(
                    "input=document needs a module that imports hiewbie.read, or a program= line with {document}",
                ));
            }
            _ => {}
        }
        match (imports(&STORAGE_IMPORTS), manifest.storage) {
            (true, false) => {
                return Err(Rejection::Manifest(
                    "the module keeps private data, so its manifest needs storage=private",
                ));
            }
            (false, true) => {
                return Err(Rejection::Manifest(
                    "storage=private needs a module that imports hiewbie.load or hiewbie.store",
                ));
            }
            _ => {}
        }
        match (imports(&OUTPUT_IMPORTS), manifest.output) {
            (true, None) => {
                return Err(Rejection::Manifest(
                    "the module derives data, so its manifest needs output=text or output=bytes",
                ));
            }
            (false, Some(_)) => {
                return Err(Rejection::Manifest(
                    "an output= line needs a module that imports hiewbie.emit",
                ));
            }
            _ => {}
        }
        match (imports(&ARGUMENT_IMPORTS), manifest.arguments.is_empty()) {
            (true, true) => {
                return Err(Rejection::Manifest(
                    "the module reads arguments, so its manifest needs argument= lines",
                ));
            }
            // The file of a config= line reaches the module in a call of its
            // own.
            (false, false)
                if (0..manifest.arguments.len()).any(|index| {
                    let mut decoders = manifest.contributions.decoders.iter();
                    decoders.all(|decoder| decoder.config != Some(index))
                }) =>
            {
                return Err(Rejection::Manifest(
                    "an argument= line needs a module that imports hiewbie.argument",
                ));
            }
            _ => {}
        }
        let large = manifest
            .arguments
            .iter()
            .any(|argument| argument.kind == ArgumentKind::LargeFile);
        match (imports(&LARGE_FILE_IMPORTS), large) {
            (true, false) => {
                return Err(Rejection::Manifest(
                    "the module reads a file in parts, so its manifest needs an argument= line with large-file",
                ));
            }
            (false, true) => {
                return Err(Rejection::Manifest(
                    "a large-file argument needs a module that imports hiewbie.read_argument",
                ));
            }
            _ => {}
        }
        match (imports(&NAMES_IMPORTS), manifest.names) {
            (true, false) => {
                return Err(Rejection::Manifest(
                    "the module reads names, so its manifest needs reads=names",
                ));
            }
            (false, true) => {
                return Err(Rejection::Manifest(
                    "reads=names needs a module that imports hiewbie.names",
                ));
            }
            _ => {}
        }
        match (imports(&IMAGE_IMPORTS), manifest.image) {
            (true, false) => {
                return Err(Rejection::Manifest(
                    "the module reads sections, so its manifest needs reads=image",
                ));
            }
            (false, true) => {
                return Err(Rejection::Manifest(
                    "reads=image needs a module that imports hiewbie.image",
                ));
            }
            _ => {}
        }
        match (imports(&VIEW_IMPORTS), manifest.view) {
            (true, false) => {
                return Err(Rejection::Manifest(
                    "the module reads the size of the view, so its manifest needs reads=view",
                ));
            }
            (false, true) => {
                return Err(Rejection::Manifest(
                    "reads=view needs a module that imports hiewbie.view_columns, view_rows or view_column",
                ));
            }
            _ => {}
        }
        if !manifest.actions.is_empty()
            && !module
                .exports()
                .any(|export| export.name() == "hiewbie_event")
        {
            return Err(Rejection::Manifest(
                "a key= line needs a module that exports hiewbie_event",
            ));
        }
        match (imports(&SERVICE_IMPORTS), manifest.uses.is_empty()) {
            (true, true) => {
                return Err(Rejection::Manifest(
                    "the module calls a service, so its manifest needs uses= lines",
                ));
            }
            (false, false) => {
                return Err(Rejection::Manifest(
                    "a uses= line needs a module that imports hiewbie.call",
                ));
            }
            _ => {}
        }
        match (imports(&REQUEST_IMPORTS), manifest.origins.is_empty()) {
            (true, true) => {
                return Err(Rejection::Manifest(
                    "the module sends requests, so its manifest needs http= lines",
                ));
            }
            (false, false) => {
                return Err(Rejection::Manifest(
                    "an http= line needs a module that imports hiewbie.request",
                ));
            }
            _ => {}
        }
        match (imports(&EXECUTE_IMPORTS), manifest.programs.is_empty()) {
            (true, true) => {
                return Err(Rejection::Manifest(
                    "the module runs a program, so its manifest needs program= lines",
                ));
            }
            (false, false) => {
                return Err(Rejection::Manifest(
                    "a program= line needs a module that imports hiewbie.execute",
                ));
            }
            _ => {}
        }
        if imports(&RESPONSE_IMPORTS) && !manifest.asks_during_run() {
            return Err(Rejection::Manifest(
                "the module reads an answer, so its manifest needs http= or program= lines",
            ));
        }
        match (imports(&PROGRESS_IMPORTS), manifest.long) {
            (true, false) => {
                return Err(Rejection::Manifest(
                    "the module reports progress, so its manifest needs run=long",
                ));
            }
            (false, true) => {
                return Err(Rejection::Manifest(
                    "run=long needs a module that imports hiewbie.progress",
                ));
            }
            _ => {}
        }
        // A short analysis ends before anyone can read an early result.
        if imports(&SHOW_IMPORTS) && !manifest.long {
            return Err(Rejection::Manifest(
                "the module shows results early, so its manifest needs run=long",
            ));
        }
        let resizes = manifest.edits == Some(EditCapability::Resize);
        match (imports(&REPLACE_IMPORTS), resizes) {
            (true, false) => {
                return Err(Rejection::Manifest(
                    "the module replaces ranges, so its manifest needs capability=resize",
                ));
            }
            (false, true) => {
                return Err(Rejection::Manifest(
                    "capability=resize needs a module that imports hiewbie.replace",
                ));
            }
            _ => {}
        }
        let imports_abi2 = imports(&["invocation", "context"]);
        let has_update = module
            .exports()
            .any(|export| export.name() == "hiewbie_update");
        let needs_abi2 = manifest.integration.as_ref().is_some_and(|integration| {
            integration.commands.len() > 1
                || !integration.views.is_empty()
                || integration.commands.iter().any(|command| {
                    command.arguments.len() != manifest.arguments.len()
                        || !command
                            .arguments
                            .iter()
                            .copied()
                            .eq(0..manifest.arguments.len())
                })
        });
        let resident = manifest
            .integration
            .as_ref()
            .is_some_and(|integration| !integration.views.is_empty());
        if resident != has_update {
            return Err(Rejection::Manifest(if resident {
                "a resident view needs a module that exports hiewbie_update"
            } else {
                "hiewbie_update needs a resident view declaration"
            }));
        }
        let decoders = manifest.architectures();
        let space = manifest.address_spaces().into_iter().next();
        let view = manifest.format_view();
        let screens = view.is_some() && manifest.edits == Some(EditCapability::Overwrite);
        let pixels = manifest
            .contributions
            .declares(hiewbie_core::extensions::ContributionPoint::Pixels);
        let cells = pixels && manifest.edits == Some(EditCapability::Overwrite);
        let assembles = manifest
            .contributions
            .declares(hiewbie_core::extensions::ContributionPoint::Assembler);
        check_exports(
            &module,
            manifest.input,
            &decoders,
            assembles,
            space.is_some(),
            view.is_some(),
        )?;
        let chooses_profile = module
            .exports()
            .any(|export| export.name() == "hiewbie_profile");
        Ok(Self {
            engine,
            module,
            abi: 0,
            abi_contract: AbiContract {
                needs_two: needs_abi2,
                integrated: manifest.integration.is_some(),
                imports_two: imports_abi2,
                contributes: !manifest.contributions.points.is_empty(),
            },
            input: manifest.input,
            output: manifest.output,
            resizes,
            long: manifest.long,
            provides: manifest.provides.clone(),
            origins: manifest.origins.clone(),
            programs: manifest.programs.clone(),
            rights: Rights {
                members: manifest.input == Input::Document && manifest.edits.is_none(),
                actions: manifest.actions.iter().map(|action| action.key).collect(),
                links: manifest.links.clone(),
                modified_time: manifest.modified_time,
                screens,
                pixels,
                cells,
            },
            fuel: if manifest.long {
                MAX_LONG_FUEL
            } else {
                MAX_FUEL
            },
            run_time: if manifest.long {
                MAX_LONG_RUN_TIME
            } else {
                MAX_RUN_TIME
            },
            decoders,
            chooses_profile,
            assembles,
            space,
            view,
        })
    }

    /// Start analyzing one byte range. Offsets in the report are relative
    /// to the start of `input` and stay inside it.
    pub fn start(&self, input: &[u8], access: Access) -> Result<Analysis, Rejection> {
        if matches!(self.input, Input::Document | Input::Request)
            || input.is_empty()
            || input.len() > MAX_INPUT_BYTES
        {
            return Err(Rejection::InputSize);
        }
        let none = DocumentInfo { len: 0, cursor: 0 };
        self.begin(input.to_vec(), none, access, self.fuel, false)
    }

    /// Start a module that reads the document itself. Offsets in the report
    /// are document offsets.
    pub fn start_document(&self, document: DocumentInfo) -> Result<Analysis, Rejection> {
        if self.input != Input::Document {
            return Err(Rejection::InputSize);
        }
        self.begin(Vec::new(), document, Access::Read, self.fuel, false)
    }

    /// What the module does for other extensions.
    pub fn provides(&self) -> Option<&Service> {
        self.provides.as_ref()
    }

    /// The recorded ABI, or `None` for a prepared artifact. Catalog discovery
    /// does not run the version function; each invocation validates it.
    /// [`Self::probe_abi`] returns its result without changing this value.
    #[must_use]
    pub const fn abi(&self) -> Option<i32> {
        if self.abi == 0 { None } else { Some(self.abi) }
    }

    /// Run a whole analysis on this thread. Another thread may set
    /// `canceled`; it is checked between slices.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn analyze(
        &self,
        input: &[u8],
        access: Access,
        canceled: &AtomicBool,
    ) -> Result<Report, Rejection> {
        self.start(input, access)?.run(canceled, &mut no_document)
    }

    fn begin(
        &self,
        input: Vec<u8>,
        document: DocumentInfo,
        access: Access,
        budget: u64,
        decoding: bool,
    ) -> Result<Analysis, Rejection> {
        let limits = StoreLimitsBuilder::new()
            .memory_size(MAX_MEMORY_BYTES)
            .memories(1)
            .tables(1)
            .instances(1)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(
            &self.engine,
            Host {
                limits: limits::GrowthLimits(limits),
                document,
                view: ViewSize::default(),
                context: ContextSnapshot {
                    document,
                    ..ContextSnapshot::default()
                },
                column: 0,
                banks: [-1; MAX_MAP_SLOTS],
            },
        );
        store.limiter(|host| &mut host.limits);
        store.set_fuel(FUEL_SLICE).map_err(|_| Rejection::Fuel)?;
        let instance: Instance = imports(&self.engine)
            .map_err(|_| Rejection::InvalidModule)?
            .instantiate_and_start(&mut store, &self.module)
            .map_err(|error| match error.as_trap_code() {
                Some(TrapCode::OutOfFuel) => Rejection::Fuel,
                _ => Rejection::MemoryLimit,
            })?;
        let missing = |_| Rejection::InvalidExports;
        let exports = Exports {
            memory: instance
                .get_memory(&store, "memory")
                .ok_or(Rejection::InvalidExports)?,
            version: instance
                .get_typed_func(&store, "hiewbie_abi")
                .map_err(missing)?,
            input: match self.input {
                Input::Document if !decoding && self.view.is_none() => None,
                _ => Some(
                    instance
                        .get_typed_func(&store, "hiewbie_input")
                        .map_err(missing)?,
                ),
            },
            analyze: instance
                .get_typed_func(&store, "hiewbie_analyze")
                .map_err(missing)?,
            output: instance
                .get_typed_func(&store, "hiewbie_output")
                .map_err(missing)?,
            event: match instance.get_export(&store, "hiewbie_event") {
                Some(_) => Some(
                    instance
                        .get_typed_func(&store, "hiewbie_event")
                        .map_err(missing)?,
                ),
                None => None,
            },
            update: match instance.get_export(&store, "hiewbie_update") {
                Some(_) => Some(
                    instance
                        .get_typed_func(&store, "hiewbie_update")
                        .map_err(missing)?,
                ),
                None => None,
            },
            decode: match instance.get_export(&store, "hiewbie_decode") {
                Some(_) if decoding => Some(
                    if self.decoders.iter().any(|decoder| decoder.config.is_some()) {
                        instance
                            .get_typed_func(&store, "hiewbie_decode")
                            .map(DecodeFunc::Records)
                    } else if self.decoders.iter().any(|decoder| decoder.version >= 2) {
                        instance
                            .get_typed_func(&store, "hiewbie_decode")
                            .map(DecodeFunc::Two)
                    } else {
                        instance
                            .get_typed_func(&store, "hiewbie_decode")
                            .map(DecodeFunc::One)
                    }
                    .map_err(missing)?,
                ),
                _ => None,
            },
            describe: match instance.get_export(&store, "hiewbie_describe") {
                Some(_) if decoding => Some(
                    instance
                        .get_typed_func(&store, "hiewbie_describe")
                        .map_err(missing)?,
                ),
                _ => None,
            },
            configure: match instance.get_export(&store, "hiewbie_configure") {
                Some(_) if decoding => Some(
                    instance
                        .get_typed_func(&store, "hiewbie_configure")
                        .map_err(missing)?,
                ),
                _ => None,
            },
            profile: match instance.get_export(&store, "hiewbie_profile") {
                Some(_) if decoding => Some(
                    instance
                        .get_typed_func(&store, "hiewbie_profile")
                        .map_err(missing)?,
                ),
                _ => None,
            },
            assemble: match instance.get_export(&store, "hiewbie_assemble") {
                Some(_) if decoding && self.assembles => Some(
                    instance
                        .get_typed_func(&store, "hiewbie_assemble")
                        .map_err(missing)?,
                ),
                _ => None,
            },
            map: match instance.get_export(&store, "hiewbie_map") {
                Some(_) => Some(
                    instance
                        .get_typed_func(&store, "hiewbie_map")
                        .map_err(missing)?,
                ),
                None => None,
            },
            screen: match instance.get_export(&store, "hiewbie_screen") {
                Some(_) => Some(
                    instance
                        .get_typed_func(&store, "hiewbie_screen")
                        .map_err(missing)?,
                ),
                None => None,
            },
        };
        Ok(Analysis {
            used: FUEL_SLICE - store.get_fuel().unwrap_or(0),
            services: Vec::new(),
            reply: Vec::new(),
            serves: self.provides.is_some(),
            origins: self.origins.clone(),
            programs: self.programs.clone(),
            rights: self.rights.clone(),
            network: Exchange {
                end: Some(0),
                ..Exchange::default()
            },
            progress: None,
            shown: None,
            budget,
            run_time: self.run_time,
            long: self.long,
            extent: match self.input {
                Input::Document if !decoding => document.len,
                _ => input.len() as u64,
            },
            store,
            exports,
            input,
            abi: self.abi,
            abi_contract: self.abi_contract,
            invocation: String::new(),
            input_at: 0,
            access,
            state: Vec::new(),
            saved_state: Vec::new(),
            output: self.output,
            derived: Vec::new(),
            replaced: self.resizes.then(Vec::new),
            arguments: Vec::new(),
            names: String::new(),
            image: String::new(),
            phase: Phase::Version,
            pending: None,
            decode: None,
            decoded: None,
            chosen: None,
            configured: None,
            assembled: None,
            map: None,
            mapped: None,
            draws: false,
            answer: None,
            reads_document: self.input == Input::Document && !decoding,
            pixels: false,
            acting: false,
        })
    }
}

impl Analysis {
    /// Give the guest the private data the host keeps for its extension.
    #[must_use]
    pub fn with_state(mut self, state: Vec<u8>) -> Self {
        self.saved_state.clone_from(&state);
        self.state = state;
        self
    }

    /// Give the guest the argument values, in manifest order; see
    /// [`AnalysisManifest::argument_values`].
    #[must_use]
    pub fn with_arguments(mut self, arguments: Vec<Vec<u8>>) -> Self {
        self.arguments = arguments;
        self
    }

    /// Give an ABI 2 guest the stable full command or resident-view identity.
    #[must_use]
    pub fn with_invocation(mut self, invocation: String) -> Self {
        self.invocation = invocation;
        self
    }

    /// Change one argument value before an event whose key asks for it.
    pub fn set_argument(&mut self, index: usize, value: Vec<u8>) {
        if let Some(argument) = self.arguments.get_mut(index) {
            *argument = value;
        }
    }

    /// Give the guest the modules of the services it uses, in manifest order.
    #[must_use]
    pub fn with_services(mut self, services: Vec<Plugin>) -> Self {
        self.services = services;
        self
    }

    /// Give the guest the names and comments on its input; see
    /// [`hiewbie_core::Editor::annotation_lines`].
    #[must_use]
    pub fn with_names(mut self, names: String) -> Self {
        self.names = names;
        self
    }

    /// Give the guest what the host knows about the open file; see
    /// [`hiewbie_core::Editor::image_lines`].
    #[must_use]
    pub fn with_image(mut self, image: String) -> Self {
        self.image = image;
        self
    }

    /// Say how much of a view the frontend shows. After a change, pass a
    /// [`ViewKey::Resized`] event, so that the guest can draw it again.
    pub fn set_view(&mut self, view: ViewSize) {
        self.store.data_mut().view = view;
        self.store.data_mut().context.view = view;
    }

    /// Replace the current immutable ABI 2 context before an update.
    pub fn set_context(&mut self, context: ContextSnapshot) {
        let host = self.store.data_mut();
        host.document = context.document;
        host.view = context.view;
        host.context = context;
    }

    /// Start a resident-view update after a successful report.
    ///
    /// The bitset uses the `EVENT_*` constants in [`abi2`]. An update is a
    /// complete report replacement. Only the reply of a pixels view to
    /// [`abi2::EVENT_ACTION`] may propose an edit.
    pub fn update(&mut self, events: u32) -> bool {
        if self.abi != INTEGRATED_ABI
            || events == 0
            || events & !abi2::EVENT_ALL != 0
            || self.exports.update.is_none()
            || !matches!(self.phase, Phase::Finished)
        {
            return false;
        }
        self.network.reset();
        self.used = 0;
        self.progress = None;
        self.shown = None;
        if self.long {
            self.budget = MAX_FUEL;
            self.run_time = MAX_RUN_TIME;
        }
        self.acting = events & abi2::EVENT_ACTION != 0;
        self.phase = Phase::Update(events);
        true
    }

    /// Run the current call on this thread. Another thread may set
    /// `canceled`; it is checked between slices. A canceled guest cannot
    /// take another event. `document` serves the reads of a module with
    /// `input=document`.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn run(
        &mut self,
        canceled: &AtomicBool,
        document: &mut Reader<'_>,
    ) -> Result<Report, Rejection> {
        let mut spent = Duration::ZERO;
        self.run_with_news(canceled, &mut spent, &mut |_| {}, document, &mut NoNetwork)
            .unwrap_or(Err(Rejection::Canceled))
    }

    /// As [`Self::run`], pass on what the guest says about its progress and
    /// what it shows before it is done, and send its requests and run its
    /// programs.
    ///
    /// Returns `None` when only the user can decide about one of them. The caller
    /// asks, makes `network` act on the answer, and calls this again. `spent`
    /// then has the time of the run without that of the user.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn run_with_news(
        &mut self,
        canceled: &AtomicBool,
        spent: &mut Duration,
        news: &mut dyn FnMut(News),
        document: &mut Reader<'_>,
        network: &mut dyn Network,
    ) -> Option<Result<Report, Rejection>> {
        let before = *spent;
        let started = Instant::now();
        loop {
            *spent = before.saturating_add(started.elapsed());
            if canceled.load(Ordering::Acquire) {
                self.phase = Phase::Failed;
                self.pending = None;
                return Some(Err(Rejection::Canceled));
            }
            if let Some(result) = self.step(*spent, document) {
                return Some(result);
            }
            let latest = self.take_news();
            if latest != News::default() {
                news(latest);
            }
            if let Some(wanted) = self.wanted() {
                match network.poll(wanted, document) {
                    Exchanged::Nothing => {}
                    Exchanged::Answer(answer) => self.answer(answer),
                    Exchanged::Ask => return None,
                }
            }
        }
    }

    /// What the guest said and showed since the last call of this function.
    /// Only the latest of each counts.
    pub fn take_news(&mut self) -> News {
        News {
            progress: self.progress.take(),
            report: self.shown.take(),
        }
    }

    /// Pass one event to the guest after its last call returned a report.
    /// [`Self::step`] or [`Self::run`] then gives the new report. The call
    /// has the budget and deadline of a short analysis. Returns false when the
    /// guest takes no events, its manifest does not name the key, or its last
    /// call failed.
    pub fn event(&mut self, event: ViewEvent) -> bool {
        if let ViewKey::Action(key) = event.key
            && !self.rights.actions.contains(&key)
        {
            return false;
        }
        if !self.takes_row_events() || !matches!(self.phase, Phase::Finished) {
            return false;
        }
        self.store.data_mut().column = event.column;
        self.network.reset();
        self.used = 0;
        self.progress = None;
        self.shown = None;
        if self.long {
            // A key waits for its answer.
            self.budget = MAX_FUEL;
            self.run_time = MAX_RUN_TIME;
        }
        self.phase = Phase::Event(event);
        true
    }

    /// Whether `hiewbie_event` is about the rows of a report. That of a
    /// module with a format view gets the keys of its screens; see
    /// [`Self::screen_key`].
    fn takes_row_events(&self) -> bool {
        self.exports.event.is_some() && self.exports.screen.is_none()
    }

    /// Run about one fuel slice, including the document reads it makes.
    /// `elapsed` is the time since the current call started, by the caller's
    /// clock. Returns `None` while the guest is still running. After it
    /// returns a result the call is over, and later steps report
    /// [`Rejection::Trap`] until the next event.
    pub fn step(
        &mut self,
        elapsed: Duration,
        document: &mut Reader<'_>,
    ) -> Option<Result<Report, Rejection>> {
        if matches!(self.phase, Phase::Finished | Phase::Failed) {
            return Some(Err(Rejection::Trap));
        }
        let started = self.used;
        loop {
            match self.advance(elapsed, document) {
                // Small copies share a step, or each would cost the caller a
                // turn of its event loop.
                Ok(None)
                    if matches!(self.pending, Some(Pending::Host(..) | Pending::Service(..)))
                        && self.used - started < FUEL_SLICE => {}
                Ok(None) => return None,
                Ok(Some(report)) => return Some(Ok(report)),
                Err(rejection) => {
                    self.phase = Phase::Failed;
                    self.pending = None;
                    return Some(Err(rejection));
                }
            }
        }
    }

    fn advance(
        &mut self,
        elapsed: Duration,
        document: &mut Reader<'_>,
    ) -> Result<Option<Report>, Rejection> {
        if elapsed >= self.run_time {
            return Err(Rejection::Deadline(self.run_time));
        }
        match &self.pending {
            Some(Pending::Service(..)) => return self.step_service(elapsed).map(|()| None),
            Some(Pending::Answer(..) | Pending::Body(..)) => {
                return self.take_answer().map(|()| None);
            }
            _ => {}
        }
        // One instruction, such as a bulk memory fill, may need more than a
        // slice; it gets what it needs if the budget allows.
        let needed = match &self.pending {
            Some(Pending::OutOfFuel(call)) => call.required_fuel(),
            _ => 0,
        };
        let budget = if matches!(self.phase, Phase::Version) {
            self.budget.min(LOAD_FUEL)
        } else {
            self.budget
        };
        let left = budget.saturating_sub(self.used);
        if left == 0 || needed > left {
            return Err(Rejection::Fuel);
        }
        let slice = FUEL_SLICE.max(needed).min(left);
        self.store.set_fuel(slice).map_err(|_| Rejection::Fuel)?;
        let len = self.input.len() as i32;
        let exports = &self.exports;
        let call = match self.pending.take() {
            Some(Pending::OutOfFuel(call)) => call.resume(&mut self.store),
            Some(Pending::Host(call, value)) => {
                let value = value.map(Val::I32);
                call.resume(&mut self.store, value.as_slice())
            }
            Some(Pending::Service(..) | Pending::Answer(..) | Pending::Body(..)) => {
                return Err(Rejection::Trap);
            }
            None => match self.phase {
                Phase::Version => exports.version.call_resumable(&mut self.store, ()),
                Phase::Input => match &exports.input {
                    Some(call) => call.call_resumable(&mut self.store, len),
                    None => return Err(Rejection::Trap),
                },
                Phase::Analyze => exports.analyze.call_resumable(&mut self.store, len),
                Phase::Event(event) => {
                    // A report has at most `MAX_VIEW_ROWS` rows, so the index fits.
                    let arguments = (event.row as i32, event.key.code());
                    match &exports.event {
                        Some(call) => call.call_resumable(&mut self.store, arguments),
                        None => return Err(Rejection::Trap),
                    }
                }
                Phase::Update(events) => match &exports.update {
                    Some(call) => call.call_resumable(&mut self.store, events as i32),
                    None => return Err(Rejection::Trap),
                },
                Phase::Decode(call) => match &exports.decode {
                    Some(DecodeFunc::One(decode)) => decode.call_resumable(
                        &mut self.store,
                        (len, call.address, call.count, call.decoder, call.profile),
                    ),
                    Some(DecodeFunc::Two(decode)) => decode.call_resumable(
                        &mut self.store,
                        (
                            len,
                            call.address,
                            call.count,
                            call.decoder,
                            call.profile,
                            // At most one longest instruction.
                            call.before as i32,
                            call.order(),
                        ),
                    ),
                    Some(DecodeFunc::Records(decode)) => {
                        let (state, first) = call.records.unwrap_or_default();
                        decode.call_resumable(
                            &mut self.store,
                            (
                                len,
                                call.address,
                                call.count,
                                call.decoder,
                                call.profile,
                                call.before as i32,
                                call.order(),
                                // At most `MAX_DECODER_STATE_BYTES`.
                                state as i32,
                                // The guest reads the bits back as unsigned.
                                first as i64,
                            ),
                        )
                    }
                    None => return Err(Rejection::Trap),
                },
                Phase::Describe(call) => match &exports.describe {
                    Some(describe) => {
                        let (state, first) = call.records.unwrap_or_default();
                        describe.call_resumable(
                            &mut self.store,
                            (
                                len,
                                call.address,
                                call.decoder,
                                call.profile,
                                call.order(),
                                state as i32,
                                first as i64,
                            ),
                        )
                    }
                    None => return Err(Rejection::Trap),
                },
                Phase::Configure(decoder) => match &exports.configure {
                    Some(configure) => configure.call_resumable(&mut self.store, (len, decoder)),
                    None => return Err(Rejection::Trap),
                },
                Phase::Profile(ProfileCall { decoder, facts }) => match &exports.profile {
                    // The guest reads the values back as unsigned numbers.
                    Some(profile) => profile.call_resumable(
                        &mut self.store,
                        (
                            decoder,
                            facts.format.code(),
                            facts.machine as i32,
                            facts.subtype as i32,
                            facts.flags as i32,
                            facts.layout(),
                        ),
                    ),
                    None => return Err(Rejection::Trap),
                },
                Phase::Assemble(call) => match &exports.assemble {
                    Some(assemble) => assemble.call_resumable(
                        &mut self.store,
                        (
                            call.length,
                            call.address,
                            call.decoder,
                            call.profile,
                            call.order,
                            call.destination,
                        ),
                    ),
                    None => return Err(Rejection::Trap),
                },
                Phase::Map => match (&exports.map, &self.map) {
                    (Some(map), Some(call)) => map.call_resumable(&mut self.store, call.length),
                    _ => return Err(Rejection::Trap),
                },
                Phase::Screen => match &exports.screen {
                    Some(call) => {
                        // A document is at most i64::MAX bytes long.
                        let length = self.store.data().document.len as i64;
                        call.call_resumable(&mut self.store, length)
                    }
                    None => return Err(Rejection::Trap),
                },
                Phase::AnswerInput(_) => match (&exports.input, &self.answer) {
                    // An answer has at most 1 MiB.
                    (Some(call), Some(answer)) => {
                        call.call_resumable(&mut self.store, answer.len() as i32)
                    }
                    _ => return Err(Rejection::Trap),
                },
                Phase::Answer(prompt) => match &exports.event {
                    Some(call) => {
                        let arguments = (i32::from(prompt), abi2::KEY_ANSWER);
                        call.call_resumable(&mut self.store, arguments)
                    }
                    None => return Err(Rejection::Trap),
                },
                Phase::ScreenKey(value, key) => match &exports.event {
                    Some(call) => call.call_resumable(&mut self.store, (value, key)),
                    None => return Err(Rejection::Trap),
                },
                Phase::Output(_) => exports.output.call_resumable(&mut self.store, ()),
                Phase::Finished | Phase::Failed => return Err(Rejection::Trap),
            },
        }
        .map_err(trap)?;
        self.used += slice - self.store.get_fuel().unwrap_or(0).min(slice);
        match call {
            TypedResumableCall::Finished(value) => self.finish_call(value),
            TypedResumableCall::OutOfFuel(call) => {
                self.pending = Some(Pending::OutOfFuel(call));
                Ok(None)
            }
            TypedResumableCall::HostTrap(call) => {
                if matches!(self.phase, Phase::Version) {
                    return Err(Rejection::Manifest(
                        "hiewbie_abi must return without host calls",
                    ));
                }
                let Some(request) = call.host_error().downcast_ref::<HostCall>().copied() else {
                    return Err(Rejection::Trap);
                };
                // A decoder sees only its arguments and the bytes of its batch.
                if matches!(
                    self.phase,
                    Phase::Decode(_) | Phase::Describe(_) | Phase::Profile(_)
                ) {
                    return Err(Rejection::Manifest("a decoder cannot call the host"));
                }
                if matches!(self.phase, Phase::Assemble(_)) {
                    return Err(Rejection::Manifest("an assembler cannot call the host"));
                }
                if matches!(self.phase, Phase::Map) && !matches!(request, HostCall::Read { .. }) {
                    return Err(Rejection::Manifest(
                        "an address map can only read the document",
                    ));
                }
                // Only an analysis, an event or a map may call the host, not
                // the ABI probes.
                if !matches!(
                    self.phase,
                    Phase::Analyze
                        | Phase::Event(_)
                        | Phase::Update(_)
                        | Phase::Map
                        | Phase::Screen
                        | Phase::Answer(_)
                        | Phase::ScreenKey(..)
                ) {
                    return Err(Rejection::Trap);
                }
                let value = match request {
                    HostCall::Read { offset, to, len } => {
                        Some(self.read_document(offset, to, len, document)?)
                    }
                    HostCall::Load { to, len } => Some(self.load_state(to, len)?),
                    HostCall::Store { from, len } => {
                        self.store_state(from, len)?;
                        None
                    }
                    HostCall::Emit { from, len } => {
                        self.emit(from, len)?;
                        None
                    }
                    HostCall::Replace {
                        offset,
                        removed,
                        from,
                        len,
                    } => {
                        self.replace(offset, removed, from, len)?;
                        None
                    }
                    HostCall::Names { from, to, len } => {
                        Some(self.load_text(|run| &run.names, from, to, len)?)
                    }
                    HostCall::Image { from, to, len } => {
                        Some(self.load_text(|run| &run.image, from, to, len)?)
                    }
                    HostCall::Argument { index, to, len } => {
                        Some(self.load_argument(index, to, len)?)
                    }
                    HostCall::ReadArgument {
                        index,
                        offset,
                        to,
                        len,
                    } => Some(self.read_argument(index, offset, to, len)?),
                    HostCall::Call { service, from, len } => {
                        let (name, service) = self.call_service(service, from, len)?;
                        self.pending = Some(Pending::Service(call, name, Box::new(service)));
                        return Ok(None);
                    }
                    HostCall::Reply { to, len } => Some(self.load_reply(to, len)?),
                    HostCall::Request { from, len } => {
                        let asked = Asked::Request(self.request(from, len)?);
                        self.pending = Some(Pending::Answer(call, Box::new(asked)));
                        return Ok(None);
                    }
                    HostCall::Execute { program, from, len } => {
                        let asked = Asked::Program(self.job(program, from, len)?);
                        self.pending = Some(Pending::Answer(call, Box::new(asked)));
                        return Ok(None);
                    }
                    HostCall::Response { to, len } => {
                        guest_range(to, len)?;
                        self.pending = Some(Pending::Body(call, to, len));
                        return Ok(None);
                    }
                    HostCall::Invocation { to, len } => Some(self.load_invocation(to, len)?),
                    HostCall::Progress { from, len } => {
                        self.report_progress(from, len)?;
                        None
                    }
                    HostCall::Show { from, len } => {
                        self.show(from, len)?;
                        None
                    }
                };
                self.pending = Some(Pending::Host(call, value));
                Ok(None)
            }
        }
    }

    /// What the run waits for, or `None` while it only needs more steps.
    ///
    /// For a request the caller asks the user, unless there is a decision for
    /// this module and the server of the request already. It then sends the
    /// request, or answers with [`Failure::Denied`]. The same holds for a
    /// program.
    pub fn wanted(&self) -> Option<Wanted<'_>> {
        match &self.pending {
            Some(Pending::Answer(_, asked)) if self.network.status.is_none() => {
                Some(match &**asked {
                    Asked::Request(request) => Wanted::Answer(request),
                    Asked::Program(job) => Wanted::Program(job),
                })
            }
            Some(Pending::Body(..)) if self.network.waits() => Some(Wanted::Body),
            _ => None,
        }
    }

    /// Pass on what the caller got for [`Self::wanted`]. An answer that the run
    /// does not wait for has no effect.
    pub fn answer(&mut self, answer: Answer) {
        let waits_for_status = match self.wanted() {
            Some(Wanted::Answer(_) | Wanted::Program(_)) => true,
            Some(Wanted::Body) => false,
            None => return,
        };
        match answer {
            Answer::Failed(failure, problem) if waits_for_status => {
                self.network.fail(failure, problem);
            }
            Answer::Failed(failure, problem) => {
                self.network.end = Some(failure.code());
                self.network.problem = Some(problem);
            }
            Answer::Status(status) if waits_for_status => self.succeed(status.into(), None),
            Answer::Exited(status, problem) if waits_for_status => {
                // A negative number tells the guest about a failure.
                self.succeed(status.max(0), problem);
            }
            Answer::Redirect(location) if waits_for_status => self.follow(&location),
            Answer::Body(bytes) if !waits_for_status => {
                if bytes.is_empty() {
                    self.network.end = Some(0);
                }
                self.network.body = bytes;
                self.network.read = 0;
            }
            Answer::Status(_) | Answer::Exited(..) | Answer::Redirect(_) | Answer::Body(_) => {}
        }
    }

    fn succeed(&mut self, status: i32, problem: Option<String>) {
        self.network.reset();
        self.network.status = Some(status);
        self.network.end = None;
        self.network.problem = problem;
    }

    fn follow(&mut self, location: &str) {
        let Some(Pending::Answer(_, asked)) = &mut self.pending else {
            return;
        };
        let Asked::Request(request) = &mut **asked else {
            return;
        };
        match request.clone().redirected(location, &self.origins) {
            Ok(_) if self.network.sent >= MAX_REQUESTS => {
                let problem = format!("the run sent {MAX_REQUESTS} requests already");
                self.network.fail(Failure::Redirect, problem);
            }
            Ok(next) => {
                self.network.sent += 1;
                *request = next;
            }
            Err(problem) => self.network.fail(Failure::Redirect, problem),
        }
    }

    /// Check a request before anyone is asked about it. It ends the answer of
    /// the last one.
    fn request(&mut self, from: i32, len: i32) -> Result<Request, Rejection> {
        let (from, len) = guest_range(from, len)?;
        if len > network::MAX_REQUEST_BYTES {
            return Err(Rejection::Request("it has more than 1 MiB".into()));
        }
        self.charge(len)?;
        let request = Request::parse(&self.guest_bytes(from, len)?, &self.origins)?;
        if self.network.sent == MAX_REQUESTS {
            return Err(Rejection::Request(format!(
                "the run sent {MAX_REQUESTS} already"
            )));
        }
        self.network.sent += 1;
        self.network.reset();
        Ok(request)
    }

    /// Check a call of `hiewbie.execute` before anyone is asked about it. It
    /// ends the answer of the last request or program.
    fn job(&mut self, program: i32, from: i32, len: i32) -> Result<Job, Rejection> {
        let refused = |reason: String| Rejection::Program(reason);
        let command = usize::try_from(program)
            .ok()
            .and_then(|program| self.programs.get(program))
            .ok_or_else(|| refused(format!("the manifest has no program {program}")))?
            .clone();
        let (from, len) = guest_range(from, len)?;
        if len > network::MAX_PROGRAM_INPUT_BYTES {
            return Err(refused("its input has more than 1 MiB".into()));
        }
        self.charge(len)?;
        let input = self.guest_bytes(from, len)?;
        if self.network.sent == MAX_REQUESTS {
            return Err(refused(format!("the run started {MAX_REQUESTS} already")));
        }
        self.network.sent += 1;
        self.network.reset();
        Ok(Job { command, input })
    }

    /// Resume a guest that waits for the network once the host has an answer.
    fn take_answer(&mut self) -> Result<(), Rejection> {
        self.pending = match self.pending.take() {
            Some(Pending::Answer(call, request)) => Some(match self.network.status.take() {
                Some(status) => Pending::Host(call, Some(status)),
                None => Pending::Answer(call, request),
            }),
            Some(Pending::Body(call, to, len)) if self.network.waits() => {
                Some(Pending::Body(call, to, len))
            }
            Some(Pending::Body(call, to, len)) => {
                let count = self.load_body(to, len)?;
                Some(Pending::Host(call, Some(count)))
            }
            other => other,
        };
        Ok(())
    }

    /// Copy unread bytes of the answer into guest memory and return how many,
    /// or what comes after the last one.
    fn load_body(&mut self, to: i32, len: i32) -> Result<i32, Rejection> {
        let (to, wanted) = guest_range(to, len)?;
        let unread = self.network.body.len() - self.network.read;
        let len = wanted.min(unread).min(MAX_GUEST_READ_BYTES);
        self.charge(len)?;
        if unread == 0 {
            return Ok(self.network.end.unwrap_or(0));
        }
        let from = self.network.read;
        self.exports
            .memory
            .write(&mut self.store, to, &self.network.body[from..from + len])
            .map_err(|_| Rejection::MemoryLimit)?;
        self.network.read += len;
        Ok(len as i32)
    }

    /// Charge the guest for a host call that copies `len` bytes.
    fn charge(&mut self, len: usize) -> Result<(), Rejection> {
        self.used += READ_FUEL + len as u64;
        if self.used > self.budget {
            return Err(Rejection::Fuel);
        }
        Ok(())
    }

    /// Copy document bytes into guest memory and return how many. The count
    /// is short at the end of the document and for an oversized request.
    fn read_document(
        &mut self,
        offset: i64,
        to: i32,
        len: i32,
        document: &mut Reader<'_>,
    ) -> Result<i32, Rejection> {
        let offset = u64::try_from(offset).map_err(|_| Rejection::MemoryLimit)?;
        let (to, wanted) = guest_range(to, len)?;
        let left = self.store.data().document.len.saturating_sub(offset);
        let len = wanted
            .min(MAX_GUEST_READ_BYTES)
            .min(usize::try_from(left).unwrap_or(usize::MAX));
        self.charge(len)?;
        if len > 0 {
            let mut bytes = vec![0; len];
            document(offset, &mut bytes).map_err(Rejection::Read)?;
            self.overlay(offset, &mut bytes);
            self.exports
                .memory
                .write(&mut self.store, to, &bytes)
                .map_err(|_| Rejection::MemoryLimit)?;
        }
        Ok(len as i32)
    }

    /// Put the bytes that this run has proposed over what it reads. A range of
    /// another length has no place in the document as it is, so it stays out.
    fn overlay(&self, offset: u64, bytes: &mut [u8]) {
        for range in self.replaced.iter().flatten() {
            if range.removed != range.bytes.len() as u64 {
                continue;
            }
            for (at, byte) in (range.offset.get()..).zip(&range.bytes) {
                let slot = at
                    .checked_sub(offset)
                    .and_then(|at| usize::try_from(at).ok())
                    .and_then(|at| bytes.get_mut(at));
                if let Some(slot) = slot {
                    *slot = *byte;
                }
            }
        }
    }

    /// Copy the start of the private data into guest memory and return the
    /// length of all of it, so a guest can tell that its buffer is too small.
    fn load_state(&mut self, to: i32, len: i32) -> Result<i32, Rejection> {
        let (to, wanted) = guest_range(to, len)?;
        let len = wanted.min(self.state.len());
        self.charge(len)?;
        self.exports
            .memory
            .write(&mut self.store, to, &self.state[..len])
            .map_err(|_| Rejection::MemoryLimit)?;
        i32::try_from(self.state.len()).map_err(|_| Rejection::StateSize)
    }

    /// Replace the private data of this run.
    fn store_state(&mut self, from: i32, len: i32) -> Result<(), Rejection> {
        let (from, len) = guest_range(from, len)?;
        if len > MAX_STATE_BYTES {
            return Err(Rejection::StateSize);
        }
        self.charge(len)?;
        self.state = self.guest_bytes(from, len)?;
        Ok(())
    }

    /// Start a fresh instance of a service on a request. It gets those bytes
    /// and nothing else, and the rest of this call's budget.
    fn call_service(
        &mut self,
        index: i32,
        from: i32,
        len: i32,
    ) -> Result<(String, Self), Rejection> {
        let plugin = usize::try_from(index)
            .ok()
            .and_then(|index| self.services.get(index))
            .cloned()
            .ok_or(Rejection::Trap)?;
        let (from, len) = guest_range(from, len)?;
        if len > MAX_INPUT_BYTES {
            return Err(Rejection::InputSize);
        }
        self.charge(len)?;
        let request = self.guest_bytes(from, len)?;
        let name = plugin.provides.as_ref().map(Service::to_string);
        let name = name.unwrap_or_default();
        let none = DocumentInfo { len: 0, cursor: 0 };
        let service = plugin
            .begin(request, none, Access::Read, self.budget - self.used, false)
            .map_err(|reason| service_failure(&name, reason))?;
        // Creating the instance clears its memory, which costs no fuel.
        let memory = service.exports.memory.data_size(&service.store) as u64;
        self.used += service.used + memory / MEMORY_BYTES_PER_FUEL;
        Ok((name, service))
    }

    /// Run one slice of a service and charge it to this call.
    fn step_service(&mut self, elapsed: Duration) -> Result<(), Rejection> {
        let Some(Pending::Service(call, name, mut service)) = self.pending.take() else {
            return Err(Rejection::Trap);
        };
        service.run_time = self.run_time;
        service.budget = service.used + self.budget.saturating_sub(self.used);
        let before = service.used;
        let result = service.advance(elapsed, &mut no_document);
        self.used += service.used - before;
        self.pending = Some(
            if result
                .map_err(|reason| service_failure(&name, reason))?
                .is_some()
            {
                self.reply = service.reply;
                Pending::Host(call, Some(self.reply.len() as i32))
            } else {
                Pending::Service(call, name, service)
            },
        );
        Ok(())
    }

    /// Copy the start of the last reply and return its whole length.
    fn load_reply(&mut self, to: i32, len: i32) -> Result<i32, Rejection> {
        let (to, wanted) = guest_range(to, len)?;
        let len = wanted.min(self.reply.len());
        self.charge(len)?;
        self.exports
            .memory
            .write(&mut self.store, to, &self.reply[..len])
            .map_err(|_| Rejection::MemoryLimit)?;
        Ok(self.reply.len() as i32)
    }

    /// Keep what the guest says about its progress for the host to show.
    fn report_progress(&mut self, from: i32, len: i32) -> Result<(), Rejection> {
        const LIMITS: &str = "progress must be printable and at most 40 characters";
        let (from, len) = guest_range(from, len)?;
        if len > 4 * MAX_PROGRESS_CHARS {
            return Err(Rejection::Output(LIMITS));
        }
        self.charge(len)?;
        let text = String::from_utf8(self.guest_bytes(from, len)?)
            .ok()
            .and_then(|text| label(&text, MAX_PROGRESS_CHARS).ok())
            .ok_or(Rejection::Output(LIMITS))?;
        self.progress = Some(text);
        Ok(())
    }

    /// Keep what the analysis found so far for the host to show. It has the
    /// form and the limits of a report.
    fn show(&mut self, from: i32, len: i32) -> Result<(), Rejection> {
        let (from, len) = guest_range(from, len)?;
        if !matches!(self.phase, Phase::Analyze) {
            return Err(Rejection::Output(
                "only the analysis may show results early",
            ));
        }
        if len > MAX_OUTPUT_BYTES {
            return Err(Rejection::Output(REPORT_LENGTH));
        }
        self.charge(len)?;
        let report = self.guest_bytes(from, len)?;
        self.shown = Some(parse_report(&report, self.extent, &self.rights)?);
        Ok(())
    }

    /// Copy one argument into guest memory and return its whole length.
    fn load_argument(&mut self, index: i32, to: i32, len: i32) -> Result<i32, Rejection> {
        self.copy_argument(index, 0, to, len, usize::MAX)
            .map(|(_, whole)| whole as i32)
    }

    /// Copy a part of one argument into guest memory and return its length. As
    /// with [`Self::read_document`], a long part is short.
    fn read_argument(
        &mut self,
        index: i32,
        offset: i64,
        to: i32,
        len: i32,
    ) -> Result<i32, Rejection> {
        let offset = u64::try_from(offset).map_err(|_| Rejection::MemoryLimit)?;
        let offset = usize::try_from(offset).unwrap_or(usize::MAX);
        self.copy_argument(index, offset, to, len, MAX_GUEST_READ_BYTES)
            .map(|(copied, _)| copied as i32)
    }

    /// Returns how many bytes it copied, and the length of the argument.
    fn copy_argument(
        &mut self,
        index: i32,
        offset: usize,
        to: i32,
        len: i32,
        limit: usize,
    ) -> Result<(usize, usize), Rejection> {
        let value = usize::try_from(index)
            .ok()
            .and_then(|index| self.arguments.get(index))
            .ok_or(Rejection::Trap)?;
        let (to, len) = guest_range(to, len)?;
        let whole = value.len();
        let part = &value[offset.min(whole)..];
        let part = part[..len.min(limit).min(part.len())].to_vec();
        self.charge(part.len())?;
        self.exports
            .memory
            .write(&mut self.store, to, &part)
            .map_err(|_| Rejection::MemoryLimit)?;
        Ok((part.len(), whole))
    }

    /// Copy a text of the host from a position on into guest memory and return
    /// the length of the whole text.
    fn load_text(
        &mut self,
        text: fn(&Self) -> &str,
        from: i32,
        to: i32,
        len: i32,
    ) -> Result<i32, Rejection> {
        let (from, _) = guest_range(from, 0)?;
        let (to, len) = guest_range(to, len)?;
        let rest = text(self).as_bytes().get(from..).unwrap_or_default();
        let copied = rest[..len.min(rest.len())].to_vec();
        self.charge(copied.len())?;
        self.exports
            .memory
            .write(&mut self.store, to, &copied)
            .map_err(|_| Rejection::MemoryLimit)?;
        i32::try_from(text(self).len()).map_err(|_| Rejection::MemoryLimit)
    }

    /// Copy the ABI 2 invocation identity and return its whole UTF-8 length.
    fn load_invocation(&mut self, to: i32, len: i32) -> Result<i32, Rejection> {
        let (to, len) = guest_range(to, len)?;
        let copied = self.invocation.as_bytes()[..len.min(self.invocation.len())].to_vec();
        self.charge(copied.len())?;
        self.exports
            .memory
            .write(&mut self.store, to, &copied)
            .map_err(|_| Rejection::MemoryLimit)?;
        i32::try_from(self.invocation.len()).map_err(|_| Rejection::MemoryLimit)
    }

    /// Append to the data this call derives.
    fn emit(&mut self, from: i32, len: i32) -> Result<(), Rejection> {
        let (from, len) = guest_range(from, len)?;
        if len > MAX_DERIVED_BYTES - self.derived.len() {
            return Err(Rejection::DerivedSize);
        }
        self.charge(len)?;
        let bytes = self.guest_bytes(from, len)?;
        self.derived.extend(bytes);
        Ok(())
    }

    /// Note one range to replace. The bytes are copied now, so the guest may
    /// reuse its buffer.
    fn replace(&mut self, offset: i64, removed: i64, from: i32, len: i32) -> Result<(), Rejection> {
        const RANGE: Rejection =
            Rejection::Output("replaced ranges must be inside the input, in order, and apart");
        let (from, len) = guest_range(from, len)?;
        let (Ok(start), Ok(removed)) = (u64::try_from(offset), u64::try_from(removed)) else {
            return Err(RANGE);
        };
        if start
            .checked_add(removed)
            .is_none_or(|end| end > self.extent)
        {
            return Err(RANGE);
        }
        let Some(replaced) = &self.replaced else {
            return Err(Rejection::Output("only the analysis may replace a range"));
        };
        if replaced.last().is_some_and(|last| {
            let last_start = last.offset.get();
            start == last_start || start < last_start + last.removed
        }) {
            return Err(RANGE);
        }
        let earlier: usize = replaced.iter().map(|range| range.bytes.len()).sum();
        if replaced.len() == MAX_REPLACED_RANGES
            || len > MAX_EDIT_BYTES
            || earlier + len > MAX_REPLACEMENT_BYTES
        {
            return Err(Rejection::ReplacementSize);
        }
        self.charge(len)?;
        let bytes = self.guest_bytes(from, len)?;
        if let Some(replaced) = &mut self.replaced {
            replaced.push(LiteralReplacement {
                offset: FileOffset::new(start),
                removed,
                bytes,
            });
        }
        Ok(())
    }

    /// Copy guest memory. The caller bounds `len`.
    fn guest_bytes(&self, from: usize, len: usize) -> Result<Vec<u8>, Rejection> {
        let mut bytes = vec![0; len];
        self.exports
            .memory
            .read(&self.store, from, &mut bytes)
            .map_err(|_| Rejection::MemoryLimit)?;
        Ok(bytes)
    }

    fn finish_call(&mut self, value: i32) -> Result<Option<Report>, Rejection> {
        let pointer = || usize::try_from(value).map_err(|_| Rejection::MemoryLimit);
        self.phase = match self.phase {
            Phase::Version => {
                self.abi_contract.check(value)?;
                self.abi = value;
                if let Some(DecoderCall::Profile(call)) = &self.decode {
                    Phase::Profile(*call)
                } else if self.map.is_some() {
                    Phase::Map
                } else if self.draws {
                    Phase::Screen
                } else if self.exports.input.is_none() || self.reads_document {
                    Phase::Analyze
                } else {
                    Phase::Input
                }
            }
            Phase::Input => {
                self.input_at = pointer()?;
                self.exports
                    .memory
                    .write(&mut self.store, self.input_at, &self.input)
                    .map_err(|_| Rejection::MemoryLimit)?;
                match &self.decode {
                    Some(DecoderCall::Decode(call, _)) => Phase::Decode(*call),
                    Some(DecoderCall::Describe(call)) => Phase::Describe(*call),
                    Some(DecoderCall::Configure(decoder)) => Phase::Configure(*decoder),
                    Some(DecoderCall::Assemble(call)) => Phase::Assemble(*call),
                    _ => Phase::Analyze,
                }
            }
            Phase::Profile(_) => {
                self.chosen = Some(value);
                self.phase = Phase::Finished;
                return Ok(Some(Report::default()));
            }
            Phase::AnswerInput(prompt) => {
                let at = pointer()?;
                let answer = self.answer.as_deref().unwrap_or_default();
                self.exports
                    .memory
                    .write(&mut self.store, at, answer)
                    .map_err(|_| Rejection::MemoryLimit)?;
                Phase::Answer(prompt)
            }
            Phase::Analyze if self.serves => Phase::Output(
                usize::try_from(value)
                    .ok()
                    .filter(|len| *len <= MAX_INPUT_BYTES)
                    .ok_or(Rejection::Output(
                        "the reply length is negative or exceeds 64 KiB",
                    ))?,
            ),
            Phase::Describe(_) => Phase::Output(
                usize::try_from(value)
                    .ok()
                    .filter(|len| {
                        *len <= hiewbie_core::instructions::MAX_INSTRUCTION_DESCRIPTION_BYTES
                    })
                    .ok_or(Rejection::Decoded(
                        "the instruction description is too long",
                    ))?,
            ),
            Phase::Analyze
            | Phase::Event(_)
            | Phase::Update(_)
            | Phase::Decode(_)
            | Phase::Configure(_)
            | Phase::Assemble(_)
            | Phase::Map
            | Phase::Screen
            | Phase::Answer(_)
            | Phase::ScreenKey(..) => Phase::Output(
                usize::try_from(value)
                    .ok()
                    .filter(|len| *len <= MAX_OUTPUT_BYTES)
                    .ok_or(Rejection::Output(REPORT_LENGTH))?,
            ),
            Phase::Output(len) => {
                let mut report = vec![0; len];
                self.exports
                    .memory
                    .read(&self.store, pointer()?, &mut report)
                    .map_err(|_| Rejection::MemoryLimit)?;
                if let Some(DecoderCall::Describe(_)) = &self.decode {
                    self.reply = report;
                    self.phase = Phase::Finished;
                    return Ok(Some(Report::default()));
                }
                if let Some(DecoderCall::Configure(_)) = &self.decode {
                    self.configured = Some(decoder::parse_configure_reply(&report)?);
                    self.phase = Phase::Finished;
                    return Ok(Some(Report::default()));
                }
                if let Some(DecoderCall::Assemble(_)) = &self.decode {
                    self.assembled = Some(assembler::parse_assemble_reply(&report)?);
                    self.phase = Phase::Finished;
                    return Ok(Some(Report::default()));
                }
                if let Some(DecoderCall::Decode(call, architecture)) = &self.decode {
                    let (state, first) = call.records.unwrap_or_default();
                    let (state, window) = self.input.split_at(state.min(self.input.len()));
                    let (before, bytes) = window.split_at(call.before.min(window.len()));
                    let request = DecodeRequest {
                        architecture,
                        profile: usize::try_from(call.profile).ok(),
                        address: hiewbie_core::formats::VirtualAddress::new(call.address as u64),
                        before,
                        bytes,
                        endian: call.endian,
                        count: usize::try_from(call.count).unwrap_or(0),
                        records: call.records.map(|_| RecordWindow { state, first }),
                    };
                    self.decoded = Some(decoder::parse_reply(&report, &request)?);
                    self.phase = Phase::Finished;
                    return Ok(Some(Report::default()));
                }
                if let Some(call) = &self.map {
                    let request = hiewbie_core::address_map::MapRequest {
                        space: &call.space,
                        document_len: self.store.data().document.len,
                        banks: &call.banks,
                    };
                    self.mapped = Some(address_map::parse_map_reply(&report, &request)?);
                    self.phase = Phase::Finished;
                    return Ok(Some(Report::default()));
                }
                if self.serves {
                    self.reply = report;
                    self.phase = Phase::Finished;
                    return Ok(Some(Report::default()));
                }
                if self.draws {
                    self.answer = None;
                    let rights = screen::ScreenRights {
                        edits: self.rights.screens,
                        output: self.output,
                        document_len: self.extent,
                    };
                    let mut report = screen::parse_screen_reply(&report, rights)?;
                    let derived = std::mem::take(&mut self.derived);
                    let stores = report.screen.as_ref().is_some_and(|screen| {
                        screen.prompt.as_ref().is_some_and(|prompt| {
                            prompt.kind == hiewbie_core::extension_screen::PromptKind::Store
                        })
                    });
                    if stores == derived.is_empty() {
                        return Err(Rejection::Output(
                            "a store prompt and the data to store come in the same call",
                        ));
                    }
                    report.derived = stores.then_some(derived);
                    report.problem = self.network.problem.take();
                    if self.state != self.saved_state {
                        self.saved_state.clone_from(&self.state);
                        report.stored = Some(self.state.clone());
                    }
                    self.phase = Phase::Finished;
                    return Ok(Some(report));
                }
                if self.pixels {
                    let proposals = match (self.rights.cells, std::mem::take(&mut self.acting)) {
                        (false, _) => pixels::Proposals::Refused,
                        (true, false) => pixels::Proposals::NotAKey,
                        (true, true) => pixels::Proposals::Allowed,
                    };
                    let mut report = pixels::parse_pixel_reply(&report, self.extent, proposals)?;
                    report.problem = self.network.problem.take();
                    if self.state != self.saved_state {
                        self.saved_state.clone_from(&self.state);
                        report.stored = Some(self.state.clone());
                    }
                    self.phase = Phase::Finished;
                    return Ok(Some(report));
                }
                let mut report = parse_report(&report, self.extent, &self.rights)?;
                report.interactive = self.takes_row_events() && !report.view.is_empty();
                // Only the analysis proposes an edit, never an event.
                let access = std::mem::replace(&mut self.access, Access::Read);
                if access == Access::Edit {
                    // Wasm memory never moves or shrinks, so the address the
                    // guest gave for its input still names the same bytes.
                    let mut edited = vec![0; self.input.len()];
                    self.exports
                        .memory
                        .read(&self.store, self.input_at, &mut edited)
                        .map_err(|_| Rejection::MemoryLimit)?;
                    report.edited = (edited != self.input).then_some(Edited::Input(edited));
                }
                if let Some(ranges) = self.replaced.take().filter(|ranges| !ranges.is_empty()) {
                    report.edited = Some(Edited::Ranges(ranges));
                }
                let derived = std::mem::take(&mut self.derived);
                if self.output == Some(OutputKind::Text)
                    && (derived.contains(&0) || std::str::from_utf8(&derived).is_err())
                {
                    return Err(Rejection::Output(
                        "the text output is not UTF-8 or contains a NUL",
                    ));
                }
                report.derived = (!derived.is_empty()).then_some(derived);
                report.check_members(&self.rights, self.output)?;
                report.problem = self.network.problem.take();
                if self.state != self.saved_state {
                    self.saved_state.clone_from(&self.state);
                    report.stored = Some(self.state.clone());
                }
                self.phase = Phase::Finished;
                return Ok(Some(report));
            }
            Phase::Finished | Phase::Failed => return Err(Rejection::Trap),
        };
        Ok(None)
    }
}

/// A failed service ends the run of the module that called it. The limits are
/// those of the whole run, so they need no name.
fn service_failure(service: &str, reason: Rejection) -> Rejection {
    match reason {
        Rejection::Fuel | Rejection::Deadline(_) | Rejection::Canceled => reason,
        reason => Rejection::Service(service.to_owned(), Box::new(reason)),
    }
}

/// An address and a length from the guest.
fn guest_range(address: i32, len: i32) -> Result<(usize, usize), Rejection> {
    let checked = |value: i32| usize::try_from(value).map_err(|_| Rejection::MemoryLimit);
    Ok((checked(address)?, checked(len)?))
}

/// The reader for a module that received its bytes up front.
fn no_document(_: u64, _: &mut [u8]) -> Result<(), String> {
    Err("no document".into())
}

const DOCUMENT_IMPORTS: [&str; 3] = ["document_len", "cursor", "read"];
const STORAGE_IMPORTS: [&str; 2] = ["load", "store"];
const OUTPUT_IMPORTS: [&str; 1] = ["emit"];
const ARGUMENT_IMPORTS: [&str; 1] = ["argument"];
const LARGE_FILE_IMPORTS: [&str; 1] = ["read_argument"];
const REPLACE_IMPORTS: [&str; 1] = ["replace"];
const NAMES_IMPORTS: [&str; 1] = ["names"];
const IMAGE_IMPORTS: [&str; 1] = ["image"];
const VIEW_IMPORTS: [&str; 3] = ["view_columns", "view_rows", "view_column"];
const PROGRESS_IMPORTS: [&str; 1] = ["progress"];
const SHOW_IMPORTS: [&str; 1] = ["show"];
const SERVICE_IMPORTS: [&str; 2] = ["call", "reply"];
const REQUEST_IMPORTS: [&str; 1] = ["request"];
const EXECUTE_IMPORTS: [&str; 1] = ["execute"];
const RESPONSE_IMPORTS: [&str; 1] = ["response"];

/// Whether the host provides this import, with its exact type.
fn provided(import: &wasmi::ImportType<'_>) -> bool {
    use ValType::{I32, I64};
    let Some(ty) = import.ty().func() else {
        return false;
    };
    let (params, results): (&[ValType], &[ValType]) = match (import.module(), import.name()) {
        ("hiewbie", "document_len" | "cursor") => (&[], &[I64]),
        ("hiewbie", "view_columns" | "view_rows" | "view_column") => (&[], &[I32]),
        ("hiewbie", "context") => (&[I32], &[I64]),
        ("hiewbie", "invocation") => (&[I32, I32], &[I32]),
        ("hiewbie", "read") => (&[I64, I32, I32], &[I32]),
        ("hiewbie", "load" | "reply" | "request" | "response") => (&[I32, I32], &[I32]),
        ("hiewbie", "store" | "emit" | "progress" | "show") => (&[I32, I32], &[]),
        ("hiewbie", "argument" | "names" | "image" | "call" | "execute") => {
            (&[I32, I32, I32], &[I32])
        }
        ("hiewbie", "read_argument") => (&[I32, I64, I32, I32], &[I32]),
        ("hiewbie", "replace") => (&[I64, I64, I32, I32], &[]),
        _ => return false,
    };
    ty.params() == params && ty.results() == results
}

/// The host functions of plugin ABIs 1 and 2. All but `request` and `execute` give no
/// access beyond the open document and the extension's own private data, so a
/// module needs no permission for them.
fn imports(engine: &Engine) -> Result<Linker<Host>, wasmi::errors::LinkerError> {
    let mut linker = Linker::new(engine);
    // A document is at most i64::MAX bytes long, as file offsets are.
    linker
        .func_wrap("hiewbie", "document_len", |caller: Caller<'_, Host>| {
            caller.data().document.len as i64
        })?
        .func_wrap("hiewbie", "cursor", |caller: Caller<'_, Host>| {
            caller.data().document.cursor as i64
        })?
        .func_wrap("hiewbie", "view_columns", |caller: Caller<'_, Host>| {
            i32::from(caller.data().view.columns)
        })?
        .func_wrap("hiewbie", "view_rows", |caller: Caller<'_, Host>| {
            i32::from(caller.data().view.rows)
        })?
        .func_wrap("hiewbie", "view_column", |caller: Caller<'_, Host>| {
            caller.data().column as i32
        })?
        .func_wrap(
            "hiewbie",
            "context",
            |caller: Caller<'_, Host>, kind: i32| {
                let host = caller.data();
                kind.checked_sub(abi2::CONTEXT_BANK)
                    .and_then(|slot| usize::try_from(slot).ok())
                    .and_then(|slot| host.banks.get(slot))
                    .copied()
                    .unwrap_or_else(|| host.context.value(kind))
            },
        )?
        .func_wrap(
            "hiewbie",
            "invocation",
            |to: i32, len: i32| -> Result<i32, wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Invocation { to, len }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "read",
            |offset: i64, to: i32, len: i32| -> Result<i32, wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Read { offset, to, len }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "load",
            |to: i32, len: i32| -> Result<i32, wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Load { to, len }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "store",
            |from: i32, len: i32| -> Result<(), wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Store { from, len }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "emit",
            |from: i32, len: i32| -> Result<(), wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Emit { from, len }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "replace",
            |offset: i64, removed: i64, from: i32, len: i32| -> Result<(), wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Replace {
                    offset,
                    removed,
                    from,
                    len,
                }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "names",
            |from: i32, to: i32, len: i32| -> Result<i32, wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Names { from, to, len }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "image",
            |from: i32, to: i32, len: i32| -> Result<i32, wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Image { from, to, len }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "argument",
            |index: i32, to: i32, len: i32| -> Result<i32, wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Argument { index, to, len }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "read_argument",
            |index: i32, offset: i64, to: i32, len: i32| -> Result<i32, wasmi::Error> {
                Err(wasmi::Error::host(HostCall::ReadArgument {
                    index,
                    offset,
                    to,
                    len,
                }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "call",
            |service: i32, from: i32, len: i32| -> Result<i32, wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Call { service, from, len }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "reply",
            |to: i32, len: i32| -> Result<i32, wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Reply { to, len }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "request",
            |from: i32, len: i32| -> Result<i32, wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Request { from, len }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "execute",
            |program: i32, from: i32, len: i32| -> Result<i32, wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Execute { program, from, len }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "response",
            |to: i32, len: i32| -> Result<i32, wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Response { to, len }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "progress",
            |from: i32, len: i32| -> Result<(), wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Progress { from, len }))
            },
        )?
        .func_wrap(
            "hiewbie",
            "show",
            |from: i32, len: i32| -> Result<(), wasmi::Error> {
                Err(wasmi::Error::host(HostCall::Show { from, len }))
            },
        )?;
    Ok(linker)
}

fn trap(error: wasmi::Error) -> Rejection {
    match error.as_trap_code() {
        Some(TrapCode::OutOfFuel) => Rejection::Fuel,
        Some(TrapCode::GrowthOperationLimited) => Rejection::MemoryLimit,
        _ => Rejection::Trap,
    }
}

fn printable(text: &str) -> String {
    text.chars()
        .take(40)
        .map(|c| if (' '..='~').contains(&c) { c } else { '?' })
        .collect()
}

/// Parse a report: UTF-8 lines of `F <offset> <length> <label>` for findings
/// and `N <offset> <length> <name>` for findings that name a place, at most one `M <text>` message, and view rows: `V <text>` for plain text
/// and `G <offset> <length> <text>` for a row that goes to a range. Numbers
/// are decimal. `K <color>` gives the finding before it a color, and
/// `S <column> <length> <style>` styles a part of the row before it.
/// `D <path> <type> <value>` says which parsed field the row before it shows.
/// `U <key> <reason>` says that a key of the manifest, one of `actions`, does
/// nothing in this view. `X <reason>` alone, instead of a report, says why the
/// module has no answer.
fn parse_report(report: &[u8], input_len: u64, rights: &Rights) -> Result<Report, Rejection> {
    let text =
        std::str::from_utf8(report).map_err(|_| Rejection::Output("the report is not UTF-8"))?;
    if let Some(reason) = text.strip_prefix("X ") {
        let reason = reason.strip_suffix('\n').unwrap_or(reason);
        return Err(Rejection::Refused(label(reason, MAX_MESSAGE_CHARS)?));
    }
    let mut parsed = Report::default();
    let mut paths = HashSet::new();
    for line in text.lines() {
        if let Some(message) = line.strip_prefix("M ") {
            if parsed.message.is_some() {
                return Err(Rejection::Output("more than one message"));
            }
            parsed.message = Some(label(message, MAX_MESSAGE_CHARS)?);
        } else if let Some((is_name, finding)) = [("F ", false), ("N ", true)]
            .into_iter()
            .find_map(|(record, is_name)| Some((is_name, line.strip_prefix(record)?)))
        {
            if parsed.findings.len() == MAX_FINDINGS {
                return Err(Rejection::Output("more than 4096 findings"));
            }
            let (offset, len, rest) = range(finding, input_len, FINDING_RANGE)?;
            let label = label(rest, MAX_LABEL_CHARS)?;
            parsed.findings.push(Finding {
                offset,
                len,
                label,
                is_name,
                color: None,
            });
        } else if line == "V"
            || ["V ", "G ", "C "]
                .iter()
                .any(|record| line.starts_with(record))
        {
            if parsed.view.len() == MAX_VIEW_ROWS {
                return Err(Rejection::Output("more than 4096 view rows"));
            }
            let fields = line.get(2..).unwrap_or("");
            let row = if line.starts_with('V') {
                ViewRow {
                    text: view_text(fields)?,
                    link: None,
                    command: None,
                    effect: None,
                    styles: Vec::new(),
                    parts: Vec::new(),
                    field: None,
                }
            } else {
                let is_command = line.starts_with('C');
                let (link, rest) = match fields.strip_prefix("- - ") {
                    Some(rest) if is_command => (None, rest),
                    _ => {
                        let (offset, len, rest) = range(fields, input_len, VIEW_RANGE)?;
                        (Some((offset, len)), rest)
                    }
                };
                let (command, effect, text) = if is_command {
                    let (name, text) = rest.split_once(' ').unwrap_or((rest, ""));
                    if let Some(effect) = RowEffect::parse(name, rights)? {
                        (None, Some(effect), text)
                    } else {
                        let command = RowCommand::parse(name)
                            .ok_or(Rejection::Output("a view row names an unknown command"))?;
                        if link.is_none() && command.needs_range() {
                            return Err(Rejection::Output(
                                "the command of a view row needs an offset and a length",
                            ));
                        }
                        (Some(command), None, text)
                    }
                } else {
                    (None, None, rest)
                };
                ViewRow {
                    text: view_text(text)?,
                    link,
                    command,
                    effect,
                    styles: Vec::new(),
                    parts: Vec::new(),
                    field: None,
                }
            };
            parsed.view.push(row);
        } else if let Some(name) = line.strip_prefix("K ") {
            let color = MarkColor::ALL
                .into_iter()
                .find(|color| color.name() == name);
            let color = color.ok_or(Rejection::Output("a finding has an unknown color"))?;
            let finding = parsed
                .findings
                .last_mut()
                .ok_or(Rejection::Output("a color needs a finding before it"))?;
            if finding.color.replace(color).is_some() {
                return Err(Rejection::Output("a finding has more than one color"));
            }
        } else if let Some(span) = line.strip_prefix("S ") {
            let row = parsed
                .view
                .last_mut()
                .ok_or(Rejection::Output("a style needs a view row before it"))?;
            let span = styled_span(span)?;
            if row
                .styles
                .last()
                .is_some_and(|last| last.start + last.len > span.start)
            {
                return Err(Rejection::Output(
                    "the styles of a view row must be in order and not overlap",
                ));
            }
            row.styles.push(span);
        } else if let Some(part) = line.strip_prefix("L ") {
            let row = parsed
                .view
                .last_mut()
                .filter(|row| row.command.is_none() && row.effect.is_none())
                .ok_or(Rejection::Output(
                    "a linked part needs a view row without a command before it",
                ))?;
            let part = linked_part(part, input_len)?;
            let after = row.parts.last().map_or(0, |last| last.start + last.len);
            if part.start < after || part.start + part.len > row.text.chars().count() {
                return Err(Rejection::Output(
                    "the linked parts of a view row must be in order, inside its text and not overlap",
                ));
            }
            row.parts.push(part);
        } else if let Some(field) = line.strip_prefix("D ") {
            let field = parsed_field(field)?;
            if !paths.insert(field.path.clone()) {
                return Err(Rejection::Output("two fields have the same path"));
            }
            let row = parsed
                .view
                .last_mut()
                .ok_or(Rejection::Output("a field needs a view row before it"))?;
            if row.field.replace(field).is_some() {
                return Err(Rejection::Output("a view row has more than one field"));
            }
        } else if let Some(line) = line.strip_prefix("U ") {
            let (name, reason) = line.split_once(' ').unwrap_or((line, ""));
            let key = ActionKey::parse(name)
                .filter(|key| rights.actions.contains(key))
                .ok_or(Rejection::Output(
                    "an unavailable key needs a key= line of the manifest",
                ))?;
            if parsed.unavailable.iter().any(|(other, _)| *other == key) {
                return Err(Rejection::Output("a key is unavailable more than once"));
            }
            parsed
                .unavailable
                .push((key, label(reason, MAX_REASON_CHARS)?));
        } else if !line.is_empty() {
            return Err(Rejection::Output("unknown record"));
        }
    }
    Ok(parsed)
}

const REPORT_LENGTH: &str = "the report length is negative or exceeds 256 KiB";

/// Rejections for a malformed range and one outside the input.
const FINDING_RANGE: [&str; 2] = [
    "a finding needs a decimal offset and length",
    "a finding lies outside the analyzed bytes",
];
const VIEW_RANGE: [&str; 2] = [
    "a view row needs a decimal offset and length",
    "a view row lies outside the analyzed bytes",
];

/// A number in decimal digits only.
fn decimal(text: &str) -> Option<u64> {
    (!text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

/// Read `<offset> <length> <rest>` and check that the range is nonempty and
/// lies inside the input.
fn range<'a>(
    fields: &'a str,
    input_len: u64,
    [malformed, outside]: [&'static str; 2],
) -> Result<(u64, u64, &'a str), Rejection> {
    let mut fields = fields.splitn(3, ' ');
    let number = |field: Option<&str>| field.and_then(decimal).ok_or(Rejection::Output(malformed));
    let offset = number(fields.next())?;
    let len = number(fields.next())?;
    if len == 0 || offset.checked_add(len).is_none_or(|end| end > input_len) {
        return Err(Rejection::Output(outside));
    }
    Ok((offset, len, fields.next().unwrap_or("")))
}

/// Read `<column> <length> <style>`, in characters of the row.
fn styled_span(fields: &str) -> Result<StyledSpan, Rejection> {
    const FORM: &str = "a style needs a column, a length and one of the style names";
    let (start, len, name) = range(fields, MAX_VIEW_ROW_CHARS as u64, [FORM, FORM])?;
    let style = RowStyle::ALL
        .into_iter()
        .find(|style| style.name() == name)
        .ok_or(Rejection::Output(FORM))?;
    Ok(StyledSpan {
        start: start as usize,
        len: len as usize,
        style,
    })
}

/// Read `<column> <length> <offset> <length>`: columns of the row, and where
/// they go.
fn linked_part(fields: &str, input_len: u64) -> Result<LinkedPart, Rejection> {
    const FORM: &str = "a linked part needs a column, a length, an offset and a length";
    let (start, len, rest) = range(fields, MAX_VIEW_ROW_CHARS as u64, [FORM, FORM])?;
    let outside = "a linked part lies outside the analyzed bytes";
    let (offset, size, rest) = range(rest, input_len, [FORM, outside])?;
    if !rest.is_empty() {
        return Err(Rejection::Output(FORM));
    }
    Ok(LinkedPart {
        start: start as usize,
        len: len as usize,
        link: (offset, size),
    })
}

/// Read `<path> <type> <value>`. The value can be empty or have spaces.
fn parsed_field(fields: &str) -> Result<Field, Rejection> {
    let (path, rest) = fields.split_once(' ').unwrap_or((fields, ""));
    let (kind, value) = rest.split_once(' ').unwrap_or((rest, ""));
    let word = |text: &str, limit: usize| {
        (1..=limit).contains(&text.chars().count())
            && text
                .chars()
                .all(|character| is_printable(character) && !character.is_whitespace())
    };
    if !word(path, MAX_FIELD_PATH_CHARS)
        || !word(kind, MAX_LABEL_CHARS)
        || value.chars().count() > MAX_VIEW_ROW_CHARS
        || !value.chars().all(is_printable)
    {
        return Err(Rejection::Output(
            "a field needs a path, a type and a printable value within their length limits",
        ));
    }
    Ok(Field {
        path: path.to_owned(),
        kind: kind.to_owned(),
        value: value.to_owned(),
    })
}

/// View rows may be empty or indented, but not longer than a row or styled.
fn view_text(text: &str) -> Result<String, Rejection> {
    if text.chars().count() > MAX_VIEW_ROW_CHARS || !text.chars().all(is_printable) {
        return Err(Rejection::Output(
            "view rows must be printable and at most 120 characters",
        ));
    }
    Ok(text.trim_end().to_owned())
}

fn label(text: &str, limit: usize) -> Result<String, Rejection> {
    if text.trim().is_empty() || text.chars().count() > limit || !text.chars().all(is_printable) {
        return Err(Rejection::Output(
            "labels and messages must be printable and within their length limits",
        ));
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests;
