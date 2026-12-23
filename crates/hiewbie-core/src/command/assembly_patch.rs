use std::sync::Arc;

use sha2::{Digest, Sha256};

use super::{ByteSource, Command, Editor, Error, FileOffset, FileRange, ViewMode, VirtualAddress};
use crate::analysis::{DecodeContext, Interpretation, analysis_error};
use crate::assembly::{self, AssemblyError};
use crate::document::MAX_EDIT_BYTES;
use crate::instructions::spelling::relative_branch;
use crate::instructions::{
    DecodeMode, DecodeStatus, DecodedInstruction, MAX_INSTRUCTION_BYTES, x86_assembly_source,
    x86_stored_vex_length_variant,
};

/// The maximum replacement span selected by the caller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssemblySpan {
    CurrentInstruction,
    Explicit(usize),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssemblyPadding {
    Preserve,
    Nop,
}

/// A selected instruction encoding and the preconditions of its reviewed overwrite.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AssemblyReplay {
    pub(super) address: VirtualAddress,
    pub(super) offset: super::FileOffset,
    pub(super) span: u32,
    pub(super) mode: DecodeMode,
    pub(super) padding: AssemblyPadding,
    pub(super) expected: [u8; 32],
    encoding: [u8; MAX_INSTRUCTION_BYTES],
    encoding_len: u8,
}

impl AssemblyReplay {
    pub(crate) fn new(
        range: FileRange,
        address: VirtualAddress,
        mode: DecodeMode,
        encoding: &[u8],
        padding: AssemblyPadding,
        expected: [u8; 32],
    ) -> Option<Self> {
        let span = u32::try_from(range.len).ok()?;
        if encoding.is_empty()
            || encoding.len() > MAX_INSTRUCTION_BYTES
            || range.len < encoding.len() as u64
            || range.len > MAX_EDIT_BYTES as u64
            || range.end().is_err()
            || address.get().checked_add(range.len - 1).is_none()
        {
            return None;
        }
        let unit = mode.alignment() as u32;
        let length_exists = match mode {
            DecodeMode::Arm | DecodeMode::Aarch64 => encoding.len() == 4,
            DecodeMode::Thumb => matches!(encoding.len(), 2 | 4),
            mode => mode.is_x86(),
        };
        let has_address = !matches!(mode, DecodeMode::Arm | DecodeMode::Thumb)
            || address.get() + u64::from(span) <= 1 << 32;
        if !length_exists
            || !has_address
            || !address.get().is_multiple_of(unit.into())
            || (padding == AssemblyPadding::Nop && !span.is_multiple_of(unit))
        {
            return None;
        }
        let mut bytes = [0; MAX_INSTRUCTION_BYTES];
        bytes[..encoding.len()].copy_from_slice(encoding);
        Some(Self {
            address,
            offset: range.offset,
            span,
            mode,
            padding,
            expected,
            encoding: bytes,
            encoding_len: encoding.len() as u8,
        })
    }

    pub(super) fn encoding(&self) -> &[u8] {
        &self.encoding[..usize::from(self.encoding_len)]
    }

    fn range(&self) -> FileRange {
        FileRange {
            offset: self.offset,
            len: u64::from(self.span),
        }
    }
}

/// Reviewed bytes bound to one edit session, position, profile, and generation.
#[derive(Debug)]
pub struct AssemblyPatch {
    session: Arc<()>,
    generation: u64,
    context: DecodeContext,
    interpretation: Interpretation,
    mode: DecodeMode,
    address: VirtualAddress,
    range: FileRange,
    original: Vec<u8>,
    replacement: Vec<u8>,
    encoding_len: u8,
    padding: AssemblyPadding,
}

impl AssemblyPatch {
    #[must_use]
    pub const fn address(&self) -> VirtualAddress {
        self.address
    }

    #[must_use]
    pub const fn range(&self) -> FileRange {
        self.range
    }

    /// Current logical bytes of the entire reviewed span.
    #[must_use]
    pub fn original(&self) -> &[u8] {
        &self.original
    }

    /// Bytes to write starting at the beginning of the reviewed span.
    /// The remaining original bytes, if any, are preserved.
    #[must_use]
    pub fn replacement(&self) -> &[u8] {
        &self.replacement
    }
}

impl<S: ByteSource> Editor<S> {
    pub(super) fn check_nop_block(&self) -> Result<(), Error> {
        if self.block_selection().is_some() {
            return Err(Error::Block("NOP applies only without a marked block"));
        }
        Ok(())
    }

    /// The architecture of the row at `offset`. Mapping symbols and a DOS stub
    /// can give it another one than the file.
    pub(super) fn assembly_mode_at(&self, offset: FileOffset) -> Option<DecodeMode> {
        self.analysis
            .instruction_window(offset)
            .mode
            .or(self.decode_context().mode)
            .filter(|mode| !matches!(mode, DecodeMode::Contributed(_)))
    }

