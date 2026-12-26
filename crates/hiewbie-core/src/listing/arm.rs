//! HIEW 8.63 spelling of ARM and Thumb Decode rows: a 12-cell mnemonic
//! column, operands joined by bare commas, `#` before immediates, HIEW's
//! number style, and one color for each kind of operand. The decoder text
//! and the assembler input keep hiewbie's own spelling.

use super::text::TextKind;
use crate::LoadedValue;
use crate::instructions::AddressOperand;

/// One row in HIEW's spelling.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Listing {
    pub mnemonic: String,
    pub parts: Vec<(String, TextKind)>,
    /// hiewbie's own note after ` ; `, kept as it is.
    pub note: Option<String>,
    /// The operands start with a `.` address that hangs one cell left of
    /// the operand column.
    pub hangs: bool,
}

/// The mnemonic column is 12 cells wide.
pub(super) const MNEMONIC_WIDTH: usize = 12;

const CONDITIONS: [&str; 17] = [
    "eq", "ne", "cs", "hs", "cc", "lo", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le",
    "al",
];

const DATA_PROCESSING: [&str; 17] = [
    "and", "eor", "sub", "rsb", "add", "adc", "sbc", "rsc", "tst", "teq", "cmp", "cmn", "orr",
    "mov", "bic", "mvn", "msr",
];

const SHIFTS: [&str; 5] = ["lsl", "lsr", "asr", "ror", "rrx"];

/// Whether `name` is `base` with an optional `s` and condition in either order.
fn has_base(name: &str, base: &str) -> bool {
    let Some(suffix) = name.strip_prefix(base) else {
        return false;
    };
    let condition = |text: &str| text.is_empty() || CONDITIONS.contains(&text);
    condition(suffix)
        || suffix.strip_prefix('s').is_some_and(condition)
        || suffix.strip_suffix('s').is_some_and(condition)
}

/// HIEW names r9 to r12 by number and keeps `sp`, `lr` and `pc`.
fn register_name(name: &str) -> &str {
    match name {
        "sb" => "r9",
        "sl" => "r10",
        "fp" => "r11",
        "ip" => "r12",
        name => name,
    }
}

/// HIEW writes a value below ten as a digit and any other value as hex with
/// a leading zero, padded to eight digits for a 32-bit immediate.
pub(super) fn hiew_number(value: u64, wide: bool) -> String {
    if value < 10 {
        value.to_string()
    } else if wide {
        format!("0{value:08X}")
    } else {
        format!("0{value:X}")
    }
}

/// A number as hiewbie's decoders write it: `0x1f`, `-0x4`, `12`, with an
/// optional `#`. Returns whether it is negative and its magnitude.
fn parse_number(token: &str) -> Option<(bool, u64)> {
    let token = token.strip_prefix('#').unwrap_or(token);
    let (negative, token) = match token.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, token),
    };
    let value = match token.strip_prefix("0x") {
        Some(hex) if !hex.is_empty() => u64::from_str_radix(hex, 16).ok()?,
        Some(_) => return None,
        None if !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_digit()) => {
            token.parse().ok()?
        }
        None => return None,
    };
    Some((negative, value))
}

fn is_register(token: &str) -> bool {
    if matches!(
        token,
        "sp" | "lr" | "pc" | "ip" | "fp" | "sb" | "sl" | "fpscr" | "fpexc" | "fpsid"
    ) {
        return true;
    }
    let mut chars = token.chars();
    let Some(bank @ ('r' | 'c' | 'p' | 's' | 'd' | 'q')) = chars.next() else {
        return false;
    };
    let digits = chars.as_str();
    let Ok(number) = digits.parse::<u8>() else {
        return false;
    };
    !digits.is_empty()
        && digits.len() <= 2
        && match bank {
            'r' | 'c' | 'p' => number < 16,
            'q' => number < 16,
            _ => number < 32,
        }
}

