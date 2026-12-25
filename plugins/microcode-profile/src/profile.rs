//! The checked form of a profile.

use std::collections::BTreeMap;

use hiewbie_strict_json as json;

use crate::node::{Node, Result, hex, shown};

const MAX_FIELDS: usize = 64;
const MAX_TABLES: usize = 64;
/// Entries of all tables together.
const MAX_ENTRIES: usize = 4096;
const MAX_RULES: usize = 1024;
/// Operations of a rule, operands of an operation and flags of a rule.
const MAX_PARTS: usize = 8;
const MAX_RANGES: usize = 1024;
const MAX_NAME: usize = 24;
const MAX_TITLE: usize = 60;
const MAX_NOTE: usize = 400;
const MAX_NOTES: usize = 16;

/// What the bits above the word mean.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Padding {
    /// They are zero. Another value makes the record unknown.
    Zero,
    /// They have no meaning.
    Ignore,
}

/// How a record becomes a word.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Layout {
    pub bytes: usize,
    pub bits: u32,
    pub big_endian: bool,
    pub padding: Padding,
}

/// Bits of a word that must have a value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pattern {
    pub(crate) mask: u64,
    pub(crate) value: u64,
}

impl Pattern {
    pub const fn matches(self, word: u64) -> bool {
        word & self.mask == self.value
    }

    /// Whether some word matches both.
    const fn overlaps(self, other: Self) -> bool {
        (self.value ^ other.value) & self.mask & other.mask == 0
    }
}

#[derive(Debug, PartialEq)]
pub struct Field {
    pub name: String,
    /// Positions in the word, the most significant bit of the field first.
    pub(crate) bits: Vec<u32>,
}

impl Field {
    pub fn read(&self, word: u64) -> u64 {
        let mut value = 0;
        for bit in &self.bits {
            value = value << 1 | (word >> bit & 1);
        }
        value
    }
}

/// A name in a row: a fixed one, or the entry of a table for a field.
#[derive(Debug, PartialEq)]
pub enum Name {
    Fixed(String),
    Table { field: usize, table: usize },
}

#[derive(Debug, PartialEq)]
pub enum Argument {
    Name(Name),
    Number { field: usize, decimal: bool },
}

