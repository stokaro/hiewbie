use super::*;
use crate::file::{
    Recovery, SaveJob, SaveStart, SpillFile, recovery_pending, save_document,
    save_faults::with_fault,
};
use hiewbie_core::{MAX_EDIT_BYTES, SpillLimits};
use tempfile::TempDir;

const LEN: u64 = MIN_FILE_BYTES + 5;
const FIRST: u64 = 0x1000;
const LAST: u64 = LEN - 3;

/// A directory on a file system that takes in-place saves. In a container the
/// temporary directory is on overlayfs, but `/dev/shm` is a tmpfs.
fn directory() -> TempDir {
    let directory = tempfile::tempdir().unwrap();
    #[cfg(target_os = "linux")]
    if !survives_opening(&File::open(directory.path()).unwrap()) {
        return tempfile::tempdir_in("/dev/shm").unwrap();
    }
    directory
}

/// A large file with one byte changed near its start and three at its end.
fn fixture() -> (TempDir, PathBuf, Document<FileSource>) {
    let directory = directory();
    let path = directory.path().join("large.bin");
    let mut file = File::create(&path).unwrap();
    file.set_len(LEN).unwrap();
    write_all_at(&mut file, FIRST, b"old").unwrap();
    write_all_at(&mut file, LAST, b"end").unwrap();
    drop(file);
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.overwrite(FileOffset::new(FIRST), b"O").unwrap();
    document.overwrite(FileOffset::new(LAST), b"END").unwrap();
    (directory, path, document)
}

fn bytes(path: &Path) -> (Vec<u8>, Vec<u8>) {
    let mut file = File::open(path).unwrap();
    assert_eq!(file.metadata().unwrap().len(), LEN);
    let (mut first, mut last) = (vec![0; 3], vec![0; 3]);
    read_exact_at(&mut file, FIRST, &mut first).unwrap();
    read_exact_at(&mut file, LAST, &mut last).unwrap();
    (first, last)
}

fn pair(first: &str, last: &str) -> (Vec<u8>, Vec<u8>) {
    (first.into(), last.into())
}

fn entries(directory: &TempDir) -> usize {
    fs::read_dir(directory.path()).unwrap().count()
}

fn id(path: &Path) -> FileId {
    FileId::read(&File::open(path).unwrap()).unwrap()
}

fn staged(document: &mut Document<FileSource>) -> SaveJob {
    let SaveStart::Staging(mut job) = SaveJob::begin(document, false).unwrap() else {
        panic!("expected an active save");
    };
    while !job.is_staged() {
        job.step(document).unwrap();
    }
    job
}

/// Stop the save at `point` and return the record that it leaves.
fn interrupted(point: Fault) -> (TempDir, PathBuf, Recovery) {
    let (directory, path, mut document) = fixture();
    let error = with_fault(point, || save_document(&mut document).unwrap_err());
    assert!(matches!(error, SaveError::RecoveryRetained(_)), "{error}");
    assert!(document.is_dirty());
    drop(document);
    let recovery = Recovery::open(&path).unwrap();
    assert_eq!(recovery.lengths(), (LEN, LEN));
    (directory, path, recovery)
}

#[test]
fn a_large_file_keeps_its_place_and_only_the_changed_bytes_are_written() {
    let (directory, path, mut document) = fixture();
    let before = id(&path);
    let opened = fs::metadata(&path).unwrap().modified().unwrap();
    let saved = save_document(&mut document).unwrap();
    assert_eq!(id(&path), before);
    assert_eq!(bytes(&path), pair("Old", "END"));
    assert_eq!(entries(&directory), 1);
    document.rebase(saved);
    assert!(!document.is_dirty());
    document.overwrite(FileOffset::new(FIRST), b"o").unwrap();
    let saved = save_document(&mut document).unwrap();
    assert_eq!(id(&path), before);
    assert_eq!(bytes(&path), pair("old", "END"));
    // Leaving the file restores the time from before the first save.
    saved.restore_modified_on_close().unwrap();
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), opened);
}

