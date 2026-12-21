//! Review every affected logical range before allowing a partial write.

use ratatui::{layout::Rect, text::Line};

use super::{KeyCode, KeyEvent, KeyEventKind, SaveDestination, SpillReview, confirms_with_y};

const PAGE: usize = 4;
const WIDTH: u16 = 54;
const HEIGHT: u16 = 13;

pub(in crate::terminal) struct DamageDialog {
    target: SaveDestination,
    review: SpillReview,
    first: usize,
    pub(super) shown: bool,
}

impl DamageDialog {
    pub(super) fn new(target: SaveDestination, review: SpillReview) -> Self {
        Self {
            target,
            review,
            first: 0,
            shown: false,
        }
    }

    fn last_page(&self) -> bool {
        self.first + PAGE >= self.review.ranges().len()
    }

    pub(in crate::terminal) fn lines(&mut self, area: Rect) -> Vec<Line<'static>> {
        self.shown = area.width >= WIDTH && area.height >= HEIGHT;
        if !self.shown {
            return vec![Line::raw("Resize to 54x13"), Line::raw("Esc cancels")];
        }
        let total = self.review.ranges().len();
        let end = (self.first + PAGE).min(total);
        let mut lines = vec![
            Line::raw("Save refused. Both copies are damaged."),
            Line::raw("Keep original bytes in these Hex ranges."),
            Line::raw("Keep all other edits and layout changes."),
            Line::raw(format!(
                "Ranges {}-{} of {} (inclusive)",
                self.first + 1,
                end,
                total
            )),
        ];
        for range in &self.review.ranges()[self.first..end] {
            lines.push(Line::raw(format!(
                "{:08X} - {:08X}",
                range.start,
                range.end - 1
            )));
        }
        lines.push(Line::raw(if !self.last_page() {
            "Left/Right ranges | Esc cancels"
        } else if self.target.is_copy() {
            "Y saves intact edits to a copy | Esc cancels"
        } else {
            "Y replaces file with intact edits | Esc cancels"
        }));
        lines
    }

    pub(super) fn confirms(&mut self, key: KeyEvent) -> bool {
        if !self.shown || key.kind != KeyEventKind::Press {
            return false;
        }
        if self.last_page() && confirms_with_y(key) {
            return true;
        }
        if key.modifiers.is_empty() {
            match key.code {
                KeyCode::Right | KeyCode::PageDown if !self.last_page() => self.first += PAGE,
                KeyCode::Left | KeyCode::PageUp if self.first > 0 => self.first -= PAGE,
                _ => return false,
            }
            self.shown = false;
        }
        false
    }

    pub(super) fn approved(self) -> SaveDestination {
        SaveDestination::Reviewed(Box::new((self.target, self.review)))
    }
}
