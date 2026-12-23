//! Evaluates the rules of the magic database.
//!
//! The control flow follows `softmagic.c` of `file` 5.48, including its
//! corner cases, because the database relies on them. Work, nesting, output
//! and the bytes read are bounded; an exceeded bound stops the evaluation and
//! keeps the text found so far.

use super::der::{self, Element};
use super::format::{self, Argument};
use super::rules::{BINARY_TEST, Pointer};
use super::rules::{
    COMPACT_SPACE, Database, FULL_WORD, IGNORE_LOWER, IGNORE_UPPER, Kind, LINE_COUNT,
    OFFSET_AT_START, OPTIONAL_SPACE, Operator, Origin, RELATIVE, Relation, Rule, TEXT_TEST, TRIM,
    VALUE_BYTES, extend, is_space,
};

/// The rules see no more of a larger file, so sums of offsets stay in range.
const MAX_LENGTH: u64 = 1 << 62;
/// Rules evaluated plus one unit for every 64 bytes searched.
const MAX_WORK: usize = 4 * 1024 * 1024;
/// `use` rules inside each other.
const MAX_NAMES: usize = 150;
/// `indirect` rules in one file.
const MAX_INDIRECT: usize = 50;
/// Bytes that one regular expression examines.
const MAX_REGEX: u64 = 8192;
/// Bytes that a `search` rule without a range examines.
const MAX_SEARCH: usize = 1024 * 1024;
/// Bytes of the description.
const MAX_OUTPUT: usize = 4096;
/// Characters of one printed string, as in `file`.
const MAX_STRING: usize = 511;

/// Why an evaluation ended early.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Limit {
    /// The rules needed more work, nesting or text than the bound allows.
    Work,
    /// The file could not be read at a place that a rule needs.
    Read(String),
}

impl std::fmt::Display for Limit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Work => formatter.write_str("stopped at the work limit"),
            Self::Read(error) => write!(formatter, "read error: {error}"),
        }
    }
}

/// The bytes under examination.
pub(super) trait Input {
    fn len(&self) -> u64;

    /// The bytes at an offset, fewer when the input ends.
    fn read(&mut self, offset: u64, length: usize) -> Result<&[u8], Limit>;
}

impl Input for &[u8] {
    fn len(&self) -> u64 {
        <[u8]>::len(self) as u64
    }

    fn read(&mut self, offset: u64, length: usize) -> Result<&[u8], Limit> {
        let start =
            usize::try_from(offset).map_or(<[u8]>::len(self), |at| at.min(<[u8]>::len(self)));
        let end = start.saturating_add(length).min(<[u8]>::len(self));
        Ok(&self[start..end])
    }
}

/// What a run needs to know about the input.
#[derive(Clone, Copy, Debug)]
pub(super) struct Mode {
    /// Runs the rules for decoded text instead of those for binary files.
    pub(super) text_rules: bool,
    /// The input looks like text.
    pub(super) looks_like_text: bool,
    /// Selects the first text of `${x?program:library}`.
    pub(super) executable: bool,
}

/// A part of the input; offsets of rules count from its start.
#[derive(Clone, Copy)]
struct View {
    start: u64,
    length: u64,
}

impl View {
    /// Whether `size` bytes at `offset` are outside.
    fn lacks(self, offset: i64, size: usize) -> bool {
        u64::try_from(offset)
            .ok()
            .and_then(|offset| self.length.checked_sub(offset))
            .is_none_or(|rest| rest < size as u64)
    }
}

#[derive(Clone, Copy, Default)]
struct Level {
    /// The end of the last match, for `&` offsets below it.
    end: i64,
    matched: bool,
}

/// The place of the last `search`, `regex` or `der` rule.
#[derive(Clone, Copy, Default)]
struct Found {
    /// Start of the text that is printed.
    start: i64,
    /// Bytes from the start to the end of the searched part.
    available: u64,
    offset: i64,
    length: usize,
}

#[derive(Clone, Copy, Default)]
struct Outcome {
    printed: bool,
    found: bool,
}

#[derive(Clone, Copy)]
struct Scope {
    view: View,
    /// Added to the offsets of a `name` entry.
    base: i64,
    text_rules: bool,
    flipped: bool,
}

pub(super) struct Matcher<'a> {
    database: &'a Database,
    input: &'a mut dyn Input,
    mode: Mode,
    levels: Vec<Level>,
    /// Offset of the current rule in its view.
    offset: i64,
    /// Where an entry that counts from the end started.
    end_offset: i64,
    value: [u8; VALUE_BYTES],
    number: u64,
    float: f64,
    search: Option<Found>,
    output: Vec<u8>,
    printed_something: bool,
    need_separator: bool,
    first_line: bool,
    indirect: usize,
    names: usize,
    work: usize,
}

impl<'a> Matcher<'a> {
    pub(super) fn new(database: &'a Database, input: &'a mut dyn Input, mode: Mode) -> Self {
        Self {
            database,
            input,
            mode,
            levels: Vec::new(),
            offset: 0,
            end_offset: 0,
            value: [0; VALUE_BYTES],
            number: 0,
            float: 0.0,
            search: None,
            output: Vec::new(),
            printed_something: false,
            need_separator: false,
            first_line: true,
            indirect: 0,
            names: 0,
            work: 0,
        }
    }

