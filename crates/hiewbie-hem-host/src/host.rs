//! Loads one module, answers its gateway calls and reports to the editor.
//!
//! The module may call the gateway from its entry thread, a callback, or a
//! thread of its own. A reentrant process-wide turn keeps one request and its
//! reply together while still allowing a callback on the owning thread.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString, c_void};
use std::fs::File;
use std::io::{self, Read};
use std::marker::PhantomData;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::thread::{self, ThreadId};
use std::time::Duration;

use hiewbie_hem::abi::{self, CALL_SIZE, Invocation, REGISTRATION_SIZE, Registration, status};
use hiewbie_hem::gateway::{
    self, GatewayHost, GuestMemory, MemoryEvent, MemoryLedgers, TextEncoding,
};
use hiewbie_hem::imports;
use hiewbie_hem::wire::{self, Dep, FromHelper, MemoryStats, Module, Reply, Request, ToHelper};
use windows_sys::Win32::Foundation::{
    CloseHandle, FreeLibrary, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, HMODULE,
    INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Globalization::{
    CP_ACP, CP_OEMCP, MultiByteToWideChar, WideCharToMultiByte,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
    STD_OUTPUT_HANDLE, SetConsoleCtrlHandler, SetStdHandle,
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX,
    SEM_NOOPENFILEERRORBOX, SetErrorMode, SetUnhandledExceptionFilter,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW, GetProcAddress, LOAD_LIBRARY_AS_DATAFILE,
    LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW, SetDllDirectoryW,
};
use windows_sys::Win32::System::Memory::{
    GetProcessHeap, HEAP_ZERO_MEMORY, HeapAlloc, HeapFree, HeapReAlloc,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, GetProcessDEPPolicy, OpenThread,
    PROCESS_DEP_ENABLE, PROCESS_DEP_NONE, SetProcessDEPPolicy, THREAD_SYNCHRONIZE,
    WaitForMultipleObjects,
};

use crate::{console_hooks, memory, program};

type LoadFn = unsafe extern "C" fn(*mut u8) -> i32;
type EntryFn = unsafe extern "C" fn(*mut u8) -> i32;
type UnloadFn = unsafe extern "C" fn() -> i32;
type LineFn = unsafe extern "C" fn(i32, *mut c_void) -> *const u8;

/// The handle the module to run receives. Peers get the handles after it.
const MODULE_HANDLE: i32 = 1;

/// The most peer modules one run loads.
const MAX_PEERS: usize = 16;

/// The largest block the memory services hand out.
const MAX_ALLOCATION: u32 = 1 << 30;

/// The exit status when the editor stops answering or breaks the protocol.
const PROTOCOL_FAILURE: u8 = 3;

struct Channel {
    input: File,
    output: File,
}

struct Gate {
    channel: Channel,
    heap: HANDLE,
    blocks: HashSet<u32>,
    /// The SDK memory calls of each module, for F6 Info.
    ledgers: MemoryLedgers,
    /// The loaded modules, which another module can reach through Hem2Hem.
    modules: Vec<Hosted>,
}

/// What the gateway knows about a loaded module.
struct Hosted {
    handle: i32,
    short_name: Vec<u8>,
    hem2hem: u32,
}

struct State {
    gate: Option<Gate>,
    /// Peers loaded during a run because a module asked for them. They
    /// unload with the others.
    late_peers: Vec<Loaded>,
}

/// The gateway state belongs to the process: a module may call the gateway
/// from a thread it started, as HiewLua does when it reads the file for
/// TempLuator from SciView's window thread.
struct Shared(RefCell<State>);

// SAFETY: only the thread that holds `TURN` touches the cell (see
// `with_state`), so two threads never use it at once. The heap and pipe
// handles in it belong to the process, not to a thread.
unsafe impl Sync for Shared {}

static STATE: Shared = Shared(RefCell::new(State {
    gate: None,
    late_peers: Vec::new(),
}));

/// One thread at a time uses the gateway state, for a whole gateway call, so
/// that a request and its reply never interleave with another thread's. The
/// thread that holds the turn may take it again: a menu's line function runs
/// inside a call and may call the gateway itself.
struct Turn {
    holder: Mutex<(Option<ThreadId>, usize)>,
    released: Condvar,
}

static TURN: Turn = Turn {
    holder: Mutex::new((None, 0)),
    released: Condvar::new(),
};

/// The turn, until it drops on the thread that took it.
struct Held(PhantomData<*const ()>);

impl Turn {
    fn take(&self) -> Held {
        let me = thread::current().id();
        let mut holder = self.holder.lock().unwrap_or_else(PoisonError::into_inner);
        while holder.0.is_some_and(|owner| owner != me) {
            holder = self
                .released
                .wait(holder)
                .unwrap_or_else(PoisonError::into_inner);
        }
        holder.0 = Some(me);
        holder.1 += 1;
        Held(PhantomData)
    }

    /// The turn, unless another thread holds it.
    fn try_take(&self) -> Option<Held> {
        let me = thread::current().id();
        let mut holder = self.holder.lock().unwrap_or_else(PoisonError::into_inner);
        if holder.0.is_some_and(|owner| owner != me) {
            return None;
        }
        holder.0 = Some(me);
        holder.1 += 1;
        Some(Held(PhantomData))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut holder = TURN.holder.lock().unwrap_or_else(PoisonError::into_inner);
        holder.1 -= 1;
        if holder.1 == 0 {
            holder.0 = None;
            TURN.released.notify_all();
        }
    }
}

/// This run turned data execution prevention on, which Windows does not let
/// a process turn off again.
static DEP_ON: AtomicBool = AtomicBool::new(false);

/// This run turned data execution prevention off for a module or peer
/// without the compatible mark.
static DEP_OFF: AtomicBool = AtomicBool::new(false);

/// DEP as Windows reports it for this process, read back after
/// [`data_execution`] decided it.
fn dep_state() -> Dep {
    let mut flags = 0u32;
    let mut permanent = 0;
    // SAFETY: both pointers are to locals, and the pseudo handle of the
    // current process needs no close.
    if unsafe { GetProcessDEPPolicy(GetCurrentProcess(), &mut flags, &mut permanent) } == 0 {
        return Dep::Unknown;
    }
    if flags & PROCESS_DEP_ENABLE != 0 {
        Dep::Enabled
    } else if DEP_OFF.load(Ordering::Relaxed) {
        Dep::DisabledForCompatibility
    } else {
        Dep::DisabledBySystem
    }
}

fn with_state<T>(work: impl FnOnce(&mut State) -> io::Result<T>) -> io::Result<T> {
    let _turn = TURN.take();
    let mut state = STATE
        .0
        .try_borrow_mut()
        .map_err(|_| io::Error::other("gateway busy"))?;
    work(&mut state)
}

fn with_gate<T>(work: impl FnOnce(&mut Gate) -> io::Result<T>) -> io::Result<T> {
    with_state(|state| {
        let gate = state
            .gate
            .as_mut()
            .ok_or_else(|| io::Error::other("the gateway is closed"))?;
        work(gate)
    })
}

fn send(message: &FromHelper) -> io::Result<()> {
    with_gate(|gate| wire::write_frame(&mut gate.channel.output, &message.encode()))
}

fn receive() -> io::Result<Option<ToHelper>> {
    with_gate(|gate| match wire::read_frame(&mut gate.channel.input)? {
        None => Ok(None),
        Some(frame) => Ok(Some(ToHelper::decode(&frame)?)),
    })
}

/// Sends a request and waits for its reply. The editor going away ends the
/// helper: the module cannot continue without it.
///
/// While the editor shows the module's dialog, it may pass its screens and
/// keys through the module's console hooks, which it learns of first. HIEW
/// draws its dialogs and reads their keys inside the module's call too.
fn ask(request: Request) -> Reply {
    // The reply to this request, not to another thread's.
    let _turn = TURN.take();
    let hooks = console_hooks::hooks();
    if REPORTED_HOOKS.swap(hooks, Ordering::SeqCst) != hooks
        && send(&FromHelper::Hooked { hooks }).is_err()
    {
        std::process::exit(i32::from(PROTOCOL_FAILURE));
    }
    if send(&FromHelper::Request(request)).is_err() {
        std::process::exit(i32::from(PROTOCOL_FAILURE));
    }
    loop {
        match receive() {
            Ok(Some(ToHelper::Reply(reply))) => return reply,
            Ok(Some(message @ (ToHelper::Screen { .. } | ToHelper::Key(_)))) => {
                if serve_console(message).is_err() {
                    std::process::exit(i32::from(PROTOCOL_FAILURE));
                }
            }
            _ => std::process::exit(i32::from(PROTOCOL_FAILURE)),
        }
    }
}

/// The hooks last reported to the editor.
static REPORTED_HOOKS: AtomicU32 = AtomicU32::new(0);

/// Passes a screen or a key from the editor through the module's console
/// hook and sends back what the module left.
fn serve_console(message: ToHelper) -> io::Result<()> {
    match message {
        ToHelper::Screen {
            columns,
            rows,
            hidden,
            mut cells,
        } => {
            let written = console_hooks::write_screen(columns, rows, hidden, &mut cells);
            send(&FromHelper::Screen {
                cells: if written { cells } else { Vec::new() },
            })
        }
        ToHelper::Key(key) => {
            // A key the helper cannot pass goes back unchanged, after a note
            // that says why.
            let (record, byte) = console_hooks::pass_key(key).unwrap_or_else(|reason| {
                let _ = send(&FromHelper::Note(reason.into()));
                (Some(key), 0)
            });
            send(&FromHelper::Key { record, byte })
        }
        _ => Err(io::Error::other("not a console message")),
    }
}

fn note(text: String) {
    if send(&FromHelper::Note(text)).is_err() {
        std::process::exit(i32::from(PROTOCOL_FAILURE));
    }
}

/// Text in a code page as UTF-8.
fn decode(bytes: &[u8], code_page: u32) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let Ok(length) = i32::try_from(bytes.len()) else {
        return String::from_utf8_lossy(bytes).into_owned();
    };
    // SAFETY: the input pointer and length describe `bytes`; a null output
    // asks for the length only.
    let units = unsafe { MultiByteToWideChar(code_page, 0, bytes.as_ptr(), length, null_mut(), 0) };
    if units <= 0 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let mut wide = vec![0u16; units as usize];
    // SAFETY: the output buffer holds the number of units just reported.
    let written = unsafe {
        MultiByteToWideChar(
            code_page,
            0,
            bytes.as_ptr(),
            length,
            wide.as_mut_ptr(),
            units,
        )
    };
    wide.truncate(written.max(0) as usize);
    String::from_utf16_lossy(&wide)
}

