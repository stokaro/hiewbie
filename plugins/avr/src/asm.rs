//! The one-instruction assembler (ADR 0015, assembler point 1). One line of
//! text becomes the one encoding of the instruction.
//!
//! The text of a row of the decoder assembles back to the bytes of the row. A
//! number without a mark is hexadecimal, as everywhere in hiewbie, so
//! `ldi r16,10` loads 16. There are no labels, symbols or expressions.
//!
//! A plain number of a jump, call or branch means what it means in the rows of
//! the editor, which are file offsets in Edit. The assembler asks the editor
//! for its address. `.`, `VA` and `$` mark Flash byte addresses.

use std::cell::Cell;
use std::fmt::Write;

use crate::decode::{
    self, AT_Z, BRANCH_IF_CLEAR, BRANCH_IF_SET, FULL, FULL_FLASH, IMMEDIATE, IMPLIED, IO_BIT,
    NOT_IN_ATMEGA328P, ONE_REGISTER, POINTERS, REGISTER_BIT, SMALL_MUL, SPM_INCREMENT,
    TWO_REGISTERS,
};

/// The most characters of the user's text in a reason.
const QUOTED: usize = 40;

/// What one instruction becomes.
#[derive(Debug, Eq, PartialEq)]
pub enum Outcome {
    Bytes(Vec<u8>),
    /// The destination is this plain number, and the editor has its address.
    Number(i64),
}

/// The reply to `hiewbie_assemble`: `B` and the bytes, `N` and a number that
/// needs its address, or `E` and the reason.
pub fn reply(source: &[u8], address: u64, profile: usize, destination: Option<i64>) -> String {
    let outcome = core::str::from_utf8(source)
        .map_err(|_| "Type one instruction".into())
        .and_then(|source| assemble(source, address, profile, destination));
    match outcome {
        Ok(Outcome::Number(number)) => {
            let sign = if number < 0 { "-" } else { "" };
            format!("N {sign}{:x}\n", number.unsigned_abs())
        }
        Ok(Outcome::Bytes(bytes)) => {
            let mut out = String::from("B ");
            for byte in bytes {
                let _ = write!(out, "{byte:02X}");
            }
            out.push('\n');
            out
        }
        Err(reason) => format!("E {reason}\n"),
    }
}

/// The bytes of the instruction in `source` at the Flash byte address
/// `address`. `destination` is the address of the plain number that an earlier
/// call asked about.
pub fn assemble(
    source: &str,
    address: u64,
    profile: usize,
    destination: Option<i64>,
) -> Result<Outcome, String> {
    if !address.is_multiple_of(2) {
        return Err("AVR instructions start at even addresses".into());
    }
    let source = source.split(';').next().unwrap_or_default().trim();
    if source.is_empty() {
        return Err("Type one instruction".into());
    }
    let (mnemonic, rest) = source
        .split_once(|c: char| c.is_ascii_whitespace())
        .unwrap_or((source, ""));
    let mut operands = [""; 2];
    let mut count = 0;
    if !rest.trim().is_empty() {
        for operand in rest.split(',') {
            if let Some(place) = operands.get_mut(count) {
                *place = operand.trim();
            }
            count += 1;
        }
    }
    let name = mnemonic.to_ascii_lowercase();
    let line = Line {
        name: &name,
        operands,
        count,
        address,
        profile,
        destination,
        asked: Cell::new(None),
    };
    let encoded = line.encode();
    if let Some(number) = line.asked.get() {
        return Ok(Outcome::Number(number));
    }
    let (word, second) = encoded?;
    if decode::undefined_result(word) {
        return Err("The result of this form is undefined".into());
    }
    let mut bytes = word.to_le_bytes().to_vec();
    if let Some(second) = second {
        bytes.extend(second.to_le_bytes());
    }
    Ok(Outcome::Bytes(bytes))
}

