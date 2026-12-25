//! The JSON that the plugins need: a strict reader for the profile files of
//! users, and the escaping of written values. A dependency would add its own
//! notices to a package of one file.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt::Write;

const MAX_DEPTH: usize = 16;
/// Values of one document. A list of single digits would otherwise need
/// sixteen times the memory of its text, more than a plugin has.
const MAX_VALUES: usize = 65_536;
/// Fields of an object among which a search in order is faster than a set.
const FEW_FIELDS: usize = 16;

/// A value of a document. Text without an escape is a part of the document,
/// because a plugin pays for each small allocation.
#[derive(Clone, Debug, PartialEq)]
pub enum Value<'a> {
    Null,
    Bool(bool),
    /// A number without a sign, a fraction or an exponent.
    Integer(u64),
    /// Any other number. No profile takes one.
    Number,
    Text(Cow<'a, str>),
    List(Vec<Self>),
    Object(Vec<(Cow<'a, str>, Self)>),
}

impl Value<'_> {
    /// What the value is, for a message.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "a boolean",
            Self::Integer(_) | Self::Number => "a number",
            Self::Text(_) => "text",
            Self::List(_) => "a list",
            Self::Object(_) => "an object",
        }
    }
}

/// Read one JSON document.
///
/// # Errors
///
/// What is wrong and in which line.
pub fn parse(bytes: &[u8]) -> Result<Value<'_>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "it is not UTF-8".to_owned())?;
    let mut reader = Reader {
        text,
        at: 0,
        values: 0,
    };
    let value = reader.value(0)?;
    reader.space();
    if reader.at != text.len() {
        return Err(reader.fail("text after the end of the document"));
    }
    Ok(value)
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    values: usize,
}