/// UTF-8 text in a code page.
fn encode(text: &str, code_page: u32) -> Vec<u8> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return Vec::new();
    }
    let Ok(length) = i32::try_from(wide.len()) else {
        return Vec::new();
    };
    // SAFETY: the input describes `wide`; a null output asks for the length.
    let bytes = unsafe {
        WideCharToMultiByte(
            code_page,
            0,
            wide.as_ptr(),
            length,
            null_mut(),
            0,
            std::ptr::null(),
            null_mut(),
        )
    };
    if bytes <= 0 {
        return Vec::new();
    }
    let mut encoded = vec![0u8; bytes as usize];
    // SAFETY: the output buffer holds the number of bytes just reported.
    let written = unsafe {
        WideCharToMultiByte(
            code_page,
            0,
            wide.as_ptr(),
            length,
            encoded.as_mut_ptr(),
            bytes,
            std::ptr::null(),
            null_mut(),
        )
    };
    encoded.truncate(written.max(0) as usize);
    encoded
}

fn allocate(bytes: u32) -> u32 {
    if bytes > MAX_ALLOCATION {
        return 0;
    }
    with_gate(|gate| {
        // SAFETY: the process heap outlives the helper; the size is bounded.
        let block = unsafe { HeapAlloc(gate.heap, HEAP_ZERO_MEMORY, bytes.max(1) as usize) };
        let address = block as usize as u32;
        if address != 0 {
            gate.blocks.insert(address);
        }
        Ok(address)
    })
    .unwrap_or(0)
}

