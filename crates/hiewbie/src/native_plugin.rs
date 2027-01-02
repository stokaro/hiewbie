use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use hiewbie_core::{ByteSource, Editor};
use hiewbie_native_plugin::{AUTHORIZE, MAX_INPUT, MAX_REPORT, WORKER};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use crate::extension_program::{Running, add_content};

const HEADER_BYTES: usize = 2 * size_of::<u64>();
const DEADLINE: Duration = Duration::from_secs(10);

pub(crate) fn is_library(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["dll", "dylib", "so"]
                .iter()
                .any(|kind| extension.eq_ignore_ascii_case(kind))
        })
}

/// Whether the file is a HEM module that was built for this kind of system.
/// An original module is a 32-bit Windows DLL, whatever its name is.
pub(crate) fn is_rebuilt_hem(bytes: &[u8]) -> bool {
    let original = hiewbie_hem::imports::read(bytes)
        .is_ok_and(|image| image.machine == hiewbie_hem::imports::MACHINE_I386);
    !original && hiewbie_native_plugin::hem::is_module(bytes)
}

pub(crate) struct Prepared {
    directory: TempDir,
    library: PathBuf,
    pub(crate) digest: String,
}

struct Snapshot {
    length: u64,
    offset: u64,
    bytes: Vec<u8>,
}

impl Snapshot {
    fn capture<S: ByteSource>(editor: &mut Editor<S>) -> Result<Self, String> {
        let length = editor.document().len();
        let cursor = editor.cursor().get().min(length);
        let (offset, available) = editor.block_selection().map_or_else(
            || (cursor, length - cursor),
            |block| (block.range.offset.get(), block.range.len),
        );
        let size = available.min(MAX_INPUT as u64) as usize;
        let bytes = hiewbie_hem_editor::read_document(editor, offset, size)
            .map_err(|error| error.to_string())?;
        Ok(Self {
            length,
            offset,
            bytes,
        })
    }
}

impl Prepared {
    pub(crate) fn stage(path: &Path) -> Result<Self, String> {
        let stage = || -> io::Result<Self> {
            if !fs::metadata(path)?.is_file() {
                return Err(io::Error::other("expected a regular library file"));
            }
            let directory = tempfile::tempdir()?;
            let library = directory.path().join(
                path.file_name()
                    .ok_or_else(|| io::Error::other("library has no file name"))?,
            );
            fs::copy(path, &library)?;
            let mut digest = Sha256::new();
            add_content(&library, &mut digest)?;
            Ok(Self {
                directory,
                library,
                digest: digest
                    .finalize()
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect(),
            })
        };
        stage().map_err(|error| format!("Cannot prepare native library: {error}"))
    }

    pub(crate) fn start<S: ByteSource>(self, editor: &mut Editor<S>) -> Result<Run, String> {
        let snapshot = Snapshot::capture(editor)?;
        let Self {
            directory, library, ..
        } = self;
        let executable = env::current_exe().map_err(|error| error.to_string())?;
        let mut command = Command::new(executable);
        command
            .args([WORKER, AUTHORIZE])
            .arg(library)
            .current_dir(directory.path());
        let mut input = Vec::with_capacity(HEADER_BYTES + snapshot.bytes.len());
        input.extend(snapshot.length.to_le_bytes());
        input.extend(snapshot.offset.to_le_bytes());
        input.extend(snapshot.bytes);
        let worker = Running::start(command, "Native plugin", input, directory)?;
        Ok(Run {
            worker,
            started: Instant::now(),
        })
    }
}

pub(crate) struct Run {
    worker: Running,
    started: Instant,
}

impl Run {
    pub(crate) fn poll(&mut self) -> Result<Option<String>, String> {
        if self.started.elapsed() >= DEADLINE {
            return Err("Native plugin timed out".into());
        }
        let Some((status, bytes)) = self.worker.poll()? else {
            return Ok(None);
        };
        let (_, diagnostic) = self.worker.ended(status)?;
        if let Some(diagnostic) = diagnostic {
            return Err(diagnostic);
        }
        let report: Result<String, String> = serde_json::from_slice(&bytes)
            .map_err(|_| "Native plugin did not return a valid result".to_owned())?;
        let report = report?;
        if report.is_empty() || report.len() > MAX_REPORT {
            return Err("Native plugin returned an invalid result length".into());
        }
        Ok(Some(report))
    }
}

/// Serve one rebuilt HEM module over the standard streams, which the module
/// itself does not get.
pub(crate) fn hem_worker(mut args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let (Some(grant), Some(path), None) = (args.next(), args.next(), args.next()) else {
        return Err("The HEM worker requires explicit authorization and a module path".into());
    };
    if grant != AUTHORIZE {
        return Err("The HEM worker requires explicit authorization".into());
    }
    let (input, output) = hiewbie_native_plugin::hem::take_standard_streams()
        .map_err(|error| format!("The HEM worker has no pipes: {error}"))?;
    hiewbie_native_plugin::hem::serve(Path::new(&path), input, output)
        .map_err(|error| error.to_string())
}

pub(crate) fn worker(mut args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let (Some(grant), Some(path), None) = (args.next(), args.next(), args.next()) else {
        return Err("Native worker requires explicit authorization and a library path".into());
    };
    if grant != AUTHORIZE {
        return Err("Native worker requires explicit authorization".into());
    }
    let mut packet = Vec::new();
    io::stdin()
        .take((HEADER_BYTES + MAX_INPUT + 1) as u64)
        .read_to_end(&mut packet)
        .map_err(|error| error.to_string())?;
    let Some((header, bytes)) = packet.split_at_checked(HEADER_BYTES) else {
        return Err("Native worker received no document range".into());
    };
    let (length, offset) = header.split_at(size_of::<u64>());
    let result = hiewbie_native_plugin::invoke(
        Path::new(&path),
        u64::from_le_bytes(length.try_into().expect("fixed length field")),
        u64::from_le_bytes(offset.try_into().expect("fixed offset field")),
        bytes,
    );
    serde_json::to_writer(io::stdout().lock(), &result).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use hiewbie_core::formats::FileRange;
    use hiewbie_core::{Command, Document, FileOffset, MemorySource};

    use super::*;

    #[test]
    fn native_snapshot_reads_pending_bytes_in_the_marked_range() {
        let mut editor = Editor::new(
            Document::new(MemorySource::new(vec![42, 0xff, 0xff, 1, 0])),
            false,
        );
        editor
            .dispatch(Command::SelectFileBlock(FileRange {
                offset: FileOffset::new(1),
                len: 3,
            }))
            .unwrap();
        editor
            .document_mut()
            .overwrite(FileOffset::new(1), &[0, 0])
            .unwrap();
        let snapshot = Snapshot::capture(&mut editor).unwrap();
        assert_eq!((snapshot.length, snapshot.offset), (5, 1));
        assert_eq!(snapshot.bytes, [0, 0, 1]);
    }
}
