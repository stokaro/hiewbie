use std::cell::RefCell;
use std::fs;
use std::io::Write;
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

use hiewbie_hem::abi::{self, Invocation, status};
use hiewbie_hem::gateway::TextEncoding;
use hiewbie_hem::portable::{self, ResourcePolicy};
use hiewbie_hem::wire::{self, FromHelper, Reply, Request, ToHelper};
use hiewbie_hem_portable::{
    GatewayExchange, Limits, Loaded, OriginalModule, Runtime, RuntimeMetrics,
};
use serde::Serialize;
use sha2::{Digest, Sha256};

const SAMPLES: usize = 100;

#[derive(Default)]
struct XorExchange {
    document: Vec<u8>,
    writable: bool,
    notes: Vec<String>,
}

#[derive(Clone)]
struct SharedExchange(Rc<RefCell<XorExchange>>);

impl XorExchange {
    fn new() -> Self {
        Self {
            document: (0..=u8::MAX).collect(),
            ..Self::default()
        }
    }
}

impl GatewayExchange for SharedExchange {
    fn service_allowed(&mut self, _service: hiewbie_hem::abi::Service) -> bool {
        true
    }

    fn request(&mut self, request: Request) -> Reply {
        let mut state = self.0.borrow_mut();
        match request {
            Request::GetData => Reply::Data {
                path: "data.bin".into(),
                length: state.document.len() as u64,
                cursor: 0x10,
                block: Some((0x10, 0x1F)),
            },
            Request::OpenForWrite => {
                state.writable = true;
                Reply::Status(status::OK)
            }
            Request::Read { offset, length } => {
                let Ok(start) = usize::try_from(offset) else {
                    return Reply::Status(status::ERROR);
                };
                let Some(end) = start.checked_add(length as usize) else {
                    return Reply::Status(status::ERROR);
                };
                let Some(bytes) = state.document.get(start..end) else {
                    return Reply::Status(status::ERROR);
                };
                Reply::Read {
                    status: length as i32,
                    bytes: bytes.to_vec(),
                }
            }
            Request::Write { offset, bytes } if state.writable => {
                let Ok(start) = usize::try_from(offset) else {
                    return Reply::Status(status::ERROR);
                };
                let Some(end) = start.checked_add(bytes.len()) else {
                    return Reply::Status(status::ERROR);
                };
                let Some(target) = state.document.get_mut(start..end) else {
                    return Reply::Status(status::ERROR);
                };
                target.copy_from_slice(&bytes);
                Reply::Status(status::OK)
            }
            Request::GetStringDual { .. } => Reply::Dual {
                status: 1,
                bytes: vec![0xFF],
                hex: true,
            },
            Request::WaitOpen { .. } | Request::WaitClose | Request::KeyBreak => {
                Reply::Status(status::OK)
            }
            _ => Reply::Status(status::SERVICE_INVALID),
        }
    }

    fn note(&mut self, text: String) {
        self.0.borrow_mut().notes.push(text);
    }

    fn decode(&mut self, bytes: &[u8], _encoding: TextEncoding) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    fn encode(&mut self, text: &str, _encoding: TextEncoding) -> Vec<u8> {
        text.as_bytes().to_vec()
    }
}

#[derive(Serialize)]
struct Distribution {
    count: usize,
    p50: u64,
    p95: u64,
    min: u64,
    max: u64,
}

#[derive(Serialize)]
struct Work {
    instructions: usize,
    host_calls: usize,
    gateway_calls: usize,
    gateway_io_bytes: u64,
    wall_ns_per_host_call: u64,
    wall_ns_per_gateway_io_byte: u64,
}

#[derive(Serialize)]
struct Record {
    schema_version: u32,
    purpose: &'static str,
    source_commit: String,
    platform: String,
    architecture: String,
    module_sha256: String,
    samples: usize,
    cold_helper_ready_us: Distribution,
    retained_invocation_us: Distribution,
    retained_work: Work,
    process_rss_before_bytes: u64,
    process_rss_with_runtime_bytes: u64,
    cancellation_us: Distribution,
}