fn release(pointer: u32) -> i32 {
    with_gate(|gate| {
        if !gate.blocks.remove(&pointer) {
            return Ok(status::PARAMETER_INVALID);
        }
        // SAFETY: the block came from this heap and was not freed before.
        let freed = unsafe { HeapFree(gate.heap, 0, pointer as usize as *const c_void) };
        Ok(if freed != 0 {
            status::OK
        } else {
            status::ERROR
        })
    })
    .unwrap_or(status::INTERNAL)
}

fn reallocate(pointer: u32, bytes: u32) -> u32 {
    if pointer == 0 {
        return allocate(bytes);
    }
    if bytes > MAX_ALLOCATION {
        return 0;
    }
    with_gate(|gate| {
        if !gate.blocks.contains(&pointer) {
            return Ok(0);
        }
        // SAFETY: the block came from this heap and is still allocated.
        let block = unsafe {
            HeapReAlloc(
                gate.heap,
                HEAP_ZERO_MEMORY,
                pointer as usize as *const c_void,
                bytes.max(1) as usize,
            )
        };
        let address = block as usize as u32;
        if address != 0 {
            gate.blocks.remove(&pointer);
            gate.blocks.insert(address);
        }
        Ok(address)
    })
    .unwrap_or(0)
}

struct NativeGateway;

impl GuestMemory for NativeGateway {
    fn readable(&mut self, address: u32, length: usize) -> bool {
        memory::readable(address, length)
    }

    fn writable(&mut self, address: u32, length: usize) -> bool {
        memory::writable(address, length)
    }

    fn read(&mut self, address: u32, length: usize) -> Option<Vec<u8>> {
        memory::read(address, length)
    }

    fn write(&mut self, address: u32, bytes: &[u8]) -> bool {
        memory::write(address, bytes)
    }

    fn read_c_string(&mut self, address: u32, maximum: usize) -> Option<Vec<u8>> {
        memory::c_string(address, maximum)
    }
}

impl GatewayHost for NativeGateway {
    fn known_handle(&mut self, handle: i32) -> bool {
        with_gate(|gate| Ok(gate.modules.iter().any(|module| module.handle == handle)))
            .unwrap_or(false)
    }

    fn request(&mut self, request: Request) -> Reply {
        ask(request)
    }

    fn note(&mut self, text: String) {
        note(text);
    }

    fn decode(&mut self, bytes: &[u8], encoding: TextEncoding) -> String {
        decode(
            bytes,
            match encoding {
                TextEncoding::Ansi => CP_ACP,
                TextEncoding::Oem => CP_OEMCP,
            },
        )
    }

    fn encode(&mut self, text: &str, encoding: TextEncoding) -> Vec<u8> {
        encode(
            text,
            match encoding {
                TextEncoding::Ansi => CP_ACP,
                TextEncoding::Oem => CP_OEMCP,
            },
        )
    }

    fn allocate(&mut self, bytes: u32) -> u32 {
        allocate(bytes)
    }

    fn release(&mut self, pointer: u32) -> i32 {
        release(pointer)
    }

    fn reallocate(&mut self, pointer: u32, bytes: u32) -> u32 {
        reallocate(pointer, bytes)
    }

    fn record_memory(&mut self, handle: i32, event: MemoryEvent) {
        let _ = with_gate(|gate| {
            gate.ledgers.record(handle, event);
            Ok(())
        });
    }

    fn hem2hem_gate(&mut self, short_name: &[u8]) -> (u32, i32) {
        let found = with_gate(|gate| {
            Ok(gate
                .modules
                .iter()
                .find(|module| abi::same_short_name(short_name, &module.short_name))
                .map(|module| module.hem2hem))
        })
        .ok()
        .flatten()
        .or_else(|| load_wanted_peer(short_name));
        let (gate, result) = match found {
            Some(0) => (0, status::HEM2HEM_NULL),
            Some(gate) => (gate, status::OK),
            None => (0, status::MODULE_NOT_FOUND),
        };
        let requested = FromHelper::GateRequested {
            short_name: decode(short_name, CP_OEMCP),
            result,
        };
        if send(&requested).is_err() {
            std::process::exit(i32::from(PROTOCOL_FAILURE));
        }
        (gate, result)
    }

