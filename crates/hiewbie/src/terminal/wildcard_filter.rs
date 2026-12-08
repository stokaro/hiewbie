use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use crate::terminal::field::{Field, History, HistoryMenu, check_paste};
use crate::terminal::render::{PANEL, dialog_surface_layout, render_edit_field};

const MAX_PATTERN: usize = 40;
const FIELD: Style = Style::new().fg(Color::White).bg(Color::Cyan);

pub(super) struct FilterInput {
    pattern: Field<char>,
    menu: Option<HistoryMenu>,
    error: Option<&'static str>,
}

impl FilterInput {
    pub(super) fn new(pattern: &str) -> Self {
        Self {
            pattern: Field::new(pattern.chars().collect()),
            menu: None,
            error: None,
        }
    }

    pub(super) fn replace_on_next_input(&mut self) {
        self.pattern.replace_on_next_input();
    }

    pub(super) fn finish(self) -> String {
        if self.pattern.values().is_empty() {
            "*".into()
        } else {
            self.pattern.text()
        }
    }

    pub(super) fn has_caret(&self) -> bool {
        self.menu.is_none()
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.has_caret().then_some(MAX_PATTERN)
    }

    pub(super) fn edit(&mut self, key: KeyEvent, history: &History<String>) {
        if self.menu.is_some() {
            if let Some(value) = history.pick(&mut self.menu, key) {
                self.pattern.set(value.chars().collect());
                self.error = None;
            }
            return;
        }
        match (key.code, key.modifiers) {
            (KeyCode::PageDown, KeyModifiers::NONE) => self.menu = history.menu(),
            (KeyCode::Char(character), KeyModifiers::NONE | KeyModifiers::SHIFT)
                if mask_character(character) =>
            {
                self.error = self.pattern.type_char(character, MAX_PATTERN).err();
            }
            _ if self.pattern.edits(key) => self.error = None,
            _ => {}
        }
    }

    pub(super) fn clipboard_key(&mut self, key: KeyEvent) -> bool {
        use crate::terminal::clipboard;

        let limit = self.paste_limit();
        let Some(result) = clipboard::request(key, limit, clipboard::read) else {
            return false;
        };
        self.paste(result.as_deref().map_err(|&error| error));
        true
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        self.error = data
            .and_then(|text| {
                check_paste(text, MAX_PATTERN)?;
                if !text.chars().all(mask_character) {
                    return Err("Paste requires an ASCII wildcard mask");
                }
                self.pattern.put_text(text, MAX_PATTERN)
            })
            .err();
    }

    pub(super) fn render(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        show_caret: bool,
        history: &History<String>,
    ) -> Rect {
        self.render_titled(frame, area, "Enter filter", show_caret, history)
    }

    pub(super) fn render_titled(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        title: &'static str,
        show_caret: bool,
        history: &History<String>,
    ) -> Rect {
        let center = Rect::new(
            area.x,
            area.y.saturating_add(1),
            area.width,
            area.height.saturating_sub(1),
        );
        let surface = dialog_surface_layout(
            frame,
            center,
            48,
            5 + u16::from(self.error.is_some()),
            Line::raw(title).centered(),
            PANEL,
        );
        let body = surface.content.inner(Margin::new(1, 0));
        if body.is_empty() {
            return surface.close;
        }
        let text = self.pattern.text();
        let caret = (show_caret && self.has_caret()).then_some(self.pattern.caret());
        let field = Rect::new(body.x, body.y, body.width, 1);
        render_edit_field(frame, field, &text, caret, FIELD, true);
        if let Some(error) = self.error {
            let row = Rect::new(body.x, body.y + 1, body.width, 1);
            if row.bottom() <= body.bottom() {
                frame.render_widget(Paragraph::new(error).style(PANEL), row);
            }
        }
        if let Some(menu) = &self.menu {
            history.render(menu, frame, area, Clone::clone);
        }
        surface.close
    }
}

fn mask_character(character: char) -> bool {
    character.is_ascii_graphic() || character == ' '
}

pub(super) fn matches(pattern: &str, name: &str) -> bool {
    let pattern = pattern.as_bytes();
    match_whole(
        name.chars(),
        pattern.len(),
        |index| pattern.get(index) == Some(&b'*'),
        |index, character| match pattern.get(index) {
            Some(b'?') => true,
            Some(byte) => char::from(*byte).eq_ignore_ascii_case(&character),
            None => false,
        },
    )
}

/// The PE resource list matches UTF-16 code units and accepts the legacy
/// character-set syntax as well as ordinary wildcards.
#[derive(Default)]
pub(super) struct ResourceMask {
    source: String,
    pattern: CompiledMask,
}

/// Files matches source characters, with case folding limited to ASCII.
pub(super) struct FilenameMask(CompiledMask);

#[derive(Default)]
struct CompiledMask {
    atoms: Option<Vec<Atom>>,
    negate: bool,
}

enum Atom {
    AnySequence,
    AnyUnit,
    Literal(u16),
    Set {
        ranges: Vec<(u16, u16)>,
        negate: bool,
    },
}

