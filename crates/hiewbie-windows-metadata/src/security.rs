use crate::native::{backup_write, reopen_synchronous, volume_file_system, volume_flags};
use std::{
    ffi::c_void,
    io,
    mem::size_of,
    os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
    ptr::{self, NonNull},
    slice,
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::{ERROR_PRIVILEGE_NOT_HELD, ERROR_SUCCESS, GENERIC_WRITE, LUID, LocalFree},
    Security::{
        ACCESS_ALLOWED_ACE, ACL, ACL_REVISION, ACL_SIZE_INFORMATION, AclSizeInformation,
        AddAccessAllowedAce, AdjustTokenPrivileges,
        Authorization::{GetSecurityInfo, SE_FILE_OBJECT, SetSecurityInfo},
        DACL_SECURITY_INFORMATION, GROUP_SECURITY_INFORMATION, GetAclInformation, GetLengthSid,
        GetSecurityDescriptorControl, GetSecurityDescriptorLength, GetSecurityDescriptorSacl,
        GetTokenInformation, InitializeAcl, IsValidSid, LABEL_SECURITY_INFORMATION,
        LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, OWNER_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION, PROTECTED_SACL_SECURITY_INFORMATION, PSID,
        SACL_SECURITY_INFORMATION, SE_DACL_PRESENT, SE_DACL_PROTECTED, SE_PRIVILEGE_ENABLED,
        SE_SACL_PROTECTED, SE_SECURITY_NAME, SECURITY_DESCRIPTOR_RELATIVE, TOKEN_ADJUST_PRIVILEGES,
        TOKEN_PRIVILEGES, TOKEN_QUERY, TOKEN_USER, TokenUser,
        UNPROTECTED_SACL_SECURITY_INFORMATION,
    },
    Storage::FileSystem::{
        BACKUP_SECURITY_DATA, FILE_ALL_ACCESS, FlushFileBuffers, READ_CONTROL, WRITE_DAC,
        WRITE_OWNER,
    },
    System::{
        SystemServices::{ACCESS_SYSTEM_SECURITY, FILE_PERSISTENT_ACLS},
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};

/// A word-aligned SID or ACL copied out of a native security descriptor.
#[derive(Debug, Eq, PartialEq)]
struct Words(Vec<u32>);

impl Words {
    fn pointer(&self) -> *mut c_void {
        self.0.as_ptr().cast_mut().cast()
    }
}

#[derive(Debug, Eq, PartialEq)]
struct Dacl {
    acl: Option<Words>,
    protected: bool,
}

#[derive(Debug, Eq, PartialEq)]
struct Access {
    owner: Words,
    group: Words,
    dacl: Dacl,
    label: Option<Words>,
}

/// The file's owner, primary group, DACL, and visible mandatory integrity label.
#[derive(Debug, Eq, PartialEq)]
pub struct SecuritySnapshot(Option<Snapshot>);

/// The audit entries of a file's SACL, which are visible only to a token
/// holding the enabled `SeSecurityPrivilege`.
#[derive(Debug, Eq, PartialEq)]
enum Audit {
    /// The process cannot read or set audit entries.
    Unavailable,
    Visible {
        acl: Option<Words>,
        protected: bool,
    },
}

#[derive(Debug, Eq, PartialEq)]
struct Snapshot {
    access: Access,
    descriptor: Vec<u8>,
    audit: Audit,
}

impl SecuritySnapshot {
    pub fn read(handle: BorrowedHandle<'_>) -> io::Result<Self> {
        if volume_flags(handle)? & FILE_PERSISTENT_ACLS == 0 {
            return Ok(Self(None));
        }
        Ok(Self(Some(Snapshot {
            access: read_access(handle)?,
            descriptor: backup_descriptor(handle)?,
            audit: read_audit(handle)?,
        })))
    }

    /// Whether this snapshot could read the source's audit entries. Without
    /// `SeSecurityPrivilege`, replacement keeps only entries the stage
    /// inherits from its directory.
    pub fn audit_visible(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|source| source.audit != Audit::Unavailable)
    }

    /// A volume without persistent ACLs has no per-file audit policy to lose.
    pub fn audit_unavailable(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|source| source.audit == Audit::Unavailable)
    }

    /// Remove inherited access before staging any payload. Grant the process
    /// account full access so it can finish or clean up its own temporary file.
    pub fn make_private(handle: BorrowedHandle<'_>) -> io::Result<()> {
        if volume_flags(handle)? & FILE_PERSISTENT_ACLS == 0 {
            return Ok(());
        }
        let before = read_access(handle)?;
        let private = Dacl {
            acl: Some(private_acl()?),
            protected: true,
        };
        let writer = reopen_synchronous(handle, READ_CONTROL | WRITE_DAC)?;
        set_protected_dacl(writer.as_handle(), &private)?;
        let expected = Access {
            dacl: private,
            ..before
        };
        check_access(handle, &expected)
    }

    /// Verify owner and integrity policy before staging data. Attempt the
    /// source's primary group only if the empty stage uses a different group.
    pub fn prepare_stage(&self, handle: BorrowedHandle<'_>) -> io::Result<()> {
        let maintains_acls = volume_flags(handle)? & FILE_PERSISTENT_ACLS != 0;
        let (source, stage) = match (&self.0, maintains_acls) {
            (None, false) => return Ok(()),
            (Some(source), true) => (&source.access, read_access(handle)?),
            _ => {
                return Err(unsupported(
                    "the stage cannot preserve Windows access control",
                ));
            }
        };
        if stage.owner != source.owner {
            return Err(unsupported("replacement would change the Windows owner"));
        }
        if stage.label != source.label {
            return Err(unsupported(
                "replacement cannot preserve the Windows integrity label",
            ));
        }
        if stage.group != source.group {
            let writer = reopen_synchronous(handle, READ_CONTROL | WRITE_OWNER)?;
            // SAFETY: The primary group SID is valid and stays live during the
            // call. No other security descriptor field is requested.
            status(unsafe {
                SetSecurityInfo(
                    writer.as_raw_handle(),
                    SE_FILE_OBJECT,
                    GROUP_SECURITY_INFORMATION,
                    ptr::null_mut(),
                    source.group.pointer(),
                    ptr::null(),
                    ptr::null(),
                )
            })?;
            let observed = read_access(handle)?;
            if observed.group != source.group
                || observed.owner != stage.owner
                || observed.label != stage.label
                || observed.dacl != stage.dacl
            {
                return Err(unsupported(
                    "replacement could not preserve the Windows primary group",
                ));
            }
        }
        if let Some(Snapshot {
            audit: expected @ Audit::Visible { .. },
            ..
        }) = &self.0
            && read_audit(handle)? != *expected
        {
            set_audit(handle, expected)?;
            check_audit(handle, expected)?;
        }
        Ok(())
    }

    /// Install and verify the original DACL as part of publication. If the
    /// rename fails, restore the private DACL on the retained recovery stage.
    pub fn publish(
        &self,
        handle: BorrowedHandle<'_>,
        rename: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        let Some(source) = &self.0 else {
            return rename();
        };
        let expected = &source.access;
        let before = read_access(handle)?;
        if before.owner != expected.owner
            || before.group != expected.group
            || before.label != expected.label
        {
            return Err(unsupported(
                "the staged Windows ownership or integrity label changed",
            ));
        }
        if before.dacl == expected.dacl && backup_descriptor(handle)? == source.descriptor {
            check_audit(handle, &source.audit)?;
            return rename();
        }
        if !before.dacl.protected {
            return Err(unsupported("the Windows save stage is no longer private"));
        }
        // Keep the authorized handle open until success or rollback. The
        // source DACL need not grant WRITE_DAC on newly opened descriptors.
        let writer = reopen_synchronous(
            handle,
            READ_CONTROL | WRITE_DAC | WRITE_OWNER | GENERIC_WRITE,
        )?;
        let published = write_backup_descriptor(writer.as_handle(), &source.descriptor)
            .and_then(|()| verify_publication(handle, source))
            .and_then(|()| sync(handle))
            .and_then(|()| rename());
        if let Err(error) = published {
            if let Err(restore) = set_protected_dacl(writer.as_handle(), &before.dacl)
                .and_then(|()| check_access(handle, &before))
                .and_then(|()| sync(handle))
            {
                return Err(io::Error::other(format!(
                    "{error}. Restoring private access to the Windows save stage also failed: {restore}"
                )));
            }
            return Err(error);
        }
        Ok(())
    }
}

