//! The mounted filesystems that a file list can offer as roots. Nothing here
//! opens a device or a mounted filesystem.

use std::ffi::OsString;
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::ptr;

use crate::Mount;

#[cfg(target_os = "macos")]
type BufferSize = libc::c_int;
#[cfg(target_os = "freebsd")]
type BufferSize = libc::c_long;

/// Read at most `limit` entries of the kernel mount table.
pub fn mounts(limit: usize) -> io::Result<Vec<Mount>> {
    // SAFETY: A null buffer asks only for the number of mounted filesystems.
    let count = unsafe { libc::getfsstat(ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    let count = usize::try_from(count).map_err(|_| io::Error::last_os_error())?;
    // A filesystem mounted between the calls must not overflow the buffer.
    let capacity = count.saturating_add(8).min(limit);
    let bytes = capacity
        .checked_mul(size_of::<libc::statfs>())
        .and_then(|bytes| BufferSize::try_from(bytes).ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "mount table is too large"))?;
    let mut table: Vec<libc::statfs> = Vec::with_capacity(capacity);
    // SAFETY: The buffer has room for `capacity` records, `bytes` states that
    // size, and getfsstat writes whole records up to it.
    let written = unsafe { libc::getfsstat(table.as_mut_ptr(), bytes, libc::MNT_NOWAIT) };
    let written = usize::try_from(written).map_err(|_| io::Error::last_os_error())?;
    // SAFETY: getfsstat initialized the first `written` records, and never
    // more than the buffer holds.
    unsafe { table.set_len(written.min(capacity)) };
    Ok(table
        .iter()
        .map(|entry| Mount {
            path: text(&entry.f_mntonname),
            file_system: text(&entry.f_fstypename),
            hidden: hidden(entry),
        })
        .collect())
}

/// Finder hides the filesystems that macOS marks as no path to user data.
#[cfg(target_os = "macos")]
fn hidden(entry: &libc::statfs) -> bool {
    entry.f_flags & libc::MNT_DONTBROWSE as u32 != 0
}

/// df(1) leaves out the filesystems mounted with the ignore option.
#[cfg(target_os = "freebsd")]
fn hidden(entry: &libc::statfs) -> bool {
    entry.f_flags & libc::MNT_IGNORE != 0
}

fn text(field: &[libc::c_char]) -> OsString {
    let bytes = field
        .iter()
        .map(|&byte| byte as u8)
        .take_while(|&byte| byte != 0)
        .collect();
    OsString::from_vec(bytes)
}
