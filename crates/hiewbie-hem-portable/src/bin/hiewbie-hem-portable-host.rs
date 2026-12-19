//! Runs one original HEM module in the portable interpreter process.
//!
//! The parent editor can stop this process while a guest call or a gateway
//! answer is pending. The child also enforces its active-execution and reply
//! deadlines. It owns all interpreter state, so ending it retires the module
//! without retaining guest globals.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{self, ExitCode};
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use hiewbie_hem::abi::{self, Registration, status};
use hiewbie_hem::gateway::TextEncoding;
use hiewbie_hem::portable::{self, ResourcePolicy};
use hiewbie_hem::wire::{self, Dep, FromHelper, Module, Reply, Request, ToHelper};
#[cfg(debug_assertions)]
use hiewbie_hem_portable::Win32Profile;
use hiewbie_hem_portable::{FileAuthority, GatewayExchange, Limits, Runtime};
use retrowin32::trace;
use sha2::{Digest, Sha256};

const PROTOCOL_FAILURE: u8 = 3;
const MODULE_FAILURE: u8 = 1;
const TIMEOUT_FAILURE: i32 = 124;
// Kiewtai's qualified registry scan takes about 56 seconds on the reference
// machine, so the child fallback must allow materially more than a short UI
// action. Frontends remain free to impose a stricter wall-clock deadline.
const ACTIVE_EXECUTION_TIME: Duration = Duration::from_secs(120);
// A user may legitimately leave a gateway dialog open. Bound that wait
// separately so it does not consume guest execution time or live forever.
const GATEWAY_REPLY_TIME: Duration = Duration::from_secs(600);
const QUALIFICATION_TRACE_VARIABLE: &str = "HIEWBIE_HEM_QUALIFICATION_TRACE";
#[cfg(debug_assertions)]
// Test binaries use this path to drive the generated, unredistributed fixture
// through its narrower fixture profile. Release children admit any validated
// PE32 x86 HEM image under the generic restricted policy; exact hashes carry
// qualification evidence, not additional authority.
const GENERATED_FIXTURE_VARIABLE: &str = "HIEWBIE_PORTABLE_HEM_TEST_GENERATED_FIXTURE";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TimeoutKind {
    ActiveExecution,
    GatewayReply,
}