impl Argument {
    /// The field that gives the operand its value.
    pub const fn field(&self) -> Option<usize> {
        match self {
            Self::Name(Name::Fixed(_)) => None,
            Self::Name(Name::Table { field, .. }) | Self::Number { field, .. } => Some(*field),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetKind {
    Jump,
    Branch,
    Call,
}

#[derive(Debug, PartialEq)]
pub enum TargetRule {
    /// The field replaces the low bits of the address of the record.
    Low { field: usize },
    /// The field selects an address in a table.
    Table { field: usize, table: usize },
}

impl TargetRule {
    pub const fn field(&self) -> usize {
        match self {
            Self::Low { field } | Self::Table { field, .. } => *field,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct OperationRule {
    pub name: Name,
    pub arguments: Vec<Argument>,
    pub infix: bool,
    /// Words that do not have this operation.
    pub unless: Option<Pattern>,
    pub target: Option<(TargetKind, TargetRule)>,
}

#[derive(Debug, PartialEq)]
pub struct Rule {
    pub pattern: Pattern,
    pub operations: Vec<OperationRule>,
    /// Single bits with the names that a row shows when they are set.
    pub flags: Vec<(u32, String)>,
}

/// Records with consecutive logical addresses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub(crate) record: u64,
    pub(crate) count: u64,
    pub(crate) address: u64,
}

#[derive(Debug, PartialEq)]
pub struct Addresses {
    pub bits: u32,
    pub(crate) map: Vec<Range>,
    pub(crate) tables: Vec<(String, BTreeMap<u64, u64>)>,
}

impl Addresses {
    /// The address of a record that has exactly one.
    pub fn of_record(&self, record: u64) -> Option<u64> {
        single(self.map.iter().filter_map(|range| {
            let at = record.checked_sub(range.record)?;
            (at < range.count).then(|| range.address + at)
        }))
    }

    /// The record at an address that belongs to exactly one.
    pub fn record_at(&self, address: u64) -> Option<u64> {
        single(self.map.iter().filter_map(|range| {
            let at = address.checked_sub(range.address)?;
            (at < range.count).then(|| range.record + at)
        }))
    }

    pub fn selected(&self, table: usize, selector: u64) -> Option<u64> {
        self.tables.get(table)?.1.get(&selector).copied()
    }
}

/// The value on which all items agree. Two different ones are ambiguous.
fn single(mut items: impl Iterator<Item = u64>) -> Option<u64> {
    let first = items.next()?;
    items.all(|item| item == first).then_some(first)
}

#[derive(Debug, PartialEq)]
pub struct Profile {
    pub id: String,
    pub revision: String,
    pub name: String,
    pub layout: Layout,
    pub(crate) fields: Vec<Field>,
    pub(crate) tables: Vec<(String, BTreeMap<u64, String>)>,
    pub(crate) rules: Vec<Rule>,
    pub(crate) addresses: Option<Addresses>,
}

impl Profile {
    /// Read and check a profile.
    ///
    /// # Errors
    ///
    /// The place of the first mistake, as in `$.rules[2].mask`, and what is
    /// wrong there. A file that is not JSON has a line in place of a path.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let value = json::parse(bytes).map_err(|error| format!("Invalid JSON: {error}"))?;
        let root = Node::root(&value);
        // An unknown schema can have any fields, so look at its number first.
        let version = root
            .members(usize::MAX)?
            .find(|(name, _)| *name == "schema");
        let (_, version) = version.map_or_else(|| root.fail("it has no field \"schema\""), Ok)?;
        if version.number(0, u64::MAX)? != 1 {
            return version.fail("only schema 1 is supported");
        }
        let [
            _,
            _,
            id,
            revision,
            name,
            provenance,
            evidence,
            limitations,
            record,
            fields,
            tables,
            rules,
            addresses,
        ] = root.object([
            "$schema",
            "schema",
            "id",
            "revision",
            "name",
            "provenance",
            "evidence",
            "limitations",
            "record",
            "fields",
            "tables",
            "rules",
            "addresses",
        ])?;
        let id = root.need(id, "id")?;
        let id = identity(&id)?;
        let revision = root.need(revision, "revision")?;
        let revision = identity(&revision)?;
        let name = name.map_or(Ok(id), |name| name.label(MAX_TITLE))?;
        // These describe the file for its readers. The decoder has no use for
        // them, but a wrong type is a mistake.
        for notes in [provenance, evidence, limitations].into_iter().flatten() {
            for note in notes.list(0, MAX_NOTES)? {
                if note.text()?.chars().count() > MAX_NOTE {
                    return note.fail(format!("more than {MAX_NOTE} characters"));
                }
            }
        }
        let layout = layout(&root.need(record, "record")?)?;
        let addresses = addresses.map(|node| read_addresses(&node)).transpose()?;
        let fields = read_fields(&root.need(fields, "fields")?, layout.bits)?;
        let tables = tables.map_or(Ok(Vec::new()), |node| read_tables(&node))?;
        let reader = Reader {
            bits: layout.bits,
            fields: places(fields.iter().map(|field| field.name.as_str())),
            tables: places(tables.iter().map(|(name, _)| name.as_str())),
            addresses: addresses
                .as_ref()
                .map(|addresses| places(addresses.tables.iter().map(|(name, _)| name.as_str()))),
        };
        let rules = reader.rules(&root.need(rules, "rules")?)?;
        Ok(Self {
            id: id.to_owned(),
            revision: revision.to_owned(),
            name: name.to_owned(),
            layout,
            fields,
            tables,
            rules,
            addresses,
        })
    }
}

/// An id or a revision: letters, digits, dots, hyphens and underscores.
fn identity<'a>(node: &Node<'a>) -> Result<&'a str> {
    let text = node.text()?;
    if text.is_empty()
        || text.len() > 40
        || !text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return node.fail("it needs 1 to 40 letters, digits, dots, hyphens or underscores");
    }
    Ok(text)
}

fn layout(node: &Node<'_>) -> Result<Layout> {
    let [bytes, bits, endian, padding] = node.object(["bytes", "bits", "endian", "padding"])?;
    let bytes = node.need(bytes, "bytes")?.number(1, 8)?;
    let bits = node.need(bits, "bits")?.number(1, bytes * 8)?;
    // A single byte has no order, but a wider record must say it.
    if bytes > 1 && endian.is_none() {
        return node.fail("it has no field \"endian\"");
    }
    Ok(Layout {
        bytes: usize::try_from(bytes).unwrap_or(8),
        bits: u32::try_from(bits).unwrap_or(64),
        big_endian: Node::choice(endian, &[("little", false), ("big", true)])?,
        padding: Node::choice(
            padding,
            &[("zero", Padding::Zero), ("ignore", Padding::Ignore)],
        )?,
    })
}

fn read_fields(node: &Node<'_>, width: u32) -> Result<Vec<Field>> {
    let mut fields = Vec::new();
    for (name, node) in node.members(MAX_FIELDS)? {
        check_name(&node, name)?;
        let mut bits = Vec::new();
        for item in node.list(1, 64)? {
            let bit = u32::try_from(item.number(0, u64::from(width) - 1)?).unwrap_or(0);
            if bits.contains(&bit) {
                return item.fail(format!("bit {bit} appears twice"));
            }
            bits.push(bit);
        }
        fields.push(Field {
            name: name.to_owned(),
            bits,
        });
    }
    Ok(fields)
}

/// The names of fields and tables appear in rows and in messages.
fn check_name(node: &Node<'_>, name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > MAX_NAME
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return node.fail(format!(
            "its name needs 1 to {MAX_NAME} letters, digits, hyphens or underscores"
        ));
    }
    Ok(())
}