    /// The source of the instruction that does nothing.
    pub(super) fn nop_source(&self) -> &'static str {
        let revision = self.decode_context().arm_revision;
        match self.assembly_mode_at(self.cursor) {
            Some(DecodeMode::Arm) if !assembly::arm_has_nop(false, revision) => "mov r0, r0",
            Some(DecodeMode::Thumb) if !assembly::arm_has_nop(true, revision) => "mov r8, r8",
            _ => "nop",
        }
    }

    pub(super) fn check_assembly_site(&self) -> Result<DecodeMode, Error> {
        self.check_flat_assembly()?;
        let mode = self
            .assembly_mode_at(self.cursor)
            .filter(|mode| assembly::supports(*mode, self.decode_context().endian))
            .ok_or(Error::Assembly(AssemblyError::UnsupportedProfile))?;
        if self.cursor.get() >= self.document.len() || !self.analysis.address_at(self.cursor)?.1 {
            return Err(Error::Unavailable(
                "Current instruction has no file-backed address",
            ));
        }
        Ok(mode)
    }

    /// Decode the current file-backed instruction for assembly input without altering the viewport.
    pub fn assembly_site(&mut self) -> Result<(DecodeMode, DecodedInstruction), Error> {
        self.require_code_edit()?;
        self.refresh_analysis();
        let mode = self.check_assembly_site()?;
        let row = self
            .analysis
            .rows(&mut self.document, self.cursor, 1, false, false, None)?
            .pop()
            .filter(|row| row.mapped)
            .ok_or(Error::Unavailable(
                "Current instruction has no file-backed address",
            ))?;
        let mut instruction = row.instruction;
        instruction.text = assembly_source(mode, &mut instruction);
        Ok((mode, instruction))
    }

    /// List Code patch candidates, including a qualified exact encoding of the unchanged prefill.
    pub fn assemble_patch_candidates(&mut self, source: &str) -> Result<Vec<Vec<u8>>, Error> {
        let (mode, instruction) = self.assembly_site()?;
        self.patch_candidates_at_site(source, mode, &instruction)
    }

    fn patch_candidates_at_site(
        &mut self,
        source: &str,
        mode: DecodeMode,
        instruction: &DecodedInstruction,
    ) -> Result<Vec<Vec<u8>>, Error> {
        let candidates = self.assemble_at_cursor(source);
        // Several ARM words can have the same text. The unchanged text keeps
        // the stored one.
        if matches!(mode, DecodeMode::Arm | DecodeMode::Thumb)
            && instruction.status == DecodeStatus::Decoded
            && source == instruction.text
        {
            let stored = instruction.bytes().to_vec();
            let mut others = candidates.unwrap_or_default();
            others.retain(|encoding| *encoding != stored);
            others.insert(0, stored);
            return Ok(others);
        }
        let mut candidates = candidates?;
        if mode.is_x86()
            && instruction.status == DecodeStatus::Decoded
            && source == instruction.text
            && let Some(stored) = x86_stored_vex_length_variant(mode, instruction, &candidates)
        {
            candidates.push(stored);
        }
        Ok(candidates)
    }

    /// Review one candidate at the current Code cursor without editing bytes.
    /// The index uses the ordering returned by `assemble_patch_candidates`.
    pub fn preview_assembly_patch(
        &mut self,
        source: &str,
        candidate: usize,
        span: AssemblySpan,
        padding: AssemblyPadding,
    ) -> Result<AssemblyPatch, Error> {
        let (mode, instruction) = self.assembly_site()?;
        let bytes = self
            .patch_candidates_at_site(source, mode, &instruction)?
            .into_iter()
            .nth(candidate)
            .ok_or_else(|| analysis_error("No such assembly candidate"))?;
        let current_len = instruction.length;
        let span = match span {
            AssemblySpan::CurrentInstruction => current_len,
            AssemblySpan::Explicit(span) if span >= current_len => span,
            AssemblySpan::Explicit(_) => {
                return Err(analysis_error(
                    "Explicit assembly span is smaller than the current instruction",
                ));
            }
        };
        if bytes.len() > span {
            return Err(analysis_error(format!(
                "Encoding needs {} bytes. The selected span allows {span}.",
                bytes.len(),
            )));
        }
        if span > MAX_EDIT_BYTES {
            return Err(Error::LimitExceeded {
                resource: "assembly patch span",
                limit: MAX_EDIT_BYTES,
            });
        }

        let context = self.decode_context();
        let range = FileRange {
            offset: self.cursor,
            len: span as u64,
        };
        let address = instruction.address;
        let original = self.read_assembly_span(range, address)?;
        let encoding_len = u8::try_from(bytes.len())
            .map_err(|_| analysis_error("Assembly candidate exceeds the instruction byte limit"))?;
        let replacement = self.assembly_replacement(bytes, mode, span, padding)?;
        Ok(AssemblyPatch {
            session: Arc::clone(self.edit_session.as_ref().ok_or(Error::NotEditing)?),
            generation: self.document.generation(),
            context,
            interpretation: self.analysis.interpretation,
            mode,
            address,
            range,
            original,
            replacement,
            encoding_len,
            padding,
        })
    }

    /// Commit the reviewed replacement as one undoable overwrite and advance
    /// by the number of written bytes.
    pub fn apply_assembly_patch(&mut self, patch: &AssemblyPatch) -> Result<(), Error> {
        self.require_code_edit()?;
        self.refresh_analysis();
        let session = self.edit_session.as_ref().ok_or(Error::NotEditing)?;
        if !Arc::ptr_eq(session, &patch.session)
            || self.cursor != patch.range.offset
            || self.document.generation() != patch.generation
            || self.decode_context() != patch.context
            || self.analysis.interpretation != patch.interpretation
        {
            return Err(analysis_error("Assembly preview is stale. Assemble again."));
        }
        let current = self.read_assembly_span(patch.range, patch.address)?;
        if current != patch.original {
            return Err(analysis_error("Assembly preview is stale. Assemble again."));
        }
        let recorded = if self.is_recording() {
            let replay = AssemblyReplay::new(
                patch.range,
                patch.address,
                patch.mode,
                &patch.replacement[..usize::from(patch.encoding_len)],
                patch.padding,
                Sha256::digest(&current).into(),
            )
            .ok_or_else(|| analysis_error("The reviewed span cannot be recorded"))?;
            Some(Command::ReplayAssembly(replay))
        } else {
            None
        };
        self.overwrite_assembly_patch(patch.range, &patch.replacement)?;
        if let Some(command) = recorded {
            self.record_completed(command);
        }
        Ok(())
    }

    pub(super) fn replay_assembly_patch(&mut self, patch: AssemblyReplay) -> Result<(), Error> {
        let (mode, instruction) = self.assembly_site()?;
        if self.cursor != patch.offset || mode != patch.mode || instruction.address != patch.address
        {
            return Err(analysis_error(
                "Recorded assembly requires the reviewed offset, address, and decode mode",
            ));
        }
        if u64::from(patch.span) < instruction.length as u64 {
            return Err(analysis_error(
                "Recorded assembly span is smaller than the current instruction",
            ));
        }
        let range = patch.range();
        let current = self.read_assembly_span(range, patch.address)?;
        let actual: [u8; 32] = Sha256::digest(&current).into();
        if actual != patch.expected {
            return Err(analysis_error("Recorded assembly span bytes have changed"));
        }
        let replacement = self.assembly_replacement(
            patch.encoding().to_vec(),
            mode,
            current.len(),
            patch.padding,
        )?;
        self.overwrite_assembly_patch(range, &replacement)
    }

    /// Fill the rest of the span with the instruction that does nothing.
    fn assembly_replacement(
        &self,
        mut bytes: Vec<u8>,
        mode: DecodeMode,
        span: usize,
        padding: AssemblyPadding,
    ) -> Result<Vec<u8>, Error> {
        if padding == AssemblyPadding::Nop {
            let context = self.decode_context();
            let nop = assembly::no_operation(mode, context.endian, context.arm_revision)
                .ok_or_else(|| analysis_error("NOP padding is unavailable in this profile"))?;
            if !span.is_multiple_of(mode.alignment()) {
                return Err(analysis_error(match mode {
                    DecodeMode::Aarch64 => "AArch64 NOP padding requires a four-byte-aligned span",
                    DecodeMode::Arm => "ARM NOP padding requires a four-byte-aligned span",
                    _ => "Thumb NOP padding requires a two-byte-aligned span",
                }));
            }
            // A 16-bit Thumb NOP fits any rest. The other lengths are fixed.
            while bytes.len() < span {
                bytes.extend_from_slice(&nop);
            }
        }
        Ok(bytes)
    }

    fn read_assembly_span(
        &mut self,
        range: FileRange,
        address: VirtualAddress,
    ) -> Result<Vec<u8>, Error> {
        self.check_assembly_range(range, address)?;
        let mut original = vec![0; range.len as usize];
        if self.document.read_at(range.offset, &mut original)? != original.len() {
            return Err(analysis_error("Assembly span extends beyond the file"));
        }
        Ok(original)
    }

    fn overwrite_assembly_patch(
        &mut self,
        range: FileRange,
        replacement: &[u8],
    ) -> Result<(), Error> {
        self.document.overwrite(range.offset, replacement)?;
        self.cursor = self.clamp(range.offset.get() + replacement.len() as u64);
        Ok(())
    }

    pub(super) fn require_code_edit(&self) -> Result<(), Error> {
        self.require_editing()?;
        if self.mode != ViewMode::Code {
            return Err(Error::Unavailable(
                "Assembly is available in Code edit mode",
            ));
        }
        Ok(())
    }

    fn check_assembly_range(&self, range: FileRange, address: VirtualAddress) -> Result<(), Error> {
        let start = range.offset.get();
        let end = range.end().map_err(analysis_error)?.get();
        if end > self.document.len() {
            return Err(analysis_error("Assembly span extends beyond the file"));
        }
        let address = address.get();
        let virtual_last = address
            .checked_add(range.len - 1)
            .ok_or_else(|| analysis_error("Assembly span overflows virtual addresses"))?;

        let disjoint =
            || analysis_error("Assembly span lacks a contiguous, unambiguous virtual mapping");
        let Some(image) = &self.analysis.executable else {
            return if self.analysis.address_at(range.offset)?
                == (VirtualAddress::new(address), true)
            {
                Ok(())
            } else {
                Err(disjoint())
            };
        };

        let mut mapped = Vec::new();
        for region in &image.regions {
            let base = region.file.offset.get();
            let virtual_start = region.address.get();
            let virtual_end = virtual_start
                .checked_add(region.memory_size)
                .ok_or_else(disjoint)?;
            let shared_address = address.max(virtual_start);
            if shared_address <= virtual_last && shared_address < virtual_end {
                let displacement = shared_address - virtual_start;
                let shared_len =
                    (virtual_last - shared_address + 1).min(virtual_end - shared_address);
                if displacement + shared_len > region.file.len
                    || base.checked_add(displacement) != Some(start + (shared_address - address))
                {
                    return Err(disjoint());
                }
            }
            let region_end = base
                .checked_add(region.file.len.min(region.memory_size))
                .ok_or_else(disjoint)?;
            let first = start.max(base);
            let stop = end.min(region_end);
            if first < stop {
                let virtual_first = region.address.get().checked_add(first - base);
                if virtual_first != Some(address + (first - start)) {
                    return Err(disjoint());
                }
                mapped.push((first, stop));
            }
        }
        mapped.sort_unstable();
        let mut next = start;
        for (first, stop) in mapped {
            if first != next {
                return Err(disjoint());
            }
            next = stop;
        }
        if next != end {
            return Err(disjoint());
        }
        Ok(())
    }
}

