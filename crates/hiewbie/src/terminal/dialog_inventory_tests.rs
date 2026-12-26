use std::fmt::Write as _;

use ratatui::Frame;

use super::*;

#[path = "dialog_resize_tests.rs"]
pub(in crate::terminal) mod resize;
#[path = "utility_dialog_inventory.rs"]
mod utilities_inventory;

const HEADING: &str = "# Native dialog function keys

Generated from the binding tables used to render the native terminal footer.
Each row identifies a dialog state, the active modifier layer when applicable,
and the matching scenario in the [HIEW 8.63 reference inventory](hiew-8.63.md#differential-scenario-inventory).
Those scenarios link to runtime observations and acceptance owners. This table
records current hiewbie behavior at 100×30 on generated input.

Unlisted slots have no binding in the captured layer. **Unavailable** records
the reason from the binding. **Unlabeled** identifies a binding with an empty
footer label, and **outside footer** identifies bindings outside that style's
displayed slots. Ctrl+G is shown when the binding explicitly registers the
shared Help alias. In each of those states the generator opens Help with Ctrl+G
and requires every labeled footer function to have a Help row with the same
availability. Rows marked as Help shortcuts list the modified actions
exposed by Help while the footer shows its ordinary layer. In the top-level DOS
header, macOS displays C-n for F11 Prev. Non-function controls and custom
footer text are covered in
the [command guide](../commands.md). The [macro step list](../commands.md#semantic-macros)
shows its ordinary commands in the body. The inventory includes the executable
Help rows of the macro list and the step list with the current availability. For Text, Hex, and Decode outside a dialog,
see the [document function keys](native-document-functions.md). Escape and
Backspace in the same states are in the [ordinary key inventory](native-dialog-ordinary-keys.md).

In the H21 fixtures, NE SelfLd leaves the summary in place when the file
has no recognized self-loader table. In the loader panel only checked
procedure targets act. LE/LX EntDDB leaves the tested summary in place.
The labels remain visible in those measured states.

| Context | Reference | Bindings |
| --- | --- | --- |
";

pub(super) fn observe(
    output: &mut String,
    app: &mut Ui<MemorySource>,
    context: &str,
    reference: &str,
    expected_tables: usize,
) -> String {
    resize::editor(context, app);
    let screen = record_frame(output, context, reference, expected_tables, |frame| {
        app.render(frame);
    });
    // The Help check restores the state, so key probes skip it to save time.
    if KEY_PROBE.with_borrow(Option::is_none) {
        if !app.held_modifiers.is_empty() {
            check_modifier_reset(app, context);
        }
        check_help_fallback(app, context);
    }
    if PASTE_PROBE.get() && app.has_input_caret() {
        check_paste_boundary(app, context);
        check_caret_shape(app, context);
    }
    let probe = KEY_PROBE.with_borrow_mut(|probe| {
        let probe = probe.as_mut()?;
        let index = probe.seen;
        probe.seen += 1;
        if probe.target == usize::MAX {
            probe.screens.push((context.to_owned(), screen_rows(app)));
        }
        (index == probe.target).then_some(probe.code)
    });
    if let Some(code) = probe {
        let known =
            KEY_PROBE.with_borrow_mut(|probe| std::mem::take(&mut probe.as_mut().unwrap().known));
        let effect = ordinary_key_effect(app, code, &known, context);
        KEY_PROBE.with_borrow_mut(|probe| {
            probe.as_mut().unwrap().effect = Some((context.to_owned(), effect));
        });
        std::panic::panic_any(StopWalk);
    }
    screen
}

/// Replays one walk to its observed state number `target`, presses an ordinary
/// key there, and stops the walk. Enter is not probed: in a file-name prompt it
/// would write into the test's working directory.
struct KeyProbe {
    target: usize,
    seen: usize,
    code: KeyCode,
    /// The states of a complete run of the same walk, used to name the result.
    known: Vec<(String, Vec<String>)>,
    screens: Vec<(String, Vec<String>)>,
    effect: Option<(String, String)>,
}

struct StopWalk;

thread_local! {
    static KEY_PROBE: std::cell::RefCell<Option<KeyProbe>> =
        const { std::cell::RefCell::new(None) };
}

fn screen_rows(app: &mut Ui<MemorySource>) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    let frame = terminal.draw(|frame| app.render(frame)).unwrap();
    frame
        .buffer
        .content
        .chunks(100)
        .map(|row| row.iter().map(|cell| cell.symbol()).collect())
        .collect()
}

fn overlay_open(app: &Ui<MemorySource>) -> bool {
    app.dialog.is_some()
        || app.save_display.is_some()
        || app.screen_export.is_some()
        || app.analysis_preparation.is_some()
        || app.editor.is_searching()
}

#[derive(Debug, PartialEq)]
struct Snapshot {
    buffer: ratatui::buffer::Buffer,
    caret: ratatui::layout::Position,
    input: bool,
    mode: ViewMode,
    editing: bool,
    pending_nibble: Option<u8>,
    dialog: Option<std::mem::Discriminant<Dialog>>,
    cursor: hiewbie_core::FileOffset,
    block: Option<hiewbie_core::BlockSelection>,
    generation: u64,
    dirty: bool,
    bytes: Vec<u8>,
}

fn snapshot(app: &mut Ui<MemorySource>) -> Snapshot {
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    Snapshot {
        buffer: terminal.backend().buffer().clone(),
        caret: terminal.get_cursor_position().unwrap(),
        input: app.has_input_caret(),
        mode: app.editor.mode(),
        editing: app.editor.is_editing(),
        pending_nibble: app.pending_nibble,
        dialog: app.dialog.as_ref().map(std::mem::discriminant),
        cursor: app.editor.cursor(),
        block: app.editor.block_selection(),
        generation: app.editor.document().generation(),
        dirty: app.editor.document().is_dirty(),
        bytes: bytes(app),
    }
}

#[test]
fn direct_chooser_keys_match_arrow_selection() {
    for (open, next, count) in [(4, 4, 3), (6, 6, 4)] {
        for slot in (1..=count).chain([next]) {
            let start = || {
                let mut app = ui(b"a\r\nb\nc\rd\0");
                app.dispatch(Command::SetMode(ViewMode::Text));
                key(&mut app, KeyCode::F(open));
                app
            };
            let mut direct = start();
            key(&mut direct, KeyCode::F(slot));
            let mut arrows = start();
            let index = if slot == next { 1 } else { slot - 1 };
            for _ in 0..index {
                key(&mut arrows, KeyCode::Down);
            }
            key(&mut arrows, KeyCode::Enter);
            assert!(direct.dialog.is_none() && arrows.dialog.is_none());
            assert_eq!(direct.editor.mode(), arrows.editor.mode());
            assert_eq!(direct.editor.cursor(), arrows.editor.cursor());
            assert_eq!(bytes(&mut direct), bytes(&mut arrows));
            if open == 6 {
                // Reopen to check which of the four line endings actually took effect.
                key(&mut direct, KeyCode::F(open));
                key(&mut arrows, KeyCode::F(open));
                assert_eq!(
                    snapshot(&mut direct),
                    snapshot(&mut arrows),
                    "LineFeed F{slot}"
                );
            }
        }
    }
}

/// These five dialogs have no modified F9 action. A held key must never
/// start a document save or disturb the field when the layer changes.
fn check_modifier_reset(app: &mut Ui<MemorySource>, context: &str) {
    let held = app.held_modifiers;
    let active = snapshot(app);
    app.update_held_modifiers(KeyModifiers::NONE, false);
    let ordinary = snapshot(app);
    for focus_lost in [false, true] {
        app.update_held_modifiers(held, true);
        let action = app.key(KeyEvent::new(KeyCode::F(9), held));
        assert!(
            matches!(action, UiAction::Continue),
            "{context}: {action:?}"
        );
        assert_eq!(snapshot(app), active, "{context}: modified F9");
        if focus_lost {
            app.clear_held_modifiers();
        } else {
            app.update_held_modifiers(KeyModifiers::NONE, false);
        }
        assert_eq!(
            snapshot(app),
            ordinary,
            "{context}: focus loss {focus_lost}"
        );
        // An ordinary Help key must reach this dialog, even after focus loss.
        key(app, KeyCode::F(1));
        assert!(app.active_help().is_some(), "{context}: no Help");
        key(app, KeyCode::Esc);
        assert_eq!(snapshot(app), ordinary, "{context}: return from Help");
    }
    app.update_held_modifiers(held, true);
    assert_eq!(snapshot(app), active, "{context}: restored modifier");
}

fn ordinary_key_effect(
    app: &mut Ui<MemorySource>,
    code: KeyCode,
    known: &[(String, Vec<String>)],
    context: &str,
) -> String {
    // The event loop reads keys in these phases itself and never calls Ui::key.
    if matches!(
        app.save_display,
        Some(SaveDisplay::SyncingCheckpoint | SaveDisplay::Finishing(_))
    ) {
        return if code == KeyCode::Esc {
            "save worker cancels before publication".to_owned()
        } else {
            "save worker ignores it".to_owned()
        };
    }
    let recovery = matches!(app.save_display, Some(SaveDisplay::DeviceRecovery { .. }));
    let before = screen_rows(app);
    let caret = app.has_input_caret();
    let dialog = app.dialog.as_ref().map(std::mem::discriminant);
    let bytes = bytes(app);
    let generation = app.editor.document().generation();
    let cursor = app.editor.cursor();
    let held = app.held_modifiers;
    let action = app.key(KeyEvent::new(code, held));
    let exited = matches!(action, UiAction::Exit | UiAction::ExitKeepTimestamp);
    let after = screen_rows(app);
    let mut effect = Vec::new();
    match action {
        UiAction::Continue => {}
        UiAction::Exit | UiAction::ExitKeepTimestamp => effect.push("exits the editor".to_owned()),
        other => {
            let name = format!("{other:?}");
            let name = name.split(['(', ' ', '{']).next().unwrap_or_default();
            effect.push(format!("runs {name}"));
        }
    }
    let changed = before
        .iter()
        .zip(&after)
        .filter(|(old, new)| old != new)
        .count();
    let position = known
        .iter()
        .position(|(name, _)| name == context)
        .unwrap_or(known.len());
    let earlier = known[..position]
        .iter()
        .rev()
        .find(|(_, screen)| *screen == after);
    let later = known[position..]
        .iter()
        .find(|(_, screen)| *screen == after);
    let ran = !effect.is_empty();
    if changed == 0 {
        if !ran {
            effect.push("no effect".to_owned());
        }
    } else if !overlay_open(app) {
        effect.push("closes".to_owned());
    } else if let Some((name, _)) = earlier {
        effect.push(format!("returns to {name}"));
    } else if let Some((name, _)) = later {
        effect.push(format!("shows {name}"));
    } else if caret
        && app.has_input_caret()
        && changed <= 2
        && app.dialog.as_ref().map(std::mem::discriminant) == dialog
    {
        effect.push("edits the field".to_owned());
    } else {
        effect.push("changes the panel".to_owned());
    }
    if app.editor.cursor() != cursor {
        effect.push(format!("moves to {:#x}", app.editor.cursor().get()));
    }
    let changed_bytes =
        super::bytes(app) != bytes || app.editor.document().generation() != generation;
    // KEY-007: Escape cancels the active operation before it exits. Device
    // recovery has nothing to cancel; it waits for F9 or Ctrl+S, or Q.
    assert!(
        !exited && !changed_bytes,
        "{context}: {code:?} exited or changed bytes"
    );
    if code == KeyCode::Esc && !held.is_empty() {
        assert_eq!(effect, ["no effect"], "{context}: modified Escape");
        app.update_held_modifiers(KeyModifiers::NONE, false);
        let canceled = ordinary_key_effect(app, code, known, context);
        return format!("no effect, after release {canceled}");
    }
    assert!(
        code != KeyCode::Esc || changed != 0 || ran || recovery,
        "{context}: Escape did nothing"
    );
    effect.join(", ")
}

thread_local! {
    static PASTE_PROBE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static PASTE_ROUTES: std::cell::RefCell<Vec<(String, bool)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Rejected paste must leave the draft, caret, dialog, and bytes unchanged, both
/// for terminal paste and for explicit clipboard activation.
/// The caret of every field shows its insert mode, and Insert switches it.
fn check_caret_shape(app: &mut Ui<MemorySource>, context: &str) {
    // The first key changes the function bar of the block pattern window.
    let body = |app: &mut _| screen_text(app).chars().take(100 * 29).collect::<String>();
    let before = app.input_caret();
    let screen = body(app);
    let mut modes = vec![before];
    for _ in 0..2 {
        if matches!(app.dialog, Some(Dialog::BlockRead(_))) {
            // Insert alone chooses how the block goes into the file.
            control(app, KeyCode::Insert);
        } else {
            key(app, KeyCode::Insert);
        }
        modes.push(app.input_caret());
    }
    let expected = if before == Some(CaretMode::Edit) {
        // Bits have no insert mode. HIEW 8.63 keeps the shape there.
        [CaretMode::Edit; 3]
    } else {
        [
            CaretMode::Overwrite,
            CaretMode::Insert,
            CaretMode::Overwrite,
        ]
    };
    assert_eq!(modes, expected.map(Some), "{context}");
    assert_eq!(body(app), screen, "{context}: Insert changed the field");
}

fn check_paste_boundary(app: &mut Ui<MemorySource>, context: &str) {
    // A rejection message can add a dialog row above the field, so compare the
    // caret column and the field row rather than the absolute caret position.
    fn state(app: &mut Ui<MemorySource>) -> (u16, String) {
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        let cells = terminal
            .draw(|frame| app.render(frame))
            .unwrap()
            .buffer
            .content
            .clone();
        let caret = terminal.get_cursor_position().unwrap();
        let row = cells
            .chunks(100)
            .nth(usize::from(caret.y))
            .unwrap()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        (caret.x, row)
    }

    let before = state(app);
    let message = (app.message.clone(), app.show_hex_message);
    let screen = screen_text(app);
    let dialog = app.dialog.as_ref().map(std::mem::discriminant);
    let export = app.screen_export.is_some();
    let bytes = bytes(app);
    let generation = app.editor.document().generation();
    let oversized = "A".repeat(1 << 20);
    let clipboard = KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL);
    let mut explicit = false;
    for (name, payload) in [
        ("terminal controls", Ok("\u{1b}[201~\u{1b}[20~")),
        ("a line feed", Ok("x\ny")),
        ("a carriage return", Ok("x\r")),
        ("a C1 control", Ok("x\u{9b}2J")),
        ("oversized input", Ok(oversized.as_str())),
        ("an unavailable clipboard", Err("Clipboard unavailable")),
    ] {
        let mut routes = vec!["clipboard"];
        if let Ok(text) = payload {
            app.paste(text);
            routes.insert(0, "terminal paste");
        }
        for route in routes {
            if route == "clipboard" {
                // The reader gets the field limit; this one returns the text regardless.
                let read = |_| payload.map(str::to_owned);
                if app.clipboard_key(clipboard, read) {
                    explicit = true;
                } else {
                    // Without a clipboard route the key reaches ordinary dispatch.
                    control(app, KeyCode::Char('v'));
                }
            }
            if !app.has_input_caret() {
                // Some prompts report the rejection in a message box that Esc acknowledges.
                assert!(
                    screen_text(app).contains("Paste") || screen_text(app).contains("Clipboard"),
                    "{context}: {route} with {name} left the field without a message"
                );
                key(app, KeyCode::Esc);
                assert!(
                    app.has_input_caret(),
                    "{context}: Esc after {name} left the field"
                );
            }
            assert_eq!(
                state(app),
                before,
                "{context}: {route} with {name} changed the draft or caret"
            );
            let state = app.dialog.as_ref().map(std::mem::discriminant);
            assert_eq!(state, dialog, "{context}: {route} with {name}");
            assert_eq!(
                app.screen_export.is_some(),
                export,
                "{context}: {route} with {name}"
            );
            let current = app.editor.document().generation();
            assert_eq!(current, generation, "{context}: {route} with {name}");
            assert_eq!(
                super::bytes(app),
                bytes,
                "{context}: {route} with {name} changed bytes"
            );
        }
    }
    PASTE_ROUTES.with_borrow_mut(|routes| routes.push((context.to_owned(), explicit)));
    // An empty paste is accepted and clears a rejection kept in the prompt.
    // Prompts that report it in the status line leave the next key to clear it.
    app.paste("");
    (app.message, app.show_hex_message) = message;
    assert_eq!(
        screen_text(app),
        screen,
        "{context}: an empty paste did not restore the prompt"
    );
}

fn screen_text(app: &mut Ui<MemorySource>) -> String {
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    let frame = terminal.draw(|frame| app.render(frame)).unwrap();
    frame
        .buffer
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

/// Ctrl+G must open Help with every labeled footer function of the current
/// layer, so a terminal that cannot send function keys reaches the same actions.
fn check_help_fallback(app: &mut Ui<MemorySource>, context: &str) {
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    let (_, tables) =
        modal_keys::inventory::capture(|| terminal.draw(|frame| app.render(frame)).unwrap());
    let Some(table) = tables.into_iter().next() else {
        return;
    };
    if !table
        .bindings
        .iter()
        .any(|binding| binding.slot == 1 && binding.help_fallback)
    {
        return;
    }
    let before = snapshot(app);
    let help_key = KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL);
    let mut gaps = Vec::new();
    let help = if let Some(prompt) = &mut app.screen_export {
        prompt.key(help_key, &History::default());
        prompt.help.as_mut()
    } else {
        control(app, KeyCode::Char('g'));
        app.active_help()
    };
    match help {
        None => gaps.push(format!("{context}: Ctrl+G opened no Help")),
        Some(help) => {
            let rows: Vec<_> = help.binding_rows().map(|(_, row)| row).collect();
            for binding in table
                .bindings
                .iter()
                .filter(|binding| binding.slot != 1 && !binding.label.is_empty())
            {
                let event = KeyEvent::new(KeyCode::F(binding.slot), table.modifiers);
                match rows.iter().find(|row| row.key == event) {
                    None => gaps.push(format!(
                        "{context}: F{} {} is missing from Help",
                        binding.slot, binding.label
                    )),
                    Some(row) if row.available == binding.unavailable.is_some() => {
                        gaps.push(format!(
                            "{context}: F{} {} availability differs in Help",
                            binding.slot, binding.label
                        ));
                    }
                    Some(_) => {}
                }
            }
        }
    }
    assert!(
        gaps.is_empty(),
        "Footer functions without a Ctrl+G Help route:\n{}",
        gaps.join("\n")
    );
    let escape = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    if let Some(prompt) = &mut app.screen_export {
        prompt.key(escape, &History::default());
    } else {
        key(app, KeyCode::Esc);
    }
    let mut after = snapshot(app);
    if context == "PE resource strings on entry" {
        // The first list action reveals F9 Filter, including Help (#379).
        let footer = &after.buffer.content[29 * 100..];
        let text: String = footer.iter().map(|cell| cell.symbol()).collect();
        let start = text.find("9Filter").expect("first action reveals Filter") + 1;
        for x in start..start + "Filter".len() {
            let index = 29 * 100 + x;
            assert_eq!(before.buffer.content[index].symbol(), " ");
            after.buffer.content[index] = before.buffer.content[index].clone();
        }
    }
    assert!(
        after == before,
        "{context}: Ctrl+G then Esc changed the frame, caret or document"
    );
}

pub(in crate::terminal) fn observe_frame(
    output: &mut String,
    context: &str,
    reference: &str,
    expected_tables: usize,
    mut render: impl FnMut(&mut Frame<'_>),
) -> String {
    resize::check(context, &mut render);
    record_frame(output, context, reference, expected_tables, render)
}

/// The function bar and Help name the keys, not the text of a window (WIN-03).
fn check_key_texts(context: &str, screen: &str) {
    if context.contains("Help") {
        return;
    }
    // `Enter filename` is a prompt, and `Enter applies` names the key.
    let named = |row: &str, key: &str| {
        row.match_indices(key).any(|(index, _)| {
            let next = row[index + key.len()..]
                .split(|next: char| !next.is_ascii_lowercase())
                .next()
                .unwrap_or_default();
            next.len() > 1 && (key != "Enter " || next.ends_with('s'))
        })
    };
    let bar = screen.lines().count() - 1;
    for row in screen.lines().take(bar) {
        assert!(
            !["Esc ", "Escape ", "Enter ", "Tab "]
                .iter()
                .any(|key| named(row, key)),
            "{context} names an ordinary key: {row}"
        );
    }
}

fn record_frame(
    output: &mut String,
    context: &str,
    reference: &str,
    expected_tables: usize,
    render: impl FnOnce(&mut Frame<'_>),
) -> String {
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    let (frame, tables) = modal_keys::inventory::capture(|| terminal.draw(render).unwrap());
    let screen = frame
        .buffer
        .content
        .chunks(100)
        .map(|row| {
            row.iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(tables.len(), expected_tables, "{context}:\n{screen}");
    check_key_texts(context, &screen);
    write!(output, "| {context} | {reference} | ").unwrap();
    if let Some(table) = tables.first() {
        if !table.bindings.is_empty() && !table.bindings.iter().any(|binding| binding.help_fallback)
        {
            assert!(
                matches!(
                    context,
                    "Mode chooser" | "LineFeed chooser" // Arrows and Enter
                | "Device write recovery" // Ctrl+S
                | "Display Base list with Ctrl held"
                | "Display Base value with Ctrl held"
                | "Names with Shift held" // Release the modifier, Ctrl+G, Space
                | "Names with Ctrl held"
                | "Extension edit review with Alt held"
                | "Extension request with Alt held"
                | "Print block" // HIEW's prompt has only F9 Files; type the path
                | "Names import path" // The same prompt for the Names file keys
                | "Devices" // HIEW's list has no Help; F3 types a path
                ),
                "{context}: missing keyboard fallback"
            );
        }
        let prefix = match table.modifiers {
            KeyModifiers::NONE => "",
            KeyModifiers::CONTROL => "Ctrl+",
            KeyModifiers::ALT => "Alt+",
            KeyModifiers::SHIFT => "Shift+",
            other => panic!("Unhandled modifier layer {other:?} in {context}"),
        };
        let mut previous = 0;
        for binding in &table.bindings {
            assert!(binding.slot > previous, "Duplicate slot in {context}");
            if previous != 0 {
                output.push_str("<br>");
            }
            previous = binding.slot;
            write!(output, "`{prefix}F{}`", binding.slot).unwrap();
            if binding.help_fallback {
                output.push_str(" / `Ctrl+G`");
            }
            if binding.label.is_empty() {
                output.push_str(" **Unlabeled**");
            } else {
                write!(output, " {}", binding.label).unwrap();
            }
            if binding.slot > table.slots {
                output.push_str(" **Outside footer**");
            }
            if let Some(reason) = binding.unavailable {
                write!(output, " **Unavailable** ({})", reason.replace('|', "\\|")).unwrap();
            }
        }
        if table.bindings.is_empty() {
            output.push_str("Empty binding table");
        }
    } else {
        output.push_str("No shared binding table");
    }
    output.push_str(" |\n");
    screen
}

pub(in crate::terminal) fn help_binding_index(help: &Help, event: KeyEvent) -> usize {
    let mut rows = help
        .binding_rows()
        .filter(|(_, binding)| binding.key == event);
    let (index, _) = rows
        .next()
        .unwrap_or_else(|| panic!("no Help binding for {event:?}"));
    assert!(
        rows.next().is_none(),
        "multiple Help bindings for {event:?}"
    );
    index
}

pub(in crate::terminal) fn select_help_binding(index: usize, mut send: impl FnMut(KeyCode)) {
    send(KeyCode::Home);
    for _ in 0..index {
        send(KeyCode::Down);
    }
    send(KeyCode::Char(' '));
}

pub(super) fn record_editor_help<'a>(
    output: &mut String,
    context: &str,
    reference: &str,
    app: &'a mut Ui<MemorySource>,
) -> &'a Help {
    resize::editor(context, app);
    let active = app.active_help().unwrap();
    record_modified_help(output, context, reference, active);
    active
}

pub(in crate::terminal) fn record_modified_help(
    output: &mut String,
    context: &str,
    reference: &str,
    help: &Help,
) {
    use std::collections::BTreeSet;

    let mut keys = BTreeSet::new();
    let mut shortcuts = Vec::new();
    for (_, binding) in help
        .binding_rows()
        .filter(|(_, binding)| !binding.key.modifiers.is_empty())
    {
        let KeyCode::F(slot) = binding.key.code else {
            panic!("expected a function key in {context}");
        };
        let chord = key_hints::function_key_label(slot, binding.key.modifiers).replace('-', "+");
        assert!(
            keys.insert(chord.clone()),
            "duplicate Help key {chord} in {context}"
        );
        let label = binding.label;
        let mut shortcut = format!("`{chord}` {label}");
        if !binding.available {
            write!(
                shortcut,
                " **Unavailable** ({})",
                binding.description.replace('|', "\\|")
            )
            .unwrap();
        }
        shortcuts.push(shortcut);
    }
    assert!(
        !shortcuts.is_empty(),
        "{context} has no modified Help bindings"
    );
    writeln!(
        output,
        "| {context} | {reference} | {} |",
        shortcuts.join("<br>")
    )
    .unwrap();
}

fn navigation(output: &mut String) {
    let mut app = ui(b"ABCDEFGH\n");
    key(&mut app, KeyCode::F(4));
    assert!(matches!(app.dialog, Some(Dialog::Mode(_))));
    observe(output, &mut app, "Mode chooser", "H01", 1);
    key(&mut app, KeyCode::Esc);

    key(&mut app, KeyCode::F(5));
    assert!(matches!(app.dialog, Some(Dialog::Input(_))));
    observe(output, &mut app, "Goto address", "H16", 1);
    key(&mut app, KeyCode::Esc);

    app.dispatch(Command::OpenDisplayBase);
    assert!(matches!(app.dialog, Some(Dialog::Base(_))));
    observe(output, &mut app, "Display Base list", "H17", 1);
    app.update_held_modifiers(KeyModifiers::CONTROL, true);
    observe(
        output,
        &mut app,
        "Display Base list with Ctrl held",
        "H17",
        1,
    );
    app.update_held_modifiers(KeyModifiers::NONE, false);
    key(&mut app, KeyCode::Char('1'));
    observe(output, &mut app, "Display Base value", "H17", 1);
    app.update_held_modifiers(KeyModifiers::CONTROL, true);
    observe(
        output,
        &mut app,
        "Display Base value with Ctrl held",
        "H17",
        1,
    );
}

fn offset_menus(output: &mut String) {
    let mut original = [0; 128];
    original[0] = 0x40;
    let mut app = ui(&original);
    for (slot, context) in [
        (9, "Offset table"),
        (10, "Absolute offsets"),
        (11, "Relative displacements"),
    ] {
        app.key(KeyEvent::new(KeyCode::F(slot), KeyModifiers::SHIFT));
        assert!(matches!(app.dialog, Some(Dialog::CursorOffsets(_))));
        observe(output, &mut app, context, "H18", 1);
        key(&mut app, KeyCode::Esc);
    }
}

fn search(output: &mut String) {
    let mut app = ui(b"-A-A");
    key(&mut app, KeyCode::F(7));
    assert!(matches!(app.dialog, Some(Dialog::Search(_))));
    observe(
        output,
        &mut app,
        "Hex Search before the first hit",
        "H06–H10",
        1,
    );
    key(&mut app, KeyCode::F(7));
    assert!(observe(output, &mut app, "Search assembler", "H19", 1).contains("CommandSelect"));
    key(&mut app, KeyCode::Esc);
    type_text(&mut app, "41");
    key(&mut app, KeyCode::Enter);
    app.advance_search();
    assert_eq!(app.editor.cursor().get(), 1);
    control(&mut app, KeyCode::Char('k'));
    control(&mut app, KeyCode::Home);
    key(&mut app, KeyCode::F(7));
    observe(
        output,
        &mut app,
        "Hex Search with hit and marked block",
        "H06–H10",
        1,
    );
    type_text(&mut app, "42");
    key(&mut app, KeyCode::PageDown);
    assert!(observe(output, &mut app, "Search history", "H10", 0).contains("History"));

    let mut app = ui(b"-A-A");
    control(&mut app, KeyCode::F(3));
    assert!(observe(output, &mut app, "Replace search part", "H08", 1).contains("Replace"));
    type_text(&mut app, "41");
    key(&mut app, KeyCode::Enter);
    observe(output, &mut app, "Replace replacement part", "H08", 1);
    key(&mut app, KeyCode::F(7));
    assert!(observe(output, &mut app, "Replace assembler", "H19", 1).contains("CommandSelect"));

    let mut app = ui(b"-A-A");
    control(&mut app, KeyCode::F(3));
    type_text(&mut app, "41");
    key(&mut app, KeyCode::Enter);
    type_text(&mut app, "42");
    key(&mut app, KeyCode::Enter);
    while app.editor.is_searching() {
        app.advance_search();
    }
    assert!(observe(output, &mut app, "Replace question", "H08", 0).contains("(Y)es"));

    let mut app = ui(b"ABC\nDEF\n");
    app.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut app, KeyCode::F(7));
    assert!(matches!(app.dialog, Some(Dialog::Search(_))));
    observe(output, &mut app, "Text Search", "H06–H10", 1);
    key(&mut app, KeyCode::F(10));
    assert!(matches!(app.dialog, Some(Dialog::MultiSearch(_))));
    observe(output, &mut app, "Search Files", "H08", 1);
    app.update_held_modifiers(KeyModifiers::SHIFT, true);
    observe(output, &mut app, "Search Files with Shift held", "H08", 1);
    app.update_held_modifiers(KeyModifiers::NONE, false);

    let Some(Dialog::MultiSearch(panel)) = app.dialog.take() else {
        unreachable!();
    };
    app.dialog = Some(Dialog::Replacement(Box::new(replacement::Panel::new(
        panel,
    ))));
    observe(output, &mut app, "Replace Files input", "H08", 1);
    file_set_results(output);
}

/// The review of a file set, its results, and the review of the replacements.
fn file_set_results(output: &mut String) {
    // Each replay of this walk shows the same path.
    let name = format!("hiewbie-inventory-{:?}", std::thread::current().id());
    let directory = tempfile::Builder::new()
        .prefix(&name)
        .rand_bytes(0)
        .tempdir()
        .unwrap();
    let path = directory.path().join("fixture.bin");
    std::fs::write(&path, b"ABCDABCD").unwrap();

    let mut app = ui(b"ABC\nDEF\n");
    app.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut app, KeyCode::F(7));
    key(&mut app, KeyCode::F(10));
    type_text(&mut app, "41");
    let Some(Dialog::MultiSearch(panel)) = &mut app.dialog else {
        unreachable!();
    };
    let query = panel.query().unwrap();
    let set = hiewbie::file::multi_search::FileSet::prepare(vec![path], None, || false).unwrap();
    panel.reviewed(Ok((set, query)));
    observe(output, &mut app, "Search Files review", "H08", 1);

    key(&mut app, KeyCode::Enter);
    let Some(Dialog::MultiSearch(panel)) = &mut app.dialog else {
        unreachable!();
    };
    // One slice ends after 32 milliseconds, which a busy host can use up.
    while panel
        .scan()
        .is_some_and(|scan| scan.state() == hiewbie::file::multi_search::ScanState::Running)
    {
        panel.scan_slice(&std::sync::atomic::AtomicBool::new(false));
    }
    assert!(observe(output, &mut app, "Search Files results", "H08", 1).contains("9Replac"));

    assert_eq!(key(&mut app, KeyCode::F(9)), UiAction::OpenReplace);
    app.open_replacement_from_results();
    app.paste("58");
    let Some(Dialog::Replacement(panel)) = &mut app.dialog else {
        unreachable!();
    };
    let batch = panel.prepare(None, false);
    panel.reviewed(batch);
    assert!(observe(output, &mut app, "Review replacements", "H08", 1).contains("9Apply"));
}

fn editing(output: &mut String) {
    let mut app = ui(&[0x90; 32]);
    app.dispatch(Command::OpenBlockImport);
    assert!(matches!(app.dialog, Some(Dialog::BlockRead(_))));
    observe(output, &mut app, "Read block", "H13", 1);
    key(&mut app, KeyCode::Esc);

    app.key(KeyEvent::new(KeyCode::F(3), KeyModifiers::SHIFT));
    assert!(observe(output, &mut app, "Insert byte count", "H10", 1).contains("byte(s)"));
    key(&mut app, KeyCode::Esc);

    app.dispatch(Command::SelectWholeBlock);
    app.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::SHIFT));
    assert!(matches!(app.dialog, Some(Dialog::Resize(_))));
    observe(
        output,
        &mut app,
        "Delete marked block confirmation",
        "H12",
        1,
    );
    key(&mut app, KeyCode::Esc);

    key(&mut app, KeyCode::F(2));
    assert!(matches!(app.dialog, Some(Dialog::BlockWrite(_))));
    observe(output, &mut app, "Write block", "H13", 1);
    key(&mut app, KeyCode::Esc);
    app.key(KeyEvent::new(KeyCode::F(4), KeyModifiers::SHIFT));
    assert!(matches!(app.dialog, Some(Dialog::BlockWrite(_))));
    assert!(observe(output, &mut app, "Print block", "H13", 1).contains("save to clipboard"));
    key(&mut app, KeyCode::Esc);
    app.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT));
    assert!(matches!(app.dialog, Some(Dialog::BytePattern(_))));
    observe(output, &mut app, "Fill block before input", "H14", 1);
    type_text(&mut app, "0A");
    observe(output, &mut app, "Fill block with a pattern", "H14", 1);
    key(&mut app, KeyCode::Esc);

    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::F(10));
    assert!(matches!(app.dialog, Some(Dialog::Resize(_))));
    observe(output, &mut app, "Truncate file confirmation", "H05", 1);
    key(&mut app, KeyCode::Esc);

    control(&mut app, KeyCode::Char('t'));
    assert!(matches!(app.dialog, Some(Dialog::IntegerChoice(_))));
    observe(output, &mut app, "Integer edit chooser", "H10", 1);
    key(&mut app, KeyCode::Enter);
    assert!(matches!(&app.dialog, Some(Dialog::Integer(panel)) if panel.is_bits()));
    observe(output, &mut app, "Integer bits", "H10", 1);
    key(&mut app, KeyCode::Esc);
    control(&mut app, KeyCode::Char('t'));
    key(&mut app, KeyCode::Char('4'));
    assert!(matches!(&app.dialog, Some(Dialog::Integer(panel)) if !panel.is_bits()));
    observe(output, &mut app, "Integer value", "H10", 1);
    key(&mut app, KeyCode::Esc);
    app.dispatch(Command::SaveCopy);
    assert!(matches!(app.save_display, Some(SaveDisplay::CopyPath(_))));
    observe(output, &mut app, "Save Copy As", "H05, H10", 1);

    let mut app = ui(&[0x90; 32]);
    app.dispatch(Command::SetMode(ViewMode::Code));
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Tab);
    assert!(matches!(app.dialog, Some(Dialog::Assembly(_))));
    observe(output, &mut app, "Edit instruction", "H20", 1);
}

