use std::io::Read;

use hiewbie_core::patch::{MAX_PATCH_FILE_BYTES, PatchCheck, PatchFile, PatchMatch};

use super::*;

/// The check of a patch file against the open document. It changes neither of
/// them, and it can stop after each step.
pub struct PatchImport {
    check: PatchCheck,
    matched: Option<PatchMatch>,
}

impl PatchImport {
    /// Read the complete patch file. It is untrusted, so its size is limited.
    pub fn open(path: &Path, document: &Document<FileSource>) -> Result<Self, SaveError> {
        let file = save_io("opening the patch", open_regular(path))?;
        let mut input = Vec::new();
        save_io(
            "reading the patch",
            file.take(MAX_PATCH_FILE_BYTES as u64 + 1)
                .read_to_end(&mut input),
        )?;
        save_io(
            "checking the file to change",
            document.source().check_unchanged(),
        )?;
        Ok(Self {
            check: PatchCheck::new(PatchFile::parse(&input)?, document)?,
            matched: None,
        })
    }

    /// Compare at most 64 KiB.
    pub fn step(&mut self, document: &mut Document<FileSource>) -> Result<(), SaveError> {
        if self.matched.is_none() {
            self.matched = self.check.step(document)?;
        }
        Ok(())
    }

    /// Bytes compared and bytes to compare.
    pub fn progress(&self) -> (u128, u128) {
        self.check.progress()
    }

    pub const fn is_checked(&self) -> bool {
        self.matched.is_some()
    }

    /// The patch, and how the document agrees with its original.
    pub fn finish(self) -> Result<(PatchFile, PatchMatch), SaveError> {
        let matched = self
            .matched
            .ok_or(SaveError::Unsupported("the patch is not checked"))?;
        Ok((self.check.into_patch(), matched))
    }
}
