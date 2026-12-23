//! The `printf` subset that rule descriptions use, dates and GUIDs.

use std::iter::Peekable;
use std::str::CharIndices;

/// The value that a description prints.
#[derive(Clone, Copy, Debug)]
pub(super) enum Argument<'a> {
    /// An integer extended to 64 bits, printed with `size` bytes.
    Integer {
        value: u64,
        size: usize,
    },
    Float(f64),
    /// Text without control characters.
    Text(&'a str),
}

struct Conversion {
    minus: bool,
    plus: bool,
    space: bool,
    zero: bool,
    alternative: bool,
    width: usize,
    precision: Option<usize>,
    /// Bytes that a length modifier selects.
    size: Option<usize>,
    letter: char,
}

/// The widest field that a description may ask for.
const WIDEST: usize = 256;

/// Appends `format` with its conversion replaced by the argument.
pub(super) fn print(format: &str, argument: Argument, output: &mut Vec<u8>) {
    let mut rest = format;
    let mut argument = Some(argument);
    while let Some(at) = rest.find('%') {
        output.extend(rest[..at].bytes());
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix('%') {
            output.push(b'%');
            rest = after;
            continue;
        }
        let Some((conversion, length)) = parse(rest) else {
            output.push(b'%');
            continue;
        };
        rest = &rest[length..];
        if let Some(argument) = argument.take() {
            convert(&conversion, argument, output);
        }
    }
    output.extend(rest.bytes());
}

/// Whether the description prints its value with `%s`.
pub(super) fn wants_text(format: &str) -> bool {
    format.match_indices('%').any(|(at, _)| {
        format[at + 1..]
            .trim_start_matches(|next: char| next.is_ascii_digit() || matches!(next, '-' | '.'))
            .starts_with('s')
    })
}

fn parse(text: &str) -> Option<(Conversion, usize)> {
    let mut conversion = Conversion {
        minus: false,
        plus: false,
        space: false,
        zero: false,
        alternative: false,
        width: 0,
        precision: None,
        size: None,
        letter: ' ',
    };
    let mut characters = text.char_indices().peekable();
    while let Some((_, flag)) = characters.next_if(|(_, next)| "-+ 0#".contains(*next)) {
        match flag {
            '-' => conversion.minus = true,
            '+' => conversion.plus = true,
            ' ' => conversion.space = true,
            '0' => conversion.zero = true,
            _ => conversion.alternative = true,
        }
    }
    conversion.width = number(&mut characters);
    if characters.next_if(|(_, next)| *next == '.').is_some() {
        conversion.precision = Some(number(&mut characters));
    }
    while let Some((_, modifier)) = characters.next_if(|(_, next)| "hlqjzt".contains(*next)) {
        conversion.size = Some(match (modifier, conversion.size) {
            ('h', Some(2)) => 1,
            ('h', _) => 2,
            _ => 8,
        });
    }
    let (at, letter) = characters.next()?;
    conversion.letter = letter;
    "diuxXocsfFeEgG"
        .contains(letter)
        .then(|| (conversion, at + letter.len_utf8()))
}

fn number(characters: &mut Peekable<CharIndices>) -> usize {
    let mut value = 0_usize;
    while let Some((_, digit)) = characters.next_if(|(_, next)| next.is_ascii_digit()) {
        let digit = digit.to_digit(10).unwrap_or(0) as usize;
        value = value.saturating_mul(10).saturating_add(digit);
    }
    value.min(WIDEST)
}

fn convert(conversion: &Conversion, argument: Argument, output: &mut Vec<u8>) {
    let (prefix, digits, numeric) = match argument {
        Argument::Integer { value, size } => {
            // A value narrower than an `int` was promoted by the caller.
            let size = conversion.size.unwrap_or(size.max(4)).min(size.max(4));
            let unsigned = if size == 8 {
                value
            } else {
                value & ((1 << (8 * size)) - 1)
            };
            let mut prefix = "";
            let digits = match conversion.letter {
                'c' => {
                    pad(conversion, &[unsigned.to_le_bytes()[0]], output);
                    return;
                }
                'x' | 'X' | 'o' => {
                    let nonzero = unsigned != 0 && conversion.alternative;
                    match conversion.letter {
                        'x' => {
                            prefix = if nonzero { "0x" } else { "" };
                            format!("{unsigned:x}")
                        }
                        'X' => {
                            prefix = if nonzero { "0X" } else { "" };
                            format!("{unsigned:X}")
                        }
                        _ => {
                            prefix = if nonzero { "0" } else { "" };
                            format!("{unsigned:o}")
                        }
                    }
                }
                'u' => unsigned.to_string(),
                _ => {
                    let signed = super::rules::extend(unsigned, size, false).cast_signed();
                    prefix = sign(conversion, signed < 0);
                    signed.unsigned_abs().to_string()
                }
            };
            let wanted = conversion.precision.unwrap_or(0);
            (prefix, format!("{digits:0>wanted$}"), true)
        }
        Argument::Float(value) => (
            sign(conversion, value.is_sign_negative()),
            float(conversion, value.abs()),
            true,
        ),
        Argument::Text(text) => {
            let length = conversion.precision.unwrap_or(text.len());
            ("", text.chars().take(length).collect(), false)
        }
    };
    let zeros = if numeric
        && conversion.zero
        && !conversion.minus
        && (conversion.precision.is_none() || matches!(argument, Argument::Float(_)))
    {
        conversion.width.saturating_sub(prefix.len() + digits.len())
    } else {
        0
    };
    let text = format!("{prefix}{}{digits}", "0".repeat(zeros));
    pad(conversion, text.as_bytes(), output);
}

