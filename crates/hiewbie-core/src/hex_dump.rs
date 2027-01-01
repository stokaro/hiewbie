//! The bytes of a hex dump, without its addresses and its text column.
//!
//! Each row has to fit the layout of the first one, and its address has to follow
//! from the row before. Nothing is guessed: the first row that does not fit
//! refuses the whole dump.

use std::fmt;

use crate::MAX_EDIT_BYTES;

/// Room for a wide row of 16 bytes for each 16 bytes of one edit.
pub const HEX_DUMP_LIMIT: usize = 12 * MAX_EDIT_BYTES;

/// Which program wrote the rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DumpLayout {
    /// `00000010:  DE AD BE EF-00 01 02 03  text`, in hiewbie and HIEW.
    Hiew,
    /// `00000010: dead beef 0001 0203  text`, also with another group size.
    Xxd,
    /// `00000010  de ad be ef 00 01 02 03  |text|` of `hexdump -C`.
    Hexdump,
}

impl fmt::Display for DumpLayout {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Hiew => "hiewbie or HIEW",
            Self::Xxd => "xxd",
            Self::Hexdump => "hexdump -C",
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HexDump {
    pub layout: DumpLayout,
    /// The address of the first row. It does not move the paste.
    pub address: u64,
    pub rows: usize,
    pub bytes: Vec<u8>,
}

/// Why a text is no dump, and the number of its line.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HexDumpError {
    pub line: usize,
    pub reason: HexDumpProblem,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HexDumpProblem {
    Empty,
    /// The line has not the form of a known dump.
    Unknown,
    /// The line has the form of another dump than the first one.
    OtherLayout(DumpLayout),
    /// The digits behind the address do not make whole bytes.
    Digits,
    /// The address does not follow from the line before.
    Address {
        expected: u64,
        found: u64,
    },
    /// The text column shows other bytes.
    Text,
    TooLong,
}

impl fmt::Display for HexDumpError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.reason != HexDumpProblem::Empty {
            write!(formatter, "line {}: ", self.line)?;
        }
        match &self.reason {
            HexDumpProblem::Empty => formatter.write_str("the text has no rows"),
            HexDumpProblem::Unknown => {
                formatter.write_str("not a row of hiewbie, HIEW, xxd or hexdump -C")
            }
            HexDumpProblem::OtherLayout(layout) => {
                write!(formatter, "not a row of {layout} as the first one")
            }
            HexDumpProblem::Digits => formatter.write_str("the digits are no whole bytes"),
            HexDumpProblem::Address { expected, found } => {
                write!(formatter, "the address is {found:X}, not {expected:X}")
            }
            HexDumpProblem::Text => formatter.write_str("the text column has other bytes"),
            HexDumpProblem::TooLong => formatter.write_str("more than 64 KiB of bytes"),
        }
    }
}

impl std::error::Error for HexDumpError {}

