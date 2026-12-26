//! Derived physical and virtual ranges for one checked image.

use std::fmt;

use super::{
    AddressError, BinaryFormat, Executable, FileRange, FormatError, ImageSignature, VirtualAddress,
};
use crate::FileOffset;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileRangeKind {
    Backed,
    Overlap,
    Padding,
    Overlay,
    PeMetadata,
    PeOverlay,
    DeclaredFileData,
    UnclaimedTail,
    UniversalDirectory,
    UniversalGap,
    UniversalTail,
    OutsideLoadMap,
}

impl fmt::Display for FileRangeKind {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Backed => "Load-backed bytes",
            Self::Overlap => "Overlapping file ranges",
            Self::Padding => "Stored padding",
            Self::Overlay => "DOS overlay",
            Self::PeMetadata => "PE file metadata",
            Self::PeOverlay => "PE overlay (unclaimed)",
            Self::DeclaredFileData => "Declared file data outside load map",
            Self::UnclaimedTail => "Unclaimed image tail",
            Self::UniversalDirectory => "Universal Mach-O directory",
            Self::UniversalGap => "Universal Mach-O member gap",
            Self::UniversalTail => "Unclaimed universal Mach-O tail",
            Self::OutsideLoadMap => "Outside load map",
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageRange {
    File {
        range: FileRange,
        kind: FileRangeKind,
    },
    ZeroFill {
        address: VirtualAddress,
        len: u64,
        region_index: usize,
    },
    DosAllocation {
        load_offset: u64,
        len: u64,
    },
    NetWareUninitializedData {
        data_offset: u64,
        len: u64,
    },
}

impl fmt::Display for ImageRange {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File { range, kind } => {
                write!(
                    out,
                    "FO {:016X}+{:X}  {kind}",
                    range.offset.get(),
                    range.len
                )
            }
            Self::ZeroFill {
                address,
                len,
                region_index,
            } => write!(
                out,
                "VA {:016X}+{len:X}  Zero-fill in region {region_index} (no file bytes)",
                address.get()
            ),
            Self::DosAllocation { load_offset, len } => write!(
                out,
                "DOS load +{load_offset:04X}+{len:X}  Minimum allocation (no file bytes)"
            ),
            Self::NetWareUninitializedData { data_offset, len } => write!(
                out,
                "NetWare data +{data_offset:08X}+{len:X}  Uninitialized (no file bytes)"
            ),
        }
    }
}

#[derive(Debug)]
pub struct FileLayout {
    generation: u64,
    slice: FileRange,
    selected_slice: Option<usize>,
    format: BinaryFormat,
    inventory_incomplete: bool,
    ranges: Vec<ImageRange>,
}

impl FileLayout {
    pub fn ranges(&self) -> &[ImageRange] {
        &self.ranges
    }

    /// The longest run of bytes behind the image that no table claims. The
    /// certificates of a PE image are not part of it.
    #[must_use]
    pub fn overlay(&self) -> Option<FileRange> {
        self.ranges
            .iter()
            .filter_map(|range| match range {
                ImageRange::File {
                    range,
                    kind:
                        FileRangeKind::Overlay
                        | FileRangeKind::PeOverlay
                        | FileRangeKind::UnclaimedTail
                        | FileRangeKind::UniversalTail,
                } => Some(*range),
                _ => None,
            })
            .max_by_key(|range| range.len)
    }

    pub fn inventory_incomplete(&self) -> bool {
        self.inventory_incomplete
    }

    pub fn is_current(&self, image: &Executable) -> bool {
        self.generation != u64::MAX
            && self.generation == image.generation
            && self.slice == image.slice
            && self.selected_slice == image.selected_slice
            && self.format == image.format
    }

