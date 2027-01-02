//! The expression language of Kaitai Struct.

use crate::yaml::unescape;

const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Int(i128),
    Float(f64),
    Text(String),
    Bool(bool),
    Name(String),
    /// The path of an enumeration and one of its names: `a::b::name`.
    Member(Vec<String>, String),
    List(Vec<Expr>),
    Attribute(Box<Expr>, String, Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Minus(Box<Expr>),
    Invert(Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
    Choose(Box<Expr>, Box<Expr>, Box<Expr>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Op {
    Or,
    And,
    Equal,
    Different,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    BitOr,
    BitXor,
    BitAnd,
    Left,
    Right,
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Int(i128),
    Float(f64),
    Text(String),
    Name(String),
    Mark(&'static str),
}

/// Longer marks first.
const MARKS: [&str; 28] = [
    "::", "<<", ">>", "<=", ">=", "==", "!=", "?", ":", "(", ")", "[", "]", ",", ".", "+", "-",
    "*", "/", "%", "&", "|", "^", "~", "<", ">", "{", "}",
];

fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let used = if first.is_ascii_digit() {
            let (token, used) = number(rest)?;
            tokens.push(token);
            used
        } else if first.is_ascii_alphabetic() || first == '_' {
            let end = rest
                .find(|character: char| !character.is_ascii_alphanumeric() && character != '_')
                .unwrap_or(rest.len());
            tokens.push(Token::Name(rest[..end].to_owned()));
            end
        } else if first == '\'' {
            let end = rest[1..].find('\'').ok_or("a quote is not closed")?;
            tokens.push(Token::Text(rest[1..=end].to_owned()));
            end + 2
        } else if first == '"' {
            let mut escaped = false;
            let end = rest[1..]
                .find(|character| {
                    let closes = character == '"' && !escaped;
                    escaped = character == '\\' && !escaped;
                    closes
                })
                .ok_or("a quote is not closed")?;
            let text = unescape(&rest[1..=end]).ok_or("an unknown escape in quotes")?;
            tokens.push(Token::Text(text));
            end + 2
        } else {
            let mark = MARKS
                .into_iter()
                .find(|mark| rest.starts_with(mark))
                .ok_or_else(|| format!("unexpected {first:?}"))?;
            tokens.push(Token::Mark(mark));
            mark.len()
        };
        rest = rest[used..].trim_start();
    }
    Ok(tokens)
}

fn number(text: &str) -> Result<(Token, usize), String> {
    let lower = |prefix: &str| {
        text.get(..2)
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
    };
    let radix = if lower("0x") {
        16
    } else if lower("0b") {
        2
    } else if lower("0o") {
        8
    } else {
        10
    };
    let start = if radix == 10 { 0 } else { 2 };
    let end = text[start..]
        .find(|character: char| !character.is_digit(radix) && character != '_')
        .map_or(text.len(), |end| start + end);
    let digits = |part: &str| part.replace('_', "");
    // `1.5` is a number, and `1.to_s` is a call.
    let fraction = (radix == 10)
        .then(|| text[end..].strip_prefix('.'))
        .flatten()
        .map(|rest| {
            rest.find(|character: char| !character.is_ascii_digit())
                .unwrap_or(rest.len())
        })
        .filter(|digits| *digits > 0);
    if let Some(fraction) = fraction {
        let mut end = end + 1 + fraction;
        if let Some(rest) = text[end..].strip_prefix(['e', 'E']) {
            let sign = usize::from(rest.starts_with(['+', '-']));
            let digits = rest[sign..]
                .find(|character: char| !character.is_ascii_digit())
                .unwrap_or(rest.len() - sign);
            if digits > 0 {
                end += 1 + sign + digits;
            }
        }
        let value = digits(&text[..end]).parse().map_err(|_| "a wrong number")?;
        return Ok((Token::Float(value), end));
    }
    let value = i128::from_str_radix(&digits(&text[start..end]), radix)
        .ok()
        .filter(|value| *value <= i128::from(u64::MAX))
        .ok_or_else(|| format!("{} is no number of 64 bits", &text[..end]))?;
    Ok((Token::Int(value), end))
}

pub fn parse(text: &str) -> Result<Expr, String> {
    let mut parser = Parser {
        tokens: tokens(text)?,
        at: 0,
        depth: 0,
    };
    let expression = parser.choice()?;
    if parser.at < parser.tokens.len() {
        return Err(format!("text behind the end of {text}"));
    }
    Ok(expression)
}

/// A type with values in parentheses: `name(1, size)`.
pub fn parse_call(text: &str) -> Result<(String, Vec<Expr>), String> {
    let Some((name, rest)) = text.split_once('(') else {
        return Ok((text.trim().to_owned(), Vec::new()));
    };
    let inside = rest
        .trim_end()
        .strip_suffix(')')
        .ok_or("a bracket is not closed")?;
    match parse(&format!("[{inside}]"))? {
        Expr::List(items) => Ok((name.trim().to_owned(), items)),
        _ => Err("expected values in parentheses".into()),
    }
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
}

/// The operators of each level, from the loosest on.
const LEVELS: [&[(&str, Op)]; 7] = [
    &[
        ("==", Op::Equal),
        ("!=", Op::Different),
        ("<=", Op::LessEqual),
        (">=", Op::GreaterEqual),
        ("<", Op::Less),
        (">", Op::Greater),
    ],
    &[("|", Op::BitOr)],
    &[("^", Op::BitXor)],
    &[("&", Op::BitAnd)],
    &[("<<", Op::Left), (">>", Op::Right)],
    &[("+", Op::Add), ("-", Op::Subtract)],
    &[("*", Op::Multiply), ("/", Op::Divide), ("%", Op::Modulo)],
];

impl Parser {
    fn mark(&mut self, mark: &str) -> bool {
        let found = matches!(self.tokens.get(self.at), Some(Token::Mark(next)) if *next == mark);
        self.at += usize::from(found);
        found
    }

    fn word(&mut self, word: &str) -> bool {
        let found = matches!(self.tokens.get(self.at), Some(Token::Name(next)) if next == word);
        self.at += usize::from(found);
        found
    }

    fn need(&mut self, mark: &str) -> Result<(), String> {
        if self.mark(mark) {
            Ok(())
        } else {
            Err(format!("expected {mark}"))
        }
    }

    fn name(&mut self) -> Result<String, String> {
        match self.tokens.get(self.at) {
            Some(Token::Name(name)) => {
                self.at += 1;
                Ok(name.clone())
            }
            _ => Err("expected a name".into()),
        }
    }

    fn choice(&mut self) -> Result<Expr, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("the expression is too deep".into());
        }
        let condition = self.either()?;
        let result = if self.mark("?") {
            let yes = self.choice()?;
            self.need(":")?;
            let no = self.choice()?;
            Expr::Choose(Box::new(condition), Box::new(yes), Box::new(no))
        } else {
            condition
        };
        self.depth -= 1;
        Ok(result)
    }

    fn either(&mut self) -> Result<Expr, String> {
        let mut left = self.both()?;
        while self.word("or") {
            left = Expr::Binary(Op::Or, Box::new(left), Box::new(self.both()?));
        }
        Ok(left)
    }

    fn both(&mut self) -> Result<Expr, String> {
        let mut left = self.negation()?;
        while self.word("and") {
            left = Expr::Binary(Op::And, Box::new(left), Box::new(self.negation()?));
        }
        Ok(left)
    }

    fn negation(&mut self) -> Result<Expr, String> {
        let mut count = 0usize;
        while self.word("not") {
            count += 1;
        }
        let mut inner = self.level(0)?;
        if count > 0 {
            inner = Expr::Not(Box::new(inner));
            if count.is_multiple_of(2) {
                inner = Expr::Not(Box::new(inner));
            }
        }
        Ok(inner)
    }

    fn level(&mut self, level: usize) -> Result<Expr, String> {
        let Some(operators) = LEVELS.get(level) else {
            return self.unary();
        };
        let mut left = self.level(level + 1)?;
        while let Some((_, op)) = operators.iter().find(|(mark, _)| self.mark(mark)) {
            let right = self.level(level + 1)?;
            left = Expr::Binary(*op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("the expression is too deep".into());
        }
        let result = if self.mark("-") {
            Expr::Minus(Box::new(self.unary()?))
        } else if self.mark("~") {
            Expr::Invert(Box::new(self.unary()?))
        } else if self.mark("+") {
            self.unary()?
        } else {
            self.postfix()?
        };
        self.depth -= 1;
        Ok(result)
    }

    fn postfix(&mut self) -> Result<Expr, String> {
        let mut value = self.primary()?;
        loop {
            if self.mark(".") {
                let name = self.name()?;
                if name == "as" {
                    self.cast()?;
                    continue;
                }
                let arguments = if self.mark("(") {
                    self.values(")")?
                } else {
                    Vec::new()
                };
                value = Expr::Attribute(Box::new(value), name, arguments);
            } else if self.mark("[") {
                let index = self.choice()?;
                self.need("]")?;
                value = Expr::Index(Box::new(value), Box::new(index));
            } else {
                return Ok(value);
            }
        }
    }

    /// `.as<type>` is for compilers. Values have their types here.
    fn cast(&mut self) -> Result<(), String> {
        self.need("<")?;
        loop {
            self.name()?;
            if self.mark("[") {
                self.need("]")?;
            }
            if !self.mark("::") {
                break;
            }
        }
        self.need(">")
    }

    fn values(&mut self, close: &str) -> Result<Vec<Expr>, String> {
        let mut values = Vec::new();
        while !self.mark(close) {
            values.push(self.choice()?);
            if !self.mark(",") {
                self.need(close)?;
                break;
            }
        }
        Ok(values)
    }

    fn primary(&mut self) -> Result<Expr, String> {
        let token = self
            .tokens
            .get(self.at)
            .cloned()
            .ok_or("the expression ends too early")?;
        self.at += 1;
        match token {
            Token::Int(value) => Ok(Expr::Int(value)),
            Token::Float(value) => Ok(Expr::Float(value)),
            // Two texts side by side are one.
            Token::Text(mut text) => {
                while let Some(Token::Text(more)) = self.tokens.get(self.at) {
                    text.push_str(more);
                    self.at += 1;
                }
                Ok(Expr::Text(text))
            }
            Token::Mark("(") => {
                let inner = self.choice()?;
                self.need(")")?;
                Ok(inner)
            }
            Token::Mark("[") => Ok(Expr::List(self.values("]")?)),
            // An enumeration of the whole description: `::name::member`.
            Token::Mark("::") => {
                let name = self.name()?;
                self.member(name)
            }
            Token::Mark(mark) => Err(format!("unexpected {mark}")),
            Token::Name(name) => match &*name {
                "true" => Ok(Expr::Bool(true)),
                "false" => Ok(Expr::Bool(false)),
                "sizeof" | "bitsizeof" => Err(format!("{name} is not supported")),
                _ => self.member(name),
            },
        }
    }

    fn member(&mut self, first: String) -> Result<Expr, String> {
        let mut path = vec![first];
        while self.mark("::") {
            path.push(self.name()?);
        }
        let last = path.pop().unwrap_or_default();
        Ok(if path.is_empty() {
            Expr::Name(last)
        } else {
            Expr::Member(path, last)
        })
    }
}
