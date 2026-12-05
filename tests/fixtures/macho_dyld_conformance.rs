//! Known-answer Mach-O loader records shared by native and WebAssembly replay.

use super::dyld_fixture as f;

use hiewbie_core::formats::{VirtualAddress, inspect};
use hiewbie_core::symbols::{SymbolKind, SymbolTarget};
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ReferenceListProgress, SearchProgress,
    ViewMode, symbols,
};

pub fn check_threaded_binds() -> usize {
    let original = f::threaded();
    let file = |offset: usize| FileOffset::new(offset as u64);
    let mut document = Document::new(MemorySource::new(original.clone()));
    let image = inspect(&mut document, None).unwrap().unwrap();
    let table = symbols::inspect(&mut document, &image).unwrap();
    let at = |offset| {
        table
            .entries
            .iter()
            .find(|row| row.record.offset == file(offset))
            .unwrap_or_else(|| panic!("missing record at {offset:#x}: {:?}", table.notes))
    };
    let entry = at(f::THREADED_DO_BIND);
    assert_eq!(entry.name, "_threaded");
    assert_eq!(entry.record.len, 1);
    assert_eq!(entry.target, SymbolTarget::Unavailable);
    assert_eq!(entry.ordinal, Some(1));
    assert!(
        entry
            .detail
            .contains("addend -6; runtime value unavailable; weak import")
    );
    let binding = at(f::THREADED_SLOT);
    assert_eq!(binding.record.len, 8);
    assert_eq!(binding.name, entry.name);
    assert_eq!(binding.library, entry.library);
    assert_eq!(
        binding.target,
        SymbolTarget::ImportSlot(VirtualAddress::new(f::BASE + f::THREADED_SLOT as u64))
    );
    assert!(
        binding
            .detail
            .contains("table addend -6; pointer addend -3")
    );
    assert_eq!(
        at(f::THREADED_SLOT + 8).target.file_offset(&image),
        Ok(file(f::CODE))
    );
    let auth = at(f::THREADED_SECOND_PAGE);
    assert_eq!(auth.target, SymbolTarget::Unavailable);
    assert!(
        auth.detail
            .contains("authenticated key 2, diversity 0x1234, address diversity true")
    );
    let auth_bind = at(f::THREADED_SECOND_PAGE + 8);
    assert_eq!(auth_bind.name, "_threaded");
    assert!(
        auth_bind
            .detail
            .contains("authenticated key 1, diversity 0x8765")
    );

    let mut editor = Editor::new(document, false);
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    for (target, slot) in [
        (f::CODE, f::THREADED_SLOT + 8),
        (f::CODE + 4, f::THREADED_SECOND_PAGE),
    ] {
        editor.dispatch(Command::Goto(file(target))).unwrap();
        assert_eq!(
            find_reference(&mut editor),
            SearchProgress::Found(file(slot))
        );
        let hit = editor.reference_relocation().unwrap();
        assert_eq!(hit.source.offset, file(slot));
        assert_eq!(hit.record.offset, file(slot));
        assert_eq!(hit.destination.get(), f::BASE + target as u64);
        assert_eq!(hit.bytes(), &original[slot..slot + 8]);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), file(target));
    }
    let target = file(f::CODE + 4);
    let slot = file(f::THREADED_SECOND_PAGE);
    editor
        .document_mut()
        .overwrite(slot, &0x800d_1234_0000_2900u64.to_le_bytes())
        .unwrap();
    assert_eq!(find_reference(&mut editor), SearchProgress::NotFound);
    assert_eq!(editor.cursor(), target);
    assert!(editor.document_mut().undo().unwrap());
    assert_eq!(find_reference(&mut editor), SearchProgress::Found(slot));
    assert_eq!(
        editor.reference_relocation().unwrap().bytes(),
        &original[f::THREADED_SECOND_PAGE..f::THREADED_SECOND_PAGE + 8]
    );

    let mut cases = 1;
    for (bad_word, reason) in [
        (0x400f_fffd_0000_0001, "bind import ordinal is invalid"),
        (
            0x400f_fffd_0001_0000,
            "reserved Mach-O chained pointer bits",
        ),
        (0x7ff8_0000_0000_0000, "crosses its page"),
    ] {
        let mut bytes = original.clone();
        f::put64(&mut bytes, f::THREADED_SLOT, bad_word);
        let mut document = Document::new(MemorySource::new(bytes));
        let image = inspect(&mut document, None).unwrap().unwrap();
        let table = symbols::inspect(&mut document, &image).unwrap();
        assert!(
            table.notes.iter().any(|note| note.contains(reason)),
            "{:?}",
            table.notes
        );
        assert!(
            !table
                .entries
                .iter()
                .any(|row| row.record.offset == file(f::THREADED_SLOT))
        );
        assert!(
            table
                .entries
                .iter()
                .any(|row| row.record.offset == file(f::THREADED_SECOND_PAGE))
        );
        assert!(table.entries.iter().any(|row| row.name == "_def"));
        let mut editor = Editor::new(document, false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor.dispatch(Command::Goto(file(f::CODE + 4))).unwrap();
        assert_eq!(
            find_reference(&mut editor),
            SearchProgress::Found(file(f::THREADED_SECOND_PAGE))
        );
        cases += 1;
    }
    for (offset, replacement, reason) in [
        (8, 0, "unsupported Mach-O threaded bind encoding"),
        (f::BIND + 1, 0, "target exceeds its table"),
        (f::BIND + 14, 0x52, "explicit ordinal or pointer type"),
        (
            f::BIND + 24,
            0x10,
            "duplicate Mach-O threaded bind page start",
        ),
        (
            f::THREADED_DATA + 60,
            5,
            "requires a writable non-executable segment",
        ),
    ] {
        let mut bytes = original.clone();
        bytes[offset] = replacement;
        let mut document = Document::new(MemorySource::new(bytes));
        let image = inspect(&mut document, None).unwrap().unwrap();
        let table = symbols::inspect(&mut document, &image).unwrap();
        assert!(
            table.notes.iter().any(|note| note.contains(reason)),
            "{:?}",
            table.notes
        );
        assert!(
            !table
                .entries
                .iter()
                .any(|row| row.record.offset == file(f::THREADED_SLOT))
        );
        assert!(table.entries.iter().any(|row| row.name == "_def"));
        cases += 1;
    }
    cases
}

