//! Runs each row of the contract's initial binding inventory in a matching
//! native state and records what the key did there. The rows must match the
//! contract table, and a key that does nothing in its context fails the test.

use std::fmt::Write as _;

use super::*;

type Press = (KeyCode, KeyModifiers);

const fn plain(code: KeyCode) -> Press {
    (code, KeyModifiers::NONE)
}

const fn ctrl(code: KeyCode) -> Press {
    (code, KeyModifiers::CONTROL)
}

const fn alt(code: KeyCode) -> Press {
    (code, KeyModifiers::ALT)
}

const fn shift(code: KeyCode) -> Press {
    (code, KeyModifiers::SHIFT)
}

const fn f(slot: u8) -> Press {
    plain(KeyCode::F(slot))
}

const fn ch(character: char) -> Press {
    plain(KeyCode::Char(character))
}

/// The state a probe starts from. Every state opens the generated PE32+ image
/// at its entry instruction, `jmp +4` at file offset 200h.
#[derive(Clone, Copy, Debug)]
enum Base {
    Text,
    Hex,
    Code,
    HexEdit,
    CodeEdit,
    HexBlock,
    CodeBlock,
}

struct Probe {
    base: Base,
    setup: &'static [Press],
    key: Press,
    /// Keys that reveal a setting: the result compares them with and
    /// without the probed key.
    witness: &'static [Press],
}

const fn probe(base: Base, key: Press) -> Probe {
    after(base, &[], key)
}

const fn after(base: Base, setup: &'static [Press], key: Press) -> Probe {
    Probe {
        base,
        setup,
        key,
        witness: &[],
    }
}

const fn witnessed(
    base: Base,
    setup: &'static [Press],
    key: Press,
    witness: &'static [Press],
) -> Probe {
    Probe {
        base,
        setup,
        key,
        witness,
    }
}

struct Row {
    context: &'static str,
    keys: &'static str,
    probes: &'static [Probe],
}

const ENTRY: u64 = 0x200;
const TYPED: &[Press] = &[ch('4'), ch('1')];
const TYPED_BACK: &[Press] = &[ch('4'), ch('1'), plain(KeyCode::Left)];
const BITS: &[Press] = &[f(4)];
const BIT_CHANGED: &[Press] = &[f(4), f(2)];
const BIT_TYPED: &[Press] = &[f(4), ch('1')];
const UTF16_SEARCH: &[Press] = &[
    ctrl(KeyCode::F(8)),
    plain(KeyCode::Down),
    plain(KeyCode::Down),
    plain(KeyCode::Enter),
    f(7),
];
const SEARCHED: &[Press] = &[f(7), ch('9'), ch('0'), plain(KeyCode::Enter)];
const SEARCH_AGAIN: &[Press] = &[
    f(7),
    ch('9'),
    ch('0'),
    plain(KeyCode::Enter),
    plain(KeyCode::Down),
    f(7),
];
const SEARCH_STOPPED: &[Press] = &[
    f(7),
    ch('9'),
    ch('0'),
    plain(KeyCode::Enter),
    plain(KeyCode::Esc),
    plain(KeyCode::Esc),
    f(7),
];
const SLOT: &[Press] = &[ch('+')];
const SLOT_MOVED: &[Press] = &[ch('+'), plain(KeyCode::Down)];
const MARKED: &[Press] = &[
    alt(KeyCode::Char('m')),
    plain(KeyCode::Up),
    plain(KeyCode::Up),
    plain(KeyCode::Up),
    plain(KeyCode::Up),
    plain(KeyCode::Enter),
    plain(KeyCode::Up),
];

use Base::*;