    /// The description of the first matching entry, or an empty text.
    pub(super) fn run(mut self) -> (String, Option<Limit>) {
        let scope = Scope {
            view: View {
                start: 0,
                length: self.input.len().min(MAX_LENGTH),
            },
            base: 0,
            text_rules: self.mode.text_rules,
            flipped: false,
        };
        let limit = self.entries(scope).err();
        (one_line(&self.output), limit)
    }

    fn charge(&mut self, work: usize) -> Result<(), Limit> {
        self.work += work;
        if self.work > MAX_WORK || self.output.len() > MAX_OUTPUT {
            self.output.truncate(MAX_OUTPUT);
            Err(Limit::Work)
        } else {
            Ok(())
        }
    }

    fn entries(&mut self, scope: Scope) -> Result<bool, Limit> {
        let mut outcome = Outcome::default();
        let database = self.database;
        for rules in database.entries() {
            if self.entry(rules, scope, &mut outcome)? && outcome.found {
                break;
            }
        }
        Ok(outcome.printed)
    }

    fn enter(&mut self, level: usize) {
        if self.levels.len() <= level {
            self.levels.resize(level + 1, Level::default());
        }
        self.levels[level].matched = false;
    }

    /// Whether the pass and the look of the input exclude an entry.
    fn excluded(&self, rule: &Rule, scope: Scope) -> bool {
        if rule.kind == Kind::Name {
            return false;
        }
        let other = if self.mode.looks_like_text {
            BINARY_TEST
        } else {
            TEXT_TEST
        };
        let string = matches!(
            rule.kind,
            Kind::String
                | Kind::PascalString
                | Kind::Regex
                | Kind::Search
                | Kind::Indirect
                | Kind::Use
                | Kind::Octal
        );
        (string && rule.modifiers & (BINARY_TEST | TEXT_TEST) == other)
            || !(if scope.text_rules {
                rule.for_text
            } else {
                rule.for_binary
            })
    }

    /// Evaluates one entry. The result is `false` when its first rule did not
    /// match.
    fn entry(
        &mut self,
        rules: &'a [Rule],
        scope: Scope,
        outcome: &mut Outcome,
    ) -> Result<bool, Limit> {
        let rule = &rules[0];
        self.enter(0);
        if self.excluded(rule, scope) || !self.locate(rule, scope, 0) {
            return Ok(false);
        }
        let fetched = self.fetch(rule, scope, 0, outcome)?;
        let matched = if fetched {
            if rule.kind == Kind::Indirect {
                *outcome = Outcome {
                    printed: true,
                    found: true,
                };
            }
            self.check(rule, scope)?
        } else {
            rule.relation == Relation::NotEqual
        };
        if !matched {
            return Ok(false);
        }
        if !rule.description.is_empty() {
            *outcome = Outcome {
                printed: true,
                found: true,
            };
            self.need_separator = true;
            self.printed_something = true;
            self.separate();
            self.print(rule, scope)?;
        }
        let Some(end) = self.end(rule, scope)? else {
            return Ok(false);
        };
        self.levels[0].end = end;

        let mut level = 1;
        self.enter(level);
        for rule in &rules[1..] {
            if level < rule.level {
                continue;
            }
            level = rule.level;
            if !self.locate(rule, scope, level) {
                return Ok(false);
            }
            if rule.relative {
                self.offset += self.levels[level - 1].end;
            }
            let fetched = self.fetch(rule, scope, level, outcome)?;
            if !fetched && rule.relation != Relation::NotEqual {
                continue;
            }
            if fetched && rule.kind == Kind::Indirect {
                *outcome = Outcome {
                    printed: true,
                    found: true,
                };
            }
            if fetched && !self.check(rule, scope)? {
                continue;
            }
            if rule.kind == Kind::Clear {
                self.levels[level].matched = false;
            } else if self.levels[level].matched {
                if rule.kind == Kind::Default {
                    continue;
                }
            } else {
                self.levels[level].matched = true;
            }
            if !rule.description.is_empty() {
                *outcome = Outcome {
                    printed: true,
                    found: true,
                };
                if !self.printed_something {
                    self.printed_something = true;
                    self.separate();
                }
                if self.need_separator && !rule.no_space {
                    self.output.push(b' ');
                }
                self.print(rule, scope)?;
                self.need_separator = true;
            }
            // Without a valid end the rules below are skipped.
            if let Some(end) = self.end(rule, scope)? {
                self.levels[level].end = end;
                level += 1;
            }
            self.enter(level);
        }
        if self.printed_something {
            self.first_line = false;
        }
        Ok(true)
    }

    /// Sets the offset of a rule before its pointer is followed.
    fn locate(&mut self, rule: &Rule, scope: Scope, level: usize) -> bool {
        let from_parent = rule.relative || rule.pointer.is_some_and(|pointer| pointer.relative);
        match rule.origin {
            Origin::End if level == 0 || !from_parent => {
                let Some(offset) = i64::try_from(scope.view.length)
                    .ok()
                    .and_then(|length| length.checked_sub(rule.offset))
                    .filter(|&offset| offset >= 0 && scope.base == 0)
                else {
                    return false;
                };
                self.offset = offset;
                self.end_offset = offset;
            }
            Origin::Start if level > 0 => self.offset = self.end_offset + rule.offset,
            origin => {
                self.offset = if origin == Origin::End {
                    -rule.offset
                } else {
                    rule.offset
                };
                self.end_offset = 0;
            }
        }
        true
    }

