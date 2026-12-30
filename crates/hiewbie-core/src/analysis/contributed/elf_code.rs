//! A manual decoder can require a particular ELF variant. A raw window
//! has no such evidence. Check the current document before sending any
//! instruction bytes, including to a reference scan or a headless batch.

use std::ops::Range;

use super::{Analysis, ByteSource, Document, Error, FileOffset};
use crate::formats::{ElfSection, Executable, Machine};
use crate::instructions::ElfCode;

const SHT_PROGBITS: u32 = 1;
const SHT_NOBITS: u32 = 8;
const SHF_EXECINSTR: u64 = 4;
const SHF_COMPRESSED: u64 = 0x800;

#[derive(Default)]
pub(super) enum Scope {
    #[default]
    Any,
    Unsupported(&'static str),
    Code(Vec<Range<u64>>),
}

impl Scope {
    pub(super) fn read<S: ByteSource>(
        document: &mut Document<S>,
        image: Option<&Executable>,
        required: Option<&ElfCode>,
    ) -> Result<Self, Error> {
        let Some(required) = required else {
            return Ok(Self::Any);
        };
        let Some(image) = image else {
            // A broken ELF table must not turn a known object into raw code.
            let mut magic = [0; 4];
            document.read_at(FileOffset::new(0), &mut magic)?;
            return Ok(if magic == *b"\x7fELF" {
                Self::Unsupported("Incomplete ELF image")
            } else {
                Self::Any
            });
        };
        let mismatch = Self::Unsupported("ELF profile does not match this decoder");
        let mut header = [0; 9];
        if image.generation != document.generation()
            || image.machine != Machine::Other(u32::from(required.machine))
            || image
                .machine_facts()
                .is_none_or(|facts| facts.flags != required.flags)
            || !matches!(crate::analysis::elf_file_type(image), Some(1..=3))
            || image
                .elf_section_facts
                .as_ref()
                .is_none_or(|facts| facts.cut)
            || document.read_at(image.slice.offset, &mut header)? != header.len()
            || header[..4] != *b"\x7fELF"
            || header[4..] != required.ident
        {
            return Ok(mismatch);
        }
        let sections = image.elf_sections();
        let mut markers = sections.iter().filter(|s| s.name == required.section);
        let Some(marker) = markers.next() else {
            return Ok(mismatch);
        };
        let Some(range) = Self::range(image, marker, document.len()) else {
            return Ok(mismatch);
        };
        if markers.next().is_some()
            || marker.kind != required.kind
            || marker.flags & (SHF_EXECINSTR | SHF_COMPRESSED) != 0
            || marker.size != required.bytes.len() as u64
        {
            return Ok(mismatch);
        }
        let mut bytes = vec![0; required.bytes.len()];
        if document.read_at(FileOffset::new(range.start), &mut bytes)? != bytes.len()
            || bytes != required.bytes
        {
            return Ok(mismatch);
        }

        // Include the ELF, program and section headers as well as data.
        // A forged section must not turn a header table into instructions.
        let mut spans = Vec::new();
        for header in &image.decode_headers {
            let Ok(end) = header.range.end() else {
                return Ok(mismatch);
            };
            spans.push((header.range.offset.get()..end.get(), false));
        }
        for section in sections {
            if matches!(section.kind, 0 | SHT_NOBITS) || section.size == 0 {
                continue;
            }
            let Some(span) = Self::range(image, section, document.len()) else {
                return Ok(Self::Unsupported("Incomplete ELF section"));
            };
            let code = section.kind == SHT_PROGBITS
                && section.flags & (SHF_EXECINSTR | SHF_COMPRESSED) == SHF_EXECINSTR;
            spans.push((span, code));
        }
        spans.sort_unstable_by_key(|(span, _)| span.start);
        if spans.windows(2).any(|pair| pair[0].0.end > pair[1].0.start) {
            return Ok(Self::Unsupported("Overlapping ELF sections"));
        }
        Ok(Self::Code(
            spans
                .into_iter()
                .filter_map(|(span, code)| code.then_some(span))
                .collect(),
        ))
    }

    fn range(image: &Executable, section: &ElfSection, len: u64) -> Option<Range<u64>> {
        let start = image.slice.offset.get().checked_add(section.offset)?;
        let end = start.checked_add(section.size)?;
        (end <= len && end <= image.slice.end().ok()?.get()).then_some(start..end)
    }

    /// The containing section, unrestricted input, or a gap and its extent.
    pub(super) fn at(
        &self,
        offset: u64,
    ) -> Result<Option<&Range<u64>>, (&'static str, Option<u64>)> {
        match self {
            Self::Any => Ok(None),
            Self::Unsupported(reason) => Err((reason, None)),
            Self::Code(ranges) => {
                let next = ranges.get(ranges.partition_point(|r| r.end <= offset));
                if let Some(range) = next.filter(|range| range.contains(&offset)) {
                    Ok(Some(range))
                } else {
                    Err((
                        "Outside executable ELF code",
                        next.map(|r| r.start - offset),
                    ))
                }
            }
        }
    }
}

impl Analysis {
    pub(crate) fn elf_decoder_range<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        required: &ElfCode,
        offset: FileOffset,
    ) -> Result<Option<Range<u64>>, Error> {
        let scope = Scope::read(document, self.executable.as_ref(), Some(required))?;
        scope
            .at(offset.get())
            .map(|range| range.cloned())
            .map_err(|(reason, _)| Error::Analysis(reason.into()))
    }
}
