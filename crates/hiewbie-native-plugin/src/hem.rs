//! HEM modules that are built from source for the system of the editor.
//!
//! The editor starts itself as a worker for each module. The worker speaks the
//! protocol of the Windows helper, so the editor serves both in the same way.
//! `include/hem.h` is the interface of the module; the layouts here are its.

use std::collections::HashMap;
use std::ffi::{CStr, c_int, c_void};
use std::io::{self, Read, Write};
use std::path::Path;
use std::ptr::{self, NonNull};
use std::sync::{Mutex, MutexGuard};

use hiewbie_hem::abi::{self, FILENAME_SIZE, HIEW_VERSION, Invocation, SDK_VERSION, status};
use hiewbie_hem::wire::{
    self, CHUNK, Dep, FromHelper, Keys, MAX_CLIPBOARD_BYTES, MAX_LINES, MAX_LIST_TEXT, MAX_TEXT,
    MemoryStats, Module, Reply, Request, ToHelper,
};

use crate::loader::Library;

pub const WORKER: &str = "--native-hem-worker";

/// The export that tells a rebuilt module from another library.
pub const EXPORT: &CStr = c"Hem_Load";

const SERVICES_VERSION: u32 = 1;
const MAX_ALLOCATION: u32 = 1 << 30;
const MAX_DUAL: usize = 20;
const MAX_PATTERN: usize = 512;
const KEY_TEXT: usize = 128;
const NOT_FOUND: u64 = u64::MAX;

#[repr(C)]
struct Call {
    size: c_int,
    flags: u32,
    actions: u32,
    offset: u64,
    mode: u8,
    reserved1: [u8; 3],
    columns: u32,
    rows: u32,
    file_hash: u32,
    reserved2: [u8; 104],
}

type EntryFn = unsafe extern "C" fn(*mut Call) -> c_int;
type UnloadFn = unsafe extern "C" fn() -> c_int;

#[repr(C)]
struct Registration {
    size: c_int,
    size_of_int: u16,
    reserved1: u16,
    sdk: [u8; 2],
    version: [u8; 2],
    flags: u32,
    reserved2: u32,
    entry: Option<EntryFn>,
    unload: Option<UnloadFn>,
    hem2hem: Option<unsafe extern "C" fn(*mut c_void) -> c_int>,
    reserved3: [c_int; 4],
    short_name: [u8; abi::SHORT_NAME_SIZE],
    name: [u8; abi::NAME_SIZE],
    about: [[u8; abi::ABOUT_SIZE]; 3],
}

#[repr(C)]
struct Document {
    size: c_int,
    call: c_int,
    handle: c_int,
    file: [u8; FILENAME_SIZE],
    length: u64,
    cursor: u64,
    mark1: u64,
    mark2: u64,
    mark_size: u64,
    wide_file: [u16; FILENAME_SIZE],
}

#[repr(C)]
struct FunctionKeys {
    main: *const u8,
    alt: *const u8,
    control: *const u8,
    shift: *const u8,
}

type LineFn = unsafe extern "C" fn(c_int, *mut c_void) -> *const u8;
type Text = *const u8;

#[repr(C)]
struct Services {
    size: u32,
    version: u32,
    document: extern "C" fn(*const Host, *mut Document) -> c_int,
    open_for_write: extern "C" fn(*const Host) -> c_int,
    read: extern "C" fn(*const Host, u64, u32, *mut u8) -> c_int,
    write: extern "C" fn(*const Host, u64, u32, *const u8) -> c_int,
    message: extern "C" fn(*const Host, Text, Text) -> c_int,
    list: extern "C" fn(
        *const Host,
        c_int,
        Text,
        *const Text,
        c_int,
        c_int,
        c_int,
        *const FunctionKeys,
        *mut u32,
        Option<LineFn>,
        *mut c_void,
    ) -> c_int,
    text: extern "C" fn(*const Host, Text, *mut u8, c_int, c_int) -> c_int,
    dual: extern "C" fn(*const Host, Text, *mut u8, c_int, c_int, *mut c_int) -> c_int,
    wait: extern "C" fn(*const Host, Text) -> c_int,
    key_break: extern "C" fn(*const Host) -> c_int,
    set_error: extern "C" fn(*const Host, Text) -> c_int,
    mark: extern "C" fn(*const Host, u64, u64) -> c_int,
    names: extern "C" fn(*const Host, c_int, c_int, *mut u64, *mut u8, c_int, *mut c_int) -> c_int,
    translate: extern "C" fn(*const Host, u64, c_int) -> u64,
    find: extern "C" fn(*const Host, c_int, u64, *const u8, c_int, *const u8) -> u64,
    color: extern "C" fn(*const Host, u64, u32, u8) -> c_int,
    memory: extern "C" fn(*const Host, *mut c_void, u32) -> *mut c_void,
    clipboard: extern "C" fn(*const Host, Text) -> c_int,
}

