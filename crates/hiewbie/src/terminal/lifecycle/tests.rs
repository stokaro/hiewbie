use std::cell::RefCell;

use super::*;

#[cfg(windows)]
impl TerminalGuard {
    pub(in crate::terminal) fn fail_console_activation() -> io::Result<Self> {
        Self::enter_console_with(true, false, |mode, enabled| {
            mode.apply(enabled)?;
            if enabled && matches!(mode, Mode::HiddenCursor(_)) {
                Err(io::Error::other("injected activation failure"))
            } else {
                Ok(())
            }
        })
    }
}

type Action = (Mode, bool);
thread_local! {
    static ACTIONS: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
    static FAIL_AT: RefCell<Option<Action>> = const { RefCell::new(None) };
}

const MODES: &[Mode] = &[
    Mode::Raw,
    Mode::Alternate,
    Mode::BracketedPaste,
    Mode::HiddenCursor(true),
    #[cfg(unix)]
    Mode::KeyboardEnhancement,
    Mode::FocusEvents,
    Mode::Mouse,
    #[cfg(unix)]
    Mode::MouseCoordinates,
];

/// The modes without a mouse and without the keyboard protocol.
const LEGACY_MODES: &[Mode] = &[
    Mode::Raw,
    Mode::Alternate,
    Mode::BracketedPaste,
    Mode::HiddenCursor(true),
    // The keyboard protocol brings the focus reports elsewhere.
    #[cfg(windows)]
    Mode::FocusEvents,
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
fn a_panic_with_an_active_caret_restores_every_acquired_mode() {
    let panic = std::panic::catch_unwind(|| {
        let mut guard = TerminalGuard::enter_with(true, record, || true).unwrap();
        guard.set_input_caret(Some(CaretMode::Overwrite)).unwrap();
        panic!("render panic");
    });
    assert_eq!(
        panic.unwrap_err().downcast_ref::<&str>(),
        Some(&"render panic")
    );
    assert_actions(
        MODES
            .iter()
            .map(|&mode| (mode, true))
            .chain([
                (Mode::CaretShape(SetCursorStyle::SteadyUnderScore), true),
                (Mode::Colors, false),
                (Mode::CaretShape(SetCursorStyle::DefaultUserShape), false),
            ])
            .chain(MODES.iter().rev().map(|&mode| (mode, false))),
    );
}

#[test]
fn a_ring_is_one_bell_and_changes_no_mode() {
    let mut guard = TerminalGuard::enter_with(false, record, || false).unwrap();
    ACTIONS.with_borrow_mut(Vec::clear);
    guard.ring().unwrap();
    assert_actions([(Mode::Bell, true)]);
    ACTIONS.with_borrow_mut(Vec::clear);
    drop(guard);
    ACTIONS.with_borrow(|actions| {
        assert!(!actions.iter().any(|&(mode, _)| mode == Mode::Bell));
    });
}

#[test]
fn the_caret_takes_the_shape_of_each_mode_once() {
    use crate::settings::cursor::KeepCursor;

    let shape = |style, set| (Mode::CaretShape(style), set);
    let mut guard = TerminalGuard::enter_with(false, record, || false).unwrap();
    ACTIONS.with_borrow_mut(Vec::clear);
    for mode in [
        Some(CaretMode::Edit),
        Some(CaretMode::Overwrite),
        Some(CaretMode::Insert),
        Some(CaretMode::Insert),
        Some(CaretMode::Overwrite),
        None,
        None,
    ] {
        guard.set_input_caret(mode).unwrap();
    }
    assert_actions([
        shape(SetCursorStyle::SteadyUnderScore, true),
        shape(SetCursorStyle::SteadyBlock, true),
        shape(SetCursorStyle::SteadyUnderScore, true),
        shape(SetCursorStyle::DefaultUserShape, false),
    ]);

    // The setting for Windows Terminal leaves its cursor alone.
    guard.set_cursor(Cursor {
        keep: KeepCursor::WindowsTerminal,
        ..Cursor::default()
    });
    guard.windows_terminal = true;
    for mode in [Some(CaretMode::Edit), Some(CaretMode::Insert), None] {
        guard.set_input_caret(mode).unwrap();
    }
    assert_actions([]);
    guard.windows_terminal = false;
    guard.set_input_caret(Some(CaretMode::Insert)).unwrap();
    assert_actions([shape(SetCursorStyle::SteadyBlock, true)]);
}

#[cfg(windows)]
#[test]
#[ignore = "requires an attached Windows console"]
fn an_error_restores_the_inherited_windows_console() {
    use hiewbie_windows_input::ConsoleState;
    use winconsole::console::{
        get_cursor_size, get_input_mode, get_output_mode, is_cursor_visible, set_cursor_size,
        set_cursor_visible, set_input_mode, set_output_mode,
    };

    struct RestoreCaller(Option<ConsoleState>);
    impl Drop for RestoreCaller {
        fn drop(&mut self) {
            if let Some(state) = self.0.take() {
                let _ = state.restore();
            }
        }
    }
    let _caller = RestoreCaller(Some(ConsoleState::capture()));

    let mut input = get_input_mode().unwrap();
    input.LineInput = true;
    input.EchoInput = false;
    set_input_mode(input).unwrap();
    let mut output = get_output_mode().unwrap();
    output.VirtualTerminalProcessing = false;
    set_output_mode(output).unwrap();
    set_cursor_size(37).unwrap();
    set_cursor_visible(false).unwrap();

    fn editor_session() -> io::Result<()> {
        let mut guard = TerminalGuard::enter(true)?;
        guard.set_input_caret(Some(CaretMode::Overwrite))?;
        Err(io::Error::other("editor failure"))
    }

    let error = editor_session().unwrap_err();
    assert_eq!(error.to_string(), "editor failure");
    assert!(get_input_mode().unwrap().LineInput);
    assert!(!get_input_mode().unwrap().EchoInput);
    assert!(!get_output_mode().unwrap().VirtualTerminalProcessing);
    assert_eq!(get_cursor_size().unwrap(), 37);
    assert!(!is_cursor_visible().unwrap());
}

#[test]
fn legacy_terminal_does_not_release_modes_it_never_requested() {
    drop(TerminalGuard::enter_with(false, record, || false).unwrap());
    assert_actions(acquired_then_released(LEGACY_MODES));
}

#[cfg(unix)]
#[test]
fn only_the_kitty_protocol_tells_ctrl_7_from_ctrl_slash() {
    // Legacy VT sends both as 0x1f, so Ctrl+7 stays Help there.
    let legacy = TerminalGuard::enter_with(false, record, || false).unwrap();
    assert!(!legacy.distinguishes_control_digits());
    drop(legacy);
    let kitty = TerminalGuard::enter_with(false, record, || true).unwrap();
    assert!(kitty.distinguishes_control_digits());
    drop(kitty);
    ACTIONS.with_borrow_mut(Vec::clear);
}

#[test]
fn failed_caret_change_still_restores_the_shape_and_modes() {
    let mut guard = TerminalGuard::enter_with(false, record, || false).unwrap();
    fail_at(Mode::CaretShape(SetCursorStyle::SteadyUnderScore), true);
    let error = guard
        .set_input_caret(Some(CaretMode::Overwrite))
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    fail_at(Mode::CaretShape(SetCursorStyle::DefaultUserShape), false);
    drop(guard);
    let modes = LEGACY_MODES;
    assert_actions(
        modes
            .iter()
            .map(|&mode| (mode, true))
            .chain([
                (Mode::CaretShape(SetCursorStyle::SteadyUnderScore), true),
                (Mode::Colors, false),
                (Mode::CaretShape(SetCursorStyle::DefaultUserShape), false),
            ])
            .chain(modes.iter().rev().map(|&mode| (mode, false))),
    );
}
