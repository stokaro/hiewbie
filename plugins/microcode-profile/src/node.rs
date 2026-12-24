//! A value of a profile with its place, so that every message names it.

use hiewbie_strict_json::Value;

/// Characters of a key or of a value in a message.
const MAX_QUOTED: usize = 32;

pub type Result<T> = std::result::Result<T, String>;

pub struct Node<'a> {
    value: &'a Value,
    path: String,
}

/// `text` as a message can show it.
pub fn shown(text: &str) -> String {
    let mut out: String = text
        .chars()
        .take(MAX_QUOTED)
        .map(|c| if matches!(c, ' '..='~') { c } else { '?' })
        .collect();
    if text.chars().nth(MAX_QUOTED).is_some() {
        out.push_str("...");
    }
    out
}

/// A number of a mask, a value, an address or a key: `0x` and up to 16 hex
/// digits.
pub fn hex(text: &str) -> Option<u64> {
    let digits = text.strip_prefix("0x")?;
    if digits.is_empty() || digits.len() > 16 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(digits, 16).ok()
}

impl<'a> Node<'a> {
    pub fn root(value: &'a Value) -> Self {
        Self {
            value,
            path: "$".into(),
        }
    }

    pub fn fail<T>(&self, reason: impl AsRef<str>) -> Result<T> {
        Err(format!("{}: {}", self.path, reason.as_ref()))
    }

    fn wrong<T>(&self, wanted: &str) -> Result<T> {
        self.fail(format!("it is {}, not {wanted}", self.value.kind()))
    }

    pub fn is_object(&self) -> bool {
        matches!(self.value, Value::Object(_))
    }

    /// The members of an object with any names, at most `most`.
    pub fn members(&self, most: usize) -> Result<Vec<(&'a str, Self)>> {
        let Value::Object(fields) = self.value else {
            return self.wrong("an object");
        };
        if fields.len() > most {
            return self.fail(format!("more than {most} entries"));
        }
        Ok(fields
            .iter()
            .map(|(name, value)| {
                let path = format!("{}.{}", self.path, shown(name));
                (name.as_str(), Node { value, path })
            })
            .collect())
    }

    /// The members of an object, which can only have these names.
    pub fn object<const N: usize>(&self, names: [&str; N]) -> Result<[Option<Self>; N]> {
        let mut found = [const { None }; N];
        for (name, node) in self.members(usize::MAX)? {
            match names.iter().position(|known| *known == name) {
                Some(index) => found[index] = Some(node),
                None => return self.fail(format!("it has an unknown field \"{}\"", shown(name))),
            }
        }
        Ok(found)
    }

    /// A member that must be there.
    pub fn need(&self, member: Option<Self>, name: &str) -> Result<Self> {
        member.map_or_else(|| self.fail(format!("it has no field \"{name}\"")), Ok)
    }

    pub fn list(&self, least: usize, most: usize) -> Result<Vec<Self>> {
        let Value::List(items) = self.value else {
            return self.wrong("a list");
        };
        if items.len() < least {
            return self.fail("the list is empty");
        }
        if items.len() > most {
            return self.fail(format!("more than {most} items"));
        }
        Ok(items
            .iter()
            .enumerate()
            .map(|(index, value)| Node {
                value,
                path: format!("{}[{index}]", self.path),
            })
            .collect())
    }

    pub fn text(&self) -> Result<&'a str> {
        match self.value {
            Value::Text(text) => Ok(text),
            _ => self.wrong("text"),
        }
    }

    /// Text that a row or a heading can show.
    pub fn label(&self, most: usize) -> Result<&'a str> {
        let text = self.text()?;
        if text.is_empty() || text.len() > most || !text.bytes().all(|b| matches!(b, b' '..=b'~')) {
            return self.fail(format!("it needs 1 to {most} printable ASCII characters"));
        }
        if text.trim() != text {
            return self.fail("it has a space at an end");
        }
        Ok(text)
    }

    /// One of the listed words. The first one is the default.
    pub fn choice<T: Copy>(node: Option<Self>, words: &[(&str, T)]) -> Result<T> {
        let Some(node) = node else {
            return Ok(words[0].1);
        };
        let text = node.text()?;
        if let Some((_, value)) = words.iter().find(|(word, _)| *word == text) {
            return Ok(*value);
        }
        let known: Vec<_> = words.iter().map(|(word, _)| *word).collect();
        node.fail(format!("\"{}\" is not {}", shown(text), known.join(" or ")))
    }

    pub fn number(&self, least: u64, most: u64) -> Result<u64> {
        match self.value {
            Value::Integer(number) if (least..=most).contains(number) => Ok(*number),
            Value::Integer(_) | Value::Number => {
                self.fail(format!("it is not a whole number from {least} to {most}"))
            }
            _ => self.wrong("a number"),
        }
    }

    /// A number of at most `bits` bits, written as text such as `"0x1F"`. A
    /// JSON number is not exact beyond 53 bits in some programs.
    pub fn wide(&self, bits: u32) -> Result<u64> {
        let text = self.text()?;
        let Some(number) = hex(text) else {
            return self.fail("it needs 0x and up to 16 hex digits");
        };
        if bits < 64 && number >> bits != 0 {
            return self.fail(format!("{} has more than {bits} bits", shown(text)));
        }
        Ok(number)
    }
}
