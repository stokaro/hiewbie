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

use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use hiewbie_hem::wire;
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Console::{
    CHAR_INFO, CONSOLE_SCREEN_BUFFER_INFO, CONSOLE_TEXTMODE_BUFFER, COORD,
    CreateConsoleScreenBuffer, GetConsoleScreenBufferInfo, SMALL_RECT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualProtect};

use crate::{memory, program};

const SLOTS: usize = wire::HOOKABLE.len();

/// The index of `WriteConsoleOutputW` in [`wire::HOOKABLE`].
const WRITE_OUTPUT_W: usize = 3;

const _: () = assert!(wire::HOOK_WRITE_OUTPUT_W == 1 << WRITE_OUTPUT_W);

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
