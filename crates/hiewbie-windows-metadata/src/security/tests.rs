use super::*;
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};
use windows_sys::Win32::{
    Security::{
        AddAuditAccessAceEx, CreateRestrictedToken, DISABLE_MAX_PRIVILEGE, ImpersonateLoggedOnUser,
        OBJECT_INHERIT_ACE, RevertToSelf, SYSTEM_AUDIT_ACE, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
        TOKEN_IMPERSONATE,
    },
    Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_GENERIC_READ, FILE_GENERIC_WRITE},
};

/// A directory removed on drop. The crate has no tempfile dependency.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "hiewbie-audit-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Everyone (S-1-1-0) as SID words.
fn everyone() -> Words {
    Words(vec![0x0000_0101, 0x0100_0000, 0])
}

fn audit_acl(entries: &[(u32, u32)]) -> Words {
    let sid = everyone();
    let entry = size_of::<SYSTEM_AUDIT_ACE>() - size_of::<u32>() + sid.0.len() * 4;
    let bytes = size_of::<ACL>() + entries.len() * entry;
    let mut acl = vec![0_u32; bytes / 4];
    let pointer = acl.as_mut_ptr().cast();
    // SAFETY: The word-aligned buffer holds the header and every entry.
    bool_result(unsafe { InitializeAcl(pointer, bytes as u32, ACL_REVISION) }).unwrap();
    for &(flags, access) in entries {
        // SAFETY: The ACL has room for this entry and the SID stays live.
        bool_result(unsafe {
            AddAuditAccessAceEx(pointer, ACL_REVISION, flags, access, sid.pointer(), 1, 0)
        })
        .unwrap();
    }
    Words(acl)
}

fn open(path: &Path, access: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(access)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

/// Open a file or directory for its SACL, as an administrator test fixture.
fn open_audit(path: &Path) -> io::Result<File> {
    enable_security_privilege();
    open(path, READ_CONTROL | ACCESS_SYSTEM_SECURITY)
}

fn set_sacl(path: &Path, acl: &Words, protected: bool) {
    let file = open_audit(path).unwrap();
    let audit = Audit::Visible {
        acl: Some(Words(acl.0.clone())),
        protected,
    };
    apply_audit(file.as_handle(), &audit).unwrap();
}

fn audit_of(path: &Path) -> Audit {
    query_audit(open_audit(path).unwrap().as_handle()).unwrap()
}

/// Entries copied from a live ACL, as (flags, access mask) pairs.
fn entries(audit: &Audit) -> Vec<(u8, u32)> {
    let Audit::Visible { acl: Some(acl), .. } = audit else {
        return Vec::new();
    };
    let bytes: Vec<u8> = acl.0.iter().flat_map(|word| word.to_le_bytes()).collect();
    let count = u16::from_le_bytes([bytes[4], bytes[5]]);
    let mut offset = size_of::<ACL>();
    let mut entries = Vec::new();
    for _ in 0..count {
        let size = u16::from_le_bytes([bytes[offset + 2], bytes[offset + 3]]) as usize;
        let mask = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap());
        entries.push((bytes[offset + 1], mask));
        offset += size;
    }
    entries
}

/// Whether the process can open audit entries. CI sets
/// `HIEWBIE_REQUIRE_AUDIT_PRIVILEGE=1` so that these tests fail instead of
/// skipping when the runner token lacks the privilege.
fn privileged() -> bool {
    let scratch = Scratch::new();
    let held = match open_audit(&scratch.0) {
        Ok(_) => true,
        Err(error) if error.raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD as i32) => false,
        Err(error) => panic!("{error}"),
    };
    assert!(
        held || std::env::var_os("HIEWBIE_REQUIRE_AUDIT_PRIVILEGE")
            .is_none_or(|value| value != "1"),
        "HIEWBIE_REQUIRE_AUDIT_PRIVILEGE is set, but the process cannot enable SeSecurityPrivilege"
    );
    held
}