const ROWS: &[Row] = &[
    Row {
        context: "View",
        keys: "Enter",
        probes: &[
            probe(Text, plain(KeyCode::Enter)),
            probe(Hex, plain(KeyCode::Enter)),
        ],
    },
    Row {
        context: "View",
        keys: "F4",
        probes: &[probe(Hex, f(4))],
    },
    Row {
        context: "Hex / Code view",
        keys: "F3",
        probes: &[probe(Hex, f(3)), probe(Code, f(3))],
    },
    Row {
        context: "Edit",
        keys: "F9 / Esc",
        probes: &[
            after(HexEdit, TYPED, f(9)),
            after(HexEdit, TYPED, plain(KeyCode::Esc)),
        ],
    },
    Row {
        context: "Hex / Code edit",
        keys: "F3 / Backspace",
        probes: &[
            after(HexEdit, TYPED_BACK, f(3)),
            after(HexEdit, TYPED, plain(KeyCode::Backspace)),
            after(CodeEdit, TYPED_BACK, f(3)),
            after(CodeEdit, TYPED, plain(KeyCode::Backspace)),
        ],
    },
    Row {
        context: "Hex edit",
        keys: "Tab",
        probes: &[probe(HexEdit, plain(KeyCode::Tab))],
    },
    Row {
        context: "Code edit",
        keys: "Tab / Enter / F2",
        probes: &[
            probe(CodeEdit, plain(KeyCode::Tab)),
            probe(CodeEdit, plain(KeyCode::Enter)),
            probe(CodeEdit, f(2)),
        ],
    },
    Row {
        context: "Hex edit",
        keys: "F4 / F5 / F6",
        probes: &[
            probe(HexEdit, f(4)),
            probe(HexEdit, f(5)),
            probe(HexEdit, f(6)),
        ],
    },
    Row {
        context: "Hex edit",
        keys: "Alt+F3 / Alt+F4",
        probes: &[
            probe(HexEdit, alt(KeyCode::F(3))),
            probe(HexEdit, alt(KeyCode::F(4))),
        ],
    },
    Row {
        context: "Bit edit",
        keys: "F2 / F3 / F9 / Backspace",
        probes: &[
            after(HexEdit, BITS, f(2)),
            after(HexEdit, BIT_CHANGED, f(3)),
            after(HexEdit, BIT_CHANGED, f(9)),
            after(HexEdit, BIT_TYPED, plain(KeyCode::Backspace)),
        ],
    },
    Row {
        context: "View",
        keys: "F5",
        probes: &[probe(Hex, f(5))],
    },
    Row {
        context: "Hex / Code view",
        keys: "Ctrl+F5",
        probes: &[
            probe(Hex, ctrl(KeyCode::F(5))),
            probe(Code, ctrl(KeyCode::F(5))),
        ],
    },
    Row {
        context: "Hex view",
        keys: "F6",
        probes: &[probe(Hex, f(6))],
    },
    Row {
        context: "Code view",
        keys: "F6 / Ctrl+F6",
        probes: &[probe(Code, f(6)), probe(Code, ctrl(KeyCode::F(6)))],
    },
    Row {
        context: "Code view",
        keys: "Alt+F9",
        probes: &[probe(Code, alt(KeyCode::F(9)))],
    },
    Row {
        context: "Text view",
        keys: "F6 / Ctrl+F6",
        probes: &[probe(Text, f(6)), probe(Text, ctrl(KeyCode::F(6)))],
    },
    Row {
        context: "View",
        keys: "F7 / Ctrl+Enter / Shift+F7",
        probes: &[
            probe(Hex, f(7)),
            after(Hex, SEARCHED, ctrl(KeyCode::Enter)),
            after(Hex, SEARCHED, shift(KeyCode::F(7))),
        ],
    },
    Row {
        context: "Search",
        keys: "F2 / F4 / F5 / F6 / F7",
        probes: &[
            after(Hex, &[f(7)], f(2)),
            after(HexBlock, &[f(7)], f(4)),
            after(Hex, SEARCH_AGAIN, f(5)),
            after(Text, UTF16_SEARCH, f(6)),
            after(Code, &[f(7)], f(7)),
        ],
    },
    Row {
        context: "Search",
        keys: "F8 / F9 / Alt+S / Alt+Shift+S",
        probes: &[
            after(Hex, SEARCH_STOPPED, f(8)),
            after(Hex, &[f(7)], f(9)),
            after(Text, &[f(7)], alt(KeyCode::Char('s'))),
            after(Code, &[f(7)], alt(KeyCode::Char('S'))),
        ],
    },
    Row {
        context: "Hex / Code view",
        keys: "F8",
        probes: &[probe(Hex, f(8)), probe(Code, f(8))],
    },
    Row {
        context: "Text view",
        keys: "F8 / Alt+F8",
        probes: &[probe(Text, f(8)), probe(Text, alt(KeyCode::F(8)))],
    },
    Row {
        context: "Hex / Code view or edit",
        keys: "Alt+F8",
        probes: &[
            probe(Hex, alt(KeyCode::F(8))),
            probe(Code, alt(KeyCode::F(8))),
            probe(HexEdit, alt(KeyCode::F(8))),
        ],
    },
    Row {
        context: "PE header",
        keys: "F5 / F6 / F7 / F9",
        probes: &[
            after(Hex, &[plain(KeyCode::Up), f(8)], f(5)),
            after(Hex, &[f(8)], f(6)),
            after(Hex, &[f(8)], f(7)),
            after(Hex, &[f(8)], f(9)),
        ],
    },
    Row {
        context: "Code",
        keys: "Default labels 1–9, A–Z / 0",
        probes: &[probe(Code, ch('1')), after(Code, &[ch('1')], ch('0'))],
    },
    Row {
        context: "View",
        keys: "Backspace",
        probes: &[probe(Hex, plain(KeyCode::Backspace))],
    },
    Row {
        context: "View",
        keys: "+ / -",
        probes: &[probe(Hex, ch('+')), after(Hex, SLOT_MOVED, ch('-'))],
    },
    Row {
        context: "View / edit",
        keys: "Alt+S",
        probes: &[
            probe(Hex, alt(KeyCode::Char('s'))),
            probe(HexEdit, alt(KeyCode::Char('s'))),
        ],
    },
    Row {
        context: "View",
        keys: "Alt+1…8 / Alt+Minus / Alt+0",
        probes: &[
            after(Hex, SLOT_MOVED, alt(KeyCode::Char('1'))),
            after(Hex, SLOT, alt(KeyCode::Char('-'))),
            after(Hex, SLOT, alt(KeyCode::Char('0'))),
        ],
    },
    Row {
        context: "Code",
        keys: "Ctrl+F1 / Shift+F1",
        probes: &[
            probe(Code, ctrl(KeyCode::F(1))),
            probe(Code, shift(KeyCode::F(1))),
        ],
    },
    Row {
        context: "Code",
        keys: "/",
        probes: &[witnessed(
            Code,
            &[plain(KeyCode::Down)],
            ch('/'),
            &[plain(KeyCode::Up)],
        )],
    },
    Row {
        context: "Hex / Code view",
        keys: "* / [ / ]",
        probes: &[
            probe(Hex, ch('*')),
            after(HexBlock, &[plain(KeyCode::Right)], ch('[')),
            after(HexBlock, &[ch('[')], ch(']')),
            probe(CodeBlock, ch('[')),
        ],
    },
    Row {
        context: "Hex / Code view",
        keys: "Ctrl+* or Ctrl+K / Alt+*",
        probes: &[
            probe(Hex, ctrl(KeyCode::Char('*'))),
            probe(Hex, ctrl(KeyCode::Char('k'))),
            after(HexBlock, &[plain(KeyCode::Right)], alt(KeyCode::Char('*'))),
        ],
    },
    Row {
        context: "Blocks",
        keys: "Insert",
        probes: &[probe(HexBlock, plain(KeyCode::Insert))],
    },
    Row {
        context: "Blocks",
        keys: "F2 / Ctrl+F2",
        probes: &[probe(HexBlock, f(2)), probe(HexBlock, ctrl(KeyCode::F(2)))],
    },
    Row {
        context: "Blocks",
        keys: "Alt+F2",
        probes: &[probe(HexBlock, alt(KeyCode::F(2)))],
    },
    Row {
        context: "Code, no block",
        keys: "Alt+F2",
        probes: &[probe(CodeEdit, alt(KeyCode::F(2)))],
    },
    Row {
        context: "Blocks",
        keys: "Shift+F2/F5/F6",
        probes: &[
            probe(HexBlock, shift(KeyCode::F(2))),
            probe(HexBlock, shift(KeyCode::F(5))),
            probe(HexBlock, shift(KeyCode::F(6))),
        ],
    },
    Row {
        context: "Hex / Decode view",
        keys: "F12 / Shift+F12 / ;",
        probes: &[
            probe(Hex, f(12)),
            probe(Code, shift(KeyCode::F(12))),
            probe(Code, ch(';')),
        ],
    },
    Row {
        context: "Hex view",
        keys: "Alt+M / Alt+N",
        probes: &[
            probe(Hex, alt(KeyCode::Char('m'))),
            after(Hex, MARKED, alt(KeyCode::Char('n'))),
        ],
    },
    Row {
        context: "View",
        keys: "Ctrl+F10",
        probes: &[probe(Hex, ctrl(KeyCode::F(10)))],
    },
    Row {
        context: "View",
        keys: "Alt+=",
        probes: &[probe(Hex, alt(KeyCode::Char('=')))],
    },
    Row {
        context: "View",
        keys: "Ctrl+. / Ctrl+-",
        probes: &[
            probe(Hex, ctrl(KeyCode::Char('.'))),
            probe(Hex, ctrl(KeyCode::Char('-'))),
        ],
    },
    Row {
        context: "View",
        keys: "F11",
        probes: &[probe(Hex, f(11))],
    },
    Row {
        context: "View",
        keys: "F9 / Tab",
        probes: &[probe(Hex, f(9)), probe(Hex, plain(KeyCode::Tab))],
    },
    Row {
        context: "View",
        keys: "Esc / F10",
        probes: &[probe(Hex, plain(KeyCode::Esc)), probe(Hex, f(10))],
    },
];

