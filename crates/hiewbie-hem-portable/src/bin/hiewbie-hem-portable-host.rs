//! Runs one qualified original HEM module in the portable interpreter process.
//!
//! The parent editor can stop this process while a guest call or a gateway
//! answer is pending. The child also enforces its active-execution and reply
//! deadlines. It owns all interpreter state, so ending it retires the module
//! without retaining guest globals.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{self, ExitCode};
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use hiewbie_hem::abi::{self, Registration, status};
use hiewbie_hem::gateway::TextEncoding;
use hiewbie_hem::wire::{self, FromHelper, Module, Reply, Request, ToHelper};
#[cfg(debug_assertions)]
use hiewbie_hem_portable::Win32Profile;
use hiewbie_hem_portable::{
    GatewayExchange, Limits, MAX_MODULE_BYTES, MAX_QUALIFIED_MODULES, MAX_TOTAL_MODULE_BYTES,
    OriginalModule, Runtime,
};
use retrowin32::trace;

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
#[cfg(debug_assertions)]
// Test binaries use this path to drive the generated, unredistributed fixture
// through the real child protocol. Release children accept only hash-qualified
// original modules.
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

    fn ask(&mut self, request: Request) -> io::Result<Reply> {
        self.send(&FromHelper::Request(request))?;
        match self.receive()? {
            Some(ToHelper::Reply(reply)) => Ok(reply),
            Some(_) => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the editor sent a command while a gateway reply was pending",
            )),
            None => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the editor closed the gateway while a reply was pending",
            )),
        }
    }
}

#[derive(Clone)]
struct ProtocolExchange {
    channel: Rc<RefCell<Channel>>,
    watchdog: WatchdogHandle,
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
            .ask(request)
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

    fn decode(&mut self, bytes: &[u8], _encoding: TextEncoding) -> String {
        // The two qualified initial profiles use ASCII for every dynamically
        // reached string. Expanding the profile requires an exact OEM/ANSI
        // codec and its own oracle evidence.
        String::from_utf8_lossy(bytes).into_owned()
    }

