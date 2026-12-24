use std::{cell::Cell, rc::Rc};

use hiewbie_core::formats::compressed::{DecodeSection, LogicalOffset};
use hiewbie_core::{Document, FileOffset, formats, symbols};

use crate::{source::Source, word};

pub(crate) fn check_pe_ordinary_import_recovery() -> usize {
    use crate::pe_loader as fixture;
    use hiewbie_core::MemorySource;

    let mut cases = 0;
    for bits in [32, 64] {
        for input in [
            fixture::with_empty_ordinary_dll_name(bits),
            fixture::with_unterminated_ordinary_iat(bits),
        ] {
            let mut document = Document::new(MemorySource::new(input));
            let image = formats::inspect(&mut document, None).unwrap().unwrap();
            let table = symbols::inspect(&mut document, &image).unwrap();
            let [first, damaged, last, delay] = table.pe_import_descriptors() else {
                panic!("missing independently checked PE DLL descriptors");
            };
            assert_eq!(table.entries[first.symbols.start].name, "alpha_fn");
            assert_eq!(damaged.symbols.len(), 1);
            let row = &table.entries[damaged.symbols.start];
            assert_eq!(row.record.offset, FileOffset::new(0x714));
            assert_eq!(row.record.len, 20);
            assert_eq!(row.target, symbols::SymbolTarget::Unavailable);
            let next = &table.entries[last.symbols.start];
            assert_eq!(next.name, "omega_fn");
            assert_eq!(next.target.file_offset(&image), Ok(FileOffset::new(0x780)));
            assert_eq!(table.entries[delay.symbols.start].name, "named_symbol");
            assert!(!document.is_dirty());
            cases += 1;
        }
    }
    cases
}

pub(crate) fn check_aarch64_ilp32_shared_slot() -> usize {
    use crate::corpus::ilp32_fixture;
    use hiewbie_core::MemorySource;

    let mut cases = 0;
    for big in [false, true] {
        let mut document = Document::new(MemorySource::new(ilp32_fixture::with_shared_slot(big)));
        let image = formats::inspect(&mut document, None).unwrap().unwrap();
        let table = symbols::inspect(&mut document, &image).unwrap();
        assert_eq!(table.dependencies[0].name, "libfixture.so");
        for (name, symbol, relocation) in [("core_call", 0x1d0, 0x2b0), ("core_data", 0x1e0, 0x2a0)]
        {
            let row = table.entries.iter().find(|row| row.name == name).unwrap();
            assert_eq!(row.target, symbols::SymbolTarget::Unavailable);
            assert_eq!(row.record.offset, FileOffset::new(symbol));
            assert_eq!(row.record.len, 16);
            assert!(
                row.detail
                    .contains(&format!("relocation record FO {relocation:016X}+C"))
            );
        }
        assert!(!document.is_dirty());
        cases += 1;
    }
    cases
}

pub(crate) fn check_coff_auxiliary_overrun() -> usize {
    use crate::pe_loader::coff_auxiliary as fixture;
    use hiewbie_core::MemorySource;

    let mut cases = 0;
    for bits in [32, 64] {
        for (original, name, target, offsets) in [
            (fixture::image(bits, true), "last", 0x200, &[][..]),
            (
                fixture::with_partial_auxiliary_group(bits),
                "long_final_symbol",
                0x280,
                &[0xa20, 0xa32][..],
            ),
        ] {
            let mut document = Document::new(MemorySource::new(original));
            let image = formats::inspect(&mut document, None).unwrap().unwrap();
            let table = symbols::inspect(&mut document, &image).unwrap();
            assert_eq!(table.entries.len(), 8);
            let owner = &table.entries[7];
            assert_eq!(owner.name, name);
            assert_eq!(owner.record.offset, FileOffset::new(0xa0e));
            assert_eq!(
                owner.target.file_offset(&image),
                Ok(FileOffset::new(target))
            );
            let auxiliaries = table.coff_auxiliaries(7);
            assert_eq!(auxiliaries.len(), offsets.len());
            for (record, &offset) in auxiliaries.iter().zip(offsets) {
                assert_eq!(record.record.offset, FileOffset::new(offset));
                assert_eq!(record.record.len, 18);
                assert_eq!(record.detail, "Raw auxiliary record");
            }
            assert!(!document.is_dirty());
            cases += 1;
        }
    }
    cases
}

