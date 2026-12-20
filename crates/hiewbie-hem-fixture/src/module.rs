use std::ffi::{CString, c_void};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::time::{Duration, Instant};

#[repr(C)]
struct DllLifecycle {
    process_attach: AtomicU32,
    process_detach: AtomicU32,
}

static DLL_LIFECYCLE: DllLifecycle = DllLifecycle {
    process_attach: AtomicU32::new(0),
    process_detach: AtomicU32::new(0),
};

/// Records the Windows DLL lifecycle independently from the HEM callbacks.
///
/// # Safety
///
/// Windows calls this function with the loader lock held and valid loader
/// arguments. The implementation uses only lock-free atomics.
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub unsafe extern "system" fn DllMain(
    _instance: *mut c_void,
    reason: u32,
    _reserved: *mut c_void,
) -> i32 {
    match reason {
        0 => {
            DLL_LIFECYCLE.process_detach.fetch_add(1, Ordering::SeqCst);
        }
        1 => {
            DLL_LIFECYCLE.process_attach.fetch_add(1, Ordering::SeqCst);
        }
        _ => {}
    }
    1
}

/// Returns the address of two little-endian `u32` counters: process attach,
/// then process detach. The portable runtime regression retains the address
/// before unloading and reads it after the image has been unregistered.
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub extern "C" fn Hem_Lifecycle_State() -> *const c_void {
    std::ptr::addr_of!(DLL_LIFECYCLE).cast()
}

// One import from an ordinary system DLL. The tests rename it in a copy of
// this module to check how the helper finds a module's dependencies.
#[link(name = "version", kind = "raw-dylib", import_name_type = "undecorated")]
unsafe extern "system" {
    fn GetFileVersionInfoSizeW(file: *const u16, handle: *mut u32) -> u32;
}

/// The size of the version resource of kernel32.dll, through the import.
fn kernel_version_size() -> u32 {
    let name: Vec<u16> = "kernel32.dll\0".encode_utf16().collect();
    let mut handle = 0;
    // SAFETY: the name is zero-terminated and the handle is a valid output.
    unsafe { GetFileVersionInfoSizeW(name.as_ptr(), &mut handle) }
}

