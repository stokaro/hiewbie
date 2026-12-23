//! Version 2 of the format-view point: load checks, keys, prompts, proposals
//! and the records of a screen.

use hiewbie_core::extension_screen::{
    JumpMode, LinePart, LineRole, PartStyle, PromptKind, ScreenAction, WindowForm,
};
use hiewbie_core::extensions::{Contribution, ContributionPoint, Contributions, Edited, KeyLayer};
use hiewbie_core::formats::{FileRange, VirtualAddress};

use super::*;
use crate::screen::{ScreenRights, parse_screen_reply};

fn contributions() -> Contributions {
    Contributions {
        points: vec![Contribution {
            point: ContributionPoint::FormatView,
            version: 2,
        }],
        ..Contributions::default()
    }
}

const SCREEN: &str = "W dialog 40 8 Header\nT plain ready\n";
/// The reply to a key names the last digits of its value and of its number.
const KEYED: &str = "W dialog 40 8 Header\nT plain value ? key ? byte ?\n";
const KEYED_AT: i32 = 512;
/// Where the calls leave the address of their reply for `hiewbie_output`.
const REPLY_AT: i32 = 1024;

/// `i32.store8` of the last decimal digit of `value` at the `nth` question
/// mark of [`KEYED`].
fn digit(nth: usize, value: &[u8]) -> Vec<u8> {
    let at = KEYED.match_indices('?').nth(nth).unwrap().0 as i32;
    let mut body = i32_const(KEYED_AT + at);
    body.extend(value);
    body.extend(i32_const(10));
    body.push(0x70);
    body.extend(i32_const(i32::from(b'0')));
    body.extend([0x6a, 0x3a, 0, 0]);
    body
}

fn reply_at(at: i32, len: usize) -> Vec<u8> {
    let mut body = i32_const(REPLY_AT);
    body.extend(i32_const(at));
    body.extend([0x36, 2, 0]);
    body.extend(i32_const(len as i32));
    body
}

/// An ABI 2 module with a screen for F8 and an answer to every key.
fn drawing() -> Guest {
    let mut data = SCREEN.as_bytes().to_vec();
    data.resize(KEYED_AT as usize, b' ');
    data.extend(KEYED.as_bytes());
    let mut event = digit(0, &[0x20, 0]);
    event.extend(digit(1, &[0x20, 1]));
    let mut first = i32_const(INPUT);
    first.extend([0x2d, 0, 0]);
    event.extend(digit(2, &first));
    event.extend(reply_at(KEYED_AT, KEYED.len()));
    let mut output = i32_const(REPLY_AT);
    output.extend([0x28, 2, 0]);
    Guest {
        abi: INTEGRATED_ABI,
        data,
        page: Some(reply_at(0, SCREEN.len())),
        event: Some(event),
        output_body: Some(output),
        imports: READS.to_vec(),
        manifest_input: Input::Document,
        manifest_contributions: contributions(),
        ..Guest::returning(0)
    }
}

const DOCUMENT: DocumentInfo = DocumentInfo { len: 32, cursor: 0 };

fn line(report: &Report) -> &str {
    &report.screen.as_ref().unwrap().windows[0].lines[0].text
}

#[test]
fn a_screen_needs_the_exports_for_its_keys_and_answers() {
    let plugin = drawing().load().unwrap();
    assert!(plugin.draws_screens());
    assert!(!plugin.edits_fields());
    let without_event = Guest {
        event: None,
        ..drawing()
    };
    assert_eq!(
        without_event.load().err(),
        Some(Rejection::Manifest(
            "contributes=format-view@2 needs a module that exports hiewbie_event and hiewbie_input"
        ))
    );
    // Version 1 of the same module still shows pages.
    let mut first = drawing();
    first.manifest_contributions.points[0].version = 1;
    assert!(!first.load().unwrap().draws_screens());
}

