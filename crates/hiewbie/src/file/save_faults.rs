//! Test-only fault boundaries for the actual staged-save implementation.

use std::{
    cell::{Cell, RefCell},
    fs, io,
    path::PathBuf,
    thread,
    time::Duration,
};

use super::{
    FileSource, Publication, PublicationPhase, Recovery, RecoveryState, SaveError, SaveJob,
    SaveStart, recovery_pending, save_document,
};
use hiewbie_core::{ByteSource, Document, FileOffset, MAX_READ_BYTES};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fault {
    StageCreate,
    CheckpointSync,
    CheckpointPublish,
    CheckpointSealed,
    StageChunkWritten,
    SparseUnsupported,
    PartialWrite,
    StageResize,
    StageSync,
    RecordSync,
    PendingPublish,
    DirectorySync,
    MetadataApply,
    MetadataSync,
    Replace,
    CancelBeforeRename,
    BeforePublication,
    BeforeCapture,
    BeforeLink,
    AfterLink,
    AfterUnlink,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    ExchangeUnsupported,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    RestoreExchange,
    ReplacedSync,
    InPlaceWrite,
    InPlaceSync,
    Reopen,
    Cleanup,
}

impl Fault {
    fn error_kind(self) -> io::ErrorKind {
        match self {
            Self::StageCreate | Self::Cleanup => io::ErrorKind::PermissionDenied,
            Self::SparseUnsupported => io::ErrorKind::Unsupported,
            Self::PartialWrite | Self::PendingPublish | Self::InPlaceWrite => {
                io::ErrorKind::StorageFull
            }
            Self::StageResize => io::ErrorKind::FileTooLarge,
            Self::Replace => io::ErrorKind::ResourceBusy,
            Self::CancelBeforeRename => io::ErrorKind::Interrupted,
            Self::BeforePublication
            | Self::BeforeCapture
            | Self::BeforeLink
            | Self::AfterLink
            | Self::AfterUnlink => io::ErrorKind::Other,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::ExchangeUnsupported | Self::RestoreExchange => io::ErrorKind::Other,
            Self::StageSync
            | Self::CheckpointSync
            | Self::CheckpointPublish
            | Self::CheckpointSealed
            | Self::StageChunkWritten
            | Self::RecordSync
            | Self::DirectorySync
            | Self::MetadataApply
            | Self::MetadataSync
            | Self::ReplacedSync
            | Self::InPlaceSync
            | Self::Reopen => io::ErrorKind::Other,
        }
    }
}

type Action = Box<dyn FnOnce()>;

thread_local! {
    static NEXT_FAULT: Cell<Option<Fault>> = const { Cell::new(None) };
    static PAUSE_AT: RefCell<Option<(Fault, PathBuf)>> = const { RefCell::new(None) };
    static ACTION_AT: RefCell<Option<(Fault, Action)>> = const { RefCell::new(None) };
}

/// Run `action` once when the save reaches `point`, then continue normally.
/// This reproduces another process's change at an exact interleaving.
#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    windows
))]
pub(super) fn with_action<T>(
    point: Fault,
    action: impl FnOnce() + 'static,
    f: impl FnOnce() -> T,
) -> T {
    ACTION_AT.with(|slot| assert!(slot.replace(Some((point, Box::new(action)))).is_none()));
    let value = f();
    let pending = ACTION_AT.with(|slot| slot.take());
    assert!(pending.is_none(), "action at {point:?} never ran");
    value
}

pub(super) fn pause_at(point: Fault, marker: PathBuf) {
    PAUSE_AT.with(|pause| assert!(pause.replace(Some((point, marker))).is_none()));
}

pub(super) fn fail_at(point: Fault) -> io::Result<()> {
    let action = ACTION_AT.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.as_ref().is_some_and(|(target, _)| *target == point) {
            slot.take().map(|(_, action)| action)
        } else {
            None
        }
    });
    if let Some(action) = action {
        action();
    }
    PAUSE_AT.with(|pause| {
        if let Some((target, marker)) = pause.borrow().as_ref()
            && *target == point
        {
            fs::write(marker, []).unwrap();
            // The supervising process terminates this child without unwinding.
            thread::sleep(Duration::from_secs(30));
            panic!("supervisor did not terminate the save fixture");
        }
    });
    NEXT_FAULT.with(|next| {
        if next.get() == Some(point) {
            next.set(None);
            return Err(io::Error::new(
                point.error_kind(),
                format!("injected {point:?}"),
            ));
        }
        Ok(())
    })
}

pub(super) fn with_fault<T>(point: Fault, f: impl FnOnce() -> T) -> T {
    NEXT_FAULT.with(|next| {
        assert_eq!(next.replace(Some(point)), None);
        let value = f();
        assert_eq!(next.replace(None), None, "fault {point:?} never reached");
        value
    })
}

const SOURCE: &[u8] = b"headtail";
const TARGET: &[u8] = b"head\xa5\xa5\xa5Tail";

fn fixture() -> (tempfile::TempDir, PathBuf, Document<FileSource>) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("source.bin");
    fs::write(&path, SOURCE).unwrap();
    let document = edited(&path);
    (directory, path, document)
}

