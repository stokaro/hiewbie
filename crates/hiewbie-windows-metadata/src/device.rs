use std::{
    fs::File,
    io,
    mem::offset_of,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    ptr,
};

use windows_sys::Win32::{
    Foundation::{ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED},
    Storage::FileSystem::{FILE_FLAG_NO_BUFFERING, FILE_SHARE_READ, FILE_SHARE_WRITE},
    System::{
        IO::DeviceIoControl,
        Ioctl::{
            DISK_ATTRIBUTE_OFFLINE, DISK_ATTRIBUTE_READ_ONLY, DISK_GEOMETRY,
            FSCTL_ALLOW_EXTENDED_DASD_IO, FSCTL_LOCK_VOLUME, FixedMedia as FIXED_MEDIA,
            GET_DISK_ATTRIBUTES, IOCTL_DISK_GET_DISK_ATTRIBUTES, IOCTL_DISK_GET_DRIVE_GEOMETRY,
            IOCTL_DISK_GET_LENGTH_INFO, IOCTL_STORAGE_GET_DEVICE_NUMBER_EX,
            IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, RemovableMedia as REMOVABLE_MEDIA,
            STORAGE_ACCESS_ALIGNMENT_DESCRIPTOR, STORAGE_DEVICE_NUMBER_EX, STORAGE_PROPERTY_QUERY,
            StorageAccessAlignmentProperty,
        },
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeviceProbe {
    pub length: u64,
    pub logical_sector: u32,
    pub physical_sector: Option<u32>,
    pub removable: Option<bool>,
    identity: DeviceIdentity,
}

impl DeviceProbe {
    pub const fn disk_number(&self) -> u32 {
        self.identity.number
    }

    pub fn has_device_id(&self) -> bool {
        self.identity.guid != [0; 16]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct DeviceIdentity {
    number: u32,
    partition: u32,
    guid: [u8; 16],
}

/// Open an already checked native DASD path without synchronous I/O caching.
pub fn open_device_handle(path: &Path, write: bool, exclusive: bool) -> io::Result<File> {
    let share = if exclusive {
        0
    } else {
        FILE_SHARE_READ | FILE_SHARE_WRITE
    };
    File::options()
        .read(true)
        .write(write)
        .share_mode(share)
        .custom_flags(FILE_FLAG_NO_BUFFERING)
        .open(path)
}

/// Read geometry and the storage stack's device identity using the open handle.
pub fn probe_device(file: &File) -> io::Result<DeviceProbe> {
    let number = read_control::<{ size_of::<STORAGE_DEVICE_NUMBER_EX>() }>(
        file,
        IOCTL_STORAGE_GET_DEVICE_NUMBER_EX,
        &[],
    )?;
    let guid_offset = offset_of!(STORAGE_DEVICE_NUMBER_EX, DeviceGuid);
    let identity = DeviceIdentity {
        number: word(&number, offset_of!(STORAGE_DEVICE_NUMBER_EX, DeviceNumber)),
        partition: word(
            &number,
            offset_of!(STORAGE_DEVICE_NUMBER_EX, PartitionNumber),
        ),
        guid: number[guid_offset..guid_offset + 16].try_into().unwrap(),
    };
    let length = read_control::<8>(file, IOCTL_DISK_GET_LENGTH_INFO, &[])?;
    let length = u64::try_from(i64::from_ne_bytes(length)).map_err(|_| {
        io::Error::new(io::ErrorKind::InvalidData, "negative Windows device length")
    })?;
    let geometry =
        read_control::<{ size_of::<DISK_GEOMETRY>() }>(file, IOCTL_DISK_GET_DRIVE_GEOMETRY, &[])?;
    let logical_sector = word(&geometry, offset_of!(DISK_GEOMETRY, BytesPerSector));
    let media = word(&geometry, offset_of!(DISK_GEOMETRY, MediaType));
    let removable = match media as i32 {
        REMOVABLE_MEDIA => Some(true),
        FIXED_MEDIA => Some(false),
        _ => None,
    };

    let mut query = [0; size_of::<STORAGE_PROPERTY_QUERY>()];
    let property = offset_of!(STORAGE_PROPERTY_QUERY, PropertyId);
    let kind = offset_of!(STORAGE_PROPERTY_QUERY, QueryType);
    query[property..property + 4].copy_from_slice(&StorageAccessAlignmentProperty.to_ne_bytes());
    query[kind..kind + 4].copy_from_slice(&PropertyStandardQuery.to_ne_bytes());
    let physical_sector = match read_control::<{ size_of::<STORAGE_ACCESS_ALIGNMENT_DESCRIPTOR>() }>(
        file,
        IOCTL_STORAGE_QUERY_PROPERTY,
        &query,
    ) {
        Ok(alignment) => {
            let logical = word(
                &alignment,
                offset_of!(STORAGE_ACCESS_ALIGNMENT_DESCRIPTOR, BytesPerLogicalSector),
            );
            if logical != 0 && logical != logical_sector {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Windows sector queries disagree",
                ));
            }
            let physical = word(
                &alignment,
                offset_of!(STORAGE_ACCESS_ALIGNMENT_DESCRIPTOR, BytesPerPhysicalSector),
            );
            (physical != 0).then_some(physical)
        }
        Err(error)
            if error.raw_os_error().is_some_and(|code| {
                [
                    ERROR_INVALID_FUNCTION,
                    ERROR_INVALID_PARAMETER,
                    ERROR_NOT_SUPPORTED,
                ]
                .contains(&(code as u32))
            }) =>
        {
            None
        }
        Err(error) => return Err(error),
    };
    Ok(DeviceProbe {
        length,
        logical_sector,
        physical_sector,
        removable,
        identity,
    })
}

/// A physical write requires an offline, writable disk. No disk attributes change.
pub fn check_offline_disk(file: &File) -> io::Result<()> {
    let attributes = read_control::<{ size_of::<GET_DISK_ATTRIBUTES>() }>(
        file,
        IOCTL_DISK_GET_DISK_ATTRIBUTES,
        &[],
    )?;
    let offset = offset_of!(GET_DISK_ATTRIBUTES, Attributes);
    let flags = u64::from_ne_bytes(attributes[offset..offset + 8].try_into().unwrap());
    if flags & DISK_ATTRIBUTE_OFFLINE == 0 || flags & DISK_ATTRIBUTE_READ_ONLY != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "physical disk writes require an offline, writable disk",
        ));
    }
    Ok(())
}