fn verify_publication(handle: BorrowedHandle<'_>, source: &Snapshot) -> io::Result<()> {
    let staged = backup_descriptor(handle)?;
    let verification = check_access(handle, &source.access)
        .and_then(|()| {
            if staged == source.descriptor {
                Ok(())
            } else {
                Err(unsupported(
                    "the staged Windows backup descriptor did not match",
                ))
            }
        })
        .and_then(|()| check_audit(handle, &source.audit));
    verification.map_err(|error| {
        let filesystem = volume_file_system(handle).unwrap_or_else(|_| "unknown filesystem".into());
        // A validated self-relative security descriptor has a u16 control
        // field at offset 2. Report only its flags and the filesystem type.
        let control = |descriptor: &[u8]| u16::from_le_bytes([descriptor[2], descriptor[3]]);
        io::Error::new(
            error.kind(),
            format!(
                "{error}. {filesystem} descriptor control flags (source {:#06x}, stage {:#06x})",
                control(&source.descriptor),
                control(&staged),
            ),
        )
    })
}

struct Descriptor(NonNull<c_void>);

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: GetSecurityInfo allocated this descriptor with LocalAlloc.
        unsafe { LocalFree(self.0.as_ptr()) };
    }
}

fn read_access(handle: BorrowedHandle<'_>) -> io::Result<Access> {
    let mut descriptor = ptr::null_mut();
    let mut owner = ptr::null_mut();
    let mut group = ptr::null_mut();
    let mut dacl = ptr::null_mut();
    // A combined DACL and integrity-label query can project inherited ACE
    // flags differently from the backup descriptor on the same NTFS file.
    // Read discretionary access with the same mask as the backup descriptor.
    let flags = OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    // SAFETY: Each requested output points to valid writable storage. The
    // security component pointers borrow the allocated descriptor.
    status(unsafe {
        GetSecurityInfo(
            handle.as_raw_handle(),
            SE_FILE_OBJECT,
            flags,
            &mut owner,
            &mut group,
            &mut dacl,
            ptr::null_mut(),
            &mut descriptor,
        )
    })?;
    let descriptor = Descriptor(
        NonNull::new(descriptor)
            .ok_or_else(|| io::Error::other("missing Windows security descriptor"))?,
    );
    let ptr = descriptor.0.as_ptr();
    let mut control = 0;
    let mut revision = 0;
    // SAFETY: The descriptor and both output slots are live for this call.
    bool_result(unsafe { GetSecurityDescriptorControl(ptr, &mut control, &mut revision) })?;
    if control & SE_DACL_PRESENT == 0 {
        return Err(unsupported(
            "replacement cannot preserve an absent Windows DACL",
        ));
    }
    // SAFETY: These pointers are null or identify components of the live
    // descriptor, as documented by GetSecurityInfo.
    unsafe {
        Ok(Access {
            owner: copy_sid(owner)?,
            group: copy_sid(group)?,
            dacl: Dacl {
                acl: copy_acl(dacl)?,
                protected: control & SE_DACL_PROTECTED != 0,
            },
            label: read_label(handle)?,
        })
    }
}