    fn encode(&mut self, text: &str, _encoding: TextEncoding) -> Vec<u8> {
        text.as_bytes().to_vec()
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

fn module(registration: &Registration) -> Module {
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
    }
}

fn load_failed(channel: &Rc<RefCell<Channel>>, status: i32, detail: String) -> ExitCode {
    let _ = channel
        .borrow_mut()
        .send(&FromHelper::LoadFailed { status, detail });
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

fn module_bytes(path: &Path, aggregate_remaining: usize) -> Result<Vec<u8>, String> {
    let name = module_name(path);
    let mut file = File::open(path).map_err(|error| format!("cannot read {name}: {error}"))?;
    let length = file
        .metadata()
        .map_err(|error| format!("cannot inspect {name}: {error}"))?
        .len();
    if length > MAX_MODULE_BYTES as u64 {
        return Err(format!(
            "{name} is {length} bytes; per-module limit is {MAX_MODULE_BYTES}"
        ));
    }
    if length > aggregate_remaining as u64 {
        return Err(format!(
            "portable HEM images exceed the {MAX_TOTAL_MODULE_BYTES}-byte aggregate limit"
        ));
    }
    let read_limit = MAX_MODULE_BYTES.min(aggregate_remaining);
    let maximum = u64::try_from(read_limit)
        .expect("the portable HEM image limit fits in u64")
        .saturating_add(1);
    let mut bytes = Vec::with_capacity(usize::try_from(length).unwrap_or(read_limit));
    Read::by_ref(&mut file)
        .take(maximum)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read {name}: {error}"))?;
    if bytes.len() > read_limit {
        return Err(if read_limit < MAX_MODULE_BYTES {
            format!("portable HEM images exceed the {MAX_TOTAL_MODULE_BYTES}-byte aggregate limit")
        } else {
            format!("{name} exceeds the {MAX_MODULE_BYTES}-byte per-module limit while being read")
        });
    }
    Ok(bytes)
}

fn module_paths(arguments: impl Iterator<Item = OsString>) -> Result<Vec<OsString>, String> {
    let paths: Vec<_> = arguments.take(MAX_QUALIFIED_MODULES + 1).collect();
    if paths.is_empty() {
        return Err("the portable HEM host needs one module path".into());
    }
    if paths.len() > MAX_QUALIFIED_MODULES {
        return Err(format!(
            "portable HEM instance has more than {MAX_QUALIFIED_MODULES} modules"
        ));
    }
    Ok(paths)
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
    let initialized: Result<_, String> = execution.active(|| {
        let mut paths = module_paths(std::env::args_os().skip(1))?.into_iter();
        let path = paths.next().expect("module_paths rejects an empty list");
        let primary_bytes = module_bytes(Path::new(&path), MAX_TOTAL_MODULE_BYTES)?;
        #[cfg(debug_assertions)]
        if std::env::var_os(GENERATED_FIXTURE_VARIABLE).is_some() {
            if paths.next().is_some() {
                return Err("the generated portable HEM test fixture accepts no peers".into());
            }
            let exchange = ProtocolExchange {
                channel: Rc::clone(&channel),
                watchdog: execution.clone(),
            };
            return Runtime::with_gateway_profile(
                "hiewbie_hem_fixture.hem",
                primary_bytes,
                Limits::default(),
                Win32Profile::GeneratedFixture,
                exchange,
            )
            .and_then(Runtime::initialize)
            .map_err(|error| error.to_string());
        }
        let profile = OriginalModule::identify(&primary_bytes)
            .ok_or_else(|| "the module has no qualified portable HEM profile".to_owned())?;
        let mut aggregate_bytes = primary_bytes.len();
        let mut peers = Vec::new();
        for path in paths {
            let bytes = module_bytes(
                Path::new(&path),
                MAX_TOTAL_MODULE_BYTES.saturating_sub(aggregate_bytes),
            )?;
            aggregate_bytes = aggregate_bytes
                .checked_add(bytes.len())
                .expect("module_bytes enforces the aggregate limit");
            let peer = OriginalModule::identify(&bytes)
                .ok_or_else(|| "a peer module has no qualified portable HEM profile".to_owned())?;
            peers.push((peer, bytes));
        }
        let exchange = ProtocolExchange {
            channel: Rc::clone(&channel),
            watchdog: execution.clone(),
        };
        Runtime::with_original_peers(
            profile,
            primary_bytes,
            peers,
            Limits::for_original_module(profile),
            exchange,
        )
        .and_then(Runtime::initialize)
        .map_err(|error| error.to_string())
    });
    let mut loaded = match initialized {
        Ok(loaded) => loaded,
        Err(detail) => return load_failed(&channel, status::LOAD_DLL, detail),
    };
    if channel
        .borrow_mut()
        .send(&FromHelper::Loaded(module(&loaded.registration)))
        .is_err()
    {
        return ExitCode::from(PROTOCOL_FAILURE);
    }
    for peer in &loaded.peers {
        if channel
            .borrow_mut()
            .send(&FromHelper::PeerLoaded(module(peer)))
            .is_err()
        {
            return ExitCode::from(PROTOCOL_FAILURE);
        }
    }

    loop {
        let message = match channel.borrow_mut().receive() {
            Ok(message) => message,
            Err(_) => return ExitCode::from(PROTOCOL_FAILURE),
        };
        match message {
            Some(ToHelper::Invoke(call)) => {
                let returned = execution.active(|| loaded.invoke(call));
                match returned {
                    Ok(returned) => {
                        let result = returned.result;
                        let actions = returned.returned.actions;
                        let offset = returned.returned.offset;
                        let mode = returned.returned.mode;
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
                        let returned = FromHelper::Returned {
                            result,
                            actions,
                            offset,
                            mode,
                            hooks: 0,
                        };
                        if channel.borrow_mut().send(&returned).is_err() {
                            return ExitCode::from(PROTOCOL_FAILURE);
                        }
                    }
                    Err(error) => {
                        let _ = channel
                            .borrow_mut()
                            .send(&FromHelper::Note(error.to_string()));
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
                let _ = channel.borrow_mut().send(&FromHelper::Unloaded { result });
                return ExitCode::SUCCESS;
            }
            Some(ToHelper::Reply(_) | ToHelper::Screen { .. } | ToHelper::Key(_)) => {
                return ExitCode::from(PROTOCOL_FAILURE);
            }
            None => {
                let _ = execution.active(|| loaded.unload());
                return ExitCode::SUCCESS;
            }
        }
    }
}

fn write_trace(record: &trace::Record) {
    eprintln!("{}/{}", record.context, record.msg);
}

fn main() -> ExitCode {
    if let Ok(scheme) = std::env::var("HIEWBIE_HEM_TRACE") {
        trace::set_output(write_trace);
        trace::set_scheme(&scheme);
    }
    run()
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::process::Command;
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn module_paths_are_bounded_before_any_image_is_read() {
        assert_eq!(
            module_paths(std::iter::empty()).unwrap_err(),
            "the portable HEM host needs one module path"
        );
        assert_eq!(
            module_paths(
                (0..=MAX_QUALIFIED_MODULES).map(|index| OsString::from(index.to_string()))
            )
            .unwrap_err(),
            format!("portable HEM instance has more than {MAX_QUALIFIED_MODULES} modules")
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
        file.set_len((MAX_MODULE_BYTES + 1) as u64).unwrap();
        drop(file);
        let error = module_bytes(&path, MAX_TOTAL_MODULE_BYTES).unwrap_err();
        assert!(error.contains("per-module limit"), "{error}");

        fs::write(&path, [0; 2]).unwrap();
        let error = module_bytes(&path, 1).unwrap_err();
        assert!(error.contains("aggregate limit"), "{error}");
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
        let (_watchdog, handle, expired) =
            watchdog(Duration::from_millis(100), Duration::from_millis(100));
        assert!(!handle.begin_wait().unwrap());
        handle.start();
        thread::sleep(Duration::from_millis(30));
        handle.finish();
        assert!(matches!(
            expired.recv_timeout(Duration::from_millis(150)),
            Err(RecvTimeoutError::Timeout)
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