fn block_transfer_confirmations(output: &mut String) {
    let mut app = ui(b"ABCDEFGHIJKL");
    for code in [
        KeyCode::Right,
        KeyCode::Right,
        KeyCode::Char('*'),
        KeyCode::Right,
        KeyCode::Right,
        KeyCode::Char('*'),
        KeyCode::Left,
    ] {
        key(&mut app, code);
    }
    for (slot, operation) in [(5, "Copy"), (6, "Move")] {
        app.key(KeyEvent::new(KeyCode::F(slot), KeyModifiers::SHIFT));
        assert!(matches!(app.dialog, Some(Dialog::BlockTransfer(_))));
        let overwrite = format!("{operation} block overwrite confirmation");
        assert!(observe(output, &mut app, &overwrite, "H13", 1).contains("overwrite block"));
        control(&mut app, KeyCode::Char('b'));
        let insert = format!("{operation} block insertion confirmation");
        assert!(observe(output, &mut app, &insert, "H13", 1).contains("insert block"));
        key(&mut app, KeyCode::Esc);
    }
}

fn executable_reviews(output: &mut String) {
    let original = pe_checksum_fixture::sample(0x8664);
    let mut app = ui(&original);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::Char('c'));
    assert!(app.checksum_scanning());
    observe(output, &mut app, "PE checksum scan", "H21", 1);
    let result = pe_checksum::calculate(&mut app.editor, |_| Ok(None), |_, _| Ok(())).unwrap();
    app.complete_checksum(result);
    assert!(observe(output, &mut app, "PE checksum review", "H21", 1).contains("(Y)es or (N)o ?"));

    let original = compression_fixture::elf(64, false, compression_fixture::Encoding::Zlib, true);
    let mut app = ui(&original);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::Char('t'));
    let relocation = app
        .editor
        .executable()
        .unwrap()
        .records
        .iter()
        .position(|record| record.name == "Relocation[5:0]")
        .unwrap();
    for _ in 0..relocation {
        key(&mut app, KeyCode::Down);
    }
    key(&mut app, KeyCode::Char('d'));
    assert!(app.logical_section_decoding().is_some());
    observe(
        output,
        &mut app,
        "Executable logical section decoding",
        "H21",
        1,
    );
    for _ in 0..8 {
        if app.logical_section_decoding().is_none() {
            break;
        }
        app.advance_logical_section();
    }
    assert!(
        observe(
            output,
            &mut app,
            "Executable logical section ready",
            "H21",
            1
        )
        .contains("L +00000000  45 4C 46")
    );
}

