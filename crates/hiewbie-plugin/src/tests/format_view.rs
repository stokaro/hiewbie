//! The format-view point: load checks, page and field records, the page
//! budget and edited fields.

use hiewbie_core::extensions::{Contribution, ContributionPoint, Contributions, Edited};
use hiewbie_core::format_view::{FieldKind, FieldOption, PageLink};

use super::*;

fn contributions() -> Contributions {
    Contributions {
        points: vec![Contribution {
            point: ContributionPoint::FormatView,
            version: 1,
        }],
        decoders: Vec::new(),
        address_space: None,
    }
}

/// A header page with a child page. The page body writes the page number
/// into the second row.
const PAGES: &str = "V Header\nP 1 Flags\nV page ?\n";
/// Where the page body writes the digit of its page.
const DIGIT: i32 = 26;
/// The reply to an edited field, further in memory.
const FIELD_REPLY: &str = "E 4 2A\nE 30 1234\nM Checksum updated\n";
const FIELD_AT: i32 = 512;
/// Where the calls leave the address of their reply for `hiewbie_output`.
const REPLY_AT: i32 = 1024;

/// `i32.store` of `value` at `at`.
fn store(at: i32, value: i32) -> Vec<u8> {
    let mut body = i32_const(at);
    body.extend(i32_const(value));
    body.extend([0x36, 2, 0]);
    body
}

/// Trap unless the local `index` equals `value`.
fn expect_local(index: u8, value: i32) -> Vec<u8> {
    let mut body = vec![0x20, index];
    body.extend(i32_const(value));
    body.extend([0x47, 0x04, 0x40, 0x00, 0x0b]);
    body
}

/// An ABI 2 format view of a 32-byte document. Its event takes field 7 with
/// the value `A` and proposes [`FIELD_REPLY`].
fn viewing() -> Guest {
    let mut data = PAGES.as_bytes().to_vec();
    data.resize(FIELD_AT as usize, b' ');
    data.extend(FIELD_REPLY.as_bytes());
    let mut page = store(REPLY_AT, 0);
    page.extend(i32_const(DIGIT));
    page.extend([0x20, 1]);
    page.extend(i32_const(i32::from(b'0')));
    page.extend([0x6a, 0x3a, 0, 0]);
    page.extend(i32_const(PAGES.len() as i32));
    let mut event = expect_local(0, 7);
    event.extend(expect_local(1, abi2::KEY_FIELD));
    event.extend(i32_const(INPUT));
    event.extend([0x2d, 0, 0]);
    event.extend(i32_const(i32::from(b'A')));
    event.extend([0x47, 0x04, 0x40, 0x00, 0x0b]);
    event.extend(store(REPLY_AT, FIELD_AT));
    event.extend(i32_const(FIELD_REPLY.len() as i32));
    let mut output = i32_const(REPLY_AT);
    output.extend([0x28, 2, 0]);
    Guest {
        abi: INTEGRATED_ABI,
        data,
        page: Some(page),
        event: Some(event),
        output_body: Some(output),
        imports: READS.to_vec(),
        manifest_input: Input::Document,
        manifest_contributions: contributions(),
        ..Guest::returning(0)
    }
}

fn editing() -> Guest {
    Guest {
        manifest_edits: Some(EditCapability::Overwrite),
        ..viewing()
    }
}

const DOCUMENT: DocumentInfo = DocumentInfo { len: 32, cursor: 0 };

fn open(plugin: &Plugin, page: u16) -> Analysis {
    let mut analysis = plugin.start_document(DOCUMENT).unwrap();
    assert!(analysis.with_page(page));
    analysis
}

fn rights(fields: bool) -> Rights {
    Rights {
        fields,
        ..Rights::default()
    }
}

fn page(reply: &str, fields: bool) -> Result<Report, Rejection> {
    parse_report(reply.as_bytes(), 32, &rights(fields), true)
}

