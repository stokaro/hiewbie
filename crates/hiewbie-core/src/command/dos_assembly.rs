//! Code overwrites in the active DOS MZ segment.

use super::{ByteSource, Editor, Error, FieldSite, FileOffset, VirtualAddress, analysis_error};
use crate::formats::{BinaryFormat, Endian};
use crate::instructions::{DecodeMode, decode_one};

impl<S: ByteSource> Editor<S> {
    /// The load-relative base of the active CS used to check 16-bit instruction spans.
    pub(super) fn dos_assembly_base(
        &self,
        mode: DecodeMode,
        address: VirtualAddress,
    ) -> Result<Option<u64>, Error> {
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
        if !address
            .get()
            .checked_sub(base)
            .is_some_and(|ip| u16::try_from(ip).is_ok())
        {
            return Err(Error::Unavailable(
                "Assembly position is outside the active DOS code segment",
            ));
        }
        Ok(Some(base))
    }

    pub(super) fn dos_assembly_candidates(
        &mut self,
        site: FieldSite,
        base: u64,
        encodings: Vec<Vec<u8>>,
    ) -> Result<Vec<Vec<u8>>, Error> {
        let stored_length = self
            .analysis
            .rows(&mut self.document, site.offset, 1, false, false, None)?
            .first()
            .map_or(0, |row| row.instruction.length);
        let mut candidates = Vec::new();
        let mut refusal = None;
        for encoding in encodings {
            let span = stored_length.max(encoding.len());
            match self.verify_dos_assembly(site.offset, site.address.get() - base, &encoding, span)
            {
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
        encoding: &[u8],
        span: usize,
    ) -> Result<(), Error> {
        if let Some(base) = self.dos_assembly_base(mode, address)? {
            self.verify_dos_assembly(offset, address.get() - base, encoding, span)?;
        }
        Ok(())
    }

    fn verify_dos_assembly(
        &self,
        offset: FileOffset,
        ip: u64,
        encoding: &[u8],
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
            || span as u64 > 0x10000 - ip
        {
            return Err(Error::Unavailable(
                "Assembly span extends beyond the stored DOS code segment",
            ));
        }
        let selector = decode_one(
            encoding,
            VirtualAddress::new(ip),
            DecodeMode::X86_16,
            Endian::Little,
        )
        .and_then(|instruction| instruction.x86_far_branch)
        .map(|branch| branch.segment_byte);

        // A far immediate with an untouched span is a literal segment:offset.
        // If a loader write is present, it must still land on the selector word.
        let result = image.verify_dos_branch_span(offset, span, None);
        if result.is_err() && selector.is_some() {
            return image
                .verify_dos_branch_span(offset, span, selector)
                .map_err(analysis_error);
        }
        result.map_err(analysis_error)
    }
}
