//! Translate the classic ANSI roles at the terminal boundary. Geometry, cell
//! content, and editing state remain in the renderer.

use ratatui::buffer::Cell;
use ratatui::style::{Color, Modifier};

use crate::settings::Theme;

const BLACK: Color = Color::Rgb(8, 10, 15);
const WHITE: Color = Color::Rgb(250, 250, 252);
const INK: Color = Color::Rgb(18, 22, 30);
const CLOUD: Color = Color::Rgb(239, 242, 247);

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

pub(super) fn adapted(theme: Theme, original: &Cell) -> Cell {
    let mut cell = original.clone();
    if theme == Theme::Classic || (cell.fg, cell.bg) == (Color::Reset, Color::Reset) {
        return cell;
    }
    let role = role(cell.fg, cell.bg);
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
        (Theme::Classic, _) => unreachable!(),
    };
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
            for theme in [Theme::HighContrast, Theme::Monochrome] {
                let cell = adapted(theme, &original);
                let mut values = [luminance(cell.fg), luminance(cell.bg)];
                values.sort_by(f64::total_cmp);
                let contrast = (values[1] + 0.05) / (values[0] + 0.05);
                assert!(contrast >= 7.0, "{theme:?} {expected:?} {contrast}");
                assert!(cell.modifier.contains(modifier));
                assert_eq!(cell.symbol(), "X");
            }
        }
    }

    #[test]
    fn accessible_themes_mark_inactive_captions_without_striking_blank_cells() {
        let mut caption = Cell::default();
        caption.set_style(Style::new().fg(Color::Gray).bg(Color::Cyan));
        for theme in [Theme::HighContrast, Theme::Monochrome] {
            let blank = adapted(theme, &caption);
            assert!(!blank.modifier.contains(Modifier::CROSSED_OUT));
            let mut text = caption.clone();
            text.set_symbol("P");
            let text = adapted(theme, &text);
            assert!(text.modifier.contains(Modifier::CROSSED_OUT));
            assert_eq!((blank.fg, blank.bg), (text.fg, text.bg));
        }
    }
}