#[test]
fn another_length_and_a_small_file_use_a_replacement() {
    let (directory, path, mut document) = fixture();
    let before = id(&path);
    document.insert_fill(FileOffset::new(4), 1, 0xa5).unwrap();
    save_document(&mut document).unwrap();
    assert_ne!(id(&path), before);
    assert_eq!(fs::metadata(&path).unwrap().len(), LEN + 1);
    assert_eq!(entries(&directory), 1);

    let small = directory.path().join("small.bin");
    fs::write(&small, b"small").unwrap();
    let before = id(&small);
    let mut document = Document::new(FileSource::open(&small).unwrap());
    document.overwrite(FileOffset::new(0), b"S").unwrap();
    save_document(&mut document).unwrap();
    assert_ne!(id(&small), before);
    assert_eq!(fs::read(&small).unwrap(), b"Small");
}

/// What a save must not change. The identity of the file is not here, because a
/// small file is replaced by a new one.
fn kept(path: &Path) -> Vec<(&'static str, String)> {
    let metadata = fs::metadata(path).unwrap();
    let mut kept = Vec::new();
    #[cfg(any(windows, target_os = "macos"))]
    kept.push(("created", format!("{:?}", metadata.created().unwrap())));
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        kept.push(("mode", format!("{:o}", metadata.mode())));
        kept.push(("owner", format!("{}:{}", metadata.uid(), metadata.gid())));
        kept.push(("names", metadata.nlink().to_string()));
    }
    #[cfg(any(target_os = "freebsd", target_os = "linux", target_os = "macos"))]
    {
        use crate::file::save_metadata::flags;
        let flags = flags::read(&File::open(path).unwrap()).unwrap();
        kept.push(("flags", format!("{flags:x}")));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        kept.push(("attributes", format!("{:x}", metadata.file_attributes())));
        let mut note = path.as_os_str().to_owned();
        note.push(":note");
        kept.push(("stream", fs::read_to_string(note).unwrap_or_default()));
    }
    kept
}

/// The same change on both sides of the limit of 32 MiB keeps the same metadata.
#[test]
fn a_small_and_a_large_file_keep_the_same_metadata() {
    use std::time::Duration;
    for length in [4096, MIN_FILE_BYTES] {
        let directory = directory();
        let path = directory.path().join("file.bin");
        let file = File::create(&path).unwrap();
        file.set_len(length).unwrap();
        let _old = SystemTime::now() - Duration::from_secs(86_400);
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileTimesExt;
            file.set_times(fs::FileTimes::new().set_created(_old))
                .unwrap();
        }
        #[cfg(target_os = "macos")]
        {
            use std::os::macos::fs::FileTimesExt;
            file.set_times(fs::FileTimes::new().set_created(_old))
                .unwrap();
        }
        drop(file);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o654)).unwrap();
        }
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{IFlags, ioctl_getflags, ioctl_setflags};
            // Not every file system of a test has them.
            let file = File::open(&path).unwrap();
            if let Ok(flags) = ioctl_getflags(&file) {
                let _ = ioctl_setflags(&file, flags | IFlags::NODUMP | IFlags::NOATIME);
            }
        }
        #[cfg(any(target_os = "macos", target_os = "freebsd"))]
        for flags in ["nodump", "hidden"] {
            let status = std::process::Command::new("chflags")
                .arg(flags)
                .arg(&path)
                .status();
            // UFS has no hidden files.
            assert!(status.unwrap().success() || cfg!(target_os = "freebsd"));
        }
        #[cfg(windows)]
        {
            let mut note = path.as_os_str().to_owned();
            note.push(":note");
            fs::write(note, "kept").unwrap();
            let hide = std::process::Command::new("attrib")
                .arg("+h")
                .arg(&path)
                .status();
            assert!(hide.unwrap().success());
        }
        let before = kept(&path);
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(100), b"X").unwrap();
        assert_eq!(replaced(&path, &mut document), length < MIN_FILE_BYTES);
        assert_eq!(kept(&path), before, "{length} bytes");
        assert_eq!(entries(&directory), 1);
    }
}

/// A new file would keep only one of the names, so F9 writes into the file. An
/// edit that needs a new file is refused.
#[test]
fn an_edit_of_a_file_with_several_names_is_visible_under_all_of_them() {
    let directory = directory();
    let [path, other] = ["file.bin", "other.bin"].map(|name| directory.path().join(name));
    fs::write(&path, b"original").unwrap();
    fs::hard_link(&path, &other).unwrap();
    let source = FileSource::open(&path).unwrap();
    assert_eq!(source.link_count().unwrap(), 2);
    assert_eq!(source.replacement_restriction().unwrap(), None);
    let mut document = Document::new(source);
    document.overwrite(FileOffset::new(0), b"O").unwrap();
    assert!(!replaced(&path, &mut document));
    for path in [&path, &other] {
        assert_eq!(fs::read(path).unwrap(), b"Original");
    }
    assert_eq!(id(&path), id(&other));
    assert_eq!(entries(&directory), 2);

    let mut document = Document::new(FileSource::open(&other).unwrap());
    document.insert(FileOffset::new(8), b"!").unwrap();
    let error = save_document(&mut document).unwrap_err().to_string();
    assert!(error.contains("several names"), "{error}");
    assert!(document.is_dirty());
    assert_eq!(fs::read(&path).unwrap(), b"Original");
    assert_eq!(entries(&directory), 2);
}

