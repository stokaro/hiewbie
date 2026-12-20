//! Byte searches are interactive commands and cannot be recorded in portable macros.
//! Use the headless editor on the same inputs as the PTY, ConPTY and browser runs.

use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, SearchProgress, SearchRepeat,
    SearchRequest, ViewMode,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct SearchCase {
    name: String,
    source: Vec<u8>,
    pattern: Vec<u8>,
    hits: Vec<u64>,
    goto_before_repeat: Option<u64>,
}

#[test]
fn shared_p0_search_and_repeat_preserve_source_and_transaction() {
    let cases: Vec<SearchCase> =
        serde_json::from_str(include_str!("../../../tests/fixtures/p0_search.json")).unwrap();
    assert_eq!(
        cases
            .iter()
            .map(|case| case.name.as_str())
            .collect::<Vec<_>>(),
        ["find", "cp866"]
    );
    for case in cases {
        let mut editor = Editor::new(Document::new(MemorySource::new(case.source.clone())), false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        assert!(case.hits.len() >= 2, "{}", case.name);
        editor.start_search(SearchRequest::bytes(case.pattern).unwrap());
        for (index, hit) in case.hits.into_iter().enumerate() {
            if index != 0 {
                if let Some(target) = case.goto_before_repeat {
                    editor
                        .dispatch(Command::Goto(FileOffset::new(target)))
                        .unwrap();
                    assert_eq!(editor.cursor(), FileOffset::new(target));
                }
                assert_eq!(editor.repeat_search(), SearchRepeat::Started);
            }
            let offset = FileOffset::new(hit);
            assert_eq!(
                editor.step_search(case.source.len()).unwrap(),
                Some(SearchProgress::Found(offset)),
                "{} hit {index}",
                case.name
            );
            assert_eq!(editor.cursor(), offset);
            assert_eq!(editor.mode(), ViewMode::Hex);
            assert!(!editor.is_editing());
            assert!(!editor.document().is_dirty());
            assert_eq!(editor.document().generation(), 0);
        }
        let mut observed = vec![0; case.source.len()];
        assert_eq!(
            editor
                .document_mut()
                .read_at(FileOffset::new(0), &mut observed)
                .unwrap(),
            case.source.len()
        );
        assert_eq!(observed, case.source);
    }
}