/// Lock a logical volume for this handle. Closing the handle releases the lock.
pub fn lock_device_volume(file: &File) -> io::Result<()> {
    read_control::<0>(file, FSCTL_LOCK_VOLUME, &[])?;
    Ok(())
}

/// Permit transfers to the last volume sectors after validating its geometry.
pub fn allow_device_volume_tail(file: &File) -> io::Result<()> {
    // The device adapter separately bounds all offsets to the probed volume.
    read_control::<0>(file, FSCTL_ALLOW_EXTENDED_DASD_IO, &[])?;
    Ok(())
}

fn word(data: &[u8], offset: usize) -> u32 {
    u32::from_ne_bytes(data[offset..offset + 4].try_into().unwrap())
}

fn read_control<const SIZE: usize>(file: &File, code: u32, input: &[u8]) -> io::Result<[u8; SIZE]> {
    let mut output = [0; SIZE];
    let input_ptr = if input.is_empty() {
        ptr::null()
    } else {
        input.as_ptr().cast()
    };
    let output_ptr = if SIZE == 0 {
        ptr::null_mut()
    } else {
        output.as_mut_ptr().cast()
    };
    let input_len = u32::try_from(input.len()).map_err(io::Error::other)?;
    let output_len = u32::try_from(SIZE).map_err(io::Error::other)?;
    let mut returned = 0;
    // SAFETY: File owns a synchronous handle and both byte buffers have the
    // stated size. DeviceIoControl completes before either buffer goes away.
    let success = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            code,
            input_ptr,
            input_len,
            output_ptr,
            output_len,
            &mut returned,
            ptr::null_mut(),
        )
    };
    if success == 0 {
        return Err(io::Error::last_os_error());
    }
    if returned != output_len {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unexpected Windows device control reply length",
        ));
    }
    Ok(output)
}
