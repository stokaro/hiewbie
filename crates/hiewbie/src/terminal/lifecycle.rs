//! Terminal mode ownership. Each mode is marked before its acquisition can write.

use std::{
    cell::Cell,
    io::{self, Write},
    time::Duration,
};

use ratatui::crossterm::{
    cursor::{Hide, SetCursorStyle, Show},
    event::{
        DisableBracketedPaste, DisableFocusChange, EnableBracketedPaste, EnableFocusChange, Event,
    },
    execute,
    style::{Print, ResetColor},
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
#[cfg(unix)]
use ratatui::crossterm::{
    event,
    terminal::{TerminalSessionStatus, discard_late_input, query_terminal_session_status},
};
use ratatui::{CompletedFrame, Frame, Terminal, buffer::Buffer};

use super::mouse::progress_click;
use super::{
    backend::EditorBackend,
    input::{InputEvent, ReportedInput},
    typeahead::{Typeahead, Waiting},
};
#[cfg(windows)]
use super::{input::Input, windows_cursor};
use crate::settings::cursor::{CaretMode, Cursor, CursorShape};

#[cfg(unix)]
mod signals;

pub(super) fn finish<T>(result: io::Result<T>) -> io::Result<T> {
    #[cfg(unix)]
    {
        signals::finish(result)
    }
    #[cfg(windows)]
    hiewbie_windows_input::finish_console_session(result)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Raw,
    /// Reports that the terminal sent before it knew that they are off.
    #[cfg(unix)]
    LateInput,
    Alternate,
    BracketedPaste,
    HiddenCursor(bool),
    Mouse,
    /// The console sends each key record as a sequence.
    #[cfg(windows)]
    EncodedKeys,
    #[cfg(unix)]
    MouseCoordinates,
    #[cfg(unix)]
    KeyboardEnhancement,
    FocusEvents,
    #[cfg(unix)]
    Private(u16),
    Colors,
    CaretShape(SetCursorStyle),
    Bell,
}

impl Mode {
    fn apply(self, enable: bool) -> io::Result<()> {
        match (self, enable) {
            (Self::Raw, true) => enable_raw_mode(),
            (Self::Raw, false) => disable_raw_mode(),
            #[cfg(unix)]
            (Self::LateInput, true) => Ok(()),
            #[cfg(unix)]
            (Self::LateInput, false) => discard_late_input(LATE_INPUT_LIMIT),
            (Self::Alternate, true) => execute!(io::stdout(), EnterAlternateScreen),
            (Self::Alternate, false) => execute!(io::stdout(), LeaveAlternateScreen),
            (Self::BracketedPaste, true) => execute!(io::stdout(), EnableBracketedPaste),
            (Self::BracketedPaste, false) => execute!(io::stdout(), DisableBracketedPaste),
            (Self::HiddenCursor(_), true) | (Self::HiddenCursor(false), false) => {
                execute!(io::stdout(), Hide)
            }
            (Self::HiddenCursor(true), false) => execute!(io::stdout(), Show),
            #[cfg(windows)]
            (Self::Mouse, true) => hiewbie_windows_input::enable_mouse_input(),
            #[cfg(windows)]
            // ConsoleState restores the complete input mode after raw mode.
            (Self::Mouse, false) => Ok(()),
            #[cfg(windows)]
            (Self::EncodedKeys, enable) => xterm_mode(9001, enable),
            #[cfg(unix)]
            // Button-event tracking includes presses, releases, and motion while
            // a button is held. Normal tracking (1000) cannot deliver drags.
            (Self::Mouse, enable) => xterm_mode(1002, enable),
            #[cfg(unix)]
            (Self::MouseCoordinates, enable) => xterm_mode(1006, enable),
            #[cfg(unix)]
            (Self::Private(number), enable) => xterm_mode(number, enable),
            #[cfg(unix)]
            (Self::KeyboardEnhancement, enable) => super::input::enhance_keyboard(enable),
            (Self::FocusEvents, true) => execute!(io::stdout(), EnableFocusChange),
            (Self::FocusEvents, false) => execute!(io::stdout(), DisableFocusChange),
            (Self::Colors, _) => execute!(io::stdout(), ResetColor),
            (Self::CaretShape(style), _) => execute!(io::stdout(), style),
            (Self::Bell, _) => execute!(io::stdout(), Print('\x07')),
        }
    }
}

/// How long the end of a session waits for a terminal that answered before. It
/// is as long as at the start: an answer that comes later goes to the shell.
#[cfg(unix)]
const LATE_INPUT_LIMIT: Duration = Duration::from_secs(2);

fn xterm_mode(mode: u16, enable: bool) -> io::Result<()> {
    let suffix = if enable { 'h' } else { 'l' };
    let mut output = io::stdout().lock();
    write!(output, "\x1b[?{mode}{suffix}")?;
    output.flush()
}

pub(super) struct TerminalGuard {
    acquired: Vec<Mode>,
    apply: fn(Mode, bool) -> io::Result<()>,
    pub(super) mouse_enabled: bool,
    typeahead: Typeahead,
    cursor: Cursor,
    /// Windows Terminal names its session in the environment.
    windows_terminal: bool,
    /// The shape of a visible caret that the editor set.
    caret: Option<CursorShape>,
    #[cfg(windows)]
    console_cursor: Option<windows_cursor::ConsoleCursor>,
    inherited_cursor_style: SetCursorStyle,
    inherited_cursor_visible: bool,
    #[cfg(unix)]
    inherited_modes: TerminalSessionStatus,
    #[cfg(unix)]
    terminal_app: bool,
    /// The terminal can show all changes of a frame at the same time.
    synchronized_output: bool,
    #[cfg(unix)]
    requests: signals::Requests,
    #[cfg(windows)]
    input: Input,
    #[cfg(windows)]
    console_state: Option<hiewbie_windows_input::ConsoleState>,
    #[cfg(windows)]
    control: Option<hiewbie_windows_input::ConsoleControl>,
}

impl TerminalGuard {
    pub(super) fn enter(mouse: bool) -> io::Result<Self> {
        Self::enter_console(mouse, false)
    }

    /// A session in win32-input-mode also where the console keeps a modifier
    /// pressed alone without it, for tests in such a console.
    #[cfg(all(test, windows))]
    pub(super) fn enter_with_encoded_keys() -> io::Result<Self> {
        Self::enter_console(false, true)
    }

    fn enter_console(mouse: bool, encode_keys: bool) -> io::Result<Self> {
        Self::enter_console_with(mouse, encode_keys, Mode::apply)
    }

    fn enter_console_with(
        mouse: bool,
        encode_keys: bool,
        apply: fn(Mode, bool) -> io::Result<()>,
    ) -> io::Result<Self> {
        #[cfg(unix)]
        let requests = signals::Requests::register()?;
        let mut guard = Self::new(apply);
        #[cfg(windows)]
        {
            guard.control = Some(hiewbie_windows_input::ConsoleControl::register()?);
            let console = guard
                .console_state
                .insert(hiewbie_windows_input::ConsoleState::capture());
            console.enable_vt_output();
            guard.input = Input::open();
            guard.input.vt_enabled = guard.input.is_windows_console() && console.enable_vt_input();
            guard.input.encode_keys = encode_keys;
        }
        #[cfg(not(windows))]
        let _ = encode_keys;
        #[cfg(windows)]
        let bracketed = guard.input.vt_enabled;
        #[cfg(unix)]
        let bracketed = true;
        guard.activate(mouse, bracketed, |_guard| {
            #[cfg(unix)]
            {
                let status = query_terminal_session_status().unwrap_or_default();
                _guard.inherited_cursor_style = status
                    .cursor_style
                    .unwrap_or(SetCursorStyle::DefaultUserShape);
                _guard.inherited_cursor_visible = status.private_mode(25).unwrap_or(true);
                _guard.inherited_modes = status;
                _guard.synchronized_output = status.private_mode(2026).is_some();
                status.keyboard_enhancement
            }
            #[cfg(not(unix))]
            false
        })?;
        #[cfg(unix)]
        {
            guard.terminal_app =
                std::env::var_os("TERM_PROGRAM").is_some_and(|program| program == "Apple_Terminal");
            guard.requests = requests;
            guard.requests.check_termination()?;
        }
        #[cfg(windows)]
        guard.check_control()?;
        Ok(guard)
    }

    fn new(apply: fn(Mode, bool) -> io::Result<()>) -> Self {
        Self {
            acquired: Vec::new(),
            apply,
            mouse_enabled: false,
            typeahead: Typeahead::default(),
            cursor: Cursor::default(),
            windows_terminal: std::env::var_os("WT_SESSION").is_some(),
            caret: None,
            #[cfg(windows)]
            console_cursor: None,
            inherited_cursor_style: SetCursorStyle::DefaultUserShape,
            inherited_cursor_visible: true,
            #[cfg(unix)]
            inherited_modes: TerminalSessionStatus::default(),
            #[cfg(unix)]
            terminal_app: false,
            synchronized_output: false,
            #[cfg(unix)]
            requests: signals::Requests::default(),
            #[cfg(windows)]
            input: Input::default(),
            #[cfg(windows)]
            console_state: None,
            #[cfg(windows)]
            control: None,
        }
    }

    #[cfg(test)]
    fn enter_with(
        mouse: bool,
        apply: fn(Mode, bool) -> io::Result<()>,
        probe_keyboard: impl FnOnce() -> bool,
    ) -> io::Result<Self> {
        let mut guard = Self::new(apply);
        guard.activate(mouse, true, |_| probe_keyboard())?;
        Ok(guard)
    }

    fn activate(
        &mut self,
        mouse: bool,
        bracketed: bool,
        probe_keyboard: impl FnOnce(&mut Self) -> bool,
    ) -> io::Result<()> {
        self.acquire(Mode::Raw)?;
        #[cfg(windows)]
        if self.input.needs_encoded_keys() {
            self.acquire(Mode::EncodedKeys)?;
        }
        let keyboard = probe_keyboard(self);
        #[cfg(unix)]
        if (keyboard || mouse) && self.inherited_modes.answers_queries {
            self.acquire(Mode::LateInput)?;
        }
        self.acquire(Mode::Alternate)?;
        if bracketed {
            self.acquire(Mode::BracketedPaste)?;
        }
        self.acquire(Mode::HiddenCursor(self.inherited_cursor_visible))?;
        #[cfg(unix)]
        if keyboard {
            self.acquire(Mode::KeyboardEnhancement)?;
            self.acquire(Mode::FocusEvents)?;
        }
        #[cfg(not(unix))]
        let _ = keyboard;
        // With VT input the console gives no focus record. The report clears
        // the modifiers whose release goes to another window.
        #[cfg(windows)]
        if bracketed {
            self.acquire(Mode::FocusEvents)?;
        }
        if mouse {
            self.mouse_enabled = self.acquire(Mode::Mouse).is_ok();
            #[cfg(unix)]
            if self.mouse_enabled {
                self.mouse_enabled = self.acquire(Mode::MouseCoordinates).is_ok();
            }
        }
        Ok(())
    }

    /// Whether the next polls give key records as they are, to pass through
    /// a HEM module that hooked `ReadConsoleInputA`.
    #[cfg(windows)]
    pub(super) fn pass_keys(&mut self, pass: bool) {
        self.input.pass_keys(pass);
    }

    /// The console is ready for its next reader, a module or the shell.
    #[cfg(windows)]
    pub(super) fn hand_back_encoded_keys(&mut self) -> io::Result<()> {
        self.input.hand_back_encoded_keys()
    }

    /// The event of a key record that passed through a HEM module.
    #[cfg(windows)]
    pub(super) fn decode_record(
        &mut self,
        key: hiewbie_windows_input::EncodedKey,
    ) -> Option<InputEvent> {
        self.input.decode_record(key)
    }

    pub(super) fn set_keyboard_flush(&mut self, enabled: bool) {
        self.typeahead.set_flush(enabled);
    }

    /// Discard ordinary presses already in the terminal queue once, without
    /// changing the profile's typeahead policy for subsequent input.
    pub(super) fn require_fresh_key(&mut self) {
        self.typeahead.require_fresh_key();
    }

    /// Draw a frame that the user answers. Stale keys go before the terminal
    /// gets it, so a key that follows the visible frame is never one of them.
    pub(super) fn draw<'terminal, W: io::Write>(
        &mut self,
        terminal: &'terminal mut Terminal<EditorBackend<W>>,
        render: impl FnOnce(&mut Frame<'_>),
    ) -> io::Result<CompletedFrame<'terminal>> {
        terminal.try_draw(|frame| {
            render(frame);
            self.drop_typeahead()
        })
    }

    /// Render a frame that the terminal does not get, because the next event
    /// already waits. The keys act on the rows and the lists that the last
    /// frame prepared, so the frame is needed all the same.
    pub(super) fn prepare_frame<W: io::Write>(
        terminal: &mut Terminal<EditorBackend<W>>,
        render: impl FnOnce(&mut Frame<'_>),
    ) -> io::Result<Buffer> {
        terminal.autoresize()?;
        let mut frame = terminal.get_frame();
        let area = frame.area();
        render(&mut frame);
        Ok(std::mem::replace(
            terminal.current_buffer_mut(),
            Buffer::empty(area),
        ))
    }

    /// Whether an event waits that the editor will get.
    pub(super) fn has_waiting_event(&mut self) -> io::Result<bool> {
        // The profile can drop the keys that wait for a frame.
        if self.typeahead.is_due() {
            return Ok(false);
        }
        #[cfg(unix)]
        {
            match event::poll(Duration::ZERO) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(false),
                waiting => waiting,
            }
        }
        #[cfg(windows)]
        self.input.has_waiting_records()
    }

    fn drop_typeahead(&mut self) -> io::Result<()> {
        let mut typeahead = std::mem::take(&mut self.typeahead);
        let dropped = typeahead.drop_waiting(|| {
            let event = self
                .poll_report_input(Duration::ZERO, false)?
                .and_then(|input| input.event);
            Ok(match event {
                Some(event) => Waiting::Event(event),
                // Windows can consume a physical key-up record without
                // producing a logical event while later presses are ready.
                #[cfg(windows)]
                None if self.input.has_waiting_records()? => Waiting::Silent,
                None => Waiting::Empty,
            })
        });
        self.typeahead = typeahead;
        dropped
    }

    pub(super) fn poll_input(&mut self, timeout: Duration) -> io::Result<Option<InputEvent>> {
        self.drop_typeahead()?;
        let event = match self.typeahead.take_kept() {
            Some(event) => Some(event),
            None if self.typeahead.is_due() => None,
            None => self
                .poll_report_input(timeout, false)?
                .and_then(|input| input.event),
        };
        if let Some(event) = &event {
            self.typeahead.deliver(event);
        }
        Ok(event)
    }

    fn poll_report_input(
        &mut self,
        timeout: Duration,
        report: bool,
    ) -> io::Result<Option<ReportedInput>> {
        #[cfg(unix)]
        {
            if self.check_signals()? {
                return Ok(Some(InputEvent::Resumed.into()));
            }
            let readiness = if report {
                event::poll_with_key_wire(timeout)
            } else {
                event::poll(timeout)
            };
            // Crossterm still owns any ready event. Resume can redraw the frame
            // without dropping a key it would otherwise have already consumed.
            if self.check_signals()? {
                return Ok(Some(InputEvent::Resumed.into()));
            }
            match readiness {
                Ok(true) if report => {
                    let (event, wire) = event::read_with_key_wire()?;
                    Ok(Some(ReportedInput {
                        event: event.map(|event| InputEvent::Terminal(self.delivered(event))),
                        wire,
                    }))
                }
                Ok(true) => {
                    let event = self.delivered(event::read()?);
                    Ok(Some(InputEvent::Terminal(event).into()))
                }
                Ok(false) => Ok(None),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(None),
                Err(error) => Err(error),
            }
        }
        #[cfg(windows)]
        {
            self.check_control()?;
            let event = self.input.poll(timeout, report);
            self.check_control()?;
            event
        }
    }

    /// The key that the user pressed, if the terminal reports another one.
    #[cfg(unix)]
    fn delivered(&self, event: Event) -> Event {
        if self.terminal_app {
            super::input::restore_terminal_app_shift(event)
        } else {
            event
        }
    }

    #[cfg(windows)]
    fn check_control(&self) -> io::Result<()> {
        if let Some(control) = &self.control {
            control.check()?;
        }
        Ok(())
    }

    /// Whether Ctrl+7 arrives apart from Ctrl+/. Legacy VT sends both as 0x1f.
    pub(super) fn distinguishes_control_digits(&self) -> bool {
        #[cfg(unix)]
        return self.acquired.contains(&Mode::KeyboardEnhancement);
        #[cfg(windows)]
        return self.input.is_windows_console()
            && (self.acquired.contains(&Mode::EncodedKeys) || !self.input.vt_enabled);
        #[cfg(not(any(unix, windows)))]
        false
    }

    pub(super) fn keyboard_transport(&self) -> &'static str {
        #[cfg(unix)]
        if self.acquired.contains(&Mode::KeyboardEnhancement) {
            return "Kitty (CSI-u)";
        }
        #[cfg(windows)]
        if self.input.is_windows_console() {
            return if self.acquired.contains(&Mode::EncodedKeys) {
                "Windows console input with VT and win32-input-mode"
            } else if self.input.vt_enabled {
                "Windows console input with VT"
            } else {
                "Windows console input"
            };
        }
        "legacy VT"
    }

    pub(super) fn wait_for_input(&mut self) -> io::Result<InputEvent> {
        loop {
            if let Some(event) = self.poll_input(Duration::from_millis(100))? {
                return Ok(event);
            }
        }
    }

    pub(super) fn wait_for_input_report(&mut self) -> io::Result<ReportedInput> {
        loop {
            if let Some(input) = self.poll_report_input(Duration::from_millis(100), true)? {
                return Ok(input);
            }
        }
    }

    /// Let a scoped worker's event loop redraw after job-control suspension.
    pub(super) fn poll_worker_event(
        &mut self,
        timeout: Duration,
        redraw_after_resume: &Cell<bool>,
    ) -> io::Result<Option<Event>> {
        match self.poll_worker_input(timeout, redraw_after_resume)? {
            Some(InputEvent::Terminal(event)) => Ok(Some(event)),
            _ => Ok(None),
        }
    }

    /// Like [`Self::poll_worker_event`], and also return a paste that the
    /// Windows input layer refused, so a worker that defers input keeps the
    /// refusal in order with the keys around it.
    pub(super) fn poll_worker_input(
        &mut self,
        timeout: Duration,
        redraw_after_resume: &Cell<bool>,
    ) -> io::Result<Option<InputEvent>> {
        #[cfg(windows)]
        let _ = redraw_after_resume;
        match self.poll_input(timeout)? {
            Some(InputEvent::Terminal(event)) if self.mouse_enabled => {
                Ok(Some(InputEvent::Terminal(progress_click(event))))
            }
            Some(event @ InputEvent::Terminal(_)) => Ok(Some(event)),
            #[cfg(unix)]
            Some(InputEvent::Resumed) => {
                redraw_after_resume.set(true);
                let (width, height) = ratatui::crossterm::terminal::size()?;
                Ok(Some(InputEvent::Terminal(Event::Resize(width, height))))
            }
            #[cfg(windows)]
            Some(event @ InputEvent::PasteRejected(_)) => Ok(Some(event)),
            #[cfg(windows)]
            Some(InputEvent::Modifier { .. }) => Ok(None),
            // Only the main loop passes records through HEM modules.
            #[cfg(windows)]
            Some(InputEvent::Record(key)) => match self.input.decode_record(key) {
                Some(event @ InputEvent::Terminal(_)) => Ok(Some(event)),
                _ => Ok(None),
            },
            None => Ok(None),
        }
    }

    #[cfg(unix)]
    pub(super) fn check_signals(&mut self) -> io::Result<bool> {
        self.requests.check_termination()?;
        if !self.requests.take_suspend() {
            return Ok(false);
        }
        let mouse = self.acquired.contains(&Mode::Mouse);
        let keyboard = self.acquired.contains(&Mode::KeyboardEnhancement);
        let caret = self.caret;
        self.restore()?;
        self.requests.check_termination()?;
        signals::suspend()?;
        self.requests.check_termination()?;
        self.activate(mouse, true, |_| keyboard)?;
        if let Some(shape) = caret {
            self.shape_caret(shape)?;
        }
        Ok(true)
    }

    fn acquire(&mut self, mode: Mode) -> io::Result<()> {
        // A command can take effect before stdout reports a flush failure.
        self.acquired.push(mode);
        #[cfg(unix)]
        if self.inherits_mode(mode) {
            return Ok(());
        }
        (self.apply)(mode, true)
    }

    #[cfg(unix)]
    fn inherits_mode(&self, mode: Mode) -> bool {
        let numbers: &[u16] = match mode {
            Mode::Alternate => &[1049, 1047, 47],
            Mode::BracketedPaste => &[2004],
            Mode::FocusEvents => &[1004],
            Mode::Mouse => &[1002],
            Mode::MouseCoordinates => &[1006],
            _ => return false,
        };
        numbers
            .iter()
            .any(|&number| self.inherited_modes.private_mode(number) == Some(true))
    }

    fn release(&self, mode: Mode) -> io::Result<()> {
        #[cfg(unix)]
        if self.inherits_mode(mode) {
            return Ok(());
        }
        let result = (self.apply)(mode, false);
        #[cfg(unix)]
        {
            // xterm tracks one mouse reporting mode and one coordinate encoding.
            // Acquiring ours can replace the corresponding inherited setting.
            let alternatives: &[u16] = match mode {
                Mode::Mouse => &[9, 1000, 1001, 1003],
                Mode::MouseCoordinates => &[1005, 1015, 1016],
                _ => &[],
            };
            if let Some(number) = alternatives
                .iter()
                .copied()
                .find(|&number| self.inherited_modes.private_mode(number) == Some(true))
            {
                return result.and((self.apply)(Mode::Private(number), true));
            }
        }
        result
    }

    pub(super) const fn synchronized_output(&self) -> bool {
        self.synchronized_output
    }

    pub(super) fn set_cursor(&mut self, cursor: Cursor) {
        self.cursor = cursor;
    }

    /// Sound the bell of the terminal.
    pub(super) fn ring(&mut self) -> io::Result<()> {
        (self.apply)(Mode::Bell, true)
    }

    /// Give a visible caret the shape of its mode. `None` gives a hidden one
    /// the shape back that the terminal had.
    pub(super) fn set_input_caret(&mut self, mode: Option<CaretMode>) -> io::Result<()> {
        match mode.and_then(|mode| self.cursor.shape(mode, self.windows_terminal)) {
            shape if shape == self.caret => Ok(()),
            Some(shape) => self.shape_caret(shape),
            None => self.restore_caret(),
        }
    }

    fn shape_caret(&mut self, shape: CursorShape) -> io::Result<()> {
        // A command can take effect before stdout reports a flush failure.
        self.caret = Some(shape);
        // The console draws the kind of cursor that was set last: a height
        // replaces the style, and a style the height. A pseudoconsole keeps
        // the height to itself, so its terminal needs the style too.
        #[cfg(windows)]
        if shape.console_height().is_none() {
            self.console_cursor = None;
        }
        (self.apply)(Mode::CaretShape(shape.style()), true)?;
        #[cfg(windows)]
        if let Some(height) = shape.console_height() {
            self.console_cursor
                .get_or_insert_with(windows_cursor::ConsoleCursor::capture)
                .resize(height);
        }
        Ok(())
    }

    fn restore_caret(&mut self) -> io::Result<()> {
        if self.caret.is_none() {
            return Ok(());
        }
        #[cfg(windows)]
        {
            self.console_cursor = None;
        }
        (self.apply)(Mode::CaretShape(self.inherited_cursor_style), false)?;
        self.caret = None;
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
        while let Some(mode) = self.acquired.pop() {
            first_error = first_error.and(self.release(mode));
        }
        #[cfg(windows)]
        if let Some(console_state) = self.console_state.take() {
            let restored = console_state.restore();
            // Without VT input the console keeps a key record that arrives
            // from now on as a record, so the queue has all that it encoded.
            let handed_back = if restored.is_ok() {
                self.hand_back_encoded_keys()
            } else {
                Ok(())
            };
            first_error = first_error.and(restored).and(handed_back);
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
