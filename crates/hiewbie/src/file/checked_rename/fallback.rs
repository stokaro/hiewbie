//! Publish a complete recovery stage when an atomic exchange is unavailable.
//! Both publication and restoration must fail if another writer filled the gap.

use std::{fs, fs::File, io, path::Path};

use super::{PublishedOverChange, SourceWatch};
use crate::file::recovery::{
    RESERVE_PREFIX, RESERVE_RANDOM_BYTES, RESERVED_ORIGINAL, RESERVED_STAGE, check_entry,
    sync_directory,
};

#[cfg(test)]
use crate::file::save_faults::{Fault, fail_at};

fn check_original(path: &Path, source: &File, watch: &SourceWatch<'_>) -> io::Result<()> {
    check_entry(path, source).map_err(|error| {
        io::Error::other(format!(
            "the original was moved or replaced before publication ({error})"
        ))
    })?;
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
    {
        if watch.watch.is_none() {
            return Err(io::Error::other(
                "cannot monitor the original file. Use Save Copy As",
            ));
        }
        // Our own rename sends a move event. Identity distinguishes a foreign entry.
        if watch.changed()? {
            return Err(io::Error::other("the original changed during publication"));
        }
    }
    #[cfg(windows)]
    if source.metadata()?.len() != watch.locked.1 {
        return Err(io::Error::other(
            "the original changed size during publication",
        ));
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "freebsd",
        windows
    )))]
    {
        let _ = watch;
        return Err(io::Error::other(
            "cannot verify the original file. Use Save Copy As",
        ));
    }
    #[cfg(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "freebsd",
        windows
    ))]
    Ok(())
}

/// Remove one name of a file that this save still holds open. Windows build
/// 17763 would keep such a name until the last handle closes, and the
/// reservation directory could not be removed.
fn remove_name(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    return hiewbie_windows_metadata::remove_name_now(path);
    #[cfg(not(windows))]
    fs::remove_file(path)
}

pub(super) fn replace(
    from: &Path,
    to: &Path,
    staged: &File,
    source: &File,
    watch: &SourceWatch<'_>,
) -> io::Result<()> {
    // NTFS can create a hard link even when another handle denies deletion.
    // Hold DELETE access before pinning the stage so we can unlink its names
    // and no new deny-delete reader can intervene before cleanup.
    #[cfg(windows)]
    let _stage_delete_access = {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE_ACCESS: u32 = 0x0001_0000;
        const FILE_READ_ATTRIBUTES: u32 = 0x80;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        let guard = fs::OpenOptions::new()
            .access_mode(DELETE_ACCESS | FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(from)?;
        check_entry(from, &guard)?;
        check_entry(from, staged)?;
        guard
    };
    let parent = to
        .parent()
        .ok_or_else(|| io::Error::other("missing save directory"))?;
    let mut builder = tempfile::Builder::new();
    // Recovery recognizes an interrupted save's reservation by this name.
    builder
        .prefix(RESERVE_PREFIX)
        .rand_bytes(RESERVE_RANDOM_BYTES);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    // Never let TempDir recursively delete a displaced file, even on unwind.
    let directory = builder.tempdir_in(parent)?.keep();
    let backup = directory.join(RESERVED_ORIGINAL);
    let ready = directory.join(RESERVED_STAGE);
    let result = (|| {
        // Pin the staged inode under a private name and test link support
        // before moving the original. Recovery still owns the public stage.
        fs::hard_link(from, &ready).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("cannot reserve the staged save ({error}). Use Save Copy As"),
            )
        })?;
        check_entry(&ready, staged)?;
        check_original(to, source, watch)?;
        #[cfg(test)]
        fail_at(Fault::BeforeCapture)?;
        fs::rename(to, &backup)?;
        let publish = (|| {
            // A substitution between the last check and rename is now here.
            check_original(&backup, source, watch)?;
            sync_directory(&backup)?;
            sync_directory(to)?;
            #[cfg(test)]
            fail_at(Fault::BeforeLink)?;
            check_entry(from, staged)?;
            check_entry(&ready, staged)?;
            check_original(&backup, source, watch)?;
            fs::hard_link(&ready, to)
        })();
        if let Err(problem) = publish {
            // Restore the entry actually displaced, even if it is foreign.
            // A competing entry at the original path must never be replaced.
            let restore = fs::hard_link(&backup, to)
                .and_then(|()| sync_directory(to))
                .and_then(|()| remove_name(&backup));
            return match restore {
                Ok(()) => Err(problem),
                Err(error) => Err(io::Error::other(format!(
                    "save refused ({problem}). Cannot finish restoring the original path ({error}). Displaced entry retained at {}. Use Save Copy As",
                    backup.display()
                ))),
            };
        }

        // From here on the new entry has been published. A delayed write or
        // failed verification retains the displaced inode for inspection.
        let finish = (|| {
            #[cfg(test)]
            fail_at(Fault::AfterLink)?;
            // Keep the journal's stage if a third file took the public name.
            check_entry(to, staged)?;
            sync_directory(to)?;
            check_entry(from, staged)?;
            remove_name(from)?;
            #[cfg(test)]
            fail_at(Fault::AfterUnlink)?;
            check_original(&backup, source, watch)?;
            remove_name(&backup)
        })();
        finish.map_err(|error| PublishedOverChange::retained(&backup, error))
    })();
    // Only remove our own staging link and an empty reservation directory.
    // On a conflict, the directory may still hold the only displaced copy.
    let cleanup = if check_entry(&ready, staged).is_ok() {
        remove_name(&ready)
    } else {
        Ok(())
    }
    .and_then(|()| fs::remove_dir(&directory));
    result?;
    cleanup.map_err(|error| PublishedOverChange::cleanup(&directory, error))
}
