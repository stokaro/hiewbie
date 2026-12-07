use std::{
    fs::{self, File, Metadata},
    io,
    os::unix::fs::{FileExt, FileTypeExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use hiewbie_core::{
    FileOffset,
    device::{
        DeviceAccess, DeviceCapabilities, DeviceGeometry, DeviceIo, DeviceKind, DeviceSource,
    },
};
use hiewbie_unix_device::{disk_is_virtual, disk_is_writable, probe_disk, synchronize_disk_cache};

#[derive(Debug)]
pub(super) struct MacDevice {
    file: File,
    path: PathBuf,
    identity: DiskNode,
    writable: bool,
    buffered: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct DiskNode {
    directory_device: u64,
    inode: u64,
    device: u64,
}

impl MacDevice {
    pub(super) fn open(path: &Path, access: DeviceAccess) -> io::Result<DeviceSource<Self>> {
        let selection = disk_path(path)?;
        let writable = access == DeviceAccess::ExclusiveWrite;
        let identity = DiskNode::of(&fs::symlink_metadata(path)?)?;
        // Darwin passes O_EXLOCK through the BSD disk layer to the native
        // I/O Kit storage access lock. O_NONBLOCK also avoids waiting on a
        // competing advisory lock on the vnode.
        let flags = libc::O_NONBLOCK | libc::O_NOFOLLOW | if writable { libc::O_EXLOCK } else { 0 };
        let file = File::options()
            .read(true)
            .write(writable)
            .custom_flags(flags)
            .open(path)?;
        let buffered = file.metadata()?.file_type().is_block_device();
        let mut disk = Self {
            file,
            identity,
            path: path.to_path_buf(),
            writable,
            buffered,
        };
        let geometry = disk.probe()?;
        let kind =
            if selection == DeviceKind::Physical && disk_is_virtual(&disk.file)? == Some(false) {
                DeviceKind::Physical
            } else {
                DeviceKind::Logical
            };
        DeviceSource::new(
            disk,
            DeviceCapabilities {
                kind,
                access,
                geometry,
                removable: None,
            },
        )
    }

    fn probe(&mut self) -> io::Result<DeviceGeometry> {
        if DiskNode::of(&self.file.metadata()?)? != self.identity
            || DiskNode::of(&fs::symlink_metadata(&self.path)?)? != self.identity
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "selected macOS disk changed",
            ));
        }
        let observed = probe_disk(&self.file)?;
        if self.writable && !disk_is_writable(&self.file)? {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "macOS disk is read-only",
            ));
        }
        if observed.length > i64::MAX as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "macOS disk exceeds its seek range",
            ));
        }
        DeviceGeometry::new(
            observed.length,
            observed.logical_sector as usize,
            observed.physical_sector.map(|sector| sector as usize),
            observed.logical_sector as usize,
        )
    }
}

impl DiskNode {
    fn of(metadata: &Metadata) -> io::Result<Self> {
        if !metadata.file_type().is_block_device() && !metadata.file_type().is_char_device() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a macOS disk device node",
            ));
        }
        Ok(Self {
            directory_device: metadata.dev(),
            inode: metadata.ino(),
            device: metadata.rdev(),
        })
    }
}

impl DeviceIo for MacDevice {
    fn validate(&mut self, expected: DeviceCapabilities) -> io::Result<()> {
        if self.probe()? != expected.geometry {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "macOS disk geometry changed",
            ));
        }
        Ok(())
    }

    fn read_aligned(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<()> {
        self.file.read_exact_at(output, offset.get())
    }

    fn write_aligned(&mut self, offset: FileOffset, bytes: &[u8]) -> io::Result<usize> {
        if !self.writable {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        self.file.write_at(bytes, offset.get())
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.writable {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        if self.buffered {
            self.file.sync_all()?;
        }
        synchronize_disk_cache(&self.file)
    }
}

fn disk_path(path: &Path) -> io::Result<DeviceKind> {
    if path.parent() == Some(Path::new("/dev"))
        && let Some(name) = path.file_name().and_then(|name| name.to_str())
        && let Some(parts) = name
            .strip_prefix("disk")
            .or_else(|| name.strip_prefix("rdisk"))
    {
        let mut parts = parts.split('s');
        let disk = parts.next().unwrap();
        let slice = parts.next();
        let snapshot = parts.next();
        let digits =
            |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        if digits(disk)
            && slice.is_none_or(digits)
            && snapshot.is_none_or(digits)
            && parts.next().is_none()
        {
            return Ok(if slice.is_some() {
                DeviceKind::Logical
            } else {
                DeviceKind::Physical
            });
        }
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "expected an explicit /dev/disk or /dev/rdisk node",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_darwin_disk_node_names_are_selected() {
        for path in [
            "/dev/disk3",
            "/dev/rdisk3",
            "/dev/disk3s1",
            "/dev/rdisk3s1s2",
        ] {
            assert!(disk_path(Path::new(path)).is_ok(), "{path}");
        }
        for path in [
            "/dev/zero",
            "/tmp/disk3",
            "/dev/disk",
            "/dev/rdisk3s",
            "/dev/disk3s1s2s3",
        ] {
            assert_eq!(
                disk_path(Path::new(path)).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }
}