#[test]
fn each_key_and_answer_is_one_call_on_the_same_instance() {
    let canceled = AtomicBool::new(false);
    let plugin = drawing().load().unwrap();
    let mut analysis = plugin.start_document(DOCUMENT).unwrap();
    // Not before the screen is there.
    assert!(analysis.with_page(0));
    assert!(analysis.draws_screens());
    assert!(!analysis.screen_key(ScreenKeyPress::Enter));
    let report = analysis.run(&canceled, &mut no_document).unwrap();
    assert_eq!(line(&report), "ready");
    assert!(report.view.is_empty() && report.page.is_none());
    for (key, expected) in [
        (ScreenKeyPress::Redraw, "value 0 key 0"),
        (ScreenKeyPress::Escape, "value 0 key 7"),
        (ScreenKeyPress::Function(4), "value 0 key 0"),
        (ScreenKeyPress::Up, "value 0 key 7"),
        (ScreenKeyPress::End, "value 0 key 4"),
        (ScreenKeyPress::Select(65_533), "value 3 key 5"),
        (ScreenKeyPress::Open(2), "value 2 key 6"),
        (ScreenKeyPress::Stored(4), "value 4 key 8"),
        (ScreenKeyPress::Char('A'), "value 0 key 5"),
    ] {
        assert!(analysis.screen_key(key), "{key:?}");
        // One call at a time.
        assert!(!analysis.screen_key(ScreenKeyPress::Enter));
        let report = analysis.run(&canceled, &mut no_document).unwrap();
        assert_eq!(line(&report), format!("{expected} byte 0"), "{key:?}");
    }
    assert!(!analysis.screen_key(ScreenKeyPress::Char('é')));
    // The answer of a prompt is in the memory of the module, KEY_ANSWER says
    // so, and an empty answer is an answer.
    assert!(!analysis.screen_answer(3, vec![0; 1024 * 1024 + 1]));
    assert!(analysis.screen_answer(3, vec![0x35]));
    let report = analysis.run(&canceled, &mut no_document).unwrap();
    assert_eq!(line(&report), "value 3 key 7 byte 3");
    assert!(analysis.screen_answer(1, Vec::new()));
    let report = analysis.run(&canceled, &mut no_document).unwrap();
    assert_eq!(line(&report), "value 1 key 7 byte 3");
    // Version 1 has its own call for a field.
    assert!(!analysis.edit_field(1, b"A".to_vec()));
    // F8 may show the first screen again in the same instance.
    assert!(analysis.page(0));
    let report = analysis.run(&canceled, &mut no_document).unwrap();
    assert_eq!(line(&report), "ready");
}

#[test]
fn a_function_key_has_the_number_of_a_declared_key() {
    for slot in [5, 6, 7, 9] {
        assert_eq!(
            ActionKey::new(KeyLayer::Plain, slot).unwrap().code(),
            256 + i32::from(slot)
        );
    }
}

fn rights() -> ScreenRights {
    ScreenRights {
        edits: true,
        output: Some(OutputKind::Bytes),
        document_len: 32,
    }
}

fn parse(reply: &str) -> Result<Report, Rejection> {
    parse_screen_reply(reply.as_bytes(), rights())
}

#[test]
fn records_become_windows_keys_a_prompt_and_an_action() {
    let report = parse(
        "W dialog 74 23 NES cartridge header\n\
         T heading Identity\n\
         T plain\n\
         R 3 plain Mapper: 2\n\
         S 0 6 heading\n\
         C 8 9 - ff8000\n\
         W table 67 16 PRG-ROM banks\n\
         B  1/2 \n\
         R 0 selected 00\n\
         K 2 Flags|Show the flags\n\
         K 9 |Assets\n\
         U 12 Resour|Load a profile first\n\
         M FO 00000006\n\
         X Not a cartridge\n\
         A bank 0 3\n\
         I 7 store 70 Store|Name|NES_00000010.bin\n",
    )
    .unwrap();
    assert_eq!(report.edited, None);
    let screen = report.screen.unwrap();
    let [header, banks] = &screen.windows[..] else {
        panic!("expected two windows");
    };
    assert_eq!(
        (header.form, header.columns, header.rows),
        (WindowForm::Dialog, 74, 23)
    );
    assert_eq!(header.title, "NES cartridge header");
    assert_eq!(header.lines[1].text, "");
    assert_eq!(header.lines[2].item, Some(3));
    assert_eq!(
        header.lines[2].parts,
        [
            LinePart {
                start: 0,
                end: 6,
                style: PartStyle::Role(LineRole::Heading),
            },
            LinePart {
                start: 8,
                end: 9,
                style: PartStyle::Colors {
                    text: None,
                    background: Some([0xff, 0x80, 0]),
                },
            },
        ]
    );
    assert_eq!(banks.bottom, " 1/2 ");
    assert_eq!(banks.lines[0].role, LineRole::Selected);
    let keys: Vec<(u8, &str, bool)> = screen
        .keys
        .iter()
        .map(|key| (key.slot, key.label.as_str(), key.available))
        .collect();
    assert_eq!(keys, [(2, "Flags", true), (9, "", true), (12, "Resour", false)]);
    assert_eq!(screen.message.as_deref(), Some("FO 00000006"));
    assert_eq!(screen.alert.as_deref(), Some("Not a cartridge"));
    assert_eq!(screen.action, Some(ScreenAction::Bank { slot: 0, bank: 3 }));
    let prompt = screen.prompt.unwrap();
    assert_eq!(
        (prompt.id, prompt.kind, prompt.columns),
        (7, PromptKind::Store, 70)
    );
    assert_eq!(prompt.value, "NES_00000010.bin");
}

