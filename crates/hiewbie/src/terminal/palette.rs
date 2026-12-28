//! Translate the classic ANSI roles at the terminal boundary. Geometry, cell
//! content, and editing state remain in the renderer.

use ratatui::buffer::Cell;
use ratatui::style::{Color, Modifier};

use crate::settings::Theme;

const BLACK: Color = Color::Rgb(8, 10, 15);
const WHITE: Color = Color::Rgb(250, 250, 252);
const INK: Color = Color::Rgb(18, 22, 30);
const CLOUD: Color = Color::Rgb(239, 242, 247);

// Surface, chrome, focus and selection from the Hex and Decode layout study.
const FOREST_SURFACE: Color = Color::Rgb(0x18, 0x25, 0x22);
const FOREST_CHROME: Color = Color::Rgb(0x29, 0x47, 0x3f);
const FOREST_SHADOW: Color = Color::Rgb(0x10, 0x17, 0x16);
const FOREST_TEXT: Color = Color::Rgb(0xe5, 0xee, 0xe6);
const FOREST_MUTED: Color = Color::Rgb(0xb7, 0xc8, 0xbe);
const FOREST_LIME: Color = Color::Rgb(0xba, 0xf2, 0x76);
const FOREST_ACTIVE: Color = Color::Rgb(0x2b, 0x3c, 0x2b);
const FOREST_FOCUS: Color = Color::Rgb(0x46, 0x69, 0x38);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Role {
    Surface,
    Panel,
    Focus,
    Selected,
    Mark,
    Dirty,
    Error,
    Dim,
}

fn role(foreground: Color, background: Color) -> Role {
    use Color::*;
    match (foreground, background) {
        (LightYellow, Red) => Role::Error,
        (LightYellow, Magenta) => Role::Mark,
        (LightYellow | Yellow, Blue) => Role::Dirty,
        (Black, Cyan | LightCyan | Yellow) | (Blue, Gray) => Role::Selected,
        (White, Black) | (White, Cyan) => Role::Focus,
        (DarkGray, _) | (Gray, Cyan) => Role::Dim,
        (_, Gray | White | Cyan | LightCyan | Yellow) => Role::Panel,
        _ => Role::Surface,
    }
}

fn forest_colors(role: Role, foreground: Color, background: Color, light: bool) -> (Color, Color) {
    use Color::*;
    match role {
        Role::Panel => (Color::Rgb(0xea, 0xf5, 0xe9), FOREST_CHROME),
        Role::Focus => (Color::Rgb(0xf4, 0xff, 0xe9), FOREST_FOCUS),
        Role::Selected => (Color::Rgb(0xd7, 0xff, 0xba), FOREST_ACTIVE),
        Role::Mark => (Color::Rgb(0xf8, 0xdf, 0xf5), Color::Rgb(0x51, 0x34, 0x4d)),
        Role::Dirty => (Color::Rgb(0xff, 0xd7, 0x92), FOREST_SURFACE),
        // Alerts are rendered with reverse video.
        Role::Error => (Color::Rgb(0x78, 0x2f, 0x35), Color::Rgb(0xff, 0xe3, 0xdb)),
        Role::Dim if light => (FOREST_MUTED, FOREST_CHROME),
        Role::Dim => (FOREST_MUTED, FOREST_SURFACE),
        Role::Surface if background == Black => (FOREST_MUTED, FOREST_SHADOW),
        Role::Surface => {
            let ink = match foreground {
                Cyan | LightCyan => FOREST_MUTED,
                Green | LightGreen => FOREST_LIME,
                Magenta | LightMagenta => Color::Rgb(0xea, 0xbc, 0xe4),
                Red | LightRed => Color::Rgb(0xff, 0xaf, 0xa2),
                _ => FOREST_TEXT,
            };
            (ink, FOREST_SURFACE)
        }
    }
}

