//! Borland ILINK32 5.00 PE32 public-symbol maps.

use std::{collections::BTreeMap, fmt::Write};

use crate::{
    annotations::{AnnotationText, MAX_ANNOTATIONS},
    formats::{BinaryFormat, Executable, Machine},
};

use super::{
    Address, ImportedNames, MapImage, Records, SkippedMapName, TransferError, add_record,
    check_line, failure, hex_number,
};

const SEGMENTS: [&str; 4] = ["Start", "Length", "Name", "Class"];
const BY_NAME: [&str; 4] = ["Address", "Publics", "by", "Name"];
const BY_VALUE: [&str; 4] = ["Address", "Publics", "by", "Value"];
const CODE: u32 = 0x20;
const INITIALIZED_DATA: u32 = 0x40;
const UNINITIALIZED_DATA: u32 = 0x80;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Class {
    Code,
    Data,
    Bss,
    Tls,
}

#[derive(Debug)]
pub(super) struct Segment {
    start: u64,
    length: u64,
    class: Class,
}

impl Segment {
    fn end(&self) -> u64 {
        self.start + self.length
    }
}

#[derive(Clone, Copy)]
enum Table {
    Segments,
    Details,
    Names,
    Values,
}

type Publics<'a> = BTreeMap<(u16, u32, &'a str), usize>;

fn heading<const N: usize>(line: &str, words: [&str; N]) -> bool {
    line.split_ascii_whitespace().eq(words)
}

pub(super) fn has_headers(text: &str) -> bool {
    text.lines()
        .find(|line| !line.trim_ascii().is_empty())
        .is_some_and(|line| heading(line, SEGMENTS))
        && text.lines().any(|line| heading(line, BY_NAME))
        && text.lines().any(|line| heading(line, BY_VALUE))
}

pub(super) fn parse(text: &str) -> Result<ImportedNames, TransferError> {
    let mut table = None;
    let mut segments = BTreeMap::new();
    let mut by_name = Publics::new();
    let mut by_value = Publics::new();
    let mut omitted = 0;
    for (index, line) in text.lines().enumerate() {
        let line_number = index + 1;
        check_line(line.as_bytes(), line_number)?;
        let line = line.trim_ascii();
        if line.is_empty() {
            continue;
        }
        if let Some(next) = table_heading(table, line) {
            table = Some(next);
            omitted += 1;
            continue;
        }
        match table {
            Some(Table::Segments) => {
                let (id, segment) = parse_segment(line)
                    .ok_or_else(|| failure(line_number, "Invalid Borland map segment"))?;
                if segments.len() == MAX_ANNOTATIONS || segments.insert(id, segment).is_some() {
                    return Err(failure(
                        line_number,
                        "Repeated or too many Borland segments",
                    ));
                }
                omitted += 1;
            }
            Some(Table::Details) => {
                check_detail(&segments, line, line_number)?;
                omitted += 1;
            }
            Some(Table::Names) => {
                insert_public(&mut by_name, &segments, line, line_number)?;
                omitted += 1;
            }
            Some(Table::Values) => insert_public(&mut by_value, &segments, line, line_number)?,
            None => return Err(failure(line_number, "Expected the Borland segment table")),
        }
    }
    if !matches!(table, Some(Table::Values))
        || by_value.is_empty()
        || !by_name.keys().eq(by_value.keys())
    {
        return Err(failure(0, "Borland public tables are missing or disagree"));
    }

    let mut ranges: Vec<_> = segments
        .values()
        .filter(|s| s.class != Class::Tls && s.length != 0)
        .collect();
    ranges.sort_unstable_by_key(|s| s.start);
    if ranges.windows(2).any(|pair| pair[0].end() > pair[1].start) {
        return Err(failure(0, "Borland map segments overlap"));
    }

    let publics: Vec<_> = by_value.into_iter().collect();
    let mut records = Records::new();
    let mut skipped = Vec::new();
    for group in publics.chunk_by(|a, b| (a.0.0, a.0.1) == (b.0.0, b.0.1)) {
        for &((id, offset, name), line) in group {
            let segment = segments
                .get(&id)
                .ok_or_else(|| failure(line, "Borland symbol has no logical segment"))?;
            let va = segment.start + u64::from(offset);
            let skipped_name = match segment.class {
                Class::Bss => Some(("BSS has no initialized bytes", None)),
                Class::Tls => Some(("TLS offsets are relative to the thread", None)),
                _ if group.len() != 1 => {
                    Some(("Multiple public names share this address", Some(va)))
                }
                _ => None,
            };
            if let Some((reason, alias_address)) = skipped_name {
                skipped.push(SkippedMapName {
                    line,
                    name: name.into(),
                    reason,
                    alias_address,
                    comment: false,
                    origin: None,
                });
            } else {
                add_record(&mut records, line, Address::Virtual(va), name, false, None)?;
            }
        }
    }
    if records.is_empty() && !skipped.iter().any(|name| name.alias_address.is_some()) {
        return Err(failure(
            0,
            "No unambiguous Borland names at initialized addresses",
        ));
    }
    let layout = MapImage::Borland(segments.into_values().collect());
    Ok(ImportedNames {
        entries: records.into_values().collect(),
        map_image: Some(layout),
        omitted_map_rows: omitted,
        skipped_map_names: skipped,
        ..ImportedNames::default()
    })
}

