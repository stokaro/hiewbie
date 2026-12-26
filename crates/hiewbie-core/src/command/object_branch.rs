//! A branch that the user types into an object file.
//!
//! A linker adds the address of a symbol to the bytes that a relocation covers.
//! Then these bytes are not the distance to the target, so the distance from
//! the assembler has to change with them.

use std::ops::Range;

use super::{ByteSource, Editor, Error, FileOffset, VirtualAddress};
use crate::analysis::{FieldRelocation, ObjectLink, analysis_error};
use crate::assembly::BranchField;
use crate::instructions::{
    BranchTarget, CodePlace, ContributedName, DecodeMode, DecodeStatus, decode_in_profile,
};

/// An encoded branch at the place of the instruction.
struct Branch {
    field: Option<BranchField>,
    encoded: BranchTarget,
    link: Option<ObjectLink>,
}

impl<S: ByteSource> Editor<S> {
    /// The encodings that lead to the typed address after linking too.
    pub(super) fn linked_encodings(
        &mut self,
        mode: DecodeMode,
        (offset, address): (FileOffset, VirtualAddress),
        encodings: Vec<Vec<u8>>,
    ) -> Result<Vec<Vec<u8>>, Error> {
        if !self.analysis.has_object_links() {
            return Ok(encodings);
        }
        let at = (offset, address);
        let mut stored = vec![0; mode.max_instruction_len()];
        let read = self.document.read_at(offset, &mut stored)?;
        let stored = self.branch_at(mode, at, &stored[..read])?;
        let mut linked = Vec::with_capacity(encodings.len());
        let mut refusal = None;
        for bytes in encodings {
            match self.linked_encoding(mode, at, bytes, stored.as_ref())? {
                Ok(bytes) => linked.push(bytes),
                Err(reason) => refusal = refusal.or(Some(reason)),
            }
        }
        match refusal {
            Some(reason) if linked.is_empty() => Err(analysis_error(reason)),
            _ => Ok(linked),
        }
    }

    /// Drop the branches of a plugin that a relocation covers. The plugin
    /// does not say which bytes hold the distance, so the distance cannot
    /// change with them. The typed address would be lost after linking. With
    /// `destination`, the text gave the plugin an address as a plain number.
    pub(super) fn keep_unlinked(
        &mut self,
        name: ContributedName,
        (offset, address): (FileOffset, VirtualAddress),
        destination: bool,
        encodings: &mut Vec<Vec<u8>>,
    ) -> Result<(), Error> {
        if !self.analysis.has_object_links() {
            return Ok(());
        }
        for index in (0..encodings.len()).rev() {
            let span = instruction_span(offset, encodings[index].len());
            if !matches!(self.relocation_in(span)?, FieldRelocation::None)
                && (destination
                    || self
                        .analysis
                        .is_contributed_branch(name, address, &encodings[index]))
            {
                encodings.remove(index);
            }
        }
        if encodings.is_empty() {
            return Err(analysis_error(REFUSED));
        }
        Ok(())
    }

    fn linked_encoding(
        &mut self,
        mode: DecodeMode,
        at: (FileOffset, VirtualAddress),
        bytes: Vec<u8>,
        stored: Option<&Branch>,
    ) -> Result<Result<Vec<u8>, String>, Error> {
        let Some(typed) = self.branch_at(mode, at, &bytes)? else {
            return Ok(Ok(bytes));
        };
        let span = instruction_span(at.0, bytes.len());
        let site = match self.relocation_in(span)? {
            FieldRelocation::None => return Ok(Ok(bytes)),
            FieldRelocation::Site(site) => Some(site - at.0.get()),
            FieldRelocation::Unclear => None,
        };
        // The relocation has to change the new distance as it changed the old
        // one.
        let same_field = |stored: &&Branch| {
            stored.field == typed.field
                && site.is_some_and(|site| match &typed.field {
                    Some(field) => field.start() as u64 == site,
                    None => mode == DecodeMode::Thumb,
                })
        };
        let Some(stored) = stored.filter(same_field) else {
            return Ok(Err(REFUSED.to_owned()));
        };
        Ok(match &stored.link {
            Some(ObjectLink::Target(linked)) => {
                let target = typed.encoded.address;
                let added = stored.encoded.address.get();
                let added = added.wrapping_sub(linked.address.get()) as i64;
                let bytes = match &typed.field {
                    _ if added == 0 => Some(bytes),
                    Some(field) => field.shift(mode, &bytes, added),
                    None => None,
                };
                match bytes {
                    Some(bytes) if self.leads_to(mode, at, &bytes, target)? => Ok(bytes),
                    _ => Err(REFUSED.to_owned()),
                }
            }
            // The branch leads where the old one did.
            _ if stored.encoded == typed.encoded => Ok(bytes),
            Some(ObjectLink::External(name)) => {
                Err(format!("The linker sets the target of this branch: {name}"))
            }
            _ => Err(REFUSED.to_owned()),
        })
    }

    fn leads_to(
        &mut self,
        mode: DecodeMode,
        at: (FileOffset, VirtualAddress),
        bytes: &[u8],
        target: VirtualAddress,
    ) -> Result<bool, Error> {
        let branch = self.branch_at(mode, at, bytes)?;
        Ok(matches!(
            branch.and_then(|branch| branch.link),
            Some(ObjectLink::Target(linked)) if linked.address == target
        ))
    }

    /// The direct branch in `bytes` when they stand at `offset`.
    fn branch_at(
        &mut self,
        mode: DecodeMode,
        (offset, address): (FileOffset, VirtualAddress),
        bytes: &[u8],
    ) -> Result<Option<Branch>, Error> {
        let profile = self.analysis.instruction_profile(mode);
        let endian = self.decode_context().endian;
        let place = CodePlace::new(address, self.analysis.code_origin(address));
        let Some(mut instruction) = decode_in_profile(bytes, place, profile, endian)
            .filter(|instruction| instruction.status == DecodeStatus::Decoded)
        else {
            return Ok(None);
        };
        let Some(encoded) = self.analysis.object_branch(&mut instruction) else {
            return Ok(None);
        };
        let span = instruction_span(offset, instruction.length);
        let source = (span, address);
        let link = self
            .analysis
            .object_link(&mut self.document, source, encoded)?;
        Ok(Some(Branch {
            field: BranchField::of(mode, endian, instruction.bytes()),
            encoded,
            link,
        }))
    }

    fn relocation_in(&mut self, span: Range<u64>) -> Result<FieldRelocation, Error> {
        let section = self
            .analysis
            .object_section(&mut self.document, span.start, None)?;
        Ok(section.map_or(FieldRelocation::None, |section| section.relocation_in(span)))
    }
}

const REFUSED: &str = "A relocation of the object file changes this branch";

fn instruction_span(offset: FileOffset, length: usize) -> Range<u64> {
    offset.get()..offset.get().saturating_add(length as u64)
}