static SERVICES: Services = Services {
    size: size_of::<Services>() as u32,
    version: SERVICES_VERSION,
    document,
    open_for_write,
    read,
    write,
    message,
    list,
    text,
    dual,
    wait,
    key_break,
    set_error,
    mark,
    names,
    translate,
    find,
    color,
    memory,
    clipboard,
};

/// What the module keeps a pointer to until it is unloaded.
#[repr(C)]
struct HostInfo {
    size: c_int,
    sdk: [u8; 2],
    hiew: [u8; 2],
    gate: *const c_void,
    handle: c_int,
    file: [u8; FILENAME_SIZE],
    /// The module stores the address of its own structure here.
    registration: Option<NonNull<Registration>>,
    reserved: [c_int; 4],
    services: *const Services,
    host: *const Host,
}

/// The pipes to the editor and the memory of the module. A module may call
/// from a thread of its own, so the calls take turns.
struct Host {
    pipes: Mutex<Pipes>,
    blocks: Mutex<Blocks>,
}

struct Pipes {
    input: Box<dyn Read + Send>,
    output: Box<dyn Write + Send>,
}

#[derive(Default)]
struct Blocks {
    live: HashMap<usize, Vec<u64>>,
    sizes: HashMap<usize, u32>,
    stats: MemoryStats,
}

fn locked<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Host {
    fn send(&self, message: &FromHelper) -> io::Result<()> {
        wire::write_frame(&mut locked(&self.pipes).output, &message.encode())
    }

    fn receive(&self) -> io::Result<Option<ToHelper>> {
        let frame = wire::read_frame(&mut locked(&self.pipes).input)?;
        frame
            .map(|frame| ToHelper::decode(&frame).map_err(io::Error::from))
            .transpose()
    }

    /// Ask the editor and wait for its answer. Without the editor there is
    /// nobody to work for, so the process ends.
    fn ask(&self, request: Request) -> Reply {
        let mut pipes = locked(&self.pipes);
        let sent = wire::write_frame(&mut pipes.output, &FromHelper::Request(request).encode());
        let answer = sent.and_then(|()| wire::read_frame(&mut pipes.input));
        match answer.map(|frame| frame.map(|frame| ToHelper::decode(&frame))) {
            Ok(Some(Ok(ToHelper::Reply(reply)))) => reply,
            _ => std::process::exit(3),
        }
    }

    fn note(&self, text: &str) {
        let _ = self.send(&FromHelper::Note(text.to_owned()));
    }

    fn stats(&self) -> MemoryStats {
        locked(&self.blocks).stats
    }
}

fn status_of(reply: &Reply) -> c_int {
    match reply {
        Reply::Status(status)
        | Reply::Read { status, .. }
        | Reply::Choice { status, .. }
        | Reply::Text { status, .. }
        | Reply::Dual { status, .. }
        | Reply::Offset { status, .. }
        | Reply::Name { status, .. } => *status,
        Reply::Data { .. } => status::OK,
    }
}

/// The services get the host pointer that the module was given.
fn host<'a>(pointer: *const Host) -> &'a Host {
    // SAFETY: `serve` owns the host for as long as the library is loaded, and
    // the header passes the pointer on unchanged.
    unsafe { &*pointer }
}