/// Only root can give a file away, so the ordinary runs skip this.
#[cfg(unix)]
#[test]
fn a_small_file_of_another_user_keeps_its_owner() {
    use std::os::unix::fs::{MetadataExt, chown};
    let directory = directory();
    let path = directory.path().join("file.bin");
    fs::write(&path, b"original").unwrap();
    if chown(&path, Some(12), Some(13)).is_err() {
        eprintln!("SKIP: a file of another user needs root");
        return;
    }
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.overwrite(FileOffset::new(0), b"O").unwrap();
    assert!(!replaced(&path, &mut document));
    let metadata = fs::metadata(&path).unwrap();
    assert_eq!((metadata.uid(), metadata.gid()), (12, 13));
    assert_eq!(fs::read(&path).unwrap(), b"Original");
}

/// Save `document` and tell whether the path names a new file afterward.
fn replaced(path: &Path, document: &mut Document<FileSource>) -> bool {
    let before = id(path);
    save_document(document).unwrap();
    id(path) != before
}

#[test]
fn more_changed_bytes_than_the_record_holds_use_a_replacement() {
    let limit = MAX_CHANGED_BYTES as usize;
    for (length, replacement) in [(limit, false), (limit + 1, true)] {
        let (directory, path, _) = fixture();
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document
            .attach_spill(
                Box::new(SpillFile::new(directory.path().join("spill"))),
                SpillLimits::default(),
            )
            .unwrap();
        for start in (0..length).step_by(MAX_EDIT_BYTES) {
            let bytes = vec![0xa5; MAX_EDIT_BYTES.min(length - start)];
            document
                .overwrite_bulk(FileOffset::new(start as u64), &bytes)
                .unwrap();
        }
        assert_eq!(replaced(&path, &mut document), replacement, "{length}");
        let mut stored = vec![0; length + 1];
        read_exact_at(&mut File::open(&path).unwrap(), 0, &mut stored).unwrap();
        assert_eq!(stored.pop(), Some(0));
        assert!(stored.iter().all(|&byte| byte == 0xa5), "{length}");
    }
}

#[test]
fn more_ranges_than_a_patch_holds_use_a_replacement() {
    for (ranges, replacement) in [(MAX_PATCH_RANGES, false), (MAX_PATCH_RANGES + 1, true)] {
        let (_directory, path, _) = fixture();
        let mut document = Document::new(FileSource::open(&path).unwrap());
        // Every second byte keeps its value, so each new byte is a range.
        let pairs = [0xa5, 0].repeat(ranges);
        for (index, chunk) in pairs.chunks(MAX_EDIT_BYTES).enumerate() {
            let offset = 0x2000 + index * MAX_EDIT_BYTES;
            document
                .overwrite(FileOffset::new(offset as u64), chunk)
                .unwrap();
        }
        assert_eq!(replaced(&path, &mut document), replacement, "{ranges}");
        let mut stored = vec![0; 2 * ranges];
        read_exact_at(&mut File::open(&path).unwrap(), 0x2000, &mut stored).unwrap();
        assert!(stored == pairs, "{ranges}");
    }
}

/// Writing clears these bits, and a replacement sets them again.
#[cfg(unix)]
#[test]
fn a_set_id_program_is_replaced() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    for bits in [0o4755, 0o2755] {
        let (_directory, path, _) = fixture();
        // The group of the directory can be one that the user is not in.
        std::os::unix::fs::chown(&path, None, Some(rustix::process::getegid().as_raw())).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(bits)).unwrap();
        assert_eq!(mode(&path), bits);
        let mut document = Document::new(FileSource::open(&path).unwrap());
        document.overwrite(FileOffset::new(FIRST), b"O").unwrap();
        assert!(replaced(&path, &mut document), "{bits:o}");
        assert_eq!(mode(&path), bits);
    }
}