    pub fn file_range(&self, index: usize) -> Result<FileRange, AddressError> {
        match self.ranges.get(index) {
            Some(ImageRange::File { range, .. }) => Ok(*range),
            Some(ImageRange::ZeroFill { .. }) => Err(AddressError::ZeroFill),
            Some(
                ImageRange::DosAllocation { .. } | ImageRange::NetWareUninitializedData { .. },
            ) => Err(AddressError::NoFileBytes),
            None => Err(AddressError::Unmapped),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SpanClass {
    Backed,
    Padding,
    DosOverlay,
    PeMetadata,
    DeclaredFileData,
    IndependentFileData,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct FileInventory {
    ranges: Vec<(FileRange, SpanClass)>,
    virtual_only: Option<ImageRange>,
    pub(super) incomplete: bool,
}

impl FileInventory {
    pub(super) fn claim(&mut self, range: Result<FileRange, FormatError>) {
        self.add(range, SpanClass::DeclaredFileData);
    }

    pub(super) fn claim_independent(&mut self, range: Result<FileRange, FormatError>) {
        self.add(range, SpanClass::IndependentFileData);
    }

    pub(super) fn dos_allocation(&mut self, load_offset: u64, len: u64) {
        self.virtual_only = Some(ImageRange::DosAllocation { load_offset, len });
    }

    pub(super) fn netware_bss(&mut self, data_offset: u64, len: u64) {
        self.virtual_only = Some(ImageRange::NetWareUninitializedData { data_offset, len });
    }

    fn add(&mut self, range: Result<FileRange, FormatError>, class: SpanClass) {
        const MAX_CLAIMS: usize = super::MAX_FORMAT_ENTRIES * 4;
        match range {
            Ok(range) if range.len == 0 => {}
            Ok(range) if self.ranges.len() < MAX_CLAIMS => self.ranges.push((range, class)),
            _ => self.incomplete = true,
        }
    }
}

impl Executable {
    /// Partition the selected slice by storage coverage. Virtual-only
    /// declarations follow the physical rows in their original region order.
    /// Universal container rows follow the selected image rows and describe
    /// only storage outside declared members.
    /// Work and storage scale with parsed regions and file-only metadata,
    /// regardless of file size.
    pub fn file_layout(&self) -> Result<FileLayout, AddressError> {
        let start = self.slice.offset.get();
        let end = self.slice.end()?.get();
        let is_pe = matches!(self.format, BinaryFormat::Pe32 | BinaryFormat::Pe64);
        let inventory = &self.file_inventory;
        let has_inventory = !inventory.ranges.is_empty();
        let has_unclaimed_tail = (is_pe || has_inventory) && !inventory.incomplete;
        let mut stored_end = start;
        let mut events = Vec::new();
        let mut zero_fill = Vec::new();
        let mut add_span = |offset: u64, len: u64, class: SpanClass| {
            if len != 0 {
                let stop = offset.checked_add(len).ok_or(AddressError::Overflow)?;
                if offset < start || stop > end {
                    return Err(AddressError::OutsideSection);
                }
                events.push((offset, class as usize, 1));
                events.push((stop, class as usize, -1));
            }
            Ok(())
        };
        for (region_index, region) in self.regions.iter().enumerate() {
            let offset = region.file.offset.get();
            let stored = region.file.len.min(region.memory_size);
            if (is_pe || has_inventory) && region.file.len != 0 {
                stored_end = stored_end.max(region.file.end()?.get());
            }
            add_span(offset, stored, SpanClass::Backed)?;
            if stored < region.file.len {
                let padding = offset.checked_add(stored).ok_or(AddressError::Overflow)?;
                add_span(padding, region.file.len - stored, SpanClass::Padding)?;
            }
            if stored < region.memory_size {
                region
                    .address
                    .get()
                    .checked_add(region.memory_size)
                    .ok_or(AddressError::Overflow)?;
                zero_fill.push(ImageRange::ZeroFill {
                    address: VirtualAddress::new(region.address.get() + stored),
                    len: region.memory_size - stored,
                    region_index,
                });
            }
        }
        if let Some(overlay) = self.dos.and_then(|dos| dos.overlay) {
            add_span(overlay.offset.get(), overlay.len, SpanClass::DosOverlay)?;
        }
        if is_pe {
            let certificates = match self.signature {
                Some(ImageSignature::Pe { certificates, .. }) => certificates,
                _ => None,
            };
            for range in self.pe_file_metadata.iter().copied().chain(certificates) {
                add_span(range.offset.get(), range.len, SpanClass::PeMetadata)?;
            }
        }
        for &(range, class) in &inventory.ranges {
            stored_end = stored_end.max(range.end()?.get());
            add_span(range.offset.get(), range.len, class)?;
        }
        events.sort_unstable_by_key(|event| event.0);
        let mut ranges: Vec<ImageRange> = Vec::new();
        let mut active = [0i64; 6];
        let mut position = start;
        let mut merge_previous = false;
        // The zero-delta sentinel flushes any raw bytes after the last region.
        for (at, class, delta) in events.into_iter().chain([(end, 0, 0)]) {
            if at > position {
                let kind = match active {
                    [backed, padding, overlay, metadata, _, independent]
                        if backed + padding + overlay + independent > 1
                            || metadata > 0 && backed + padding + overlay + independent != 0 =>
                    {
                        FileRangeKind::Overlap
                    }
                    [1, _, _, _, _, _] => FileRangeKind::Backed,
                    [_, 1, _, _, _, _] => FileRangeKind::Padding,
                    [_, _, 1, _, _, _] => FileRangeKind::Overlay,
                    [_, _, _, metadata, _, _] if metadata > 0 => FileRangeKind::PeMetadata,
                    [_, _, _, _, declared, independent] if declared + independent > 0 => {
                        FileRangeKind::DeclaredFileData
                    }
                    _ if has_unclaimed_tail && is_pe && position >= stored_end => {
                        FileRangeKind::PeOverlay
                    }
                    _ if has_unclaimed_tail && position >= stored_end => {
                        FileRangeKind::UnclaimedTail
                    }
                    _ => FileRangeKind::OutsideLoadMap,
                };
                if merge_previous
                    && let Some(ImageRange::File {
                        range,
                        kind: previous,
                    }) = ranges.last_mut()
                    && *previous == kind
                {
                    range.len = at - range.offset.get();
                } else {
                    ranges.push(ImageRange::File {
                        range: FileRange {
                            offset: FileOffset::new(position),
                            len: at - position,
                        },
                        kind,
                    });
                }
                position = at;
                merge_previous = true;
            }
            // Metadata can lie inside storage already described by a region.
            // Only keep the extra boundary if it changes the visible kind.
            merge_previous &= class == SpanClass::DeclaredFileData as usize;
            active[class] += delta;
        }
        ranges.extend(zero_fill);
        ranges.extend(inventory.virtual_only);
        self.append_universal_ranges(&mut ranges)?;
        Ok(FileLayout {
            generation: self.generation,
            slice: self.slice,
            selected_slice: self.selected_slice,
            format: self.format,
            inventory_incomplete: inventory.incomplete,
            ranges,
        })
    }

    fn append_universal_ranges(&self, ranges: &mut Vec<ImageRange>) -> Result<(), AddressError> {
        let Some(container) = self.fat_container else {
            return Ok(());
        };
        let end = container.file.end()?;
        let mut position = container.directory.end()?;
        ranges.push(ImageRange::File {
            range: container.directory,
            kind: FileRangeKind::UniversalDirectory,
        });
        // Directory order determines member selection. Physical order
        // determines which bytes belong to the gaps.
        let mut members: Vec<_> = self.slices.iter().map(|member| member.file).collect();
        members.sort_unstable_by_key(|member| member.offset);
        for member in members {
            let member_end = member.end()?;
            if member.offset < position || member_end > end {
                return Err(AddressError::Unmapped);
            }
            if member.offset > position {
                ranges.push(ImageRange::File {
                    range: FileRange {
                        offset: position,
                        len: member.offset.get() - position.get(),
                    },
                    kind: FileRangeKind::UniversalGap,
                });
            }
            position = member_end;
        }
        if position < end {
            ranges.push(ImageRange::File {
                range: FileRange {
                    offset: position,
                    len: end.get() - position.get(),
                },
                kind: FileRangeKind::UniversalTail,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::{Endian, Machine, Region};

    fn span(start: u64, len: u64) -> FileRange {
        FileRange {
            offset: FileOffset::new(start),
            len,
        }
    }

    fn region(file: FileRange, address: u64, memory_size: u64) -> Region {
        Region {
            name: String::new(),
            file,
            address: VirtualAddress::new(address),
            memory_size,
            readable: true,
            writable: false,
            executable: false,
            header: span(0, 0),
        }
    }

    #[test]
    fn layout_partitions_a_large_slice_and_keeps_zero_fill_in_the_va_domain() {
        let base = 0x1_0000_0000;
        let length = 0x2_0000_0000;
        let mut image = Executable::new(
            3,
            BinaryFormat::MachO64,
            Machine::Aarch64,
            Endian::Little,
            64,
            span(base, length),
        );
        image.selected_slice = Some(2);
        image.regions = vec![
            region(span(base + 0x10, 0x20), 0x1000, 0x18),
            region(span(base + 0x18, 8), 0x2000, 0x10),
        ];
        let layout = image.file_layout().unwrap();
        let file_rows = [
            (0, 0x10, FileRangeKind::OutsideLoadMap),
            (0x10, 8, FileRangeKind::Backed),
            (0x18, 8, FileRangeKind::Overlap),
            (0x20, 8, FileRangeKind::Backed),
            (0x28, 8, FileRangeKind::Padding),
            (0x30, length - 0x30, FileRangeKind::OutsideLoadMap),
        ];
        for (index, (start, len, kind)) in file_rows.into_iter().enumerate() {
            let range = span(base + start, len);
            assert_eq!(layout.ranges()[index], ImageRange::File { range, kind });
            assert_eq!(layout.file_range(index), Ok(range));
        }
        assert_eq!(
            layout.ranges()[6],
            ImageRange::ZeroFill {
                address: VirtualAddress::new(0x2008),
                len: 8,
                region_index: 1
            }
        );
        assert_eq!(layout.file_range(6), Err(AddressError::ZeroFill));
        assert_eq!(layout.ranges().len(), 7);
        assert!(layout.is_current(&image));
        image.selected_slice = Some(1);
        assert!(!layout.is_current(&image));
        image.selected_slice = Some(2);
        image.generation += 1;
        assert!(!layout.is_current(&image));
    }

    #[test]
    fn layout_refuses_overflow_and_ranges_outside_the_selected_member() {
        let mut image = Executable::new(
            0,
            BinaryFormat::Elf64,
            Machine::X86_64,
            Endian::Big,
            64,
            span(40, 4),
        );
        image.regions.push(region(span(43, 2), 0x1000, 2));
        assert_eq!(
            image.file_layout().unwrap_err(),
            AddressError::OutsideSection
        );
        image.regions[0] = region(span(43, 1), u64::MAX - 1, 4);
        assert_eq!(image.file_layout().unwrap_err(), AddressError::Overflow);
    }
}
