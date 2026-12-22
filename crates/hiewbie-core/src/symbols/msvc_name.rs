//! Readable text for the decorated C++ names of Microsoft compilers.
//!
//! The names come from the inspected file. The input, the nesting and every
//! intermediate text are bounded, and a name that does not follow the known
//! grammar to its last byte has no readable text. The caller keeps the stored
//! name in both cases.

/// A longer name is not read.
const MAX_NAME: usize = 4096;
/// Back references can repeat a text many times.
const MAX_TEXT: usize = 4096;
const MAX_DEPTH: usize = 32;
/// The grammar has ten back references for names and ten for types.
const MAX_REFERENCES: usize = 10;

/// The declaration in a decorated name, as `UnDecorateSymbolName` of Windows
/// writes it, without its `__ptr64` keywords.
#[must_use]
pub fn undecorated_name(name: &str) -> Option<String> {
    let declaration = read(name, true)?;
    let mut text = declaration.before;
    text.push_str(&declaration.name);
    text.push_str(&declaration.after);
    Some(text)
}

/// The qualified name and the parameters only: `Class::method(int)`.
#[must_use]
pub fn undecorated_signature(name: &str) -> Option<String> {
    let declaration = read(name, false)?;
    Some(declaration.name + &declaration.parameters)
}

fn read(name: &str, class_keys: bool) -> Option<Declaration> {
    if name.len() > MAX_NAME || !name.starts_with('?') || !name.is_ascii() {
        return None;
    }
    let mut reader = Reader {
        input: name.as_bytes(),
        class_keys,
        depth: 0,
        references: References::default(),
    };
    // The names of string constants hold a checksum and their first bytes.
    if name.starts_with("??_C@_") {
        return Some(Declaration {
            name: "`string'".to_owned(),
            ..Declaration::default()
        });
    }
    let declaration = reader.symbol()?;
    reader.input.is_empty().then_some(declaration)
}

#[derive(Default)]
struct Declaration {
    /// The access, the storage and the type before the name.
    before: String,
    name: String,
    parameters: String,
    /// Everything after the name, with the parameters.
    after: String,
}

impl Declaration {
    /// Mark a function that corrects its object and goes to the named one.
    fn adjust(&mut self, correction: &str) -> Option<()> {
        self.before = "[thunk]:".to_owned();
        self.name = join(&[&self.name, correction])?;
        Some(())
    }
}

/// A type is written around the name that it declares.
#[derive(Clone, Default)]
struct Type {
    left: String,
    right: String,
    /// A pointer to this type needs parentheses.
    encloses: bool,
    /// The next mark follows the one of a function pointer without a blank.
    tight: bool,
}

impl Type {
    fn plain(left: impl Into<String>) -> Self {
        Self {
            left: left.into(),
            ..Self::default()
        }
    }

    fn text(&self) -> Option<String> {
        let blank = if self.right.starts_with('[') { " " } else { "" };
        join(&[&self.left, blank, &self.right])
    }

    fn blank(&self) -> &'static str {
        if self.tight { "" } else { " " }
    }
}

#[derive(Clone, Default)]
struct References {
    names: Vec<String>,
    types: Vec<Type>,
}

impl References {
    fn remember_name(&mut self, name: &str) {
        if self.names.len() < MAX_REFERENCES && !self.names.iter().any(|known| known == name) {
            self.names.push(name.to_owned());
        }
    }
}

struct Reader<'a> {
    input: &'a [u8],
    class_keys: bool,
    depth: usize,
    references: References,
}

/// The first part of a qualified name.
enum Part {
    Name(String),
    /// With the arguments of a constructor template.
    Constructor(String),
    Destructor,
    /// The target type follows as the return type.
    Conversion,
}

fn join(parts: &[&str]) -> Option<String> {
    let text = parts.concat();
    (text.len() <= MAX_TEXT).then_some(text)
}

fn qualifiers(code: u8) -> Option<&'static str> {
    Some(match code {
        b'A' | b'Q' => "",
        b'B' | b'R' => "const",
        b'C' | b'S' => "volatile",
        b'D' | b'T' => "const volatile",
        _ => return None,
    })
}

