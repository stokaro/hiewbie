//! HIEW 8.63's alerts on opening a damaged file, in the browser (UX register
//! HDR-08 and the open alerts after it). The core decides which alerts show
//! and in what order; the session only keeps them until the page has shown
//! each one.

use std::collections::VecDeque;

use hiewbie_core::ByteSource;
use hiewbie_core::formats::OpenAlert;
use serde::Serialize;

use super::Session;

/// The alerts of the opened file that the page has not closed yet.
#[derive(Default)]
pub(super) struct OpenAlerts {
    queue: VecDeque<OpenAlert>,
    /// The number of the alert at the front. Every alert gets its own, so a
    /// close request that arrives late cannot close the next one.
    number: u32,
}

/// The alert that the page shows, one at a time.
#[derive(Debug, Serialize)]
pub(super) struct OpenAlertFrame {
    number: u32,
    /// The progress window that HIEW leaves above the alert.
    #[serde(skip_serializing_if = "Option::is_none")]
    progress: Option<&'static str>,
    message: String,
}

impl<S: ByteSource> Session<S> {
    /// Queue HIEW's alerts for the file that the page has just opened. The
    /// page asks once its worker reads the new file.
    pub(super) fn queue_open_alerts(&mut self) {
        let alerts = &mut self.open_alerts;
        alerts.number = alerts.number.wrapping_add(1);
        alerts.queue = self.editor.open_alerts().into();
    }

    /// Close alert `number`. Any key closes one alert and does nothing else;
    /// after the last one the parser's message about the file stays on the
    /// status row, as in the native editor.
    pub(super) fn close_open_alert(&mut self, number: u32) {
        let alerts = &mut self.open_alerts;
        if alerts.number != number || alerts.queue.pop_front().is_none() {
            return;
        }
        alerts.number = alerts.number.wrapping_add(1);
        if alerts.queue.is_empty()
            && let Some(problem) = self.editor.open_alert_problem()
        {
            self.status = problem;
        }
    }

    pub(super) fn open_alert_frame(&self) -> Option<OpenAlertFrame> {
        let alerts = &self.open_alerts;
        alerts.queue.front().map(|alert| OpenAlertFrame {
            number: alerts.number,
            progress: alert.progress,
            message: alert.message.clone(),
        })
    }
}

#[cfg(test)]
#[path = "open_alert_tests.rs"]
mod tests;
