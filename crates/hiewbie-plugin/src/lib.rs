//! Bounded WebAssembly analysis plugins, plugin ABI 1.
//!
//! A plugin is one Core Wasm module without imports or a start function. The
//! host copies a read-only byte range into guest memory, runs one analysis
//! call in a fresh instance, and validates the returned report. The guest
//! sees no path, document, storage, or host callback. Each call shares one
//! instruction budget that runs in slices. Between slices the host checks
//! for cancellation and a wall-clock deadline.
//!
//! Guests may use the Wasm 1.0 instruction set plus the mutable-global,
//! sign-extension, saturating float-to-int, multi-value, bulk-memory, and
//! reference-types proposals. Other proposals, including SIMD, memory64,
//! multi-memory, and tail calls, are rejected at load.

use std::{
    fmt,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use wasmi::{
    Config, EnforcedLimits, Engine, Instance, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, TrapCode, TypedFunc, TypedResumableCall, WasmParams, WasmResults,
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
/// Fuel for one analysis call, including instantiation and the ABI probes.
pub const MAX_FUEL: u64 = 200_000_000;
/// Fuel for the instantiation and ABI check when a module is loaded. Loading
/// runs on the caller's thread, so it gets a small budget and no input.
pub const LOAD_FUEL: u64 = 10_000_000;
/// Wall-clock limits, checked between fuel slices.
pub const MAX_RUN_TIME: Duration = Duration::from_secs(10);
pub const MAX_LOAD_TIME: Duration = Duration::from_secs(2);
const FUEL_SLICE: u64 = 1_000_000;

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

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Report {
    pub message: Option<String>,
    pub findings: Vec<Finding>,
}

/// A validated module. Each analysis call uses a fresh instance, so no guest
/// state survives between calls.
pub struct Plugin {
    engine: Engine,
    module: Module,
    fuel: u64,
    run_time: Duration,
}

struct Exports {
    memory: Memory,
    input: TypedFunc<i32, i32>,
    analyze: TypedFunc<i32, i32>,
    output: TypedFunc<(), i32>,
}

struct Run<'a> {
    store: Store<StoreLimits>,
    used: u64,
    budget: u64,
    deadline: Instant,
    canceled: &'a AtomicBool,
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
        let canceled = AtomicBool::new(false);
        plugin.instantiate(&canceled, LOAD_FUEL, MAX_LOAD_TIME)?;
        Ok(plugin)
    }

    /// Analyze one read-only byte range. Offsets in the report are relative
    /// to the start of `input` and stay inside it.
    pub fn analyze(&self, input: &[u8], canceled: &AtomicBool) -> Result<Report, Rejection> {
        if input.is_empty() || input.len() > MAX_INPUT_BYTES {
            return Err(Rejection::InputSize);
        }
        let (mut run, exports) = self.instantiate(canceled, self.fuel, self.run_time)?;
        let len = input.len() as i32;
        let pointer = run.call(&exports.input, len)?;
        let pointer = usize::try_from(pointer).map_err(|_| Rejection::MemoryLimit)?;
        exports
            .memory
            .write(&mut run.store, pointer, input)
            .map_err(|_| Rejection::MemoryLimit)?;
        let count = run.call(&exports.analyze, len)?;
        let count = usize::try_from(count)
            .ok()
            .filter(|count| *count <= MAX_OUTPUT_BYTES)
            .ok_or(Rejection::Output(
                "the report length is negative or exceeds 16 KiB",
            ))?;
        let pointer = run.call(&exports.output, ())?;
        let pointer = usize::try_from(pointer).map_err(|_| Rejection::MemoryLimit)?;
        let mut report = vec![0; count];
        exports
            .memory
            .read(&run.store, pointer, &mut report)
            .map_err(|_| Rejection::MemoryLimit)?;
        parse_report(&report, input.len() as u64)
    }

    fn instantiate<'a>(
        &self,
        canceled: &'a AtomicBool,
        budget: u64,
        time: Duration,
    ) -> Result<(Run<'a>, Exports), Rejection> {
        let deadline = Instant::now() + time;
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
        let version = instance
            .get_typed_func::<(), i32>(&store, "hiewbie_abi")
            .map_err(missing)?;
        let exports = Exports {
            memory: instance
                .get_memory(&store, "memory")
                .ok_or(Rejection::InvalidExports)?,
            input: instance
                .get_typed_func(&store, "hiewbie_input")
                .map_err(missing)?,
            analyze: instance
                .get_typed_func(&store, "hiewbie_analyze")
                .map_err(missing)?,
            output: instance
                .get_typed_func(&store, "hiewbie_output")
                .map_err(missing)?,
        };
        let mut run = Run {
            used: FUEL_SLICE - store.get_fuel().unwrap_or(0),
            budget,
            deadline,
            store,
            canceled,
        };
        match run.call(&version, ())? {
            ABI => Ok((run, exports)),
            other => Err(Rejection::UnsupportedVersion(other)),
        }
    }
}

