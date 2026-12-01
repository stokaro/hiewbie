use crate::analysis::{Analysis, Interpretation};
use crate::document::DocumentRevision;
use crate::formats::{
    Endian, Executable, FileRange, RelocatedValue, VirtualAddress, u32_at, u64_at,
};
use crate::instructions::{
    ArmRevision, DecodeMode, DecodeStatus, InstructionProfile, MAX_INSTRUCTION_BYTES, ThumbItState,
    decode_reference_candidate, scan_references,
};
use crate::navigation::NavigationPosition;
use crate::symbols::ArmMappingKind;
use crate::{ByteSource, Document, Error, FileOffset, MAX_READ_BYTES, SearchProgress};

const LOOKAHEAD_BYTES: usize = MAX_INSTRUCTION_BYTES - 1;
const MAX_STEP_BYTES: usize = MAX_READ_BYTES - LOOKAHEAD_BYTES;

/// A reference from relocation-backed logical bytes to a preferred image VA.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReferenceRelocation {
    pub source: FileRange,
    pub record: FileRange,
    pub destination: VirtualAddress,
    bytes: [u8; 8],
}

impl ReferenceRelocation {
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.source.len.min(8) as usize]
    }
}

#[derive(Debug, Default)]
pub(crate) struct ReferenceSearch {
    pub pending: Option<ReferenceScan>,
    pub ready: Option<(ReferenceScan, SearchProgress, DocumentRevision)>,
    pub resume: Option<ReferenceScan>,
    pub origin: Option<NavigationPosition>,
    pub bytewise: bool,
}

impl ReferenceSearch {
    pub(crate) fn cancel(&mut self) {
        self.pending = None;
        self.ready = None;
        self.origin = None;
    }
}

/// A linear scan over one document and interpretation. The resume position
/// always points to the next candidate, including across read boundaries.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ReferenceScan {
    target: VirtualAddress,
    profile: InstructionProfile,
    endian: Endian,
    interpretation: Interpretation,
    generation: u64,
    next: FileOffset,
    end: u64,
    bytewise: bool,
    thumb_span_end: Option<u64>,
    thumb_it: Option<ThumbItState>,
    // A data hit can precede the next instruction start. Preserve that start
    // and its decoder state while the result is being inspected.
    next_code: FileOffset,
    pub(crate) relocation_hit: Option<ReferenceRelocation>,
}

impl ReferenceScan {
    pub(crate) fn new(
        analysis: &Analysis,
        cursor: FileOffset,
        len: u64,
        generation: u64,
        bytewise: bool,
    ) -> Result<Self, Error> {
        if len == 0 {
            return Err(Error::Unavailable("The document is empty"));
        }
        if analysis
            .executable
            .as_ref()
            .is_some_and(|image| image.ne.is_some())
        {
            return Err(Error::Unavailable(
                "reference scans do not yet model NE segment registers",
            ));
        }
        if analysis
            .executable
            .as_ref()
            .is_some_and(|image| image.netware.is_some())
        {
            return Err(Error::Unavailable(
                "reference scans do not yet model NetWare fixups",
            ));
        }
        if analysis
            .executable
            .as_ref()
            .is_some_and(|image| image.dos.is_some())
        {
            return Err(Error::Unavailable(
                "reference scans do not yet model DOS segment registers",
            ));
        }
        let context = analysis.context();
        let mode = context.mode.ok_or(Error::Unavailable(
            "select an instruction profile to find references",
        ))?;
        if context.endian == Endian::Big {
            match mode {
                DecodeMode::Arm | DecodeMode::Thumb => {}
                DecodeMode::Aarch64 => {
                    return Err(Error::Unavailable(
                        "AArch64 reference search requires little-endian instruction bytes",
                    ));
                }
                _ => {
                    return Err(Error::Unavailable(
                        "x86 reference search requires little-endian instruction bytes",
                    ));
                }
            }
        }
        let (target, mapped) = analysis.address_at(cursor)?;
        if !mapped
            || cursor.get() >= len
            || analysis
                .executable
                .as_ref()
                .is_some_and(|image| image.va_to_file(target) != Ok(cursor))
        {
            return Err(Error::Unavailable(
                "the current location has no reference address",
            ));
        }
        let (next, end) = match &analysis.executable {
            Some(image) => (
                image.slice.offset,
                image
                    .slice
                    .end()
                    .map_err(|_| {
                        Error::Unavailable("reference scan bounds exceed the address space")
                    })?
                    .get()
                    .min(len),
            ),
            None => (FileOffset::new(0), len),
        };
        Ok(Self {
            target,
            profile: analysis.instruction_profile(mode),
            endian: context.endian,
            interpretation: analysis.interpretation,
            generation,
            next,
            end,
            bytewise,
            thumb_span_end: None,
            thumb_it: None,
            next_code: next,
            relocation_hit: None,
        })
    }

