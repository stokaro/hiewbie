//! FreeBSD GEOM sysctls and disk ioctls on explicitly selected providers.

use std::{ffi::CStr, fs::File, io, os::fd::AsRawFd, ptr};

use crate::Geometry;

const MAX_GEOM_REPORT: usize = 4 * 1024 * 1024;
const MAXPATHLEN: usize = 1024;
const IOC_OUT: libc::c_ulong = 0x4000_0000;
const IOC_VOID: libc::c_ulong = 0x2000_0000;

// FreeBSD sys/disk.h and sys/ioccom.h. off_t is signed 64-bit on both
// supported FreeBSD targets.
const fn disk_read<T>(request: libc::c_ulong) -> libc::c_ulong {
    IOC_OUT | ((size_of::<T>() as libc::c_ulong) << 16) | (b'd' as libc::c_ulong) << 8 | request
}

pub fn probe(file: &File) -> io::Result<Geometry> {
    let mut length: libc::off_t = 0;
    let mut sector = 0u32;
    // SAFETY: Both requests write only their declared scalar to valid storage.
    unsafe {
        ioctl_status(libc::ioctl(
            file.as_raw_fd(),
            disk_read::<libc::off_t>(129),
            &raw mut length,
        ))?;
        ioctl_status(libc::ioctl(
            file.as_raw_fd(),
            disk_read::<u32>(128),
            &raw mut sector,
        ))?;
    }
    let length = u64::try_from(length).map_err(|_| invalid("negative FreeBSD provider length"))?;
    Ok(Geometry {
        length,
        logical_sector: sector,
        // DIOCGSTRIPESIZE describes write granularity, including composite
        // providers. GEOM does not promise that it is a physical sector size.
        physical_sector: None,
    })
}

pub fn provider_name(file: &File) -> io::Result<String> {
    let mut name = [0u8; MAXPATHLEN];
    // SAFETY: DIOCGPROVIDERNAME writes MAXPATHLEN bytes to the supplied buffer.
    unsafe {
        ioctl_status(libc::ioctl(
            file.as_raw_fd(),
            disk_read::<[u8; MAXPATHLEN]>(138),
            name.as_mut_ptr(),
        ))?;
    }
    CStr::from_bytes_until_nul(&name)
        .map_err(|_| invalid("FreeBSD provider name is not terminated"))?
        .to_str()
        .map(str::to_owned)
        .map_err(|_| invalid("FreeBSD provider name is not UTF-8"))
}

pub fn flush(file: &File) -> io::Result<()> {
    const DIOCGFLUSH: libc::c_ulong = IOC_VOID | (b'd' as libc::c_ulong) << 8 | 135;
    // SAFETY: DIOCGFLUSH takes no request data.
    unsafe { ioctl_status(libc::ioctl(file.as_raw_fd(), DIOCGFLUSH)) }
}

pub fn topology() -> io::Result<String> {
    report(c"kern.geom.conftxt")
}

pub fn access_report() -> io::Result<String> {
    report(c"kern.geom.confxml")
}

pub fn writable_checks_enabled() -> io::Result<bool> {
    const G_F_FOOTSHOOTING: libc::c_uint = 0x10;
    let mut flags: libc::c_uint = 0;
    let mut length = size_of::<libc::c_uint>();
    sysctl(
        c"kern.geom.debugflags",
        (&raw mut flags).cast(),
        &mut length,
    )?;
    if length != size_of::<libc::c_uint>() {
        return Err(invalid("unexpected FreeBSD GEOM debug flag size"));
    }
    Ok(flags & G_F_FOOTSHOOTING == 0)
}

fn report(name: &CStr) -> io::Result<String> {
    let mut length = 0;
    sysctl(name, ptr::null_mut(), &mut length)?;
    if length > MAX_GEOM_REPORT {
        return Err(invalid("FreeBSD GEOM report exceeds the size limit"));
    }
    let mut data = vec![0u8; length];
    sysctl(name, data.as_mut_ptr().cast(), &mut length)?;
    if length > data.len() {
        return Err(invalid("FreeBSD GEOM report grew during the query"));
    }
    data.truncate(length);
    if data.last() == Some(&0) {
        data.pop();
    }
    String::from_utf8(data).map_err(|_| invalid("FreeBSD GEOM report is not UTF-8"))
}

fn sysctl(name: &CStr, data: *mut libc::c_void, length: &mut usize) -> io::Result<()> {
    // SAFETY: The caller supplies null for a sizing query or an initialized
    // destination of at least *length bytes. No new value is supplied.
    unsafe {
        ioctl_status(libc::sysctlbyname(
            name.as_ptr(),
            data,
            length,
            ptr::null(),
            0,
        ))
    }
}

fn ioctl_status(result: libc::c_int) -> io::Result<()> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
