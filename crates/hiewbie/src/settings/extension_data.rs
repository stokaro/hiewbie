//! Private data of extensions whose manifest says `storage=private`: one file
//! per extension ID. Its content belongs to the extension.

use std::path::{Path, PathBuf};

use hiewbie_core::extensions::AnalysisManifest;
use hiewbie_plugin::MAX_STATE_BYTES;

use super::storage;
use crate::terminal::escaped_text;

/// An ID is at most 32 lowercase letters, digits and dashes. The prefix keeps
/// it apart from the device names Windows reserves, such as `con`.
fn file(directory: &Path, id: &str) -> PathBuf {
    directory.join(format!("extension-{id}.data"))
}

/// What the extension stored last. Empty without a file, and for a module
/// that keeps nothing.
pub(crate) fn read(
    directory: Option<&Path>,
    manifest: &AnalysisManifest,
) -> Result<Vec<u8>, String> {
    let Some(directory) = directory.filter(|_| manifest.storage) else {
        return Ok(Vec::new());
    };
    storage::read(&file(directory, &manifest.id), MAX_STATE_BYTES)
        .map(Option::unwrap_or_default)
        .map_err(|error| {
            escaped_text(&format!(
                "Private data: {error}; F6 in the extension list removes it"
            ))
        })
}

/// Replace the data of one extension. Empty data removes the file.
pub(crate) fn write(
    directory: Option<&Path>,
    manifest: &AnalysisManifest,
    data: &[u8],
) -> Result<(), String> {
    let directory = directory.ok_or("No state directory to keep the extension's private data")?;
    if data.is_empty() {
        return remove(directory, &manifest.id).map(|_| ());
    }
    let path = file(directory, &manifest.id);
    storage::write(&path, data, path.exists()).map_err(|error| escaped_text(&error))
}

/// Remove the data of one extension. Returns whether there was any.
pub(crate) fn remove(directory: &Path, id: &str) -> Result<bool, String> {
    let path = file(directory, id);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(escaped_text(&format!(
            "Cannot remove {}: {error}",
            path.display()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use hiewbie_core::extensions::{ArtifactIdentity, Input};

    use super::*;

    fn manifest(id: &str, storage: bool) -> AnalysisManifest {
        AnalysisManifest {
            id: id.into(),
            name: "Test".into(),
            version: "1".into(),
            identity: ArtifactIdentity { sha256: [0; 32] },
            input: Input::Window,
            formats: Vec::new(),
            names: false,
            image: false,
            view: false,
            edits: None,
            storage,
            output: None,
            long: false,
            provides: None,
            uses: Vec::new(),
            origins: Vec::new(),
            programs: Vec::new(),
            links: Vec::new(),
            modified_time: false,
            actions: Vec::new(),
            arguments: Vec::new(),
            integration: None,
            help: Vec::new(),
            contributions: Default::default(),
        }
    }

    #[test]
    fn each_extension_has_one_bounded_file_of_its_own() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("nested");
        let at = Some(directory.as_path());
        let (con, other) = (manifest("con", true), manifest("other", true));
        assert_eq!(read(at, &con), Ok(Vec::new()));
        write(at, &con, b"one").unwrap();
        write(at, &con, b"two").unwrap();
        assert_eq!(read(at, &con), Ok(b"two".to_vec()));
        assert_eq!(read(at, &other), Ok(Vec::new()));
        // A manifest that no longer declares storage gets nothing.
        assert_eq!(read(at, &manifest("con", false)), Ok(Vec::new()));

        // Empty data leaves no file behind.
        write(at, &con, b"").unwrap();
        write(at, &con, b"").unwrap();
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 0);
        assert_eq!(remove(&directory, "con"), Ok(false));

        // An oversized file is an error, and removing it helps.
        std::fs::write(
            directory.join("extension-con.data"),
            vec![0; MAX_STATE_BYTES + 1],
        )
        .unwrap();
        assert!(
            read(at, &con)
                .unwrap_err()
                .contains("F6 in the extension list")
        );
        assert_eq!(remove(&directory, "con"), Ok(true));
        assert_eq!(read(at, &con), Ok(Vec::new()));

        assert_eq!(read(None, &con), Ok(Vec::new()));
        assert!(write(None, &con, b"one").is_err());
    }
}