impl TimeoutKind {
    const fn detail(self) -> &'static str {
        match self {
            Self::ActiveExecution => "portable HEM active execution exceeded the 120 second limit",
            Self::GatewayReply => "portable HEM gateway reply wait exceeded the 600 second limit",
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum WatchState {
    Idle,
    Active {
        remaining: Duration,
        since: Instant,
    },
    Waiting {
        active_remaining: Duration,
        deadline: Instant,
    },
    Stop,
}

struct Watchdog {
    shared: Arc<(Mutex<WatchState>, Condvar)>,
    thread: Option<JoinHandle<()>>,
    active_limit: Duration,
    reply_limit: Duration,
}

#[derive(Clone)]
struct WatchdogHandle {
    shared: Arc<(Mutex<WatchState>, Condvar)>,
    active_limit: Duration,
    reply_limit: Duration,
}

impl Watchdog {
    fn new(
        active_limit: Duration,
        reply_limit: Duration,
        expired: impl FnOnce(TimeoutKind) + Send + 'static,
    ) -> Self {
        let shared = Arc::new((Mutex::new(WatchState::Idle), Condvar::new()));
        let watched = Arc::clone(&shared);
        let thread = thread::spawn(move || {
            let (state, changed) = &*watched;
            let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
            loop {
                let (deadline, kind) = match *state {
                    WatchState::Idle => {
                        state = changed
                            .wait(state)
                            .unwrap_or_else(|error| error.into_inner());
                        continue;
                    }
                    WatchState::Active { remaining, since } => {
                        (since + remaining, TimeoutKind::ActiveExecution)
                    }
                    WatchState::Waiting { deadline, .. } => (deadline, TimeoutKind::GatewayReply),
                    WatchState::Stop => return,
                };
                let now = Instant::now();
                if now >= deadline {
                    drop(state);
                    expired(kind);
                    return;
                }
                let waited = changed.wait_timeout(state, deadline - now);
                (state, _) = waited.unwrap_or_else(|error| error.into_inner());
            }
        });
        Self {
            shared,
            thread: Some(thread),
            active_limit,
            reply_limit,
        }
    }

    fn handle(&self) -> WatchdogHandle {
        WatchdogHandle {
            shared: Arc::clone(&self.shared),
            active_limit: self.active_limit,
            reply_limit: self.reply_limit,
        }
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        let (state, changed) = &*self.shared;
        *state.lock().unwrap_or_else(|error| error.into_inner()) = WatchState::Stop;
        changed.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl WatchdogHandle {
    fn active<T>(&self, operation: impl FnOnce() -> T) -> T {
        self.start();
        let result = operation();
        self.finish();
        result
    }

    fn start(&self) {
        let (state, changed) = &*self.shared;
        *state.lock().unwrap_or_else(|error| error.into_inner()) = WatchState::Active {
            remaining: self.active_limit,
            since: Instant::now(),
        };
        changed.notify_one();
    }

    fn begin_wait(&self) -> Result<bool, TimeoutKind> {
        let (state, changed) = &*self.shared;
        let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
        let WatchState::Active { remaining, since } = *state else {
            return Ok(false);
        };
        let now = Instant::now();
        let Some(active_remaining) = remaining.checked_sub(now.saturating_duration_since(since))
        else {
            return Err(TimeoutKind::ActiveExecution);
        };
        *state = WatchState::Waiting {
            active_remaining,
            deadline: now + self.reply_limit,
        };
        changed.notify_one();
        Ok(true)
    }

    fn resume(&self) -> Result<(), TimeoutKind> {
        let (state, changed) = &*self.shared;
        let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
        let WatchState::Waiting {
            active_remaining,
            deadline,
        } = *state
        else {
            return Ok(());
        };
        let now = Instant::now();
        if now >= deadline {
            return Err(TimeoutKind::GatewayReply);
        }
        *state = WatchState::Active {
            remaining: active_remaining,
            since: now,
        };
        changed.notify_one();
        Ok(())
    }

    fn finish(&self) {
        let (state, changed) = &*self.shared;
        *state.lock().unwrap_or_else(|error| error.into_inner()) = WatchState::Idle;
        changed.notify_one();
    }
}

#[derive(Clone)]
struct Sender {
    output: Arc<Mutex<Box<dyn Write + Send>>>,
}

impl Sender {
    fn send(&self, message: &FromHelper) -> io::Result<()> {
        let mut output = self
            .output
            .lock()
            .map_err(|_| io::Error::other("the portable HEM output lock is poisoned"))?;
        wire::write_frame(&mut *output, &message.encode())?;
        output.flush()
    }
}

struct Channel {
    input: Box<dyn Read>,
    sender: Sender,
}

impl Channel {
    fn stdio() -> Self {
        Self {
            input: Box::new(io::stdin()),
            sender: Sender {
                output: Arc::new(Mutex::new(Box::new(io::stdout()))),
            },
        }
    }

    fn send(&mut self, message: &FromHelper) -> io::Result<()> {
        self.sender.send(message)
    }

    fn receive(&mut self) -> io::Result<Option<ToHelper>> {
        let Some(frame) = wire::read_frame(&mut self.input)? else {
            return Ok(None);
        };
        Ok(Some(ToHelper::decode(&frame)?))
    }

    fn ask(&mut self, request: Request, files: &FileAuthority) -> io::Result<Reply> {
        self.send(&FromHelper::Request(request))?;
        loop {
            match self.receive()? {
                Some(ToHelper::Reply(reply)) => return Ok(reply),
                Some(ToHelper::FileGrant {
                    path,
                    bytes,
                    writable,
                    exists,
                }) => files
                    .grant(path, bytes, writable, exists)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?,
                Some(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "the editor sent a command while a gateway reply was pending",
                    ));
                }
                None => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "the editor closed the gateway while a reply was pending",
                    ));
                }
            }
        }
    }
}

#[derive(Clone)]
struct ProtocolExchange {
    channel: Rc<RefCell<Channel>>,
    watchdog: WatchdogHandle,
    files: FileAuthority,
}

