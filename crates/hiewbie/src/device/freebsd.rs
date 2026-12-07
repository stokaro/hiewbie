use std::{
    fs::{self, File, Metadata, TryLockError},
    io,
    os::unix::fs::{FileExt, FileTypeExt, MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

use hiewbie_core::{
    FileOffset,
    device::{
        DeviceAccess, DeviceCapabilities, DeviceGeometry, DeviceIo, DeviceKind, DeviceSource,
    },
};
use hiewbie_unix_device::freebsd as geom;

use super::DeviceOpenMode;

#[derive(Debug)]
pub(super) struct FreeBsdDevice {
    file: File,
    // Keep the read handle's advisory lock while the write handle is open.
    claim: Option<File>,
    path: PathBuf,
    name: String,
    identity: DeviceNode,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct DeviceNode {
    filesystem: u64,
    inode: u64,
    device: u64,
}

impl FreeBsdDevice {
    pub(super) fn open(path: &Path, mode: DeviceOpenMode) -> io::Result<DeviceSource<Self>> {
        let name = selected_provider(path)?;
        let inventory = geom::topology()?;
        let class = provider_class(&inventory, name)?;
        let identity = DeviceNode::inspect(&fs::symlink_metadata(path)?)?;
        if fs::canonicalize(path)? != path {
            return Err(invalid("select the canonical FreeBSD GEOM device path"));
        }
        let reader = open_handle(path, false)?;
        check_handle(&reader, name, identity)?;
        let writable = mode == DeviceOpenMode::Write;
        let (file, claim, access) = if writable {
            if !matches!(class, "DISK" | "MD" | "PART") {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    format!("FreeBSD GEOM {class} providers are inspection-only"),
                ));
            }
            reader.try_lock().map_err(|error| match error {
                TryLockError::WouldBlock => busy(),
                TryLockError::Error(error) => error,
            })?;
            require_safe_write_state(name, 0)?;
            let writer = open_handle(path, true)?;
            check_handle(&writer, name, identity)?;
            require_safe_write_state(name, 1)?;
            (writer, Some(reader), DeviceAccess::AdvisoryWrite)
        } else {
            (reader, None, DeviceAccess::ReadOnly)
        };
        let geometry = probe_geometry(&file)?;
        let disk = Self {
            file,
            claim,
            path: path.to_path_buf(),
            name: name.into(),
            identity,
        };
        DeviceSource::new(
            disk,
            DeviceCapabilities {
                kind: if class == "DISK" {
                    DeviceKind::Physical
                } else {
                    DeviceKind::Logical
                },
                access,
                geometry,
                removable: None,
            },
        )
    }
}

impl DeviceIo for FreeBsdDevice {
    fn validate(&mut self, expected: DeviceCapabilities) -> io::Result<()> {
        check_handle(&self.file, &self.name, self.identity)?;
        if DeviceNode::inspect(&fs::symlink_metadata(&self.path)?)? != self.identity
            || probe_geometry(&self.file)? != expected.geometry
        {
            return Err(disconnected());
        }
        Ok(())
    }

    fn validate_write_access(&mut self) -> io::Result<()> {
        if self.claim.is_none() {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        require_safe_write_state(&self.name, 1)
    }

    fn read_aligned(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<()> {
        self.file.read_exact_at(output, offset.get())
    }

    fn write_aligned(&mut self, offset: FileOffset, bytes: &[u8]) -> io::Result<usize> {
        self.file.write_at(bytes, offset.get())
    }

    fn flush(&mut self) -> io::Result<()> {
        geom::flush(&self.file)
    }
}

fn selected_provider(path: &Path) -> io::Result<&str> {
    let relative = path
        .strip_prefix("/dev")
        .map_err(|_| invalid("select an explicit FreeBSD GEOM path under /dev"))?;
    let name = relative
        .to_str()
        .filter(|name| !name.is_empty() && name.len() < 1024)
        .filter(|name| {
            name.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.')
            })
        })
        .filter(|_| {
            relative
                .components()
                .all(|component| matches!(component, Component::Normal(_)))
        })
        .ok_or_else(|| invalid("invalid FreeBSD GEOM provider name"))?;
    Ok(name)
}

fn provider_class<'a>(inventory: &'a str, name: &str) -> io::Result<&'a str> {
    for row in inventory.lines() {
        let mut fields = row.split_ascii_whitespace();
        let (Some(_level), Some(class), Some(provider)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if provider == name {
            return Ok(class);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "FreeBSD path is outside the disk-backed GEOM provider topology",
    ))
}

// GEOM's kernel XML serializer emits the provider mode and name together,
// directly below the provider's id and geom reference. Compare the entire
// name record so similarly named providers and aliases cannot satisfy a claim.
fn provider_mode(report: &str, name: &str) -> io::Result<(u32, u32)> {
    let name_record = format!("\t  <name>{name}</name>");
    let mut matched = None;
    for provider in report.split("\n\t<provider id=\"").skip(1) {
        let mut lines = provider.lines().skip(2);
        let (Some(mode), Some(record)) = (lines.next(), lines.next()) else {
            continue;
        };
        if record != name_record {
            continue;
        }
        let counts = mode
            .strip_prefix("\t  <mode>r")
            .and_then(|value| value.strip_suffix("</mode>"))
            .and_then(|value| value.split_once('w'))
            .and_then(|(readers, value)| {
                let _ = readers.parse::<u32>().ok()?;
                let (writes, exclusive) = value.split_once('e')?;
                Some((writes.parse::<u32>().ok()?, exclusive.parse::<u32>().ok()?))
            })
            .ok_or_else(|| invalid("invalid FreeBSD GEOM provider access counts"))?;
        if matched.replace(counts).is_some() {
            return Err(invalid("ambiguous FreeBSD GEOM provider access counts"));
        }
    }
    matched.ok_or_else(disconnected)
}

fn require_safe_write_state(name: &str, expected_writers: u32) -> io::Result<()> {
    if !geom::writable_checks_enabled()? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "FreeBSD GEOM sharing checks are disabled by kern.geom.debugflags",
        ));
    }
    if provider_mode(&geom::access_report()?, name)? != (expected_writers, 0) {
        return Err(busy());
    }
    Ok(())
}

fn open_handle(path: &Path, writable: bool) -> io::Result<File> {
    File::options()
        .read(true)
        .write(writable)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
}

fn check_handle(file: &File, name: &str, identity: DeviceNode) -> io::Result<()> {
    if DeviceNode::inspect(&file.metadata()?)? != identity || geom::provider_name(file)? != name {
        return Err(disconnected());
    }
    Ok(())
}

fn probe_geometry(file: &File) -> io::Result<DeviceGeometry> {
    let geometry = geom::probe(file)?;
    let sector = geometry.logical_sector as usize;
    DeviceGeometry::new(geometry.length, sector, None, sector)
}

impl DeviceNode {
    fn inspect(metadata: &Metadata) -> io::Result<Self> {
        if !metadata.file_type().is_char_device() {
            return Err(invalid("expected a FreeBSD GEOM character device"));
        }
        Ok(Self {
            filesystem: metadata.dev(),
            inode: metadata.ino(),
            device: metadata.rdev(),
        })
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn disconnected() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotConnected,
        "selected FreeBSD provider changed",
    )
}

fn busy() -> io::Error {
    io::Error::new(
        io::ErrorKind::ResourceBusy,
        "FreeBSD GEOM provider already has a writer, an exclusive consumer, or an advisory lock",
    )
}
