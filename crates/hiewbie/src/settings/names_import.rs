//! Remembered answers to the question about a HIEW `.names` file beside a
//! document (H22-17). The answers stay with the per-document state, never
//! beside the inspected files.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::storage;

const VERSION: u32 = 1;
const MAX_BYTES: usize = 64 * 1024;
const MAX_DOCUMENTS: usize = 256;
const MAX_PATH_BYTES: usize = 4096;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    path: PathBuf,
    import: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Answers {
    version: u32,
    documents: Vec<Answer>,
}

/// The file in the state directory.
pub(crate) fn default_path() -> Option<PathBuf> {
    super::state_directory().map(|directory| directory.join("names-import.json"))
}

/// The remembered answer for a document: import or not.
pub(crate) fn answer(path: &Path, document: &Path) -> Result<Option<bool>, String> {
    let document = key(document)?;
    Ok(read(path)?
        .into_iter()
        .find(|answer| answer.path == document)
        .map(|answer| answer.import))
}

/// Remembers the answer for a document, most recent first.
pub(crate) fn remember(path: &Path, document: &Path, import: bool) -> Result<(), String> {
    let document = key(document)?;
    // An unreadable file stays as it is for recovery.
    let existing = storage::read(path, MAX_BYTES)?;
    let mut documents = match &existing {
        Some(bytes) => decode(path, bytes)?,
        None => Vec::new(),
    };
    documents.retain(|answer| answer.path != document);
    documents.insert(
        0,
        Answer {
            path: document,
            import,
        },
    );
    documents.truncate(MAX_DOCUMENTS);
    let mut answers = Answers {
        version: VERSION,
        documents,
    };
    loop {
        match storage::json(&answers, MAX_BYTES) {
            Ok(bytes) => return storage::write(path, &bytes, existing.is_some()),
            Err(error) if answers.documents.len() <= 1 => return Err(error),
            Err(_) => {
                answers.documents.pop();
            }
        }
    }
}

fn read(path: &Path) -> Result<Vec<Answer>, String> {
    storage::read(path, MAX_BYTES)?.map_or_else(|| Ok(Vec::new()), |bytes| decode(path, &bytes))
}

fn decode(path: &Path, bytes: &[u8]) -> Result<Vec<Answer>, String> {
    let invalid = |error: String| format!("Invalid Names answers {}: {error}", path.display());
    let answers: Answers =
        serde_json::from_slice(bytes).map_err(|error| invalid(error.to_string()))?;
    if answers.version != VERSION {
        return Err(invalid(format!("unsupported version {}", answers.version)));
    }
    if answers.documents.len() > MAX_DOCUMENTS
        || answers.documents.iter().any(|answer| !valid(&answer.path))
    {
        return Err(invalid(
            "invalid document path or too many documents".into(),
        ));
    }
    let paths = answers
        .documents
        .iter()
        .map(|answer| &answer.path)
        .collect::<std::collections::BTreeSet<_>>();
    if paths.len() != answers.documents.len() {
        return Err(invalid("duplicate document paths".into()));
    }
    Ok(answers.documents)
}

/// The absolute path that identifies a document.
fn key(document: &Path) -> Result<PathBuf, String> {
    let path = std::path::absolute(document).map_err(|error| error.to_string())?;
    if valid(&path) {
        Ok(path)
    } else {
        Err("Only UTF-8 paths up to 4096 bytes can be remembered".into())
    }
}

fn valid(path: &Path) -> bool {
    path.is_absolute()
        && path
            .to_str()
            .is_some_and(|path| path.len() <= MAX_PATH_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_versioned_per_document_and_leave_the_documents_alone() {
        let directory = tempfile::tempdir().unwrap();
        let store = directory.path().join("state").join("names-import.json");
        let first = directory.path().join("first.bin");
        let second = directory.path().join("second.bin");
        std::fs::write(&first, b"ABCD").unwrap();
        assert_eq!(answer(&store, &first).unwrap(), None);
        remember(&store, &first, true).unwrap();
        remember(&store, &second, false).unwrap();
        assert_eq!(answer(&store, &first).unwrap(), Some(true));
        assert_eq!(answer(&store, &second).unwrap(), Some(false));
        // A new answer replaces the old one and moves to the front.
        remember(&store, &first, false).unwrap();
        assert_eq!(answer(&store, &first).unwrap(), Some(false));
        let text = std::fs::read_to_string(&store).unwrap();
        assert!(
            text.find("first.bin").unwrap() < text.find("second.bin").unwrap(),
            "{text}"
        );
        assert_eq!(std::fs::read(&first).unwrap(), b"ABCD");
        assert!(!directory.path().join("first.names").exists());
    }

    #[test]
    fn invalid_answers_are_reported_and_kept() {
        let directory = tempfile::tempdir().unwrap();
        let store = directory.path().join("names-import.json");
        let document = directory.path().join("raw.bin");
        let broken = br#"{"version": 2, "documents": []}"#;
        std::fs::write(&store, broken).unwrap();
        assert!(
            answer(&store, &document)
                .unwrap_err()
                .contains("unsupported version 2")
        );
        assert!(remember(&store, &document, true).is_err());
        assert_eq!(std::fs::read(&store).unwrap(), broken);
        std::fs::write(
            &store,
            br#"{"version": 1, "documents": [{"path": "relative", "import": true}]}"#,
        )
        .unwrap();
        assert!(answer(&store, &document).is_err());
    }

    #[test]
    fn the_oldest_answers_go_first() {
        let directory = tempfile::tempdir().unwrap();
        let store = directory.path().join("names-import.json");
        for index in 0..=MAX_DOCUMENTS {
            remember(&store, &directory.path().join(format!("{index}.bin")), true).unwrap();
        }
        assert_eq!(read(&store).unwrap().len(), MAX_DOCUMENTS);
        assert_eq!(
            answer(&store, &directory.path().join("0.bin")).unwrap(),
            None
        );
        let newest = directory.path().join(format!("{MAX_DOCUMENTS}.bin"));
        assert_eq!(answer(&store, &newest).unwrap(), Some(true));
    }
}