/// A zero-terminated string of the module, at most `limit` bytes long.
fn string(pointer: Text, limit: usize) -> Option<String> {
    if pointer.is_null() {
        return None;
    }
    let mut bytes = Vec::new();
    for index in 0..limit {
        // SAFETY: the interface asks for a terminated string, and the loop
        // ends at the terminator.
        match unsafe { *pointer.add(index) } {
            0 => break,
            byte => bytes.push(byte),
        }
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The buffer of a call, or an empty one for no bytes.
fn input<'a>(pointer: *const u8, length: usize) -> Option<&'a [u8]> {
    if length == 0 {
        return Some(&[]);
    }
    // SAFETY: the interface asks for a buffer of this length, which stays
    // valid during the call.
    (!pointer.is_null()).then(|| unsafe { std::slice::from_raw_parts(pointer, length) })
}

/// Copy `bytes` to a buffer that the module said is large enough.
fn output(pointer: *mut u8, bytes: &[u8]) {
    // SAFETY: the callers check the pointer and cut the bytes to the capacity.
    unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), pointer, bytes.len()) };
}

/// A text with its terminator, cut between two characters.
fn terminated(text: &str, capacity: usize) -> Vec<u8> {
    let mut end = text.len().min(capacity.saturating_sub(1));
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut bytes = text.as_bytes()[..end].to_vec();
    bytes.push(0);
    bytes
}

extern "C" fn document(to: *const Host, data: *mut Document) -> c_int {
    if data.is_null() {
        return status::POINTER_NULL;
    }
    match host(to).ask(Request::GetData) {
        Reply::Data {
            path,
            length,
            cursor,
            block,
        } => {
            // SAFETY: the module passed its structure, which has this layout.
            let data = unsafe { &mut *data };
            data.size = size_of::<Document>() as c_int;
            data.file = [0; FILENAME_SIZE];
            let name = terminated(&path, FILENAME_SIZE);
            data.file[..name.len()].copy_from_slice(&name);
            data.wide_file = [0; FILENAME_SIZE];
            let wide = path.encode_utf16().take(FILENAME_SIZE - 1);
            for (place, unit) in data.wide_file.iter_mut().zip(wide) {
                *place = unit;
            }
            (data.length, data.cursor) = (length, cursor);
            // The last byte of the block, as in HIEW.
            (data.mark1, data.mark2, data.mark_size) = match block {
                Some((first, last)) => (first, last, last.saturating_sub(first).saturating_add(1)),
                None => (NOT_FOUND, NOT_FOUND, 0),
            };
            status::OK
        }
        other => status_of(&other).min(status::ERROR),
    }
}

extern "C" fn open_for_write(to: *const Host) -> c_int {
    status_of(&host(to).ask(Request::OpenForWrite))
}

extern "C" fn read(to: *const Host, offset: u64, bytes: u32, buffer: *mut u8) -> c_int {
    let total = bytes as usize;
    if c_int::try_from(bytes).is_err() || (buffer.is_null() && total > 0) {
        return status::PARAMETER_INVALID;
    }
    let mut done = 0;
    while done < total {
        let Some(at) = offset.checked_add(done as u64) else {
            break;
        };
        let wanted = (total - done).min(CHUNK);
        let request = Request::Read {
            offset: at,
            length: wanted as u32,
        };
        let chunk = match host(to).ask(request) {
            Reply::Read { status, bytes } if status >= 0 => bytes,
            other => return status_of(&other).min(status::ERROR),
        };
        let chunk = &chunk[..chunk.len().min(wanted)];
        // SAFETY: `done` is smaller than the length of the buffer.
        output(unsafe { buffer.add(done) }, chunk);
        done += chunk.len();
        if chunk.len() < wanted {
            break;
        }
    }
    done as c_int
}

extern "C" fn write(to: *const Host, offset: u64, bytes: u32, buffer: *const u8) -> c_int {
    let Some(bytes) = input(buffer, bytes as usize) else {
        return status::PARAMETER_INVALID;
    };
    for (index, chunk) in bytes.chunks(CHUNK).enumerate() {
        let Some(at) = offset.checked_add((index * CHUNK) as u64) else {
            return status::ARGUMENT_INVALID;
        };
        let result = status_of(&host(to).ask(Request::Write {
            offset: at,
            bytes: chunk.to_vec(),
        }));
        if result < 0 {
            return result;
        }
    }
    status::OK
}

extern "C" fn message(to: *const Host, title: Text, text: Text) -> c_int {
    let (Some(title), Some(text)) = (string(title, MAX_TEXT), string(text, MAX_TEXT)) else {
        return status::POINTER_NULL;
    };
    status_of(&host(to).ask(Request::Message { title, text }))
}

