//! Code overwrites in the stored DOS MZ load module.

use super::{ByteSource, Editor, Error, FileOffset, VirtualAddress};
use crate::formats::BinaryFormat;
use crate::instructions::DecodeMode;

/// A file offset outside the known CS does not establish a new segment.
/// The assembler can still measure a displacement between two stored bytes.
#[derive(Clone, Copy)]
pub(super) enum DosAssemblySite {
    Active { base: u64, ip: u16 },
    Linear,
}

impl DosAssemblySite {
    pub(super) fn segment_base(self) -> Option<u64> {
        match self {
            Self::Active { base, .. } => Some(base),
            Self::Linear => None,
        }
    }

    fn fits(self, span: usize) -> bool {
        match self {
            Self::Active { ip, .. } => span <= 0x10000 - usize::from(ip),
            Self::Linear => true,
        }
    }
}

impl<S: ByteSource> Editor<S> {
    pub(super) fn dos_assembly_site(
        &self,
        mode: DecodeMode,
        address: VirtualAddress,
    ) -> Result<Option<DosAssemblySite>, Error> {
        if !self
            .executable()
            .is_some_and(|image| image.format == BinaryFormat::Mz)
        {
            return Ok(None);
        }
        if mode != DecodeMode::X86_16 {
            return Err(Error::Unavailable("DOS MZ assembly requires x86-16 Decode"));
        }
        let segment = self
            .analysis
            .active_dos_code_segment(self.document.generation())
            .ok_or(Error::Unavailable("DOS MZ code segment is unavailable"))?;
        let base = u64::from(segment) * 16;
        let ip = address
            .get()
            .checked_sub(base)
            .and_then(|ip| u16::try_from(ip).ok());
        Ok(Some(match ip {
            Some(ip) => DosAssemblySite::Active { base, ip },
            None => DosAssemblySite::Linear,
        }))
    }

    pub(super) fn dos_assembly_candidates(
        &mut self,
        offset: FileOffset,
        site: DosAssemblySite,
        encodings: Vec<Vec<u8>>,
    ) -> Result<Vec<Vec<u8>>, Error> {
        let stored_length = self
            .analysis
            .rows(&mut self.document, offset, 1, false, false, None)?
            .first()
            .map_or(0, |row| row.instruction.length);
        let mut candidates = Vec::new();
        let mut refusal = None;
        for encoding in encodings {
            let span = stored_length.max(encoding.len());
            match self.verify_dos_assembly(offset, site, span) {
                Ok(()) => candidates.push(encoding),
                Err(error) => {
                    refusal.get_or_insert(error);
                }
            }
        }
        if candidates.is_empty()
            && let Some(error) = refusal
        {
            return Err(error);
        }
        Ok(candidates)
    }

    /// Check the entire replaced instruction and any overwritten following bytes.
    pub(super) fn check_dos_assembly_write(
        &self,
        mode: DecodeMode,
        offset: FileOffset,
        address: VirtualAddress,
        span: usize,
    ) -> Result<(), Error> {
        if let Some(site) = self.dos_assembly_site(mode, address)? {
            self.verify_dos_assembly(offset, site, span)?;
        }
        Ok(())
    }

    fn verify_dos_assembly(
        &self,
        offset: FileOffset,
        site: DosAssemblySite,
        span: usize,
    ) -> Result<(), Error> {
        let image = self
            .executable()
            .ok_or(Error::Unavailable("DOS MZ image is unavailable"))?;
        let load = image
            .dos
            .ok_or(Error::Unavailable("DOS MZ load module is unavailable"))?
            .load;
        let last = offset
            .get()
            .checked_add(span.saturating_sub(1) as u64)
            .map(FileOffset::new);
        if !load.contains(offset)
            || !last.is_some_and(|last| load.contains(last))
            || !site.fits(span)
        {
            return Err(Error::Unavailable(
                "Assembly span extends beyond the stored DOS code segment",
            ));
        }
        // The loader still writes the same words after a byte edit. Only
        // following a branch needs proof that its selector is relocated.
        if !image.dos_relocations_complete() {
            return Err(Error::Unavailable(
                "DOS relocation has no complete target word",
            ));
        }
        Ok(())
    }
}