fn distribution(mut values: Vec<u64>) -> Distribution {
    values.sort_unstable();
    let percentile = |numerator: usize| {
        let index = values
            .len()
            .saturating_mul(numerator)
            .div_ceil(100)
            .saturating_sub(1);
        values[index.min(values.len() - 1)]
    };
    Distribution {
        count: values.len(),
        p50: percentile(50),
        p95: percentile(95),
        min: values[0],
        max: values[values.len() - 1],
    }
}

fn micros(duration: Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}

fn rss_bytes() -> Result<u64, String> {
    let output = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .map_err(|error| format!("run ps: {error}"))?;
    if !output.status.success() {
        return Err(format!("ps exited with {}", output.status));
    }
    let kib = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u64>()
        .map_err(|error| format!("parse ps RSS: {error}"))?;
    kib.checked_mul(1024).ok_or_else(|| "RSS overflow".into())
}

fn receive(output: &mut ChildStdout) -> Result<FromHelper, String> {
    let frame = wire::read_frame(output)
        .map_err(|error| format!("read helper frame: {error}"))?
        .ok_or_else(|| "helper closed its protocol".to_owned())?;
    FromHelper::decode(&frame).map_err(|error| format!("decode helper frame: {error}"))
}

fn send(input: &mut ChildStdin, message: ToHelper) -> Result<(), String> {
    wire::write_frame(input, &message.encode())
        .map_err(|error| format!("write helper frame: {error}"))?;
    input
        .flush()
        .map_err(|error| format!("flush helper frame: {error}"))
}

fn start_helper(
    helper: &str,
    module: &str,
) -> Result<(std::process::Child, ChildStdin, ChildStdout), String> {
    let policy = ResourcePolicy::default()
        .encode()
        .map_err(|error| format!("encode resource policy: {error}"))?;
    let mut child = Command::new(helper)
        .args([portable::ARGUMENT, &policy, module])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("start helper: {error}"))?;
    let input = child
        .stdin
        .take()
        .ok_or_else(|| "helper stdin unavailable".to_owned())?;
    let output = child
        .stdout
        .take()
        .ok_or_else(|| "helper stdout unavailable".to_owned())?;
    Ok((child, input, output))
}

fn ready(
    helper: &str,
    module: &str,
) -> Result<(std::process::Child, ChildStdin, ChildStdout), String> {
    let (child, input, mut output) = start_helper(helper, module)?;
    match receive(&mut output)? {
        FromHelper::Hello {
            protocol,
            pointer_bits,
        } if protocol == wire::PROTOCOL && pointer_bits == 32 => {}
        other => return Err(format!("unexpected helper hello: {other:?}")),
    }
    match receive(&mut output)? {
        FromHelper::Loaded(module) if module.version == (1, 0) => Ok((child, input, output)),
        other => Err(format!("unexpected helper load result: {other:?}")),
    }
}

fn cold_samples(helper: &str, module: &str) -> Result<Vec<u64>, String> {
    let mut samples = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let started = Instant::now();
        let (mut child, mut input, mut output) = ready(helper, module)?;
        samples.push(micros(started.elapsed()));
        send(&mut input, ToHelper::Unload)?;
        match receive(&mut output)? {
            FromHelper::Unloaded { result, .. } if result == status::OK => {}
            other => return Err(format!("unexpected unload result: {other:?}")),
        }
        drop(input);
        if !child
            .wait()
            .map_err(|error| format!("wait for helper: {error}"))?
            .success()
        {
            return Err("helper failed after unload".into());
        }
    }
    Ok(samples)
}

fn cancellation_samples(helper: &str, module: &str) -> Result<Vec<u64>, String> {
    let mut samples = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let (mut child, mut input, mut output) = ready(helper, module)?;
        send(
            &mut input,
            ToHelper::Invoke(Invocation {
                flags: abi::flag::HEX | abi::flag::FILE | abi::flag::MARKED_BLOCK,
                columns: 80,
                rows: 25,
                file_hash: 1,
            }),
        )?;
        if !matches!(receive(&mut output)?, FromHelper::Request(Request::GetData)) {
            return Err("helper did not block on its first editor request".into());
        }
        let started = Instant::now();
        child
            .kill()
            .map_err(|error| format!("terminate helper: {error}"))?;
        let _ = child
            .wait()
            .map_err(|error| format!("wait for terminated helper: {error}"))?;
        samples.push(micros(started.elapsed()));
    }
    Ok(samples)
}

