//! The bytes of an archive member.
//!
//! A compressed stream has no random access, so the editor works on a private
//! copy. A small one stays in memory. A larger one goes to a temporary file
//! without a name, which the system removes when the last handle closes, also
//! after a crash.

use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::sync::Arc;

use hiewbie_core::ByteSource;
use hiewbie_core::FileOffset;

use super::checked_file_read_len;

/// The largest copy that stays in memory.
const MEMORY_BYTES: usize = 64 * 1024 * 1024;

/// The bytes of one member. Nothing changes them after [`MemberWriter::finish`].
#[derive(Clone, Debug)]
pub struct MemberBytes {
    len: u64,
    store: Store,
}

impl From<Vec<u8>> for MemberBytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self {
            len: bytes.len() as u64,
            store: Store::Memory(Arc::new(bytes)),
        }
    }
}

#[derive(Clone, Debug)]
enum Store {
    Memory(Arc<Vec<u8>>),
    File(Arc<File>),
}

impl ByteSource for MemberBytes {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        let count = checked_file_read_len(self.len, offset, out)?;
        let out = &mut out[..count];
        match &self.store {
            Store::Memory(bytes) => {
                // The offset is inside the length of a vector.
                let start = offset.get() as usize;
                out.copy_from_slice(&bytes[start..start + count]);
                Ok(count)
            }
            Store::File(file) => {
                let mut reader = file.as_ref();
                super::read_file_at(&mut reader, offset, out)
            }
        }
    }
}

/// Takes the bytes of a member from the archive reader.
#[derive(Debug)]
pub struct MemberWriter {
    memory: Vec<u8>,
    file: Option<File>,
    len: u64,
    limit: usize,
}

impl Default for MemberWriter {
    fn default() -> Self {
        Self::with_limit(MEMORY_BYTES)
    }
}

impl MemberWriter {
    fn with_limit(limit: usize) -> Self {
        Self {
            memory: Vec::new(),
            file: None,
            len: 0,
            limit,
        }
    }

    pub fn finish(mut self) -> io::Result<MemberBytes> {
        let store = match self.file.take() {
            Some(mut file) => {
                file.flush()?;
                file.seek(SeekFrom::Start(0))?;
                Store::File(Arc::new(file))
            }
            None => {
                self.memory.shrink_to_fit();
                Store::Memory(Arc::new(self.memory))
            }
        };
        Ok(MemberBytes {
            len: self.len,
            store,
        })
    }
}

impl Write for MemberWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.file.is_none() && self.memory.len() + bytes.len() > self.limit {
            let mut file = tempfile::tempfile()?;
            file.write_all(&self.memory)?;
            self.memory = Vec::new();
            self.file = Some(file);
        }
        let count = match &mut self.file {
            Some(file) => file.write(bytes)?,
            None => {
                self.memory
                    .try_reserve(bytes.len())
                    .map_err(io::Error::other)?;
                self.memory.extend_from_slice(bytes);
                bytes.len()
            }
        };
        self.len += count as u64;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.as_mut().map_or(Ok(()), Write::flush)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_member_moves_to_a_file_and_reads_the_same() {
        let bytes: Vec<u8> = (0..=255).cycle().take(1000).collect();
        for limit in [0, 1, 100, 999, 1000, 4000] {
            let mut writer = MemberWriter::with_limit(limit);
            for part in bytes.chunks(37) {
                writer.write_all(part).unwrap();
            }
            let mut member = writer.finish().unwrap();
            assert_eq!(matches!(member.store, Store::File(_)), limit < 1000);
            assert_eq!(member.len(), 1000);
            let mut out = [0; 300];
            assert_eq!(member.read_at(FileOffset::new(850), &mut out).unwrap(), 150);
            assert_eq!(out[..150], bytes[850..]);
            let mut copy = member.clone();
            assert_eq!(copy.read_at(FileOffset::new(3), &mut out).unwrap(), 300);
            assert_eq!(out[..], bytes[3..303]);
            assert_eq!(member.read_at(FileOffset::new(1000), &mut out).unwrap(), 0);
            assert!(member.read_at(FileOffset::new(1001), &mut out).is_err());
        }
    }
}