#[link(
    name = "kernel32",
    kind = "raw-dylib",
    import_name_type = "undecorated"
)]
unsafe extern "system" {
    fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    fn GetCurrentProcess() -> *mut c_void;
    fn GetProcessDEPPolicy(process: *mut c_void, flags: *mut u32, permanent: *mut i32) -> i32;
    fn GetProcessHeap() -> *mut c_void;
    fn HeapAlloc(heap: *mut c_void, flags: u32, bytes: usize) -> *mut c_void;
    fn HeapFree(heap: *mut c_void, flags: u32, block: *mut c_void) -> i32;
    fn CreateFileA(
        name: *const u8,
        access: u32,
        share: u32,
        security: *mut c_void,
        disposition: u32,
        attributes: u32,
        template: *mut c_void,
    ) -> *mut c_void;
    fn CreateFileMappingA(
        file: *mut c_void,
        security: *mut c_void,
        protect: u32,
        size_high: u32,
        size_low: u32,
        name: *const u8,
    ) -> *mut c_void;
    fn MapViewOfFile(
        mapping: *mut c_void,
        access: u32,
        offset_high: u32,
        offset_low: u32,
        bytes: usize,
    ) -> *mut c_void;
    fn UnmapViewOfFile(view: *const c_void) -> i32;
    fn WriteFile(
        file: *mut c_void,
        buffer: *const u8,
        bytes: u32,
        written: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn WriteConsoleOutputCharacterA(
        output: *mut c_void,
        text: *const u8,
        length: u32,
        at: u32,
        written: *mut u32,
    ) -> i32;
    fn ReadConsoleOutputCharacterA(
        output: *mut c_void,
        text: *mut u8,
        length: u32,
        at: u32,
        read: *mut u32,
    ) -> i32;
    fn ReadConsoleInputA(input: *mut c_void, records: *mut u8, length: u32, read: *mut u32) -> i32;
    fn GetStdHandle(which: u32) -> *mut c_void;
    fn WriteConsoleInputA(
        input: *mut c_void,
        records: *const u8,
        length: u32,
        written: *mut u32,
    ) -> i32;
    fn GetModuleFileNameA(module: *mut c_void, buffer: *mut u8, size: u32) -> u32;
    fn GetModuleFileNameW(module: *mut c_void, buffer: *mut u16, size: u32) -> u32;
    fn GetLastError() -> u32;
    fn GetModuleHandleA(name: *const u8) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> usize;
    fn VirtualProtect(address: *const c_void, size: usize, protect: u32, old: *mut u32) -> i32;
}

const GENERIC_READ_WRITE: u32 = 0xC000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const SHARE_READ_WRITE: u32 = 3;
const CREATE_NEW: u32 = 1;
const OPEN_EXISTING: u32 = 3;
const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x20;
const INVALID_HANDLE: *mut c_void = usize::MAX as *mut c_void;
const PAGE_READWRITE: u32 = 4;
const FILE_MAP_WRITE: u32 = 2;

/// What the console item draws at column 20 of each of the first rows, so
/// that a dialog of the host covers some of it.
const CONSOLE_TEXT: &[u8] = b"HIEWBIE CONSOLE FIXTURE";
const CONSOLE_ROWS: u32 = 25;

/// A console position as Windows passes it: the column, then the row.
fn console_at(row: u32) -> u32 {
    20 | (row << 16)
}
const KEY_EVENT: u16 = 1;

fn open_console(name: &[u8]) -> Option<*mut c_void> {
    // SAFETY: the name ends with a zero; the other arguments are plain.
    let handle = unsafe {
        CreateFileA(
            name.as_ptr(),
            GENERIC_READ_WRITE,
            SHARE_READ_WRITE,
            std::ptr::null_mut(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    (handle != INVALID_HANDLE).then_some(handle)
}

const STD_INPUT_HANDLE: u32 = -10i32 as u32;
const VK_BACK: u16 = 0x08;
const LEFT_CTRL_PRESSED: u32 = 0x0008;

/// Types Ctrl+Backspace for the host as Hiew Keyboard Helper does: writes
/// the key's press and release to the console input that standard input
/// names. HIEW then opens its file history.
fn type_a_key() -> i32 {
    let mut records = [0u8; 40];
    for (index, pressed) in [1i32, 0].into_iter().enumerate() {
        let record = &mut records[index * 20..index * 20 + 20];
        record[0..2].copy_from_slice(&KEY_EVENT.to_le_bytes());
        record[4..8].copy_from_slice(&pressed.to_le_bytes());
        record[8..10].copy_from_slice(&1u16.to_le_bytes());
        record[10..12].copy_from_slice(&VK_BACK.to_le_bytes());
        record[12..14].copy_from_slice(&0x0Eu16.to_le_bytes());
        record[14..16].copy_from_slice(&0x7Fu16.to_le_bytes());
        record[16..20].copy_from_slice(&LEFT_CTRL_PRESSED.to_le_bytes());
    }
    let mut written = 0;
    // SAFETY: the buffer holds two 20-byte input records; a handle that is
    // not a console input makes the call fail without other effects.
    let typed = unsafe {
        WriteConsoleInputA(
            GetStdHandle(STD_INPUT_HANDLE),
            records.as_ptr(),
            2,
            &mut written,
        )
    } != 0
        && written == 2;
    if typed {
        OK
    } else {
        message("", "No console input")
    }
}

/// The attribute of HIEW's cursor in Hex mode, which CURSOR looks for.
const CURSOR_ATTRIBUTE: u32 = 0x71;
/// What the hook adds to the attributes of the cursor row: intensity.
const ROW_MASK: u32 = 0x08;

/// The `WriteConsoleOutputW` the hook calls after it changed the screen.
static WRITE_OUTPUT: AtomicU32 = AtomicU32::new(0);

type WriteOutput = unsafe extern "system" fn(*mut c_void, *mut u32, u32, u32, *mut c_void) -> i32;

/// Reads a u32 of the program's image.
///
/// # Safety
///
/// The address must lie in a mapped image.
unsafe fn image_u32(address: u32) -> u32 {
    // SAFETY: as the caller promises.
    unsafe { (address as usize as *const u32).read_unaligned() }
}

/// Replaces a function of kernel32.dll in the first import descriptor of
/// the program that loaded the module, as CURSOR and KBD_CYR do in HIEW.
/// Returns the address Windows gives for the function, which the slot held,
/// or `None` when the descriptor does not import it.
fn hook_program_import(name: &std::ffi::CStr, hook: u32) -> Option<u32> {
    // SAFETY: plain calls with zero-terminated names.
    let target = unsafe {
        GetProcAddress(
            GetModuleHandleA(c"kernel32.dll".as_ptr().cast()),
            name.as_ptr().cast(),
        )
    } as u32;
    // SAFETY: a null name gives the program's own image, whose headers and
    // import directory are mapped while it runs.
    let slots = unsafe {
        let base = GetModuleHandleA(std::ptr::null()) as usize as u32;
        let header = base + image_u32(base + 0x3C);
        let directory = image_u32(header + 24 + 96 + 8);
        if directory == 0 || target == 0 {
            return None;
        }
        base + image_u32(base + directory + 16)
    };
    let mut slot = slots;
    loop {
        // SAFETY: the slots of the descriptor end with a zero.
        let value = unsafe { image_u32(slot) };
        if value == 0 {
            return None;
        }
        if value == hook {
            return Some(target);
        }
        if value == target {
            break;
        }
        slot += 4;
    }
    let mut previous = 0;
    // SAFETY: the slot is in the program's image; only its page protection
    // changes, and the old one is restored.
    unsafe {
        let address = slot as usize as *const c_void;
        if VirtualProtect(address, 4, PAGE_READWRITE, &mut previous) == 0 {
            return None;
        }
        (slot as usize as *mut u32).write_unaligned(hook);
        VirtualProtect(address, 4, previous, &mut previous);
    }
    Some(target)
}

/// Replaces `WriteConsoleOutputW` in the program's imports, as CURSOR does
/// in HIEW, so that the program's screens pass through [`hooked_write`].
fn hook_console_output() -> i32 {
    match hook_program_import(
        c"WriteConsoleOutputW",
        hooked_write as WriteOutput as usize as u32,
    ) {
        Some(target) => {
            WRITE_OUTPUT.store(target, Ordering::SeqCst);
            OK
        }
        None => message("", "No console output import"),
    }
}

/// Whether [`hooked_read`] enters capitals. Left Ctrl with Shift switches
/// it, as it switches KBD_CYR's layouts.
static CAPITALS: AtomicBool = AtomicBool::new(false);

type ReadInput = unsafe extern "system" fn(*mut c_void, *mut u8, u32, *mut u32) -> i32;

/// Replaces `ReadConsoleInputA` in the program's imports, as KBD_CYR does in
/// HIEW, so that the program's keys pass through [`hooked_read`].
fn hook_console_input() -> i32 {
    match hook_program_import(
        c"ReadConsoleInputA",
        hooked_read as ReadInput as usize as u32,
    ) {
        Some(_) => OK,
        None => message("", "No console input import"),
    }
}

/// Replaces `ReadConsoleInputA` as item 23 does, then asks for a line. In
/// HIEW the keys of that dialog pass through the replacement too, since HIEW
/// reads them inside the module's call.
fn hook_input_and_ask() -> i32 {
    if hook_program_import(
        c"ReadConsoleInputA",
        hooked_read as ReadInput as usize as u32,
    )
    .is_none()
    {
        return message("", "No console input import");
    }
    let title = c_text(" Typed line ");
    let mut typed = [0u8; 33];
    let answer = Packet::new(GET_STRING, 24)
        .u32(12, address(title.as_ptr()))
        .u32(16, address(typed.as_mut_ptr()))
        .u32(20, typed.len() as u32)
        .call();
    if answer != INPUT_ENTER {
        return OK;
    }
    let length = typed.iter().position(|&byte| byte == 0).unwrap_or(0);
    message(
        "",
        &format!("Typed: {}", String::from_utf8_lossy(&typed[..length])),
    )
}

/// Reads a key through the module's own import of `ReadConsoleInputA`, as
/// KBD_CYR does, and changes the first record: a key without a character
/// and with Left Ctrl and Shift held switches capitals, and with capitals on
/// a small Latin letter becomes a capital.
unsafe extern "system" fn hooked_read(
    input: *mut c_void,
    records: *mut u8,
    length: u32,
    read: *mut u32,
) -> i32 {
    // SAFETY: the arguments are the caller's, as Windows takes them.
    let result = unsafe { ReadConsoleInputA(input, records, length, read) };
    // SAFETY: a successful read with a count of one or more filled the first
    // record, 20 bytes.
    let record = unsafe {
        if result == 0 || records.is_null() || read.is_null() || *read == 0 {
            return result;
        }
        std::slice::from_raw_parts_mut(records, 20)
    };
    let field = |at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
    const KEY_EVENT: u16 = 1;
    const LEFT_CTRL_AND_SHIFT: u32 = 0x18;
    if field(0) != KEY_EVENT {
        return result;
    }
    let control = u32::from(field(16)) | u32::from(field(18)) << 16;
    if field(14) == 0 {
        if control & LEFT_CTRL_AND_SHIFT == LEFT_CTRL_AND_SHIFT && field(8) == 1 {
            CAPITALS.fetch_xor(true, Ordering::SeqCst);
        }
    } else if CAPITALS.load(Ordering::SeqCst) && record[14].is_ascii_lowercase() {
        record[14] -= 0x20;
    }
    result
}

/// Adds [`ROW_MASK`] to the row of the first two cells with the cursor
/// attribute, between the frame columns, then writes the screen.
unsafe extern "system" fn hooked_write(
    output: *mut c_void,
    cells: *mut u32,
    size: u32,
    at: u32,
    region: *mut c_void,
) -> i32 {
    let columns = (size & 0xFFFF) as usize;
    let rows = (size >> 16) as usize;
    // SAFETY: the caller passes a buffer of `size` cells.
    let screen = unsafe { std::slice::from_raw_parts_mut(cells, columns * rows) };
    let cursor = (0..screen.len().saturating_sub(1)).find(|&index| {
        screen[index] >> 16 == CURSOR_ATTRIBUTE && screen[index + 1] >> 16 == CURSOR_ATTRIBUTE
    });
    if let Some(index) = cursor
        && columns > 2
    {
        let row = index / columns * columns;
        for cell in &mut screen[row + 1..row + columns - 1] {
            *cell |= ROW_MASK << 16;
        }
    }
    // SAFETY: the slot held this function of Windows before the hook.
    unsafe {
        let write: WriteOutput = std::mem::transmute(WRITE_OUTPUT.load(Ordering::SeqCst) as usize);
        write(output, cells, size, at, region)
    }
}

/// A character key read directly by the module. Return both the virtual key
/// and its byte so tests can tell a real key from text queued by the host.
fn console_key(input: *mut c_void) -> (u16, u8) {
    loop {
        let mut record = [0u8; 20];
        let mut count = 0;
        // SAFETY: the input handle is open and the buffer holds one INPUT_RECORD.
        if unsafe { ReadConsoleInputA(input, record.as_mut_ptr(), 1, &mut count) } == 0 {
            return (0, 0);
        }
        let event = u16::from_le_bytes([record[0], record[1]]);
        let down = record[4..8] != [0; 4];
        if count == 1 && event == KEY_EVENT && down && record[14] != 0 {
            return (u16::from_le_bytes([record[10], record[11]]), record[14]);
        }
    }
}

fn read_first_key() -> i32 {
    let Some(input) = open_console(b"CONIN$\0") else {
        return ERROR;
    };
    let (key, byte) = console_key(input);
    message("", &format!("First key {key:04X} {byte:02X}"));
    // The host briefly takes the console back for that message.
    let (key, byte) = console_key(input);
    // SAFETY: this invocation owns the handle and has finished reading.
    unsafe { CloseHandle(input) };
    message("", &format!("Next key {key:04X} {byte:02X}"));
    OK
}

/// Draws on the console and waits there for a key, as Map and Jump does.
/// Then it asks through the host and checks that its drawing came back.
fn draw_on_console() -> i32 {
    let (Some(output), Some(input)) = (open_console(b"CONOUT$\0"), open_console(b"CONIN$\0"))
    else {
        return message("", "No console");
    };
    let mut done = 0;
    for row in 0..CONSOLE_ROWS {
        // SAFETY: the text and the count are valid for the call.
        unsafe {
            WriteConsoleOutputCharacterA(
                output,
                CONSOLE_TEXT.as_ptr(),
                CONSOLE_TEXT.len() as u32,
                console_at(row),
                &mut done,
            )
        };
    }
    let (_, key) = console_key(input);
    message("", &format!("Console key: {}", key as char));
    let kept = (0..CONSOLE_ROWS).all(|row| {
        let mut back = [0u8; CONSOLE_TEXT.len()];
        // SAFETY: the buffer holds the requested count.
        unsafe {
            ReadConsoleOutputCharacterA(
                output,
                back.as_mut_ptr(),
                back.len() as u32,
                console_at(row),
                &mut done,
            )
        };
        back == CONSOLE_TEXT
    });
    // SAFETY: both handles are open and closed once.
    unsafe {
        CloseHandle(input);
        CloseHandle(output);
    }
    message(
        "",
        if kept {
            "Console drawing kept"
        } else {
            "Console drawing lost"
        },
    )
}

/// Opens the file the host has open, as CheckSumAdjust does.
fn open_document(data: &Data) -> Option<*mut c_void> {
    let mut name = data.name.clone();
    name.push(0);
    // SAFETY: the name ends with a zero; the other arguments are plain.
    let file = unsafe {
        CreateFileA(
            name.as_ptr(),
            GENERIC_READ_WRITE,
            SHARE_READ_WRITE,
            std::ptr::null_mut(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    (file != INVALID_HANDLE).then_some(file)
}

/// Writes A5 to the first byte of the file through a mapped view and asks
/// the host to read the file again, as CheckSumAdjust does.
fn change_mapped(data: &Data, call: *mut u8) -> i32 {
    if let Err(result) = write_through_view(data, 0xA5) {
        return result;
    }
    // SAFETY: the host passes a call structure of at least 140 bytes.
    unsafe { set_return(call, RETURN_RELOAD, 0, 0) };
    OK
}

/// Writes 3C to the second byte through the gateway, then C3 to the first
/// byte through a mapped view, and asks for nothing. The gateway write
/// describes the file before the direct change.
fn change_mapped_quietly(data: &Data) -> i32 {
    let opened = Packet::new(OPEN_FOR_WRITE, 12).call();
    if opened < 0 {
        return opened;
    }
    let byte = [0x3Cu8];
    Packet::new(WRITE, 28)
        .u64(12, 1)
        .u32(20, address(byte.as_ptr()))
        .u32(24, 1)
        .call();
    match write_through_view(data, 0xC3) {
        Ok(()) => OK,
        Err(result) => result,
    }
}

/// Writes `byte` to the first byte of the file through a mapped view of the
/// whole file, which leaves the modification time as it was.
fn write_through_view(data: &Data, byte: u8) -> Result<(), i32> {
    let Some(file) = open_document(data) else {
        return Err(message("", "CreateFileA failed"));
    };
    // SAFETY: the handles are checked before use and closed once.
    let mapped = unsafe {
        let mapping = CreateFileMappingA(
            file,
            std::ptr::null_mut(),
            PAGE_READWRITE,
            0,
            0,
            std::ptr::null(),
        );
        let view = if mapping.is_null() {
            std::ptr::null_mut()
        } else {
            MapViewOfFile(mapping, FILE_MAP_WRITE, 0, 0, 0)
        };
        if !view.is_null() {
            view.cast::<u8>().write(byte);
            UnmapViewOfFile(view);
        }
        if !mapping.is_null() {
            CloseHandle(mapping);
        }
        CloseHandle(file);
        !view.is_null()
    };
    if !mapped {
        return Err(message("", "MapViewOfFile failed"));
    }
    Ok(())
}

/// Writes 5A to the first byte of the file and says nothing about it.
fn change_quietly(data: &Data) -> i32 {
    let Some(file) = open_document(data) else {
        return message("", "CreateFileA failed");
    };
    let mut written = 0;
    // SAFETY: the handle is open; the buffer holds one byte.
    let wrote = unsafe {
        let wrote = WriteFile(
            file,
            [0x5Au8].as_ptr(),
            1,
            &mut written,
            std::ptr::null_mut(),
        );
        CloseHandle(file);
        wrote
    };
    if wrote == 0 || written != 1 {
        return message("", "WriteFile failed");
    }
    OK
}

/// Tries to create a file outside the open document's directory without a
/// path grant. Derived sibling outputs are allowed, but this path must fail
/// even when the module runs in best-effort mode.
fn probe_ungranted_file(data: &Data) -> i32 {
    let Some(document_separator) = data
        .name
        .iter()
        .rposition(|&byte| byte == b'\\' || byte == b'/')
    else {
        return message("", "GetData path has no parent directory");
    };
    let Some(parent_separator) = data.name[..document_separator]
        .iter()
        .rposition(|&byte| byte == b'\\' || byte == b'/')
    else {
        return message("", "GetData path has no grandparent directory");
    };
    let mut name = data.name[..=parent_separator].to_vec();
    name.extend_from_slice(b"ungranted.bin\0");
    // SAFETY: the name is zero-terminated and the Win32 call only receives
    // plain values and null optional pointers.
    let file = unsafe {
        CreateFileA(
            name.as_ptr(),
            GENERIC_WRITE,
            0,
            std::ptr::null_mut(),
            CREATE_NEW,
            FILE_ATTRIBUTE_ARCHIVE,
            std::ptr::null_mut(),
        )
    };
    if file == INVALID_HANDLE {
        return message("", "CreateFileA failed");
    }
    // SAFETY: CreateFileA returned a valid handle owned by this call.
    unsafe { CloseHandle(file) };
    message("", "ungranted file creation unexpectedly succeeded")
}

/// Asks for one output path, creates it with the ordinary archive attribute,
/// and writes a fixed report. The portable host uses this to prove that a
/// copied explicit grant works without ambient filesystem access.
fn create_report() -> i32 {
    let title = c_text(" Output file ");
    let mut name = [0u8; 260];
    let answer = Packet::new(GET_STRING, 24)
        .u32(12, address(title.as_ptr()))
        .u32(16, address(name.as_mut_ptr()))
        .u32(20, name.len() as u32)
        .call();
    if answer != INPUT_ENTER {
        return OK;
    }
    // SAFETY: the gateway terminates the bounded output buffer and all other
    // arguments are plain values.
    let file = unsafe {
        CreateFileA(
            name.as_ptr(),
            GENERIC_WRITE,
            0,
            std::ptr::null_mut(),
            CREATE_NEW,
            FILE_ATTRIBUTE_ARCHIVE,
            std::ptr::null_mut(),
        )
    };
    if file == INVALID_HANDLE {
        return message("", "CreateFileA failed");
    }
    let report = b"portable HEM report\r\n";
    let mut written = 0;
    // SAFETY: the handle is open, the buffer holds the requested bytes, and
    // the output count is valid for one u32.
    let ok = unsafe {
        let ok = WriteFile(
            file,
            report.as_ptr(),
            report.len() as u32,
            &mut written,
            std::ptr::null_mut(),
        );
        CloseHandle(file);
        ok
    };
    if ok == 0 || written != report.len() as u32 {
        return message("", "WriteFile failed");
    }
    OK
}

/// The lines of the long menu, as many as WhereComesFrom lists for a large
/// file.
const LONG_MENU: usize = 30_000;

/// Shows a menu with one line per entry of a long list and reports the line
/// chosen.
fn long_menu() -> i32 {
    let lines: Vec<CString> = (1..=LONG_MENU)
        .map(|line| c_text(&format!("Line {line}")))
        .collect();
    let pointers: Vec<u32> = lines.iter().map(|line| address(line.as_ptr())).collect();
    let title = c_text(" Long menu ");
    let mut menu = Packet::new(MENU, 60);
    menu.u32(12, address(title.as_ptr()))
        .u32(16, address(pointers.as_ptr()))
        .u32(20, pointers.len() as u32)
        .u32(24, 24)
        .u32(28, 1);
    let item = menu.call();
    message("", &format!("Chose {item}"))
}

/// Frees a pointer into the middle of a block, as a faulty module does, and
/// reports what HeapFree returned.
fn invalid_free() -> i32 {
    // HeapFree reads the eight bytes before the pointer as a block header. They
    // are zero, so every run makes the same invalid call: left as the heap had
    // them, they could send HeapFree after a pointer that is not mapped.
    const HEAP_ZERO_MEMORY: u32 = 8;
    // SAFETY: the process heap is valid; the block is never used.
    let freed = unsafe {
        let heap = GetProcessHeap();
        let block = HeapAlloc(heap, HEAP_ZERO_MEMORY, 64).cast::<u8>();
        if block.is_null() {
            return message("", "HeapAlloc failed");
        }
        HeapFree(heap, 0, block.wrapping_add(16).cast())
    };
    message(
        "",
        &format!("HeapFree of an invalid pointer returned {freed}"),
    )
}

/// Writes to an address that no module maps, as a faulty module would.
fn crash() -> i32 {
    // SAFETY: none; the access violation it raises is the point. The store
    // is in assembly so that the compiler keeps it as written.
    unsafe { core::arch::asm!("mov dword ptr [{0}], 0", in(reg) 0x10usize) };
    0
}

/// Reports the helper's data execution prevention, which depends on whether
/// this module carries the mark that it runs with DEP.
fn data_execution() -> i32 {
    let (mut flags, mut permanent) = (0u32, 0i32);
    // SAFETY: both outputs are valid; the handle is the current process.
    let read = unsafe { GetProcessDEPPolicy(GetCurrentProcess(), &mut flags, &mut permanent) };
    if read == 0 {
        return message("", "DEP unknown");
    }
    message("", &format!("DEP flags {flags}, permanent {permanent}"))
}

/// Reports how many processes share this module's console. Modules that find
/// HIEW's window through the console title need the editor's console.
fn console() -> i32 {
    let mut list = [0u32; 16];
    // SAFETY: the list holds 16 entries.
    let count = unsafe { GetConsoleProcessList(list.as_mut_ptr(), list.len() as u32) };
    message("", &format!("Console shared by {count} processes"));
    OK
}

type Gate = unsafe extern "C" fn(*mut c_void) -> i32;
type Entry = unsafe extern "C" fn(*mut u8) -> i32;
type Unload = unsafe extern "C" fn() -> i32;

static GATE: AtomicU32 = AtomicU32::new(0);
static HANDLE: AtomicI32 = AtomicI32::new(0);
/// Makes one menu-line callback re-enter HiewGate while Menu is active.
static NESTED_GATE_ONCE: AtomicU32 = AtomicU32::new(0);
/// The SDK and HIEW versions the host reported, as four bytes.
static HOST_VERSION: AtomicU32 = AtomicU32::new(0);

const OK: i32 = 0;
const ERROR: i32 = -1;
const INPUT_ENTER: i32 = 1;
const KEY_BREAK: i32 = 2;

const GET_DATA: u32 = 1;
const GET_HEM2HEM_GATE: u32 = 2;
const GET_MEMORY: u32 = 3;
const FREE_MEMORY: u32 = 4;
const OPEN_FOR_WRITE: u32 = 5;
const READ: u32 = 6;
const WRITE: u32 = 7;
const MESSAGE: u32 = 8;
const WINDOW: u32 = 9;
const MENU: u32 = 10;
const GET_STRING: u32 = 11;
const WAIT_OPEN: u32 = 12;
const WAIT_CLOSE: u32 = 13;
const IS_KEY_BREAK: u32 = 14;
const SET_ERROR: u32 = 15;
const GET_STRING_DUAL: u32 = 16;
const MARK_BLOCK: u32 = 19;
const NAMES: u32 = 20;
const GLOBAL_TO_LOCAL: u32 = 21;
const LOCAL_TO_GLOBAL: u32 = 22;
const FIND: u32 = 23;
const COLOR_MARKER: u32 = 24;

const NAMES_ADD_GLOBAL: u32 = 1;
const NAMES_ADD_LOCAL: u32 = 2;
const NAMES_DELETE_NAME: u32 = 5;
const NAMES_COUNT_GLOBAL: u32 = 34;
const NAMES_GET_LOCAL: u32 = 36;
const NAMES_GET_GLOBAL: u32 = 37;
const NAMES_FIND_NAME: u32 = 38;
const NAMES_COMMENT: u32 = 2;

const FLAG_TEXT: u32 = 1;
const FLAG_HEX: u32 = 2;
const FLAG_CODE: u32 = 4;
const FLAG_FILES: u32 = 0x0003_FFD8;
const FLAG_FILE: u32 = 0x10;
const FIND_NEXT: i32 = 1;
const FNKEY_F2: u32 = 0xFF3C;
const RETURN_SET_OFFSET: u32 = 1;
const RETURN_RELOAD: u32 = 2;
const RETURN_SET_MODE: u32 = 4;
const RETURN_MODE_HEX: u8 = 2;
const NOT_FOUND: u64 = u64::MAX;

const fn text<const N: usize>(source: &str) -> [u8; N] {
    let mut out = [0; N];
    let bytes = source.as_bytes();
    let mut index = 0;
    while index < bytes.len() && index + 1 < N {
        out[index] = bytes[index];
        index += 1;
    }
    out
}

/// `HEMINFO_TAG`, 268 bytes.
#[repr(C, packed)]
struct Registration {
    size: u32,
    int_size: u16,
    reserved: u16,
    sdk: [u8; 2],
    version: [u8; 2],
    flags: u32,
    reserved2: u32,
    entry: Option<Entry>,
    unload: Option<Unload>,
    hem2hem: Option<Gate>,
    reserved3: [u32; 4],
    short_name: [u8; 16],
    name: [u8; 60],
    about: [[u8; 48]; 3],
}

const _: () = assert!(size_of::<Registration>() == 268);

static REGISTRATION: Registration = Registration {
    size: 268,
    int_size: 4,
    reserved: 0,
    sdk: [0, 52],
    version: [1, 0],
    flags: FLAG_TEXT | FLAG_HEX | FLAG_CODE | FLAG_FILES,
    reserved2: 0,
    entry: Some(entry),
    unload: Some(unload),
    hem2hem: Some(serve_peer),
    reserved3: [0; 4],
    short_name: text("hiewbie fixture"),
    name: text("hiewbie test module"),
    about: [
        text("Tests the hiewbie HEM helper"),
        text("MIT licensed, part of hiewbie"),
        text(""),
    ],
};

/// The registration of a copy whose marker says it only serves Hem2Hem
/// calls: no entry point, as the SDK sample TWO registers.
static PEER_REGISTRATION: Registration = Registration {
    size: 268,
    int_size: 4,
    reserved: 0,
    sdk: [0, 52],
    version: [1, 0],
    // Plain files only, so the complete mask stays unique in the image for
    // the tests that patch it.
    flags: FLAG_TEXT | FLAG_HEX | FLAG_CODE | FLAG_FILE,
    reserved2: 0,
    entry: None,
    unload: Some(unload),
    hem2hem: Some(serve_peer),
    reserved3: [0; 4],
    short_name: text("hiewbie peer"),
    name: text("hiewbie Hem2Hem-only test module"),
    about: [
        text("Serves other modules through Hem2Hem"),
        text("MIT licensed, part of hiewbie"),
        text(""),
    ],
};

/// Tests set the byte after `peer-` to `1` in a copy of the module, which
/// then registers [`PEER_REGISTRATION`]. Data, so no relocation touches it.
#[used]
static PEER_ONLY_MARKER: [u8; 16] = *b"hiewbie-peer-0\0\0";

fn address<T: ?Sized>(pointer: *const T) -> u32 {
    pointer.cast::<()>() as usize as u32
}

/// A packet: the size, the service and the handle, then its fields.
struct Packet(Vec<u8>);

impl Packet {
    fn new(service: u32, size: usize) -> Self {
        let mut packet = Self(vec![0; size]);
        packet.u32(0, size as u32);
        packet.u32(4, service);
        packet.u32(8, HANDLE.load(Ordering::Relaxed) as u32);
        packet
    }

    fn u32(&mut self, at: usize, value: u32) -> &mut Self {
        self.0[at..at + 4].copy_from_slice(&value.to_le_bytes());
        self
    }

    fn u64(&mut self, at: usize, value: u64) -> &mut Self {
        self.0[at..at + 8].copy_from_slice(&value.to_le_bytes());
        self
    }

    fn get_u32(&self, at: usize) -> u32 {
        u32::from_le_bytes([self.0[at], self.0[at + 1], self.0[at + 2], self.0[at + 3]])
    }

    fn get_u64(&self, at: usize) -> u64 {
        let mut bytes = [0; 8];
        bytes.copy_from_slice(&self.0[at..at + 8]);
        u64::from_le_bytes(bytes)
    }

    fn call(&mut self) -> i32 {
        let gate = GATE.load(Ordering::Relaxed);
        if gate == 0 {
            return ERROR;
        }
        // SAFETY: the host stored the address of its cdecl gateway in the
        // host information before it called the entry point.
        let gate: Gate = unsafe { std::mem::transmute(gate as usize) };
        // SAFETY: the packet is as large as its size field says.
        unsafe { gate(self.0.as_mut_ptr().cast()) }
    }
}

fn c_text(text: &str) -> CString {
    CString::new(text.replace('\0', " ")).unwrap_or_default()
}

fn message(title: &str, text: &str) -> i32 {
    let (title, text) = (c_text(title), c_text(text));
    Packet::new(MESSAGE, 20)
        .u32(12, address(title.as_ptr()))
        .u32(16, address(text.as_ptr()))
        .call()
}

/// Issues two editor-owned prompts before returning to the module menu.
fn two_messages() -> i32 {
    let first = message(" First prompt ", "First prompt in one invocation");
    let second = message(" Second prompt ", "Second prompt in one invocation");
    if first < 0 { first } else { second }
}

fn set_error(text: &str) -> i32 {
    let text = c_text(text);
    Packet::new(SET_ERROR, 16)
        .u32(12, address(text.as_ptr()))
        .call();
    ERROR
}

struct Data {
    /// The file name in the ANSI code page, without the terminating zero.
    name: Vec<u8>,
    length: u64,
    cursor: u64,
    block: Option<(u64, u64)>,
}

fn get_data() -> Result<Data, i32> {
    let mut packet = Packet::new(GET_DATA, 832);
    let result = packet.call();
    if result < 0 {
        return Err(result);
    }
    let base = 12 + 260;
    let first = packet.get_u64(base + 16);
    let last = packet.get_u64(base + 24);
    let name = &packet.0[12..base];
    let end = name
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(name.len());
    Ok(Data {
        name: name[..end].to_vec(),
        length: packet.get_u64(base),
        cursor: packet.get_u64(base + 8),
        block: (packet.get_u64(base + 32) != 0).then_some((first, last)),
    })
}

/// Copies through host memory, as modules written for HIEW do.
struct HostBuffer {
    address: u32,
    size: usize,
}

impl HostBuffer {
    fn new(size: usize) -> Option<Self> {
        let mut packet = Packet::new(GET_MEMORY, 20);
        packet.u32(12, size as u32);
        if packet.call() < 0 || packet.get_u32(16) == 0 {
            return None;
        }
        Some(Self {
            address: packet.get_u32(16),
            size,
        })
    }

    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: the host allocated `size` bytes for this module and keeps
        // them until FreeMemory.
        unsafe { std::slice::from_raw_parts_mut(self.address as usize as *mut u8, self.size) }
    }

    fn transfer(&mut self, service: u32, offset: u64, length: usize) -> i32 {
        Packet::new(service, 28)
            .u64(12, offset)
            .u32(20, self.address)
            .u32(24, length.min(self.size) as u32)
            .call()
    }
}

impl Drop for HostBuffer {
    fn drop(&mut self) {
        Packet::new(FREE_MEMORY, 16).u32(12, self.address).call();
    }
}

fn xor_block(data: &Data, call: *mut u8) -> i32 {
    let Some((first, last)) = data.block else {
        return set_error("Mark a block first");
    };
    let title = c_text(" XOR mask ");
    let mut mask = [0u8; 4];
    let entered = Packet::new(GET_STRING_DUAL, 32)
        .u32(12, address(title.as_ptr()))
        .u32(16, address(mask.as_mut_ptr()))
        .u32(20, mask.len() as u32)
        .u32(24, 0)
        .u32(28, 1)
        .call();
    if entered <= 0 {
        return OK;
    }
    let mask = &mask[..entered as usize];
    let opened = Packet::new(OPEN_FOR_WRITE, 12).call();
    if opened < 0 {
        return opened;
    }
    let Some(mut buffer) = HostBuffer::new(4096) else {
        return set_error("No host memory");
    };
    let mut expected = None;
    let mut offset = first;
    while offset <= last {
        let length = (last - offset + 1).min(buffer.size as u64) as usize;
        let read = buffer.transfer(READ, offset, length);
        if read != length as i32 {
            return set_error("FileRead returned a short count");
        }
        for (index, byte) in buffer.bytes()[..length].iter_mut().enumerate() {
            *byte ^= mask[((offset - first) as usize + index) % mask.len()];
        }
        expected.get_or_insert(buffer.bytes()[0]);
        let written = buffer.transfer(WRITE, offset, length);
        if written < 0 {
            return written;
        }
        offset += length as u64;
    }
    // A module sees its own writes before the host saves them.
    let mut check = [0u8; 1];
    let read = Packet::new(READ, 28)
        .u64(12, first)
        .u32(20, address(check.as_mut_ptr()))
        .u32(24, 1)
        .call();
    if read != 1 || Some(check[0]) != expected {
        return set_error("The module does not read its own writes");
    }
    // SAFETY: the host passed a call structure of at least 140 bytes.
    unsafe {
        set_return(
            call,
            RETURN_SET_OFFSET | RETURN_SET_MODE,
            first,
            RETURN_MODE_HEX,
        )
    };
    OK
}

/// Asks the host to go to `offset` or to change the mode after the call.
///
/// # Safety
///
/// `call` points to the call structure of at least 140 bytes.
unsafe fn set_return(call: *mut u8, actions: u32, offset: u64, mode: u8) {
    // SAFETY: the caller guarantees the size; the fields are unaligned.
    unsafe {
        call.add(8).cast::<u32>().write_unaligned(actions);
        call.add(12).cast::<u64>().write_unaligned(offset);
        call.add(20).write(mode);
    }
}

fn find_text(data: &Data, call: *mut u8) -> i32 {
    let title = c_text(" Find ");
    let mut wanted = [0u8; 33];
    let answer = Packet::new(GET_STRING, 24)
        .u32(12, address(title.as_ptr()))
        .u32(16, address(wanted.as_mut_ptr()))
        .u32(20, wanted.len() as u32)
        .call();
    let length = wanted.iter().position(|&byte| byte == 0).unwrap_or(0);
    if answer != INPUT_ENTER || length == 0 {
        return OK;
    }
    let mut first = Packet::new(FIND, 44);
    first
        .u32(12, 0)
        .u64(16, data.cursor)
        .u32(24, address(wanted.as_ptr()))
        .u32(28, length as u32)
        .u32(32, 0);
    if first.call() < 0 || first.get_u64(36) == NOT_FOUND {
        message("", "Not found");
        return OK;
    }
    let found = first.get_u64(36);
    Packet::new(MARK_BLOCK, 28)
        .u64(12, found)
        .u64(20, found + length as u64 - 1)
        .call();
    let mut count = 1;
    while count < 1000 {
        let mut next = Packet::new(FIND, 44);
        next.u32(12, FIND_NEXT as u32);
        if next.call() < 0 || next.get_u64(36) == NOT_FOUND {
            break;
        }
        count += 1;
    }
    message("", &format!("Found {count} times, first at {found:08X}"));
    // SAFETY: the host passed a call structure of at least 140 bytes.
    unsafe { set_return(call, RETURN_SET_OFFSET, found, 0) };
    OK
}

fn report(data: &Data, flags: u32) -> i32 {
    let mut local = Packet::new(GLOBAL_TO_LOCAL, 28);
    local.u64(12, data.cursor);
    // HIEW answers an address it cannot map with -1 and a status of 0.
    let local = if local.call() < 0 || local.get_u64(20) == u64::MAX {
        "none".to_owned()
    } else {
        format!("{:08X}", local.get_u64(20))
    };
    let version = HOST_VERSION.load(Ordering::Relaxed).to_le_bytes();
    let mode = if flags & FLAG_CODE != 0 {
        "code"
    } else if flags & FLAG_HEX != 0 {
        "hex"
    } else {
        "text"
    };
    let lines = [
        format!(
            "Hiew {}.{:02}, SDK {}.{:02}",
            version[2], version[3], version[0], version[1]
        ),
        format!("Mode {mode}"),
        format!("Length {:08X}", data.length),
        format!("Cursor {:08X}", data.cursor),
        match data.block {
            Some((first, last)) => format!("Block {first:08X}-{last:08X}"),
            None => "Block none".to_owned(),
        },
        format!("Local {local}"),
        format!("Version resource {} bytes", kernel_version_size()),
    ];
    let lines: Vec<CString> = lines.iter().map(|line| c_text(line)).collect();
    let pointers: Vec<u32> = lines.iter().map(|line| address(line.as_ptr())).collect();
    let title = c_text(" Report ");
    Packet::new(WINDOW, 52)
        .u32(12, address(title.as_ptr()))
        .u32(16, address(pointers.as_ptr()))
        .u32(20, pointers.len() as u32)
        .u32(24, 40)
        .call();
    OK
}

fn fail_after_write(data: &Data) -> i32 {
    let opened = Packet::new(OPEN_FOR_WRITE, 12).call();
    if opened < 0 {
        return opened;
    }
    let mut byte = [0u8; 1];
    Packet::new(READ, 28)
        .u64(12, data.cursor)
        .u32(20, address(byte.as_mut_ptr()))
        .u32(24, 1)
        .call();
    byte[0] = !byte[0];
    Packet::new(WRITE, 28)
        .u64(12, data.cursor)
        .u32(20, address(byte.as_ptr()))
        .u32(24, 1)
        .call();
    set_error("The fixture failed on purpose")
}

/// Reads the first four bytes on a thread of its own, as HiewLua does for
/// TempLuator from SciView's window thread.
fn read_on_thread() -> i32 {
    let reader = std::thread::spawn(|| {
        let mut bytes = [0u8; 4];
        let read = Packet::new(READ, 28)
            .u64(12, 0)
            .u32(20, address(bytes.as_mut_ptr()))
            .u32(24, 4)
            .call();
        (read, bytes)
    });
    let text = match reader.join() {
        Ok((4, bytes)) => format!(
            "Read on another thread: {:02X} {:02X} {:02X} {:02X}",
            bytes[0], bytes[1], bytes[2], bytes[3]
        ),
        Ok((read, _)) => format!("Read on another thread returned {read}"),
        Err(_) => return ERROR,
    };
    message("", &text)
}

/// Shows the path of the program the module runs in, as Elevate asks for it,
/// and what a buffer of four bytes receives.
/// Shows what Local2Global and Global2Local answer for relative and virtual
/// addresses and file offsets, so that a run in HIEW shows its address maps.
fn address_maps() -> i32 {
    let map = |service: u32, value: u64| {
        let mut packet = Packet::new(service, 28);
        packet.u64(12, value).u64(20, 0x8000_0000);
        let result = packet.call();
        let mapped = packet.get_u64(20);
        if mapped == u64::MAX {
            format!("{value:X}>-1/{result}")
        } else {
            format!("{value:X}>{mapped:X}/{result}")
        }
    };
    let join = |service: u32, values: &[u64]| {
        values
            .iter()
            .map(|&value| map(service, value))
            .collect::<Vec<_>>()
            .join(" ")
    };
    message(
        "L2G",
        &join(
            LOCAL_TO_GLOBAL,
            &[0x2010, 0x40_2010, 0x1100, 0x40_1100, 0x10, 0x40_0010],
        ),
    );
    message(
        "L2G",
        &join(
            LOCAL_TO_GLOBAL,
            &[0x9000, 0x40_9000, 0x3F_F000, 0x1FFF, 0x5000],
        ),
    );
    message(
        "G2L",
        &join(
            GLOBAL_TO_LOCAL,
            &[0x500, 0x410, 0x10, 0xDFF, 0xE00, 0x10000],
        ),
    )
}

fn program_path() -> i32 {
    let mut ansi = [0u8; 1024];
    let mut wide = [0u16; 1024];
    let mut short = [0xFFu8; 4];
    // SAFETY: each buffer holds the number of units passed.
    let (ansi_length, wide_length, short_length, short_error) = unsafe {
        let ansi_length = GetModuleFileNameA(std::ptr::null_mut(), ansi.as_mut_ptr(), 1024);
        let wide_length = GetModuleFileNameW(std::ptr::null_mut(), wide.as_mut_ptr(), 1024);
        let short_length = GetModuleFileNameA(std::ptr::null_mut(), short.as_mut_ptr(), 4);
        (ansi_length, wide_length, short_length, GetLastError())
    };
    let ansi = String::from_utf8_lossy(&ansi[..(ansi_length as usize).min(1024)]).into_owned();
    let wide = String::from_utf16_lossy(&wide[..(wide_length as usize).min(1024)]);
    let short = format!(
        "{short_length} {} {:02X} {short_error}",
        String::from_utf8_lossy(&short[..3]),
        short[3]
    );
    message("", &format!("{ansi} | {wide} | {short}"))
}

fn wait_for_escape() -> i32 {
    let text = c_text("Waiting, press Esc...");
    if Packet::new(WAIT_OPEN, 16)
        .u32(12, address(text.as_ptr()))
        .call()
        != OK
    {
        return set_error("The wait message is not available");
    }
    let started = Instant::now();
    let mut stopped = false;
    while started.elapsed() < Duration::from_secs(30) {
        if Packet::new(IS_KEY_BREAK, 12).call() == KEY_BREAK {
            stopped = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Packet::new(WAIT_CLOSE, 12).call();
    message(
        "",
        if stopped {
            "Stopped"
        } else {
            "Gave up waiting"
        },
    );
    OK
}

/// Answers a Hem2Hem call from another module: writes this copy's handle to
/// the four bytes `data` points to and returns the document length that this
/// copy reads through its own handle.
unsafe extern "C" fn serve_peer(data: *mut c_void) -> i32 {
    if data.is_null() {
        return ERROR;
    }
    // SAFETY: the caller passes four writable bytes for the answer.
    unsafe {
        data.cast::<u32>()
            .write_unaligned(HANDLE.load(Ordering::Relaxed) as u32);
    }
    match get_data() {
        Ok(data) => i32::try_from(data.length).unwrap_or(i32::MAX),
        Err(result) => result,
    }
}

/// One Names call; the text goes in, or comes back for the get functions.
fn names(function: u32, offset: u64, comment: bool, text: &mut [u8]) -> (i32, Packet) {
    let mut packet = Packet::new(NAMES, 52);
    packet
        .u32(12, function)
        .u64(16, offset)
        .u32(24, if comment { NAMES_COMMENT } else { 0 })
        .u32(28, address(text.as_mut_ptr()))
        .u32(32, text.len() as u32);
    let result = packet.call();
    (result, packet)
}

fn c_buffer(text: &str) -> Vec<u8> {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    bytes
}

fn text_of(buffer: &[u8]) -> String {
    let end = buffer
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(buffer.len());
    String::from_utf8_lossy(&buffer[..end]).into_owned()
}

fn color(offset: u64, length: u32, attribute: u8) -> i32 {
    let mut packet = Packet::new(COLOR_MARKER, 25);
    packet.u64(12, offset).u32(20, length);
    packet.0[24] = attribute;
    packet.call()
}

/// Names the cursor, comments the next byte, names a local address, colors
/// the cursor and reports what the host answers.
fn label(data: &Data) -> i32 {
    let at = data.cursor;
    names(NAMES_ADD_GLOBAL, at, false, &mut c_buffer("fixture name"));
    names(
        NAMES_ADD_GLOBAL,
        at + 1,
        true,
        &mut c_buffer("fixture comment"),
    );
    names(NAMES_ADD_GLOBAL, at + 3, false, &mut c_buffer("temporary"));
    names(NAMES_DELETE_NAME, 0, false, &mut c_buffer("temporary"));
    let mut got = [0u8; 64];
    names(NAMES_GET_GLOBAL, at, false, &mut got);
    let (_, found) = names(NAMES_FIND_NAME, 0, false, &mut c_buffer("fixture name"));
    let (count, _) = names(NAMES_COUNT_GLOBAL, 0, false, &mut [0]);
    let mut local = Packet::new(GLOBAL_TO_LOCAL, 28);
    local.u64(12, at + 2);
    let local_text = if local.call() < 0 || local.get_u64(20) == u64::MAX {
        "none".to_owned()
    } else {
        let address = local.get_u64(20);
        names(
            NAMES_ADD_LOCAL,
            address,
            false,
            &mut c_buffer("fixture local"),
        );
        let mut back = [0u8; 64];
        names(NAMES_GET_LOCAL, address, false, &mut back);
        format!("{} at {address:X}", text_of(&back))
    };
    color(at, 4, 0x9F);
    color(at + 8, 4, 0x2E);
    color(at + 8, 0, 0);
    message(
        "",
        &format!(
            "Got {}, found {:X}, {} names, local {local_text}",
            text_of(&got),
            found.get_u64(16),
            count
        ),
    );
    OK
}

/// Asks the host for another module's Hem2Hem gate by short name and calls it.
fn call_peer() -> i32 {
    let title = c_text(" Module to call ");
    let mut name = [0u8; 16];
    let answer = Packet::new(GET_STRING, 24)
        .u32(12, address(title.as_ptr()))
        .u32(16, address(name.as_mut_ptr()))
        .u32(20, name.len() as u32)
        .call();
    let length = name
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(name.len());
    if answer != INPUT_ENTER || length == 0 {
        return OK;
    }
    let shown = String::from_utf8_lossy(&name[..length]).into_owned();
    let mut request = Packet::new(GET_HEM2HEM_GATE, 32);
    request.0[12..28].copy_from_slice(&name);
    let result = request.call();
    let gate = request.get_u32(28);
    if result < 0 || gate == 0 {
        message("", &format!("No gate for {shown} ({result})"));
        return OK;
    }
    // SAFETY: the host returned the Hem2Hem gate of a loaded module, a cdecl
    // function of one pointer.
    let gate: Gate = unsafe { std::mem::transmute(gate as usize) };
    let mut handle = 0u32;
    // SAFETY: the gate writes four bytes to the pointer.
    let returned = unsafe { gate((&raw mut handle).cast()) };
    message(
        "",
        &format!("{shown} answered {returned} from handle {handle}"),
    );
    OK
}

unsafe extern "C" fn entry(call: *mut u8) -> i32 {
    if call.is_null() {
        return ERROR;
    }
    if cfg!(feature = "read-first-key") {
        return read_first_key();
    }
    // SAFETY: the host passes a call structure of at least 140 bytes.
    let flags = unsafe { call.add(4).cast::<u32>().read_unaligned() };
    let data = match get_data() {
        Ok(data) => data,
        Err(result) => return result,
    };
    let title = c_text(" hiewbie fixture ");
    let keys = c_text(&format!("{}|{:<72}", "010000000000", "      Report"));
    let empty = c_text("");
    let mut menu = Packet::new(MENU, 60);
    menu.u32(12, address(title.as_ptr()))
        .u32(20, MENU_ITEMS.len() as u32)
        .u32(24, 24)
        .u32(28, 1)
        .u32(32, address(keys.as_ptr()))
        .u32(36, address(empty.as_ptr()))
        .u32(40, address(empty.as_ptr()))
        .u32(44, address(empty.as_ptr()))
        .u32(52, address(menu_line as *const ()))
        .u32(56, MENU_CALLBACK_DATA);
    NESTED_GATE_ONCE.store(1, Ordering::SeqCst);
    let item = menu.call();
    if menu.get_u32(48) == FNKEY_F2 {
        return report(&data, flags);
    }
    match item {
        1 => xor_block(&data, call),
        2 => find_text(&data, call),
        3 => report(&data, flags),
        4 => fail_after_write(&data),
        5 => wait_for_escape(),
        6 => call_peer(),
        // Waits for nothing, as a module with a window of its own does when
        // no one can close the window.
        7 => {
            std::thread::sleep(Duration::from_secs(60));
            OK
        }
        8 => label(&data),
        9 => console(),
        10 => data_execution(),
        11 => crash(),
        12 => long_menu(),
        13 => invalid_free(),
        14 => change_mapped(&data, call),
        15 => change_quietly(&data),
        16 => draw_on_console(),
        17 => read_on_thread(),
        18 => program_path(),
        19 => change_mapped_quietly(&data),
        20 => address_maps(),
        21 => type_a_key(),
        22 => hook_console_output(),
        23 => hook_console_input(),
        24 => hook_input_and_ask(),
        25 => two_messages(),
        26 => create_report(),
        27 => probe_ungranted_file(&data),
        _ => OK,
    }
}

const MENU_CALLBACK_DATA: u32 = 0x4845_4D21;

static MENU_ITEMS: [&[u8]; 27] = [
    b"XOR the block\0",
    b"Find text\0",
    b"Report\0",
    b"Fail after a write\0",
    b"Wait for Esc\0",
    b"Call another module\0",
    b"Stay silent\0",
    b"Label the cursor\0",
    b"Console\0",
    b"Data execution prevention\0",
    b"Crash\0",
    b"Long menu\0",
    b"Free an invalid pointer\0",
    b"Change the file and ask for a reload\0",
    b"Change the file quietly\0",
    b"Draw on the console\0",
    b"Read on another thread\0",
    b"Program path\0",
    b"Write through the gateway and a view\0",
    b"Address maps\0",
    b"Type a key\0",
    b"Hook console output\0",
    b"Hook console input\0",
    b"Hook console input and ask\0",
    b"Ask twice\0",
    b"Create a report file\0",
    b"Probe an ungranted file\0",
];

/// Supplies one menu line while the HEM gateway call is suspended.
unsafe extern "C" fn menu_line(index: i32, data: u32) -> u32 {
    if data != MENU_CALLBACK_DATA {
        return 0;
    }
    let Ok(index) = usize::try_from(index) else {
        return 0;
    };
    if index == 0 && NESTED_GATE_ONCE.load(Ordering::SeqCst) != 0 {
        NESTED_GATE_ONCE.store(0, Ordering::SeqCst);
        let mut nested = Packet::new(GET_DATA, 832);
        if nested.call() < 0 {
            return 0;
        }
    }
    MENU_ITEMS
        .get(index)
        .map_or(0, |item| address(item.as_ptr()))
}

unsafe extern "C" fn unload() -> i32 {
    OK
}

/// Called by the host once, with the host information it keeps.
///
/// # Safety
///
/// `info` points to the 296-byte host information.
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub unsafe extern "C" fn Hem_Load(info: *mut u8) -> i32 {
    if info.is_null() {
        return ERROR;
    }
    // SAFETY: the caller passes the host information.
    unsafe {
        if info.cast::<u32>().read_unaligned() < 296 {
            return ERROR;
        }
        HOST_VERSION.store(
            info.add(4).cast::<u32>().read_unaligned(),
            Ordering::Relaxed,
        );
        GATE.store(
            info.add(8).cast::<u32>().read_unaligned(),
            Ordering::Relaxed,
        );
        HANDLE.store(
            info.add(12).cast::<i32>().read_unaligned(),
            Ordering::Relaxed,
        );
        // A volatile read, so that the compiler keeps the marker's test.
        let peer_only = std::ptr::read_volatile(&raw const PEER_ONLY_MARKER[13]) == b'1';
        info.add(276).cast::<u32>().write_unaligned(if peer_only {
            address(&raw const PEER_REGISTRATION)
        } else {
            address(&raw const REGISTRATION)
        });
    }
    OK
}
