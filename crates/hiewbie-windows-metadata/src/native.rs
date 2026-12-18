use crate::stream_info::{StreamInfo, parse};
use std::{
    ffi::OsString,
    fs::{self, File},
    io,
    os::windows::ffi::OsStringExt,
    os::windows::fs::OpenOptionsExt,
    os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
    path::Path,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_HANDLE_EOF, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_FUNCTION,
        ERROR_INVALID_PARAMETER, ERROR_MORE_DATA, ERROR_NOT_SUPPORTED, GENERIC_READ, GENERIC_WRITE,
        INVALID_HANDLE_VALUE,
    },
    Storage::FileSystem::{
        BACKUP_ALTERNATE_DATA, BackupWrite, DELETE, FILE_BASIC_INFO, FILE_COMPRESSION_INFO,
        FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
        FILE_DISPOSITION_INFO_EX, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, FILE_WRITE_ATTRIBUTES, FileBasicInfo, FileCompressionInfo,
        FileDispositionInfoEx, FileStreamInfo, GetFileInformationByHandleEx, GetLogicalDrives,
        GetVolumeInformationByHandleW, QueryDosDeviceW, ReOpenFile, SetFileInformationByHandle,
    },
    System::{
        IO::DeviceIoControl,
        Ioctl::FSCTL_SET_SPARSE,
        SystemServices::{FILE_NAMED_STREAMS, FILE_SUPPORTS_SPARSE_FILES},
    },
};

const MAX_INFO_BYTES: usize = 64 * 1024;

#[repr(align(8))]
struct StreamBuffer([u8; MAX_INFO_BYTES]);

/// Return the drive letters assigned in this Windows session as an A-to-Z bitmask.
pub fn logical_drive_mask() -> io::Result<u32> {
    // SAFETY: This parameterless API only reads the session's assigned drives.
    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(mask)
}

/// Return the current native target of an assigned drive letter.
pub fn drive_target(letter: u8) -> io::Result<OsString> {
    if !letter.is_ascii_alphabetic() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let name = [u16::from(letter.to_ascii_uppercase()), u16::from(b':'), 0];
    let mut buffer = vec![0_u16; 32_768];
    // SAFETY: name is NUL terminated and buffer has room for the declared WCHAR count.
    let length =
        unsafe { QueryDosDeviceW(name.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32) };
    if length == 0 {
        return Err(io::Error::last_os_error());
    }
    let length = buffer[..length as usize]
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(length as usize);
    Ok(OsString::from_wide(&buffer[..length]))
}

pub fn streams(handle: BorrowedHandle<'_>) -> io::Result<Vec<StreamInfo>> {
    let mut buffer = Box::new(StreamBuffer([0; MAX_INFO_BYTES]));
    // SAFETY: The handle stays open, and the buffer is writable and aligned to
    // eight bytes for the entire call as required for FILE_STREAM_INFO.
    let success = unsafe {
        GetFileInformationByHandleEx(
            handle.as_raw_handle(),
            FileStreamInfo,
            buffer.0.as_mut_ptr().cast(),
            MAX_INFO_BYTES as u32,
        )
    };
    if success != 0 {
        return parse(&buffer.0);
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error().map(|code| code as u32) {
        Some(ERROR_HANDLE_EOF) => Ok(Vec::new()),
        Some(ERROR_MORE_DATA | ERROR_INSUFFICIENT_BUFFER) => Err(io::Error::other(
            "Windows stream names exceed the 64 KiB save budget",
        )),
        Some(ERROR_INVALID_FUNCTION | ERROR_NOT_SUPPORTED | ERROR_INVALID_PARAMETER)
            if volume_flags(handle)? & FILE_NAMED_STREAMS == 0 =>
        {
            Ok(Vec::new())
        }
        _ => Err(error),
    }
}

pub fn change_time(handle: BorrowedHandle<'_>) -> io::Result<i64> {
    let mut info = FILE_BASIC_INFO::default();
    // SAFETY: The pointer is writable for the size of the Windows structure
    // associated with FileBasicInfo, and the handle stays open for the call.
    let success = unsafe {
        GetFileInformationByHandleEx(
            handle.as_raw_handle(),
            FileBasicInfo,
            (&mut info as *mut FILE_BASIC_INFO).cast(),
            std::mem::size_of::<FILE_BASIC_INFO>() as u32,
        )
    };
    if success == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info.ChangeTime)
}