    pub(crate) fn is_current(&self, analysis: &Analysis, generation: u64) -> bool {
        let context = analysis.context();
        self.generation == generation
            && self.interpretation == analysis.interpretation
            && self.endian == context.endian
            && context
                .mode
                .is_some_and(|mode| analysis.instruction_profile(mode) == self.profile)
    }

    pub(crate) const fn position(&self) -> FileOffset {
        self.next
    }

    pub(crate) fn step<S: ByteSource>(
        &mut self,
        analysis: &Analysis,
        document: &mut Document<S>,
        budget: usize,
    ) -> Result<SearchProgress, Error> {
        self.relocation_hit = None;
        if self.next.get() >= self.end {
            return finish(analysis);
        }
        if budget == 0 {
            return Ok(SearchProgress::Pending { next: self.next });
        }
        let (address, mapped) = analysis.address_at(self.next)?;
        let mut span_end = analysis.executable.as_ref().map_or(self.end, |image| {
            mapping_run_end(image, self.next.get(), self.end)
        });
        let mapping = analysis.arm_mapping_window(self.next);
        if let Some(end) = mapping.end {
            span_end = span_end.min(end.get());
        }
        let profile = mapping
            .kind
            .and_then(ArmMappingKind::mode)
            .map_or(self.profile, |mode| analysis.instruction_profile(mode));
        let thumb = profile.mode == DecodeMode::Thumb
            && profile.arm_revision != Some(ArmRevision::V6)
            && !self.bytewise;
        if !mapped {
            self.next = FileOffset::new(span_end);
            self.thumb_span_end = None;
        } else {
            let start = self.next.get();
            let available = span_end - start;
            let limit = available.min(budget.min(MAX_STEP_BYTES) as u64) as usize;
            let read_len = available.min((limit + LOOKAHEAD_BYTES) as u64) as usize;
            let mut buffer = [0; MAX_READ_BYTES];
            let count = document.read_at(self.next, &mut buffer[..read_len])?;
            let limit = limit.min(count);
            let bytes = &buffer[..count];
            let slot = analysis
                .executable
                .as_ref()
                .and_then(|image| relocation_match(image, self.target, self.next, bytes, limit));
            let stop = slot.map_or(limit, |slot| (slot.source.offset.get() - start) as usize);
            let code = (self.next_code.get().max(start) - start) as usize;
            let code_address = address
                .get()
                .checked_add(code as u64)
                .map(VirtualAddress::new);
            let (advanced, hit) = if mapping.kind == Some(ArmMappingKind::Data) || code >= stop {
                (code.max(stop), None)
            } else if profile.mode.is_x86() {
                let (advanced, hit) = scan_references(
                    &bytes[code..],
                    stop - code,
                    code_address.ok_or(Error::Unavailable("reference address overflows"))?,
                    profile,
                    self.target,
                    analysis.executable.is_some(),
                    self.bytewise,
                );
                (code + advanced, hit.map(|hit| code + hit))
            } else {
                if thumb && self.thumb_span_end != Some(span_end) {
                    self.thumb_it = analysis.thumb_it_at(
                        document,
                        FileOffset::new(start + code as u64),
                        Executable::file_to_va,
                        self.endian,
                        mapping,
                    )?;
                }
                self.thumb_span_end = thumb.then_some(span_end);
                let (advanced, hit) = self.scan_arm(
                    &bytes[code..],
                    stop - code,
                    code_address.ok_or(Error::Unavailable("reference address overflows"))?,
                    profile,
                    thumb,
                );
                (code + advanced, hit.map(|hit| code + hit))
            };
            self.next_code = FileOffset::new(start + advanced as u64);
            // An instruction may end past this step's work limit. A relocation
            // starting in the lookahead must still be checked in the next step.
            self.next = if analysis
                .executable
                .as_ref()
                .is_some_and(|image| !image.pointer_relocations.is_empty())
            {
                FileOffset::new(start + advanced.min(limit) as u64)
            } else {
                self.next_code
            };
            if let Some(hit) = hit {
                return Ok(SearchProgress::Found(FileOffset::new(start + hit as u64)));
            }
            if let Some(slot) = slot {
                self.relocation_hit = Some(slot);
                self.next = if self.bytewise {
                    FileOffset::new(slot.source.offset.get() + 1)
                } else {
                    slot.source.end().map_err(|_| {
                        Error::Unavailable("relocated pointer extent exceeds the address space")
                    })?
                };
                return Ok(SearchProgress::Found(slot.source.offset));
            }
        }
        if self.next.get() >= self.end {
            finish(analysis)
        } else {
            Ok(SearchProgress::Pending { next: self.next })
        }
    }