fn assembly_source(mode: DecodeMode, instruction: &mut DecodedInstruction) -> String {
    if instruction.status != DecodeStatus::Decoded || !instruction.text.is_ascii() {
        return String::new();
    }
    if matches!(mode, DecodeMode::Arm | DecodeMode::Thumb) {
        return assembly::arm_source_text(&instruction.text);
    }
    if mode == DecodeMode::Aarch64 {
        // These rendered operands use decimal, while assembly defaults to hexadecimal.
        if let Some((hint, operands)) = instruction
            .text
            .strip_prefix("rprfm #")
            .and_then(|text| text.split_once(','))
            && hint.parse::<u8>().is_ok()
        {
            return format!("rprfm #{hint}t,{operands}");
        }
        if matches!(
            instruction.text.split_ascii_whitespace().next(),
            Some("smax" | "smin" | "umax" | "umin" | "msr")
        ) && let Some((registers, immediate)) = instruction.text.rsplit_once(", #")
            && immediate.parse::<i16>().is_ok()
        {
            return format!("{registers}, #{immediate}t");
        }
    }
    if mode.is_x86()
        && let Some(source) = x86_assembly_source(mode, instruction)
    {
        instruction.text = source;
    }
    if mode.is_x86()
        && let Some((mnemonic @ ("jmp" | "call"), operand)) = instruction.text.split_once(" far ")
    {
        for (intel, hiew) in [
            ("dword ptr ", "d"),
            ("fword ptr ", "f"),
            ("tbyte ptr ", "t"),
        ] {
            if let Some(address) = operand.strip_prefix(intel) {
                let mnemonic = if mnemonic == "jmp" { "jmpf" } else { "callf" };
                return format!("{mnemonic:<13}{hiew},{address}");
            }
        }
    }
    if mode.is_x86()
        && let Some(target) = instruction.direct_branch
        && instruction.text.starts_with("jmp ")
    {
        let short = relative_branch(instruction.bytes(), Some(mode)) == Some(0xEB);
        let mnemonic = if short { "jmps" } else { "jmp" };
        return format!("{mnemonic} {:X}", target.address.get());
    }
    std::mem::take(&mut instruction.text)
}

#[cfg(test)]
#[path = "assembly_patch_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "arm_assembly_tests.rs"]
mod arm_tests;
