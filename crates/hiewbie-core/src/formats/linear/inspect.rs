//! The tolerant reading of an LE or LX header that strict parsing refused
//! (UX register HDR-05, #1037).

use super::super::{
    DosStub, Endian, Executable, FormatError, HeaderInspection, MAX_FORMAT_ENTRIES, Machine,
    Reader, image,
};
use super::{HEADER_FIELDS, HEADER_SIZE, Layout, OBJECT_SIZE, le_page_value};
use crate::{ByteSource, FileOffset};

/// An object table row's double words.
const OBJECT_FIELDS: [(&str, u64, usize); 6] = [
    ("VirtualSize", 0, 4),
    ("RelocationBase", 4, 4),
    ("Flags", 8, 4),
    ("PageIndex", 12, 4),
    ("PageCount", 16, 4),
    ("Reserved", 20, 4),
];

/// The object flag of code.
const EXECUTABLE: u64 = 4;

/// The largest page that strict parsing accepts.
const MAX_PAGE_SIZE: u64 = 0x1_0000;

/// Read the LE or LX header at `offset` and its object table as the file
/// stores them, after strict parsing refused the image with `problem` (UX
/// register HDR-05). Each stored value is checked on its own; a byte past
/// the end of the file stays unknown.
pub(in crate::formats) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
    offset: u64,
    layout: Layout,
    problem: &str,
) -> Result<Executable, FormatError> {
    let mut inspection = HeaderInspection::new(problem);
    let pointer = reader.stored(0x3c, 4)?;
    inspection.add_in(
        "DOS.",
        0x3c,
        &pointer,
        &[("e_lfanew", 0, 4)],
        Endian::Little,
    );
    let bytes = reader.stored(offset, HEADER_SIZE)?;
    let fields: Vec<_> = HEADER_FIELDS
        .into_iter()
        .map(|(at, name, size)| (layout.field_name(name), at as u64, size))
        .collect();
    let header = Header {
        prefix: format!("{}.", layout.format()),
        offset,
        layout,
        stored: reader.slice.len,
    };
    inspection.add_in(&header.prefix, offset, &bytes, &fields, Endian::Little);
    header.check(&mut inspection);
    if let Some((start, count)) = header.object_table(&mut inspection) {
        header.objects(reader, &mut inspection, start, count)?;
    }
    header.check_page_map(&mut inspection);
    inspection.entry_problem = header.entry(reader, &mut inspection)?;
    let machine = match inspection.valid(&header.name("CPU")) {
        Some(value @ 5..) => Machine::Other(value as u32),
        _ => Machine::X86,
    };
    let mut result = image(
        reader,
        generation,
        layout.format(),
        machine,
        Endian::Little,
        32,
    );
    // OldHdr reads the DOS stub, which the dispatch found stored.
    let stub = reader.read::<28>(0)?;
    let newer = reader.range(offset, 2)?.offset;
    result.dos_stub = Some(DosStub::new(&stub, reader.slice.offset, newer));
    result.inspection = Some(Box::new(inspection));
    Ok(result)
}

/// Where the header is and what its values are checked against.
struct Header {
    /// `LE.` or `LX.`.
    prefix: String,
    offset: u64,
    layout: Layout,
    stored: u64,
}

impl Header {
    fn name(&self, field: &str) -> String {
        format!("{}{field}", self.prefix)
    }

    fn valid(&self, inspection: &HeaderInspection, field: &str) -> Option<u64> {
        inspection.valid(&self.name(field))
    }

    fn reject(&self, inspection: &mut HeaderInspection, field: &str, reason: &'static str) {
        inspection.reject(&self.name(field), reason);
    }

    /// The checks of strict parsing on the header's own values.
    fn check(&self, inspection: &mut HeaderInspection) {
        for field in ["ByteOrder", "WordOrder"] {
            if self
                .valid(inspection, field)
                .is_some_and(|order| order != 0)
            {
                self.reject(inspection, field, "is not little-endian");
            }
        }
        if self
            .valid(inspection, "Level")
            .is_some_and(|level| level != 0)
        {
            self.reject(inspection, "Level", "is not format level 0");
        }
        if self
            .valid(inspection, "PageSize")
            .is_some_and(|size| !size.is_power_of_two() || size > MAX_PAGE_SIZE)
        {
            self.reject(inspection, "PageSize", "is not a power of two up to 64 KiB");
        }
        match self.layout {
            Layout::Le => {
                if let (Some(last), Some(size)) = (
                    self.valid(inspection, "LastPageSize"),
                    self.valid(inspection, "PageSize"),
                ) && last > size
                {
                    self.reject(inspection, "LastPageSize", "exceeds the page size");
                }
            }
            Layout::Lx => {
                if self
                    .valid(inspection, "PageOffsetShift")
                    .is_some_and(|shift| shift > 31)
                {
                    self.reject(inspection, "PageOffsetShift", "exceeds 31");
                }
            }
        }
        if self
            .valid(inspection, "PhysicalPageCount")
            .is_some_and(|count| count > MAX_FORMAT_ENTRIES as u64)
        {
            self.reject(inspection, "PhysicalPageCount", "exceeds the page limit");
        }
    }

