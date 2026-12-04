//! ARM ELF32 section-relative code and data boundaries.

use super::{
    ArmMapping, ArmMappingKind, Entry, Executable, FileRange, Reader, SymbolTarget, TargetSections,
};
use crate::formats::VirtualAddress;
use crate::{ByteSource, FileOffset};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Marker {
    section: usize,
    offset: Option<FileOffset>,
    kind: ArmMappingKind,
}

impl Marker {
    pub(super) fn new(
        image: &Executable,
        section: usize,
        entry: Entry,
        name: &str,
        target: SymbolTarget,
    ) -> Option<Self> {
        let (kind, alignment) = match name.split('.').next()? {
            "$a" => (ArmMappingKind::Arm, 4),
            "$t" => (ArmMappingKind::Thumb, 2),
            "$d" => (ArmMappingKind::Data, 1),
            _ => return None,
        };
        // Keep a rejected marker in its section group. Dropping it would
        // let the preceding interval extend across an unverified transition.
        let valid = entry.binding == 0
            && entry.kind == 0
            && entry.size == 0
            && entry.value.is_multiple_of(alignment);
        Some(Self {
            section,
            offset: valid.then(|| target.file_offset(image).ok()).flatten(),
            kind,
        })
    }
}

pub(super) fn ranges<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &Executable,
    targets: &mut TargetSections<'_>,
    file_type: u16,
) -> (Vec<ArmMapping>, bool) {
    let markers = &mut targets.arm_markers;
    markers.sort_unstable_by_key(|marker| (marker.section, marker.offset));
    let mut sections = Vec::new();
    let mut incomplete = false;
    for group in markers.chunk_by(|a, b| a.section == b.section) {
        let section = targets.sections[group[0].section];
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
