//! The part of YAML that `.ksy` files use: block and flow collections, plain,
//! quoted and block scalars, and comments. Anchors, tags and several documents
//! are refused with their line.

const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub line: usize,
    pub data: Data,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    Null,
    /// A scalar, and whether it had quotes.
    Scalar(String, bool),
    List(Vec<Node>),
    Map(Vec<(String, Node)>),
}

pub type Result<T> = std::result::Result<T, String>;

impl Node {
    pub fn fail<T>(&self, reason: impl std::fmt::Display) -> Result<T> {
        Err(format!("line {}: {reason}", self.line))
    }

    pub fn text(&self) -> Result<&str> {
        match &self.data {
            Data::Scalar(text, _) => Ok(text),
            _ => self.fail("expected one value"),
        }
    }

    pub fn map(&self) -> Result<&[(String, Node)]> {
        match &self.data {
            Data::Map(entries) => Ok(entries),
            Data::Null => Ok(&[]),
            _ => self.fail("expected keys with values"),
        }
    }

    pub fn list(&self) -> Result<&[Node]> {
        match &self.data {
            Data::List(items) => Ok(items),
            Data::Null => Ok(&[]),
            _ => self.fail("expected a list"),
        }
    }

    pub fn get(&self, key: &str) -> Option<&Node> {
        match &self.data {
            Data::Map(entries) => entries
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, node)| node),
            _ => None,
        }
    }
}

struct Line<'a> {
    number: usize,
    indent: usize,
    /// Without the indentation, a comment and spaces at the end.
    text: &'a str,
    /// The whole line, for block scalars.
    raw: &'a str,
}

/// The place where a comment begins, outside quotes.
fn without_comment(text: &str) -> &str {
    let mut quote = None;
    let mut before = ' ';
    let mut escaped = false;
    for (at, character) in text.char_indices() {
        match quote {
            Some('"') if escaped => escaped = false,
            Some('"') if character == '\\' => escaped = true,
            Some(open) if character == open => quote = None,
            Some(_) => {}
            // A quote inside a word is an ordinary character.
            None if matches!(character, '"' | '\'') && " [{,:-(".contains(before) => {
                quote = Some(character);
            }
            None if character == '#' && before.is_whitespace() => return text[..at].trim_end(),
            None => {}
        }
        before = character;
    }
    text.trim_end()
}

pub fn parse(text: &str) -> Result<Node> {
    let mut lines = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let number = index + 1;
        let body = raw.trim_start_matches(' ');
        if body.starts_with('\t') {
            return Err(format!("line {number}: a tab cannot indent a line"));
        }
        let mut text = without_comment(body);
        if raw.starts_with("---") || raw.starts_with("%") {
            if lines.iter().any(|line: &Line<'_>| !line.text.is_empty()) {
                return Err(format!("line {number}: a second document is not supported"));
            }
            text = "";
        }
        lines.push(Line {
            number,
            indent: raw.len() - body.len(),
            text,
            raw,
        });
    }
    let mut parser = Parser { lines, at: 0 };
    parser.skip_empty();
    let Some(first) = parser.lines.get(parser.at) else {
        return Err("the file is empty".into());
    };
    let indent = first.indent;
    let node = parser.block(indent, 0)?;
    parser.skip_empty();
    match parser.lines.get(parser.at) {
        Some(line) => Err(format!("line {}: wrong indentation", line.number)),
        None => Ok(node),
    }
}

struct Parser<'a> {
    lines: Vec<Line<'a>>,
    at: usize,
}

/// Split `key: value` outside quotes and brackets.
fn key_and_value(text: &str) -> Option<(&str, &str)> {
    if let Some(quote @ ('"' | '\'')) = text.chars().next() {
        let end = text[1..].find(quote)? + 2;
        let rest = text[end..].strip_prefix(':')?;
        return (rest.is_empty() || rest.starts_with(' ')).then(|| (&text[..end], rest.trim()));
    }
    if text.starts_with(['[', '{']) {
        return None;
    }
    let at = text
        .match_indices(':')
        .map(|(at, _)| at)
        .find(|at| text[at + 1..].is_empty() || text[at + 1..].starts_with(' '))?;
    Some((text[..at].trim_end(), text[at + 1..].trim()))
}

impl<'a> Parser<'a> {
    fn skip_empty(&mut self) {
        while self
            .lines
            .get(self.at)
            .is_some_and(|line| line.text.is_empty())
        {
            self.at += 1;
        }
    }

    fn peek(&mut self) -> Option<(usize, usize, &'a str)> {
        self.skip_empty();
        let line = self.lines.get(self.at)?;
        Some((line.number, line.indent, line.text))
    }

