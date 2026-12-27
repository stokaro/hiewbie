//! Metadata captured from the original handle and verified on its replacement.

#[cfg(target_os = "macos")]
use super::Fingerprint;
use super::{FileSource, SaveError, UnverifiedMetadata, save_io};
#[cfg(target_os = "freebsd")]
use hiewbie_freebsd_metadata::AclSnapshot as ExtendedAcl;
#[cfg(target_os = "macos")]
use hiewbie_macos_acl::Snapshot as ExtendedAcl;
#[cfg(windows)]
use hiewbie_windows_metadata::SecuritySnapshot;
#[cfg(any(target_os = "freebsd", target_os = "macos"))]
use std::os::fd::AsFd;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
#[cfg(target_os = "freebsd")]
use std::os::unix::fs::PermissionsExt;
#[cfg(windows)]
use std::os::windows::{fs::MetadataExt, io::AsHandle};
use std::{
    fs::{File, Metadata, Permissions},
    io,
    path::Path,
};

#[cfg(windows)]
mod windows_streams;

#[cfg(windows)]
pub(super) const WINDOWS_SPARSE_FILE: u32 = 0x200;

#[cfg(target_os = "freebsd")]
fn check_freebsd_system_attributes(file: &File) -> Result<Option<UnverifiedMetadata>, SaveError> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

    let fd = file.as_fd();
    let Some(names) = save_io(
        "reading FreeBSD system extended attribute names",
        hiewbie_freebsd_metadata::xattr::system_names(fd, xattrs::MAX_NAMES_BYTES),
    )?
    else {
        return Ok(Some(UnverifiedMetadata::FreeBsdSystemAttributes));
    };
    if names.is_empty() {
        return Ok(None);
    }
    let acl_name = save_io(
        "identifying the FreeBSD ACL backing attribute",
        ExtendedAcl::backing_attribute(fd),
    )?;
    for name in names.split_inclusive(|byte| *byte == 0) {
        let name = &name[..name.len() - 1];
        if Some(name) != acl_name {
            return Err(io::Error::new(io::ErrorKind::Unsupported, format!(
                "replacement cannot preserve FreeBSD system extended attribute {:?}. Save Copy As is available",
                OsStr::from_bytes(name),
            )).into());
        }
    }
    Ok(None)
}

pub(super) fn clear_inherited_acl(file: &File) -> Result<(), SaveError> {
    #[cfg(windows)]
    save_io(
        "making the Windows temporary file private",
        SecuritySnapshot::make_private(file.as_handle()),
    )?;
    #[cfg(target_os = "macos")]
    save_io(
        "clearing inherited ACL from the temporary file",
        ExtendedAcl::default().apply(file.as_fd()),
    )?;
    #[cfg(target_os = "freebsd")]
    {
        let mode = save_io("reading the temporary file mode", file.metadata())?
            .permissions()
            .mode()
            & 0o700;
        if save_io(
            "clearing inherited ACL from the temporary file",
            ExtendedAcl::clear_inherited(file.as_fd(), mode),
        )? {
            // Restore the private mode before writing data or a record.
            save_io(
                "restoring the private temporary file mode",
                file.set_permissions(Permissions::from_mode(mode)),
            )?;
        }
    }
    #[cfg(not(any(windows, target_os = "freebsd", target_os = "macos")))]
    let _ = file;
    Ok(())
}

pub(super) struct ReplacementMetadata {
    #[cfg(target_os = "freebsd")]
    system_attributes: Option<UnverifiedMetadata>,
    permissions: Permissions,
    #[cfg(any(target_os = "macos", windows))]
    created: Option<std::time::SystemTime>,
    #[cfg(any(target_os = "freebsd", target_os = "linux", target_os = "macos"))]
    flags: u32,
    #[cfg(unix)]
    ownership: (u32, u32),
    #[cfg(windows)]
    attributes: u32,
    #[cfg(windows)]
    streams: windows_streams::Snapshot,
    #[cfg(windows)]
    security: SecuritySnapshot,
    #[cfg(any(target_os = "freebsd", target_os = "linux", target_os = "macos"))]
    xattrs: xattrs::Snapshot,
    #[cfg(any(target_os = "freebsd", target_os = "macos"))]
    acl: ExtendedAcl,
}

