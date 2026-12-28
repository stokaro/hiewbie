//! One-way import of HIEW 8.63 save-state format 4.
//! Field locations were measured in sessions made with synthetic documents.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use hiewbie_core::encoding::{self, DecodeStatus, EncodingId};

use super::{MAX_RECENT, MAX_STATE_BYTES, STATE_VERSION, State, Visit, storage, validate};
use crate::settings::StartupView;

pub(super) const MAGIC: &[u8] = b"HiewSave\0";
const FORMAT_863: &[u8] = b"\x04\0\0\0\0\x08\x63";
const PACKED_MAGIC: &[u8] = b"BLZ\x01";
const HEADER_SIZE: usize = 32;
const SESSION_SIZE: usize = 0x21e58;
const FIRST_RECORD: usize = 8;
const RECORD_SIZE: usize = 0xbfe;
const PATH_FIELD_LIMIT: usize = 260;
const FILE_SIZE: usize = 0x25c;
const VIEWPORT_TOP: usize = 0x264;
const CURSOR: usize = 0x27c;
const VIEW_MODE: usize = 0xbd4;

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Import {
    source: PathBuf,
    destination: PathBuf,
    maps: Vec<PathMap>,
    encoding: Option<EncodingId>,
}

#[derive(Debug, Eq, PartialEq)]
struct PathMap {
    source: String,
    destination: PathBuf,
}

impl Import {
    pub(crate) fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Self, String> {
        let (Some(source), Some(destination)) = (args.next(), args.next()) else {
            return Err("--import-hiew-state requires SOURCE and DEST".into());
        };
        let mut request = Self {
            source: source.into(),
            destination: destination.into(),
            maps: Vec::new(),
            encoding: None,
        };
        while let Some(flag) = args.next() {
            if flag == "--map" {
                let (Some(root), Some(destination)) = (args.next(), args.next()) else {
                    return Err("--map requires WINDOWS_ROOT and LOCAL_ROOT".into());
                };
                let root = root.to_str().ok_or("WINDOWS_ROOT must be valid text")?;
                let source = windows_path(root, true).ok_or("Invalid WINDOWS_ROOT")?;
                let destination = PathBuf::from(destination);
                if !destination.is_absolute() {
                    return Err("LOCAL_ROOT must be an absolute path".into());
                }
                if request
                    .maps
                    .iter()
                    .any(|map| map.source.eq_ignore_ascii_case(&source))
                {
                    return Err("Duplicate WINDOWS_ROOT in --map".into());
                }
                request.maps.push(PathMap {
                    source,
                    destination,
                });
            } else if flag == "--encoding" && request.encoding.is_none() {
                let name = args.next().ok_or("--encoding requires NAME")?;
                request.encoding = Some(
                    name.to_str()
                        .and_then(encoding::resolve)
                        .ok_or("Unknown path encoding; use --encodings to list names")?,
                );
            } else {
                return Err("--import-hiew-state accepts --map WINDOWS_ROOT LOCAL_ROOT and one --encoding NAME after SOURCE and DEST".into());
            }
        }
        request
            .maps
            .sort_by_key(|map| std::cmp::Reverse(map.source.len()));
        Ok(request)
    }

    pub(crate) fn run(self) -> Result<(), String> {
        let limit = HEADER_SIZE + brieflz::max_packed_size(SESSION_SIZE);
        let packed = storage::read(&self.source, limit)?
            .ok_or_else(|| format!("HIEW state file {} was not found", self.source.display()))?;
        let state = self
            .decode(&packed)
            .map_err(|error| format!("Invalid HIEW state {}: {error}", self.source.display()))?;
        // The saved paths are input data. Comparing them must not open a
        // document, including a Windows path on a remote share.
        let destination = std::path::absolute(&self.destination)
            .map_err(|error| format!("Invalid destination: {error}"))?;
        let destination = lexical_absolute(&destination);
        if state.visits.iter().any(|visit| {
            let path = lexical_absolute(&visit.path);
            if cfg!(any(windows, target_os = "macos")) {
                path.to_string_lossy()
                    .eq_ignore_ascii_case(&destination.to_string_lossy())
            } else {
                path == destination
            }
        }) {
            return Err("Destination is also listed as an edited document".into());
        }
        // A new file keeps the source and any existing state intact, including
        // when another process creates the destination during conversion.
        let bytes = storage::json(&state, MAX_STATE_BYTES)?;
        storage::write(&self.destination, &bytes, false)
    }

    fn decode(&self, packed: &[u8]) -> Result<State, String> {
        let session = unpack(packed)?;
        let count = read_u32(&session, 4) as usize;
        if count > MAX_RECENT || count > (session.len() - FIRST_RECORD) / RECORD_SIZE {
            return Err("Invalid saved document count".into());
        }

        let mut visits = Vec::with_capacity(count);
        for (index, record) in session[FIRST_RECORD..]
            .chunks_exact(RECORD_SIZE)
            .take(count)
            .enumerate()
        {
            let visit = self
                .visit(record)
                .map_err(|error| format!("Document {}: {error}", index + 1))?;
            visits.push(visit);
        }
        let state = State {
            version: STATE_VERSION,
            visits,
        };
        validate(&state)?;
        Ok(state)
    }