const fn sign(conversion: &Conversion, negative: bool) -> &'static str {
    if negative {
        "-"
    } else if conversion.plus {
        "+"
    } else if conversion.space {
        " "
    } else {
        ""
    }
}

fn pad(conversion: &Conversion, text: &[u8], output: &mut Vec<u8>) {
    let blanks = std::iter::repeat_n(b' ', conversion.width.saturating_sub(text.len()));
    if conversion.minus {
        output.extend(text);
        output.extend(blanks);
    } else {
        output.extend(blanks);
        output.extend(text);
    }
}

fn float(conversion: &Conversion, value: f64) -> String {
    if !value.is_finite() {
        return if value.is_nan() { "nan" } else { "inf" }.into();
    }
    let precision = conversion.precision.unwrap_or(6);
    let exponential = |precision: usize| {
        let text = format!("{value:.precision$e}");
        let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        let exponent: i32 = exponent.parse().unwrap_or(0);
        (mantissa.to_owned(), exponent)
    };
    let write = |mantissa: &str, exponent: i32| {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{mantissa}e{sign}{:02}", exponent.unsigned_abs())
    };
    let text = match conversion.letter {
        'f' | 'F' => format!("{value:.precision$}"),
        'e' | 'E' => {
            let (mantissa, exponent) = exponential(precision);
            write(&mantissa, exponent)
        }
        _ => {
            let digits = precision.max(1);
            let (mantissa, exponent) = exponential(digits - 1);
            let shorten = |text: &str| {
                if text.contains('.') && !conversion.alternative {
                    text.trim_end_matches('0').trim_end_matches('.').to_owned()
                } else {
                    text.to_owned()
                }
            };
            let magnitude = i64::from(exponent);
            let digits = i64::try_from(digits).unwrap_or(i64::MAX);
            if magnitude < -4 || magnitude >= digits {
                write(&shorten(&mantissa), exponent)
            } else {
                let decimals = usize::try_from(digits - 1 - magnitude).unwrap_or(0);
                shorten(&format!("{value:.decimals$}"))
            }
        }
    };
    if conversion.letter.is_ascii_uppercase() {
        text.to_ascii_uppercase()
    } else {
        text
    }
}

/// Seconds since 1970 in the form of `asctime`, always in UTC.
pub(super) fn date(seconds: i64) -> String {
    const LAST: i64 = 0x3a_fff4_87cf;
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const FIRST: i64 = -62_167_219_200;
    if !(FIRST..=LAST).contains(&seconds) {
        return "*Invalid datetime*".into();
    }
    let days = seconds.div_euclid(86_400);
    let time = seconds.rem_euclid(86_400);
    let (year, month, day) = civil(days);
    let weekday = DAYS[usize::try_from(days.rem_euclid(7)).unwrap_or(0)];
    format!(
        "{weekday} {} {day:2} {:02}:{:02}:{:02} {year}",
        MONTHS[month],
        time / 3600,
        time / 60 % 60,
        time % 60
    )
}

/// A Windows file time: units of 100 ns since 1601.
pub(super) fn windows_date(value: u64) -> String {
    let seconds = i64::try_from(value / 10_000_000).unwrap_or(i64::MAX);
    date(seconds - 11_644_473_600)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Year, month from zero and day for days since 1970-01-01.
pub(crate) fn civil(days: i64) -> (i64, usize, i64) {
    // Years start in March here, so a leap day ends a year.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month + 2) / 5 + 1;
    let month = (month + 2) % 12;
    let year = year_of_era + era * 400 + i64::from(month < 2);
    (year, usize::try_from(month).unwrap_or(0), day)
}

pub(super) fn dos_date(value: u16) -> String {
    let month = match value >> 5 & 0xf {
        month @ 1..=12 => usize::from(month) - 1,
        _ => 0,
    };
    format!(
        "{} {:02} {}",
        MONTHS[month],
        value & 0x1f,
        1980 + (value >> 9)
    )
}

pub(super) fn dos_time(value: u16) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        value >> 11,
        value >> 5 & 0x3f,
        (value & 0x1f) * 2
    )
}

