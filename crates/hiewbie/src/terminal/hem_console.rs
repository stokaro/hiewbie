//! While a HEM module works and asks nothing, the console is the module's.
//! In HIEW a module runs in HIEW's thread, so nothing else draws or reads
//! keys then; some modules, such as Map and Jump, draw their own screens and
//! read keys from the console.

use std::io;
use std::time::Duration;

use hiewbie_core::ByteSource;
use hiewbie_windows_input::{LentConsole, WaitingKey, put_back_keys, take_waiting_keys};
use ratatui::Terminal;
use ratatui::backend::Backend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{TerminalGuard, Ui};

/// The most keys that wait for the editor's dialogs to close.
const MAX_TYPED: usize = 256;

/// How long an Escape key may wait unread before the editor takes it as
/// its own: the module is not reading keys.
const UNREAD_ESCAPE: Duration = Duration::from_millis(500);

pub(super) enum Loan {
    Lent {
        console: LentConsole,
        /// Ratatui's last frame is still what the screen shows.
        synced: bool,
    },
    /// The console could not be lent; the editor works as before.
    Unavailable,
}

/// Serves the running module while the console is its own. Returns whether
/// it did; the editor then neither draws nor reads keys this time.
pub(super) fn serve<S: ByteSource>(
    ui: &mut Ui<S>,
    terminal: &mut Terminal<impl Backend<Error = io::Error>>,
    guard: &mut TerminalGuard,
    loan: &mut Option<Loan>,
    typed: &mut Vec<WaitingKey>,
) -> io::Result<bool> {
    if !ui.hem_lends_console() {
        if let Some(Loan::Lent { console, .. }) = loan
            && console.is_lent()
        {
            console.reclaim()?;
            ui.hem.repaint = true;
        }
        if !ui.hem_running()
            && let Some(Loan::Lent { console, .. }) = loan.take()
        {
            console.release()?;
            // Keys the module typed for HIEW, as Hiew Keyboard Helper does,
            // and keys the user typed while it worked. HIEW reads them in its
            // view when the module returns; here they wait until the review
            // and the other dialogs are closed.
            typed.extend(take_waiting_keys(MAX_TYPED)?.unwrap_or_default());
        }
        if ui.dialog.is_none() && !typed.is_empty() {
            put_back_keys(&std::mem::take(typed))?;
        }
        return Ok(false);
    }
    match loan {
        Some(Loan::Unavailable) => return Ok(false),
        Some(Loan::Lent { console, synced }) => {
            if !console.is_lent() {
                console.lend_again()?;
                // The module may read another key as soon as we reply.
                guard.hand_back_encoded_keys()?;
                *synced = false;
            }
        }
        None => {
            // The editor's screen without the HEM dialog, as HIEW's looks
            // when a module starts.
            terminal.draw(|frame| ui.render(frame))?;
            match LentConsole::lend() {
                Ok(console) => {
                    // VT input is off. Convert any records already queued
                    // by Windows Terminal before the helper can read them.
                    guard.hand_back_encoded_keys()?;
                    *loan = Some(Loan::Lent {
                        console,
                        synced: true,
                    });
                }
                Err(_) => {
                    *loan = Some(Loan::Unavailable);
                    return Ok(false);
                }
            }
        }
    }
    let Some(Loan::Lent { console, synced }) = loan else {
        return Ok(false);
    };
    if console.stale_escape(UNREAD_ESCAPE)? {
        // Asks the module to stop and shows the dialog, as Esc does.
        ui.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        return Ok(true);
    }
    ui.set_hem_escape_waiting(console.escape_waiting()?);
    let waiting = ui.hem_waiting();
    ui.step_hem();
    if ui.take_hem_escape() {
        console.take_escape()?;
    }
    // A wait message is drawn over the module's screen while Ratatui still
    // knows what that screen shows.
    if *synced && ui.hem_lends_console() && ui.hem_waiting() != waiting {
        terminal.draw(|frame| ui.render(frame))?;
    }
    Ok(true)
}