fn table_heading(current: Option<Table>, line: &str) -> Option<Table> {
    match current {
        None if heading(line, SEGMENTS) => Some(Table::Segments),
        Some(Table::Segments) if line == "Detailed map of segments" => Some(Table::Details),
        Some(Table::Segments | Table::Details) if heading(line, BY_NAME) => Some(Table::Names),
        Some(Table::Names) if heading(line, BY_VALUE) => Some(Table::Values),
        _ => None,
    }
}

fn location(value: &str) -> Option<(u16, u32)> {
    let (segment, offset) = value.split_once(':')?;
    if segment.len() != 4 || offset.len() != 8 {
        return None;
    }
    Some((
        u16::try_from(hex_number(segment)?).ok()?,
        u32::try_from(hex_number(offset)?).ok()?,
    ))
}

fn parse_segment(line: &str) -> Option<(u16, Segment)> {
    let mut fields = line.split_ascii_whitespace();
    let (id, start) = location(fields.next()?)?;
    let length = hex_number(fields.next()?.strip_suffix('H')?)?;
    let _name = fields.next()?;
    let class = match fields.next()? {
        "CODE" => Class::Code,
        "DATA" | "CONST" => Class::Data,
        "BSS" => Class::Bss,
        "TLS" => Class::Tls,
        _ => return None,
    };
    let start = u64::from(start);
    let end = start.checked_add(length)?;
    if id == 0
        || (start == 0) != (class == Class::Tls)
        || end > u64::from(u32::MAX) + 1
        || fields.next().is_some()
    {
        return None;
    }
    Some((
        id,
        Segment {
            start,
            length,
            class,
        },
    ))
}

fn check_detail(
    segments: &BTreeMap<u16, Segment>,
    line: &str,
    number: usize,
) -> Result<(), TransferError> {
    let mut fields = line.split_ascii_whitespace();
    let (id, offset) = fields
        .next()
        .and_then(location)
        .ok_or_else(|| failure(number, "Invalid Borland detailed segment address"))?;
    let length = fields
        .next()
        .and_then(hex_number)
        .ok_or_else(|| failure(number, "Invalid Borland detailed segment length"))?;
    // ILINK32 can report object-module offsets and lengths beyond the linked
    // summary range. Public symbols use the separately checked logical ranges.
    let end = u64::from(offset).checked_add(length);
    if !fields.next().is_some_and(|field| field.starts_with("C="))
        || !segments.contains_key(&id)
        || end.is_none_or(|end| end > u64::from(u32::MAX) + 1)
    {
        return Err(failure(
            number,
            "Borland detailed row disagrees with its segment",
        ));
    }
    Ok(())
}

fn insert_public<'a>(
    table: &mut Publics<'a>,
    segments: &BTreeMap<u16, Segment>,
    line: &'a str,
    number: usize,
) -> Result<(), TransferError> {
    let (address, name) = line
        .split_once(|ch: char| ch.is_ascii_whitespace())
        .ok_or_else(|| failure(number, "Expected a Borland public symbol"))?;
    let (id, offset) = location(address)
        .ok_or_else(|| failure(number, "Invalid Borland public symbol address"))?;
    let name = name.trim_ascii();
    if !segments
        .get(&id)
        .is_some_and(|seg| u64::from(offset) < seg.length)
    {
        return Err(failure(
            number,
            "Borland symbol is outside its logical segment",
        ));
    }
    if name.is_empty() || AnnotationText::new(name).is_none() {
        return Err(failure(number, "Invalid Borland public symbol text"));
    }
    if table.len() == MAX_ANNOTATIONS || table.insert((id, offset, name), number).is_some() {
        return Err(failure(
            number,
            "Repeated or too many Borland public symbols",
        ));
    }
    Ok(())
}