/// HIEW names the status registers in capitals and lists `c`, `x`, `s` and
/// `f` fields in that order.
fn status_register(token: &str) -> Option<String> {
    let (name, fields) = token.split_once('_').unwrap_or((token, ""));
    let name = match name {
        "cpsr" | "apsr" => "CPSR",
        "spsr" => "SPSR",
        _ => return None,
    };
    let fields = match fields {
        "nzcvq" => "f".to_owned(),
        "g" => "s".to_owned(),
        "nzcvqg" => "sf".to_owned(),
        fields if fields.chars().all(|field| "cxsf".contains(field)) => "cxsf"
            .chars()
            .filter(|&field| fields.contains(field))
            .collect(),
        _ => return None,
    };
    Some(if fields.is_empty() {
        name.to_owned()
    } else {
        format!("{name}_{fields}")
    })
}

/// Split at `, ` outside brackets and braces.
fn operands(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0_i32;
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                parts.push(text[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
        index += 1;
    }
    parts.push(text[start..].trim());
    parts.retain(|part| !part.is_empty());
    parts
}

/// `lsl 5` becomes `lsl #5`; the amount stays decimal.
fn shift(token: &str) -> Option<(&str, Option<&str>)> {
    let (name, amount) = token.split_once(' ').unwrap_or((token, ""));
    SHIFTS
        .contains(&name)
        .then_some((name, (!amount.is_empty()).then_some(amount)))
}

fn memory(inner: &str) -> String {
    operands(inner)
        .into_iter()
        .map(|part| {
            if let Some((name, amount)) = shift(part) {
                return match amount.and_then(parse_number) {
                    Some((_, value)) => format!("{name} #{value}"),
                    None => {
                        amount.map_or_else(|| name.to_owned(), |amount| format!("{name} {amount}"))
                    }
                };
            }
            match parse_number(part) {
                Some((negative, value)) => {
                    format!(
                        "#{}{}",
                        if negative { "-" } else { "" },
                        hiew_number(value, false)
                    )
                }
                None => {
                    let (sign, register) = part
                        .strip_prefix('-')
                        .map_or(("", part), |register| ("-", register));
                    format!("{sign}{}", register_name(register))
                }
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Registers of one bank in a list; runs of three or more become `r1-r3`.
fn register_list(inner: &str, parts: &mut Vec<(String, TextKind)>) {
    let registers = operands(inner);
    let number = |name: &str| {
        register_name(name)
            .strip_prefix('r')
            .and_then(|digits| digits.parse::<u8>().ok())
            .filter(|&number| number < 13)
    };
    let mut index = 0;
    let mut first = true;
    while index < registers.len() {
        let mut end = index;
        if let Some(start) = number(registers[index]) {
            while end + 1 < registers.len()
                && number(registers[end + 1])
                    .is_some_and(|next| usize::from(next) == usize::from(start) + (end + 1 - index))
            {
                end += 1;
            }
        }
        if !first {
            parts.push((",".into(), TextKind::Plain));
        }
        first = false;
        if end - index >= 2 {
            parts.push((
                register_name(registers[index]).to_owned(),
                TextKind::Register,
            ));
            parts.push(("-".into(), TextKind::Plain));
            parts.push((register_name(registers[end]).to_owned(), TextKind::Register));
            index = end + 1;
        } else {
            parts.push((
                register_name(registers[index]).to_owned(),
                TextKind::Register,
            ));
            index += 1;
        }
    }
}

/// The row in HIEW's spelling. `target` is a direct branch target and its
/// address text; an operand with that value shows the text.
pub(super) fn listing(text: &str, thumb: bool, target: Option<(u64, &str)>) -> Listing {
    let (text, note) = match text.split_once(" ; ") {
        Some((text, note)) => (text, Some(note.to_owned())),
        None => (text, None),
    };
    let (name, rest) = text.split_once(' ').unwrap_or((text, ""));
    // BL and BLX have one Thumb encoding, so HIEW prints no width.
    let name = match name {
        "bl.w" => "bl",
        "blx.w" => "blx",
        name => name,
    };
    let coprocessor = [
        "cdp", "cdp2", "mcr", "mcr2", "mrc", "mrc2", "mcrr", "mcrr2", "mrrc", "mrrc2",
    ]
    .iter()
    .any(|base| has_base(name, base));
    let bare_number = ["svc", "swi", "bkpt", "udf", "hlt", "hvc", "smc"]
        .iter()
        .any(|base| has_base(name, base));
    let wide = !thumb && DATA_PROCESSING.iter().any(|base| has_base(name, base));
    let mut list = operands(rest);
    // HIEW leaves out a zero second opcode of a coprocessor operation.
    if ["cdp", "mcr", "mrc"]
        .iter()
        .any(|base| has_base(name, base))
        && list.len() == 6
        && list.last() == Some(&"0")
    {
        list.pop();
    }
    let mut parts = Vec::new();
    let mut hangs = false;
    for (index, operand) in list.iter().enumerate() {
        if index > 0 {
            parts.push((",".into(), TextKind::Plain));
        }
        if let Some(inner) = operand.strip_prefix('[')
            && let Some(close) = inner.rfind(']')
        {
            let suffix = &inner[close + 1..];
            parts.push((
                format!("[{}]{suffix}", memory(&inner[..close])),
                TextKind::Memory,
            ));
        } else if let Some(register) = operand.strip_prefix("- ").filter(|at| is_register(at)) {
            // The register behind the brackets, as in `ldr r2,[r6],-r4`.
            parts.push(("-".into(), TextKind::Plain));
            parts.push((register_name(register).to_owned(), TextKind::Register));
        } else if let Some(option) = operand
            .strip_prefix('{')
            .and_then(|inner| inner.strip_suffix('}'))
            .and_then(parse_number)
        {
            // The option of `ldc` and `stc`.
            parts.push((
                format!("{{{}}}", hiew_number(option.1, false)),
                TextKind::Number,
            ));
        } else if let Some(inner) = operand.strip_prefix('{')
            && let Some(close) = inner.rfind('}')
        {
            parts.push(("{".into(), TextKind::Plain));
            register_list(&inner[..close], &mut parts);
            parts.push((format!("}}{}", &inner[close + 1..]), TextKind::Plain));
        } else if let Some((name, amount)) = shift(operand) {
            parts.push((name.to_owned(), TextKind::Plain));
            match amount {
                Some(amount) if is_register(amount) => {
                    parts.push((" ".into(), TextKind::Plain));
                    parts.push((register_name(amount).to_owned(), TextKind::Register));
                }
                Some(amount) => {
                    parts.push((" ".into(), TextKind::Plain));
                    let value = parse_number(amount)
                        .map_or_else(|| amount.to_owned(), |(_, value)| format!("#{value}"));
                    parts.push((value, TextKind::Number));
                }
                None => {}
            }
        } else if let Some(status) = status_register(operand) {
            parts.push((status, TextKind::Name));
        } else if let Some((register, writeback)) = operand
            .strip_suffix('!')
            .map_or((*operand, ""), |register| (register, "!"))
            .into()
            && is_register(register)
        {
            parts.push((register_name(register).to_owned(), TextKind::Register));
            if !writeback.is_empty() {
                parts.push((writeback.into(), TextKind::Plain));
            }
        } else if let Some((negative, value)) = parse_number(operand) {
            let shown = match target {
                Some((address, shown)) if !negative && address == value => {
                    hangs = index == 0 && shown.starts_with('.');
                    shown.to_owned()
                }
                _ if coprocessor => value.to_string(),
                _ if bare_number => hiew_number(value, false),
                _ => format!(
                    "#{}{}",
                    if negative { "-" } else { "" },
                    hiew_number(value, wide && index + 1 == list.len())
                ),
            };
            parts.push((shown, TextKind::Number));
        } else {
            parts.push(((*operand).to_owned(), TextKind::Plain));
        }
    }
    Listing {
        mnemonic: name.to_owned(),
        parts,
        note,
        hangs,
    }
}

/// The value that a literal load reads, in all digits of its width.
pub(super) fn loaded_text(loaded: LoadedValue) -> String {
    let digits = usize::from(loaded.width) * 2;
    format!(" ;={:0digits$X}", loaded.value)
}

/// HIEW 8.63 names the address of a PC-relative operand: `[0XXXXXXXX]`
/// for a memory operand, followed by ` ;=` and the value that a load reads,
/// and `adr Rd,0XXXXXXXX` for an address that ADR, or ADD or SUB with PC,
/// computes. A register offset from PC has no address and stays encoded.
/// `shown` is the operand address as the row's address column shows it.
/// The value is returned, because the key of the address stands in front of it.
pub(super) fn resolve_pc_relative(
    listing: &mut Listing,
    operand: AddressOperand,
    shown: &str,
    loaded: Option<LoadedValue>,
) -> Option<String> {
    match operand {
        AddressOperand::Literal(_) => {
            let comma = listing.parts.iter().position(|(text, _)| text == ",")?;
            let suffix = ["adr", "add", "sub"]
                .iter()
                .find_map(|base| listing.mnemonic.strip_prefix(base))
                .filter(|suffix| is_condition(suffix))?;
            listing.mnemonic = format!("adr{suffix}");
            listing.parts.truncate(comma + 1);
            listing.parts.push((shown.to_owned(), TextKind::Number));
            listing.hangs = false;
            None
        }
        AddressOperand::Memory(_) | AddressOperand::Indirect { .. } => {
            let part = listing
                .parts
                .iter_mut()
                .find(|(text, part)| *part == TextKind::Memory && text.starts_with("[pc"))?;
            if part.0 != "[pc]" && !part.0.starts_with("[pc,#") {
                return None;
            }
            part.0 = format!("[{shown}]");
            loaded.map(loaded_text)
        }
    }
}

/// HIEW 8.63 Naked spells ADR as the ADD or SUB with PC that it encodes,
/// `add r2,pc,#000000010` in A32 and `add r2,pc,#4` in Thumb, and gives a
/// 16-bit Thumb literal offset three digits, `ldr r2,[pc,#0010]`.
pub(super) fn encoded_pc_relative(
    listing: &mut Listing,
    thumb: bool,
    width: usize,
    address: u64,
    target: Option<u64>,
) {
    if thumb
        && width == 2
        && let Some((text, TextKind::Memory)) = listing.parts.get_mut(2)
        && let Some(digits) = text
            .strip_prefix("[pc,#0")
            .and_then(|rest| rest.strip_suffix(']'))
        && digits.len() == 2
    {
        *text = format!("[pc,#00{digits}]");
    }
    let Some(condition) = listing
        .mnemonic
        .strip_prefix("adr")
        .filter(|suffix| is_condition(suffix))
    else {
        return;
    };
    let (Some((destination, _)), Some(target)) = (listing.parts.first(), target) else {
        return;
    };
    // PC reads as the instruction address plus 8 in A32, and plus 4 rounded
    // down to a word in Thumb.
    let Some(pc) = address
        .checked_add(if thumb { 4 } else { 8 })
        .map(|pc| if thumb { pc & !3 } else { pc })
    else {
        return;
    };
    let (mnemonic, immediate) = if target >= pc {
        ("add", target - pc)
    } else {
        ("sub", pc - target)
    };
    *listing = self::listing(
        &format!("{mnemonic}{condition} {destination}, pc, 0x{immediate:x}"),
        thumb,
        None,
    );
}

/// An empty suffix, a condition code or the Thumb `.w` width.
fn is_condition(suffix: &str) -> bool {
    let suffix = suffix.strip_suffix(".w").unwrap_or(suffix);
    suffix.is_empty()
        || [
            "eq", "ne", "cs", "hs", "cc", "lo", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt",
            "gt", "le", "al",
        ]
        .contains(&suffix)
}

#[cfg(test)]
mod tests {
    use super::{Listing, TextKind, hiew_number, listing};

    fn text(listing: &Listing) -> String {
        let operands: String = listing
            .parts
            .iter()
            .map(|(text, _)| text.as_str())
            .collect();
        format!("{} {operands}", listing.mnemonic)
    }

    #[test]
    fn hiew_spells_the_measured_arm_rows() {
        // Each pair: hiewbie's decoder text and the row HIEW 8.63 showed.
        for (decoded, thumb, hiew) in [
            ("and r2, r1, 0xff", false, "and r2,r1,#0000000FF"),
            ("andeq r5, r0, sp, asr 20", false, "andeq r5,r0,sp,asr #20"),
            ("subslt sp, sp, 0x8", false, "subslt sp,sp,#8"),
            ("add r2, r1, r3, lsl r4", false, "add r2,r1,r3,lsl r4"),
            ("mov r2, r3, rrx", false, "mov r2,r3,rrx"),
            ("ldr r2, [r1, -0x4]", false, "ldr r2,[r1,#-4]"),
            ("ldr r2, [r1, 0x4]!", false, "ldr r2,[r1,#4]!"),
            ("ldr r2, [r1], 0x4", false, "ldr r2,[r1],#4"),
            ("ldr r2, [r1, -r3, lsl 2]", false, "ldr r2,[r1,-r3,lsl #2]"),
            ("ldmib r1, {r0, pc}^", false, "ldmib r1,{r0,pc}^"),
            ("stmda r1, {r4, r5, r6, r7}", false, "stmda r1,{r4-r7}"),
            ("push {r4, r5, lr}", false, "push {r4,r5,lr}"),
            ("mrs r2, cpsr", false, "mrs r2,CPSR"),
            ("msr cpsr_fc, r3", false, "msr CPSR_cf,r3"),
            ("msr apsr_nzcvq, 0xf", false, "msr CPSR_f,#00000000F"),
            ("mrc p15, 0, r0, c1, c0, 0", false, "mrc p15,0,r0,c1,c0"),
            ("mcr p15, 1, r3, c2, c4, 1", false, "mcr p15,1,r3,c2,c4,1"),
            ("ldc p5, c2, [r1, 0x10]", false, "ldc p5,c2,[r1,#010]"),
            ("svc 0x123456", false, "svc 0123456"),
            ("pld [r1, 0x4]", false, "pld [r1,#4]"),
            ("movs r0, 0x12", true, "movs r0,#012"),
            ("lsls r0, r1, 2", true, "lsls r0,r1,#2"),
            ("ldmia r1!, {r1, r2, r3}", true, "ldmia r1!,{r1-r3}"),
            ("cmp r8, sb", true, "cmp r8,r9"),
            ("ldr r0, [ip, -sl]", false, "ldr r0,[r12,-r10]"),
            ("stmdb sp!, {r3, r7, ip}", false, "stmdb sp!,{r3,r7,r12}"),
            ("ldm r0, {r8, sb, sl, fp, ip}", false, "ldm r0,{r8-r12}"),
        ] {
            assert_eq!(text(&listing(decoded, thumb, None)), hiew, "{decoded}");
        }
    }

    #[test]
    fn a_branch_target_hangs_left_and_a_note_stays() {
        let row = listing("bl.w 0x40108e", true, Some((0x0040_108E, ".00040108E")));
        assert_eq!(text(&row), "bl .00040108E");
        let row = listing("bne 0x401108", false, Some((0x0040_1108, ".000401108")));
        assert_eq!(text(&row), "bne .000401108");
        assert!(row.hangs);
        assert_eq!(row.parts, [(".000401108".to_owned(), TextKind::Number)]);
        let row = listing("movw r1, 0x234 ; ARMv6T2", false, None);
        assert_eq!(text(&row), "movw r1,#0234");
        assert_eq!(row.note.as_deref(), Some("ARMv6T2"));
    }

    #[test]
    fn numbers_below_ten_are_digits() {
        assert_eq!(hiew_number(9, true), "9");
        assert_eq!(hiew_number(0x10, false), "010");
        assert_eq!(hiew_number(0xff, true), "0000000FF");
    }

    #[test]
    fn pc_relative_operands_take_the_shown_address() {
        use crate::LoadedValue;
        use crate::formats::VirtualAddress;
        use crate::instructions::AddressOperand;

        use super::{encoded_pc_relative, resolve_pc_relative};

        let at = |address: u64| VirtualAddress::new(address);
        let resolved = |decoded: &str, thumb, operand, loaded| {
            let mut row = listing(decoded, thumb, None);
            let value = resolve_pc_relative(&mut row, operand, "000401018", loaded);
            text(&row) + &value.unwrap_or_default()
        };
        let word = Some(LoadedValue {
            width: 4,
            value: 0x0000_00ab,
        });
        let memory = AddressOperand::Memory(at(0x0040_1018));
        let literal = AddressOperand::Literal(at(0x0040_1018));
        // The value keeps the width of the load: eight digits for a word.
        assert_eq!(
            resolved("ldr r0, [pc]", true, memory, word),
            "ldr r0,[000401018] ;=000000AB"
        );
        assert_eq!(
            resolved("ldrne r0, [pc, -0x4]", false, memory, None),
            "ldrne r0,[000401018]"
        );
        // A register offset or a base other than PC has no single address.
        assert_eq!(
            resolved("ldr r2, [pc, r3]", false, memory, word),
            "ldr r2,[pc,r3]"
        );
        assert_eq!(
            resolved("ldr r2, [r1, 0x10]", false, memory, word),
            "ldr r2,[r1,#010]"
        );
        assert_eq!(
            resolved("addeq r2, pc, 0x4", true, literal, None),
            "adreq r2,000401018"
        );
        assert_eq!(
            resolved("sub.w r2, pc, 0x4", true, literal, None),
            "adr.w r2,000401018"
        );
        // ADDS writes the flags, so ADR cannot name it.
        assert_eq!(
            resolved("adds r2, pc, 0x4", false, literal, None),
            "adds r2,pc,#4"
        );

        let encoded = |decoded: &str, thumb, width, target| {
            let mut row = listing(decoded, thumb, None);
            encoded_pc_relative(&mut row, thumb, width, 0x0040_1002, target);
            text(&row)
        };
        assert_eq!(
            encoded("adrhi r2, 0x40101a", false, 4, Some(0x0040_101A)),
            "addhi r2,pc,#000000010"
        );
        assert_eq!(
            encoded("adr r2, 0x401006", false, 4, Some(0x0040_1006)),
            "sub r2,pc,#4"
        );
        assert_eq!(
            encoded("adr r2, 0x40100a", false, 4, Some(0x0040_100A)),
            "add r2,pc,#0"
        );
        // Thumb PC is .00401004 here, the word below .00401006.
        assert_eq!(
            encoded("adr r2, 0x4", true, 2, Some(0x0040_1008)),
            "add r2,pc,#4"
        );
        assert_eq!(
            encoded("adr r0, 0x2c0", true, 2, Some(0x0040_12C4)),
            "add r0,pc,#02C0"
        );
        assert_eq!(
            encoded("ldr r2, [pc, 0x10]", true, 2, None),
            "ldr r2,[pc,#0010]"
        );
        assert_eq!(encoded("ldr r0, [pc]", true, 2, None), "ldr r0,[pc]");
        assert_eq!(
            encoded("ldr.w r2, [pc, 0x10]", true, 4, None),
            "ldr.w r2,[pc,#010]"
        );
        assert_eq!(
            encoded("ldr r2, [pc, 0x10]", false, 4, None),
            "ldr r2,[pc,#010]"
        );
    }
}