/// Read the bytes of a complete dump.
///
/// A `*` line of xxd and hexdump stands for copies of the row before, up to the
/// address of the next one. hexdump ends with a line that has only the address.
///
/// # Errors
///
/// Returns the first line that does not certainly belong to the dump.
pub fn parse_hex_dump(text: &str) -> Result<HexDump, HexDumpError> {
    let mut dump: Option<HexDump> = None;
    let mut previous = Vec::new();
    let mut repeated = false;
    let mut ended = false;
    let mut last = 0;
    for (index, line) in text.lines().enumerate() {
        let fail = |reason| HexDumpError {
            line: index + 1,
            reason,
        };
        let line = line.trim_end();
        if line.trim_start().is_empty() {
            continue;
        }
        last = index + 1;
        if ended {
            return Err(fail(HexDumpProblem::Unknown));
        }
        let Some(dump) = &mut dump else {
            let (layout, address, bytes) =
                first_row(line).ok_or_else(|| fail(HexDumpProblem::Unknown))?;
            let bytes = bytes.map_err(fail)?;
            previous.clone_from(&bytes);
            dump = Some(HexDump {
                layout,
                address,
                rows: 1,
                bytes,
            });
            continue;
        };
        let expected = dump.address + dump.bytes.len() as u64;
        if line == "*" && dump.layout != DumpLayout::Hiew && !repeated {
            repeated = true;
            continue;
        }
        let row = match split(line, dump.layout) {
            Some(row) => row,
            None => {
                return Err(fail(
                    first_row(line).map_or(HexDumpProblem::Unknown, |_| {
                        HexDumpProblem::OtherLayout(dump.layout)
                    }),
                ));
            }
        };
        if std::mem::take(&mut repeated) {
            let missing = row
                .address
                .checked_sub(expected)
                .filter(|missing| *missing > 0 && missing % previous.len() as u64 == 0)
                .ok_or_else(|| {
                    fail(HexDumpProblem::Address {
                        expected: expected + previous.len() as u64,
                        found: row.address,
                    })
                })?;
            if missing > (MAX_EDIT_BYTES - dump.bytes.len()) as u64 {
                return Err(fail(HexDumpProblem::TooLong));
            }
            for _ in 0..missing / previous.len() as u64 {
                dump.bytes.extend(&previous);
            }
        } else if row.address != expected {
            return Err(fail(HexDumpProblem::Address {
                expected,
                found: row.address,
            }));
        }
        if row.rest.is_empty() {
            // Only hexdump ends with the address behind the last byte.
            ended = true;
            continue;
        }
        let bytes = row.bytes(dump.layout).map_err(fail)?;
        if dump.bytes.len() + bytes.len() > MAX_EDIT_BYTES {
            return Err(fail(HexDumpProblem::TooLong));
        }
        dump.rows += 1;
        dump.bytes.extend(&bytes);
        previous = bytes;
    }
    match dump {
        Some(_) if repeated => Err(HexDumpError {
            line: last,
            reason: HexDumpProblem::Unknown,
        }),
        Some(dump) => Ok(dump),
        None => Err(HexDumpError {
            line: 1,
            reason: HexDumpProblem::Empty,
        }),
    }
}

type FirstRow = (DumpLayout, u64, Result<Vec<u8>, HexDumpProblem>);

/// The layout of a row that has bytes. The separator behind the address decides.
fn first_row(line: &str) -> Option<FirstRow> {
    [DumpLayout::Hiew, DumpLayout::Xxd, DumpLayout::Hexdump]
        .into_iter()
        .find_map(|layout| {
            let row = split(line, layout).filter(|row| !row.rest.is_empty())?;
            Some((layout, row.address, row.bytes(layout)))
        })
}

struct Row<'a> {
    address: u64,
    /// The digits and the text column.
    rest: &'a str,
}

/// Take the address and the separator of this layout from a line.
fn split(line: &str, layout: DumpLayout) -> Option<Row<'_>> {
    let line = if layout == DumpLayout::Hiew {
        // The bar at the left edge of the screen, and the dot of an address
        // that is no file offset.
        let line = line.trim_start_matches([' ', '▲', '▼', '↑', '↓', '░', '▒', '▓', '█', '│', '║']);
        line.strip_prefix('.').unwrap_or(line)
    } else {
        line
    };
    let length = line
        .find(|digit: char| {
            !(digit.is_ascii_hexdigit() || digit == '`' && layout == DumpLayout::Hiew)
        })
        .unwrap_or(line.len());
    let (address, rest) = line.split_at(length);
    let digits = address.replace('`', "");
    if !(4..=16).contains(&digits.len()) {
        return None;
    }
    let address = u64::from_str_radix(&digits, 16).ok()?;
    let rest = match layout {
        DumpLayout::Hiew => rest.strip_prefix(":  ")?,
        DumpLayout::Xxd => rest
            .strip_prefix(": ")
            .filter(|rest| !rest.starts_with(' '))?,
        DumpLayout::Hexdump if rest.is_empty() => rest,
        DumpLayout::Hexdump => rest.strip_prefix("  ")?,
    };
    Some(Row { address, rest })
}