fn edited(path: &std::path::Path) -> Document<FileSource> {
    let mut document = Document::new(FileSource::open(path).unwrap());
    document.insert_fill(FileOffset::new(4), 3, 0xa5).unwrap();
    document.overwrite(FileOffset::new(7), b"T").unwrap();
    document
}

fn assert_logical<S: ByteSource>(document: &mut Document<S>, expected: &[u8]) {
    let mut result = [0; 16];
    let count = document.read_at(FileOffset::new(0), &mut result).unwrap();
    assert_eq!(&result[..count], expected);
}

fn assert_fault(error: &SaveError, expected: Fault) {
    let mut next: &dyn std::error::Error = error;
    loop {
        if let Some(io_error) = next.downcast_ref::<io::Error>()
            && io_error.kind() == expected.error_kind()
        {
            break;
        }
        next = next
            .source()
            .unwrap_or_else(|| panic!("missing {expected:?} kind in {error:?}"));
    }
    assert!(
        error
            .to_string()
            .contains(&format!("injected {expected:?}"))
    );
}

fn assert_retry_is_exact(path: &std::path::Path, document: &mut Document<FileSource>) {
    let saved = save_document(document).unwrap();
    document.rebase(saved);
    assert!(!document.is_dirty());
    assert!(!document.undo().unwrap());
    assert_eq!(fs::read(path).unwrap(), TARGET);
}

#[cfg(windows)]
#[test]
fn sparse_fallback_requires_a_fresh_dense_confirmation() {
    use std::{fs::File, os::windows::io::AsHandle};

    const LARGE: u64 = (1 << 32) + 33;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("source.bin");
    let file = File::create(&path).unwrap();
    assert!(hiewbie_windows_metadata::enable_sparse(file.as_handle()).unwrap());
    file.set_len(LARGE).unwrap();
    drop(file);
    // A small edit goes into the sparse file itself and needs no copy.
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.overwrite(FileOffset::new(0), b"OLD").unwrap();
    let saved = save_document(&mut document).unwrap();
    document.rebase(saved);
    let metadata = fs::metadata(&path).unwrap();
    assert_eq!(metadata.len(), LARGE);
    assert!(super::save::source_is_sparse(&metadata));

    // A new length needs a complete replacement.
    document.overwrite(FileOffset::new(0), b"NEW").unwrap();
    document.truncate(FileOffset::new(LARGE - 1)).unwrap();
    let decline = |doc: &Document<FileSource>, size| {
        with_fault(Fault::SparseUnsupported, || {
            assert!(matches!(
                SaveJob::begin(doc, false),
                Err(SaveError::SparseUnavailable { dense_bytes }) if dense_bytes == size
            ));
        });
    };
    decline(&document, LARGE - 1);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    assert_eq!(fs::metadata(&path).unwrap().len(), LARGE);

    document.truncate(FileOffset::new(4)).unwrap();
    decline(&document, 4);
    let SaveStart::Staging(mut job) = SaveJob::begin(&document, true).unwrap() else {
        panic!("expected a separately confirmed dense save");
    };
    job.step(&mut document).unwrap();
    job.commit(&document).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"NEW\0");
    assert!(!super::save::source_is_sparse(&fs::metadata(path).unwrap()));
}

#[test]
fn errors_before_publishing_the_complete_record_preserve_source_and_undo() {
    for point in [
        Fault::StageCreate,
        Fault::CheckpointSync,
        Fault::CheckpointPublish,
        Fault::CheckpointSealed,
        Fault::PartialWrite,
        Fault::StageResize,
        Fault::StageSync,
        Fault::RecordSync,
    ] {
        let (directory, path, mut document) = fixture();
        let old = fs::metadata(&path).unwrap().modified().unwrap();
        let error = with_fault(point, || save_document(&mut document).unwrap_err());
        assert_fault(&error, point);
        assert_eq!(fs::read(&path).unwrap(), SOURCE);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), old);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        assert!(!recovery_pending(&path).unwrap());
        assert!(document.is_dirty());
        assert_logical(&mut document, TARGET);
        assert!(document.undo().unwrap());
        assert_logical(&mut document, b"head\xa5\xa5\xa5tail");
        assert!(document.redo().unwrap());
        assert_retry_is_exact(&path, &mut document);
    }
}

#[test]
fn publication_notice_follows_replacement_and_precedes_verification() {
    for (boundary, replaced) in [(Fault::Replace, false), (Fault::Reopen, true)] {
        let (_directory, path, mut document) = fixture();
        let SaveStart::Staging(mut job) = SaveJob::begin(&document, false).unwrap() else {
            panic!("expected an active save");
        };
        while !job.is_staged() {
            job.step(&mut document).unwrap();
        }
        let mut notices = 0;
        let publication = Publication::default();
        let result = with_fault(boundary, || {
            job.commit_with_publication(&document, &publication, || {
                assert_eq!(fs::read(&path).unwrap(), TARGET);
                assert!(recovery_pending(&path).unwrap());
                notices += 1;
            })
        });
        let Err(error) = result else {
            panic!("expected fault at {boundary:?}");
        };
        assert_fault(&error, boundary);
        assert_eq!(notices, usize::from(replaced));
        assert_eq!(
            fs::read(&path).unwrap(),
            if replaced { TARGET } else { SOURCE }
        );
        assert_eq!(
            Recovery::open(&path).unwrap().state().unwrap(),
            if replaced {
                RecoveryState::Committed
            } else {
                RecoveryState::Prepared
            }
        );
    }
}

