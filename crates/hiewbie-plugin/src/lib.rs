//! Bounded WebAssembly analysis plugins, plugin ABI 1.
//!
//! A plugin is one Core Wasm module without imports or a start function. The
//! host copies a read-only byte range into guest memory, runs one analysis
//! call in a fresh instance, and validates the returned report. The guest
//! sees no path, document, storage, or host callback. Each analysis has one
//! instruction budget that runs in slices. [`Analysis::step`] runs one slice,
//! so a host without threads stays responsive; between slices the caller
//! checks for cancellation and passes the elapsed time for the deadline.
//!
//! A module that also exports `hiewbie_event` can redraw its view. The host
//! then keeps the instance while the view is open, and [`Analysis::event`]
//! starts one more bounded call that returns a new report.
//!
//! Guests may use the Wasm 1.0 instruction set plus the mutable-global,
//! sign-extension, saturating float-to-int, multi-value, bulk-memory, and
//! reference-types proposals. Other proposals, including SIMD, memory64,
//! multi-memory, and tail calls, are rejected at load.

use std::{fmt, time::Duration};
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use hiewbie_core::extensions::RowCommand;
use wasmi::{
    Config, EnforcedLimits, Engine, Instance, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, TrapCode, TypedFunc, TypedResumableCall, TypedResumableCallOutOfFuel,
};

/// The plugin ABI version a module must report from `hiewbie_abi`.
pub const ABI: i32 = 1;
pub const MAX_MODULE_BYTES: usize = 1024 * 1024;
pub const MAX_MEMORY_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_INPUT_BYTES: usize = 64 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 16 * 1024;
pub const MAX_FINDINGS: usize = 256;
pub const MAX_LABEL_CHARS: usize = 64;
pub const MAX_MESSAGE_CHARS: usize = 120;
pub const MAX_VIEW_ROWS: usize = 256;
pub const MAX_VIEW_ROW_CHARS: usize = 120;
/// Fuel for one analysis call, including instantiation and the ABI probes.
pub const MAX_FUEL: u64 = 200_000_000;
/// Fuel for the instantiation and ABI check when a module is loaded. Loading
/// runs on the caller's thread without a clock, so this small budget is its
/// only bound.
pub const LOAD_FUEL: u64 = 10_000_000;
/// The analysis deadline, checked between fuel slices.
pub const MAX_RUN_TIME: Duration = Duration::from_secs(10);
/// Fuel per slice. One slice takes a few milliseconds in an interpreter.
pub const FUEL_SLICE: u64 = 1_000_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Rejection {
    ModuleSize,
    InvalidModule,
    Import { module: String, name: String },
    InvalidExports,
    UnsupportedVersion(i32),
    MemoryLimit,
    InputSize,
    Output(&'static str),
    Trap,
    Fuel,
    Deadline,
    Canceled,
}

impl fmt::Display for Rejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ModuleSize => write!(formatter, "module exceeds the {} KiB limit", MAX_MODULE_BYTES / 1024),
            Self::InvalidModule => formatter.write_str(
                "expected a valid Core Wasm module with supported features and no start function",
            ),
            Self::Import { module, name } => write!(
                formatter,
                "module imports {module}.{name}, but plugin ABI {ABI} provides no host imports"
            ),
            Self::InvalidExports => formatter.write_str(
                "module must export memory, hiewbie_abi, hiewbie_input, hiewbie_analyze, and hiewbie_output",
            ),
            Self::UnsupportedVersion(version) => {
                write!(formatter, "module requests plugin ABI {version}; this editor supports ABI {ABI}")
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
            Self::Deadline => write!(
                formatter,
                "module exceeded its {}-second time limit",
                MAX_RUN_TIME.as_secs()
            ),
            Self::Canceled => formatter.write_str("analysis canceled"),
        }
    }
}

impl std::error::Error for Rejection {}

/// One range the plugin reports, relative to the start of its input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    pub offset: u64,
    pub len: u64,
    pub label: String,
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
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Report {
    pub message: Option<String>,
    pub findings: Vec<Finding>,
    /// Rows of the plugin's own view, in order.
    pub view: Vec<ViewRow>,
    /// The input after the guest ran, when it may propose edits and the
    /// bytes differ. The host decides whether to apply them.
    pub edited: Option<Vec<u8>>,
    /// The guest can redraw this view; see [`Analysis::event`].
    pub interactive: bool,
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
    pub key: ViewKey,
}

