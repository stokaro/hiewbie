//! Restricted portable execution of original x86 HEM modules.
//!
//! This module is compiled only for explicit legacy-enabled builds. The x86
//! interpreter remains outside the ordinary editor dependency graph and sees
//! only an in-memory copy of the user-selected module.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Seek, Write};
use std::rc::Rc;

use hiewbie_hem::abi::{self, REGISTRATION_SIZE, Registration, Service, status};
use hiewbie_hem::gateway::{self, GatewayHost, GuestMemory, TextEncoding};
use hiewbie_hem::wire::{Reply, Request};
use retrowin32::host;
use retrowin32::{GuestCall, Machine, MachineLimits, Status};

const MODULE_HANDLE: i32 = 1;
const STDOUT_LIMIT: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub module_bytes: usize,
    pub memory_bytes: usize,
    pub instructions: usize,
    pub host_calls: usize,
    pub scheduler_steps: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            module_bytes: 16 << 20,
            memory_bytes: 64 << 20,
            instructions: 10_000_000,
            host_calls: 16_384,
            scheduler_steps: 1_000_000,
        }
    }
}

/// The editor-facing side of one portable HEM session.
///
/// Guest pointers never cross this boundary. The runtime translates checked
/// SDK packets into owned [`Request`] values and copies owned [`Reply`] values
/// back into guest memory.
pub trait GatewayExchange {
    /// Whether this module profile exposes one checked SDK service.
    fn service_allowed(&mut self, service: Service) -> bool;
    /// Exchange one owned request with the editor or a headless oracle.
    fn request(&mut self, request: Request) -> Reply;
    /// Record a stable diagnostic about a malformed or unsupported call.
    fn note(&mut self, text: String);
    /// Decode module text into UTF-8 without exposing a guest pointer.
    fn decode(&mut self, bytes: &[u8], encoding: TextEncoding) -> String;
    /// Encode UTF-8 text for a checked guest buffer.
    fn encode(&mut self, text: &str, encoding: TextEncoding) -> Vec<u8>;
}

#[derive(Default)]
struct RejectAll;

impl GatewayExchange for RejectAll {
    fn service_allowed(&mut self, _service: Service) -> bool {
        false
    }

    fn request(&mut self, _request: Request) -> Reply {
        Reply::Status(status::SERVICE_INVALID)
    }

    fn note(&mut self, _text: String) {}

    fn decode(&mut self, bytes: &[u8], _encoding: TextEncoding) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    fn encode(&mut self, text: &str, _encoding: TextEncoding) -> Vec<u8> {
        text.as_bytes().to_vec()
    }
}

struct GatewayState {
    exchange: Box<dyn GatewayExchange>,
    denied: Vec<String>,
    notes: Vec<String>,
}

impl GatewayState {
    fn new(exchange: Box<dyn GatewayExchange>) -> Self {
        Self {
            exchange,
            denied: Vec::new(),
            notes: Vec::new(),
        }
    }

    fn note(&mut self, text: String) {
        self.notes.push(text.clone());
        self.exchange.note(text);
    }
}

