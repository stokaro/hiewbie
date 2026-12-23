//! Extension registers, their lists and the constants of the SIMD encodings.

use super::{
    AssemblyError, Fit, Outcome, RANGE, UNFIT, VirtualAddress, core_register, letter, numbered,
    split,
};
use crate::assembly::aarch64::float::modified_immediate;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Lane<'a> {
    None,
    All,
    One(&'a str),
}

/// A register such as `d3` or `d3[1]` with its kind.
fn extension(source: &str) -> Option<(char, u32, Lane<'_>)> {
    let (name, lane) = match source.split_once('[') {
        Some((name, lane)) => {
            let lane = lane.strip_suffix(']')?.trim();
            let lane = if lane.is_empty() {
                Lane::All
            } else {
                Lane::One(lane)
            };
            (name.trim_end(), lane)
        }
        None => (source, Lane::None),
    };
    let kind = letter(name).to_ascii_uppercase();
    let last = match kind {
        'S' | 'D' => 31,
        'Q' => 15,
        _ => return None,
    };
    Some((kind, numbered(name, &name[..1], last).ok()?, lane))
}

/// The registers of a list with their kind, distance and lane.
fn registers(source: &str) -> Result<(char, Vec<u32>, u32, Lane<'_>), AssemblyError> {
    let mut list = Vec::new();
    let mut common = None;
    for item in split(source)? {
        let (first, last) = item.split_once('-').unwrap_or((item, item));
        let (kind, first, lane) = extension(first.trim()).ok_or(UNFIT)?;
        let (last_kind, last, last_lane) = extension(last.trim()).ok_or(UNFIT)?;
        if (kind, lane) != (last_kind, last_lane)
            || *common.get_or_insert((kind, lane)) != (kind, lane)
        {
            return Err(AssemblyError::Syntax(
                "The registers of a list differ in kind",
            ));
        }
        if last < first {
            return Err(AssemblyError::Syntax("A register range is reversed"));
        }
        // A Q register stands for two D registers.
        match kind {
            'Q' => list.extend(first * 2..=last * 2 + 1),
            _ => list.extend(first..=last),
        }
    }
    let (kind, lane) = common.ok_or(AssemblyError::Syntax("The register list is empty"))?;
    let distance = match list.get(1) {
        Some(second) => second.wrapping_sub(list[0]),
        None => 1,
    };
    if !matches!(distance, 1 | 2)
        || list
            .windows(2)
            .any(|pair| pair[1].wrapping_sub(pair[0]) != distance)
    {
        return Err(AssemblyError::UnsupportedForm(
            "The registers of a list must be in a row",
        ));
    }
    Ok((if kind == 'Q' { 'D' } else { kind }, list, distance, lane))
}