    /// Loads the value that a rule tests. The result is `false` when the file
    /// has no such value.
    fn fetch(
        &mut self,
        rule: &'a Rule,
        scope: Scope,
        level: usize,
        outcome: &mut Outcome,
    ) -> Result<bool, Limit> {
        self.charge(1)?;
        if self.names >= MAX_NAMES || self.indirect >= MAX_INDIRECT {
            return Err(Limit::Work);
        }
        let mut offset = self.offset;
        if let Some(pointer) = rule.pointer {
            self.copy(offset + scope.base, VALUE_BYTES, scope.view)?;
            let Some(target) = self.follow(&pointer, scope, level)? else {
                return Ok(false);
            };
            offset = target;
            self.load(rule, offset, scope.view)?;
            self.offset = offset;
        } else {
            self.load(rule, offset + scope.base, scope.view)?;
        }
        let needed = match rule.kind {
            Kind::Byte
            | Kind::Short
            | Kind::BeShort
            | Kind::LeShort
            | Kind::Long
            | Kind::BeLong
            | Kind::LeLong
            | Kind::MeLong
            | Kind::Date
            | Kind::BeDate
            | Kind::LeDate
            | Kind::MeDate
            | Kind::LocalDate
            | Kind::BeLocalDate
            | Kind::LeLocalDate
            | Kind::MeLocalDate
            | Kind::Float
            | Kind::BeFloat
            | Kind::LeFloat
            | Kind::Double
            | Kind::BeDouble
            | Kind::LeDouble
            | Kind::Guid
            | Kind::BeGuid
            | Kind::LeGuid => rule.kind.size(),
            Kind::String | Kind::PascalString | Kind::Search | Kind::Octal => {
                Some(rule.value_length())
            }
            Kind::Regex | Kind::Indirect | Kind::Use => Some(0),
            // The remaining kinds read zeros after the end.
            _ => None,
        };
        if needed.is_some_and(|size| scope.view.lacks(offset, size)) {
            return Ok(false);
        }
        match rule.kind {
            Kind::Indirect => self.start_again(rule, scope, offset),
            Kind::Use => self.call(rule, scope, offset, outcome),
            Kind::Name => {
                self.output.extend(rule.description.bytes());
                Ok(true)
            }
            _ => Ok(self.convert(rule, scope.flipped)),
        }
    }