#[derive(Debug)]
pub enum Error {
    Create(String),
    Lifecycle(String),
    Load(String),
    MissingExport(&'static str),
    ModuleStatus(i32),
    Registration(i32),
    GuestMemory(String),
    GuestPointer { purpose: &'static str, address: u32 },
    DeniedHostOperation(&'static str),
    Unloaded,
    SchedulerLimit(usize),
    Engine(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Create(message) => {
                write!(formatter, "cannot create portable HEM runtime: {message}")
            }
            Self::Lifecycle(message) => {
                write!(formatter, "portable HEM lifecycle failed: {message}")
            }
            Self::Load(message) => write!(formatter, "cannot load HEM module: {message}"),
            Self::MissingExport(name) => write!(formatter, "HEM module has no {name} export"),
            Self::ModuleStatus(code) => write!(formatter, "HEM module returned status {code}"),
            Self::Registration(code) => write!(formatter, "invalid HEM registration: {code}"),
            Self::GuestMemory(message) => write!(formatter, "invalid guest memory: {message}"),
            Self::GuestPointer { purpose, address } => write!(
                formatter,
                "HEM {purpose} address {address:#010x} is outside the module image"
            ),
            Self::DeniedHostOperation(operation) => {
                write!(formatter, "portable HEM denied host operation: {operation}")
            }
            Self::Unloaded => write!(formatter, "portable HEM module is unloaded"),
            Self::SchedulerLimit(steps) => {
                write!(
                    formatter,
                    "portable HEM scheduler limit reached at {steps} steps"
                )
            }
            Self::Engine(message) => write!(formatter, "portable HEM engine stopped: {message}"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Default)]
struct HostState {
    exit: Cell<Option<u32>>,
    denied: Cell<Option<&'static str>>,
    stdout: RefCell<Vec<u8>>,
}

struct RestrictedHost {
    files: BTreeMap<String, Vec<u8>>,
    state: Rc<HostState>,
}

impl RestrictedHost {
    fn new(module_name: &str, module: Vec<u8>, state: Rc<HostState>) -> Self {
        Self {
            files: BTreeMap::from([(module_name.to_ascii_lowercase(), module)]),
            state,
        }
    }

    fn file_name(path: &host::WindowsPath) -> String {
        String::from_utf8_lossy(path.file_name().unwrap_or(path.as_bytes())).to_ascii_lowercase()
    }

    fn deny(&self, operation: &'static str) {
        if self.state.denied.get().is_none() {
            self.state.denied.set(Some(operation));
        }
    }
}

struct MemoryFile(Cursor<Vec<u8>>);

impl Read for MemoryFile {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buffer)
    }
}

impl Write for MemoryFile {
    fn write(&mut self, _buffer: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "portable HEM module files are read-only",
        ))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Seek for MemoryFile {
    fn seek(&mut self, position: std::io::SeekFrom) -> std::io::Result<u64> {
        self.0.seek(position)
    }
}

impl host::File for MemoryFile {
    fn stat(&self) -> Result<host::Stat, host::ERROR> {
        Ok(file_stat(self.0.get_ref().len()))
    }

    fn set_len(&self, _length: u64) -> Result<(), host::ERROR> {
        Err(host::ERROR::ACCESS_DENIED)
    }
}

fn file_stat(length: usize) -> host::Stat {
    host::Stat {
        kind: host::StatKind::File,
        size: length as u64,
        atime: 0,
        ctime: 0,
        mtime: 0,
    }
}

impl host::FileSystem for RestrictedHost {
    fn current_dir(&self) -> Result<host::WindowsPathBuf, host::ERROR> {
        Ok(host::WindowsPathBuf::from("C:\\hiewbie"))
    }

    fn open(
        &self,
        path: &host::WindowsPath,
        options: host::FileOptions,
    ) -> Result<Box<dyn host::File>, host::ERROR> {
        if !options.read
            || options.write
            || options.truncate
            || options.create
            || options.create_new
        {
            self.deny("filesystem write");
            return Err(host::ERROR::ACCESS_DENIED);
        }
        let bytes = self
            .files
            .get(&Self::file_name(path))
            .ok_or(host::ERROR::FILE_NOT_FOUND)?;
        Ok(Box::new(MemoryFile(Cursor::new(bytes.clone()))))
    }

    fn stat(&self, path: &host::WindowsPath) -> Result<host::Stat, host::ERROR> {
        self.files
            .get(&Self::file_name(path))
            .map(|bytes| file_stat(bytes.len()))
            .ok_or(host::ERROR::FILE_NOT_FOUND)
    }

    fn read_dir(&self, _path: &host::WindowsPath) -> Result<Box<dyn host::ReadDir>, host::ERROR> {
        self.deny("directory enumeration");
        Err(host::ERROR::ACCESS_DENIED)
    }

    fn create_dir(&self, _path: &host::WindowsPath) -> Result<(), host::ERROR> {
        self.deny("filesystem write");
        Err(host::ERROR::ACCESS_DENIED)
    }

    fn remove_file(&self, _path: &host::WindowsPath) -> Result<(), host::ERROR> {
        self.deny("filesystem write");
        Err(host::ERROR::ACCESS_DENIED)
    }

    fn remove_dir(&self, _path: &host::WindowsPath) -> Result<(), host::ERROR> {
        self.deny("filesystem write");
        Err(host::ERROR::ACCESS_DENIED)
    }
}

struct DeniedWindow(Rc<HostState>);

impl host::Window for DeniedWindow {
    fn set_title(&self, _title: &str) {
        self.0.denied.set(Some("GUI window"));
    }

    fn set_size(&self, _width: u32, _height: u32) {
        self.0.denied.set(Some("GUI window"));
    }

    fn fullscreen(&self) {
        self.0.denied.set(Some("GUI window"));
    }
}

struct DeniedSurface(Rc<HostState>);

impl host::Surface for DeniedSurface {
    fn write_pixels(&self, _pixels: &[u8]) {
        self.0.denied.set(Some("GUI surface"));
    }

    fn show(&self) {
        self.0.denied.set(Some("GUI surface"));
    }

    fn bit_blt(
        &self,
        _destination: &retrowin32::RECT,
        _source: &dyn host::Surface,
        _source_rect: &retrowin32::RECT,
    ) {
        self.0.denied.set(Some("GUI surface"));
    }
}

struct DeniedAudio(Rc<HostState>);

impl host::Audio for DeniedAudio {
    fn write(&mut self, _buffer: &[u8]) {
        self.0.denied.set(Some("audio"));
    }

    fn pos(&mut self) -> usize {
        self.0.denied.set(Some("audio"));
        0
    }
}

impl host::Host for RestrictedHost {
    fn exit(&self, status: u32) {
        self.state.exit.set(Some(status));
    }

    fn ticks(&self) -> u32 {
        0
    }

    fn system_time(&self) -> chrono::DateTime<chrono::Local> {
        chrono::DateTime::from_timestamp(0, 0)
            .expect("the Unix epoch is representable")
            .with_timezone(&chrono::Local)
    }

    fn get_message(&self) -> Option<host::Message> {
        None
    }

    fn block(&self, _wait: Option<u32>) -> bool {
        false
    }

    fn stdout(&self, bytes: &[u8]) {
        let mut output = self.state.stdout.borrow_mut();
        let available = STDOUT_LIMIT.saturating_sub(output.len());
        output.extend_from_slice(&bytes[..bytes.len().min(available)]);
        if bytes.len() > available {
            self.deny("stdout limit");
        }
    }

    fn create_window(&self, _handle: u32) -> Box<dyn host::Window> {
        self.deny("GUI window");
        Box::new(DeniedWindow(Rc::clone(&self.state)))
    }

    fn create_surface(
        &self,
        _handle: u32,
        _options: &host::SurfaceOptions,
    ) -> Box<dyn host::Surface> {
        self.deny("GUI surface");
        Box::new(DeniedSurface(Rc::clone(&self.state)))
    }

    fn init_audio(
        &self,
        _sample_rate: u32,
        _callback: host::AudioCallback,
    ) -> Box<dyn host::Audio> {
        self.deny("audio");
        Box::new(DeniedAudio(Rc::clone(&self.state)))
    }
}

pub struct Runtime {
    module_name: String,
    machine: Machine,
    host: Rc<HostState>,
    scheduler_steps: usize,
    gateway: Rc<RefCell<GatewayState>>,
}

impl Runtime {
    pub fn new(module_name: &str, module: Vec<u8>, limits: Limits) -> Result<Self, Error> {
        Self::with_gateway(module_name, module, limits, RejectAll)
    }

    pub fn with_gateway(
        module_name: &str,
        module: Vec<u8>,
        limits: Limits,
        exchange: impl GatewayExchange + 'static,
    ) -> Result<Self, Error> {
        if module.len() > limits.module_bytes {
            return Err(Error::Create(format!(
                "module is {} bytes; limit is {}",
                module.len(),
                limits.module_bytes
            )));
        }
        let module_name = module_name
            .rsplit(['/', '\\'])
            .next()
            .filter(|name| !name.is_empty())
            .ok_or_else(|| Error::Create("module name is empty".into()))?
            .to_string();
        let host = Rc::new(HostState::default());
        let engine_host = RestrictedHost::new(&module_name, module, Rc::clone(&host));
        let mut machine = Machine::with_limits(
            Box::new(engine_host),
            MachineLimits {
                memory_bytes: limits.memory_bytes,
                instructions: Some(limits.instructions),
                host_calls: Some(limits.host_calls),
            },
        )
        .map_err(|error| Error::Create(error.to_string()))?;
        machine
            .prepare_process(format!("C:\\hiewbie\\{module_name}"))
            .map_err(|error| Error::Lifecycle(error.to_string()))?;
        let gateway = Rc::new(RefCell::new(GatewayState::new(Box::new(exchange))));
        Ok(Self {
            module_name,
            machine,
            host,
            scheduler_steps: limits.scheduler_steps,
            gateway,
        })
    }

    pub fn initialize(mut self) -> Result<Loaded, Error> {
        let gateway = Rc::clone(&self.gateway);
        let gate = self
            .machine
            .install_cdecl_callback(move |call: GuestCall<'_>| serve_gateway(call, &gateway))
            .map_err(|error| Error::Lifecycle(error.to_string()))?;

        self.load_image()?;
        let image = self
            .machine
            .module_image_range(&self.module_name)
            .ok_or_else(|| Error::Load("loaded module image range is unavailable".into()))?;
        let load = self
            .machine
            .export_address(&self.module_name, "Hem_Load")
            .ok_or(Error::MissingExport("Hem_Load"))?;
        validate_guest_span(&image, "Hem_Load", load, 1)?;
        let info = abi::host_info(gate, MODULE_HANDLE, self.module_name.as_bytes());
        let info_address = self
            .machine
            .allocate_guest_bytes(&info)
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        self.machine
            .start_guest_call(load, vec![info_address])
            .map_err(|error| Error::Lifecycle(error.to_string()))?;
        let result = self.drive()? as i32;
        if result != status::OK {
            return Err(Error::ModuleStatus(result));
        }
        let info = self
            .machine
            .read_guest_bytes(info_address, abi::host_info::SIZE)
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        let info: [u8; abi::host_info::SIZE] = info
            .try_into()
            .map_err(|_| Error::GuestMemory("truncated host information".into()))?;
        let registration_address = abi::registration_address(&info);
        validate_guest_span(
            &image,
            "registration",
            registration_address,
            REGISTRATION_SIZE,
        )?;
        let registration = self
            .machine
            .read_guest_bytes(registration_address, REGISTRATION_SIZE)
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        let registration: [u8; REGISTRATION_SIZE] = registration
            .try_into()
            .map_err(|_| Error::GuestMemory("truncated module registration".into()))?;
        let registration = Registration::parse(&registration).map_err(Error::Registration)?;
        validate_guest_span(&image, "entry callback", registration.entry, 1)?;
        if registration.unload != 0 {
            validate_guest_span(&image, "unload callback", registration.unload, 1)?;
        }
        if registration.hem2hem != 0 {
            validate_guest_span(&image, "Hem2Hem callback", registration.hem2hem, 1)?;
        }
        let call_address = self
            .machine
            .allocate_guest_bytes(&abi::Invocation::default().bytes())
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        Ok(Loaded {
            runtime: self,
            registration,
            call_address,
            unloaded: false,
        })
    }

    fn load_image(&mut self) -> Result<u32, Error> {
        self.machine
            .start_load_dll(self.module_name.clone())
            .map_err(|error| Error::Lifecycle(error.to_string()))?;
        self.drive().map_err(|error| match error {
            Error::Engine(message) => Error::Load(message),
            other => other,
        })
    }

    fn drive(&mut self) -> Result<u32, Error> {
        for _ in 0..self.scheduler_steps {
            if !self.machine.run() {
                if let Some(operation) = self.host.denied.get() {
                    return Err(Error::DeniedHostOperation(operation));
                }
                if let Some(result) = self.machine.take_task_result() {
                    return result.map_err(Error::Engine);
                }
                return Err(Error::Engine(machine_status(&self.machine)));
            }
        }
        Err(Error::SchedulerLimit(self.scheduler_steps))
    }
}

fn validate_guest_span(
    image: &std::ops::Range<u32>,
    purpose: &'static str,
    address: u32,
    length: usize,
) -> Result<(), Error> {
    let length = u32::try_from(length).map_err(|_| Error::GuestPointer { purpose, address })?;
    let Some(end) = address.checked_add(length) else {
        return Err(Error::GuestPointer { purpose, address });
    };
    if address < image.start || end > image.end {
        return Err(Error::GuestPointer { purpose, address });
    }
    Ok(())
}

fn machine_status(machine: &Machine) -> String {
    match &machine.emu.status {
        Status::Running => "running without a pending task".into(),
        Status::Blocked => "blocked without a task result".into(),
        Status::Error { message } => message.clone(),
        Status::DebugBreak => "guest debug break".into(),
        Status::Exit(code) => format!("guest process exited with {code}"),
    }
}

struct PortableGateway<'a> {
    call: GuestCall<'a>,
    state: Rc<RefCell<GatewayState>>,
}

impl GuestMemory for PortableGateway<'_> {
    fn readable(&mut self, address: u32, length: usize) -> bool {
        self.call.read(address, length).is_ok()
    }

    fn writable(&mut self, address: u32, length: usize) -> bool {
        self.call.read(address, length).is_ok()
    }

    fn read(&mut self, address: u32, length: usize) -> Option<Vec<u8>> {
        self.call.read(address, length).ok().map(<[u8]>::to_vec)
    }

    fn write(&mut self, address: u32, bytes: &[u8]) -> bool {
        self.call.write(address, bytes).is_ok()
    }

    fn read_c_string(&mut self, address: u32, maximum: usize) -> Option<Vec<u8>> {
        if address == 0 {
            return Some(Vec::new());
        }
        let mut bytes = Vec::new();
        for offset in 0..maximum {
            let address = address.checked_add(u32::try_from(offset).ok()?)?;
            let byte = *self.call.read(address, 1).ok()?.first()?;
            if byte == 0 {
                break;
            }
            bytes.push(byte);
        }
        Some(bytes)
    }
}

impl GatewayHost for PortableGateway<'_> {
    fn known_handle(&mut self, handle: i32) -> bool {
        handle == MODULE_HANDLE
    }