impl ProtocolExchange {
    fn fail() -> ! {
        process::exit(i32::from(PROTOCOL_FAILURE))
    }
}

impl GatewayExchange for ProtocolExchange {
    fn service_allowed(&mut self, _service: abi::Service) -> bool {
        true
    }

    fn request(&mut self, request: Request) -> Reply {
        let waiting = self
            .watchdog
            .begin_wait()
            .unwrap_or_else(|kind| timed_out(&self.channel.borrow().sender, kind));
        let reply = self
            .channel
            .borrow_mut()
            .ask(request, &self.files)
            .unwrap_or_else(|_| Self::fail());
        if waiting {
            self.watchdog
                .resume()
                .unwrap_or_else(|kind| timed_out(&self.channel.borrow().sender, kind));
        }
        reply
    }

    fn note(&mut self, text: String) {
        if self
            .channel
            .borrow_mut()
            .send(&FromHelper::Note(text))
            .is_err()
        {
            Self::fail();
        }
    }

    fn decode(&mut self, bytes: &[u8], encoding: TextEncoding) -> String {
        match encoding {
            // Qualified portable dialogs use the editor's fixed PC OEM table.
            // Other Windows OEM pages need separate evidence and configuration.
            TextEncoding::Oem => bytes
                .iter()
                .copied()
                .map(hiewbie_core::codepage::cp437)
                .collect(),
            TextEncoding::Ansi => String::from_utf8_lossy(bytes).into_owned(),
        }
    }

    fn encode(&mut self, text: &str, encoding: TextEncoding) -> Vec<u8> {
        match encoding {
            TextEncoding::Oem => text
                .chars()
                .map(|character| hiewbie_core::codepage::encode_cp437(character).unwrap_or(b'?'))
                .collect(),
            TextEncoding::Ansi => text.as_bytes().to_vec(),
        }
    }

    fn gate_requested(&mut self, short_name: &[u8], result: i32) {
        if self
            .channel
            .borrow_mut()
            .send(&FromHelper::GateRequested {
                short_name: String::from_utf8_lossy(short_name).into_owned(),
                result,
            })
            .is_err()
        {
            Self::fail();
        }
    }
}

fn module(registration: &Registration, load_address: u32) -> Module {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    Module {
        flags: registration.flags,
        sdk: registration.sdk,
        version: registration.version,
        short_name: text(&registration.short_name),
        name: text(&registration.name),
        about: [
            text(&registration.about[0]),
            text(&registration.about[1]),
            text(&registration.about[2]),
        ],
        unload: registration.unload != 0,
        hem2hem: registration.hem2hem != 0,
        load_address: Some(load_address),
        dep: Dep::NotApplicable,
    }
}

fn load_failed(channel: &Rc<RefCell<Channel>>, status: i32, detail: String) -> ExitCode {
    let _ = channel.borrow_mut().send(&FromHelper::LoadFailed {
        status,
        detail,
        dep: Dep::NotApplicable,
    });
    ExitCode::from(MODULE_FAILURE)
}

fn timed_out(sender: &Sender, kind: TimeoutKind) -> ! {
    let _ = sender.send(&FromHelper::Note(kind.detail().into()));
    process::exit(TIMEOUT_FAILURE)
}

fn module_name(path: &Path) -> std::borrow::Cow<'_, str> {
    path.file_name()
        .map_or_else(|| "module".into(), |name| name.to_string_lossy())
}