    /// Copies bytes into the value and fills the rest with zeros.
    fn copy(&mut self, offset: i64, size: usize, view: View) -> Result<(), Limit> {
        self.value = [0; VALUE_BYTES];
        if view.lacks(offset, 1) {
            return Ok(());
        }
        let bytes = read(self.input, view, offset, size.min(VALUE_BYTES))?;
        self.value[..bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    /// Reads what the kind of a rule needs at its final offset.
    fn load(&mut self, rule: &Rule, offset: i64, view: View) -> Result<(), Limit> {
        let rest = u64::try_from(offset)
            .ok()
            .and_then(|offset| view.length.checked_sub(offset));
        match rule.kind {
            Kind::Search | Kind::Der => {
                let start = if rest.is_some() {
                    offset
                } else {
                    i64::try_from(view.length).unwrap_or(i64::MAX)
                };
                self.search = Some(Found {
                    start,
                    available: rest.unwrap_or(0),
                    offset: start,
                    length: 0,
                });
                Ok(())
            }
            Kind::Regex => {
                self.search = match rest {
                    None => None,
                    Some(rest) => Some(Found {
                        start: offset,
                        available: self.regex_range(rule, offset, rest, view)?,
                        offset,
                        length: 0,
                    }),
                };
                Ok(())
            }
            Kind::BeString16 | Kind::LeString16 => {
                self.value = [0; VALUE_BYTES];
                if view.lacks(offset, 1) {
                    return Ok(());
                }
                let bytes = read(self.input, view, offset, 2 * VALUE_BYTES)?;
                for (target, pair) in self.value[..VALUE_BYTES - 1]
                    .iter_mut()
                    .zip(bytes.chunks(2))
                {
                    let (high, low) = match (pair, rule.kind) {
                        (&[first, second], Kind::BeString16) => (first, second),
                        (&[first, second], _) => (second, first),
                        (&[first], Kind::LeString16) => (0, first),
                        _ => break,
                    };
                    *target = if low == 0 && high != 0 { b' ' } else { low };
                }
                Ok(())
            }
            Kind::Offset => {
                self.number = u64::try_from(offset).unwrap_or(0);
                Ok(())
            }
            Kind::String | Kind::PascalString if (1..VALUE_BYTES).contains(&rule.range) => {
                self.copy(offset, rule.range, view)
            }
            _ => self.copy(offset, VALUE_BYTES, view),
        }
    }

    /// The number of bytes that a regular expression examines.
    fn regex_range(
        &mut self,
        rule: &Rule,
        offset: i64,
        rest: u64,
        view: View,
    ) -> Result<u64, Limit> {
        let mut lines = 0;
        let mut length = rule.range as u64;
        if rule.modifiers & LINE_COUNT != 0 {
            lines = rule.range;
            length = length.saturating_mul(80);
        }
        if length == 0 || length > rest {
            length = rest;
        }
        length = length.min(MAX_REGEX);
        if lines == 0 {
            return Ok(length);
        }
        let bytes = read(
            self.input,
            view,
            offset,
            usize::try_from(length).unwrap_or(0),
        )?;
        let position = |from: usize, wanted: u8| {
            bytes[from.min(bytes.len())..]
                .iter()
                .position(|&byte| byte == wanted)
                .map(|at| from + at)
        };
        let (mut at, mut last) = (0, bytes.len());
        while lines > 0 && at < bytes.len() {
            let Some(mut end) = position(at, b'\n').or_else(|| position(at, b'\r')) else {
                break;
            };
            if end + 1 < bytes.len() && bytes[end..].starts_with(b"\r\n") {
                end += 1;
            }
            if end + 1 < bytes.len() && bytes[end] == b'\n' {
                end += 1;
            }
            last = end;
            at = end + 1;
            lines -= 1;
        }
        Ok(if lines > 0 { length } else { last as u64 })
    }

    /// Reads the offset that a pointer names. The value holds the bytes at
    /// the place of the pointer.
    fn follow(
        &mut self,
        pointer: &Pointer,
        scope: Scope,
        level: usize,
    ) -> Result<Option<i64>, Limit> {
        let kind = if scope.flipped {
            pointer.kind.flipped()
        } else {
            pointer.kind
        };
        let size = match kind {
            Kind::BeDouble | Kind::LeDouble => return Ok(None),
            Kind::Octal => 0,
            _ => kind.size().unwrap_or(0),
        };
        let signed = |value: u64| extend(value, size.max(1), !pointer.signed).cast_signed();
        let octal = |value: &[u8; VALUE_BYTES]| {
            let digits: String = value
                .iter()
                .skip_while(|byte| is_space(**byte))
                .take_while(|byte| matches!(byte, b'0'..=b'7'))
                .map(|&byte| char::from(byte))
                .collect();
            i64::from_str_radix(&digits, 8).unwrap_or(0)
        };
        let mut operand = i64::from(pointer.operand);
        if pointer.operand_indirect {
            let place = self.offset + operand;
            if scope.view.lacks(place, size) {
                return Ok(None);
            }
            operand = if kind == Kind::Octal {
                octal(&self.value)
            } else {
                let bytes = read(self.input, scope.view, place, size)?;
                let mut value = [0; VALUE_BYTES];
                value[..bytes.len()].copy_from_slice(bytes);
                signed(integer(kind, &value))
            };
        }
        if scope.view.lacks(self.offset, size) {
            return Ok(None);
        }
        let value = match kind {
            Kind::Octal => octal(&self.value),
            Kind::BeId3 | Kind::LeId3 => signed(synchsafe(integer(kind, &self.value))),
            _ => signed(integer(kind, &self.value)),
        };
        let Some(mut target) = calculate(value, pointer.operator, operand) else {
            return Ok(None);
        };
        if pointer.inverse {
            target = !target;
        }
        if target >= i64::from(u32::MAX) {
            return Ok(None);
        }
        if pointer.relative {
            target += self.levels[level.saturating_sub(1)].end;
            if target == 0 {
                return Ok(None);
            }
        }
        Ok(Some(target))
    }

    /// `indirect`: all entries again, on the part from the offset on.
    fn start_again(&mut self, rule: &Rule, scope: Scope, offset: i64) -> Result<bool, Limit> {
        let offset = if rule.modifiers & RELATIVE == 0 {
            offset
        } else {
            offset + scope.base
        };
        if offset == 0 || scope.view.lacks(offset, 0) {
            return Ok(false);
        }
        let part = offset.unsigned_abs();
        self.indirect += 1;
        let output = std::mem::take(&mut self.output);
        let saved = std::mem::take(&mut self.offset);
        let result = self.entries(Scope {
            view: View {
                start: scope.view.start + part,
                length: scope.view.length - part,
            },
            base: 0,
            text_rules: false,
            flipped: false,
        });
        self.offset = saved;
        let found = std::mem::replace(&mut self.output, output);
        let printed = *result.as_ref().unwrap_or(&!found.is_empty());
        if printed {
            let argument = Argument::Integer {
                value: part,
                size: 4,
            };
            format::print(rule.description, argument, &mut self.output);
            self.output.extend(found);
        }
        result
    }

    /// `use`: the rules of a named entry.
    fn call(
        &mut self,
        rule: &Rule,
        scope: Scope,
        offset: i64,
        outcome: &mut Outcome,
    ) -> Result<bool, Limit> {
        let (name, flipped) = match &*rule.string {
            [b'^', name @ ..] => (name, !scope.flipped),
            name => (name, scope.flipped),
        };
        let database = self.database;
        let Some(rules) = database.named(name) else {
            return Ok(false);
        };
        let levels = std::mem::take(&mut self.levels);
        let separator = self.need_separator;
        let end_offset = self.end_offset;
        if rule.no_space {
            self.need_separator = false;
        }
        let mut inner = Outcome {
            printed: outcome.printed,
            found: false,
        };
        self.names += 1;
        let result = self.entry(
            rules,
            Scope {
                base: offset + scope.base,
                flipped,
                ..scope
            },
            &mut inner,
        );
        self.names -= 1;
        self.number = u64::from(inner.found);
        outcome.printed = inner.printed;
        outcome.found |= inner.found;
        self.levels = levels;
        if !inner.printed {
            self.need_separator = separator;
        }
        self.offset = offset;
        self.end_offset = end_offset;
        result?;
        Ok(inner.printed || outcome.found)
    }

    /// Turns the bytes of the value into the number or text of the kind.
    fn convert(&mut self, rule: &Rule, flipped: bool) -> bool {
        let kind = if flipped {
            rule.kind.flipped()
        } else {
            rule.kind
        };
        match rule.kind {
            Kind::BeId3 | Kind::LeId3 => false,
            Kind::String | Kind::BeString16 | Kind::LeString16 | Kind::Octal => {
                self.value[VALUE_BYTES - 1] = 0;
                true
            }
            Kind::PascalString => {
                let size = rule.length_size();
                let length = rule.pascal_length(&self.value).min(VALUE_BYTES - size);
                self.value.copy_within(size..size + length, 0);
                self.value[length] = 0;
                true
            }
            Kind::Float | Kind::BeFloat | Kind::LeFloat => {
                let bits = integer(kind, &self.value) as u32;
                self.float = f64::from(f32::from_bits(bits));
                self.scale(rule)
            }
            Kind::Double | Kind::BeDouble | Kind::LeDouble => {
                self.float = f64::from_bits(integer(kind, &self.value));
                self.scale(rule)
            }
            Kind::Guid | Kind::BeGuid | Kind::LeGuid => true,
            _ => {
                let Some(size) = kind.size() else {
                    return true;
                };
                if kind != Kind::Offset {
                    self.number = integer(kind, &self.value);
                }
                let masked = masked(self.number, size, rule);
                self.number = masked.unwrap_or(0);
                masked.is_some()
            }
        }
    }

    fn scale(&mut self, rule: &Rule) -> bool {
        if let Some((operator, operand)) = rule.mask.operation
            && operand != 0
        {
            let operand = operand as f64;
            match operator {
                Operator::Add => self.float += operand,
                Operator::Subtract => self.float -= operand,
                Operator::Multiply => self.float *= operand,
                Operator::Divide => self.float /= operand,
                _ => {}
            }
        }
        true
    }

    /// Compares the loaded value with that of the rule.
    fn check(&mut self, rule: &Rule, scope: Scope) -> Result<bool, Limit> {
        let (value, wanted) = match rule.kind {
            Kind::Float
            | Kind::BeFloat
            | Kind::LeFloat
            | Kind::Double
            | Kind::BeDouble
            | Kind::LeDouble => {
                return Ok(match rule.relation {
                    Relation::Any => true,
                    Relation::NotEqual => self.float != rule.float,
                    Relation::Equal => self.float == rule.float,
                    Relation::Greater => self.float > rule.float,
                    Relation::Less => self.float < rule.float,
                    Relation::AllBits | Relation::NotAllBits => false,
                });
            }
            Kind::Default | Kind::Clear => (0, 0),
            Kind::String | Kind::PascalString | Kind::Octal => {
                (compare(rule, rule.modifiers, &self.value, VALUE_BYTES), 0)
            }
            Kind::BeString16 | Kind::LeString16 => (compare(rule, 0, &self.value, VALUE_BYTES), 0),
            Kind::Search => (i64::from(!self.find(rule, scope.view)?), 0),
            Kind::Regex => (i64::from(!self.find_pattern(rule, scope.view)?), 0),
            Kind::Use => return Ok(self.number != 0),
            Kind::Name | Kind::Indirect => return Ok(true),
            Kind::Der => return self.check_der(rule, scope.view),
            Kind::Guid | Kind::BeGuid | Kind::LeGuid => {
                (i64::from(self.value[..16] != rule.guid), 0)
            }
            kind => {
                let size = kind.size().unwrap_or(8);
                (
                    extend(self.number, size, rule.unsigned).cast_signed(),
                    rule.number.cast_signed(),
                )
            }
        };
        let (bits, wanted_bits) = (value.cast_unsigned(), wanted.cast_unsigned());
        Ok(match rule.relation {
            Relation::Any => true,
            Relation::NotEqual => value != wanted,
            Relation::Equal => value == wanted,
            Relation::Greater if rule.unsigned => bits > wanted_bits,
            Relation::Greater => value > wanted,
            Relation::Less if rule.unsigned => bits < wanted_bits,
            Relation::Less => value < wanted,
            Relation::AllBits => bits & wanted_bits == wanted_bits,
            Relation::NotAllBits => bits & wanted_bits != wanted_bits,
        })
    }

    fn find(&mut self, rule: &Rule, view: View) -> Result<bool, Limit> {
        let Some(found) = self.search else {
            return Ok(false);
        };
        let length = rule.string.len();
        // Without modifiers `file` tries one more place.
        let plain = rule.modifiers == 0 && length > 0;
        let places = match rule.range {
            0 => MAX_SEARCH,
            range => range.saturating_add(usize::from(plain)).min(MAX_SEARCH),
        };
        let available = usize::try_from(found.available).unwrap_or(usize::MAX);
        // Compacted white space can take more bytes than the value has.
        let spaces = rule.modifiers & (COMPACT_SPACE | OPTIONAL_SPACE) != 0;
        let window = places
            .saturating_add(length)
            .saturating_add(if spaces { VALUE_BYTES } else { 0 })
            .min(available);
        self.charge(window / 64)?;
        let bytes = read(self.input, view, found.start, window)?;
        let Some(last) = bytes.len().checked_sub(length) else {
            return Ok(false);
        };
        let places = places.min(last + 1);
        let at = if plain {
            bytes[..places + length - 1]
                .windows(length)
                .position(|window| window == &*rule.string)
        } else {
            (0..places)
                .find(|&at| compare(rule, rule.modifiers, &bytes[at..], bytes.len() - at) == 0)
        };
        let Some(at) = at else {
            return Ok(false);
        };
        self.search = Some(Found {
            offset: found.offset + at as i64,
            length: available.saturating_sub(at),
            ..found
        });
        Ok(true)
    }

    fn find_pattern(&mut self, rule: &Rule, view: View) -> Result<bool, Limit> {
        let Some(found) = self.search else {
            return Ok(false);
        };
        let length = usize::try_from(found.available).unwrap_or(0);
        self.charge(1 + length / 8)?;
        let bytes = read(self.input, view, found.start, length)?;
        // `file` replaces the last byte by the end of a C string.
        let bytes = &bytes[..bytes.len().saturating_sub(1)];
        let text = until_zero(bytes);
        let Some(range) = rule.pattern().and_then(|pattern| pattern.find(text)) else {
            return Ok(false);
        };
        let at = range.start as i64;
        self.search = Some(Found {
            start: found.start + at,
            offset: found.offset + at,
            length: range.len(),
            ..found
        });
        Ok(true)
    }

    fn element(&mut self, view: View) -> Result<Option<(Element, Found)>, Limit> {
        let Some(found) = self.search else {
            return Ok(None);
        };
        let bytes = read(self.input, view, found.start, der::HEADER)?;
        Ok(Element::read(bytes, found.available).map(|element| (element, found)))
    }

    fn check_der(&mut self, rule: &Rule, view: View) -> Result<bool, Limit> {
        let Some((element, found)) = self.element(view)? else {
            return Ok(false);
        };
        let start = found.start + element.header as i64;
        let value = read(self.input, view, start, element.sample())?;
        let Some(text) = element.matches(&rule.string, value) else {
            return Ok(false);
        };
        self.value = [0; VALUE_BYTES];
        let length = text.len().min(VALUE_BYTES - 1);
        self.value[..length].copy_from_slice(&text.as_bytes()[..length]);
        Ok(true)
    }

    /// The end of a match, from which `&` offsets below it count. `None`
    /// when it is outside the file.
    fn end(&mut self, rule: &Rule, scope: Scope) -> Result<Option<i64>, Limit> {
        let size = |size: usize| i64::try_from(size).unwrap_or(i64::MAX);
        let at_start = rule.modifiers & OFFSET_AT_START != 0;
        let end = match rule.kind {
            Kind::String
            | Kind::PascalString
            | Kind::BeString16
            | Kind::LeString16
            | Kind::Octal => {
                if matches!(rule.relation, Relation::Equal | Relation::NotEqual) {
                    self.offset + size(rule.value_length())
                } else {
                    self.cut_line(rule);
                    let length = until_zero(&self.value).len();
                    let prefix = if rule.kind == Kind::PascalString {
                        rule.length_size()
                    } else {
                        0
                    };
                    self.offset + size(length + prefix)
                }
            }
            Kind::Regex | Kind::Search => {
                let found = self.search.unwrap_or_default();
                let length = match rule.kind {
                    _ if at_start => 0,
                    Kind::Regex => found.length,
                    _ => rule.string.len(),
                };
                found.offset + size(length) - scope.base
            }
            Kind::Clear | Kind::Default | Kind::Indirect | Kind::Offset | Kind::Use => self.offset,
            Kind::Der => {
                let Some((element, _)) = self.element(scope.view)? else {
                    return Ok(None);
                };
                let start = self.offset + rule.offset + size(element.header);
                if rule.level > 0 {
                    let Some(end) = i64::try_from(element.length)
                        .ok()
                        .and_then(|length| start.checked_add(length))
                        .filter(|&end| !scope.view.lacks(end, 0))
                    else {
                        return Ok(None);
                    };
                    self.levels[rule.level - 1].end = end;
                }
                start
            }
            Kind::Name
            | Kind::WindowsDate
            | Kind::LeWindowsDate
            | Kind::BeWindowsDate
            | Kind::BeId3
            | Kind::LeId3 => 0,
            kind => self.offset + size(kind.size().unwrap_or(0)),
        };
        Ok((!scope.view.lacks(end, 0)).then_some(end))
    }

    /// A string without a value ends at the end of its line.
    fn cut_line(&mut self, rule: &Rule) {
        if rule.value_byte(0) == 0
            && let Some(end) = self
                .value
                .iter()
                .position(|byte| matches!(byte, b'\r' | b'\n' | 0))
        {
            self.value[end] = 0;
        }
    }

    /// Starts a new part of the description after an earlier one.
    fn separate(&mut self) {
        if !self.first_line {
            self.output.extend(b"\n- ");
        }
    }

    /// Prints the description of a rule with its value.
    fn print(&mut self, rule: &Rule, scope: Scope) -> Result<(), Limit> {
        self.charge(1)?;
        let description = expand(rule.description, self.mode.executable);
        let description = &*description;
        let text = match rule.kind {
            Kind::Default | Kind::Clear => {
                self.output.extend(rule.description.bytes());
                return Ok(());
            }
            Kind::Indirect | Kind::Use | Kind::Name => return Ok(()),
            Kind::String | Kind::PascalString | Kind::BeString16 | Kind::LeString16 => {
                if matches!(rule.relation, Relation::Equal | Relation::NotEqual) {
                    printable(&rule.string)
                } else {
                    self.cut_line(rule);
                    let text = until_zero(&self.value);
                    printable(if rule.modifiers & TRIM == 0 {
                        text
                    } else {
                        text.trim_ascii()
                    })
                }
            }
            Kind::Octal => {
                let text = std::str::from_utf8(&rule.string).unwrap_or_default();
                u64::from_str_radix(text, 8).unwrap_or(0).to_string()
            }
            Kind::Search | Kind::Regex => {
                let Some(found) = self.search else {
                    return Ok(());
                };
                let length = found.length.min(4 * MAX_STRING);
                let bytes = read(self.input, scope.view, found.start, length)?;
                let text = until_zero(bytes);
                printable(if rule.modifiers & TRIM == 0 {
                    text
                } else {
                    text.trim_ascii()
                })
            }
            Kind::Der => printable(until_zero(&self.value)),
            Kind::Date
            | Kind::BeDate
            | Kind::LeDate
            | Kind::MeDate
            | Kind::LocalDate
            | Kind::BeLocalDate
            | Kind::LeLocalDate
            | Kind::MeLocalDate
            | Kind::QuadDate
            | Kind::BeQuadDate
            | Kind::LeQuadDate
            | Kind::QuadLocalDate
            | Kind::BeQuadLocalDate
            | Kind::LeQuadLocalDate => format::date(self.number.cast_signed()),
            Kind::WindowsDate | Kind::BeWindowsDate | Kind::LeWindowsDate => {
                format::windows_date(self.number)
            }
            Kind::DosDate | Kind::BeDosDate | Kind::LeDosDate => {
                format::dos_date(self.number as u16)
            }
            Kind::DosTime | Kind::BeDosTime | Kind::LeDosTime => {
                format::dos_time(self.number as u16)
            }
            Kind::Guid | Kind::LeGuid | Kind::BeGuid => {
                let mut bytes = [0; 16];
                bytes.copy_from_slice(&self.value[..16]);
                format::guid(&bytes, rule.kind == Kind::BeGuid)
            }
            Kind::Float
            | Kind::BeFloat
            | Kind::LeFloat
            | Kind::Double
            | Kind::BeDouble
            | Kind::LeDouble => {
                if !format::wants_text(description) {
                    format::print(description, Argument::Float(self.float), &mut self.output);
                    return Ok(());
                }
                let mut text = Vec::new();
                format::print("%g", Argument::Float(self.float), &mut text);
                printable(&text)
            }
            kind => {
                let size = kind.size().unwrap_or(8);
                let value = extend(self.number, size, rule.unsigned);
                if !format::wants_text(description) {
                    let argument = Argument::Integer { value, size };
                    format::print(description, argument, &mut self.output);
                    return Ok(());
                }
                if rule.unsigned {
                    value.to_string()
                } else {
                    value.cast_signed().to_string()
                }
            }
        };
        format::print(description, Argument::Text(&text), &mut self.output);
        Ok(())
    }
}

fn read(input: &mut dyn Input, view: View, offset: i64, length: usize) -> Result<&[u8], Limit> {
    let Some(offset) = u64::try_from(offset)
        .ok()
        .filter(|&offset| offset <= view.length)
    else {
        return Ok(&[]);
    };
    let rest = usize::try_from(view.length - offset).unwrap_or(usize::MAX);
    input.read(view.start + offset, length.min(rest))
}

fn until_zero(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|&byte| byte == 0);
    &bytes[..end.unwrap_or(bytes.len())]
}

/// Text with control characters and bytes above ASCII as octal escapes.
pub(super) fn printable(bytes: &[u8]) -> String {
    let mut text = String::new();
    for &byte in until_zero(bytes) {
        if text.len() >= MAX_STRING {
            break;
        }
        if matches!(byte, b' '..=b'~') {
            text.push(char::from(byte));
        } else if text.len() + 4 > MAX_STRING {
            break;
        } else {
            text.push_str(&format!("\\{byte:03o}"));
        }
    }
    text
}

/// The output of the rules on one line. `file` puts parts on lines of their
/// own, which start with a hyphen.
fn one_line(output: &[u8]) -> String {
    let mut text = String::new();
    for mut part in output.split(|&byte| byte == b'\n') {
        if text.ends_with([':', '[']) {
            part = part.strip_prefix(b"- ").unwrap_or(part);
        }
        if !text.is_empty() && !text.ends_with('[') && !part.is_empty() {
            text.push(' ');
        }
        for &byte in part {
            if matches!(byte, b' '..=b'~') {
                text.push(char::from(byte));
            } else {
                text.push_str(&format!("\\{byte:03o}"));
            }
        }
    }
    let end = text.trim_end().trim_end_matches(" -").trim_end().len();
    text.truncate(end);
    text
}

/// Replaces `${x?program:library}`.
fn expand(description: &str, executable: bool) -> std::borrow::Cow<'_, str> {
    let Some((before, rest)) = description.split_once("${x?") else {
        return description.into();
    };
    let Some(((yes, no), after)) = rest
        .split_once('}')
        .and_then(|(choice, after)| Some((choice.split_once(':')?, after)))
    else {
        return description.into();
    };
    format!("{before}{}{after}", if executable { yes } else { no }).into()
}