fn text_options(output: &mut String) {
    let mut app = ui(b"\xff\xfeA\0");
    app.dispatch(Command::SetMode(ViewMode::Text));
    app.dispatch(Command::ViewControl(ViewControl::TextLineFeed));
    assert!(matches!(app.dialog, Some(Dialog::LineFeed(_))));
    observe(output, &mut app, "LineFeed chooser", "H25", 1);
    key(&mut app, KeyCode::Esc);

    key(&mut app, KeyCode::F(8));
    assert!(matches!(app.dialog, Some(Dialog::TextEncoding(_))));
    observe(output, &mut app, "Text encoding chooser", "H25", 1);
    key(&mut app, KeyCode::F(9));
    assert!(observe(output, &mut app, "Byte chart", "H25", 1).contains("80"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::F(4));
    assert!(app.has_input_caret());
    observe(output, &mut app, "CodePg value", "H10, H25", 1);
    key(&mut app, KeyCode::PageDown);
    assert!(
        observe(output, &mut app, "CodePg empty history", "H10, H25", 1)
            .contains("No history exists")
    );
}

fn native_encoding_options(output: &mut String) {
    let mut app = ui(b"sample");
    app.dispatch(Command::SetMode(ViewMode::Text));
    control(&mut app, KeyCode::F(8));
    observe(output, &mut app, "Extended Text encodings", "H25", 1);
    key(&mut app, KeyCode::F(2));
    observe(output, &mut app, "Native encoding catalog", "H25", 1);
    type_text(&mut app, "1251");
    assert!(
        observe(output, &mut app, "Filtered native encodings", "H25", 1).contains("windows-1251")
    );
    type_text(&mut app, "zzz");
    assert!(
        observe(output, &mut app, "Empty native encoding filter", "H25", 1)
            .contains("No matching encodings")
    );
}

fn utilities(output: &mut String) {
    let mut app = ui(b"first-name\0second-name\0");
    app.dispatch(Command::OpenCalculator);
    assert!(matches!(app.dialog, Some(Dialog::Calculator)));
    observe(output, &mut app, "Calculator expression", "H23", 1);
    type_text(&mut app, "12+3");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::PageDown);
    assert!(observe(output, &mut app, "Calculator history", "H23", 1).contains("History"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);

    app.dispatch(Command::OpenStrings);
    assert!(matches!(app.dialog, Some(Dialog::Strings(_))));
    app.advance_strings();
    observe(output, &mut app, "Strings list", "H22", 1);
    key(&mut app, KeyCode::F(1));
    record_editor_help(output, "Strings list Help shortcuts", "H22", &mut app);
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(5));
    assert!(app.has_input_caret());
    observe(output, &mut app, "Strings Goto", "H10, H22", 1);
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(9));
    assert!(app.has_input_caret());
    observe(output, &mut app, "Strings filter", "H10, H22", 1);
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(10));
    assert!(app.has_input_caret());
    observe(output, &mut app, "Strings store path", "H10, H22", 1);
    type_text(&mut app, "strings-output.txt");
    app.complete_strings_store(2);
    key(&mut app, KeyCode::F(10));
    let prefill = observe(
        output,
        &mut app,
        "Strings store prefilled path",
        "H10, H22",
        1,
    );
    assert!(prefill.contains("strings-output.txt"));
    key(&mut app, KeyCode::PageDown);
    let history = observe(output, &mut app, "Strings store history", "H10, H22", 1);
    assert!(history.contains("strings-output.txt"));
    key(&mut app, KeyCode::Esc);
    assert_eq!(
        app.strings_store_path().unwrap().as_os_str(),
        "strings-output.txt"
    );
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);

    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    let frame = terminal.draw(|frame| app.render(frame)).unwrap();
    let snapshot =
        screen_export::snapshot(frame.buffer, crate::settings::PositionBar::Left).unwrap();
    app.screen_export = Some(ScreenPrompt::new(snapshot));
    observe(output, &mut app, "Save screen", "H24", 1);
}

