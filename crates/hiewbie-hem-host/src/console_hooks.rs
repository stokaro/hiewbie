//! Import slots of console functions in HIEW's layout.
//!
//! CURSOR and KBD_CYR change HIEW's screens and keys by replacing an import of
//! the program that loaded them: `GetModuleHandleA(NULL)` gives the program,
//! the first descriptor of its import directory names `KERNEL32.DLL`, and the
//! module writes the address of its own function into the slot that holds
//! `WriteConsoleOutputW` or `ReadConsoleInputA`. They do not read anything else
//! of HIEW. The helper's own import table follows whatever order the linker
//! chose and sits in read-only memory, so before it loads a module the helper
//! points its import directory at a table of its own: one descriptor for
//! `KERNEL32.DLL` whose slots, in writable memory, hold the addresses of the
//! functions in [`wire::HOOKABLE`]. The helper's own imports are already
//! bound and do not change. A slot that a module replaced is a hook: the
//! editor keeps such a module loaded and passes its screens or keys through
//! the slot, as HIEW calls through its imports.
//!
//! KBD_CYR's hook reads the key through the module's own import of
//! `ReadConsoleInputA` and translates it. The helper points that import of
//! each module image at [`fed_read_input_a`], which gives the hook the key the
//! editor passed, and calls Windows when no key waits, so a module that reads
//! the console by itself still does.

use std::cell::{Cell, UnsafeCell};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use hiewbie_hem::wire::{self, KeyRecord};
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Globalization::{CP_OEMCP, MultiByteToWideChar, WideCharToMultiByte};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Console::{
    CHAR_INFO, CONSOLE_SCREEN_BUFFER_INFO, CONSOLE_TEXTMODE_BUFFER, COORD,
    CreateConsoleScreenBuffer, GetConsoleCP, GetConsoleScreenBufferInfo, GetStdHandle,
    INPUT_RECORD, INPUT_RECORD_0, KEY_EVENT, KEY_EVENT_RECORD, KEY_EVENT_RECORD_0,
    ReadConsoleInputA, SMALL_RECT, STD_INPUT_HANDLE,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualProtect};

use crate::{memory, program};

const SLOTS: usize = wire::HOOKABLE.len();

/// The index of `ReadConsoleInputA` in [`wire::HOOKABLE`].
const READ_INPUT_A: usize = 0;

/// The index of `WriteConsoleOutputW` in [`wire::HOOKABLE`].
const WRITE_OUTPUT_W: usize = 3;

const _: () = assert!(wire::HOOK_READ_INPUT_A == 1 << READ_INPUT_A);
const _: () = assert!(wire::HOOK_WRITE_OUTPUT_W == 1 << WRITE_OUTPUT_W);

type ReadInput = unsafe extern "system" fn(HANDLE, *mut INPUT_RECORD, u32, *mut u32) -> i32;

thread_local! {
    /// The key that the next read through a module's import of
    /// `ReadConsoleInputA` gives, on the thread that passes it.
    static FED: Cell<Option<INPUT_RECORD>> = const { Cell::new(None) };
    /// Whether a read took the key.
    static TAKEN: Cell<bool> = const { Cell::new(false) };
}

/// How many imports of `ReadConsoleInputA` the helper pointed at
/// [`fed_read_input_a`].
static FED_IMPORTS: AtomicUsize = AtomicUsize::new(0);

/// An import directory with one descriptor, laid out as the PE format
/// describes it. Every reference inside is relative to the helper's image,
/// which contains the table.
#[repr(C)]
struct Table {
    /// The descriptor and the zero descriptor that ends the directory. Each
    /// holds the lookup table, a time stamp, a forwarder chain, the DLL name
    /// and the address slots.
    descriptors: [[u32; 5]; 2],
    /// References to the hint and name entries, and a zero.
    lookup: [u32; SLOTS + 1],
    /// The address slots, and a zero.
    slots: [u32; SLOTS + 1],
    /// A hint of zero and a zero-terminated name, for each slot.
    names: [[u8; 32]; SLOTS],
    dll: [u8; 16],
}

struct Shared(UnsafeCell<Table>);

// SAFETY: the table is written once, before any module loads; afterward only
// modules write slots, and the helper reads them on the thread that calls
// into the modules.
unsafe impl Sync for Shared {}

static TABLE: Shared = Shared(UnsafeCell::new(Table {
    descriptors: [[0; 5]; 2],
    lookup: [0; SLOTS + 1],
    slots: [0; SLOTS + 1],
    names: [[0; 32]; SLOTS],
    dll: [0; 16],
}));

