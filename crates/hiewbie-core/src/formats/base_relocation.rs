//! Shared decoding of PE and TE base relocation type values.

use std::ops::Range;

use super::{AddressError, BinaryFormat, Executable, FileRange, Machine, RelocatedValue};

/// Loader write spans in the image's RVA domain, including unbacked bytes.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct BaseRelocations {
    writes: Vec<Range<u64>>,
    pub(super) incomplete: bool,
}

impl Executable {
    pub(crate) fn is_arm_coff_image(&self) -> bool {
        matches!(self.format, BinaryFormat::Pe32 | BinaryFormat::Te32)
            && matches!(self.machine, Machine::Arm | Machine::Thumb)
    }

    pub(crate) fn uses_coff_base_relocations(&self) -> bool {
        matches!(
            self.format,
            BinaryFormat::Pe32 | BinaryFormat::Pe64 | BinaryFormat::Te32 | BinaryFormat::Te64
        )
    }

    pub(crate) fn base_relocations_available(&self) -> bool {
        !self.base_relocations.incomplete
    }

    pub(crate) fn base_relocation_overlaps(&self, source: FileRange) -> Result<bool, AddressError> {
        Ok(intersects(
            &self.base_relocations.writes,
            self.base_relocation_rva(source)?,
        ))
    }

    pub(crate) fn pe_relocations_stripped(&self) -> bool {
        matches!(self.format, BinaryFormat::Pe32 | BinaryFormat::Pe64)
            && self
                .fields
                .iter()
                .any(|field| field.name == "COFF.Characteristics" && field.value & 1 != 0)
    }

    pub(crate) fn has_base_relocation_writes(&self) -> bool {
        !self.base_relocations.writes.is_empty()
    }

    pub(crate) fn checked_coff_pointer(&self, source: FileRange) -> Option<RelocatedValue> {
        let index = self
            .pointer_relocations
            .partition_point(|entry| entry.source.offset < source.offset);
        self.pointer_relocations
            .get(index)
            .filter(|entry| entry.source == source)
            .map(|entry| entry.value)
    }

    fn base_relocation_rva(&self, source: FileRange) -> Result<Range<u64>, AddressError> {
        let rva = self
            .file_to_va(source.offset)?
            .get()
            .checked_sub(self.image_base.ok_or(AddressError::NoImageBase)?.get())
            .ok_or(AddressError::OutsideSection)?;
        Ok(rva..rva.checked_add(source.len).ok_or(AddressError::Overflow)?)
    }
}

fn intersects(writes: &[Range<u64>], range: Range<u64>) -> bool {
    let index = writes.partition_point(|entry| entry.end <= range.start);
    writes
        .get(index)
        .is_some_and(|entry| entry.start < range.end)
}

pub(super) fn finish_relocations(image: &mut Executable) {
    if !image.uses_coff_base_relocations() {
        return;
    }
    if image.pe_relocations_stripped() && image.has_base_relocation_writes() {
        image.base_relocations.incomplete = true;
    }
    if image.base_relocations.incomplete {
        image.pointer_relocations.clear();
        image.pointer_relocations_incomplete = true;
        return;
    }
    let mut writes = std::mem::take(&mut image.base_relocations.writes);
    writes.sort_unstable_by_key(|range| (range.start, range.end));
    let mut disjoint = Vec::new();
    let mut conflicts = Vec::new();
    let mut index = 0;
    while let Some(first) = writes.get(index) {
        let start = index;
        let mut group = first.clone();
        index += 1;
        while let Some(next) = writes.get(index).filter(|next| next.start < group.end) {
            group.end = group.end.max(next.end);
            index += 1;
        }
        if index - start > 1 {
            conflicts.push(group.clone());
        }
        disjoint.push(group);
    }
    image.base_relocations.writes = disjoint;
    let mut pointers = std::mem::take(&mut image.pointer_relocations);
    let count = pointers.len();
    pointers.retain(|entry| {
        image
            .base_relocation_rva(entry.source)
            .is_ok_and(|rva| !intersects(&conflicts, rva))
    });
    image.pointer_relocations_incomplete |= count != pointers.len();
    image.pointer_relocations = pointers;
}

pub(super) fn relocation_type(raw_machine: u16, kind: u16) -> (&'static str, Option<u64>) {
    match kind {
        0 => ("ABSOLUTE padding", Some(0)),
        1 => ("HIGH", Some(2)),
        2 => ("LOW", Some(2)),
        3 => ("HIGHLOW", Some(4)),
        4 => ("HIGHADJ", Some(2)),
        5 if matches!(raw_machine, 0x1c0 | 0x1c2 | 0x1c4) => ("ARM_MOV32", Some(8)),
        7 if matches!(raw_machine, 0x1c2 | 0x1c4) => ("THUMB_MOV32", Some(8)),
        10 => ("DIR64", Some(8)),
        _ => ("unsupported relocation type for this machine", None),
    }
}

/// Only a full-width scalar can supply a preferred pointer value.
pub(super) fn pointer_relocation(
    image: &mut Executable,
    kind: u16,
    rva: u64,
    width: Option<u64>,
    record: FileRange,
    source: Option<FileRange>,
) {
    if image.uses_coff_base_relocations() && width != Some(0) {
        if let Some(end) = width
            .and_then(|width| rva.checked_add(width))
            .filter(|end| *end <= 1_u64 << 32)
        {
            image.base_relocations.writes.push(rva..end);
        } else {
            image.base_relocations.incomplete = true;
        }
    }
    if matches!((image.bitness, kind), (32, 3) | (64, 10))
        && let Some(source) = source
    {
        image.pointer_relocations.push(super::PointerRelocation {
            source,
            record,
            value: super::RelocatedValue::Stored,
        });
    }
}