pub fn check_segmented_chains() -> usize {
    let original = f::segmented();
    let file = |offset: usize| FileOffset::new(offset as u64);
    let mut document = Document::new(MemorySource::new(original.clone()));
    let image = inspect(&mut document, None).unwrap().unwrap();
    let table = symbols::inspect(&mut document, &image).unwrap();
    let rebase = |slot| {
        table
            .entries
            .iter()
            .find(|row| row.record.offset == file(slot))
            .unwrap()
    };
    let direct = rebase(f::SLOT);
    assert_eq!(direct.record.len, 8);
    assert_eq!(
        direct.target.file_offset(&image),
        Ok(file(f::TARGET_FILE + 0x28))
    );
    assert!(direct.detail.contains("segment 1, offset 0x28"));
    let authenticated = rebase(f::SLOT + 12);
    assert_eq!(authenticated.record.len, 8);
    assert_eq!(authenticated.target, SymbolTarget::Unavailable);
    assert!(authenticated.detail.contains("segment 1, offset 0x30"));
    assert!(
        authenticated
            .detail
            .contains("authenticated key 2, diversity 0x1234, address diversity true")
    );
    let end = rebase(f::SLOT + 20);
    assert_eq!(end.target, SymbolTarget::Unavailable);
    assert_eq!(
        image.va_to_file(VirtualAddress::new(f::TARGET_VM + 0x100)),
        Ok(file(f::NEXT_FILE)),
        "the same numeric address is backed in a different segment"
    );
    assert_eq!(
        rebase(f::NEXT_FILE).target.file_offset(&image),
        Ok(file(f::TARGET_FILE + 0x48))
    );

    let mut editor = Editor::new(document, false);
    for (delta, slot) in [(0x28, f::SLOT), (0x30, f::SLOT + 12)] {
        let preferred = VirtualAddress::new(f::TARGET_VM + delta as u64);
        let target = file(f::TARGET_FILE + delta);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor.dispatch(Command::Goto(target)).unwrap();
        assert_eq!(
            find_reference(&mut editor),
            SearchProgress::Found(file(slot))
        );
        let hit = editor.reference_relocation().unwrap();
        assert_eq!(hit.source.offset, file(slot));
        assert_eq!(hit.record.offset, file(slot));
        assert_eq!(hit.bytes(), &original[slot..slot + 8]);
        assert_eq!(hit.destination, preferred);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), target);
    }
    let target = file(f::TARGET_FILE + 0x30);
    let auth_slot = file(f::SLOT + 12);
    editor
        .document_mut()
        .overwrite(auth_slot, &0x8015_1234_1000_0090u64.to_le_bytes())
        .unwrap();
    assert_eq!(find_reference(&mut editor), SearchProgress::NotFound);
    assert_eq!(editor.cursor(), target);
    assert!(editor.document_mut().undo().unwrap());
    assert_eq!(
        find_reference(&mut editor),
        SearchProgress::Found(auth_slot)
    );

    let mut cases = 1;
    for (first, reason) in [
        ((3 << 51) | (15 << 28) | 0x28, "target segment index"),
        (
            (3 << 51) | (1 << 28) | 0x101,
            "target offset exceeds its segment",
        ),
        (
            (3 << 51) | (1 << 32) | (1 << 28) | 0x28,
            "reserved Mach-O chained pointer bits",
        ),
        (
            (1 << 51) | (1 << 28) | 0x28,
            "overlapping or repeated Mach-O chained pointer",
        ),
        ((0x800 << 51) | (1 << 28) | 0x28, "crosses its page"),
    ] {
        let mut bytes = original.clone();
        f::put64(&mut bytes, f::SLOT, first);
        let mut document = Document::new(MemorySource::new(bytes));
        let image = inspect(&mut document, None).unwrap().unwrap();
        let table = symbols::inspect(&mut document, &image).unwrap();
        assert!(
            table.notes.iter().any(|note| note.contains(reason)),
            "{:?}",
            table.notes
        );
        assert!(
            !table
                .entries
                .iter()
                .any(|row| row.record.offset == file(f::SLOT))
        );
        assert!(
            table
                .entries
                .iter()
                .any(|row| row.record.offset == file(f::NEXT_FILE)
                    && row.target.file_offset(&image) == Ok(file(f::TARGET_FILE + 0x48)))
        );
        cases += 1;
    }
    let mut bytes = original.clone();
    f::put64(&mut bytes, f::SLOT, (3 << 51) | (1 << 28) | 0x90);
    let mut document = Document::new(MemorySource::new(bytes));
    let image = inspect(&mut document, None).unwrap().unwrap();
    let table = symbols::inspect(&mut document, &image).unwrap();
    let zero_fill = table
        .entries
        .iter()
        .find(|row| row.record.offset == file(f::SLOT))
        .unwrap();
    assert_eq!(zero_fill.target, SymbolTarget::Unavailable);
    assert!(zero_fill.detail.contains("segment 1, offset 0x90"));
    cases + 1
}

