use crate::formats::{BinaryFormat, Machine};

use super::{
    Address, ImportedNames, MapImage, MapSection, NameFormat, Records, TransferError, add_record,
    borland_map, check_input_size, check_line, dede_map, failure, hex_number, parse,
};

pub(super) const GNU_HEADER: &str = "Linker script and memory map";
const LLD_HEADER: [&str; 6] = ["Address", "Size", "Align", "Out", "In", "Symbol"];

/// Read a PE linker map without requiring a distinct extension for each linker.
pub fn parse_linker_map(input: &[u8]) -> Result<ImportedNames, TransferError> {
    let text = ascii_text(input)?;
    if text
        .lines()
        .find(|line| !line.trim_ascii().is_empty())
        .is_some_and(|line| line.split_ascii_whitespace().eq(LLD_HEADER))
    {
        parse_lld(text)
    } else if text.lines().any(|line| line.trim_ascii() == GNU_HEADER)
        && !text.lines().any(|line| {
            line.trim_ascii_start()
                .starts_with("Preferred load address is ")
        })
    {
        parse_gnu(text)
    } else if borland_map::has_headers(text) {
        borland_map::parse(text)
    } else if dede_map::has_header(text) {
        dede_map::parse(text)
    } else {
        parse(input, NameFormat::CoffMap)
    }
}

pub(super) fn ascii_text(input: &[u8]) -> Result<&str, TransferError> {
    check_input_size(input)?;
    if !input.is_ascii() {
        return Err(failure(0, "Select a plain ASCII PE linker map"));
    }
    Ok(std::str::from_utf8(input).expect("ASCII map"))
}

fn section(name: &str, start: u64, size: u64, line: usize) -> Result<MapSection, TransferError> {
    if name.is_empty()
        || name.bytes().any(|byte| byte.is_ascii_whitespace())
        || start.checked_add(size).is_none()
    {
        return Err(failure(line, "Invalid map output section"));
    }
    Ok(MapSection {
        name: name.to_owned(),
        start,
        size,
    })
}

fn insert_symbol(
    records: &mut Records,
    section: Option<&MapSection>,
    address: Address,
    name: &str,
    line: usize,
) -> Result<(), TransferError> {
    let section = section.ok_or_else(|| failure(line, "Map symbol has no output section"))?;
    if address
        .number()
        .checked_sub(section.start)
        .is_none_or(|offset| offset >= section.size)
    {
        return Err(failure(line, "Map symbol is outside its output section"));
    }
    add_record(records, line, address, name, false, Some(section.clone()))
}

pub(super) fn parse_lld(text: &str) -> Result<ImportedNames, TransferError> {
    let mut records = Records::new();
    let mut output = None;
    let mut input_range = None;
    let mut omitted = 0;
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        check_line(line.as_bytes(), number)?;
        if line.trim_ascii().is_empty() {
            continue;
        }
        if omitted == 0 && line.split_ascii_whitespace().eq(LLD_HEADER) {
            omitted += 1;
            continue;
        }
        let (rva, size, align, tail) = lld_columns(line)
            .ok_or_else(|| failure(number, "Invalid LLD map address, size, or alignment"))?;
        let label = tail.trim_ascii();
        // LLD indents output sections, input sections, and symbols at
        // distinct columns. Names in the final column can contain spaces.
        match tail.len() - tail.trim_start_matches(' ').len() {
            1 if align.is_power_of_two() => {
                output = Some(section(label, rva, size, number)?);
                input_range = None;
                omitted += 1;
            }
            9 if !label.is_empty() && align.is_power_of_two() => {
                let output = output
                    .as_ref()
                    .ok_or_else(|| failure(number, "LLD input section has no output section"))?;
                let end = rva
                    .checked_add(size)
                    .filter(|&end| rva >= output.start && end - output.start <= output.size)
                    .ok_or_else(|| {
                        failure(number, "LLD input section is outside its output section")
                    })?;
                input_range = Some(rva..end);
                omitted += 1;
            }
            17 if size == 0 && align == 0 => {
                if !input_range
                    .as_ref()
                    .is_some_and(|range| range.contains(&rva))
                {
                    return Err(failure(
                        number,
                        "LLD map symbol is outside its input section",
                    ));
                }
                insert_symbol(
                    &mut records,
                    output.as_ref(),
                    Address::Rva(rva),
                    label,
                    number,
                )?;
            }
            _ => return Err(failure(number, "Unrecognized LLD map row")),
        }
    }
    ImportedNames::from_records(records, Some(MapImage::Lld), omitted)
}