    fn service_allowed(&mut self, service: Service) -> bool {
        let mut state = self.state.borrow_mut();
        let implemented = !matches!(
            service,
            Service::Null
                | Service::Hem2HemGate
                | Service::GetMemory
                | Service::FreeMemory
                | Service::ReallocMemory
        );
        if implemented && state.exchange.service_allowed(service) {
            return true;
        }
        state.denied.push(service.name().into());
        state.note(format!(
            "{} is not enabled by this portable HEM profile",
            service.name()
        ));
        false
    }

    fn request(&mut self, request: Request) -> Reply {
        self.state.borrow_mut().exchange.request(request)
    }

    fn note(&mut self, text: String) {
        self.state.borrow_mut().note(text);
    }

    fn decode(&mut self, bytes: &[u8], encoding: TextEncoding) -> String {
        self.state.borrow_mut().exchange.decode(bytes, encoding)
    }

    fn encode(&mut self, text: &str, encoding: TextEncoding) -> Vec<u8> {
        self.state.borrow_mut().exchange.encode(text, encoding)
    }

    fn allocate(&mut self, _bytes: u32) -> u32 {
        0
    }

    fn release(&mut self, _pointer: u32) -> i32 {
        status::PARAMETER_INVALID
    }

    fn reallocate(&mut self, _pointer: u32, _bytes: u32) -> u32 {
        0
    }

