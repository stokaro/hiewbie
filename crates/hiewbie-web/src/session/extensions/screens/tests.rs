use hiewbie_core::MemorySource;

use super::super::super::{Frame, Request};
use super::*;

const FIELDS: &[u8] =
    include_bytes!("../../../../../../examples/plugins/header-fields/header-fields.hxe");

/// The HDF1 file of the header-fields README.
fn hdf1() -> Vec<u8> {
    let mut bytes = b"HDF1\x01\x05\x80\x00DEMO".to_vec();
    bytes.resize(24, 0);
    bytes.extend([3, 0, 0, 0, 32, 0]);
    let sum = sum(&bytes);
    bytes.extend(sum);
    bytes.extend(0..32);
    bytes
}

fn sum(header: &[u8]) -> [u8; 2] {
    let add = |sum: u16, byte: &u8| sum.wrapping_add(u16::from(*byte));
    header.iter().fold(0, add).to_le_bytes()
}

/// A request in the words of the page.
fn send(session: &mut Session<MemorySource>, request: serde_json::Value) -> Frame {
    session.request(serde_json::from_value(request).unwrap());
    finish(session)
}

fn finish(session: &mut Session<MemorySource>) -> Frame {
    loop {
        let frame = session.frame();
        let Some(run) = &frame.extension_run else {
            return frame;
        };
        session.request(Request::ExtensionStep {
            ticket: run.ticket,
            elapsed_ms: 0,
        });
    }
}

fn key(session: &mut Session<MemorySource>, key: &str) -> Frame {
    // A key needs no ticket: it goes to whatever screen is open.
    send(
        session,
        serde_json::json!({"action": "extension_screen", "ticket": 0, "event": "key", "key": key}),
    )
}

/// What the user does on the screen of this frame, named by its ticket.
fn act(session: &mut Session<MemorySource>, frame: &Frame, event: serde_json::Value) -> Frame {
    let mut request = serde_json::json!({
        "action": "extension_screen", "ticket": shown(frame).ticket,
    });
    request
        .as_object_mut()
        .unwrap()
        .extend(event.as_object().unwrap().clone());
    send(session, request)
}

fn answer(session: &mut Session<MemorySource>, frame: &Frame, text: &str) -> Frame {
    let event = serde_json::json!({"event": "answer", "text": text});
    act(session, frame, event)
}

fn decide(session: &mut Session<MemorySource>, frame: &Frame, action: &str) -> Frame {
    let ticket = shown(frame).ticket;
    send(
        session,
        serde_json::json!({"action": action, "ticket": ticket}),
    )
}

fn shown(frame: &Frame) -> &ScreenFrame {
    assert!(!frame.request_failed, "{}", frame.status);
    frame.extension_screen.as_ref().expect("an open screen")
}

fn lines(frame: &Frame) -> Vec<String> {
    let windows = &shown(frame).windows;
    let front = windows.last().unwrap();
    front.lines.iter().map(LineFrame::text).collect()
}

fn has_line(frame: &Frame, text: &str) -> bool {
    lines(frame).iter().any(|line| line.contains(text))
}

fn selected(frame: &Frame) -> String {
    let front = shown(frame).windows.last().unwrap();
    let line = front.lines.iter().find(|line| line.role == "selected");
    line.map_or_else(String::new, LineFrame::text)
}

fn select(session: &mut Session<MemorySource>, text: &str) -> Frame {
    let mut frame = key(session, "Home");
    for _ in 0..32 {
        if selected(&frame).contains(text) {
            return frame;
        }
        frame = key(session, "Down");
    }
    panic!("{text}: {:?}", lines(&frame));
}

fn bytes(session: &mut Session<MemorySource>) -> Vec<u8> {
    let document = session.editor.document_mut();
    let mut bytes = vec![0; document.len() as usize];
    document.read_at(FileOffset::new(0), &mut bytes).unwrap();
    bytes
}

fn session(bytes: &[u8]) -> Session<MemorySource> {
    let mut session = Session::new(MemorySource::new(bytes.to_vec()));
    session.register_extension(FIELDS);
    let frame = session.frame();
    assert!(!frame.request_failed, "{}", frame.status);
    assert!(frame.format_view);
    session
}

