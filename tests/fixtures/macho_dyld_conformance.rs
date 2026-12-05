//! Known-answer Mach-O loader records shared by native and WebAssembly replay.

#[path = "macho_dyld.rs"]
mod fixture;

use hiewbie_core::formats::{VirtualAddress, inspect};
use hiewbie_core::symbols::{SymbolKind, SymbolTarget};
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ReferenceListProgress, SearchProgress,
    ViewMode, symbols,
};

pub fn check_independent_chains() -> usize {
    use fixture as f;

    let mut cases = 0;
    for (bytes, problem, pool_length) in [
        (
            f::opaque_names(1),
            "unsupported Mach-O chained symbol pool encoding",
            16,
        ),
        (
            f::opaque_names(0x5678),
            "unsupported Mach-O chained symbol pool encoding",
            16,
        ),
        (
            overlong_name(),
            "overlong or unterminated Mach-O dyld name",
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
        assert!(
            table.notes.iter().any(|note| note.contains(problem)),
            "{:?}",
            table.notes
        );
        let binding = table
            .entries
            .iter()
            .find(|row| row.record.offset == slot_file)
            .unwrap();
        assert_eq!(binding.kind, SymbolKind::Import);
        assert_eq!(binding.name, "Import #0");
        assert_eq!(binding.record.len, 8);
        assert_eq!(binding.target, SymbolTarget::ImportSlot(slot));
        assert_eq!(binding.ordinal, Some(1));
        assert!(binding.detail.contains("name unavailable"));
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
            let pool = table
                .entries
                .iter()
                .find(|row| row.name == "Opaque chained symbol pool")
                .unwrap();
            assert_eq!(pool.record.offset, FileOffset::new(f::POOL as u64));
            assert_eq!(pool.record.len, pool_length);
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
        editor.dispatch(Command::FindReferences).unwrap();
        let result = (0..512).find_map(|_| match editor.step_search(13).unwrap() {
            Some(SearchProgress::Pending { .. }) | None => None,
            result => result,
        });
        assert_eq!(result, Some(SearchProgress::Found(rebase_file)));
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

fn overlong_name() -> Vec<u8> {
    use fixture as f;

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