/// The number in the name of a table entry, decimal or with `0x`.
fn key(node: &Node<'_>, name: &str) -> Result<u64> {
    let decimal = || {
        let plain = !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit());
        plain.then(|| name.parse().ok()).flatten()
    };
    hex(name)
        .or_else(decimal)
        .map_or_else(|| node.fail("its name is not a number"), Ok)
}

fn read_tables(node: &Node<'_>) -> Result<Vec<(String, BTreeMap<u64, String>)>> {
    let mut tables = Vec::new();
    let mut left = MAX_ENTRIES;
    for (name, node) in node.members(MAX_TABLES)? {
        check_name(&node, name)?;
        let mut entries = BTreeMap::new();
        for (number, node) in node.members(left)? {
            let text = node.label(MAX_NAME)?.to_owned();
            if entries.insert(key(&node, number)?, text).is_some() {
                return node.fail("this number appears twice");
            }
        }
        left -= entries.len();
        tables.push((name.to_owned(), entries));
    }
    Ok(tables)
}

fn read_addresses(node: &Node<'_>) -> Result<Addresses> {
    let [bits, map, tables] = node.object(["bits", "map", "tables"])?;
    let bits = u32::try_from(node.need(bits, "bits")?.number(1, 63)?).unwrap_or(63);
    let mut ranges = Vec::new();
    let map = map.map(|map| map.list(0, MAX_RANGES)).transpose()?;
    for item in map.into_iter().flatten() {
        let [record, count, address] = item.object(["record", "count", "address"])?;
        let record = item
            .need(record, "record")?
            .number(0, u64::from(u32::MAX))?;
        let count = item.need(count, "count")?.number(1, u64::from(u32::MAX))?;
        let address = item.need(address, "address")?.wide(bits)?;
        if (address + (count - 1)) >> bits != 0 {
            return item.fail(format!("its last address has more than {bits} bits"));
        }
        ranges.push(Range {
            record,
            count,
            address,
        });
    }
    let mut named = Vec::new();
    let mut left = MAX_ENTRIES;
    let tables = tables
        .map(|tables| tables.members(MAX_TABLES))
        .transpose()?;
    for (name, node) in tables.into_iter().flatten() {
        check_name(&node, name)?;
        let mut entries = BTreeMap::new();
        for (number, node) in node.members(left)? {
            if entries
                .insert(key(&node, number)?, node.wide(bits)?)
                .is_some()
            {
                return node.fail("this number appears twice");
            }
        }
        left -= entries.len();
        named.push((name.to_owned(), entries));
    }
    Ok(Addresses {
        bits,
        map: ranges,
        tables: named,
    })
}

/// Where each name is in its list. Thousands of operands look up a name.
type Places<'a> = BTreeMap<&'a str, usize>;

fn places<'a>(names: impl Iterator<Item = &'a str>) -> Places<'a> {
    names.enumerate().map(|(at, name)| (name, at)).collect()
}

/// The names that the rules of a profile refer to.
struct Reader<'a> {
    bits: u32,
    fields: Places<'a>,
    tables: Places<'a>,
    /// The tables of the addresses, if the profile has addresses.
    addresses: Option<Places<'a>>,
}