pub(super) fn validate_image(
    image: Option<&Executable>,
    segments: &[Segment],
) -> Result<(), &'static str> {
    let image = image
        .filter(|image| image.format == BinaryFormat::Pe32 && image.machine == Machine::X86)
        .ok_or("Borland MAP requires a selected x86 PE32 image")?;
    for segment in segments {
        let (flags, needs_backing) = match segment.class {
            Class::Code => (CODE, true),
            Class::Data => (INITIALIZED_DATA, true),
            Class::Bss => (INITIALIZED_DATA | UNINITIALIZED_DATA, false),
            Class::Tls => continue,
        };
        if segment.length == 0 {
            continue;
        }
        let contained = image
            .pe_sections()
            .iter()
            .enumerate()
            .any(|(index, section)| {
                let Some(region) = image
                    .pe_section_region_index(index)
                    .map(|i| &image.regions[i])
                else {
                    return false;
                };
                let size = if needs_backing {
                    region.file.len.min(region.memory_size)
                } else {
                    region.memory_size
                };
                section.characteristics & flags != 0
                    && segment.start >= region.address.get()
                    && segment.end() - region.address.get() <= size
            });
        if !contained {
            return Err("Borland segment range or class disagrees with the selected PE image");
        }
    }
    Ok(())
}

pub(super) fn write(image: &Executable, records: &Records) -> Result<Vec<u8>, &'static str> {
    validate_image(Some(image), &[])?;
    let mut segments = BTreeMap::new();
    let mut symbols = Vec::new();
    for record in records.values() {
        let Address::Coff {
            flat,
            section,
            offset,
        } = record.address
        else {
            return Err("Borland MAP output requires a backed PE section");
        };
        let index = usize::from(section - 1);
        let region_index = image
            .pe_section_region_index(index)
            .ok_or("Borland MAP output requires a backed PE section")?;
        let descriptor = &image.pe_sections()[index];
        let region = &image.regions[region_index];
        let class = if descriptor.characteristics & CODE != 0 {
            "CODE"
        } else if descriptor.characteristics & INITIALIZED_DATA != 0 {
            "DATA"
        } else {
            return Err("Borland MAP output requires a code or initialized-data section");
        };
        let start = u32::try_from(region.address.get())
            .map_err(|_| "Borland segment start exceeds 32 bits")?;
        let length = region.memory_size.min(region.file.len);
        if flat > u64::from(u32::MAX) || length > u64::from(u32::MAX) + 1 - u64::from(start) {
            return Err("Borland segment range exceeds the PE32 address space");
        }
        segments.insert(section, (start, length, descriptor.name.as_str(), class));
        let name = record
            .value
            .text()
            .ok_or("Borland MAP output requires a symbol name")?;
        symbols.push((section, offset, name));
    }

    let mut ranges: Vec<_> = segments
        .values()
        .map(|(start, length, _, _)| {
            let start = u64::from(*start);
            (start, start + length)
        })
        .collect();
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        return Err("Borland segment ranges overlap in the selected PE image");
    }

    let mut output = String::from("\r\n Start         Length     Name                   Class\r\n");
    for (id, (start, length, name, class)) in segments {
        writeln!(
            output,
            " {id:04X}:{start:08X} {length:09X}H {name:<22} {class}\r"
        )
        .expect("write to string");
    }
    symbols.sort_unstable_by_key(|&(id, offset, name)| (name, id, offset));
    output.push_str("\r\n  Address         Publics by Name\r\n\r\n");
    write_publics(&mut output, &symbols);
    symbols.sort_unstable();
    output.push_str("\r\n  Address         Publics by Value\r\n\r\n");
    write_publics(&mut output, &symbols);
    Ok(output.into_bytes())
}

fn write_publics(output: &mut String, symbols: &[(u16, u32, &str)]) {
    for (id, offset, name) in symbols {
        writeln!(output, " {id:04X}:{offset:08X}      {name}\r").expect("write to string");
    }
}