    fn call_line(&mut self, callback: u32, index: i32, data: u32) -> Result<u32, i32> {
        // SAFETY: the module passed this as its line callback. It runs module
        // code, which the user agreed to run; nothing here is borrowed.
        let callback: LineFn = unsafe { std::mem::transmute(callback as usize) };
        // SAFETY: as above; the shared bridge checks the returned pointer
        // before reading it.
        let line = unsafe { callback(index, data as usize as *mut c_void) };
        Ok(line as usize as u32)
    }
}

fn serve(address: u32) -> i32 {
    let _turn = TURN.take();
    gateway::serve(&mut NativeGateway, address)
}

/// The gateway the module calls with each packet.
extern "C" fn gate(packet: *mut c_void) -> i32 {
    let address = packet as usize as u32;
    std::panic::catch_unwind(|| serve(address)).unwrap_or(status::INTERNAL)
}

fn gate_address() -> u32 {
    let gate: extern "C" fn(*mut c_void) -> i32 = gate;
    gate as *const () as usize as u32
}

/// A loaded module.
struct Loaded {
    library: HMODULE,
    registration: Registration,
    /// Where Windows mapped the image.
    address: u32,
    /// The module may keep a pointer to what `Hem_Load` received.
    _host_info: Box<[u8; abi::host_info::SIZE]>,
}

/// The first byte and the end of the module image.
fn image_range(library: HMODULE) -> Option<(u32, u32)> {
    let base = library as usize as u32;
    let headers = memory::u32_at(base.checked_add(0x3C)?)?;
    let nt = base.checked_add(headers)?;
    if memory::read(nt, 4)? != b"PE\0\0" {
        return None;
    }
    // The optional header follows the 4-byte signature and the 20-byte
    // file header; SizeOfImage is at offset 56 in it.
    let size = memory::u32_at(nt.checked_add(24 + 56)?)?;
    Some((base, base.checked_add(size)?))
}

/// The folder of this helper, next to `hiewbie.exe`. It plays the role of the
/// HIEW folder, where modules expect their companion DLLs and settings.
fn helper_folder() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()?
        .parent()
        .map(Path::to_path_buf)
}

/// Search the helper's folder for DLLs after the module's own folder, and
/// never the current directory, which belongs to the user's file.
fn search_helper_folder(folder: &Path) {
    let wide: Vec<u16> = folder.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: the path is zero-terminated. The call only changes this
    // process's DLL search path.
    unsafe { SetDllDirectoryW(wide.as_ptr()) };
}

/// Decides data execution prevention (DEP) before any module loads, since
/// it cannot change once on. Modules for HIEW's 32-bit process predate DEP:
/// some run code from sections they did not mark executable, as ASPack and
/// other packers do. DEP stays on when the module and every peer carry the
/// mark that they run with it. Otherwise it is off for this run, and the
/// returned note names the file without the mark.
fn data_execution(images: &[&OsStr]) -> Option<String> {
    let unmarked = images.iter().find(|image| !nx_compatible(Path::new(image)));
    let Some(image) = unmarked else {
        // SAFETY: changes this process's DEP setting only. The helper is
        // linked without the compatible mark, so the call can still do it.
        if unsafe { SetProcessDEPPolicy(PROCESS_DEP_ENABLE) } != 0 {
            DEP_ON.store(true, Ordering::Relaxed);
        }
        return None;
    };
    let name = Path::new(image).file_name().map_or_else(
        || Path::new(image).display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    // SAFETY: as above.
    if unsafe { SetProcessDEPPolicy(PROCESS_DEP_NONE) } != 0 {
        DEP_OFF.store(true, Ordering::Relaxed);
        return Some(format!(
            "Data execution prevention is off for this run: {name} is not marked compatible with it"
        ));
    }
    // SAFETY: reads this thread's last error.
    let error = unsafe { GetLastError() };
    Some(format!(
        "{name} is not marked compatible with data execution prevention, and Windows keeps it on (error {error}); the module may fail to load or run"
    ))
}

/// Whether an image carries the DEP-compatible mark. A file that cannot be
/// read as a PE32 image does not.
fn nx_compatible(path: &Path) -> bool {
    let mut bytes = Vec::new();
    let read = File::open(path).and_then(|file| file.take(HEADER_BYTES).read_to_end(&mut bytes));
    read.is_ok() && imports::header(&bytes).is_ok_and(|image| image.is_nx_compatible())
}

/// Enough of a file for its PE headers.
const HEADER_BYTES: u64 = 64 << 10;

/// The most bytes read from a module or a companion DLL to list its imports.
const MAX_IMAGE: u64 = 64 << 20;

fn imports_of(path: &Path) -> Option<Vec<String>> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_IMAGE)
        .read_to_end(&mut bytes)
        .ok()?;
    imports::read(&bytes).ok().map(|image| image.imports)
}

/// Where Windows finds a DLL for a module in `module_folder`: a file in the
/// module's or the helper's folder, or elsewhere on the search path.
enum Found {
    Beside(PathBuf),
    Elsewhere,
    Missing,
}

fn find_dll(name: &str, module_folder: &Path, helper: Option<&Path>) -> Found {
    for folder in [Some(module_folder), helper].into_iter().flatten() {
        let path = folder.join(name);
        if path.is_file() {
            return Found::Beside(path);
        }
    }
    let wide: Vec<u16> = OsStr::new(name).encode_wide().chain(Some(0)).collect();
    // SAFETY: the name is zero-terminated. A data-file load maps the file
    // without running its code or resolving its imports.
    let library = unsafe { LoadLibraryExW(wide.as_ptr(), null_mut(), LOAD_LIBRARY_AS_DATAFILE) };
    if library.is_null() {
        return Found::Missing;
    }
    // SAFETY: the handle comes from the successful load above.
    unsafe { FreeLibrary(library) };
    Found::Elsewhere
}