fn open(session: &mut Session<MemorySource>) -> Frame {
    send(
        session,
        serde_json::json!({"action": "extension_format_view"}),
    )
}

#[test]
fn f8_opens_the_screens_and_reviews_field_edits() {
    let sample = hdf1();
    let mut session = session(&sample);
    let frame = open(&mut session);
    let header = shown(&frame);
    assert_eq!(header.name, "HDF1 header");
    assert_eq!(header.windows.len(), 1);
    assert_eq!(header.windows[0].form, "fields");
    assert!(has_line(&frame, "00000004: Version         1"));
    assert!(has_line(&frame, "0000001E: Checksum        02D1 correct"));
    assert_eq!(header.status.as_deref(), Some("HDF1 header, version 1"));
    let labels: Vec<_> = header
        .keys
        .iter()
        .map(|key| (key.slot, key.label.as_str(), key.available))
        .collect();
    // The first row has no field to change.
    assert_eq!(labels, [(3, "Edit", false), (8, "Header", true)]);

    // Enter on a row with an arrow opens its page, and Escape returns to it.
    select(&mut session, "Flag bits \u{25ba}");
    let flags = key(&mut session, "Enter");
    assert!(has_line(&flags, "Bit 0     Payload checksum  set"));
    let frame = key(&mut session, "Esc");
    assert!(selected(&frame).contains("Flag bits"));

    // A click selects the row, but not from a screen that is gone.
    let version = shown(&frame).windows[0]
        .lines
        .iter()
        .find(|line| line.text().contains("Version"))
        .and_then(|line| line.item)
        .unwrap();
    let click = serde_json::json!({"event": "item", "item": version});
    let clicked = act(&mut session, &frame, click.clone());
    assert!(selected(&clicked).contains("Version"));
    let mut late = click;
    late["action"] = "extension_screen".into();
    late["ticket"] = shown(&frame).ticket.into();
    let refused = send(&mut session, late);
    assert!(refused.request_failed);
    assert_eq!(refused.status, "The view changed; try again");

    // F3 asks for the value, and Escape closes only the prompt.
    let asked = key(&mut session, "F3");
    let prompt = shown(&asked).prompt.as_ref().unwrap();
    assert_eq!((prompt.kind, prompt.value.as_str()), ("text", "1"));
    assert_eq!(prompt.title.trim(), "Version");
    let closed = act(
        &mut session,
        &asked,
        serde_json::json!({"event": "dismiss"}),
    );
    assert!(shown(&closed).prompt.is_none());

    // The module proposes the field and the checksum; nothing changes before
    // the user agrees.
    let asked = key(&mut session, "F3");
    let review = answer(&mut session, &asked, "2");
    let review_lines = shown(&review).review.clone().unwrap();
    assert!(
        review_lines[0].contains("Version changes, and the checksum follows it"),
        "{review_lines:?}"
    );
    assert_eq!(
        review_lines.last().unwrap(),
        "00000004: 01 -> 02   0000001E: D1 -> D2"
    );
    assert_eq!(bytes(&mut session), sample);
    // A key cannot reach the module behind the review.
    let waiting = key(&mut session, "Down");
    assert!(shown(&waiting).review.is_some());
    let discarded = decide(&mut session, &waiting, "extension_discard");
    assert!(shown(&discarded).review.is_none());
    assert!(selected(&discarded).contains("Version         1"));
    assert_eq!(bytes(&mut session), sample);

    let asked = key(&mut session, "F3");
    let review = answer(&mut session, &asked, "2");
    let staged = decide(&mut session, &review, "extension_apply");
    assert!(has_line(&staged, "Version         2"));
    assert!(has_line(&staged, "Checksum        02D2 correct"));
    let status = shown(&staged).status.clone().unwrap();
    assert!(status.contains("Staged 2 changed bytes"), "{status}");
    let mut expected = sample.clone();
    (expected[4], expected[30]) = (2, 0xd2);
    assert_eq!(bytes(&mut session), expected);

    // A refusal is a red window over the screen.
    let asked = key(&mut session, "F3");
    let refused = answer(&mut session, &asked, "0");
    let alert = shown(&refused).alert.clone().unwrap();
    assert!(alert.contains("Version 0 is not valid"), "{alert}");
    let again = act(
        &mut session,
        &refused,
        serde_json::json!({"event": "dismiss"}),
    );
    assert!(shown(&again).alert.is_none());
    assert_eq!(bytes(&mut session), expected);

    // The change is one undo step, and the view follows the document.
    let closed = key(&mut session, "Esc");
    assert!(closed.extension_screen.is_none());
    send(&mut session, serde_json::json!({"action": "undo"}));
    assert_eq!(bytes(&mut session), sample);
    assert!(has_line(&open(&mut session), "Version         1"));
}

