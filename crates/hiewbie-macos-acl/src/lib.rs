//! Snapshot and restore an extended ACL on an open macOS file, and set its flags.

#![cfg(target_os = "macos")]
#![deny(unsafe_code)]

pub use native::{Snapshot, set_flags};

#[allow(unsafe_code)]
mod native {
    use std::{
        ffi::{c_int, c_uint, c_void},
        io,
        os::fd::{AsRawFd, BorrowedFd},
        ptr::NonNull,
    };

    unsafe extern "C" {
        fn acl_get_fd(fd: c_int) -> *mut c_void;
        fn acl_set_fd(fd: c_int, acl: *mut c_void) -> c_int;
        fn acl_init(count: c_int) -> *mut c_void;
        fn acl_free(acl: *mut c_void) -> c_int;
        fn acl_size(acl: *mut c_void) -> isize;
        fn acl_copy_ext(buffer: *mut c_void, acl: *mut c_void, size: isize) -> isize;
        fn acl_copy_int(buffer: *const c_void) -> *mut c_void;
        fn fchflags(fd: c_int, flags: c_uint) -> c_int;
    }

    /// Replace the `st_flags` of an open file, such as the hidden flag.
    pub fn set_flags(fd: BorrowedFd<'_>, flags: u32) -> io::Result<()> {
        // SAFETY: The borrowed descriptor remains open for the call.
        if unsafe { fchflags(fd.as_raw_fd(), flags) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    struct OwnedAcl(NonNull<c_void>);

    impl Drop for OwnedAcl {
        fn drop(&mut self) {
            // SAFETY: This is the only owner of the allocation from Libc.
            unsafe { acl_free(self.0.as_ptr()) };
        }
    }

    /// An opaque, bounded ACL representation, including ACE order and flags.
    /// Only the platform serializer can populate the private buffer.
    #[derive(Default, Eq, PartialEq)]
    pub struct Snapshot(Option<Box<[u32]>>);

    impl Snapshot {
        pub fn read(fd: BorrowedFd<'_>) -> io::Result<Self> {
            // SAFETY: The borrowed descriptor remains open for the call.
            let raw = unsafe { acl_get_fd(fd.as_raw_fd()) };
            let Some(acl) = NonNull::new(raw).map(OwnedAcl) else {
                let error = io::Error::last_os_error();
                return match error.kind() {
                    io::ErrorKind::NotFound | io::ErrorKind::Unsupported => Ok(Self::default()),
                    _ => Err(error),
                };
            };
            // SAFETY: The ACL came from acl_get_fd and is still owned here.
            let size = unsafe { acl_size(acl.0.as_ptr()) };
            if size < 0 {
                return Err(io::Error::last_os_error());
            }
            let len = size as usize;
            if len == 0 || len > 64 * 1024 || !len.is_multiple_of(size_of::<u32>()) {
                return Err(io::Error::other("invalid macOS ACL snapshot size"));
            }
            let mut buffer = vec![0_u32; len / size_of::<u32>()].into_boxed_slice();
            // SAFETY: The buffer is aligned and writable for exactly `size`
            // bytes. The ACL remains valid until serialization completes.
            let written = unsafe { acl_copy_ext(buffer.as_mut_ptr().cast(), acl.0.as_ptr(), size) };
            if written < 0 {
                return Err(io::Error::last_os_error());
            }
            if written != size {
                return Err(io::Error::other("incomplete macOS ACL snapshot"));
            }
            Ok(Self(Some(buffer)))
        }

        /// Apply the saved ACL, or clear the ACL for a default snapshot, and
        /// verify the result through the same descriptor.
        pub fn apply(&self, fd: BorrowedFd<'_>) -> io::Result<()> {
            if Self::read(fd)? == *self {
                return Ok(());
            }
            // SAFETY: A nonempty buffer is aligned and was fully serialized by
            // acl_copy_ext. acl_init accepts zero for an ACL without entries.
            let raw = unsafe {
                match &self.0 {
                    Some(buffer) => acl_copy_int(buffer.as_ptr().cast()),
                    None => acl_init(0),
                }
            };
            let acl = NonNull::new(raw)
                .map(OwnedAcl)
                .ok_or_else(io::Error::last_os_error)?;
            // SAFETY: Both the borrowed descriptor and the owned ACL are valid
            // for the synchronous call. Libc does not take ACL ownership.
            if unsafe { acl_set_fd(fd.as_raw_fd(), acl.0.as_ptr()) } != 0 {
                return Err(io::Error::last_os_error());
            }
            if Self::read(fd)? != *self {
                return Err(io::Error::other("the saved macOS ACL did not match"));
            }
            Ok(())
        }
    }
}
