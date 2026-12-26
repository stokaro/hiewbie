//! Private entries, checked lengths and streaming integrity for pending data and
//! other private records.

use super::{
    DAMAGED, FORMAT, File, FileId, MAX_IMAGE, MAX_MANIFEST, Manifest, Path, Sha256, SpillFile,
    check_entry, fs, invalid, io,
};
use crate::file::{multi_search, open_regular, save_metadata::clear_inherited_acl};
use hiewbie_core::{EditSnapshot, FileOffset, MAX_PENDING_DELTA_BYTES, MAX_READ_BYTES, SpillStore};
use sha2::Digest;
use std::io::{Read, Seek, Write};

pub(in crate::file::recovery) fn private_file(
    directory: &Path,
    prefix: &str,
) -> io::Result<tempfile::NamedTempFile> {
    let file = tempfile::Builder::new()
        .prefix(prefix)
        .rand_bytes(12)
        .tempfile_in(directory)?;
    clear_inherited_acl(file.as_file()).map_err(io::Error::other)?;
    check_file(file.path(), file.as_file())?;
    Ok(file)
}

pub(in crate::file::recovery) fn open_private(path: &Path) -> io::Result<File> {
    let info = fs::symlink_metadata(path)?;
    if !info.is_file() || multi_search::is_link(&info) {
        return Err(invalid("A private record must be a regular file"));
    }
    let file = open_regular(path)?;
    check_file(path, &file)?;
    Ok(file)
}

pub(super) fn check_file(path: &Path, file: &File) -> io::Result<()> {
    check_entry(path, file)?;
    let parent = fs::symlink_metadata(path.parent().ok_or_else(|| invalid(DAMAGED))?)?;
    if !parent.is_dir()
        || multi_search::is_link(&parent)
        || multi_search::is_link(&fs::symlink_metadata(path)?)
    {
        return Err(invalid("The folder of a private record changed"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let info = file.metadata()?;
        if parent.mode() & 0o077 != 0
            || info.mode() & 0o077 != 0
            || info.uid() != parent.uid()
            || info.nlink() != 1
        {
            return Err(invalid(
                "A private record must be private and have no other link",
            ));
        }
    }
    #[cfg(windows)]
    if winapi_util::file::information(file)?.number_of_links() != 1 {
        return Err(invalid("A private record must have no other link"));
    }
    Ok(())
}

pub(super) fn read_manifest(mut file: &File) -> io::Result<Manifest> {
    file.rewind()?;
    let mut bytes = Vec::new();
    Read::take(file, MAX_MANIFEST + 1).read_to_end(&mut bytes)?;
    if bytes.len() < 33
        || bytes.len() as u64 > MAX_MANIFEST
        || Sha256::digest(&bytes[32..])[..] != bytes[..32]
    {
        return Err(invalid(DAMAGED));
    }
    let record: Manifest = serde_json::from_slice(&bytes[32..]).map_err(|_| invalid(DAMAGED))?;
    if record.version != FORMAT
        || record.base < 28
        || record.committed < record.base
        || record.committed > MAX_IMAGE
        || record.committed - record.base > MAX_PENDING_DELTA_BYTES as u64
    {
        return Err(invalid(DAMAGED));
    }
    Ok(record)
}

pub(super) fn read_body(
    file: &mut File,
    record: &Manifest,
    mut image: Option<&mut SpillFile>,
) -> io::Result<Sha256> {
    let size = file.metadata()?.len();
    if FileId::read(file)? != record.id || size < record.committed || size > MAX_IMAGE {
        return Err(invalid(DAMAGED));
    }
    file.rewind()?;
    let mut left = record.committed;
    let mut buffer = vec![0; MAX_READ_BYTES];
    let mut hash = Sha256::new();
    while left != 0 {
        let n = left.min(MAX_READ_BYTES as u64) as usize;
        file.read_exact(&mut buffer[..n])?;
        hash.update(&buffer[..n]);
        if let Some(ref mut store) = image {
            store.append(&buffer[..n])?;
        }
        left -= n as u64;
    }
    if <[u8; 32]>::from(hash.clone().finalize()) != record.digest {
        return Err(invalid(DAMAGED));
    }
    Ok(hash)
}

#[derive(Debug)]
pub(super) struct Image(pub(super) SpillFile);

impl EditSnapshot for Image {
    fn len(&self) -> u64 {
        self.0.len()
    }

    fn read_exact_at(&self, offset: FileOffset, out: &mut [u8]) -> io::Result<()> {
        self.0.read_exact_at(offset.get(), out)
    }
}

pub(super) struct BodyWriter<'a> {
    file: &'a mut File,
    hash: Sha256,
    written: u64,
}

impl<'a> BodyWriter<'a> {
    pub(super) fn new(file: &'a mut File) -> Self {
        Self {
            file,
            hash: Sha256::new(),
            written: 0,
        }
    }

    pub(super) fn finish(self) -> (u64, Sha256) {
        (self.written, self.hash)
    }
}

impl Write for BodyWriter<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() as u64 > MAX_IMAGE - self.written {
            return Err(invalid("Pending edit journal exceeds 2 GiB"));
        }
        let count = self.file.write(data)?;
        self.hash.update(&data[..count]);
        self.written += count as u64;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}