#[test]
fn a_format_view_needs_its_export_and_its_manifest_line() {
    let plugin = viewing().load().unwrap();
    let view = plugin.format_view().unwrap();
    assert_eq!(view.plugin.as_str(), "follow");
    assert_eq!(view.title, "Follow");
    assert!(!plugin.edits_fields());
    assert!(editing().load().unwrap().edits_fields());

    let without_page = Guest {
        page: None,
        ..viewing()
    };
    assert_eq!(
        without_page.load().err(),
        Some(Rejection::Manifest(
            "contributes=format-view@1 needs a module that exports hiewbie_page"
        ))
    );
    let without_point = Guest {
        manifest_contributions: Contributions::default(),
        ..viewing()
    };
    assert_eq!(
        without_point.load().err(),
        Some(Rejection::Manifest(
            "hiewbie_page needs contributes=format-view@1"
        ))
    );
    // An edited field reaches the module through hiewbie_event.
    let without_event = Guest {
        event: None,
        ..editing()
    };
    assert_eq!(
        without_event.load().err(),
        Some(Rejection::Manifest(
            "a format view with capability=edit needs a module that exports hiewbie_event and hiewbie_input"
        ))
    );
    // Without the point there are no pages to open.
    let plain = Guest {
        abi: INTEGRATED_ABI,
        imports: READS.to_vec(),
        manifest_input: Input::Document,
        manifest_contributions: contributions(),
        ..Guest::returning(0)
    };
    assert!(plain.load().is_err());
    let mut analysis = Guest::returning(0)
        .load()
        .unwrap()
        .start(&[0], Access::Read)
        .unwrap();
    assert!(!analysis.with_page(0));
    assert!(!analysis.paged());
}

#[test]
fn pages_open_in_the_same_instance_with_their_own_budget() {
    let canceled = AtomicBool::new(false);
    let plugin = viewing().load().unwrap();
    let mut analysis = open(&plugin, 0);
    assert!(analysis.paged());
    assert_eq!(analysis.budget, MAX_PAGE_FUEL);
    assert_eq!(analysis.run_time, MAX_PAGE_TIME);
    // Not before the first page is there.
    assert!(!analysis.page(1));
    let report = analysis.run(&canceled, &mut no_document).unwrap();
    let rows: Vec<&str> = report.view.iter().map(|row| row.text.as_str()).collect();
    assert_eq!(rows, ["Header", "Flags", "page 0"]);
    let shown = report.page.unwrap();
    assert_eq!(shown.links, [PageLink { row: 1, page: 1 }]);
    assert!(shown.fields.is_empty());
    assert_eq!(shown.link(1), Some(1));
    assert_eq!(shown.link(0), None);

    for number in [1, 9, 0] {
        assert!(analysis.page(number));
        // One call at a time.
        assert!(!analysis.page(2));
        let report = analysis.run(&canceled, &mut no_document).unwrap();
        assert_eq!(report.view[2].text, format!("page {number}"));
    }
    // A page cannot have a field without capability=edit.
    assert!(!analysis.edit_field(7, b"A".to_vec()));

    // A page that does not finish in time ends the view.
    let mut spin = vec![0x03, 0x40, 0x0c, 0, 0x0b];
    spin.extend(i32_const(0));
    let plugin = Guest {
        page: Some(spin),
        ..viewing()
    }
    .load()
    .unwrap();
    let mut analysis = open(&plugin, 0);
    assert_eq!(analysis.step(Duration::ZERO, &mut no_document), None);
    assert_eq!(
        analysis.step(MAX_PAGE_TIME, &mut no_document),
        Some(Err(Rejection::Deadline(MAX_PAGE_TIME)))
    );
    assert!(!analysis.page(0));
}

