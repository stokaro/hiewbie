//! Example hiewbie decoder whose instruction set comes from a file of the
//! user, plugin ABI 2.
//!
//! The file is a table in a text file. The first line whose `value` is equal
//! to `record & mask` gives the text of a record:
//!
//! ```text
//! name Toy 16
//! record 2 big
//! # mask value text
//! FFFF 0000 nop
//! F000 1000 ldi r{8:4}, {x0:8}
//! F000 2000 jmp {@0:12}
//! ```
//!
//! The manifest line `config=table:table` says that the decoder `table` needs
//! the file argument `table`. The editor asks for the file once and calls
//! `hiewbie_configure`, which checks the table and answers with the size of a
//! record, a name and a state. Every call of `hiewbie_decode` gets this state
//! in front of the bytes, because a decoder call starts with a new instance.
//! `hiewbie-decoder-guest` writes the replies.
//!
//! The command `usage` counts the records that each line describes.
//!
//! Build with `examples/plugins/build.sh`; the script packs the module and
//! `opcode-table.manifest` into `opcode-table.hxe`.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

use hiewbie_decoder_guest::{
    Call, Instruction, Kind, MAX_BATCH, MAX_LENGTH, MAX_RECORD_INPUT, MAX_STATE, MAX_TEXT, Record,
    RecordCall, Role, configured, decode_records, refused, state,
};

/// The bytes from the cursor on that the command gets.
const MAX_WINDOW: usize = 64 * 1024;
const MAX_INPUT: usize = if MAX_WINDOW > MAX_RECORD_INPUT {
    MAX_WINDOW
} else {
    MAX_RECORD_INPUT
};
const MAX_OUTPUT: usize = 160 * 1024;
/// The longest record: its bits fit a `u64`.
const MAX_RECORD: usize = 8;
const MAX_NAME: usize = 60;
const MAX_RULES: usize = 1024;
const MAX_FIELDS: usize = 4;
/// The records that the command counts. With the most rules, this needs
/// about half of the fuel that a command gets.
const MAX_COUNTED: usize = 4096;

static mut INPUT: [u8; MAX_INPUT] = [0; MAX_INPUT];
static mut TABLE: [u8; MAX_STATE + 1] = [0; MAX_STATE + 1];
static mut STATE: [u8; MAX_STATE] = [0; MAX_STATE];
static mut COUNTS: [(u32, u32); MAX_RULES] = [(0, 0); MAX_RULES];
static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    /// Copy up to `len` bytes of an argument to `to` and return its length.
    fn argument(index: i32, to: *mut u8, len: i32) -> i32;
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    2
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_input(_len: i32) -> *mut u8 {
    addr_of_mut!(INPUT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(OUTPUT).cast()
}

/// Check the table of the user and keep its short form for the decode calls.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_configure(length: i32, _decoder: i32) -> i32 {
    let length = usize::try_from(length).unwrap_or(0).min(MAX_INPUT);
    // SAFETY: the host calls one export at a time, on one thread, and does
    // not touch these buffers during a call.
    let (input, state, output) = unsafe {
        (
            &*addr_of!(INPUT),
            &mut *addr_of_mut!(STATE),
            &mut *addr_of_mut!(OUTPUT),
        )
    };
    match parse(&input[..length], state) {
        Ok(table) => configured(output, table.record, table.name, &state[..table.state]),
        Err(problem) => {
            let mut buffer = [0; 200];
            let mut text = Text::new(&mut buffer);
            problem.write(&mut text);
            refused(output, text.as_str())
        }
    }
}

/// Decode the records behind the state, which are the first `state_length`
/// bytes of the input. `first` is the number of the first record.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn hiewbie_decode(
    length: i32,
    address: i64,
    count: i32,
    _decoder: i32,
    profile: i32,
    before: i32,
    order: i32,
    state_length: i32,
    first: i64,
) -> i32 {
    let call = RecordCall {
        call: Call {
            length,
            address,
            count: count.min(MAX_BATCH as i32),
            profile,
            before,
            order,
        },
        state: state_length,
        first,
    };
    // SAFETY: as in `hiewbie_configure`.
    let (input, output) = unsafe { (&*addr_of!(INPUT), &mut *addr_of_mut!(OUTPUT)) };
    let Some(rules) = state(input, call).and_then(Rules::new) else {
        return -1;
    };
    decode_records(input, call, rules.record, output, |record, out| {
        let word = rules.word(record.bytes);
        if let Some((_, rule)) = rules.find(word) {
            rule.write(word, record, out);
        }
    })
}