/// A directory whose new files inherit a successful-write audit entry.
fn audited_directory() -> Scratch {
    let scratch = Scratch::new();
    set_sacl(
        &scratch.0,
        &audit_acl(&[(OBJECT_INHERIT_ACE, FILE_GENERIC_WRITE)]),
        false,
    );
    scratch
}

/// Run the security steps of a replacement save: snapshot the source, create
/// and privatize a stage beside it, prepare it, and publish it by rename.
fn replace(source: &Path) -> io::Result<bool> {
    let snapshot = SecuritySnapshot::read(open(source, READ_CONTROL)?.as_handle())?;
    assert_eq!(snapshot.audit_unavailable(), !snapshot.audit_visible());
    let stage_path = source.with_extension("stage");
    let mut stage = File::create(&stage_path)?;
    SecuritySnapshot::make_private(stage.as_handle())?;
    snapshot.prepare_stage(stage.as_handle())?;
    stage.write_all(b"Original")?;
    snapshot.publish(stage.as_handle(), || fs::rename(&stage_path, source))?;
    Ok(snapshot.audit_visible())
}

#[test]
fn a_volume_without_persistent_acls_needs_no_audit_confirmation() {
    assert!(!SecuritySnapshot(None).audit_unavailable());
}

#[test]
fn replacement_copies_explicit_protected_and_inherited_audit_entries() {
    if !privileged() {
        eprintln!("skipped: the test process cannot enable SeSecurityPrivilege");
        return;
    }
    for (explicit, protected) in [(false, false), (true, false), (true, true)] {
        let directory = audited_directory();
        let source = directory.0.join("source.bin");
        fs::write(&source, b"original").unwrap();
        if explicit {
            set_sacl(&source, &audit_acl(&[(0, FILE_GENERIC_READ)]), protected);
        }
        let expected = audit_of(&source);
        let Audit::Visible {
            protected: seen, ..
        } = expected
        else {
            panic!("the audit entries were not visible");
        };
        assert_eq!(seen, protected);
        let entries_before = entries(&expected);
        assert_eq!(
            entries_before
                .iter()
                .any(|&(flags, _)| u32::from(flags) & INHERITED_ACE == 0),
            explicit,
            "{entries_before:x?}"
        );
        assert_eq!(
            entries_before
                .iter()
                .any(|&(flags, _)| u32::from(flags) & INHERITED_ACE != 0),
            !protected,
            "{entries_before:x?}"
        );

        assert!(replace(&source).unwrap());
        assert_eq!(audit_of(&source), expected);
    }
}

const INHERITED_ACE: u32 = windows_sys::Win32::Security::INHERITED_ACE;

#[test]
fn a_source_audit_change_after_capture_is_detected() {
    if !privileged() {
        eprintln!("skipped: the test process cannot enable SeSecurityPrivilege");
        return;
    }
    let directory = Scratch::new();
    let source = directory.0.join("source.bin");
    fs::write(&source, b"original").unwrap();
    let before = SecuritySnapshot::read(open(&source, READ_CONTROL).unwrap().as_handle()).unwrap();
    set_sacl(&source, &audit_acl(&[(0, FILE_GENERIC_READ)]), false);
    let after = SecuritySnapshot::read(open(&source, READ_CONTROL).unwrap().as_handle()).unwrap();
    assert_ne!(before, after);
}

struct Impersonation;