/// macOS stores such a file without compression as soon as a program opens it
/// for writing, so a refused save must not do that.
#[cfg(target_os = "macos")]
#[test]
fn a_compressed_file_is_refused_and_stays_compressed() {
    use std::{os::macos::fs::MetadataExt, process::Command};
    let (directory, path, _) = fixture();
    let packed = directory.path().join("packed");
    fs::create_dir(&packed).unwrap();
    let archive = directory.path().join("large.tar");
    for (options, place) in [("-cf", directory.path()), ("-xf", &packed)] {
        let mut tar = Command::new("/usr/bin/tar");
        if options == "-xf" {
            tar.arg("--hfsCompression");
        }
        tar.arg(options).arg(&archive).arg("-C").arg(place);
        if options == "-cf" {
            tar.arg("large.bin");
        }
        assert!(tar.status().unwrap().success());
    }
    let path = packed.join(path.file_name().unwrap());
    let compressed = || fs::metadata(&path).unwrap().st_flags() & libc::UF_COMPRESSED != 0;
    assert!(compressed(), "tar did not compress the file");
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.overwrite(FileOffset::new(FIRST), b"O").unwrap();
    let error = save_document(&mut document).unwrap_err().to_string();
    assert!(
        error.contains("cannot preserve macOS filesystem compression"),
        "{error}"
    );
    assert!(compressed());
    assert_eq!(fs::read_dir(&packed).unwrap().count(), 1);
    assert_eq!(bytes(&path), pair("old", "end"));
}

/// These systems do not open a running program for writing. macOS does.
#[cfg(any(target_os = "linux", target_os = "freebsd", windows))]
#[test]
fn a_running_program_is_not_written_in_place() {
    use std::{io::ErrorKind, process::Command, thread, time::Duration};
    let (program, arguments): (PathBuf, &[&str]) = if cfg!(windows) {
        let root = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        (root.join("System32/PING.EXE"), &["-n", "600", "127.0.0.1"])
    } else {
        ("/bin/sleep".into(), &["600"])
    };
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(program.file_name().unwrap());
    fs::copy(&program, &path).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // FreeBSD installs its programs without write access.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(LEN)
        .unwrap();
    // A child of another test can still hold the descriptor that wrote it.
    let mut child = (0..200)
        .find_map(|_| {
            let mut command = Command::new(&path);
            command.args(arguments).stdout(std::process::Stdio::null());
            match command.spawn() {
                Err(error) if error.kind() == ErrorKind::ExecutableFileBusy => {
                    thread::sleep(Duration::from_millis(20));
                    None
                }
                result => Some(result.unwrap()),
            }
        })
        .expect("the program never started");
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.overwrite(FileOffset::new(LAST), b"END").unwrap();
    let before = id(&path);
    let mut saved = save_document(&mut document);
    let running = child.try_wait().unwrap().is_none();
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(running);
    if cfg!(windows) {
        // A running program could be renamed there, but not removed.
        let error = saved.unwrap_err().to_string();
        assert!(error.contains("the file is in use"), "{error}");
        assert_eq!(id(&path), before);
        assert_eq!(entries(&directory), 1);
        saved = save_document(&mut document);
    }
    saved.unwrap();
    assert_eq!(entries(&directory), 1);
    assert_eq!(id(&path) == before, cfg!(windows));
    let mut stored = [0; 3];
    read_exact_at(&mut File::open(&path).unwrap(), LAST, &mut stored).unwrap();
    assert_eq!(&stored, b"END");
}

/// A write removes the capabilities, and a new file cannot receive them. Only
/// a privileged user can set them, so the workflow makes the file.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs HIEWBIE_CAPABILITY_FILE, a large file with file capabilities"]
fn a_program_with_file_capabilities_is_refused() {
    let path = PathBuf::from(std::env::var_os("HIEWBIE_CAPABILITY_FILE").unwrap());
    let capability = || {
        let mut value = [0; 64];
        let file = File::open(&path).unwrap();
        let len = rustix::fs::fgetxattr(file, "security.capability", &mut value[..]).unwrap();
        value[..len].to_vec()
    };
    let before = (id(&path), capability());
    let mut document = Document::new(FileSource::open(&path).unwrap());
    assert!(document.source().len() >= MIN_FILE_BYTES);
    document.overwrite(FileOffset::new(FIRST), b"O").unwrap();
    let error = save_document(&mut document).unwrap_err().to_string();
    assert!(error.contains("privileged execution"), "{error}");
    assert_eq!((id(&path), capability()), before);
    assert!(!recovery_pending(&path).unwrap());
}