/// The keys a view receives. The host keeps every other key for itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewKey {
    /// Enter on a row without a range.
    Enter,
    /// A printable ASCII character, including Space.
    Char(char),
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
            Self::Enter => 13,
            Self::Char(character) => character as i32,
        }
    }
}

/// A validated module. Each analysis uses a fresh instance, so no guest state
/// survives from one analysis to the next.
pub struct Plugin {
    engine: Engine,
    module: Module,
    fuel: u64,
    run_time: Duration,
}

struct Exports {
    memory: Memory,
    version: TypedFunc<(), i32>,
    input: TypedFunc<i32, i32>,
    analyze: TypedFunc<i32, i32>,
    output: TypedFunc<(), i32>,
    /// Optional: redraws the view after a [`ViewEvent`].
    event: Option<TypedFunc<(i32, i32), i32>>,
}

/// One analysis in a fresh instance, and the view it opened.
pub struct Analysis {
    store: Store<StoreLimits>,
    exports: Exports,
    input: Vec<u8>,
    /// Guest address of the input, once written.
    input_at: usize,
    access: Access,
    used: u64,
    budget: u64,
    run_time: Duration,
    phase: Phase,
    pending: Option<TypedResumableCallOutOfFuel<i32>>,
}

/// The guest call an analysis is in. Each runs to completion, possibly over
/// several slices, before the next starts.
#[derive(Clone, Copy)]
enum Phase {
    Version,
    Input,
    Analyze,
    Event(ViewEvent),
    Output(usize),
    /// The last call returned a report.
    Finished,
    /// A call failed, so the guest's state is unknown.
    Failed,
}

impl Plugin {
    /// Validate the module and its ABI without giving it any input.
    pub fn load(bytes: &[u8]) -> Result<Self, Rejection> {
        if bytes.len() > MAX_MODULE_BYTES {
            return Err(Rejection::ModuleSize);
        }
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
        if let Some(import) = module.imports().next() {
            return Err(Rejection::Import {
                module: printable(import.module()),
                name: printable(import.name()),
            });
        }
        let plugin = Self {
            engine,
            module,
            fuel: MAX_FUEL,
            run_time: MAX_RUN_TIME,
        };
        let mut probe = plugin.begin(Vec::new(), Access::Read, LOAD_FUEL)?;
        while matches!(probe.phase, Phase::Version) {
            probe.advance(Duration::ZERO)?;
        }
        Ok(plugin)
    }

    /// Start analyzing one byte range. Offsets in the report are relative
    /// to the start of `input` and stay inside it.
    pub fn start(&self, input: &[u8], access: Access) -> Result<Analysis, Rejection> {
        if input.is_empty() || input.len() > MAX_INPUT_BYTES {
            return Err(Rejection::InputSize);
        }
        self.begin(input.to_vec(), access, self.fuel)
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
        self.start(input, access)?.run(canceled)
    }

    fn begin(&self, input: Vec<u8>, access: Access, budget: u64) -> Result<Analysis, Rejection> {
        let limits = StoreLimitsBuilder::new()
            .memory_size(MAX_MEMORY_BYTES)
            .memories(1)
            .tables(1)
            .instances(1)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(&self.engine, limits);
        store.limiter(|limits| limits);
        store.set_fuel(FUEL_SLICE).map_err(|_| Rejection::Fuel)?;
        let instance: Instance = Linker::new(&self.engine)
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
            input: instance
                .get_typed_func(&store, "hiewbie_input")
                .map_err(missing)?,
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
        };
        Ok(Analysis {
            used: FUEL_SLICE - store.get_fuel().unwrap_or(0),
            budget,
            run_time: self.run_time,
            store,
            exports,
            input,
            input_at: 0,
            access,
            phase: Phase::Version,
            pending: None,
        })
    }
}

