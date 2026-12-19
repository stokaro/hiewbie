//! Reproducible resource-policy sizing for the redistributable HEM fixture.
//!
//! This research-only example uses the same interpreter and policy checks as
//! production, but not the production identity allowlist. It emits JSON to
//! stdout; callers record the exact source commit and platform beside it.

use std::cell::RefCell;
use std::fs;
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

use hiewbie_hem::abi::{self, Service, status};
use hiewbie_hem::gateway::TextEncoding;
use hiewbie_hem::portable::{self, ResourcePolicy};
use hiewbie_hem::wire::{Reply, Request};
use hiewbie_hem_portable::{GatewayExchange, Limits, Runtime};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const SMALL_SAMPLES: usize = 20;
const LARGE_SAMPLES: usize = 8;
const LARGE_RAW_BYTES: usize = (17 << 20) + 1;
const SCENARIO_COUNT: usize = 4;

#[derive(Default)]
struct State {
    requests: usize,
}

struct Exchange {
    state: Rc<RefCell<State>>,
    document_bytes: u64,
}

impl GatewayExchange for Exchange {
    fn service_allowed(&mut self, service: Service) -> bool {
        matches!(
            service,
            Service::GetData
                | Service::Menu
                | Service::GetString
                | Service::Find
                | Service::MarkBlock
                | Service::Message
        )
    }

    fn request(&mut self, request: Request) -> Reply {
        self.state.borrow_mut().requests += 1;
        match request {
            Request::GetData => Reply::Data {
                path: "resource-sizing.bin".into(),
                length: self.document_bytes,
                cursor: 0x20,
                block: None,
            },
            Request::Menu { .. } => Reply::Choice { status: 2, key: 0 },
            Request::GetString { .. } => Reply::Text {
                status: status::INPUT_ENTER,
                text: "AA".into(),
            },
            Request::Find { flags: 0, .. } => Reply::Offset {
                status: status::OK,
                offset: 0x40,
            },
            Request::Find { .. } => Reply::Offset {
                status: status::ERROR,
                offset: abi::OFFSET_NOT_FOUND,
            },
            Request::MarkBlock { .. } | Request::Message { .. } => Reply::Status(status::OK),
            _ => Reply::Status(status::SERVICE_INVALID),
        }
    }

    fn note(&mut self, _text: String) {}

    fn decode(&mut self, bytes: &[u8], _encoding: TextEncoding) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    fn encode(&mut self, text: &str, _encoding: TextEncoding) -> Vec<u8> {
        text.as_bytes().to_vec()
    }
}

#[derive(Clone)]
struct Scenario {
    name: &'static str,
    module: Vec<u8>,
    peers: Vec<(String, Vec<u8>)>,
    policy: ResourcePolicy,
    document_bytes: u64,
    samples: usize,
}

#[derive(Deserialize, Serialize)]
struct Distribution {
    count: usize,
    p50: u64,
    p95: u64,
    min: u64,
    max: u64,
}

#[derive(Deserialize, Serialize)]
struct ScenarioRecord {
    name: String,
    primary_raw_bytes: usize,
    aggregate_raw_bytes: usize,
    mapped_image_bytes_each: u32,
    module_count: usize,
    document_bytes: u64,
    configured_guest_bytes: u64,
    configured_address_space_bytes: u64,
    guest_bytes: u32,
    load_address: String,
    measured_peak_guest_bytes: Option<u64>,
    measured_peak_guest_note: String,
    first_initialize_us: u64,
    repeated_initialize_us: Distribution,
    retained_invocation_us: Distribution,
    process_rss_initial_bytes: u64,
    process_rss_after_repeated_initialization_bytes: u64,
    process_rss_loaded_bytes: u64,
    requests_per_invocation: usize,
}

#[derive(Serialize)]
struct Record {
    schema_version: u32,
    purpose: &'static str,
    source_commit: String,
    platform: &'static str,
    architecture: &'static str,
    os_version: String,
    rustc_version: String,
    cargo_version: String,
    fixture_source_bytes: usize,
    fixture_sha256: String,
    fixture_build_command: &'static str,
    measurement_command: &'static str,
    overlay_qualification: &'static str,
    scenarios: Vec<ScenarioRecord>,
}

