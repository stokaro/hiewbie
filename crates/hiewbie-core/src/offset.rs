use serde::{Deserialize, Serialize};

use crate::{
    Error,
    formats::{DosAddress, VirtualAddress},
};

/// An absolute offset in the raw file, independent of virtual-address mappings.
#[derive(
    Clone, Copy, Debug, Default, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize,
)]
#[serde(transparent)]
pub struct FileOffset(u64);

impl FileOffset {
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Parse a checked raw-file goto expression.
///
/// Numbers are hexadecimal unless suffixed with `t` (decimal). A leading `+`
/// or `-` is relative to `current`; optional `0x` or an `h` suffix is accepted
/// for hexadecimal.
/// Dotted virtual addresses are explicitly unavailable until a mapping backend
/// exists. Empty files have the sole valid position zero; other positions must
/// identify an existing byte rather than the position after EOF.
pub fn parse_goto(input: &str, current: FileOffset, len: u64) -> Result<FileOffset, Error> {
    let input = input.trim();
    if input.contains('.') {
        return Err(Error::UnsupportedAddress);
    }
    let (relative, value) = match input.as_bytes().first() {
        Some(b'+') => (Some(true), &input[1..]),
        Some(b'-') => (Some(false), &input[1..]),
        _ => (None, input),
    };
    let value = parse_number(value)?;
    let offset = match relative {
        Some(true) => current.get().checked_add(value),
        Some(false) => current.get().checked_sub(value),
        None => Some(value),
    }
    .ok_or(Error::GotoOutside("relative offset overflow or underflow"))?;
    if (len == 0 && offset != 0) || (len != 0 && offset >= len) {
        return Err(Error::OutOfBounds {
            offset,
            length: 1,
            document_len: len,
        });
    }
    Ok(FileOffset::new(offset))
}

/// Parse a Goto percentage of the file: `50%`, or `+10%` and `-10%` from
/// `current`. Returns `None` when the expression has no `%`.
///
/// The number is decimal and the result is rounded down, as in HIEW 8.63.
/// `100%` is the last byte of the file.
pub(crate) fn parse_goto_percent(
    input: &str,
    current: FileOffset,
    len: u64,
) -> Option<Result<FileOffset, Error>> {
    let input = input.trim();
    input
        .contains('%')
        .then(|| goto_percent(input, current, len))
}

fn goto_percent(input: &str, current: FileOffset, len: u64) -> Result<FileOffset, Error> {
    let (sign, digits) = match input.as_bytes().first() {
        Some(sign @ (b'+' | b'-')) => (Some(*sign), &input[1..]),
        _ => (None, input),
    };
    let percent = digits
        .strip_suffix('%')
        .filter(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or(Error::InvalidGoto(
            "expected decimal digits before the percent sign",
        ))?
        .parse::<u64>()
        .ok()
        .filter(|percent| *percent <= 100)
        .ok_or(Error::GotoOutside("a percentage cannot be above 100"))?;
    let part = (u128::from(len) * u128::from(percent) / 100) as u64;
    let offset = match sign {
        Some(b'+') => current.get().checked_add(part),
        Some(_) => current.get().checked_sub(part),
        None => Some(part),
    }
    .ok_or(Error::GotoOutside("relative offset overflow or underflow"))?;
    if offset > len {
        return Err(Error::OutOfBounds {
            offset,
            length: 1,
            document_len: len,
        });
    }
    Ok(FileOffset::new(offset.min(len.saturating_sub(1))))
}

/// Parse an absolute virtual address without imposing file-length constraints.
/// A leading dot is optional here; the shared goto command uses it to distinguish
/// this domain from file offsets. Relative expressions are deliberately rejected.
pub fn parse_virtual_address(input: &str) -> Result<VirtualAddress, Error> {
    let input = input.trim();
    parse_number(input.strip_prefix('.').unwrap_or(input)).map(VirtualAddress::new)
}

/// Parse a load-relative DOS segment and offset. Each is an unsigned 16-bit hex value.
pub fn parse_dos_address(input: &str) -> Result<DosAddress, Error> {
    let invalid = || Error::InvalidGoto("expected two 16-bit hexadecimal DOS address components");
    let (segment, offset) = input.trim().split_once(':').ok_or_else(invalid)?;
    let word = |text: &str| {
        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        u16::from_str_radix(text, 16).map_err(|_| invalid())
    };
    Ok(DosAddress {
        segment: word(segment)?,
        offset: word(offset)?,
    })
}

pub(crate) fn parse_number(value: &str) -> Result<u64, Error> {
    let (radix, digits) = if let Some(digits) = value.strip_suffix(['t', 'T']) {
        (10, digits)
    } else {
        (
            16,
            value
                .strip_prefix("0x")
                .or_else(|| value.strip_prefix("0X"))
                .or_else(|| value.strip_suffix(['h', 'H']))
                .unwrap_or(value),
        )
    };
    if digits.is_empty()
        || !digits.bytes().all(|byte| match radix {
            10 => byte.is_ascii_digit(),
            _ => byte.is_ascii_hexdigit(),
        })
    {
        return Err(Error::InvalidGoto(
            "expected hexadecimal digits or decimal digits followed by t",
        ));
    }
    u64::from_str_radix(digits, radix)
        .map_err(|_| Error::GotoOutside("the number does not fit in a 64-bit address"))
}