impl Run<'_> {
    /// Call a guest export in fuel slices, checking for cancellation and the
    /// shared budget between slices.
    fn call<P: WasmParams, R: WasmResults>(
        &mut self,
        function: &TypedFunc<P, R>,
        params: P,
    ) -> Result<R, Rejection> {
        let mut slice = self.next_slice()?;
        let mut call = function
            .call_resumable(&mut self.store, params)
            .map_err(trap)?;
        loop {
            match call {
                TypedResumableCall::Finished(results) => {
                    self.used += slice - self.store.get_fuel().unwrap_or(0);
                    return Ok(results);
                }
                TypedResumableCall::OutOfFuel(invocation) => {
                    self.used += slice;
                    slice = self.next_slice()?;
                    call = invocation.resume(&mut self.store).map_err(trap)?;
                }
                // The linker defines no host functions.
                TypedResumableCall::HostTrap(_) => return Err(Rejection::Trap),
            }
        }
    }

    fn next_slice(&mut self) -> Result<u64, Rejection> {
        if self.canceled.load(Ordering::Acquire) {
            return Err(Rejection::Canceled);
        }
        if Instant::now() >= self.deadline {
            return Err(Rejection::Deadline);
        }
        let slice = FUEL_SLICE.min(self.budget.saturating_sub(self.used));
        if slice == 0 {
            return Err(Rejection::Fuel);
        }
        self.store.set_fuel(slice).map_err(|_| Rejection::Fuel)?;
        Ok(slice)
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

/// Parse a report: UTF-8 lines of `F <offset> <length> <label>` for findings
/// and at most one `M <text>` message. Numbers are decimal.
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
            let mut fields = finding.splitn(3, ' ');
            let number = |field: Option<&str>| {
                field
                    .filter(|field| {
                        !field.is_empty() && field.bytes().all(|byte| byte.is_ascii_digit())
                    })
                    .and_then(|field| field.parse::<u64>().ok())
                    .ok_or(Rejection::Output(
                        "a finding needs a decimal offset and length",
                    ))
            };
            let offset = number(fields.next())?;
            let len = number(fields.next())?;
            if len == 0 || offset.checked_add(len).is_none_or(|end| end > input_len) {
                return Err(Rejection::Output(
                    "a finding lies outside the analyzed bytes",
                ));
            }
            let label = label(fields.next().unwrap_or(""), MAX_LABEL_CHARS)?;
            parsed.findings.push(Finding { offset, len, label });
        } else if !line.is_empty() {
            return Err(Rejection::Output("unknown record"));
        }
    }
    Ok(parsed)
}

fn label(text: &str, limit: usize) -> Result<String, Rejection> {
    // Reject controls and bidirectional formatting so a guest cannot restyle
    // or reorder the terminal row that shows the label.
    let unsafe_char = |c: char| {
        c.is_control()
            || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    if text.trim().is_empty() || text.chars().count() > limit || text.chars().any(unsafe_char) {
        return Err(Rejection::Output(
            "labels and messages must be printable and within their length limits",
        ));
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests;