impl<'a> Reader<'a> {
    fn fail(&self, what: &str) -> String {
        let line = self.text[..self.at].matches('\n').count() + 1;
        format!("{what} at line {line}")
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.at += 1;
        }
    }

    fn take(&mut self, byte: u8) -> bool {
        self.space();
        let found = self.peek() == Some(byte);
        self.at += usize::from(found);
        found
    }

    fn value(&mut self, depth: usize) -> Result<Value<'a>, String> {
        if depth > MAX_DEPTH {
            return Err(self.fail("too many nested values"));
        }
        self.values += 1;
        if self.values > MAX_VALUES {
            return Err(self.fail("more than 65536 values"));
        }
        self.space();
        match self.peek() {
            Some(b'"') => self.string().map(Value::Text),
            Some(b'{') => {
                self.at += 1;
                self.object(depth)
            }
            Some(b'[') => {
                self.at += 1;
                self.list(depth)
            }
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => {
                for (word, value) in [
                    ("null", Value::Null),
                    ("true", Value::Bool(true)),
                    ("false", Value::Bool(false)),
                ] {
                    if self.text[self.at..].starts_with(word) {
                        self.at += word.len();
                        return Ok(value);
                    }
                }
                Err(self.fail("expected a value"))
            }
        }
    }

    fn list(&mut self, depth: usize) -> Result<Value<'a>, String> {
        let mut items = Vec::new();
        if self.take(b']') {
            return Ok(Value::List(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            if self.take(b']') {
                return Ok(Value::List(items));
            }
            if !self.take(b',') {
                return Err(self.fail("expected , or ]"));
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value<'a>, String> {
        let mut fields: Vec<(Cow<'a, str>, Value<'a>)> = Vec::new();
        let mut names = BTreeSet::new();
        if self.take(b'}') {
            return Ok(Value::Object(fields));
        }
        loop {
            self.space();
            let name = self.string()?;
            // Most objects have a few fields, and a set costs more than the
            // comparisons.
            let known = if fields.len() < FEW_FIELDS {
                fields.iter().any(|(known, _)| *known == name)
            } else {
                if names.is_empty() {
                    names.extend(fields.iter().map(|(known, _)| known.clone()));
                }
                !names.insert(name.clone())
            };
            if known {
                return Err(self.fail(&format!("the field {} appears twice", quoted(&name))));
            }
            if !self.take(b':') {
                return Err(self.fail("expected :"));
            }
            fields.push((name, self.value(depth + 1)?));
            if self.take(b'}') {
                return Ok(Value::Object(fields));
            }
            if !self.take(b',') {
                return Err(self.fail("expected , or }"));
            }
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.at;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        self.at - start
    }

    fn number(&mut self) -> Result<Value<'a>, String> {
        let start = self.at;
        let negative = self.peek() == Some(b'-');
        self.at += usize::from(negative);
        let first = self.peek();
        let whole = self.digits();
        if whole == 0 || (whole > 1 && first == Some(b'0')) {
            return Err(self.fail("invalid number"));
        }
        let mut integer = !negative;
        if self.peek() == Some(b'.') {
            self.at += 1;
            integer = false;
            if self.digits() == 0 {
                return Err(self.fail("invalid number"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.at += 1;
            integer = false;
            self.at += usize::from(matches!(self.peek(), Some(b'+' | b'-')));
            if self.digits() == 0 {
                return Err(self.fail("invalid number"));
            }
        }
        Ok(if integer {
            self.text[start..self.at]
                .parse()
                .map_or(Value::Number, Value::Integer)
        } else {
            Value::Number
        })
    }

    fn string(&mut self) -> Result<Cow<'a, str>, String> {
        if self.peek() != Some(b'"') {
            return Err(self.fail("expected text in quotes"));
        }
        self.at += 1;
        let mut value = Cow::Borrowed("");
        loop {
            // The bytes of a character that has more than one are above 7Fh,
            // so a part always ends between characters.
            let start = self.at;
            let part = self.text.as_bytes()[start..]
                .iter()
                .take_while(|byte| !matches!(byte, b'"' | b'\\' | 0..=0x1f))
                .count();
            self.at += part;
            // The first part, which is most often the only one, is no copy.
            value += &self.text[start..self.at];
            let end = self.peek();
            self.at += usize::from(end.is_some());
            match end {
                Some(b'"') => return Ok(value),
                Some(b'\\') => value.to_mut().push(self.escape()?),
                Some(_) => return Err(self.fail("a control character in text")),
                None => return Err(self.fail("text without its closing quote")),
            }
        }
    }

    fn escape(&mut self) -> Result<char, String> {
        let code = self.peek();
        self.at += usize::from(code.is_some_and(|byte| byte.is_ascii()));
        Ok(match code {
            Some(byte @ (b'"' | b'\\' | b'/')) => char::from(byte),
            Some(b'b') => '\u{8}',
            Some(b'f') => '\u{c}',
            Some(b'n') => '\n',
            Some(b'r') => '\r',
            Some(b't') => '\t',
            Some(b'u') => {
                let first = self.unit()?;
                let units = if (0xd800..0xdc00).contains(&first) {
                    if !self.text[self.at..].starts_with("\\u") {
                        return Err(self.fail("an incomplete surrogate pair"));
                    }
                    self.at += 2;
                    vec![first, self.unit()?]
                } else {
                    vec![first]
                };
                match char::decode_utf16(units).next() {
                    Some(Ok(character)) => character,
                    _ => return Err(self.fail("an invalid surrogate pair")),
                }
            }
            _ => return Err(self.fail("an unknown escape")),
        })
    }

    fn unit(&mut self) -> Result<u16, String> {
        let digits = self
            .text
            .get(self.at..self.at + 4)
            .filter(|digits| digits.bytes().all(|digit| digit.is_ascii_hexdigit()))
            .ok_or_else(|| self.fail("an escape needs four hex digits"))?;
        self.at += 4;
        u16::from_str_radix(digits, 16).map_err(|_| self.fail("an invalid escape"))
    }
}

/// The fields of an object. Each is taken once, and [`Fields::finish`]
/// refuses those that nobody asked for.
pub struct Fields<'a> {
    owner: String,
    fields: Vec<(Cow<'a, str>, Value<'a>)>,
}

impl<'a> Fields<'a> {
    pub fn new(value: Value<'a>, owner: &str) -> Result<Self, String> {
        match value {
            Value::Object(fields) => Ok(Self {
                owner: owner.to_owned(),
                fields,
            }),
            other => Err(format!("{owner} is {}, not an object", other.kind())),
        }
    }

    /// A field that may be missing. `null` counts as missing.
    pub fn optional(&mut self, name: &str) -> Option<Value<'a>> {
        let at = self.fields.iter().position(|(known, _)| known == name)?;
        Some(self.fields.remove(at).1).filter(|value| *value != Value::Null)
    }

    pub fn take(&mut self, name: &str) -> Result<Value<'a>, String> {
        self.optional(name)
            .ok_or_else(|| format!("{} has no {name}", self.owner))
    }

    pub fn text(&mut self, name: &str) -> Result<String, String> {
        match self.take(name)? {
            Value::Text(text) => Ok(text.into_owned()),
            other => Err(self.wrong(name, &other, "text")),
        }
    }

    pub fn number<T: TryFrom<u64>>(&mut self, name: &str) -> Result<T, String> {
        let value = self.take(name)?;
        number(&value).ok_or_else(|| self.wrong(name, &value, "a whole number in its range"))
    }

    pub fn list(&mut self, name: &str) -> Result<Vec<Value<'a>>, String> {
        match self.take(name)? {
            Value::List(items) => Ok(items),
            other => Err(self.wrong(name, &other, "a list")),
        }
    }

    fn wrong(&self, name: &str, found: &Value<'_>, wanted: &str) -> String {
        format!("{name} of {} is {}, not {wanted}", self.owner, found.kind())
    }

    pub fn finish(self) -> Result<(), String> {
        match self.fields.first() {
            Some((name, _)) => Err(format!("{} has an unknown field {name}", self.owner)),
            None => Ok(()),
        }
    }
}

