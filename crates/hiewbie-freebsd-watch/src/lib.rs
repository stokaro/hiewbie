//! A read-only, non-consuming watch of one live UFS vnode.

#![cfg(target_os = "freebsd")]

use std::{
    fs::File,
    io,
    mem::MaybeUninit,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    ptr,
};

#[derive(Debug)]
pub struct UfsWatch {
    queue: OwnedFd,
    // The registration refers to this exact open descriptor.
    _file: File,
}

impl UfsWatch {
    pub fn open(file: &File) -> io::Result<Option<Self>> {
        let mut filesystem = MaybeUninit::<libc::statfs>::uninit();
        // SAFETY: The file descriptor is live and the output is writable.
        check(unsafe { libc::fstatfs(file.as_raw_fd(), filesystem.as_mut_ptr()) })?;
        // SAFETY: fstatfs initialized the output on success.
        let filesystem = unsafe { filesystem.assume_init() };
        if filesystem.f_fstypename[..4] != [b'u' as libc::c_char, b'f' as _, b's' as _, 0] {
            return Ok(None);
        }

        let file = file.try_clone()?;
        // SAFETY: kqueue takes no arguments and returns a fresh descriptor.
        let queue = check(unsafe { libc::kqueue() })?;
        // SAFETY: The successful kqueue call transferred ownership to us.
        let queue = unsafe { OwnedFd::from_raw_fd(queue) };
        // SAFETY: The descriptor is live and F_SETFD takes these integer flags.
        check(unsafe { libc::fcntl(queue.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) })?;
        // SAFETY: kevent contains only integers and a nullable user pointer.
        let mut change: libc::kevent = unsafe { std::mem::zeroed() };
        change.ident = file.as_raw_fd() as _;
        change.filter = libc::EVFILT_VNODE;
        change.flags = libc::EV_ADD | libc::EV_CLEAR;
        change.fflags = libc::NOTE_DELETE
            | libc::NOTE_WRITE
            | libc::NOTE_EXTEND
            | libc::NOTE_ATTRIB
            | libc::NOTE_LINK
            | libc::NOTE_RENAME
            | libc::NOTE_REVOKE;
        // SAFETY: Both descriptors are live, change is initialized, and no
        // event output or timeout is requested. The file is kept with the queue.
        check(unsafe {
            libc::kevent(
                queue.as_raw_fd(),
                &change,
                1,
                ptr::null_mut(),
                0,
                ptr::null(),
            )
        })?;
        Ok(Some(Self { queue, _file: file }))
    }

    pub fn has_change(&self) -> io::Result<bool> {
        let mut queue = libc::pollfd {
            fd: self.queue.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: The single pollfd is writable, and the queue remains live.
        // poll leaves the notification queued for all subsequent checks.
        let ready = check(unsafe { libc::poll(&mut queue, 1, 0) })?;
        Ok(ready != 0)
    }
}

fn check(result: libc::c_int) -> io::Result<libc::c_int> {
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}