/// The DLLs that keep a module from loading: its own imports and those of
/// the companion DLLs found beside it or beside the helper.
fn missing_dlls(module: &Path, helper: Option<&Path>) -> Vec<String> {
    let Some(module_folder) = module.parent() else {
        return Vec::new();
    };
    let mut missing: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    let mut pending = vec![(module.to_path_buf(), 0)];
    while let Some((image, depth)) = pending.pop() {
        for name in imports_of(&image).unwrap_or_default() {
            if imports::is_api_set(&name) || !seen.insert(name.to_ascii_lowercase()) {
                continue;
            }
            match find_dll(&name, module_folder, helper) {
                Found::Beside(path) if depth < 2 => pending.push((path, depth + 1)),
                Found::Missing => missing.push(name),
                Found::Beside(_) | Found::Elsewhere => {}
            }
        }
    }
    missing
}

fn describe_missing(missing: &[String]) -> String {
    let named: Vec<String> = missing
        .iter()
        .map(|name| match imports::provider(name) {
            Some(provider) => format!("{name} (from {provider})"),
            None => name.clone(),
        })
        .collect();
    format!(
        "The module needs {}, which Windows cannot find. Put the DLL next to the module or next to hiewbie.exe, or install what provides it (error 126)",
        named.join(", ")
    )
}

/// Load a module with its own handle. It needs an entry point, a Hem2Hem
/// gate or both; one with only a gate serves other modules.
fn load(path: &OsStr, handle: i32) -> Result<Loaded, (i32, String)> {
    // The module may call the gateway from Hem_Load, so its handle is known
    // before; its short name and gate are known after.
    let _ = with_gate(|gate| {
        gate.modules.push(Hosted {
            handle,
            short_name: Vec::new(),
            hem2hem: 0,
        });
        Ok(())
    });
    let loaded = load_image(path, handle);
    let _ = with_gate(|gate| {
        match &loaded {
            Ok(loaded) => {
                if let Some(module) = gate.modules.iter_mut().find(|m| m.handle == handle) {
                    module
                        .short_name
                        .clone_from(&loaded.registration.short_name);
                    module.hem2hem = loaded.registration.hem2hem;
                }
            }
            Err(_) => gate.modules.retain(|module| module.handle != handle),
        }
        Ok(())
    });
    loaded
}

fn load_image(path: &OsStr, handle: i32) -> Result<Loaded, (i32, String)> {
    let helper = helper_folder();
    if let Some(folder) = &helper {
        search_helper_folder(folder);
    }
    let wide: Vec<u16> = path.encode_wide().chain(Some(0)).collect();
    // SAFETY: the path is zero-terminated. Loading runs the module's own
    // initialization, which the user agreed to run.
    let library =
        unsafe { LoadLibraryExW(wide.as_ptr(), null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
    if library.is_null() {
        // SAFETY: reads this thread's last error.
        let error = unsafe { GetLastError() };
        let missing = if error == 126 {
            missing_dlls(Path::new(path), helper.as_deref())
        } else {
            Vec::new()
        };
        let detail = if error == 193 {
            "Windows reports that the module is not a 32-bit DLL (error 193)".to_owned()
        } else if !missing.is_empty() {
            describe_missing(&missing)
        } else {
            format!("Windows could not load the module (error {error})")
        };
        return Err((status::LOAD_DLL, detail));
    }
    let Some((first, end)) = image_range(library) else {
        return Err((status::LOAD_DLL, "The module image has no PE header".into()));
    };
    program::redirect(first, end);
    console_hooks::redirect_reads(first, end);
    // SAFETY: the name is zero-terminated and the library is loaded.
    let Some(export) = (unsafe { GetProcAddress(library, c"Hem_Load".as_ptr().cast()) }) else {
        return Err((
            status::NO_LOAD_ADDRESS,
            "The module exports no Hem_Load".into(),
        ));
    };
    // SAFETY: the SDK declares Hem_Load as a cdecl function of one pointer
    // that returns int.
    let hem_load: LoadFn = unsafe { std::mem::transmute(export) };
    let file = encode(&path.to_string_lossy(), CP_ACP);
    let mut host_info = Box::new(abi::host_info(gate_address(), handle, &file));
    // SAFETY: the structure has the documented size and lives as long as
    // the module.
    let result = unsafe { hem_load(host_info.as_mut_ptr()) };
    if result < 0 {
        let reason = status::describe(result).unwrap_or("Hem_Load failed");
        return Err((result, format!("Hem_Load returned {result}: {reason}")));
    }
    let address = abi::registration_address(&host_info);
    if address == 0 {
        return Err((
            status::MODULE_INFO_NULL,
            "The module did not register".into(),
        ));
    }
    let Some(bytes) = memory::read(address, REGISTRATION_SIZE) else {
        return Err((
            status::PARAMETER_INVALID,
            "The module registration is not readable".into(),
        ));
    };
    let mut copied = [0; REGISTRATION_SIZE];
    copied.copy_from_slice(&bytes);
    // A module with only a Hem2Hem gate registers; the main loop reports it
    // as serving other modules instead of running it.
    let registration = Registration::parse_peer(&copied).map_err(|code| {
        let reason = status::describe(code).unwrap_or("invalid registration");
        (
            code,
            format!("The module registration was refused: {reason}"),
        )
    })?;
    let inside = |callback: u32| callback == 0 || (first..end).contains(&callback);
    if !inside(registration.entry) || !inside(registration.unload) || !inside(registration.hem2hem)
    {
        return Err((
            status::PARAMETER_INVALID,
            "A registered callback lies outside the module".into(),
        ));
    }
    Ok(Loaded {
        library,
        registration,
        address: first,
        _host_info: host_info,
    })
}

/// How long the helper waits, after the module returns, for threads that it
/// started during the call. HIEW keeps a module loaded and goes on, so such
/// a thread finishes there: Hiew Keyboard Helper types its key from a thread
/// 64 ms after it returns, and its .SVD. build later still.
const THREADS_AFTER_RETURN: Duration = Duration::from_secs(2);

/// The most threads one wait covers, as WaitForMultipleObjects allows.
const MAX_WAITED_THREADS: usize = 64;

/// The identifiers of this process's threads.
fn own_threads() -> Vec<u32> {
    // SAFETY: plain calls; the snapshot handle is closed below.
    let (process, snapshot) = unsafe {
        (
            GetCurrentProcessId(),
            CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0),
        )
    };
    if snapshot == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..THREADENTRY32::default()
    };
    let mut threads = Vec::new();
    // SAFETY: the entry is writable and its size is set.
    let mut more = unsafe { Thread32First(snapshot, &mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == process {
            threads.push(entry.th32ThreadID);
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(snapshot, &mut entry) } != 0;
    }
    // SAFETY: the snapshot is open and not used again.
    unsafe { CloseHandle(snapshot) };
    threads
}

/// Waits, up to `limit`, until the threads that started after `before` was
/// taken have ended.
fn wait_for_new_threads(before: &[u32], limit: Duration) {
    // SAFETY: a plain call.
    let me = unsafe { GetCurrentThreadId() };
    let handles: Vec<HANDLE> = own_threads()
        .into_iter()
        .filter(|id| *id != me && !before.contains(id))
        .take(MAX_WAITED_THREADS)
        // SAFETY: a thread that has ended already gives no handle.
        .map(|id| unsafe { OpenThread(THREAD_SYNCHRONIZE, 0, id) })
        .filter(|handle| !handle.is_null())
        .collect();
    if handles.is_empty() {
        return;
    }
    let milliseconds = u32::try_from(limit.as_millis()).unwrap_or(u32::MAX);
    // SAFETY: the handles are open, at most 64 of them; the call only waits.
    unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 1, milliseconds) };
    for handle in handles {
        // SAFETY: each handle was opened above and is not used again.
        unsafe { CloseHandle(handle) };
    }
}

