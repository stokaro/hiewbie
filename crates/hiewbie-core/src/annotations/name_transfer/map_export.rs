use std::{collections::BTreeMap, fmt::Write};

use crate::formats::{BinaryFormat, Executable, Machine, PeSection, VirtualAddress};

use super::{Address, NameFormat, Records, borland_map, dede_map, linker_maps::GNU_HEADER};

pub(super) fn validate_section(
    format: NameFormat,
    image: &Executable,
    address: Address,
) -> Result<(), &'static str> {
    if format == NameFormat::CoffMap {
        return Ok(());
    }
    if format == NameFormat::DeDeMap {
        return dede_map::validate_symbol(image, address);
    }
    let Address::Coff {
        section, offset, ..
    } = address
    else {
        return Err("Map output requires a backed PE section");
    };
    let index = section_index(section)?;
    let section = image
        .pe_sections()
        .get(index)
        .ok_or("Map output requires a backed PE section")?;
    if section.name.is_empty() || !section.name.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err("PE section name cannot be represented in this linker map");
    }
    let size = match format {
        NameFormat::GnuMap => section.raw_size,
        NameFormat::LldMap => section.virtual_size,
        NameFormat::BorlandMap => {
            let region = image
                .pe_section_region_index(index)
                .map(|i| &image.regions[i])
                .ok_or("Borland MAP output requires a backed PE section")?;
            region.file.len.min(region.memory_size)
        }
        _ => return Err("Expected GNU, LLD, or Borland map output"),
    };
    if u64::from(offset) >= size {
        return Err("The symbol lies outside its linker map section range");
    }
    Ok(())
}

pub(super) fn write(
    format: NameFormat,
    image: &Executable,
    base: VirtualAddress,
    records: Records,
) -> Result<Vec<u8>, String> {
    let mut output = String::new();
    if format == NameFormat::CoffMap {
        write_coff(&mut output, base, &records)?;
        return Ok(output.into_bytes());
    }
    if format == NameFormat::BorlandMap {
        return borland_map::write(image, &records).map_err(str::to_owned);
    }
    if format == NameFormat::DeDeMap {
        return dede_map::write(image, &records).map_err(str::to_owned);
    }

    let sections = group_symbols(image, &records)?;
    match format {
        NameFormat::GnuMap => write_gnu(&mut output, image, base, sections)?,
        NameFormat::LldMap => write_lld(&mut output, sections)?,
        _ => return Err("Expected a PE linker map output format".into()),
    }
    Ok(output.into_bytes())
}

fn write_coff(
    output: &mut String,
    base: VirtualAddress,
    records: &Records,
) -> Result<(), &'static str> {
    write!(
        output,
        " hiewbie annotations\r\n\r\n Preferred load address is {:016X}\r\n\r\n Address Publics by Value Rva+Base Lib:Object\r\n\r\n",
        base.get(),
    )
    .expect("write to string");
    for record in records.values() {
        let Address::Coff {
            flat,
            section,
            offset,
        } = record.address
        else {
            return Err("COFF map output requires a backed PE section");
        };
        let text = record
            .value
            .text()
            .ok_or("Map output requires a symbol name")?;
        write!(
            output,
            " {section:04X}:{offset:08X} {text} {flat:016X} hiewbie:annotations\r\n"
        )
        .expect("write to string");
    }
    Ok(())
}

struct SectionSymbols<'a> {
    section: &'a PeSection,
    entries: Vec<(u32, &'a str)>,
}

fn group_symbols<'a>(
    image: &'a Executable,
    records: &'a Records,
) -> Result<Vec<SectionSymbols<'a>>, String> {
    let mut sections = BTreeMap::new();
    for record in records.values() {
        let Address::Coff {
            section, offset, ..
        } = record.address
        else {
            return Err("Map output requires a backed PE section".into());
        };
        let section_index = section_index(section)?;
        let section = image
            .pe_sections()
            .get(section_index)
            .ok_or("Map output requires a backed PE section")?;
        let symbol = record
            .value
            .text()
            .ok_or("Map output requires a symbol name")?;
        sections
            .entry(section_index)
            .or_insert_with(|| SectionSymbols {
                section,
                entries: Vec::new(),
            })
            .entries
            .push((offset, symbol));
    }
    Ok(sections.into_values().collect())
}

fn write_gnu(
    output: &mut String,
    image: &Executable,
    base: VirtualAddress,
    sections: Vec<SectionSymbols<'_>>,
) -> Result<(), String> {
    let target = match (image.format, image.machine) {
        (BinaryFormat::Pe32, Machine::X86) => "pei-i386",
        (BinaryFormat::Pe64, Machine::X86_64) => "pei-x86-64",
        _ => return Err("GNU map output requires a PE32 x86 or PE32+ x86-64 image".into()),
    };
    let base = base.get();
    write!(
        output,
        "hiewbie annotations\r\n\r\n{GNU_HEADER}\r\n\r\n                0x{base:X} __image_base__ = 0x{base:X}\r\n",
    )
    .expect("write to string");
    for group in sections {
        let section = group.section;
        let start = base
            .checked_add(section.rva.get())
            .ok_or("GNU map section address exceeds the PE address space")?;
        write!(
            output,
            "\r\n{} 0x{start:X} 0x{:X}\r\n",
            section.name, section.raw_size
        )
        .expect("write to string");
        for (offset, name) in group.entries {
            let address = start
                .checked_add(u64::from(offset))
                .ok_or("GNU map symbol address exceeds the PE address space")?;
            write!(output, "                0x{address:X} {name}\r\n").expect("write to string");
        }
    }
    write!(output, "\r\nOUTPUT(hiewbie-annotations.exe {target})\r\n").expect("write to string");
    Ok(())
}

