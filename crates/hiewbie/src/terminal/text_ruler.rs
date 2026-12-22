//! The column ruler of Text. HIEW 8.63 draws it over the title row while Ctrl
//! and Alt are held, together with the license panel (#1181).

use hiewbie_core::ByteSource;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::widgets::Paragraph;

use super::Ui;
use super::render::PANEL;

impl<S: ByteSource> Ui<S> {
    /// Number the visible columns, counted from the start of the lines or of
    /// the screen. The position bar keeps its own cell.
    pub(super) fn render_text_ruler(&self, frame: &mut Frame<'_>, screen: bool) {
        let title = self.viewport_area.intersection(frame.area());
        if !self.text_navigation() || title.height == 0 {
            return;
        }
        let left = self.text_left() as u16;
        let width = self
            .rows_width(title.width)
            .saturating_sub(left)
            .min(self.text.columns() as u16);
        let scrolled = self.text.horizontal().filter(|_| !screen);
        let first = scrolled.unwrap_or(0) + 1;
        frame.render_widget(
            Paragraph::new(ruler(first, usize::from(width))).style(PANEL),
            Rect::new(title.x + left, title.y, width, 1),
        );
    }
}

/// `width` cells that number the columns from `first`. The labels at both ends
/// win over a multiple of ten that would touch them.
fn ruler(first: usize, width: usize) -> String {
    let mut cells: Vec<u8> = (first..first + width)
        .map(|column| if column % 10 == 5 { b'+' } else { b'.' })
        .collect();
    let mut start = format!("{first}<");
    let mut end = format!(">{}", (first + width).saturating_sub(1));
    if start.len() + end.len() > width {
        start.clear();
        end.clear();
    }
    let open = start.len()..width - end.len();
    for column in (first.next_multiple_of(10)..first + width).step_by(10) {
        let label = column.to_string();
        let stop = column - first + 1;
        if stop <= open.end && stop >= open.start + label.len() {
            cells[stop - label.len()..stop].copy_from_slice(label.as_bytes());
        }
    }
    cells[..open.start].copy_from_slice(start.as_bytes());
    cells[open.end..].copy_from_slice(end.as_bytes());
    cells.into_iter().map(char::from).collect()
}

#[cfg(test)]
mod tests {
    use super::ruler;

    #[test]
    fn labels_match_hiew_at_measured_columns() {
        // Registered HIEW 8.63 at 80 and 100 columns, with the bar on the left
        // unless the row has 80 cells.
        for (first, width, start, end) in [
            (1, 79, "1<..+...10....+...20", "...70....+.>79"),
            (2, 79, "2<.+...10....+...20", "...70....+..>80"),
            (3, 80, "3<+...10....+...20", "...70....+....>82"),
            (5, 79, "5<..10....+...20", "...70....+...80>83"),
            (9, 79, "9<....+...20....+", "...80....>87"),
            (10, 79, "10<..+...20....+", "...80....+>88"),
            (13, 79, "13<...20....+...30", "...80....+...>91"),
            (81, 79, "81<.+...90....+..100", "..150....+>159"),
            (121, 79, "121<+..130....+..140", "..190....+>199"),
            (125, 79, "125<......+..140....+", "..190....+....>203"),
            (285, 79, "285<......+..300....+", "..350....+....>363"),
            (434, 79, "434<440....+..450....+", "..500....+...>512"),
            (4, 99, "4<...10....+...20", "...90....+...>102"),
            (104, 99, "104<110....+..120", "..190....+...>202"),
        ] {
            let row = ruler(first, width);
            assert_eq!(row.len(), width, "{first}");
            assert!(row.starts_with(start), "{first}: {row}");
            assert!(row.ends_with(end), "{first}: {row}");
        }
    }

    #[test]
    fn narrow_rows_keep_whole_labels() {
        assert_eq!(ruler(1, 0), "");
        assert_eq!(ruler(1, 3), "...");
        assert_eq!(ruler(1, 4), "1<>4");
        assert_eq!(ruler(8, 5), "8<>12");
        assert_eq!(ruler(8, 4), ".10.");
        for width in 0..40 {
            assert_eq!(ruler(500, width).len(), width);
        }
    }
}
