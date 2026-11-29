use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    io,
    os::fd::{AsRawFd, BorrowedFd},
    ptr::NonNull,
};

// FreeBSD <sys/acl.h>. These identifiers are distinct from the Darwin ABI.
const ACL_BRAND_POSIX: c_int = 1;
const ACL_BRAND_NFS4: c_int = 2;
const ACL_TYPE_ACCESS: c_int = 2;
const ACL_TYPE_NFS4: c_int = 4;
const ACL_TEXT_NUMERIC_IDS: c_int = 2;
const MAX_TEXT_BYTES: usize = 64 * 1024;

unsafe extern "C" {
    fn acl_get_fd(fd: c_int) -> *mut c_void;
    fn acl_get_brand_np(acl: *mut c_void, brand: *mut c_int) -> c_int;
    fn acl_is_trivial_np(acl: *mut c_void, trivial: *mut c_int) -> c_int;
    fn acl_strip_np(acl: *mut c_void, recalculate_mask: c_int) -> *mut c_void;
    fn acl_from_mode_np(mode: libc::mode_t) -> *mut c_void;
    fn acl_to_text_np(acl: *mut c_void, length: *mut isize, flags: c_int) -> *mut c_char;
    fn acl_from_text(text: *const c_char) -> *mut c_void;
    fn acl_set_fd_np(fd: c_int, acl: *mut c_void, kind: c_int) -> c_int;
    fn acl_free(object: *mut c_void) -> c_int;
}

/// Owns an ACL or text allocation returned by the `acl_*` libc API.
struct Allocation(NonNull<c_void>);

impl Allocation {
    fn new(raw: *mut c_void) -> io::Result<Self> {
        NonNull::new(raw)
            .map(Self)
            .ok_or_else(io::Error::last_os_error)
    }

    fn as_ptr(&self) -> *mut c_void {
        self.0.as_ptr()
    }
}

impl Drop for Allocation {
    fn drop(&mut self) {
        // SAFETY: Each allocation is owned once and was returned by libc.
        unsafe { acl_free(self.as_ptr()) };
    }
}