/// Text rows also need tab characters after the entry code.
fn fixture(base: Base) -> Vec<u8> {
    let mut bytes = pe_fixture();
    if matches!(base, Text) {
        bytes[0x210..0x217].copy_from_slice(b"A\tB\tC\r\n");
    }
    bytes
}

/// Searches advance in the event loop, so the probe completes them here.
fn settle(ui: &mut Ui<MemorySource>) {
    for _ in 0..100_000 {
        if !ui.editor.is_searching() {
            return;
        }
        ui.advance_search();
    }
    panic!("the search did not finish");
}

fn prepare(base: Base) -> Ui<MemorySource> {
    prepare_in(ui(&fixture(base)), base)
}

fn prepare_in(mut ui: Ui<MemorySource>, base: Base) -> Ui<MemorySource> {
    let mode = match base {
        Text => ViewMode::Text,
        Hex | HexEdit | HexBlock => ViewMode::Hex,
        Code | CodeEdit | CodeBlock => ViewMode::Code,
    };
    ui.editor.dispatch(Command::SetMode(mode)).unwrap();
    ui.dispatch(Command::GotoFileTarget(FileOffset::new(ENTRY)));
    assert_eq!(ui.editor.cursor().get(), ENTRY, "{base:?}");
    match base {
        HexEdit | CodeEdit => {
            key(&mut ui, KeyCode::F(3));
            assert!(ui.editor.is_editing(), "{base:?}");
        }
        HexBlock | CodeBlock => {
            ui.editor.dispatch(Command::ToggleBlock).unwrap();
            for _ in 0..3 {
                key(&mut ui, KeyCode::Right);
            }
            ui.editor.dispatch(Command::ToggleBlock).unwrap();
            assert!(
                ui.editor
                    .block_selection()
                    .is_some_and(|block| !block.is_marking),
                "{base:?}"
            );
        }
        Text | Hex | Code => {}
    }
    ui
}