pub(super) fn adapted(theme: Theme, original: &Cell) -> Cell {
    let mut cell = original.clone();
    if theme == Theme::Classic || (cell.fg, cell.bg) == (Color::Reset, Color::Reset) {
        return cell;
    }
    // Extension-provided RGB values can be image pixels or explicit swatches.
    if theme == Theme::Forest
        && (matches!(cell.fg, Color::Rgb(..)) || matches!(cell.bg, Color::Rgb(..)))
    {
        return cell;
    }
    // Forest uses its panel surface for the Classic cyan frame and the
    // green frame and list of Help. The selected rows have their own role.
    let role = match (theme, cell.fg, cell.bg) {
        (Theme::Forest, Color::Black, Color::Cyan)
        | (Theme::Forest, Color::Black | Color::LightYellow, Color::Green) => Role::Panel,
        _ => role(cell.fg, cell.bg),
    };
    let light = matches!(role, Role::Panel | Role::Focus | Role::Selected | Role::Dim)
        && !matches!(cell.bg, Color::Black | Color::Blue | Color::Reset);
    (cell.fg, cell.bg) = match (theme, role) {
        (Theme::HighContrast, Role::Focus) => (INK, Color::Rgb(190, 230, 255)),
        (Theme::HighContrast, Role::Selected) => (INK, Color::Rgb(195, 234, 224)),
        (Theme::HighContrast, Role::Mark) => (INK, Color::Rgb(255, 222, 161)),
        (Theme::HighContrast, Role::Dirty) => (Color::Rgb(255, 224, 142), BLACK),
        (Theme::HighContrast, Role::Error) => (WHITE, Color::Rgb(105, 13, 30)),
        (Theme::HighContrast, _) if light => (INK, CLOUD),
        (Theme::HighContrast, _) => (WHITE, BLACK),
        (Theme::Monochrome, Role::Focus | Role::Selected | Role::Mark) => (BLACK, WHITE),
        (Theme::Monochrome, _) if light => (BLACK, WHITE),
        (Theme::Monochrome, _) => (WHITE, BLACK),
        (Theme::Forest, _) => forest_colors(role, cell.fg, cell.bg, light),
        (Theme::Classic, _) => unreachable!(),
    };
    if theme == Theme::Forest && role == Role::Surface && cell.modifier.contains(Modifier::DIM) {
        cell.fg = Color::Rgb(0x89, 0xa2, 0x94);
    }
    cell.modifier.remove(Modifier::DIM | Modifier::HIDDEN);
    cell.modifier |= match role {
        Role::Focus | Role::Selected => Modifier::BOLD,
        Role::Mark => Modifier::BOLD | Modifier::UNDERLINED,
        Role::Dirty => Modifier::UNDERLINED,
        Role::Error => Modifier::BOLD | Modifier::REVERSED,
        // A struck-through blank caption would only draw a line.
        Role::Dim if cell.symbol().trim().is_empty() => Modifier::empty(),
        Role::Dim => Modifier::CROSSED_OUT,
        Role::Surface | Role::Panel => Modifier::empty(),
    };
    cell
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Style;

    fn luminance(color: Color) -> f64 {
        let Color::Rgb(r, g, b) = color else {
            panic!("expected an explicit RGB palette color");
        };
        let linear = |channel: u8| {
            let value = f64::from(channel) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }

    #[test]
    fn forest_focused_rows_have_a_distinct_background_from_the_whole_dialog() {
        let background = |style| {
            let mut original = Cell::default();
            original.set_style(style);
            adapted(Theme::Forest, &original).bg
        };
        use super::super::render::{FOCUSED_ROW, HEADER};
        let frame = background(HEADER);
        assert_eq!(frame, background(HEADER.fg(Color::Blue)));
        assert_ne!(frame, background(FOCUSED_ROW));
        assert_ne!(FOREST_ACTIVE, background(FOCUSED_ROW));
    }

    #[test]
    fn accessible_roles_preserve_glyphs_and_measured_contrast() {
        use Color::*;
        let cases = [
            (LightCyan, Blue, Role::Surface, Modifier::empty()),
            (Black, Gray, Role::Panel, Modifier::empty()),
            (White, Black, Role::Focus, Modifier::BOLD),
            (Blue, Gray, Role::Selected, Modifier::BOLD),
            (LightYellow, Magenta, Role::Mark, Modifier::UNDERLINED),
            (LightYellow, Blue, Role::Dirty, Modifier::UNDERLINED),
            (LightYellow, Red, Role::Error, Modifier::REVERSED),
            (DarkGray, Cyan, Role::Dim, Modifier::CROSSED_OUT),
            (Gray, Cyan, Role::Dim, Modifier::CROSSED_OUT),
        ];
        for (fg, bg, expected, modifier) in cases {
            assert_eq!(role(fg, bg), expected);
            let mut original = Cell::default();
            original
                .set_symbol("X")
                .set_style(Style::new().fg(fg).bg(bg));
            assert_eq!(adapted(Theme::Classic, &original), original);
            for (theme, minimum_contrast) in [
                (Theme::HighContrast, 7.0),
                (Theme::Monochrome, 7.0),
                (Theme::Forest, 4.5),
            ] {
                let cell = adapted(theme, &original);
                let mut values = [luminance(cell.fg), luminance(cell.bg)];
                values.sort_by(f64::total_cmp);
                let contrast = (values[1] + 0.05) / (values[0] + 0.05);
                assert!(
                    contrast >= minimum_contrast,
                    "{theme:?} {expected:?} {contrast}"
                );
                assert!(cell.modifier.contains(modifier));
                assert_eq!(cell.symbol(), "X");
            }
        }
    }

    #[test]
    fn accessible_themes_mark_inactive_captions_without_striking_blank_cells() {
        let mut caption = Cell::default();
        caption.set_style(Style::new().fg(Color::Gray).bg(Color::Cyan));
        for theme in [Theme::HighContrast, Theme::Monochrome, Theme::Forest] {
            let blank = adapted(theme, &caption);
            assert!(!blank.modifier.contains(Modifier::CROSSED_OUT));
            let mut text = caption.clone();
            text.set_symbol("P");
            let text = adapted(theme, &text);
            assert!(text.modifier.contains(Modifier::CROSSED_OUT));
            assert_eq!((blank.fg, blank.bg), (text.fg, text.bg));
        }
    }

    #[test]
    fn forest_preserves_explicit_rgb_pixels() {
        let mut original = Cell::default();
        original.set_symbol("▀").set_style(
            Style::new()
                .fg(Color::Rgb(0x9b, 0xbc, 0x0f))
                .bg(Color::Rgb(0x0f, 0x38, 0x0f)),
        );
        assert_eq!(adapted(Theme::Forest, &original), original);
    }
}