#[test]
fn cancellation_at_rename_drops_the_complete_record_and_keeps_undo() {
    let (directory, path, mut document) = fixture();
    let opened = FileSource::open(&path).unwrap();
    let old_mtime = fs::metadata(&path).unwrap().modified().unwrap();
    let SaveStart::Staging(mut job) = SaveJob::begin(&document, false).unwrap() else {
        panic!("expected an active save");
    };
    while !job.is_staged() {
        job.step(&mut document).unwrap();
    }
    let publication = Publication::default();
    let result = with_fault(Fault::CancelBeforeRename, || {
        job.commit_with_publication(&document, &publication, || {
            panic!("a canceled replacement must not publish")
        })
    });
    assert!(matches!(result, Err(SaveError::Canceled)));
    assert_eq!(publication.phase(), PublicationPhase::Canceled);
    assert_eq!(fs::read(&path).unwrap(), SOURCE);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), old_mtime);
    assert_eq!(
        FileSource::open(&path).unwrap().regular().unwrap().handle,
        opened.regular().unwrap().handle,
    );
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    assert!(!recovery_pending(&path).unwrap());
    assert_logical(&mut document, TARGET);
    assert!(document.undo().unwrap());
    assert_logical(&mut document, b"head\xa5\xa5\xa5tail");
    assert!(document.redo().unwrap());
    assert_retry_is_exact(&path, &mut document);
}

/// The staged save's directory entry, found while the save is in progress.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn stage_entry(directory: &std::path::Path) -> PathBuf {
    let mut stages = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name().is_some_and(|name| {
                name.to_string_lossy()
                    .starts_with(super::recovery::STAGE_PREFIX)
            })
        });
    let stage = stages.next().expect("a staged save");
    assert!(stages.next().is_none());
    stage
}