#[test]
fn a_decision_for_the_session_applies_later_proposals_or_refuses_them() {
    for (action, last) in [("extension_apply", 3), ("extension_discard", 1)] {
        let sample = hdf1();
        let mut session = session(&sample);
        open(&mut session);
        select(&mut session, "Version");
        let asked = key(&mut session, "F3");
        let review = answer(&mut session, &asked, "2");
        let request = serde_json::json!({
            "action": action, "ticket": shown(&review).ticket, "session": true,
        });
        shown(&send(&mut session, request));
        let asked = key(&mut session, "F3");
        let decided = answer(&mut session, &asked, "3");
        assert!(shown(&decided).review.is_none());
        assert_eq!(bytes(&mut session)[4], last, "{action}");
        if last == 1 {
            let alert = shown(&decided).alert.clone().unwrap();
            assert!(alert.contains("edits denied"), "{alert}");
            assert_eq!(bytes(&mut session), sample);
        }
    }
}

#[test]
fn a_view_that_leaves_names_its_place_and_the_own_header_page() {
    let mut session = session(&hdf1());
    open(&mut session);
    // Enter on an ordinary field goes to its bytes in the current mode.
    select(&mut session, "Load address");
    let left = key(&mut session, "Enter");
    assert!(left.extension_screen.is_none(), "{}", left.status);
    assert!(!left.request_failed && !left.own_header, "{}", left.status);
    assert_eq!(left.cursor, "0000000000000006");

    // The instance stays, so F8 returns to the row; F8 again asks for the
    // editor's own page, once.
    let frame = open(&mut session);
    assert!(selected(&frame).contains("Load address"));
    let own = key(&mut session, "F8");
    assert!(own.extension_screen.is_none());
    assert!(own.own_header);
    assert!(!session.frame().own_header);
}

#[test]
fn a_new_page_size_draws_the_windows_again() {
    let mut session = session(&hdf1());
    let wide = open(&mut session);
    let lines = shown(&wide).windows[0].lines.len();
    let ticket = shown(&wide).ticket;
    session.request(Request::Resize {
        columns: 40,
        rows: 12,
    });
    let small = finish(&mut session);
    let window = &shown(&small).windows[0];
    assert!(window.lines.len() < lines);
    assert_ne!(shown(&small).ticket, ticket);
}

#[test]
fn a_canceled_call_ends_the_view_and_f8_starts_it_again() {
    let sample = hdf1();
    let mut session = session(&sample);
    open(&mut session);
    let mut panel = session.extension_screen.take().unwrap();
    session
        .press_screen(&mut panel, Call::Event, ScreenKeyPress::Down)
        .unwrap();
    session.show_panel(panel);
    // The call still runs, so another key waits for it.
    session.request(Request::ExtensionScreen {
        ticket: 0,
        event: ScreenEvent::Key { key: "F3".into() },
    });
    assert!(session.extension_run.is_some());
    let stopped = send(
        &mut session,
        serde_json::json!({"action": "extension_cancel"}),
    );
    let alert = shown(&stopped).alert.clone().unwrap();
    assert_eq!(alert, "Canceled. Press F8 to open the view again");
    let closed = act(
        &mut session,
        &stopped,
        serde_json::json!({"event": "dismiss"}),
    );
    assert!(closed.extension_screen.is_none());
    assert!(has_line(&open(&mut session), "Version         1"));
    assert_eq!(bytes(&mut session), sample);
}

#[test]
fn without_a_format_view_f8_stays_with_the_page() {
    let mut session = session(&hdf1());
    for (view, opens) in [("none", false), ("auto", true)] {
        let frame = send(
            &mut session,
            serde_json::json!({
                "action": "named", "id": "analysis.set-format-view", "arguments": {"view": view},
            }),
        );
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.format_view, opens);
    }
    session.request(Request::ExtensionScreen {
        ticket: 0,
        event: ScreenEvent::Stored,
    });
    assert!(session.frame().request_failed);
}