/// The addresses the slots held when the table was installed.
static ORIGINAL: OnceLock<[u32; SLOTS]> = OnceLock::new();

type WriteOutput =
    unsafe extern "system" fn(HANDLE, *const CHAR_INFO, COORD, COORD, *mut SMALL_RECT) -> i32;

/// Points the helper's import directory at the table. Returns why it could
/// not, which leaves modules that look for these slots without them.
pub fn install() -> Result<(), String> {
    // SAFETY: a null name asks for the handle of this process's image.
    let base = unsafe { GetModuleHandleW(std::ptr::null()) } as usize as u32;
    let header = memory::u32_at(base.checked_add(0x3C).ok_or("no image")?)
        .and_then(|offset| base.checked_add(offset))
        .ok_or("the helper has no PE header")?;
    // The file header follows the signature; a module checks that the image
    // is for a 32-bit machine (100h) and that the reserved flag 40h is clear.
    let characteristics = memory::read(header + 22, 2).ok_or("the helper has no PE header")?;
    let characteristics = u16::from_le_bytes([characteristics[0], characteristics[1]]);
    if characteristics & 0x100 == 0 || characteristics & 0x40 != 0 {
        return Err(format!(
            "the helper's image flags {characteristics:04X} do not match HIEW's"
        ));
    }
    let table = TABLE.0.get();
    let at = |field: usize| (field as u32).wrapping_sub(base);
    let mut original = [0; SLOTS];
    // SAFETY: nothing else uses the table before it is installed, and this
    // runs once, before any module loads.
    unsafe {
        let table = &mut *table;
        for (index, name) in wire::HOOKABLE.iter().enumerate() {
            let entry = &mut table.names[index];
            entry[2..2 + name.len()].copy_from_slice(name.as_bytes());
            table.lookup[index] = at(entry.as_ptr() as usize);
            let address =
                std::ffi::CString::new(*name).map_or(0, |name| program::system_function(&name));
            table.slots[index] = address;
            original[index] = address;
        }
        table.dll[..12].copy_from_slice(b"KERNEL32.DLL");
        table.descriptors[0] = [
            at(table.lookup.as_ptr() as usize),
            0,
            0,
            at(table.dll.as_ptr() as usize),
            at(table.slots.as_ptr() as usize),
        ];
    }
    // The import directory is the second data directory of the PE32
    // optional header, which starts 24 bytes into the header.
    let directory = header + 24 + 96 + 8;
    let value = [
        at(table as usize).to_le_bytes(),
        (size_of::<[[u32; 5]; 2]>() as u32).to_le_bytes(),
    ]
    .concat();
    if !write_protected(directory, &value) {
        return Err("the helper could not change its import directory".into());
    }
    let _ = ORIGINAL.set(original);
    Ok(())
}

/// Writes bytes into a page that the loader made read-only.
fn write_protected(address: u32, bytes: &[u8]) -> bool {
    let pointer = address as usize as *const c_void;
    let mut previous: PAGE_PROTECTION_FLAGS = 0;
    // SAFETY: the address lies in the helper's own headers; the call only
    // changes the protection of their page.
    if unsafe { VirtualProtect(pointer, bytes.len(), PAGE_READWRITE, &mut previous) } == 0 {
        return false;
    }
    let written = memory::write(address, bytes);
    let mut ignored: PAGE_PROTECTION_FLAGS = 0;
    // SAFETY: restores the protection the page had.
    unsafe { VirtualProtect(pointer, bytes.len(), previous, &mut ignored) };
    written
}

/// The current value of a slot.
fn slot(index: usize) -> u32 {
    // SAFETY: a module may have written the slot; reading a u32 from the
    // table is always valid.
    unsafe { std::ptr::read_volatile(&raw const (*TABLE.0.get()).slots[index]) }
}

/// The mask of the slots that a module replaced, in the bit order of
/// [`wire::HOOKABLE`].
pub fn hooks() -> u32 {
    let Some(original) = ORIGINAL.get() else {
        return 0;
    };
    (0..SLOTS)
        .filter(|&index| original[index] != 0 && slot(index) != original[index])
        .fold(0, |mask, index| mask | 1 << index)
}