/// The SDK memory counters of the module that runs.
fn memory_stats() -> MemoryStats {
    with_gate(|gate| Ok(gate.ledgers.stats(MODULE_HANDLE))).unwrap_or_default()
}

fn invoke(entry: u32, call: Invocation) -> FromHelper {
    let before = own_threads();
    let mut bytes: Box<[u8; CALL_SIZE]> = Box::new(call.bytes());
    // SAFETY: the registration named this address inside the module as its
    // cdecl entry point taking one pointer.
    let entry: EntryFn = unsafe { std::mem::transmute(entry as usize) };
    // SAFETY: the structure has the documented size.
    let result = unsafe { entry(bytes.as_mut_ptr()) };
    let returned = abi::Return::parse(&bytes);
    // The editor keeps the console lent until the module has returned, so
    // the keys such a thread types wait for the editor to read them.
    wait_for_new_threads(&before, THREADS_AFTER_RETURN);
    FromHelper::Returned {
        result,
        actions: returned.actions,
        offset: returned.offset,
        mode: returned.mode,
        hooks: console_hooks::hooks(),
        memory: memory_stats(),
    }
}

fn unload(loaded: &Loaded) -> i32 {
    let mut result = status::OK;
    if loaded.registration.unload != 0 {
        // SAFETY: the registration named this address inside the module as
        // its cdecl unload callback without arguments.
        let callback: UnloadFn =
            unsafe { std::mem::transmute(loaded.registration.unload as usize) };
        // SAFETY: as above.
        result = unsafe { callback() };
    }
    // SAFETY: the library was loaded by this helper and is not used after.
    unsafe { FreeLibrary(loaded.library) };
    result
}

/// Asks the editor for a module file that serves `short_name` and loads it
/// as a peer, as HIEW finds every module of its folder loaded. Returns the
/// peer's gate, 0 when it offers none, or None when there is no such peer.
fn load_wanted_peer(short_name: &[u8]) -> Option<u32> {
    if short_name.is_empty() {
        return None;
    }
    let handle = with_gate(|gate| {
        Ok((gate.modules.len() <= MAX_PEERS).then(|| {
            gate.modules
                .iter()
                .map(|module| module.handle)
                .max()
                .unwrap_or(MODULE_HANDLE)
                + 1
        }))
    })
    .ok()
    .flatten()?;
    let wanted = decode(short_name, CP_OEMCP);
    let Reply::Text {
        status: status::OK,
        text: path,
    } = ask(Request::Peer {
        short_name: wanted.clone(),
    })
    else {
        return None;
    };
    let path = OsString::from(path);
    let file = Path::new(&path)
        .file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
        .into_owned();
    if DEP_ON.load(Ordering::Relaxed) && !nx_compatible(Path::new(&path)) {
        note(format!(
            "{file} is not marked compatible with data execution prevention, which this run turned on, so it was not loaded"
        ));
        return None;
    }
    match load(&path, handle) {
        Ok(peer) => {
            let registered = peer.registration.short_name.clone();
            let gate = peer.registration.hem2hem;
            let _ = with_state(|state| {
                state.late_peers.push(peer);
                Ok(())
            });
            if abi::same_short_name(short_name, &registered) {
                Some(gate)
            } else {
                note(format!(
                    "{file} registers the short name \"{}\", not \"{wanted}\"",
                    decode(&registered, CP_OEMCP)
                ));
                None
            }
        }
        Err((_, detail)) => {
            note(format!("{file} could not be loaded as a peer: {detail}"));
            None
        }
    }
}