impl Impersonation {
    /// Impersonate a copy of the process token with every privilege removed.
    fn without_privileges() -> Self {
        let mut process = ptr::null_mut();
        // SAFETY: The pseudo-handle is valid and the output slot is writable.
        bool_result(unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_IMPERSONATE,
                &mut process,
            )
        })
        .unwrap();
        // SAFETY: OpenProcessToken returned an owned handle.
        let process = unsafe { OwnedHandle::from_raw_handle(process) };
        let mut restricted = ptr::null_mut();
        // SAFETY: The token handle is live. No SID lists are supplied.
        bool_result(unsafe {
            CreateRestrictedToken(
                process.as_raw_handle(),
                DISABLE_MAX_PRIVILEGE,
                0,
                ptr::null(),
                0,
                ptr::null(),
                0,
                ptr::null(),
                &mut restricted,
            )
        })
        .unwrap();
        // SAFETY: CreateRestrictedToken returned an owned handle.
        let restricted = unsafe { OwnedHandle::from_raw_handle(restricted) };
        // SAFETY: The restricted token is live. Windows duplicates it for
        // this thread, so the handle may close afterward.
        bool_result(unsafe { ImpersonateLoggedOnUser(restricted.as_raw_handle()) }).unwrap();
        Self
    }
}

impl Drop for Impersonation {
    fn drop(&mut self) {
        // SAFETY: This thread is impersonating; RevertToSelf ends it.
        unsafe { RevertToSelf() };
    }
}

#[test]
fn audit_entries_without_a_label_do_not_count_as_an_integrity_label() {
    if !privileged() {
        eprintln!("skipped: the test process cannot enable SeSecurityPrivilege");
        return;
    }
    // The directory has no audit entries, so the stage starts without a SACL.
    let directory = Scratch::new();
    let source = directory.0.join("source.bin");
    fs::write(&source, b"original").unwrap();
    set_sacl(&source, &audit_acl(&[(0, FILE_GENERIC_READ)]), false);
    let expected = audit_of(&source);
    let label = |path: &Path| read_label(open(path, READ_CONTROL).unwrap().as_handle()).unwrap();
    assert_eq!(label(&source), None);
    assert!(replace(&source).unwrap());
    assert_eq!(audit_of(&source), expected);

    set_sacl(&source, &audit_acl(&[(0, FILE_GENERIC_WRITE)]), false);
    let visible = {
        let _impersonation = Impersonation::without_privileges();
        replace(&source).unwrap()
    };
    assert!(!visible);
    assert_eq!(entries(&audit_of(&source)), Vec::new());
}

#[test]
fn a_token_without_security_privilege_keeps_only_inherited_audit_entries() {
    if !privileged() {
        eprintln!("skipped: the test process cannot enable SeSecurityPrivilege");
        return;
    }
    for (inherit, explicit, protected) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (true, true, true),
    ] {
        let directory = if inherit {
            audited_directory()
        } else {
            Scratch::new()
        };
        let baseline = directory.0.join("baseline.bin");
        fs::write(&baseline, b"").unwrap();
        let inherited = audit_of(&baseline);
        let source = directory.0.join("source.bin");
        fs::write(&source, b"original").unwrap();
        if explicit {
            set_sacl(&source, &audit_acl(&[(0, FILE_GENERIC_READ)]), protected);
        }
        let before = audit_of(&source);
        assert_eq!(before != inherited, explicit);
        assert!(matches!(before, Audit::Visible { protected: seen, .. } if seen == protected));

        // The restricted editor cannot distinguish the control, inherited,
        // explicit and protected cases. A separate copy leaves all four intact.
        let copy = directory.0.join("copy.bin");
        {
            let _impersonation = Impersonation::without_privileges();
            assert_eq!(
                read_audit(open(&source, READ_CONTROL).unwrap().as_handle()).unwrap(),
                Audit::Unavailable
            );
            File::create_new(&copy)
                .unwrap()
                .write_all(b"Original")
                .unwrap();
        }
        assert_eq!(audit_of(&source), before);
        assert_eq!(fs::read(&source).unwrap(), b"original");
        assert_eq!(fs::read(&copy).unwrap(), b"Original");

        let visible = {
            let _impersonation = Impersonation::without_privileges();
            replace(&source).unwrap()
        };
        assert!(!visible);
        assert_eq!(fs::read(&source).unwrap(), b"Original");
        assert_eq!(audit_of(&source), inherited);
    }
}
