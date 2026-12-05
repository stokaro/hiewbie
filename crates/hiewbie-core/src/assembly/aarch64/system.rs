use super::{AssemblyError, gpr, operand_count, reg_index, scalar::xreg, unsigned};
use crate::aarch64_system::{HINTS, PSTATE_FIELDS, encode_alias, register_encoding};
use crate::formats::VirtualAddress;

const SYS: u32 = 0xd508_0000;
const SYSP: u32 = 0xd548_0000;

pub(super) fn encode(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    match (mnemonic, operands) {
        ("msr", [field, value]) if value.starts_with('#') => pstate(field, value, resolve),
        ("mrs", [rt, register]) => transfer(true, register, xreg(rt)?, false),
        ("msr", [register, rt]) => transfer(false, register, xreg(rt)?, false),
        ("mrrs", [first, second, register]) => {
            transfer(true, register, register_pair(first, second, false)?, true)
        }
        ("msrr", [register, first, second]) => {
            transfer(false, register, register_pair(first, second, false)?, true)
        }
        ("sys", [op1, crn, crm, op2] | [op1, crn, crm, op2, _]) => {
            let rt = operands.get(4).map_or(Ok(31), |rt| xreg(rt))?;
            Ok(SYS | selector(op1, crn, crm, op2, resolve)? | rt)
        }
        ("sysl", [rt, op1, crn, crm, op2]) => {
            let rt = xreg(rt)?;
            Ok(0xd528_0000 | selector(op1, crn, crm, op2, resolve)? | rt)
        }
        ("sysp", [op1, crn, crm, op2] | [op1, crn, crm, op2, _, _]) => {
            let rt = match operands.get(4..) {
                Some([first, second]) => register_pair(first, second, true)?,
                _ => 31,
            };
            Ok(SYSP | selector(op1, crn, crm, op2, resolve)? | rt)
        }
        ("tlbip", [operation, first, second]) => {
            let alias = encode_alias(mnemonic, operation).ok_or(AssemblyError::UnsupportedForm(
                "Unqualified AArch64 TLBIP operation",
            ))?;
            Ok(SYSP | alias.selector | register_pair(first, second, true)?)
        }
        (
            "at" | "dc" | "ic" | "tlbi" | "brb" | "cfp" | "cpp" | "cosp" | "dvp",
            [operation, rt @ ..],
        ) => single_alias(mnemonic, operation, rt),
        ("apas" | "trcit" | "gcspushx" | "gcspopcx" | "gcspopx" | "gcspushm" | "gcsss1", rt) => {
            single_alias(mnemonic, "", rt)
        }
        ("smstart" | "smstop", [] | [_]) => {
            let selection = match operands.first().map(|operand| operand.to_ascii_lowercase()) {
                None => 3,
                Some(name) if name == "sm" => 1,
                Some(name) if name == "za" => 2,
                _ => return Err(AssemblyError::Syntax("Expected an SME SM or ZA selector")),
            };
            Ok(0xd503_407f | (selection << 9) | (u32::from(mnemonic == "smstart") << 8))
        }
        ("cfinv", []) => Ok(0xd500_401f),
        ("xaflag", []) => Ok(0xd500_403f),
        ("axflag", []) => Ok(0xd500_405f),
        ("hint", [imm]) => Ok(0xd503_201f | ((unsigned(imm, 7, resolve)? as u32) << 5)),
        ("dmb" | "dsb" | "isb", [operand]) => barrier(mnemonic, operand, resolve),
        ("isb", []) => Ok(0xd503_3fdf),
        ("ssbb", []) => Ok(0xd503_309f),
        ("pssbb", []) => Ok(0xd503_349f),
        ("sb", []) => Ok(0xd503_30ff),
        ("wfet" | "wfit", [rt]) => {
            Ok(0xd503_1000 | (u32::from(mnemonic == "wfit") << 5) | xreg(rt)?)
        }
        ("irg", [rd, rn] | [rd, rn, _]) => {
            let rd = gpr(rd)?.address()?.index;
            let rn = gpr(rn)?.address()?.index;
            let rm = operands.get(2).map_or(Ok(31), |register| xreg(register))?;
            Ok(0x9ac0_1000 | (rm << 16) | (rn << 5) | rd)
        }
        ("eret", []) => Ok(0xd69f_03e0),
        ("drps", []) => Ok(0xd6bf_03e0),
        ("udf", [imm]) => Ok(unsigned(imm, 16, resolve)? as u32),
        ("brk" | "svc" | "hvc" | "smc" | "hlt" | "dcps1" | "dcps2" | "dcps3", [imm]) => {
            let base = match mnemonic {
                "brk" => 0xd420_0000,
                "svc" => 0xd400_0001,
                "hvc" => 0xd400_0002,
                "smc" => 0xd400_0003,
                "hlt" => 0xd440_0000,
                "dcps1" => 0xd4a0_0001,
                "dcps2" => 0xd4a0_0002,
                _ => 0xd4a0_0003,
            };
            Ok(base | ((unsigned(imm, 16, resolve)? as u32) << 5))
        }
        ("dcps1", []) => Ok(0xd4a0_0001),
        ("dcps2", []) => Ok(0xd4a0_0002),
        ("dcps3", []) => Ok(0xd4a0_0003),
        _ => operand_count(),
    }
}