#[test]
fn an_edited_field_comes_back_as_a_proposal() {
    let canceled = AtomicBool::new(false);
    let plugin = editing().load().unwrap();
    let mut analysis = open(&plugin, 0);
    analysis.run(&canceled, &mut no_document).unwrap();
    // Ordinary view keys do not reach the pages.
    let enter = ViewEvent {
        row: 0,
        column: 0,
        key: ViewKey::Enter,
    };
    assert!(!analysis.event(enter));
    for refused in [Vec::new(), vec![0; 65]] {
        assert!(!analysis.edit_field(7, refused));
    }
    assert!(analysis.edit_field(7, b"A".to_vec()));
    let report = analysis.run(&canceled, &mut no_document).unwrap();
    assert_eq!(
        report.edited,
        Some(Edited::Fields(vec![
            (FileOffset::new(4), vec![0x2a]),
            (FileOffset::new(30), vec![0x12, 0x34]),
        ]))
    );
    assert_eq!(report.message.as_deref(), Some("Checksum updated"));
    assert!(report.page.is_none() && report.view.is_empty());
    // The pages go on after the reply.
    assert!(analysis.page(0));
    let report = analysis.run(&canceled, &mut no_document).unwrap();
    assert_eq!(report.view.len(), 3);

    // The guest checks the field number, the key and the value: another
    // field or value traps and ends the view.
    assert!(analysis.edit_field(7, b"B".to_vec()));
    assert_eq!(
        analysis.run(&canceled, &mut no_document),
        Err(Rejection::Trap)
    );
    assert!(!analysis.page(0));
    let mut analysis = open(&plugin, 0);
    analysis.run(&canceled, &mut no_document).unwrap();
    assert!(analysis.edit_field(8, b"A".to_vec()));
    assert_eq!(
        analysis.run(&canceled, &mut no_document),
        Err(Rejection::Trap)
    );
}

#[test]
fn page_records_become_links_fields_and_options() {
    let report = page(
        "V Version 01\n\
         W 0 4 1 uint-le Version\n\
         G 8 2 Load 1234\n\
         W 1 8 2 uint-be Load address\n\
         V Region Japan\n\
         W 2 24 1 choice Region\n\
         O 0 Any\n\
         O 1 Japan\n\
         P 2 Checksum\n\
         S 0 4 heading\n",
        true,
    )
    .unwrap();
    let shown = report.page.unwrap();
    let fields: Vec<(usize, u16, FieldKind)> = shown
        .fields
        .iter()
        .map(|row| (row.row, row.field.id, row.field.kind))
        .collect();
    assert_eq!(
        fields,
        [
            (0, 0, FieldKind::UintLe),
            (1, 1, FieldKind::UintBe),
            (2, 2, FieldKind::Choice)
        ]
    );
    // Enter goes to the bytes of a field unless its row goes elsewhere.
    assert_eq!(report.view[0].link, Some((4, 1)));
    assert_eq!(report.view[1].link, Some((8, 2)));
    assert_eq!(
        shown.field(2).unwrap().options[1],
        FieldOption {
            value: 1,
            label: "Japan".into(),
        }
    );
    assert_eq!(shown.links, [PageLink { row: 3, page: 2 }]);
    // Without the pages, the records are unknown.
    assert_eq!(
        parse_report(b"P 1 Child\n", 32, &rights(true), false).err(),
        Some(Rejection::Output("unknown record"))
    );
}