/// The number at the start of the value in the byte order of the kind. The
/// kinds without an order are little-endian.
fn integer(kind: Kind, value: &[u8; VALUE_BYTES]) -> u64 {
    let [a, b, c, d, e, f, g, h, ..] = *value;
    match kind {
        Kind::BeShort | Kind::BeDosDate | Kind::BeDosTime => u16::from_be_bytes([a, b]).into(),
        Kind::BeLong | Kind::BeDate | Kind::BeLocalDate | Kind::BeFloat | Kind::BeId3 => {
            u32::from_be_bytes([a, b, c, d]).into()
        }
        Kind::BeQuad
        | Kind::BeQuadDate
        | Kind::BeQuadLocalDate
        | Kind::BeWindowsDate
        | Kind::BeDouble => u64::from_be_bytes([a, b, c, d, e, f, g, h]),
        Kind::MeLong | Kind::MeDate | Kind::MeLocalDate => u32::from_be_bytes([b, a, d, c]).into(),
        kind => {
            let number = u64::from_le_bytes([a, b, c, d, e, f, g, h]);
            extend(number, 8, true)
                & match kind.size() {
                    Some(size @ 1..8) => (1 << (8 * size)) - 1,
                    _ => u64::MAX,
                }
        }
    }
}

/// ID3 sizes have seven bits in every byte.
const fn synchsafe(value: u64) -> u64 {
    value & 0x7f | value >> 1 & 0x3f80 | value >> 2 & 0x1f_c000 | value >> 3 & 0xfe0_0000
}