impl Reader<'_> {
    fn field(&self, node: &Node<'_>) -> Result<usize> {
        let name = node.text()?;
        let found = self.fields.get(name).copied();
        found.map_or_else(
            || node.fail(format!("there is no field {}", shown(name))),
            Ok,
        )
    }

    fn table(&self, node: &Node<'_>) -> Result<usize> {
        let name = node.text()?;
        let found = self.tables.get(name).copied();
        found.map_or_else(
            || node.fail(format!("there is no table {}", shown(name))),
            Ok,
        )
    }

    fn pattern(
        &self,
        node: &Node<'_>,
        mask: Option<Node<'_>>,
        value: Option<Node<'_>>,
    ) -> Result<Pattern> {
        let mask = node.need(mask, "mask")?.wide(self.bits)?;
        let node = node.need(value, "value")?;
        let value = node.wide(self.bits)?;
        if value & !mask != 0 {
            return node.fail("it has bits outside the mask");
        }
        Ok(Pattern { mask, value })
    }

    fn rules(&self, node: &Node<'_>) -> Result<Vec<Rule>> {
        let mut rules: Vec<Rule> = Vec::new();
        for item in node.list(1, MAX_RULES)? {
            let [mask, value, operations, flags] =
                item.object(["mask", "value", "ops", "flags"])?;
            let pattern = self.pattern(&item, mask, value)?;
            if let Some(other) = rules.iter().position(|rule| rule.pattern.overlaps(pattern)) {
                return item.fail(format!("some words match it and also rules[{other}]"));
            }
            let mut rule = Rule {
                pattern,
                operations: Vec::new(),
                flags: Vec::new(),
            };
            for operation in item.need(operations, "ops")?.list(1, MAX_PARTS)? {
                rule.operations.push(self.operation(&operation)?);
            }
            let flags = flags.map(|flags| flags.list(0, MAX_PARTS)).transpose()?;
            for flag in flags.into_iter().flatten() {
                let [bit, name] = flag.object(["bit", "name"])?;
                let bit = flag.need(bit, "bit")?.number(0, u64::from(self.bits) - 1)?;
                let name = flag.need(name, "name")?.label(MAX_NAME)?;
                rule.flags
                    .push((u32::try_from(bit).unwrap_or(0), name.to_owned()));
            }
            rules.push(rule);
        }
        Ok(rules)
    }

    fn name(&self, node: &Node<'_>) -> Result<Name> {
        if !node.is_object() {
            return Ok(Name::Fixed(node.label(MAX_NAME)?.to_owned()));
        }
        let [field, table] = node.object(["field", "table"])?;
        Ok(Name::Table {
            field: self.field(&node.need(field, "field")?)?,
            table: self.table(&node.need(table, "table")?)?,
        })
    }

    fn argument(&self, node: &Node<'_>) -> Result<Argument> {
        if !node.is_object() {
            return Ok(Argument::Name(self.name(node)?));
        }
        let [field, table, format] = node.object(["field", "table", "format"])?;
        let field = self.field(&node.need(field, "field")?)?;
        if let Some(table) = table {
            if let Some(format) = format {
                return format.fail("an operand with a table has no format");
            }
            let table = self.table(&table)?;
            return Ok(Argument::Name(Name::Table { field, table }));
        }
        Ok(Argument::Number {
            field,
            decimal: Node::choice(format, &[("hex", false), ("decimal", true)])?,
        })
    }

    fn operation(&self, node: &Node<'_>) -> Result<OperationRule> {
        let [name, arguments, form, unless, target] =
            node.object(["name", "args", "form", "unless", "target"])?;
        let mut operation = OperationRule {
            name: self.name(&node.need(name, "name")?)?,
            arguments: Vec::new(),
            infix: Node::choice(form, &[("prefix", false), ("infix", true)])?,
            unless: None,
            target: None,
        };
        let given = arguments
            .map(|given| given.list(0, MAX_PARTS))
            .transpose()?;
        for argument in given.into_iter().flatten() {
            operation.arguments.push(self.argument(&argument)?);
        }
        if operation.infix && operation.arguments.len() != 2 {
            return node.fail("the infix form needs two operands");
        }
        if let Some(unless) = unless {
            let [mask, value] = unless.object(["mask", "value"])?;
            operation.unless = Some(self.pattern(&unless, mask, value)?);
        }
        if let Some(target) = target {
            operation.target = Some(self.target(&target)?);
        }
        Ok(operation)
    }

    fn target(&self, node: &Node<'_>) -> Result<(TargetKind, TargetRule)> {
        let [kind, low, field, table] = node.object(["kind", "low", "field", "table"])?;
        let kind = Node::choice(
            Some(node.need(kind, "kind")?),
            &[
                ("jump", TargetKind::Jump),
                ("branch", TargetKind::Branch),
                ("call", TargetKind::Call),
            ],
        )?;
        let rule = match (low, field, table) {
            (Some(low), None, None) => TargetRule::Low {
                field: self.field(&low)?,
            },
            (None, Some(field), Some(table)) => {
                let name = table.text()?;
                let known = self.addresses.as_ref();
                let Some(index) = known.and_then(|known| known.get(name)).copied() else {
                    return table.fail(format!("addresses has no table {}", shown(name)));
                };
                TargetRule::Table {
                    field: self.field(&field)?,
                    table: index,
                }
            }
            _ => return node.fail("it needs \"low\", or \"field\" and \"table\""),
        };
        Ok((kind, rule))
    }
}

impl Field {
    pub fn width(&self) -> u32 {
        u32::try_from(self.bits.len()).unwrap_or(64)
    }
}