fn lld_columns(line: &str) -> Option<(u64, u64, u64, &str)> {
    let (address, rest) = line.split_once(' ')?;
    let (size, rest) = rest.trim_start_matches(' ').split_once(' ')?;
    let rest = rest.trim_start_matches(' ');
    let (align, tail) = rest.split_at(rest.find(' ')?);
    let align = align.parse().ok()?;
    Some((hex_number(address)?, hex_number(size)?, align, tail))
}

#[derive(Default)]
struct GnuMap {
    in_map: bool,
    image_base: Option<u64>,
    target: Option<(BinaryFormat, Machine)>,
    output: Option<MapSection>,
    omitted: usize,
}

pub(super) fn parse_gnu(text: &str) -> Result<ImportedNames, TransferError> {
    let mut records = Records::new();
    let mut map = GnuMap::default();
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        check_line(line.as_bytes(), number)?;
        if !line.trim_ascii().is_empty() && !map.parse(line, number, &mut records)? {
            map.omitted += 1;
        }
    }
    let (format, machine) = map
        .target
        .ok_or_else(|| failure(0, "Expected a GNU PE map output target"))?;
    let base = map
        .image_base
        .ok_or_else(|| failure(0, "GNU PE map does not declare its image base"))?;
    ImportedNames::from_records(
        records,
        Some(MapImage::Gnu {
            format,
            machine,
            base,
        }),
        map.omitted,
    )
}

impl GnuMap {
    /// Return true when the row contributed a backed symbol candidate.
    fn parse(
        &mut self,
        line: &str,
        number: usize,
        records: &mut Records,
    ) -> Result<bool, TransferError> {
        if line.trim_ascii() == GNU_HEADER {
            if self.in_map {
                return Err(failure(number, "Repeated GNU map heading"));
            }
            self.in_map = true;
            return Ok(false);
        }
        if !self.in_map {
            return Ok(false);
        }
        if let Some(output) = line
            .trim_end()
            .strip_prefix("OUTPUT(")
            .and_then(|line| line.strip_suffix(')'))
        {
            let target = match output.split_ascii_whitespace().last() {
                Some("pei-i386") => (BinaryFormat::Pe32, Machine::X86),
                Some("pei-x86-64") => (BinaryFormat::Pe64, Machine::X86_64),
                _ => {
                    return Err(failure(
                        number,
                        "GNU map output is not a supported PE target",
                    ));
                }
            };
            if self.target.replace(target).is_some() {
                return Err(failure(number, "Repeated GNU map output target"));
            }
            self.output = None;
            return Ok(false);
        }

        let mut words = line.split_ascii_whitespace();
        let first = words.next().unwrap_or_default();
        let second = words.next().unwrap_or_default();
        if !line.starts_with([' ', '\t']) {
            self.output = if second.starts_with("0x") {
                let start = gnu_hex(second)
                    .ok_or_else(|| failure(number, "Invalid GNU output section address"))?;
                let size = words
                    .next()
                    .and_then(gnu_hex)
                    .ok_or_else(|| failure(number, "Invalid GNU output section size"))?;
                Some(section(first, start, size, number)?)
            } else {
                None
            };
            return Ok(false);
        }
        if second == "__image_base__" && (self.output.is_none() || words.clone().next().is_some()) {
            let base =
                gnu_hex(first).ok_or_else(|| failure(number, "Invalid GNU map image base"))?;
            if words.next() != Some("=")
                || words.next().and_then(gnu_hex) != Some(base)
                || words.next().is_some()
                || self.image_base.replace(base).is_some()
            {
                return Err(failure(
                    number,
                    "Conflicting or malformed GNU map image base",
                ));
            }
            return Ok(false);
        }
        if !second.is_empty()
            && words.next().is_none()
            && self.output.is_some()
            && let Some(address) = first.strip_prefix("0x")
        {
            let address = hex_number(address)
                .ok_or_else(|| failure(number, "Invalid GNU map symbol address"))?;
            insert_symbol(
                records,
                self.output.as_ref(),
                Address::Virtual(address),
                second,
                number,
            )?;
            return Ok(true);
        }
        Ok(false)
    }
}

fn gnu_hex(word: &str) -> Option<u64> {
    hex_number(word.strip_prefix("0x")?)
}

#[cfg(test)]
mod tests {
    use crate::{
        Document, Editor, MemorySource, annotations::AnnotationDomain, symbol_fixtures::pe64,
    };

    use super::super::ImportChoice;
    use super::*;

    // Generated public-symbol rows exercise the shapes emitted by GNU ld
    // and LLD. The synthetic PE fixture has one .text section at RVA 0x1000.
    const GNU_IMAGE: &str = "\
Linker script and memory map
                0x140000000 __image_base__ = 0x140000000
.text           0x140001000 0x600
 .text          0x140001000 0x40 fixture.obj
                0x140001000 entry
                0x140001010 alias_boundary = .
                0x140001020 nested
OUTPUT(fixture.exe pei-x86-64)
";
    const LLD: &str = "\
Address  Size     Align Out     In      Symbol
00001000 00000600  4096 .text
00001000 00000040    16         fixture.obj:(.text)
00001000 00000000     0                 entry
00001020 00000000     0                 nested
";

