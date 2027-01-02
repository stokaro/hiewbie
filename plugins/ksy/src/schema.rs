//! The types of a `.ksy` description. What this plugin cannot follow is
//! refused here with its line, before it reads a byte of the document.

use std::collections::HashMap;

use crate::expr::{self, Expr};
use crate::yaml::{Data, Node, Result};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Endian {
    Little,
    Big,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Encoding {
    Ascii,
    Utf8,
    Latin1,
    Utf16(Endian),
    /// Another one: its ASCII part is right, and the rest is not.
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Bytes,
    Unsigned(u8, Option<Endian>),
    Signed(u8, Option<Endian>),
    Float(u8, Option<Endian>),
    Bits(u8, Option<Endian>),
    Text,
    /// A path of type names and the values of its parameters.
    User(Vec<String>, Vec<Expr>),
    /// The first case whose value is equal, or the one without a value.
    Switch(Expr, Vec<(Option<Expr>, Kind)>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Repeat {
    Once,
    ToEnd,
    Times(Expr),
    Until(Expr),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Check {
    Equal(Expr),
    Range(Option<Expr>, Option<Expr>),
    AnyOf(Vec<Expr>),
    True(Expr),
    InEnum,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attribute {
    pub id: String,
    pub kind: Kind,
    /// The words of the description for the type.
    pub name: String,
    pub repeat: Repeat,
    pub condition: Option<Expr>,
    pub size: Option<Expr>,
    pub to_end: bool,
    pub contents: Option<Vec<u8>>,
    pub terminator: Option<u8>,
    pub include: bool,
    pub consume: bool,
    pub end_is_error: bool,
    pub padding: Option<u8>,
    pub encoding: Option<(String, Encoding)>,
    pub enumeration: Option<Vec<String>>,
    pub check: Option<Check>,
    pub position: Option<Expr>,
    pub stream: Option<Expr>,
    /// A calculated value, which has no bytes.
    pub value: Option<Expr>,
}

#[derive(Debug, Default)]
pub struct Type {
    pub name: String,
    pub parent: Option<usize>,
    pub parameters: Vec<String>,
    pub fields: Vec<Attribute>,
    pub instances: Vec<Attribute>,
    pub types: HashMap<String, usize>,
    pub enums: HashMap<String, usize>,
    pub endian: Option<Endian>,
    pub bit_endian: Option<Endian>,
    pub encoding: Option<(String, Encoding)>,
}

#[derive(Debug, Default)]
pub struct Schema {
    /// The first one is the whole file.
    pub types: Vec<Type>,
    pub enums: Vec<HashMap<i128, String>>,
}

const MAX_TYPES: usize = 2048;
/// Keys that only describe the format for a reader.
const WORDS: [&str; 3] = ["doc", "doc-ref", "title"];

fn is_comment(key: &str) -> bool {
    key.starts_with('-') || WORDS.contains(&key)
}

fn expression(node: &Node) -> Result<Expr> {
    match &node.data {
        Data::Scalar(text, _) => expr::parse(text).or_else(|reason| node.fail(reason)),
        _ => node.fail("expected an expression"),
    }
}

fn flag(node: &Node) -> Result<bool> {
    match node.text()? {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => node.fail("expected true or false"),
    }
}

fn byte(node: &Node) -> Result<u8> {
    match expression(node)? {
        Expr::Int(value) => u8::try_from(value).or_else(|_| node.fail("expected a byte")),
        _ => node.fail("expected a byte"),
    }
}

fn endian(node: &Node) -> Result<Endian> {
    match &node.data {
        Data::Scalar(text, _) if text == "le" => Ok(Endian::Little),
        Data::Scalar(text, _) if text == "be" => Ok(Endian::Big),
        Data::Map(_) => node.fail("a byte order that depends on the file is not supported"),
        _ => node.fail("expected le or be"),
    }
}

fn encoding(node: &Node) -> Result<(String, Encoding)> {
    let name = node.text()?;
    let known = match &*name.to_ascii_uppercase().replace('_', "-") {
        "ASCII" | "US-ASCII" => Encoding::Ascii,
        "UTF-8" | "UTF8" => Encoding::Utf8,
        "ISO-8859-1" | "LATIN1" | "ISO8859-1" => Encoding::Latin1,
        "UTF-16LE" => Encoding::Utf16(Endian::Little),
        "UTF-16BE" => Encoding::Utf16(Endian::Big),
        _ => Encoding::Other,
    };
    Ok((name.to_owned(), known))
}

/// `contents`: text, or a list of bytes and texts.
fn contents(node: &Node) -> Result<Vec<u8>> {
    let one = |node: &Node| match &node.data {
        Data::Scalar(text, quoted) => match (quoted, expr::parse(text)) {
            (false, Ok(Expr::Int(value))) => match u8::try_from(value) {
                Ok(byte) => Ok(vec![byte]),
                Err(_) => node.fail("expected a byte"),
            },
            _ => Ok(text.clone().into_bytes()),
        },
        _ => node.fail("expected bytes or text"),
    };
    match &node.data {
        Data::List(items) => {
            let mut bytes = Vec::new();
            for item in items {
                bytes.extend(one(item)?);
            }
            Ok(bytes)
        }
        _ => one(node),
    }
}

fn kind(node: &Node) -> Result<Kind> {
    if let Data::Map(entries) = &node.data {
        let mut cases = Vec::new();
        let mut on = None;
        for (key, value) in entries {
            match &**key {
                "switch-on" => on = Some(expression(value)?),
                "cases" => {
                    for (case, chosen) in value.map()? {
                        let case = match &**case {
                            "_" => None,
                            text => Some(expr::parse(text).or_else(|reason| chosen.fail(reason))?),
                        };
                        cases.push((case, kind(chosen)?));
                    }
                }
                _ => return value.fail(format!("{key} is not supported in a type")),
            }
        }
        // The case for all others is the last one to try.
        cases.sort_by_key(|(case, _)| case.is_none());
        let Some(on) = on else {
            return node.fail("a type with cases needs switch-on");
        };
        return Ok(Kind::Switch(on, cases));
    }
    let text = node.text()?;
    let (word, order) = match text
        .strip_suffix("le")
        .map(|word| (word, Endian::Little))
        .or_else(|| text.strip_suffix("be").map(|word| (word, Endian::Big)))
    {
        Some((word, order)) if number(word).is_some() => (word, Some(order)),
        _ => (text, None),
    };
    if let Some((letter, size)) = number(word) {
        return Ok(match letter {
            'u' => Kind::Unsigned(size, order),
            's' => Kind::Signed(size, order),
            'f' => Kind::Float(size, order),
            _ => Kind::Bits(size, order),
        });
    }
    if matches!(text, "str" | "strz") {
        return Ok(Kind::Text);
    }
    let (name, values) = expr::parse_call(text).or_else(|reason| node.fail(reason))?;
    let path: Vec<String> = name.split("::").map(str::to_owned).collect();
    let word = |part: &String| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    };
    if !path.iter().all(word) {
        return node.fail(format!("{text} is no type"));
    }
    Ok(Kind::User(path, values))
}

/// `u4`, `s2`, `f8` and `b12`, without a byte order.
fn number(word: &str) -> Option<(char, u8)> {
    let letter = word.chars().next()?;
    let size = word.get(1..)?.parse::<u8>().ok()?;
    let fits = match letter {
        'u' | 's' => matches!(size, 1 | 2 | 4 | 8),
        'f' => matches!(size, 4 | 8),
        'b' => (1..=64).contains(&size),
        _ => false,
    };
    fits.then_some((letter, size))
}

fn check(node: &Node) -> Result<Check> {
    let Data::Map(entries) = &node.data else {
        return Ok(Check::Equal(expression(node)?));
    };
    let (mut low, mut high) = (None, None);
    for (key, value) in entries {
        match &**key {
            "min" => low = Some(expression(value)?),
            "max" => high = Some(expression(value)?),
            "eq" => return Ok(Check::Equal(expression(value)?)),
            "expr" => return Ok(Check::True(expression(value)?)),
            "in-enum" if flag(value)? => return Ok(Check::InEnum),
            "any-of" => {
                let values = value.list()?.iter().map(expression);
                return Ok(Check::AnyOf(values.collect::<Result<_>>()?));
            }
            _ => return value.fail(format!("{key} is not supported in valid")),
        }
    }
    Ok(Check::Range(low, high))
}

/// The name of a field or a type, which becomes a part of a path.
fn name_of(text: &str, node: &Node) -> Result<String> {
    let word = text
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    if !word || text.is_empty() || text.len() > 64 {
        return node.fail(format!("{text:?} cannot be a name"));
    }
    Ok(text.to_owned())
}

fn attribute(id: &str, node: &Node) -> Result<Attribute> {
    let id = name_of(id, node)?;
    let mut result = Attribute {
        id,
        kind: Kind::Bytes,
        name: "bytes".into(),
        repeat: Repeat::Once,
        condition: None,
        size: None,
        to_end: false,
        contents: None,
        terminator: None,
        include: false,
        consume: true,
        end_is_error: true,
        padding: None,
        encoding: None,
        enumeration: None,
        check: None,
        position: None,
        stream: None,
        value: None,
    };
    let mut times = None;
    let mut until = None;
    for (key, value) in node.map()? {
        match &**key {
            "id" => {}
            "type" => {
                result.kind = kind(value)?;
                result.name = match &value.data {
                    Data::Scalar(text, _) => text.clone(),
                    _ => "switch".into(),
                };
                if result.name == "strz" {
                    result.terminator.get_or_insert(0);
                }
            }
            "repeat" => {
                result.repeat = match value.text()? {
                    "eos" => Repeat::ToEnd,
                    // The next keys have the number and the condition.
                    "expr" | "until" => Repeat::Once,
                    _ => return value.fail("expected eos, expr or until"),
                };
            }
            "repeat-expr" => times = Some(expression(value)?),
            "repeat-until" => until = Some(expression(value)?),
            "if" => result.condition = Some(expression(value)?),
            "size" => result.size = Some(expression(value)?),
            "size-eos" => result.to_end = flag(value)?,
            "contents" => result.contents = Some(contents(value)?),
            "terminator" => result.terminator = Some(byte(value)?),
            "include" => result.include = flag(value)?,
            "consume" => result.consume = flag(value)?,
            "eos-error" => result.end_is_error = flag(value)?,
            "pad-right" => result.padding = Some(byte(value)?),
            "encoding" => result.encoding = Some(encoding(value)?),
            "enum" => {
                let path = value.text()?.trim_start_matches("::");
                result.enumeration = Some(path.split("::").map(str::to_owned).collect());
            }
            "valid" => result.check = Some(check(value)?),
            "pos" => result.position = Some(expression(value)?),
            "io" => result.stream = Some(expression(value)?),
            "value" => result.value = Some(expression(value)?),
            key if is_comment(key) => {}
            key => return value.fail(format!("{key} is not supported")),
        }
    }
    if let Some(times) = times {
        result.repeat = Repeat::Times(times);
    }
    if let Some(until) = until {
        result.repeat = Repeat::Until(until);
    }
    let bounded = result.size.is_some() || result.to_end || result.terminator.is_some();
    let needs_size = matches!(result.kind, Kind::Bytes | Kind::Text)
        && result.contents.is_none()
        && result.value.is_none();
    if needs_size && !bounded {
        return node.fail(format!("{} needs a size or a terminator", result.id));
    }
    if result.value.is_some() {
        result.name = "value".into();
    }
    Ok(result)
}

impl Schema {
    pub fn new(root: &Node) -> Result<Self> {
        let mut schema = Self::default();
        schema.add("file".into(), None, root)?;
        // A wrong type name is an error before the first byte.
        for index in 0..schema.types.len() {
            let owner = &schema.types[index];
            for field in owner.fields.iter().chain(&owner.instances) {
                schema.check_names(index, field)?;
            }
        }
        Ok(schema)
    }

    fn check_names(&self, owner: usize, field: &Attribute) -> Result<()> {
        let mut kinds = vec![&field.kind];
        while let Some(kind) = kinds.pop() {
            match kind {
                Kind::Switch(_, cases) => kinds.extend(cases.iter().map(|(_, kind)| kind)),
                Kind::User(path, _) if self.find_type(owner, path).is_none() => {
                    return Err(format!(
                        "{}.{}: there is no type {}",
                        self.types[owner].name,
                        field.id,
                        path.join("::")
                    ));
                }
                _ => {}
            }
        }
        match &field.enumeration {
            Some(path) if self.find_enum(owner, path).is_none() => Err(format!(
                "{}.{}: there is no enum {}",
                self.types[owner].name,
                field.id,
                path.join("::")
            )),
            _ => Ok(()),
        }
    }

    fn add(&mut self, name: String, parent: Option<usize>, node: &Node) -> Result<usize> {
        if self.types.len() == MAX_TYPES {
            return node.fail(format!("more than {MAX_TYPES} types"));
        }
        let index = self.types.len();
        self.types.push(Type {
            name,
            parent,
            ..Type::default()
        });
        for (key, value) in node.map()? {
            match &**key {
                "meta" => self.meta(index, value)?,
                "seq" => {
                    for (number, item) in value.list()?.iter().enumerate() {
                        let id = match item.get("id") {
                            Some(id) => id.text()?.to_owned(),
                            None => format!("_unnamed{number}"),
                        };
                        let field = attribute(&id, item)?;
                        self.types[index].fields.push(field);
                    }
                }
                "instances" => {
                    for (id, item) in value.map()? {
                        let field = attribute(id, item)?;
                        self.types[index].instances.push(field);
                    }
                }
                "params" => {
                    for item in value.list()? {
                        let Some(id) = item.get("id") else {
                            return item.fail("a parameter needs an id");
                        };
                        let id = name_of(id.text()?, id)?;
                        self.types[index].parameters.push(id);
                    }
                }
                "types" => {
                    for (name, inner) in value.map()? {
                        let child = self.add(name_of(name, inner)?, Some(index), inner)?;
                        self.types[index].types.insert(name.clone(), child);
                    }
                }
                "enums" => {
                    for (name, values) in value.map()? {
                        let mut names = HashMap::new();
                        for (number, member) in values.map()? {
                            let Ok(Expr::Int(number)) = signed(number) else {
                                return member.fail(format!("{number} is no number"));
                            };
                            let text = match &member.data {
                                Data::Map(_) => member
                                    .get("id")
                                    .map_or_else(|| member.fail("expected an id"), Node::text)?,
                                _ => member.text()?,
                            };
                            names.insert(number, name_of(text, member)?);
                        }
                        self.types[index]
                            .enums
                            .insert(name.clone(), self.enums.len());
                        self.enums.push(names);
                    }
                }
                key if is_comment(key) => {}
                key => return value.fail(format!("{key} is not supported")),
            }
        }
        Ok(index)
    }

    fn meta(&mut self, index: usize, node: &Node) -> Result<()> {
        let root = index == 0;
        let into = &mut self.types[index];
        for (key, value) in node.map()? {
            match &**key {
                "id" if root => into.name = name_of(value.text()?, value)?,
                "endian" => into.endian = Some(endian(value)?),
                "bit-endian" => into.bit_endian = Some(endian(value)?),
                "encoding" => into.encoding = Some(encoding(value)?),
                "imports" => {
                    return value.fail("imports are not supported: put the types into one file");
                }
                // All others say who made the description and for what.
                _ => {}
            }
        }
        Ok(())
    }

    /// The type and the types around it, from the inside out.
    fn around(&self, owner: usize) -> impl Iterator<Item = &Type> {
        std::iter::successors(Some(&self.types[owner]), |inner| {
            inner.parent.map(|parent| &self.types[parent])
        })
    }

    pub fn find_type(&self, owner: usize, path: &[String]) -> Option<usize> {
        let (first, rest) = path.split_first()?;
        let start = self
            .around(owner)
            .find_map(|scope| scope.types.get(first).copied())
            .or_else(|| (self.types[0].name == *first).then_some(0))?;
        rest.iter().try_fold(start, |index, name| {
            self.types[index].types.get(name).copied()
        })
    }

    pub fn find_enum(&self, owner: usize, path: &[String]) -> Option<usize> {
        let (last, scopes) = path.split_last()?;
        if scopes.is_empty() {
            return self
                .around(owner)
                .find_map(|scope| scope.enums.get(last).copied());
        }
        let scope = self.find_type(owner, scopes)?;
        self.types[scope].enums.get(last).copied()
    }

    pub fn endian(&self, owner: usize) -> Option<Endian> {
        self.around(owner).find_map(|scope| scope.endian)
    }

    pub fn bit_endian(&self, owner: usize) -> Endian {
        self.around(owner)
            .find_map(|scope| scope.bit_endian)
            .unwrap_or(Endian::Big)
    }

    pub fn encoding(&self, owner: usize) -> Option<&(String, Encoding)> {
        self.around(owner).find_map(|scope| scope.encoding.as_ref())
    }
}

/// A number that can have a minus, as a key of an enumeration.
fn signed(text: &str) -> std::result::Result<Expr, String> {
    match expr::parse(text)? {
        Expr::Minus(inner) => match *inner {
            Expr::Int(value) => Ok(Expr::Int(-value)),
            other => Ok(other),
        },
        other => Ok(other),
    }
}
