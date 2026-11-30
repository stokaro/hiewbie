//! Read or publish text in the current Windows window station.

use std::{io, mem::size_of, ptr};

use windows_sys::Win32::{
    Foundation::{GlobalFree, HGLOBAL, HWND},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
    },
    UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE},
};

// Standard Win32 clipboard format defined by WinUser.h.
const CF_OEMTEXT: u32 = 7;
const CF_UNICODETEXT: u32 = 13;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClipboardError {
    Unavailable,
    NoText,
    InvalidText,
    TooLong,
}

struct Clipboard;

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: The guard is only created after opening this clipboard.
        unsafe { CloseClipboard() };
    }
}

struct LockedText(HGLOBAL);

impl Drop for LockedText {
    fn drop(&mut self) {
        // SAFETY: The guard owns one successful lock of this handle.
        unsafe { GlobalUnlock(self.0) };
    }
}

/// Read at most `limit + 1` UTF-16 code units, including the required NUL.
/// Call only in response to a user request to insert clipboard text.
pub fn read_clipboard_text(limit: usize) -> Result<String, ClipboardError> {
    use ClipboardError::*;

    // SAFETY: A null window is valid when the caller only reads the clipboard.
    if unsafe { OpenClipboard(ptr::null_mut()) } == 0 {
        return Err(Unavailable);
    }
    let _clipboard = Clipboard;

    // SAFETY: The clipboard is open on this thread until the guard drops.
    // CF_UNICODETEXT supplies a global-memory block owned by the clipboard.
    let handle = unsafe { GetClipboardData(CF_UNICODETEXT) };
    if handle.is_null() {
        return Err(NoText);
    }
    // SAFETY: The handle is still live and identifies the clipboard's block.
    let units = unsafe { GlobalSize(handle) } / size_of::<u16>();
    if units == 0 {
        return Err(InvalidText);
    }
    // SAFETY: Locking the live global memory handle pins its address.
    let data = unsafe { GlobalLock(handle) }.cast::<u16>();
    if data.is_null() {
        return Err(Unavailable);
    }
    let _text = LockedText(handle);

    let units = (0..units).map(|offset| {
        // SAFETY: GlobalSize gives the allocation bound. The clipboard remains
        // open and locked while each UTF-16 unit is copied up to the first NUL.
        unsafe { ptr::read_unaligned(data.add(offset)) }
    });
    decode(units, limit)
}

/// Publish a NUL-free OEM text payload, with the clipboard's terminating NUL.
/// Call only after an explicit copy request.
pub fn write_oem_clipboard_text(text: &[u8]) -> io::Result<()> {
    publish_text(CF_OEMTEXT, text, 0)
}

/// Publish a Unicode text payload with CRLF line endings and no embedded NUL.
/// Call only after an explicit copy request.
pub fn write_unicode_clipboard_text(text: &str) -> io::Result<()> {
    publish_text(CF_UNICODETEXT, &text.encode_utf16().collect::<Vec<_>>(), 0)
}

struct ClipboardOwner(HWND);

impl Drop for ClipboardOwner {
    fn drop(&mut self) {
        // SAFETY: The window belongs to this thread and the clipboard is closed.
        unsafe { DestroyWindow(self.0) };
    }
}

struct TransferMemory(HGLOBAL);

impl Drop for TransferMemory {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: The handle was allocated here and remains ours on failure.
            unsafe { GlobalFree(self.0) };
        }
    }
}

fn publish_text<T: Copy + PartialEq>(format: u32, text: &[T], nul: T) -> io::Result<()> {
    let allocation_size = text
        .len()
        .checked_add(1)
        .and_then(|units| units.checked_mul(size_of::<T>()))
        .filter(|_| !text.contains(&nul))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Invalid clipboard text"))?;
    // SAFETY: STATIC is a registered system class. HWND_MESSAGE creates an
    // invisible window owned by this thread; all optional pointers are null.
    let window = unsafe {
        CreateWindowExW(
            0,
            windows_sys::w!("STATIC"),
            ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        )
    };
    if window.is_null() {
        return Err(io::Error::last_os_error());
    }
    let owner = ClipboardOwner(window);

    // SAFETY: The size includes the clipboard format's explicit terminator.
    let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, allocation_size) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut memory = TransferMemory(handle);
    // SAFETY: This handle is live and owned by memory.
    let data = unsafe { GlobalLock(handle) }.cast::<T>();
    if data.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: GlobalAlloc provides alignment for u8/u16, the two callers.
    // The source is disjoint from the live allocation and the allocation
    // has room for exactly text.len() + 1 units.
    unsafe {
        ptr::copy_nonoverlapping(text.as_ptr(), data, text.len());
        data.add(text.len()).write(nul);
        GlobalUnlock(handle);
    }

    // SAFETY: The handle belongs to this thread and outlives the open clipboard.
    if unsafe { OpenClipboard(owner.0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let _clipboard = Clipboard;
    // SAFETY: This thread owns the open clipboard until the guard closes it.
    if unsafe { EmptyClipboard() } == 0 || unsafe { SetClipboardData(format, handle) }.is_null() {
        return Err(io::Error::last_os_error());
    }
    memory.0 = ptr::null_mut(); // Windows now owns the unlocked allocation.
    Ok(())
}

fn decode(units: impl Iterator<Item = u16>, limit: usize) -> Result<String, ClipboardError> {
    use ClipboardError::*;

    let mut text = Vec::new();
    for (offset, unit) in units.take(limit.saturating_add(1)).enumerate() {
        if unit == 0 {
            return String::from_utf16(&text).map_err(|_| InvalidText);
        }
        if offset == limit {
            return Err(TooLong);
        }
        text.push(unit);
    }
    Err(InvalidText)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_bounded_terminated_utf16() {
        use ClipboardError::*;
        for (units, limit, expected) in [
            (&[0, 42][..], 0, Ok(String::new())),
            (&[0xd83d, 0xde00, 0, 255], 2, Ok("😀".into())),
            (&[0xd83d, 0], 1, Err(InvalidText)),
            (&[65], 4, Err(InvalidText)),
            (&[65, 66, 0], 1, Err(TooLong)),
        ] {
            assert_eq!(decode(units.iter().copied(), limit), expected);
        }
    }
}
