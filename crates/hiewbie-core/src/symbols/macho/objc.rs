//! Checked names from linked 64-bit Objective-C 2 metadata.
//!
//! References: Apple's objc4 runtime class metadata and method_list_t layout.
//! A selector reference is a data label. Message sends remain runtime dispatch.

use std::collections::BTreeMap;

use crate::formats::{
    BinaryFormat, Endian, Executable, PointerRelocation, RelocatedValue, StructureStatus,
    VirtualAddress,
};
use crate::{ByteSource, Document, FileOffset};

use super::MachReferenceLoad;
use crate::formats::macho::dyld::Kind;

const MAX_SLOTS: u64 = 8192;
const MAX_METHODS: u32 = 4096;
const MAX_METADATA: usize = 512 * 1024;
const MAX_FIXUP_BYTES: usize = 512 * 1024;
const MAX_NAME: usize = 256;

pub(crate) fn names<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
) -> BTreeMap<FileOffset, String> {
    let mut names = BTreeMap::new();
    if image.format != BinaryFormat::MachO64
        || image.endian != Endian::Little
        || image.regions.len() > 64
    {
        return names;
    }
    let sections = image.macho_sections();
    if !sections.iter().any(|section| relevant(&section.name)) {
        return names;
    }
    let chains = image
        .mach_o_dyld
        .payloads
        .iter()
        .any(|payload| payload.kind == Kind::Chains);
    let fixups = if chains {
        let Some(fixups) = chained_fixups(document, image) else {
            return names;
        };
        fixups
    } else {
        Vec::new()
    };
    let mut reader = Objc {
        document,
        image,
        fixups: &fixups,
        chains,
        budget: MAX_METADATA,
    };
    let mut count = 0u64;
    for section in sections.iter().filter(|section| relevant(&section.name)) {
        let Some(record) = image.records.get(section.record) else {
            continue;
        };
        let Some(range) = record
            .target
            .filter(|range| record.status == StructureStatus::Interpreted && range.len % 8 == 0)
        else {
            continue;
        };
        count += range.len / 8;
        if count > MAX_SLOTS {
            break;
        }
        for displacement in (0..range.len).step_by(8) {
            let Some(slot) = section.address.checked_add(displacement) else {
                break;
            };
            let Some(value) = reader.pointer(slot) else {
                continue;
            };
            match section.name.as_str() {
                "__objc_classlist" => reader.class(value, &mut names),
                "__objc_catlist" => reader.category(value, &mut names),
                "__objc_selrefs" => {
                    if let Some((offset, selector)) = reader
                        .offset(slot, 8)
                        .zip(reader.string(value, "__objc_methname"))
                    {
                        names
                            .entry(offset)
                            .or_insert_with(|| format!("selector {selector}"));
                    }
                }
                _ => {}
            }
        }
    }
    names
}

fn chained_fixups<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
) -> Option<Vec<PointerRelocation>> {
    let mut budget = MAX_FIXUP_BYTES;
    let mut load = MachReferenceLoad::new(image);
    for _ in 0..256 {
        if let Some((mut pointers, _)) = load.step(document, image, &mut budget).ok()? {
            pointers.sort_by_key(|fixup| fixup.source.offset);
            return Some(pointers);
        }
        if budget == 0 {
            break;
        }
    }
    None
}

fn relevant(name: &str) -> bool {
    matches!(
        name,
        "__objc_classlist" | "__objc_catlist" | "__objc_selrefs"
    )
}

struct Objc<'a, S: ByteSource> {
    document: &'a mut Document<S>,
    image: &'a Executable,
    fixups: &'a [PointerRelocation],
    chains: bool,
    budget: usize,
}

