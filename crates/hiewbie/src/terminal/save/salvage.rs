//! Review every affected logical range before allowing a partial write.

use ratatui::layout::Rect;

use super::super::render::YES_OR_NO;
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

    /// The lines of the question and its answers. Yes is offered on the last
    /// page, after every range was on the screen.
    pub(in crate::terminal) fn question(&mut self, area: Rect) -> (Vec<String>, &'static str) {
        self.shown = area.width >= WIDTH && area.height >= HEIGHT;
        if !self.shown {
            return (vec!["Resize to 54x13".into()], "Esc cancels the save");
        }
        let total = self.review.ranges().len();
        let end = (self.first + PAGE).min(total);
        let mut lines = vec![
            "Both copies of these bytes are damaged.".to_owned(),
            "They stay as in the original file.".to_owned(),
            format!("Ranges {}-{end} of {total}, inclusive:", self.first + 1),
        ];
        lines.extend(
            self.review.ranges()[self.first..end]
                .iter()
                .map(|range| format!("{:08X} - {:08X}", range.start, range.end - 1)),
        );
        if !self.last_page() {
            return (lines, "PgDn shows the other ranges");
        }
        lines.push(
            if self.target.is_copy() {
                "Save all other edits to a copy"
            } else {
                "Save all other edits to the file"
            }
            .to_owned(),
        );
        (lines, YES_OR_NO)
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
