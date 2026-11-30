//! Process signals are recorded asynchronously and handled by the terminal owner.

use std::{
    fmt, io,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use signal_hook::{
    SigId,
    consts::signal::{SIGHUP, SIGINT, SIGTERM, SIGTSTP},
    flag, low_level,
};

#[derive(Default)]
pub(super) struct Requests {
    suspend: Arc<AtomicBool>,
    terminate: Arc<AtomicUsize>,
    handlers: Vec<SigId>,
}

impl Requests {
    pub(super) fn register() -> io::Result<Self> {
        let mut requests = Self::default();
        requests
            .handlers
            .push(flag::register(SIGTSTP, Arc::clone(&requests.suspend))?);
        for signal in [SIGHUP, SIGINT, SIGTERM] {
            requests.handlers.push(flag::register_usize(
                signal,
                Arc::clone(&requests.terminate),
                signal as usize,
            )?);
        }
        Ok(requests)
    }

    pub(super) fn check_termination(&self) -> io::Result<()> {
        let signal = self.terminate.load(Ordering::SeqCst);
        if signal == 0 {
            Ok(())
        } else {
            Err(io::Error::other(Terminate(signal as i32)))
        }
    }

    pub(super) fn take_suspend(&self) -> bool {
        self.suspend.swap(false, Ordering::SeqCst)
    }
}

impl Drop for Requests {
    fn drop(&mut self) {
        for handler in self.handlers.drain(..) {
            low_level::unregister(handler);
        }
    }
}

pub(super) fn suspend() -> io::Result<()> {
    low_level::emulate_default_handler(SIGTSTP)
}

#[derive(Debug)]
struct Terminate(i32);

impl fmt::Display for Terminate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "terminal interrupted by signal {}", self.0)
    }
}

impl std::error::Error for Terminate {}

pub(super) fn finish<T>(result: io::Result<T>) -> io::Result<T> {
    if let Err(error) = &result
        && let Some(Terminate(signal)) = error.get_ref().and_then(|error| error.downcast_ref())
    {
        // The terminal guard and any scoped writers have been dropped. Keep
        // the original signal observable to the supervising shell.
        low_level::emulate_default_handler(*signal)?;
    }
    result
}
