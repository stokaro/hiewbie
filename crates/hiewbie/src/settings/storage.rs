use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hiewbie::file::FileSource;
use hiewbie_core::{ByteSource, Document, FileOffset};

pub(super) fn read(path: &Path, limit: usize) -> Result<Option<Vec<u8>>, String> {
    let source = match FileSource::open(path) {
        Ok(source) => source,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Cannot open {}: {error}", path.display())),
    };
    if source.len() > limit as u64 {
        return Err(format!("{} exceeds the {limit}-byte limit", path.display()));
    }
    let mut bytes = vec![0; source.len() as usize];
    let mut document = Document::new(source);
    for (index, chunk) in bytes.chunks_mut(hiewbie_core::MAX_READ_BYTES).enumerate() {
        let offset = FileOffset::new((index * hiewbie_core::MAX_READ_BYTES) as u64);
        document
            .read_at(offset, chunk)
            .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    }
    Ok(Some(bytes))
}

pub(super) fn json(value: &impl serde::Serialize, limit: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut bounded = BoundedWriter {
        bytes: &mut bytes,
        limit,
    };
    serde_json::to_writer_pretty(&mut bounded, value).map_err(|error| error.to_string())?;
    bounded
        .write_all(b"\n")
        .map_err(|error| error.to_string())?;
    Ok(bytes)
}

struct BoundedWriter<'a> {
    bytes: &'a mut Vec<u8>,
    limit: usize,
}

impl Write for BoundedWriter<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() > self.limit.saturating_sub(self.bytes.len()) {
            return Err(io::Error::other(format!(
                "JSON exceeds the {}-byte limit",
                self.limit
            )));
        }
        self.bytes.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn write(path: &Path, bytes: &[u8], replace: bool) -> Result<(), String> {
    fn publish(path: &Path, bytes: &[u8], replace: bool) -> io::Result<()> {
        let path = std::path::absolute(path)?;
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("expected a file path"))?;
        std::fs::create_dir_all(parent)?;
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if !metadata.file_type().is_file() => {
                return Err(io::Error::other("the destination must be a regular file"));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let mut temporary = tempfile::Builder::new()
            .prefix(".hiewbie-settings-")
            .tempfile_in(parent)?;
        temporary.write_all(bytes)?;
        temporary.as_file().sync_all()?;
        if replace {
            temporary.persist(path).map_err(|error| error.error)?;
        } else {
            temporary
                .persist_noclobber(path)
                .map_err(|error| error.error)?;
        }
        Ok(())
    }
    publish(path, bytes, replace)
        .map_err(|error| format!("Cannot save {}: {error}", path.display()))
}

pub(crate) fn same_location(first: &Path, second: &Path) -> bool {
    fn resolved(path: &Path) -> Option<PathBuf> {
        let path = std::path::absolute(path).ok()?;
        if let Ok(real) = path.canonicalize() {
            return Some(real);
        }
        // Resolve existing ancestors even if the remaining path does not exist.
        let mut tail = Vec::new();
        let mut current = path.as_path();
        loop {
            if let Ok(mut parent) = current.canonicalize() {
                for part in tail.into_iter().rev() {
                    parent.push(part);
                }
                return Some(parent);
            }
            match current.components().next_back()? {
                std::path::Component::ParentDir => tail.push(std::ffi::OsStr::new("..")),
                std::path::Component::Normal(part) => tail.push(part),
                _ => return None,
            }
            current = current.parent()?;
        }
    }
    if first == second {
        return true;
    }
    if same_file::is_same_file(first, second).unwrap_or(false) {
        return true;
    }
    let normalized = |path| {
        let path = resolved(path)?;
        let mut clean = PathBuf::new();
        for part in path.components() {
            if part == std::path::Component::ParentDir {
                clean.pop();
            } else {
                clean.push(part);
            }
        }
        Some(clean)
    };
    normalized(first)
        .zip(normalized(second))
        .is_some_and(|(first, second)| {
            if cfg!(any(windows, target_os = "macos")) {
                first.to_string_lossy().to_lowercase() == second.to_string_lossy().to_lowercase()
            } else {
                first == second
            }
        })
}