/// `text` for a reason: printable ASCII, and short.
fn quoted(text: &str) -> String {
    text.chars()
        .take(QUOTED)
        .map(|c| if (' '..='~').contains(&c) { c } else { '?' })
        .collect()
}

fn bad(text: &str) -> String {
    format!("Bad number: {}", quoted(text))
}

/// A number in the form of hiewbie: `0x..` or `..h` hexadecimal, `..t`
/// decimal and hexadecimal without a mark, with `-` in front of a negative
/// one. A very large number stays at the end of the range of `i64`.
fn number(text: &str) -> Option<i64> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, text),
    };
    let digits = digits.to_ascii_lowercase();
    let (digits, radix) = if let Some(digits) = digits.strip_prefix("0x") {
        (digits, 16)
    } else if let Some(digits) = digits.strip_suffix('h') {
        (digits, 16)
    } else if let Some(digits) = digits.strip_suffix('t') {
        (digits, 10)
    } else if digits.starts_with("0b") {
        // avr-as reads a binary number here, and hiewbie a hexadecimal one.
        return None;
    } else {
        (digits.as_str(), 16)
    };
    if digits.is_empty() {
        return None;
    }
    let value = digits.chars().try_fold(0_i64, |value, digit| {
        let digit = digit.to_digit(radix)?;
        Some(
            value
                .saturating_mul(radix.into())
                .saturating_add(digit.into()),
        )
    })?;
    Some(if negative { -value } else { value })
}

/// A number from `low` to `high`, or the reason `outside`.
fn within(text: &str, low: i64, high: i64, outside: &str) -> Result<u16, String> {
    let value = number(text).ok_or_else(|| bad(text))?;
    if (low..=high).contains(&value) {
        // All ranges fit 16 bits. A negative value is in two's complement.
        Ok(value as u16)
    } else {
        Err(outside.into())
    }
}

/// The number of a register, also by the name of a half of X, Y or Z.
fn register(text: &str) -> Result<u16, String> {
    let name = text.to_ascii_lowercase();
    let number = match name.as_str() {
        "xl" => Some(26),
        "xh" => Some(27),
        "yl" => Some(28),
        "yh" => Some(29),
        "zl" => Some(30),
        "zh" => Some(31),
        _ => name
            .strip_prefix('r')
            .filter(|digits| {
                (1..=2).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
            })
            .and_then(|digits| digits.parse().ok())
            .filter(|number| *number < 32),
    };
    number.ok_or_else(|| format!("Unknown register: {}", quoted(text)))
}

/// The low register of a word: itself, `rH:rL` or X, Y or Z.
fn word_register(text: &str) -> Result<u16, String> {
    match text {
        "x" | "X" => Ok(26),
        "y" | "Y" => Ok(28),
        "z" | "Z" => Ok(30),
        _ => match text.split_once(':') {
            Some((high, low)) => {
                let (high, low) = (register(high.trim())?, register(low.trim())?);
                if high == low + 1 {
                    Ok(low)
                } else {
                    Err(format!("Unknown register: {}", quoted(text)))
                }
            }
            None => register(text),
        },
    }
}

fn entry(table: &[(&str, u16)], name: &str) -> Option<u16> {
    let found = table.iter().find(|(known, _)| *known == name);
    found.map(|&(_, code)| code)
}

/// The bits of `Rd` in bits 8 to 4 and of `Rr` in bits 9 and 3 to 0.
const fn two(d: u16, r: u16) -> u16 {
    d << 4 | r & 0x0f | (r & 0x10) << 5
}

struct Line<'a> {
    /// The mnemonic in lower case.
    name: &'a str,
    operands: [&'a str; 2],
    count: usize,
    address: u64,
    profile: usize,
    /// The address of the plain destination, once the editor said it.
    destination: Option<i64>,
    /// The plain destination that the editor has to say the address of.
    asked: Cell<Option<i64>>,
}

type Words = Result<(u16, Option<u16>), String>;

