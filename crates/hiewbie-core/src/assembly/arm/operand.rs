//! Operands of A32 and Thumb encodings.
//!
//! A form lists its operands in the order of the source. Letters after the
//! kind name the fields that take the value:
//!
//! - `Rd` is a core register, `Rdn` one that fills two fields, `Rd+1` the
//!   register after field `d`, `Rn!` one with writeback, and `Rn!w` one with
//!   optional writeback in field `w`. `Nn` is a register other than PC, for
//!   encodings whose PC means another instruction.
//! - `Rm~hi` is a register with an optional shift, the kind in `h` and the
//!   amount in `i`. See [`Fit::shift`] for the other shifts.
//! - `Sd`, `Dd`, `Qd` are extension registers, and `Vd` a D or Q register that
//!   sets field `q`. `Cd` and `Pp` are coprocessor names.
//! - `#i` is an immediate, `+i` an offset with its sign in `u`, and `+?i` one
//!   that may be missing. `*4` scales the field. A name after a colon selects
//!   an encoding, see [`Fit::immediate`].
//! - `@i` is an address that is encoded relative to PC.
//! - `[...]` and `{...}` hold a memory operand and a register list.
//! - `=sp` is a fixed word and `%psr` a name from a table.

use super::{ArmSite, AssemblyError, expression, target};
use crate::assembly::Addresses;
use crate::instructions::BARRIER_OPTIONS;

mod simd;

pub(super) const UNFIT: AssemblyError =
    AssemblyError::UnsupportedForm("No encoding takes these operands");
const RANGE: AssemblyError = AssemblyError::OutOfRange("The value does not fit its field");
const ALIGNMENT: AssemblyError =
    AssemblyError::OutOfRange("The value is not a multiple of its unit");

/// The fields of one encoding.
pub(super) struct Fields {
    bits: &'static str,
    values: [Option<u32>; 26],
}

impl Fields {
    pub(super) const fn new(bits: &'static str) -> Self {
        Self {
            bits,
            values: [None; 26],
        }
    }

    fn width(&self, letter: char) -> usize {
        self.bits.chars().filter(|bit| *bit == letter).count()
    }

    pub(super) fn set(&mut self, letter: char, value: u32) -> Result<(), AssemblyError> {
        if u64::from(value) >> self.width(letter) != 0 {
            return Err(RANGE);
        }
        let field = &mut self.values[usize::from(letter as u8 - b'a')];
        if field.is_some_and(|previous| previous != value) {
            return Err(AssemblyError::UnsupportedForm(
                "Two operands of this instruction must be equal",
            ));
        }
        *field = Some(value);
        Ok(())
    }

    fn get(&self, letter: char) -> u32 {
        self.values[usize::from(letter as u8 - b'a')].unwrap_or(0)
    }

    /// The word and its length in bytes.
    pub(super) fn word(&self) -> (u32, usize) {
        let mut remaining = [0; 26];
        let bits = || self.bits.bytes().filter(|bit| *bit != b' ');
        for bit in bits().filter(u8::is_ascii_lowercase) {
            remaining[usize::from(bit - b'a')] += 1;
        }
        let word = bits().fold(0, |word, bit| {
            let value = match bit {
                b'0' | b'1' => u32::from(bit - b'0'),
                letter => {
                    let field = &mut remaining[usize::from(letter - b'a')];
                    *field -= 1;
                    self.get(letter.into()) >> *field & 1
                }
            };
            word << 1 | value
        });
        (word, bits().count() / 8)
    }
}

