use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::*;

fn press(prompt: &mut Prompt, code: KeyCode) -> Answer {
    prompt.key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn screen(width: u16, height: u16, draw: impl FnOnce(&mut Frame<'_>)) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(draw).unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .chunks(usize::from(width))
        .map(|row| row.iter().map(|cell| cell.symbol()).collect())
        .collect()
}

#[test]
fn a_password_is_on_the_screen_only_while_f2_shows_it() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut prompt = Prompt::new(Path::new("/games/locked.zip"));
        assert!(matches!(
            press(&mut prompt, KeyCode::Enter),
            Answer::Pending
        ));
        let empty = screen(width, height, |frame| prompt.render(frame)).join("\n");
        assert!(empty.contains("Enter the password"), "{empty}");
        for ch in "open sesame".chars() {
            press(&mut prompt, KeyCode::Char(ch));
        }
        let shown = screen(width, height, |frame| prompt.render(frame)).join("\n");
        assert!(shown.contains(" Password "), "{shown}");
        assert!(shown.contains("***********░"), "{shown}");
        assert!(shown.contains("locked.zip"), "{shown}");
        assert!(!shown.contains("sesame"), "{shown}");
        assert!(shown.contains("2Show"), "{shown}");
        press(&mut prompt, KeyCode::F(2));
        let shown = screen(width, height, |frame| prompt.render(frame)).join("\n");
        assert!(shown.contains("open sesame░"), "{shown}");
        assert!(shown.contains("2Hide"), "{shown}");
        press(&mut prompt, KeyCode::F(2));
        let shown = screen(width, height, |frame| prompt.render(frame)).join("\n");
        assert!(!shown.contains("sesame"), "{shown}");
        let Answer::Password(password) = press(&mut prompt, KeyCode::Enter) else {
            panic!("Enter gives the password");
        };
        assert_eq!(password, "open sesame");
    }
}

#[test]
fn a_wrong_password_comes_back_hidden_and_can_be_corrected() {
    let mut prompt = Prompt::again(Path::new("locked.zip"), "opan");
    let shown = screen(80, 25, |frame| prompt.render(frame)).join("\n");
    assert!(shown.contains("The password is wrong"), "{shown}");
    assert!(shown.contains("****░"), "{shown}");
    assert!(!shown.contains("opan"), "{shown}");
    press(&mut prompt, KeyCode::F(1));
    let help = screen(80, 25, |frame| prompt.render(frame)).join("\n");
    assert!(help.contains("[Password]"), "{help}");
    // Escape closes Help first, then the window.
    assert!(matches!(press(&mut prompt, KeyCode::Esc), Answer::Pending));
    // The field overwrites, as every field does until Insert.
    press(&mut prompt, KeyCode::Left);
    press(&mut prompt, KeyCode::Left);
    press(&mut prompt, KeyCode::Char('e'));
    let Answer::Password(password) = press(&mut prompt, KeyCode::Enter) else {
        panic!("Enter gives the corrected password");
    };
    assert_eq!(password, "open");
    assert!(matches!(press(&mut prompt, KeyCode::Esc), Answer::Cancel));
}

#[test]
fn the_progress_window_says_how_to_stop() {
    let work = screen(80, 25, |frame| render_progress(frame, false)).join("\n");
    assert!(work.contains("Reading the archive"), "{work}");
    assert!(work.contains(" Esc "), "{work}");
    assert!(work.contains("[x]"), "{work}");
    let stop = screen(80, 25, |frame| render_progress(frame, true)).join("\n");
    assert!(stop.contains("Canceling"), "{stop}");
    assert!(!stop.contains(" Esc ") && !stop.contains("[x]"), "{stop}");
}