fn crypt(output: &mut String) {
    use hiewbie_core::TransformAction;

    let mut app = ui(&[0x00, 0x55, 0xaa, 0xff]);
    key(&mut app, KeyCode::F(3));
    app.open_transform(TransformAction::Value);
    assert!(matches!(app.dialog, Some(Dialog::Crypt(_))));
    app.paste("XOR AL,55");
    observe(output, &mut app, "Crypt program", "H14", 1);
    key(&mut app, KeyCode::Enter);
    observe(output, &mut app, "Crypt instruction", "H14", 1);
    key(&mut app, KeyCode::Esc);

    key(&mut app, KeyCode::F(7));
    assert!(app.dialog.is_none());
    app.open_transform(TransformAction::Value);
    let finished = app.editor.advance_transform().unwrap();
    assert!(finished);
    app.report_transform_progress(Ok(finished));
    assert!(observe(output, &mut app, "Crypt preview", "H14", 1).contains("+0000  55"));
    key(&mut app, KeyCode::F(9));
    assert!(
        observe(output, &mut app, "Crypt export path", "H14", 1).contains("Export Crypt preview")
    );
}

#[test]
fn native_prompts_keep_their_draft_when_paste_is_rejected() {
    PASTE_PROBE.set(true);
    record_contexts(&mut String::new());
    PASTE_PROBE.set(false);
    let routes = PASTE_ROUTES.with_borrow_mut(std::mem::take);
    if let Some(path) = std::env::var_os("HIEWBIE_PASTE_MATRIX") {
        let rows: Vec<_> = routes
            .iter()
            .map(|(context, explicit)| format!("{context}\t{explicit}"))
            .collect();
        std::fs::write(path, rows.join("\n") + "\n").unwrap();
    }
    assert!(routes.len() >= 44, "the paste matrix lost prompt states");
}

