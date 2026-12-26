use iced_x86::{Mnemonic, Register};

use super::{Addresses, AssemblyError, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Operand {
    Register(Register),
    Number(i128),
    Memory(Memory),
    Far { selector: i128, offset: i128 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Memory {
    pub base: Register,
    pub index: Register,
    pub scale: u32,
    pub displacement: i128,
    /// The address that a RIP operand may have in place of `displacement`.
    pub relative: Option<i128>,
    /// `displacement` is the address that a RIP operand shows, and not its
    /// distance from the next instruction.
    pub rip_address: bool,
    pub size: Option<usize>,
    pub segment: Register,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BranchForm {
    Any,
    Short,
    FarMemory,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Prefix {
    None,
    Lock,
    Rep,
    Repne,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Source {
    pub mnemonic: Mnemonic,
    pub branch_form: BranchForm,
    pub prefix: Prefix,
    pub operands: Vec<Operand>,
    pub comparison_predicate_mask: Option<u8>,
}

impl Source {
    /// The same instruction with the address in a RIP operand.
    pub fn rip_form(&self) -> Option<Self> {
        let mut form = self.clone();
        let mut found = false;
        for operand in &mut form.operands {
            if let Operand::Memory(memory) = operand
                && let Some(address) = memory.relative.take()
            {
                memory.base = Register::RIP;
                memory.displacement = address;
                memory.rip_address = true;
                found = true;
            }
        }
        found.then_some(form)
    }
}

#[derive(Clone, Copy)]
struct ComparisonAlias {
    mnemonic: Mnemonic,
    explicit_operands: usize,
    predicate: u8,
    predicate_mask: u8,
}

pub(super) fn parse(text: &str, mut resolve: impl Addresses) -> Result<Source, AssemblyError> {
    let instruction = &text[..outside_quotes(text, b";").next().unwrap_or(text.len())];
    if !instruction.is_ascii() || text.chars().any(|ch| ch != '\t' && ch.is_control()) {
        return Err(AssemblyError::Syntax("Enter one ASCII instruction"));
    }
    let (word, rest) = word(instruction.trim());
    let (prefix, name, rest) = match word.to_ascii_lowercase().as_str() {
        "lock" => prefixed(Prefix::Lock, rest),
        "rep" | "repe" | "repz" => prefixed(Prefix::Rep, rest),
        "repne" | "repnz" => prefixed(Prefix::Repne, rest),
        _ => (Prefix::None, word, rest),
    };
    let spelling = name.to_ascii_lowercase();
    let condition = condition_alias(&spelling);
    let (canonical, branch_form) = match spelling.as_str() {
        "jmps" => ("jmp", BranchForm::Short),
        "jmpf" => ("jmp", BranchForm::FarMemory),
        "callf" => ("call", BranchForm::FarMemory),
        "loopz" => ("loope", BranchForm::Any),
        "loopnz" => ("loopne", BranchForm::Any),
        "retn" => ("ret", BranchForm::Any),
        "setalc" => ("salc", BranchForm::Any),
        "xlat" => ("xlatb", BranchForm::Any),
        "fwait" => ("wait", BranchForm::Any),
        _ => (condition.as_deref().unwrap_or(name), BranchForm::Any),
    };
    if name.is_empty() {
        return Err(AssemblyError::Syntax("Enter an instruction mnemonic"));
    }
    let comparison = comparison_alias(&spelling);
    let mnemonic = match comparison {
        Some(alias) => alias.mnemonic,
        None => Mnemonic::values()
            .skip(1)
            .find(|mnemonic| format!("{mnemonic:?}").eq_ignore_ascii_case(canonical))
            .ok_or_else(|| AssemblyError::UnknownMnemonic(name.into()))?,
    };
    let branch = has_target(mnemonic);
    let mut operands = Vec::new();
    if !rest.is_empty() {
        let mut start = 0;
        let mut parts = outside_quotes(rest, b",")
            .chain(std::iter::once(rest.len()))
            .map(|end| {
                let part = rest[start..end].trim();
                start = end + 1;
                part
            })
            .peekable();
        while let Some(part) = parts.next() {
            if operands.len() == 5 {
                return Err(AssemblyError::Syntax("Too many operands"));
            }
            let size = hiew_size(part);
            if let Some(size) = size
                && parts
                    .peek()
                    .is_some_and(|next| outside_quotes(next, b"[").next().is_some())
            {
                let next = parts
                    .next()
                    .ok_or(AssemblyError::Syntax("Expected a sized memory operand"))?;
                let Operand::Memory(mut memory) = parse_operand(next, branch, &mut resolve)? else {
                    return Err(AssemblyError::Syntax("Expected a sized memory operand"));
                };
                if memory.size.replace(size).is_some() {
                    return Err(AssemblyError::Syntax(
                        "Specify one size for the memory operand",
                    ));
                }
                operands.push(Operand::Memory(memory));
            } else {
                operands.push(parse_operand(part, branch, &mut resolve)?);
            }
        }
    }
    if let Some(alias) = comparison {
        if operands.len() != alias.explicit_operands {
            return Err(AssemblyError::Syntax(
                "Use the comparison operands without an explicit predicate",
            ));
        }
        operands.push(Operand::Number(i128::from(alias.predicate)));
    }
    let branch_form = match &operands[..] {
        // `callf 10:2000` names the same instruction as `call 10:2000`.
        [Operand::Far { .. }] => BranchForm::Any,
        _ => branch_form,
    };
    if branch_form == BranchForm::FarMemory
        && matches!(&operands[..], [Operand::Memory(Memory { size: None, .. })])
    {
        return Err(AssemblyError::AmbiguousMemorySize);
    }
    Ok(Source {
        mnemonic,
        branch_form,
        prefix,
        operands,
        comparison_predicate_mask: comparison.map(|alias| alias.predicate_mask),
    })
}

/// Whether a number as the operand is a destination.
fn has_target(mnemonic: Mnemonic) -> bool {
    let name = format!("{mnemonic:?}");
    name.starts_with('J')
        || name.starts_with("Loop")
        || matches!(mnemonic, Mnemonic::Call | Mnemonic::Xbegin)
}

fn condition_alias(name: &str) -> Option<String> {
    let prefix = ["j", "cmov", "set"]
        .into_iter()
        .find(|p| name.starts_with(p))?;
    let condition = match &name[prefix.len()..] {
        "c" | "nae" => "b",
        "nc" | "nb" => "ae",
        "z" => "e",
        "nz" => "ne",
        "na" => "be",
        "nbe" => "a",
        "pe" => "p",
        "po" => "np",
        "nge" => "l",
        "nl" => "ge",
        "ng" => "le",
        "nle" => "g",
        _ => return None,
    };
    Some(format!("{prefix}{condition}"))
}

fn comparison_alias(name: &str) -> Option<ComparisonAlias> {
    // Intel's CMP and VCMP pseudo-op suffixes in immediate order.
    const PREDICATES: [&str; 32] = [
        "eq", "lt", "le", "unord", "neq", "nlt", "nle", "ord", "eq_uq", "nge", "ngt", "false",
        "neq_oq", "ge", "gt", "true", "eq_os", "lt_oq", "le_oq", "unord_s", "neq_us", "nlt_uq",
        "nle_uq", "ord_s", "eq_us", "nge_uq", "ngt_uq", "false_os", "neq_os", "ge_oq", "gt_oq",
        "true_us",
    ];
    let (vex, tail) = if let Some(tail) = name.strip_prefix("vcmp") {
        (true, tail)
    } else {
        (false, name.strip_prefix("cmp")?)
    };
    let (predicate, suffix) = tail.split_at(tail.len().checked_sub(2)?);
    let mnemonic = match (vex, suffix) {
        (false, "ps") => Mnemonic::Cmpps,
        (false, "pd") => Mnemonic::Cmppd,
        (false, "ss") => Mnemonic::Cmpss,
        (false, "sd") => Mnemonic::Cmpsd,
        (true, "ps") => Mnemonic::Vcmpps,
        (true, "pd") => Mnemonic::Vcmppd,
        (true, "ss") => Mnemonic::Vcmpss,
        (true, "sd") => Mnemonic::Vcmpsd,
        _ => return None,
    };
    let predicates = if vex {
        &PREDICATES[..]
    } else {
        &PREDICATES[..8]
    };
    let predicate = predicates.iter().position(|name| *name == predicate)?;
    Some(ComparisonAlias {
        mnemonic,
        explicit_operands: if vex { 3 } else { 2 },
        predicate: predicate as u8,
        predicate_mask: if vex { 0x1f } else { 0x07 },
    })
}

fn word(text: &str) -> (&str, &str) {
    let split = text.find([' ', '\t']).unwrap_or(text.len());
    (&text[..split], text[split..].trim())
}

fn prefixed(prefix: Prefix, rest: &str) -> (Prefix, &str, &str) {
    let (name, operands) = word(rest);
    (prefix, name, operands)
}

fn outside_quotes<'a>(text: &'a str, wanted: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    text.bytes()
        .enumerate()
        .scan(None, move |quote, (index, byte)| {
            let delimiter = match *quote {
                Some(end) => {
                    if byte == end {
                        *quote = None;
                    }
                    false
                }
                None if matches!(byte, b'\'' | b'"') => {
                    *quote = Some(byte);
                    false
                }
                None => wanted.contains(&byte),
            };
            Some(delimiter.then_some(index))
        })
        .flatten()
}

fn parse_operand(
    text: &str,
    branch: bool,
    resolve: &mut impl Addresses,
) -> Result<Operand, AssemblyError> {
    if let Some(bracket) = outside_quotes(text, b"[").next() {
        return parse_memory(&text[..bracket], &text[bracket + 1..], resolve).map(Operand::Memory);
    }
    if let Some(colon) = outside_quotes(text, b":").next() {
        return Ok(Operand::Far {
            selector: expression(&text[..colon], resolve)?,
            offset: expression(&text[colon + 1..], resolve)?,
        });
    }
    if let Some(register) = register(text) {
        return Ok(Operand::Register(register));
    }
    let number = if branch {
        target(text, resolve)
    } else {
        expression(text, resolve)
    };
    number.map(Operand::Number)
}

fn hiew_size(text: &str) -> Option<usize> {
    match text.as_bytes() {
        [b'b' | b'B'] => Some(1),
        [b'w' | b'W'] => Some(2),
        [b'd' | b'D'] => Some(4),
        [b'f' | b'F'] => Some(6),
        [b'q' | b'Q'] => Some(8),
        [b't' | b'T'] => Some(10),
        _ => None,
    }
}

fn parse_memory(
    qualifier: &str,
    body: &str,
    resolve: &mut impl Addresses,
) -> Result<Memory, AssemblyError> {
    let mut qualifier = qualifier.trim().to_ascii_lowercase();
    let mut segment = Register::None;
    if let Some(before_colon) = qualifier.strip_suffix(':') {
        let split = before_colon.rfind([' ', '\t']).map_or(0, |i| i + 1);
        segment = register(&before_colon[split..])
            .filter(|register| register.is_segment_register())
            .ok_or(AssemblyError::Syntax("Invalid segment register"))?;
        qualifier.truncate(split);
    }
    let qualifier = qualifier.trim();
    let size = match qualifier.strip_suffix(" ptr").unwrap_or(qualifier) {
        "" => None,
        "b" | "byte" => Some(1),
        "w" | "word" => Some(2),
        "d" | "dword" => Some(4),
        "fword" => Some(6),
        "q" | "qword" => Some(8),
        "tbyte" => Some(10),
        "oword" | "xmmword" => Some(16),
        "yword" | "ymmword" => Some(32),
        _ => return Err(AssemblyError::Syntax("Invalid memory operand size")),
    };
    let grouped;
    let body = match outside_quotes(body, b"[]").next() {
        Some(end) if end + 1 == body.len() && body.as_bytes()[end] == b']' => &body[..end],
        _ => {
            grouped = join_memory_groups(body)?;
            &grouped
        }
    };
    let mut memory = Memory {
        base: Register::None,
        index: Register::None,
        scale: 1,
        displacement: 0,
        relative: None,
        rip_address: false,
        size,
        segment,
    };
    let mut plain = true;
    for (subtract, term) in terms(body)? {
        let scaled = outside_quotes(term, b"*")
            .next()
            .map(|pos| (&term[..pos], &term[pos + 1..]));
        if let Some((index, scale)) = scaled {
            if subtract || memory.index != Register::None {
                return Err(AssemblyError::Syntax("Unexpected scaled index"));
            }
            memory.index = register(index.trim())
                .filter(|register| register.is_gpr())
                .ok_or(AssemblyError::Syntax("Invalid index register"))?;
            memory.scale = index_scale(scale.trim())?;
        } else if let Some(reg) = register(term) {
            if subtract || !(reg.is_gpr() || matches!(reg, Register::RIP | Register::EIP)) {
                return Err(AssemblyError::Syntax("Invalid address register"));
            }
            if memory.base == Register::None {
                memory.base = reg;
            } else if memory.index == Register::None {
                memory.index = reg;
            } else {
                return Err(AssemblyError::Syntax("Too many address registers"));
            }
        } else {
            let value = atom(term, resolve)?;
            plain &= value.plain;
            memory.displacement = add_term(memory.displacement, value.number, subtract)?;
        }
    }
    // FS and GS have a base that the file does not tell.
    if memory.base == Register::None
        && memory.index == Register::None
        && !matches!(memory.segment, Register::FS | Register::GS)
    {
        let number = memory.displacement;
        let address = resolve.data(Value { number, plain })?;
        memory.displacement = address.absolute;
        memory.relative = address.relative;
    }
    Ok(memory)
}

// HIEW separates the base, index, and displacement into adjacent brackets.
fn join_memory_groups(mut body: &str) -> Result<String, AssemblyError> {
    let mut expression = String::with_capacity(body.len());
    loop {
        let end = outside_quotes(body, b"[]")
            .next()
            .filter(|&end| body.as_bytes()[end] == b']')
            .ok_or(AssemblyError::Syntax("Expected a closing memory bracket"))?;
        let group = body[..end].trim();
        if group.is_empty() {
            return Err(AssemblyError::Syntax("Empty memory bracket"));
        }
        if !expression.is_empty() && !group.starts_with(['+', '-']) {
            expression.push('+');
        }
        expression.push_str(group);
        let mut rest = body[end + 1..].trim_start();
        if let Some(after_star) = rest.strip_prefix('*') {
            if !register(group).is_some_and(|register| register.is_gpr()) {
                return Err(AssemblyError::Syntax(
                    "An index scale requires one register",
                ));
            }
            let end = after_star.find('[').unwrap_or(after_star.len());
            let scale = after_star[..end].trim();
            index_scale(scale)?;
            expression.push('*');
            expression.push_str(scale);
            rest = &after_star[end..];
        }
        if rest.is_empty() {
            return Ok(expression);
        }
        body = rest.strip_prefix('[').ok_or(AssemblyError::Syntax(
            "Expected another memory bracket or the end of the operand",
        ))?;
    }
}

fn index_scale(text: &str) -> Result<u32, AssemblyError> {
    match text {
        "1" => Ok(1),
        "2" => Ok(2),
        "4" => Ok(4),
        "8" => Ok(8),
        _ => Err(AssemblyError::Syntax("Index scale must be 1, 2, 4, or 8")),
    }
}

/// A constant, or an address that needs no file offset.
pub(super) fn expression(text: &str, resolve: &mut impl Addresses) -> Result<i128, AssemblyError> {
    value(text, resolve).map(|value| value.number)
}

/// The address of a destination or of a literal.
pub(super) fn target(text: &str, resolve: &mut impl Addresses) -> Result<i128, AssemblyError> {
    let value = value(text, resolve)?;
    if value.plain {
        resolve.target(value.number)
    } else {
        Ok(value.number)
    }
}

fn value(text: &str, resolve: &mut impl Addresses) -> Result<Value, AssemblyError> {
    let start = Value {
        number: 0,
        plain: true,
    };
    terms(text)?
        .into_iter()
        .try_fold(start, |sum, (subtract, term)| {
            let term = atom(term, resolve)?;
            Ok(Value {
                number: add_term(sum.number, term.number, subtract)?,
                plain: sum.plain && term.plain,
            })
        })
}

fn terms(text: &str) -> Result<Vec<(bool, &str)>, AssemblyError> {
    let text = text.trim();
    let subtract = text.starts_with('-');
    let text = text.strip_prefix(['+', '-']).unwrap_or(text);
    let mut current_sign = subtract;
    let mut start = 0;
    let mut terms = Vec::new();
    for end in outside_quotes(text, b"+-").chain(std::iter::once(text.len())) {
        let term = text[start..end].trim();
        if term.is_empty() {
            return Err(AssemblyError::Syntax(
                "Expected a value after the operand separator",
            ));
        }
        terms.push((current_sign, term));
        current_sign = text.as_bytes().get(end) == Some(&b'-');
        start = end + 1;
    }
    Ok(terms)
}

fn add_term(value: i128, term: i128, subtract: bool) -> Result<i128, AssemblyError> {
    let result = if subtract {
        value.checked_sub(term)
    } else {
        value.checked_add(term)
    };
    result.ok_or(AssemblyError::OutOfRange("Constant expression overflow"))
}

fn atom(term: &str, resolve: &mut impl Addresses) -> Result<Value, AssemblyError> {
    // Beside file offsets, Code marks a virtual address with `VA`.
    let (marked, term) = term
        .split_once(' ')
        .filter(|(mark, _)| mark.eq_ignore_ascii_case("va"))
        .map_or((false, term), |(_, address)| (true, address.trim_start()));
    if let Some(quote) = term.chars().next().filter(|ch| matches!(ch, '\'' | '"')) {
        // In HIEW the first double-quoted byte is the most significant.
        // Single quotes retain source byte order. A64 rejects both before parsing.
        let high_first = quote == '"';
        let body = term[1..]
            .strip_suffix(quote)
            .filter(|body| (high_first || !body.is_empty()) && !body.contains(quote))
            .ok_or(AssemblyError::Syntax("Invalid quoted immediate"))?;
        let mut bytes = [0; 8];
        let dest = bytes
            .get_mut(..body.len())
            .ok_or(AssemblyError::OutOfRange(
                "Quoted immediate exceeds eight bytes",
            ))?;
        dest.copy_from_slice(body.as_bytes());
        if high_first {
            dest.reverse();
        }
        return Ok(Value {
            number: i128::from(u64::from_le_bytes(bytes)),
            plain: true,
        });
    }
    // A dot before the number is the mark of HIEW 8.63 for a virtual address.
    let dotted = term.strip_prefix('.');
    if let Some(number) = number(dotted.unwrap_or(term)) {
        return Ok(Value {
            number: number?.into(),
            plain: !marked && dotted.is_none(),
        });
    }
    if let Some(address) = resolve.mark(term) {
        return Ok(Value {
            number: address?.get().into(),
            plain: false,
        });
    }
    let name = term.strip_prefix('@').unwrap_or(term);
    let allowed = |ch: u8| ch.is_ascii_alphabetic() || matches!(ch, b'_' | b'.' | b'$' | b'?');
    if name.as_bytes().first().copied().is_some_and(allowed)
        && name.bytes().all(|ch| allowed(ch) || ch.is_ascii_digit())
    {
        let address = resolve
            .symbol(name)
            .ok_or_else(|| AssemblyError::UnresolvedSymbol(name.into()))?;
        return Ok(Value {
            number: address.get().into(),
            plain: false,
        });
    }
    Err(AssemblyError::Syntax("Invalid numeric operand or symbol"))
}

/// Read a number, or return `None` for text that can be a name.
fn number(term: &str) -> Option<Result<u64, AssemblyError>> {
    let hex = |digits: &str| digits.bytes().all(|byte| byte.is_ascii_hexdigit());
    if let Some((high, low)) = term.split_once('`') {
        let address = ((1..=8).contains(&high.len()) && low.len() == 8 && hex(high) && hex(low))
            .then(|| u64::from_str_radix(&format!("{high}{low}"), 16).ok())
            .flatten();
        return Some(address.ok_or(AssemblyError::Syntax(
            "Expected hexadecimal high and low address words",
        )));
    }
    let lower = term.to_ascii_lowercase();
    let (digits, radix) = if let Some(digits) = lower.strip_prefix("0x") {
        (digits, 16)
    } else if let Some(digits) = lower.strip_suffix('t') {
        (digits, 10)
    } else if let Some(digits) = lower.strip_suffix('h') {
        (digits, 16)
    } else {
        (lower.as_str(), 16)
    };
    (!digits.is_empty() && digits.chars().all(|ch| ch.is_digit(radix))).then(|| {
        u64::from_str_radix(digits, radix)
            .map_err(|_| AssemblyError::OutOfRange("Numeric operand exceeds 64 bits"))
    })
}

fn register(text: &str) -> Option<Register> {
    let mut lower = text.to_ascii_lowercase();
    // The manuals and Decode write `r8b`, and iced-x86 names it `r8l`.
    if lower
        .strip_prefix('r')
        .and_then(|name| name.strip_suffix('b'))
        .is_some_and(|number| number.parse::<u8>().is_ok())
    {
        lower.replace_range(lower.len() - 1.., "l");
    }
    let st = lower
        .strip_prefix("st(")
        .and_then(|number| number.strip_suffix(')'));
    Register::values().skip(1).find(|reg| {
        if let Some(number) = st {
            reg.is_st() && number.parse::<usize>() == Ok(reg.number())
        } else {
            format!("{reg:?}").eq_ignore_ascii_case(&lower)
        }
    })
}
