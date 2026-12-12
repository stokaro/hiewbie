//! Checked access to the memory a module points at.
//!
//! A module passes addresses in its packets. Each access first asks Windows
//! whether the whole range is committed and accessible, so a wrong address
//! becomes an error result for the module instead of a fault in the helper.

use std::ffi::c_void;
use std::mem::size_of;

use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY,
    PAGE_GUARD, PAGE_NOACCESS, PAGE_READWRITE, PAGE_WRITECOPY, VirtualQuery,
};

/// Whether every page of a range allows the access.
fn accessible(address: u32, length: usize, write: bool) -> bool {
    if address == 0 {
        return false;
    }
    let Some(end) = (address as usize).checked_add(length) else {
        return false;
    };
    let mut at = address as usize;
    while at < end {
        let mut region = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: VirtualQuery only reads the address space description and
        // writes one structure of the size passed.
        let filled = unsafe {
            VirtualQuery(
                at as *const c_void,
                &mut region,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if filled == 0 || region.State != MEM_COMMIT {
            return false;
        }
        let protect = region.Protect;
        if protect & (PAGE_NOACCESS | PAGE_GUARD) != 0 || protect == 0 {
            return false;
        }
        let writable =
            PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
        if write && protect & writable == 0 {
            return false;
        }
        let Some(next) = (region.BaseAddress as usize).checked_add(region.RegionSize) else {
            return true;
        };
        if next <= at {
            return false;
        }
        at = next;
    }
    true
}

pub fn readable(address: u32, length: usize) -> bool {
    length == 0 || accessible(address, length, false)
}

pub fn writable(address: u32, length: usize) -> bool {
    length == 0 || accessible(address, length, true)
}

/// Copies bytes out of the module.
pub fn read(address: u32, length: usize) -> Option<Vec<u8>> {
    if !readable(address, length) {
        return None;
    }
    let mut bytes = vec![0; length];
    if length > 0 {
        // SAFETY: the whole source range is committed and readable, and the
        // destination is a separate allocation of the same length.
        unsafe {
            std::ptr::copy_nonoverlapping(address as *const u8, bytes.as_mut_ptr(), length);
        }
    }
    Some(bytes)
}

/// Copies bytes into the module.
pub fn write(address: u32, bytes: &[u8]) -> bool {
    if !writable(address, bytes.len()) {
        return false;
    }
    if !bytes.is_empty() {
        // SAFETY: the whole destination range is committed and writable, and
        // the source is a separate allocation.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), address as *mut u8, bytes.len());
        }
    }
    true
}

/// Reads a zero-terminated string of at most `limit` bytes. A null pointer
/// reads as an empty string.
pub fn c_string(address: u32, limit: usize) -> Option<Vec<u8>> {
    if address == 0 {
        return Some(Vec::new());
    }
    let mut text = Vec::new();
    let mut at = address;
    while text.len() < limit {
        // Read up to the end of the page so that a short string at the end
        // of a region is still readable.
        let page = 4096 - (at as usize % 4096);
        let length = page.min(limit - text.len());
        let chunk = read(at, length)?;
        if let Some(end) = chunk.iter().position(|&byte| byte == 0) {
            text.extend_from_slice(&chunk[..end]);
            return Some(text);
        }
        text.extend_from_slice(&chunk);
        at = at.checked_add(length as u32)?;
    }
    Some(text)
}

/// Reads a little-endian `u32` from the module.
pub fn u32_at(address: u32) -> Option<u32> {
    let bytes = read(address, 4)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}