fn write_lld(output: &mut String, sections: Vec<SectionSymbols<'_>>) -> Result<(), &'static str> {
    output.push_str("Address  Size     Align Out     In      Symbol\r\n");
    for group in sections {
        let section = group.section;
        let start = section.rva.get();
        let size = section.virtual_size;
        let name = &section.name;
        write!(
            output,
            "{start:08x} {size:08x}     1 {name}\r\n{start:08x} {size:08x}     1         hiewbie:({name})\r\n"
        )
        .expect("write to string");
        for (offset, name) in group.entries {
            let rva = start
                .checked_add(u64::from(offset))
                .ok_or("LLD map symbol RVA exceeds the PE address space")?;
            write!(
                output,
                "{rva:08x} 00000000     0                 {name}\r\n"
            )
            .expect("write to string");
        }
    }
    Ok(())
}

fn section_index(section: u16) -> Result<usize, &'static str> {
    usize::from(section)
        .checked_sub(1)
        .ok_or("Map output requires a backed PE section")
}

#[cfg(test)]
mod tests {
    use super::super::{ImportChoice, parse, parse_linker_map};
    use super::*;
    use crate::{
        Document, Editor, MemorySource,
        annotations::AnnotationDomain,
        symbol_fixtures::{pe64, put32},
    };

    const INPUT: &[u8] = b"00000200 entry\n.00000001`4000104A __image_base__\n";
    const GNU: &[u8] = concat!(
        "hiewbie annotations\r\n\r\n",
        "Linker script and memory map\r\n\r\n",
        "                0x140000000 __image_base__ = 0x140000000\r\n\r\n",
        ".text 0x140001000 0x600\r\n",
        "                0x140001000 entry\r\n",
        "                0x14000104A __image_base__\r\n\r\n",
        "OUTPUT(hiewbie-annotations.exe pei-x86-64)\r\n",
    )
    .as_bytes();
    const LLD: &[u8] = concat!(
        "Address  Size     Align Out     In      Symbol\r\n",
        "00001000 000005fa     1 .text\r\n",
        "00001000 000005fa     1         hiewbie:(.text)\r\n",
        "00001000 00000000     0                 entry\r\n",
        "0000104a 00000000     0                 __image_base__\r\n",
    )
    .as_bytes();

    fn image_with_hex_section_size() -> Vec<u8> {
        let mut bytes = pe64();
        // Set the .text VirtualSize so that its map field contains hex letters.
        put32(&mut bytes, 0x190, 0x5fa);
        bytes
    }

    fn editor_with_names(input: &[u8]) -> Editor<MemorySource> {
        let mut editor = Editor::new(
            Document::new(MemorySource::new(image_with_hex_section_size())),
            false,
        );
        let preview = editor
            .preview_name_transfer(parse(input, NameFormat::Namet).unwrap())
            .unwrap();
        editor
            .apply_name_transfer(&preview, ImportChoice::Merge)
            .unwrap();
        editor
    }

    #[test]
    fn both_writers_round_trip_canonical_symbols_and_preserve_byte_coordinates() {
        let mut source = editor_with_names(INPUT);
        for (format, expected) in [(NameFormat::GnuMap, GNU), (NameFormat::LldMap, LLD)] {
            let bytes = source.export_names(format).unwrap();
            assert_eq!(bytes, expected, "{format:?}");
            let mut reopened = Editor::new(
                Document::new(MemorySource::new(image_with_hex_section_size())),
                false,
            );
            let preview = reopened
                .preview_name_transfer(parse_linker_map(&bytes).unwrap())
                .unwrap();
            assert_eq!(
                preview
                    .rows()
                    .map(|(anchor, value)| (
                        anchor.domain,
                        anchor.address,
                        anchor.offset.expect("file-backed fixture"),
                        value.text().unwrap(),
                    ))
                    .collect::<Vec<_>>(),
                [
                    (AnnotationDomain::Virtual, 0x1_4000_1000, 0x200, "entry"),
                    (
                        AnnotationDomain::Virtual,
                        0x1_4000_104a,
                        0x24a,
                        "__image_base__"
                    ),
                ],
            );
            reopened
                .apply_name_transfer(&preview, ImportChoice::Merge)
                .unwrap();
            assert_eq!(reopened.export_names(format).unwrap(), bytes);
        }
    }

    #[test]
    fn checks_text_against_the_selected_map_grammar_before_export() {
        let mut names = editor_with_names(b"0200 function with spaces\n");
        assert!(
            names
                .export_names(NameFormat::GnuMap)
                .unwrap_err()
                .contains("names with spaces")
        );
        let lld = names.export_names(NameFormat::LldMap).unwrap();
        let preview = names
            .preview_name_transfer(parse(&lld, NameFormat::LldMap).unwrap())
            .unwrap();
        assert_eq!(
            preview.rows().next().unwrap().1.text(),
            Some("function with spaces")
        );

        let mut names = editor_with_names(b"0200 trailing space \n");
        assert!(
            names
                .export_names(NameFormat::LldMap)
                .unwrap_err()
                .contains("surrounding spaces")
        );
        for input in [&b"0200 *comment\n"[..], b"0200 Caf\x82\n"] {
            let mut names = editor_with_names(input);
            assert!(names.export_names(NameFormat::GnuMap).is_err());
            assert!(names.export_names(NameFormat::LldMap).is_err());
            assert!(names.export_names(NameFormat::Namet).is_ok());
        }
    }
}
