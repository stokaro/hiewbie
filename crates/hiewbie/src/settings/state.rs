//! Isolated document positions. A state file never contains editor bytes or preferences.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{StartupView, storage};

pub(crate) mod legacy;

const STATE_VERSION: u32 = 1;
const MAX_STATE_BYTES: usize = 64 * 1024;
pub(crate) const MAX_RECENT: usize = 64;
const MAX_PATH_BYTES: usize = 4096;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Visit {
    pub(crate) path: PathBuf,
    pub(crate) mode: StartupView,
    pub(crate) offset: u64,
    pub(crate) top: u64,
    pub(crate) at_eof: bool,
    pub(crate) hex_unaligned: bool,
    pub(crate) marked: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct State {
    version: u32,
    visits: Vec<Visit>,
}

pub(crate) fn read(path: &Path) -> Result<Vec<Visit>, String> {
    storage::read(path, MAX_STATE_BYTES)?
        .map_or_else(|| Ok(Vec::new()), |bytes| decode(path, &bytes))
}

fn decode(path: &Path, bytes: &[u8]) -> Result<Vec<Visit>, String> {
    let invalid = |error| format!("Invalid state {}: {error}", path.display());
    if bytes.starts_with(legacy::MAGIC) {
        return Err(invalid(
            "HIEW state requires --import-hiew-state SOURCE DEST".into(),
        ));
    }
    let state: State = serde_json::from_slice(bytes).map_err(|error| invalid(error.to_string()))?;
    validate(&state).map_err(invalid)?;
    Ok(state.visits)
}

fn validate(state: &State) -> Result<(), String> {
    if state.version != STATE_VERSION {
        return Err(format!("unsupported state version {}", state.version));
    }
    if state.visits.len() > MAX_RECENT || state.visits.iter().any(|visit| !valid(visit)) {
        return Err("invalid document path or too many saved entries".into());
    }
    let paths = state
        .visits
        .iter()
        .map(|visit| &visit.path)
        .collect::<BTreeSet<_>>();
    if paths.len() != state.visits.len() {
        return Err("duplicate document paths".into());
    }
    Ok(())
}

pub(crate) fn write(path: &Path, entries: impl Iterator<Item = Visit>) -> Result<(), String> {
    // Validate the on-disk role again before replacing an existing entry.
    let existing = storage::read(path, MAX_STATE_BYTES)?;
    if let Some(bytes) = &existing {
        decode(path, bytes)?;
    }
    let mut state = State {
        version: STATE_VERSION,
        visits: entries.filter(valid).take(MAX_RECENT).collect(),
    };
    loop {
        match storage::json(&state, MAX_STATE_BYTES) {
            Ok(bytes) => return storage::write(path, &bytes, existing.is_some()),
            Err(error) if state.visits.is_empty() => return Err(error),
            Err(_) => {
                state.visits.pop();
            }
        }
    }
}

/// Join the list of this copy of the program with the one that another copy left
/// in the file since this one read it.
///
/// Each entry of `own` tells whether this copy opened the file or only took it from
/// the list. `known` has the paths that were in the list of this copy before.
pub(crate) fn merge(
    own: Vec<(Visit, bool)>,
    mut disk: Vec<Visit>,
    known: &BTreeSet<PathBuf>,
) -> Vec<Visit> {
    if disk.is_empty() {
        return own.into_iter().map(|(visit, _)| visit).collect();
    }
    let listed: Vec<(PathBuf, bool)> = own
        .iter()
        .map(|(visit, _)| (visit.path.clone(), visit.marked))
        .collect();
    // The entries down to the last opened one keep their order here.
    let opened = own.iter().rposition(|(_, opened)| *opened);
    let mut result = Vec::with_capacity(own.len() + disk.len());
    for (visit, opened) in own.into_iter().take(opened.map_or(0, |last| last + 1)) {
        let saved = disk
            .iter()
            .position(|entry| entry.path == visit.path)
            .map(|index| disk.remove(index));
        if opened {
            result.push(visit);
        } else if let Some(saved) = saved {
            // The file can have a newer position. The mark is the one of this copy.
            let marked = visit.marked;
            result.push(Visit { marked, ..saved });
        }
        // Another copy removed the entry from History.
    }
    // The rest has the order of the file. An entry that is known and not listed was
    // removed here, and one that is not known comes from another copy.
    for mut visit in disk {
        match listed.iter().find(|(path, _)| *path == visit.path) {
            Some(&(_, marked)) => visit.marked = marked,
            None if known.contains(&visit.path) => continue,
            None => {}
        }
        result.push(visit);
    }
    result
}

fn valid(visit: &Visit) -> bool {
    visit.path.is_absolute()
        && visit
            .path
            .to_str()
            .is_some_and(|path| path.len() <= MAX_PATH_BYTES)
        && visit.top <= visit.offset
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_round_trip_is_versioned_and_keeps_paths_separate() {
        let directory = tempfile::tempdir().unwrap();
        let document = directory.path().join("raw.bin");
        let state = directory.path().join("session.json");
        std::fs::write(&document, b"ABCD").unwrap();
        assert!(read(&state).unwrap().is_empty());
        write(
            &state,
            std::iter::once(Visit {
                path: document.clone(),
                mode: StartupView::Hex,
                offset: 2,
                top: 0,
                at_eof: false,
                hex_unaligned: false,
                marked: true,
            }),
        )
        .unwrap();
        let restored = read(&state).unwrap();
        assert_eq!(restored[0].path, document);
        assert_eq!(restored[0].offset, 2);
        assert_eq!(restored[0].mode, StartupView::Hex);
        assert!(restored[0].marked);
        assert_eq!(std::fs::read(document).unwrap(), b"ABCD");
        std::fs::write(&state, br#"{"version": 2, "visits": []}"#).unwrap();
        assert!(
            read(&state)
                .unwrap_err()
                .contains("unsupported state version 2")
        );
        std::fs::write(
            &state,
            br#"{"version": 1, "active": "classic", "profiles": {}}"#,
        )
        .unwrap();
        assert!(read(&state).is_err());
    }
}
