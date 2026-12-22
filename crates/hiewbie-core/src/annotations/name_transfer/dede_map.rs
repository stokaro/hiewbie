//! The archived DeDe 3.11 IDA MAP format for x86 PE32.

use std::{collections::BTreeMap, fmt::Write};

use crate::{
    annotations::{AnnotationText, MAX_ANNOTATIONS},
    formats::{BinaryFormat, Executable, Machine},
};

use super::{
    Address, ImportedNames, MapImage, Records, SkippedMapName, TransferError, add_record,
    check_line, failure, hex_number,
};

const SEGMENT_HEADER: [&str; 4] = ["Start", "Length", "Name", "Class"];
const PUBLICS_HEADER: [&str; 4] = ["Address", "Publics", "by", "Value"];
const ENTRY_PREFIX: &str = "Program entry point at ";
const CODE: u32 = 0x20;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Layout {
    start: u32,
    size: u32,
    entry: u32,
}

impl Layout {
    pub(super) fn validate(self, image: Option<&Executable>) -> Result<(), &'static str> {
        let image = image.ok_or("DeDe MAP requires an x86 PE32 image")?;
        if self != Self::for_image(image)? {
            return Err("DeDe CODE segment or entry point disagrees with the selected PE image");
        }
        Ok(())
    }

    fn for_image(image: &Executable) -> Result<Self, &'static str> {
        if image.format != BinaryFormat::Pe32 || image.machine != Machine::X86 {
            return Err("DeDe MAP requires an x86 PE32 image");
        }
        let base = image
            .image_base
            .ok_or("DeDe MAP requires a PE image base")?;
        let code = image
            .pe_sections()
            .first()
            .filter(|section| section.characteristics & CODE != 0 && section.virtual_size != 0)
            .ok_or("DeDe MAP requires a first PE section containing code")?;
        let start = base
            .get()
            .checked_add(code.rva.get())
            .and_then(|value| u32::try_from(value).ok())
            .ok_or("DeDe CODE start exceeds the PE32 address space")?;
        let size =
            u32::try_from(code.virtual_size).map_err(|_| "DeDe CODE size exceeds 32 bits")?;
        range_end(start, size).ok_or("DeDe CODE range exceeds the PE32 address space")?;
        let entry = u32::try_from(image.entry.unwrap_or(base).get())
            .map_err(|_| "DeDe entry point exceeds the PE32 address space")?;
        Ok(Self { start, size, entry })
    }

    fn symbol_offset(self, address: Address) -> Result<u32, &'static str> {
        if let Address::Coff {
            flat,
            section: 1,
            offset,
        } = address
            && offset < self.size
            && flat == u64::from(self.start) + u64::from(offset)
        {
            Ok(offset)
        } else {
            Err("DeDe MAP symbols require backed bytes in the first PE code section")
        }
    }
}

fn range_end(start: u32, size: u32) -> Option<u64> {
    let end = u64::from(start) + u64::from(size);
    (size != 0 && end <= u64::from(u32::MAX) + 1).then_some(end)
}

pub(super) fn has_header(text: &str) -> bool {
    let mut lines = text.lines().filter(|line| !line.trim_ascii().is_empty());
    lines
        .next()
        .is_some_and(|line| line.split_ascii_whitespace().eq(SEGMENT_HEADER))
        && lines.next().is_some_and(|line| {
            let mut columns = line.split_ascii_whitespace();
            columns
                .next()
                .is_some_and(|location| location.starts_with("0001:"))
                && columns.skip(1).eq(["CODE", "CODE"])
        })
}

fn number(value: &str) -> Option<u32> {
    if value.len() != 8 {
        return None;
    }
    u32::try_from(hex_number(value)?).ok()
}

fn location(value: &str) -> Option<u32> {
    number(value.strip_prefix("0001:")?)
}

fn segment(line: &str) -> Option<(u32, u32)> {
    let mut columns = line.split_ascii_whitespace();
    let start = location(columns.next()?)?;
    let size = number(columns.next()?.strip_suffix('H')?)?;
    (columns.eq(["CODE", "CODE"]) && range_end(start, size).is_some()).then_some((start, size))
}

fn is_reference(text: &str) -> bool {
    text.strip_prefix("->")
        .or_else(|| text.strip_prefix('*'))
        .is_some_and(|body| !body.is_empty())
}

pub(super) fn validate_text(text: &str, comment: bool) -> Result<(), &'static str> {
    if comment && !is_reference(text) {
        return Err("Use NAMET for comments without a DeDe reference marker");
    }
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err("DeDe MAP requires printable ASCII text without spaces");
    }
    Ok(())
}