impl Row<'_> {
    fn bytes(&self, layout: DumpLayout) -> Result<Vec<u8>, HexDumpProblem> {
        match layout {
            DumpLayout::Hiew => hiew_bytes(self.rest),
            DumpLayout::Xxd => xxd_bytes(self.rest),
            DumpLayout::Hexdump => {
                let (digits, text) = match self.rest.split_once('|') {
                    Some((digits, text)) => (
                        digits,
                        Some(text.strip_suffix('|').ok_or(HexDumpProblem::Text)?),
                    ),
                    None => (self.rest, None),
                };
                let mut bytes = Vec::new();
                for (index, pair) in digits.split_ascii_whitespace().enumerate() {
                    // Eight bytes, a gap, and eight more.
                    let at = 3 * index + usize::from(index >= 8);
                    let value = pair_value(pair.as_bytes())
                        .filter(|_| digits.get(at..at + 2) == Some(pair))
                        .ok_or(HexDumpProblem::Digits)?;
                    bytes.push(value);
                }
                if bytes.is_empty() {
                    return Err(HexDumpProblem::Digits);
                }
                match text {
                    Some(text) if text.len() != bytes.len() => Err(HexDumpProblem::Text),
                    text => check_text(&bytes, text).map(|()| bytes),
                }
            }
        }
    }
}

/// Cells of two digits and a separator, up to the first empty cell. The text
/// column begins two cells behind the last pair.
fn hiew_bytes(rest: &str) -> Result<Vec<u8>, HexDumpProblem> {
    let row = rest.as_bytes();
    let mut bytes = Vec::new();
    let mut at = 0;
    while let Some(pair) = row.get(at..at + 2) {
        if pair == b"  " || pair[0] == b' ' {
            break;
        }
        bytes.push(pair_value(pair).ok_or(HexDumpProblem::Digits)?);
        match row.get(at + 2) {
            None | Some(b' ' | b'-') => at += 3,
            Some(_) => return Err(HexDumpProblem::Digits),
        }
    }
    if bytes.is_empty() {
        return Err(HexDumpProblem::Digits);
    }
    Ok(bytes)
}

/// Groups of whole bytes with one space between them. Two spaces end them.
fn xxd_bytes(rest: &str) -> Result<Vec<u8>, HexDumpProblem> {
    let (digits, tail) = rest.split_at(rest.find("  ").unwrap_or(rest.len()));
    let mut bytes = Vec::new();
    let mut width = None;
    let mut groups = digits.split(' ').peekable();
    while let Some(group) = groups.next() {
        let full = *width.get_or_insert(group.len());
        let fits = group.len() == full || group.len() < full && groups.peek().is_none();
        if group.is_empty() || !fits || group.len() % 2 != 0 {
            return Err(HexDumpProblem::Digits);
        }
        for pair in group.as_bytes().chunks(2) {
            bytes.push(pair_value(pair).ok_or(HexDumpProblem::Digits)?);
        }
    }
    if tail.is_empty() {
        return Ok(bytes);
    }
    // The padding of a short row is in front of the text column, and spaces at the
    // end of the line can be lost. So the column can begin at several places.
    let shown = tail.chars().count();
    let spaces = bytes.iter().rev().take_while(|&&byte| byte == b' ').count();
    (0..=spaces)
        .any(|lost| {
            let skip = (shown + lost).saturating_sub(bytes.len()).max(2);
            let start = tail
                .char_indices()
                .nth(skip)
                .map_or(tail.len(), |(at, _)| at);
            check_text(&bytes, Some(&tail[start..])).is_ok()
        })
        .then_some(bytes)
        .ok_or(HexDumpProblem::Text)
}

fn pair_value(pair: &[u8]) -> Option<u8> {
    let digit = |digit: u8| char::from(digit).to_digit(16);
    match *pair {
        [high, low] => Some((digit(high)? << 4 | digit(low)?) as u8),
        _ => None,
    }
}