impl Line<'_> {
    fn illegal(&self) -> String {
        format!("Illegal instruction: {}", quoted(self.name))
    }

    /// Whether the profile is the ATmega328P, the default.
    fn atmega328p(&self) -> bool {
        self.profile != FULL
    }

    /// The `N` operands of an instruction that takes `N`. An empty one, as in
    /// `ld r0,`, counts as a missing one.
    fn takes<const N: usize>(&self) -> Result<[&str; N], String> {
        let mut operands = [""; N];
        if self.count == N {
            for (to, from) in operands.iter_mut().zip(self.operands) {
                *to = from;
            }
            if operands.iter().all(|operand| !operand.is_empty()) {
                return Ok(operands);
            }
        }
        let name = self.name;
        Err(match N {
            0 => format!("{name} takes no operands"),
            1 => format!("{name} takes 1 operand"),
            _ => format!("{name} takes {N} operands"),
        })
    }

    /// A register from r`low` to r`high`.
    fn register_in(&self, text: &str, low: u16, high: u16) -> Result<u16, String> {
        let number = register(text)?;
        if (low..=high).contains(&number) {
            Ok(number)
        } else {
            Err(format!(
                "{} needs a register from r{low} to r{high}",
                self.name
            ))
        }
    }

    /// r16 to r31, which the operations with a byte take.
    fn high_register(&self, text: &str) -> Result<u16, String> {
        self.register_in(text, 16, 31)
    }

    fn byte(text: &str) -> Result<u16, String> {
        let value = within(text, -0x80, 0xff, "Value must be from -0x80 to 0xff")?;
        Ok(value & 0xff)
    }

    fn bit(text: &str) -> Result<u16, String> {
        within(text, 0, 7, "Bit number must be from 0 to 7")
    }

    fn port(text: &str, high: i64) -> Result<u16, String> {
        let outside = format!("I/O address must be from 0 to {high:#x}");
        within(text, 0, high, &outside)
    }

    fn encode(&self) -> Words {
        let name = self.name;
        if self.atmega328p() && NOT_IN_ATMEGA328P.contains(&name) {
            return Err(format!("{name} is not in ATmega328P"));
        }
        let word = if let Some(code) = entry(&TWO_REGISTERS, name) {
            let [d, r] = self.takes()?;
            code | two(register(d)?, register(r)?)
        } else if let Some(code) = entry(&IMMEDIATE, name) {
            let [d, value] = self.takes()?;
            immediate(code, self.high_register(d)?, Self::byte(value)?)
        } else if let Some(code) = entry(&SMALL_MUL, name) {
            let [d, r] = self.takes()?;
            let d = self.register_in(d, 16, 23)?;
            code | (d - 16) << 4 | (self.register_in(r, 16, 23)? - 16)
        } else if let Some(code) = entry(&ONE_REGISTER, name) {
            let [d] = self.takes()?;
            code | register(d)? << 4
        } else if let Some(code) = entry(&REGISTER_BIT, name) {
            let [d, bit] = self.takes()?;
            let d = register(d)?;
            code | d << 4 | Self::bit(bit)?
        } else if let Some(code) = entry(&IO_BIT, name) {
            let [port, bit] = self.takes()?;
            let port = Self::port(port, 0x1f)?;
            code | port << 3 | Self::bit(bit)?
        } else if let Some(code) = entry(&AT_Z, name) {
            let [z, r] = self.takes()?;
            if !z.eq_ignore_ascii_case("z") {
                return Err(unknown_pointer(z));
            }
            code | register(r)? << 4
        } else if let Some(bit) = BRANCH_IF_SET.iter().position(|known| *known == name) {
            let [target] = self.takes()?;
            self.branch(0xf000, bit as u16, target)?
        } else if let Some(bit) = BRANCH_IF_CLEAR.iter().position(|known| *known == name) {
            let [target] = self.takes()?;
            self.branch(0xf400, bit as u16, target)?
        } else {
            return self.other();
        };
        Ok((word, None))
    }

    /// The mnemonics without a table of their own.
    fn other(&self) -> Words {
        let word = match self.name {
            "muls" => {
                let [d, r] = self.takes()?;
                let d = self.high_register(d)?;
                0x0200 | (d - 16) << 4 | (self.high_register(r)? - 16)
            }
            "movw" => {
                let [d, r] = self.takes()?;
                let (d, r) = (word_register(d)?, word_register(r)?);
                if d % 2 != 0 || r % 2 != 0 {
                    return Err("movw needs even registers".into());
                }
                0x0100 | (d / 2) << 4 | (r / 2)
            }
            "adiw" | "sbiw" => {
                let [d, value] = self.takes()?;
                let d = word_register(d)?;
                if !matches!(d, 24 | 26 | 28 | 30) {
                    return Err(format!("{} needs r24, r26, r28 or r30", self.name));
                }
                let value = within(value, 0, 0x3f, "Value must be from 0 to 0x3f")?;
                let code = if self.name == "adiw" { 0x9600 } else { 0x9700 };
                code | (value & 0x30) << 2 | ((d - 24) / 2) << 4 | (value & 0x0f)
            }
            "sbr" => {
                let [d, value] = self.takes()?;
                immediate(0x6000, self.high_register(d)?, Self::byte(value)?)
            }
            "cbr" => {
                let [d, value] = self.takes()?;
                let d = self.high_register(d)?;
                let value = within(value, 0, 0xff, "Value must be from 0 to 0xff")?;
                immediate(0x7000, d, 0xff - value)
            }
            "ser" => {
                let [d] = self.takes()?;
                immediate(0xe000, self.high_register(d)?, 0xff)
            }
            "clr" | "tst" | "lsl" | "rol" => {
                let [d] = self.takes()?;
                let d = register(d)?;
                let code = match self.name {
                    "clr" => 0x2400,
                    "tst" => 0x2000,
                    "lsl" => 0x0c00,
                    _ => 0x1c00,
                };
                code | two(d, d)
            }
            "ld" => {
                let [d, pointer] = self.takes()?;
                let d = register(d)?;
                load_or_store(pointer)? | d << 4
            }
            "st" => {
                let [pointer, r] = self.takes()?;
                let code = load_or_store(pointer)?;
                code | 0x0200 | register(r)? << 4
            }
            "ldd" => {
                let [d, pointer] = self.takes()?;
                let d = register(d)?;
                displacement(pointer)? | d << 4
            }
            "std" => {
                let [pointer, r] = self.takes()?;
                let code = displacement(pointer)?;
                code | 0x0200 | register(r)? << 4
            }
            "lds" => {
                let [d, address] = self.takes()?;
                let d = register(d)?;
                return Ok((0x9000 | d << 4, Some(data_address(address)?)));
            }
            "sts" => {
                let [address, r] = self.takes()?;
                let address = data_address(address)?;
                return Ok((0x9200 | register(r)? << 4, Some(address)));
            }
            "lpm" | "elpm" if self.count != 0 => {
                let [d, pointer] = self.takes()?;
                let d = register(d)?;
                let code = if pointer.eq_ignore_ascii_case("z") {
                    0x9004
                } else if pointer.eq_ignore_ascii_case("z+") {
                    0x9005
                } else {
                    return Err(unknown_pointer(pointer));
                };
                let elpm = if self.name == "elpm" { 2 } else { 0 };
                code | elpm | d << 4
            }
            "spm" if self.count != 0 => {
                let [pointer] = self.takes()?;
                if !pointer.eq_ignore_ascii_case("z+") {
                    return Err(unknown_pointer(pointer));
                }
                if self.atmega328p() {
                    return Err("spm Z+ is not in ATmega328P".into());
                }
                SPM_INCREMENT
            }
            "in" => {
                let [d, port] = self.takes()?;
                let d = register(d)?;
                in_out(0xb000, d, Self::port(port, 0x3f)?)
            }
            "out" => {
                let [port, r] = self.takes()?;
                let port = Self::port(port, 0x3f)?;
                in_out(0xb800, register(r)?, port)
            }
            "bset" | "bclr" => {
                let [bit] = self.takes()?;
                let code = if self.name == "bset" { 0x9408 } else { 0x9488 };
                code | Self::bit(bit)? << 4
            }
            "brlo" => {
                let [target] = self.takes()?;
                self.branch(0xf000, 0, target)?
            }
            "brsh" => {
                let [target] = self.takes()?;
                self.branch(0xf400, 0, target)?
            }
            "brbs" | "brbc" => {
                let [bit, target] = self.takes()?;
                let bit = Self::bit(bit)?;
                let code = if self.name == "brbs" { 0xf000 } else { 0xf400 };
                self.branch(code, bit, target)?
            }
            "rjmp" | "rcall" => {
                let [target] = self.takes()?;
                let out_of_range = "Jump target is out of range";
                let words = self.relative(target, -4096, 4094, out_of_range)?;
                let code = if self.name == "rjmp" { 0xc000 } else { 0xd000 };
                code | words & 0x0fff
            }
            "jmp" | "call" => {
                let [target] = self.takes()?;
                return self.absolute(target);
            }
            "des" => {
                let [round] = self.takes()?;
                let round = within(round, 0, 0x0f, "Value must be from 0 to 0xf")?;
                0x940b | round << 4
            }
            name => {
                let code = entry(&IMPLIED, name).ok_or_else(|| self.illegal())?;
                let [] = self.takes()?;
                code
            }
        };
        Ok((word, None))
    }

    /// The Flash byte address that `text` names: a plain number as the rows
    /// of the editor show it, an address with `.` or `VA`, or `$` for this
    /// instruction with `+n` or `-n`.
    fn target(&self, text: &str) -> Result<i128, String> {
        if text.starts_with(".+") || text.starts_with(".-") {
            return Err("Write $+n or a Flash byte address, not .+n".into());
        }
        if let Some(offset) = text.strip_prefix('$') {
            let here = i128::from(self.address);
            if offset.is_empty() {
                return Ok(here);
            }
            let (sign, digits) = if let Some(digits) = offset.strip_prefix('+') {
                (1, digits)
            } else if let Some(digits) = offset.strip_prefix('-') {
                (-1, digits)
            } else {
                return Err(bad(text));
            };
            let offset = number(digits)
                .filter(|_| !digits.starts_with('-'))
                .ok_or_else(|| bad(text))?;
            return Ok(here + sign * i128::from(offset));
        }
        // A row writes nine digits and more after the dot.
        if let Some(row) = text.strip_prefix('.') {
            let digits = row.bytes().all(|byte| byte.is_ascii_hexdigit());
            return u64::from_str_radix(row, 16)
                .ok()
                .filter(|_| digits)
                .map(i128::from)
                .ok_or_else(|| bad(text));
        }
        if let Some((mark, address)) = text.split_at_checked(3)
            && mark.eq_ignore_ascii_case("va ")
        {
            return number(address.trim())
                .filter(|_| !address.trim().starts_with('-'))
                .map(i128::from)
                .ok_or_else(|| bad(text));
        }
        let plain = number(text).ok_or_else(|| bad(text))?;
        match self.destination {
            // Also a number that the editor moves in front of the file.
            Some(address) => u64::try_from(address)
                .map(i128::from)
                .map_err(|_| bad(text)),
            None => {
                self.asked.set(Some(plain));
                // Stands in until the editor says which address it is.
                Ok(self.address.into())
            }
        }
    }

    fn beyond(&self) -> String {
        let flash = if self.atmega328p() { "32 KiB" } else { "8 MiB" };
        format!("Target is beyond the {flash} flash")
    }

    /// The offset in words from the next instruction to the target of a
    /// relative jump. The program counter wraps at the end of the Flash of
    /// the profile, or at 8 MiB for an instruction behind it, and a target
    /// address lies before that end.
    fn relative(&self, text: &str, low: i128, high: i128, outside: &str) -> Result<u16, String> {
        let target = self.target(text)?;
        if target % 2 != 0 {
            return Err("Target is odd".into());
        }
        let flash = decode::flash(self.profile);
        let end = i128::from(if self.address < flash {
            flash
        } else {
            FULL_FLASH
        });
        if target >= end {
            return Err(self.beyond());
        }
        // Only `$-n` can be in front of the Flash. Its distance is what the
        // user wrote, so it has to be in range before any wrap.
        if target < 0 && target - i128::from(self.address) - 2 < low {
            return Err(outside.into());
        }
        let mut offset = (target - i128::from(self.address) - 2).rem_euclid(end);
        if offset >= end / 2 {
            offset -= end;
        }
        if (low..=high).contains(&offset) {
            Ok((offset / 2) as u16)
        } else {
            Err(outside.into())
        }
    }

    fn branch(&self, code: u16, bit: u16, target: &str) -> Result<u16, String> {
        let words = self.relative(target, -128, 126, "Branch target is out of range")?;
        Ok(code | (words & 0x7f) << 3 | bit)
    }

    /// `jmp` and `call`, with the word address of the target.
    fn absolute(&self, text: &str) -> Words {
        let target = self.target(text)?;
        if target % 2 != 0 {
            return Err("Target is odd".into());
        }
        if target >= i128::from(decode::flash(self.profile)) {
            return Err(self.beyond());
        }
        // Only `$-n` can be in front of the Flash.
        let words = u32::try_from(target / 2).map_err(|_| "Jump target is out of range")?;
        let code = if self.name == "jmp" { 0x940c } else { 0x940e };
        let high = (words >> 17) as u16 & 0x1f;
        let middle = (words >> 16) as u16 & 1;
        Ok((code | high << 4 | middle, Some(words as u16)))
    }
}