/// Overlayfs copies such a file when it is opened for writing (#1335). The
/// workflow mounts one and names a file that only the lower layer has.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs HIEWBIE_OVERLAY_FILE, a large file of a lower overlay layer"]
fn a_large_file_of_a_lower_overlay_layer_is_saved() {
    let path = PathBuf::from(std::env::var_os("HIEWBIE_OVERLAY_FILE").unwrap());
    let mut document = Document::new(FileSource::open(&path).unwrap());
    assert!(document.source().len() >= MIN_FILE_BYTES);
    for byte in [b"Y", b"Z"] {
        document.overwrite(FileOffset::new(FIRST), byte).unwrap();
        let saved = save_document(&mut document).unwrap();
        document.rebase(saved);
        assert!(!document.is_dirty());
        let mut stored = [0];
        read_exact_at(&mut File::open(&path).unwrap(), FIRST, &mut stored).unwrap();
        assert_eq!(&stored, byte);
        assert!(!recovery_pending(&path).unwrap());
    }
}

#[test]
fn a_canceled_save_leaves_the_file_and_no_record() {
    let (directory, path, mut document) = fixture();
    let job = staged(&mut document);
    assert!(recovery_pending(&path).unwrap());
    drop(job);
    assert!(!recovery_pending(&path).unwrap());

    let job = staged(&mut document);
    let publication = Publication::default();
    assert!(publication.cancel());
    assert!(matches!(
        job.commit_with_publication(&document, &publication, || panic!("published")),
        Err(SaveError::Canceled)
    ));
    assert_eq!(bytes(&path), pair("old", "end"));
    assert_eq!(entries(&directory), 1);
    assert!(document.is_dirty());
}

#[test]
fn a_failure_before_the_record_is_published_changes_nothing() {
    for point in [Fault::CheckpointSync, Fault::CheckpointPublish] {
        let (directory, path, mut document) = fixture();
        with_fault(point, || save_document(&mut document).unwrap_err());
        assert_eq!(bytes(&path), pair("old", "end"));
        assert_eq!(entries(&directory), 1);
        save_document(&mut document).unwrap();
        assert_eq!(bytes(&path), pair("Old", "END"));
    }
}

#[test]
fn a_file_that_changed_since_it_was_opened_is_not_written() {
    let (directory, path, mut document) = fixture();
    let job = staged(&mut document);
    let mut other = File::options().write(true).open(&path).unwrap();
    write_all_at(&mut other, FIRST, b"new").unwrap();
    other.sync_all().unwrap();
    drop(other);
    assert!(job.commit(&document).is_err());
    assert_eq!(bytes(&path), pair("new", "end"));
    assert_eq!(entries(&directory), 1);
}

#[test]
fn a_save_that_stopped_inside_the_file_can_be_copied_and_taken_back() {
    let (directory, path, recovery) = interrupted(Fault::InPlaceWrite);
    assert_eq!(bytes(&path), pair("Old", "end"));
    assert_eq!(recovery.state().unwrap(), RecoveryState::PartlyWritten);

    let copy = directory.path().join("copy.bin");
    assert_eq!(recovery.copy(&copy).unwrap(), RecoveryState::PartlyWritten);
    assert_eq!(bytes(&copy), pair("Old", "END"));

    let refused = recovery.clear().unwrap_err().to_string();
    assert!(refused.contains("--restore-original"), "{refused}");
    assert!(recovery_pending(&path).unwrap());

    let recovery = Recovery::open(&path).unwrap();
    recovery.restore_original().unwrap();
    assert_eq!(bytes(&path), pair("old", "end"));
    assert_eq!(recovery.state().unwrap(), RecoveryState::Prepared);
    let again = directory.path().join("again.bin");
    recovery.copy(&again).unwrap();
    assert_eq!(bytes(&again), pair("Old", "END"));
    assert_eq!(recovery.clear().unwrap(), RecoveryState::Prepared);
    assert!(!recovery_pending(&path).unwrap());
    assert_eq!(entries(&directory), 3);
}