fn dialog_name(dialog: &Dialog) -> &'static str {
    match dialog {
        Dialog::Annotations(_) => "Names",
        Dialog::NameTransfer(_) => "name transfer",
        Dialog::Input(_) => "prompt",
        Dialog::TextPatch(_) => "ISO-2022-JP Text patch",
        Dialog::Base(_) => "display base",
        Dialog::Resize(_) => "resize confirmation",
        Dialog::Search(_) => "Search",
        Dialog::MultiSearch(_) => "Search Files",
        Dialog::Replacement(_) => "replacement",
        Dialog::BytePattern(_) => "fill pattern",
        Dialog::Crypt(_) => "Crypt",
        Dialog::Strings(_) => "Strings",
        Dialog::References(_) => "references",
        Dialog::Patches(_) => "patches",
        Dialog::Compare(_) => "compare",
        Dialog::PatchGroups(_) => "patch groups",
        Dialog::Live(_) => "share session",
        Dialog::LiveQuestion => "proposed change",
        Dialog::PeChecksum(_) => "PE checksum",
        Dialog::SearchNotice(_) => "search notice",
        Dialog::SearchCount(_) => "search count",
        Dialog::MacroNotLoaded(_) => "macro notice",
        Dialog::OpenAlert { .. } => "open alert",
        Dialog::FileName(_) => "file name prompt",
        Dialog::PasteReview(_) => "paste review",
        Dialog::Highlight(_) => "highlight prompt",
        Dialog::ReplaceRun(_) => "replace question",
        Dialog::SearchMiss(_) | Dialog::OtherMiss(_) => "not-found notice",
        Dialog::ReferenceMiss => "reference notice",
        Dialog::BlockWrite(_) => "Write block",
        Dialog::BlockRead(_) => "Read block",
        Dialog::BlockTransfer(_) => "block transfer confirmation",
        Dialog::Calculator => "Calculator",
        Dialog::Assembly(_) => "assembler",
        Dialog::Integer(_) => "integer editor",
        Dialog::IntegerChoice(_) => "integer chooser",
        Dialog::CursorOffsets(_) => "offset chooser",
        Dialog::Extensions(_) => "Extensions",
        Dialog::Screen(_) => "Extension view",
        Dialog::Help(_) => "Help",
        Dialog::KeyHints(_) => "function-key menu",
        Dialog::CommandIndex(_) => "command catalog",
        Dialog::Macro(_) => "macro list",
        Dialog::License(_) => "License",
        Dialog::FileInformation(_) => "file information",
        Dialog::CodeRow(_) => "Decode row",
        Dialog::InstructionRelocations(_) => "Instruction relocations",
        Dialog::Mode(_) => "mode chooser",
        Dialog::LineFeed(_) => "line ending chooser",
        Dialog::TextEncoding(_) => "table chooser",
        Dialog::Analysis(_) => "header panel",
        Dialog::LogicalSection(_) => "logical section",
        Dialog::AddressMap(_) => "address map",
    }
}