/// The rows of function keys, in the order of the protocol.
fn function_keys(keys: *const FunctionKeys) -> Result<Keys, c_int> {
    let mut rows = Keys::default();
    if keys.is_null() {
        return Ok(rows);
    }
    // SAFETY: the module passed its structure, which has this layout.
    let keys = unsafe { &*keys };
    let texts = [keys.main, keys.alt, keys.control, keys.shift];
    for (row, text) in rows.iter_mut().zip(texts) {
        if let Some(text) = string(text, KEY_TEXT) {
            *row = abi::key_row(text.as_bytes())?;
        }
    }
    Ok(rows)
}

fn list_lines(
    host: &Host,
    lines: *const Text,
    count: c_int,
    line: Option<LineFn>,
    data: *mut c_void,
) -> Result<Vec<String>, c_int> {
    let count = usize::try_from(count).map_err(|_| status::PARAMETER_INVALID)?;
    if count > MAX_LINES {
        host.note(&format!("{count} lines is too many"));
        return Err(status::PARAMETER_INVALID);
    }
    let mut total = 0;
    let mut texts = Vec::with_capacity(count);
    for index in 0..count {
        let text = match (lines.is_null(), line) {
            // SAFETY: the table has `count` pointers.
            (false, _) => unsafe { *lines.add(index) },
            // SAFETY: the callback is the module's own for these lines.
            (true, Some(line)) => unsafe { line(index as c_int, data) },
            (true, None) => return Err(status::POINTER_NULL),
        };
        let text = string(text, MAX_TEXT).ok_or(status::POINTER_NULL)?;
        total += text.len();
        if total > MAX_LIST_TEXT {
            host.note("the lines hold too much text");
            return Err(status::PARAMETER_INVALID);
        }
        texts.push(text);
    }
    Ok(texts)
}

#[allow(clippy::too_many_arguments)]
extern "C" fn list(
    to: *const Host,
    menu: c_int,
    title: Text,
    lines: *const Text,
    count: c_int,
    width: c_int,
    start: c_int,
    keys: *const FunctionKeys,
    key: *mut u32,
    line: Option<LineFn>,
    data: *mut c_void,
) -> c_int {
    let host = host(to);
    let request = (|| {
        let title = string(title, MAX_TEXT).ok_or(status::POINTER_NULL)?;
        let lines = list_lines(host, lines, count, line, data)?;
        let keys = Box::new(function_keys(keys)?);
        Ok(if menu == 0 {
            Request::Window {
                title,
                lines,
                width,
                keys,
            }
        } else {
            Request::Menu {
                title,
                lines,
                width,
                start,
                keys,
            }
        })
    })();
    let request = match request {
        Ok(request) => request,
        Err(code) => return code,
    };
    match host.ask(request) {
        Reply::Choice {
            status,
            key: pressed,
        } => {
            if !key.is_null() {
                // SAFETY: the module passed a place for the key.
                unsafe { *key = pressed };
            }
            status
        }
        other => status_of(&other).min(status::ERROR),
    }
}

extern "C" fn text(
    to: *const Host,
    title: Text,
    buffer: *mut u8,
    capacity: c_int,
    file: c_int,
) -> c_int {
    let capacity = usize::try_from(capacity).unwrap_or(0);
    if capacity == 0 || capacity > MAX_TEXT || buffer.is_null() {
        return status::PARAMETER_INVALID;
    }
    let Some(title) = string(title, MAX_TEXT) else {
        return status::POINTER_NULL;
    };
    // A buffer that was not filled before has no text to propose.
    let initial = string(buffer, capacity)
        .filter(|text| !text.chars().any(|character| character.is_control()))
        .filter(|text| text.len() < capacity && !text.contains(char::REPLACEMENT_CHARACTER))
        .unwrap_or_default();
    let request = if file != 0 {
        Request::GetFilename { title, initial }
    } else {
        Request::GetString {
            title,
            initial,
            capacity: capacity as u32,
        }
    };
    match host(to).ask(request) {
        Reply::Text { status, text } => {
            if status == status::INPUT_ENTER {
                output(buffer, &terminated(&text, capacity));
            }
            status
        }
        other => status_of(&other).min(status::ERROR),
    }
}