const STAR: u16 = b'*' as u16;
const QUESTION: u16 = b'?' as u16;
const OPEN_SET: u16 = b'{' as u16;
const CLOSE_SET: u16 = b'}' as u16;
const NEGATE: u16 = b'!' as u16;
const DASH: u16 = b'-' as u16;

impl ResourceMask {
    pub(super) fn new(source: String) -> Self {
        let pattern = CompiledMask::new(&source, fold_unit);
        Self { source, pattern }
    }

    pub(super) fn source(&self) -> &str {
        &self.source
    }

    pub(super) fn matches(&self, value: &str) -> bool {
        self.source.is_empty()
            || self
                .pattern
                .matches(value.encode_utf16().map(fold_unit).map(u32::from))
                .unwrap_or(false)
    }
}

impl FilenameMask {
    pub(super) fn new(source: &str) -> Self {
        Self(CompiledMask::new(source, fold_ascii_unit))
    }

    pub(super) fn matches(&self, name: &str) -> bool {
        self.0
            .matches(name.chars().map(|ch| u32::from(ch.to_ascii_uppercase())))
            // Files treats an invalid inner pattern as a miss, then applies
            // the leading exclusion of the complete mask.
            .unwrap_or(self.0.negate)
    }
}

impl CompiledMask {
    fn new(source: &str, fold: fn(u16) -> u16) -> Self {
        let (mask, negate) = source
            .strip_prefix('!')
            .map_or((source, false), |mask| (mask, true));
        Self {
            atoms: Self::parse(&mask.encode_utf16().collect::<Vec<_>>(), fold),
            negate,
        }
    }

    fn matches(&self, text: impl Iterator<Item = u32> + Clone) -> Option<bool> {
        let atoms = self.atoms.as_deref()?;
        let matched = match_whole(
            text,
            atoms.len(),
            |index| matches!(atoms.get(index), Some(Atom::AnySequence)),
            |index, unit| match atoms.get(index) {
                Some(Atom::AnyUnit) => true,
                Some(Atom::Literal(expected)) => unit == u32::from(*expected),
                Some(Atom::Set { ranges, negate }) => {
                    ranges
                        .iter()
                        .any(|&(first, last)| (u32::from(first)..=u32::from(last)).contains(&unit))
                        ^ negate
                }
                _ => false,
            },
        );
        Some(matched ^ self.negate)
    }

    fn parse(mut units: &[u16], fold: fn(u16) -> u16) -> Option<Vec<Atom>> {
        let mut pattern = Vec::new();
        while let Some((&unit, rest)) = units.split_first() {
            units = rest;
            let atom = match unit {
                STAR => Atom::AnySequence,
                QUESTION => Atom::AnyUnit,
                OPEN_SET => {
                    let close = units.iter().position(|&unit| unit == CLOSE_SET)?;
                    let (set, remaining) = units.split_at(close);
                    units = &remaining[1..];
                    parse_set(set, fold)?
                }
                _ => Atom::Literal(fold(unit)),
            };
            pattern.push(atom);
        }
        Some(pattern)
    }
}

fn parse_set(mut units: &[u16], fold: fn(u16) -> u16) -> Option<Atom> {
    let negate = units.first() == Some(&NEGATE);
    if negate {
        units = &units[1..];
    }
    if units.is_empty() {
        return None;
    }
    let mut ranges = Vec::new();
    while let Some((&first, remaining)) = units.split_first() {
        let first = fold(first);
        if let [DASH, last, rest @ ..] = remaining {
            let last = fold(*last);
            if first > last {
                return None;
            }
            ranges.push((first, last));
            units = rest;
        } else {
            ranges.push((first, first));
            units = remaining;
        }
    }
    Some(Atom::Set { ranges, negate })
}

fn fold_ascii_unit(unit: u16) -> u16 {
    u8::try_from(unit).map_or(unit, |byte| u16::from(byte.to_ascii_uppercase()))
}

fn fold_unit(unit: u16) -> u16 {
    // A one-unit fold preserves wildcard widths and leaves surrogate pairs
    // and expanding uppercase mappings intact.
    let Some(character) = char::from_u32(u32::from(unit)) else {
        return unit;
    };
    let mut upper = character.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(c), None) => u16::try_from(u32::from(c)).unwrap_or(unit),
        _ => unit,
    }
}

fn match_whole<I: Iterator + Clone>(
    mut text: I,
    pattern_len: usize,
    is_star: impl Fn(usize) -> bool,
    accepts: impl Fn(usize, I::Item) -> bool,
) -> bool {
    let mut index = 0;
    let mut star = None;
    while let Some(unit) = text.next() {
        while is_star(index) {
            index += 1;
            // Retry this unit from immediately after the last star if needed.
            star = Some((index, text.clone()));
        }
        if accepts(index, unit) {
            index += 1;
        } else if let Some((retry_index, retry)) = &mut star {
            index = *retry_index;
            text = retry.clone();
            retry.next();
        } else {
            return false;
        }
    }
    (index..pattern_len).all(is_star)
}
