//! Checked access to the memory a module points at.
//!
//! A module passes addresses in its packets. Each access first asks Windows
//! whether the whole range is committed and accessible, so a wrong address
//! becomes an error result for the module instead of a fault in the helper.
//!
//! The module and the helper share the process heap, and a module range may
//! reach past its own allocation: [`c_string`] reads to the end of a page. Such
//! a range can include the buffer the helper copies into, so copies allow the
//! two ranges to overlap.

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
    // SAFETY: the whole source range is committed and readable, and the
    // destination holds `length` bytes.
    unsafe { copy_from(address, bytes.as_mut_ptr(), length) };
    Some(bytes)
}

/// Copies `length` bytes from `address` to `destination`; the ranges may
/// overlap.
///
/// # Safety
///
/// The source range must be readable and the destination range writable.
unsafe fn copy_from(address: u32, destination: *mut u8, length: usize) {
    if length > 0 {
        // SAFETY: the caller vouches for both ranges; `copy` allows overlap.
        unsafe { std::ptr::copy(address as usize as *const u8, destination, length) };
    }
}

/// Copies bytes into the module.
pub fn write(address: u32, bytes: &[u8]) -> bool {
    if !writable(address, bytes.len()) {
        return false;
    }
    if !bytes.is_empty() {
        // SAFETY: the whole destination range is committed and writable; the
        // module may point into the helper's heap, so `copy` allows overlap.
        unsafe {
            std::ptr::copy(bytes.as_ptr(), address as usize as *mut u8, bytes.len());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_range_that_overlaps_the_destination_is_copied() {
        // A module string at the start of a heap block, read to the end of
        // the page, can cover the buffer the helper allocates next.
        let mut region: Vec<u8> = (0..64).collect();
        let base = region.as_mut_ptr();
        let source = base.wrapping_add(8) as usize as u32;
        // SAFETY: both ranges lie inside `region`.
        unsafe { copy_from(source, base, 32) };
        assert_eq!(region[..32], (8..40).collect::<Vec<u8>>()[..]);
        assert_eq!(region[32..], (32..64).collect::<Vec<u8>>()[..]);
    }

    #[test]
    fn strings_stop_at_the_terminator_or_the_limit_and_bad_addresses_fail() {
        let text = b"Report\0tail";
        let address = text.as_ptr() as usize as u32;
        assert_eq!(c_string(address, 128).unwrap(), b"Report");
        assert_eq!(c_string(address, 3).unwrap(), b"Rep");
        assert_eq!(c_string(0, 128).unwrap(), b"");
        assert_eq!(read(0, 4), None);
        assert_eq!(read(address, 0), Some(Vec::new()));
    }
}
