//! Replacement that can refuse a source changed after its final check.
//!
//! Linux `renameat2(RENAME_EXCHANGE)` and macOS `renamex_np(RENAME_SWAP)`
//! exchange the staged file and the source in one step. The editor then checks
//! that the displaced entry is the source it validated, that the published
//! entry is its staged file, and that the source watch saw no write,
//! truncation, link, or attribute change after the final check. Otherwise it
//! exchanges the entries back, so the original path keeps whatever another
//! process wrote, and the save fails with its recovery record retained.
//!
//! Filesystems without exchange, Windows, and FreeBSD use an ordinary rename.
//! There the final check and the rename are not atomic. On Linux, macOS, and
//! FreeBSD the watch still reports a write that reaches the displaced original;
//! its bytes then survive only in the editor's open handle, so they are copied
//! to the vacated stage path and the save reports the published replacement.
//! The watch also reports a source moved away before the rename, which the
//! rename then cannot have displaced. On Windows the editor holds an
//! exclusive lock on the whole source from before the final check until
//! publication ends: byte-range locks are mandatory there, so other handles
//! cannot read or write it. A lock does not stop a size change or a move of the
//! source, and the editor reports both after publication.

use std::{
    fmt, fs,
    fs::File,
    io,
    path::{Path, PathBuf},
};

#[cfg(test)]
use super::save_faults::{Fault, fail_at};

/// Changes to the opened source reported by the host after the watch is armed.
pub(super) struct SourceWatch<'a> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
    watch: Option<platform::Watch>,
    /// The locked source and its length when the lock was taken.
    #[cfg(windows)]
    locked: (&'a File, u64),
    #[cfg(not(windows))]
    _source: std::marker::PhantomData<&'a File>,
}

/// What the watch saw since it was armed.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
#[derive(Clone, Copy, Default)]
struct Seen {
    /// Any write, truncation, link, or attribute change. Only an exchange
    /// reads it, and FreeBSD has none.
    #[cfg_attr(target_os = "freebsd", allow(dead_code))]
    changed: bool,
    /// A change that an ordinary rename over the source does not cause.
    modified: bool,
    /// The source was renamed. An exchange moves it, but an ordinary rename
    /// over it does not, so after one another process moved it away.
    moved: bool,
}

impl<'a> SourceWatch<'a> {
    /// Arm before the final source check so that no change can fall between
    /// the check and the watch. A host or filesystem without a watch yields an
    /// inactive watch, and publication then relies on exchange identity checks.
    /// On Windows a lock held by another handle refuses the save.
    pub(super) fn arm(source: &'a File) -> io::Result<Self> {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
        return Ok(Self {
            watch: platform::Watch::arm(source).ok(),
            _source: std::marker::PhantomData,
        });
        #[cfg(windows)]
        {
            match source.try_lock() {
                Ok(()) => {}
                Err(fs::TryLockError::WouldBlock) => {
                    return Err(io::Error::new(
                        io::ErrorKind::WouldBlock,
                        "another program holds a lock on the original file",
                    ));
                }
                Err(fs::TryLockError::Error(error)) => return Err(error),
            }
            match source.metadata() {
                Ok(metadata) => Ok(Self {
                    locked: (source, metadata.len()),
                }),
                Err(error) => {
                    let _ = source.unlock();
                    Err(error)
                }
            }
        }
        #[cfg(not(any(
            target_os = "linux",
            target_os = "macos",
            target_os = "freebsd",
            windows
        )))]
        {
            let _ = source;
            Ok(Self {
                _source: std::marker::PhantomData,
            })
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
    fn seen(&self) -> io::Result<Seen> {
        self.watch
            .as_ref()
            .map_or(Ok(Seen::default()), platform::Watch::seen)
    }
}

#[cfg(windows)]
impl Drop for SourceWatch<'_> {
    fn drop(&mut self) {
        let _ = self.locked.0.unlock();
    }
}

/// The save was refused after the exchange and the original entry restored.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Debug)]
struct ConcurrentChange(&'static str);

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl fmt::Display for ConcurrentChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}; the original file was left in place", self.0)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl std::error::Error for ConcurrentChange {}

/// The replacement is published over a change detected too late to refuse.
#[derive(Debug)]
pub(super) struct PublishedOverChange {
    pub(super) problem: &'static str,
    pub(super) displaced: Displaced,
}

/// What became of the previous file.
#[derive(Debug)]
pub(super) enum Displaced {
    /// Exchanging back failed; the previous file is still at this path.
    #[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
    RestoreFailed(PathBuf, io::Error),
    /// The previous file, with the late change, was copied to this path.
    #[cfg_attr(
        not(any(target_os = "linux", target_os = "macos", target_os = "freebsd")),
        allow(dead_code)
    )]
    Preserved(PathBuf),
    /// Copying the previous file failed.
    #[cfg_attr(
        not(any(
            target_os = "linux",
            target_os = "macos",
            target_os = "freebsd",
            windows
        )),
        allow(dead_code)
    )]
    Unpreserved(io::Error),
    /// Only the size changed, so the previous file holds no other bytes.
    #[cfg_attr(not(windows), allow(dead_code))]
    Resized,
    /// The original was moved away, so the save replaced whatever was at
    /// its path, if anything.
    #[cfg_attr(
        not(any(
            target_os = "linux",
            target_os = "macos",
            target_os = "freebsd",
            windows
        )),
        allow(dead_code)
    )]
    Moved,
}