/// Independent walks in inventory order; each builds its own editor.
fn walks() -> Vec<fn(&mut String)> {
    let mut walks: Vec<fn(&mut String)> = vec![
        navigation,
        offset_menus,
        search,
        editing,
        block_transfer_confirmations,
        executable_reviews,
        text_options,
        native_encoding_options,
        utilities,
        crypt,
        file_picker::record_inventory,
        file_history::record_inventory,
        symbols::record_pe_inventory,
        structures::record_pe_resource_inventory,
    ];
    walks.extend(structures::LEGACY_WALKS);
    walks.push(structures::record_portable_metadata_inventory);
    walks.extend(utilities_inventory::WALKS);
    walks
}

fn record_contexts(output: &mut String) {
    for walk in walks() {
        walk(output);
    }
}

fn probe_walk(
    walk: fn(&mut String),
    target: usize,
    code: KeyCode,
    known: Vec<(String, Vec<String>)>,
) -> KeyProbe {
    KEY_PROBE.set(Some(KeyProbe {
        target,
        seen: 0,
        code,
        known,
        screens: Vec::new(),
        effect: None,
    }));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        walk(&mut String::new());
    }));
    let probe = KEY_PROBE.take().unwrap();
    if let Err(payload) = result
        && !payload.is::<StopWalk>()
    {
        std::panic::resume_unwind(payload);
    }
    probe
}