pub(super) fn is_hint_alias(mnemonic: &str) -> bool {
    HINTS
        .iter()
        .any(|&(_, name)| hint_parts(name).0 == mnemonic)
}

pub(super) fn hint_alias(mnemonic: &str, operands: &[&str]) -> Result<u32, AssemblyError> {
    let operand = match operands {
        [] => "",
        [operand] => *operand,
        _ => return operand_count(),
    };
    let word = HINTS
        .iter()
        .find_map(|&(bits, name)| {
            let (alias, fixed) = hint_parts(name);
            (alias == mnemonic && fixed.eq_ignore_ascii_case(operand))
                .then_some(0xd503_201f | (bits << 5))
        })
        .ok_or(AssemblyError::UnsupportedForm(
            "Invalid AArch64 HINT alias operands",
        ));
    if word.is_err()
        && !operand.is_empty()
        && HINTS
            .iter()
            .filter(|&&(_, name)| hint_parts(name).0 == mnemonic)
            .all(|&(_, name)| hint_parts(name).1.is_empty())
    {
        return operand_count();
    }
    word
}

fn hint_parts(name: &str) -> (&str, &str) {
    name.split_once(' ').unwrap_or((name, ""))
}

fn register_pair(first: &str, second: &str, zero_pair: bool) -> Result<u32, AssemblyError> {
    let first = xreg(first)?;
    let second = xreg(second)?;
    if zero_pair && first == 31 && second == 31 {
        return Ok(31);
    }
    if first & 1 != 0 || second != first + 1 {
        return Err(AssemblyError::UnsupportedForm(if zero_pair {
            "Expected an even X register and its successor, or xzr, xzr"
        } else {
            "Expected an even X register and its successor"
        }));
    }
    Ok(first)
}

fn transfer(read: bool, register: &str, rt: u32, pair: bool) -> Result<u32, AssemblyError> {
    let bits = if let Some((bits, access)) = register_encoding(register, pair) {
        if !access.allows(read) {
            return Err(AssemblyError::UnsupportedForm(if read {
                "This system register is write-only"
            } else {
                "This system register is read-only"
            }));
        }
        bits
    } else {
        numeric_register(register)?
    };
    let base = if pair { 0xd540_0000 } else { 0xd500_0000 };
    Ok(base | (u32::from(read) << 21) | (bits << 5) | rt)
}