/// Another process writes the same length and restores the modification time
/// after the final check, the case a metadata comparison alone cannot see.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
fn same_length_write_with_restored_mtime(path: PathBuf) -> impl FnOnce() + 'static {
    move || {
        use std::io::Write;
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        let mut writer = fs::OpenOptions::new().write(true).open(&path).unwrap();
        writer.write_all(b"HEADTAIL").unwrap();
        writer.set_modified(modified).unwrap();
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_write_after_the_final_check_is_refused_and_left_in_place() {
    let (directory, path, mut document) = fixture();
    let error = with_action(
        Fault::BeforePublication,
        same_length_write_with_restored_mtime(path.clone()),
        || save_document(&mut document).unwrap_err(),
    );
    assert!(matches!(error, SaveError::RecoveryRetained(_)), "{error:?}");
    assert!(
        error
            .to_string()
            .contains("the original changed before publication"),
        "{error}"
    );
    assert_eq!(fs::read(&path).unwrap(), b"HEADTAIL");
    assert_eq!(fs::read(stage_entry(directory.path())).unwrap(), TARGET);
    assert_eq!(
        Recovery::open(&path).unwrap().state().unwrap(),
        RecoveryState::SourceChanged
    );
    // The editor refuses to read unchanged ranges from the changed source, so
    // the exact edit survives in the retained stage instead.
    assert!(document.is_dirty());
    assert!(save_document(&mut document).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"HEADTAIL");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_write_before_the_exchange_is_refused_without_moving_the_files() {
    use std::os::unix::fs::MetadataExt;

    let (directory, path, mut document) = fixture();
    let written = path.clone();
    let change_time = std::rc::Rc::new(std::cell::Cell::new((0, 0)));
    let seen = std::rc::Rc::clone(&change_time);
    let error = with_action(
        Fault::Replace,
        move || {
            same_length_write_with_restored_mtime(written.clone())();
            let metadata = fs::metadata(&written).unwrap();
            seen.set((metadata.ctime(), metadata.ctime_nsec()));
        },
        || save_document(&mut document).unwrap_err(),
    );
    assert!(matches!(error, SaveError::RecoveryRetained(_)), "{error:?}");
    assert!(
        error
            .to_string()
            .contains("the original changed before publication"),
        "{error}"
    );
    let metadata = fs::metadata(&path).unwrap();
    assert_eq!((metadata.ctime(), metadata.ctime_nsec()), change_time.get());
    assert_eq!(fs::read(&path).unwrap(), b"HEADTAIL");
    assert_eq!(fs::read(stage_entry(directory.path())).unwrap(), TARGET);
}

/// macOS moves `com.apple.macl` between the files that an exchange swaps.
#[cfg(target_os = "macos")]
mod access_list_attribute {
    use super::*;
    use rustix::fs::{XattrFlags, getxattr, setxattr};
    use std::os::unix::fs::PermissionsExt;

    const NAME: &str = "com.apple.macl";

    fn listed() -> (tempfile::TempDir, PathBuf, Document<FileSource>, Vec<u8>) {
        let (directory, path, _) = fixture();
        // One entry: flags, then the identifier of a program.
        let mut value = vec![0; 72];
        value[1] = 0xc1;
        value[2..18].copy_from_slice(b"hiewbie test uid");
        setxattr(&path, NAME, &value, XattrFlags::empty()).unwrap();
        let document = edited(&path);
        (directory, path, document, value)
    }

    fn attribute(path: &std::path::Path) -> Vec<u8> {
        let mut value = vec![0; 256];
        let length = getxattr(path, NAME, value.as_mut_slice()).unwrap();
        value.truncate(length);
        value
    }

    #[test]
    fn does_not_stop_a_save_and_stays_at_the_path() {
        let (directory, path, mut document, value) = listed();
        save_document(&mut document).unwrap();
        assert_eq!(fs::read(&path).unwrap(), TARGET);
        assert_eq!(attribute(&path), value);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        assert!(!recovery_pending(&path).unwrap());

        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(0), b"H").unwrap();
        save_document(&mut document).unwrap();
        assert_eq!(fs::read(&path).unwrap()[0], b'H');
        assert_eq!(attribute(&path), value);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn hides_no_change_by_another_program() {
        type Change = fn(&std::path::Path);
        let changes: [(&str, Change); 4] = [
            ("write", |path| {
                same_length_write_with_restored_mtime(path.to_path_buf())();
            }),
            ("truncation", |path| {
                let file = fs::OpenOptions::new().write(true).open(path).unwrap();
                let modified = file.metadata().unwrap().modified().unwrap();
                file.set_len(3).unwrap();
                file.set_modified(modified).unwrap();
            }),
            ("mode", |path| {
                fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
            }),
            ("attribute", |path| {
                setxattr(path, "user.hiewbie", b"late", XattrFlags::empty()).unwrap();
            }),
        ];
        for (name, change) in changes {
            let (directory, path, mut document, _) = listed();
            let target = path.clone();
            let error = with_action(
                Fault::BeforePublication,
                move || change(&target),
                || save_document(&mut document).unwrap_err(),
            );
            assert!(
                error
                    .to_string()
                    .contains("the original changed before publication"),
                "{name}: {error}"
            );
            assert_ne!(fs::read(&path).unwrap(), TARGET, "{name}");
            assert_eq!(
                fs::read(stage_entry(directory.path())).unwrap(),
                TARGET,
                "{name}"
            );
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn late_source_and_stage_substitutions_are_exchanged_back() {
    let (directory, path, mut document) = fixture();
    let moved = directory.path().join("moved.bin");
    let (source, aside) = (path.clone(), moved.clone());
    let error = with_action(
        Fault::BeforePublication,
        move || {
            fs::rename(&source, &aside).unwrap();
            fs::write(&source, b"intruder").unwrap();
        },
        || save_document(&mut document).unwrap_err(),
    );
    assert!(matches!(error, SaveError::RecoveryRetained(_)), "{error:?}");
    assert!(
        error
            .to_string()
            .contains("another file replaced the original"),
        "{error}"
    );
    assert_eq!(fs::read(&path).unwrap(), b"intruder");
    assert_eq!(fs::read(&moved).unwrap(), SOURCE);
    assert_eq!(fs::read(stage_entry(directory.path())).unwrap(), TARGET);
    assert!(recovery_pending(&path).unwrap());

    let (directory, path, mut document) = fixture();
    let staging = directory.path().to_path_buf();
    let error = with_action(
        Fault::BeforePublication,
        move || {
            let stage = stage_entry(&staging);
            fs::remove_file(&stage).unwrap();
            fs::write(&stage, b"intruder").unwrap();
        },
        || save_document(&mut document).unwrap_err(),
    );
    assert!(matches!(error, SaveError::RecoveryRetained(_)), "{error:?}");
    assert!(
        error
            .to_string()
            .contains("another file replaced the staged save"),
        "{error}"
    );
    assert_eq!(fs::read(&path).unwrap(), SOURCE);
    assert_eq!(
        fs::read(stage_entry(directory.path())).unwrap(),
        b"intruder"
    );
    // Both exchanges advance the original's change time, and the substituted
    // stage no longer matches its record, so recovery refuses it.
    assert!(document.is_dirty());
    assert!(
        Recovery::open(&path)
            .and_then(|recovery| recovery.state())
            .is_err()
    );
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_change_that_cannot_be_exchanged_back_reports_the_displaced_original() {
    let (directory, path, mut document) = fixture();
    let SaveStart::Staging(mut job) = SaveJob::begin(&document, false).unwrap() else {
        panic!("expected an active save");
    };
    while !job.is_staged() {
        job.step(&mut document).unwrap();
    }
    let publication = Publication::default();
    let mut notices = 0;
    let result = with_action(
        Fault::BeforePublication,
        same_length_write_with_restored_mtime(path.clone()),
        || {
            with_fault(Fault::RestoreExchange, || {
                job.commit_with_publication(&document, &publication, || notices += 1)
            })
        },
    );
    let Err(error @ SaveError::ReplacedButRefreshFailed(_)) = result else {
        panic!("expected a published replacement over a changed source");
    };
    assert_eq!(notices, 1);
    assert_eq!(publication.phase(), PublicationPhase::Published);
    assert_eq!(fs::read(&path).unwrap(), TARGET);
    let displaced = stage_entry(directory.path());
    assert_eq!(fs::read(&displaced).unwrap(), b"HEADTAIL");
    assert!(
        error.to_string().contains(&displaced.display().to_string()),
        "{error}"
    );
}

/// Force the path used when the filesystem cannot exchange two entries.
#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    windows
))]
pub(super) fn without_exchange<T>(f: impl FnOnce() -> T) -> T {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    return with_fault(Fault::ExchangeUnsupported, f);
    #[cfg(any(target_os = "freebsd", windows))]
    f()
}

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    windows
))]
mod fallback {
    use super::*;
    use std::path::Path;