impl Analysis {
    /// Run the current call on this thread. Another thread may set
    /// `canceled`; it is checked between slices. A canceled guest cannot
    /// take another event.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn run(&mut self, canceled: &AtomicBool) -> Result<Report, Rejection> {
        let started = Instant::now();
        loop {
            if canceled.load(Ordering::Acquire) {
                self.phase = Phase::Failed;
                self.pending = None;
                return Err(Rejection::Canceled);
            }
            if let Some(result) = self.step(started.elapsed()) {
                return result;
            }
        }
    }

    /// Pass one event to the guest after its last call returned a report.
    /// [`Self::step`] or [`Self::run`] then gives the new report. The call
    /// has the budget and deadline of an analysis. Returns false when the
    /// guest takes no events or its last call failed.
    pub fn event(&mut self, event: ViewEvent) -> bool {
        if self.exports.event.is_none() || !matches!(self.phase, Phase::Finished) {
            return false;
        }
        self.used = 0;
        self.phase = Phase::Event(event);
        true
    }

    /// Run at most one fuel slice. `elapsed` is the time since the current
    /// call started, by the caller's clock. Returns `None` while the guest is
    /// still running. After it returns a result the call is over, and later
    /// steps report [`Rejection::Trap`] until the next event.
    pub fn step(&mut self, elapsed: Duration) -> Option<Result<Report, Rejection>> {
        if matches!(self.phase, Phase::Finished | Phase::Failed) {
            return Some(Err(Rejection::Trap));
        }
        match self.advance(elapsed) {
            Ok(None) => None,
            Ok(Some(report)) => Some(Ok(report)),
            Err(rejection) => {
                self.phase = Phase::Failed;
                self.pending = None;
                Some(Err(rejection))
            }
        }
    }

    fn advance(&mut self, elapsed: Duration) -> Result<Option<Report>, Rejection> {
        if elapsed >= self.run_time {
            return Err(Rejection::Deadline);
        }
        // One instruction, such as a bulk memory fill, may need more than a
        // slice; it gets what it needs if the budget allows.
        let needed = self.pending.as_ref().map_or(0, |call| call.required_fuel());
        let left = self.budget.saturating_sub(self.used);
        if left == 0 || needed > left {
            return Err(Rejection::Fuel);
        }
        let slice = FUEL_SLICE.max(needed).min(left);
        self.store.set_fuel(slice).map_err(|_| Rejection::Fuel)?;
        let len = self.input.len() as i32;
        let exports = &self.exports;
        let call = match self.pending.take() {
            Some(call) => call.resume(&mut self.store),
            None => match self.phase {
                Phase::Version => exports.version.call_resumable(&mut self.store, ()),
                Phase::Input => exports.input.call_resumable(&mut self.store, len),
                Phase::Analyze => exports.analyze.call_resumable(&mut self.store, len),
                Phase::Event(event) => {
                    // A report has at most 256 rows, so the index fits.
                    let arguments = (event.row as i32, event.key.code());
                    match &exports.event {
                        Some(call) => call.call_resumable(&mut self.store, arguments),
                        None => return Err(Rejection::Trap),
                    }
                }
                Phase::Output(_) => exports.output.call_resumable(&mut self.store, ()),
                Phase::Finished | Phase::Failed => return Err(Rejection::Trap),
            },
        }
        .map_err(trap)?;
        self.used += slice - self.store.get_fuel().unwrap_or(0).min(slice);
        match call {
            TypedResumableCall::Finished(value) => self.finish_call(value),
            TypedResumableCall::OutOfFuel(call) => {
                self.pending = Some(call);
                Ok(None)
            }
            // The linker defines no host functions.
            TypedResumableCall::HostTrap(_) => Err(Rejection::Trap),
        }
    }

    fn finish_call(&mut self, value: i32) -> Result<Option<Report>, Rejection> {
        let pointer = || usize::try_from(value).map_err(|_| Rejection::MemoryLimit);
        self.phase = match self.phase {
            Phase::Version if value == ABI => Phase::Input,
            Phase::Version => return Err(Rejection::UnsupportedVersion(value)),
            Phase::Input => {
                self.input_at = pointer()?;
                self.exports
                    .memory
                    .write(&mut self.store, self.input_at, &self.input)
                    .map_err(|_| Rejection::MemoryLimit)?;
                Phase::Analyze
            }
            Phase::Analyze | Phase::Event(_) => Phase::Output(
                usize::try_from(value)
                    .ok()
                    .filter(|len| *len <= MAX_OUTPUT_BYTES)
                    .ok_or(Rejection::Output(
                        "the report length is negative or exceeds 16 KiB",
                    ))?,
            ),
            Phase::Output(len) => {
                let mut report = vec![0; len];
                self.exports
                    .memory
                    .read(&self.store, pointer()?, &mut report)
                    .map_err(|_| Rejection::MemoryLimit)?;
                let mut report = parse_report(&report, self.input.len() as u64)?;
                report.interactive = self.exports.event.is_some() && !report.view.is_empty();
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
                    report.edited = (edited != self.input).then_some(edited);
                }
                self.phase = Phase::Finished;
                return Ok(Some(report));
            }
            Phase::Finished | Phase::Failed => return Err(Rejection::Trap),
        };
        Ok(None)
    }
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