/// A GUID in its text form. The first three fields have the given byte order.
pub(super) fn guid(bytes: &[u8; 16], big_endian: bool) -> String {
    let [a, b, c, d, e, f, g, h, tail @ ..] = *bytes;
    let (first, second, third) = if big_endian {
        (
            u32::from_be_bytes([a, b, c, d]),
            u16::from_be_bytes([e, f]),
            u16::from_be_bytes([g, h]),
        )
    } else {
        (
            u32::from_le_bytes([a, b, c, d]),
            u16::from_le_bytes([e, f]),
            u16::from_le_bytes([g, h]),
        )
    };
    let node: String = tail[2..].iter().map(|byte| format!("{byte:02X}")).collect();
    format!(
        "{first:08X}-{second:04X}-{third:04X}-{:02X}{:02X}-{node}",
        tail[0], tail[1]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn printed(format: &str, argument: Argument) -> String {
        let mut output = Vec::new();
        print(format, argument, &mut output);
        String::from_utf8(output).expect("ASCII")
    }

    fn integer(format: &str, value: i64, size: usize) -> String {
        printed(
            format,
            Argument::Integer {
                value: value.cast_unsigned(),
                size,
            },
        )
    }

    #[test]
    fn integers_match_printf() {
        for (format, value, size, expected) in [
            ("v%d.", 7, 1, "v7."),
            ("%d", -1, 4, "-1"),
            ("%u", -1, 4, "4294967295"),
            ("%hhx", -1, 4, "ff"),
            ("%#4.4x", 0x1f, 2, "0x001f"),
            ("%#x", 0, 4, "0"),
            ("%08X", 0xbeef, 4, "0000BEEF"),
            ("%-5d|", 42, 4, "42   |"),
            ("%5.3d|", 42, 4, "  042|"),
            ("%#o", 8, 4, "010"),
            ("%c", 0x41, 1, "A"),
            ("%lld", i64::MIN, 8, "-9223372036854775808"),
            ("%#16.16llx", 0x12, 8, "0x0000000000000012"),
            ("100%% of %i", 3, 4, "100% of 3"),
            ("%+d", 3, 4, "+3"),
        ] {
            assert_eq!(integer(format, value, size), expected, "{format}");
        }
    }

    #[test]
    fn text_and_floats_match_printf() {
        assert_eq!(printed("(%.3s)", Argument::Text("abcdef")), "(abc)");
        assert_eq!(printed("%-4.4s|", Argument::Text("ab")), "ab  |");
        assert_eq!(printed("%5s|", Argument::Text("ab")), "   ab|");
        for (format, value, expected) in [
            ("%g", 1.5, "1.5"),
            ("%g", 100_000.0, "100000"),
            ("%g", 1_000_000.0, "1e+06"),
            ("%g", 0.0001, "0.0001"),
            ("%g", 0.000_01, "1e-05"),
            ("%.2f", 2.345_678, "2.35"),
            ("%f", -1.0, "-1.000000"),
            ("%e", 12345.678, "1.234568e+04"),
        ] {
            assert_eq!(
                printed(format, Argument::Float(value)),
                expected,
                "{format}"
            );
        }
    }

    #[test]
    fn dates_match_asctime() {
        assert_eq!(date(0), "Thu Jan  1 00:00:00 1970");
        assert_eq!(date(1_709_210_096), "Thu Feb 29 12:34:56 2024");
        assert_eq!(date(-1), "Wed Dec 31 23:59:59 1969");
        assert_eq!(date(i64::MAX), "*Invalid datetime*");
        assert_eq!(
            windows_date(132_223_104_000_000_000),
            "Wed Jan  1 00:00:00 2020"
        );
        assert_eq!(dos_date(0x5021), "Jan 01 2020");
        assert_eq!(dos_time(0xbf7d), "23:59:58");
    }

    #[test]
    fn guids_follow_the_byte_order() {
        let bytes = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
        assert_eq!(guid(&bytes, false), "03020100-0504-0706-0809-0A0B0C0D0E0F");
        assert_eq!(guid(&bytes, true), "00010203-0405-0607-0809-0A0B0C0D0E0F");
    }
}
