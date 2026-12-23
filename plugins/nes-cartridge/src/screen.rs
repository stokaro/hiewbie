//! Builds a reply of the format view (ADR 0015, format-view point 2): the
//! windows from back to front, the function keys and what the editor does.

use std::fmt::Write;

use crate::profile::Rgb;
use crate::text;

const MAX_LINE: usize = 256;
const MAX_MESSAGE: usize = 240;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Form {
    Dialog,
    Fields,
    Table,
    List,
}

impl Form {
    const fn name(self) -> &'static str {
        match self {
            Self::Dialog => "dialog",
            Self::Fields => "fields",
            Self::Table => "table",
            Self::List => "list",
        }
    }

    /// Columns that the frame and its margins take.
    const fn frame(self) -> usize {
        match self {
            Self::Dialog => 6,
            Self::Fields | Self::Table | Self::List => 8,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Role {
    #[default]
    Plain,
    Heading,
    Selected,
}

impl Role {
    const fn name(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Heading => "heading",
            Self::Selected => "selected",
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Style {
    Role(Role),
    Colors(Option<Rgb>, Rgb),
}

/// One line of a window, built from left to right.
#[derive(Clone, Debug, Default)]
pub struct Line {
    text: String,
    columns: usize,
    role: Role,
    item: Option<usize>,
    parts: Vec<(usize, usize, Style)>,
}

impl Line {
    pub fn new(role: Role, text: &str) -> Self {
        let mut line = Self {
            role,
            ..Self::default()
        };
        line.push(text);
        line
    }

    pub fn plain(text: &str) -> Self {
        Self::new(Role::Plain, text)
    }

    /// A row of a list that a click selects.
    pub fn item(mut self, item: usize) -> Self {
        self.item = Some(item);
        self
    }

    pub fn push(&mut self, text: &str) {
        let text = text::screen(text, MAX_LINE - self.columns);
        self.columns += text.chars().count();
        self.text.push_str(&text);
    }

    fn styled(&mut self, text: &str, style: Style) {
        let start = self.columns;
        self.push(text);
        if self.columns > start {
            self.parts.push((start, self.columns, style));
        }
    }

    pub fn role(&mut self, text: &str, role: Role) {
        self.styled(text, Style::Role(role));
    }

    pub fn colors(&mut self, text: &str, front: Option<Rgb>, background: Rgb) {
        self.styled(text, Style::Colors(front, background));
    }
}

/// A window under construction. Lines go to rows of its body.
pub struct Window {
    form: Form,
    columns: u16,
    rows: u16,
    title: String,
    bottom: String,
    lines: Vec<Line>,
    /// The size of the body on the user's screen.
    pub width: usize,
    pub height: usize,
}

impl Window {
    pub fn title(mut self, title: &str) -> Self {
        title.clone_into(&mut self.title);
        self
    }

    pub fn bottom(mut self, bottom: &str) -> Self {
        bottom.clone_into(&mut self.bottom);
        self
    }

    /// Put `line` at `row`, unless the window is too low for it.
    pub fn put(&mut self, row: usize, line: Line) {
        if row >= self.height {
            return;
        }
        if self.lines.len() <= row {
            self.lines.resize_with(row + 1, Line::default);
        }
        self.lines[row] = line;
    }

    pub fn text(&mut self, row: usize, text: &str) {
        self.put(row, Line::plain(text));
    }
}

/// The rows of a list of `count` items that fit into `height` rows with the
/// item `selected` near the middle.
pub fn visible(height: usize, selected: usize, count: usize) -> std::ops::Range<usize> {
    let first = selected
        .saturating_sub(height / 2)
        .min(count.saturating_sub(height));
    first..(first + height).min(count)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PromptKind {
    Text,
    File,
    Store,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Prompt {
    pub id: u16,
    pub kind: PromptKind,
    pub columns: u16,
    pub title: String,
    pub label: String,
    pub value: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Keep,
    Hex,
    Code,
}

impl Mode {
    const fn name(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Hex => "hex",
            Self::Code => "code",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Close,
    Offset(u64, Mode),
    Address(u16, Mode),
    Mark(u64, u64),
    Bank(usize, u64),
}

/// The reply of one call.
pub struct Screen {
    out: String,
    /// The size of the user's screen.
    pub columns: u16,
    pub rows: u16,
}

impl Screen {
    pub const fn new(columns: u16, rows: u16) -> Self {
        Self {
            out: String::new(),
            columns,
            rows,
        }
    }

    /// The text columns of the body of a window that asks for `columns`.
    pub fn body_columns(&self, form: Form, columns: u16) -> usize {
        usize::from(columns.min(self.columns)).saturating_sub(form.frame())
    }

    pub fn window(&self, form: Form, columns: u16, rows: u16) -> Window {
        // The key bar is never covered. A frame takes two rows, and two more
        // for its margin unless the window is very low.
        let height = usize::from(rows.min(self.rows.saturating_sub(1)));
        Window {
            form,
            columns: columns.clamp(1, 256),
            rows: rows.clamp(1, 256),
            title: String::new(),
            bottom: String::new(),
            lines: Vec::new(),
            width: self.body_columns(form, columns),
            height: height.saturating_sub(if height >= 5 { 4 } else { 2 }),
        }
    }

    fn record(&mut self, text: std::fmt::Arguments<'_>) {
        let _ = self.out.write_fmt(text);
        self.out.push('\n');
    }

    pub fn show(&mut self, window: Window) {
        let title = text::screen(&window.title, MAX_LINE);
        let form = window.form.name();
        self.record(format_args!(
            "W {form} {} {} {title}",
            window.columns, window.rows
        ));
        if !window.bottom.is_empty() {
            let bottom = text::screen(&window.bottom, MAX_LINE);
            self.record(format_args!("B {bottom}"));
        }
        for line in window.lines {
            let role = line.role.name();
            match line.item {
                Some(item) => self.record(format_args!("R {item} {role} {}", line.text)),
                None => self.record(format_args!("T {role} {}", line.text)),
            }
            for (start, end, style) in line.parts {
                match style {
                    Style::Role(role) => {
                        self.record(format_args!("S {start} {end} {}", role.name()));
                    }
                    Style::Colors(front, background) => {
                        let hex =
                            |[red, green, blue]: Rgb| format!("{red:02X}{green:02X}{blue:02X}");
                        let front = front.map_or_else(|| "-".into(), hex);
                        let background = hex(background);
                        self.record(format_args!("C {start} {end} {front} {background}"));
                    }
                }
            }
        }
    }

    pub fn key(&mut self, slot: u8, label: &str, description: &str) {
        self.record(format_args!("K {slot} {label}|{description}"));
    }

    /// A function key that says why it does nothing now.
    pub fn gray_key(&mut self, slot: u8, label: &str, reason: &str) {
        self.record(format_args!("U {slot} {label}|{reason}"));
    }

    pub fn message(&mut self, message: &str) {
        let message = text::screen(message, MAX_MESSAGE);
        self.record(format_args!("M {message}"));
    }

    pub fn alert(&mut self, alert: &str) {
        let alert = text::screen(alert, MAX_MESSAGE);
        self.record(format_args!("X {alert}"));
    }

    pub fn notice(&mut self, notice: &str) {
        self.record(format_args!("N {notice}"));
    }

    pub fn prompt(&mut self, prompt: &Prompt) {
        let kind = match prompt.kind {
            PromptKind::Text => "text",
            PromptKind::File => "file",
            PromptKind::Store => "store",
        };
        self.record(format_args!(
            "I {} {kind} {} {}|{}|{}",
            prompt.id, prompt.columns, prompt.title, prompt.label, prompt.value
        ));
    }

    /// Bytes to write once the user has read the two `review` lines.
    pub fn edit(&mut self, changes: &[(u64, u8)], review: &[String; 2]) {
        for (offset, byte) in changes {
            self.record(format_args!("E {offset} {byte:02X}"));
        }
        for line in review {
            let line = text::screen(line, MAX_MESSAGE);
            self.record(format_args!("Q {line}"));
        }
    }

    pub fn action(&mut self, action: Action) {
        match action {
            Action::Close => self.record(format_args!("A close")),
            Action::Offset(offset, mode) => {
                self.record(format_args!("A offset {offset} {}", mode.name()));
            }
            Action::Address(address, mode) => {
                self.record(format_args!("A address {address} {}", mode.name()));
            }
            Action::Mark(offset, len) => self.record(format_args!("A mark {offset} {len}")),
            Action::Bank(slot, bank) => self.record(format_args!("A bank {slot} {bank}")),
        }
    }

    pub fn finish(self) -> String {
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_keeps_its_rows_parts_and_limits() {
        let mut screen = Screen::new(80, 25);
        let mut window = screen
            .window(Form::Table, 74, 7)
            .title(" Title ")
            .bottom(" Bottom ");
        assert_eq!((window.width, window.height), (66, 3));
        let mut line = Line::new(Role::Heading, "ab").item(4);
        line.role("[1]", Role::Selected);
        line.colors("  ", None, [1, 2, 255]);
        line.colors("\u{2580}", Some([0, 0, 0]), [16, 16, 16]);
        window.put(1, line);
        window.text(3, "below the window");
        screen.show(window);
        assert_eq!(
            screen.finish(),
            "W table 74 7  Title \nB  Bottom \nT plain \nR 4 heading ab[1]  \u{2580}\n\
             S 2 5 selected\nC 5 7 - 0102FF\nC 7 8 000000 101010\n"
        );
    }

    #[test]
    fn a_small_screen_leaves_a_small_body() {
        let screen = Screen::new(32, 13);
        let window = screen.window(Form::Dialog, 74, 19);
        assert_eq!((window.width, window.height), (26, 8));
        let screen = Screen::new(4, 3);
        let window = screen.window(Form::Table, 74, 17);
        assert_eq!((window.width, window.height), (0, 0));
    }

    #[test]
    fn a_list_shows_the_rows_around_the_selection() {
        assert_eq!(visible(4, 0, 10), 0..4);
        assert_eq!(visible(4, 5, 10), 3..7);
        assert_eq!(visible(4, 9, 10), 6..10);
        assert_eq!(visible(4, 1, 2), 0..2);
        assert_eq!(visible(0, 1, 2), 1..1);
    }
}