struct Snapshot {
    mode: ViewMode,
    editing: bool,
    dialog: Option<&'static str>,
    save: bool,
    cursor: u64,
    block: Option<(u64, u64, bool)>,
    bytes: Vec<u8>,
    screen: String,
    caret: Option<(u16, u16)>,
    bytewise_references: bool,
}

fn snapshot(ui: &mut Ui<MemorySource>) -> Snapshot {
    Snapshot {
        mode: ui.editor.mode(),
        editing: ui.editor.is_editing(),
        dialog: ui.dialog.as_ref().map(dialog_name),
        save: ui.save_display.is_some(),
        cursor: ui.editor.cursor().get(),
        block: ui
            .editor
            .block_selection()
            .map(|block| (block.range.offset.get(), block.range.len, block.is_marking)),
        bytes: bytes(ui),
        screen: screen(ui, 100, 30),
        bytewise_references: ui.editor.reference_bytewise(),
        caret: {
            let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
            terminal.draw(|frame| ui.render(frame)).unwrap();
            ui.has_input_caret()
                .then(|| terminal.get_cursor_position().unwrap())
                .map(|position| (position.x, position.y))
        },
    }
}

fn key_name((code, modifiers): Press) -> String {
    let mut name = String::new();
    for (flag, label) in [
        (KeyModifiers::CONTROL, "Ctrl+"),
        (KeyModifiers::ALT, "Alt+"),
        (KeyModifiers::SHIFT, "Shift+"),
    ] {
        if modifiers.contains(flag) {
            name.push_str(label);
        }
    }
    match code {
        KeyCode::F(slot) => write!(name, "F{slot}").unwrap(),
        KeyCode::Char(character) => name.push(character),
        other => write!(name, "{other:?}").unwrap(),
    }
    name
}

fn press(ui: &mut Ui<MemorySource>, key: Press) -> UiAction {
    let action = ui.key(KeyEvent::new(key.0, key.1));
    settle(ui);
    action
}

/// Press the setup keys. A search followed by Esc reads 16 bytes and stays
/// active, so that Esc stops it.
fn set_up(ui: &mut Ui<MemorySource>, keys: &[Press]) {
    for (index, &key) in keys.iter().enumerate() {
        if keys.get(index + 1) != Some(&plain(KeyCode::Esc)) {
            press(ui, key);
            continue;
        }
        ui.key(KeyEvent::new(key.0, key.1));
        if ui.editor.is_searching() {
            ui.editor.scan_search(16).unwrap();
        }
    }
}

fn effect(ui: &mut Ui<MemorySource>, key: Press, original: &[u8]) -> String {
    let before = snapshot(ui);
    let action = press(ui, key);
    let after = snapshot(ui);
    describe(&before, &after, action, original)
}

