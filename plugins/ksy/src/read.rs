//! Read a document by a description, and keep the place of each field.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use hiewbie_field_view::{Field, Outcome, Tree};

use crate::expr::{Expr, Op};
use crate::schema::{Attribute, Check, Encoding, Endian, Kind, Repeat, Schema};

/// The bytes of the document. The start can be behind the start of the file.
pub trait Source {
    /// How many bytes there are.
    fn size(&self) -> u64;
    fn read(&self, at: u64, into: &mut [u8]) -> bool;
}

/// Fields of one run. A guest has 16 MiB.
pub const MAX_FIELDS: usize = 16_384;
/// Structures and calculated values inside each other.
const MAX_DEPTH: usize = 40;
/// Bytes that an expression or a text can take into memory at once.
const MAX_LOADED: u64 = 1024 * 1024;
const MAX_TEXT: usize = 80;
const SHOWN_BYTES: u64 = 16;

#[derive(Clone, Debug)]
enum Value {
    Int(i128),
    Float(f64),
    Bool(bool),
    Text(Rc<str>),
    /// Offset and length in the source.
    Bytes(u64, u64),
    List(Rc<Vec<Value>>),
    Object(usize),
    /// A number of an enumeration.
    Member(usize, i128),
    Stream(usize),
    /// A field whose condition was false.
    Absent,
}

struct Stream {
    start: u64,
    len: u64,
    /// The next byte, and the bits of it that are read already.
    at: u64,
    bit: u8,
}

struct Object {
    kind: usize,
    parent: Option<usize>,
    stream: usize,
    node: usize,
    values: HashMap<String, Value>,
    running: HashSet<usize>,
}

struct Node {
    parent: Option<usize>,
    order: usize,
    name: String,
    kind: String,
    value: String,
    span: Option<(u64, u64)>,
    wrong: bool,
}

struct Fail {
    /// The field that failed, once it is known.
    node: Option<usize>,
    reason: String,
}

impl From<String> for Fail {
    fn from(reason: String) -> Self {
        Self { node: None, reason }
    }
}

impl From<&str> for Fail {
    fn from(reason: &str) -> Self {
        reason.to_owned().into()
    }
}

type Result<T> = std::result::Result<T, Fail>;

/// What an expression can see besides the fields of its object.
struct Scope {
    object: usize,
    item: Option<Value>,
    index: Option<i128>,
}

impl Scope {
    const fn of(object: usize) -> Self {
        Self {
            object,
            item: None,
            index: None,
        }
    }
}

struct Reader<'a, S> {
    source: &'a S,
    schema: &'a Schema,
    streams: Vec<Stream>,
    objects: Vec<Object>,
    nodes: Vec<Node>,
    depth: usize,
}

/// Read the whole source by the first type of the description.
pub fn read(schema: &Schema, source: &impl Source) -> Tree {
    let mut reader = Reader {
        source,
        schema,
        streams: vec![Stream {
            start: 0,
            len: source.size(),
            at: 0,
            bit: 0,
        }],
        objects: Vec::new(),
        nodes: Vec::new(),
        depth: 0,
    };
    let mut first = None;
    let node = reader.node(None, 0, "_root".into(), schema.types[0].name.clone());
    let run = node.and_then(|node| reader.object(0, Vec::new(), None, 0, node));
    if let Err(fail) = run {
        first = Some(reader.failed(fail));
    }
    // Calculated values and fields at other places can use all of the file,
    // so they come last. Each of them can have new structures.
    let mut at = 0;
    while at < reader.objects.len() && reader.nodes.len() < MAX_FIELDS {
        for index in 0..schema.types[reader.objects[at].kind].instances.len() {
            if let Err(fail) = reader.instance(at, index) {
                let reason = reader.failed(fail);
                first.get_or_insert(reason);
            }
        }
        at += 1;
    }
    Tree {
        outcome: first.map_or(Outcome::Complete, Outcome::Incomplete),
        fields: reader.fields(),
    }
}

fn plural(count: u64) -> String {
    format!("{count} byte{}", if count == 1 { "" } else { "s" })
}

impl<'a, S: Source> Reader<'a, S> {
    fn node(
        &mut self,
        parent: Option<usize>,
        order: usize,
        name: String,
        kind: String,
    ) -> Result<usize> {
        if self.nodes.len() >= MAX_FIELDS {
            return Err(format!("only the first {MAX_FIELDS} fields are shown").into());
        }
        self.nodes.push(Node {
            parent,
            order,
            name,
            kind,
            value: String::new(),
            span: None,
            wrong: false,
        });
        Ok(self.nodes.len() - 1)
    }

    fn path(&self, node: usize) -> String {
        let mut names = Vec::new();
        let mut next = Some(node);
        while let Some(index) = next {
            let node = &self.nodes[index];
            // An element has the name of its list in its own.
            let in_list = node.name.ends_with(']');
            names.push(&*node.name);
            next = match node.parent {
                Some(list) if in_list => self.nodes[list].parent,
                parent => parent,
            };
        }
        if names.len() > 1 {
            names.pop();
        }
        names.reverse();
        names.join(".")
    }

    /// Mark the field that failed, and say where and why.
    fn failed(&mut self, fail: Fail) -> String {
        let Some(node) = fail.node else {
            return fail.reason;
        };
        self.nodes[node].value.clone_from(&fail.reason);
        self.nodes[node].wrong = true;
        format!("{}: {}", self.path(node), fail.reason)
    }

