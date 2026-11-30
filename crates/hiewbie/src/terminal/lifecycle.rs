//! Terminal mode ownership. Each mode is marked before its acquisition can write.

use std::io;
#[cfg(unix)]
use std::io::Write;

use ratatui::crossterm::{
    cursor::{Hide, SetCursorStyle, Show},
    event::{DisableBracketedPaste, EnableBracketedPaste},
    execute,
    style::ResetColor,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
#[cfg(unix)]
use ratatui::crossterm::{
    event::{DisableFocusChange, EnableFocusChange},
    terminal::supports_keyboard_enhancement,
};

#[cfg(windows)]
use ratatui::crossterm::event::{DisableMouseCapture, EnableMouseCapture};

#[cfg(windows)]
use super::windows_cursor;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Raw,
    Alternate,
    BracketedPaste,
    HiddenCursor,
    Mouse,
    #[cfg(unix)]
    MouseCoordinates,
    #[cfg(unix)]
    KeyboardEnhancement,
    #[cfg(unix)]
    FocusEvents,
    Colors,
    CaretShape,
}

impl Mode {
    fn apply(self, enable: bool) -> io::Result<()> {
        match (self, enable) {
            (Self::Raw, true) => enable_raw_mode(),
            (Self::Raw, false) => disable_raw_mode(),
            (Self::Alternate, true) => execute!(io::stdout(), EnterAlternateScreen),
            (Self::Alternate, false) => execute!(io::stdout(), LeaveAlternateScreen),
            (Self::BracketedPaste, true) => execute!(io::stdout(), EnableBracketedPaste),
            (Self::BracketedPaste, false) => execute!(io::stdout(), DisableBracketedPaste),
            (Self::HiddenCursor, true) => execute!(io::stdout(), Hide),
            (Self::HiddenCursor, false) => execute!(io::stdout(), Show),
            #[cfg(windows)]
            (Self::Mouse, true) => execute!(io::stdout(), EnableMouseCapture),
            #[cfg(windows)]
            (Self::Mouse, false) => execute!(io::stdout(), DisableMouseCapture),
            #[cfg(unix)]
            (Self::Mouse, enable) => xterm_mode(1000, enable),
            #[cfg(unix)]
            (Self::MouseCoordinates, enable) => xterm_mode(1006, enable),
            #[cfg(unix)]
            (Self::KeyboardEnhancement, enable) => super::input::enhance_keyboard(enable),
            #[cfg(unix)]
            (Self::FocusEvents, true) => execute!(io::stdout(), EnableFocusChange),
            #[cfg(unix)]
            (Self::FocusEvents, false) => execute!(io::stdout(), DisableFocusChange),
            (Self::Colors, _) => execute!(io::stdout(), ResetColor),
            (Self::CaretShape, true) => execute!(io::stdout(), SetCursorStyle::SteadyUnderScore),
            (Self::CaretShape, false) => execute!(io::stdout(), SetCursorStyle::DefaultUserShape),
        }
    }
}

#[cfg(unix)]
fn xterm_mode(mode: u16, enable: bool) -> io::Result<()> {
    let suffix = if enable { 'h' } else { 'l' };
    let mut output = io::stdout().lock();
    write!(output, "\x1b[?{mode}{suffix}")?;
    output.flush()
}

pub(super) enum ActiveCaret {
    Ansi,
    #[cfg(windows)]
    Native(windows_cursor::ConsoleCursor),
}

pub(super) struct TerminalGuard {
    acquired: Vec<Mode>,
    apply: fn(Mode, bool) -> io::Result<()>,
    pub(super) mouse_enabled: bool,
    pub(super) caret: Option<ActiveCaret>,
}

impl TerminalGuard {
    pub(super) fn enter(mouse: bool) -> io::Result<Self> {
        Self::enter_with(mouse, Mode::apply, || {
            #[cfg(unix)]
            {
                supports_keyboard_enhancement().unwrap_or(false)
            }
            #[cfg(not(unix))]
            false
        })
    }

    fn enter_with(
        mouse: bool,
        apply: fn(Mode, bool) -> io::Result<()>,
        probe_keyboard: impl FnOnce() -> bool,
    ) -> io::Result<Self> {
        let mut guard = Self {
            acquired: Vec::new(),
            apply,
            mouse_enabled: false,
            caret: None,
        };
        guard.acquire(Mode::Raw)?;
        guard.acquire(Mode::Alternate)?;
        guard.acquire(Mode::BracketedPaste)?;
        guard.acquire(Mode::HiddenCursor)?;
        #[cfg(unix)]
        if probe_keyboard() {
            guard.acquire(Mode::KeyboardEnhancement)?;
            guard.acquire(Mode::FocusEvents)?;
        }
        #[cfg(not(unix))]
        let _ = probe_keyboard;
        if mouse {
            guard.mouse_enabled = guard.acquire(Mode::Mouse).is_ok();
            #[cfg(unix)]
            if guard.mouse_enabled {
                guard.mouse_enabled = guard.acquire(Mode::MouseCoordinates).is_ok();
            }
        }
        Ok(guard)
    }

    fn acquire(&mut self, mode: Mode) -> io::Result<()> {
        // A command can take effect before stdout reports a flush failure.
        self.acquired.push(mode);
        (self.apply)(mode, true)
    }

    pub(super) fn set_input_caret(&mut self, visible: bool) -> io::Result<()> {
        if self.caret.is_some() == visible {
            return Ok(());
        }
        if !visible {
            return self.restore_caret();
        }
        #[cfg(windows)]
        if let Some(cursor) = windows_cursor::ConsoleCursor::underline() {
            self.caret = Some(ActiveCaret::Native(cursor));
            return Ok(());
        }
        self.set_ansi_caret()
    }

    fn set_ansi_caret(&mut self) -> io::Result<()> {
        self.caret = Some(ActiveCaret::Ansi);
        (self.apply)(Mode::CaretShape, true)
    }

    fn restore_caret(&mut self) -> io::Result<()> {
        match self.caret.take() {
            Some(ActiveCaret::Ansi) => {
                self.caret = Some(ActiveCaret::Ansi);
                (self.apply)(Mode::CaretShape, false)?;
                self.caret = None;
            }
            #[cfg(windows)]
            Some(ActiveCaret::Native(cursor)) => drop(cursor),
            None => {}
        }
        Ok(())
    }

    fn restore(&mut self) -> io::Result<()> {
        let colors = if self.acquired.contains(&Mode::Alternate) {
            (self.apply)(Mode::Colors, false)
        } else {
            Ok(())
        };
        let mut first_error = colors.and(self.restore_caret());
        // Each release is independent. A failed keyboard-stack pop may have
        // reached the terminal, so do not repeat it after a flush error.
        for mode in self.acquired.drain(..).rev() {
            first_error = first_error.and((self.apply)(mode, false));
        }
        self.mouse_enabled = false;
        first_error
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

#[cfg(test)]
mod tests;