    fn recover_once(path: &Path) {
        let copy = path.with_extension("recovered");
        let record = Recovery::open(path).unwrap();
        assert_eq!(record.state().unwrap(), RecoveryState::SourceChanged);
        assert_eq!(record.copy(&copy).unwrap(), RecoveryState::SourceChanged);
        assert_eq!(fs::read(&copy).unwrap(), TARGET);
        assert!(record.copy(&copy).is_err());
        assert_eq!(record.clear().unwrap(), RecoveryState::SourceChanged);
        assert!(!recovery_pending(path).unwrap());
        assert_eq!(fs::read(&copy).unwrap(), TARGET);
    }

    fn refuse_change(change: impl FnOnce(PathBuf) + 'static, expected: &[u8], moved: bool) {
        let (directory, path, mut document) = fixture();
        let source = path.clone();
        let error = with_action(
            Fault::BeforeCapture,
            move || change(source),
            || without_exchange(|| save_document(&mut document).unwrap_err()),
        );
        assert!(matches!(error, SaveError::RecoveryRetained(_)), "{error:?}");
        assert!(document.is_dirty());
        assert_eq!(fs::read(&path).unwrap(), expected);
        assert!(save_document(&mut document).is_err());
        recover_once(&path);
        assert_eq!(fs::read(&path).unwrap(), expected);
        if moved {
            assert_eq!(fs::read(path.with_extension("moved")).unwrap(), SOURCE);
        }
        assert_eq!(
            fs::read_dir(directory.path()).unwrap().count(),
            2 + usize::from(moved)
        );
    }

    #[test]
    fn delete_and_replace_preserves_the_intervening_file() {
        refuse_change(
            |path| {
                fs::remove_file(&path).unwrap();
                fs::write(&path, b"intruder").unwrap();
            },
            b"intruder",
            false,
        );
    }

    #[test]
    fn moving_the_source_preserves_both_files() {
        refuse_change(
            |path| {
                fs::rename(&path, path.with_extension("moved")).unwrap();
                fs::write(&path, b"intruder").unwrap();
            },
            b"intruder",
            true,
        );
    }

    #[test]
    fn truncation_preserves_the_short_file() {
        refuse_change(
            |path| {
                fs::OpenOptions::new()
                    .write(true)
                    .open(path)
                    .unwrap()
                    .set_len(2)
                    .unwrap();
            },
            b"he",
            false,
        );
    }

    #[cfg(unix)]
    #[test]
    fn in_place_write_with_restored_mtime_refuses_publication() {
        refuse_change(
            |path| same_length_write_with_restored_mtime(path)(),
            b"HEADTAIL",
            false,
        );
    }

