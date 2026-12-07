use std::{fs::File, io, os::fd::AsRawFd};

use super::Geometry;

// Darwin's _IOR encodes the output width, group, and selector in one word.
// The selectors below are defined in the macOS SDK's sys/disk.h.
const fn disk_read(size: usize, selector: u8) -> libc::c_ulong {
    0x4000_0000
        | ((size as libc::c_ulong) << 16)
        | ((b'd' as libc::c_ulong) << 8)
        | selector as libc::c_ulong
}

const LOGICAL_BLOCK_SIZE: libc::c_ulong = disk_read(size_of::<u32>(), 24);
const BLOCK_COUNT: libc::c_ulong = disk_read(size_of::<u64>(), 25);
const PHYSICAL_BLOCK_SIZE: libc::c_ulong = disk_read(size_of::<u32>(), 77);
const IS_WRITABLE: libc::c_ulong = disk_read(size_of::<u32>(), 29);
// This optional classifier is defined in the kernel section of XNU's sys/disk.h.
const IS_VIRTUAL: libc::c_ulong = disk_read(size_of::<u32>(), 72);
const SYNCHRONIZE_CACHE: libc::c_ulong = 0x2000_0000 | ((b'd' as libc::c_ulong) << 8) | 22;

/// Query the selected BSD disk node without invoking a mount or filesystem API.
pub fn probe_disk(file: &File) -> io::Result<Geometry> {
    let mut logical_sector = 0u32;
    let mut count = 0u64;
    let mut physical_sector = 0u32;
    // SAFETY: Each output points to a live, correctly aligned integer with
    // the width encoded in the corresponding Darwin disk ioctl.
    unsafe {
        ioctl_read(file, LOGICAL_BLOCK_SIZE, &raw mut logical_sector)?;
        ioctl_read(file, BLOCK_COUNT, &raw mut count)?;
        match ioctl_read(file, PHYSICAL_BLOCK_SIZE, &raw mut physical_sector) {
            Ok(()) => {}
            Err(error) if matches!(error.raw_os_error(), Some(libc::ENOTTY | libc::ENOTSUP)) => {}
            Err(error) => return Err(error),
        }
    }
    let length = count
        .checked_mul(u64::from(logical_sector))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "macOS disk geometry overflows a byte offset",
            )
        })?;
    Ok(Geometry {
        length,
        logical_sector,
        physical_sector: (physical_sector != 0).then_some(physical_sector),
    })
}

/// Check the medium's current write capability through the selected handle.
pub fn disk_is_writable(file: &File) -> io::Result<bool> {
    let mut writable = 0u32;
    // SAFETY: DKIOCISWRITABLE writes one uint32_t.
    unsafe { ioctl_read(file, IS_WRITABLE, &raw mut writable)? };
    Ok(writable != 0)
}

/// Return the virtual media flag when the storage driver exposes it.
pub fn disk_is_virtual(file: &File) -> io::Result<Option<bool>> {
    let mut virtual_media = 0u32;
    // SAFETY: DKIOCISVIRTUAL writes one uint32_t.
    match unsafe { ioctl_read(file, IS_VIRTUAL, &raw mut virtual_media) } {
        Ok(()) => Ok(Some(virtual_media != 0)),
        Err(error) if matches!(error.raw_os_error(), Some(libc::ENOTTY | libc::ENOTSUP)) => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Flush the drive cache to the selected medium.
pub fn synchronize_disk_cache(file: &File) -> io::Result<()> {
    // SAFETY: DKIOCSYNCHRONIZECACHE has no input or output buffer.
    if unsafe {
        libc::ioctl(
            file.as_raw_fd(),
            SYNCHRONIZE_CACHE,
            std::ptr::null_mut::<u8>(),
        )
    } == -1
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// The caller supplies the output width and alignment for this disk selector.
unsafe fn ioctl_read<T>(file: &File, request: libc::c_ulong, out: *mut T) -> io::Result<()> {
    // SAFETY: The caller guarantees that the live integer matches the request.
    if unsafe { libc::ioctl(file.as_raw_fd(), request, out) } == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
