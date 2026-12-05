//! Read-only inspection of shared module data declared in MeSsAgEs.

use super::tables::{self, Scope, Sections};
use super::{
    ByteSource, CODE, DATA, EXIT, Endian, Executable, FileOffset, FileRange, FormatError,
    HEADER_SIZE, MODULE_TYPE, Reader, SIGNATURE, START, StructureKind, StructureRecord,
    StructureStatus, finish_fixups, module_name, u32_at,
};

const PREFIX_BYTES: u64 = 8 * 1024;
const FIXED_PAIRS: [usize; 6] = [CODE, DATA, 78, 86, 94, 102];
const LABELS: [&str; 6] = [
    "Shared code",
    "Shared initialized data",
    "Shared fixup table",
    "Shared import table",
    "Shared public table",
    "Shared debug table",
];
const KINDS: [StructureKind; 6] = [
    StructureKind::Section,
    StructureKind::Section,
    StructureKind::Relocation,
    StructureKind::Import,
    StructureKind::Name,
    StructureKind::DebugData,
];

pub(super) struct Shared {
    descriptors: u64,
    pairs: [(u32, u32); 6],
    procedures: [u32; 2],
}

struct Embedded {
    at: u64,
    fixed: [u8; HEADER_SIZE],
}

impl Embedded {
    fn word(&self, at: usize) -> u32 {
        u32_at(&self.fixed, at, Endian::Little)
    }

    fn matches(&self, field: usize, (start, amount): (u32, u32)) -> bool {
        amount == self.word(field + 4) && self.at + u64::from(self.word(field)) == u64::from(start)
    }
}

impl Shared {
    pub(super) fn from_fields(at: u64, word: impl Fn(usize) -> u32) -> Option<Self> {
        let pairs = std::array::from_fn(|index| (word(8 + index * 2), word(9 + index * 2)));
        // The linkers can store rebased offsets even for empty tables.
        pairs.iter().any(|&(_, count)| count != 0).then(|| Self {
            descriptors: at + 40,
            pairs,
            procedures: [word(20), word(21)],
        })
    }

    pub(super) fn inspect(
        &self,
        reader: &mut Reader<'_, impl ByteSource>,
        image: &mut Executable,
        mut header_end: u64,
        occupied: &[FileRange],
    ) -> Result<(), FormatError> {
        let mut occupied = occupied.to_vec();
        let mut trusted = self.pairs;
        let mut procedure_matches = [true; 2];
        let embedded = match self.embedded_header(reader, header_end, &occupied) {
            Ok(embedded) => embedded,
            Err(error @ FormatError::Document(_)) => return Err(error),
            Err(error) => {
                image.file_inventory.incomplete = true;
                reader.note(image, format!("NetWare shared header: {error}"))?;
                trusted = [(0, 0); 6];
                procedure_matches = [false; 2];
                None
            }
        };
        if let Some(embedded) = embedded {
            let record = reader.range(embedded.at, HEADER_SIZE as u64)?;
            image.file_inventory.claim_independent(Ok(record));
            let (version, module_type) = (embedded.word(24), embedded.word(MODULE_TYPE));
            let supported = version == 4 && module_type <= 2;
            let name = String::from_utf8_lossy(module_name(&embedded.fixed).unwrap_or_default());
            reader.record(
                image,
                StructureRecord {
                    name: "Embedded shared NetWare header".into(),
                    kind: StructureKind::Header,
                    record,
                    target: None,
                    status: status(supported),
                    detail: format!("{name}, version {version}, type {module_type}"),
                },
            )?;
            procedure_matches = std::array::from_fn(|index| {
                supported && self.procedures[index] == embedded.word([START, EXIT][index])
            });
            header_end = header_end.max(embedded.at + HEADER_SIZE as u64);
            for (index, pair) in trusted.iter_mut().enumerate() {
                if pair.1 != 0 && (!supported || !embedded.matches(FIXED_PAIRS[index], *pair)) {
                    self.note(
                        reader,
                        image,
                        index,
                        "descriptor disagrees with the embedded layout",
                    )?;
                    if let Ok(start) = reader.range(u64::from(pair.0), 1) {
                        occupied.push(start);
                    }
                    pair.1 = 0;
                }
            }
        }

        let mut payloads = [None; 2];
        for (index, &(start, length)) in trusted[..2].iter().enumerate() {
            if length == 0 {
                continue;
            }
            let at = u64::from(start);
            let range = reader.range(at, u64::from(length));
            if let Ok(range) = range
                && at >= header_end
            {
                image.file_inventory.claim_independent(Ok(range));
            }
            if let Ok(range) = range
                && at >= header_end
                && !occupied.iter().any(|owner| overlaps(range, *owner))
            {
                payloads[index] = Some(range);
            } else {
                self.note(
                    reader,
                    image,
                    index,
                    "invalid, truncated, or overlapping shared range",
                )?;
            }
        }
        if let [Some(code), Some(data)] = payloads
            && overlaps(code, data)
        {
            self.note(reader, image, 0, "shared code and data overlap")?;
            payloads = [None; 2];
            // Neither declaration can furnish a target, but neither span is
            // available for interpreting table starts or contents.
            occupied.extend([code, data]);
        }
        occupied.extend(payloads.iter().flatten().copied());
        let [code, data] = payloads;
        let [_, _, fixups, imports, publics, debug] = trusted;
        let sections = Sections { code, data };
        let first = image.pointer_relocations.len();
        let summaries = tables::inspect(
            reader,
            image,
            Scope {
                header_end,
                payloads: &occupied,
                directories: [(0, 0), fixups, imports, publics, debug],
                sections,
                shared: true,
            },
        )?;
        let (complete, unbacked) =
            tables::fixup_status(&summaries, self.pairs[2].1, self.pairs[3].1);
        let (_, incomplete) = finish_fixups(image, first, sections, complete, unbacked);
        if let Some(module) = &mut image.netware {
            module.shared_sections = sections;
            module.shared_fixups_incomplete = incomplete;
        }
        let table_targets = summaries.map(|span| if span.complete { span.consumed } else { None });
        for (index, target) in [code, data]
            .into_iter()
            .chain(table_targets.into_iter().skip(1))
            .enumerate()
        {
            let (start, amount) = self.pairs[index];
            if amount == 0 {
                continue;
            }
            reader.record(
                image,
                StructureRecord {
                    name: LABELS[index].into(),
                    kind: KINDS[index],
                    record: reader.range(self.descriptor(index), 8)?,
                    target,
                    status: status(target.is_some()),
                    detail: format!(
                        "Declared offset {start:X}, {} {amount}",
                        if index < 2 { "bytes" } else { "records" }
                    ),
                },
            )?;
        }
        for (index, relative) in self.procedures.into_iter().enumerate() {
            let delta = u64::from(relative);
            let target = code
                .filter(|code| delta < code.len && procedure_matches[index])
                .map(|code| FileRange {
                    offset: FileOffset::new(code.offset.get() + delta),
                    len: 1,
                });
            reader.record(
                image,
                StructureRecord {
                    name: ["Shared initialization", "Shared exit"][index].into(),
                    kind: StructureKind::EntryPoint,
                    record: reader.range(self.descriptors + 48 + index as u64 * 4, 4)?,
                    target,
                    status: status(target.is_some()),
                    detail: format!("Shared code-relative {relative:X}"),
                },
            )?;
        }
        Ok(())
    }