/// Enable `SeSecurityPrivilege` once for the process, if its token holds it.
/// The privilege only permits `ACCESS_SYSTEM_SECURITY` on new handles; it
/// does not bypass any DACL check.
fn enable_security_privilege() {
    static ENABLED: OnceLock<()> = OnceLock::new();
    ENABLED.get_or_init(|| {
        let mut token = ptr::null_mut();
        // SAFETY: GetCurrentProcess returns a pseudo-handle and the token
        // output slot is writable.
        if unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                &mut token,
            )
        } == 0
        {
            return;
        }
        // SAFETY: OpenProcessToken returned a new handle that must be closed.
        let token = unsafe { OwnedHandle::from_raw_handle(token) };
        let mut luid = LUID::default();
        // SAFETY: The privilege name is a static wide string and the LUID
        // output slot is writable.
        if unsafe { LookupPrivilegeValueW(ptr::null(), SE_SECURITY_NAME, &mut luid) } == 0 {
            return;
        }
        let privileges = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        // SAFETY: The token handle is live and the new state is a valid
        // single-entry privilege list. The result is not needed: a token
        // without the privilege reports ERROR_NOT_ALL_ASSIGNED, and the
        // ACCESS_SYSTEM_SECURITY open in audit_handle then fails.
        unsafe {
            AdjustTokenPrivileges(
                token.as_raw_handle(),
                0,
                &privileges,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
    });
}