/// Unload the module that ran, then its peers in reverse order of loading.
/// The result is the module's; a peer's failure becomes a note.
fn unload_all(loaded: &Loaded, peers: &[Loaded]) -> i32 {
    let result = unload(loaded);
    let late = with_state(|state| Ok(std::mem::take(&mut state.late_peers))).unwrap_or_default();
    for peer in late.iter().rev().chain(peers.iter().rev()) {
        let returned = unload(peer);
        if returned < 0 {
            note(format!(
                "peer \"{}\" returned {returned} when unloaded",
                decode(&peer.registration.short_name, CP_OEMCP)
            ));
        }
    }
    result
}

fn module(registration: &Registration, address: u32) -> Module {
    let text = |bytes: &[u8]| decode(bytes, CP_OEMCP);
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
        load_address: Some(address),
        dep: dep_state(),
    }
}

/// Takes the editor's path from the variable the editor sets, and removes the
/// variable so that programs a module starts do not inherit it.
fn remember_editor() {
    let Some(path) = std::env::var_os(wire::EDITOR_VARIABLE) else {
        return;
    };
    // SAFETY: the helper has started no thread yet.
    unsafe { std::env::remove_var(wire::EDITOR_VARIABLE) };
    let wide: Vec<u16> = path.encode_wide().collect();
    let ansi = encode(&path.to_string_lossy(), CP_ACP);
    if !wide.is_empty() {
        program::set_editor(wide, ansi);
    }
}

