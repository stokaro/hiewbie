use std::sync::Arc;

use sha2::{Digest, Sha256};

use super::{ByteSource, Command, Editor, Error, FileOffset, FileRange, ViewMode, VirtualAddress};
use crate::analysis::{DecodeContext, Interpretation, LoaderOperand, analysis_error};
use crate::assembly::{self, AssemblyError};
use crate::document::{LiteralReplacement, MAX_EDIT_BYTES};
use crate::instructions::{
    AssemblyReply, DecodeMode, DecodeStatus, DecodedInstruction, MAX_INSTRUCTION_BYTES, X86Source,
    x86_assembly_source,
};
use crate::listing::{CodeOffsets, data_text};
use crate::{CodeRow, DisplayBase};

/// The maximum replacement span selected by the caller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssemblySpan {
    /// The decoded instruction, or the encoding when that is longer. The
    /// longer encoding overwrites the bytes that follow.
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
            || range.len == 0
            || range.len > MAX_EDIT_BYTES as u64
            || range.end().is_err()
            || address.get().checked_add(range.len - 1).is_none()
        {
            return None;
        }
        let unit = mode.alignment() as u32;
        let length_exists = match mode {
            // The assembler's plugin declares the lengths.
            DecodeMode::Contributed(_) => true,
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
    following: usize,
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

    /// How many bytes the file grows by, because the instruction is longer than
    /// the rest of the file.
    #[must_use]
    pub fn added(&self) -> usize {
        self.replacement.len().saturating_sub(self.original.len())
    }

    /// The bytes from the start of the reviewed span after the change.
    #[must_use]
    pub fn result(&self) -> Vec<u8> {
        let kept = self.original.get(self.replacement.len()..);
        [&self.replacement, kept.unwrap_or_default()].concat()
    }

    /// How many bytes behind the current instruction the encoding overwrites.
    #[must_use]
    pub const fn following(&self) -> usize {
        self.following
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
            .filter(|mode| match mode {
                DecodeMode::Contributed(name) => self.analysis.contributed.assembles(*name),
                _ => true,
            })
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
        self.check_instruction_assembly()?;
        let mode = self
            .assembly_mode_at(self.cursor)
            .filter(|mode| {
                // `assembly_mode_at` keeps only a plugin with an assembler.
                matches!(mode, DecodeMode::Contributed(_))
                    || assembly::supports(*mode, self.decode_context().endian)
            })
            .ok_or(Error::Assembly(AssemblyError::UnsupportedProfile))?;
        let address = self
            .analysis
            .assembly_address(self.cursor)?
            .filter(|_| self.cursor.get() < self.document.len())
            .ok_or(Error::Unavailable(
                "Current instruction has no file-backed address",
            ))?;
        self.dos_assembly_base(mode, address)?;
        Ok(mode)
    }

    /// Ctrl+End goes to the last byte of the file. No instruction of aligned
    /// code starts there, so a new one replaces the whole row of that byte.
    pub(super) fn go_to_last_instruction(&mut self) -> Result<(), Error> {
        self.require_code_edit()?;
        self.refresh_analysis();
        self.check_assembly_site()?;
        if self.cursor.get() + 1 == self.document.len() && self.row_alignment().is_some() {
            self.cursor = self.code_row_start(self.cursor)?;
        }
        Ok(())
    }

    /// Decode the current file-backed instruction for assembly input without altering the viewport.
    pub fn assembly_site(&mut self) -> Result<(DecodeMode, DecodedInstruction), Error> {
        self.require_code_edit()?;
        self.refresh_analysis();
        let mode = self.check_assembly_site()?;
        let mut row = self
            .analysis
            .rows(&mut self.document, self.cursor, 1, false, false, None)?
            .pop()
            .filter(|row| row.mapped || self.analysis.shows_object_file())
            .ok_or(Error::Unavailable(
                "Current instruction has no file-backed address",
            ))?;
        // A plugin with short addresses keeps its own notation in the rows,
        // and so in the field.
        let wide = self.wide_contributed_addresses(Some(mode));
        let source = assembly_source(
            &mut row,
            mode,
            CodeOffsets::of(self),
            self.display_base(),
            wide,
        );
        let mut instruction = row.instruction;
        instruction.text = source;
        Ok((mode, instruction))
    }

    /// List Code patch candidates, including a qualified exact encoding of the unchanged prefill.
    pub fn assemble_patch_candidates(&mut self, source: &str) -> Result<Vec<Vec<u8>>, Error> {
        let (_, instruction) = self.assembly_site()?;
        self.patch_candidates_at_site(source, &instruction)
    }

    fn patch_candidates_at_site(
        &mut self,
        source: &str,
        instruction: &DecodedInstruction,
    ) -> Result<Vec<Vec<u8>>, Error> {
        let candidates = self.assemble_at_cursor(source);
        // The unchanged text stands for the stored bytes. They come first,
        // because the text does not name every prefix and form, so the first
        // encoding of the assembler can be another instruction.
        if instruction.status != DecodeStatus::Decoded || source.trim() != instruction.text {
            return candidates;
        }
        let stored = instruction.bytes().to_vec();
        let mut candidates = candidates.unwrap_or_default();
        candidates.retain(|encoding| *encoding != stored);
        candidates.insert(0, stored);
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
        let site = self.assembly_site()?;
        let bytes = self
            .patch_candidates_at_site(source, &site.1)?
            .into_iter()
            .nth(candidate)
            .ok_or_else(|| analysis_error("No such assembly candidate"))?;
        self.preview_encoding(site, bytes, span, padding)
    }

    /// The patch that replaces the instruction at the cursor by NOPs. A longer
    /// instruction that also reads as `nop` is replaced too, so its bytes do
    /// not count as the unchanged text.
    pub(super) fn preview_nop_patch(&mut self) -> Result<AssemblyPatch, Error> {
        let site = self.assembly_site()?;
        let bytes = self
            .assemble_at_cursor(self.nop_source())?
            .into_iter()
            .next()
            .ok_or_else(|| analysis_error("No such assembly candidate"))?;
        self.preview_encoding(
            site,
            bytes,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Nop,
        )
    }

    fn preview_encoding(
        &mut self,
        (mode, instruction): (DecodeMode, DecodedInstruction),
        bytes: Vec<u8>,
        span: AssemblySpan,
        padding: AssemblyPadding,
    ) -> Result<AssemblyPatch, Error> {
        let current_len = instruction.length;
        let span = match span {
            AssemblySpan::CurrentInstruction => current_len.max(bytes.len()),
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
        let available = self.document.len() - self.cursor.get();
        // HIEW 8.63 adds the bytes of an instruction that is longer than the
        // rest of the file. A selected span has no such bytes.
        let grows = bytes.len() as u64 > available;
        if range.len > available && !(grows && self.document.source().supports_structural_edits()) {
            return Err(analysis_error(format!(
                "The instruction needs {span} bytes. The file ends after {available}.",
            )));
        }
        let range = FileRange {
            len: range.len.min(available),
            ..range
        };
        let original = self.read_assembly_span(range, address)?;
        let following = bytes.len().min(original.len()).saturating_sub(current_len);
        let encoding_len = u8::try_from(bytes.len())
            .map_err(|_| analysis_error("Assembly candidate exceeds the instruction byte limit"))?;
        let replacement = self.assembly_replacement(bytes, mode, span, padding)?;
        self.check_dos_assembly_write(
            mode,
            range.offset,
            address,
            &replacement[..usize::from(encoding_len)],
            current_len.max(replacement.len()),
        )?;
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
            following,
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
        let listing = self.edited_listing();
        self.write_assembly_patch(patch.range, &patch.replacement)?;
        self.keep_edited_listing(listing);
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
        let grows = patch.encoding().len() as u64 > range.len;
        if grows && range.end().map_err(analysis_error)?.get() != self.document.len() {
            return Err(analysis_error(
                "Recorded assembly adds bytes to the file and requires its end there",
            ));
        }
        let current = self.read_assembly_span(range, patch.address)?;
        let actual: [u8; 32] = Sha256::digest(&current).into();
        if actual != patch.expected {
            return Err(analysis_error("Recorded assembly span bytes have changed"));
        }
        let replacement = self.assembly_replacement(
            patch.encoding().to_vec(),
            mode,
            current.len().max(patch.encoding().len()),
            patch.padding,
        )?;
        self.check_dos_assembly_write(
            mode,
            range.offset,
            patch.address,
            patch.encoding(),
            instruction.length.max(replacement.len()),
        )?;
        self.write_assembly_patch(range, &replacement)
    }

    /// Fill the rest of the span with the instruction that does nothing.
    fn assembly_replacement(
        &mut self,
        mut bytes: Vec<u8>,
        mode: DecodeMode,
        span: usize,
        padding: AssemblyPadding,
    ) -> Result<Vec<u8>, Error> {
        if padding == AssemblyPadding::Nop {
            let context = self.decode_context();
            let unavailable = || analysis_error("NOP padding is unavailable in this profile");
            let nop = if let DecodeMode::Contributed(name) = mode {
                // The `nop` of a plugin does not depend on the address.
                let nop = match self.analysis.assemble_contributed(
                    name,
                    VirtualAddress::new(0),
                    "nop",
                    None,
                ) {
                    Ok(AssemblyReply::Candidates(candidates)) => {
                        candidates.into_iter().next().ok_or_else(unavailable)?
                    }
                    // A `nop` has no destination to ask about.
                    Ok(_) => return Err(unavailable()),
                    // After a fault its reason says more than the padding does.
                    Err(reason) if self.analysis.contributed.assembler_stopped(name) => {
                        return Err(analysis_error(reason));
                    }
                    Err(_) => return Err(unavailable()),
                };
                if !(span - bytes.len()).is_multiple_of(nop.len()) {
                    return Err(analysis_error("NOP padding does not fit the selected span"));
                }
                nop
            } else {
                let nop = assembly::no_operation(mode, context.endian, context.arm_revision)
                    .ok_or_else(unavailable)?;
                if !span.is_multiple_of(mode.alignment()) {
                    return Err(analysis_error(match mode {
                        DecodeMode::Aarch64 => {
                            "AArch64 NOP padding requires a four-byte-aligned span"
                        }
                        DecodeMode::Arm => "ARM NOP padding requires a four-byte-aligned span",
                        _ => "Thumb NOP padding requires a two-byte-aligned span",
                    }));
                }
                nop
            };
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

    /// Overwrite the span. The bytes that are longer than it go behind the end of
    /// the file, in the same step of Undo.
    fn write_assembly_patch(&mut self, range: FileRange, replacement: &[u8]) -> Result<(), Error> {
        let end = range.end().map_err(analysis_error)?;
        match replacement.split_at_checked(range.len as usize) {
            Some((written, added)) if !added.is_empty() => {
                self.require_resize()?;
                self.document.replace_many_literal(&[
                    LiteralReplacement {
                        offset: range.offset,
                        removed: range.len,
                        bytes: written.to_vec(),
                    },
                    LiteralReplacement {
                        offset: end,
                        removed: 0,
                        bytes: added.to_vec(),
                    },
                ])?;
                self.structure_changed();
            }
            _ => self.document.overwrite(range.offset, replacement)?,
        }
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
        if self.analysis.shows_object_file() {
            // The next section can start directly behind this one.
            let crosses = |file: std::ops::Range<u64>| file.contains(&start) && end > file.end;
            return if address != start || self.analysis.object_code().any(crosses) {
                Err(disjoint())
            } else {
                Ok(())
            };
        }
        let Some(image) = &self.analysis.executable else {
            // A map of an extension can bank, mirror or reorder, so each byte
            // of the span needs the address that follows from the first.
            for step in 0..range.len {
                let expected = (VirtualAddress::new(address + step), true);
                if self.analysis.address_at(FileOffset::new(start + step))? != expected {
                    return Err(disjoint());
                }
            }
            return Ok(());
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

/// The source of a VEX instruction with the `address` that its row shows.
fn vex_source(source: &str, address: Option<String>) -> String {
    if let Some(address) = address
        && let Some((before, memory)) = source.split_once('[')
        && let Some((register, after)) = memory.split_once(']')
        && !register.starts_with("eip")
    {
        return format!("{before}[{address}]{after}");
    }
    source.to_owned()
}

/// The text of a row in the assembler field: the numbers that the row shows,
/// without its names, comments and keys.
fn assembly_source(
    row: &mut CodeRow,
    mode: DecodeMode,
    rows: CodeOffsets<'_>,
    base: DisplayBase,
    wide: bool,
) -> String {
    if row.instruction.status != DecodeStatus::Decoded || !row.instruction.text.is_ascii() {
        return String::new();
    }
    // The source has the stored number, also when the loader replaces it.
    if row.loader_operand != LoaderOperand::Stored {
        row.loader_operand = LoaderOperand::Unknown;
    }
    // The row names some VEX instructions after another one.
    let mut vex = false;
    if mode.is_x86() {
        if let Some(source) = x86_assembly_source(mode, &row.instruction) {
            vex = matches!(source, X86Source::Vex(_));
            let (X86Source::Vex(text) | X86Source::Legacy(text)) = source;
            row.instruction.text = text;
        }
        if !vex {
            let target = row
                .instruction
                .direct_branch
                .map(|target| rows.field_target(row, target.address, base));
            let address = data_text(row, base, rows);
            return row
                .instruction
                .assembly_text(mode, target.as_deref(), address.as_deref());
        }
        return vex_source(&row.instruction.text, data_text(row, base, rows));
    }
    if matches!(mode, DecodeMode::Contributed(_)) {
        let text = match rows.view().filter(|_| wide) {
            Some(view) => row.extension_operands(view, base),
            None => row.instruction.text.clone(),
        };
        // A comment of the decoder is not a part of the instruction.
        let code = text.split_once(" ;").map_or(&text[..], |(code, _)| code);
        return code.trim_end().to_owned();
    }
    let text = match rows.view() {
        Some(view) => row.file_offset_operands(view, base).into_owned(),
        None => row.instruction.text.clone(),
    };
    assembly::arm_source_text(&text, mode)
}

#[cfg(test)]
#[path = "assembly_patch_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "assembly_number_tests.rs"]
mod number_tests;

#[cfg(test)]
#[path = "arm_assembly_tests.rs"]
mod arm_tests;

#[cfg(test)]
#[path = "contributed_assembly_tests.rs"]
mod contributed_tests;