fn status(result: c_int) -> io::Result<()> {
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn read_acl(fd: BorrowedFd<'_>) -> io::Result<Option<Allocation>> {
    // SAFETY: The borrowed descriptor stays open for the call. FreeBSD's
    // acl_get_fd selects POSIX.1e or NFSv4 using the filesystem capability.
    match Allocation::new(unsafe { acl_get_fd(fd.as_raw_fd()) }) {
        Ok(acl) => Ok(Some(acl)),
        Err(error) if error.kind() == io::ErrorKind::Unsupported => Ok(None),
        Err(error) => Err(error),
    }
}

fn read_extended(fd: BorrowedFd<'_>) -> io::Result<Option<Allocation>> {
    let Some(acl) = read_acl(fd)? else {
        return Ok(None);
    };
    let mut trivial = 0;
    // SAFETY: The allocation is an ACL, and the out parameter is writable.
    status(unsafe { acl_is_trivial_np(acl.as_ptr(), &mut trivial) })?;
    Ok((trivial == 0).then_some(acl))
}

fn acl_type(acl: &Allocation) -> io::Result<c_int> {
    let mut brand = 0;
    // SAFETY: The allocation is an ACL, and the out parameter is writable.
    status(unsafe { acl_get_brand_np(acl.as_ptr(), &mut brand) })?;
    match brand {
        ACL_BRAND_POSIX => Ok(ACL_TYPE_ACCESS),
        ACL_BRAND_NFS4 => Ok(ACL_TYPE_NFS4),
        _ => Err(io::Error::other("unknown FreeBSD ACL brand")),
    }
}

fn write(fd: BorrowedFd<'_>, acl: &Allocation) -> io::Result<()> {
    let kind = acl_type(acl)?;
    // SAFETY: The descriptor and ACL are valid and remain owned by Rust.
    status(unsafe { acl_set_fd_np(fd.as_raw_fd(), acl.as_ptr(), kind) })
}

/// The ACL beyond ordinary mode bits. Numeric identities keep the snapshot
/// independent of name-service lookups. Only libc may produce its text.
#[derive(Default, Eq, PartialEq)]
pub struct AclSnapshot(Option<CString>);

impl AclSnapshot {
    /// The on-disk system attribute handled by the active file ACL API.
    /// A directory's POSIX default ACL does not belong to a regular file.
    pub fn backing_attribute(fd: BorrowedFd<'_>) -> io::Result<Option<&'static [u8]>> {
        let Some(acl) = read_acl(fd)? else {
            return Ok(None);
        };
        match acl_type(&acl)? {
            ACL_TYPE_ACCESS => Ok(Some(b"posix1e.acl_access")),
            ACL_TYPE_NFS4 => Ok(Some(b"nfs4.acl")),
            _ => Err(io::Error::other("unknown FreeBSD ACL attribute")),
        }
    }

    pub fn read(fd: BorrowedFd<'_>) -> io::Result<Self> {
        let Some(acl) = read_extended(fd)? else {
            return Ok(Self::default());
        };
        let mut length = 0;
        // SAFETY: The ACL is live, and libc reports the byte length excluding
        // the terminating NUL and returns ownership of its text allocation.
        let data = Allocation::new(unsafe {
            acl_to_text_np(acl.as_ptr(), &mut length, ACL_TEXT_NUMERIC_IDS).cast()
        })?;
        let length = usize::try_from(length)
            .ok()
            .filter(|length| (1..=MAX_TEXT_BYTES).contains(length))
            .ok_or_else(|| io::Error::other("invalid FreeBSD ACL snapshot size"))?;
        // SAFETY: The reported bytes and one terminator belong to this
        // allocation. The slice is copied before libc frees the buffer.
        let bytes = unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), length + 1) };
        let text = CStr::from_bytes_with_nul(bytes)
            .map_err(|_| io::Error::other("invalid FreeBSD ACL snapshot text"))?;
        Ok(Self(Some(text.to_owned())))
    }

    /// Strip an inherited extended ACL, retaining the basic ACL supplied by
    /// libc. The caller can then restore the private staging mode explicitly.
    pub fn clear_inherited(fd: BorrowedFd<'_>, mode: u32) -> io::Result<bool> {
        let Some(acl) = read_extended(fd)? else {
            return Ok(false);
        };
        let kind = acl_type(&acl)?;
        // SAFETY: Only valid permission bits and a live ACL go to libc.
        // Both functions return a new allocation. For a POSIX ACL, use the
        // requested mode so stripping a mask cannot restore group access.
        let stripped = Allocation::new(unsafe {
            if kind == ACL_TYPE_ACCESS {
                acl_from_mode_np((mode & 0o777) as libc::mode_t)
            } else {
                acl_strip_np(acl.as_ptr(), 0)
            }
        })?;
        write(fd, &stripped)?;
        if read_extended(fd)?.is_some() {
            return Err(io::Error::other(
                "inherited FreeBSD ACL remained after clearing",
            ));
        }
        Ok(true)
    }

    /// Restore the snapshot and verify the resulting ACL on the same file.
    pub fn apply(&self, fd: BorrowedFd<'_>, mode: u32) -> io::Result<()> {
        if Self::read(fd)? == *self {
            return Ok(());
        }
        if let Some(text) = &self.0 {
            // SAFETY: The CString contains libc-generated, terminated text.
            let acl = Allocation::new(unsafe { acl_from_text(text.as_ptr()) })?;
            write(fd, &acl)?;
        } else {
            Self::clear_inherited(fd, mode)?;
        }
        if Self::read(fd)? != *self {
            return Err(io::Error::other("the saved FreeBSD ACL did not match"));
        }
        Ok(())
    }
}