/// The command `usage`: how many records from the cursor on each line of the
/// table describes. A row goes to the first of them.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(length: i32) -> i32 {
    // SAFETY: as in `hiewbie_configure`; the host writes at most the given
    // number of bytes to `TABLE`.
    let (input, table, state, counts, output) = unsafe {
        let table = &mut *addr_of_mut!(TABLE);
        let length = argument(0, table.as_mut_ptr(), table.len() as i32);
        let length = usize::try_from(length).unwrap_or(0).min(table.len());
        (
            &*addr_of!(INPUT),
            &table[..length],
            &mut *addr_of_mut!(STATE),
            &mut *addr_of_mut!(COUNTS),
            &mut *addr_of_mut!(OUTPUT),
        )
    };
    let input = &input[..usize::try_from(length).unwrap_or(0).min(MAX_WINDOW)];
    let mut text = Text::new(output);
    let parsed = match parse(table, state) {
        Ok(parsed) => parsed,
        Err(problem) => {
            text.put("M ");
            problem.write(&mut text);
            text.put("\n");
            return text.len as i32;
        }
    };
    let Some(rules) = Rules::new(&state[..parsed.state]) else {
        return -1;
    };
    counts.fill((0, 0));
    let mut unknown = (0, 0);
    let mut records = 0;
    for (index, bytes) in input
        .chunks_exact(rules.record)
        .take(MAX_COUNTED)
        .enumerate()
    {
        let count = rules
            .find(rules.word(bytes))
            .and_then(|(rule, _)| counts.get_mut(rule))
            .unwrap_or(&mut unknown);
        if count.0 == 0 {
            count.1 = index as u32;
        }
        count.0 += 1;
        records += 1;
    }
    let mut row = |(count, first): (u32, u32), name: &str| {
        if count == 0 {
            text.put("V ");
        } else {
            text.put("G ");
            text.number(u64::from(first) * rules.record as u64);
            text.put(" ");
            text.number(rules.record as u64);
            text.put(" ");
        }
        let start = text.len;
        text.number(u64::from(count));
        while text.len < start + 6 {
            text.put(" ");
        }
        text.put(name);
        text.put("\n");
    };
    row(unknown, "no line of the table");
    for (rule, count) in rules.iter().zip(counts.iter()) {
        row(*count, rule.text());
    }
    text.put("M ");
    text.put(parsed.name);
    text.put(": ");
    text.number(u64::from(unknown.0));
    text.put(" of ");
    text.number(records);
    text.put(" records have no line in the table\n");
    text.len as i32
}

/// Why the table is not usable.
struct Problem {
    line: usize,
    reason: &'static str,
}

impl Problem {
    fn write(&self, text: &mut Text<'_>) {
        if self.line > 0 {
            text.put("Line ");
            text.number(self.line as u64);
            text.put(": ");
        }
        text.put(self.reason);
    }
}

struct Table<'a> {
    name: &'a str,
    /// Bytes of a record.
    record: usize,
    /// Bytes of the state.
    state: usize,
}

