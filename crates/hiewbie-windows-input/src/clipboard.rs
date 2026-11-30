//! Read bounded Unicode text from the current Windows window station.

use std::{mem::size_of, ptr};

use windows_sys::Win32::{
    Foundation::HGLOBAL,
    System::{
        DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard},
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
    },
};

// Standard Win32 clipboard format defined by WinUser.h.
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