#[test]
fn malformed_page_records_are_refused() {
    let mut many_links = String::new();
    for page in 1..=65 {
        many_links.push_str(&format!("P {page} Child\n"));
    }
    let mut many_options = String::from("V Region\nW 0 0 1 choice Region\n");
    for value in 0..17 {
        many_options.push_str(&format!("O {value} Option {value}\n"));
    }
    for (reply, fields, expected) in [
        (
            "P 0 Child\n",
            true,
            "a child page has a number from 1 to 65535",
        ),
        (
            "P 01 Child\n",
            true,
            "a child page has a number from 1 to 65535",
        ),
        (
            "P 65536 Child\n",
            true,
            "a child page has a number from 1 to 65535",
        ),
        ("P 1\n", true, "expected P <page> <title>"),
        ("P 1  \n", true, "a child page needs a title"),
        (&many_links, true, "a page has at most 64 child pages"),
        (
            "V Version\nW 0 4 1 uint-le Version\n",
            false,
            "a field needs capability=edit in the manifest",
        ),
        (
            "W 0 4 1 uint-le Version\n",
            true,
            "a field needs a view row before it",
        ),
        (
            "P 1 Child\nW 0 4 1 uint-le Version\n",
            true,
            "a field needs a row of its own that opens no page",
        ),
        (
            "V Version\nW 0 4 1 uint-le Version\nW 1 5 1 uint-le Flags\n",
            true,
            "a field needs a row of its own that opens no page",
        ),
        (
            "V A\nW 0 4 1 uint-le A\nV B\nW 0 5 1 uint-le B\n",
            true,
            "two fields of a page have the same number",
        ),
        (
            "C 4 1 view.set-mode=hex Hex\nW 0 4 1 uint-le A\n",
            true,
            "a field needs a view row without a command",
        ),
        (
            "V A\nW 0 31 2 uint-le A\n",
            true,
            "a field lies outside the document",
        ),
        (
            "V A\nW 0 0 9 uint-le A\n",
            true,
            "a number, bits or choice field has 1 to 8 bytes, a text field 1 to 64",
        ),
        (
            "V A\nW 0 0 1 float A\n",
            true,
            "a field kind is uint-le, uint-be, bits, text or choice",
        ),
        (
            "V A\nW 0 0 1 uint-le\n",
            true,
            "expected W <field> <offset> <length> <kind> <name>",
        ),
        (
            "V A\nW 65536 0 1 uint-le A\n",
            true,
            "a field has a number from 0 to 65535",
        ),
        (
            "V A\nW 0 0 1 choice A\n",
            true,
            "a choice field needs at least one O record after it",
        ),
        (
            "V A\nW 0 0 1 choice A\nV B\nO 0 Any\n",
            true,
            "an option needs a choice field or another option before it",
        ),
        (
            "V A\nW 0 0 1 uint-le A\nO 0 Any\n",
            true,
            "an option needs a choice field or another option before it",
        ),
        (
            "V A\nW 0 0 1 choice A\nO x Any\n",
            true,
            "expected O <value> <label>",
        ),
        (&many_options, true, "a choice field has at most 16 options"),
        (
            "P 1 Child\nL 0 1 0 1\n",
            true,
            "a linked part needs a view row without a command before it",
        ),
    ] {
        assert_eq!(
            page(reply, fields).err(),
            Some(Rejection::Output(expected)),
            "{reply:?}"
        );
    }
}

#[test]
fn a_field_reply_has_only_checked_ranges_and_one_message() {
    let reply = |text: &str| crate::format_view::parse_field_reply(text.as_bytes(), 32);
    let report = reply("M Not changed: the value is the same\n").unwrap();
    assert_eq!(report.edited, None);
    assert_eq!(
        report.message.as_deref(),
        Some("Not changed: the value is the same")
    );
    let report = reply("E 0 00\nE 31 ff\n").unwrap();
    assert_eq!(
        report.edited,
        Some(Edited::Fields(vec![
            (FileOffset::new(0), vec![0]),
            (FileOffset::new(31), vec![0xff]),
        ]))
    );
    let mut many = String::new();
    for at in 0..17 {
        many.push_str(&format!("E {at} 00\n"));
    }
    let long = format!("E 0 {}\n", "00".repeat(257));
    for (text, expected) in [
        ("M a\nM b\n", "more than one message"),
        ("E 0\n", "expected E <offset> <hexadecimal bytes>"),
        ("E -1 00\n", "expected E <offset> <hexadecimal bytes>"),
        (
            "E 0 0\n",
            "a proposed range has 1 to 256 bytes in hexadecimal pairs",
        ),
        (
            "E 0 zz\n",
            "a proposed range has 1 to 256 bytes in hexadecimal pairs",
        ),
        (
            &long,
            "a proposed range has 1 to 256 bytes in hexadecimal pairs",
        ),
        ("E 31 0000\n", "a proposed range lies outside the document"),
        (
            "E 4 0000\nE 5 00\n",
            "proposed ranges must be in order and not overlap",
        ),
        (
            "E 8 00\nE 4 00\n",
            "proposed ranges must be in order and not overlap",
        ),
        (&many, "a field proposes at most 16 ranges"),
        (
            "V Row\n",
            "the reply to a field has only E records and one M record",
        ),
    ] {
        assert_eq!(
            reply(text).err(),
            Some(Rejection::Output(expected)),
            "{text:?}"
        );
    }
    assert_eq!(
        crate::format_view::parse_field_reply(b"\xff", 32).err(),
        Some(Rejection::Output("the reply is not UTF-8"))
    );
    // A span past 64 KiB does not fit one reviewed edit.
    let text = "E 0 00\nE 65536 00\n";
    assert_eq!(
        crate::format_view::parse_field_reply(text.as_bytes(), 1 << 20).err(),
        Some(Rejection::Output("proposed ranges span more than 64 KiB"))
    );
}
