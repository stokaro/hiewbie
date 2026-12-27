//! Work on a thread of its own, with a window only when it takes longer.

use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use ratatui::crossterm::event::Event;
use ratatui::text::Line;
use ratatui::{Frame, Terminal};

use super::backend::EditorBackend;
use super::input::InputEvent;
use super::lifecycle::TerminalGuard;
use super::render::{render_full_function_bar, render_progress, row};
use super::save::cancels_worker;

const QUIET: Duration = Duration::from_millis(150);
const POLL: Duration = Duration::from_millis(16);

/// Run `work`. Input stays unread while it is quick, so that keys typed ahead reach
/// the next screen. Later a window says `doing`, and Esc sets the flag that `work`
/// gets. The result is `None` after Esc.
pub(super) fn run<T: Send>(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    doing: &'static str,
    background: &mut impl FnMut(&mut Frame<'_>),
    work: impl FnOnce(&AtomicBool) -> T + Send,
) -> io::Result<Option<T>> {
    let canceled = AtomicBool::new(false);
    let (done, finished) = mpsc::channel();
    thread::scope(|scope| {
        let worker = thread::Builder::new()
            .name("hiewbie-worker".into())
            .spawn_scoped(scope, || {
                let result = work(&canceled);
                // The receiver lives until the scope ends.
                let _ = done.send(());
                result
            })?;
        let shown = if finished.recv_timeout(QUIET) == Err(mpsc::RecvTimeoutError::Timeout) {
            wait(terminal, guard, doing, &canceled, background, || {
                !worker.is_finished()
            })
        } else {
            Ok(())
        };
        if shown.is_err() {
            canceled.store(true, Ordering::Relaxed);
        }
        let result = worker
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        shown.map(|()| (!canceled.load(Ordering::Relaxed)).then_some(result))
    })
}

fn wait(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    doing: &'static str,
    canceled: &AtomicBool,
    background: &mut impl FnMut(&mut Frame<'_>),
    works: impl Fn() -> bool,
) -> io::Result<()> {
    let resumed = std::cell::Cell::new(false);
    let mut stale = true;
    while works() {
        if std::mem::take(&mut stale) {
            super::redraw_after_worker_resume(terminal, &resumed)?;
            let stops = canceled.load(Ordering::Relaxed);
            terminal.draw(|frame| {
                background(frame);
                render_state(frame, doing, stops);
            })?;
        }
        match guard.poll_worker_input(POLL, &resumed)? {
            Some(InputEvent::Terminal(Event::Key(key))) if cancels_worker(key) => {
                canceled.store(true, Ordering::Relaxed);
                stale = true;
            }
            Some(InputEvent::Terminal(Event::Resize(_, _))) => stale = true,
            _ => {}
        }
    }
    super::redraw_after_worker_resume(terminal, &resumed)
}

pub(super) fn render_state(frame: &mut Frame<'_>, doing: &'static str, canceled: bool) {
    let area = frame.area();
    if area.is_empty() {
        return;
    }
    let lines: &[&str] = if canceled {
        &["Canceling", "Waiting for pending file I/O"]
    } else {
        &[doing]
    };
    render_full_function_bar(frame, row(area, area.height - 1), &[""; 12], &[]);
    render_progress(
        frame,
        area,
        lines.iter().copied().map(Line::raw).collect(),
        !canceled,
    );
}