/// Check the table and write its state: the bytes of a record, 1 for the high
/// byte first, and for each rule the mask, the value, and the text behind its
/// length.
fn parse<'a>(table: &'a [u8], state: &mut [u8]) -> Result<Table<'a>, Problem> {
    let whole = |reason| Problem { line: 0, reason };
    if table.len() > MAX_STATE {
        return Err(whole("The table has more than 60 KiB"));
    }
    let mut name = None;
    let mut record = None;
    let mut rules = 0;
    let mut len = 2;
    for (index, line) in table.split(|&byte| byte == b'\n').enumerate() {
        let problem = |reason| Problem {
            line: index + 1,
            reason,
        };
        let line = line.trim_ascii();
        if line.is_empty() || line[0] == b'#' {
            continue;
        }
        let line = core::str::from_utf8(line)
            .ok()
            .filter(|line| line.bytes().all(|byte| (b' '..=b'~').contains(&byte)))
            .ok_or_else(|| problem("only ASCII text without tabs, except in a comment"))?;
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim_start();
        match word {
            "name" if name.is_some() => return Err(problem("a second name line")),
            "name" if rest.is_empty() || rest.len() > MAX_NAME => {
                return Err(problem("a name has 1 to 60 characters"));
            }
            "name" => name = Some(rest),
            "record" if record.is_some() => return Err(problem("a second record line")),
            "record" => {
                let (size, order) = rest.split_once(' ').unwrap_or((rest, "little"));
                let size = decimal(size, MAX_RECORD).filter(|size| *size > 0);
                let big = match order.trim_start() {
                    "big" => Some(true),
                    "little" => Some(false),
                    _ => None,
                };
                let (Some(size), Some(big)) = (size, big) else {
                    return Err(problem("a record line has 1 to 8 bytes, and big or little"));
                };
                state[..2].copy_from_slice(&[size as u8, u8::from(big)]);
                record = Some(size);
            }
            _ => {
                let Some(record) = record else {
                    return Err(problem("the record line comes before the instructions"));
                };
                let (value, text) = rest.split_once(' ').unwrap_or((rest, ""));
                let text = text.trim_start();
                let (Some(mask), Some(value)) = (hex(word, record), hex(value, record)) else {
                    return Err(problem(
                        "needs a mask and a value, in hexadecimal and not longer than a record",
                    ));
                };
                if value & !mask != 0 {
                    return Err(problem("the value has bits that are not in the mask"));
                }
                check_text(text, record).map_err(problem)?;
                rules += 1;
                if rules > MAX_RULES {
                    return Err(problem("a table has at most 1024 instructions"));
                }
                let mut put = |bytes: &[u8]| {
                    let end = len + bytes.len();
                    let place = state.get_mut(len..end);
                    len = end;
                    place.map(|place| place.copy_from_slice(bytes))
                };
                put(&mask.to_le_bytes())
                    .and_then(|()| put(&value.to_le_bytes()))
                    .and_then(|()| put(&[text.len() as u8]))
                    .and_then(|()| put(text.as_bytes()))
                    .ok_or_else(|| problem("the table is too long"))?;
            }
        }
    }
    Ok(Table {
        name: name.ok_or_else(|| whole("The table has no name line"))?,
        record: record.ok_or_else(|| whole("The table has no record line"))?,
        state: len,
    })
}

/// A decimal number without a sign.
fn decimal(text: &str, limit: usize) -> Option<usize> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let value = digits.then(|| text.parse().ok()).flatten()?;
    (value <= limit).then_some(value)
}

/// A hexadecimal number that fits a record.
fn hex(text: &str, record: usize) -> Option<u64> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_hexdigit());
    let value = digits
        .then(|| u64::from_str_radix(text, 16).ok())
        .flatten()?;
    (record == MAX_RECORD || value >> (record * 8) == 0).then_some(value)
}

#[derive(Clone, Copy, PartialEq)]
enum Form {
    /// `{8:4}`
    Decimal,
    /// `{x0:8}`
    Hex,
    /// `{@0:12}`: the address of the record with this number.
    Record,
}

/// Bits of a record in the text of a rule.
#[derive(Clone, Copy)]
struct Field {
    form: Form,
    shift: usize,
    width: usize,
}

impl Field {
    fn parse(text: &str) -> Option<Self> {
        let (form, bits) = if let Some(bits) = text.strip_prefix('x') {
            (Form::Hex, bits)
        } else if let Some(bits) = text.strip_prefix('@') {
            (Form::Record, bits)
        } else {
            (Form::Decimal, text)
        };
        let (shift, width) = bits.split_once(':')?;
        let shift = decimal(shift, 63)?;
        let width = decimal(width, 64 - shift).filter(|width| *width > 0)?;
        Some(Self { form, shift, width })
    }

    const fn value(self, word: u64) -> u64 {
        (word >> self.shift) & (u64::MAX >> (64 - self.width))
    }

    /// The most characters that the field can have in a row.
    const fn longest(self) -> usize {
        match self.form {
            // A bit is less than a third of a decimal digit.
            Form::Decimal => self.width / 3 + 1,
            Form::Hex => 2 + self.width.div_ceil(4),
            Form::Record => 18,
        }
    }
}

/// Split `text` at its first field: the text in front, the field between the
/// braces, and the rest.
fn split_field(text: &str) -> Option<(&str, &str, &str)> {
    let (front, rest) = text.split_once('{')?;
    let (field, rest) = rest.split_once('}')?;
    Some((front, field, rest))
}