fn audit_handle(handle: BorrowedHandle<'_>, access: u32) -> io::Result<Option<OwnedHandle>> {
    enable_security_privilege();
    match reopen_synchronous(handle, ACCESS_SYSTEM_SECURITY | access) {
        Ok(handle) => Ok(Some(handle)),
        Err(error) if error.raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD as i32) => Ok(None),
        Err(error) => Err(error),
    }
}

fn read_audit(handle: BorrowedHandle<'_>) -> io::Result<Audit> {
    match audit_handle(handle, READ_CONTROL)? {
        Some(reader) => query_audit(reader.as_handle()),
        None => Ok(Audit::Unavailable),
    }
}

/// Read the audit entries through a handle opened with ACCESS_SYSTEM_SECURITY.
fn query_audit(reader: BorrowedHandle<'_>) -> io::Result<Audit> {
    let mut descriptor = ptr::null_mut();
    let mut sacl = ptr::null_mut();
    // SAFETY: The handle was opened with ACCESS_SYSTEM_SECURITY. Both output
    // slots are writable, and the SACL pointer borrows the descriptor.
    status(unsafe {
        GetSecurityInfo(
            reader.as_raw_handle(),
            SE_FILE_OBJECT,
            SACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut sacl,
            &mut descriptor,
        )
    })?;
    let descriptor = Descriptor(
        NonNull::new(descriptor)
            .ok_or_else(|| io::Error::other("missing Windows audit descriptor"))?,
    );
    let mut control = 0;
    let mut revision = 0;
    // SAFETY: The descriptor and both output slots are live for this call.
    bool_result(unsafe {
        GetSecurityDescriptorControl(descriptor.0.as_ptr(), &mut control, &mut revision)
    })?;
    Ok(Audit::Visible {
        // SAFETY: GetSecurityInfo returned null or the live descriptor's SACL.
        acl: unsafe { copy_acl(sacl) }?,
        protected: control & SE_SACL_PROTECTED != 0,
    })
}

fn set_audit(handle: BorrowedHandle<'_>, expected: &Audit) -> io::Result<()> {
    let Some(writer) = audit_handle(handle, READ_CONTROL)? else {
        return Err(unsupported(
            "replacement cannot preserve the Windows audit SACL without SeSecurityPrivilege. Save Copy As is available",
        ));
    };
    apply_audit(writer.as_handle(), expected)
}

/// Set the audit entries through a handle opened with ACCESS_SYSTEM_SECURITY.
fn apply_audit(writer: BorrowedHandle<'_>, expected: &Audit) -> io::Result<()> {
    let Audit::Visible { acl, protected } = expected else {
        return Ok(());
    };
    let protection = if *protected {
        PROTECTED_SACL_SECURITY_INFORMATION
    } else {
        UNPROTECTED_SACL_SECURITY_INFORMATION
    };
    let acl = acl
        .as_ref()
        .map_or(ptr::null(), |acl| acl.0.as_ptr().cast());
    // SAFETY: The ACL pointer is null or a valid owned ACL. Windows recomputes
    // inherited entries from the directory unless the SACL is protected.
    status(unsafe {
        SetSecurityInfo(
            writer.as_raw_handle(),
            SE_FILE_OBJECT,
            SACL_SECURITY_INFORMATION | protection,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
            acl,
        )
    })
}