fn numeric_register(text: &str) -> Result<u32, AssemblyError> {
    let mut fields = text.split('_');
    let (Some(op0), Some(op1), Some(crn), Some(crm), Some(op2), None) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return Err(AssemblyError::UnsupportedForm(
            "Unqualified AArch64 system register",
        ));
    };
    let op0 = op0.strip_prefix(['s', 'S']).ok_or(AssemblyError::Syntax(
        "Expected an S<op0>_<op1>_C<CRn>_C<CRm>_<op2> system register",
    ))?;
    let op0 = reg_index(op0, 3)?;
    if op0 < 2 {
        return Err(AssemblyError::OutOfRange(
            "System register op0 must be 2 or 3",
        ));
    }
    Ok((op0 << 14)
        | (reg_index(op1, 7)? << 11)
        | (control_register(crn)? << 7)
        | (control_register(crm)? << 3)
        | reg_index(op2, 7)?)
}

fn control_register(text: &str) -> Result<u32, AssemblyError> {
    let bits = text.strip_prefix(['c', 'C']).ok_or(AssemblyError::Syntax(
        "Expected an AArch64 control register C0 through C15",
    ))?;
    reg_index(bits, 15)
}

fn selector(
    op1: &str,
    crn: &str,
    crm: &str,
    op2: &str,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let op1 = unsigned(op1, 3, resolve)? as u32;
    let op2 = unsigned(op2, 3, resolve)? as u32;
    Ok((op1 << 16) | (control_register(crn)? << 12) | (control_register(crm)? << 8) | (op2 << 5))
}

fn single_alias(mnemonic: &str, operation: &str, registers: &[&str]) -> Result<u32, AssemblyError> {
    let alias = encode_alias(mnemonic, operation).ok_or(AssemblyError::UnsupportedForm(
        "Unqualified AArch64 system operation",
    ))?;
    let rt = match (alias.takes_register, registers) {
        (true, [rt]) => xreg(rt)?,
        (false, []) => 31,
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "Register operand does not match the system operation",
            ));
        }
    };
    Ok(SYS | alias.selector | rt)
}

fn pstate(
    field: &str,
    value: &str,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let (op, crm, width) = match field.to_ascii_lowercase().as_str() {
        "allint" => (0x08, 0, 1),
        "pm" => (0x08, 2, 1),
        "svcrsm" => (0x1b, 2, 1),
        "svcrza" => (0x1b, 4, 1),
        "svcrsmza" => (0x1b, 6, 1),
        _ => {
            let &(op, _) = PSTATE_FIELDS
                .iter()
                .find(|&&(_, name)| name.eq_ignore_ascii_case(field))
                .ok_or(AssemblyError::UnsupportedForm(
                    "Unqualified AArch64 PSTATE immediate field",
                ))?;
            (op, 0, 4)
        }
    };
    let crm = crm | unsigned(value, width, resolve)? as u32;
    Ok(0xd500_401f | ((op >> 3) << 16) | (crm << 8) | ((op & 7) << 5))
}

fn barrier(
    mnemonic: &str,
    operand: &str,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let numeric = operand.starts_with('#');
    let option = if numeric {
        unsigned(operand, 4, resolve)? as u32
    } else {
        match operand.to_ascii_lowercase().as_str() {
            "oshld" => 1,
            "oshst" => 2,
            "osh" => 3,
            "nshld" => 5,
            "nshst" => 6,
            "nsh" => 7,
            "ishld" => 9,
            "ishst" => 10,
            "ish" => 11,
            "ld" => 13,
            "st" => 14,
            "sy" => 15,
            "oshnxs" if mnemonic == "dsb" => return Ok(0xd503_323f),
            "nshnxs" if mnemonic == "dsb" => return Ok(0xd503_363f),
            "ishnxs" if mnemonic == "dsb" => return Ok(0xd503_3a3f),
            "synxs" if mnemonic == "dsb" => return Ok(0xd503_3e3f),
            _ => return Err(AssemblyError::Syntax("Unknown AArch64 barrier option")),
        }
    };
    let base = match mnemonic {
        "dmb" => 0xd503_30bf,
        "dsb" => 0xd503_309f,
        _ if numeric || option == 15 => 0xd503_30df,
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "ISB requires SY or a numeric option",
            ));
        }
    };
    Ok(base | (option << 8))
}
