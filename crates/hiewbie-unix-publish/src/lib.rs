//! Publication primitives for checked saves: on Linux and macOS an exchange
//! of two directory entries, and on macOS and FreeBSD a read-only watch of one
//! open vnode.
//!
//! The exchange calls the C library's `renameat2` or `renamex_np` rather than
//! a raw system call, so test injectors can interpose it like `rename`.

#![cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]

use std::io;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::{ffi::CString, os::unix::ffi::OsStrExt, path::Path};
#[cfg(any(target_os = "macos", target_os = "freebsd"))]
use std::{
    fs::File,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    ptr,
};

/// Exchange the entries at `from` and `to` in one step.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn exchange(from: &Path, to: &Path) -> io::Result<()> {
    let path = |path: &Path| {
        CString::new(path.as_os_str().as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))
    };
    let (from, to) = (path(from)?, path(to)?);
    // SAFETY: Both strings are NUL-terminated and outlive the call.
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_EXCHANGE,
        )
    };
    // SAFETY: Both strings are NUL-terminated and outlive the call.
    #[cfg(target_os = "macos")]
    let result = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_SWAP) };
    check(result).map(drop)
}

#[cfg(any(target_os = "macos", target_os = "freebsd"))]
#[derive(Debug)]
pub struct VnodeWatch {
    queue: OwnedFd,
    // The registration refers to this exact open descriptor.
    _file: File,
}

/// Events since the previous [`VnodeWatch::take`], coalesced by `EV_CLEAR`.
#[cfg(any(target_os = "macos", target_os = "freebsd"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VnodeChanges {
    /// A write, extension, attribute, link, or revoke event arrived.
    pub changed: bool,
    /// Content, size, or attributes changed. On APFS and UFS, replacing the
    /// file by rename reports only `NOTE_DELETE`, and on APFS shrinking it
    /// reports only `NOTE_ATTRIB`.
    pub modified: bool,
    /// Every reported change was an attribute change. macOS moves
    /// `com.apple.macl` between the entries of [`exchange`] and reports it
    /// this way, so a caller must compare the attributes to find the cause.
    pub attributes_only: bool,
    /// The file itself was renamed. Replacing it by rename does not report
    /// this, so after an ordinary rename over the file it means another
    /// process moved the file away first.
    pub moved: bool,
}

#[cfg(any(target_os = "macos", target_os = "freebsd"))]
impl VnodeWatch {
    /// `RENAME_SWAP` reports `NOTE_DELETE` on APFS, so deletion and rename are
    /// registered but not treated as changes; callers check identities.
    const CHANGES: u32 = libc::NOTE_WRITE
        | libc::NOTE_EXTEND
        | libc::NOTE_ATTRIB
        | libc::NOTE_LINK
        | libc::NOTE_REVOKE;
    const MODIFICATIONS: u32 =
        libc::NOTE_WRITE | libc::NOTE_EXTEND | libc::NOTE_ATTRIB | libc::NOTE_REVOKE;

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

    /// Take the events that arrived since the previous call.
    pub fn take(&self) -> io::Result<VnodeChanges> {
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
        if count == 0 {
            return Ok(VnodeChanges::default());
        }
        // A failed registration cannot prove the absence of a change.
        let failed = event.flags & libc::EV_ERROR != 0;
        Ok(VnodeChanges {
            changed: failed || event.fflags & Self::CHANGES != 0,
            modified: failed || event.fflags & Self::MODIFICATIONS != 0,
            attributes_only: !failed && event.fflags & Self::CHANGES == libc::NOTE_ATTRIB,
            moved: !failed && event.fflags & libc::NOTE_RENAME != 0,
        })
    }
}

/// Map a C library result to the calling thread's `errno`.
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
    use std::fs;

    #[cfg(any(target_os = "macos", target_os = "freebsd"))]
    #[test]
    fn writes_and_attribute_changes_are_reported_but_rename_is_not() {
        use std::{io::Write, os::unix::fs::PermissionsExt};

        let directory = tempfile_dir("watch");
        let path = directory.join("source");
        fs::write(&path, b"original").unwrap();
        let file = File::open(&path).unwrap();
        let watch = VnodeWatch::arm(&file).unwrap();
        fs::rename(&path, directory.join("moved")).unwrap();
        let moved = VnodeChanges {
            moved: true,
            ..VnodeChanges::default()
        };
        assert_eq!(watch.take().unwrap(), moved);
        fs::OpenOptions::new()
            .write(true)
            .open(directory.join("moved"))
            .unwrap()
            .write_all(b"O")
            .unwrap();
        let written = VnodeChanges {
            changed: true,
            modified: true,
            ..VnodeChanges::default()
        };
        assert_eq!(watch.take().unwrap(), written);
        assert_eq!(watch.take().unwrap(), VnodeChanges::default());
        fs::set_permissions(directory.join("moved"), fs::Permissions::from_mode(0o600)).unwrap();
        let attributes = VnodeChanges {
            attributes_only: true,
            ..written
        };
        assert_eq!(watch.take().unwrap(), attributes);
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn exchange_swaps_both_entries() {
        let directory = tempfile_dir("exchange");
        let (first, second) = (directory.join("first"), directory.join("second"));
        fs::write(&first, b"one").unwrap();
        fs::write(&second, b"two").unwrap();
        exchange(&first, &second).unwrap();
        assert_eq!(fs::read(&first).unwrap(), b"two");
        assert_eq!(fs::read(&second).unwrap(), b"one");
        let missing = exchange(&directory.join("missing"), &second).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(any(target_os = "macos", target_os = "freebsd"))]
    #[test]
    fn replacing_by_rename_is_not_a_modification_but_truncation_is() {
        let directory = tempfile_dir("replace");
        let path = directory.join("source");
        fs::write(&path, b"original").unwrap();
        let file = File::open(&path).unwrap();
        let watch = VnodeWatch::arm(&file).unwrap();
        let stage = directory.join("stage");
        fs::write(&stage, b"replacement").unwrap();
        fs::rename(&stage, &path).unwrap();
        let replaced = watch.take().unwrap();
        assert!(!replaced.modified && !replaced.moved, "{replaced:?}");

        fs::write(&stage, b"original").unwrap();
        let file = File::open(&stage).unwrap();
        let watch = VnodeWatch::arm(&file).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&stage)
            .unwrap()
            .set_len(2)
            .unwrap();
        assert!(watch.take().unwrap().modified);
        fs::remove_dir_all(directory).unwrap();
    }

    fn tempfile_dir(test: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "hiewbie-unix-publish-{test}-{}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }
}
