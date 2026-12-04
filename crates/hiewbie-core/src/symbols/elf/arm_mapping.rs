//! ARM and AArch64 ELF section-relative code and data boundaries.

use super::{
    ArmMapping, ArmMappingKind, Entry, Executable, FileRange, Reader, Section, SymbolTarget,
};
use crate::formats::{Machine, VirtualAddress};
use crate::{ByteSource, FileOffset};

mod load;
mod scan;
pub(crate) use load::{ArmMappingInventory, ElfMappingLoad};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Marker {
    section: usize,
    offset: Option<FileOffset>,
    kind: ArmMappingKind,
}

impl Marker {
    pub(super) fn kind(machine: Machine, name: &str) -> Option<ArmMappingKind> {
        match (machine, name.split('.').next()?) {
            (Machine::Arm, "$a") => Some(ArmMappingKind::Arm),
            (Machine::Arm, "$t") => Some(ArmMappingKind::Thumb),
            (Machine::Aarch64, "$x") => Some(ArmMappingKind::Aarch64),
            (_, "$d") => Some(ArmMappingKind::Data),
            _ => None,
        }
    }

    pub(super) fn new(
        image: &Executable,
        section: usize,
        entry: Entry,
        kind: ArmMappingKind,
        target: SymbolTarget,
    ) -> Self {
        let alignment = kind.mode().map_or(1, |mode| mode.alignment() as u64);
        // Keep a rejected marker in its section group. Dropping it would
        // let the preceding interval extend across an unverified transition.
        let valid = entry.binding == 0
            && entry.kind == 0
            && entry.size == 0
            && entry.value.is_multiple_of(alignment);
        Self {
            section,
            offset: valid.then(|| target.file_offset(image).ok()).flatten(),
            kind,
        }
    }
}

pub(super) fn ranges<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &Executable,
    section_headers: &[Section],
    markers: &mut [Marker],
    file_type: u16,
) -> (Vec<ArmMapping>, bool) {
    markers.sort_unstable_by_key(|marker| (marker.section, marker.offset));
    let mut sections = Vec::new();
    let mut incomplete = false;
    for group in markers.chunk_by(|a, b| a.section == b.section) {
        let section = section_headers[group[0].section];
        let Ok(backing) = reader.range(section.offset, section.size) else {
            incomplete = true;
            continue;
        };
        let Ok(end) = backing.end() else {
            incomplete = true;
            continue;
        };
        if group[0].offset != Some(backing.offset)
            || group
                .windows(2)
                .any(|pair| pair[0].offset == pair[1].offset && pair[0].kind != pair[1].kind)
            || (file_type != 1
                && reader
                    .va(image, VirtualAddress::new(section.address), section.size)
                    .ok()
                    != Some(section.offset))
        {
            incomplete = true;
            continue;
        }
        sections.push((backing.offset, end, group));
    }
    sections.sort_unstable_by_key(|&(start, _, _)| start);

    let mut mappings = Vec::new();
    let mut index = 0;
    while let Some(&(_, mut end, group)) = sections.get(index) {
        let first = index;
        index += 1;
        while let Some(&(_, next_end, _)) =
            sections.get(index).filter(|&&(start, _, _)| start < end)
        {
            end = end.max(next_end);
            index += 1;
        }
        // None of the intersecting sections establishes a unique annotation.
        if index != first + 1 {
            incomplete = true;
            continue;
        }
        for (i, marker) in group.iter().enumerate() {
            let Some(offset) = marker.offset else {
                continue;
            };
            let stop = group.get(i + 1).and_then(|next| next.offset).unwrap_or(end);
            if stop > offset {
                mappings.push(ArmMapping {
                    range: FileRange {
                        offset,
                        len: stop.get() - offset.get(),
                    },
                    kind: marker.kind,
                });
            }
        }
    }
    (mappings, incomplete)
}