fn describe(before: &Snapshot, after: &Snapshot, action: UiAction, original: &[u8]) -> String {
    let mut effect = Vec::new();
    match action {
        UiAction::Continue => {}
        UiAction::Exit => effect.push("quits, opening time".to_owned()),
        UiAction::ExitKeepTimestamp => effect.push("quits, current time".to_owned()),
        other => {
            let name = format!("{other:?}");
            let name = name.split(['(', ' ', '{']).next().unwrap_or_default();
            effect.push(format!("runs {name}"));
        }
    }
    if (after.mode, after.editing) != (before.mode, before.editing) {
        let state = if after.editing { "edit" } else { "view" };
        effect.push(format!("{:?} {state}", after.mode));
    }
    match (before.dialog, after.dialog) {
        (old, Some(new)) if old != Some(new) => effect.push(format!("opens {new}")),
        (Some(old), None) => effect.push(format!("closes {old}")),
        _ => {}
    }
    if after.save != before.save {
        effect.push(
            if after.save {
                "opens save display"
            } else {
                "closes save display"
            }
            .to_owned(),
        );
    }
    if after.cursor != before.cursor {
        effect.push(format!("offset {:X}h → {:X}h", before.cursor, after.cursor));
    }
    if after.block != before.block {
        effect.push(match after.block {
            None => "block cleared".to_owned(),
            Some((_, _, true)) => "marking".to_owned(),
            Some((start, len, false)) => format!("block {start:X}h, {len} bytes"),
        });
    }
    if after.bytewise_references != before.bytewise_references {
        effect.push(
            if after.bytewise_references {
                "references scan every byte"
            } else {
                "references scan instructions"
            }
            .to_owned(),
        );
    }
    if after.bytes != before.bytes {
        effect.push(
            if after.bytes.as_slice() == original {
                "change undone"
            } else {
                "bytes changed"
            }
            .to_owned(),
        );
    }
    if effect.is_empty() {
        effect.push(
            if after.screen != before.screen {
                "updates the screen"
            } else if after.caret != before.caret {
                "moves the caret"
            } else {
                "no effect"
            }
            .to_owned(),
        );
    }
    effect.join(", ")
}

fn run(probe: &Probe) -> String {
    let original = fixture(probe.base);
    let mut ui = prepare(probe.base);
    set_up(&mut ui, probe.setup);
    if probe.witness.is_empty() {
        return effect(&mut ui, probe.key, &original);
    }
    let mut control = prepare(probe.base);
    for &key in probe.setup.iter().chain(probe.witness) {
        press(&mut control, key);
    }
    let action = press(&mut ui, probe.key);
    for &key in probe.witness {
        press(&mut ui, key);
    }
    let witness: Vec<_> = probe.witness.iter().map(|&key| key_name(key)).collect();
    match describe(
        &snapshot(&mut control),
        &snapshot(&mut ui),
        action,
        &original,
    )
    .as_str()
    {
        "no effect" => "no effect".to_owned(),
        changed => format!("changes what {} shows: {changed}", witness.join(" ")),
    }
}

fn contract_rows() -> Vec<(String, String)> {
    let contract = include_str!("../../../../docs/compatibility.md");
    let start = contract
        .find("### 2.1 Initial binding inventory")
        .expect("contract binding inventory");
    contract[start..]
        .lines()
        .skip_while(|line| !line.starts_with("| Context |"))
        .skip(2)
        .take_while(|line| line.starts_with('|'))
        .map(|line| {
            let cells: Vec<_> = line.split('|').map(str::trim).collect();
            (cells[1].to_owned(), cells[2].to_owned())
        })
        .collect()
}

const HEADING: &str = "# Contract binding results

