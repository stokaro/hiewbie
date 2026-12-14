//! Saved grants to run original HEM modules through an isolated helper. A grant
//! names the SHA-256 of one module file, so a changed file asks again. The file
//! holds hashes and file names, never document bytes or full paths.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::storage;

const VERSION: u32 = 1;
const MAX_BYTES: usize = 64 * 1024;
/// Saved grants at most; a module beyond them is allowed once at a time.
pub(crate) const MAX_GRANTS: usize = 256;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HemGrant {
    /// Lowercase hexadecimal SHA-256 of the module file.
    pub(crate) sha256: String,
    /// The file name when the user allowed it, to show in a review.
    pub(crate) file: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    version: u32,
    modules: Vec<HemGrant>,
}

/// The stored grants; none when the file does not exist.
pub(crate) fn read(path: &Path) -> Result<Vec<HemGrant>, String> {
    storage::read(path, MAX_BYTES)?.map_or_else(|| Ok(Vec::new()), |bytes| decode(path, &bytes))
}

fn decode(path: &Path, bytes: &[u8]) -> Result<Vec<HemGrant>, String> {
    let invalid = |error: String| format!("Invalid saved HEM grants {}: {error}", path.display());
    let saved: Saved = serde_json::from_slice(bytes).map_err(|error| invalid(error.to_string()))?;
    if saved.version != VERSION {
        return Err(invalid(format!("unsupported version {}", saved.version)));
    }
    if saved.modules.len() > MAX_GRANTS {
        return Err(invalid("too many entries".into()));
    }
    if let Some(grant) = saved.modules.iter().find(|grant| !is_sha256(&grant.sha256)) {
        return Err(invalid(format!("{:?} is not a SHA-256", grant.sha256)));
    }
    Ok(saved.modules)
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Replace the stored grants. An existing file that does not parse as saved
/// grants is left alone.
pub(crate) fn write(path: &Path, modules: Vec<HemGrant>) -> Result<(), String> {
    if modules.len() > MAX_GRANTS {
        return Err(format!(
            "At most {MAX_GRANTS} HEM modules can be always allowed"
        ));
    }
    let existing = storage::read(path, MAX_BYTES)?;
    if let Some(bytes) = &existing {
        decode(path, bytes)?;
    }
    let bytes = storage::json(
        &Saved {
            version: VERSION,
            modules,
        },
        MAX_BYTES,
    )?;
    storage::write(path, &bytes, existing.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grants_round_trip_and_never_replace_another_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("nested").join("hem-grants.json");
        assert!(read(&path).unwrap().is_empty());
        let grant = HemGrant {
            sha256: "4d0c6a4f924527c03507844a8b47776aa954f45fb1b373183a4844772ccdec1f".into(),
            file: "XorBlock.hem".into(),
        };
        write(&path, vec![grant.clone()]).unwrap();
        assert_eq!(read(&path).unwrap(), vec![grant.clone()]);
        write(&path, Vec::new()).unwrap();
        assert!(read(&path).unwrap().is_empty());

        std::fs::write(
            &path,
            br#"{"version": 1, "modules": [{"sha256": "ABC", "file": "x"}]}"#,
        )
        .unwrap();
        assert!(read(&path).unwrap_err().contains("is not a SHA-256"));
        std::fs::write(&path, br#"{"version": 2, "modules": []}"#).unwrap();
        assert!(read(&path).unwrap_err().contains("unsupported version 2"));
        std::fs::write(&path, b"[HiewIni 5.03]\n").unwrap();
        assert!(write(&path, vec![grant]).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"[HiewIni 5.03]\n");
    }
}
