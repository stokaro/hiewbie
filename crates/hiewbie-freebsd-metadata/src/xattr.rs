//! FreeBSD `user` extended attributes, with bounded caller-provided buffers.

use libc::EXTATTR_NAMESPACE_USER;
use std::{
    ffi::{CString, OsStr},
    io,
    os::{
        fd::{AsRawFd, BorrowedFd},
        unix::ffi::OsStrExt,
    },
    ptr,
};

fn count(value: isize) -> io::Result<usize> {
    usize::try_from(value).map_err(|_| io::Error::last_os_error())
}

pub fn list_size(fd: BorrowedFd<'_>) -> io::Result<usize> {
    // SAFETY: The descriptor is valid and null requests only the length.
    count(unsafe {
        libc::extattr_list_fd(fd.as_raw_fd(), EXTATTR_NAMESPACE_USER, ptr::null_mut(), 0)
    })
}

/// Read names and translate FreeBSD length prefixes to trailing NULs.
pub fn list(fd: BorrowedFd<'_>, buffer: &mut [u8]) -> io::Result<usize> {
    // SAFETY: The buffer is writable for the supplied length.
    let len = count(unsafe {
        libc::extattr_list_fd(
            fd.as_raw_fd(),
            EXTATTR_NAMESPACE_USER,
            buffer.as_mut_ptr().cast(),
            buffer.len(),
        )
    })?;
    let names = buffer.get_mut(..len).ok_or_else(invalid_names)?;
    let mut offset = 0;
    while offset < names.len() {
        let width = usize::from(names[offset]);
        let end = offset + 1 + width;
        if width == 0 || end > names.len() || names[offset + 1..end].contains(&0) {
            return Err(invalid_names());
        }
        names.copy_within(offset + 1..end, offset);
        names[end - 1] = 0;
        offset = end;
    }
    Ok(len)
}

fn invalid_names() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid FreeBSD extended attribute list",
    )
}

pub fn get_size(fd: BorrowedFd<'_>, name: &OsStr) -> io::Result<usize> {
    let name = CString::new(name.as_bytes())?;
    // SAFETY: The descriptor and name are valid. Null requests the length.
    count(unsafe {
        libc::extattr_get_fd(
            fd.as_raw_fd(),
            EXTATTR_NAMESPACE_USER,
            name.as_ptr(),
            ptr::null_mut(),
            0,
        )
    })
}

pub fn get(fd: BorrowedFd<'_>, name: &OsStr, buffer: &mut [u8]) -> io::Result<usize> {
    let name = CString::new(name.as_bytes())?;
    // SAFETY: The descriptor and name are valid, and the buffer is writable.
    count(unsafe {
        libc::extattr_get_fd(
            fd.as_raw_fd(),
            EXTATTR_NAMESPACE_USER,
            name.as_ptr(),
            buffer.as_mut_ptr().cast(),
            buffer.len(),
        )
    })
}

pub fn set(fd: BorrowedFd<'_>, name: &OsStr, value: &[u8]) -> io::Result<()> {
    let name = CString::new(name.as_bytes())?;
    // SAFETY: All addresses are valid for the duration of the call.
    let written = count(unsafe {
        libc::extattr_set_fd(
            fd.as_raw_fd(),
            EXTATTR_NAMESPACE_USER,
            name.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
        )
    })?;
    if written != value.len() {
        return Err(io::Error::new(
            io::ErrorKind::WriteZero,
            "extended attribute write was incomplete",
        ));
    }
    Ok(())
}

pub fn remove(fd: BorrowedFd<'_>, name: &OsStr) -> io::Result<()> {
    let name = CString::new(name.as_bytes())?;
    // SAFETY: The descriptor and name remain valid for the call.
    if unsafe { libc::extattr_delete_fd(fd.as_raw_fd(), EXTATTR_NAMESPACE_USER, name.as_ptr()) }
        != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