fn delta(after: RuntimeMetrics, before: RuntimeMetrics) -> RuntimeMetrics {
    RuntimeMetrics {
        instructions: after.instructions.saturating_sub(before.instructions),
        host_calls: after.host_calls.saturating_sub(before.host_calls),
        gateway_calls: after.gateway_calls.saturating_sub(before.gateway_calls),
        guest_callback_calls: after
            .guest_callback_calls
            .saturating_sub(before.guest_callback_calls),
        gateway_io_bytes: after
            .gateway_io_bytes
            .saturating_sub(before.gateway_io_bytes),
    }
}

fn retained_samples(mut loaded: Loaded) -> Result<(Vec<u64>, RuntimeMetrics), String> {
    let mut samples = Vec::with_capacity(SAMPLES);
    let first = loaded.metrics();
    for _ in 0..SAMPLES {
        let started = Instant::now();
        let result = loaded
            .invoke(Invocation {
                flags: abi::flag::HEX | abi::flag::FILE | abi::flag::MARKED_BLOCK,
                columns: 80,
                rows: 25,
                file_hash: 1,
            })
            .map_err(|error| error.to_string())?;
        if result.result != status::OK {
            return Err(format!("XorBlock returned {}", result.result));
        }
        samples.push(micros(started.elapsed()));
    }
    let work = delta(loaded.metrics(), first);
    loaded.unload().map_err(|error| error.to_string())?;
    Ok((samples, work))
}

fn run() -> Result<Record, String> {
    let mut arguments = std::env::args().skip(1);
    let helper = arguments
        .next()
        .ok_or_else(|| "usage: portable_metrics HELPER XORBLOCK COMMIT".to_owned())?;
    let module_path = arguments
        .next()
        .ok_or_else(|| "usage: portable_metrics HELPER XORBLOCK COMMIT".to_owned())?;
    let source_commit = arguments
        .next()
        .ok_or_else(|| "usage: portable_metrics HELPER XORBLOCK COMMIT".to_owned())?;
    if arguments.next().is_some() {
        return Err("usage: portable_metrics HELPER XORBLOCK COMMIT".into());
    }
    let module = fs::read(&module_path).map_err(|error| format!("read XorBlock: {error}"))?;
    let profile = OriginalModule::identify(&module)
        .ok_or_else(|| "XorBlock is not a qualified artifact".to_owned())?;
    if profile != OriginalModule::XorBlock100 {
        return Err(format!("expected XorBlock, got {}", profile.name()));
    }
    let module_sha256 = Sha256::digest(&module)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let rss_before = rss_bytes()?;
    let exchange = SharedExchange(Rc::new(RefCell::new(XorExchange::new())));
    let loaded = Runtime::with_original_module(
        profile,
        module,
        Limits::for_original_module(profile),
        exchange,
    )
    .map_err(|error| error.to_string())?
    .initialize()
    .map_err(|error| error.to_string())?;
    let rss_with_runtime = rss_bytes()?;
    let (retained, work) = retained_samples(loaded)?;
    let retained_total_ns = retained.iter().copied().sum::<u64>().saturating_mul(1_000);
    Ok(Record {
        schema_version: 1,
        purpose: "Production portable HEM runtime regression baseline (#576)",
        source_commit,
        platform: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
        module_sha256,
        samples: SAMPLES,
        cold_helper_ready_us: distribution(cold_samples(&helper, &module_path)?),
        retained_invocation_us: distribution(retained),
        retained_work: Work {
            instructions: work.instructions,
            host_calls: work.host_calls,
            gateway_calls: work.gateway_calls,
            gateway_io_bytes: work.gateway_io_bytes,
            wall_ns_per_host_call: retained_total_ns
                / u64::try_from(work.host_calls.max(1)).unwrap_or(u64::MAX),
            wall_ns_per_gateway_io_byte: retained_total_ns / work.gateway_io_bytes.max(1),
        },
        process_rss_before_bytes: rss_before,
        process_rss_with_runtime_bytes: rss_with_runtime,
        cancellation_us: distribution(cancellation_samples(&helper, &module_path)?),
    })
}

fn main() {
    match run() {
        Ok(record) => println!(
            "{}",
            serde_json::to_string_pretty(&record).expect("serialize metrics")
        ),
        Err(error) => {
            eprintln!("portable HEM metrics: {error}");
            std::process::exit(1);
        }
    }
}
