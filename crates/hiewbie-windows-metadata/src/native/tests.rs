use super::*;
use std::{
    fs::OpenOptions,
    io::Read,
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};

/// A directory removed on drop. The crate has no tempfile dependency.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "hiewbie-remove-name-{}-{}",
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

/// The fallback save moves the open original into a reservation directory,
/// removes it there and then removes the directory. On build 17763 an ordinary
/// deletion left the name until the editor closed the original, and the
/// directory removal failed with ERROR_DIR_NOT_EMPTY.
#[test]
fn a_removed_name_leaves_its_directory_while_the_file_stays_open() {
    let scratch = Scratch::new();
    let reserve = scratch.0.join("reserve");
    fs::create_dir(&reserve).unwrap();
    let original = scratch.0.join("source.bin");
    fs::write(&original, b"old").unwrap();
    let mut source = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&original)
        .unwrap();
    let backup = reserve.join("original");
    fs::rename(&original, &backup).unwrap();
    let published = reserve.join("stage");
    fs::write(&published, b"new").unwrap();
    let held_stage = File::open(&published).unwrap();
    fs::hard_link(&published, &original).unwrap();

    remove_name_now(&backup).unwrap();
    remove_name_now(&published).unwrap();

    assert_eq!(
        fs::symlink_metadata(&backup).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    fs::remove_dir(&reserve).unwrap();
    let mut old = Vec::new();
    source.read_to_end(&mut old).unwrap();
    assert_eq!(old, b"old");
    assert_eq!(fs::read(&original).unwrap(), b"new");
    drop(held_stage);
}

#[test]
fn a_missing_name_is_reported() {
    let scratch = Scratch::new();
    let error = remove_name_now(&scratch.0.join("missing")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}