    fn hem2hem_gate(&mut self, _short_name: &[u8]) -> (u32, i32) {
        (0, status::MODULE_NOT_FOUND)
    }

    fn call_line(&mut self, _callback: u32, _index: i32, _data: u32) -> Result<u32, i32> {
        self.state.borrow_mut().note(
            "callback-backed menu and window lines are not enabled by this portable HEM profile"
                .into(),
        );
        Err(status::SERVICE_INVALID)
    }
}

fn serve_gateway(call: GuestCall<'_>, state: &Rc<RefCell<GatewayState>>) -> Result<u32, String> {
    let packet = call.argument_u32(0).map_err(|error| error.to_string())?;
    let mut host = PortableGateway {
        call,
        state: Rc::clone(state),
    };
    let result = gateway::serve(&mut host, packet);
    Ok(result as u32)
}

pub struct Loaded {
    runtime: Runtime,
    pub registration: Registration,
    call_address: u32,
    unloaded: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvocationResult {
    pub result: i32,
    pub returned: abi::Return,
}

impl Loaded {
    pub fn invoke(&mut self, invocation: abi::Invocation) -> Result<InvocationResult, Error> {
        if self.unloaded {
            return Err(Error::Unloaded);
        }
        self.runtime
            .machine
            .write_guest_bytes(self.call_address, &invocation.bytes())
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        self.runtime
            .machine
            .start_guest_call(self.registration.entry, vec![self.call_address])
            .map_err(|error| Error::Lifecycle(error.to_string()))?;
        let result = self.runtime.drive()? as i32;
        let bytes = self
            .runtime
            .machine
            .read_guest_bytes(self.call_address, abi::CALL_SIZE)
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        let bytes: [u8; abi::CALL_SIZE] = bytes
            .try_into()
            .map_err(|_| Error::GuestMemory("truncated invocation result".into()))?;
        Ok(InvocationResult {
            result,
            returned: abi::Return::parse(&bytes),
        })
    }