    fn editor() -> Editor<MemorySource> {
        Editor::new(Document::new(MemorySource::new(pe64())), false)
    }

    #[test]
    fn imports_flat_gnu_addresses_and_lld_rvas_as_the_same_typed_anchors() {
        for input in [GNU_IMAGE, LLD] {
            let mut editor = editor();
            let imported = parse_linker_map(input.as_bytes()).unwrap();
            let preview = editor.preview_name_transfer(imported).unwrap();
            assert!(preview.omitted_map_rows > 0);
            assert_eq!(
                preview
                    .rows()
                    .map(|(anchor, value)| {
                        (
                            anchor.domain,
                            anchor.address,
                            anchor.offset.expect("file-backed fixture"),
                            value.text().unwrap(),
                        )
                    })
                    .collect::<Vec<_>>(),
                [
                    (AnnotationDomain::Virtual, 0x1_4000_1000, 0x200, "entry"),
                    (AnnotationDomain::Virtual, 0x1_4000_1020, 0x220, "nested"),
                ]
            );
            assert!(
                editor
                    .apply_name_transfer(&preview, ImportChoice::Merge)
                    .unwrap()
            );
            assert_eq!(
                editor.export_names(NameFormat::Namet).unwrap(),
                b".00000001`40001000  entry\r\n.00000001`40001020  nested\r\n"
            );
        }
    }

    #[test]
    fn verifies_the_declared_gnu_target_base_and_both_section_maps() {
        for (input, message) in [
            (
                GNU_IMAGE.replace("pei-x86-64", "pei-i386"),
                "GNU map's PE format",
            ),
            (
                GNU_IMAGE.replace("0x140000000", "0x141000000"),
                "GNU map's PE format",
            ),
            (
                GNU_IMAGE.replace(".text", ".data"),
                "Map symbol section disagrees",
            ),
            (
                LLD.replace("00000600", "00000500"),
                "Map symbol section disagrees",
            ),
            (
                LLD.replace(".text", ".data"),
                "Map symbol section disagrees",
            ),
        ] {
            let mut editor = editor();
            let imported = parse_linker_map(input.as_bytes()).unwrap();
            assert!(
                editor
                    .preview_name_transfer(imported)
                    .unwrap_err()
                    .contains(message)
            );
            assert!(editor.annotations().entries().is_empty());
        }
    }

    #[test]
    fn rejects_incomplete_malformed_and_ambiguous_maps() {
        for (input, message) in [
            (
                GNU_IMAGE.replace("pei-x86-64", "elf64-x86-64"),
                "not a supported PE target",
            ),
            (
                GNU_IMAGE.replace("__image_base__", "__missing_base__"),
                "does not declare its image base",
            ),
            (
                GNU_IMAGE.replace("0x140001020 nested", "0x140002000 nested"),
                "outside its output section",
            ),
            (
                GNU_IMAGE.replace("0x140001000 0x600", "0x140001000 0xBADsize"),
                "Invalid GNU output section size",
            ),
            (
                GNU_IMAGE.replace("nested", "bad\x1bvalue"),
                "Unexpected control character",
            ),
            (
                LLD.replace("00001020 00000000", "00001040 00000000"),
                "outside its input section",
            ),
            (
                LLD.replace("00001020 00000000", "00001000 00000000"),
                "Conflicting records",
            ),
            (
                LLD.replace("00000040", "fffffffffffffffff"),
                "Invalid LLD map address",
            ),
            (
                format!("{LLD}{}\n", " ".repeat(1025)),
                "Names record exceeds 1024 bytes",
            ),
        ] {
            assert!(
                parse_linker_map(input.as_bytes())
                    .unwrap_err()
                    .to_string()
                    .contains(message),
                "{message}"
            );
        }
    }

    #[test]
    fn keeps_legacy_coff_maps_on_their_existing_parser() {
        let map = format!(
            "{GNU_HEADER}\n Preferred load address is 0000000140000000\n Address Publics by Value Rva+Base Lib:Object\n 0001:00000000 entry 0000000140001000 fixture.obj\n"
        );
        let preview = editor()
            .preview_name_transfer(parse_linker_map(map.as_bytes()).unwrap())
            .unwrap();
        assert_eq!(
            preview
                .rows()
                .map(|(anchor, value)| (anchor.offset.expect("file-backed fixture"), value.text()))
                .next(),
            Some((0x200, Some("entry")))
        );
    }
}