#[test]
fn actions_name_places_inside_the_document() {
    let action = |record: &str| {
        parse(record)
            .map(|report| report.screen.unwrap().action.unwrap())
            .map_err(|error| error.to_string())
    };
    for (record, expected) in [
        ("A close", ScreenAction::Close),
        (
            "A offset 31 hex",
            ScreenAction::Offset(FileOffset::new(31), JumpMode::Hex),
        ),
        (
            "A address 65535 keep",
            ScreenAction::Address(VirtualAddress::new(0xffff), JumpMode::Keep),
        ),
        (
            "A mark 16 16",
            ScreenAction::Mark(FileRange {
                offset: FileOffset::new(16),
                len: 16,
            }),
        ),
    ] {
        assert_eq!(action(record), Ok(expected), "{record}");
    }
    for record in [
        "A offset 32 hex",
        "A mark 31 2",
        "A mark 0 0",
        "A mark 18446744073709551615 2",
    ] {
        let error = action(record).unwrap_err();
        assert!(error.contains("outside the document"), "{record}: {error}");
    }
    // Selecting a bank keeps the screen, so the reply needs one.
    assert!(action("A bank 0 1").unwrap_err().contains("no window"));
}

#[test]
fn proposed_bytes_come_with_their_explanation_and_the_next_screen() {
    let window = "W dialog 40 8 Header\n";
    let report = parse(&format!(
        "{window}E 6 01\nQ Mirroring\nQ FO 6: 00 -> 01\nA offset 6 hex\nN NES edit staged\n"
    ))
    .unwrap();
    assert_eq!(
        report.edited,
        Some(Edited::Fields(vec![(FileOffset::new(6), vec![1])]))
    );
    let screen = report.screen.unwrap();
    assert_eq!(screen.review, ["Mirroring", "FO 6: 00 -> 01"]);
    assert_eq!(screen.notice.as_deref(), Some("NES edit staged"));
    let refused = parse_screen_reply(
        format!("{window}E 6 01\n").as_bytes(),
        ScreenRights {
            edits: false,
            ..rights()
        },
    );
    assert_eq!(
        refused.unwrap_err(),
        Rejection::Output("proposing bytes needs capability=edit in the manifest")
    );
}

#[test]
fn a_reply_that_breaks_a_rule_is_refused() {
    let window = "W dialog 40 8 Header\n";
    let repeat = |record: &str, count: usize| format!("{window}{}", record.repeat(count));
    for (reply, expected) in [
        (String::new(), "a screen has no window"),
        ("M text\n".into(), "a screen has no window"),
        ("E 0 00\nA close\n".into(), "a screen has no window"),
        ("T plain a\n".into(), "a line needs a window before it"),
        ("W popup 40 8 A\n".into(), "a window form is"),
        ("W dialog 0 8 A\n".into(), "expected W"),
        ("W dialog 257 8 A\n".into(), "expected W"),
        (repeat("W table 9 9 A\n", 8), "at most 8 windows"),
        (repeat("T plain a\n", 257), "at most 256 lines"),
        (format!("{window}T bold a\n"), "a role is"),
        (format!("{window}T plain a\tb\n"), "printable"),
        (format!("{window}T plain \u{202e}\n"), "printable"),
        (format!("{window}T plain {}\n", "a".repeat(257)), "limit"),
        (format!("{window}R 65536 plain a\n"), "expected R"),
        (format!("{window}S 0 1 plain\n"), "needs a line before it"),
        (
            format!("{window}T plain ab\nS 1 3 selected\n"),
            "inside it, in order",
        ),
        (
            format!("{window}T plain ab\nS 0 2 selected\nS 1 2 plain\n"),
            "inside it, in order",
        ),
        (format!("{window}T plain ab\nC 0 1 red -\n"), "six hexadecimal"),
        (format!("{window}B a\n"), "only a table"),
        (format!("{window}K 1 Help|Help\n"), "with a slot from 2 to 12"),
        (format!("{window}K 5 LongLabel|Text\n"), "limit"),
        (format!("{window}K 5 A|a\nK 5 B|b\n"), "in order, each once"),
        (format!("{window}M a\nM b\n"), "at most one M"),
        (
            format!("{window}M {}\n", "a".repeat(241)),
            "within its length limit",
        ),
        (format!("{window}I 1 text 40 A|B\n"), "expected I"),
        (format!("{window}I 1 path 40 A|B|\n"), "text, file or store"),
        (
            format!("{window}I 1 store 40 A|B|../x\n"),
            "a suggested file name",
        ),
        (
            format!("{window}I 1 text 40 A|B|\nE 0 00\n"),
            "either a prompt or proposed bytes",
        ),
        (format!("{window}Q a\n"), "a Q record explains"),
        (repeat("Q a\n", 3), "at most two lines"),
        (format!("{window}E 32 00\n"), "outside the document"),
        (format!("{window}A close\nA close\n"), "at most one A"),
        (format!("{window}A run 1\n"), "expected A close"),
        (format!("{window}A bank 16 0\n"), "expected A close"),
        (format!("{window}Z\n"), "a record of a screen"),
    ] {
        let error = parse(&reply).unwrap_err().to_string();
        assert!(error.contains(expected), "{reply:?}: {error}");
    }
    assert!(parse_screen_reply(&[0xff], rights()).is_err());
    let store = parse_screen_reply(
        format!("{window}I 1 store 40 A|B|a.bin\n").as_bytes(),
        ScreenRights {
            output: None,
            ..rights()
        },
    );
    assert!(store.unwrap_err().to_string().contains("output= line"));
}