    fn backup_in(directory: &Path) -> PathBuf {
        let paths: Vec<_> = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.is_dir())
            .collect();
        assert_eq!(paths.len(), 1);
        let backup = paths[0].join("original");
        assert_eq!(fs::read_dir(&paths[0]).unwrap().count(), 1);
        assert_eq!(fs::read(&backup).unwrap(), SOURCE);
        backup
    }

    #[test]
    fn a_new_entry_in_the_gap_blocks_both_publication_and_restore() {
        let (directory, path, mut document) = fixture();
        let other = path.clone();
        let SaveStart::Staging(mut job) = SaveJob::begin(&document, false).unwrap() else {
            panic!("expected an active save");
        };
        while !job.is_staged() {
            job.step(&mut document).unwrap();
        }
        let publication = Publication::default();
        let result = with_action(
            Fault::BeforeLink,
            move || {
                assert!(!other.try_exists().unwrap());
                fs::write(&other, b"new occupant").unwrap();
            },
            || {
                without_exchange(|| {
                    job.commit_with_publication(&document, &publication, || panic!("no commit"))
                })
            },
        );
        let Err(error @ SaveError::RecoveryRetained(_)) = result else {
            panic!("expected refusal before publication");
        };
        assert_ne!(publication.phase(), PublicationPhase::Published);
        let backup = backup_in(directory.path());
        assert!(
            error.to_string().contains(&backup.display().to_string()),
            "{error}"
        );
        assert!(error.to_string().contains("Save Copy As"));
        assert_eq!(fs::read(&path).unwrap(), b"new occupant");
        recover_once(&path);
        assert_eq!(fs::read(&path).unwrap(), b"new occupant");
        assert_eq!(fs::read(&backup).unwrap(), SOURCE);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 3);
    }

    #[test]
    fn link_failure_restores_an_empty_path_and_allows_a_fresh_save() {
        let (directory, path, mut document) = fixture();
        let err = inject_after_capture(Fault::BeforeLink, || {
            save_document(&mut document).unwrap_err()
        });
        assert!(matches!(err, SaveError::RecoveryRetained(_)), "{err:?}");
        assert_fault(&err, Fault::BeforeLink);
        assert_eq!(fs::read(&path).unwrap(), SOURCE);
        assert!(document.is_dirty());
        let record = Recovery::open(&path).unwrap();
        let copy = path.with_extension("copy");
        assert_ne!(record.copy(&copy).unwrap(), RecoveryState::Committed);
        assert_eq!(fs::read(&copy).unwrap(), TARGET);
        record.clear().unwrap();
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
        // Moving the source can change its revision. Reopen before retry.
        let mut fresh = Document::new(FileSource::open(&path).unwrap());
        fresh.insert_fill(FileOffset::new(4), 3, 0xa5).unwrap();
        fresh.overwrite(FileOffset::new(7), b"T").unwrap();
        without_exchange(|| assert_retry_is_exact(&path, &mut fresh));
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    }

    // The unsupported-exchange fault has already fired by this point.
    fn inject_after_capture<T>(point: Fault, f: impl FnOnce() -> T) -> T {
        with_action(
            Fault::BeforeCapture,
            move || {
                NEXT_FAULT.with(|next| assert_eq!(next.replace(Some(point)), None));
            },
            || without_exchange(f),
        )
    }

    #[test]
    fn failed_verification_after_link_keeps_the_backup_until_clear() {
        let (directory, path, mut document) = fixture();
        let SaveStart::Staging(mut job) = SaveJob::begin(&document, false).unwrap() else {
            panic!("expected an active save");
        };
        while !job.is_staged() {
            job.step(&mut document).unwrap();
        }
        let publication = Publication::default();
        let mut notices = 0;
        let result = inject_after_capture(Fault::AfterUnlink, || {
            job.commit_with_publication(&document, &publication, || notices += 1)
        });
        let Err(error @ SaveError::ReplacedButRefreshFailed(_)) = result else {
            panic!("expected post-publication error");
        };
        assert_eq!(notices, 1);
        assert_eq!(publication.phase(), PublicationPhase::Published);
        let backup = backup_in(directory.path());
        assert!(
            error.to_string().contains(&backup.display().to_string()),
            "{error}"
        );
        assert_eq!(fs::read(&path).unwrap(), TARGET);
        let record = Recovery::open(&path).unwrap();
        assert_eq!(record.state().unwrap(), RecoveryState::Committed);
        // The published save is verified, so Clear removes the previous file
        // as the completed save would have.
        assert_eq!(record.clear().unwrap(), RecoveryState::Committed);
        assert_eq!(fs::read(&path).unwrap(), TARGET);
        assert!(!backup.parent().unwrap().try_exists().unwrap());
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn substitution_after_publication_keeps_the_stage_and_both_other_versions() {
        let (directory, path, mut document) = fixture();
        let other = path.clone();
        let error = with_action(
            Fault::AfterLink,
            move || {
                fs::remove_file(&other).unwrap();
                fs::write(other, b"third").unwrap();
            },
            || without_exchange(|| save_document(&mut document).unwrap_err()),
        );
        assert!(
            matches!(error, SaveError::ReplacedButRefreshFailed(_)),
            "{error:?}"
        );
        let backup = backup_in(directory.path());
        assert!(error.to_string().contains(&backup.display().to_string()));
        recover_once(&path);
        assert_eq!(fs::read(path).unwrap(), b"third");
        assert_eq!(fs::read(backup).unwrap(), SOURCE);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 3);
    }

    #[test]
    fn uncontested_save_keeps_existing_readers_and_removes_private_names() {
        use std::io::Read;
        let (directory, path, mut document) = fixture();
        let mut reader = fs::File::open(&path).unwrap();
        without_exchange(|| assert_retry_is_exact(&path, &mut document));
        let mut old = Vec::new();
        reader.read_to_end(&mut old).unwrap();
        assert_eq!(old, SOURCE);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }
}

#[cfg(windows)]
#[test]
fn the_locked_original_refuses_other_writers_during_publication() {
    use std::{io::Write, rc::Rc};

    let (_directory, path, mut document) = fixture();
    let refused = Rc::new(Cell::new(None));
    let (writer_path, outcome) = (path.clone(), Rc::clone(&refused));
    with_action(
        Fault::BeforePublication,
        move || {
            let mut writer = fs::OpenOptions::new()
                .write(true)
                .open(&writer_path)
                .unwrap();
            outcome.set(
                writer
                    .write_all(b"HEADTAIL")
                    .err()
                    .and_then(|e| e.raw_os_error()),
            );
        },
        || save_document(&mut document).unwrap(),
    );
    // ERROR_LOCK_VIOLATION: the region is locked by another handle.
    assert_eq!(refused.get(), Some(33));
    assert_eq!(fs::read(&path).unwrap(), TARGET);
}