fn module_bytes(path: &Path, aggregate_remaining: u64) -> Result<(Vec<u8>, [u8; 32]), String> {
    let name = module_name(path);
    let mut file = File::open(path).map_err(|error| format!("cannot read {name}: {error}"))?;
    let length = file
        .metadata()
        .map_err(|error| format!("cannot inspect {name}: {error}"))?
        .len();
    if length > portable::MAX_MODULE_BYTES {
        return Err(format!(
            "{name} is {length} bytes; portable HEM implementation limit is {} bytes and cannot be increased by settings",
            portable::MAX_MODULE_BYTES
        ));
    }
    if length > aggregate_remaining {
        return Err(format!(
            "{name} is {length} bytes; effective hem.portable.total_module_bytes limit has {aggregate_remaining} bytes remaining; supported session maximum is {} bytes",
            portable::MAX_TOTAL_MODULE_BYTES
        ));
    }
    let read_limit = portable::MAX_MODULE_BYTES.min(aggregate_remaining);
    let maximum = read_limit.saturating_add(1);
    let capacity = usize::try_from(length)
        .unwrap_or_else(|_| usize::try_from(read_limit).expect("the image maximum fits usize"));
    let mut bytes = Vec::with_capacity(capacity);
    Read::by_ref(&mut file)
        .take(maximum)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read {name}: {error}"))?;
    if bytes.len() as u64 > read_limit {
        return Err(if read_limit < portable::MAX_MODULE_BYTES {
            format!(
                "{name} exceeds the effective hem.portable.total_module_bytes remainder of {aggregate_remaining} bytes while being read"
            )
        } else {
            format!(
                "{name} exceeds the {}-byte implementation limit while being read",
                portable::MAX_MODULE_BYTES
            )
        });
    }
    let digest = Sha256::digest(&bytes).into();
    Ok((bytes, digest))
}

fn startup(
    mut arguments: impl Iterator<Item = OsString>,
) -> Result<(ResourcePolicy, Vec<OsString>), String> {
    let Some(flag) = arguments.next() else {
        return Err("the portable HEM host needs a versioned resource policy".into());
    };
    if flag != portable::ARGUMENT {
        return Err(format!(
            "the portable HEM host needs {} before module paths",
            portable::ARGUMENT
        ));
    }
    let encoded = arguments
        .next()
        .ok_or_else(|| "the portable HEM resource policy has no value".to_owned())?;
    let encoded = encoded
        .to_str()
        .ok_or_else(|| "the portable HEM resource policy is not UTF-8".to_owned())?;
    let policy = ResourcePolicy::decode(encoded).map_err(|error| error.to_string())?;
    let maximum = usize::try_from(portable::MAX_MODULE_COUNT)
        .expect("the portable HEM module maximum fits usize");
    let paths: Vec<_> = arguments.take(maximum + 1).collect();
    if paths.is_empty() {
        return Err("the portable HEM host needs one module path".into());
    }
    if paths.len() > maximum {
        return Err(format!(
            "portable HEM instance has more than {} modules",
            portable::MAX_MODULE_COUNT
        ));
    }
    Ok((policy, paths))
}