extern "C" fn dual(
    to: *const Host,
    title: Text,
    buffer: *mut u8,
    capacity: c_int,
    length: c_int,
    hex: *mut c_int,
) -> c_int {
    let capacity = usize::try_from(capacity).unwrap_or(0);
    if capacity == 0 || capacity > MAX_DUAL || buffer.is_null() {
        return status::PARAMETER_INVALID;
    }
    let Some(title) = string(title, MAX_TEXT) else {
        return status::POINTER_NULL;
    };
    let length = usize::try_from(length).unwrap_or(0).min(capacity);
    let request = Request::GetStringDual {
        title,
        initial: input(buffer, length).unwrap_or_default().to_vec(),
        capacity: capacity as u32,
        // SAFETY: a module that wants the line passes a valid place for it.
        hex: !hex.is_null() && unsafe { *hex } != 0,
    };
    match host(to).ask(request) {
        Reply::Dual {
            status,
            bytes,
            hex: line,
        } => {
            if status > 0 {
                output(buffer, &bytes[..bytes.len().min(capacity)]);
            }
            if !hex.is_null() {
                // SAFETY: as above.
                unsafe { *hex = c_int::from(line) };
            }
            status
        }
        other => status_of(&other).min(status::ERROR),
    }
}

/// Open the window of a long work with a text, or close it without one.
extern "C" fn wait(to: *const Host, text: Text) -> c_int {
    let request = match string(text, MAX_TEXT) {
        Some(text) => Request::WaitOpen { text },
        None => Request::WaitClose,
    };
    status_of(&host(to).ask(request))
}

extern "C" fn key_break(to: *const Host) -> c_int {
    status_of(&host(to).ask(Request::KeyBreak))
}

extern "C" fn set_error(to: *const Host, text: Text) -> c_int {
    let Some(text) = string(text, MAX_TEXT) else {
        return status::POINTER_NULL;
    };
    status_of(&host(to).ask(Request::SetError { text }))
}

extern "C" fn mark(to: *const Host, start: u64, end: u64) -> c_int {
    status_of(&host(to).ask(Request::MarkBlock { start, end }))
}

extern "C" fn names(
    to: *const Host,
    function: c_int,
    comment: c_int,
    offset: *mut u64,
    name: *mut u8,
    capacity: c_int,
    local: *mut c_int,
) -> c_int {
    use hiewbie_hem::abi::names::{
        ADD_GLOBAL, ADD_LOCAL, DELETE_NAME, FIND_NAME, GET_GLOBAL, GET_LOCAL,
    };
    if offset.is_null() || local.is_null() {
        return status::POINTER_NULL;
    }
    let found = matches!(function, GET_LOCAL | GET_GLOBAL);
    let capacity = usize::try_from(capacity).unwrap_or(0);
    if found && (capacity == 0 || capacity > MAX_TEXT || name.is_null()) {
        return status::PARAMETER_INVALID;
    }
    let text = match function {
        ADD_GLOBAL | ADD_LOCAL | DELETE_NAME | FIND_NAME => match string(name, MAX_TEXT) {
            Some(text) => text,
            None => return status::POINTER_NULL,
        },
        _ => String::new(),
    };
    let request = Request::Names {
        function,
        // SAFETY: both places were checked above.
        offset: unsafe { *offset },
        local: unsafe { *local } != 0,
        comment: comment != 0,
        name: text,
        capacity: capacity as u32,
    };
    match host(to).ask(request) {
        Reply::Name {
            status,
            name: text,
            offset: at,
            local: scope,
        } => {
            if status >= 0 && found {
                output(name, &terminated(&text, capacity));
            }
            if function == FIND_NAME {
                // SAFETY: as above.
                unsafe { (*offset, *local) = (at, c_int::from(scope)) };
            }
            status
        }
        other => status_of(&other),
    }
}

fn offset_of(reply: Reply) -> u64 {
    match reply {
        Reply::Offset { status, offset } if status >= 0 => offset,
        _ => NOT_FOUND,
    }
}

extern "C" fn translate(to: *const Host, offset: u64, to_global: c_int) -> u64 {
    offset_of(host(to).ask(if to_global == 0 {
        Request::GlobalToLocal { offset }
    } else {
        Request::LocalToGlobal { offset }
    }))
}