#[test]
fn a_save_that_stopped_after_its_last_write_is_complete() {
    let (directory, path, recovery) = interrupted(Fault::InPlaceSync);
    assert_eq!(recovery.state().unwrap(), RecoveryState::Committed);
    let copy = directory.path().join("copy.bin");
    assert_eq!(recovery.copy(&copy).unwrap(), RecoveryState::Committed);
    assert_eq!(bytes(&copy), pair("Old", "END"));
    fs::remove_file(copy).unwrap();
    assert_eq!(recovery.clear().unwrap(), RecoveryState::Committed);
    assert_eq!(bytes(&path), pair("Old", "END"));
    assert_eq!(entries(&directory), 1);
}

#[test]
fn a_complete_save_can_be_taken_back() {
    let (directory, path, recovery) = interrupted(Fault::InPlaceSync);
    recovery.restore_original().unwrap();
    assert_eq!(bytes(&path), pair("old", "end"));
    assert_eq!(recovery.state().unwrap(), RecoveryState::Prepared);
    assert_eq!(recovery.clear().unwrap(), RecoveryState::Prepared);
    assert_eq!(entries(&directory), 1);
}

/// The bytes are in the file, but the editor could not open it again or remove
/// the record. The record then says that the save is complete.
#[test]
fn a_failure_after_the_last_write_keeps_the_record() {
    for point in [Fault::Reopen, Fault::Cleanup] {
        let (directory, path, mut document) = fixture();
        let before = id(&path);
        let error = with_fault(point, || save_document(&mut document).unwrap_err());
        assert!(
            match point {
                Fault::Reopen => matches!(error, SaveError::ReplacedButRefreshFailed(_)),
                _ => matches!(error, SaveError::ReplacedButRecoveryCleanupFailed(_)),
            },
            "{error}"
        );
        assert_eq!(id(&path), before);
        assert_eq!(bytes(&path), pair("Old", "END"));
        assert!(document.is_dirty());
        assert!(save_document(&mut document).is_err(), "{point:?}");
        let recovery = Recovery::open(&path).unwrap();
        assert_eq!(recovery.state().unwrap(), RecoveryState::Committed);
        assert_eq!(recovery.clear().unwrap(), RecoveryState::Committed);
        assert_eq!(entries(&directory), 1);
        document.rebase(FileSource::open(&path).unwrap());
        assert!(!document.is_dirty());
    }
}

#[test]
fn a_record_is_not_applied_over_bytes_of_another_program() {
    let (directory, path, recovery) = interrupted(Fault::InPlaceWrite);
    let mut other = File::options().write(true).open(&path).unwrap();
    write_all_at(&mut other, LAST, b"XYZ").unwrap();
    drop(other);
    assert_eq!(recovery.state().unwrap(), RecoveryState::SourceChanged);
    assert!(recovery.restore_original().is_err());
    assert!(recovery.copy(&directory.path().join("copy.bin")).is_err());
    assert_eq!(bytes(&path), pair("Old", "XYZ"));
    assert_eq!(recovery.clear().unwrap(), RecoveryState::SourceChanged);
    assert_eq!(entries(&directory), 1);
}

#[test]
fn a_replaced_file_does_not_receive_the_original_bytes() {
    let (_directory, path, recovery) = interrupted(Fault::InPlaceWrite);
    let moved = path.with_extension("moved");
    fs::rename(&path, &moved).unwrap();
    fs::copy(&moved, &path).unwrap();
    assert_eq!(recovery.state().unwrap(), RecoveryState::SourceChanged);
    assert!(recovery.restore_original().is_err());
    assert_eq!(bytes(&path), pair("Old", "end"));
}

#[test]
fn a_damaged_record_is_refused() {
    let (_directory, path, recovery) = interrupted(Fault::InPlaceWrite);
    drop(recovery);
    let journal = journal_path(&path).unwrap();
    let whole = fs::read(&journal).unwrap();
    for position in [PREFIX_LEN - 1, PREFIX_LEN + 3, whole.len() - DIGEST_LEN - 1] {
        let mut damaged = whole.clone();
        damaged[position] ^= 1;
        fs::write(&journal, damaged).unwrap();
        assert!(Recovery::open(&path).is_err(), "byte {position}");
    }
    for len in [MAGIC.len(), PREFIX_LEN + DIGEST_LEN, whole.len() - 1] {
        fs::write(&journal, &whole[..len]).unwrap();
        assert!(Recovery::open(&path).is_err(), "length {len}");
    }
    assert_eq!(bytes(&path), pair("Old", "end"));
}