/// An operation on r`d` (16 to 31) and a byte.
const fn immediate(code: u16, d: u16, value: u16) -> u16 {
    code | (value & 0xf0) << 4 | (d - 16) << 4 | value & 0x0f
}

const fn in_out(code: u16, register: u16, port: u16) -> u16 {
    code | (port & 0x30) << 5 | register << 4 | port & 0x0f
}

fn data_address(text: &str) -> Result<u16, String> {
    within(text, 0, 0xffff, "Data address must be from 0 to 0xffff")
}

fn unknown_pointer(text: &str) -> String {
    format!("Unknown pointer: {}", quoted(text))
}

/// The word of `ld` through this pointer, without the register. `st` also
/// sets bit 9.
fn load_or_store(text: &str) -> Result<u16, String> {
    if text.eq_ignore_ascii_case("y") {
        return Ok(0x8008);
    }
    if text.eq_ignore_ascii_case("z") {
        return Ok(0x8000);
    }
    let changing = POINTERS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(text));
    if let Some(&(_, low)) = changing {
        return Ok(0x9000 | low);
    }
    match text.as_bytes() {
        [b'y' | b'Y' | b'z' | b'Z', b'+', _, ..] => Err("Use ldd or std for a displacement".into()),
        _ => Err(unknown_pointer(text)),
    }
}

/// The word of `ldd` through `Y+q` or `Z+q`, without the register. `std` also
/// sets bit 9.
fn displacement(text: &str) -> Result<u16, String> {
    let (base, q) = match text.as_bytes() {
        [b'y' | b'Y', b'+', _, ..] => (0x8008, &text[2..]),
        [b'z' | b'Z', b'+', _, ..] => (0x8000, &text[2..]),
        _ => return Err(unknown_pointer(text)),
    };
    let q = within(q.trim(), 0, 0x3f, "Displacement must be from 0 to 0x3f")?;
    Ok(base | (q & 0x20) << 8 | (q & 0x18) << 7 | q & 7)
}