pub(super) fn parse(text: &str) -> Result<ImportedNames, TransferError> {
    let mut lines = text
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_ascii().is_empty());
    let (_, header) = lines
        .next()
        .ok_or_else(|| failure(0, "Expected a DeDe CODE segment table"))?;
    if !header.split_ascii_whitespace().eq(SEGMENT_HEADER) {
        return Err(failure(1, "Expected a DeDe CODE segment table"));
    }
    let (index, row) = lines
        .next()
        .ok_or_else(|| failure(0, "Missing DeDe CODE segment"))?;
    let (start, size) =
        segment(row).ok_or_else(|| failure(index + 1, "Invalid DeDe CODE segment"))?;
    let (index, header) = lines
        .next()
        .ok_or_else(|| failure(0, "Missing DeDe public table"))?;
    if !header.split_ascii_whitespace().eq(PUBLICS_HEADER) {
        return Err(failure(index + 1, "Expected the DeDe public table"));
    }
    // Validate blank lines too. Trimming may hide oversized whitespace or controls.
    for (index, line) in text.lines().enumerate() {
        check_line(line.as_bytes(), index + 1)?;
    }

    let mut rows = BTreeMap::new();
    let mut entry = None;
    let mut omitted = 3;
    for (index, line) in lines {
        let line_number = index + 1;
        let line = line.trim_ascii();
        if entry.is_some() {
            return Err(failure(
                line_number,
                "Unexpected row after the DeDe entry point",
            ));
        }
        if let Some(value) = line.strip_prefix(ENTRY_PREFIX) {
            entry = Some(
                location(value).ok_or_else(|| failure(line_number, "Invalid DeDe entry point"))?,
            );
            omitted += 1;
            continue;
        }
        let (offset, marker) = line
            .split_once(|ch: char| ch.is_ascii_whitespace())
            .ok_or_else(|| failure(line_number, "Expected a DeDe symbol row"))?;
        let offset = location(offset)
            .filter(|&value| value < size)
            .ok_or_else(|| {
                failure(
                    line_number,
                    "DeDe symbol offset is outside the CODE segment",
                )
            })?;
        let marker = marker.trim_ascii_start();
        let (comment, name) = if let Some(name) = marker.strip_prefix("<-") {
            (false, name)
        } else if is_reference(marker) {
            (true, marker)
        } else {
            return Err(failure(line_number, "Unknown DeDe symbol marker"));
        };
        validate_text(name, comment).map_err(|reason| failure(line_number, reason))?;
        if AnnotationText::new(name).is_none() {
            return Err(failure(line_number, "DeDe annotation text is too long"));
        }
        match rows.entry((offset, comment, name)) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(line_number);
            }
            std::collections::btree_map::Entry::Occupied(_) => omitted += 1,
        }
        if rows.len() > MAX_ANNOTATIONS {
            return Err(failure(line_number, super::TOO_MANY));
        }
    }
    let entry = entry.ok_or_else(|| failure(0, "Missing DeDe entry point"))?;
    if rows.is_empty() {
        return Err(failure(0, "No supported DeDe symbols"));
    }
    let rows: Vec<_> = rows.into_iter().collect();
    let mut records = Records::new();
    let mut skipped_map_names = Vec::new();
    for group in rows.chunk_by(
        |((offset, comment, _), _), ((other_offset, other_kind, _), _)| {
            offset == other_offset && comment == other_kind
        },
    ) {
        for &((offset, comment, name), line) in group {
            let address = u64::from(start) + u64::from(offset);
            if group.len() == 1 {
                add_record(
                    &mut records,
                    line,
                    Address::Virtual(address),
                    name,
                    comment,
                    None,
                )?;
            } else {
                skipped_map_names.push(SkippedMapName {
                    line,
                    name: name.into(),
                    reason: "Multiple DeDe symbols share this address and kind",
                    alias_address: Some(address),
                    comment,
                    origin: None,
                });
            }
        }
    }

    Ok(ImportedNames {
        entries: records.into_values().collect(),
        map_image: Some(MapImage::DeDe(Layout { start, size, entry })),
        omitted_map_rows: omitted,
        skipped_map_names,
        ..ImportedNames::default()
    })
}

pub(super) fn validate_symbol(image: &Executable, address: Address) -> Result<(), &'static str> {
    Layout::for_image(image)?.symbol_offset(address).map(|_| ())
}

pub(super) fn write(image: &Executable, records: &Records) -> Result<Vec<u8>, &'static str> {
    let layout = Layout::for_image(image)?;
    let mut output = String::new();
    write!(output, "\r\n Start         Length     Name                   Class\r\n 0001:{:08X} {:08X}H  CODE                   CODE\r\n\r\n\r\n  Address         Publics by Value\r\n\r\n", layout.start, layout.size)
        .expect("write to string");
    for (&(address, comment), record) in records {
        let offset = layout.symbol_offset(address)?;
        let text = record
            .value
            .text()
            .ok_or("DeDe MAP requires a name or reference")?;
        validate_text(text, comment)?;
        let marker = if comment { "" } else { "<-" };
        write!(output, " 0001:{offset:08X}       {marker}{text}\r\n").expect("write to string");
    }
    write!(output, "\r\n{ENTRY_PREFIX}0001:{:08X}\r\n", layout.entry).expect("write to string");
    Ok(output.into_bytes())
}