/// Writes a screen through the `WriteConsoleOutputW` slot to the window of
/// the console the helper shares with the editor, as HIEW writes its
/// screens, or to a new screen buffer that is never shown. The module may
/// change the cells before it calls Windows; they stay changed. Returns
/// whether the write succeeded.
pub fn write_screen(columns: u16, rows: u16, hidden: bool, cells: &mut [u32]) -> bool {
    let function = slot(WRITE_OUTPUT_W);
    let (Ok(width), Ok(height)) = (i16::try_from(columns), i16::try_from(rows)) else {
        return false;
    };
    if function == 0
        || width == 0
        || height == 0
        || cells.len() != usize::from(columns) * usize::from(rows)
    {
        return false;
    }
    let name: Vec<u16> = "CONOUT$\0".encode_utf16().collect();
    // SAFETY: the name is zero-terminated; the handle is closed below. A
    // new screen buffer stays inactive and ends with its handle.
    let output = unsafe {
        if hidden {
            CreateConsoleScreenBuffer(
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                CONSOLE_TEXTMODE_BUFFER,
                null(),
            )
        } else {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null_mut(),
                OPEN_EXISTING,
                0,
                null_mut(),
            )
        }
    };
    if output == INVALID_HANDLE_VALUE {
        return false;
    }
    // SAFETY: an all-zero structure is valid; the call fills it.
    let mut info: CONSOLE_SCREEN_BUFFER_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is open and the structure is writable.
    let written = if unsafe { GetConsoleScreenBufferInfo(output, &mut info) } == 0 {
        false
    } else {
        let left = info.srWindow.Left;
        let top = info.srWindow.Top;
        let mut region = SMALL_RECT {
            Left: left,
            Top: top,
            Right: left.saturating_add(width - 1),
            Bottom: top.saturating_add(height - 1),
        };
        // SAFETY: the slot holds Windows' function or the module's
        // replacement, which takes the same arguments. CHAR_INFO is the
        // character and the attribute, two u16 values, as each cell holds
        // them; the module may write to the buffer.
        unsafe {
            let write: WriteOutput = std::mem::transmute(function as usize);
            write(
                output,
                cells.as_mut_ptr().cast(),
                COORD {
                    X: width,
                    Y: height,
                },
                COORD { X: 0, Y: 0 },
                &mut region,
            ) != 0
        }
    };
    // SAFETY: the handle was opened above.
    unsafe { CloseHandle(output) };
    written
}

/// Points a module image's imports of `ReadConsoleInputA` at
/// [`fed_read_input_a`]. Runs after the module's `DllMain`, which compares
/// the program's slot with the address its own import holds. When the import
/// directory has no such slot, any aligned word of the image that holds the
/// address counts as one; the feeder calls Windows for every read it does not
/// feed, so a word that only looked like a slot changes nothing.
pub fn redirect_reads(base: u32, end: u32) -> usize {
    let system = program::system_function(c"ReadConsoleInputA");
    let replacement = fed_read_input_a as ReadInput as usize as u32;
    if system == 0 {
        return 0;
    }
    let mut changed = program::import_slots(base, end)
        .unwrap_or_default()
        .into_iter()
        .filter(|&slot| memory::u32_at(slot) == Some(system) && program::replace(slot, replacement))
        .count();
    if changed == 0 {
        // A packed module, such as KBD_CYR under PECompact, fills address
        // slots of its own as it unpacks, outside the import directory.
        let end = end.min(base.saturating_add(MAX_SCANNED));
        let mut page = base;
        while page < end {
            let length = (end - page).min(PAGE) as usize;
            let bytes = memory::read(page, length).unwrap_or_default();
            for (index, value) in bytes.as_chunks::<4>().0.iter().enumerate() {
                let slot = page + index as u32 * 4;
                if u32::from_le_bytes(*value) == system && program::replace(slot, replacement) {
                    changed += 1;
                }
            }
            page = page.saturating_add(PAGE);
        }
    }
    FED_IMPORTS.fetch_add(changed, Ordering::SeqCst);
    changed
}

/// The page size of 32-bit Windows, by which the helper scans an image.
const PAGE: u32 = 4096;

/// The most bytes of one image the helper scans for address slots.
const MAX_SCANNED: u32 = 64 << 20;

/// `ReadConsoleInputA` as a module sees it through its own import: the key
/// the editor passed, or else what Windows reads.
unsafe extern "system" fn fed_read_input_a(
    input: HANDLE,
    buffer: *mut INPUT_RECORD,
    length: u32,
    read: *mut u32,
) -> i32 {
    if length > 0
        && !buffer.is_null()
        && let Some(record) = FED.with(Cell::take)
    {
        TAKEN.with(|taken| taken.set(true));
        // SAFETY: the caller gives a buffer of `length` records and, as
        // Windows requires, a place for the count.
        unsafe {
            buffer.write(record);
            if !read.is_null() {
                read.write(1);
            }
        }
        return 1;
    }
    // SAFETY: the arguments are the caller's, as Windows takes them.
    unsafe { ReadConsoleInputA(input, buffer, length, read) }
}

