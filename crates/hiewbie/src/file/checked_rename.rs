//! Replacement that can refuse a source changed after its final check.
//!
//! Linux `renameat2(RENAME_EXCHANGE)` and macOS `renamex_np(RENAME_SWAP)`
//! exchange the staged file and the source in one step. The editor then checks
//! that the displaced entry is the source it validated, that the published
//! entry is its staged file, and that the source watch saw no write,
//! truncation, link, or attribute change after the final check. Otherwise it
//! exchanges the entries back, so the original path keeps whatever another
//! process wrote, and the save fails with its recovery record retained.
//! macOS itself moves `com.apple.macl` between the exchanged files and reports
//! an attribute change; the source is then compared with its earlier state.
//!
//! Without exchange, reserve the displaced entry, verify its identity,
//! then link the stage into the vacant name without overwriting it.
//! See `fallback` for the path gap and non-clobbering restoration.

mod fallback;

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
use std::fs;

use std::{fmt, fs::File, io, path::Path};

#[cfg(test)]
use super::save_faults::{Fault, fail_at};
#[cfg(target_os = "macos")]
use super::save_metadata::SourceState;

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
    fn changed(&self) -> io::Result<bool> {
        self.watch
            .as_ref()
            .map_or(Ok(false), platform::Watch::changed)
    }

    /// Whether anything but the exchange changed `source` since the previous
    /// call. `before` is its state at that call.
    #[cfg(target_os = "macos")]
    fn changed_around_exchange(&self, source: &File, before: &SourceState) -> io::Result<bool> {
        let Some(watch) = &self.watch else {
            return Ok(false);
        };
        let changes = watch.take()?;
        Ok(changes.changed && !(changes.attributes_only && before.matches(source)?))
    }
}

#[cfg(windows)]
impl Drop for SourceWatch<'_> {
    fn drop(&mut self) {
        let _ = self.locked.0.unlock();
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
const CHANGED: &str = "the original changed before publication";

/// The save was refused and the original entry is at its path.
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

/// Publication succeeded but verification, rollback or cleanup did not.
/// Keep this distinct from a refusal with an intact recovery stage.
#[derive(Debug)]
pub(super) struct PublishedOverChange(String);

impl PublishedOverChange {
    fn retained(path: &Path, error: io::Error) -> io::Error {
        io::Error::other(Self(format!(
            "verification failed ({error}). The previous file is at {}",
            path.display()
        )))
    }

    fn cleanup(path: &Path, error: io::Error) -> io::Error {
        io::Error::other(Self(format!(
            "could not finish cleaning {} ({error})",
            path.display()
        )))
    }
}

impl fmt::Display for PublishedOverChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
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
    #[cfg(target_os = "macos")]
    let before = SourceState::read(source)?;
    // The state above belongs to the checked source only if nothing changed
    // since the final check. A change found here needs no exchange at all.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if watch.changed()? {
        return Err(io::Error::other(ConcurrentChange(CHANGED)));
    }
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
            Ok(()) => {
                return verify_exchange(from, to, staged, source, || {
                    #[cfg(target_os = "macos")]
                    return watch.changed_around_exchange(source, &before);
                    #[cfg(target_os = "linux")]
                    watch.changed()
                });
            }
            Err(error) if platform::exchange_unsupported(&error) => {}
            Err(error) => return Err(error),
        }
    }
    fallback::replace(from, to, staged, source, watch)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn verify_exchange(
    from: &Path,
    to: &Path,
    staged: &File,
    source: &File,
    changed: impl FnOnce() -> io::Result<bool>,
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
        if changed()? {
            return Ok(Some(CHANGED));
        }
        Ok(None)
    })();
    let problem = match problem {
        Ok(None) => {
            return fs::remove_file(from)
                .map_err(|error| PublishedOverChange::cleanup(from, error));
        }
        Ok(Some(problem)) => problem,
        Err(_) => "the exchanged files could not be checked",
    };
    #[cfg(test)]
    let restored = fail_at(Fault::RestoreExchange).and_then(|()| platform::exchange(from, to));
    #[cfg(not(test))]
    let restored = platform::exchange(from, to);
    match restored {
        Ok(()) => Err(io::Error::other(ConcurrentChange(problem))),
        Err(error) => Err(io::Error::other(PublishedOverChange(format!(
            "{problem}, and restoring the original failed ({error}). The previous file is at {}",
            from.display()
        )))),
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
mod platform {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    use std::io;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) use hiewbie_unix_publish::exchange;

    /// The kernel or filesystem cannot exchange entries.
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
                WatchFlags::MODIFY | WatchFlags::ATTRIB | WatchFlags::CLOSE_WRITE,
            )?;
            Ok(Self(queue))
        }

        /// Both exchange and capture move the watched inode. Check
        /// identity separately and report writes, lost events and attributes.
        pub(super) fn changed(&self) -> io::Result<bool> {
            use std::mem::MaybeUninit;

            use rustix::{
                fs::inotify::{ReadFlags, Reader},
                io::Errno,
            };

            let modified = ReadFlags::MODIFY
                | ReadFlags::CLOSE_WRITE
                | ReadFlags::IGNORED
                | ReadFlags::QUEUE_OVERFLOW;
            let mut changed = false;
            let mut buffer = [MaybeUninit::uninit(); 1024];
            let mut events = Reader::new(&self.0, &mut buffer);
            loop {
                match events.next() {
                    Ok(event) => {
                        let flags = event.events();
                        changed |= flags.intersects(modified | ReadFlags::ATTRIB);
                    }
                    Err(Errno::AGAIN) => return Ok(changed),
                    Err(error) => return Err(error.into()),
                }
            }
        }
    }

    #[cfg(any(target_os = "macos", target_os = "freebsd"))]
    pub(super) struct Watch(hiewbie_unix_publish::VnodeWatch);

    #[cfg(any(target_os = "macos", target_os = "freebsd"))]
    impl Watch {
        pub(super) fn arm(source: &std::fs::File) -> std::io::Result<Self> {
            hiewbie_unix_publish::VnodeWatch::arm(source).map(Self)
        }

        pub(super) fn changed(&self) -> std::io::Result<bool> {
            Ok(self.0.take()?.changed)
        }

        #[cfg(target_os = "macos")]
        pub(super) fn take(&self) -> std::io::Result<hiewbie_unix_publish::VnodeChanges> {
            self.0.take()
        }
    }
}
