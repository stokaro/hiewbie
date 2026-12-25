//! The archives of `tests/fixtures/archives` inside the test program, because
//! some test machines have no source tree.

use std::fs;
use std::path::PathBuf;

macro_rules! archives {
    ($($name:literal),+ $(,)?) => {
        &[$(($name, include_bytes!(concat!("archives/", $name)).as_slice())),+]
    };
}

const ARCHIVES: &[(&str, &[u8])] = archives![
    "locked.zip",
    "password.txt",
    "readme.txt.gz",
    "sealed.7z",
    "setup.exe",
    "tools.7z",
    "tools.jar",
    "tools.tar.gz",
    "tools.zip",
];

/// A folder with all the archives and the password of the encrypted ones,
/// removed at the end of the test.
pub(crate) struct Archives(tempfile::TempDir);

impl Archives {
    pub(crate) fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        for (name, bytes) in ARCHIVES {
            fs::write(folder.path().join(name), bytes).unwrap();
        }
        Self(folder)
    }

    /// The system's own spelling of the path, which a member keeps.
    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.0.path().canonicalize().unwrap().join(name)
    }
}