fn distribution(mut values: Vec<u64>) -> Distribution {
    values.sort_unstable();
    let percentile = |numerator: usize| {
        let index = values
            .len()
            .saturating_mul(numerator)
            .div_ceil(100)
            .saturating_sub(1)
            .min(values.len() - 1);
        values[index]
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

fn mapped_image_bytes(module: &[u8]) -> Result<u32, String> {
    let pe = module
        .get(0x3C..0x40)
        .ok_or_else(|| "fixture has no PE header offset".to_owned())?;
    let header = usize::try_from(u32::from_le_bytes(pe.try_into().unwrap()))
        .map_err(|_| "PE header offset does not fit usize")?;
    let offset = header
        .checked_add(4 + 20 + 56)
        .ok_or_else(|| "SizeOfImage offset overflowed".to_owned())?;
    let bytes = module
        .get(offset..offset + 4)
        .ok_or_else(|| "fixture has no SizeOfImage".to_owned())?;
    Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
}

fn create(scenario: &Scenario) -> Result<hiewbie_hem_portable::Loaded, String> {
    let state = Rc::new(RefCell::new(State::default()));
    Runtime::with_generated_fixture_policy(
        scenario.module.clone(),
        scenario.peers.clone(),
        Limits::default(),
        scenario.policy.clone(),
        Exchange {
            state,
            document_bytes: scenario.document_bytes,
        },
    )
    .map_err(|error| error.to_string())?
    .initialize()
    .map_err(|error| error.to_string())
}

fn measure(scenario: Scenario) -> Result<ScenarioRecord, String> {
    let rss_initial = rss_bytes()?;
    let state = Rc::new(RefCell::new(State::default()));
    let first_started = Instant::now();
    let mut loaded = Runtime::with_generated_fixture_policy(
        scenario.module.clone(),
        scenario.peers.clone(),
        Limits::default(),
        scenario.policy.clone(),
        Exchange {
            state: Rc::clone(&state),
            document_bytes: scenario.document_bytes,
        },
    )
    .map_err(|error| error.to_string())?
    .initialize()
    .map_err(|error| error.to_string())?;
    let first_initialize = micros(first_started.elapsed());
    let rss_loaded = rss_bytes()?;
    let guest_bytes = loaded.guest_bytes();
    let load_address = format!("{:08X}", loaded.load_address);
    let mut retained = Vec::with_capacity(scenario.samples);
    for _ in 0..scenario.samples {
        let started = Instant::now();
        let result = loaded
            .invoke(abi::Invocation::default())
            .map_err(|error| error.to_string())?;
        if result.result != status::OK {
            return Err(format!("fixture returned {}", result.result));
        }
        retained.push(micros(started.elapsed()));
    }
    loaded.unload().map_err(|error| error.to_string())?;
    let mut repeated = Vec::with_capacity(scenario.samples);
    for _ in 0..scenario.samples {
        let started = Instant::now();
        let mut loaded = create(&scenario)?;
        repeated.push(micros(started.elapsed()));
        loaded.unload().map_err(|error| error.to_string())?;
    }
    let rss_after_repeated = rss_bytes()?;
    let requests = state.borrow().requests;
    let aggregate_raw_bytes = scenario
        .peers
        .iter()
        .try_fold(scenario.module.len(), |total, (_, bytes)| {
            total.checked_add(bytes.len())
        })
        .ok_or_else(|| "aggregate fixture bytes overflowed".to_owned())?;
    Ok(ScenarioRecord {
        name: scenario.name.to_owned(),
        primary_raw_bytes: scenario.module.len(),
        aggregate_raw_bytes,
        mapped_image_bytes_each: mapped_image_bytes(&scenario.module)?,
        module_count: scenario.peers.len() + 1,
        document_bytes: scenario.document_bytes,
        configured_guest_bytes: scenario.policy.memory_bytes,
        configured_address_space_bytes: scenario.policy.address_space_bytes,
        guest_bytes,
        load_address,
        measured_peak_guest_bytes: None,
        measured_peak_guest_note: "guest memory is zero-filled on demand and retrowin32 does not expose committed guest pages; process RSS counts only the pages the runtimes touched".to_owned(),
        first_initialize_us: first_initialize,
        repeated_initialize_us: distribution(repeated),
        retained_invocation_us: distribution(retained),
        process_rss_initial_bytes: rss_initial,
        process_rss_after_repeated_initialization_bytes: rss_after_repeated,
        process_rss_loaded_bytes: rss_loaded,
        requests_per_invocation: requests / scenario.samples,
    })
}

fn scenario(index: usize, small: &[u8]) -> Result<Scenario, String> {
    let mut large = small.to_vec();
    large.resize(LARGE_RAW_BYTES, 0xA5);
    let large_policy = ResourcePolicy {
        module_bytes: 20 << 20,
        total_module_bytes: 80 << 20,
        module_count: 4,
        memory_bytes: 128 << 20,
        address_space_bytes: portable::MAX_MEMORY_BYTES,
        overrides: Vec::new(),
    };
    match index {
        0 => Ok(Scenario {
            name: "small fixture, small document, built-in policy",
            module: small.to_vec(),
            peers: Vec::new(),
            policy: ResourcePolicy::default(),
            document_bytes: 256,
            samples: SMALL_SAMPLES,
        }),
        1 => Ok(Scenario {
            name: "17 MiB fixture overlay, small document",
            module: large.clone(),
            peers: Vec::new(),
            policy: large_policy.clone(),
            document_bytes: 256,
            samples: LARGE_SAMPLES,
        }),
        2 => Ok(Scenario {
            name: "four 17 MiB fixture overlays, 8 GiB logical document",
            module: large.clone(),
            peers: vec![
                ("fixture-peer-1.hem".into(), large.clone()),
                ("fixture-peer-2.hem".into(), large.clone()),
                ("fixture-peer-3.hem".into(), large),
            ],
            policy: large_policy,
            document_bytes: (8_u64 << 30) + 17,
            samples: LARGE_SAMPLES,
        }),
        3 => Ok(Scenario {
            name: "small fixture, small document, guest held at a 64 MiB budget",
            module: small.to_vec(),
            peers: Vec::new(),
            policy: ResourcePolicy {
                memory_bytes: 64 << 20,
                address_space_bytes: 64 << 20,
                ..ResourcePolicy::default()
            },
            document_bytes: 256,
            samples: SMALL_SAMPLES,
        }),
        _ => Err(format!("unknown sizing scenario {index}")),
    }
}

fn os_version() -> Result<String, String> {
    let output = Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .map_err(|error| format!("run sw_vers: {error}"))?;
    if !output.status.success() {
        return Err(format!("sw_vers exited with {}", output.status));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn tool_version(program: &str) -> Result<String, String> {
    let output = Command::new(program)
        .arg("--version")
        .output()
        .map_err(|error| format!("run {program} --version: {error}"))?;
    if !output.status.success() {
        return Err(format!("{program} --version exited with {}", output.status));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn hex_digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn run_child(mut arguments: impl Iterator<Item = String>) -> Result<String, String> {
    let fixture = arguments
        .next()
        .ok_or_else(|| "resource_sizing --scenario needs a fixture".to_owned())?;
    let index = arguments
        .next()
        .ok_or_else(|| "resource_sizing --scenario needs an index".to_owned())?
        .parse::<usize>()
        .map_err(|error| format!("invalid scenario index: {error}"))?;
    if arguments.next().is_some() {
        return Err("resource_sizing --scenario accepts only FIXTURE INDEX".into());
    }
    let small = fs::read(fixture).map_err(|error| format!("read fixture: {error}"))?;
    serde_json::to_string(&measure(scenario(index, &small)?)?)
        .map_err(|error| format!("encode scenario: {error}"))
}

fn run_parent(mut arguments: impl Iterator<Item = String>) -> Result<String, String> {
    let fixture = arguments
        .next()
        .ok_or_else(|| "usage: resource_sizing FIXTURE SOURCE_COMMIT".to_owned())?;
    let source_commit = arguments
        .next()
        .ok_or_else(|| "usage: resource_sizing FIXTURE SOURCE_COMMIT".to_owned())?;
    if arguments.next().is_some() {
        return Err("usage: resource_sizing FIXTURE SOURCE_COMMIT".into());
    }
    let small = fs::read(&fixture).map_err(|error| format!("read fixture: {error}"))?;
    let executable = std::env::current_exe()
        .map_err(|error| format!("locate resource_sizing executable: {error}"))?;
    let mut records = Vec::with_capacity(SCENARIO_COUNT);
    for index in 0..SCENARIO_COUNT {
        let output = Command::new(&executable)
            .args(["--scenario", &fixture, &index.to_string()])
            .output()
            .map_err(|error| format!("run sizing scenario {index}: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "sizing scenario {index} exited with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        records.push(
            serde_json::from_slice::<ScenarioRecord>(&output.stdout)
                .map_err(|error| format!("decode sizing scenario {index}: {error}"))?,
        );
    }
    serde_json::to_string_pretty(&Record {
        schema_version: 2,
        purpose: "Portable HEM configurable-resource sizing (#623) with demand-zero guest memory and preferred image bases (#1041)",
        source_commit,
        platform: std::env::consts::OS,
        architecture: std::env::consts::ARCH,
        os_version: os_version()?,
        rustc_version: tool_version("rustc")?,
        cargo_version: tool_version("cargo")?,
        fixture_source_bytes: small.len(),
        fixture_sha256: hex_digest(&small),
        fixture_build_command: "cargo xwin build --locked --release --target i686-pc-windows-msvc -p hiewbie-hem-fixture",
        measurement_command: "cargo run --release --locked -p hiewbie-hem-portable --features research-fixtures --example resource_sizing -- FIXTURE SOURCE_COMMIT",
        overlay_qualification: "the redistributable generated PE32 fixture is unchanged; opaque overlay bytes increase bounded raw input without changing SizeOfImage",
        scenarios: records,
    })
    .map_err(|error| format!("encode sizing record: {error}"))
}

fn run() -> Result<String, String> {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    if arguments
        .first()
        .is_some_and(|argument| argument == "--scenario")
    {
        run_child(arguments.into_iter().skip(1))
    } else {
        run_parent(arguments.into_iter())
    }
}

fn main() {
    match run() {
        Ok(record) => println!("{record}"),
        Err(error) => {
            eprintln!("resource_sizing: {error}");
            std::process::exit(1);
        }
    }
}
