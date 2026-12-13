//! The program a module runs in.
//!
//! In HIEW a module runs in `hiew32.exe`, and `GetModuleFileName(NULL)` names
//! HIEW. Elevate passes that path to `ShellExecuteEx` with the `runas` verb to
//! start HIEW again as administrator. In the helper the same call would name
//! `hiewbie-hem-host.exe`. After loading a module, the helper points the
//! module's imports of `GetModuleFileNameA` and `GetModuleFileNameW` at the
//! functions below. For a null handle, or the helper's own handle, they name
//! the editor; for any other handle they call Windows. Only the module's own
//! imports change: the DLLs it loads, such as a Python runtime, still see the
//! helper.

use std::ffi::c_void;
use std::ptr::null;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{
    ERROR_INSUFFICIENT_BUFFER, ERROR_NOACCESS, HMODULE, SetLastError,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleFileNameA, GetModuleFileNameW, GetModuleHandleW, GetProcAddress,
};
use windows_sys::Win32::System::Memory::{PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualProtect};

use crate::memory;

/// The editor's path without a terminating zero.
struct Editor {
    wide: Vec<u16>,
    ansi: Vec<u8>,
}

static EDITOR: OnceLock<Editor> = OnceLock::new();

type FileNameA = unsafe extern "system" fn(HMODULE, *mut u8, u32) -> u32;
type FileNameW = unsafe extern "system" fn(HMODULE, *mut u16, u32) -> u32;

/// The most import descriptors of one image the helper examines.
const MAX_DESCRIPTORS: u32 = 4096;

/// The most address slots of one descriptor the helper examines.
const MAX_SLOTS: u32 = 65_536;

/// Remembers the editor's path, in UTF-16 and in the ANSI code page.
pub fn set_editor(wide: Vec<u16>, ansi: Vec<u8>) {
    let _ = EDITOR.set(Editor { wide, ansi });
}

/// Points the image's imports of the two functions at the helper's. Returns
/// how many address slots changed. Without an editor path nothing changes.
pub fn redirect(base: u32, end: u32) -> usize {
    if EDITOR.get().is_none() {
        return 0;
    }
    let targets = [
        (
            system_function(c"GetModuleFileNameA"),
            module_file_name_a as FileNameA as usize as u32,
        ),
        (
            system_function(c"GetModuleFileNameW"),
            module_file_name_w as FileNameW as usize as u32,
        ),
    ];
    let Some(slots) = import_slots(base, end) else {
        return 0;
    };
    let mut changed = 0;
    for slot in slots {
        let Some(value) = memory::u32_at(slot) else {
            continue;
        };
        let target = targets
            .iter()
            .find(|(system, _)| *system != 0 && *system == value);
        if let Some(&(_, replacement)) = target
            && replace(slot, replacement)
        {
            changed += 1;
        }
    }
    changed
}

/// The address the loader writes into an import of `name` from kernel32.dll.
/// The function may live in another DLL, such as KernelBase.dll, which the
/// loader follows as `GetProcAddress` does.
pub fn system_function(name: &std::ffi::CStr) -> u32 {
    let kernel: Vec<u16> = "kernel32.dll\0".encode_utf16().collect();
    // SAFETY: the name is zero-terminated; kernel32.dll is in every process.
    let module = unsafe { GetModuleHandleW(kernel.as_ptr()) };
    if module.is_null() {
        return 0;
    }
    // SAFETY: the name is zero-terminated and the module is loaded.
    unsafe { GetProcAddress(module, name.as_ptr().cast()) }
        .map_or(0, |function| function as usize as u32)
}

