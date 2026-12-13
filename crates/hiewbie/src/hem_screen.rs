//! Screens as HIEW writes them to the console.
//!
//! HIEW draws a whole screen with `WriteConsoleOutputW`: `CHAR_INFO` cells, a
//! UTF-16 character and a 16-color attribute each, row by row. A module such
//! as CURSOR replaces that import and changes the cells before they reach
//! Windows. The editor keeps such a module loaded and passes its own screens
//! through it in the same form (ADR 0012). A cell travels as one u32: the
//! character in the low 16 bits, the attribute in the high 16.

use ratatui::buffer::Cell;
use ratatui::style::{Color, Modifier};
use serde::Serialize;

/// The attribute of HIEW's cursor in Hex mode, blue on light gray. hiewbie
/// draws the selected byte with the same colors.
pub(crate) const CURSOR_ATTRIBUTE: u16 = 0x71;

/// The probe screen of `--run-hem`: HIEW's size, light gray on blue, with
/// two cursor cells at row 3, columns 10 and 11.
pub(crate) const PROBE_COLUMNS: u16 = 80;
pub(crate) const PROBE_ROWS: u16 = 25;
const PROBE_ATTRIBUTE: u16 = 0x17;
const PROBE_CURSOR: (usize, usize) = (3, 10);

/// The console color of each of the 16 ANSI colors: ANSI orders red before
/// blue, the console blue before red.
const CONSOLE_OF_ANSI: [u16; 16] = [0, 4, 2, 6, 1, 5, 3, 7, 8, 12, 10, 14, 9, 13, 11, 15];

/// The xterm values of the 16 ANSI colors, to find the nearest one.
const ANSI_RGB: [(u8, u8, u8); 16] = [
    (0, 0, 0),
    (205, 0, 0),
    (0, 205, 0),
    (205, 205, 0),
    (0, 0, 238),
    (205, 0, 205),
    (0, 205, 205),
    (229, 229, 229),
    (127, 127, 127),
    (255, 0, 0),
    (0, 255, 0),
    (255, 255, 0),
    (92, 92, 255),
    (255, 0, 255),
    (0, 255, 255),
    (255, 255, 255),
];

/// The ANSI index of a color, or the nearest of the 16 for a color of the
/// 256-color table or an RGB color. `None` for the terminal's default.
fn ansi_index(color: Color) -> Option<usize> {
    let rgb = match color {
        Color::Reset => return None,
        Color::Black => return Some(0),
        Color::Red => return Some(1),
        Color::Green => return Some(2),
        Color::Yellow => return Some(3),
        Color::Blue => return Some(4),
        Color::Magenta => return Some(5),
        Color::Cyan => return Some(6),
        Color::Gray => return Some(7),
        Color::DarkGray => return Some(8),
        Color::LightRed => return Some(9),
        Color::LightGreen => return Some(10),
        Color::LightYellow => return Some(11),
        Color::LightBlue => return Some(12),
        Color::LightMagenta => return Some(13),
        Color::LightCyan => return Some(14),
        Color::White => return Some(15),
        Color::Indexed(index) if index < 16 => return Some(usize::from(index)),
        Color::Indexed(index) if index < 232 => {
            let level = |value: u8| if value == 0 { 0 } else { 55 + 40 * value };
            let cube = index - 16;
            (level(cube / 36), level(cube / 6 % 6), level(cube % 6))
        }
        Color::Indexed(index) => {
            let gray = 8 + 10 * (index - 232);
            (gray, gray, gray)
        }
        Color::Rgb(red, green, blue) => (red, green, blue),
    };
    let distance = |(red, green, blue): (u8, u8, u8)| {
        let square = |a: u8, b: u8| (i32::from(a) - i32::from(b)).pow(2);
        square(red, rgb.0) + square(green, rgb.1) + square(blue, rgb.2)
    };
    (0..16).min_by_key(|&index| distance(ANSI_RGB[index]))
}

/// The console attribute of a cell's colors: the foreground in the low four
/// bits, the background in the next four. The terminal's default colors
/// count as light gray on black, the console's defaults.
pub(crate) fn attribute(foreground: Color, background: Color, modifier: Modifier) -> u16 {
    let console = |color: Color, default: u16| {
        ansi_index(color).map_or(default, |index| CONSOLE_OF_ANSI[index])
    };
    let (mut foreground, mut background) = (console(foreground, 7), console(background, 0));
    if modifier.contains(Modifier::REVERSED) {
        std::mem::swap(&mut foreground, &mut background);
    }
    foreground | background << 4
}

/// A cell as the console holds it. The second cell of a wide character, and
/// a character beyond UTF-16's first plane, become a space.
pub(crate) fn console_cell(cell: &Cell) -> u32 {
    // A character with combining marks keeps its base character.
    let unit = cell
        .symbol()
        .chars()
        .next()
        .and_then(|character| u16::try_from(u32::from(character)).ok())
        .unwrap_or(u16::from(b' '));
    u32::from(unit) | u32::from(attribute(cell.fg, cell.bg, cell.modifier)) << 16
}