fn check_audit(handle: BorrowedHandle<'_>, expected: &Audit) -> io::Result<()> {
    if *expected == Audit::Unavailable || read_audit(handle)? == *expected {
        return Ok(());
    }
    Err(unsupported(
        "replacement cannot preserve the Windows audit SACL. Save Copy As is available",
    ))
}

fn read_label(handle: BorrowedHandle<'_>) -> io::Result<Option<Words>> {
    let mut descriptor = ptr::null_mut();
    // SAFETY: The handle is live and the descriptor output is writable.
    status(unsafe {
        GetSecurityInfo(
            handle.as_raw_handle(),
            SE_FILE_OBJECT,
            LABEL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut descriptor,
        )
    })?;
    let descriptor = Descriptor(
        NonNull::new(descriptor)
            .ok_or_else(|| io::Error::other("missing Windows integrity label descriptor"))?,
    );
    let mut present = 0;
    let mut label = ptr::null_mut();
    let mut defaulted = 0;
    // SAFETY: Windows receives a live descriptor and writable output slots.
    // The descriptor contains only the label portion of the SACL.
    bool_result(unsafe {
        GetSecurityDescriptorSacl(
            descriptor.0.as_ptr(),
            &mut present,
            &mut label,
            &mut defaulted,
        )
    })?;
    if present == 0 {
        return Ok(None);
    }
    // SAFETY: The ACL belongs to the descriptor and remains live during copying.
    let label = unsafe { copy_acl(label) }?;
    // A file with audit entries reports a present SACL with no label entry,
    // while a new stage reports no SACL. Neither has an integrity label.
    Ok(label.filter(|acl| acl.0[1] & 0xffff != 0))
}

// The pointer must be null or a SID owned by a live Windows descriptor/token.
unsafe fn copy_sid(sid: PSID) -> io::Result<Words> {
    // SAFETY: The caller supplies a Windows SID pointer. Reject missing IDs.
    if sid.is_null() || unsafe { IsValidSid(sid) } == 0 {
        return Err(io::Error::other(
            "missing or invalid Windows security identifier",
        ));
    }
    // SAFETY: IsValidSid accepted this SID, which stays live while copied.
    let len = unsafe { GetLengthSid(sid) } as usize;
    if !(8..=68).contains(&len) || !len.is_multiple_of(4) {
        return Err(io::Error::other("invalid Windows security identifier size"));
    }
    // SAFETY: The validated SID consists of this many aligned 32-bit words.
    Ok(Words(
        unsafe { slice::from_raw_parts(sid.cast::<u32>(), len / 4) }.to_vec(),
    ))
}

// The pointer must be null or an ACL owned by a live Windows descriptor.
unsafe fn copy_acl(acl: *const ACL) -> io::Result<Option<Words>> {
    if acl.is_null() {
        return Ok(None);
    }
    let mut size = ACL_SIZE_INFORMATION::default();
    // SAFETY: The caller supplies a live ACL. The output buffer is sized and
    // aligned for the selected ACL information class.
    bool_result(unsafe {
        GetAclInformation(
            acl,
            (&mut size as *mut ACL_SIZE_INFORMATION).cast(),
            size_of::<ACL_SIZE_INFORMATION>() as u32,
            AclSizeInformation,
        )
    })?;
    let len = size.AclBytesInUse as usize;
    if !(size_of::<ACL>()..=u16::MAX as usize).contains(&len) || !len.is_multiple_of(4) {
        return Err(io::Error::other("invalid Windows ACL size"));
    }
    // SAFETY: Windows reported this many used bytes inside the live ACL.
    let mut words = unsafe { slice::from_raw_parts(acl.cast::<u32>(), len / 4) }.to_vec();
    // Make the stored ACL self-contained. Capacity padding is not part of
    // the ACE list, and AclSize must describe the length of this owned copy.
    words[0] = (words[0] & 0xff) | ((len as u32) << 16);
    words[1] &= 0xffff;
    Ok(Some(Words(words)))
}