/// The original just before macOS exchanges it with the staged copy. macOS
/// keeps `com.apple.macl` with the path, so the exchange moves that attribute
/// to the other file. Everything else must stay as it was.
#[cfg(target_os = "macos")]
pub(super) struct SourceState {
    fingerprint: Fingerprint,
    flags: u32,
    xattrs: xattrs::Snapshot,
    acl: ExtendedAcl,
}

#[cfg(target_os = "macos")]
impl SourceState {
    const KEPT_WITH_PATH: &str = "com.apple.macl";

    pub(super) fn read(source: &File) -> io::Result<Self> {
        use std::os::macos::fs::MetadataExt;

        let metadata = source.metadata()?;
        let mut xattrs = xattrs::Snapshot::read(source).map_err(io::Error::other)?;
        xattrs.forget(Self::KEPT_WITH_PATH);
        Ok(Self {
            fingerprint: Fingerprint::read(&metadata)?,
            flags: metadata.st_flags(),
            xattrs,
            acl: ExtendedAcl::read(source.as_fd())?,
        })
    }

    pub(super) fn matches(&self, source: &File) -> io::Result<bool> {
        let now = Self::read(source)?;
        // The exchange itself advances the change time.
        Ok(self.fingerprint.matches_relinked(&now.fingerprint, 0)
            && self.flags == now.flags
            && self.xattrs == now.xattrs
            && self.acl == now.acl)
    }
}

impl ReplacementMetadata {
    pub(super) fn unverified(&self) -> Option<UnverifiedMetadata> {
        #[cfg(windows)]
        if self.security.audit_unavailable() {
            return Some(UnverifiedMetadata::WindowsAudit);
        }
        #[cfg(target_os = "freebsd")]
        {
            self.system_attributes
        }
        #[cfg(not(target_os = "freebsd"))]
        None
    }

    pub(super) fn capture(source: &FileSource, metadata: &Metadata) -> Result<Self, SaveError> {
        #[cfg(target_os = "freebsd")]
        let system_attributes =
            check_freebsd_system_attributes(source.regular()?.handle.as_file())?;
        #[cfg(target_os = "macos")]
        {
            let status = save_io(
                "checking native compression flags",
                rustix::fs::fstat(source.regular()?.handle.as_file()).map_err(std::io::Error::from),
            )?;
            if status.st_flags & libc::UF_COMPRESSED != 0 {
                return Err(SaveError::Unsupported(
                    "replacement cannot preserve macOS filesystem compression. Save Copy As is available",
                ));
            }
        }
        #[cfg(any(target_os = "freebsd", target_os = "linux", target_os = "macos"))]
        let xattrs = xattrs::Snapshot::read(source.regular()?.handle.as_file())?;
        #[cfg(any(target_os = "freebsd", target_os = "macos"))]
        let acl = save_io(
            "reading the source ACL",
            ExtendedAcl::read(source.regular()?.handle.as_file().as_fd()),
        )?;
        #[cfg(windows)]
        let streams = save_io(
            "capturing the source named streams",
            windows_streams::Snapshot::read(source),
        )?;
        #[cfg(windows)]
        let security = save_io(
            "reading the source Windows access control",
            SecuritySnapshot::read(source.regular()?.handle.as_file().as_handle()),
        )?;
        // Record a single source revision even if an attribute changed during
        // enumeration. Subsequent replacement checks protect the same revision.
        save_io("checking the metadata source", source.check_unchanged())?;
        Ok(Self {
            #[cfg(target_os = "freebsd")]
            system_attributes,
            permissions: metadata.permissions(),
            #[cfg(any(target_os = "macos", windows))]
            created: metadata.created().ok(),
            #[cfg(any(target_os = "freebsd", target_os = "linux", target_os = "macos"))]
            flags: save_io(
                "reading the source file flags",
                flags::read(source.regular()?.handle.as_file()),
            )?,
            #[cfg(unix)]
            ownership: (metadata.uid(), metadata.gid()),
            #[cfg(windows)]
            attributes: metadata.file_attributes(),
            #[cfg(windows)]
            streams,
            #[cfg(windows)]
            security,
            #[cfg(any(target_os = "freebsd", target_os = "linux", target_os = "macos"))]
            xattrs,
            #[cfg(any(target_os = "freebsd", target_os = "macos"))]
            acl,
        })
    }

