//! Pass the flag of a frontend on to the archive reader.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use arcforge_core::archive::CancellationToken;

const INTERVAL: Duration = Duration::from_millis(20);

#[derive(Default)]
struct Finished {
    done: Mutex<bool>,
    changed: Condvar,
}

impl Finished {
    /// Whether the work ended within one interval.
    fn wait(&self) -> bool {
        let done = self.done.lock().unwrap_or_else(PoisonError::into_inner);
        let (done, _) = self
            .changed
            .wait_timeout_while(done, INTERVAL, |done| !*done)
            .unwrap_or_else(PoisonError::into_inner);
        *done
    }
}

/// Ends the watching thread, also when the work panics.
struct Finish<'a>(&'a Finished);

impl Drop for Finish<'_> {
    fn drop(&mut self) {
        *self.0.done.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.0.changed.notify_one();
    }
}

/// Run `work` with a token that `canceled` cancels.
pub(crate) fn watch<T>(canceled: &AtomicBool, work: impl FnOnce(&CancellationToken) -> T) -> T {
    let token = CancellationToken::new();
    let finished = Finished::default();
    thread::scope(|scope| {
        let watched = token.clone();
        let watched_end = &finished;
        scope.spawn(move || {
            while !watched_end.wait() {
                if canceled.load(Ordering::Relaxed) {
                    watched.cancel();
                    return;
                }
            }
        });
        let _finish = Finish(&finished);
        if canceled.load(Ordering::Relaxed) {
            token.cancel();
        }
        work(&token)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_of_the_caller_cancels_the_running_work() {
        let canceled = AtomicBool::new(false);
        let seen = watch(&canceled, |token| {
            assert!(!token.is_cancelled());
            canceled.store(true, Ordering::Relaxed);
            for _ in 0..500 {
                if token.is_cancelled() {
                    return true;
                }
                thread::sleep(Duration::from_millis(10));
            }
            false
        });
        assert!(seen);
        assert!(watch(&canceled, CancellationToken::is_cancelled));
        assert_eq!(watch(&AtomicBool::new(false), |_| 7), 7);
    }

    #[test]
    fn a_panic_of_the_work_ends_the_watching_thread() {
        let result = std::panic::catch_unwind(|| {
            watch(&AtomicBool::new(false), |_| panic!("the work failed"));
        });
        assert!(result.is_err());
    }
}