/// Open the prompt of the Version field and make it ask for something else.
/// The module gets the same bytes either way.
fn prompt(session: &mut Session<MemorySource>, kind: PromptKind) -> Frame {
    open(session);
    select(session, "Version");
    key(session, "F3");
    let panel = session.extension_screen.as_mut().unwrap();
    panel.prompt.as_mut().unwrap().kind = kind;
    panel.derived = b"derived".to_vec();
    session.frame()
}

#[test]
fn a_file_prompt_takes_the_bytes_of_one_file() {
    let sample = hdf1();
    let mut session = session(&sample);
    let asked = prompt(&mut session, PromptKind::File);
    let file = shown(&asked).prompt.as_ref().unwrap();
    assert_eq!((file.kind, file.length), ("file", MAX_PROMPT_FILE_BYTES));

    // Text is no answer, and a file over the limit leaves the prompt open.
    assert!(answer(&mut session, &asked, "2").request_failed);
    let ticket = session.frame().extension_screen.unwrap().ticket;
    session.answer_screen_file(ticket, vec![0; MAX_PROMPT_FILE_BYTES + 1]);
    let refused = finish(&mut session);
    assert!(refused.request_failed);
    assert_eq!(refused.status, "The file has more than 1 MiB");
    let ticket = refused.extension_screen.as_ref().unwrap().ticket;
    assert!(refused.extension_screen.unwrap().prompt.is_some());

    session.answer_screen_file(ticket, b"2".to_vec());
    let review = finish(&mut session);
    assert!(shown(&review).prompt.is_none());
    assert!(shown(&review).review.is_some());
    // The same file again finds no prompt.
    session.answer_screen_file(ticket, b"3".to_vec());
    assert!(session.frame().request_failed);
    assert_eq!(bytes(&mut session), sample);
}

#[test]
fn a_store_prompt_offers_its_data_until_the_page_has_it() {
    let mut session = session(&hdf1());
    let asked = prompt(&mut session, PromptKind::Store);
    let ticket = shown(&asked).ticket;
    assert_eq!(shown(&asked).prompt.as_ref().unwrap().length, 7);
    assert_eq!(session.extension_output(ticket), Some(&b"derived"[..]));
    assert_eq!(session.extension_output(ticket - 1), None);
    let stored = act(&mut session, &asked, serde_json::json!({"event": "stored"}));
    assert!(shown(&stored).prompt.is_none());
    assert_eq!(session.extension_output(shown(&stored).ticket), None);
}

const UNRULY: &[u8] =
    include_bytes!("../../../../../../tests/fixtures/plugins/unruly-screen/unruly-screen.hxe");

/// A file for the `unruly-screen` test plugin, with its view open.
fn unruly() -> Session<MemorySource> {
    let mut bytes = b"UNR1".to_vec();
    bytes.resize(64, 0);
    let mut session = Session::new(MemorySource::new(bytes));
    session.register_extension(UNRULY);
    session
}

#[test]
fn escape_leaves_a_screen_whatever_its_module_answers() {
    for answer in ["p", "b", "x"] {
        let mut session = unruly();
        open(&mut session);
        let mut frame = key(&mut session, answer);
        let mut presses = 0;
        while let Some(shown) = &frame.extension_screen {
            presses += 1;
            assert!(presses < 40, "{answer}");
            frame = if shown.alert.is_some() || shown.prompt.is_some() {
                act(
                    &mut session,
                    &frame,
                    serde_json::json!({"event": "dismiss"}),
                )
            } else {
                key(&mut session, "Esc")
            };
        }
        assert!(presses > 2, "{answer}");
    }
}

#[test]
fn a_screen_without_an_address_map_cannot_go_to_an_address_or_select_a_bank() {
    let mut session = unruly();
    open(&mut session);
    for slot in ["F4", "F5"] {
        let frame = key(&mut session, slot);
        assert_eq!(
            shown(&frame).alert.as_deref(),
            Some("The address map of this extension does not apply to the file"),
            "{slot}"
        );
        act(
            &mut session,
            &frame,
            serde_json::json!({"event": "dismiss"}),
        );
    }
}