/// Parse a report: UTF-8 lines of `F <offset> <length> <label>` for findings,
/// at most one `M <text>` message, and view rows: `V <text>` for plain text
/// and `G <offset> <length> <text>` for a row that goes to a range. Numbers
/// are decimal.
fn parse_report(report: &[u8], input_len: u64) -> Result<Report, Rejection> {
    let text =
        std::str::from_utf8(report).map_err(|_| Rejection::Output("the report is not UTF-8"))?;
    let mut parsed = Report::default();
    for line in text.lines() {
        if let Some(message) = line.strip_prefix("M ") {
            if parsed.message.is_some() {
                return Err(Rejection::Output("more than one message"));
            }
            parsed.message = Some(label(message, MAX_MESSAGE_CHARS)?);
        } else if let Some(finding) = line.strip_prefix("F ") {
            if parsed.findings.len() == MAX_FINDINGS {
                return Err(Rejection::Output("more than 256 findings"));
            }
            let (offset, len, rest) = range(finding, input_len, FINDING_RANGE)?;
            let label = label(rest, MAX_LABEL_CHARS)?;
            parsed.findings.push(Finding { offset, len, label });
        } else if line == "V"
            || ["V ", "G ", "C "]
                .iter()
                .any(|record| line.starts_with(record))
        {
            if parsed.view.len() == MAX_VIEW_ROWS {
                return Err(Rejection::Output("more than 256 view rows"));
            }
            let fields = line.get(2..).unwrap_or("");
            let row = if line.starts_with('V') {
                ViewRow {
                    text: view_text(fields)?,
                    link: None,
                    command: None,
                }
            } else {
                let (offset, len, rest) = range(fields, input_len, VIEW_RANGE)?;
                let (command, text) = if line.starts_with('C') {
                    let (name, text) = rest.split_once(' ').unwrap_or((rest, ""));
                    let command = RowCommand::parse(name)
                        .ok_or(Rejection::Output("a view row names an unknown command"))?;
                    (Some(command), text)
                } else {
                    (None, rest)
                };
                ViewRow {
                    text: view_text(text)?,
                    link: Some((offset, len)),
                    command,
                }
            };
            parsed.view.push(row);
        } else if !line.is_empty() {
            return Err(Rejection::Output("unknown record"));
        }
    }
    Ok(parsed)
}

/// Rejections for a malformed range and one outside the input.
const FINDING_RANGE: [&str; 2] = [
    "a finding needs a decimal offset and length",
    "a finding lies outside the analyzed bytes",
];
const VIEW_RANGE: [&str; 2] = [
    "a view row needs a decimal offset and length",
    "a view row lies outside the analyzed bytes",
];

/// Read `<offset> <length> <rest>` and check that the range is nonempty and
/// lies inside the input.
fn range<'a>(
    fields: &'a str,
    input_len: u64,
    [malformed, outside]: [&'static str; 2],
) -> Result<(u64, u64, &'a str), Rejection> {
    let mut fields = fields.splitn(3, ' ');
    let number = |field: Option<&str>| {
        field
            .filter(|field| !field.is_empty() && field.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|field| field.parse::<u64>().ok())
            .ok_or(Rejection::Output(malformed))
    };
    let offset = number(fields.next())?;
    let len = number(fields.next())?;
    if len == 0 || offset.checked_add(len).is_none_or(|end| end > input_len) {
        return Err(Rejection::Output(outside));
    }
    Ok((offset, len, fields.next().unwrap_or("")))
}

/// View rows may be empty or indented, but not longer than a row or styled.
fn view_text(text: &str) -> Result<String, Rejection> {
    if text.chars().count() > MAX_VIEW_ROW_CHARS || text.chars().any(unsafe_char) {
        return Err(Rejection::Output(
            "view rows must be printable and at most 120 characters",
        ));
    }
    Ok(text.trim_end().to_owned())
}

/// Controls and bidirectional formatting would let a guest restyle or reorder
/// the terminal row that shows its text.
fn unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn label(text: &str, limit: usize) -> Result<String, Rejection> {
    if text.trim().is_empty() || text.chars().count() > limit || text.chars().any(unsafe_char) {
        return Err(Rejection::Output(
            "labels and messages must be printable and within their length limits",
        ));
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests;