/// Escape and Backspace in every dialog state reached through the shared
/// observer. Files and History render standalone panels and keep their own
/// regressions. Each walk replays on its own thread.
fn ordinary_key_matrix() -> Vec<(String, String, String)> {
    static QUIET: std::sync::Once = std::sync::Once::new();
    QUIET.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !info.payload().is::<StopWalk>() {
                previous(info);
            }
        }));
    });
    let per_walk = std::thread::scope(|scope| {
        let handles: Vec<_> = walks()
            .into_iter()
            .map(|walk| {
                scope.spawn(move || {
                    let complete = probe_walk(walk, usize::MAX, KeyCode::Esc, Vec::new());
                    let mut rows = Vec::new();
                    for target in 0..complete.seen {
                        let [escape, backspace] = [KeyCode::Esc, KeyCode::Backspace].map(|code| {
                            probe_walk(walk, target, code, complete.screens.clone())
                                .effect
                                .expect("the walk did not reach the same state again")
                        });
                        assert_eq!(escape.0, backspace.0, "the walk is not deterministic");
                        rows.push((escape.0, escape.1, backspace.1));
                    }
                    rows
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|payload| std::panic::resume_unwind(payload))
            })
            .collect::<Vec<_>>()
    });
    per_walk.into_iter().flatten().collect()
}