pub fn number<T: TryFrom<u64>>(value: &Value<'_>) -> Option<T> {
    match value {
        Value::Integer(number) => T::try_from(*number).ok(),
        _ => None,
    }
}

/// A list of `N` numbers, such as the parts of a color.
pub fn numbers<const N: usize>(value: &Value<'_>) -> Option<[u8; N]> {
    let Value::List(items) = value else {
        return None;
    };
    let bytes = items.iter().map(number).collect::<Option<Vec<u8>>>()?;
    bytes.try_into().ok()
}

/// `text` in quotes.
pub fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\0'..='\u{1f}' => {
                let _ = write!(out, "\\u{:04x}", u32::from(character));
            }
            _ => out.push(character),
        }
    }
    out.push('"');
    out
}

/// An object from names and values that are JSON already.
pub fn object<'a>(fields: impl IntoIterator<Item = (&'a str, String)>) -> String {
    let fields = fields
        .into_iter()
        .map(|(name, value)| format!("{}:{value}", quoted(name)))
        .collect::<Vec<_>>();
    format!("{{{}}}", fields.join(","))
}

/// A list of values that are JSON already.
pub fn list(items: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", items.into_iter().collect::<Vec<_>>().join(","))
}

pub fn optional(value: Option<impl ToString>) -> String {
    value.map_or_else(|| "null".into(), |value| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_escapes_and_numbers_follow_the_grammar() {
        let text = r#" {"a":[1, 0, -1, 2.5, 1e3, 99999999999999999999],
            "b":"x\"\\\/\b\f\n\r\t\u00e9\ud83d\ude00", "c":{"d":null,"e":true,"f":false}} "#;
        let Value::Object(fields) = parse(text.as_bytes()).unwrap() else {
            panic!("not an object");
        };
        assert_eq!(
            fields[0].1,
            Value::List(vec![
                Value::Integer(1),
                Value::Integer(0),
                Value::Number,
                Value::Number,
                Value::Number,
                Value::Number,
            ])
        );
        assert_eq!(
            fields[1].1,
            Value::Text("x\"\\/\u{8}\u{c}\n\r\t\u{e9}\u{1f600}".into())
        );
    }

    #[test]
    fn malformed_documents_are_refused_with_a_line() {
        for text in [
            "",
            "{",
            "[1,]",
            "[1 2]",
            "{\"a\" 1}",
            "{\"a\":1,\"a\":2}",
            "{a:1}",
            "01",
            "-",
            "1.",
            "1e",
            "\"\u{1}\"",
            "\"\\x\"",
            "\"\\u12\"",
            "\"\\ud800\"",
            "\"\\ud800\\u0041\"",
            "\"open",
            "nul",
            "1 1",
            "\"\\\u{e9}\"",
        ] {
            assert!(parse(text.as_bytes()).is_err(), "{text}");
        }
        assert!(parse(&[0xff]).is_err());
        assert!(parse("[".repeat(40).as_bytes()).is_err());
        assert!(parse(b"[\n\n?]").unwrap_err().ends_with("line 3"));
        assert_eq!(
            parse(b"{\"a\":1,\n\"a\":2}").unwrap_err(),
            "the field \"a\" appears twice at line 2"
        );
        let many = |count: usize| format!("[{}0]", "0,".repeat(count - 2));
        assert!(parse(many(65_536).as_bytes()).is_ok());
        assert!(parse(many(65_537).as_bytes()).is_err());
    }

    #[test]
    fn a_field_that_appears_twice_is_found_among_few_and_many() {
        for count in [2, FEW_FIELDS, FEW_FIELDS + 1, 100] {
            for (first, second) in [(0, 1), (0, count - 1), (count - 2, count - 1)] {
                let fields: Vec<_> = (0..count)
                    .map(|at| format!("\"{}\":0", if at == second { first } else { at }))
                    .collect();
                assert_eq!(
                    parse(format!("{{{}}}", fields.join(",")).as_bytes()).unwrap_err(),
                    format!("the field \"{first}\" appears twice at line 1"),
                    "{count}"
                );
            }
            let fields: Vec<_> = (0..count).map(|at| format!("\"{at}\":0")).collect();
            assert!(parse(format!("{{{}}}", fields.join(",")).as_bytes()).is_ok());
        }
    }

    #[test]
    fn written_text_reads_back() {
        let text = "a\"b\\c\n\u{1}\u{e9}";
        let json = object([("k", list([quoted(text), optional(None::<u8>)]))]);
        let Value::Object(fields) = parse(json.as_bytes()).unwrap() else {
            panic!("not an object");
        };
        assert_eq!(
            fields[0].1,
            Value::List(vec![Value::Text(text.into()), Value::Null])
        );
    }
}
