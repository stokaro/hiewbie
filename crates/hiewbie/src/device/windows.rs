use std::{fs::File, io, os::windows::fs::FileExt, path::Path};

use hiewbie_core::{
    FileOffset,
    device::{
        DeviceAccess, DeviceCapabilities, DeviceGeometry, DeviceIo, DeviceKind, DeviceSource,
    },
};
use hiewbie_windows_metadata::{
    DeviceProbe, allow_device_volume_tail, check_offline_disk, lock_device_volume,
    open_device_handle, probe_device,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Selection {
    Physical(u32),
    Volume,
}

#[derive(Debug)]
pub struct WindowsDevice {
    file: File,
    probe: DeviceProbe,
    exclusive_disk: bool,
    buffer_alignment: usize,
    buffer: Vec<u8>,
}

impl WindowsDevice {
    pub fn open(path: impl AsRef<Path>, access: DeviceAccess) -> io::Result<DeviceSource<Self>> {
        let path = path.as_ref();
        let selection = selected_path(path)?;
        let write = access == DeviceAccess::ExclusiveWrite;
        let exclusive_disk = write && matches!(selection, Selection::Physical(_));
        let file = open_device_handle(path, write, exclusive_disk)?;
        let probe = probe_device(&file)?;
        let kind = match selection {
            Selection::Physical(number) => {
                if number != probe.disk_number() {
                    return Err(io::Error::other("Windows physical disk number changed"));
                }
                DeviceKind::Physical
            }
            Selection::Volume => DeviceKind::Logical,
        };
        if write && (!probe.has_device_id() || probe.removable != Some(false)) {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Windows device writes require identified fixed media",
            ));
        }
        let geometry = DeviceGeometry::new(
            probe.length,
            probe.logical_sector as usize,
            probe.physical_sector.map(|sector| sector as usize),
            probe.logical_sector as usize,
        )?;
        if exclusive_disk {
            check_offline_disk(&file)?;
        }
        if selection == Selection::Volume {
            if write {
                lock_device_volume(&file)?;
            }
            allow_device_volume_tail(&file)?;
        }
        if probe_device(&file)? != probe {
            return Err(io::Error::other("Windows device changed while opening"));
        }
        let capabilities = DeviceCapabilities {
            kind,
            access,
            geometry,
            removable: probe.removable,
        };
        let buffer_alignment = geometry.physical_sector().unwrap_or(64 * 1024);
        DeviceSource::new(
            Self {
                file,
                probe,
                exclusive_disk,
                buffer_alignment,
                buffer: Vec::new(),
            },
            capabilities,
        )
    }

    fn aligned_buffer(
        buffer: &mut Vec<u8>,
        alignment: usize,
        length: usize,
    ) -> io::Result<&mut [u8]> {
        let capacity = length.checked_add(alignment - 1).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "Windows device transfer size overflow",
            )
        })?;
        if capacity > buffer.len() {
            buffer
                .try_reserve_exact(capacity - buffer.len())
                .map_err(io::Error::other)?;
            buffer.resize(capacity, 0);
        }
        let skip = buffer.as_ptr().align_offset(alignment);
        Ok(&mut buffer[skip..skip + length])
    }
}

impl DeviceIo for WindowsDevice {
    fn validate(&mut self, _: DeviceCapabilities) -> io::Result<()> {
        if probe_device(&self.file)? != self.probe {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "selected Windows device changed",
            ));
        }
        if self.exclusive_disk {
            check_offline_disk(&self.file)?;
        }
        Ok(())
    }

    fn read_aligned(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<()> {
        let buffer = Self::aligned_buffer(&mut self.buffer, self.buffer_alignment, out.len())?;
        if self.file.seek_read(buffer, offset.get())? != buffer.len() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "short Windows device read",
            ));
        }
        out.copy_from_slice(buffer);
        Ok(())
    }

    fn write_aligned(&mut self, offset: FileOffset, bytes: &[u8]) -> io::Result<usize> {
        let buffer = Self::aligned_buffer(&mut self.buffer, self.buffer_alignment, bytes.len())?;
        buffer.copy_from_slice(bytes);
        self.file.seek_write(buffer, offset.get())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.sync_all()
    }
}

fn selected_path(path: &Path) -> io::Result<Selection> {
    if let Some(text) = path.to_str() {
        let canonical = text.to_ascii_lowercase();
        if let Some(name) = canonical.strip_prefix(r"\\.\") {
            if let Some(digits) = name.strip_prefix("physicaldrive")
                && !digits.is_empty()
                && digits.bytes().all(|byte| byte.is_ascii_digit())
                && let Ok(number) = digits.parse()
            {
                return Ok(Selection::Physical(number));
            }
            if matches!(name.as_bytes(), [b'a'..=b'z', b':']) {
                return Ok(Selection::Volume);
            }
        }
        if let Some(guid) = canonical
            .strip_prefix(r"\\?\volume{")
            .and_then(|name| name.strip_suffix('}'))
            && guid.len() == 36
            && guid.bytes().enumerate().all(|(index, byte)| {
                if matches!(index, 8 | 13 | 18 | 23) {
                    byte == b'-'
                } else {
                    byte.is_ascii_hexdigit()
                }
            })
        {
            return Ok(Selection::Volume);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "expected an explicit Windows physical disk, drive-letter volume, or volume GUID path",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_explicit_disk_and_volume_names() {
        for (path, expected) in [
            (r"\\.\PhysicalDrive42", Selection::Physical(42)),
            (r"\\.\X:", Selection::Volume),
            (
                r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}",
                Selection::Volume,
            ),
        ] {
            assert_eq!(selected_path(Path::new(path)).unwrap(), expected);
        }
        for path in [
            r"C:\regular.bin",
            r"\\.\X:\",
            r"\\.\PhysicalDrive+1",
            r"\\.\PhysicalDrive4294967296",
            r"\\?\GLOBALROOT\Device\Harddisk0",
            r"\\.\pipe\storage",
            r"\\?\Volume{foo}",
            r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\",
        ] {
            assert_eq!(
                selected_path(Path::new(path)).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }
}