/// Remove one name of a file at once, even while other handles hold the file.
///
/// On Windows 10 1809 (build 17763) `DeleteFileW` only marks an open file for
/// deletion: its name stays in the directory until the last handle closes, so
/// the directory cannot be removed. POSIX delete semantics unlink the name
/// immediately, as `DeleteFileW` does by default on later builds. A file system
/// that refuses them, such as FAT, gets the ordinary deletion. The name itself
/// is removed, never the target of a reparse point.
pub fn remove_name_now(path: &Path) -> io::Result<()> {
    let file = fs::OpenOptions::new()
        .access_mode(DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let info = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    };
    // SAFETY: The pointer refers to a live FILE_DISPOSITION_INFO_EX of the size
    // passed for FileDispositionInfoEx, and the handle stays open for the call.
    let success = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfoEx,
            (&raw const info).cast(),
            std::mem::size_of::<FILE_DISPOSITION_INFO_EX>() as u32,
        )
    };
    if success != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error().map(|code| code as u32) {
        Some(ERROR_INVALID_FUNCTION | ERROR_NOT_SUPPORTED | ERROR_INVALID_PARAMETER) => {
            drop(file);
            fs::remove_file(path)
        }
        _ => Err(error),
    }
}

/// Acquire attribute-write access to the open object without resolving its path.
pub fn open_for_timestamp_update(handle: BorrowedHandle<'_>) -> io::Result<File> {
    reopen_synchronous(handle, FILE_WRITE_ATTRIBUTES).map(File::from)
}

pub(super) fn volume_flags(handle: BorrowedHandle<'_>) -> io::Result<u32> {
    volume_information(handle, &mut [])
}

pub(super) fn volume_file_system(handle: BorrowedHandle<'_>) -> io::Result<String> {
    let mut name = [0; 64];
    volume_information(handle, &mut name)?;
    let length = name
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(name.len());
    Ok(String::from_utf16_lossy(&name[..length]))
}

fn volume_information(handle: BorrowedHandle<'_>, name: &mut [u16]) -> io::Result<u32> {
    let mut flags = 0;
    let name_pointer = if name.is_empty() {
        ptr::null_mut()
    } else {
        name.as_mut_ptr()
    };
    // SAFETY: The flags and optional filesystem name buffer are writable.
    // The remaining outputs are optional. The handle stays live.
    let success = unsafe {
        GetVolumeInformationByHandleW(
            handle.as_raw_handle(),
            ptr::null_mut(),
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut flags,
            name_pointer,
            name.len() as u32,
        )
    };
    if success == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(flags)
}

/// Mark a synchronous, writable staging file sparse before storing data.
pub fn enable_sparse(handle: BorrowedHandle<'_>) -> io::Result<bool> {
    if volume_flags(handle)? & FILE_SUPPORTS_SPARSE_FILES == 0 {
        return Ok(false);
    }
    let mut received = 0;
    // SAFETY: The live handle belongs to a synchronous file. With no input
    // buffer, FSCTL_SET_SPARSE sets the flag and has no output payload.
    let success = unsafe {
        DeviceIoControl(
            handle.as_raw_handle(),
            FSCTL_SET_SPARSE,
            ptr::null(),
            0,
            ptr::null_mut(),
            0,
            &mut received,
            ptr::null_mut(),
        )
    };
    if success != 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error().map(|code| code as u32) {
        Some(ERROR_INVALID_FUNCTION | ERROR_NOT_SUPPORTED) => Ok(false),
        _ => Err(error),
    }
}