pub fn check_firmware_chains() -> usize {
    let file = |offset: usize| FileOffset::new(offset as u64);
    for (format, vm_offsets) in [(5, false), (6, false), (6, true), (7, true)] {
        let bytes = f::firmware_chains(format, vm_offsets, true);
        let mut document = Document::new(MemorySource::new(bytes.clone()));
        let image = inspect(&mut document, None).unwrap().unwrap();
        let table = symbols::inspect(&mut document, &image).unwrap();
        let at = |offset| {
            table
                .entries
                .iter()
                .find(|row| row.record.offset == file(offset))
                .unwrap_or_else(|| panic!("missing firmware record {offset:#x}: {:?}", table.notes))
        };
        let header = at(f::FIRMWARE_TABLE);
        assert_eq!(header.record.len, 8);
        assert_eq!(header.name, "Firmware chain starts");
        assert!(header.detail.contains(if vm_offsets {
            "virtual offsets"
        } else {
            "file offsets"
        }));
        let start = at(f::FIRMWARE_TABLE + 8);
        assert_eq!(start.record.len, 4);
        assert_eq!(start.target, SymbolTarget::File(file(f::FIRMWARE_SLOT)));
        let width = if format == 5 { 4 } else { 8 };
        for (i, offset) in [f::FIRMWARE_SLOT, f::FIRMWARE_SLOT + 12]
            .into_iter()
            .enumerate()
        {
            let row = at(offset);
            assert_eq!(row.record.len, width);
            if format == 7 && i == 1 {
                assert_eq!(row.target, SymbolTarget::Unavailable);
                assert!(row.detail.contains("authenticated key 2, diversity 0x1234"));
            } else {
                assert_eq!(row.target.file_offset(&image), Ok(file(f::CODE + i * 4)));
            }
        }

        let mut editor = Editor::new(document, false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        for (i, offset) in [f::FIRMWARE_SLOT, f::FIRMWARE_SLOT + 12]
            .into_iter()
            .enumerate()
        {
            editor
                .dispatch(Command::Goto(file(f::CODE + i * 4)))
                .unwrap();
            assert_eq!(
                find_reference(&mut editor),
                SearchProgress::Found(file(offset))
            );
            let hit = editor.reference_relocation().unwrap();
            assert_eq!(hit.source.offset, file(offset));
            assert_eq!(hit.bytes(), &bytes[offset..offset + width as usize]);
            editor.dispatch(Command::ReturnNavigation).unwrap();
        }
        assert_eq!(editor.document().source().as_slice(), &bytes);
    }

    for (index, word, diagnostic) in [
        (
            f::FIRMWARE_TABLE + 4,
            u32::MAX,
            "invalid Mach-O firmware chain start count",
        ),
        (f::FIRMWARE_TABLE + 8, 0x3000, "lacks file backing"),
        (
            f::FIRMWARE_SLOT + 4,
            1 << 19,
            "overlapping or repeated Mach-O firmware chain slot",
        ),
        (f::FIRMWARE_SLOT + 4, 1 << 31, "no bind ordinal table"),
    ] {
        let mut bytes = f::firmware_chains(6, false, true);
        f::put32(&mut bytes, index, word);
        let mut document = Document::new(MemorySource::new(bytes));
        let image = inspect(&mut document, None).unwrap().unwrap();
        let table = symbols::inspect(&mut document, &image).unwrap();
        assert!(
            table.notes.iter().any(|note| note.contains(diagnostic)),
            "{:?}",
            table.notes
        );
        assert!(table.entries.iter().all(|row| row.name != "Rebase"));
        assert!(
            image
                .records
                .iter()
                .any(|row| { row.name.contains("__chain_starts") && row.target.is_some() })
        );
    }
    8
}

pub fn check_cache_chains() -> usize {
    let file = |offset: usize| FileOffset::new(offset as u64);
    for (format, width, delta, slots) in [
        (
            4,
            4,
            3,
            [
                (f::SLOT, "shared-cache offset 0x400", ""),
                (f::SLOT + 12, "shared-cache offset 0x1400", ""),
            ],
        ),
        (
            8,
            8,
            3,
            [
                (f::SLOT + 4, "kernel-cache level 2, offset 0x400", ""),
                (
                    f::SLOT + 16,
                    "kernel-cache level 3, offset 0x404",
                    "authenticated key 1, diversity 0x1234, address diversity true",
                ),
            ],
        ),
        (
            11,
            8,
            15,
            [
                (f::SLOT + 1, "kernel-cache level 2, offset 0x400", ""),
                (f::SLOT + 16, "kernel-cache level 0, offset 0x1400", ""),
            ],
        ),
        (
            13,
            8,
            2,
            [
                (f::SLOT, "shared-cache offset 0x200000400", "high byte 0xA5"),
                (
                    f::SLOT + 16,
                    "shared-cache offset 0x300000404",
                    "authenticated key 2, diversity 0x1234, address diversity true",
                ),
            ],
        ),
    ] {
        let bytes = f::cache_chains(format);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        editor.refresh_symbols();
        for (index, (offset, address, detail)) in slots.into_iter().enumerate() {
            let table = editor.symbols().unwrap();
            let (symbol, row) = table
                .entries
                .iter()
                .enumerate()
                .find(|(_, row)| row.record.offset == file(offset))
                .unwrap_or_else(|| {
                    panic!(
                        "missing format {format} slot at {offset:#x}: {:?}",
                        table.notes
                    )
                });
            assert_eq!(row.kind, SymbolKind::Fixup);
            assert_eq!(row.name, "Cache rebase");
            assert_eq!(row.record.len, width);
            assert_eq!(row.target, SymbolTarget::Unavailable);
            assert!(row.detail.contains(address), "{}", row.detail);
            if detail.is_empty() {
                assert!(!row.detail.contains("authenticated key"));
            } else {
                assert!(row.detail.contains(detail), "{}", row.detail);
            }
            assert!(row.detail.contains("external cache base required"));
            if index == 0 {
                assert!(row.detail.contains(&format!("next delta units {delta}")));
            }
            let cursor = editor.cursor();
            assert!(editor.dispatch(Command::GotoSymbol(symbol)).is_err());
            assert_eq!(editor.cursor(), cursor);
            editor.dispatch(Command::GotoSymbolRecord(symbol)).unwrap();
            assert_eq!(editor.cursor(), file(offset));
        }
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor.dispatch(Command::Goto(file(f::CODE))).unwrap();
        assert_eq!(find_reference(&mut editor), SearchProgress::NotFound);
        assert!(editor.reference_hit().is_none());
        assert_eq!(editor.document().source().as_slice(), &bytes);
        assert!(!editor.document().is_dirty());
    }
    let mut bytes = f::cache_chains(11);
    f::put64(&mut bytes, f::SLOT + 1, (7 << 51) | 0x400);
    let mut document = Document::new(MemorySource::new(bytes));
    let image = inspect(&mut document, None).unwrap().unwrap();
    let table = symbols::inspect(&mut document, &image).unwrap();
    assert!(
        table
            .notes
            .iter()
            .any(|note| note.contains("overlapping or repeated Mach-O chained pointer"))
    );
    assert!(!table.entries.iter().any(|row| row.name == "Cache rebase"));

    let mut bytes = f::segmented();
    f::put16(&mut bytes, f::CHAIN + 72 + 6, 13);
    f::put64(&mut bytes, f::NEXT_FILE, 0x9000);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor
        .dispatch(Command::Goto(file(f::TARGET_FILE + 0x28)))
        .unwrap();
    assert_eq!(
        find_reference(&mut editor),
        SearchProgress::Found(file(f::SLOT))
    );
    assert_eq!(
        editor.reference_relocation().unwrap().record.offset,
        file(f::SLOT)
    );
    6
}

pub fn check_four_byte_chains() -> usize {
    let file = |offset: usize| FileOffset::new(offset as u64);
    let mut cases = 0;
    for format in [5, 7, 10] {
        let bytes = f::four_byte_chains(format);
        let mut document = Document::new(MemorySource::new(bytes.clone()));
        let image = inspect(&mut document, None).unwrap().unwrap();
        let table = symbols::inspect(&mut document, &image).unwrap();
        let at = |offset| {
            table
                .entries
                .iter()
                .find(|row| row.record.offset == file(offset))
                .unwrap_or_else(|| {
                    panic!(
                        "missing format {format} row at {offset:#x}: {:?}",
                        table.notes
                    )
                })
        };
        let (width, base, first, second) = if format == 5 {
            (4, 0x1000, f::SLOT, f::SLOT + 132)
        } else {
            (8, f::BASE, f::SLOT + 4, f::SLOT + 28)
        };
        let direct = at(first);
        assert_eq!(direct.record.len, width);
        assert_eq!(direct.kind, SymbolKind::Fixup);
        assert_eq!(direct.target.file_offset(&image), Ok(file(f::CODE)));
        let direct_delta = if format == 5 { 33 } else { 3 };
        assert!(
            direct
                .detail
                .contains(&format!("next delta units {direct_delta}"))
        );
        let following = at(second);
        assert_eq!(following.record.len, width);
        if format == 5 {
            assert_eq!(following.target.file_offset(&image), Ok(file(f::CODE + 4)));
        } else {
            let bind = at(f::SLOT + 16);
            assert_eq!(bind.kind, SymbolKind::Import);
            assert_eq!(bind.name, "_target");
            assert_eq!(bind.target.file_offset(&image), Ok(file(f::SLOT + 16)));
            assert!(
                bind.detail
                    .contains("pointer addend -3; runtime value unavailable")
            );
            assert_eq!(following.target, SymbolTarget::Unavailable);
            assert!(
                following
                    .detail
                    .contains("authenticated key 2, diversity 0x1234, address diversity true")
            );
            let auth_bind = at(f::SLOT + 40);
            assert_eq!(auth_bind.target.file_offset(&image), Ok(file(f::SLOT + 40)));
            assert!(
                auth_bind
                    .detail
                    .contains("authenticated key 1, diversity 0x8765")
            );
        }

        let mut editor = Editor::new(document, false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        for (target, stored) in [(f::CODE, first), (f::CODE + 4, second)] {
            editor.dispatch(Command::Goto(file(target))).unwrap();
            assert_eq!(
                find_reference(&mut editor),
                SearchProgress::Found(file(stored))
            );
            let hit = editor.reference_relocation().unwrap();
            assert_eq!(hit.source.offset, file(stored));
            assert_eq!(hit.record, hit.source);
            assert_eq!(hit.destination.get(), base + target as u64);
            assert_eq!(hit.bytes(), &bytes[stored..stored + width as usize]);
            editor.dispatch(Command::ReturnNavigation).unwrap();
            assert_eq!(editor.cursor(), file(target));
        }
        assert_eq!(editor.document().source().as_slice(), &bytes);
        assert!(!editor.document().is_dirty());
        cases += 1;
    }

    for format in [7, 10] {
        let original = f::four_byte_chains(format);
        let first = f::SLOT + 4;
        let target = if format == 10 { f::BASE } else { 0 } + f::CODE as u64;
        for (word, reason) in [
            (
                (1 << 51) | target,
                "overlapping or repeated Mach-O chained pointer",
            ),
            ((0x200 << 51) | target, "crosses its page"),
        ] {
            let mut bytes = original.clone();
            f::put64(&mut bytes, first, word);
            let mut document = Document::new(MemorySource::new(bytes));
            let image = inspect(&mut document, None).unwrap().unwrap();
            let table = symbols::inspect(&mut document, &image).unwrap();
            assert!(
                table.notes.iter().any(|note| note.contains(reason)),
                "{:?}",
                table.notes
            );
            assert!(
                !table
                    .entries
                    .iter()
                    .any(|row| row.record.offset == file(first))
            );
            assert!(table.entries.iter().any(|row| row.name == "_def"));
            cases += 1;
        }

        // Swapping the two formats' untagged domains leaves the word visible
        // without assigning a file target or an F6 hit to the wrong address.
        let mut wrong_domain = original.clone();
        let other_target = if format == 7 { f::BASE } else { 0 } + f::CODE as u64;
        f::put64(&mut wrong_domain, first, (3 << 51) | other_target);
        let mut document = Document::new(MemorySource::new(wrong_domain));
        let image = inspect(&mut document, None).unwrap().unwrap();
        let table = symbols::inspect(&mut document, &image).unwrap();
        let row = table
            .entries
            .iter()
            .find(|row| row.record.offset == file(first))
            .unwrap();
        assert_eq!(row.target, SymbolTarget::Unavailable);
        let mut editor = Editor::new(document, false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor.dispatch(Command::Goto(file(f::CODE))).unwrap();
        assert_eq!(find_reference(&mut editor), SearchProgress::NotFound);
        cases += 1;

        let mut wrong_cpu = original;
        f::put32(&mut wrong_cpu, 4, 0x0100_0007);
        let mut document = Document::new(MemorySource::new(wrong_cpu));
        let image = inspect(&mut document, None).unwrap().unwrap();
        let table = symbols::inspect(&mut document, &image).unwrap();
        let descriptor_name = format!("Pointer format {format}");
        let row = table
            .entries
            .iter()
            .find(|row| row.name == descriptor_name)
            .unwrap();
        assert_eq!(row.record.offset, file(f::CHAIN + 40));
        assert_eq!(row.record.len, 24);
        assert_eq!(row.target, SymbolTarget::Unavailable);
        assert!(
            !table
                .entries
                .iter()
                .any(|row| row.record.offset == file(first))
        );
        cases += 1;
    }
    cases
}

pub fn check_independent_chains() -> usize {
    let mut cases = 0;
    let valid = f::chained_zlib_pool(1);
    let pool_bytes = u32::from_le_bytes(
        valid[f::CHAIN_COMMAND + 12..f::CHAIN_COMMAND + 16]
            .try_into()
            .unwrap(),
    ) - 68;
    let mut corrupt = valid.clone();
    corrupt[f::POOL + pool_bytes as usize - 1] ^= 1;
    let mut truncated = valid.clone();
    f::put32(&mut truncated, f::CHAIN_COMMAND + 12, 68 + pool_bytes - 1);
    let mut trailing = valid.clone();
    f::put32(&mut trailing, f::CHAIN_COMMAND + 12, 68 + pool_bytes + 1);
    for (bytes, problem, pool_length) in [
        (valid, None, pool_bytes),
        (
            corrupt,
            Some("corrupt Mach-O zlib symbol pool or checksum"),
            pool_bytes,
        ),
        (
            truncated,
            Some("truncated Mach-O zlib symbol pool"),
            pool_bytes - 1,
        ),
        (
            trailing,
            Some("trailing bytes in Mach-O zlib symbol pool"),
            pool_bytes + 1,
        ),
        (
            f::chained_zlib_pool(0x5678),
            Some("unsupported Mach-O chained symbol pool encoding"),
            pool_bytes,
        ),
        (
            overlong_name(),
            Some("overlong or unterminated Mach-O dyld name"),
            0,
        ),
    ] {
        let slot_file = FileOffset::new(f::SLOT as u64);
        let rebase_file = FileOffset::new(f::SLOT as u64 + 8);
        let code_file = FileOffset::new(f::CODE as u64);
        let slot = VirtualAddress::new(f::BASE + slot_file.get());
        let origin = f::CODE + 0x20;
        let binding_origin = origin + 8;
        let mut bytes = bytes;
        bytes[origin..origin + 2].copy_from_slice(&[0xff, 0x25]);
        f::put32(&mut bytes, origin + 2, (f::SLOT + 8 - origin - 6) as u32);
        bytes[binding_origin..binding_origin + 2].copy_from_slice(&[0xff, 0x25]);
        f::put32(
            &mut bytes,
            binding_origin + 2,
            (f::SLOT - binding_origin - 6) as u32,
        );

        let mut document = Document::new(MemorySource::new(bytes.clone()));
        let image = inspect(&mut document, None).unwrap().unwrap();
        let table = symbols::inspect(&mut document, &image).unwrap();
        if let Some(problem) = problem {
            assert!(
                table.notes.iter().any(|note| note.contains(problem)),
                "{:?}",
                table.notes
            );
        } else {
            assert!(
                table
                    .notes
                    .iter()
                    .all(|note| note.contains("No Mach-O LC_SYMTAB")),
                "{:?}",
                table.notes
            );
        }
        let binding = table
            .entries
            .iter()
            .find(|row| row.record.offset == slot_file)
            .unwrap();
        assert_eq!(binding.kind, SymbolKind::Import);
        assert_eq!(
            binding.name,
            if problem.is_none() {
                "_target"
            } else {
                "Import #0"
            }
        );
        assert_eq!(binding.record.len, 8);
        assert_eq!(binding.target, SymbolTarget::ImportSlot(slot));
        assert_eq!(binding.ordinal, Some(1));
        assert_eq!(
            binding.detail.contains("name unavailable"),
            problem.is_some()
        );
        let original = table
            .entries
            .iter()
            .find(|row| row.record.offset.get() == (f::CHAIN + 64) as u64)
            .unwrap();
        assert_eq!(original.name, binding.name);
        assert_eq!(original.record.len, 4);
        assert_eq!(original.target, SymbolTarget::Unavailable);
        let rebase = table
            .entries
            .iter()
            .find(|row| row.record.offset == rebase_file)
            .unwrap();
        assert_eq!(rebase.name, "Rebase");
        assert_eq!(rebase.target.file_offset(&image), Ok(code_file));
        if pool_length != 0 {
            let name = if problem.is_none() {
                "Zlib chained symbol pool"
            } else {
                "Opaque chained symbol pool"
            };
            let pool = table.entries.iter().find(|row| row.name == name).unwrap();
            assert_eq!(pool.record.offset, FileOffset::new(f::POOL as u64));
            assert_eq!(pool.record.len, u64::from(pool_length));
            assert_eq!(pool.target, SymbolTarget::Unavailable);
        } else {
            let intact = table
                .entries
                .iter()
                .find(|row| row.name == "_intact")
                .unwrap();
            assert_eq!(intact.record.offset.get(), (f::CHAIN + 68) as u64);
            assert_eq!(intact.record.len, 4);
        }
        assert!(table.entries.iter().any(|row| row.name == "_def"));

        let mut editor = Editor::new(document, false);
        let origin = FileOffset::new(origin as u64);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(origin)).unwrap();
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), code_file);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), origin);
        editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
        assert_eq!(
            (editor.cursor(), editor.mode()),
            (rebase_file, ViewMode::Hex)
        );
        let binding_origin = FileOffset::new(binding_origin as u64);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(binding_origin)).unwrap();
        let history = editor.navigation_order();
        assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
        assert_eq!(
            (editor.cursor(), editor.mode()),
            (binding_origin, ViewMode::Code)
        );
        assert_eq!(editor.navigation_order(), history);
        editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
        assert_eq!((editor.cursor(), editor.mode()), (slot_file, ViewMode::Hex));
        editor.dispatch(Command::Goto(code_file)).unwrap();
        assert_eq!(
            find_reference(&mut editor),
            SearchProgress::Found(rebase_file)
        );
        let hit = editor.reference_relocation().unwrap();
        assert_eq!(hit.source.offset, rebase_file);
        assert_eq!(hit.record.offset, rebase_file);
        assert_eq!(hit.bytes(), &bytes[f::SLOT + 8..f::SLOT + 16]);
        editor.dispatch(Command::Goto(code_file)).unwrap();
        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: None,
            })
            .unwrap();
        let progress = (0..512).find_map(|_| {
            let progress = editor.step_reference_list(13).unwrap();
            (progress != ReferenceListProgress::Scanning).then_some(progress)
        });
        assert_eq!(progress, Some(ReferenceListProgress::Complete));
        assert!(
            editor
                .reference_list()
                .unwrap()
                .hits()
                .iter()
                .all(|hit| hit.source.offset != slot_file)
        );
        assert_eq!(editor.document().source().as_slice(), bytes);
        cases += 1;
    }
    cases
}

