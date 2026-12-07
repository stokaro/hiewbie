use std::{
    fs::{self, File, Metadata},
    io::{self, Seek, SeekFrom},
    os::{
        fd::AsRawFd,
        unix::fs::{FileExt, FileTypeExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

use hiewbie_core::{
    FileOffset,
    device::{
        DeviceAccess, DeviceCapabilities, DeviceGeometry, DeviceIo, DeviceKind, DeviceSource,
    },
};
use rustix::fs::{Mode, OFlags, ioctl_blkpbszget, ioctl_blksszget};

#[derive(Debug)]
pub struct LinuxDevice {
    file: File,
    selection: PathBuf,
    identity: DeviceIdentity,
    sysfs: PathBuf,
    disk_sequence: Option<u64>,
    access: DeviceAccess,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct DeviceIdentity {
    node_fs: u64,
    node_inode: u64,
    number: u64,
}

impl LinuxDevice {
    /// Open an explicit block-device path. Linux `O_EXCL` claims devices for
    /// writes and returns EBUSY for mounted or otherwise claimed devices.
    pub fn open(path: impl AsRef<Path>, access: DeviceAccess) -> io::Result<DeviceSource<Self>> {
        let writable = match access {
            DeviceAccess::ReadOnly => false,
            DeviceAccess::ExclusiveWrite => true,
            DeviceAccess::AdvisoryWrite => {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "Linux block device writes require an exclusive claim",
                ));
            }
        };
        let selection = std::path::absolute(path)?;
        // Pin the node without opening it for I/O until its type is checked.
        // The procfs descriptor link opens exactly that node even if the
        // selected directory entry changes before the data handle opens.
        let node = File::from(rustix::fs::open(
            &selection,
            OFlags::PATH | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        let identity = DeviceIdentity::read(&node.metadata()?)?;
        let sysfs = fs::canonicalize(format!(
            "/sys/dev/block/{}:{}",
            rustix::fs::major(identity.number),
            rustix::fs::minor(identity.number)
        ))?;
        let disk_sequence = disk_sequence(&sysfs)?;
        if writable && disk_sequence.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Linux device writes require a kernel disk sequence identifier",
            ));
        }
        let flags = libc::O_NONBLOCK | if writable { libc::O_EXCL } else { 0 };
        let file = File::options()
            .read(true)
            .write(writable)
            .custom_flags(flags)
            .open(format!("/proc/self/fd/{}", node.as_raw_fd()))?;
        let mut adapter = Self {
            file,
            selection,
            identity,
            sysfs,
            disk_sequence,
            access,
        };
        let capabilities = adapter.probe()?;
        DeviceSource::new(adapter, capabilities)
    }

    fn probe(&mut self) -> io::Result<DeviceCapabilities> {
        if DeviceIdentity::read(&self.file.metadata()?)? != self.identity
            || DeviceIdentity::read(&fs::metadata(&self.selection)?)? != self.identity
            || disk_sequence(&self.sysfs)? != self.disk_sequence
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "selected Linux device changed",
            ));
        }
        if self.access == DeviceAccess::ExclusiveWrite && read_number(&self.sysfs.join("ro"))? != 0
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Linux device is read-only",
            ));
        }
        let logical_sector = ioctl_blksszget(&self.file)? as usize;
        let physical_sector = ioctl_blkpbszget(&self.file)? as usize;
        let length = self.file.seek(SeekFrom::End(0))?;
        let geometry = DeviceGeometry::new(
            length,
            logical_sector,
            Some(physical_sector),
            logical_sector,
        )?;
        let partition = is_partition(&self.sysfs)?;
        let logical = partition || self.sysfs.starts_with("/sys/devices/virtual/block");
        let disk = whole_disk(&self.sysfs, partition);
        let removable = read_optional_number(&disk.join("removable"))?.map(|value| value != 0);
        Ok(DeviceCapabilities {
            kind: if logical {
                DeviceKind::Logical
            } else {
                DeviceKind::Physical
            },
            access: self.access,
            geometry,
            removable,
        })
    }
}

impl DeviceIdentity {
    fn read(metadata: &Metadata) -> io::Result<Self> {
        if !metadata.file_type().is_block_device() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a Linux block device",
            ));
        }
        Ok(Self {
            node_fs: metadata.dev(),
            node_inode: metadata.ino(),
            number: metadata.rdev(),
        })
    }
}

