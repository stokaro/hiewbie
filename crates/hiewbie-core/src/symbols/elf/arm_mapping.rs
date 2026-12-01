//! ARM ELF32 section-relative code and data boundaries.

use super::{
    ArmMapping, ArmMappingKind, Entry, Executable, FileRange, Reader, SymbolTarget, TargetSections,
};
use crate::formats::VirtualAddress;
use crate::{ByteSource, FileOffset};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Marker {
    section: usize,
    offset: FileOffset,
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
        if entry.binding != 0 || entry.kind != 0 || entry.size != 0 {
            return None;
        }
        let (kind, alignment) = match name.split('.').next()? {
            "$a" => (ArmMappingKind::Arm, 4),
            "$t" => (ArmMappingKind::Thumb, 2),
            "$d" => (ArmMappingKind::Data, 1),
            _ => return None,
        };
        if !entry.value.is_multiple_of(alignment) {
            return None;
        }
        Some(Self {
            section,
            offset: target.file_offset(image).ok()?,
            kind,
        })
    }
}

pub(super) fn ranges<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &Executable,
    targets: &mut TargetSections<'_>,
    file_type: u16,
) -> Vec<ArmMapping> {
    let markers = &mut targets.arm_markers;
    markers.sort_unstable_by_key(|marker| (marker.section, marker.offset));
    let mut sections = Vec::new();
    for group in markers.chunk_by(|a, b| a.section == b.section) {
        let section = targets.sections[group[0].section];
        let Ok(backing) = reader.range(section.offset, section.size) else {
            continue;
        };
        let Ok(end) = backing.end() else { continue };
        if group[0].offset != backing.offset
            || group
                .windows(2)
                .any(|pair| pair[0].offset == pair[1].offset && pair[0].kind != pair[1].kind)
            || (file_type != 1
                && reader
                    .va(image, VirtualAddress::new(section.address), section.size)
                    .ok()
                    != Some(section.offset))
        {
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
            continue;
        }
        for (i, marker) in group.iter().enumerate() {
            let stop = group.get(i + 1).map_or(end, |next| next.offset);
            if stop > marker.offset {
                mappings.push(ArmMapping {
                    range: FileRange {
                        offset: marker.offset,
                        len: stop.get() - marker.offset.get(),
                    },
                    kind: marker.kind,
                });
            }
        }
    }
    mappings
}