/// The text has a mnemonic and then operands with fields.
fn check_text(text: &str, record: usize) -> Result<(), &'static str> {
    let (mnemonic, mut rest) = text.split_once(' ').unwrap_or((text, ""));
    if mnemonic.is_empty() {
        return Err("the text of the instruction is missing");
    }
    if mnemonic.contains(['{', '}']) {
        return Err("a field comes behind the mnemonic");
    }
    let mut longest = mnemonic.len() + 1;
    let mut fields = 0;
    while let Some((front, field, tail)) = split_field(rest) {
        let field = Field::parse(field)
            .filter(|field| field.shift + field.width <= record * 8)
            .ok_or("a field is {shift:width}, {xshift:width} or {@shift:width} in a record")?;
        fields += 1;
        longest += front.len() + field.longest();
        rest = tail;
    }
    if rest.contains(['{', '}']) {
        return Err("a brace without its pair");
    }
    if fields > MAX_FIELDS {
        return Err("a line has at most 4 fields");
    }
    if longest + rest.len() > MAX_TEXT {
        return Err("a row could have more than 80 characters");
    }
    Ok(())
}

/// The state of [`parse`].
struct Rules<'a> {
    record: usize,
    big: bool,
    rules: &'a [u8],
}

struct Rule<'a> {
    mask: u64,
    value: u64,
    text: &'a [u8],
}

impl<'a> Rules<'a> {
    fn new(state: &'a [u8]) -> Option<Self> {
        let (&[record, big], rules) = state.split_first_chunk()?;
        let record = usize::from(record);
        (1..=MAX_RECORD.min(MAX_LENGTH))
            .contains(&record)
            .then_some(Self {
                record,
                big: big == 1,
                rules,
            })
    }

    fn word(&self, bytes: &[u8]) -> u64 {
        let add = |word: u64, byte: &u8| word << 8 | u64::from(*byte);
        if self.big {
            bytes.iter().fold(0, add)
        } else {
            bytes.iter().rev().fold(0, add)
        }
    }

    fn iter(&self) -> impl Iterator<Item = Rule<'a>> {
        let mut rest = self.rules;
        core::iter::from_fn(move || {
            let (mask, tail) = rest.split_first_chunk()?;
            let (value, tail) = tail.split_first_chunk()?;
            let (length, tail) = tail.split_first()?;
            let (text, tail) = tail.split_at_checked(usize::from(*length))?;
            rest = tail;
            Some(Rule {
                mask: u64::from_le_bytes(*mask),
                value: u64::from_le_bytes(*value),
                text,
            })
        })
    }

    /// The first rule that describes the record, and its position.
    fn find(&self, word: u64) -> Option<(usize, Rule<'a>)> {
        self.iter()
            .enumerate()
            .find(|(_, rule)| word & rule.mask == rule.value)
    }
}

impl<'a> Rule<'a> {
    fn text(&self) -> &'a str {
        core::str::from_utf8(self.text).unwrap_or_default()
    }

    fn write(&self, word: u64, record: &Record<'_>, out: &mut Instruction) {
        let (mnemonic, mut rest) = self.text().split_once(' ').unwrap_or((self.text(), ""));
        out.start(record.bytes.len(), mnemonic);
        rest = rest.trim_start();
        if !rest.is_empty() {
            out.push(" ");
        }
        while let Some((front, field, tail)) = split_field(rest) {
            out.push(front);
            if let Some(field) = Field::parse(field) {
                let value = field.value(word);
                match field.form {
                    Form::Decimal => push_decimal(out, value),
                    Form::Hex => out.part(Role::Immediate, |out| out.push_hex(value)),
                    Form::Record => {
                        let address = record.address_of(value);
                        out.part(Role::Address, |out| out.push_hex(address));
                        // The manifest declares addresses of 32 bits. The host
                        // refuses a longer target. A record has at least one
                        // byte, so a longer number has a longer address too.
                        if value.max(address) <= u64::from(u32::MAX) {
                            out.target(Kind::Jump, address);
                        }
                    }
                }
            }
            rest = tail;
        }
        out.push(rest);
    }
}

fn push_decimal(out: &mut Instruction, value: u64) {
    let mut buffer = [0; 20];
    let mut text = Text::new(&mut buffer);
    text.number(value);
    out.push(text.as_str());
}

struct Text<'a> {
    buffer: &'a mut [u8],
    len: usize,
}

impl<'a> Text<'a> {
    fn new(buffer: &'a mut [u8]) -> Self {
        Self { buffer, len: 0 }
    }

    fn put(&mut self, text: &str) {
        let end = self.len + text.len();
        if let Some(place) = self.buffer.get_mut(self.len..end) {
            place.copy_from_slice(text.as_bytes());
            self.len = end;
        }
    }

    fn number(&mut self, value: u64) {
        if value > 9 {
            self.number(value / 10);
        }
        let digit = b'0' + (value % 10) as u8;
        if let Some(place) = self.buffer.get_mut(self.len) {
            *place = digit;
            self.len += 1;
        }
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buffer[..self.len]).unwrap_or_default()
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