/// Takes the protocol pipes and points standard output and error at `NUL`, so
/// a module that prints cannot corrupt the protocol. Standard input is the
/// console input when the helper shares the editor's console, as a module's
/// is in HIEW's process: Hiew Keyboard Helper types keys for HIEW by writing
/// them there. Without a console it is `NUL` too.
fn take_standard_streams() -> io::Result<Channel> {
    // SAFETY: reads the handles the editor passed.
    let (input, output) = unsafe {
        (
            GetStdHandle(STD_INPUT_HANDLE),
            GetStdHandle(STD_OUTPUT_HANDLE),
        )
    };
    if input.is_null() || output.is_null() || input as isize == -1 || output as isize == -1 {
        return Err(io::Error::other("no protocol pipes"));
    }
    let nul: Vec<u16> = "NUL".encode_utf16().chain(Some(0)).collect();
    // SAFETY: the name is zero-terminated; the handle stays open for the
    // life of the process.
    let sink = unsafe {
        CreateFileW(
            nul.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    if sink as isize == -1 {
        return Err(io::Error::last_os_error());
    }
    let console: Vec<u16> = "CONIN$".encode_utf16().chain(Some(0)).collect();
    // SAFETY: the name is zero-terminated; the handle stays open for the
    // life of the process.
    let console_input = unsafe {
        CreateFileW(
            console.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    let standard_input = if console_input as isize == -1 {
        sink
    } else {
        console_input
    };
    // SAFETY: replaces the standard handles of this process only.
    unsafe {
        SetStdHandle(STD_INPUT_HANDLE, standard_input);
        SetStdHandle(STD_OUTPUT_HANDLE, sink);
        SetStdHandle(STD_ERROR_HANDLE, sink);
    }
    // SAFETY: the editor gave this process these pipe handles and nothing
    // else uses them now that the standard handles point elsewhere.
    Ok(unsafe {
        Channel {
            input: File::from_raw_handle(input),
            output: File::from_raw_handle(output),
        }
    })
}

/// The helper shares the editor's console, as a module shares HIEW's. Ctrl+C
/// and Ctrl+Break belong to the editor, so they do not end the helper.
unsafe extern "system" fn ignore_break(event: u32) -> windows_sys::core::BOOL {
    windows_sys::core::BOOL::from(event == CTRL_C_EVENT || event == CTRL_BREAK_EVENT)
}

/// Tells the editor where an exception that nothing handled happened, so
/// that the crash it reports names the module and the offset in it. Windows
/// then ends the helper with the exception code, as before.
unsafe extern "system" fn report_crash(pointers: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows passes valid exception pointers to the filter.
    let record = unsafe { (*pointers).ExceptionRecord.as_ref() };
    if let Some(record) = record {
        let code = record.ExceptionCode as u32;
        let mut place = describe_address(record.ExceptionAddress as usize);
        if code == 0xC000_0005 && record.NumberParameters >= 2 {
            let access = match record.ExceptionInformation[0] {
                0 => "reading",
                1 => "writing",
                8 => "executing",
                _ => "accessing",
            };
            place.push_str(&format!(
                ", {access} {:08X}",
                record.ExceptionInformation[1]
            ));
        }
        // A crash while this or another thread uses the gateway cannot send;
        // the editor then reports the exit code alone.
        if let Some(_turn) = TURN.try_take() {
            let _ = send(&FromHelper::Crashed { code, place });
        }
    }
    EXCEPTION_CONTINUE_SEARCH
}

/// The file name of the module that holds an address, and the offset in it.
fn describe_address(address: usize) -> String {
    let mut module = null_mut();
    // SAFETY: with FROM_ADDRESS the second argument is an address, and
    // UNCHANGED_REFCOUNT takes no reference that would need releasing.
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            address as *const u16,
            &mut module,
        )
    };
    if found == 0 {
        return format!("{address:08X}");
    }
    let mut name = [0u16; 260];
    // SAFETY: the buffer holds as many characters as the call is told.
    let length = unsafe { GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32) };
    let path = String::from_utf16_lossy(&name[..length as usize]);
    let file = path.rsplit(['\\', '/']).next().unwrap_or(&path);
    format!("{file}+{:X}", address.wrapping_sub(module as usize))
}

pub fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let Some(path) = arguments.next() else {
        eprintln!("usage: hiewbie-hem-host MODULE [PEER...]");
        return ExitCode::from(2);
    };
    let peers: Vec<_> = arguments.collect();
    remember_editor();
    if peers.len() > MAX_PEERS {
        eprintln!("hiewbie-hem-host loads at most {MAX_PEERS} peers");
        return ExitCode::from(2);
    }
    // SAFETY: changes how this process reports errors: no dialogs.
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    }
    // SAFETY: the handler only reads its argument. Without a console the call
    // fails and changes nothing.
    unsafe {
        SetConsoleCtrlHandler(Some(ignore_break), 1);
    }
    // SAFETY: installs the process's last-chance exception filter.
    unsafe {
        SetUnhandledExceptionFilter(Some(report_crash));
    }
    let channel = match take_standard_streams() {
        Ok(channel) => channel,
        Err(_) => return ExitCode::from(PROTOCOL_FAILURE),
    };
    // SAFETY: returns the handle of the heap every process has.
    let heap = unsafe { GetProcessHeap() };
    let _ = with_state(|state| {
        state.gate = Some(Gate {
            channel,
            heap,
            blocks: HashSet::new(),
            ledgers: MemoryLedgers::default(),
            modules: Vec::new(),
        });
        Ok(())
    });
    let hello = FromHelper::Hello {
        protocol: wire::PROTOCOL,
        pointer_bits: 32,
    };
    if send(&hello).is_err() {
        return ExitCode::from(PROTOCOL_FAILURE);
    }
    let mut images = vec![path.as_os_str()];
    images.extend(peers.iter().map(|peer| peer.as_os_str()));
    if let Some(note) = data_execution(&images) {
        let _ = send(&FromHelper::Note(note));
    }
    // Before loading: KBD_CYR replaces its slot from DllMain.
    if let Err(reason) = console_hooks::install() {
        let _ = send(&FromHelper::Note(format!(
            "modules that change HIEW's console imports find none: {reason}"
        )));
    }
    let loaded = match load(&path, MODULE_HANDLE) {
        Ok(loaded) => loaded,
        Err((status, detail)) => {
            let _ = send(&FromHelper::LoadFailed {
                status,
                detail,
                dep: dep_state(),
            });
            return ExitCode::from(1);
        }
    };
    // A module with only a Hem2Hem gate serves other modules: it registers
    // and unloads, and nothing calls an entry point.
    let peer_only = loaded.registration.entry == 0;
    let primary = module(&loaded.registration, loaded.address);
    let announced = if peer_only {
        FromHelper::PeerOnly(primary)
    } else {
        FromHelper::Loaded(primary)
    };
    if send(&announced).is_err() {
        return ExitCode::from(PROTOCOL_FAILURE);
    }
    let peers = if peer_only { &[][..] } else { &peers[..] };
    let mut hosted_peers = Vec::new();
    for (index, peer) in peers.iter().enumerate() {
        // MAX_PEERS keeps the handle small.
        let handle = MODULE_HANDLE + 1 + index as i32;
        match load(peer, handle) {
            Ok(peer) => {
                if send(&FromHelper::PeerLoaded(module(
                    &peer.registration,
                    peer.address,
                )))
                .is_err()
                {
                    return ExitCode::from(PROTOCOL_FAILURE);
                }
                hosted_peers.push(peer);
            }
            Err((status, detail)) => {
                let name = Path::new(peer)
                    .file_name()
                    .map_or_else(|| peer.to_string_lossy(), |name| name.to_string_lossy());
                let detail = format!("Peer {name}: {detail}");
                let _ = send(&FromHelper::LoadFailed {
                    status,
                    detail,
                    dep: dep_state(),
                });
                unload_all(&loaded, &hosted_peers);
                return ExitCode::from(1);
            }
        }
    }
    loop {
        let message = match receive() {
            Ok(message) => message,
            Err(_) => return ExitCode::from(PROTOCOL_FAILURE),
        };
        match message {
            Some(ToHelper::Invoke(_)) if peer_only => {
                return ExitCode::from(PROTOCOL_FAILURE);
            }
            Some(ToHelper::Invoke(call)) => {
                let returned = invoke(loaded.registration.entry, call);
                if send(&returned).is_err() {
                    return ExitCode::from(PROTOCOL_FAILURE);
                }
            }
            Some(message @ (ToHelper::Screen { .. } | ToHelper::Key(_))) => {
                if serve_console(message).is_err() {
                    return ExitCode::from(PROTOCOL_FAILURE);
                }
            }
            Some(ToHelper::Unload) => {
                let result = unload_all(&loaded, &hosted_peers);
                let _ = send(&FromHelper::Unloaded {
                    result,
                    memory: memory_stats(),
                });
                return ExitCode::SUCCESS;
            }
            None => {
                unload_all(&loaded, &hosted_peers);
                return ExitCode::SUCCESS;
            }
            Some(ToHelper::Reply(_) | ToHelper::FileGrant { .. }) => {
                return ExitCode::from(PROTOCOL_FAILURE);
            }
        }
    }
}
