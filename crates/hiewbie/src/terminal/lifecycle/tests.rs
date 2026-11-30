use std::cell::RefCell;

use super::*;

type Action = (Mode, bool);
thread_local! {
    static ACTIONS: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
    static FAIL_AT: RefCell<Option<Action>> = const { RefCell::new(None) };
}

const MODES: &[Mode] = &[
    Mode::Raw,
    Mode::Alternate,
    Mode::BracketedPaste,
    Mode::HiddenCursor,
    #[cfg(unix)]
    Mode::KeyboardEnhancement,
    #[cfg(unix)]
    Mode::FocusEvents,
    Mode::Mouse,
    #[cfg(unix)]
    Mode::MouseCoordinates,
];

fn record(mode: Mode, enabled: bool) -> io::Result<()> {
    let action = (mode, enabled);
    ACTIONS.with_borrow_mut(|actions| actions.push(action));
    if FAIL_AT.with_borrow(|failure| *failure == Some(action)) {
        return Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "terminal command",
        ));
    }
    Ok(())
}

fn fail_at(mode: Mode, enabled: bool) {
    FAIL_AT.with_borrow_mut(|failure| *failure = Some((mode, enabled)));
}

fn assert_actions(expected: impl IntoIterator<Item = Action>) {
    let actual = ACTIONS.take();
    assert_eq!(actual, expected.into_iter().collect::<Vec<_>>());
}

fn acquired_then_released(modes: &[Mode]) -> impl Iterator<Item = Action> + '_ {
    modes
        .iter()
        .map(|&mode| (mode, true))
        .chain(
            modes
                .contains(&Mode::Alternate)
                .then_some((Mode::Colors, false)),
        )
        .chain(modes.iter().rev().map(|&mode| (mode, false)))
}

#[test]
fn failed_acquisitions_restore_every_attempted_mode_and_return_the_setup_error() {
    for (index, &mode) in MODES.iter().enumerate() {
        fail_at(mode, true);
        match TerminalGuard::enter_with(true, record, || true) {
            Ok(guard) => {
                assert!(index >= MODES.iter().position(|&mode| mode == Mode::Mouse).unwrap());
                assert!(!guard.mouse_enabled);
            }
            Err(error) => {
                assert_ne!(mode, Mode::Mouse);
                assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
                assert_eq!(error.to_string(), "terminal command");
            }
        }
        assert_actions(acquired_then_released(&MODES[..=index]));
    }
}

#[test]
fn cleanup_failure_does_not_skip_other_releases_or_repeat_a_release() {
    for &mode in MODES.iter().chain([&Mode::Colors]) {
        fail_at(mode, false);
        let mut guard = TerminalGuard::enter_with(true, record, || true).unwrap();
        assert!(guard.mouse_enabled);
        assert_eq!(
            guard.restore().unwrap_err().kind(),
            io::ErrorKind::BrokenPipe
        );
        assert!(!guard.mouse_enabled);
        drop(guard);
        assert_actions(acquired_then_released(MODES));
    }
}

#[test]
fn legacy_terminal_does_not_release_modes_it_never_requested() {
    drop(TerminalGuard::enter_with(false, record, || false).unwrap());
    assert_actions(acquired_then_released(&MODES[..4]));
}

#[test]
fn failed_caret_change_still_restores_the_shape_and_modes() {
    let mut guard = TerminalGuard::enter_with(false, record, || false).unwrap();
    fail_at(Mode::CaretShape, true);
    let error = guard.set_ansi_caret().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    fail_at(Mode::CaretShape, false);
    drop(guard);
    let modes = &MODES[..4];
    assert_actions(
        modes
            .iter()
            .map(|&mode| (mode, true))
            .chain([
                (Mode::CaretShape, true),
                (Mode::Colors, false),
                (Mode::CaretShape, false),
            ])
            .chain(modes.iter().rev().map(|&mode| (mode, false))),
    );
}