fn private_acl() -> io::Result<Words> {
    let mut token = ptr::null_mut();
    // SAFETY: GetCurrentProcess returns a borrowed pseudo-handle. The token
    // output slot is valid and receives an owned handle on success.
    bool_result(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) })?;
    // SAFETY: OpenProcessToken returned a new handle that must be closed.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    // TOKEN_USER followed by one SID, at most 68 bytes.
    let mut token_data = [0_u64; 16];
    let mut returned = 0;
    // SAFETY: This word-aligned buffer is writable for the supplied size.
    bool_result(unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            token_data.as_mut_ptr().cast(),
            size_of::<[u64; 16]>() as u32,
            &mut returned,
        )
    })?;
    if (returned as usize) < size_of::<TOKEN_USER>() {
        return Err(io::Error::other("invalid Windows token user size"));
    }
    // SAFETY: A successful TokenUser call populated the aligned header and
    // its SID in token_data. The ACL is built before that buffer goes away.
    let user = unsafe { ptr::read(token_data.as_ptr().cast::<TOKEN_USER>()) };
    // SAFETY: TokenUser's returned SID is backed by the live token buffer.
    let sid = unsafe { copy_sid(user.User.Sid) }?;
    let bytes = size_of::<ACL>() + size_of::<ACCESS_ALLOWED_ACE>() - size_of::<u32>()
        + sid.0.len() * size_of::<u32>();
    let mut acl = vec![0_u32; bytes / size_of::<u32>()];
    let ptr = acl.as_mut_ptr().cast();
    // SAFETY: ACL storage is word-aligned and large enough for the header,
    // one allow ACE and its complete SID.
    bool_result(unsafe { InitializeAcl(ptr, bytes as u32, ACL_REVISION) })?;
    bool_result(unsafe { AddAccessAllowedAce(ptr, ACL_REVISION, FILE_ALL_ACCESS, sid.pointer()) })?;
    Ok(Words(acl))
}