    /// Where the object table starts and how many rows to read, after
    /// checking the count, the table offset and the loader section.
    fn object_table(&self, inspection: &mut HeaderInspection) -> Option<(u64, u64)> {
        let count = self.valid(inspection, "ObjectCount")?;
        if count == 0 {
            return None;
        }
        let relative = self.valid(inspection, "ObjectTable")?;
        if relative < HEADER_SIZE as u64 {
            self.reject(inspection, "ObjectTable", "starts inside the header");
            return None;
        }
        let start = self.offset + relative;
        if let Some(size) = self.valid(inspection, "LoaderSize") {
            if count * OBJECT_SIZE > size {
                self.reject(inspection, "ObjectCount", "exceeds the loader section");
            } else if start + size > self.stored {
                self.reject(inspection, "LoaderSize", "ends past the end of the file");
            }
        }
        if count > MAX_FORMAT_ENTRIES as u64 {
            self.reject(inspection, "ObjectCount", "exceeds the object limit");
        }
        if start + count * OBJECT_SIZE > self.stored {
            self.reject(
                inspection,
                "ObjectCount",
                "the object table ends past the end of the file",
            );
        }
        Some((start, count.min(MAX_FORMAT_ENTRIES as u64)))
    }

    /// Read `count` object rows from `start` and check each one's extent and
    /// logical pages.
    fn objects<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        inspection: &mut HeaderInspection,
        start: u64,
        count: u64,
    ) -> Result<(), FormatError> {
        let page_size = self.valid(inspection, "PageSize");
        let mut claimed = vec![false; MAX_FORMAT_ENTRIES];
        for index in 0..count {
            let at = start + index * OBJECT_SIZE;
            let prefix = format!("Object[{index}].");
            let bytes = reader.stored(at, OBJECT_SIZE as usize)?;
            inspection.add_in(&prefix, at, &bytes, &OBJECT_FIELDS, Endian::Little);
            let name = |field: &str| format!("{prefix}{field}");
            let size = inspection.valid(&name("VirtualSize"));
            if let (Some(size), Some(address)) = (size, inspection.valid(&name("RelocationBase")))
                && address + size > 1 << 32
            {
                inspection.reject(&name("VirtualSize"), "the object ends past 4 GiB");
            }
            let pages = inspection.valid(&name("PageCount"));
            if let (Some(size), Some(pages), Some(page_size)) = (size, pages, page_size)
                && pages > size.div_ceil(page_size)
            {
                inspection.reject(&name("PageCount"), "exceeds the pages of the object's size");
            }
            let (Some(first), Some(pages @ 1..)) = (inspection.valid(&name("PageIndex")), pages)
            else {
                continue;
            };
            // Both are double words, so the end does not overflow.
            let end = first.saturating_sub(1) + pages;
            if first == 0 || end > MAX_FORMAT_ENTRIES as u64 {
                inspection.reject(&name("PageIndex"), "exceeds the page table limit");
                continue;
            }
            let claims = &mut claimed[first as usize - 1..end as usize];
            if claims.contains(&true) {
                inspection.reject(
                    &name("PageIndex"),
                    "overlaps the pages of an earlier object",
                );
                continue;
            }
            claims.fill(true);
        }
        Ok(())
    }

    /// The loader section ends where strict parsing expects it.
    fn loader_end(&self, inspection: &HeaderInspection) -> Option<u64> {
        Some(
            self.offset
                + self.valid(inspection, "ObjectTable")?
                + self.valid(inspection, "LoaderSize")?,
        )
    }

    /// The page map lies in the loader section, after the object table, and
    /// the data pages after the loader section.
    fn check_page_map(&self, inspection: &mut HeaderInspection) {
        let Some(loader_end) = self.loader_end(inspection) else {
            return;
        };
        if self
            .valid(inspection, "DataPages")
            .is_some_and(|data| data != 0 && data < loader_end)
        {
            self.reject(inspection, "DataPages", "starts inside the loader section");
        }
        // The logical pages that the valid object rows claim.
        let pages = (0..)
            .map_while(|index| {
                let name = |field: &str| format!("Object[{index}].{field}");
                inspection.field(&name("PageIndex"))?;
                Some(
                    inspection
                        .valid(&name("PageIndex"))
                        .zip(inspection.valid(&name("PageCount")))
                        .map_or(0, |(first, count)| {
                            if count == 0 {
                                0
                            } else {
                                first.saturating_sub(1) + count
                            }
                        }),
                )
            })
            .max()
            .unwrap_or(0);
        let (Some(map), Some(table), Some(count)) = (
            self.valid(inspection, "PageMap"),
            self.valid(inspection, "ObjectTable"),
            self.valid(inspection, "ObjectCount"),
        ) else {
            return;
        };
        let table_end = self.offset + table + count * OBJECT_SIZE;
        let map = self.offset + map;
        if pages != 0
            && (map < table_end || map + pages * self.layout.page_record_size() > loader_end)
        {
            self.reject(inspection, "PageMap", "lies outside the loader section");
        }
    }

    /// The entry point that EntryObject and EntryOffset name, in the stored
    /// bytes of a legal page of a code object.
    fn entry<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        inspection: &mut HeaderInspection,
    ) -> Result<Option<&'static str>, FormatError> {
        let (Some(object), Some(delta)) = (
            self.valid(inspection, "EntryObject"),
            self.valid(inspection, "EntryOffset"),
        ) else {
            return Ok(Some("The starting EIP is not stored or not valid"));
        };
        if object == 0 {
            return Ok(Some("The image declares no entry point"));
        }
        let name = |field: &str| format!("Object[{}].{field}", object - 1);
        if inspection.field(&name("Flags")).is_none() {
            return Ok(Some("The entry object is not in the stored object table"));
        }
        let (Some(size), Some(flags), Some(first), Some(pages)) = (
            inspection.valid(&name("VirtualSize")),
            inspection.valid(&name("Flags")),
            inspection.valid(&name("PageIndex")),
            inspection.valid(&name("PageCount")),
        ) else {
            return Ok(Some(
                "The object that holds the entry is not stored or not valid",
            ));
        };
        if flags & EXECUTABLE == 0 {
            return Ok(Some("The object that holds the entry is not code"));
        }
        if delta >= size {
            return Ok(Some("The entry is past the end of its object"));
        }
        let (Some(page_size), Some(map), Some(data)) = (
            self.valid(inspection, "PageSize"),
            self.valid(inspection, "PageMap"),
            self.valid(inspection, "DataPages"),
        ) else {
            return Ok(Some(
                "The page size, page map or data pages are not stored or not valid",
            ));
        };
        let page = delta / page_size;
        if page >= pages {
            return Ok(Some("The entry is past the pages of its object"));
        }
        // A valid row with pages has a first page of 1 or more.
        let number = first - 1 + page;
        let record = self.layout.page_record_size();
        let row: Option<Vec<u8>> = reader
            .stored(self.offset + map + number * record, record as usize)?
            .into_iter()
            .collect();
        let Some(row) = row else {
            return Ok(Some("The page map row of the entry is not stored"));
        };
        let (file, len) = match self.layout {
            Layout::Le => {
                if row[3] != 0 {
                    return Ok(Some("The page that holds the entry has no file data"));
                }
                let (Some(count), Some(last)) = (
                    self.valid(inspection, "PhysicalPageCount"),
                    self.valid(inspection, "LastPageSize"),
                ) else {
                    return Ok(Some("The page count or the last page size is not valid"));
                };
                let index = le_page_value([row[0], row[1], row[2], row[3]]);
                if !(1..=count).contains(&index) {
                    return Ok(Some("The page map names no page for the entry"));
                }
                let len = if index == count && last != 0 {
                    last
                } else {
                    page_size
                };
                // At most 2^24 pages of 64 KiB after a double word.
                (data + (index - 1) * page_size, len)
            }
            Layout::Lx => {
                if u16::from_le_bytes([row[6], row[7]]) != 0 {
                    return Ok(Some("The page that holds the entry has no file data"));
                }
                let Some(shift) = self.valid(inspection, "PageOffsetShift") else {
                    return Ok(Some("The page offset shift is not stored or not valid"));
                };
                let offset = u64::from(u32::from_le_bytes([row[0], row[1], row[2], row[3]]));
                // A double word shifted by at most 31 after a double word.
                (
                    data + (offset << shift),
                    u64::from(u16::from_le_bytes([row[4], row[5]])),
                )
            }
        };
        let within = delta % page_size;
        if within >= len || file + within >= self.stored {
            return Ok(Some("The entry is past the stored bytes of its page"));
        }
        inspection.entry = Some(FileOffset::new(file + within));
        Ok(None)
    }
}
