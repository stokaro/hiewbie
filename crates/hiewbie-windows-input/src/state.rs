use std::io;

use windows_sys::Win32::{
    Foundation::HANDLE,
    System::Console::{
        CONSOLE_CURSOR_INFO, ENABLE_EXTENDED_FLAGS, ENABLE_MOUSE_INPUT, ENABLE_PROCESSED_OUTPUT,
        ENABLE_QUICK_EDIT_MODE, ENABLE_VIRTUAL_TERMINAL_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
        ENABLE_WINDOW_INPUT, GetConsoleCursorInfo, GetConsoleMode, GetStdHandle, STD_INPUT_HANDLE,
        STD_OUTPUT_HANDLE, SetConsoleCursorInfo, SetConsoleMode,
    },
};

/// State inherited from the console caller, including mode bits unknown to Crossterm.
#[derive(Default)]
pub struct ConsoleState {
    input: Option<(HANDLE, u32)>,
    output: Option<(HANDLE, u32)>,
    cursor: Option<(HANDLE, CONSOLE_CURSOR_INFO)>,
}

impl ConsoleState {
    /// Capture each console handle independently so redirection is supported.
    pub fn capture() -> Self {
        // SAFETY: GetStdHandle has no caller-owned pointers and returns borrowed handles.
        let (input, output) = unsafe {
            (
                GetStdHandle(STD_INPUT_HANDLE),
                GetStdHandle(STD_OUTPUT_HANDLE),
            )
        };
        Self {
            input: console_mode(input).map(|flags| (input, flags)),
            output: console_mode(output).map(|flags| (output, flags)),
            cursor: cursor_info(output).map(|info| (output, info)),
        }
    }

    /// Raw input and output flags, including bits the higher-level console
    /// settings do not represent. Redirected handles have no console mode.
    pub fn modes(&self) -> (Option<u32>, Option<u32>) {
        (
            self.input.map(|(_, mode)| mode),
            self.output.map(|(_, mode)| mode),
        )
    }

    /// Enable ANSI output again after a previous session restored the caller's modes.
    pub fn enable_vt_output(&self) {
        if let Some((handle, flags)) = self.output {
            let vt_flags = flags | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING;
            if vt_flags != flags {
                // SAFETY: The handle and mode came from GetConsoleMode. Crossterm still
                // selects its native Win32 fallback if VT output is unavailable.
                unsafe { SetConsoleMode(handle, vt_flags) };
            }
        }
    }

    /// Keep VT paste delimiters intact as UTF-16 records on the captured input.
    pub fn enable_vt_input(&self) -> bool {
        let Some((handle, _)) = self.input else {
            return false;
        };
        let Some(flags) = console_mode(handle) else {
            return false;
        };
        // SAFETY: The original mode is captured before this change and restored
        // through this same handle when the terminal guard unwinds.
        unsafe { SetConsoleMode(handle, flags | ENABLE_VIRTUAL_TERMINAL_INPUT) != 0 }
    }

    /// Restore the startup handles after leaving the alternate screen.
    pub fn restore(self) -> io::Result<()> {
        let mut result = Ok(());
        if let Some((handle, info)) = self.cursor {
            // SAFETY: The handle was used to obtain info, which is initialized for this call.
            result = result.and(status(unsafe { SetConsoleCursorInfo(handle, &info) }));
        }
        for (handle, flags) in self.output.into_iter().chain(self.input) {
            // SAFETY: These handles and flags were captured from GetConsoleMode.
            result = result.and(status(unsafe { SetConsoleMode(handle, flags) }));
        }
        result
    }
}

/// Request mouse and resize records while the editor owns the console.
/// Read the current raw mode so VT input and unrelated caller flags survive.
/// The session's ConsoleState restores the original mode on exit.
pub fn enable_mouse_input() -> io::Result<()> {
    // SAFETY: GetStdHandle returns a borrowed handle and takes no pointers.
    let input = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    let flags = console_mode(input).ok_or_else(io::Error::last_os_error)?;
    let mouse = ENABLE_MOUSE_INPUT | ENABLE_WINDOW_INPUT | ENABLE_EXTENDED_FLAGS;
    // SAFETY: The handle was just queried. EXTENDED_FLAGS makes Windows
    // honor the cleared Quick Edit bit for this console input buffer.
    status(unsafe { SetConsoleMode(input, (flags | mouse) & !ENABLE_QUICK_EDIT_MODE) })
}

fn console_mode(handle: HANDLE) -> Option<u32> {
    let mut flags = 0;
    // SAFETY: flags is writable. Win32 rejects redirected or unavailable handles.
    (unsafe { GetConsoleMode(handle, &mut flags) } != 0).then_some(flags)
}

fn cursor_info(handle: HANDLE) -> Option<CONSOLE_CURSOR_INFO> {
    let mut info = CONSOLE_CURSOR_INFO::default();
    // SAFETY: info is writable. Win32 rejects redirected or unavailable handles.
    (unsafe { GetConsoleCursorInfo(handle, &mut info) } != 0).then_some(info)
}

pub(super) fn status(result: i32) -> io::Result<()> {
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Console::{ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT};

    struct RestoreOnDrop(Option<ConsoleState>);

    impl Drop for RestoreOnDrop {
        fn drop(&mut self) {
            if let Some(state) = self.0.take() {
                let _ = state.restore();
            }
        }
    }

    #[test]
    #[ignore = "requires an attached Windows console"]
    fn restores_inherited_modes_and_cursor() {
        let original = RestoreOnDrop(Some(ConsoleState::capture()));
        let state = original.0.as_ref().unwrap();
        let (input, input_flags) = state.input.unwrap();
        let (output, output_flags) = state.output.unwrap();
        let (_, original_cursor) = state.cursor.unwrap();
        let expected_input = (input_flags | ENABLE_LINE_INPUT) & !ENABLE_ECHO_INPUT;
        let expected_output = output_flags & !ENABLE_VIRTUAL_TERMINAL_PROCESSING;
        let expected_cursor = CONSOLE_CURSOR_INFO {
            dwSize: 37,
            bVisible: 0,
        };
        // SAFETY: The handles and starting modes were read from the attached console.
        unsafe {
            status(SetConsoleMode(input, expected_input)).unwrap();
            status(SetConsoleMode(output, expected_output)).unwrap();
            status(SetConsoleCursorInfo(output, &expected_cursor)).unwrap();
        }
        let unusual = ConsoleState::capture();
        // SAFETY: These are the same live console handles and valid mode combinations.
        unsafe {
            status(SetConsoleMode(input, expected_input | ENABLE_ECHO_INPUT)).unwrap();
            status(SetConsoleMode(
                output,
                expected_output | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
            ))
            .unwrap();
            status(SetConsoleCursorInfo(output, &original_cursor)).unwrap();
        }

        unusual.restore().unwrap();
        assert_eq!(console_mode(input), Some(expected_input));
        assert_eq!(console_mode(output), Some(expected_output));
        let restored = cursor_info(output).unwrap();
        assert_eq!(restored.dwSize, expected_cursor.dwSize);
        assert_eq!(restored.bVisible, expected_cursor.bVisible);
    }
}
