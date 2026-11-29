use super::FileSource;
use crate::file::recovery::FileId;
use hiewbie_core::MAX_READ_BYTES;
use hiewbie_windows_metadata::{StreamInfo, change_time, streams, write_streams};
use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io::{self, Read},
    os::windows::{ffi::OsStringExt, io::AsHandle},
    path::Path,
};

const MAX_STREAM_BYTES: u64 = 8 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 16 * 1024 * 1024;

struct Entry {
    info: StreamInfo,
    data: Vec<u8>,
}

pub(super) struct Snapshot {
    entries: Vec<Entry>,
    change_time: Option<i64>,
}

impl Snapshot {
    pub(super) fn read(source: &FileSource) -> io::Result<Self> {
        let base = source.handle.as_file();
        let inventory = streams(base.as_handle())?;
        let change_time = if inventory.is_empty() {
            None
        } else {
            Some(change_time(base.as_handle())?)
        };
        let mut remaining = MAX_TOTAL_BYTES;
        for info in &inventory {
            if info.length() > MAX_STREAM_BYTES {
                return Err(io::Error::other(
                    "a Windows named stream exceeds the 8 MiB save budget",
                ));
            }
            remaining = remaining.checked_sub(info.length()).ok_or_else(|| {
                io::Error::other("Windows named streams exceed the 16 MiB total save budget")
            })?;
        }

        let mut entries = Vec::with_capacity(inventory.len());
        for info in inventory {
            let stream = open_stream(source.path(), base, &info, false)?;
            let mut data = Vec::with_capacity(info.length() as usize);
            stream.take(info.length() + 1).read_to_end(&mut data)?;
            if data.len() as u64 != info.length() {
                return Err(io::Error::other(
                    "a Windows named stream changed length during capture",
                ));
            }
            entries.push(Entry { info, data });
        }
        let snapshot = Self {
            entries,
            change_time,
        };
        snapshot.verify_source(source)?;
        Ok(snapshot)
    }

    pub(super) fn verify_source(&self, source: &FileSource) -> io::Result<()> {
        let handle = source.handle.as_file().as_handle();
        if !streams(handle)?
            .iter()
            .eq(self.entries.iter().map(|entry| &entry.info))
        {
            return Err(io::Error::other(
                "the source named stream list changed during staging",
            ));
        }
        if let Some(expected) = self.change_time
            && change_time(handle)? != expected
        {
            return Err(io::Error::other(
                "source metadata or named stream data changed during staging",
            ));
        }
        Ok(())
    }

    pub(super) fn apply(&self, stage: &tempfile::NamedTempFile) -> io::Result<()> {
        let base = stage.as_file();
        let handle = base.as_handle();
        if !streams(handle)?.is_empty() {
            return Err(io::Error::other(
                "the temporary file already has named streams",
            ));
        }
        write_streams(
            handle,
            self.entries
                .iter()
                .map(|entry| (&entry.info, entry.data.as_slice())),
        )?;
        if !streams(handle)?
            .iter()
            .eq(self.entries.iter().map(|entry| &entry.info))
        {
            return Err(io::Error::other(
                "the staged named stream list did not match the original",
            ));
        }
        let mut buffer = [0; MAX_READ_BYTES];
        for entry in &self.entries {
            // Reopen for flushing only, with no creation, truncation, or write.
            // Verify the stream's base identity before using the opened handle.
            let mut stream = open_stream(stage.path(), base, &entry.info, true)?;
            for expected in entry.data.chunks(buffer.len()) {
                let bytes = &mut buffer[..expected.len()];
                stream.read_exact(bytes)?;
                if bytes != expected {
                    return Err(io::Error::other(
                        "the staged named stream bytes did not match",
                    ));
                }
            }
            if stream.read(&mut buffer[..1])? != 0 {
                return Err(io::Error::other(
                    "the staged named stream grew while being read",
                ));
            }
            stream.sync_all()?;
        }
        Ok(())
    }
}

fn open_stream(path: &Path, base: &File, info: &StreamInfo, flush: bool) -> io::Result<File> {
    let mut name = path.as_os_str().to_os_string();
    name.push(OsString::from_wide(info.suffix()));
    let stream = OpenOptions::new().read(true).write(flush).open(name)?;
    if FileId::read(&stream)? != FileId::read(base)? {
        return Err(io::Error::other(
            "the named stream path no longer identifies the expected file",
        ));
    }
    Ok(stream)
}