    pub(super) fn prepare_stage(&self, file: &File) -> Result<(), SaveError> {
        #[cfg(target_os = "freebsd")]
        check_freebsd_system_attributes(file)?;
        #[cfg(windows)]
        save_io(
            "preparing Windows save-stage ownership and integrity",
            self.security.prepare_stage(file.as_handle()),
        )?;
        #[cfg(unix)]
        {
            use std::{io::ErrorKind, os::unix::fs::fchown};

            let staged = save_io("checking temporary file ownership", file.metadata())?;
            let (owner, group) = self.ownership;
            if staged.uid() != owner {
                return Err(SaveError::Unsupported(
                    "replacement would change the original owner. Save Copy As is available",
                ));
            }
            if staged.gid() != group {
                // The stage is empty and private. Keep its mode private until
                // apply restores the original permissions after writing.
                match fchown(file, None, Some(group)) {
                    Err(error) if error.kind() == ErrorKind::PermissionDenied => {
                        return Err(SaveError::Unsupported(
                            "replacement cannot preserve the original group. Save Copy As is available",
                        ));
                    }
                    result => save_io("preserving the original file group", result)?,
                }
            }
        }
        #[cfg(not(any(unix, windows)))]
        let _ = file;
        Ok(())
    }

    pub(super) fn verify_source(&self, source: &FileSource) -> Result<(), SaveError> {
        #[cfg(target_os = "freebsd")]
        if check_freebsd_system_attributes(source.regular()?.handle.as_file())?
            != self.system_attributes
        {
            return Err(SaveError::Unsupported(
                "visibility of FreeBSD system attributes changed during staging",
            ));
        }
        #[cfg(windows)]
        save_io(
            "rechecking the source named streams",
            self.streams.verify_source(source),
        )?;
        #[cfg(windows)]
        if save_io(
            "rechecking the source Windows access control",
            SecuritySnapshot::read(source.regular()?.handle.as_file().as_handle()),
        )? != self.security
        {
            return Err(SaveError::Unsupported(
                "the source Windows access control changed during staging",
            ));
        }
        #[cfg(any(target_os = "freebsd", target_os = "linux", target_os = "macos"))]
        if !self.xattrs.matches(source.regular()?.handle.as_file())? {
            return Err(SaveError::Unsupported(
                "the source extended attributes changed during staging",
            ));
        }
        #[cfg(any(target_os = "freebsd", target_os = "macos"))]
        if save_io(
            "rechecking the source ACL",
            ExtendedAcl::read(source.regular()?.handle.as_file().as_fd()),
        )? != self.acl
        {
            return Err(SaveError::Unsupported(
                "the source ACL changed during staging",
            ));
        }
        #[cfg(not(any(
            windows,
            target_os = "freebsd",
            target_os = "linux",
            target_os = "macos"
        )))]
        let _ = source;
        Ok(())
    }

    pub(super) fn rename(
        &self,
        file: &File,
        rename: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        #[cfg(windows)]
        return self.security.publish(file.as_handle(), rename);
        #[cfg(not(windows))]
        {
            let _ = file;
            rename()
        }
    }

    pub(super) fn apply(
        &self,
        destination: &File,
        path: &Path,
        sparse: bool,
    ) -> Result<(), SaveError> {
        #[cfg(not(windows))]
        let _ = (path, sparse);
        #[cfg(windows)]
        save_io(
            "preserving and verifying Windows named streams",
            self.streams.apply(destination, path),
        )?;
        save_io(
            "preserving file permissions",
            destination.set_permissions(self.permissions.clone()),
        )?;
        #[cfg(any(target_os = "freebsd", target_os = "linux", target_os = "macos"))]
        self.xattrs.apply(destination)?;
        #[cfg(target_os = "macos")]
        save_io(
            "preserving and verifying the source ACL",
            self.acl.apply(destination.as_fd()),
        )?;
        #[cfg(target_os = "freebsd")]
        save_io(
            "preserving and verifying the source ACL",
            self.acl.apply(destination.as_fd(), self.permissions.mode()),
        )?;
        #[cfg(target_os = "freebsd")]
        check_freebsd_system_attributes(destination)?;
        #[cfg(any(target_os = "freebsd", target_os = "linux", target_os = "macos"))]
        save_io(
            "preserving and verifying the file flags",
            flags::apply(destination, self.flags),
        )?;
        #[cfg(any(target_os = "macos", windows))]
        if let Some(created) = self.created {
            #[cfg(target_os = "macos")]
            use std::os::macos::fs::FileTimesExt;
            #[cfg(windows)]
            use std::os::windows::fs::FileTimesExt;
            // Not every file system keeps this time, and a save goes on without it.
            let _ = destination.set_times(std::fs::FileTimes::new().set_created(created));
        }
        let actual = save_io("verifying replacement permissions", destination.metadata())?;
        #[cfg(unix)]
        if (actual.uid(), actual.gid()) != self.ownership {
            return Err(SaveError::Unsupported(
                "the staged file could not preserve the original owner and group",
            ));
        }
        #[cfg(not(windows))]
        let preserved = actual.permissions() == self.permissions;
        #[cfg(windows)]
        let preserved = {
            let expected = if sparse {
                self.attributes | WINDOWS_SPARSE_FILE
            } else {
                self.attributes & !WINDOWS_SPARSE_FILE
            };
            actual.file_attributes() == expected
        };
        if !preserved {
            return Err(SaveError::Unsupported(
                "the staged file could not preserve the original permissions",
            ));
        }
        Ok(())
    }
}