impl fmt::Display for PublishedOverChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let problem = self.problem;
        match &self.displaced {
            Displaced::RestoreFailed(path, error) => write!(
                f,
                "{problem}, and restoring the original failed ({error}); the previous file is at {}",
                path.display()
            ),
            Displaced::Preserved(path) => write!(
                f,
                "{problem}; the save replaced it, and the previous file with that change was copied to {}",
                path.display()
            ),
            Displaced::Unpreserved(error) => write!(
                f,
                "{problem}; the save replaced it, and copying the previous file failed ({error})"
            ),
            Displaced::Resized => write!(f, "{problem}; the save replaced it"),
            Displaced::Moved => write!(
                f,
                "{problem}; the save was published at its path and replaced any file put there since"
            ),
        }
    }
}

impl std::error::Error for PublishedOverChange {}

/// Replace `to` with the staged file at `from`.
pub(super) fn replace(
    from: &Path,
    to: &Path,
    staged: &File,
    source: &File,
    watch: &SourceWatch,
) -> io::Result<()> {
    #[cfg(test)]
    fail_at(Fault::BeforePublication)?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        #[cfg(test)]
        let exchanged = fail_at(Fault::ExchangeUnsupported)
            .map_err(|_| io::Error::from_raw_os_error(libc::EINVAL))
            .and_then(|()| platform::exchange(from, to));
        #[cfg(not(test))]
        let exchanged = platform::exchange(from, to);
        match exchanged {
            Ok(()) => return verify_exchange(from, to, staged, source, watch),
            Err(error) if platform::exchange_unsupported(&error) => {}
            Err(error) => return Err(error),
        }
    }
    let _ = staged;
    fs::rename(from, to)?;
    check_renamed(from, source, watch)
}

/// Report a change that reached the displaced original after its final check.
fn check_renamed(from: &Path, source: &File, watch: &SourceWatch<'_>) -> io::Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
    {
        let seen = watch.seen();
        if seen
            .as_ref()
            .is_ok_and(|seen| !seen.modified && !seen.moved)
        {
            return Ok(());
        }
        if seen.as_ref().is_ok_and(|seen| seen.moved) {
            // The original keeps its bytes under its new name; a file put at
            // its path in the meantime was replaced and cannot be recovered.
            return Err(io::Error::other(PublishedOverChange {
                problem: "the original was moved before publication",
                displaced: Displaced::Moved,
            }));
        }
        let problem = if seen.is_ok() {
            "the original changed during publication"
        } else {
            "the original could not be checked after publication"
        };
        let displaced = match preserve(source, from) {
            Ok(()) => Displaced::Preserved(from.to_path_buf()),
            Err(error) => Displaced::Unpreserved(error),
        };
        Err(io::Error::other(PublishedOverChange { problem, displaced }))
    }
    #[cfg(windows)]
    {
        let _ = from;
        let (_, length) = watch.locked;
        let (problem, displaced) = match winapi_util::file::information(source) {
            // The final check required one link, and the rename removes it
            // from the source it displaces. A link that is left means that
            // the rename displaced another file, or none.
            Ok(source) if source.number_of_links() != 0 => (
                "the original was moved before publication",
                Displaced::Moved,
            ),
            Ok(source) if source.file_size() == length => return Ok(()),
            Ok(_) => (
                "the original changed size during publication",
                Displaced::Resized,
            ),
            Err(error) => (
                "the original could not be checked after publication",
                Displaced::Unpreserved(error),
            ),
        };
        Err(io::Error::other(PublishedOverChange { problem, displaced }))
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "freebsd",
        windows
    )))]
    {
        let _ = (from, source, watch);
        Ok(())
    }
}

