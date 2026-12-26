//! Alt+B and the frames that ring the bell (H01-08).

use super::*;
use crate::terminal::alert_sound::AlertSound;

/// The frames that ring while the keys are pressed, by their number.
fn rings(app: &mut Ui<MemorySource>, keys: &[KeyCode]) -> Vec<usize> {
    let mut rung = Vec::new();
    for (index, code) in keys.iter().enumerate() {
        key(app, *code);
        // The editor draws the same window again while no key comes.
        for repeat in 0..3 {
            let frame = screen_cells(app, 80, 25);
            if app.alert_sound.rings(&frame) {
                assert_eq!(repeat, 0, "a window rings once");
                rung.push(index);
            }
        }
    }
    rung
}

fn alt_b(app: &mut Ui<MemorySource>) {
    app.key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::ALT));
}

/// F5 with a name that the file does not have, twice, and Esc out of the field.
const TWO_ALERTS: [KeyCode; 7] = [
    KeyCode::F(5),
    KeyCode::Char('z'),
    KeyCode::Enter,
    KeyCode::F(3),
    KeyCode::Enter,
    KeyCode::F(3),
    KeyCode::Esc,
];

#[test]
fn a_red_window_rings_once_and_only_while_the_sound_is_on() {
    for mode in [ViewMode::Text, ViewMode::Hex, ViewMode::Code] {
        let mut app = ui(&[0x90; 64]);
        app.dispatch(Command::SetMode(mode));
        // The editor starts silent.
        assert!(rings(&mut app, &TWO_ALERTS).is_empty(), "{mode:?}");
        alt_b(&mut app);
        assert!(screen(&mut app, 80, 25).contains("Sound on"), "{mode:?}");
        assert_eq!(rings(&mut app, &TWO_ALERTS), [2, 4], "{mode:?}");
        alt_b(&mut app);
        assert!(screen(&mut app, 80, 25).contains("Sound off"), "{mode:?}");
        assert!(rings(&mut app, &TWO_ALERTS).is_empty(), "{mode:?}");
        // The window with the reason is there without the sound.
        for code in &TWO_ALERTS[..3] {
            key(&mut app, *code);
        }
        let shown = screen(&mut app, 80, 25);
        assert!(
            shown.contains("The file has no such name"),
            "{mode:?}\n{shown}"
        );
    }
}

#[test]
fn an_ordinary_window_and_a_red_byte_do_not_ring() {
    let mut app = ui("╔═╗".as_bytes());
    app.alert_sound = AlertSound::new(true);
    assert!(rings(&mut app, &[KeyCode::F(1), KeyCode::Esc]).is_empty());
    assert!(rings(&mut app, &[KeyCode::F(5), KeyCode::Esc]).is_empty());
    assert!(rings(&mut app, &[KeyCode::F(7), KeyCode::Esc]).is_empty());
}

#[test]
fn the_sound_key_changes_no_byte_and_no_field() {
    let mut app = ui(&[0x11; 32]);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Char('9'));
    let before = (
        app.editor.cursor(),
        app.editor.document().is_dirty(),
        bytes(&mut app),
    );
    alt_b(&mut app);
    assert!(app.editor.is_editing());
    let after = (
        app.editor.cursor(),
        app.editor.document().is_dirty(),
        bytes(&mut app),
    );
    assert_eq!(after, before);
    // The second digit completes the byte that the first one began.
    key(&mut app, KeyCode::Char('A'));
    assert_eq!(bytes(&mut app)[0], 0x9A);

    // A field takes no Alt+B, so its text and the setting stay.
    let mut app = ui(&[0x11; 32]);
    key(&mut app, KeyCode::F(5));
    key(&mut app, KeyCode::Char('7'));
    alt_b(&mut app);
    assert!(!screen(&mut app, 80, 25).contains("Sound"));
    // Goto still has the 7 and only the 7.
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.cursor(), FileOffset::new(7));
    alt_b(&mut app);
    assert!(screen(&mut app, 80, 25).contains("Sound on"));
}

#[test]
fn the_command_list_switches_the_sound() {
    let mut app = ui(&[0; 32]);
    key(&mut app, KeyCode::F(1));
    key(&mut app, KeyCode::Char('/'));
    type_text(&mut app, "mute");
    let list = screen(&mut app, 80, 25);
    assert!(list.contains("Switch the sound of alerts"), "{list}");
    key(&mut app, KeyCode::Enter);
    assert!(screen(&mut app, 80, 25).contains("Sound on"));
}
