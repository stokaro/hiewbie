use hiewbie_core::ByteSource;
use hiewbie_core::calculator::{CalculationError, MAX_EXPRESSION_BYTES};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::field::{Field, History, HistoryMenu, check_paste};
use super::help::{Help, HelpTopic};
use super::hex_view::pc_glyph;
use super::modal_keys::{self, Binding};
use super::render::{PANEL, dialog_surface, render_edit_field, row};
use super::{Dialog, Ui, escaped_text, is_control_char};
use crate::settings::cursor::CaretMode;

const FIELD: Style = Style::new().fg(Color::White).bg(Color::Cyan);
const UNSIGNED_GUIDE: &str = "                            .       |       .       .       .";

pub(super) struct Calculator {
    expression: Field<char>,
    history: History<String>,
    menu: Option<HistoryMenu>,
    error: Option<&'static str>,
    answer: Result<u64, CalculationError>,
    /// The last successful result, the value of `$`. An error keeps it.
    last: u64,
    checked_answer: bool,
    pub(super) help: Option<Help>,
}

impl Default for Calculator {
    fn default() -> Self {
        Self {
            expression: Field::default(),
            history: History::default(),
            menu: None,
            error: None,
            answer: Ok(0),
            last: 0,
            checked_answer: false,
            help: None,
        }
    }
}

const CALCULATOR_KEYS: &[Binding<()>] = &[Binding::help_key(())];

impl Calculator {
    pub(super) fn functions(&self) -> &'static [Binding<()>] {
        if self.has_caret() {
            CALCULATOR_KEYS
        } else {
            &[]
        }
    }

    pub(super) fn reopen(&mut self) {
        self.expression.reopen();
        self.error = None;
    }

    pub(super) fn take_history_from(&mut self, previous: &mut Self) {
        self.history = std::mem::take(&mut previous.history);
        self.last = previous.last;
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.expression.caret_mode()
    }

    pub(super) fn has_caret(&self) -> bool {
        self.help.is_none() && self.menu.is_none()
    }

    pub(super) fn last_result(&self) -> u64 {
        self.last
    }

    /// Show an answer. A successful one becomes the value of `$`.
    fn show(&mut self, answer: Result<u64, CalculationError>, expression: String, checked: bool) {
        if let Ok(value) = answer {
            self.last = value;
            if !expression.is_empty() {
                self.history.remember(expression);
            }
        }
        self.answer = answer;
        self.checked_answer = checked;
        self.error = None;
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        self.error = data
            .and_then(|text| {
                check_paste(text, MAX_EXPRESSION_BYTES)?;
                if !text.chars().all(calculator_character) {
                    return Err("Paste requires ASCII calculator input");
                }
                self.expression.put_text(text, MAX_EXPRESSION_BYTES)
            })
            .err();
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn calculator_key(&mut self, key: KeyEvent) {
        let calculator = &mut self.calculator;
        if let Some(help) = &mut calculator.help {
            if help.closes(key) {
                calculator.help = None;
            }
        } else if calculator.menu.is_some() {
            if let Some(value) = calculator.history.pick(&mut calculator.menu, key) {
                calculator.expression.set(value.chars().collect());
                calculator.error = None;
            }
        } else if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            return;
        } else {
            match (key.code, key.modifiers) {
                _ if is_control_char(key, 'e') => {
                    let expression = calculator.expression.text();
                    let answer = self.editor.calculate_checked(&expression, calculator.last);
                    calculator.show(answer, expression, true);
                }
                (KeyCode::Enter, KeyModifiers::NONE) => {
                    let expression = calculator.expression.text();
                    let answer = self.editor.calculate(&expression, calculator.last);
                    calculator.show(answer, expression, false);
                }
                _ if modal_keys::action(calculator.functions(), key).is_some() => {
                    calculator.help = Some(Help::new(HelpTopic::Calculator));
                }
                (KeyCode::PageDown, KeyModifiers::NONE) => {
                    calculator.menu = calculator.history.menu();
                }
                (KeyCode::Char(character), KeyModifiers::NONE | KeyModifiers::SHIFT)
                    if calculator_character(character) =>
                {
                    calculator.error = calculator
                        .expression
                        .type_char(character, MAX_EXPRESSION_BYTES)
                        .err();
                }
                _ if calculator.expression.edits(key) => calculator.error = None,
                _ => {}
            }
        }
        self.dialog = Some(Dialog::Calculator);
    }
}

pub(super) fn render_calculator(frame: &mut Frame<'_>, area: Rect, calculator: &Calculator) {
    // HIEW uses the lower middle row when the console has an even height.
    let centered = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(1),
    );
    let content = dialog_surface(
        frame,
        centered,
        76,
        9,
        Line::from(if calculator.checked_answer {
            " Calculator [checked i64] "
        } else {
            " Calculator "
        })
        .centered(),
        PANEL,
    )
    .inner(Margin::new(1, 0));
    if content.is_empty() {
        return;
    }

    let width = usize::from(content.width);
    let first = calculator.expression.caret().saturating_sub(width - 1);
    let expression = calculator.expression.text();
    let caret = calculator
        .has_caret()
        .then_some(calculator.expression.caret());
    render_edit_field(frame, row(content, 0), &expression, caret, FIELD, true);

    let lines = if let Some(error) = calculator.error {
        vec![Line::raw(error)]
    } else {
        match &calculator.answer {
            Ok(value) => result_lines(*value),
            Err(error) => error_lines(error, first, width),
        }
    };
    frame.render_widget(
        Paragraph::new(lines).style(PANEL),
        Rect::new(content.x, content.y + 1, content.width, content.height - 1),
    );
    if let Some(menu) = &calculator.menu {
        calculator.history.render(menu, frame, area, Clone::clone);
    }
}

fn calculator_character(character: char) -> bool {
    character == ' ' || character.is_ascii_graphic()
}

fn result_lines(value: u64) -> Vec<Line<'static>> {
    let bytes: String = value.to_be_bytes().into_iter().map(pc_glyph).collect();
    let unsigned = format!("Uns:{value}");
    vec![
        Line::raw(format!("Sig:{}", value as i64)),
        Line::raw(format!("{unsigned}{}", &UNSIGNED_GUIDE[unsigned.len()..])),
        Line::raw(format!("Bin:{value:064b}")),
        Line::raw(format!(
            "Hex:{:08X}`{:08X}     \"{bytes}\"",
            value >> 32,
            value as u32
        )),
    ]
}

fn error_lines(error: &CalculationError, first: usize, width: usize) -> Vec<Line<'static>> {
    let marker = error
        .expression_offset()
        .and_then(|offset| offset.checked_sub(first))
        .filter(|column| *column < width)
        .map_or_else(String::new, |column| format!("{}^", " ".repeat(column)));
    let description = match error {
        CalculationError::Syntax { .. } => "Syntax error".to_owned(),
        CalculationError::InvalidOperator { .. } => "Invalid operator".to_owned(),
        CalculationError::InvalidTag { .. } => "Invalid tag".to_owned(),
        CalculationError::InvalidByteOrder { .. } => "Use :le or :be on a value tag".to_owned(),
        CalculationError::MissingBracket { .. } => "No closing bracket".to_owned(),
        CalculationError::BigNumber { .. } => "Big number".to_owned(),
        CalculationError::ShortRead { .. } => "No value under cursor".to_owned(),
        _ => escaped_text(&error.to_string()),
    };
    vec![
        Line::raw(marker),
        Line::raw(format!("Error: {description}")),
    ]
}