/// Copy the displaced original, which only the editor's handle still reaches,
/// to the vacated stage path. Only the owner can read the copy.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
fn preserve(source: &File, path: &Path) -> io::Result<()> {
    use std::{
        io::Write,
        os::unix::fs::{FileExt, OpenOptionsExt},
    };

    let mut copy = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    let mut buffer = vec![0; 1 << 20];
    let mut offset = 0_u64;
    loop {
        let count = source.read_at(&mut buffer, offset)?;
        if count == 0 {
            break;
        }
        copy.write_all(&buffer[..count])?;
        offset += count as u64;
    }
    copy.sync_all()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn verify_exchange(
    from: &Path,
    to: &Path,
    staged: &File,
    source: &File,
    watch: &SourceWatch,
) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;

    let same = |path: &Path, file: &File| -> io::Result<bool> {
        let entry = fs::symlink_metadata(path)?;
        let opened = file.metadata()?;
        Ok(entry.file_type().is_file()
            && (entry.dev(), entry.ino()) == (opened.dev(), opened.ino()))
    };
    let problem = (|| -> io::Result<Option<&'static str>> {
        if !same(from, source)? {
            return Ok(Some(
                "another file replaced the original before publication",
            ));
        }
        if !same(to, staged)? {
            return Ok(Some(
                "another file replaced the staged save before publication",
            ));
        }
        if watch.seen()?.changed {
            return Ok(Some("the original changed before publication"));
        }
        Ok(None)
    })();
    let problem = match problem {
        Ok(None) => return fs::remove_file(from),
        Ok(Some(problem)) => problem,
        Err(_) => "the exchanged files could not be checked",
    };
    #[cfg(test)]
    let restored = fail_at(Fault::RestoreExchange).and_then(|()| platform::exchange(from, to));
    #[cfg(not(test))]
    let restored = platform::exchange(from, to);
    match restored {
        Ok(()) => Err(io::Error::other(ConcurrentChange(problem))),
        Err(error) => Err(io::Error::other(PublishedOverChange {
            problem,
            displaced: Displaced::RestoreFailed(from.to_path_buf(), error),
        })),
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
mod platform {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    use std::io;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) use hiewbie_unix_publish::exchange;

    /// The kernel or filesystem cannot exchange entries; rename instead.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) fn exchange_unsupported(error: &io::Error) -> bool {
        matches!(
            error.raw_os_error(),
            Some(libc::EINVAL | libc::ENOSYS | libc::ENOTSUP)
        ) || error.raw_os_error() == Some(libc::EOPNOTSUPP)
    }

    #[cfg(target_os = "linux")]
    pub(super) struct Watch(std::os::fd::OwnedFd);

    #[cfg(target_os = "linux")]
    impl Watch {
        pub(super) fn arm(source: &std::fs::File) -> io::Result<Self> {
            use std::os::fd::AsRawFd;

            use rustix::fs::inotify::{self, CreateFlags, WatchFlags};

            let queue = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
            // The descriptor link resolves to the opened file even if its
            // directory entry has already been replaced.
            inotify::add_watch(
                &queue,
                format!("/proc/self/fd/{}", source.as_raw_fd()),
                WatchFlags::MODIFY
                    | WatchFlags::ATTRIB
                    | WatchFlags::CLOSE_WRITE
                    | WatchFlags::MOVE_SELF,
            )?;
            Ok(Self(queue))
        }

        /// Exchange reports only `IN_MOVE_SELF`, which callers ignore after
        /// an exchange. An ordinary rename over the source reports only
        /// `IN_ATTRIB` for the link count, so a modification is a write or
        /// truncation, and `IN_MOVE_SELF` means another process moved it.
        pub(super) fn seen(&self) -> io::Result<super::Seen> {
            use std::mem::MaybeUninit;

            use rustix::{
                fs::inotify::{ReadFlags, Reader},
                io::Errno,
            };

            let modified = ReadFlags::MODIFY
                | ReadFlags::CLOSE_WRITE
                | ReadFlags::IGNORED
                | ReadFlags::QUEUE_OVERFLOW;
            let mut seen = super::Seen::default();
            let mut buffer = [MaybeUninit::uninit(); 1024];
            let mut events = Reader::new(&self.0, &mut buffer);
            loop {
                match events.next() {
                    Ok(event) => {
                        let flags = event.events();
                        seen.changed |= flags.intersects(modified | ReadFlags::ATTRIB);
                        seen.modified |= flags.intersects(modified);
                        seen.moved |= flags.contains(ReadFlags::MOVE_SELF);
                    }
                    Err(Errno::AGAIN) => return Ok(seen),
                    Err(error) => return Err(error.into()),
                }
            }
        }
    }

    /// On FreeBSD an ordinary rename over the source reports only
    /// `NOTE_DELETE` to its vnode, as on APFS, so the macOS classification
    /// applies unchanged. The kernel posts vnode events for local writes on
    /// every filesystem; writes from another NFS client are not seen.
    #[cfg(any(target_os = "macos", target_os = "freebsd"))]
    pub(super) struct Watch(hiewbie_unix_publish::VnodeWatch);

    #[cfg(any(target_os = "macos", target_os = "freebsd"))]
    impl Watch {
        pub(super) fn arm(source: &std::fs::File) -> std::io::Result<Self> {
            hiewbie_unix_publish::VnodeWatch::arm(source).map(Self)
        }

        pub(super) fn seen(&self) -> std::io::Result<super::Seen> {
            let changes = self.0.take()?;
            Ok(super::Seen {
                changed: changes.changed,
                modified: changes.modified,
                moved: changes.moved,
            })
        }
    }
}