impl DeviceIo for LinuxDevice {
    fn validate(&mut self, expected: DeviceCapabilities) -> io::Result<()> {
        if self.probe()? != expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Linux device geometry or capabilities changed",
            ));
        }
        Ok(())
    }

    fn read_aligned(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<()> {
        self.file.read_exact_at(out, offset.get())
    }

    fn write_aligned(&mut self, offset: FileOffset, bytes: &[u8]) -> io::Result<usize> {
        self.file.write_at(bytes, offset.get())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.sync_all()
    }
}

fn is_partition(path: &Path) -> io::Result<bool> {
    path.join("partition").try_exists()
}

fn whole_disk(path: &Path, partition: bool) -> &Path {
    if partition {
        path.parent().unwrap_or(path)
    } else {
        path
    }
}

fn disk_sequence(path: &Path) -> io::Result<Option<u64>> {
    let disk = whole_disk(path, is_partition(path)?);
    read_optional_number(&disk.join("diskseq"))
}

fn read_number(path: &Path) -> io::Result<u64> {
    fs::read_to_string(path)?
        .trim()
        .parse()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn read_optional_number(path: &Path) -> io::Result<Option<u64>> {
    match read_number(path) {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::{ByteSource, Patch};

    #[test]
    fn refuses_ordinary_files_in_device_mode() {
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(file.path(), b"ordinary file").unwrap();
        for access in [DeviceAccess::ReadOnly, DeviceAccess::ExclusiveWrite] {
            assert_eq!(
                LinuxDevice::open(file.path(), access).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
        assert_eq!(
            LinuxDevice::open(file.path(), DeviceAccess::AdvisoryWrite)
                .unwrap_err()
                .kind(),
            io::ErrorKind::Unsupported
        );
        assert_eq!(fs::read(file.path()).unwrap(), b"ordinary file");
    }

    /// Run only inside a disposable Linux VM, through the loop fixture script.
    #[test]
    #[ignore = "requires an isolated Linux guest with a generated loop device"]
    fn disposable_linux_loop_reopen_preserves_unedited_bytes() {
        use std::{env, os::unix::fs::MetadataExt};

        let fixture = fs::canonicalize(env::var_os("HIEWBIE_LOOP_FIXTURE").unwrap()).unwrap();
        let selection = PathBuf::from(env::var_os("HIEWBIE_LOOP_SELECTION").unwrap());
        let metadata = fs::metadata(&selection).unwrap();
        let major = rustix::fs::major(metadata.rdev());
        let minor = rustix::fs::minor(metadata.rdev());
        let sysfs = fs::canonicalize(format!("/sys/dev/block/{major}:{minor}")).unwrap();
        assert!(sysfs.starts_with("/sys/devices/virtual/block"));
        let backing = fs::read_to_string(sysfs.join("loop/backing_file")).unwrap();
        assert_eq!(fs::canonicalize(backing.trim_end()).unwrap(), fixture);
        assert_eq!(fs::metadata(&fixture).unwrap().len(), 2 * 1024 * 1024);
        let original = fs::read(&fixture).unwrap();
        assert!(original.iter().all(|&byte| byte == 0x11));

        let mut read = LinuxDevice::open(&selection, DeviceAccess::ReadOnly).unwrap();
        assert_eq!(read.capabilities().kind, DeviceKind::Logical);
        assert_eq!(read.capabilities().geometry.length(), original.len() as u64);
        assert_eq!(read.read_at(FileOffset::new(511), &mut [0; 2]).unwrap(), 2);
        drop(read);

        let edit = Patch {
            offset: FileOffset::new(511),
            bytes: vec![0x21, 0x22],
        };
        let mut writer = LinuxDevice::open(&selection, DeviceAccess::ExclusiveWrite).unwrap();
        let second_writer =
            LinuxDevice::open(&selection, DeviceAccess::ExclusiveWrite).unwrap_err();
        assert_eq!(second_writer.raw_os_error(), Some(libc::EBUSY));
        writer.write_patches(&[edit], |_| Ok(())).unwrap();
        drop(writer);

        let mut reopened = LinuxDevice::open(&selection, DeviceAccess::ReadOnly).unwrap();
        let mut readback = [0; 4];
        reopened
            .read_at(FileOffset::new(510), &mut readback)
            .unwrap();
        assert_eq!(readback, [0x11, 0x21, 0x22, 0x11]);
        let mut expected = original;
        expected[511..513].copy_from_slice(&[0x21, 0x22]);
        assert_eq!(fs::read(&fixture).unwrap(), expected);
    }
}