extern "C" fn find(
    to: *const Host,
    flags: c_int,
    offset: u64,
    data: *const u8,
    length: c_int,
    mask: *const u8,
) -> u64 {
    use hiewbie_hem::abi::find::{NEXT, USE_MASK};
    let length = usize::try_from(length).unwrap_or(usize::MAX);
    let next = flags & NEXT != 0 && length == 0;
    if length > MAX_PATTERN || (length == 0 && !next) {
        return NOT_FOUND;
    }
    let Some(data) = input(data, length) else {
        return NOT_FOUND;
    };
    let mask = if flags & USE_MASK != 0 && length > 0 {
        match input(mask, length) {
            Some(mask) => Some(mask.to_vec()),
            None => return NOT_FOUND,
        }
    } else {
        None
    };
    offset_of(host(to).ask(Request::Find {
        flags,
        offset,
        data: data.to_vec(),
        mask,
    }))
}

extern "C" fn color(to: *const Host, offset: u64, length: u32, color: u8) -> c_int {
    status_of(&host(to).ask(Request::ColorMarker {
        offset,
        length,
        color,
    }))
}

/// A text for the clipboard, in the form that modules of Windows use.
extern "C" fn clipboard(to: *const Host, text: Text) -> c_int {
    const UNICODE_TEXT: u32 = 13;
    let host = host(to);
    // One character is at most twice as long in UTF-16 as in UTF-8.
    let Some(text) = string(text, MAX_CLIPBOARD_BYTES / 2) else {
        return status::POINTER_NULL;
    };
    let units = text.encode_utf16().chain([0]);
    let bytes: Vec<u8> = units.flat_map(u16::to_le_bytes).collect();
    if bytes.len() > MAX_CLIPBOARD_BYTES {
        host.note("the text is too long for the clipboard");
        return status::PARAMETER_INVALID;
    }
    let format = UNICODE_TEXT;
    match host.send(&FromHelper::Clipboard { format, bytes }) {
        Ok(()) => status::OK,
        Err(_) => std::process::exit(3),
    }
}

/// The memory of the SDK: a new block without `block`, a free with no bytes,
/// and another size otherwise. The blocks are aligned to eight bytes.
extern "C" fn memory(to: *const Host, block: *mut c_void, bytes: u32) -> *mut c_void {
    let host = host(to);
    let mut blocks = locked(&host.blocks);
    let old = block as usize;
    if !block.is_null() && !blocks.live.contains_key(&old) {
        drop(blocks);
        host.note("the memory block did not come from GetMemory");
        return ptr::null_mut();
    }
    if bytes == 0 {
        if let Some(size) = blocks.sizes.remove(&old) {
            blocks.live.remove(&old);
            blocks.stats.frees += 1;
            blocks.stats.live_blocks -= 1;
            blocks.stats.live_bytes -= u64::from(size);
        }
        return ptr::null_mut();
    }
    let words = (bytes as usize).div_ceil(8);
    let mut new = Vec::new();
    if bytes > MAX_ALLOCATION || new.try_reserve_exact(words).is_err() {
        return ptr::null_mut();
    }
    new.resize(words, 0u64);
    if let Some(words) = blocks.live.remove(&old) {
        let kept = words.len().min(new.len());
        new[..kept].copy_from_slice(&words[..kept]);
        let size = blocks.sizes.remove(&old).unwrap_or(0);
        blocks.stats.reallocations += 1;
        blocks.stats.live_bytes -= u64::from(size);
    } else {
        blocks.stats.allocations += 1;
        blocks.stats.live_blocks += 1;
    }
    let pointer = new.as_mut_ptr();
    blocks.live.insert(pointer as usize, new);
    blocks.sizes.insert(pointer as usize, bytes);
    blocks.stats.live_bytes += u64::from(bytes);
    blocks.stats.peak_bytes = blocks.stats.peak_bytes.max(blocks.stats.live_bytes);
    pointer.cast()
}

/// Whether the file is a rebuilt module, without loading it: a name in the
/// table of exports is stored as plain text in each of the library formats.
#[must_use]
pub fn is_module(library: &[u8]) -> bool {
    let name = b"Hem_Load\0";
    library.windows(name.len()).any(|bytes| bytes == name)
}

/// A module that registered. Its callbacks are read once, at the load.
struct Loaded {
    library: Library,
    /// The module keeps the address of it.
    _info: Box<HostInfo>,
    module: Module,
    entry: EntryFn,
    unload: Option<UnloadFn>,
}