/// The arithmetic of an indirect offset.
fn calculate(value: i64, operator: Operator, operand: i64) -> Option<i64> {
    let valid = i64::from(i32::MIN) + 1..i64::from(u32::MAX);
    if !valid.contains(&value) || !valid.contains(&operand) {
        return None;
    }
    if operand == 0 {
        return Some(value);
    }
    match operator {
        Operator::And => Some(value & operand),
        Operator::Or => Some(value | operand),
        Operator::Xor => Some(value ^ operand),
        Operator::Add => Some(value + operand),
        Operator::Subtract => Some(value - operand),
        Operator::Multiply => value.checked_mul(operand),
        Operator::Divide => Some(value / operand),
        Operator::Modulo => Some(value % operand),
    }
}

/// Applies the mask of a rule. `None` for a division that has no result.
fn masked(value: u64, size: usize, rule: &Rule) -> Option<u64> {
    let mut value = value;
    if let Some((operator, operand)) = rule.mask.operation
        && operand != 0
    {
        let signed = |value| extend(value, size, false).cast_signed();
        let divide = |unsigned: fn(u64, u64) -> Option<u64>,
                      by_sign: fn(i64, i64) -> Option<i64>| {
            if rule.unsigned {
                let bits = u64::MAX >> (64 - 8 * size);
                unsigned(value, operand & bits)
            } else {
                by_sign(signed(value), signed(operand)).map(i64::cast_unsigned)
            }
        };
        value = match operator {
            Operator::And => value & operand,
            Operator::Or => value | operand,
            Operator::Xor => value ^ operand,
            Operator::Add => value.wrapping_add(operand),
            Operator::Subtract => value.wrapping_sub(operand),
            Operator::Multiply => value.wrapping_mul(operand),
            Operator::Divide => divide(u64::checked_div, i64::checked_div)?,
            Operator::Modulo => divide(u64::checked_rem, i64::checked_rem)?,
        };
    }
    if rule.mask.inverse {
        value = !value;
    }
    Some(value & (u64::MAX >> (64 - 8 * size)))
}

