use std::{
    fmt, io,
    sync::atomic::{AtomicBool, Ordering},
};

use windows_sys::Win32::{
    Foundation::STATUS_CONTROL_C_EXIT,
    System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler},
};

use super::state::status;

static REGISTERED: AtomicBool = AtomicBool::new(false);
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// Owns the console's Ctrl+C and Ctrl+Break handler for one interactive session.
pub struct ConsoleControl {
    _registered: (),
}

impl ConsoleControl {
    pub fn register() -> io::Result<Self> {
        if REGISTERED.swap(true, Ordering::SeqCst) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "a console control handler is already registered",
            ));
        }
        INTERRUPTED.store(false, Ordering::SeqCst);
        // SAFETY: The callback has static lifetime and only updates an atomic flag.
        if let Err(error) = status(unsafe { SetConsoleCtrlHandler(Some(record_interrupt), 1) }) {
            REGISTERED.store(false, Ordering::SeqCst);
            return Err(error);
        }
        Ok(Self { _registered: () })
    }

    pub fn check(&self) -> io::Result<()> {
        if INTERRUPTED.load(Ordering::SeqCst) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, ConsoleInterrupt));
        }
        Ok(())
    }
}

impl Drop for ConsoleControl {
    fn drop(&mut self) {
        // SAFETY: The callback is the same static function registered above.
        unsafe { SetConsoleCtrlHandler(Some(record_interrupt), 0) };
        REGISTERED.store(false, Ordering::SeqCst);
    }
}

unsafe extern "system" fn record_interrupt(event: u32) -> i32 {
    if matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
        INTERRUPTED.store(true, Ordering::SeqCst);
        return 1;
    }
    0
}

#[derive(Debug)]
struct ConsoleInterrupt;

impl fmt::Display for ConsoleInterrupt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("terminal interrupted by a console control event")
    }
}

impl std::error::Error for ConsoleInterrupt {}

/// Preserve the Windows control-event exit status after terminal cleanup.
pub fn finish_console_session<T>(result: io::Result<T>) -> io::Result<T> {
    if match &result {
        Ok(_) => INTERRUPTED.load(Ordering::SeqCst),
        Err(error) => error
            .get_ref()
            .is_some_and(|cause| cause.is::<ConsoleInterrupt>()),
    } {
        std::process::exit(STATUS_CONTROL_C_EXIT);
    }
    result
}