fn run() -> ExitCode {
    let channel = Rc::new(RefCell::new(Channel::stdio()));
    if channel
        .borrow_mut()
        .send(&FromHelper::Hello {
            protocol: wire::PROTOCOL,
            pointer_bits: 32,
        })
        .is_err()
    {
        return ExitCode::from(PROTOCOL_FAILURE);
    }

    let timeout_sender = channel.borrow().sender.clone();
    let watchdog = Watchdog::new(ACTIVE_EXECUTION_TIME, GATEWAY_REPLY_TIME, move |kind| {
        timed_out(&timeout_sender, kind)
    });
    let execution = watchdog.handle();
    let files = FileAuthority::default();
    let initialized: Result<_, String> = execution.active(|| {
        let (policy, paths) = startup(std::env::args_os().skip(1))?;
        let mut paths = paths.into_iter();
        let path = paths.next().expect("module_paths rejects an empty list");
        let (primary_bytes, primary_digest) =
            module_bytes(Path::new(&path), portable::MAX_TOTAL_MODULE_BYTES)?;
        let effective = policy.effective(&primary_digest, true);
        if primary_bytes.len() as u64 > effective.module_bytes {
            return Err(format!(
                "{} is {} bytes; effective per-module limit is {} bytes from hem.portable.module_bytes or its artifact override; supported maximum is {} bytes",
                module_name(Path::new(&path)),
                primary_bytes.len(),
                effective.module_bytes,
                portable::MAX_MODULE_BYTES
            ));
        }
        let module_count = paths.len() + 1;
        if module_count as u64 > u64::from(effective.module_count) {
            return Err(format!(
                "portable HEM instance requests {module_count} modules; effective hem.portable.module_count limit is {}; supported maximum is {} modules",
                effective.module_count,
                portable::MAX_MODULE_COUNT
            ));
        }
        #[cfg(debug_assertions)]
        if std::env::var_os(GENERATED_FIXTURE_VARIABLE).is_some() {
            if paths.next().is_some() {
                return Err("the generated portable HEM test fixture accepts no peers".into());
            }
            let exchange = ProtocolExchange {
                channel: Rc::clone(&channel),
                watchdog: execution.clone(),
                files: files.clone(),
            };
            return Runtime::with_gateway_profile(
                "hiewbie_hem_fixture.hem",
                primary_bytes,
                Limits {
                    module_bytes: usize::try_from(effective.module_bytes)
                        .expect("the portable HEM per-module maximum fits usize"),
                    memory_bytes: usize::try_from(effective.memory_bytes)
                        .expect("the portable HEM guest-memory maximum fits usize"),
                    address_space_bytes: usize::try_from(effective.address_space_bytes)
                        .expect("the portable HEM guest-memory maximum fits usize"),
                    ..Limits::default()
                },
                Win32Profile::GeneratedFixture,
                exchange,
            )
            .and_then(Runtime::initialize)
            .map_err(|error| error.to_string());
        }
        let primary_name = module_name(Path::new(&path)).into_owned();
        let mut aggregate_bytes = primary_bytes.len() as u64;
        let mut peers = Vec::new();
        for path in paths {
            let (bytes, digest) = module_bytes(
                Path::new(&path),
                effective.total_module_bytes.saturating_sub(aggregate_bytes),
            )?;
            let peer_policy = policy.effective(&digest, false);
            if bytes.len() as u64 > peer_policy.module_bytes {
                return Err(format!(
                    "{} is {} bytes; effective per-module limit is {} bytes from hem.portable.module_bytes or its artifact override; supported maximum is {} bytes",
                    module_name(Path::new(&path)),
                    bytes.len(),
                    peer_policy.module_bytes,
                    portable::MAX_MODULE_BYTES
                ));
            }
            aggregate_bytes = aggregate_bytes
                .checked_add(bytes.len() as u64)
                .expect("module_bytes enforces the aggregate limit");
            let name = Path::new(&path)
                .file_name()
                .and_then(|name| name.to_str())
                .filter(|name| !name.is_empty())
                .ok_or_else(|| "a peer module file name is unavailable".to_owned())?
                .to_owned();
            peers.push((name, bytes));
        }
        let exchange = ProtocolExchange {
            channel: Rc::clone(&channel),
            watchdog: execution.clone(),
            files: files.clone(),
        };
        Runtime::with_restricted_peers_policy_and_files(
            &primary_name,
            primary_bytes,
            peers,
            Limits::for_portable_module(),
            policy,
            files.clone(),
            exchange,
        )
        .and_then(Runtime::initialize)
        .map_err(|error| error.to_string())
    });
    let mut loaded = match initialized {
        Ok(loaded) => loaded,
        Err(detail) => return load_failed(&channel, status::LOAD_DLL, detail),
    };
    // A module with only a Hem2Hem gate serves other modules: the editor
    // reads its registration and unloads it, and nothing invokes it.
    let primary = module(&loaded.registration, loaded.load_address);
    let announced = if loaded.peer_only() {
        FromHelper::PeerOnly(primary)
    } else {
        FromHelper::Loaded(primary)
    };
    if channel.borrow_mut().send(&announced).is_err() {
        return ExitCode::from(PROTOCOL_FAILURE);
    }
    if !loaded.peer_only() {
        for (peer, address) in loaded.peers.iter().zip(&loaded.peer_load_addresses) {
            if channel
                .borrow_mut()
                .send(&FromHelper::PeerLoaded(module(peer, *address)))
                .is_err()
            {
                return ExitCode::from(PROTOCOL_FAILURE);
            }
        }
    }

    loop {
        let message = match channel.borrow_mut().receive() {
            Ok(message) => message,
            Err(_) => return ExitCode::from(PROTOCOL_FAILURE),
        };
        match message {
            Some(ToHelper::FileGrant {
                path,
                bytes,
                writable,
                exists,
            }) => {
                if let Err(error) = files.grant(path, bytes, writable, exists) {
                    let _ = channel.borrow_mut().send(&FromHelper::Note(error));
                }
            }
            Some(ToHelper::Invoke(call)) => {
                let returned = execution.active(|| loaded.invoke(call));
                match returned {
                    Ok(returned) => {
                        let result = returned.result;
                        let actions = returned.returned.actions;
                        let offset = returned.returned.offset;
                        let mode = returned.returned.mode;
                        if result >= 0
                            && !returned.console_input.is_empty()
                            && channel
                                .borrow_mut()
                                .send(&FromHelper::ConsoleInput {
                                    records: returned.console_input,
                                })
                                .is_err()
                        {
                            return ExitCode::from(PROTOCOL_FAILURE);
                        }
                        for clipboard in returned.clipboard {
                            if channel
                                .borrow_mut()
                                .send(&FromHelper::Clipboard {
                                    format: clipboard.format,
                                    bytes: clipboard.bytes,
                                })
                                .is_err()
                            {
                                return ExitCode::from(PROTOCOL_FAILURE);
                            }
                        }
                        if result >= 0 {
                            for output in loaded.take_file_outputs() {
                                if channel
                                    .borrow_mut()
                                    .send(&FromHelper::FileOutput {
                                        path: output.path,
                                        bytes: output.bytes,
                                    })
                                    .is_err()
                                {
                                    return ExitCode::from(PROTOCOL_FAILURE);
                                }
                            }
                            for output in loaded.take_file_time_outputs() {
                                if channel
                                    .borrow_mut()
                                    .send(&FromHelper::FileTimeOutput {
                                        path: output.path,
                                        modified_unix_nanos: output.modified_unix_nanos,
                                    })
                                    .is_err()
                                {
                                    return ExitCode::from(PROTOCOL_FAILURE);
                                }
                            }
                        } else {
                            loaded.discard_file_time_outputs();
                        }
                        // Some legacy modules do not publish an unload
                        // callback. The editor may retire their child after
                        // the command, so retain the qualification trace at
                        // the completed command boundary as well.
                        if let Err(error) = write_qualification_trace(&loaded) {
                            let _ = channel.borrow_mut().send(&FromHelper::Note(format!(
                                "cannot write portable HEM qualification trace: {error}"
                            )));
                        }
                        let hooks = match loaded.hooks() {
                            Ok(hooks) => hooks,
                            Err(error) => {
                                let _ = channel
                                    .borrow_mut()
                                    .send(&FromHelper::Note(error.to_string()));
                                return ExitCode::from(MODULE_FAILURE);
                            }
                        };
                        let returned = FromHelper::Returned {
                            result,
                            actions,
                            offset,
                            mode,
                            hooks,
                            memory: loaded.memory_stats(),
                        };
                        if channel.borrow_mut().send(&returned).is_err() {
                            return ExitCode::from(PROTOCOL_FAILURE);
                        }
                    }
                    Err(error) => {
                        let _ = channel
                            .borrow_mut()
                            .send(&FromHelper::Note(error.to_string()));
                        let _ = execution.active(|| loaded.unload());
                        let _ = write_qualification_trace(&loaded);
                        return ExitCode::from(MODULE_FAILURE);
                    }
                }
            }
            Some(ToHelper::Unload) => {
                let unloaded = execution.active(|| loaded.unload());
                let result = match unloaded {
                    Ok(result) => result,
                    Err(error) => {
                        let _ = channel
                            .borrow_mut()
                            .send(&FromHelper::Note(error.to_string()));
                        status::ERROR
                    }
                };
                if let Err(error) = write_qualification_trace(&loaded) {
                    let _ = channel.borrow_mut().send(&FromHelper::Note(format!(
                        "cannot write portable HEM qualification trace: {error}"
                    )));
                }
                let _ = channel.borrow_mut().send(&FromHelper::Unloaded {
                    result,
                    memory: loaded.memory_stats(),
                });
                return ExitCode::SUCCESS;
            }
            Some(ToHelper::Key(key)) => match execution.active(|| loaded.pass_key(key)) {
                Ok((record, byte)) => {
                    if channel
                        .borrow_mut()
                        .send(&FromHelper::Key { record, byte })
                        .is_err()
                    {
                        return ExitCode::from(PROTOCOL_FAILURE);
                    }
                }
                Err(error) => {
                    let _ = channel
                        .borrow_mut()
                        .send(&FromHelper::Note(error.to_string()));
                    return ExitCode::from(MODULE_FAILURE);
                }
            },
            Some(ToHelper::Screen {
                columns,
                rows,
                hidden,
                cells,
            }) => match execution.active(|| loaded.pass_screen(columns, rows, hidden, &cells)) {
                Ok(cells) => {
                    if channel
                        .borrow_mut()
                        .send(&FromHelper::Screen { cells })
                        .is_err()
                    {
                        return ExitCode::from(PROTOCOL_FAILURE);
                    }
                }
                Err(error) => {
                    let _ = channel
                        .borrow_mut()
                        .send(&FromHelper::Note(error.to_string()));
                    return ExitCode::from(MODULE_FAILURE);
                }
            },
            Some(ToHelper::Reply(_)) => {
                return ExitCode::from(PROTOCOL_FAILURE);
            }
            None => {
                let _ = execution.active(|| loaded.unload());
                let _ = write_qualification_trace(&loaded);
                return ExitCode::SUCCESS;
            }
        }
    }
}

