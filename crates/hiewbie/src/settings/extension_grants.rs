//! Saved decisions about extension edit proposals. The file holds extension
//! IDs, module hashes and decisions; never document bytes or paths.

use std::path::Path;

use hiewbie_core::extensions::{MAX_SAVED_EDIT_DECISIONS, SavedEditDecision};
use serde::{Deserialize, Serialize};

use super::storage;

const VERSION: u32 = 1;
const MAX_BYTES: usize = 16 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    version: u32,
    extensions: Vec<SavedEditDecision>,
}

/// The stored decisions; none when the file does not exist.
pub(crate) fn read(path: &Path) -> Result<Vec<SavedEditDecision>, String> {
    storage::read(path, MAX_BYTES)?.map_or_else(|| Ok(Vec::new()), |bytes| decode(path, &bytes))
}

fn decode(path: &Path, bytes: &[u8]) -> Result<Vec<SavedEditDecision>, String> {
    let invalid = |error: String| format!("Invalid saved decisions {}: {error}", path.display());
    let saved: Saved = serde_json::from_slice(bytes).map_err(|error| invalid(error.to_string()))?;
    if saved.version != VERSION {
        return Err(invalid(format!("unsupported version {}", saved.version)));
    }
    if saved.extensions.len() > MAX_SAVED_EDIT_DECISIONS {
        return Err(invalid("too many entries".into()));
    }
    Ok(saved.extensions)
}

/// Replace the stored decisions. An existing file that does not parse as
/// saved decisions is left alone.
pub(crate) fn write(path: &Path, extensions: Vec<SavedEditDecision>) -> Result<(), String> {
    let existing = storage::read(path, MAX_BYTES)?;
    if let Some(bytes) = &existing {
        decode(path, bytes)?;
    }
    let bytes = storage::json(
        &Saved {
            version: VERSION,
            extensions,
        },
        MAX_BYTES,
    )?;
    storage::write(path, &bytes, existing.is_some())
}

#[cfg(test)]
mod tests {
    use hiewbie_core::extensions::EditDecision;

    use super::*;

    #[test]
    fn saved_decisions_round_trip_and_never_replace_another_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory
            .path()
            .join("nested")
            .join("extension-grants.json");
        assert!(read(&path).unwrap().is_empty());
        let record = SavedEditDecision {
            id: "int3-to-nop".into(),
            sha256: "4d0c6a4f924527c03507844a8b47776aa954f45fb1b373183a4844772ccdec1f".into(),
            decision: EditDecision::Allow,
        };
        write(&path, vec![record.clone()]).unwrap();
        assert_eq!(read(&path).unwrap(), vec![record.clone()]);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"decision\": \"allow\""), "{text}");
        write(&path, Vec::new()).unwrap();
        assert!(read(&path).unwrap().is_empty());

        std::fs::write(&path, br#"{"version": 2, "extensions": []}"#).unwrap();
        assert!(read(&path).unwrap_err().contains("unsupported version 2"));
        std::fs::write(&path, b"[HiewIni 5.03]\n").unwrap();
        assert!(write(&path, vec![record]).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"[HiewIni 5.03]\n");
    }
}
