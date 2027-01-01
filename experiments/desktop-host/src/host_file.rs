//! One file on the disk, read in ranges and replaced as a whole.

use std::fs::{self, File, Metadata};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The worker asks for pages of 64 KiB and, in a scan, for blocks of 4 MiB.
/// A longer request is a mistake.
const MAX_READ: u64 = 4 * 1024 * 1024;

pub struct HostFile {
    path: PathBuf,
    file: File,
    length: u64,
    modified: Option<SystemTime>,
}

impl HostFile {
    pub fn open(path: &Path) -> io::Result<Self> {
        let path = path.canonicalize()?;
        let file = File::open(&path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(io::Error::other("only regular files can be opened"));
        }
        Ok(Self {
            path,
            file,
            length: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }

    pub fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    pub const fn len(&self) -> u64 {
        self.length
    }

    pub fn read(&self, offset: u64, length: u64) -> io::Result<Vec<u8>> {
        let end = offset.checked_add(length).filter(|&end| end <= self.length);
        if length > MAX_READ || end.is_none() {
            return Err(io::Error::other("the range is outside the file"));
        }
        let mut data = vec![0; length as usize];
        let mut file = &self.file;
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut data)?;
        Ok(data)
    }

    /// Write the edited document beside the file, then rename it over the file.
    ///
    /// `plan` is the length of the result and the engine's own copy records:
    /// `1, offset, length` takes bytes of the file, and `2, length, bytes` has
    /// new ones. The file must still be the one that was opened.
    pub fn save(&mut self, plan: &[u8]) -> io::Result<u64> {
        if !self.unchanged(&fs::metadata(&self.path)?) {
            return Err(io::Error::other(
                "another program changed the file; nothing was written",
            ));
        }
        let mut plan = Plan(plan);
        let target = plan.number()?;
        let staged = self
            .path
            .with_extension(format!("hiewbie-{}", std::process::id()));
        let result = self.stage(&staged, target, &mut plan);
        if let Err(error) = result.and_then(|()| fs::rename(&staged, &self.path)) {
            let _ = fs::remove_file(&staged);
            return Err(error);
        }
        *self = Self::open(&self.path)?;
        Ok(self.length)
    }

    fn unchanged(&self, now: &Metadata) -> bool {
        now.len() == self.length && now.modified().ok() == self.modified
    }

    fn stage(&self, staged: &Path, target: u64, plan: &mut Plan<'_>) -> io::Result<()> {
        let mut output = File::options().write(true).create_new(true).open(staged)?;
        output.set_permissions(self.file.metadata()?.permissions())?;
        let mut written = 0;
        while !plan.0.is_empty() {
            written += match plan.byte()? {
                1 => {
                    let (offset, length) = (plan.number()?, plan.number()?);
                    if offset
                        .checked_add(length)
                        .is_none_or(|end| end > self.length)
                    {
                        return Err(io::Error::other("the plan copies bytes outside the file"));
                    }
                    let mut input = &self.file;
                    input.seek(SeekFrom::Start(offset))?;
                    io::copy(&mut input.take(length), &mut output)?
                }
                2 => {
                    let length = plan.take::<4>().map(u32::from_le_bytes)?;
                    output.write_all(plan.slice(length as usize)?)?;
                    u64::from(length)
                }
                _ => return Err(io::Error::other("the plan has an unknown record")),
            };
        }
        if written != target {
            return Err(io::Error::other(
                "the plan does not add up to the length of the document",
            ));
        }
        output.sync_all()
    }
}

struct Plan<'a>(&'a [u8]);

impl<'a> Plan<'a> {
    fn slice(&mut self, length: usize) -> io::Result<&'a [u8]> {
        let (head, rest) = self
            .0
            .split_at_checked(length)
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        self.0 = rest;
        Ok(head)
    }

    fn take<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        Ok(self.slice(N)?.try_into().expect("the slice has the length"))
    }

    fn byte(&mut self) -> io::Result<u8> {
        self.take::<1>().map(|[byte]| byte)
    }

    fn number(&mut self) -> io::Result<u64> {
        self.take().map(u64::from_le_bytes)
    }
}

impl hiewbie_core::ByteSource for HostFile {
    fn len(&self) -> u64 {
        self.length
    }

    fn read_at(&mut self, offset: hiewbie_core::FileOffset, out: &mut [u8]) -> io::Result<usize> {
        self.file.seek(SeekFrom::Start(offset.get()))?;
        self.file.read(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(target: u64, records: &[&[u8]]) -> Vec<u8> {
        [&target.to_le_bytes()[..]]
            .iter()
            .chain(records)
            .flat_map(|part| part.iter().copied())
            .collect()
    }

    fn copy(offset: u64, length: u64) -> Vec<u8> {
        [&[1][..], &offset.to_le_bytes(), &length.to_le_bytes()].concat()
    }

    fn bytes(data: &[u8]) -> Vec<u8> {
        [&[2][..], &(data.len() as u32).to_le_bytes(), data].concat()
    }

    #[test]
    fn a_save_replaces_the_file_or_leaves_it_alone() {
        let directory = std::env::temp_dir().join(format!("hiewbie-host-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("a.bin");
        fs::write(&path, b"0123456789").unwrap();
        let mut file = HostFile::open(&path).unwrap();
        assert_eq!(file.read(2, 3).unwrap(), b"234");
        assert!(file.read(8, 3).is_err() && file.read(u64::MAX, 2).is_err());
        for broken in [
            plan(11, &[&copy(0, 10)]),
            plan(11, &[&copy(0, 11)]),
            plan(3, &[&[3, 0]]),
            plan(3, &[&[2, 9, 0, 0, 0, 1]]),
            vec![1, 2],
        ] {
            assert!(file.save(&broken).is_err());
            assert_eq!(fs::read(&path).unwrap(), b"0123456789");
        }
        let edited = plan(9, &[&copy(0, 4), &bytes(b"xy"), &copy(7, 3)]);
        assert_eq!(file.save(&edited).unwrap(), 9);
        assert_eq!(fs::read(&path).unwrap(), b"0123xy789");
        assert_eq!(file.read(4, 2).unwrap(), b"xy");

        fs::write(&path, b"another length").unwrap();
        assert!(
            file.save(&edited)
                .unwrap_err()
                .to_string()
                .contains("another program")
        );
        assert_eq!(fs::read(&path).unwrap(), b"another length");
        assert_eq!(
            fs::read_dir(&directory).unwrap().count(),
            1,
            "no staged file stays"
        );
        fs::remove_dir_all(&directory).unwrap();
    }
}