/// Compares the string of a rule with bytes of the file. The result has the
/// sign of the first difference, like `strncmp` with swapped arguments.
fn compare(rule: &Rule, modifiers: u32, bytes: &[u8], available: usize) -> i64 {
    let length = rule.value_length();
    let spaces = modifiers & (COMPACT_SPACE | OPTIONAL_SPACE) != 0;
    let end = if spaces { available } else { length };
    let byte = |at: usize| bytes.get(at).copied().unwrap_or(0);
    let mut at = 0;
    let mut index = 0;
    for _ in 0..length {
        if at >= end {
            return 1;
        }
        let wanted = rule.value_byte(index);
        index += 1;
        let next = byte(at);
        if modifiers & COMPACT_SPACE != 0 && is_space(wanted) {
            if !is_space(next) {
                return 1;
            }
            at += 1;
            if !is_space(rule.value_byte(index)) {
                while at < end && is_space(byte(at)) {
                    at += 1;
                }
            }
            continue;
        }
        if modifiers & OPTIONAL_SPACE != 0 && is_space(wanted) {
            while at < end && is_space(byte(at)) {
                at += 1;
            }
            continue;
        }
        let next = if modifiers & IGNORE_LOWER != 0 && wanted.is_ascii_lowercase() {
            next.to_ascii_lowercase()
        } else if modifiers & IGNORE_UPPER != 0 && wanted.is_ascii_uppercase() {
            next.to_ascii_uppercase()
        } else {
            next
        };
        if next != wanted {
            return i64::from(next) - i64::from(wanted);
        }
        at += 1;
    }
    let after = byte(at);
    i64::from(modifiers & FULL_WORD != 0 && after != 0 && !is_space(after))
}