    /// The collection whose lines have this indentation.
    fn block(&mut self, indent: usize, depth: usize) -> Result<Node> {
        let Some((line, _, text)) = self.peek() else {
            return Err("the file ends too early".into());
        };
        if depth > MAX_DEPTH {
            return Err(format!("line {line}: more than {MAX_DEPTH} levels"));
        }
        if text == "-" || text.starts_with("- ") {
            return self.items(indent, depth);
        }
        if key_and_value(text).is_none() {
            self.at += 1;
            return self.value(text, line, indent, depth);
        }
        let mut entries: Vec<(String, Node)> = Vec::new();
        while let Some((number, at, text)) = self.peek() {
            if at < indent {
                break;
            }
            let Some((key, value)) = key_and_value(text).filter(|_| at == indent) else {
                return Err(format!("line {number}: expected a key and a colon"));
            };
            let key = match scalar(key, number)?.data {
                Data::Scalar(key, _) => key,
                _ => String::new(),
            };
            if entries.iter().any(|(name, _)| *name == key) {
                return Err(format!("line {number}: {key} is there twice"));
            }
            self.at += 1;
            let value = self.value(value, number, indent, depth)?;
            entries.push((key, value));
        }
        Ok(Node {
            line,
            data: Data::Map(entries),
        })
    }

    fn items(&mut self, indent: usize, depth: usize) -> Result<Node> {
        let mut items = Vec::new();
        let first = self.peek().map_or(0, |(line, ..)| line);
        while let Some((number, at, text)) = self.peek() {
            if at != indent || !(text == "-" || text.starts_with("- ")) {
                if at > indent {
                    return Err(format!("line {number}: wrong indentation"));
                }
                break;
            }
            let rest = text[1..].trim_start();
            if rest.is_empty() {
                self.at += 1;
                items.push(self.value("", number, indent, depth)?);
            } else if rest.starts_with("- ") || key_and_value(rest).is_some() {
                // The rest of the line is the first line of a collection.
                let inner = indent + text.len() - rest.len();
                let line = &mut self.lines[self.at];
                line.indent = inner;
                line.text = rest;
                items.push(self.block(inner, depth + 1)?);
            } else {
                self.at += 1;
                items.push(self.value(rest, number, indent, depth)?);
            }
        }
        Ok(Node {
            line: first,
            data: Data::List(items),
        })
    }

    /// A value behind a key or a dash, and the lines that belong to it.
    fn value(&mut self, text: &str, line: usize, indent: usize, depth: usize) -> Result<Node> {
        if text.is_empty() {
            return match self.peek() {
                Some((_, at, _)) if at > indent => self.block(at, depth + 1),
                // A list may have the indentation of its key.
                Some((_, at, text)) if at == indent && text.starts_with("- ") => {
                    let owner = self.lines[..self.at]
                        .iter()
                        .rev()
                        .find(|line| !line.text.is_empty());
                    if owner.is_some_and(|line| line.text.starts_with("- ") || line.text == "-") {
                        return Ok(Node {
                            line,
                            data: Data::Null,
                        });
                    }
                    self.items(at, depth + 1)
                }
                _ => Ok(Node {
                    line,
                    data: Data::Null,
                }),
            };
        }
        if text.starts_with(['|', '>']) {
            return self.block_scalar(text, line, indent);
        }
        let mut whole = text.to_owned();
        if text.starts_with(['[', '{']) {
            while !balanced(&whole) {
                let Some(next) = self.lines.get(self.at) else {
                    return Err(format!("line {line}: a bracket is not closed"));
                };
                whole.push(' ');
                whole.push_str(next.text);
                self.at += 1;
            }
            let mut flow = Flow { rest: &whole, line };
            let node = flow.node(depth)?;
            if !flow.rest.trim().is_empty() {
                return Err(format!("line {line}: text behind the closing bracket"));
            }
            return Ok(node);
        }
        // The next lines of a plain or quoted scalar are deeper than its key.
        while let Some((_, at, next)) = self.peek()
            && at > indent
        {
            whole.push(' ');
            whole.push_str(next);
            self.at += 1;
        }
        scalar(&whole, line)
    }

    fn block_scalar(&mut self, text: &str, line: usize, indent: usize) -> Result<Node> {
        let folded = text.starts_with('>');
        let mut lines = Vec::new();
        let mut inner = None;
        while let Some(next) = self.lines.get(self.at) {
            let blank = next.raw.trim().is_empty();
            if !blank && next.indent <= indent {
                break;
            }
            if !blank {
                inner.get_or_insert(next.indent);
            }
            let start = inner.unwrap_or(0).min(next.raw.len());
            lines.push(next.raw.get(start..).unwrap_or("").trim_end());
            self.at += 1;
        }
        let text = lines.join(if folded { " " } else { "\n" });
        Ok(Node {
            line,
            data: Data::Scalar(text.trim_end().to_owned(), true),
        })
    }
}