/// The import address slots of a loaded PE32 image, each inside the image.
pub(crate) fn import_slots(base: u32, end: u32) -> Option<Vec<u32>> {
    let inside = |address: u32, length: u32| {
        address >= base && address.checked_add(length).is_some_and(|last| last <= end)
    };
    let nt = base.checked_add(memory::u32_at(base.checked_add(0x3C)?)?)?;
    // The optional header follows the 4-byte signature and the 20-byte file
    // header. A PE32 header has magic 10Bh and its data directories at
    // offset 96; the import directory is the second.
    let optional = nt.checked_add(24)?;
    if memory::read(optional, 2)? != [0x0B, 0x01] {
        return None;
    }
    let directory = memory::u32_at(optional.checked_add(96 + 8)?)?;
    if directory == 0 {
        return Some(Vec::new());
    }
    let mut slots = Vec::new();
    for index in 0..MAX_DESCRIPTORS {
        // Each descriptor holds five u32 values; the fourth names the DLL and
        // the fifth points at its address slots.
        let descriptor = base
            .checked_add(directory)?
            .checked_add(index.checked_mul(20)?)?;
        if !inside(descriptor, 20) {
            break;
        }
        let bytes = memory::read(descriptor, 20)?;
        if bytes.iter().all(|&byte| byte == 0) {
            break;
        }
        let first = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        if first == 0 {
            continue;
        }
        for number in 0..MAX_SLOTS {
            let slot = base
                .checked_add(first)?
                .checked_add(number.checked_mul(4)?)?;
            if !inside(slot, 4) || memory::u32_at(slot)? == 0 {
                break;
            }
            slots.push(slot);
        }
    }
    Some(slots)
}

/// Writes one address slot, which the loader may have made read-only.
pub(crate) fn replace(slot: u32, value: u32) -> bool {
    let address = slot as usize as *const c_void;
    let mut previous: PAGE_PROTECTION_FLAGS = 0;
    // SAFETY: the slot lies in the module image; the call only changes the
    // protection of its page.
    if unsafe { VirtualProtect(address, 4, PAGE_READWRITE, &mut previous) } == 0 {
        return false;
    }
    let written = memory::write(slot, &value.to_le_bytes());
    let mut ignored: PAGE_PROTECTION_FLAGS = 0;
    // SAFETY: restores the protection the page had.
    unsafe { VirtualProtect(address, 4, previous, &mut ignored) };
    written
}

/// Whether a handle names the program: null, or the helper's own image.
fn names_program(module: HMODULE) -> bool {
    // SAFETY: a null name asks for the handle of this process's image.
    module.is_null() || module == unsafe { GetModuleHandleW(null()) }
}

/// Copies a path as `GetModuleFileName` does. A buffer too small receives as
/// much as fits with a terminating zero, and the result is its size.
fn copy_path<T: Copy + Default>(path: &[T], buffer: u32, size: u32) -> u32 {
    let unit = size_of::<T>();
    let capacity = size as usize;
    if capacity == 0 {
        // SAFETY: sets this thread's last error.
        unsafe { SetLastError(ERROR_INSUFFICIENT_BUFFER) };
        return 0;
    }
    let length = path.len().min(capacity - 1);
    let mut units = path[..length].to_vec();
    units.push(T::default());
    // SAFETY: `units` holds `units.len()` initialized values of a plain type.
    let bytes =
        unsafe { std::slice::from_raw_parts(units.as_ptr().cast::<u8>(), units.len() * unit) };
    if !memory::write(buffer, bytes) {
        // SAFETY: sets this thread's last error.
        unsafe { SetLastError(ERROR_NOACCESS) };
        return 0;
    }
    if length < path.len() {
        // SAFETY: sets this thread's last error.
        unsafe { SetLastError(ERROR_INSUFFICIENT_BUFFER) };
        size
    } else {
        length as u32
    }
}

unsafe extern "system" fn module_file_name_a(module: HMODULE, buffer: *mut u8, size: u32) -> u32 {
    match EDITOR.get() {
        Some(editor) if names_program(module) => {
            copy_path(&editor.ansi, buffer as usize as u32, size)
        }
        // SAFETY: the module passes what it would pass to Windows.
        _ => unsafe { GetModuleFileNameA(module, buffer, size) },
    }
}

unsafe extern "system" fn module_file_name_w(module: HMODULE, buffer: *mut u16, size: u32) -> u32 {
    match EDITOR.get() {
        Some(editor) if names_program(module) => {
            copy_path(&editor.wide, buffer as usize as u32, size)
        }
        // SAFETY: the module passes what it would pass to Windows.
        _ => unsafe { GetModuleFileNameW(module, buffer, size) },
    }
}