    fn scan_arm(
        &mut self,
        bytes: &[u8],
        limit: usize,
        address: VirtualAddress,
        profile: InstructionProfile,
        thumb: bool,
    ) -> (usize, Option<usize>) {
        let alignment = profile.mode.alignment() as u64;
        let mut at = 0;
        while at < limit {
            let Some(ip) = address.get().checked_add(at as u64) else {
                return (limit, None);
            };
            let misalignment = ip % alignment;
            if !self.bytewise && misalignment != 0 {
                at += (alignment - misalignment) as usize;
                self.thumb_it = None;
                continue;
            }
            let decoded = decode_reference_candidate(
                &bytes[at..],
                VirtualAddress::new(ip),
                profile,
                self.endian,
                thumb.then_some(&mut self.thumb_it),
            );
            let next = if self.bytewise {
                at + 1
            } else {
                at + decoded.length.max(1)
            };
            if decoded.status == DecodeStatus::Decoded {
                if decoded
                    .direct_branch
                    .is_some_and(|branch| branch.address == self.target)
                    || decoded
                        .address_operand
                        .is_some_and(|operand| operand.address() == self.target)
                {
                    return (next, Some(at));
                }
            } else {
                self.thumb_it = None;
            }
            at = next;
        }
        (at.min(bytes.len()), None)
    }
}

fn finish(analysis: &Analysis) -> Result<SearchProgress, Error> {
    if analysis
        .executable
        .as_ref()
        .is_some_and(|image| image.pointer_relocations_incomplete)
    {
        return Err(Error::Unavailable(
            "Reference scan incomplete: relocation metadata unavailable",
        ));
    }
    Ok(SearchProgress::NotFound)
}

fn relocation_match(
    image: &Executable,
    target: VirtualAddress,
    start: FileOffset,
    bytes: &[u8],
    limit: usize,
) -> Option<ReferenceRelocation> {
    let next = image
        .pointer_relocations
        .partition_point(|entry| entry.source.offset < start);
    for entry in &image.pointer_relocations[next..] {
        let offset = entry.source.offset.get() - start.get();
        if offset >= limit as u64 {
            break;
        }
        let offset = offset as usize;
        let length = entry.source.len as usize;
        let Some(source) = bytes.get(offset..offset + length) else {
            continue;
        };
        let value = match entry.value {
            RelocatedValue::Preferred(address) => address,
            RelocatedValue::Stored => VirtualAddress::new(match length {
                4 => u64::from(u32_at(source, 0, image.endian)),
                _ => u64_at(source, 0, image.endian),
            }),
            RelocatedValue::RuntimeDependent => continue,
        };
        if value == target {
            let mut backing = [0; 8];
            backing[..length].copy_from_slice(source);
            return Some(ReferenceRelocation {
                source: entry.source,
                record: entry.record,
                destination: value,
                bytes: backing,
            });
        }
    }
    None
}

// Mapping can change at any region boundary, including ambiguity in an overlap.
// Cap a read before that point so an instruction never crosses unrelated spans.
fn mapping_run_end(image: &Executable, offset: u64, mut end: u64) -> u64 {
    for region in &image.regions {
        let start = region.file.offset.get();
        let size = region.file.len.min(region.memory_size);
        if size == 0 {
            continue;
        }
        if start > offset {
            end = end.min(start);
        } else if let Some(region_end) = start.checked_add(size)
            && region_end > offset
        {
            end = end.min(region_end);
        }
    }
    end
}