fn write_trace(record: &trace::Record) {
    eprintln!("{}/{}", record.context, record.msg);
}

static QUALIFICATION_WIN32_TRACE: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();

fn record_qualification_win32(record: &trace::Record) {
    let function = record
        .msg
        .split_once('(')
        .map_or(record.msg.as_str(), |item| item.0);
    let entry = format!("win32\t{}\t{function}", record.context);
    QUALIFICATION_WIN32_TRACE
        .get_or_init(|| Mutex::new(BTreeSet::new()))
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(entry);
}

fn write_qualification_trace(loaded: &hiewbie_hem_portable::Loaded) -> io::Result<()> {
    let Some(path) = std::env::var_os(QUALIFICATION_TRACE_VARIABLE) else {
        return Ok(());
    };
    let mut entries: BTreeSet<String> = loaded
        .gateway_trace()
        .into_iter()
        .map(|event| format!("hem\t{}\t{}\t{}", event.module, event.phase, event.service))
        .collect();
    if let Some(win32) = QUALIFICATION_WIN32_TRACE.get() {
        entries.extend(
            win32
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .iter()
                .cloned(),
        );
    }
    let mut text = entries.into_iter().collect::<Vec<_>>().join("\n");
    text.push('\n');
    std::fs::write(path, text)
}

