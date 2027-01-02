//! What the plugins `python` and `python-edit` send to Python, and what comes
//! back. `runtime.py` is the other side.

#[cfg(target_arch = "wasm32")]
pub mod guest;

/// The Python side, which runs the script of the user.
const RUNTIME: &str = include_str!("runtime.py");
const HEADER: &str = "hiewbie-python 1 ";
/// What a program gets as its standard input.
pub const MAX_INPUT: usize = 1024 * 1024;
/// The longest text of an answer. The bytes of a document come after it.
const MAX_TEXT: usize = 4 * 1024 * 1024;

pub struct Context<'a> {
    pub script: &'a str,
    pub answers: &'a str,
    pub cursor: u64,
    /// The marked block, as its first byte and its length.
    pub block: Option<(u64, u64)>,
    /// The script can propose other bytes.
    pub writes: bool,
}

#[derive(Debug, Default, Eq, PartialEq)]
pub struct Answer {
    pub text: Vec<String>,
    /// Places with a text: offset, length, text.
    pub findings: Vec<(u64, u64, String)>,
    /// Offsets with the new bytes.
    pub writes: Vec<(u64, Vec<u8>)>,
    /// The name and the length of the document that the script made.
    pub derived: Option<(String, u64)>,
    pub goto: Option<u64>,
    pub error: Option<String>,
}

/// A block from its first and its last byte to its first byte and its length.
#[must_use]
pub fn block(first: Option<u64>, last: Option<u64>) -> Option<(u64, u64)> {
    let (first, last) = first.zip(last)?;
    Some((first, last.checked_sub(first)?.checked_add(1)?))
}

fn literal(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for character in text.chars() {
        match character {
            ' '..='~' if character != '"' && character != '\\' => out.push(character),
            _ => out.push_str(&format!("\\U{:08X}", u32::from(character))),
        }
    }
    out.push('"');
    out
}

/// The program text for `python3 -I -`.
pub fn program(context: &Context<'_>) -> Result<String, String> {
    let (mark, size) = context.block.unwrap_or_default();
    let text = format!(
        "CONTEXT = {{\"offset\": {}, \"mark\": {mark}, \"size\": {size}, \"answers\": {}, \
         \"script\": \"script.py\", \"writes\": {}}}\nSCRIPT = {}\n{RUNTIME}",
        context.cursor,
        literal(context.answers),
        if context.writes { "True" } else { "False" },
        literal(context.script),
    );
    if text.len() > MAX_INPUT {
        return Err("the script is too long".into());
    }
    Ok(text)
}

fn number(text: &str) -> Option<u64> {
    text.parse().ok()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    let digit = |byte: u8| char::from(byte).to_digit(16);
    rest.is_empty().then_some(())?;
    pairs
        .iter()
        .map(|&[high, low]| Some((digit(high)? * 16 + digit(low)?) as u8))
        .collect()
}

/// Takes the output of Python apart as it comes: a line with two lengths, the
/// text, and the bytes of a document, which go on without a copy of them all.
#[derive(Default)]
pub struct Reader {
    /// The first line and the text.
    head: Vec<u8>,
    /// Where the text starts and ends in `head`, and the length of the document.
    lengths: Option<(usize, usize, u64)>,
    derived: u64,
}

impl Reader {
    /// Take the next part of the output, and give away the bytes of the document.
    pub fn push(&mut self, mut part: &[u8], mut derived: impl FnMut(&[u8])) -> Result<(), String> {
        const BROKEN: &str = "Python did not run the script";
        if self.lengths.is_none() {
            let end = part.iter().position(|&byte| byte == b'\n');
            let line;
            (line, part) = part.split_at(end.map_or(part.len(), |end| end + 1));
            self.head.extend_from_slice(line);
            if end.is_none() {
                // The first line is short.
                return (self.head.len() < 64).then_some(()).ok_or(BROKEN.into());
            }
            let line = std::str::from_utf8(&self.head).map_err(|_| BROKEN)?;
            let (text, bytes) = line
                .strip_prefix(HEADER)
                .and_then(|lengths| lengths.trim_end().split_once(' '))
                .ok_or(BROKEN)?;
            let text = text.parse::<usize>().ok().filter(|text| *text <= MAX_TEXT);
            let start = self.head.len();
            self.lengths = Some((
                start,
                start + text.ok_or(BROKEN)?,
                number(bytes).ok_or(BROKEN)?,
            ));
        }
        let (_, end, _) = self.lengths.ok_or(BROKEN)?;
        let (text, bytes) = part.split_at(part.len().min(end - self.head.len()));
        self.head.extend_from_slice(text);
        if !bytes.is_empty() {
            self.derived += bytes.len() as u64;
            derived(bytes);
        }
        Ok(())
    }

    /// What Python answered for a document of `length` bytes.
    pub fn finish(self, length: u64) -> Result<Answer, String> {
        let (start, end, derived) = self.lengths.ok_or("Python did not run the script")?;
        if self.head.len() != end || self.derived != derived {
            return Err("the answer of Python broke off".into());
        }
        let text =
            std::str::from_utf8(&self.head[start..]).map_err(|_| "Python printed no UTF-8 text")?;
        let mut answer = Answer::default();
        for line in text.lines() {
            let (kind, rest) = line.split_once(' ').unwrap_or((line, ""));
            if kind == "D" {
                answer.derived = Some((rest.into(), derived));
            } else {
                answer
                    .line(kind, rest, length)
                    .ok_or("Python gave an answer that this plugin does not know")?;
            }
        }
        if answer.derived.is_none() && derived != 0 {
            return Err("Python gave bytes without a name".into());
        }
        Ok(answer)
    }
}

impl Answer {
    fn line(&mut self, kind: &str, rest: &str, length: u64) -> Option<()> {
        let inside =
            |offset: u64, size: u64| offset.checked_add(size).is_some_and(|end| end <= length);
        match kind {
            "T" => self.text.push(rest.into()),
            "X" => self.error = Some(rest.into()),
            "G" => self.goto = Some(number(rest)?).filter(|offset| *offset < length),
            "N" => {
                let (offset, rest) = rest.split_once(' ')?;
                let (size, text) = rest.split_once(' ')?;
                let (offset, size) = (number(offset)?, number(size)?);
                inside(offset, size).then_some(())?;
                self.findings.push((offset, size, text.into()));
            }
            "W" => {
                let (offset, bytes) = rest.split_once(' ')?;
                let (offset, bytes) = (number(offset)?, from_hex(bytes)?);
                inside(offset, bytes.len() as u64).then_some(())?;
                self.writes.push((offset, bytes));
            }
            _ => return None,
        }
        Some(())
    }

    /// The changes without an overlap, in the order of the file. A later write
    /// replaces an earlier one.
    #[must_use]
    pub fn ranges(&self) -> Vec<(u64, Vec<u8>)> {
        let mut bytes = std::collections::BTreeMap::new();
        for (offset, new) in &self.writes {
            bytes.extend((*offset..).zip(new.iter().copied()));
        }
        let mut ranges: Vec<(u64, Vec<u8>)> = Vec::new();
        for (offset, byte) in bytes {
            match ranges.last_mut() {
                Some((start, range)) if *start + range.len() as u64 == offset => range.push(byte),
                _ => ranges.push((offset, vec![byte])),
            }
        }
        ranges
    }
}

#[cfg(test)]
mod tests;