impl<S: ByteSource> Objc<'_, S> {
    fn offset(&self, address: u64, length: usize) -> Option<FileOffset> {
        let start = self.image.va_to_file(VirtualAddress::new(address)).ok()?;
        let end = self
            .image
            .va_to_file(VirtualAddress::new(
                address.checked_add(length.checked_sub(1)? as u64)?,
            ))
            .ok()?;
        (end.get().checked_sub(start.get())? == length as u64 - 1).then_some(start)
    }

    fn read<const N: usize>(&mut self, address: u64) -> Option<(FileOffset, [u8; N])> {
        self.budget = self.budget.checked_sub(N)?;
        let offset = self.offset(address, N)?;
        let mut bytes = [0; N];
        (self.document.read_at(offset, &mut bytes).ok()? == N).then_some((offset, bytes))
    }

    fn pointer(&mut self, address: u64) -> Option<u64> {
        let (offset, bytes) = self.read::<8>(address)?;
        if let Ok(index) = self
            .fixups
            .binary_search_by_key(&offset, |fixup| fixup.source.offset)
        {
            let fixup = self.fixups[index];
            if fixup.source.len != 8 {
                return None;
            }
            match fixup.value {
                RelocatedValue::Preferred(address)
                | RelocatedValue::AuthenticatedPreferred(address) => return Some(address.get()),
                RelocatedValue::Stored => {}
                _ => return None,
            }
        } else if self.chains {
            return None;
        }
        let address = u64::from_le_bytes(bytes);
        (address != 0).then_some(address)
    }

    fn ro(&mut self, class: u64) -> Option<u64> {
        Some(self.pointer(class.checked_add(32)?)? & !7)
    }

    fn class_name(&mut self, ro: u64) -> Option<String> {
        let name = self.pointer(ro.checked_add(24)?)?;
        self.string(name, "__objc_classname")
    }

    fn string(&mut self, address: u64, section_name: &str) -> Option<String> {
        let mut ranges = self
            .image
            .macho_sections()
            .iter()
            .filter(|section| section.name == section_name)
            .filter_map(|section| {
                let relative = address.checked_sub(section.address)?;
                let record = self.image.records.get(section.record)?;
                let range = record.target.filter(|range| {
                    record.status == StructureStatus::Interpreted && relative < range.len
                })?;
                Some((relative, range))
            });
        let (relative, range) = ranges.next()?;
        if ranges.next().is_some() {
            return None;
        }
        let count = usize::try_from((range.len - relative).min(MAX_NAME as u64)).ok()?;
        self.budget = self.budget.checked_sub(count)?;
        let offset = FileOffset::new(range.offset.get().checked_add(relative)?);
        if self.offset(address, count)? != offset {
            return None;
        }
        let mut bytes = [0; MAX_NAME];
        let actual = self.document.read_at(offset, &mut bytes[..count]).ok()?;
        let end = bytes.get(..actual)?.iter().position(|byte| *byte == 0)?;
        let text = std::str::from_utf8(&bytes[..end]).ok()?;
        (!text.is_empty()
            && !text
                .chars()
                .any(|ch| ch.is_control() || matches!(ch, '[' | ']')))
        .then(|| text.to_owned())
    }

    fn class(&mut self, address: u64, names: &mut BTreeMap<FileOffset, String>) {
        let Some(ro) = self.ro(address) else { return };
        let Some(class) = self.class_name(ro) else {
            return;
        };
        if let Some(offset) = self.offset(address, 40) {
            names
                .entry(offset)
                .or_insert_with(|| format!("class {class}"));
        }
        self.methods(ro.checked_add(32), '-', &class, names);
        let meta = self
            .pointer(address)
            .filter(|meta| *meta != address)
            .and_then(|meta| self.ro(meta));
        self.methods(meta.and_then(|ro| ro.checked_add(32)), '+', &class, names);
    }

    fn category(&mut self, address: u64, names: &mut BTreeMap<FileOffset, String>) {
        let Some(category) = self
            .pointer(address)
            .and_then(|at| self.string(at, "__objc_classname"))
        else {
            return;
        };
        let Some(class) = address
            .checked_add(8)
            .and_then(|at| self.pointer(at))
            .and_then(|class| self.ro(class))
            .and_then(|ro| self.class_name(ro))
        else {
            return;
        };
        let full = format!("{class}({category})");
        self.methods(address.checked_add(16), '-', &full, names);
        self.methods(address.checked_add(24), '+', &full, names);
    }

    fn methods(
        &mut self,
        list_slot: Option<u64>,
        sign: char,
        class: &str,
        names: &mut BTreeMap<FileOffset, String>,
    ) {
        let Some(list) = list_slot.and_then(|slot| self.pointer(slot)) else {
            return;
        };
        let Some((_, [a, b, c, d, e, f, g, h])) = self.read::<8>(list) else {
            return;
        };
        let flags = u32::from_le_bytes([a, b, c, d]);
        let count = u32::from_le_bytes([e, f, g, h]);
        let relative = flags & 0x8000_0000 != 0;
        let direct = flags & 0x4000_0000 != 0;
        let width = if relative { 12 } else { 24 };
        if flags & 0x3fff_fffc != width || count > MAX_METHODS || (!relative && direct) {
            return;
        }
        let Some(first) = list.checked_add(8) else {
            return;
        };
        if count != 0 && self.offset(first, (count * width) as usize).is_none() {
            return;
        }
        for index in 0..count {
            let Some(at) = first.checked_add(u64::from(index * width)) else {
                break;
            };
            let Some((selector, implementation)) = self.method(at, relative, direct) else {
                continue;
            };
            let Some(selector) = self.string(selector, "__objc_methname") else {
                continue;
            };
            let Some(offset) = self.offset(implementation, 1) else {
                continue;
            };
            if self
                .image
                .regions
                .iter()
                .any(|region| region.executable && region.file.contains(offset))
            {
                names
                    .entry(offset)
                    .or_insert_with(|| format!("{sign}[{class} {selector}]"));
            }
        }
    }

    fn method(&mut self, address: u64, relative: bool, direct: bool) -> Option<(u64, u64)> {
        if !relative {
            return Some((
                self.pointer(address)?,
                self.pointer(address.checked_add(16)?)?,
            ));
        }
        let (_, [a, b, c, d, _, _, _, _, i, j, k, l]) = self.read::<12>(address)?;
        let selector = address.checked_add_signed(i64::from(i32::from_le_bytes([a, b, c, d])))?;
        let selector = if direct {
            selector
        } else {
            self.pointer(selector)?
        };
        let implementation = address
            .checked_add(8)?
            .checked_add_signed(i64::from(i32::from_le_bytes([i, j, k, l])))?;
        Some((selector, implementation))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::{FileRange, MachOSection, StructureKind, StructureRecord};
    use crate::{MemorySource, formats, macho_names};

    #[test]
    fn class_and_selector_records_name_only_checked_file_locations() {
        let mut bytes = macho_names::program();
        let addr = |offset: usize| macho_names::BASE + offset as u64;
        let mut pointer = |field: usize, target: usize| {
            bytes[field..field + 8].copy_from_slice(&addr(target).to_le_bytes());
        };
        for (field, target) in [
            (0x1040, 0x1050),
            (0x1050, 0x1080),
            (0x1070, 0x10b0),
            (0x10a0, 0x10e0),
            (0x10c8, 0x11b0),
            (0x10d0, 0x1130),
            (0x10f8, 0x11b0),
            (0x1100, 0x1150),
            (0x1168, 0x11a0),
            (0x1138, 0x11a0),
            (0x1148, macho_names::ALPHA),
        ] {
            pointer(field, target);
        }
        bytes[0x11a0..0x11ae].copy_from_slice(b"move:\0version\0");
        bytes[0x11b0..0x11b5].copy_from_slice(b"Grid\0");
        for (field, word) in [
            (0x1130, 24u32),
            (0x1134, 1),
            (0x1150, 0xc000_000c),
            (0x1154, 1),
        ] {
            bytes[field..field + 4].copy_from_slice(&word.to_le_bytes());
        }
        for (field, target) in [(0x1158, 0x11a6), (0x1160, macho_names::LONG)] {
            bytes[field..field + 4].copy_from_slice(&(target as i32 - field as i32).to_le_bytes());
        }
        let mut document = Document::new(MemorySource::new(bytes));
        let mut image = formats::inspect(&mut document, None).unwrap().unwrap();
        for (name, offset, len) in [
            ("__objc_classlist", 0x1040, 8),
            ("__objc_selrefs", 0x1168, 8),
            ("__objc_methname", 0x11a0, 14),
            ("__objc_classname", 0x11b0, 5),
        ] {
            let range = FileRange {
                offset: FileOffset::new(offset as u64),
                len,
            };
            image.macho_sections.push(MachOSection {
                segment: "__DATA".to_owned(),
                name: name.to_owned(),
                address: addr(offset),
                size: len,
                offset: offset as u32,
                alignment: 0,
                flags: 0,
                record: image.records.len(),
            });
            image.records.push(StructureRecord {
                name: name.to_owned(),
                kind: StructureKind::Section,
                record: range,
                target: Some(range),
                status: StructureStatus::Interpreted,
                detail: String::new(),
            });
        }
        let names = names(&mut document, &image);
        assert_eq!(
            names
                .get(&FileOffset::new(macho_names::ALPHA as u64))
                .map(String::as_str),
            Some("-[Grid move:]")
        );
        assert_eq!(
            names
                .get(&FileOffset::new(macho_names::LONG as u64))
                .map(String::as_str),
            Some("+[Grid version]")
        );
        assert_eq!(
            names.get(&FileOffset::new(0x1168)).map(String::as_str),
            Some("selector move:")
        );
        assert!(!names.contains_key(&FileOffset::new(0x11a0)));
    }
}