pub(crate) fn check(data: &[u8]) {
    let format_limit = if data.starts_with(b"\x7fELF") {
        formats::MAX_ELF_STRUCTURE_READ_BYTES
    } else {
        formats::MAX_FORMAT_READ_BYTES
    };
    // Both a physically present input and a virtual sparse file are inspected.
    // Fuzzed count fields therefore cannot hide behind an early small-file EOF.
    for len in [data.len() as u64, word(data, 0).max(data.len() as u64)] {
        let read = Rc::new(Cell::new(0));
        let limit = Rc::new(Cell::new(format_limit));
        let source = Source {
            bytes: data,
            len,
            short: 1 + usize::from(data.last().copied().unwrap_or(0)),
            read: read.clone(),
            limit: limit.clone(),
        };
        let mut document = Document::new(source);
        let parsed = formats::inspect(&mut document, None);
        assert!(read.get() <= format_limit);
        if let Ok(Some(image)) = parsed {
            assert!(image.regions.len() <= formats::MAX_FORMAT_ENTRIES);
            assert!(image.fields.len() <= image.format.max_fields());
            assert!(image.slices.len() <= formats::MAX_FAT_SLICES);
            assert!(image.records.len() <= formats::MAX_FORMAT_RECORDS);
            assert!(image.notes.len() <= formats::MAX_FORMAT_NOTES);
            assert!(
                image
                    .notes
                    .iter()
                    .all(|note| note.len() <= formats::MAX_FORMAT_TEXT_BYTES)
            );
            for record in &image.records {
                assert!(record.name.len() <= formats::MAX_FORMAT_TEXT_BYTES);
                assert!(record.detail.len() <= formats::MAX_FORMAT_TEXT_BYTES);
                for range in [Some(record.record), record.target].into_iter().flatten() {
                    let start = u128::from(range.offset.get());
                    let end = start + u128::from(range.len);
                    let image_start = u128::from(image.slice.offset.get());
                    assert!(start >= image_start);
                    assert!(end <= image_start + u128::from(image.slice.len));
                }
                if let formats::StructureKind::PeDirectory {
                    index: 8,
                    address,
                    size,
                    point,
                } = record.kind
                {
                    assert!(record.target.is_none());
                    if let Some(point) = point {
                        assert_ne!(address, 0);
                        assert_eq!(size, 0);
                        assert!(image.slice.contains(point));
                        let va = image.rva_to_va(formats::Rva::new(address)).unwrap();
                        assert_eq!(image.file_to_va(point), Ok(va));
                        assert_eq!(image.va_to_file(va), Ok(point));
                    }
                }
            }
            let mut last_resource = None;
            for resource in image.pe_resources() {
                assert!(last_resource.is_none_or(|last| last < resource.record_index));
                last_resource = Some(resource.record_index);
                let row = &image.records[resource.record_index];
                assert_eq!(row.kind, formats::StructureKind::ResourceData);
                assert_eq!(row.record.len, 16);
                assert!(
                    row.target
                        .is_none_or(|target| target.len == u64::from(resource.size))
                );
            }
            assert_eq!(image.generation, 0);
            read.set(0);
            limit.set(symbols::MAX_SYMBOL_READ_BYTES);
            if let Ok(table) = symbols::inspect(&mut document, &image) {
                assert!(table.entries.len() <= symbols::MAX_SYMBOLS);
                assert!(table.notes.len() <= symbols::MAX_SYMBOL_NOTES);
                let descriptors = table.pe_import_descriptors();
                assert!(descriptors.len() <= symbols::MAX_SYMBOLS);
                let mut previous_end = 0;
                for descriptor in descriptors {
                    assert!(image.slice.contains(descriptor.record.offset));
                    assert!(descriptor.record.end().unwrap() <= image.slice.end().unwrap());
                    assert!(previous_end <= descriptor.symbols.start);
                    for symbol in &table.entries[descriptor.symbols.clone()] {
                        if symbol.kind == symbols::SymbolKind::Dependency {
                            assert_eq!(descriptor.kind, symbols::PeImportKind::Ordinary);
                            assert_eq!(symbol.record, descriptor.record);
                            assert_eq!(symbol.name, descriptor.name);
                        } else {
                            assert_eq!(symbol.library.as_deref(), Some(descriptor.name.as_str()));
                        }
                    }
                    previous_end = descriptor.symbols.end;
                }
                let exports = table.pe_exports();
                assert!(exports.len() <= table.entries.len());
                for pair in exports.windows(2) {
                    assert!(pair[0].symbol_index < pair[1].symbol_index);
                }
                for export in exports {
                    let row = &table.entries[export.symbol_index];
                    assert_eq!(row.kind, symbols::SymbolKind::Export);
                    if let Some(forwarder) = &export.forwarder {
                        assert!(!forwarder.is_empty());
                        let symbols::SymbolTarget::PeExportForwarder(source) = row.target else {
                            panic!("PE forwarder must keep its local source");
                        };
                        assert_eq!(
                            image
                                .rva_to_va(export.rva)
                                .and_then(|address| image.va_to_file(address)),
                            Ok(source.offset)
                        );
                    }
                }
                let auxiliary_text = table.entries.iter().enumerate().map(|(index, symbol)| {
                    let records = table.coff_auxiliaries(index);
                    let mut expected = symbol.record.end().unwrap();
                    for record in records {
                        assert_eq!(record.record.offset, expected);
                        // A symbol of a `/bigobj` file has 20 bytes.
                        assert_eq!(record.record.len, symbol.record.len);
                        assert!(image.slice.contains(record.record.offset));
                        expected = record.record.end().unwrap();
                        assert!(expected <= image.slice.end().unwrap());
                    }
                    records
                        .iter()
                        .map(|record| record.detail.len())
                        .sum::<usize>()
                });
                let text: usize = table
                    .entries
                    .iter()
                    .map(|symbol| {
                        symbol.name.len()
                            + symbol.library.as_ref().map_or(0, String::len)
                            + symbol.detail.len()
                    })
                    .chain(table.notes.iter().map(String::len))
                    .chain(auxiliary_text)
                    .chain(descriptors.iter().map(|descriptor| descriptor.name.len()))
                    .chain(
                        exports
                            .iter()
                            .filter_map(|export| export.forwarder.as_ref())
                            .map(String::len),
                    )
                    .sum();
                assert!(text <= symbols::MAX_SYMBOL_TEXT_BYTES);
                for symbol in &table.entries {
                    // The parser bounds source bytes. Lossy UTF-8 decoding
                    // can expand each invalid source byte into U+FFFD (3 bytes).
                    assert!(symbol.name.len() <= 3 * symbols::MAX_SYMBOL_NAME_BYTES);
                    assert!(
                        symbol.library.as_ref().is_none_or(|name| {
                            name.len() <= 3 * symbols::MAX_SYMBOL_NAME_BYTES
                        })
                    );
                    if let Ok(offset) = symbol.target.file_offset(&image) {
                        assert!(image.slice.contains(offset));
                    }
                }
            }
            assert!(read.get() <= symbols::MAX_SYMBOL_READ_BYTES);
            for descriptor in image.compressed_sections().iter().take(4) {
                const CAP: usize = 32 * 1024;
                if descriptor.payload.len > CAP as u64 || descriptor.decoded_len > CAP as u64 {
                    continue;
                }
                read.set(0);
                limit.set(CAP);
                let reference = image.compressed_section_ref(descriptor.index).unwrap();
                if let Ok(mut job) = DecodeSection::start(&image, reference) {
                    for _ in 0..64 {
                        match job.step(&mut document) {
                            Ok(None) => {}
                            Ok(Some(view)) => {
                                assert_eq!(view.source(), *descriptor);
                                assert_eq!(view.len() as u64, descriptor.decoded_len);
                                assert!(
                                    view.read(LogicalOffset::new(view.len() as u64), 1)
                                        .is_none()
                                );
                                break;
                            }
                            Err(_) => break,
                        }
                    }
                }
                assert!(read.get() <= CAP);
            }
            for reference in (0..image.records.len())
                .filter(|&index| {
                    image
                        .logical_target(index)
                        .is_some_and(|target| target.len <= 32 * 1024)
                })
                .filter_map(|index| image.linear_range_at_record(index, false))
                .take(4)
            {
                read.set(0);
                limit.set(256 * 1024);
                if let Ok(mut job) = formats::DecodeLinearRange::start(&image, reference) {
                    for _ in 0..64 {
                        match job.step(&mut document) {
                            Ok(None) => {}
                            Ok(Some(view)) => {
                                assert_eq!(view.len() as u64, view.location().len);
                                assert!(view.read(view.len(), 1).is_none());
                                let mut end = 0;
                                for part in view.parts() {
                                    assert_eq!(part.offset, end);
                                    end += part.len;
                                }
                                assert_eq!(end, view.len());
                                break;
                            }
                            Err(_) => break,
                        }
                    }
                }
                assert!(read.get() <= 256 * 1024);
            }
        }
        // Success, unknown magic and parse failure all preserve raw access.
        read.set(0);
        limit.set(data.len());
        let mut raw = vec![0; data.len()];
        assert_eq!(
            document.read_at(FileOffset::new(0), &mut raw).unwrap(),
            data.len()
        );
        assert_eq!(raw, data);
        assert_eq!(document.generation(), 0);
        assert!(!document.is_dirty());
        assert!(document.patches().unwrap().is_empty());
        // Fuzz the optional slice selector separately; invalid selectors must
        // also leave raw bytes untouched and remain within the format budget.
        read.set(0);
        limit.set(formats::MAX_FORMAT_READ_BYTES);
        let _ = formats::inspect(&mut document, Some(word(data, 8) as usize));
        assert_eq!(document.generation(), 0);
        assert!(!document.is_dirty());
    }
}