/// The flags that a user sets on a file, such as hidden or `nodump`. Flags that
/// forbid a replacement or that the system sets by itself are not here.
#[cfg(any(target_os = "freebsd", target_os = "linux", target_os = "macos"))]
pub(super) mod flags {
    use std::{fs::File, io};

    #[cfg(target_os = "linux")]
    pub(crate) fn read(file: &File) -> io::Result<u32> {
        use rustix::{
            fs::{IFlags, ioctl_getflags},
            io::Errno,
        };
        let kept = IFlags::NODUMP | IFlags::NOATIME | IFlags::SYNC;
        match ioctl_getflags(file) {
            Ok(flags) => Ok((flags & kept).bits()),
            // Most network and stacked file systems have no such flags.
            Err(Errno::NOTTY | Errno::OPNOTSUPP | Errno::INVAL | Errno::NOSYS) => Ok(0),
            Err(error) => Err(error.into()),
        }
    }

    #[cfg(target_os = "linux")]
    fn set(file: &File, flags: u32) -> io::Result<()> {
        use rustix::fs::{IFlags, ioctl_getflags, ioctl_setflags};
        let flags = ioctl_getflags(file)? | IFlags::from_bits_retain(flags);
        ioctl_setflags(file, flags).map_err(Into::into)
    }

    #[cfg(any(target_os = "freebsd", target_os = "macos"))]
    pub(crate) fn read(file: &File) -> io::Result<u32> {
        #[cfg(target_os = "freebsd")]
        use std::os::freebsd::fs::MetadataExt;
        #[cfg(target_os = "macos")]
        use std::os::macos::fs::MetadataExt;
        #[cfg(target_os = "freebsd")]
        let kept = (libc::UF_NODUMP
            | libc::UF_OPAQUE
            | libc::UF_SYSTEM
            | libc::UF_OFFLINE
            | libc::UF_HIDDEN) as u32;
        #[cfg(target_os = "macos")]
        let kept = libc::UF_NODUMP | libc::UF_OPAQUE | libc::UF_HIDDEN;
        Ok(file.metadata()?.st_flags() & kept)
    }