pub fn check_malformed_chain_imports() -> usize {
    let file = |offset: usize| FileOffset::new(offset as u64);
    let records = f::CHAIN + 64;
    let target = file(f::CODE);
    let bind = file(f::SLOT);
    let rebase = file(f::SLOT + 8);
    let branch = f::CODE + 0x20;
    let mut cases = 0;
    for (format, width, bad_record, problem) in [
        (1, 4, 9, "Mach-O dyld library ordinal is invalid"),
        (2, 8, 0xfc, "Mach-O dyld special library ordinal is invalid"),
        (
            3,
            16,
            1 | (1 << 17),
            "reserved Mach-O chained import bits are nonzero",
        ),
    ] {
        let mut bytes = f::modern(6);
        let pool = records + 2 * width;
        bytes[records..pool + 8].fill(0);
        f::put32(&mut bytes, f::CHAIN + 12, (pool - f::CHAIN) as u32);
        f::put32(&mut bytes, f::CHAIN + 16, 2);
        f::put32(&mut bytes, f::CHAIN + 20, format);
        f::put32(
            &mut bytes,
            f::CHAIN_COMMAND + 12,
            (pool + 8 - f::CHAIN) as u32,
        );
        f::put32(&mut bytes, records, bad_record);
        f::put32(&mut bytes, records + width, 1);
        bytes[pool..pool + 8].copy_from_slice(b"_target\0");
        f::put64(&mut bytes, f::SLOT + 8, (2 << 51) | f::CODE as u64);
        f::put64(&mut bytes, f::SLOT + 16, (1 << 63) | 1);
        for (start, slot) in [(branch, f::SLOT + 8), (branch + 8, f::SLOT)] {
            bytes[start..start + 2].copy_from_slice(&[0xff, 0x25]);
            f::put32(&mut bytes, start + 2, (slot - start - 6) as u32);
        }

        let mut document = Document::new(MemorySource::new(bytes.clone()));
        let image = inspect(&mut document, None).unwrap().unwrap();
        let table = symbols::inspect(&mut document, &image).unwrap();
        assert!(table.notes.iter().any(|note| note.contains(problem)));
        let at = |offset| {
            table
                .entries
                .iter()
                .find(|row| row.record.offset == offset)
                .unwrap()
        };
        let malformed = at(file(records));
        let binding = at(bind);
        for row in [malformed, binding] {
            assert_eq!(row.name, "Import #0");
            assert!(row.library.is_none() && row.ordinal.is_none());
            assert!(row.detail.contains(problem));
        }
        assert_eq!(malformed.record.len, width as u64);
        assert_eq!(malformed.target, SymbolTarget::Unavailable);
        assert_eq!(binding.record.len, 8);
        assert_eq!(binding.target.file_offset(&image), Ok(bind));
        assert_eq!(at(file(f::SLOT + 16)).name, "_target");
        assert_eq!(at(rebase).target.file_offset(&image), Ok(target));

        let mut editor = Editor::new(document, false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(file(branch))).unwrap();
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), target);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), file(branch));
        editor.dispatch(Command::Goto(file(branch + 8))).unwrap();
        let history = editor.navigation_order();
        assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
        assert_eq!(editor.cursor(), file(branch + 8));
        assert_eq!(editor.navigation_order(), history);
        editor.dispatch(Command::OpenBranchSlot(1)).unwrap();
        assert_eq!((editor.cursor(), editor.mode()), (bind, ViewMode::Hex));

        editor.dispatch(Command::Goto(target)).unwrap();
        assert_eq!(find_reference(&mut editor), SearchProgress::Found(rebase));
        let hit = editor.reference_relocation().unwrap();
        assert_eq!((hit.source.offset, hit.record.offset), (rebase, rebase));
        assert_eq!(hit.bytes(), &bytes[f::SLOT + 8..f::SLOT + 16]);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), target);
        assert!(!editor.document().is_dirty());
        cases += 1;
    }
    cases
}

fn find_reference(editor: &mut Editor<MemorySource>) -> SearchProgress {
    editor.dispatch(Command::FindReferences).unwrap();
    (0..1024)
        .find_map(|_| match editor.step_search(13).unwrap() {
            Some(SearchProgress::Pending { .. }) | None => None,
            result => result,
        })
        .expect("Mach-O reference scan completes")
}

fn overlong_name() -> Vec<u8> {
    let mut bytes = f::modern(6);
    let strings = f::POOL + 4;
    let second_name = symbols::MAX_SYMBOL_NAME_BYTES + 2;
    let intact = b"_intact\0";
    let end = strings + second_name + intact.len();
    bytes.resize(bytes.len().max(end), 0);
    f::put32(&mut bytes, f::CHAIN + 12, (strings - f::CHAIN) as u32);
    f::put32(&mut bytes, f::CHAIN + 16, 2);
    f::put32(&mut bytes, f::CHAIN + 68, 1 | (second_name as u32) << 9);
    bytes[strings..strings + second_name - 1].fill(b'x');
    bytes[strings + second_name..end].copy_from_slice(intact);
    let length = end - f::CHAIN;
    f::put32(&mut bytes, f::CHAIN_COMMAND + 12, length as u32);
    bytes
}