    fn fields(&self) -> Vec<Field> {
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); self.nodes.len()];
        for (index, node) in self.nodes.iter().enumerate() {
            if let Some(parent) = node.parent {
                children[parent].push(index);
            }
        }
        let mut fields = Vec::with_capacity(self.nodes.len());
        let mut open = if self.nodes.is_empty() {
            Vec::new()
        } else {
            vec![(0, 0)]
        };
        while let Some((index, depth)) = open.pop() {
            let node = &self.nodes[index];
            fields.push(Field {
                depth,
                name: node.name.clone(),
                path: self.path(index),
                kind: node.kind.clone(),
                value: node.value.clone(),
                span: node.span,
                wrong: node.wrong,
            });
            let below = &mut children[index];
            below.sort_by_key(|child| self.nodes[*child].order);
            open.extend(below.iter().rev().map(|child| (*child, depth + 1)));
        }
        fields
    }

    /// Read the fields of one structure from where its stream is.
    fn object(
        &mut self,
        kind: usize,
        arguments: Vec<Value>,
        parent: Option<usize>,
        stream: usize,
        node: usize,
    ) -> Result<usize> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(format!("more than {MAX_DEPTH} structures inside each other").into());
        }
        let schema = self.schema;
        let kind_of = &schema.types[kind];
        if arguments.len() != kind_of.parameters.len() {
            return Err(format!(
                "{} needs {} values in parentheses",
                kind_of.name,
                kind_of.parameters.len()
            )
            .into());
        }
        let object = self.objects.len();
        self.objects.push(Object {
            kind,
            parent,
            stream,
            node,
            values: kind_of.parameters.iter().cloned().zip(arguments).collect(),
            running: HashSet::new(),
        });
        let start = self.streams[stream].at;
        let mut done = Ok(object);
        for (order, field) in kind_of.fields.iter().enumerate() {
            if let Err(fail) = self.field(object, field, order) {
                done = Err(fail);
                break;
            }
        }
        // A structure that ends early still has the bytes up to there.
        let stream = &self.streams[stream];
        let end = stream.at + u64::from(stream.bit > 0);
        if end > start {
            self.nodes[node].span = Some((stream.start + start, end - start));
        }
        self.depth -= 1;
        done
    }

    fn instance(&mut self, object: usize, index: usize) -> Result<Value> {
        let schema = self.schema;
        let kind = &schema.types[self.objects[object].kind];
        let field = &kind.instances[index];
        if let Some(value) = self.objects[object].values.get(&field.id) {
            return Ok(value.clone());
        }
        if !self.objects[object].running.insert(index) {
            return Err(format!("{} needs itself", field.id).into());
        }
        self.depth += 1;
        let result = if self.depth > MAX_DEPTH {
            Err(format!("more than {MAX_DEPTH} values need each other").into())
        } else {
            self.field(object, field, kind.fields.len() + index)
        };
        self.depth -= 1;
        // One that failed is not read again.
        if result.is_err() {
            self.objects[object]
                .values
                .insert(field.id.clone(), Value::Absent);
        }
        result
    }

    fn field(&mut self, object: usize, field: &'a Attribute, order: usize) -> Result<Value> {
        let scope = Scope::of(object);
        let parent = self.objects[object].node;
        let node_of = |reader: &mut Self| {
            let kind = reader.kind_name(object, field, &field.kind);
            reader.node(Some(parent), order, field.id.clone(), kind)
        };
        let here = |node: usize| {
            move |fail: Fail| Fail {
                node: fail.node.or(Some(node)),
                ..fail
            }
        };
        let wanted = match &field.condition {
            Some(condition) => match self.eval(condition, &scope).and_then(truth) {
                Ok(wanted) => wanted,
                Err(fail) => {
                    let node = node_of(self)?;
                    return Err(here(node)(fail));
                }
            },
            None => true,
        };
        if !wanted {
            self.objects[object]
                .values
                .insert(field.id.clone(), Value::Absent);
            return Ok(Value::Absent);
        }
        let node = node_of(self)?;
        let value = self.placed(object, field, node).map_err(here(node))?;
        self.objects[object]
            .values
            .insert(field.id.clone(), value.clone());
        Ok(value)
    }

    /// Go to the place of a field, read it, and return.
    fn placed(&mut self, object: usize, field: &'a Attribute, node: usize) -> Result<Value> {
        let scope = Scope::of(object);
        if let Some(expression) = &field.value {
            let value = self.eval(expression, &scope)?;
            let value = self.in_enum(object, field, value)?;
            self.nodes[node].value = self.shown(&value)?;
            return Ok(value);
        }
        let stream = match &field.stream {
            Some(expression) => match self.eval(expression, &scope)? {
                Value::Stream(stream) => stream,
                _ => return Err("io needs the _io of a structure".into()),
            },
            None => self.objects[object].stream,
        };
        let back = match &field.position {
            Some(expression) => {
                let place = self.size(expression, &scope)?;
                let stream = &mut self.streams[stream];
                if place > stream.len {
                    return Err(format!(
                        "the offset {place:X} is behind the end at {:X}",
                        stream.len
                    )
                    .into());
                }
                let back = (stream.at, stream.bit);
                (stream.at, stream.bit) = (place, 0);
                Some(back)
            }
            None => None,
        };
        let value = self.repeated(object, field, stream, node);
        if let Some(back) = back {
            (self.streams[stream].at, self.streams[stream].bit) = back;
        }
        value
    }

    fn repeated(
        &mut self,
        object: usize,
        field: &'a Attribute,
        stream: usize,
        node: usize,
    ) -> Result<Value> {
        let times = match &field.repeat {
            Repeat::Once => return self.element(object, field, stream, node, Scope::of(object)),
            Repeat::Times(times) => Some(self.size(times, &Scope::of(object))?),
            Repeat::ToEnd | Repeat::Until(_) => None,
        };
        let kind = std::mem::take(&mut self.nodes[node].kind);
        self.nodes[node].kind = format!("{kind}[]");
        let first = self.streams[stream].at;
        let mut items = Vec::new();
        let done = loop {
            let index = items.len();
            let place = (self.streams[stream].at, self.streams[stream].bit);
            if times.is_some_and(|times| index as u64 >= times) {
                break Ok(());
            }
            if matches!(field.repeat, Repeat::ToEnd) && place.0 >= self.streams[stream].len {
                break Ok(());
            }
            let scope = || Scope {
                object,
                item: None,
                index: Some(index as i128),
            };
            let name = format!("{}[{index}]", field.id);
            let element = match self.node(Some(node), index, name, kind.clone()) {
                Ok(element) => element,
                Err(fail) => break Err(fail),
            };
            match self.element(object, field, stream, element, scope()) {
                Ok(value) => items.push(value),
                Err(fail) => {
                    break Err(Fail {
                        node: fail.node.or(Some(element)),
                        ..fail
                    });
                }
            }
            if let Repeat::Until(condition) = &field.repeat {
                let scope = Scope {
                    item: items.last().cloned(),
                    ..scope()
                };
                match self.eval(condition, &scope).and_then(truth) {
                    Ok(true) => break Ok(()),
                    Ok(false) => {}
                    Err(fail) => break Err(fail),
                }
            } else if times.is_none()
                && place == (self.streams[stream].at, self.streams[stream].bit)
            {
                break Err("an element without bytes repeats up to the end".into());
            }
        };
        let stream = &self.streams[stream];
        let end = stream.at + u64::from(stream.bit > 0);
        if end > first {
            self.nodes[node].span = Some((stream.start + first, end - first));
        }
        self.nodes[node].value = match items.len() {
            1 => "1 element".into(),
            count => format!("{count} elements"),
        };
        done.map(|()| Value::List(Rc::new(items)))
    }

    /// The type of the first case with an equal value.
    fn chosen(&mut self, kind: &'a Kind, scope: &Scope) -> Result<Option<&'a Kind>> {
        let Kind::Switch(on, cases) = kind else {
            return Ok(Some(kind));
        };
        let on = self.eval(on, scope)?;
        for (case, kind) in cases {
            let equal = match case {
                Some(case) => {
                    let case = self.eval(case, scope)?;
                    self.equal(&on, &case)?
                }
                None => true,
            };
            if equal {
                return self.chosen(kind, scope);
            }
        }
        Ok(None)
    }

    fn element(
        &mut self,
        object: usize,
        field: &'a Attribute,
        stream: usize,
        node: usize,
        scope: Scope,
    ) -> Result<Value> {
        let kind = self.chosen(&field.kind, &scope)?;
        if let (Kind::Switch(..), Some(kind)) = (&field.kind, kind) {
            self.nodes[node].kind = self.kind_name(object, field, kind);
        }
        if let Some(wanted) = &field.contents {
            let at = self.take(stream, wanted.len() as u64)?;
            self.nodes[node].span = span(at, wanted.len() as u64);
            let len = wanted.len() as u64;
            if *self.load(at, len)? != **wanted {
                let wanted: Vec<_> = wanted.iter().map(|byte| format!("{byte:02X}")).collect();
                return Err(format!("expected {}", wanted.join(" ")).into());
            }
            let value = Value::Bytes(at, len);
            self.nodes[node].value = self.shown(&value)?;
            return Ok(value);
        }
        let Some(kind) = kind else {
            // No case fits. A field with a size is there as bytes.
            return match self.region(field, stream, &scope)? {
                Some((at, len, _)) => {
                    self.nodes[node].kind = "bytes".into();
                    self.nodes[node].span = span(at, len);
                    let value = Value::Bytes(at, len);
                    self.nodes[node].value = self.shown(&value)?;
                    Ok(value)
                }
                None => {
                    self.nodes[node].value = "no case fits".into();
                    Ok(Value::Absent)
                }
            };
        };
        let value = match kind {
            Kind::Unsigned(size, _) | Kind::Signed(size, _) | Kind::Float(size, _) => {
                let at = self.take(stream, u64::from(*size))?;
                self.nodes[node].span = span(at, u64::from(*size));
                let mut bytes = [0; 8];
                let used = &mut bytes[..usize::from(*size)];
                self.copy(at, used)?;
                number(kind, used, self.order(object, kind)?)
            }
            Kind::Bits(count, order) => {
                let order =
                    order.unwrap_or_else(|| self.schema.bit_endian(self.objects[object].kind));
                let (value, span) = self.bits(stream, *count, order)?;
                self.nodes[node].span = Some(span);
                let is_flag = *count == 1 && field.enumeration.is_none();
                if is_flag {
                    Value::Bool(value != 0)
                } else {
                    Value::Int(i128::from(value))
                }
            }
            Kind::Bytes | Kind::Text => {
                let Some((at, len, used)) = self.region(field, stream, &scope)? else {
                    return Err("a size or a terminator is missing".into());
                };
                self.nodes[node].span = span(at, len);
                if matches!(kind, Kind::Text) {
                    let encoding = self.encoding(object, field);
                    let bytes = self.load(at, used)?;
                    Value::Text(decode(&bytes, encoding).into())
                } else {
                    Value::Bytes(at, used)
                }
            }
            Kind::User(path, arguments) => {
                let owner = self.objects[object].kind;
                let Some(kind) = self.schema.find_type(owner, path) else {
                    return Err(format!("there is no type {}", path.join("::")).into());
                };
                let arguments = arguments
                    .iter()
                    .map(|argument| self.eval(argument, &scope))
                    .collect::<Result<Vec<_>>>()?;
                let region = self.region(field, stream, &scope)?;
                let inner = match region {
                    Some((at, len, used)) => {
                        self.nodes[node].span = span(at, len);
                        self.streams.push(Stream {
                            start: at,
                            len: used,
                            at: 0,
                            bit: 0,
                        });
                        self.streams.len() - 1
                    }
                    None => {
                        self.align(stream);
                        stream
                    }
                };
                let made = self.object(kind, arguments, Some(object), inner, node);
                // The size says how long it is, and not what was read of it.
                if let Some((at, len, _)) = region {
                    self.nodes[node].span = span(at, len);
                }
                Value::Object(made?)
            }
            Kind::Switch(..) => return Err("a type with cases inside another one".into()),
        };
        let value = self.in_enum(object, field, value)?;
        if !matches!(value, Value::Object(_)) {
            self.nodes[node].value = self.shown(&value)?;
        }
        if let Some(check) = &field.check {
            self.check(check, &value, scope)?;
        }
        Ok(value)
    }

    fn check(&mut self, check: &'a Check, value: &Value, mut scope: Scope) -> Result<()> {
        scope.item = Some(value.clone());
        let fits = match check {
            Check::Equal(wanted) => {
                let wanted = self.eval(wanted, &scope)?;
                self.equal(value, &wanted)?
            }
            Check::Range(low, high) => {
                let mut fits = true;
                for (limit, wrong) in [
                    (low, std::cmp::Ordering::Less),
                    (high, std::cmp::Ordering::Greater),
                ] {
                    if let Some(limit) = limit {
                        let limit = self.eval(limit, &scope)?;
                        fits &= self.compare(value, &limit)? != wrong;
                    }
                }
                fits
            }
            Check::AnyOf(values) => {
                let mut fits = false;
                for wanted in values {
                    let wanted = self.eval(wanted, &scope)?;
                    fits |= self.equal(value, &wanted)?;
                }
                fits
            }
            Check::True(condition) => truth(self.eval(condition, &scope)?)?,
            Check::InEnum => match value {
                Value::Member(names, number) => self.schema.enums[*names].contains_key(number),
                _ => false,
            },
        };
        if fits {
            return Ok(());
        }
        Err(format!("{} is not valid here", self.shown(value)?).into())
    }

    /// The bytes that the size or the terminator of a field gives: where they
    /// begin, how many the field takes, and how many of them are its value.
    fn region(
        &mut self,
        field: &Attribute,
        stream: usize,
        scope: &Scope,
    ) -> Result<Option<(u64, u64, u64)>> {
        self.align(stream);
        let left = self.streams[stream].len - self.streams[stream].at;
        let len = match &field.size {
            Some(size) => self.size(size, scope)?,
            None if field.to_end => left,
            None => {
                let Some(end) = field.terminator else {
                    return Ok(None);
                };
                let at = self.streams[stream].start + self.streams[stream].at;
                let (len, used) = match self.find(at, left, end)? {
                    Some(found) => (
                        found + u64::from(field.consume),
                        found + u64::from(field.include),
                    ),
                    None if field.end_is_error => {
                        return Err(format!("there is no {end:02X} up to the end").into());
                    }
                    None => (left, left),
                };
                let at = self.take(stream, len)?;
                return Ok(Some((at, len, used)));
            }
        };
        let at = self.take(stream, len)?;
        let mut used = len;
        if let Some(end) = field.terminator
            && let Some(found) = self.find(at, used, end)?
        {
            used = found + u64::from(field.include);
        } else if let Some(padding) = field.padding {
            while used > 0 {
                let mut last = [0];
                self.copy(at + used - 1, &mut last)?;
                if last[0] != padding {
                    break;
                }
                used -= 1;
            }
        }
        Ok(Some((at, len, used)))
    }

    fn find(&self, at: u64, len: u64, wanted: u8) -> Result<Option<u64>> {
        let mut block = [0; 4096];
        let mut done = 0;
        while done < len {
            let count = (len - done).min(block.len() as u64) as usize;
            self.copy(at + done, &mut block[..count])?;
            if let Some(found) = block[..count].iter().position(|byte| *byte == wanted) {
                return Ok(Some(done + found as u64));
            }
            done += count as u64;
        }
        Ok(None)
    }

    fn align(&mut self, stream: usize) {
        let stream = &mut self.streams[stream];
        if stream.bit > 0 {
            stream.at += 1;
            stream.bit = 0;
        }
    }

    /// Go over some bytes and return their offset in the source.
    fn take(&mut self, stream: usize, len: u64) -> Result<u64> {
        self.align(stream);
        let stream = &mut self.streams[stream];
        let left = stream.len - stream.at;
        let at = stream.start + stream.at;
        if len > left {
            return Err(format!(
                "needs {} at {at:X}, and {} left",
                plural(len),
                match left {
                    1 => "1 is".into(),
                    left => format!("{left} are"),
                }
            )
            .into());
        }
        stream.at += len;
        Ok(at)
    }

    fn bits(&mut self, stream: usize, count: u8, order: Endian) -> Result<(u64, (u64, u64))> {
        let (at, bit) = (self.streams[stream].at, self.streams[stream].bit);
        let end = usize::from(bit) + usize::from(count);
        let touched = end.div_ceil(8) as u64;
        let (start, left) = {
            let stream = &self.streams[stream];
            (stream.start + at, stream.len - at)
        };
        if touched > left {
            return Err(format!("needs {count} bits at {start:X}, behind the end").into());
        }
        let mut bytes = [0; 9];
        self.copy(start, &mut bytes[..touched as usize])?;
        let mut value = 0u64;
        for index in 0..usize::from(count) {
            let place = usize::from(bit) + index;
            let byte = bytes[place / 8];
            match order {
                Endian::Big => value = value << 1 | u64::from(byte >> (7 - place % 8) & 1),
                Endian::Little => value |= u64::from(byte >> (place % 8) & 1) << index,
            }
        }
        let stream = &mut self.streams[stream];
        stream.at = at + (end / 8) as u64;
        stream.bit = (end % 8) as u8;
        Ok((value, (start, touched)))
    }

    fn copy(&self, at: u64, into: &mut [u8]) -> Result<()> {
        if self.source.read(at, into) {
            Ok(())
        } else {
            Err(format!("the bytes at {at:X} cannot be read").into())
        }
    }

    fn load(&self, at: u64, len: u64) -> Result<Rc<[u8]>> {
        if len > MAX_LOADED {
            return Err(format!("{len} bytes are too many for a value").into());
        }
        let mut bytes = vec![0; len as usize];
        self.copy(at, &mut bytes)?;
        Ok(bytes.into())
    }

    fn order(&self, object: usize, kind: &Kind) -> Result<Endian> {
        let (Kind::Unsigned(size, order) | Kind::Signed(size, order) | Kind::Float(size, order)) =
            kind
        else {
            return Ok(Endian::Little);
        };
        match order.or_else(|| self.schema.endian(self.objects[object].kind)) {
            Some(order) => Ok(order),
            None if *size == 1 => Ok(Endian::Little),
            None => Err("the description has no byte order for this number".into()),
        }
    }

    fn encoding(&self, object: usize, field: &Attribute) -> Encoding {
        field
            .encoding
            .as_ref()
            .or_else(|| self.schema.encoding(self.objects[object].kind))
            .map_or(Encoding::Utf8, |(_, encoding)| *encoding)
    }

    /// The type for the user: `u4le`, `str(UTF-8)` or `u2be:protocol`.
    fn kind_name(&self, object: usize, field: &Attribute, kind: &Kind) -> String {
        let owner = self.objects[object].kind;
        let order = |order: Option<Endian>| match order.or_else(|| self.schema.endian(owner)) {
            Some(Endian::Little) => "le",
            Some(Endian::Big) => "be",
            None => "",
        };
        let mut name = match kind {
            _ if field.value.is_some() => "value".into(),
            Kind::Bytes => "bytes".into(),
            Kind::Unsigned(1, _) => "u1".into(),
            Kind::Signed(1, _) => "s1".into(),
            Kind::Unsigned(size, own) => format!("u{size}{}", order(*own)),
            Kind::Signed(size, own) => format!("s{size}{}", order(*own)),
            Kind::Float(size, own) => format!("f{size}{}", order(*own)),
            Kind::Bits(count, _) => format!("b{count}"),
            Kind::Text => {
                let encoding = field
                    .encoding
                    .as_ref()
                    .or_else(|| self.schema.encoding(owner));
                match encoding {
                    Some((name, Encoding::Other)) => format!("str({name},shown-as-ASCII)"),
                    Some((name, _)) => format!("str({name})"),
                    None => "str(UTF-8)".into(),
                }
            }
            Kind::User(path, _) => path.join("::"),
            Kind::Switch(..) => "switch".into(),
        };
        if let Some(path) = &field.enumeration {
            name.push(':');
            name.push_str(&path.join("::"));
        }
        name
    }

    fn in_enum(&self, object: usize, field: &Attribute, value: Value) -> Result<Value> {
        let Some(path) = &field.enumeration else {
            return Ok(value);
        };
        let owner = self.objects[object].kind;
        match (self.schema.find_enum(owner, path), value) {
            (Some(names), Value::Int(number)) => Ok(Value::Member(names, number)),
            (Some(names), Value::Bool(flag)) => Ok(Value::Member(names, i128::from(flag))),
            (Some(_), value @ Value::Member(..)) => Ok(value),
            _ => Err("only a number can have an enum".into()),
        }
    }

    fn shown(&self, value: &Value) -> Result<String> {
        Ok(match value {
            Value::Int(number) => number_text(*number),
            Value::Float(number) => number.to_string(),
            Value::Bool(flag) => flag.to_string(),
            Value::Text(text) => quoted(text),
            Value::Member(names, number) => match self.schema.enums[*names].get(number) {
                Some(name) => format!("{name} ({})", number_text(*number)),
                None => format!("{}, without a name", number_text(*number)),
            },
            Value::Bytes(at, len) => {
                let len = *len;
                let mut head = vec![0; len.min(SHOWN_BYTES) as usize];
                self.copy(*at, &mut head)?;
                let digits: Vec<_> = head.iter().map(|byte| format!("{byte:02X}")).collect();
                if len > SHOWN_BYTES {
                    format!("{} ... {}", digits.join(" "), plural(len))
                } else if len == 0 {
                    "empty".into()
                } else {
                    digits.join(" ")
                }
            }
            Value::List(items) => format!("{} elements", items.len()),
            Value::Object(object) => {
                format!("see {}", self.path(self.objects[*object].node))
            }
            Value::Stream(_) => "a stream".into(),
            Value::Absent => "not there".into(),
        })
    }

    /// A size, a count or an offset.
    fn size(&mut self, expression: &Expr, scope: &Scope) -> Result<u64> {
        match self.eval(expression, scope)? {
            Value::Int(number) | Value::Member(_, number) => u64::try_from(number)
                .map_err(|_| format!("{number} cannot be a size or an offset").into()),
            _ => Err("a size or an offset has to be a number".into()),
        }
    }

    fn member(&mut self, object: usize, name: &str) -> Result<Value> {
        match name {
            "_io" => return Ok(Value::Stream(self.objects[object].stream)),
            "_root" => return Ok(Value::Object(0)),
            "_parent" => {
                return match self.objects[object].parent {
                    Some(parent) => Ok(Value::Object(parent)),
                    None => Err("the whole file has no _parent".into()),
                };
            }
            _ => {}
        }
        let value = match self.objects[object].values.get(name) {
            Some(value) => value.clone(),
            None => {
                let kind = &self.schema.types[self.objects[object].kind];
                match kind.instances.iter().position(|field| field.id == name) {
                    Some(index) => self.instance(object, index)?,
                    None if kind.fields.iter().any(|field| field.id == name) => {
                        return Err(format!("{name} is not read yet").into());
                    }
                    None => return Err(format!("{} has no field {name}", kind.name).into()),
                }
            }
        };
        match value {
            Value::Absent => Err(format!("{name} is not there").into()),
            value => Ok(value),
        }
    }

    fn eval(&mut self, expression: &Expr, scope: &Scope) -> Result<Value> {
        Ok(match expression {
            Expr::Int(number) => Value::Int(*number),
            Expr::Float(number) => Value::Float(*number),
            Expr::Text(text) => Value::Text((&**text).into()),
            Expr::Bool(flag) => Value::Bool(*flag),
            Expr::Name(name) => match &**name {
                "_" => scope.item.clone().ok_or("there is no _ here")?,
                "_index" => Value::Int(scope.index.ok_or("there is no _index here")?),
                name => self.member(scope.object, name)?,
            },
            Expr::Member(path, name) => {
                let owner = self.objects[scope.object].kind;
                let names = self
                    .schema
                    .find_enum(owner, path)
                    .ok_or_else(|| format!("there is no enum {}", path.join("::")))?;
                let number = self.schema.enums[names]
                    .iter()
                    .find(|(_, member)| *member == name)
                    .map(|(number, _)| *number)
                    .ok_or_else(|| format!("{} has no {name}", path.join("::")))?;
                Value::Member(names, number)
            }
            Expr::List(items) => {
                let items = items.iter().map(|item| self.eval(item, scope));
                Value::List(Rc::new(items.collect::<Result<_>>()?))
            }
            Expr::Attribute(base, name, arguments) => {
                let base = self.eval(base, scope)?;
                let arguments = arguments
                    .iter()
                    .map(|argument| self.eval(argument, scope))
                    .collect::<Result<Vec<_>>>()?;
                self.attribute(&base, name, &arguments)?
            }
            Expr::Index(base, index) => {
                let base = self.eval(base, scope)?;
                let index = self.size(index, scope)?;
                self.at(&base, index)?
            }
            Expr::Not(inner) => Value::Bool(!truth(self.eval(inner, scope)?)?),
            Expr::Minus(inner) => match self.eval(inner, scope)? {
                Value::Int(number) => Value::Int(-number),
                Value::Float(number) => Value::Float(-number),
                _ => return Err("only a number can have a minus".into()),
            },
            Expr::Invert(inner) => match self.eval(inner, scope)? {
                Value::Int(number) => Value::Int(!number),
                _ => return Err("~ needs a number".into()),
            },
            Expr::Choose(condition, yes, no) => {
                let chosen = if truth(self.eval(condition, scope)?)? {
                    yes
                } else {
                    no
                };
                self.eval(chosen, scope)?
            }
            Expr::Binary(Op::And, left, right) => {
                Value::Bool(truth(self.eval(left, scope)?)? && truth(self.eval(right, scope)?)?)
            }
            Expr::Binary(Op::Or, left, right) => {
                Value::Bool(truth(self.eval(left, scope)?)? || truth(self.eval(right, scope)?)?)
            }
            Expr::Binary(op, left, right) => {
                let left = self.eval(left, scope)?;
                let right = self.eval(right, scope)?;
                self.binary(*op, &left, &right)?
            }
        })
    }

    fn at(&self, base: &Value, index: u64) -> Result<Value> {
        let missing = || Fail::from(format!("there is no element {index}"));
        match base {
            Value::List(items) => usize::try_from(index)
                .ok()
                .and_then(|index| items.get(index))
                .cloned()
                .ok_or_else(missing),
            Value::Bytes(at, len) if index < *len => {
                let mut byte = [0];
                self.copy(at + index, &mut byte)?;
                Ok(Value::Int(i128::from(byte[0])))
            }
            Value::Bytes(..) => Err(missing()),
            _ => Err("only a list has elements".into()),
        }
    }

    fn attribute(&mut self, base: &Value, name: &str, arguments: &[Value]) -> Result<Value> {
        let unknown = || Fail::from(format!("{name} is not supported for this value"));
        let int = |number: u64| Ok(Value::Int(i128::from(number)));
        match (base, name) {
            (Value::Object(object), _) => self.member(*object, name),
            (Value::Stream(stream), _) => {
                let stream = &self.streams[*stream];
                match name {
                    "size" => int(stream.len),
                    "pos" => int(stream.at),
                    "eof" => Ok(Value::Bool(stream.at >= stream.len && stream.bit == 0)),
                    _ => Err(unknown()),
                }
            }
            (Value::Int(number), "to_s") => Ok(Value::Text(number.to_string().into())),
            (Value::Int(number) | Value::Member(_, number), "to_i") => Ok(Value::Int(*number)),
            (Value::Bool(flag), "to_i") => Ok(Value::Int(i128::from(*flag))),
            (Value::Float(number), "to_i") => Ok(Value::Int(*number as i128)),
            (Value::Text(text), "length") => int(text.chars().count() as u64),
            (Value::Text(text), "reverse") => {
                Ok(Value::Text(text.chars().rev().collect::<String>().into()))
            }
            (Value::Text(text), "to_i") => {
                let radix = match arguments {
                    [] => 10,
                    [Value::Int(radix @ 2..=36)] => *radix as u32,
                    _ => return Err("to_i needs a base from 2 to 36".into()),
                };
                i128::from_str_radix(text.trim(), radix)
                    .map(Value::Int)
                    .map_err(|_| format!("{} is no number", quoted(text)).into())
            }
            (Value::Text(text), "substring") => {
                let [Value::Int(from), Value::Int(to)] = arguments else {
                    return Err("substring needs two places".into());
                };
                let count = (to - from).max(0);
                let part = text
                    .chars()
                    .skip(usize::try_from(*from).unwrap_or(0))
                    .take(usize::try_from(count).unwrap_or(0));
                Ok(Value::Text(part.collect::<String>().into()))
            }
            (Value::Bytes(at, len), _) => {
                let (at, len) = (*at, *len);
                match (name, arguments) {
                    ("size" | "length", []) => int(len),
                    ("first", []) => self.at(base, 0),
                    ("last", []) => self.at(base, len.saturating_sub(1)),
                    ("to_s", [Value::Text(name)]) => {
                        let encoding = match &*name.to_ascii_uppercase() {
                            "ASCII" => Encoding::Ascii,
                            "UTF-8" => Encoding::Utf8,
                            "UTF-16LE" => Encoding::Utf16(Endian::Little),
                            "UTF-16BE" => Encoding::Utf16(Endian::Big),
                            "ISO-8859-1" => Encoding::Latin1,
                            _ => return Err(format!("the encoding {name} is not supported").into()),
                        };
                        let bytes = self.load(at, len)?;
                        Ok(Value::Text(decode(&bytes, encoding).into()))
                    }
                    _ => Err(unknown()),
                }
            }
            (Value::List(items), "size" | "length") => int(items.len() as u64),
            (Value::List(_), "first") => self.at(base, 0),
            (Value::List(items), "last") => self.at(base, items.len().saturating_sub(1) as u64),
            (Value::List(items), "min" | "max") => {
                let wanted = if name == "min" {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Greater
                };
                let mut best = items.first().ok_or("the list is empty")?.clone();
                for item in items.iter() {
                    if self.compare(item, &best)? == wanted {
                        best = item.clone();
                    }
                }
                Ok(best)
            }
            _ => Err(unknown()),
        }
    }

    /// The bytes of a value that can be compared with bytes.
    fn as_bytes(&self, value: &Value) -> Result<Option<Rc<[u8]>>> {
        match value {
            Value::Bytes(at, len) => self.load(*at, *len).map(Some),
            Value::List(items) => Ok(items
                .iter()
                .map(|item| match item {
                    Value::Int(number) => u8::try_from(*number).ok(),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()
                .map(Into::into)),
            _ => Ok(None),
        }
    }

    fn equal(&self, left: &Value, right: &Value) -> Result<bool> {
        match (left, right) {
            (Value::Bool(left), Value::Bool(right)) => Ok(left == right),
            (Value::Object(left), Value::Object(right)) => Ok(left == right),
            (Value::Member(left, a), Value::Member(right, b)) => Ok(left == right && a == b),
            _ => Ok(self.compare(left, right)? == std::cmp::Ordering::Equal),
        }
    }

    fn compare(&self, left: &Value, right: &Value) -> Result<std::cmp::Ordering> {
        let different = || Fail::from("two values of different types are compared");
        match (left, right) {
            (
                Value::Int(left) | Value::Member(_, left),
                Value::Int(right) | Value::Member(_, right),
            ) => Ok(left.cmp(right)),
            (Value::Text(left), Value::Text(right)) => Ok(left.cmp(right)),
            (Value::Int(_) | Value::Float(_), Value::Int(_) | Value::Float(_)) => float(left)
                .partial_cmp(&float(right))
                .ok_or_else(|| "a value is not a number".into()),
            _ => match (self.as_bytes(left)?, self.as_bytes(right)?) {
                (Some(left), Some(right)) => Ok(left.cmp(&right)),
                _ => Err(different()),
            },
        }
    }

    fn binary(&self, op: Op, left: &Value, right: &Value) -> Result<Value> {
        use std::cmp::Ordering::{Greater, Less};
        match op {
            Op::Equal => return Ok(Value::Bool(self.equal(left, right)?)),
            Op::Different => return Ok(Value::Bool(!self.equal(left, right)?)),
            Op::Less => return Ok(Value::Bool(self.compare(left, right)? == Less)),
            Op::LessEqual => return Ok(Value::Bool(self.compare(left, right)? != Greater)),
            Op::Greater => return Ok(Value::Bool(self.compare(left, right)? == Greater)),
            Op::GreaterEqual => return Ok(Value::Bool(self.compare(left, right)? != Less)),
            _ => {}
        }
        match (left, right) {
            (Value::Int(left), Value::Int(right)) => calculated(op, *left, *right).map(Value::Int),
            (Value::Text(left), Value::Text(right)) if op == Op::Add => {
                Ok(Value::Text(format!("{left}{right}").into()))
            }
            (Value::Int(_) | Value::Float(_), Value::Int(_) | Value::Float(_)) => {
                let (left, right) = (float(left), float(right));
                Ok(Value::Float(match op {
                    Op::Add => left + right,
                    Op::Subtract => left - right,
                    Op::Multiply => left * right,
                    Op::Divide => left / right,
                    _ => return Err("this operation needs whole numbers".into()),
                }))
            }
            _ => Err("a calculation needs two numbers or two texts".into()),
        }
    }
}

fn calculated(op: Op, left: i128, right: i128) -> Result<i128> {
    let result = match op {
        Op::Add => left.checked_add(right),
        Op::Subtract => left.checked_sub(right),
        Op::Multiply => left.checked_mul(right),
        Op::Divide | Op::Modulo if right == 0 => return Err("a division by zero".into()),
        // Down to the lower number, as Kaitai Struct divides.
        Op::Divide => {
            let (whole, rest) = (left / right, left % right);
            Some(whole - i128::from(rest != 0 && (rest < 0) != (right < 0)))
        }
        Op::Modulo => Some(left.rem_euclid(right)),
        Op::BitAnd => Some(left & right),
        Op::BitOr => Some(left | right),
        Op::BitXor => Some(left ^ right),
        Op::Left => u32::try_from(right)
            .ok()
            .filter(|count| *count < 64)
            .and_then(|count| left.checked_mul(1 << count)),
        Op::Right => u32::try_from(right)
            .ok()
            .map(|count| left >> count.min(127)),
        _ => None,
    };
    result.ok_or_else(|| "a number is too large".into())
}

fn span(at: u64, len: u64) -> Option<(u64, u64)> {
    (len > 0).then_some((at, len))
}

fn truth(value: Value) -> Result<bool> {
    match value {
        Value::Bool(flag) => Ok(flag),
        _ => Err("a condition has to be true or false".into()),
    }
}

fn float(value: &Value) -> f64 {
    match value {
        Value::Int(number) => *number as f64,
        Value::Float(number) => *number,
        _ => f64::NAN,
    }
}

fn number(kind: &Kind, bytes: &[u8], order: Endian) -> Value {
    let mut value = 0u64;
    for index in 0..bytes.len() {
        value = value << 8
            | u64::from(match order {
                Endian::Big => bytes[index],
                Endian::Little => bytes[bytes.len() - 1 - index],
            });
    }
    let unused = 64 - 8 * bytes.len() as u32;
    match kind {
        Kind::Signed(..) => Value::Int(i128::from((value << unused) as i64 >> unused)),
        Kind::Float(4, _) => Value::Float(f64::from(f32::from_bits(value as u32))),
        Kind::Float(..) => Value::Float(f64::from_bits(value)),
        _ => Value::Int(i128::from(value)),
    }
}

fn decode(bytes: &[u8], encoding: Encoding) -> String {
    match encoding {
        Encoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        Encoding::Latin1 => bytes.iter().copied().map(char::from).collect(),
        Encoding::Ascii | Encoding::Other => bytes
            .iter()
            .map(|byte| {
                if byte.is_ascii() {
                    char::from(*byte)
                } else {
                    char::REPLACEMENT_CHARACTER
                }
            })
            .collect(),
        Encoding::Utf16(order) => {
            let units = bytes.chunks(2).map(|pair| match (pair, order) {
                ([low, high], Endian::Little) => u16::from_le_bytes([*low, *high]),
                ([high, low], Endian::Big) => u16::from_be_bytes([*high, *low]),
                _ => 0xFFFD,
            });
            char::decode_utf16(units)
                .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect()
        }
    }
}

fn number_text(number: i128) -> String {
    if number < 10 {
        number.to_string()
    } else {
        format!("{number} (0x{number:X})")
    }
}

fn quoted(text: &str) -> String {
    let mut result = String::from("\"");
    for (index, character) in text.chars().enumerate() {
        if index == MAX_TEXT {
            result.push_str("\" ...");
            return result;
        }
        match character {
            '\n' => result.push_str("\\n"),
            '\0' => result.push_str("\\0"),
            character if character.is_control() => result.push('?'),
            character => result.push(character),
        }
    }
    result.push('"');
    result
}