/// Split at commas outside brackets and braces.
pub(super) fn split(source: &str) -> Result<Vec<&str>, AssemblyError> {
    let source = source.trim();
    if source.is_empty() {
        return Ok(Vec::new());
    }
    let mut operands = Vec::new();
    let mut open = Vec::new();
    let mut start = 0;
    for (index, byte) in source.bytes().enumerate() {
        match byte {
            b'[' => open.push(b']'),
            b'{' => open.push(b'}'),
            b']' | b'}' if open.pop() != Some(byte) => {
                return Err(AssemblyError::Syntax("Unbalanced operand brackets"));
            }
            b',' if open.is_empty() => {
                operands.push(source[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    operands.push(source[start..].trim());
    if !open.is_empty() || operands.iter().any(|operand| operand.is_empty()) {
        return Err(AssemblyError::Syntax("Invalid ARM operand list"));
    }
    Ok(operands)
}

/// Match the operands of a form. An error carries how many operands fit.
pub(super) fn fit<F: Addresses>(
    specification: &'static str,
    operands: &[&str],
    fields: Fields,
    site: ArmSite,
    resolve: &mut F,
) -> Result<Fields, (usize, AssemblyError)> {
    let mut fit = Fit {
        fields,
        site,
        resolve,
    };
    let mut progress = 0;
    fit.operands(specification, operands, &mut progress)
        .map_err(|error| (progress, error))?;
    Ok(fit.fields)
}

struct Fit<'a, F> {
    fields: Fields,
    site: ArmSite,
    resolve: &'a mut F,
}

type Outcome = Result<(), AssemblyError>;

impl<F: Addresses> Fit<'_, F> {
    fn set(&mut self, letter: char, value: u32) -> Outcome {
        self.fields.set(letter, value)
    }

    fn get(&self, letter: char) -> u32 {
        self.fields.get(letter)
    }

    fn width(&self, letter: char) -> usize {
        self.fields.width(letter)
    }

    fn operands(
        &mut self,
        specification: &'static str,
        operands: &[&str],
        progress: &mut usize,
    ) -> Outcome {
        let mut operands = operands.iter().copied().peekable();
        for item in split(specification)? {
            // `split` borrows from a static string.
            let Some(source) = operands.peek().copied() else {
                if item[1..].starts_with('?') {
                    if self.width('u') != 0 {
                        self.set('u', 1)?;
                    }
                    continue;
                }
                return Err(AssemblyError::Syntax("An operand is missing"));
            };
            operands.next();
            let next = operands.peek().copied();
            if self.operand(item, source, next)? {
                operands.next();
            }
            *progress += 1;
        }
        if operands.next().is_some() {
            return Err(AssemblyError::Syntax("Too many operands"));
        }
        Ok(())
    }

    /// Match one operand. Returns whether it also took the next one.
    fn operand(
        &mut self,
        item: &'static str,
        source: &str,
        next: Option<&str>,
    ) -> Result<bool, AssemblyError> {
        let (kind, rest) = item.split_at(1);
        match kind {
            "R" => return self.core_register(rest, source, next),
            "N" if core_register(source) == Some(15) => return Err(UNFIT),
            "N" => return self.core_register(rest, source, next),
            "+" if rest.starts_with('R') => {
                let (positive, source) = sign(source);
                self.set('u', positive.into())?;
                return self.core_register(&rest[1..], source, next);
            }
            "+" => self.offset(rest.trim_start_matches('?'), source)?,
            "#" => self.immediate(rest.trim_start_matches('?'), source)?,
            "@" => self.relative(rest, source)?,
            "=" => {
                if !source.eq_ignore_ascii_case(rest) {
                    return Err(UNFIT);
                }
            }
            "%" => self.named(rest, source)?,
            "P" | "C" => {
                let prefix = kind.to_ascii_lowercase();
                self.set(letter(rest), numbered(source, &prefix, 15)?)?;
            }
            "[" => {
                let (inner, writeback) = match (item.strip_suffix("]!"), source.strip_suffix('!')) {
                    (Some(item), Some(source)) => ((item, source.trim_end()), true),
                    (None, None) => ((item.trim_end_matches(']'), source), false),
                    _ => return Err(UNFIT),
                };
                debug_assert_eq!(writeback, item.ends_with('!'));
                let source = inner
                    .1
                    .strip_prefix('[')
                    .and_then(|source| source.strip_suffix(']'))
                    .ok_or(UNFIT)?;
                let source = split(source)?;
                self.operands(&inner.0[1..], &source, &mut 0)?;
            }
            "{" => self.list(rest, source)?,
            "<" => return self.structure_address(rest, source, next),
            _ => return self.extension_register(item, source),
        }
        Ok(false)
    }

    fn core_register(
        &mut self,
        fields: &'static str,
        source: &str,
        next: Option<&str>,
    ) -> Result<bool, AssemblyError> {
        let (fields, shift) = match fields.split_once('~') {
            Some((fields, shift)) => (fields, Some(shift)),
            None => (fields, None),
        };
        let (fields, source) = if let Some(fields) = fields.strip_suffix("!w") {
            let source_register = source.strip_suffix('!');
            self.set('w', source_register.is_some().into())?;
            (fields, source_register.unwrap_or(source))
        } else if let Some(fields) = fields.strip_suffix('!') {
            (fields, source.strip_suffix('!').ok_or(UNFIT)?)
        } else {
            (fields, source)
        };
        let register = core_register(source.trim()).ok_or(UNFIT)?;
        if let Some(first) = fields.strip_suffix("+1") {
            if register != self.get(letter(first)) + 1 {
                return Err(AssemblyError::UnsupportedForm(
                    "The second register must follow the first",
                ));
            }
        } else {
            for field in fields.chars() {
                self.set(field, register)?;
            }
        }
        match shift {
            Some(shift) => self.shift(shift, next),
            None => Ok(false),
        }
    }

    /// The shift after a register: `hi` for any constant shift, `h~Rs` for a
    /// shift by a register, `lsl:i` and `asr:i` for one kind, `sat:hi` for
    /// saturation, `ror8:i` for a rotation by bytes, and `lsl1` for `lsl #1`.
    fn shift(&mut self, item: &'static str, next: Option<&str>) -> Result<bool, AssemblyError> {
        const KINDS: [&str; 5] = ["lsl", "lsr", "asr", "ror", "rrx"];
        let parsed = next.and_then(|source| {
            let kind = source.get(..3)?.to_ascii_lowercase();
            let kind = KINDS.iter().position(|name| *name == kind)?;
            Some((kind as u32, source[3..].trim()))
        });
        if let Some(register) = item.strip_prefix("h~R") {
            let (kind, source) = parsed.filter(|(kind, _)| *kind != 4).ok_or(UNFIT)?;
            self.set('h', kind)?;
            self.set(letter(register), core_register(source).ok_or(UNFIT)?)?;
            return Ok(true);
        }
        let Some((kind, source)) = parsed else {
            return match item {
                "asr:i" | "lsl1" => Err(UNFIT),
                _ => Ok(false),
            };
        };
        if kind == 4 {
            if item != "hi" || !source.is_empty() {
                return Err(UNFIT);
            }
            self.set('h', 3)?;
            self.set('i', 0)?;
            return Ok(true);
        }
        let amount = self.number(source)?;
        let amount = u32::try_from(amount).map_err(|_| RANGE)?;
        let whole_word = match kind {
            0 => amount < 32,
            1 | 2 => (1..=32).contains(&amount),
            _ => (1..32).contains(&amount),
        };
        if !whole_word && item != "ror8:i" {
            return Err(RANGE);
        }
        match (item, kind) {
            ("hi", _) => {
                self.set('h', kind)?;
                self.set('i', amount % 32)?;
            }
            ("lsl:i", 0) | ("asr:i", 2) => self.set('i', amount % 32)?,
            ("sat:hi", 0 | 2) => {
                // T32 uses `asr #0` for the 16-bit saturation.
                if self.site.thumb && amount == 32 {
                    return Err(RANGE);
                }
                self.set('h', kind >> 1)?;
                self.set('i', amount % 32)?;
            }
            ("ror8:i", 3) if amount.is_multiple_of(8) => self.set('i', amount / 8)?,
            ("lsl1", 0) if amount == 1 => {}
            _ => return Err(UNFIT),
        }
        Ok(true)
    }

    fn number(&mut self, source: &str) -> Result<i128, AssemblyError> {
        expression(number_text(source)?, self.resolve)
    }

    /// `i`, `i*4`, `i-1`, or `i:name` with an encoding:
    ///
    /// - `a32` and `t32` are the modified immediates. A `-` after them encodes
    ///   the negated and a `~` the inverted value.
    /// - `32` counts from 1 to 32 with 32 as zero, `nz` excludes zero, and
    ///   `neg` takes a negative number.
    /// - `movw` is the split 16-bit constant of T32.
    /// - `=8` is a constant without a field.
    /// - `msb` is a width that becomes the last bit after field `l`.
    fn immediate(&mut self, item: &'static str, source: &str) -> Outcome {
        if let Some(constant) = item.strip_prefix('=') {
            let zero = constant == "0" && source.trim_start_matches('#') == "0.0";
            return if zero || constant.parse() == Ok(self.number(source)?) {
                Ok(())
            } else {
                Err(UNFIT)
            };
        }
        let field = letter(&item[..1]);
        let encoding = &item[1..];
        if let Some(encoding) = encoding.strip_prefix(':')
            && self.simd_immediate(encoding, source)?
        {
            return Ok(());
        }
        let value = self.number(source)?;
        let word = |value: i128| -> Result<u32, AssemblyError> {
            u32::try_from(value)
                .or_else(|_| i32::try_from(value).map(|value| value as u32))
                .map_err(|_| RANGE)
        };
        let field_value = match encoding {
            "" if value == 0 && minus(source) => return Err(RANGE),
            "" => value,
            "-1" => value - 1,
            ":a32" => a32_immediate(word(value)?)?.into(),
            ":a32-" if value != 0 => a32_immediate(word(-value)?)?.into(),
            ":a32~" => a32_immediate(!word(value)?)?.into(),
            ":t32" => t32_immediate(word(value)?)?.into(),
            ":t32-" if value != 0 => t32_immediate(word(-value)?)?.into(),
            ":t32~" => t32_immediate(!word(value)?)?.into(),
            ":32" if (1..=32).contains(&value) => value % 32,
            ":nz" if value != 0 => value,
            ":neg" if value < 0 || value == 0 && minus(source) => -value,
            ":movw" if (0..=0xffff).contains(&value) => {
                (value >> 11 & 1) << 15 | value >> 12 << 11 | value & 0x7ff
            }
            ":msb" if (1..=32).contains(&value) => value + i128::from(self.get('l')) - 1,
            _ if encoding.starts_with('*') => scaled(value, encoding)?,
            _ => return Err(RANGE),
        };
        self.set(field, u32::try_from(field_value).map_err(|_| RANGE)?)
    }

    /// An offset with its sign in field `u`.
    fn offset(&mut self, item: &'static str, source: &str) -> Outcome {
        let value = self.number(source)?;
        let positive = value > 0 || value == 0 && !minus(source);
        self.set('u', positive.into())?;
        let value = scaled(value.abs(), &item[1..])?;
        self.set(letter(&item[..1]), u32::try_from(value).map_err(|_| RANGE)?)
    }

    /// An address relative to PC. The name after the colon gives the form:
    ///
    /// - `pc` is a signed offset, `lit` an offset from the aligned PC with
    ///   its sign in `u`, `lit+` one without a sign, and `adr` the same for
    ///   an address that is not a load.
    /// - `a32+` and `a32-` are modified immediates to add or subtract.
    /// - `blx` is the A32 exchange with the halfword bit in `h`.
    /// - `t3`, `t4` and `tx` are the wide Thumb branches with the sign in `j`
    ///   and the bits J1 and J2 in `k` and `l`.
    fn relative(&mut self, item: &'static str, source: &str) -> Outcome {
        let (item, form) = item.split_once(':').ok_or(UNFIT)?;
        let field = letter(&item[..1]);
        // Decode shows the address of a literal in brackets.
        let source = matches!(form, "lit" | "lit+")
            .then_some(source)
            .and_then(|source| source.strip_prefix('[')?.strip_suffix(']'))
            .map_or(source, str::trim);
        let target = target(number_text(source)?, self.resolve)?;
        if !(0..=i128::from(u32::MAX)).contains(&target) {
            return Err(AssemblyError::OutOfRange(
                "The target is outside the 32-bit address space",
            ));
        }
        let pc = self.site.pc();
        let aligned = pc & !3;
        let base = if matches!(form, "pc" | "t3" | "t4") {
            pc
        } else {
            aligned
        };
        let offset = i128::from((target - base) as i32);
        match form {
            "lit" | "lit+" | "adr" => {
                if form == "lit" {
                    self.set('u', (offset >= 0).into())?;
                } else if offset < 0 {
                    return Err(RANGE);
                }
                let value = scaled(offset.abs(), &item[1..])?;
                self.set(field, u32::try_from(value).map_err(|_| RANGE)?)
            }
            "adr-" if offset < 0 => self.set(field, u32::try_from(-offset).map_err(|_| RANGE)?),
            "a32+" => self.set(field, a32_immediate(offset as i32 as u32)?),
            "a32-" if offset != 0 => self.set(field, a32_immediate((-offset) as i32 as u32)?),
            "blx" => {
                self.set('h', (offset >> 1 & 1) as u32)?;
                self.signed(field, scaled(offset & !2, "*4")?)
            }
            "pc" => {
                let value = scaled(offset, &item[1..])?;
                self.signed(field, value)
            }
            "cbz" => self.set(
                field,
                u32::try_from(scaled(offset, "*2")?).map_err(|_| RANGE)?,
            ),
            "t3" | "t4" | "tx" => {
                let value = scaled(offset, if form == "tx" { "*4" } else { "*2" })?;
                let low = self.width(field);
                let limit = 1_i128 << (low + 2);
                if !(-limit..limit).contains(&value) {
                    return Err(RANGE);
                }
                let sign = u32::from(value < 0);
                let bit = |index: usize| (value >> index & 1) as u32;
                self.set('j', sign)?;
                self.set(field, (value & ((1 << low) - 1)) as u32)?;
                let (first, second) = if form == "t3" {
                    (bit(low), bit(low + 1))
                } else {
                    (1 ^ bit(low + 1) ^ sign, 1 ^ bit(low) ^ sign)
                };
                self.set('k', first)?;
                self.set('l', second)
            }
            _ => Err(RANGE),
        }
    }

    fn signed(&mut self, field: char, value: i128) -> Outcome {
        let width = self.width(field);
        let half = 1_i128 << (width - 1);
        if !(-half..half).contains(&value) {
            return Err(RANGE);
        }
        self.set(field, (value & ((1 << width) - 1)) as u32)
    }

    fn named(&mut self, item: &'static str, source: &str) -> Outcome {
        let name = source.to_ascii_lowercase();
        let position = |names: &[&str]| {
            names
                .iter()
                .position(|candidate| *candidate == name)
                .map(|index| index as u32)
                .ok_or(UNFIT)
        };
        match item {
            "endian" => {
                let order = position(&["le", "be"])?;
                self.set('i', order)
            }
            "condition" => {
                let condition = match name.as_str() {
                    "cs" => 2,
                    "cc" => 3,
                    _ => position(&super::CONDITIONS)?,
                };
                self.set('c', condition)
            }
            "interrupts" => {
                let mask = name.chars().try_fold(0, |mask, flag| {
                    let bit = 4 >> "aif".find(flag)?;
                    (mask & bit == 0).then_some(mask | bit)
                });
                self.set('a', mask.filter(|mask| *mask != 0).ok_or(UNFIT)?)
            }
            "barrier" => {
                let option = BARRIER_OPTIONS
                    .iter()
                    .position(|candidate| *candidate == Some(name.as_str()));
                let option = match option {
                    Some(option) => option as i128,
                    None => self.number(source)?,
                };
                self.set('i', u32::try_from(option).map_err(|_| RANGE)?)
            }
            "psr" => {
                let saved = position(&["cpsr", "spsr"])
                    .or_else(|_| (name == "apsr").then_some(0).ok_or(UNFIT))?;
                self.set('r', saved)
            }
            "fpreg" => {
                let register = position(&[
                    "fpsid", "fpscr", "-", "-", "-", "mvfr2", "mvfr1", "mvfr0", "fpexc", "fpinst",
                    "fpinst2",
                ])?;
                self.set('r', register)
            }
            "psr_mask" => {
                let (register, suffix) = name.split_once('_').unwrap_or((&name, ""));
                let mask = match (register, suffix) {
                    ("apsr", "nzcvq") => 8,
                    ("apsr", "g") => 4,
                    ("apsr", "nzcvqg") => 12,
                    ("cpsr" | "spsr", fields) => fields
                        .chars()
                        .try_fold(0, |mask, field| {
                            let bit = 1 << "cxsf".find(field)?;
                            (mask & bit == 0).then_some(mask | bit)
                        })
                        .ok_or(UNFIT)?,
                    _ => return Err(UNFIT),
                };
                self.set('r', (register == "spsr").into())?;
                self.set('k', mask)
            }
            "bank" => {
                let (saved, selector) = banked_selector(&name).ok_or(UNFIT)?;
                self.set('r', saved.into())?;
                self.set('k', selector & 15)?;
                self.set('b', selector >> 4)
            }
            _ => Err(UNFIT),
        }
    }

    /// `l}` is a list of core registers with one bit each, `Rd}` one register,
    /// `i}` the option of a coprocessor transfer. The rest is in [`simd`].
    fn list(&mut self, item: &'static str, source: &str) -> Outcome {
        let (item, source) = match (item.strip_suffix('^'), source.strip_suffix('^')) {
            (Some(item), Some(source)) => (item, source),
            (None, None) => (item, source),
            _ => return Err(UNFIT),
        };
        let inner = source
            .strip_prefix('{')
            .and_then(|source| source.strip_suffix('}'))
            .ok_or(UNFIT)?;
        match item {
            "l}" | "l+n}" | "l-n}" => {
                let mask = register_list(inner)?;
                // A 16-bit LDM writes the base back if the list lacks it.
                let has_base = mask >> self.get('n') & 1 != 0;
                if item == "l+n}" && !has_base || item == "l-n}" && has_base && self.get('o') == 1 {
                    return Err(UNFIT);
                }
                // A 16-bit Thumb list names R0 to R7 and one more register.
                let extra = self.width('e');
                if extra != 0 {
                    let other = if self.get('o') == 0 { 14 } else { 15 };
                    self.set('e', mask >> other & 1)?;
                    return self.set('l', mask & !(1 << other));
                }
                self.set('l', mask)
            }
            "Rd}" => self.set('d', core_register(inner.trim()).ok_or(UNFIT)?),
            "i}" => {
                let value = self.number(inner)?;
                self.set('i', u32::try_from(value).map_err(|_| RANGE)?)
            }
            _ => self.extension_list(item, inner),
        }
    }
}

fn letter(text: &str) -> char {
    text.chars().next().unwrap_or('a')
}

/// Divide by the scale of a field, `*4` or nothing.
fn scaled(value: i128, scale: &str) -> Result<i128, AssemblyError> {
    let scale = scale
        .strip_prefix('*')
        .and_then(|scale| scale.parse().ok())
        .unwrap_or(1);
    if value % scale != 0 {
        return Err(ALIGNMENT);
    }
    Ok(value / scale)
}

/// Whether the source has a minus sign. Decode shows an offset that subtracts
/// zero as `-0x0`.
fn minus(source: &str) -> bool {
    let source = source.strip_prefix('#').unwrap_or(source);
    source.trim_start().starts_with('-')
}

fn sign(source: &str) -> (bool, &str) {
    match source.strip_prefix('-') {
        Some(rest) => (false, rest.trim_start()),
        None => (
            true,
            source.strip_prefix('+').unwrap_or(source).trim_start(),
        ),
    }
}

fn core_register(source: &str) -> Option<u32> {
    let name = source.to_ascii_lowercase();
    Some(match name.as_str() {
        "sb" => 9,
        "sl" => 10,
        "fp" => 11,
        "ip" => 12,
        "sp" => 13,
        "lr" => 14,
        "pc" => 15,
        _ => numbered(&name, "r", 15).ok()?,
    })
}

/// A register name such as `c7`.
fn numbered(source: &str, prefix: &str, last: u32) -> Result<u32, AssemblyError> {
    source
        .get(..prefix.len())
        .filter(|start| start.eq_ignore_ascii_case(prefix))
        .map(|_| &source[prefix.len()..])
        .filter(|digits| {
            digits.bytes().all(|digit| digit.is_ascii_digit())
                && (digits.len() == 1 || !digits.starts_with('0'))
        })
        .and_then(|digits| digits.parse().ok())
        .filter(|number| *number <= last)
        .ok_or(UNFIT)
}

/// The text of a number, which can have a `#`.
fn number_text(source: &str) -> Result<&str, AssemblyError> {
    let source = source.strip_prefix('#').unwrap_or(source).trim();
    if is_operand_name(source) || source.starts_with(['[', '{']) {
        return Err(UNFIT);
    }
    Ok(source)
}

fn is_operand_name(source: &str) -> bool {
    core_register(source).is_some()
        || numbered(source, "s", 31).is_ok()
        || numbered(source, "q", 15).is_ok()
        // `d0` to `d31` and `c0` to `c15` are also hexadecimal numbers. The
        // forms with an immediate and with such a register do not overlap.
        || numbered(source, "p", 15).is_ok()
}

/// The selector of a banked register, with whether it is a saved status.
fn banked_selector(name: &str) -> Option<(bool, u32)> {
    let (register, mode) = name.split_once('_')?;
    let bank = match mode {
        "usr" => 0,
        "fiq" => 14,
        "irq" => 16,
        "svc" => 18,
        "abt" => 20,
        "und" => 22,
        "mon" => 28,
        "hyp" => 30,
        _ => return None,
    };
    if register == "spsr" {
        return (bank != 0).then_some((true, bank));
    }
    let number = core_register(register);
    let selector = match (mode, number) {
        ("usr", Some(number @ 8..=14)) => number - 8,
        ("fiq", Some(number @ 8..=14)) => number,
        ("usr" | "fiq", _) => return None,
        ("hyp", None) if register == "elr" => bank,
        ("hyp", Some(14)) => return None,
        (_, Some(number @ 13..=14)) => bank + 14 - number,
        _ => return None,
    };
    Some((false, selector))
}

fn register_list(source: &str) -> Result<u32, AssemblyError> {
    let mut mask = 0;
    for item in source.split(',') {
        let (first, last) = item.split_once('-').unwrap_or((item, item));
        let first = core_register(first.trim()).ok_or(UNFIT)?;
        let last = core_register(last.trim()).ok_or(UNFIT)?;
        for register in first..=last {
            if mask >> register & 1 != 0 {
                return Err(AssemblyError::Syntax("A register is listed twice"));
            }
            mask |= 1 << register;
        }
        if last < first {
            return Err(AssemblyError::Syntax("A register range is reversed"));
        }
    }
    Ok(mask)
}

/// The A32 modified immediate of a value with the smallest rotation.
fn a32_immediate(value: u32) -> Result<u32, AssemblyError> {
    (0..16)
        .find_map(|rotation| {
            let byte = value.rotate_left(rotation * 2);
            (byte < 256).then_some(rotation << 8 | byte)
        })
        .ok_or(RANGE)
}

/// The T32 modified immediate of a value.
fn t32_immediate(value: u32) -> Result<u32, AssemblyError> {
    let low = value & 0xff;
    let high = value >> 8 & 0xff;
    if value == low {
        return Ok(low);
    }
    for (pattern, code, byte) in [
        (low * 0x0001_0001, 1, low),
        (high * 0x0100_0100, 2, high),
        (low * 0x0101_0101, 3, low),
    ] {
        if value == pattern {
            return Ok(code << 8 | byte);
        }
    }
    (8..32)
        .find_map(|rotation| {
            let byte = value.rotate_left(rotation);
            (128..256)
                .contains(&byte)
                .then_some(rotation << 7 | byte & 0x7f)
        })
        .ok_or(RANGE)
}
