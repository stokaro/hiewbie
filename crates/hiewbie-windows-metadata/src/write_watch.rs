//! A read oplock that shows whether any handle wrote a file.
//!
//! Windows breaks a read (level R) oplock when another handle writes the file
//! or creates a writable section for it. A write through a mapped view leaves
//! the modification time as it was, but it breaks the oplock, so the watch
//! sees what a comparison of length and time misses, without reading the
//! file. Opening the file, reading it or mapping it read-only keeps the
//! oplock. A break of level R needs no acknowledgement, so the writer never
//! waits for the watcher.

use std::{
    fs::File,
    io,
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr,
};

use windows_sys::Win32::{
    Foundation::{ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, HANDLE, WAIT_TIMEOUT},
    Storage::FileSystem::{
        FILE_FLAG_OVERLAPPED, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    },
    System::{
        IO::{CancelIoEx, DeviceIoControl, GetOverlappedResultEx, OVERLAPPED},
        Ioctl::{
            FSCTL_REQUEST_OPLOCK, OPLOCK_LEVEL_CACHE_READ, REQUEST_OPLOCK_CURRENT_VERSION,
            REQUEST_OPLOCK_INPUT_BUFFER, REQUEST_OPLOCK_INPUT_FLAG_REQUEST,
            REQUEST_OPLOCK_OUTPUT_BUFFER,
        },
        Threading::{CreateEventW, WaitForSingleObject},
    },
};

/// How long dropping a watch waits for the system to finish its request.
const RELEASE_WAIT_MS: u32 = 5_000;

/// The request and its buffers, which must stay at one address while the
/// system owns them.
struct Request {
    overlapped: OVERLAPPED,
    input: REQUEST_OPLOCK_INPUT_BUFFER,
    output: REQUEST_OPLOCK_OUTPUT_BUFFER,
}

/// A read oplock on one file, held until the watch is dropped.
pub struct WriteWatch {
    file: File,
    event: OwnedHandle,
    /// `None` only after a drop that had to leave the buffers to the system.
    request: Option<Box<Request>>,
}

impl WriteWatch {
    /// Starts watching the file at `path`. Fails when the system grants no
    /// read oplock: on a file system without oplocks, or while another handle
    /// has the file mapped for writing.
    pub fn start(path: &Path) -> io::Result<Self> {
        let file = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OVERLAPPED)
            .open(path)?;
        // SAFETY: no attributes and no name; a manual-reset event that starts
        // unsignaled. The result is checked before it is owned.
        let event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the handle was just created and nothing else owns it.
        let event = unsafe { OwnedHandle::from_raw_handle(event) };
        let size = |bytes: usize| u16::try_from(bytes).unwrap_or(u16::MAX);
        let mut request = Box::new(Request {
            // SAFETY: OVERLAPPED is plain data, and all zeros is its initial
            // state.
            overlapped: unsafe { std::mem::zeroed() },
            input: REQUEST_OPLOCK_INPUT_BUFFER {
                StructureVersion: REQUEST_OPLOCK_CURRENT_VERSION as u16,
                StructureLength: size(size_of::<REQUEST_OPLOCK_INPUT_BUFFER>()),
                RequestedOplockLevel: OPLOCK_LEVEL_CACHE_READ,
                Flags: REQUEST_OPLOCK_INPUT_FLAG_REQUEST,
            },
            output: REQUEST_OPLOCK_OUTPUT_BUFFER {
                StructureVersion: REQUEST_OPLOCK_CURRENT_VERSION as u16,
                StructureLength: size(size_of::<REQUEST_OPLOCK_OUTPUT_BUFFER>()),
                ..Default::default()
            },
        });
        request.overlapped.hEvent = event.as_raw_handle() as HANDLE;
        let Request {
            overlapped,
            input,
            output,
        } = &mut *request;
        // SAFETY: the handle was opened for overlapped I/O, and the boxed
        // buffers stay in place until the request completes: `Drop` waits for
        // that, or leaves them to the system.
        let completed = unsafe {
            DeviceIoControl(
                file.as_raw_handle() as HANDLE,
                FSCTL_REQUEST_OPLOCK,
                ptr::from_ref(input).cast(),
                size_of::<REQUEST_OPLOCK_INPUT_BUFFER>() as u32,
                ptr::from_mut(output).cast(),
                size_of::<REQUEST_OPLOCK_OUTPUT_BUFFER>() as u32,
                ptr::null_mut(),
                overlapped,
            )
        };
        let error = io::Error::last_os_error();
        // A granted oplock stays pending until it breaks. A request that ends
        // at once was not granted.
        if completed == 0 && error.raw_os_error() == Some(ERROR_IO_PENDING as i32) {
            return Ok(Self {
                file,
                event,
                request: Some(request),
            });
        }
        let reason = if completed == 0 {
            error
        } else {
            io::Error::new(io::ErrorKind::Unsupported, "the oplock was not granted")
        };
        // A synchronous answer leaves nothing pending, so the buffers can go.
        drop(request);
        Err(reason)
    }

    /// Whether a handle wrote the file or mapped it for writing since the
    /// watch started. A watch that the system ended for another reason, such
    /// as the file's deletion, also counts.
    pub fn written(&self) -> bool {
        // SAFETY: the event belongs to this watch and is open.
        unsafe { WaitForSingleObject(self.event.as_raw_handle() as HANDLE, 0) != WAIT_TIMEOUT }
    }
}

impl std::fmt::Debug for WriteWatch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WriteWatch")
            .field("written", &self.written())
            .finish_non_exhaustive()
    }
}

impl Drop for WriteWatch {
    fn drop(&mut self) {
        let Some(request) = self.request.take() else {
            return;
        };
        let file = self.file.as_raw_handle() as HANDLE;
        let mut transferred = 0;
        // SAFETY: the request was issued on this handle with this OVERLAPPED.
        // Canceling a request that already ended does nothing, and waiting for
        // the end keeps the system from writing to freed buffers.
        let ended = unsafe {
            CancelIoEx(file, &raw const request.overlapped);
            GetOverlappedResultEx(
                file,
                &raw const request.overlapped,
                &mut transferred,
                RELEASE_WAIT_MS,
                0,
            )
        };
        if ended == 0 {
            let error = io::Error::last_os_error().raw_os_error();
            if error == Some(WAIT_TIMEOUT as i32) || error == Some(ERROR_IO_INCOMPLETE as i32) {
                // The system still owns the buffers: leave them rather than
                // free memory that it may write.
                Box::leak(request);
            }
        }
    }
}