fn load(path: &Path, host: &Host) -> Result<Loaded, (c_int, String)> {
    let library = Library::open(path).map_err(|error| (status::LOAD_DLL, error))?;
    let load = library
        .symbol(EXPORT)
        .map_err(|error| (status::NO_LOAD_ADDRESS, error))?;
    let mut info = Box::new(HostInfo {
        size: size_of::<HostInfo>() as c_int,
        sdk: [SDK_VERSION.0, SDK_VERSION.1],
        hiew: [HIEW_VERSION.0, HIEW_VERSION.1],
        gate: ptr::null(),
        handle: 1,
        file: [0; FILENAME_SIZE],
        registration: None,
        reserved: [0; 4],
        services: &SERVICES,
        host,
    });
    let name = terminated(&path.to_string_lossy(), FILENAME_SIZE);
    info.file[..name.len()].copy_from_slice(&name);
    // SAFETY: the header declares this export with one pointer, and the
    // information stays in place until the library is gone.
    let result = unsafe {
        let load: unsafe extern "C" fn(*mut HostInfo) -> c_int = std::mem::transmute(load.as_ptr());
        load(&mut *info)
    };
    if result != status::OK {
        return Err((result, String::new()));
    }
    let Some(registration) = info.registration else {
        return Err((status::MODULE_INFO_NULL, String::new()));
    };
    // SAFETY: the module registered its own structure, which lives as long as
    // the library. Only the size is read before it is known to match.
    let size = unsafe { registration.cast::<c_int>().read() };
    if usize::try_from(size) != Ok(size_of::<Registration>()) {
        return Err((status::MODULE_INFO_SIZE, String::new()));
    }
    // SAFETY: as above, and the size says that it has this layout.
    let registration = unsafe { registration.as_ref() };
    if registration.size_of_int != 4 || registration.sdk[0] != SDK_VERSION.0 {
        return Err((status::SDK_INCOMPATIBLE, String::new()));
    }
    let Some(entry) = registration.entry else {
        return Err((status::NO_ENTRY_POINT, String::new()));
    };
    let unload = registration.unload;
    let text = |bytes: &[u8]| String::from_utf8_lossy(abi::c_string(bytes)).into_owned();
    let module = Module {
        flags: registration.flags,
        sdk: registration.sdk.into(),
        version: registration.version.into(),
        short_name: text(&registration.short_name),
        name: text(&registration.name),
        about: registration.about.each_ref().map(|about| text(about)),
        unload: registration.unload.is_some(),
        // Modules of this kind do not see each other.
        hem2hem: false,
        load_address: None,
        dep: Dep::Unknown,
    };
    Ok(Loaded {
        library,
        _info: info,
        module,
        entry,
        unload,
    })
}

fn invoke(entry: EntryFn, call: Invocation, memory: impl FnOnce() -> MemoryStats) -> FromHelper {
    let mut frame = Box::new(Call {
        size: size_of::<Call>() as c_int,
        flags: call.flags,
        actions: 0,
        offset: 0,
        mode: 0,
        reserved1: [0; 3],
        columns: call.columns,
        rows: call.rows,
        file_hash: call.file_hash,
        reserved2: [0; 104],
    });
    // SAFETY: the header declares the entry point with this structure.
    let result = unsafe { entry(&mut *frame) };
    FromHelper::Returned {
        result,
        actions: frame.actions,
        offset: frame.offset,
        mode: frame.mode,
        hooks: 0,
        memory: memory(),
    }
}