/// Converts a UTF-16 character to the console's input code page, as
/// `ReadConsoleInputA` does, or back. Zero stays zero.
fn to_byte(code_page: u32, unit: u16) -> u8 {
    if unit == 0 {
        return 0;
    }
    let mut byte = 0_u8;
    // SAFETY: one unit in, room for one byte out.
    let written =
        unsafe { WideCharToMultiByte(code_page, 0, &unit, 1, &mut byte, 1, null(), null_mut()) };
    if written == 1 { byte } else { b'?' }
}

fn to_unit(code_page: u32, byte: u8) -> u16 {
    if byte == 0 {
        return 0;
    }
    let mut unit = 0_u16;
    // SAFETY: one byte in, room for one unit out.
    let written = unsafe { MultiByteToWideChar(code_page, 0, &byte, 1, &mut unit, 1) };
    if written == 1 { unit } else { u16::from(byte) }
}

/// Passes a key through the `ReadConsoleInputA` slot, as HIEW reads each
/// key, and returns the key the module left with the byte of its character.
/// None when no module hooked the slot, when the module did not read the key
/// through its import, or when it returned no key event.
pub fn pass_key(key: KeyRecord) -> Result<(Option<KeyRecord>, u8), &'static str> {
    let function = slot(READ_INPUT_A);
    let original = ORIGINAL.get().map_or(0, |original| original[READ_INPUT_A]);
    if function == 0 || function == original {
        return Err("no module hooked ReadConsoleInputA");
    }
    if FED_IMPORTS.load(Ordering::SeqCst) == 0 {
        return Err(
            "the module does not import ReadConsoleInputA, so the helper cannot give it keys",
        );
    }
    // SAFETY: plain query of the shared console.
    let code_page = match unsafe { GetConsoleCP() } {
        0 => CP_OEMCP,
        code_page => code_page,
    };
    let byte = to_byte(code_page, key.unit);
    let record = INPUT_RECORD {
        EventType: KEY_EVENT as u16,
        Event: INPUT_RECORD_0 {
            KeyEvent: KEY_EVENT_RECORD {
                bKeyDown: i32::from(key.pressed),
                wRepeatCount: key.repeat,
                wVirtualKeyCode: key.virtual_key,
                wVirtualScanCode: key.scan_code,
                // The whole unit, so the byte above the character is zero,
                // as Windows leaves it.
                uChar: KEY_EVENT_RECORD_0 {
                    UnicodeChar: u16::from(byte),
                },
                dwControlKeyState: key.control,
            },
        },
    };
    FED.with(|fed| fed.set(Some(record)));
    TAKEN.with(|taken| taken.set(false));
    // SAFETY: an all-zero record is valid; the module fills it.
    let mut out: INPUT_RECORD = unsafe { std::mem::zeroed() };
    let mut count = 0_u32;
    // SAFETY: the slot holds the module's replacement of ReadConsoleInputA,
    // which takes the same arguments. HIEW passes its console input.
    let ok = unsafe {
        let read: ReadInput = std::mem::transmute(function as usize);
        read(GetStdHandle(STD_INPUT_HANDLE), &mut out, 1, &mut count)
    };
    FED.with(|fed| fed.set(None));
    if !TAKEN.with(Cell::get) {
        return Err("the module read the console without its import of ReadConsoleInputA");
    }
    if ok == 0 || count == 0 || u32::from(out.EventType) != KEY_EVENT {
        return Ok((None, 0));
    }
    // SAFETY: the event type names the key record.
    let event = unsafe { out.Event.KeyEvent };
    // SAFETY: a byte of the union, as ReadConsoleInputA gives it.
    let left = unsafe { event.uChar.AsciiChar } as u8;
    // A key the module did not change keeps the character the editor read,
    // which the code page may not hold.
    let unit = if left == byte {
        key.unit
    } else {
        to_unit(code_page, left)
    };
    Ok((
        Some(KeyRecord {
            pressed: event.bKeyDown != 0,
            repeat: event.wRepeatCount,
            virtual_key: event.wVirtualKeyCode,
            scan_code: event.wVirtualScanCode,
            unit,
            control: event.dwControlKeyState,
        }),
        left,
    ))
}