fn balanced(text: &str) -> bool {
    let mut depth = 0usize;
    let mut quote = None;
    for character in text.chars() {
        match (quote, character) {
            (Some(open), _) if character == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(character),
            (None, '[' | '{') => depth += 1,
            (None, ']' | '}') => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    depth == 0
}

fn scalar(text: &str, line: usize) -> Result<Node> {
    let fail = |reason: &str| Err(format!("line {line}: {reason}"));
    let quoted = match text.chars().next() {
        Some('\'') => {
            let Some(inner) = text[1..].strip_suffix('\'') else {
                return fail("a quote is not closed");
            };
            Some(inner.replace("''", "'"))
        }
        Some('"') => {
            let Some(inner) = text[1..].strip_suffix('"') else {
                return fail("a quote is not closed");
            };
            match unescape(inner) {
                Some(text) => Some(text),
                None => return fail("an unknown escape in quotes"),
            }
        }
        Some('&' | '*' | '!') => return fail("anchors and tags are not supported"),
        Some('@' | '`' | '%') => return fail("a value cannot begin with this character"),
        _ => None,
    };
    let data = match quoted {
        Some(text) => Data::Scalar(text, true),
        None if matches!(text, "" | "~" | "null") => Data::Null,
        None => Data::Scalar(text.to_owned(), false),
    };
    Ok(Node { line, data })
}

/// The escapes of a string in double quotes, which expressions have as well.
pub fn unescape(text: &str) -> Option<String> {
    let mut result = String::new();
    let mut rest = text.chars();
    while let Some(character) = rest.next() {
        if character != '\\' {
            result.push(character);
            continue;
        }
        result.push(match rest.next()? {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            '0' => '\0',
            'a' => '\x07',
            'b' => '\x08',
            'e' => '\x1b',
            'f' => '\x0c',
            'v' => '\x0b',
            'x' => code(&mut rest, 2)?,
            'u' => code(&mut rest, 4)?,
            other @ ('\\' | '"' | '\'' | '/' | ' ') => other,
            _ => return None,
        });
    }
    Some(result)
}

fn code(rest: &mut std::str::Chars<'_>, digits: usize) -> Option<char> {
    let mut value = 0;
    for _ in 0..digits {
        value = value * 16 + rest.next()?.to_digit(16)?;
    }
    char::from_u32(value)
}

/// `[a, b]` and `{a: b}`.
struct Flow<'a> {
    rest: &'a str,
    line: usize,
}

impl Flow<'_> {
    fn node(&mut self, depth: usize) -> Result<Node> {
        let line = self.line;
        if depth > MAX_DEPTH {
            return Err(format!("line {line}: more than {MAX_DEPTH} levels"));
        }
        self.rest = self.rest.trim_start();
        let close = match self.rest.chars().next() {
            Some('[') => ']',
            Some('{') => '}',
            _ => {
                let end = self.word_end();
                let (word, rest) = self.rest.split_at(end);
                self.rest = rest;
                return scalar(word.trim(), line);
            }
        };
        self.rest = &self.rest[1..];
        let (mut items, mut entries) = (Vec::new(), Vec::new());
        loop {
            self.rest = self.rest.trim_start();
            if let Some(rest) = self.rest.strip_prefix(close) {
                self.rest = rest;
                break;
            }
            if close == '}' {
                let end = self.key_end();
                let (key, rest) = self.rest.split_at(end);
                let Some(rest) = rest.strip_prefix(':') else {
                    return Err(format!("line {line}: expected a key and a colon"));
                };
                self.rest = rest;
                let Data::Scalar(key, _) = scalar(key.trim(), line)?.data else {
                    return Err(format!("line {line}: a key is empty"));
                };
                entries.push((key, self.node(depth + 1)?));
            } else {
                items.push(self.node(depth + 1)?);
            }
            self.rest = self.rest.trim_start();
            if let Some(rest) = self.rest.strip_prefix(',') {
                self.rest = rest;
            } else if !self.rest.starts_with(close) {
                return Err(format!("line {line}: expected a comma or {close}"));
            }
        }
        let data = if close == ']' {
            Data::List(items)
        } else {
            Data::Map(entries)
        };
        Ok(Node { line, data })
    }

    fn word_end(&self) -> usize {
        self.end_at(&[',', ']', '}'])
    }

    fn key_end(&self) -> usize {
        self.end_at(&[':', ',', ']', '}'])
    }

    fn end_at(&self, ends: &[char]) -> usize {
        let mut quote = None;
        for (at, character) in self.rest.char_indices() {
            match quote {
                Some(open) if character == open => quote = None,
                Some(_) => {}
                None if matches!(character, '"' | '\'') => quote = Some(character),
                None if ends.contains(&character) => return at,
                None => {}
            }
        }
        self.rest.len()
    }
}