const ORDINARY_KEYS_HEADING: &str = "# Native dialog Escape and Backspace

Generated by replaying each walk of the [dialog function key inventory](native-dialog-functions.md)
to one of its states, pressing Escape or Backspace there, and recording the
result at 100×30 on generated input. The context names match that inventory.

**Closes** means that no dialog, save display, screen export, search, or
analysis preparation remains. **Returns to** names an earlier state of the same
walk with an identical screen, and **shows** names a later one. **Edits the
field** means that at most two rows of the same dialog changed around the input
caret. **Changes the panel** covers any other state of the dialog. **Moves to**
gives the new cursor offset. **Runs** names the action that the event loop then
performs, such as canceling a save.

In every state, plain Escape changes the state or runs a cancellation, and neither key
exits the editor or changes bytes (KEY-007). The exception is Device write
recovery, which waits for F9 or Ctrl+S to retry or Q to quit. During the
checkpoint sync and the final replacement, the save worker reads keys itself.
In held layers, Escape and Backspace carry the indicated modifier. Modified
Escape preserves the dialog. The test then releases the modifier and presses
plain Escape in that same dialog. A separate probe checks that modified F9
is inert, release and focus loss restore the ordinary bar, and F1 followed
by Escape restores the prompt and caret.

Files and History render standalone panels and keep their own regressions.
Enter is not probed: accepting a file-name prompt would write into the test's
working directory. Each dialog's regressions cover its Enter action.