fn main() -> ExitCode {
    if std::env::var_os(QUALIFICATION_TRACE_VARIABLE).is_some() {
        trace::set_output(record_qualification_win32);
        trace::set_scheme("^*");
    } else if let Ok(scheme) = std::env::var("HIEWBIE_HEM_TRACE") {
        trace::set_output(write_trace);
        trace::set_scheme(&scheme);
    }
    run()
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::process::Command;
    use std::sync::mpsc::{self, Receiver, TryRecvError};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn module_paths_are_bounded_before_any_image_is_read() {
        assert_eq!(
            startup(std::iter::empty()).unwrap_err(),
            "the portable HEM host needs a versioned resource policy"
        );
        let encoded = ResourcePolicy::default().encode().unwrap();
        let maximum = usize::try_from(portable::MAX_MODULE_COUNT).unwrap();
        let arguments = [OsString::from(portable::ARGUMENT), OsString::from(encoded)]
            .into_iter()
            .chain((0..=maximum).map(|index| OsString::from(index.to_string())));
        assert_eq!(
            startup(arguments).unwrap_err(),
            format!(
                "portable HEM instance has more than {} modules",
                portable::MAX_MODULE_COUNT
            )
        );
    }

    #[test]
    fn module_reads_stop_at_the_per_image_and_aggregate_limits() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "hiewbie-hem-bounded-image-{}-{nonce}.hem",
            process::id()
        ));
        let file = File::create(&path).unwrap();
        file.set_len(portable::MAX_MODULE_BYTES + 1).unwrap();
        drop(file);
        let error = module_bytes(&path, portable::MAX_TOTAL_MODULE_BYTES).unwrap_err();
        assert!(error.contains("implementation limit"), "{error}");

        fs::write(&path, [0; 2]).unwrap();
        let error = module_bytes(&path, 1).unwrap_err();
        assert!(error.contains("hem.portable.total_module_bytes"), "{error}");
        fs::remove_file(path).unwrap();
    }

    fn watchdog(
        active: Duration,
        reply: Duration,
    ) -> (Watchdog, WatchdogHandle, Receiver<TimeoutKind>) {
        let (expired, observed) = mpsc::channel();
        let watchdog = Watchdog::new(active, reply, move |kind| {
            let _ = expired.send(kind);
        });
        let handle = watchdog.handle();
        (watchdog, handle, observed)
    }

    #[test]
    fn active_execution_time_is_cumulative_across_gateway_waits() {
        let (_watchdog, handle, expired) =
            watchdog(Duration::from_millis(500), Duration::from_secs(1));
        handle.start();
        thread::sleep(Duration::from_millis(150));
        assert!(handle.begin_wait().unwrap());
        thread::sleep(Duration::from_millis(300));
        assert!(matches!(expired.try_recv(), Err(mpsc::TryRecvError::Empty)));
        handle.resume().unwrap();
        assert_eq!(
            expired.recv_timeout(Duration::from_millis(800)).unwrap(),
            TimeoutKind::ActiveExecution
        );
    }

    #[test]
    fn gateway_reply_wait_has_its_own_deadline() {
        let (_watchdog, handle, expired) =
            watchdog(Duration::from_secs(2), Duration::from_millis(150));
        handle.start();
        assert!(handle.begin_wait().unwrap());
        assert_eq!(
            expired.recv_timeout(Duration::from_secs(1)).unwrap(),
            TimeoutKind::GatewayReply
        );
    }

    #[test]
    fn idle_and_finished_invocations_do_not_arm_the_watchdog() {
        // Inspect the state transition directly instead of racing a 100 ms
        // deadline against a loaded CI runner. The expiration paths have
        // separate tests; this one proves that idle work never starts a timer
        // and a completed invocation leaves no timer behind.
        let (watchdog, handle, expired) =
            watchdog(Duration::from_secs(60), Duration::from_secs(60));
        assert!(!handle.begin_wait().unwrap());
        handle.start();
        handle.finish();
        let (state, _) = &*handle.shared;
        assert!(matches!(
            *state.lock().unwrap_or_else(|error| error.into_inner()),
            WatchState::Idle
        ));
        assert!(matches!(expired.try_recv(), Err(TryRecvError::Empty)));

        drop(handle);
        drop(watchdog);
        assert!(matches!(
            expired.try_recv(),
            Err(TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn timeout_process_probe() {
        let Some(path) = std::env::var_os("HIEWBIE_HEM_TIMEOUT_PROBE") else {
            return;
        };
        let output = File::create(path).unwrap();
        timed_out(
            &Sender {
                output: Arc::new(Mutex::new(Box::new(output))),
            },
            TimeoutKind::GatewayReply,
        );
    }

    #[test]
    fn timeout_exits_with_a_stable_note() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "hiewbie-hem-timeout-{}-{nonce}.frame",
            process::id()
        ));
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::timeout_process_probe", "--nocapture"])
            .env("HIEWBIE_HEM_TIMEOUT_PROBE", &path)
            .output()
            .unwrap();
        assert_eq!(child.status.code(), Some(TIMEOUT_FAILURE));
        let frame = fs::read(&path).unwrap();
        fs::remove_file(path).unwrap();
        let payload = wire::read_frame(&mut frame.as_slice()).unwrap().unwrap();
        assert_eq!(
            FromHelper::decode(&payload).unwrap(),
            FromHelper::Note(TimeoutKind::GatewayReply.detail().into())
        );
    }
}