/// The pipes to the editor, taken from the standard streams of this process.
/// A module that reads or prints gets the null device, so that it cannot break
/// the protocol. Call this before a library is loaded.
///
/// # Errors
/// Returns an error when the streams cannot be replaced.
#[cfg(unix)]
pub fn take_standard_streams() -> io::Result<(std::fs::File, std::fs::File)> {
    use std::os::fd::{AsFd, AsRawFd};

    unsafe extern "C" {
        fn dup2(from: c_int, to: c_int) -> c_int;
    }
    let input = io::stdin().as_fd().try_clone_to_owned()?;
    let output = io::stdout().as_fd().try_clone_to_owned()?;
    let null = std::fs::File::options()
        .read(true)
        .write(true)
        .open("/dev/null")?;
    for stream in 0..=1 {
        // SAFETY: both are open descriptors of this process.
        if unsafe { dup2(null.as_raw_fd(), stream) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok((input.into(), output.into()))
}

/// As above, for the standard handles of Windows. The C runtime of a module
/// reads them when it starts.
///
/// # Errors
/// Returns an error when the streams cannot be replaced.
#[cfg(windows)]
pub fn take_standard_streams() -> io::Result<(std::fs::File, std::fs::File)> {
    use std::os::windows::io::{AsHandle, IntoRawHandle};
    use windows_sys::Win32::System::Console::{STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};

    let input = io::stdin().as_handle().try_clone_to_owned()?;
    let output = io::stdout().as_handle().try_clone_to_owned()?;
    for stream in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE] {
        let null = std::fs::File::options()
            .read(true)
            .write(true)
            .open("NUL")?;
        // SAFETY: the handle is open and now belongs to the process.
        if unsafe { SetStdHandle(stream, null.into_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok((input.into(), output.into()))
}

/// Load one module and serve the editor until it asks for the unload.
///
/// # Errors
/// Returns an error when the pipes to the editor fail.
pub fn serve(
    path: &Path,
    input: impl Read + Send + 'static,
    output: impl Write + Send + 'static,
) -> io::Result<()> {
    let host = Host {
        pipes: Mutex::new(Pipes {
            input: Box::new(input),
            output: Box::new(output),
        }),
        blocks: Mutex::default(),
    };
    host.send(&FromHelper::Hello {
        protocol: wire::PROTOCOL,
        pointer_bits: usize::BITS as u8,
    })?;
    let Loaded {
        library,
        _info,
        module,
        entry,
        unload,
    } = match load(path, &host) {
        Ok(loaded) => loaded,
        Err((status, detail)) => {
            return host.send(&FromHelper::LoadFailed {
                status,
                detail,
                dep: Dep::Unknown,
            });
        }
    };
    host.send(&FromHelper::Loaded(module))?;
    loop {
        match host.receive()? {
            Some(ToHelper::Invoke(call)) => {
                let returned = invoke(entry, call, || host.stats());
                host.send(&returned)?;
            }
            Some(ToHelper::Unload) => {
                // SAFETY: the library is loaded, and the header declares the
                // callback without arguments.
                let result = unload.map_or(status::OK, |unload| unsafe { unload() });
                drop(library);
                return host.send(&FromHelper::Unloaded {
                    result,
                    memory: host.stats(),
                });
            }
            Some(_) => host.note("the editor sent a message that no rebuilt module takes"),
            None => return Ok(()),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::mem::offset_of;
    use std::process::Command;

    use super::*;

    #[test]
    fn the_layouts_are_those_of_the_c_header() {
        let folder = tempfile::tempdir().unwrap();
        let library = folder.path().join("layout.so");
        let status = Command::new("cc")
            .args(["-std=c11", "-shared", "-fPIC"])
            .arg(concat!("-I", env!("CARGO_MANIFEST_DIR"), "/include"))
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/every_call.c"))
            .arg("-o")
            .arg(&library)
            .status()
            .expect("the C compiler of the system");
        assert!(status.success());
        let library = Library::open(&library).unwrap();
        let layout = library.symbol(c"layout").unwrap();
        // SAFETY: the test module declares this function.
        let layout: extern "C" fn(u32) -> u32 = unsafe { std::mem::transmute(layout.as_ptr()) };
        let ours = [
            size_of::<Call>(),
            offset_of!(Call, offset),
            offset_of!(Call, columns),
            size_of::<Registration>(),
            offset_of!(Registration, entry),
            offset_of!(Registration, short_name),
            offset_of!(Registration, about) + 2 * abi::ABOUT_SIZE,
            size_of::<Document>(),
            offset_of!(Document, length),
            offset_of!(Document, wide_file),
            size_of::<HostInfo>(),
            offset_of!(HostInfo, file),
            offset_of!(HostInfo, registration),
            offset_of!(HostInfo, services),
            offset_of!(HostInfo, host),
            size_of::<Services>(),
            offset_of!(Services, clipboard),
            size_of::<FunctionKeys>(),
        ];
        for (index, size) in ours.into_iter().enumerate() {
            assert_eq!(layout(index as u32) as usize, size, "value {index}");
        }
        assert_eq!(layout(ours.len() as u32), 0);
    }
}