#[cfg(windows)]
#[test]
fn a_lock_held_by_another_handle_refuses_publication() {
    let (_directory, path, mut document) = fixture();
    let SaveStart::Staging(mut job) = SaveJob::begin(&document, false).unwrap() else {
        panic!("expected an active save");
    };
    while !job.is_staged() {
        job.step(&mut document).unwrap();
    }
    // Locked before staging, the lock refuses the staging reads instead.
    let holder = fs::File::open(&path).unwrap();
    holder.lock().unwrap();
    let publication = Publication::default();
    let Err(error) = job.commit_with_publication(&document, &publication, || panic!("published"))
    else {
        panic!("a foreign lock must refuse publication");
    };
    assert!(
        error.to_string().contains("holds a lock on the original"),
        "{error}"
    );
    assert_ne!(publication.phase(), PublicationPhase::Published);
    holder.unlock().unwrap();
    drop(holder);
    assert_eq!(fs::read(&path).unwrap(), SOURCE);
    assert!(recovery_pending(&path).unwrap());
}

#[test]
fn cancel_staged_recovery_copy_keeps_the_destination_unpublished() {
    let (directory, source, mut document) = fixture();
    let output = directory.path().join("copy.bin");
    let mut job = SaveJob::begin_copy(&document, &output, false).unwrap();
    while !job.is_staged() {
        job.step(&mut document).unwrap();
    }
    let publication = Publication::default();
    assert!(publication.cancel());
    assert!(matches!(
        job.commit_with_publication(&document, &publication, || panic!(
            "copy unexpectedly published"
        )),
        Err(SaveError::Canceled)
    ));
    assert!(!output.exists());
    assert_eq!(fs::read(&source).unwrap(), SOURCE);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    assert!(document.is_dirty());
    assert_logical(&mut document, TARGET);
}

#[test]
fn stale_checkpoint_cannot_publish_after_the_transaction_changes() {
    let (directory, path, mut document) = fixture();
    let SaveStart::Staging(mut job) = SaveJob::begin(&document, false).unwrap() else {
        panic!("expected an active save");
    };
    job.stage_step(&mut document).unwrap();
    assert!(job.checkpoint_needs_sync());
    assert_eq!(job.progress().0, 0);
    document.overwrite(FileOffset::new(0), b"H").unwrap();
    assert!(job.sync_checkpoint(&document).is_err());
    assert!(job.step(&mut document).is_err());
    drop(job);
    assert!(!recovery_pending(&path).unwrap());
    assert_eq!(fs::read(&path).unwrap(), SOURCE);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    assert_logical(&mut document, b"Head\xa5\xa5\xa5Tail");
}

#[test]
fn a_document_change_after_complete_staging_refuses_publication() {
    let (directory, path, mut document) = fixture();
    let SaveStart::Staging(mut job) = SaveJob::begin(&document, false).unwrap() else {
        panic!("expected an active save");
    };
    while !job.is_staged() {
        job.step(&mut document).unwrap();
    }
    assert!(recovery_pending(&path).unwrap());
    document.overwrite(FileOffset::new(0), b"H").unwrap();
    let Err(error) = job.commit(&document) else {
        panic!("a stale save published");
    };
    assert!(
        error
            .to_string()
            .contains("document changed during save staging"),
        "{error}"
    );
    assert_eq!(fs::read(&path).unwrap(), SOURCE);
    assert!(!recovery_pending(&path).unwrap());
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    assert!(document.is_dirty());
    assert_logical(&mut document, b"Head\xa5\xa5\xa5Tail");
    assert!(save_document(&mut document).is_ok());
    assert_eq!(fs::read(&path).unwrap(), b"Head\xa5\xa5\xa5Tail");
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Reported {
    Checkpoint(u64, u64),
    Sealed,
    Staged(u64, u64),
}

#[test]
fn save_progress_is_monotonic_and_bounded_across_checkpoint_and_staging() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("source.bin");
    let len = 3 * MAX_READ_BYTES + 17;
    let original: Vec<u8> = (0..len).map(|index| (index % 251) as u8).collect();
    fs::write(&path, &original).unwrap();
    let mut document = Document::new(FileSource::open(&path).unwrap());
    let inserted = 2 * MAX_READ_BYTES + 5;
    document
        .insert_fill(FileOffset::new(1), inserted as u64, 0x5a)
        .unwrap();
    let end = document.len() - 1;
    document.overwrite(FileOffset::new(end), b"E").unwrap();
    let total = document.len();
    let SaveStart::Staging(mut job) = SaveJob::begin(&document, false).unwrap() else {
        panic!("expected an active save");
    };
    let chunks = |bytes: u64| bytes.div_ceil(MAX_READ_BYTES as u64) as usize;
    let mut reported = Vec::new();
    while !job.is_staged() {
        if job.checkpoint_needs_sync() {
            job.sync_checkpoint(&document).unwrap();
            reported.push(Reported::Sealed);
            continue;
        }
        job.stage_step(&mut document).unwrap();
        reported.push(match job.checkpoint_progress() {
            Some((copied, total)) => Reported::Checkpoint(copied, total),
            None => {
                let (copied, total) = job.progress();
                Reported::Staged(copied, total)
            }
        });
        // Every step copies at most one buffer, so the work is bounded by
        // the checkpoint payload plus the complete image.
        assert!(reported.len() <= 2 * chunks(total) + 2, "{reported:?}");
    }

    let sealed = reported
        .iter()
        .position(|report| *report == Reported::Sealed)
        .expect("the checkpoint is sealed before staging");
    assert_eq!(
        reported.iter().filter(|r| **r == Reported::Sealed).count(),
        1
    );
    let (checkpoint, staged) = reported.split_at(sealed);
    let staged = &staged[1..];
    assert!(
        checkpoint.len() >= 2,
        "a multi-buffer checkpoint: {reported:?}"
    );
    assert_eq!(staged.len(), chunks(total), "{reported:?}");
    let mut previous = None;
    for report in checkpoint {
        let Reported::Checkpoint(copied, of) = *report else {
            panic!("staging reported before the checkpoint was sealed: {reported:?}");
        };
        assert!(copied <= of);
        if let Some((before, before_of)) = previous {
            assert_eq!(of, before_of, "the checkpoint total changed");
            assert!(
                copied > before,
                "checkpoint progress went back: {reported:?}"
            );
        }
        previous = Some((copied, of));
    }
    let (copied, of) = previous.unwrap();
    assert_eq!(copied, of, "the checkpoint finished before it was sealed");
    let mut previous = 0;
    for report in staged {
        let Reported::Staged(copied, of) = *report else {
            panic!("checkpoint progress after sealing: {reported:?}");
        };
        assert_eq!(of, total);
        assert!(copied > previous && copied <= total, "{reported:?}");
        previous = copied;
    }
    assert_eq!(previous, total);

    job.commit(&document).unwrap();
    let mut expected = original;
    expected.splice(1..1, std::iter::repeat_n(0x5a, inserted));
    *expected.last_mut().unwrap() = b'E';
    assert_eq!(fs::read(&path).unwrap(), expected);
    assert!(!recovery_pending(&path).unwrap());
}