fn operator(code: u8) -> Option<&'static str> {
    Some(match code {
        b'2' => "operator new",
        b'3' => "operator delete",
        b'4' => "operator=",
        b'5' => "operator>>",
        b'6' => "operator<<",
        b'7' => "operator!",
        b'8' => "operator==",
        b'9' => "operator!=",
        b'A' => "operator[]",
        b'C' => "operator->",
        b'D' => "operator*",
        b'E' => "operator++",
        b'F' => "operator--",
        b'G' => "operator-",
        b'H' => "operator+",
        b'I' => "operator&",
        b'J' => "operator->*",
        b'K' => "operator/",
        b'L' => "operator%",
        b'M' => "operator<",
        b'N' => "operator<=",
        b'O' => "operator>",
        b'P' => "operator>=",
        b'Q' => "operator,",
        b'R' => "operator()",
        b'S' => "operator~",
        b'T' => "operator^",
        b'U' => "operator|",
        b'V' => "operator&&",
        b'W' => "operator||",
        b'X' => "operator*=",
        b'Y' => "operator+=",
        b'Z' => "operator-=",
        _ => return None,
    })
}

/// The names after `?_`.
fn special_name(code: u8) -> Option<&'static str> {
    Some(match code {
        b'0' => "operator/=",
        b'1' => "operator%=",
        b'2' => "operator>>=",
        b'3' => "operator<<=",
        b'4' => "operator&=",
        b'5' => "operator|=",
        b'6' => "operator^=",
        b'7' => "`vftable'",
        b'8' => "`vbtable'",
        b'D' => "`vbase destructor'",
        b'E' => "`vector deleting destructor'",
        b'F' => "`default constructor closure'",
        b'G' => "`scalar deleting destructor'",
        b'H' => "`vector constructor iterator'",
        b'I' => "`vector destructor iterator'",
        b'J' => "`vector vbase constructor iterator'",
        b'K' => "`virtual displacement map'",
        b'L' => "`eh vector constructor iterator'",
        b'M' => "`eh vector destructor iterator'",
        b'N' => "`eh vector vbase constructor iterator'",
        b'O' => "`copy constructor closure'",
        b'S' => "`local vftable'",
        b'T' => "`local vftable constructor closure'",
        b'U' => "operator new[]",
        b'V' => "operator delete[]",
        b'X' => "`placement delete closure'",
        b'Y' => "`placement delete[] closure'",
        _ => return None,
    })
}

fn basic_type(code: u8) -> Option<&'static str> {
    Some(match code {
        b'C' => "signed char",
        b'D' => "char",
        b'E' => "unsigned char",
        b'F' => "short",
        b'G' => "unsigned short",
        b'H' => "int",
        b'I' => "unsigned int",
        b'J' => "long",
        b'K' => "unsigned long",
        b'M' => "float",
        b'N' => "double",
        b'O' => "long double",
        b'X' => "void",
        _ => return None,
    })
}

/// The names after `?__`.
fn late_name(code: u8) -> Option<&'static str> {
    Some(match code {
        b'A' => "`managed vector constructor iterator'",
        b'B' => "`managed vector destructor iterator'",
        b'C' => "`eh vector copy constructor iterator'",
        b'D' => "`eh vector vbase copy constructor iterator'",
        b'G' => "`vector copy constructor iterator'",
        b'H' => "`vector vbase copy constructor iterator'",
        b'I' => "`managed vector copy constructor iterator'",
        b'L' => "operator co_await",
        b'M' => "operator<=>",
        _ => return None,
    })
}

fn calling_convention(code: u8) -> Option<&'static str> {
    // The second letter of a pair marks an exported function.
    Some(match code {
        b'A' | b'B' => "__cdecl",
        b'C' | b'D' => "__pascal",
        b'E' | b'F' => "__thiscall",
        b'G' | b'H' => "__stdcall",
        b'I' | b'J' => "__fastcall",
        b'M' | b'N' => "__clrcall",
        b'O' | b'P' => "__eabi",
        b'Q' | b'R' => "__vectorcall",
        _ => return None,
    })
}