Generated from the [initial binding inventory](../compatibility.md#21-initial-binding-inventory).
Each contract row runs in one or more native states on the generated PE32+
image of the terminal tests, starting at its entry instruction at file offset
200h. The setup keys run first; the result describes what the probed key
changed. A test fails when the contract rows change without this table, or
when a probed key has no effect in its state.

States: Hex, Code, and Text view; Hex and Code edit after F3; and a completed
block of four bytes from 200h. Text adds tab characters at 211h and 213h.
Searches run to completion after each key, except that Esc stops one after 16
bytes. For state without its own display, such as the boundaries that `/`
clears, the result compares the keys that reveal it with and without the
probed key. Detailed results for every function key and modifier
layer are in the [document function inventory](native-document-functions.md),
and dialog keys are in the [dialog function inventory](native-dialog-functions.md).

| Context | Keys | State | Setup | Key | Result |
| --- | --- | --- | --- | --- | --- |
";

#[test]
fn every_contract_binding_acts_in_its_context() {
    let listed: Vec<_> = ROWS
        .iter()
        .map(|row| (row.context.to_owned(), row.keys.to_owned()))
        .collect();
    assert_eq!(
        contract_rows(),
        listed,
        "Update the contract binding probes with docs/compatibility.md section 2.1"
    );
    let mut output = HEADING.to_owned();
    let mut idle = Vec::new();
    for row in ROWS {
        for probe in row.probes {
            let result = run(probe);
            let setup: Vec<_> = probe.setup.iter().map(|&press| key_name(press)).collect();
            let key = key_name(probe.key);
            if result == "no effect" {
                idle.push(format!(
                    "{}: {key} after {setup:?} in {:?}",
                    row.context, probe.base
                ));
            }
            writeln!(
                output,
                "| {} | {} | {:?} | {} | {key} | {result} |",
                row.context,
                row.keys,
                probe.base,
                setup.join(" "),
            )
            .unwrap();
        }
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/reference/native-contract-bindings.md");
    let update =
        std::env::var_os("HIEWBIE_UPDATE_FUNCTION_INVENTORY").as_deref() == Some("1".as_ref());
    if update {
        std::fs::write(path, &output).unwrap();
    }
    assert!(
        idle.is_empty(),
        "Contract keys without an effect:\n{}",
        idle.join("\n")
    );
    if update {
        return;
    }
    assert_eq!(
        include_str!("../../../../docs/reference/native-contract-bindings.md"),
        output,
        "Regenerate the contract binding results with HIEWBIE_UPDATE_FUNCTION_INVENTORY=1 after reviewing the changes."
    );
}

/// Press every function key and every contract key, then answer what opens.
#[test]
fn no_key_edits_or_saves_in_a_read_only_session() {
    const ANSWERS: [&[Press]; 4] = [
        &[plain(KeyCode::Enter)],
        &[ch('4'), ch('1'), plain(KeyCode::Enter)],
        &[plain(KeyCode::Down), plain(KeyCode::Enter), f(9)],
        &[f(3), ch('4'), ch('1'), f(9), f(10)],
    ];
    let functions = (1..=12).flat_map(|slot| {
        let code = KeyCode::F(slot);
        [plain(code), shift(code), ctrl(code), alt(code)]
    });
    let contract = ROWS
        .iter()
        .flat_map(|row| row.probes)
        .flat_map(|probe| probe.setup.iter().copied().chain([probe.key]));
    let mut keys: Vec<Press> = Vec::new();
    for key in functions.chain(contract) {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    let mut changed_when_writable = 0;
    for base in [Text, Hex, Code, HexBlock, CodeBlock] {
        let original = fixture(base);
        for &first in &keys {
            for answer in ANSWERS {
                let drive = |read_only| {
                    let document = Document::new(MemorySource::new(original.clone()));
                    let editor = Editor::new(document, read_only);
                    let mut ui = prepare_in(Ui::new(editor, "fixture.bin".into()), base);
                    let mut saves = false;
                    for &key in std::iter::once(&first).chain(answer) {
                        saves |= matches!(
                            press(&mut ui, key),
                            UiAction::Save
                                | UiAction::SaveDevice { .. }
                                | UiAction::ApproveMetadata(_)
                                | UiAction::SaveDense(
                                    SaveDestination::Original | SaveDestination::Acknowledged(_)
                                )
                                | UiAction::StartBlockImport
                        );
                    }
                    (ui, saves)
                };
                let (mut ui, saves) = drive(true);
                let context = format!("{base:?}: {} then {answer:?}", key_name(first));
                assert!(!saves, "{context}");
                assert!(!ui.editor.is_editing(), "{context}");
                assert!(!ui.editor.document().is_dirty(), "{context}");
                let mut bytes = vec![0; original.len()];
                ui.editor
                    .document_mut()
                    .read_at(FileOffset::new(0), &mut bytes)
                    .unwrap();
                assert_eq!(bytes, original, "{context}");
                if first.1.is_empty() {
                    let (ui, saves) = drive(false);
                    changed_when_writable += usize::from(saves || ui.editor.document().is_dirty());
                }
            }
        }
    }
    assert!(changed_when_writable > 50, "{changed_when_writable}");
}