#[test]
fn a_partial_write_retries_the_same_chunk_despite_the_advanced_file_cursor() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("source.bin");
    let mut expected = vec![0x31; MAX_READ_BYTES + 7];
    fs::write(&path, &expected).unwrap();
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document
        .overwrite(FileOffset::new(MAX_READ_BYTES as u64), &[0x5a])
        .unwrap();
    let SaveStart::Staging(mut job) = SaveJob::begin(&document, false).unwrap() else {
        panic!("expected an active save");
    };
    job.step(&mut document).unwrap();
    let before = job.progress();
    let error = with_fault(Fault::PartialWrite, || job.step(&mut document).unwrap_err());
    assert_fault(&error, Fault::PartialWrite);
    assert_eq!(job.progress(), before);
    job.step(&mut document).unwrap();
    assert!(job.is_staged());
    job.commit(&document).unwrap();
    expected[MAX_READ_BYTES] = 0x5a;
    assert_eq!(fs::read(&path).unwrap(), expected);
    assert!(!recovery_pending(&path).unwrap());
}

#[test]
fn failures_with_a_published_record_preserve_recoverable_contents() {
    for point in [
        Fault::DirectorySync,
        Fault::MetadataApply,
        Fault::MetadataSync,
        Fault::Replace,
        Fault::ReplacedSync,
        Fault::Reopen,
        Fault::Cleanup,
    ] {
        let (directory, path, mut document) = fixture();
        let error = with_fault(point, || save_document(&mut document).unwrap_err());
        assert_fault(&error, point);
        match point {
            Fault::ReplacedSync | Fault::Reopen => {
                assert!(matches!(error, SaveError::ReplacedButRefreshFailed(_)))
            }
            Fault::Cleanup => assert!(matches!(
                error,
                SaveError::ReplacedButRecoveryCleanupFailed(_)
            )),
            _ => assert!(matches!(error, SaveError::RecoveryRetained(_))),
        }
        assert!(document.is_dirty());
        assert!(
            save_document(&mut document).is_err(),
            "pending or stale saves must refuse a second write"
        );

        let committed = matches!(point, Fault::ReplacedSync | Fault::Reopen | Fault::Cleanup);
        let expected_state = if committed {
            RecoveryState::Committed
        } else {
            RecoveryState::Prepared
        };
        let original = if committed { TARGET } else { SOURCE };
        assert_eq!(fs::read(&path).unwrap(), original);
        let recovery = Recovery::open(&path).unwrap();
        assert_eq!(recovery.state().unwrap(), expected_state);
        let output = directory.path().join("recovered.bin");
        assert_eq!(recovery.copy(&output).unwrap(), expected_state);
        assert_eq!(fs::read(output).unwrap(), TARGET);
        assert_eq!(recovery.clear().unwrap(), expected_state);
        assert_eq!(fs::read(&path).unwrap(), original);

        if committed {
            let opened = FileSource::open(&path).unwrap();
            document.rebase(opened);
            assert_logical(&mut document, TARGET);
            assert!(!document.undo().unwrap());
            assert!(!document.is_dirty());
        } else {
            assert_logical(&mut document, TARGET);
            assert_retry_is_exact(&path, &mut document);
        }
    }
}
