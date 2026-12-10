//! A read-only watch of one open vnode, used to refuse a save whose source
//! changed after its final check.

#![cfg(target_os = "macos")]

use std::{
    fs::File,
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    ptr,
};

#[derive(Debug)]
pub struct VnodeWatch {
    queue: OwnedFd,
    // The registration refers to this exact open descriptor.
    _file: File,
}

impl VnodeWatch {
    /// `RENAME_SWAP` reports `NOTE_DELETE` on APFS, so deletion and rename are
    /// registered but not treated as changes; callers check identities.
    const CHANGES: u32 = libc::NOTE_WRITE
        | libc::NOTE_EXTEND
        | libc::NOTE_ATTRIB
        | libc::NOTE_LINK
        | libc::NOTE_REVOKE;

    pub fn arm(source: &File) -> io::Result<Self> {
        let file = source.try_clone()?;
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
        change.fflags = Self::CHANGES | libc::NOTE_DELETE | libc::NOTE_RENAME;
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
        Ok(Self { queue, _file: file })
    }

    /// Whether a write, extension, attribute, link, or revoke event arrived.
    pub fn changed(&self) -> io::Result<bool> {
        // SAFETY: kevent contains only integers and a nullable user pointer.
        let mut event: libc::kevent = unsafe { std::mem::zeroed() };
        let poll = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: The queue is live, event is writable for one record, and the
        // zero timeout makes this a poll. EV_CLEAR coalesces all flags for the
        // single registration into one record.
        let count = check(unsafe {
            libc::kevent(self.queue.as_raw_fd(), ptr::null(), 0, &mut event, 1, &poll)
        })?;
        Ok(count > 0 && (event.flags & libc::EV_ERROR != 0 || event.fflags & Self::CHANGES != 0))
    }
}

fn check(result: libc::c_int) -> io::Result<libc::c_int> {
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write, os::unix::fs::PermissionsExt};

    #[test]
    fn writes_and_attribute_changes_are_reported_but_rename_is_not() {
        let directory = tempfile_dir();
        let path = directory.join("source");
        fs::write(&path, b"original").unwrap();
        let file = File::open(&path).unwrap();
        let watch = VnodeWatch::arm(&file).unwrap();
        fs::rename(&path, directory.join("moved")).unwrap();
        assert!(!watch.changed().unwrap());
        fs::OpenOptions::new()
            .write(true)
            .open(directory.join("moved"))
            .unwrap()
            .write_all(b"O")
            .unwrap();
        assert!(watch.changed().unwrap());
        assert!(!watch.changed().unwrap());
        fs::set_permissions(directory.join("moved"), fs::Permissions::from_mode(0o600)).unwrap();
        assert!(watch.changed().unwrap());
        fs::remove_dir_all(directory).unwrap();
    }

    fn tempfile_dir() -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("hiewbie-macos-watch-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }
}
