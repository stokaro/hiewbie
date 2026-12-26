//! The sound that goes with a red window (`alert_sound`, Alt+B).

use ratatui::buffer::Buffer;

use super::render::ERROR_PANEL;

/// The sound setting of the session.
#[derive(Clone, Copy, Default)]
pub(super) struct AlertSound {
    on: bool,
    /// The last frame had a red window.
    shown: bool,
}

impl AlertSound {
    pub(super) fn new(on: bool) -> Self {
        Self { on, shown: false }
    }

    /// Switch the sound, and say whether it is on now.
    pub(super) fn switch(&mut self) -> bool {
        self.on = !self.on;
        self.on
    }

    /// Whether this frame opens a red window while the sound is on. A window
    /// that stays, scrolls or takes input does not ring again.
    pub(super) fn rings(&mut self, frame: &Buffer) -> bool {
        let shown = has_red_window(frame);
        let before = std::mem::replace(&mut self.shown, shown);
        self.on && shown && !before
    }
}

/// Whether the frame has the corner of a window in the error colors.
fn has_red_window(frame: &Buffer) -> bool {
    frame.content().iter().any(|cell| {
        cell.symbol() == "╔" && Some(cell.fg) == ERROR_PANEL.fg && Some(cell.bg) == ERROR_PANEL.bg
    })
}