/// Both tools show a byte outside ASCII as a dot. A dump in another byte order
/// or in another code page does not pass. Spaces at the end of a line can be lost.
fn check_text(bytes: &[u8], text: Option<&str>) -> Result<(), HexDumpProblem> {
    let Some(text) = text else {
        return Ok(());
    };
    let mut shown = text.chars();
    for &byte in bytes {
        let expected = if matches!(byte, b' '..=b'~') {
            char::from(byte)
        } else {
            '.'
        };
        if shown.next().unwrap_or(' ') != expected {
            return Err(HexDumpProblem::Text);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(text: &str) -> Vec<u8> {
        parse_hex_dump(text)
            .unwrap_or_else(|error| panic!("{text}\n{error}"))
            .bytes
    }

    fn problem(text: &str) -> String {
        parse_hex_dump(text).expect_err(text).to_string()
    }

    const TEXT: &[u8] = b"Hello, world of dumps!\n\xff";

    #[test]
    fn the_rows_of_each_program_give_their_bytes() {
        for (layout, text) in [
            (
                DumpLayout::Xxd,
                "00000000: 4865 6c6c 6f2c 2077 6f72 6c64 206f 6620  Hello, world of \n\
                 00000010: 6475 6d70 7321 0aff                      dumps!..\n",
            ),
            (
                DumpLayout::Xxd,
                "00000000: 48 65 6c 6c 6f 2c 20 77 6f 72 6c 64 20 6f 66 20  Hello, world of\n\
                 00000010: 64 75 6d 70 73 21 0a ff                          dumps!..",
            ),
            // Without the text column, and with one group for each row.
            (
                DumpLayout::Xxd,
                "00000000: 48656c6c6f2c20776f726c64206f6620\r\n00000010: 64756d7073210aff\r\n",
            ),
            (
                DumpLayout::Hexdump,
                "00000000  48 65 6c 6c 6f 2c 20 77  6f 72 6c 64 20 6f 66 20  |Hello, world of |\n\
                 00000010  64 75 6d 70 73 21 0a ff                           |dumps!..|\n\
                 00000018\n",
            ),
            (
                DumpLayout::Hiew,
                "▲00000000:  48 65 6C 6C-6F 2C 20 77-6F 72 6C 64-20 6F 66 20  Hello, world of\n\
                 ▓00000010:  64 75 6D 70-73 21 0A FF-           -             dumps!◙\u{a0}\n",
            ),
            (
                DumpLayout::Hiew,
                ".00000001`40001000:  48 65 6C 6C-6F 2C 20 77-6F 72 6C 64-20 6F 66 20\n\
                 .00000001`40001010:  64 75 6D 70-73 21 0A FF",
            ),
        ] {
            let dump = parse_hex_dump(text).unwrap_or_else(|error| panic!("{text}\n{error}"));
            assert_eq!(dump.layout, layout, "{text}");
            assert_eq!(dump.bytes, TEXT, "{text}");
            assert_eq!(dump.rows, 2);
        }
        let dump = parse_hex_dump("  00401000:  DE AD\n").unwrap();
        assert_eq!((dump.address, dump.bytes), (0x0040_1000, vec![0xDE, 0xAD]));
    }

    #[test]
    fn a_text_column_that_looks_like_digits_adds_no_byte() {
        assert_eq!(
            bytes("00000000: 6162 6364                                abcd"),
            b"abcd"
        );
        assert_eq!(
            bytes("00000000: 2061 6220 6364 2065 6600 0000 0000 0000   ab cd ef......."),
            b" ab cd ef\0\0\0\0\0\0\0"
        );
        assert_eq!(
            bytes("00000000  61 62 20 63 64 20 65 66  20 31 32 20 33 34 20 35  |ab cd ef 12 34 5|"),
            b"ab cd ef 12 34 5"
        );
        assert_eq!(
            bytes("00000000:  61 62 20 63-64 20 65 66-20 31 32 20-33 34 20 35  ab cd ef 12 34 5"),
            b"ab cd ef 12 34 5"
        );
        assert_eq!(
            bytes("00000000:  61 62      -           -           -             61 62"),
            b"ab"
        );
        // The last bytes are spaces, and the editor of the text removed them.
        assert_eq!(
            bytes("00000000: 6120 2020                                a"),
            b"a   "
        );
    }

    #[test]
    fn a_star_repeats_the_row_before_up_to_the_next_address() {
        let text = "00000000  00 01 02 03 04 05 06 07  08 09 0a 0b 0c 0d 0e 0f  |................|\n\
                    00000010  41 41 41 41 41 41 41 41  41 41 41 41 41 41 41 41  |AAAAAAAAAAAAAAAA|\n\
                    *\n\
                    00000040  42                                                |B|\n\
                    00000041\n";
        let found = bytes(text);
        assert_eq!(found.len(), 0x41);
        assert!(found[0x10..0x40].iter().all(|&byte| byte == b'A'));
        assert_eq!(found[0x40], b'B');
        // The star can also lead to the end.
        let end = "00000000  00 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00  |................|\n*\n00000030\n";
        assert_eq!(bytes(end), [0; 0x30]);

        assert_eq!(
            problem(&text.replace("00000040  42", "00000048  42")),
            "line 4: the address is 48, not 30"
        );
        assert_eq!(
            problem(&text.replace("00000040  42", "00000020  42")),
            "line 4: the address is 20, not 30"
        );
        assert_eq!(
            problem(&text.replace("00000040  42", "00100000  42")),
            "line 4: more than 64 KiB of bytes"
        );
        let open = &text[..text.find("00000040").unwrap()];
        assert!(problem(open).starts_with("line 3: not a row of "));
    }

    #[test]
    fn the_first_line_that_does_not_fit_refuses_everything() {
        let row = "00000000: 4865 6c6c 6f2c 2077 6f72 6c64 206f 6620  Hello, world of \n";
        for (text, expected) in [
            (String::new(), "the text has no rows"),
            ("\n \n".into(), "the text has no rows"),
            (
                "DE AD BE EF".into(),
                "line 1: not a row of hiewbie, HIEW, xxd or hexdump -C",
            ),
            // A gap, and a row that is there twice.
            (
                format!("{row}00000020: 4865"),
                "line 2: the address is 20, not 10",
            ),
            (format!("{row}\n{row}"), "line 3: the address is 0, not 10"),
            // Another program.
            (
                format!("{row}00000010  48 65 |He|"),
                "line 2: not a row of xxd as the first one",
            ),
            (
                format!("{row}the end"),
                "line 2: not a row of hiewbie, HIEW, xxd or hexdump -C",
            ),
            // xxd -e turns the bytes of each group around.
            (
                "00000000: 6c6c6548 77202c6f 646c726f 20666f20  Hello, world of ".into(),
                "line 1: the text column has other bytes",
            ),
            (
                "00000000: 486 56c6  Hel".into(),
                "line 1: the digits are no whole bytes",
            ),
            (
                "00000000: 4865 6c 6c6f".into(),
                "line 1: the digits are no whole bytes",
            ),
            (
                "00000000:  48 6G 6C".into(),
                "line 1: the digits are no whole bytes",
            ),
            (
                "00000000  48 65 6c  |He|".into(),
                "line 1: the text column has other bytes",
            ),
            // The default of hexdump has words in the byte order of the machine.
            (
                "0000000 6548 6c6c 2c6f".into(),
                "line 1: not a row of hiewbie, HIEW, xxd or hexdump -C",
            ),
        ] {
            assert_eq!(problem(&text), expected, "{text}");
        }
        let long: String = (0..=MAX_EDIT_BYTES / 16)
            .map(|row| format!("{:08x}: {}\n", 16 * row, "00".repeat(16)))
            .collect();
        assert!(long.len() < HEX_DUMP_LIMIT);
        assert!(problem(&long).ends_with("more than 64 KiB of bytes"));
    }
}
