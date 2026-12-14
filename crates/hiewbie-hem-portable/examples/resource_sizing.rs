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
use hiewbie_hem::portable::ResourcePolicy;
use hiewbie_hem::wire::{Reply, Request};
use hiewbie_hem_portable::{GatewayExchange, Limits, Runtime};
use serde::Serialize;

const SMALL_SAMPLES: usize = 20;
const LARGE_SAMPLES: usize = 8;
const LARGE_RAW_BYTES: usize = (17 << 20) + 1;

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

#[derive(Serialize)]
struct Distribution {
    count: usize,
    p50: u64,
    p95: u64,
    min: u64,
    max: u64,
}

#[derive(Serialize)]
struct ScenarioRecord {
    name: &'static str,
    primary_raw_bytes: usize,
    aggregate_raw_bytes: usize,
    mapped_image_bytes_each: u32,
    module_count: usize,
    document_bytes: u64,
    configured_guest_bytes: u64,
    measured_peak_guest_bytes: Option<u64>,
    measured_peak_guest_note: &'static str,
    cold_initialize_us: Distribution,
    retained_invocation_us: Distribution,
    process_rss_before_bytes: u64,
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
    fixture_source_bytes: usize,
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
    let mut cold = Vec::with_capacity(scenario.samples);
    for _ in 0..scenario.samples {
        let started = Instant::now();
        let mut loaded = create(&scenario)?;
        cold.push(micros(started.elapsed()));
        loaded.unload().map_err(|error| error.to_string())?;
    }

    let rss_before = rss_bytes()?;
    let state = Rc::new(RefCell::new(State::default()));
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
    let rss_loaded = rss_bytes()?;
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
    let requests = state.borrow().requests;
    let aggregate_raw_bytes = scenario
        .peers
        .iter()
        .try_fold(scenario.module.len(), |total, (_, bytes)| {
            total.checked_add(bytes.len())
        })
        .ok_or_else(|| "aggregate fixture bytes overflowed".to_owned())?;
    Ok(ScenarioRecord {
        name: scenario.name,
        primary_raw_bytes: scenario.module.len(),
        aggregate_raw_bytes,
        mapped_image_bytes_each: mapped_image_bytes(&scenario.module)?,
        module_count: scenario.peers.len() + 1,
        document_bytes: scenario.document_bytes,
        configured_guest_bytes: scenario.policy.memory_bytes,
        measured_peak_guest_bytes: None,
        measured_peak_guest_note: "retrowin32 does not expose committed guest pages; configured backing and process RSS are recorded separately",
        cold_initialize_us: distribution(cold),
        retained_invocation_us: distribution(retained),
        process_rss_before_bytes: rss_before,
        process_rss_loaded_bytes: rss_loaded,
        requests_per_invocation: requests / scenario.samples,
    })
}

fn run() -> Result<Record, String> {
    let mut arguments = std::env::args().skip(1);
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
    let mut large = small.clone();
    large.resize(LARGE_RAW_BYTES, 0xA5);
    let large_policy = ResourcePolicy {
        module_bytes: 20 << 20,
        total_module_bytes: 80 << 20,
        module_count: 4,
        memory_bytes: 128 << 20,
        overrides: Vec::new(),
    };
    let scenarios = vec![
        Scenario {
            name: "small fixture, small document",
            module: small.clone(),
            peers: Vec::new(),
            policy: ResourcePolicy::default(),
            document_bytes: 256,
            samples: SMALL_SAMPLES,
        },
        Scenario {
            name: "17 MiB fixture overlay, small document",
            module: large.clone(),
            peers: Vec::new(),
            policy: large_policy.clone(),
            document_bytes: 256,
            samples: LARGE_SAMPLES,
        },
        Scenario {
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
        },
    ];
    let mut records = Vec::with_capacity(scenarios.len());
    for scenario in scenarios {
        records.push(measure(scenario)?);
    }
    Ok(Record {
        schema_version: 1,
        purpose: "Portable HEM configurable-resource sizing (#623)",
        source_commit,
        platform: std::env::consts::OS,
        architecture: std::env::consts::ARCH,
        fixture_source_bytes: small.len(),
        overlay_qualification: "the redistributable generated PE32 fixture is unchanged; opaque overlay bytes increase bounded raw input without changing SizeOfImage",
        scenarios: records,
    })
}

fn main() {
    match run() {
        Ok(record) => println!("{}", serde_json::to_string_pretty(&record).unwrap()),
        Err(error) => {
            eprintln!("resource_sizing: {error}");
            std::process::exit(1);
        }
    }
}
