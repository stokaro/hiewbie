use std::{
    io,
    os::fd::{AsRawFd, BorrowedFd},
};

/// Replace the `st_flags` of an open file, such as `nodump`.
pub fn set_flags(fd: BorrowedFd<'_>, flags: u32) -> io::Result<()> {
    // SAFETY: The borrowed descriptor remains open for the call.
    if unsafe { libc::fchflags(fd.as_raw_fd(), flags.into()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