impl<F: FnMut(&str) -> Option<VirtualAddress>> Fit<'_, F> {
    /// `Sd`, `Dd`, `Qd`, `Vd`, `Sm+1` or `Dm[i]`.
    pub(super) fn extension_register(
        &mut self,
        item: &'static str,
        source: &str,
    ) -> Result<bool, AssemblyError> {
        let (item, index) = match item.split_once('[') {
            Some((item, index)) => (item, Some(letter(index))),
            None => (item, None),
        };
        let (kind, register, lane) = extension(source).ok_or(UNFIT)?;
        let wanted = letter(item);
        match (index, lane) {
            (None, Lane::None) => {}
            (Some(index), Lane::One(source)) => {
                let value = self.number(source)?;
                self.set(index, u32::try_from(value).map_err(|_| RANGE)?)?;
            }
            _ => return Err(UNFIT),
        }
        if wanted == 'V' && kind != 'S' {
            self.set('q', (kind == 'Q').into())?;
        } else if wanted != kind {
            return Err(UNFIT);
        }
        let register = if kind == 'Q' { register * 2 } else { register };
        if let Some(first) = item.strip_suffix("+1") {
            let field = letter(&first[1..]);
            let first = self.get(field);
            let first = (first & 15) << 1 | first >> 4;
            if register != first + 1 {
                return Err(AssemblyError::UnsupportedForm(
                    "The second register must follow the first",
                ));
            }
            return Ok(false);
        }
        for field in item[1..].chars() {
            self.set_extension(field, kind, register)?;
        }
        Ok(false)
    }

    /// The bit that extends a register number is not always the first one.
    fn set_extension(&mut self, field: char, kind: char, register: u32) -> Outcome {
        let width = self.width(field) as u32;
        if register >> width != 0 {
            return Err(RANGE);
        }
        let value = match (field, kind) {
            ('n', 'S') => register,
            ('n', _) if width == 5 => (register & 15) << 1 | register >> 4,
            (_, 'S') => (register & 1) << (width - 1) | register >> 1,
            _ => register,
        };
        self.set(field, value)
    }

    /// Constants of shifts, conversions and moves. Returns whether `encoding`
    /// is one of them.
    ///
    /// - `right` is a right shift, and `frac16` and `frac32` the fraction bits
    ///   of a conversion with a scalar register.
    /// - `turn90` and `turn180` are rotations in degrees.
    /// - `float` is an 8-bit floating-point constant.
    /// - `word`, `half`, `ones` and `mask` are the constants of `vmov`, with
    ///   the position of the byte in `k`.
    pub(super) fn simd_immediate(
        &mut self,
        encoding: &'static str,
        source: &str,
    ) -> Result<bool, AssemblyError> {
        if encoding == "float" {
            let source = source.strip_prefix('#').unwrap_or(source);
            self.set('i', modified_immediate(source)?)?;
            return Ok(true);
        }
        if !matches!(
            encoding,
            "right"
                | "frac16"
                | "frac32"
                | "turn90"
                | "turn180"
                | "word"
                | "half"
                | "ones"
                | "mask"
        ) {
            return Ok(false);
        }
        let value = self.number(source)?;
        let limit = 1_i128 << self.width('i');
        let field = match encoding {
            "right" if (1..=limit).contains(&value) => limit - value,
            "frac16" | "frac32" => {
                let rest = if encoding == "frac16" { 16 } else { 32 } - value;
                if !(0..32).contains(&rest) {
                    return Err(RANGE);
                }
                (rest & 1) << 4 | rest >> 1
            }
            "turn90" if value % 90 == 0 => value / 90,
            "turn180" if matches!(value, 90 | 270) => value / 180,
            "word" | "half" => {
                let bytes = if encoding == "word" { 4 } else { 2 };
                let position = (0..bytes)
                    .find(|position| value & !(0xff << (8 * position)) == 0)
                    .ok_or(RANGE)?;
                self.set('k', position)?;
                value >> (8 * position)
            }
            "ones" => {
                let (position, byte) = if value & !0xff00 == 0xff {
                    (0, value >> 8)
                } else if value & !0xff_0000 == 0xffff {
                    (1, value >> 16)
                } else {
                    return Err(RANGE);
                };
                self.set('k', position)?;
                // Decode reads a zero byte as the shorter constant.
                if byte == 0 {
                    return Err(RANGE);
                }
                byte
            }
            "mask" => {
                let value = u64::try_from(value)
                    .or_else(|_| i64::try_from(value).map(|value| value as u64))
                    .map_err(|_| RANGE)?;
                let mut bits = 0;
                for (index, byte) in value.to_le_bytes().into_iter().enumerate() {
                    match byte {
                        0 => {}
                        0xff => bits |= 1 << index,
                        _ => return Err(RANGE),
                    }
                }
                bits
            }
            _ => return Err(RANGE),
        };
        self.set('i', u32::try_from(field).map_err(|_| RANGE)?)?;
        Ok(true)
    }

    /// `Dd#2}` is a list of two registers and `Dd#2e}` one whose distance is
    /// in field `e`. `Sd#i}` and `Dd#i*2}` count the registers in a field.
    /// `Dd[i]` is one lane and `Dd[]` all lanes of each register.
    pub(super) fn extension_list(&mut self, item: &'static str, source: &str) -> Outcome {
        let (register, count) = item.trim_end_matches('}').split_once('#').ok_or(UNFIT)?;
        let (kind, list, distance, lane) = registers(source)?;
        if letter(register) != kind {
            return Err(UNFIT);
        }
        match (register.split_once('[').map(|(_, lane)| lane), lane) {
            (None, Lane::None) | (Some("]"), Lane::All) => {}
            (Some("i]"), Lane::One(source)) => {
                let value = self.number(source)?;
                self.set('i', u32::try_from(value).map_err(|_| RANGE)?)?;
            }
            _ => return Err(UNFIT),
        }
        self.set_extension(letter(&register[1..]), kind, list[0])?;
        let length = list.len() as u32;
        if count.ends_with('e') {
            self.set('e', distance - 1)?;
        } else if distance != 1 {
            return Err(UNFIT);
        }
        match count {
            "i" | "i*2" => self.set('i', length),
            "l-1" => self.set('l', length - 1),
            _ if count.trim_end_matches('e').parse() == Ok(length) => Ok(()),
            _ => Err(AssemblyError::UnsupportedForm(
                "The register list has the wrong length",
            )),
        }
    }

    /// `<Rn:64/128>` is an address with one of these alignments in field `a`
    /// and, in field `m`, the writeback or the register after the brackets.
    /// Returns whether it took that register.
    pub(super) fn structure_address(
        &mut self,
        item: &'static str,
        source: &str,
        next: Option<&str>,
    ) -> Result<bool, AssemblyError> {
        let (_, alignments) = item
            .trim_end_matches('>')
            .split_once(':')
            .unwrap_or((item, ""));
        let (source, writeback) = match source.strip_suffix('!') {
            Some(source) => (source.trim_end(), true),
            None => (source, false),
        };
        let inner = source
            .strip_prefix('[')
            .and_then(|source| source.strip_suffix(']'))
            .ok_or(UNFIT)?;
        let (base, alignment) = match inner.split_once([':', '@']) {
            Some((base, alignment)) => (base.trim(), Some(alignment.trim())),
            None => (inner.trim(), None),
        };
        self.set('n', core_register(base).ok_or(UNFIT)?)?;
        let width = self.width('a');
        if let Some(alignment) = alignment {
            let alignment = alignment.strip_suffix('t').unwrap_or(alignment);
            let mut known = alignments.split('/');
            let position = known
                .position(|known| known == alignment && !known.is_empty())
                .ok_or(AssemblyError::OutOfRange(
                    "The instruction does not have this alignment",
                ))?;
            let value = if alignments.contains('/') {
                position as u32 + 1
            } else {
                (1 << width) - 1
            };
            self.set('a', value)?;
        } else if width != 0 {
            self.set('a', 0)?;
        }
        let index = match next {
            _ if writeback => 13,
            None => 15,
            Some(register) => {
                let register = core_register(register).ok_or(UNFIT)?;
                if matches!(register, 13 | 15) {
                    return Err(UNFIT);
                }
                self.set('m', register)?;
                return Ok(true);
            }
        };
        self.set('m', index)?;
        Ok(false)
    }
}