    #[cfg(any(target_os = "freebsd", target_os = "macos"))]
    fn set(file: &File, flags: u32) -> io::Result<()> {
        #[cfg(target_os = "freebsd")]
        use hiewbie_freebsd_metadata::set_flags;
        #[cfg(target_os = "macos")]
        use hiewbie_macos_acl::set_flags;
        use std::os::fd::AsFd;
        set_flags(file.as_fd(), flags)
    }

    pub(super) fn apply(file: &File, flags: u32) -> io::Result<()> {
        if read(file)? == flags {
            return Ok(());
        }
        set(file, flags)?;
        if read(file)? != flags {
            return Err(io::Error::other("the saved file flags did not match"));
        }
        Ok(())
    }
}

#[cfg(any(target_os = "freebsd", target_os = "linux", target_os = "macos"))]
mod xattrs {
    use super::{File, SaveError, save_io};
    #[cfg(target_os = "freebsd")]
    use hiewbie_freebsd_metadata::xattr as platform;
    use std::{
        collections::{BTreeMap, BTreeSet},
        ffi::{OsStr, OsString},
        io,
        os::{
            fd::AsFd,
            unix::ffi::{OsStrExt, OsStringExt},
        },
    };

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    mod platform {
        use rustix::fs::{
            XattrFlags, fgetxattr, fgetxattr_query, flistxattr, flistxattr_query, fremovexattr,
            fsetxattr,
        };
        use std::{ffi::OsStr, io, os::fd::BorrowedFd};

        pub(super) fn list_size(fd: BorrowedFd<'_>) -> io::Result<usize> {
            flistxattr_query(fd).map_err(Into::into)
        }

        pub(super) fn list(fd: BorrowedFd<'_>, buffer: &mut [u8]) -> io::Result<usize> {
            flistxattr(fd, buffer).map_err(Into::into)
        }

        pub(super) fn get_size(fd: BorrowedFd<'_>, name: &OsStr) -> io::Result<usize> {
            fgetxattr_query(fd, name).map_err(Into::into)
        }

        pub(super) fn get(
            fd: BorrowedFd<'_>,
            name: &OsStr,
            buffer: &mut [u8],
        ) -> io::Result<usize> {
            fgetxattr(fd, name, buffer).map_err(Into::into)
        }

        pub(super) fn set(fd: BorrowedFd<'_>, name: &OsStr, value: &[u8]) -> io::Result<()> {
            fsetxattr(fd, name, value, XattrFlags::empty()).map_err(Into::into)
        }

        pub(super) fn remove(fd: BorrowedFd<'_>, name: &OsStr) -> io::Result<()> {
            fremovexattr(fd, name).map_err(Into::into)
        }
    }

    pub(super) const MAX_NAMES_BYTES: usize = 64 * 1024;
    const MAX_VALUE_BYTES: usize = 8 * 1024 * 1024;
    const MAX_TOTAL_BYTES: usize = 16 * 1024 * 1024;

    #[derive(PartialEq)]
    pub(super) struct Snapshot(BTreeMap<OsString, Vec<u8>>);

    impl Snapshot {
        #[cfg(target_os = "macos")]
        pub(super) fn forget(&mut self, name: &str) {
            self.0.remove(OsStr::new(name));
        }

        pub(super) fn read(file: &File) -> Result<Self, SaveError> {
            let mut attrs = BTreeMap::new();
            let mut remaining = MAX_TOTAL_BYTES;
            for name in names(file)? {
                check_attribute_policy(&name)?;
                let bytes = get(file, &name, remaining.min(MAX_VALUE_BYTES))?;
                remaining -= bytes.len();
                attrs.insert(name, bytes);
            }
            Ok(Self(attrs))
        }