| Context | Escape | Backspace |
| --- | --- | --- |
";

#[test]
fn native_dialog_escape_and_backspace_match_the_inventory() {
    let mut output = ORDINARY_KEYS_HEADING.to_owned();
    let rows = ordinary_key_matrix();
    assert!(rows.len() >= 170, "the key probe lost dialog states");
    for (context, escape, backspace) in rows {
        writeln!(output, "| {context} | {escape} | {backspace} |").unwrap();
    }

    let checked_in = include_str!("../../../../docs/reference/native-dialog-ordinary-keys.md");
    if std::env::var_os("HIEWBIE_UPDATE_DIALOG_INVENTORY").as_deref() == Some("1".as_ref()) {
        let destination = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/reference/native-dialog-ordinary-keys.md");
        std::fs::write(destination, output).unwrap();
        return;
    }
    assert_eq!(
        checked_in, output,
        "Regenerate the Escape and Backspace inventory with HIEWBIE_UPDATE_DIALOG_INVENTORY=1 after reviewing the changes."
    );
}

#[test]
fn native_dialog_function_inventory_matches_rendered_bindings() {
    let mut output = HEADING.to_owned();
    record_contexts(&mut output);

    let checked_in = include_str!("../../../../docs/reference/native-dialog-functions.md");
    if std::env::var_os("HIEWBIE_UPDATE_DIALOG_INVENTORY").as_deref() == Some("1".as_ref()) {
        let destination = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/reference/native-dialog-functions.md");
        std::fs::write(destination, output).unwrap();
        return;
    }
    assert_eq!(
        checked_in, output,
        "Regenerate the dialog inventory with HIEWBIE_UPDATE_DIALOG_INVENTORY=1 after reviewing the changes."
    );
}