/// Query the on-disk bytes occupied by the default stream, including on NTFS
/// sparse files where the allocated size can be far below the logical length.
pub fn allocated_bytes(handle: BorrowedHandle<'_>) -> io::Result<u64> {
    let mut allocation = FILE_COMPRESSION_INFO::default();
    // SAFETY: The buffer is live and writable at the size and alignment
    // required for FileCompressionInfo, and the file handle stays open.
    let success = unsafe {
        GetFileInformationByHandleEx(
            handle.as_raw_handle(),
            FileCompressionInfo,
            (&mut allocation as *mut FILE_COMPRESSION_INFO).cast(),
            std::mem::size_of::<FILE_COMPRESSION_INFO>() as u32,
        )
    };
    if success == 0 {
        return Err(io::Error::last_os_error());
    }
    u64::try_from(allocation.CompressedFileSize)
        .map_err(|_| io::Error::other("negative Windows file allocation size"))
}

pub fn write_streams<'a>(
    handle: BorrowedHandle<'_>,
    streams: impl IntoIterator<Item = (&'a StreamInfo, &'a [u8])>,
) -> io::Result<()> {
    let mut streams = streams.into_iter().peekable();
    if streams.peek().is_none() {
        return Ok(());
    }
    let reopened = reopen_synchronous(handle, GENERIC_READ | GENERIC_WRITE)?;
    for (stream, bytes) in streams {
        write_stream(reopened.as_handle(), stream, bytes)?;
    }
    Ok(())
}

pub(super) fn reopen_synchronous(
    handle: BorrowedHandle<'_>,
    access: u32,
) -> io::Result<OwnedHandle> {
    // SAFETY: ReOpenFile creates a new synchronous handle to the same file.
    // The caller's handle remains valid for the call.
    let reopened = unsafe {
        ReOpenFile(
            handle.as_raw_handle(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            0,
        )
    };
    if reopened == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: The successful ReOpenFile call returned one owned handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(reopened) })
}

fn write_stream(handle: BorrowedHandle<'_>, stream: &StreamInfo, bytes: &[u8]) -> io::Result<()> {
    const HEADER_BYTES: usize = 20;
    let payload_len = usize::try_from(stream.len).ok();
    if payload_len != Some(bytes.len()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "stream length does not match its data",
        ));
    }
    let name_len = u32::try_from(stream.suffix.len() * 2)
        .map_err(|_| io::Error::other("stream name is too long"))?;
    let length = HEADER_BYTES + name_len as usize + bytes.len();
    let mut buffer = Vec::with_capacity(length);
    buffer.extend_from_slice(&BACKUP_ALTERNATE_DATA.to_le_bytes());
    buffer.extend_from_slice(&0_u32.to_le_bytes()); // STREAM_NORMAL_ATTRIBUTE
    buffer.extend_from_slice(&stream.len.to_le_bytes());
    buffer.extend_from_slice(&name_len.to_le_bytes());
    for &unit in &stream.suffix {
        buffer.extend_from_slice(&unit.to_le_bytes());
    }
    buffer.extend_from_slice(bytes);

    backup_write(handle, &buffer, false)
}

pub(super) fn backup_write(
    handle: BorrowedHandle<'_>,
    buffer: &[u8],
    process_security: bool,
) -> io::Result<()> {
    let count =
        u32::try_from(buffer.len()).map_err(|_| io::Error::other("backup data is too large"))?;
    let mut context = ptr::null_mut();
    let mut written = 0;
    // SAFETY: The handle is synchronous. The buffer and output slots are live
    // for both calls. The caller encoded a validated native backup record.
    let success = unsafe {
        BackupWrite(
            handle.as_raw_handle(),
            buffer.as_ptr(),
            count,
            &mut written,
            0,
            i32::from(process_security),
            &mut context,
        )
    };
    let result = if success == 0 {
        Err(io::Error::last_os_error())
    } else if written != count {
        Err(io::Error::new(
            io::ErrorKind::WriteZero,
            "incomplete Windows backup record write",
        ))
    } else {
        Ok(())
    };
    // SAFETY: bAbort releases the exact context returned by the preceding
    // call. No input buffer is used in this mode.
    let released = unsafe {
        BackupWrite(
            handle.as_raw_handle(),
            ptr::null(),
            0,
            &mut written,
            1,
            0,
            &mut context,
        )
    };
    if released == 0 && result.is_ok() {
        return Err(io::Error::last_os_error());
    }
    result
}

#[cfg(test)]
mod tests;