/// The probe screen that `--run-hem` passes through a module's
/// `WriteConsoleOutputW`.
pub(crate) fn probe() -> Vec<u32> {
    let mut cells = vec![
        u32::from(b' ') | u32::from(PROBE_ATTRIBUTE) << 16;
        usize::from(PROBE_COLUMNS) * usize::from(PROBE_ROWS)
    ];
    let (row, column) = PROBE_CURSOR;
    let first = row * usize::from(PROBE_COLUMNS) + column;
    for (cell, digit) in cells[first..first + 2].iter_mut().zip(*b"4D") {
        *cell = u32::from(digit) | u32::from(CURSOR_ATTRIBUTE) << 16;
    }
    cells
}

/// Cells of one row that a module changed alike: columns `first` to `last`
/// now have `attribute`, and `text` when their characters changed too.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct Change {
    pub(crate) row: u16,
    pub(crate) first: u16,
    pub(crate) last: u16,
    #[serde(serialize_with = "hex_attribute")]
    pub(crate) attribute: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) text: Option<String>,
}

fn hex_attribute<S: serde::Serializer>(value: &u16, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&format!("{value:02X}"))
}

/// The runs of cells that differ between two screens of the same size.
pub(crate) fn changes(before: &[u32], after: &[u32], columns: u16) -> Vec<Change> {
    let width = usize::from(columns.max(1));
    let mut changes: Vec<Change> = Vec::new();
    for (index, (&old, &new)) in before.iter().zip(after).enumerate() {
        if old == new {
            continue;
        }
        let (row, column) = ((index / width) as u16, (index % width) as u16);
        let attribute = (new >> 16) as u16;
        let character = char::from_u32(new & 0xFFFF).unwrap_or(' ');
        let text_changed = old & 0xFFFF != new & 0xFFFF;
        match changes.last_mut() {
            Some(run)
                if run.row == row
                    && run.last + 1 == column
                    && run.attribute == attribute
                    && run.text.is_some() == text_changed =>
            {
                run.last = column;
                if let Some(text) = &mut run.text {
                    text.push(character);
                }
            }
            _ => changes.push(Change {
                row,
                first: column,
                last: column,
                attribute,
                text: text_changed.then(|| character.to_string()),
            }),
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_become_the_attributes_hiew_writes() {
        // hiewbie's Hex cursor: blue on gray, HIEW's 71h.
        assert_eq!(
            attribute(Color::Blue, Color::Gray, Modifier::empty()),
            CURSOR_ATTRIBUTE
        );
        assert_eq!(
            attribute(Color::Indexed(4), Color::Indexed(7), Modifier::empty()),
            0x71
        );
        assert_eq!(
            attribute(Color::Reset, Color::Reset, Modifier::empty()),
            0x07
        );
        assert_eq!(
            attribute(Color::LightCyan, Color::Blue, Modifier::empty()),
            0x1B
        );
        assert_eq!(
            attribute(Color::Yellow, Color::Red, Modifier::REVERSED),
            0x64
        );
        assert_eq!(
            attribute(
                Color::Rgb(250, 250, 252),
                Color::Rgb(8, 10, 15),
                Modifier::empty()
            ),
            0x0F
        );
        assert_eq!(
            attribute(Color::Indexed(21), Color::Indexed(244), Modifier::empty()),
            0x81
        );
    }

    #[test]
    fn cells_keep_their_character_and_colors() {
        let mut cell = Cell::new("Ж");
        cell.fg = Color::Blue;
        cell.bg = Color::Gray;
        assert_eq!(console_cell(&cell), 0x0071_0416);
        let wide = Cell::new("😀");
        assert_eq!(console_cell(&wide) & 0xFFFF, u32::from(b' '));
    }

    #[test]
    fn changes_group_runs_of_a_row() {
        let before = probe();
        let mut after = before.clone();
        let row = 3 * usize::from(PROBE_COLUMNS);
        for cell in &mut after[row + 1..row + 79] {
            *cell |= 0x08 << 16;
        }
        after[0] = u32::from(b'X') | 0x17 << 16;
        let found = changes(&before, &after, PROBE_COLUMNS);
        assert_eq!(found.len(), 4, "{found:?}");
        assert_eq!(
            found[0],
            Change {
                row: 0,
                first: 0,
                last: 0,
                attribute: 0x17,
                text: Some("X".into()),
            }
        );
        assert_eq!(
            (
                found[1].row,
                found[1].first,
                found[1].last,
                found[1].attribute
            ),
            (3, 1, 9, 0x1F)
        );
        assert_eq!(
            (found[2].first, found[2].last, found[2].attribute),
            (10, 11, 0x79)
        );
        assert_eq!(
            (found[3].first, found[3].last, found[3].attribute),
            (12, 78, 0x1F)
        );
    }
}