fn set_protected_dacl(handle: BorrowedHandle<'_>, dacl: &Dacl) -> io::Result<()> {
    let acl = dacl
        .acl
        .as_ref()
        .map_or(ptr::null(), |acl| acl.0.as_ptr().cast());
    // SAFETY: The ACL pointer is null for an explicit null DACL or points to
    // a valid, aligned owned ACL. The descriptor stays open for the call.
    status(unsafe {
        SetSecurityInfo(
            handle.as_raw_handle(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            acl,
            ptr::null(),
        )
    })
}

fn backup_descriptor(handle: BorrowedHandle<'_>) -> io::Result<Vec<u8>> {
    let mut descriptor = ptr::null_mut();
    // SAFETY: The output slot is writable and the handle is live. Request
    // only owner, group, and DACL. The security stream must omit the SACL.
    status(unsafe {
        GetSecurityInfo(
            handle.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut descriptor,
        )
    })?;
    let descriptor = Descriptor(
        NonNull::new(descriptor)
            .ok_or_else(|| io::Error::other("missing Windows backup security descriptor"))?,
    );
    // SAFETY: GetSecurityInfo returned a live self-relative descriptor.
    let len = unsafe { GetSecurityDescriptorLength(descriptor.0.as_ptr()) } as usize;
    if !(size_of::<SECURITY_DESCRIPTOR_RELATIVE>()..=128 * 1024).contains(&len) {
        return Err(io::Error::other(
            "invalid Windows backup security descriptor size",
        ));
    }
    // SAFETY: Windows reported this length for the live, contiguous descriptor.
    Ok(unsafe { slice::from_raw_parts(descriptor.0.as_ptr().cast::<u8>(), len) }.to_vec())
}

fn write_backup_descriptor(handle: BorrowedHandle<'_>, descriptor: &[u8]) -> io::Result<()> {
    const STREAM_CONTAINS_SECURITY: u32 = 2;
    let mut record = Vec::with_capacity(20 + descriptor.len());
    record.extend_from_slice(&BACKUP_SECURITY_DATA.to_le_bytes());
    record.extend_from_slice(&STREAM_CONTAINS_SECURITY.to_le_bytes());
    record.extend_from_slice(&(descriptor.len() as u64).to_le_bytes());
    record.extend_from_slice(&0_u32.to_le_bytes()); // Unnamed security stream
    record.extend_from_slice(descriptor);
    backup_write(handle, &record, true)
}

fn check_access(handle: BorrowedHandle<'_>, expected: &Access) -> io::Result<()> {
    let observed = read_access(handle)?;
    let mismatch = if observed.owner != expected.owner {
        "owner"
    } else if observed.group != expected.group {
        "primary group"
    } else if observed.label != expected.label {
        "mandatory integrity label"
    } else if observed.dacl.protected != expected.dacl.protected {
        "DACL protection"
    } else if observed.dacl.acl != expected.dacl.acl {
        match (&expected.dacl.acl, &observed.dacl.acl) {
            (Some(expected), Some(observed)) => {
                let expected_count = expected.0[1] as u16;
                let observed_count = observed.0[1] as u16;
                let expected_revision = expected.0[0] as u8;
                let observed_revision = observed.0[0] as u8;
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    format!(
                        "the staged Windows DACL did not match (expected {expected_count} entries at revision {expected_revision}, observed {observed_count} at revision {observed_revision})"
                    ) + &acl_difference(expected, observed),
                ));
            }
            _ => "DACL presence",
        }
    } else {
        return Ok(());
    };
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        format!("the staged Windows security descriptor did not match ({mismatch})"),
    ))
}

fn acl_difference(expected: &Words, observed: &Words) -> String {
    let mut expected = expected.0.get(2..).unwrap_or_default();
    let mut observed = observed.0.get(2..).unwrap_or_default();
    let mut index = 0;
    while let (Some(&left), Some(&right)) = (expected.first(), observed.first()) {
        let [left_type, left_flags, size_low, size_high] = left.to_le_bytes();
        let [right_type, right_flags, _, _] = right.to_le_bytes();
        if left != right {
            return format!(
                ". Entry {index} header differs (types {left_type}/{right_type}, flags {left_flags:#04x}/{right_flags:#04x})"
            );
        }
        let bytes = usize::from(u16::from_le_bytes([size_low, size_high]));
        if bytes == 0 || !bytes.is_multiple_of(size_of::<u32>()) {
            return format!(". Entry {index} has an invalid length");
        }
        let words = bytes / size_of::<u32>();
        let (Some((left, left_tail)), Some((right, right_tail))) = (
            expected.split_at_checked(words),
            observed.split_at_checked(words),
        ) else {
            return format!(". Entry {index} exceeds its DACL");
        };
        if left != right {
            // Report the location without exposing a trustee SID or any
            // application data stored in a callback or conditional ACE.
            let first_word = left
                .iter()
                .zip(right)
                .position(|(a, b)| a != b)
                .unwrap_or(0);
            return format!(". Entry {index} payload differs at word {first_word}");
        }
        expected = left_tail;
        observed = right_tail;
        index += 1;
    }
    String::new()
}

fn sync(handle: BorrowedHandle<'_>) -> io::Result<()> {
    // SAFETY: The handle is live. Windows returns an error if it cannot flush
    // this file or the handle lacks GENERIC_WRITE.
    bool_result(unsafe { FlushFileBuffers(handle.as_raw_handle()) })
}

fn status(error: u32) -> io::Result<()> {
    if error == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(error as i32))
    }
}

fn bool_result(success: i32) -> io::Result<()> {
    if success == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn unsupported(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, message)
}

#[cfg(test)]
mod tests;