    /// Runs the module's optional `_cdecl` unload callback exactly once.
    ///
    /// The runtime remains queryable for diagnostics after unloading, but it
    /// refuses later invocations. Dropping a loaded runtime also makes one
    /// bounded best-effort unload attempt.
    pub fn unload(&mut self) -> Result<i32, Error> {
        if self.unloaded {
            return Err(Error::Unloaded);
        }
        self.unloaded = true;
        if self.registration.unload == 0 {
            return Ok(status::OK);
        }
        self.runtime
            .machine
            .start_guest_call(self.registration.unload, Vec::new())
            .map_err(|error| Error::Lifecycle(error.to_string()))?;
        Ok(self.runtime.drive()? as i32)
    }

    #[must_use]
    pub fn denied_gateway_services(&self) -> Vec<String> {
        self.runtime.gateway.borrow().denied.clone()
    }

    #[must_use]
    pub fn gateway_notes(&self) -> Vec<String> {
        self.runtime.gateway.borrow().notes.clone()
    }
}

impl Drop for Loaded {
    fn drop(&mut self) {
        if !self.unloaded {
            let _ = self.unload();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use retrowin32::host::FileSystem;

    #[derive(Default)]
    struct ExchangeRecord {
        requests: Vec<Request>,
        notes: Vec<String>,
    }

    struct FixtureExchange {
        record: Rc<RefCell<ExchangeRecord>>,
    }

    impl GatewayExchange for FixtureExchange {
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
            let reply = match &request {
                Request::GetData => Reply::Data {
                    path: "fixture.bin".into(),
                    length: 0x100,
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
            };
            self.record.borrow_mut().requests.push(request);
            reply
        }

        fn note(&mut self, text: String) {
            self.record.borrow_mut().notes.push(text);
        }

        fn decode(&mut self, bytes: &[u8], _encoding: TextEncoding) -> String {
            String::from_utf8_lossy(bytes).into_owned()
        }

        fn encode(&mut self, text: &str, _encoding: TextEncoding) -> Vec<u8> {
            text.as_bytes().to_vec()
        }
    }

    #[test]
    fn restricted_host_exposes_only_the_selected_module_read_only() {
        let state = Rc::new(HostState::default());
        let host = RestrictedHost::new("probe.hem", vec![1, 2, 3], Rc::clone(&state));
        let mut file = host
            .open(
                host::WindowsPath::new("C:\\hiewbie\\PROBE.HEM"),
                host::FileOptions::read(),
            )
            .unwrap();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, [1, 2, 3]);
        assert_eq!(file.stat().unwrap().size, 3);

        let mut write = host::FileOptions::read();
        write.write = true;
        assert!(
            host.open(host::WindowsPath::new("probe.hem"), write)
                .is_err()
        );
        assert_eq!(state.denied.get(), Some("filesystem write"));
        assert!(
            host.open(
                host::WindowsPath::new("another.hem"),
                host::FileOptions::read()
            )
            .is_err()
        );
    }

    #[test]
    fn scheduler_loads_a_builtin_without_host_authority() {
        let mut runtime =
            Runtime::new("retrowin32_test.dll", Vec::new(), Limits::default()).unwrap();
        let module = runtime.load_image().unwrap();
        assert_ne!(module, 0);
        assert!(runtime.host.denied.get().is_none());
        assert!(
            runtime
                .machine
                .export_address("retrowin32_test.dll", "retrowin32_test_callback1")
                .is_some()
        );
    }

    #[test]
    fn module_pointer_validation_rejects_boundaries_and_overflow() {
        let image = 0x1000..0x2000;
        assert!(validate_guest_span(&image, "test", 0x1000, 1).is_ok());
        assert!(validate_guest_span(&image, "test", 0x1FF0, 16).is_ok());
        assert!(validate_guest_span(&image, "test", 0x0FFF, 1).is_err());
        assert!(validate_guest_span(&image, "test", 0x2000, 1).is_err());
        assert!(validate_guest_span(&image, "test", u32::MAX, 2).is_err());
    }

    #[test]
    fn module_size_is_bounded_before_machine_creation() {
        let limits = Limits {
            module_bytes: 2,
            ..Limits::default()
        };
        let error = Runtime::new("probe.hem", vec![1, 2, 3], limits)
            .err()
            .expect("an oversized module must fail");
        assert_eq!(
            error.to_string(),
            "cannot create portable HEM runtime: module is 3 bytes; limit is 2"
        );
    }

    #[test]
    #[ignore = "requires HIEWBIE_PORTABLE_HEM_FIXTURE built for i686-pc-windows-msvc"]
    fn generated_fixture_registers_through_the_portable_runtime() {
        let path = std::env::var_os("HIEWBIE_PORTABLE_HEM_FIXTURE")
            .expect("HIEWBIE_PORTABLE_HEM_FIXTURE must name the generated DLL");
        let bytes = std::fs::read(path).expect("read the generated HEM fixture");
        let mut loaded = Runtime::new("hiewbie_hem_fixture.hem", bytes.clone(), Limits::default())
            .expect("create the portable runtime")
            .initialize()
            .expect("load and register the HEM fixture");

        assert_eq!(loaded.registration.sdk, abi::SDK_VERSION);
        assert_eq!(loaded.registration.version, (1, 0));
        assert_eq!(loaded.registration.short_name, b"hiewbie fixture");
        assert_eq!(loaded.registration.name, b"hiewbie test module");
        assert_ne!(loaded.registration.entry, 0);
        assert_ne!(loaded.registration.unload, 0);
        assert_ne!(loaded.registration.hem2hem, 0);
        assert!(loaded.denied_gateway_services().is_empty());

        let invoked = loaded
            .invoke(abi::Invocation::default())
            .expect("invoke the registered entry point");
        assert_eq!(invoked.result, status::SERVICE_INVALID);
        assert_eq!(invoked.returned, abi::Return::default());
        assert_eq!(loaded.denied_gateway_services(), ["GetData"]);

        let record = Rc::new(RefCell::new(ExchangeRecord::default()));
        let exchange = FixtureExchange {
            record: Rc::clone(&record),
        };
        let mut loaded = Runtime::with_gateway(
            "hiewbie_hem_fixture.hem",
            bytes.clone(),
            Limits::default(),
            exchange,
        )
        .expect("create a portable runtime with a typed gateway")
        .initialize()
        .expect("load and register the fixture with a typed gateway");
        let invoked = loaded
            .invoke(abi::Invocation::default())
            .expect("run the fixture report through owned requests and replies");
        assert_eq!(invoked.result, status::OK);
        assert_eq!(
            invoked.returned,
            abi::Return {
                actions: abi::action::SET_OFFSET,
                offset: 0x40,
                mode: 0,
            }
        );
        assert!(loaded.denied_gateway_services().is_empty());
        assert!(loaded.gateway_notes().is_empty());

        {
            let record = record.borrow();
            assert_eq!(record.requests.len(), 7);
            assert!(matches!(record.requests[0], Request::GetData));
            assert!(matches!(record.requests[1], Request::Menu { .. }));
            assert!(matches!(
                record.requests[2],
                Request::GetString { ref title, .. } if title == " Find "
            ));
            assert!(matches!(
                record.requests[3],
                Request::Find {
                    flags: 0,
                    offset: 0x20,
                    ref data,
                    mask: None,
                } if data == b"AA"
            ));
            assert!(matches!(
                record.requests[4],
                Request::MarkBlock {
                    start: 0x40,
                    end: 0x41,
                }
            ));
            assert!(matches!(
                record.requests[5],
                Request::Find { flags: 1, ref data, .. } if data.is_empty()
            ));
            let Request::Message { text, .. } = &record.requests[6] else {
                panic!(
                    "expected a completion message, got {:?}",
                    record.requests[6]
                );
            };
            assert_eq!(text, "Found 1 times, first at 00000040");
            assert!(record.notes.is_empty());
        }

        let repeated = loaded
            .invoke(abi::Invocation::default())
            .expect("invoke the same initialized module a second time");
        assert_eq!(repeated, invoked);
        assert_eq!(record.borrow().requests.len(), 14);
        assert_eq!(
            loaded.unload().expect("run the unload callback"),
            status::OK
        );
        assert!(matches!(
            loaded.invoke(abi::Invocation::default()),
            Err(Error::Unloaded)
        ));
        assert!(matches!(loaded.unload(), Err(Error::Unloaded)));

        let successor_record = Rc::new(RefCell::new(ExchangeRecord::default()));
        let successor_exchange = FixtureExchange {
            record: Rc::clone(&successor_record),
        };
        let mut successor = Runtime::with_gateway(
            "hiewbie_hem_fixture.hem",
            bytes,
            Limits::default(),
            successor_exchange,
        )
        .expect("create a successor portable runtime")
        .initialize()
        .expect("initialize a successor after unloading the first runtime");
        let successor_result = successor
            .invoke(abi::Invocation::default())
            .expect("invoke the clean successor runtime");
        assert_eq!(successor_result, invoked);
        assert_eq!(successor_record.borrow().requests.len(), 7);
        assert_eq!(
            successor.unload().expect("unload the successor runtime"),
            status::OK
        );
    }
}