    fn visit(&self, record: &[u8]) -> Result<Visit, String> {
        let path_end = record[..PATH_FIELD_LIMIT]
            .iter()
            .position(|&byte| byte == 0)
            .ok_or("Unterminated document path")?;
        let path = self.document_path(&decode_path(&record[..path_end], self.encoding)?)?;
        let file_size = read_u64(record, FILE_SIZE);
        let top = read_u64(record, VIEWPORT_TOP);
        let offset = read_u64(record, CURSOR);
        if top > offset || offset > file_size {
            return Err("Invalid saved document position".into());
        }
        let mode = match read_u32(record, VIEW_MODE) {
            1 => StartupView::Text,
            2 => StartupView::Hex,
            3 => StartupView::Code,
            _ => return Err("Unknown document view mode".into()),
        };
        Ok(Visit {
            path,
            mode,
            offset,
            top,
            at_eof: offset == file_size,
            hex_unaligned: mode == StartupView::Hex && !top.is_multiple_of(16),
            marked: false,
        })
    }

    fn document_path(&self, path: &str) -> Result<PathBuf, String> {
        let path = windows_path(path, false).ok_or("Expected an absolute Windows document path")?;
        for map in &self.maps {
            if let Some((prefix, suffix)) = path.split_at_checked(map.source.len())
                && prefix.eq_ignore_ascii_case(&map.source)
                && let Some(suffix) = suffix.strip_prefix('/')
            {
                let mut local = map.destination.clone();
                local.extend(suffix.split('/'));
                return Ok(local);
            }
        }
        #[cfg(windows)]
        return Ok(PathBuf::from(path.replace('/', "\\")));
        #[cfg(not(windows))]
        Err(format!("No --map matches {path}"))
    }
}

fn unpack(packed: &[u8]) -> Result<Vec<u8>, String> {
    if !packed.starts_with(MAGIC) {
        return Err("Expected a HIEW save-state file".into());
    }
    if packed.get(MAGIC.len()..16) != Some(FORMAT_863) {
        return Err("Expected HIEW 8.63 save-state format 4".into());
    }
    let Some((header, contents)) = packed.split_at_checked(HEADER_SIZE) else {
        return Err("Truncated compressed state header".into());
    };
    if &header[16..20] != PACKED_MAGIC
        || read_u32(header, 20) as usize != SESSION_SIZE
        || read_u32(header, 24) as usize != contents.len()
    {
        return Err("Invalid BriefLZ state header or size".into());
    }
    let mut session = vec![0; SESSION_SIZE];
    brieflz::depack_safe(contents, &mut session, SESSION_SIZE)
        .map_err(|_| "Invalid BriefLZ state payload")?;
    Ok(session)
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(*bytes[offset..].first_chunk().expect("fixed layout"))
}

fn read_u64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(*bytes[offset..].first_chunk().expect("fixed layout"))
}

fn decode_path(bytes: &[u8], requested: Option<EncodingId>) -> Result<String, String> {
    if bytes.is_ascii() {
        return String::from_utf8(bytes.to_vec()).map_err(|error| error.to_string());
    }
    #[cfg(windows)]
    let requested = requested.or_else(|| {
        let code_page = hiewbie_windows_input::system_code_pages().ansi;
        encoding::resolve(&code_page.to_string())
    });
    let id = requested.ok_or("Non-ASCII document path; specify its code page with --encoding")?;
    let units = encoding::decode(id, bytes, 0).map_err(|error| error.to_string())?;
    if units.iter().any(|unit| unit.status != DecodeStatus::Valid) {
        return Err(format!("Invalid document path in {}", id.as_str()));
    }
    Ok(units.iter().map(|unit| unit.text.as_str()).collect())
}

fn lexical_absolute(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        if component == Component::ParentDir {
            result.pop();
        } else {
            result.push(component);
        }
    }
    result
}

// Parse the path on every host with Windows separators and volume rules.
// Never allow a mapped suffix to replace the root or walk above it.
fn windows_path(path: &str, root: bool) -> Option<String> {
    let path = path.replace('\\', "/");
    let path = if root {
        path.trim_end_matches('/')
    } else {
        &path
    };
    let components = if let Some(share) = path.strip_prefix("//") {
        let mut parts = share.split('/');
        parts.next()?;
        parts.next()?;
        if !root {
            parts.next()?;
        }
        share
    } else {
        let (drive, suffix) = path.split_at_checked(2)?;
        if !drive.as_bytes()[0].is_ascii_alphabetic() || !drive.ends_with(':') {
            return None;
        }
        if root && suffix.is_empty() {
            return Some(path.to_owned());
        }
        suffix.strip_prefix('/')?
    };
    components
        .split('/')
        .all(|component| {
            !matches!(component, "" | "." | "..")
                && !component.ends_with(['.', ' '])
                && !component.chars().any(|character| {
                    character.is_control()
                        || matches!(character, '<' | '>' | ':' | '"' | '|' | '?' | '*')
                })
        })
        .then(|| path.to_owned())
}

#[cfg(test)]
mod tests;
