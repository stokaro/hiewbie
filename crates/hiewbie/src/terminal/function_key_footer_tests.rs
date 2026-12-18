//! The #920 follow-ups to the HIEW 8.63 function-key sweep of #907. The
//! expected footers come from `docs/evidence/hiew-8.63-windows-function-key-sweep.json`.
use super::*;
use crate::terminal::render::FunctionSlots;

/// The sweep's 32 CRLF lines.
fn lines() -> Vec<u8> {
    (0..32)
        .flat_map(|line| {
            format!("Line {line:02} abcdefghijklmnopqrstuvwxyz 0123456789\r\n").into_bytes()
        })
        .collect()
}

/// The bottom row as slot captions: `_` for a blank slot and a trailing `*`
/// for a caption drawn in the unavailable color.
fn footer(ui: &mut Ui<MemorySource>, width: u16, height: u16) -> String {
    let cells = screen_cells(ui, width, height);
    let y = height - 1;
    let count = if width > 80 { 12 } else { 10 };
    let slots = FunctionSlots::new(width, count);
    let mut captions = vec![(String::new(), true); count];
    let mut seen = vec![0; count];
    for x in 0..width {
        let Some(index) = slots.at(x) else { continue };
        seen[index] += 1;
        // Each slot starts with its number in two cells.
        if seen[index] <= 2 {
            continue;
        }
        let cell = &cells[(x, y)];
        if seen[index] == 3 {
            captions[index].1 = cell.fg == Color::Black;
        }
        captions[index].0.push_str(cell.symbol());
    }
    captions
        .into_iter()
        .map(|(caption, active)| match caption.trim() {
            "" => "_".to_owned(),
            text if active => text.to_owned(),
            text => format!("{text}*"),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn held(ui: &mut Ui<MemorySource>, modifiers: KeyModifiers, width: u16, height: u16) -> String {
    ui.update_held_modifiers(modifiers, true);
    let row = footer(ui, width, height);
    ui.update_held_modifiers(KeyModifiers::NONE, false);
    row
}

/// Open the sweep fixture in `mode`, optionally in edit.
fn view(mode: ViewMode, edit: bool) -> Ui<MemorySource> {
    let mut ui = ui(&lines());
    ui.dispatch(Command::SetMode(mode));
    if edit {
        key(&mut ui, KeyCode::F(3));
    }
    ui
}

/// The captions of the given one-based slots.
fn slots(row: &str, numbers: &[usize]) -> Vec<String> {
    let captions = row.split(' ').collect::<Vec<_>>();
    numbers
        .iter()
        .map(|number| captions[number - 1].to_owned())
        .collect()
}

/// A held layer and the slots that HIEW 8.63 leaves blank or labels in it.
struct HeldLayer {
    name: &'static str,
    mode: ViewMode,
    edit: bool,
    modifiers: KeyModifiers,
    blank: &'static [usize],
    drawn: &'static [(usize, &'static str)],
}

#[test]
fn fk_02_held_layers_leave_commands_that_never_apply_blank() {
    // The slot numbers come from the sweep.
    let cases = [
        HeldLayer {
            name: "Text Ctrl",
            mode: ViewMode::Text,
            edit: false,
            modifiers: KeyModifiers::CONTROL,
            blank: &[1, 2, 5],
            drawn: &[(3, "Replac"), (4, "ReRead"), (6, "TabOff"), (8, "Encode")],
        },
        HeldLayer {
            name: "Hex Ctrl",
            mode: ViewMode::Hex,
            edit: false,
            modifiers: KeyModifiers::CONTROL,
            blank: &[1],
            drawn: &[(4, "ReRead"), (5, "Base")],
        },
        HeldLayer {
            name: "Hex edit Ctrl",
            mode: ViewMode::Hex,
            edit: true,
            modifiers: KeyModifiers::CONTROL,
            blank: &[1, 2, 3, 4, 5, 6, 9, 10],
            drawn: &[(7, "CrySet"), (8, "XorSet")],
        },
        HeldLayer {
            name: "Hex edit Alt",
            mode: ViewMode::Hex,
            edit: true,
            modifiers: KeyModifiers::ALT,
            blank: &[1, 2, 5, 6, 7, 9, 10],
            drawn: &[(3, "Dword"), (4, "Qword"), (8, "Table")],
        },
        HeldLayer {
            name: "Decode edit Ctrl",
            mode: ViewMode::Code,
            edit: true,
            modifiers: KeyModifiers::CONTROL,
            blank: &[1, 2, 3, 4, 5, 6, 9, 10],
            drawn: &[(7, "CrySet"), (8, "XorSet")],
        },
        HeldLayer {
            name: "Decode edit Alt",
            mode: ViewMode::Code,
            edit: true,
            modifiers: KeyModifiers::ALT,
            blank: &[1, 3, 4, 5, 6, 7, 9, 10],
            drawn: &[(2, "NOPs"), (8, "Table")],
        },
    ];
    for (width, height) in [(80, 25), (100, 35)] {
        for HeldLayer {
            name,
            mode,
            edit,
            modifiers,
            blank,
            drawn,
        } in &cases
        {
            let mut ui = view(*mode, *edit);
            let row = held(&mut ui, *modifiers, width, height);
            assert!(
                slots(&row, blank).iter().all(|caption| caption == "_"),
                "{name} at {width}x{height}: {row}"
            );
            for (slot, caption) in *drawn {
                assert_eq!(
                    slots(&row, &[*slot]),
                    [*caption],
                    "{name} at {width}x{height}: {row}"
                );
            }
        }
    }

    // The key still explains the refusal (FK-01), and Help no longer lists
    // the command where it never applies.
    let mut ui = view(ViewMode::Text, false);
    control(&mut ui, KeyCode::F(1));
    assert!(!ui.message.is_empty());
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    let mut ui = view(ViewMode::Hex, true);
    control(&mut ui, KeyCode::F(4));
    assert!(ui.editor.is_editing());
    assert!(!ui.message.is_empty());
    key(&mut ui, KeyCode::F(1));
    let Some(Dialog::Help(help)) = &ui.dialog else {
        panic!("F1 opens Help in Hex edit");
    };
    let labels = help
        .binding_rows()
        .filter(|(_, binding)| binding.key.modifiers == KeyModifiers::CONTROL)
        .map(|(_, binding)| binding.label)
        .collect::<Vec<_>>();
    assert_eq!(labels, ["CrySet", "XorSet"]);
}

#[test]
fn fk_37_held_modifiers_blank_the_search_and_goto_footers() {
    for (width, height) in [(80, 25), (100, 35)] {
        for open in [KeyCode::F(7), KeyCode::F(5)] {
            let mut ui = view(ViewMode::Hex, false);
            key(&mut ui, open);
            let plain = footer(&mut ui, width, height);
            assert!(plain.starts_with("Help "), "{plain}");
            for modifiers in [
                KeyModifiers::SHIFT,
                KeyModifiers::CONTROL,
                KeyModifiers::ALT,
            ] {
                let row = held(&mut ui, modifiers, width, height);
                assert!(
                    row.split(' ').all(|caption| caption == "_"),
                    "{open:?} {modifiers:?} at {width}x{height}: {row}"
                );
            }
            // The plain footer returns on release.
            assert_eq!(footer(&mut ui, width, height), plain);
        }
    }
}

#[test]
fn fk_41_goto_draws_twelve_slots_above_80_columns() {
    let mut ui = view(ViewMode::Hex, false);
    key(&mut ui, KeyCode::F(5));
    assert_eq!(
        footer(&mut ui, 80, 25),
        ["Help"]
            .into_iter()
            .chain(["_"; 9])
            .collect::<Vec<_>>()
            .join(" ")
    );
    assert_eq!(
        footer(&mut ui, 100, 35),
        ["Help"]
            .into_iter()
            .chain(["_"; 11])
            .collect::<Vec<_>>()
            .join(" ")
    );
    // The slots carry their numbers up to 12, as HIEW's do.
    let row = screen(&mut ui, 100, 35);
    let bar = row.lines().last().unwrap();
    assert!(bar.contains("11") && bar.contains("12"), "{bar}");
}