        pub(super) fn apply(&self, file: &File) -> Result<(), SaveError> {
            let present = names(file)?;
            // A newly created inode can inherit an ACL or an attribute from
            // the parent. Remove anything absent from the original revision.
            for name in present.iter().filter(|name| !self.0.contains_key(*name)) {
                attribute_io(
                    "removing an inherited extended attribute",
                    name,
                    platform::remove(file.as_fd(), name),
                )?;
            }
            for (name, bytes) in &self.0 {
                if !present.contains(name) || get(file, name, MAX_VALUE_BYTES)? != *bytes {
                    attribute_io(
                        "preserving an extended attribute",
                        name,
                        platform::set(file.as_fd(), name, bytes),
                    )?;
                }
            }
            if !self.matches(file)? {
                return Err(SaveError::Unsupported(
                    "the staged file could not preserve the original extended attributes",
                ));
            }
            Ok(())
        }

        pub(super) fn matches(&self, file: &File) -> Result<bool, SaveError> {
            if names(file)?.iter().ne(self.0.keys()) {
                return Ok(false);
            }
            for (name, expected) in &self.0 {
                if get(file, name, MAX_VALUE_BYTES)? != *expected {
                    return Ok(false);
                }
            }
            Ok(true)
        }
    }

    fn check_attribute_policy(name: &OsStr) -> Result<(), SaveError> {
        if matches!(
            name.as_bytes(),
            b"security.ima" | b"security.evm" | b"security.capability" | b"com.apple.decmpfs"
        ) {
            return Err(SaveError::Unsupported(
                "the source has content integrity, privileged execution, or compression metadata. Save Copy As is available",
            ));
        }
        Ok(())
    }

    fn names(file: &File) -> Result<BTreeSet<OsString>, SaveError> {
        let len = match platform::list_size(file.as_fd()) {
            Err(error) if error.kind() == io::ErrorKind::Unsupported => return Ok(BTreeSet::new()),
            result => save_io("querying extended attribute names", result)?,
        };
        if len > MAX_NAMES_BYTES {
            return Err(SaveError::Unsupported(
                "extended attribute names exceed the 64 KiB save budget",
            ));
        }
        // FreeBSD can truncate to the supplied capacity instead of returning
        // ERANGE. One spare byte makes a grew-between-calls result observable.
        let mut list = vec![0; len + 1];
        let actual = save_io(
            "reading extended attribute names",
            platform::list(file.as_fd(), list.as_mut_slice()),
        )?;
        if actual != len || (len != 0 && list[len - 1] != 0) {
            return Err(
                io::Error::other("the extended attribute list changed while reading it").into(),
            );
        }
        let mut names = BTreeSet::new();
        for entry in list[..len].split_inclusive(|byte| *byte == 0) {
            let name = OsString::from_vec(entry[..entry.len() - 1].to_vec());
            if name.is_empty() || !names.insert(name) {
                return Err(io::Error::other(
                    "the extended attribute list contains an invalid name",
                )
                .into());
            }
        }
        Ok(names)
    }

    fn get(file: &File, name: &OsStr, budget: usize) -> Result<Vec<u8>, SaveError> {
        let len = attribute_io(
            "querying extended attribute size",
            name,
            platform::get_size(file.as_fd(), name),
        )?;
        if len > budget {
            return Err(io::Error::other(format!(
                "extended attribute {name:?} exceeds the remaining save budget of {budget} bytes"
            ))
            .into());
        }
        let mut bytes = vec![0; len + 1];
        let actual = attribute_io(
            "reading an extended attribute",
            name,
            platform::get(file.as_fd(), name, bytes.as_mut_slice()),
        )?;
        if len != actual {
            return Err(io::Error::other(format!(
                "extended attribute {name:?} changed while reading it"
            ))
            .into());
        }
        bytes.truncate(actual);
        Ok(bytes)
    }

    fn attribute_io<T>(
        operation: &'static str,
        name: &OsStr,
        result: io::Result<T>,
    ) -> Result<T, SaveError> {
        result.map_err(|error| {
            io::Error::new(error.kind(), format!("{operation} {name:?}: {error}")).into()
        })
    }
}