    fn descriptor(&self, index: usize) -> u64 {
        self.descriptors + index as u64 * 8
    }

    fn note(
        &self,
        reader: &Reader<'_, impl ByteSource>,
        image: &mut Executable,
        index: usize,
        reason: &'static str,
    ) -> Result<(), FormatError> {
        image.file_inventory.incomplete = true;
        let problem = reader.invalid(reason, self.descriptor(index));
        reader.note(image, format!("NetWare {}: {problem}", LABELS[index]))
    }

    fn embedded_header(
        &self,
        reader: &mut Reader<'_, impl ByteSource>,
        header_end: u64,
        occupied: &[FileRange],
    ) -> Result<Option<Embedded>, FormatError> {
        let Some(first) = self.pairs[..2]
            .iter()
            .filter(|&&(_, length)| length != 0)
            .filter_map(|&(start, length)| reader.range(u64::from(start), u64::from(length)).ok())
            .filter(|range| {
                range.offset.get() >= header_end
                    && !occupied.iter().any(|owner| overlaps(*range, *owner))
            })
            .map(|range| range.offset.get())
            .min()
        else {
            return Ok(None);
        };
        let begin = occupied
            .iter()
            .map(|range| range.offset.get() + range.len)
            .filter(|&end| end <= first)
            .fold(header_end.max(first.saturating_sub(PREFIX_BYTES)), u64::max);
        if first - begin < HEADER_SIZE as u64 {
            return Ok(None);
        }
        let mut prefix = vec![0; (first - begin) as usize];
        reader.read_into(begin, &mut prefix)?;
        let mut matched = None;
        for (index, fixed) in prefix.windows(HEADER_SIZE).enumerate() {
            if !fixed.starts_with(&SIGNATURE) {
                continue;
            }
            let mut bytes = [0; HEADER_SIZE];
            bytes.copy_from_slice(fixed);
            let embedded = Embedded {
                at: begin + index as u64,
                fixed: bytes,
            };
            if module_name(&embedded.fixed).is_none()
                || !FIXED_PAIRS[..2]
                    .iter()
                    .zip(&self.pairs[..2])
                    .any(|(&field, &pair)| pair.1 != 0 && embedded.matches(field, pair))
            {
                continue;
            }
            if matched.is_some() {
                return Err(reader.invalid("ambiguous NetWare shared module header", embedded.at));
            }
            matched = Some(embedded);
        }
        Ok(matched)
    }
}

fn overlaps(left: FileRange, right: FileRange) -> bool {
    left.offset.get() < right.offset.get() + right.len
        && right.offset.get() < left.offset.get() + left.len
}

fn status(checked: bool) -> StructureStatus {
    if checked {
        StructureStatus::Interpreted
    } else {
        StructureStatus::Unsupported
    }
}
