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
//! There the final check and the rename are not atomic.

use std::{
    fmt, fs,
    fs::File,
    io,
    path::{Path, PathBuf},
};

#[cfg(test)]
use super::save_faults::{Fault, fail_at};

/// Changes to the opened source reported by the host after the watch is armed.
pub(super) struct SourceWatch {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    watch: Option<platform::Watch>,
}

impl SourceWatch {
    /// Arm before the final source check so that no change can fall between
    /// the check and the watch. A host or filesystem without a watch yields an
    /// inactive watch, and publication then relies on exchange identity checks.
    pub(super) fn arm(source: &File) -> Self {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        return Self {
            watch: platform::Watch::arm(source).ok(),
        };
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = source;
            Self {}
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn changed(&self) -> io::Result<bool> {
        self.watch
            .as_ref()
            .map_or(Ok(false), platform::Watch::changed)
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

/// The exchange published the replacement but could not be undone after a
/// detected change. The previous source remains at `displaced`.
#[derive(Debug)]
pub(super) struct PublishedOverChange {
    pub(super) problem: &'static str,
    pub(super) displaced: PathBuf,
    pub(super) error: io::Error,
}

impl fmt::Display for PublishedOverChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}, and restoring the original failed ({}); the previous file is at {}",
            self.problem,
            self.error,
            self.displaced.display()
        )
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
    match platform::exchange(from, to) {
        Ok(()) => return verify_exchange(from, to, staged, source, watch),
        Err(error) if platform::exchange_unsupported(&error) => {}
        Err(error) => return Err(error),
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let _ = (staged, source, watch);
    fs::rename(from, to)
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
        if watch.changed()? {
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
            displaced: from.to_path_buf(),
            error,
        })),
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod platform {
    use std::{io, path::Path};

    use rustix::fs::{CWD, RenameFlags, renameat_with};

    pub(super) fn exchange(from: &Path, to: &Path) -> io::Result<()> {
        Ok(renameat_with(CWD, from, CWD, to, RenameFlags::EXCHANGE)?)
    }

    /// The kernel or filesystem cannot exchange entries; rename instead.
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

        /// Exchange reports only `IN_MOVE_SELF`, which is not watched.
        pub(super) fn changed(&self) -> io::Result<bool> {
            use std::mem::MaybeUninit;

            use rustix::{
                fs::inotify::{ReadFlags, Reader},
                io::Errno,
            };

            let mut buffer = [MaybeUninit::uninit(); 1024];
            let mut events = Reader::new(&self.0, &mut buffer);
            loop {
                match events.next() {
                    Ok(event)
                        if event.events().intersects(
                            ReadFlags::MODIFY
                                | ReadFlags::ATTRIB
                                | ReadFlags::CLOSE_WRITE
                                | ReadFlags::IGNORED
                                | ReadFlags::QUEUE_OVERFLOW,
                        ) =>
                    {
                        return Ok(true);
                    }
                    Ok(_) => {}
                    Err(Errno::AGAIN) => return Ok(false),
                    Err(error) => return Err(error.into()),
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) use hiewbie_macos_watch::VnodeWatch as Watch;
}