/// The types after `_`.
fn extended_type(code: u8) -> Option<&'static str> {
    Some(match code {
        b'D' => "__int8",
        b'E' => "unsigned __int8",
        b'F' => "__int16",
        b'G' => "unsigned __int16",
        b'H' => "__int32",
        b'I' => "unsigned __int32",
        b'J' => "__int64",
        b'K' => "unsigned __int64",
        b'L' => "__int128",
        b'M' => "unsigned __int128",
        b'N' => "bool",
        b'Q' => "char8_t",
        b'S' => "char16_t",
        b'U' => "char32_t",
        b'W' => "wchar_t",
        _ => return None,
    })
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.input.first().copied()
    }

    fn next(&mut self) -> Option<u8> {
        let (&first, rest) = self.input.split_first()?;
        self.input = rest;
        Some(first)
    }

    fn take(&mut self, prefix: &[u8]) -> bool {
        match self.input.strip_prefix(prefix) {
            Some(rest) => {
                self.input = rest;
                true
            }
            None => false,
        }
    }

    fn nested<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        if self.depth == MAX_DEPTH {
            return None;
        }
        self.depth += 1;
        let result = read(self);
        self.depth -= 1;
        result
    }

    /// A digit counts from one. Other numbers have the digits A to P.
    fn number(&mut self) -> Option<i128> {
        let negative = self.take(b"?");
        let value = match self.next()? {
            digit @ b'0'..=b'9' => u64::from(digit - b'0') + 1,
            mut digit => {
                let mut value = 0u64;
                while digit != b'@' {
                    if !(b'A'..=b'P').contains(&digit) || value >> 60 != 0 {
                        return None;
                    }
                    value = value << 4 | u64::from(digit - b'A');
                    digit = self.next()?;
                }
                value
            }
        };
        let value = i128::from(value);
        Some(if negative { -value } else { value })
    }

    fn identifier(&mut self) -> Option<String> {
        let end = self.input.iter().position(|&byte| byte == b'@')?;
        let (name, rest) = self.input.split_at(end);
        let known = |byte: &u8| byte.is_ascii_graphic() && *byte != b'?';
        if name.is_empty() || !name.iter().all(known) {
            return None;
        }
        self.input = &rest[1..];
        std::str::from_utf8(name).ok().map(str::to_owned)
    }

    /// `??$name@arguments@`, after the dollar sign. The arguments have their
    /// own back references.
    fn template(&mut self) -> Option<Part> {
        let outer = std::mem::take(&mut self.references);
        let result = self.nested(|reader| {
            let part = if reader.take(b"?") {
                reader.operator_name()?
            } else {
                let name = reader.identifier()?;
                reader.references.remember_name(&name);
                Part::Name(name)
            };
            let arguments = reader.template_arguments()?;
            let close = if arguments.ends_with('>') { " >" } else { ">" };
            let arguments = join(&["<", &arguments, close])?;
            match part {
                Part::Name(name) => join(&[&name, &arguments]).map(Part::Name),
                Part::Constructor(_) => Some(Part::Constructor(arguments)),
                Part::Destructor | Part::Conversion => None,
            }
        });
        self.references = outer;
        result
    }

    fn template_arguments(&mut self) -> Option<String> {
        let mut arguments = String::new();
        while !self.take(b"@") {
            // An empty parameter pack, and a mark between two packs.
            if self.take(b"$$V") || self.take(b"$$Z") || self.take(b"$S") {
                continue;
            }
            let argument = if self.take(b"$0") {
                self.number()?.to_string()
            } else if self.take(b"$1") {
                join(&["&", &self.symbol_argument()?])?
            } else if self.take(b"$E") {
                self.symbol_argument()?
            } else {
                self.value_type()?.text()?
            };
            let separator = if arguments.is_empty() { "" } else { "," };
            arguments = join(&[&arguments, separator, &argument])?;
        }
        Some(arguments)
    }

    fn symbol_argument(&mut self) -> Option<String> {
        let declaration = self.nested(Self::symbol)?;
        if !self.class_keys {
            return Some(declaration.name);
        }
        join(&[&declaration.before, &declaration.name, &declaration.after])
    }

    /// The names after a question mark.
    fn operator_name(&mut self) -> Option<Part> {
        Some(match self.next()? {
            b'0' => Part::Constructor(String::new()),
            b'1' => Part::Destructor,
            b'B' => Part::Conversion,
            b'$' => self.template()?,
            b'_' if self.take(b"R") => Part::Name(self.type_information()?),
            b'_' if self.take(b"_E") => self.initializer("`dynamic initializer for '")?,
            b'_' if self.take(b"_F") => self.initializer("`dynamic atexit destructor for '")?,
            b'_' if self.take(b"_K") => Part::Name(join(&["operator \"\" ", &self.identifier()?])?),
            b'_' if self.take(b"_") => Part::Name(late_name(self.next()?)?.to_owned()),
            b'_' => Part::Name(special_name(self.next()?)?.to_owned()),
            code => Part::Name(operator(code)?.to_owned()),
        })
    }

    /// The function that starts or ends a global object.
    fn initializer(&mut self, kind: &str) -> Option<Part> {
        let object = if self.peek() == Some(b'?') {
            let object = self.symbol_argument()?;
            // The object closes with a mark of its own.
            if !self.take(b"@") {
                return None;
            }
            object
        } else {
            self.identifier()?
        };
        join(&[kind, &object, "''"]).map(Part::Name)
    }

    fn known_name(&mut self, digit: u8) -> Option<String> {
        self.next()?;
        self.references
            .names
            .get(usize::from(digit - b'0'))
            .cloned()
    }

    /// One scope of a qualified name, or the name of a type.
    fn scope(&mut self) -> Option<String> {
        if let Some(digit @ b'0'..=b'9') = self.peek() {
            return self.known_name(digit);
        }
        if self.take(b"?$") {
            let Part::Name(name) = self.template()? else {
                return None;
            };
            self.references.remember_name(&name);
            return Some(name);
        }
        if self.take(b"?A") {
            // The compiler writes a number of the source file here.
            let end = self.input.iter().position(|&byte| byte == b'@')?;
            self.input = &self.input[end + 1..];
            let name = "`anonymous namespace'";
            self.references.remember_name(name);
            return Some(name.to_owned());
        }
        if self.take(b"?") {
            // A block in the function that holds a local declaration.
            let number = self.number()?;
            if !self.take(b"?") {
                return None;
            }
            let function = self.symbol_argument()?;
            return join(&["`", &function, "'::`", &number.to_string(), "'"]);
        }
        let name = self.identifier()?;
        self.references.remember_name(&name);
        Some(name)
    }

    /// The scopes up to the closing mark, from the outermost one, with the
    /// innermost scope for the name of a constructor.
    fn scopes(&mut self) -> Option<(String, Option<String>)> {
        let mut path = String::new();
        let mut innermost = None;
        while !self.take(b"@") {
            let scope = self.scope()?;
            path = join(&[&scope, "::", &path])?;
            innermost.get_or_insert(scope);
        }
        Some((path, innermost))
    }

    fn type_name(&mut self) -> Option<String> {
        let name = self.scope()?;
        let (path, _) = self.scopes()?;
        join(&[&path, &name])
    }

    fn type_information(&mut self) -> Option<String> {
        Some(match self.next()? {
            b'0' => join(&[&self.value_type()?.text()?, " `RTTI Type Descriptor'"])?,
            b'1' => {
                let mut place = Vec::new();
                for _ in 0..4 {
                    place.push(self.number()?.to_string());
                }
                format!("`RTTI Base Class Descriptor at ({})'", place.join(","))
            }
            b'2' => "`RTTI Base Class Array'".to_owned(),
            b'3' => "`RTTI Class Hierarchy Descriptor'".to_owned(),
            b'4' => "`RTTI Complete Object Locator'".to_owned(),
            _ => return None,
        })
    }

    /// The marks of a pointer before the qualifiers of its target. The one
    /// for 64 bits has no text.
    fn pointer_marks(&mut self) -> PointerMarks {
        let mut marks = PointerMarks::default();
        loop {
            match self.peek() {
                Some(b'E') => {}
                Some(b'F') => marks.unaligned = "__unaligned",
                Some(b'I') => marks.restricted = " __restrict",
                _ => return marks,
            }
            self.input = &self.input[1..];
        }
    }

    fn value_type(&mut self) -> Option<Type> {
        self.nested(|reader| {
            if reader.take(b"?") {
                let qualifier = qualifiers(reader.next()?)?;
                return qualified(reader.value_type()?, qualifier);
            }
            reader.unqualified_type()
        })
    }

    fn unqualified_type(&mut self) -> Option<Type> {
        let key = match self.next()? {
            b'T' => "union ",
            b'U' => "struct ",
            b'V' => "class ",
            // The digit gives the type of the values. Only int is in use.
            b'W' if self.take(b"4") => "enum ",
            b'A' => return self.pointer("&"),
            b'B' => return self.pointer("& volatile"),
            b'P' => return self.pointer("*"),
            b'Q' => return self.pointer("* const"),
            b'R' => return self.pointer("* volatile"),
            b'S' => return self.pointer("* const volatile"),
            b'Y' => return self.array(),
            b'_' => return extended_type(self.next()?).map(Type::plain),
            b'$' if self.take(b"$Q") => return self.pointer("&&"),
            b'$' if self.take(b"$R") => return self.pointer("&& volatile"),
            b'$' if self.take(b"$T") => return Some(Type::plain("std::nullptr_t")),
            b'$' if self.take(b"$B") => return self.value_type(),
            b'$' if self.take(b"$C") => {
                let qualifier = qualifiers(self.next()?)?;
                return qualified(self.value_type()?, qualifier);
            }
            b'$' if self.take(b"$A6") => {
                let function = self.function()?;
                let result = function.result?;
                return Some(Type {
                    left: join(&[&result.left, " ", function.convention])?,
                    right: join(&["(", &function.parameters, ")", &result.right])?,
                    encloses: true,
                    ..Type::default()
                });
            }
            code => return basic_type(code).map(Type::plain),
        };
        let key = if self.class_keys { key } else { "" };
        join(&[key, &self.type_name()?]).map(Type::plain)
    }

    fn array(&mut self) -> Option<Type> {
        let dimensions = usize::try_from(self.number()?).ok()?;
        let mut sizes = String::new();
        for _ in 0..dimensions {
            let size = self.number()?;
            sizes = join(&[&sizes, "[", &size.to_string(), "]"])?;
        }
        let element = self.value_type()?;
        Some(Type {
            left: element.left,
            right: join(&[&sizes, &element.right])?,
            encloses: true,
            ..Type::default()
        })
    }

    fn pointer(&mut self, mark: &str) -> Option<Type> {
        if self.take(b"6") {
            let function = self.function()?;
            return function.pointer("", mark);
        }
        if self.take(b"8") {
            let class = self.type_name()?;
            let object = self.object_qualifiers()?;
            let mut function = self.function()?;
            function.object = object;
            return function.pointer(&join(&[" ", &class, "::"])?, mark);
        }
        let marks = self.pointer_marks();
        let code = self.next()?;
        let qualifier = qualifiers(code)?;
        let owner = if (b'Q'..=b'T').contains(&code) {
            join(&[&self.type_name()?, "::"])?
        } else {
            String::new()
        };
        let target = qualified(self.value_type()?, qualifier)?;
        let target = qualified(target, marks.unaligned)?;
        let mark = match mark.split_once(' ') {
            Some((mark, own)) => join(&[mark, marks.restricted, " ", own])?,
            None => join(&[mark, marks.restricted])?,
        };
        let mark = mark.as_str();
        if target.encloses {
            return Some(Type {
                left: join(&[&target.left, " (", &owner, mark])?,
                right: join(&[")", &target.right])?,
                ..Type::default()
            });
        }
        Some(Type {
            left: join(&[&target.left, target.blank(), &owner, mark])?,
            right: target.right,
            ..Type::default()
        })
    }

    /// The qualifiers of the object in a member function, as they stand after
    /// its parameters.
    fn object_qualifiers(&mut self) -> Option<String> {
        let marks = self.pointer_marks();
        let reference = if self.take(b"G") {
            "&"
        } else if self.take(b"H") {
            "&&"
        } else {
            ""
        };
        let late = self.pointer_marks();
        let restricted = marks.restricted.max(late.restricted);
        let unaligned = marks.unaligned.max(late.unaligned);
        let qualifier = qualifiers(self.next()?)?;
        join(&[qualifier, unaligned, restricted, reference])
    }

    fn function(&mut self) -> Option<Function> {
        let convention = calling_convention(self.next()?)?;
        let result = if self.take(b"@") {
            None
        } else {
            Some(self.value_type()?)
        };
        let parameters = self.parameters()?;
        // The list of exceptions is always open.
        let raises = if self.take(b"_E") {
            " noexcept"
        } else if self.take(b"Z") {
            ""
        } else {
            return None;
        };
        Some(Function {
            convention,
            result,
            parameters,
            object: String::new(),
            raises,
        })
    }

    fn parameters(&mut self) -> Option<String> {
        if self.take(b"X") {
            return Some("void".to_owned());
        }
        let mut text = String::new();
        loop {
            let separator = if text.is_empty() { "" } else { "," };
            if self.take(b"@") {
                return (!text.is_empty()).then_some(text);
            }
            if self.take(b"Z") {
                return join(&[&text, separator, "..."]);
            }
            let parameter = if let Some(digit @ b'0'..=b'9') = self.peek() {
                self.next()?;
                self.references
                    .types
                    .get(usize::from(digit - b'0'))?
                    .clone()
            } else {
                let before = self.input.len();
                let parameter = self.value_type()?;
                if before - self.input.len() > 1 && self.references.types.len() < MAX_REFERENCES {
                    self.references.types.push(parameter.clone());
                }
                parameter
            };
            text = join(&[&text, separator, &parameter.text()?])?;
        }
    }

    fn symbol(&mut self) -> Option<Declaration> {
        if !self.take(b"?") {
            return None;
        }
        let part = if self.take(b"?") {
            self.operator_name()?
        } else {
            Part::Name(self.scope()?)
        };
        let (path, innermost) = self.scopes()?;
        let mut conversion = false;
        let last = match part {
            Part::Name(name) => name,
            Part::Constructor(arguments) => join(&[&innermost?, &arguments])?,
            Part::Destructor => join(&["~", &innermost?])?,
            Part::Conversion => {
                conversion = true;
                "operator ".to_owned()
            }
        };
        let mut declaration = Declaration {
            name: join(&[&path, &last])?,
            ..Declaration::default()
        };
        match self.next()? {
            code if conversion && !code.is_ascii_uppercase() => return None,
            code @ b'0'..=b'4' => {
                declaration.before = match code {
                    b'0' => "private: static ",
                    b'1' => "protected: static ",
                    b'2' => "public: static ",
                    _ => "",
                }
                .to_owned();
                let value = self.value_type()?;
                let marks = self.pointer_marks();
                if !marks.unaligned.is_empty() || !marks.restricted.is_empty() {
                    return None;
                }
                let qualifier = qualifiers(self.next()?)?;
                let value = qualified(value, qualifier)?;
                declaration.before = join(&[&declaration.before, &value.left, " "])?;
                declaration.after = value.right;
            }
            b'6' | b'7' => {
                self.pointer_marks();
                let qualifier = qualifiers(self.next()?)?;
                if !qualifier.is_empty() {
                    declaration.before = join(&[qualifier, " "])?;
                }
                let mut bases = String::new();
                while !self.take(b"@") {
                    let separator = if bases.is_empty() { "" } else { "s " };
                    bases = join(&[&bases, separator, "`", &self.type_name()?, "'"])?;
                }
                if !bases.is_empty() {
                    declaration.after = join(&["{for ", &bases, "}"])?;
                }
            }
            b'8' | b'9' => {}
            code @ b'A'..=b'Z' => return self.function_symbol(code, declaration, conversion),
            b'$' => return self.displaced_function(declaration),
            _ => return None,
        }
        Some(declaration)
    }

    fn function_symbol(
        &mut self,
        code: u8,
        mut declaration: Declaration,
        conversion: bool,
    ) -> Option<Declaration> {
        let class = code - b'A';
        let access = ["private: ", "protected: ", "public: ", ""][usize::from(class / 8)];
        // Pairs of plain, static, virtual and adjusting members.
        let kind = class % 8 / 2;
        let member = class < 24;
        let storage = match kind {
            0 => "",
            1 if member => "static ",
            2 | 3 if member => "virtual ",
            _ => return None,
        };
        if kind == 3 {
            let distance = self.number()?;
            declaration.adjust(&format!("`adjustor{{{distance}}}' "))?;
        }
        self.finish_function(
            declaration,
            [access, storage],
            member && kind != 1,
            conversion,
        )
    }

    /// `$0` to `$5`: a virtual function that is reached through a table with
    /// displacements for the construction of its class.
    fn displaced_function(&mut self, mut declaration: Declaration) -> Option<Declaration> {
        let access = match self.next()? {
            b'0' | b'1' => "private: ",
            b'2' | b'3' => "protected: ",
            b'4' | b'5' => "public: ",
            _ => return None,
        };
        // The displacement of the table is an unsigned 32-bit value.
        let (table, object) = (self.number()?, self.number()?);
        declaration.adjust(&format!("`vtordisp{{{table},{object}}}' "))?;
        self.finish_function(declaration, [access, "virtual "], true, false)
    }

    fn finish_function(
        &mut self,
        mut declaration: Declaration,
        [access, storage]: [&str; 2],
        member: bool,
        conversion: bool,
    ) -> Option<Declaration> {
        let object = if member {
            self.object_qualifiers()?
        } else {
            String::new()
        };
        let mut function = self.function()?;
        function.object = object;
        let result = function.result.take();
        let result = if conversion {
            let target = result?;
            declaration.name = join(&[&declaration.name, &target.text()?])?;
            None
        } else {
            result
        };
        let (left, right) = match result {
            Some(result) => (join(&[&result.left, result.blank()])?, result.right),
            None => Default::default(),
        };
        let thunk = declaration.before;
        declaration.before = join(&[&thunk, access, storage, &left, function.convention, " "])?;
        declaration.parameters = join(&["(", &function.parameters, ")"])?;
        declaration.after = join(&[&function.suffix()?, &right])?;
        Some(declaration)
    }
}

#[derive(Default)]
struct PointerMarks {
    unaligned: &'static str,
    restricted: &'static str,
}

struct Function {
    convention: &'static str,
    /// Constructors and destructors have no result.
    result: Option<Type>,
    parameters: String,
    object: String,
    raises: &'static str,
}

impl Function {
    fn suffix(&self) -> Option<String> {
        join(&["(", &self.parameters, ")", &self.object, self.raises])
    }

    /// `class` is empty or starts with a blank.
    fn pointer(self, class: &str, mark: &str) -> Option<Type> {
        let suffix = self.suffix()?;
        let result = self.result?;
        Some(Type {
            left: join(&[&result.left, " (", self.convention, class, mark])?,
            right: join(&[")", &suffix, &result.right])?,
            tight: !mark.contains(' '),
            ..Type::default()
        })
    }
}

fn qualified(mut value: Type, qualifier: &str) -> Option<Type> {
    if !qualifier.is_empty() && !value.left.ends_with(qualifier) {
        value.left = join(&[&value.left, value.blank(), qualifier])?;
        value.tight = false;
    }
    Some(value)
}

#[cfg(test)]
#[path = "msvc_name_tests.rs"]
mod tests;
