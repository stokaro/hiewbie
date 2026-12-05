//! Known answers for malformed PE export forwarders in native and WASM replay.

use super::pe_loader as fixture;
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ViewMode, symbols::SymbolTarget,
};

pub fn check() -> usize {
    let mut cases = 0;
    for bits in [32, 64] {
        for (byte, diagnostic) in [
            (b'A', "unterminated symbol name"),
            (0, "empty PE symbol name"),
        ] {
            let mut bytes = fixture::with_unterminated_forwarder(bits);
            bytes[0x7ff] = byte;
            let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            editor.refresh_symbols();
            let table = editor.symbols().unwrap();
            assert_eq!(table.pe_exports().len(), 4);
            let entry = table
                .pe_exports()
                .iter()
                .find(|entry| table.entries[entry.symbol_index].ordinal == Some(2))
                .unwrap();
            let index = entry.symbol_index;
            let row = &table.entries[index];
            assert_eq!(row.name, "route");
            assert!(entry.has_name);
            assert_eq!(entry.rva.get(), u64::from(fixture::rva(0x7ff)));
            assert_eq!(row.target, SymbolTarget::Unavailable);
            assert_eq!(row.record.offset, FileOffset::new(0x744));
            assert_eq!(row.record.len, 4);
            assert!(row.detail.contains(diagnostic), "{}", row.detail);
            assert!(entry.forwarder.is_none());
            assert!(
                table
                    .entries
                    .iter()
                    .any(|entry| entry.name == "named_symbol")
            );
            assert!(table.entries.iter().any(|entry| entry.name == "local"));
            let zulu = table
                .entries
                .iter()
                .position(|row| row.name == "zulu")
                .unwrap();

            let original_cursor = editor.cursor();
            let navigation_order = editor.navigation_order();
            assert!(editor.dispatch(Command::GotoSymbol(index)).is_err());
            assert_eq!(editor.cursor(), original_cursor);
            assert_eq!(editor.mode(), ViewMode::Code);
            assert_eq!(editor.navigation_order(), navigation_order);
            editor.dispatch(Command::GotoSymbolRecord(index)).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(0x744));
            editor.dispatch(Command::GotoSymbol(zulu)).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(0x240));
            assert!(!editor.document().is_dirty());
            cases += 1;
        }
    }
    cases
}
