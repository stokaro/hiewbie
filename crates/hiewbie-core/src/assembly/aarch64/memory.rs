use super::{
    AssemblyError, Gpr, gpr, number, operand_count, reg_index, signed_field, sized_field,
    split_operands, unsigned,
};
use crate::{aarch64_prefetch::CACHE_HINTS, formats::VirtualAddress};

#[derive(Clone, Copy, PartialEq)]
enum IndexMode {
    Offset,
    Pre,
    Post,
}

enum Offset {
    Immediate(i128, IndexMode),
    Register {
        index: u32,
        option: u32,
        scaled: bool,
    },
}

#[derive(Clone, Copy, PartialEq)]
enum Class {
    W,
    X,
    S,
    D,
    Q,
}

impl Class {
    const fn general(self) -> bool {
        matches!(self, Self::W | Self::X)
    }

    const fn shift(self) -> u32 {
        match self {
            Self::W | Self::S => 2,
            Self::X | Self::D => 3,
            Self::Q => 4,
        }
    }
}

#[derive(Clone, Copy)]
struct Transfer {
    index: u32,
    class: Class,
}

pub(super) fn encode(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    if matches!(mnemonic, "ldp" | "ldpsw" | "stp" | "ldnp" | "stnp") {
        return pair(mnemonic, operands, resolve);
    }
    let ([rt, memory] | [rt, memory, _]) = operands else {
        return operand_count();
    };
    let rt = register(rt)?;
    let load = mnemonic.starts_with('l');
    let unscaled = mnemonic.starts_with("ldur") || mnemonic.starts_with("stur");
    let unprivileged = mnemonic.starts_with("ldtr") || mnemonic.starts_with("sttr");
    if unprivileged && !rt.class.general() {
        return Err(AssemblyError::UnsupportedForm(
            "Unprivileged transfers require a W or X register",
        ));
    }
    let signed_size = ["sb", "sh", "sw"]
        .iter()
        .position(|suffix| mnemonic.ends_with(suffix));
    let (opcode, shift) = if let Some(size) = signed_size {
        if size == 2 && rt.class != Class::X {
            return Err(AssemblyError::UnsupportedForm(
                "Sign-extending word loads require an X register",
            ));
        }
        if !rt.class.general() {
            return Err(AssemblyError::UnsupportedForm(
                "Sign-extending loads require a W or X register",
            ));
        }
        // The size is the memory element width. The opc field selects W or X.
        let size = size as u32;
        let word_result = u32::from(rt.class == Class::W) << 22;
        (0x3980_0000 | (size << 30) | word_result, size)
    } else if mnemonic.ends_with('b') || mnemonic.ends_with('h') {
        if rt.class != Class::W {
            return Err(AssemblyError::UnsupportedForm(
                "Byte and halfword transfers require a W register",
            ));
        }
        let half = mnemonic.ends_with('h');
        (
            0x3900_0000 | (u32::from(half) << 30) | (u32::from(load) << 22),
            u32::from(half),
        )
    } else {
        let base = match rt.class {
            Class::W => 0xb900_0000,
            Class::X => 0xf900_0000,
            Class::S => 0xbd00_0000,
            Class::D => 0xfd00_0000,
            Class::Q => 0x3d80_0000,
        };
        (base | (u32::from(load) << 22), rt.class.shift())
    };
    let (base, offset) = address(memory, operands.get(2).copied(), shift, resolve)?;
    let registers = (base.index << 5) | rt.index;
    let unscaled_opcode = opcode & !0x0100_0000;
    match offset {
        Offset::Register {
            index,
            option,
            scaled,
        } if !unscaled && !unprivileged => Ok(unscaled_opcode
            | 0x0020_0800
            | (index << 16)
            | (option << 13)
            | (u32::from(scaled) << 12)
            | registers),
        Offset::Register { .. } => Err(AssemblyError::UnsupportedForm(if unprivileged {
            "Unprivileged memory operands require a signed immediate"
        } else {
            "Unscaled memory operands require a signed immediate"
        })),
        Offset::Immediate(displacement, mode) => {
            if unscaled && mode != IndexMode::Offset {
                return Err(AssemblyError::UnsupportedForm(
                    "Unscaled mnemonics do not allow writeback",
                ));
            }
            if unprivileged && mode != IndexMode::Offset {
                return Err(AssemblyError::UnsupportedForm(
                    "Unprivileged mnemonics do not allow writeback",
                ));
            }
            check_writeback(mode, base, rt)?;
            let scale = 1_i128 << shift;
            if mode == IndexMode::Offset
                && !unscaled
                && !unprivileged
                && displacement % scale == 0
                && (0..4096).contains(&(displacement / scale))
            {
                return Ok(opcode | ((displacement / scale) as u32) << 10 | registers);
            }
            let field = signed_field(displacement, 9)?;
            let mode = match mode {
                IndexMode::Offset if unprivileged => 2,
                IndexMode::Offset => 0,
                IndexMode::Pre => 3,
                IndexMode::Post => 1,
            };
            Ok(unscaled_opcode | (field << 12) | (mode << 10) | registers)
        }
    }
}

fn pair(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let ([first, second, memory] | [first, second, memory, _]) = operands else {
        return operand_count();
    };
    let first = register(first)?;
    let second = register(second)?;
    let load = mnemonic.starts_with('l');
    let signed = mnemonic == "ldpsw";
    let non_temporal = matches!(mnemonic, "ldnp" | "stnp");
    if first.class != second.class || (load && first.index == second.index) {
        return Err(AssemblyError::UnsupportedForm(
            "Register pair requires matching widths and distinct load destinations",
        ));
    }
    if signed && first.class != Class::X {
        return Err(AssemblyError::UnsupportedForm(
            "LDPSW requires two X registers",
        ));
    }
    let shift = if signed { 2 } else { first.class.shift() };
    let (base, offset) = address(memory, operands.get(3).copied(), shift, resolve)?;
    let Offset::Immediate(displacement, mode) = offset else {
        return Err(AssemblyError::UnsupportedForm(
            "Register pairs require an immediate offset",
        ));
    };
    if non_temporal && mode != IndexMode::Offset {
        return Err(AssemblyError::UnsupportedForm(
            "Non-temporal pairs do not allow writeback",
        ));
    }
    check_writeback(mode, base, first)?;
    check_writeback(mode, base, second)?;
    let field = sized_field(displacement, 7, 1 << shift)?;
    let opcode = match first.class {
        Class::W => 0x2900_0000,
        Class::X if signed => 0x6900_0000,
        Class::X => 0xa900_0000,
        Class::S => 0x2d00_0000,
        Class::D => 0x6d00_0000,
        Class::Q => 0xad00_0000,
    };
    let opcode = match mode {
        IndexMode::Offset if non_temporal => opcode & !0x0100_0000,
        IndexMode::Offset => opcode,
        IndexMode::Pre => opcode | 0x0080_0000,
        IndexMode::Post => (opcode & !0x0100_0000) | 0x0080_0000,
    };
    Ok(opcode
        | (u32::from(load) << 22)
        | (field << 15)
        | (second.index << 10)
        | (base.index << 5)
        | first.index)
}

pub(super) fn prefetch_hint(hint: &str) -> Result<u32, AssemblyError> {
    if hint.starts_with('#') {
        return Ok(unsigned(hint, 5, &mut |_| None)? as u32);
    }
    CACHE_HINTS
        .iter()
        .position(|name| name.eq_ignore_ascii_case(hint))
        .map(|field| field as u32)
        .ok_or(AssemblyError::UnsupportedForm(
            "Unknown AArch64 prefetch operation",
        ))
}

pub(super) fn prefetch(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let [hint, memory] = operands else {
        return operand_count();
    };
    let (base, offset) = address(memory, None, 3, resolve)?;
    let rn = base.index << 5;
    match offset {
        Offset::Register {
            index,
            option,
            scaled,
        } if mnemonic == "prfm" => {
            let hint = prefetch_hint(hint)?;
            if hint >= 24 {
                return Err(AssemblyError::UnsupportedForm(
                    "Register-offset hint values 24 to 31 use the RPRFM encoding",
                ));
            }
            Ok(
                0xf8a0_0800
                    | (index << 16)
                    | (option << 13)
                    | (u32::from(scaled) << 12)
                    | rn
                    | hint,
            )
        }
        Offset::Immediate(bytes, IndexMode::Offset)
            if mnemonic == "prfm" && (0..32768).contains(&bytes) && bytes % 8 == 0 =>
        {
            // IR has an architectural name only in the unsigned immediate form.
            let hint = if hint.eq_ignore_ascii_case("ir") {
                24
            } else {
                prefetch_hint(hint)?
            };
            Ok(0xf980_0000 | ((bytes as u32 / 8) << 10) | rn | hint)
        }
        Offset::Immediate(bytes, IndexMode::Offset) => {
            let field = signed_field(bytes, 9)?;
            Ok(0xf880_0000 | (field << 12) | rn | prefetch_hint(hint)?)
        }
        _ => Err(AssemblyError::UnsupportedForm(
            "Prefetch requires a valid offset without writeback",
        )),
    }
}

pub(super) fn range_prefetch(operands: &[&str]) -> Result<u32, AssemblyError> {
    let [hint, range, base] = operands else {
        return operand_count();
    };
    let op = if hint.starts_with('#') {
        unsigned(hint, 6, &mut |_| None)? as u32
    } else {
        match hint.to_ascii_lowercase().as_str() {
            "pldkeep" => 0,
            "pstkeep" => 1,
            "pldstrm" => 4,
            "pststrm" => 5,
            _ => {
                return Err(AssemblyError::UnsupportedForm(
                    "Unknown AArch64 range prefetch operation",
                ));
            }
        }
    };
    let range = gpr(range)?.plain()?;
    if !range.wide {
        return Err(AssemblyError::UnsupportedForm(
            "RPRFM requires an X range register",
        ));
    }
    let base = base
        .strip_prefix('[')
        .and_then(|base| base.strip_suffix(']'))
        .ok_or(AssemblyError::Syntax(
            "Expected a bracketed RPRFM base register",
        ))?;
    let base = gpr(base.trim())?.address()?;
    Ok(0xf8a0_4818
        | ((op & 32) << 10)
        | ((op & 24) << 9)
        | (op & 7)
        | (range.index << 16)
        | (base.index << 5))
}

fn address(
    source: &str,
    post: Option<&str>,
    shift: u32,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<(Gpr, Offset), AssemblyError> {
    let pre = source.ends_with('!');
    let source = source.strip_suffix('!').unwrap_or(source).trim_end();
    let inner = source
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or(AssemblyError::Syntax(
            "Expected an AArch64 bracketed memory operand",
        ))?;
    let parts = split_operands(inner)?;
    let (base, offset) = match (parts.as_slice(), pre, post) {
        ([base], false, Some(post)) => (
            *base,
            Offset::Immediate(number(post, resolve)?, IndexMode::Post),
        ),
        ([base], false, None) => (*base, Offset::Immediate(0, IndexMode::Offset)),
        ([base, displacement], _, None) if displacement.starts_with('#') => (
            *base,
            Offset::Immediate(
                number(displacement, resolve)?,
                if pre {
                    IndexMode::Pre
                } else {
                    IndexMode::Offset
                },
            ),
        ),
        ([base, index], false, None) => (*base, register_offset(index, None, shift, resolve)?),
        ([base, index, extension], false, None) => (
            *base,
            register_offset(index, Some(extension), shift, resolve)?,
        ),
        _ => {
            return Err(AssemblyError::Syntax(
                "Invalid indexed AArch64 memory operand",
            ));
        }
    };
    Ok((gpr(base)?.address()?, offset))
}

fn register_offset(
    index: &str,
    extension: Option<&str>,
    size_shift: u32,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<Offset, AssemblyError> {
    let index = gpr(index)?.plain()?;
    let (option, scaled) = if let Some(extension) = extension {
        let (operation, amount) = extension
            .split_once(char::is_whitespace)
            .unwrap_or((extension, ""));
        let option = match (operation.to_ascii_lowercase().as_str(), index.wide) {
            ("uxtw", false) => 2,
            ("lsl", true) => 3,
            ("sxtw", false) => 6,
            ("sxtx", true) => 7,
            _ => {
                return Err(AssemblyError::UnsupportedForm(
                    "Address extension and index width do not match",
                ));
            }
        };
        let amount = amount.trim();
        let scaled = if amount.is_empty() {
            if option == 3 {
                return Err(AssemblyError::Syntax("Expected an LSL address shift"));
            }
            false
        } else {
            if !amount.starts_with('#') {
                return Err(AssemblyError::Syntax("Expected an immediate address shift"));
            }
            let amount = unsigned(amount, 3, resolve)? as u32;
            if amount != 0 && amount != size_shift {
                return Err(AssemblyError::OutOfRange(
                    "Address shift must match the transfer size",
                ));
            }
            amount == size_shift
        };
        (option, scaled)
    } else if index.wide {
        (3, false)
    } else {
        return Err(AssemblyError::UnsupportedForm(
            "A W index requires UXTW or SXTW",
        ));
    };
    Ok(Offset::Register {
        index: index.index,
        option,
        scaled,
    })
}

fn register(text: &str) -> Result<Transfer, AssemblyError> {
    let lower = text.to_ascii_lowercase();
    let class = match lower.as_bytes().first() {
        Some(b's') if lower != "sp" => Some(Class::S),
        Some(b'd') => Some(Class::D),
        Some(b'q') => Some(Class::Q),
        _ => None,
    };
    if let Some(class) = class {
        return Ok(Transfer {
            index: reg_index(&lower[1..], 31)?,
            class,
        });
    }
    let register = gpr(text)?.plain()?;
    Ok(Transfer {
        index: register.index,
        class: if register.wide { Class::X } else { Class::W },
    })
}

fn check_writeback(mode: IndexMode, base: Gpr, reg: Transfer) -> Result<(), AssemblyError> {
    if mode != IndexMode::Offset && !base.stack && reg.class.general() && base.index == reg.index {
        return Err(AssemblyError::UnsupportedForm(
            "Writeback address overlaps a transfer register",
        ));
    }
    Ok(())
}

pub(super) fn synchronization(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    const NON_EXCLUSIVE: u32 = 1 << 23;
    const LOAD: u32 = 1 << 22;
    const PAIR: u32 = 1 << 21;
    const ACQUIRE_RELEASE: u32 = 1 << 15;

    let (mnemonic, fixed_size) = if let Some(stem) = mnemonic.strip_suffix('b') {
        (stem, Some(0))
    } else if let Some(stem) = mnemonic.strip_suffix('h') {
        (stem, Some(1))
    } else {
        (mnemonic, None)
    };
    let (flags, pair, has_status) = match mnemonic {
        "ldar" => (NON_EXCLUSIVE | LOAD | ACQUIRE_RELEASE, false, false),
        "stlr" => (NON_EXCLUSIVE | ACQUIRE_RELEASE, false, false),
        "ldxr" => (LOAD, false, false),
        "ldaxr" => (LOAD | ACQUIRE_RELEASE, false, false),
        "stxr" => (0, false, true),
        "stlxr" => (ACQUIRE_RELEASE, false, true),
        "ldxp" => (LOAD | PAIR, true, false),
        "ldaxp" => (LOAD | PAIR | ACQUIRE_RELEASE, true, false),
        "stxp" => (PAIR, true, true),
        "stlxp" => (PAIR | ACQUIRE_RELEASE, true, true),
        _ => return Err(AssemblyError::UnknownMnemonic(mnemonic.into())),
    };
    let (status, first, second, memory) = match (pair, has_status, operands) {
        (false, false, [first, memory]) => (None, *first, None, *memory),
        (false, true, [status, first, memory]) => (Some(*status), *first, None, *memory),
        (true, false, [first, second, memory]) => (None, *first, Some(*second), *memory),
        (true, true, [status, first, second, memory]) => {
            (Some(*status), *first, Some(*second), *memory)
        }
        _ => return operand_count(),
    };
    let first = gpr(first)?.plain()?;
    if fixed_size.is_some() && first.wide {
        return Err(AssemblyError::UnsupportedForm(
            "Byte and halfword transfers require a W register",
        ));
    }
    let size = fixed_size.unwrap_or(2 + u32::from(first.wide));
    let second_index = second.map_or(Ok(31), |second| first.matching_data_index(second))?;
    if pair && !has_status && first.index == second_index {
        return Err(AssemblyError::UnsupportedForm(
            "Exclusive pair loads require distinct destination registers",
        ));
    }

    let (base, offset) = address(memory, None, size, resolve)?;
    if !matches!(offset, Offset::Immediate(0, IndexMode::Offset)) {
        return Err(AssemblyError::UnsupportedForm(
            "Exclusive and ordered transfers require a base register with no displacement or writeback",
        ));
    }
    let status_index = if let Some(status) = status {
        let status = gpr(status)?.plain()?;
        if status.wide {
            return Err(AssemblyError::UnsupportedForm(
                "Exclusive store status requires a W register",
            ));
        }
        // A W status register and an X input still overlap at the same index.
        if status.index == first.index
            || (pair && status.index == second_index)
            || (!base.stack && status.index == base.index)
        {
            return Err(AssemblyError::UnsupportedForm(
                "Exclusive store status overlaps a source or base register",
            ));
        }
        status.index
    } else {
        31
    };
    Ok(0x0800_0000
        | (size << 30)
        | flags
        | (status_index << 16)
        | (second_index << 10)
        | (base.index << 5)
        | first.index)
}

pub(super) fn atomic(mnemonic: &str, operands: &[&str]) -> Result<u32, AssemblyError> {
    let [source, dest, address] = operands else {
        return operand_count();
    };
    let source = gpr(source)?.plain()?;
    let dest = gpr(dest)?.plain()?;
    source.same_width(dest)?;
    let base = address
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or(AssemblyError::Syntax(
            "Expected an atomic memory base register",
        ))?;
    let base = gpr(base.trim())?.address()?;
    let acquire = matches!(mnemonic, "ldadda" | "ldaddal");
    let release = matches!(mnemonic, "ldaddl" | "ldaddal");
    Ok(0xb820_0000
        | (u32::from(source.wide) << 30)
        | (u32::from(acquire) << 23)
        | (u32::from(release) << 22)
        | (source.index << 16)
        | (base.index << 5)
        | dest.index)
}

pub(super) fn authenticated_or_tag(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let ([rt, memory] | [rt, memory, _]) = operands else {
        return operand_count();
    };
    let tag = mnemonic == "stg";
    let transfer = if tag {
        gpr(rt)?.address()?
    } else {
        gpr(rt)?.plain()?
    };
    if !transfer.wide {
        return Err(AssemblyError::UnsupportedForm(
            "Authenticated and tag transfers require an X register",
        ));
    }
    let shift = if tag { 4 } else { 3 };
    let (base, offset) = address(memory, operands.get(2).copied(), shift, resolve)?;
    let Offset::Immediate(displacement, mode) = offset else {
        return Err(AssemblyError::UnsupportedForm(
            "This transfer requires an immediate offset",
        ));
    };
    let rt = Transfer {
        index: transfer.index,
        class: Class::X,
    };
    check_writeback(mode, base, rt)?;
    let regs = (base.index << 5) | rt.index;
    if tag {
        let field = sized_field(displacement, 9, 16)?;
        let mode = match mode {
            IndexMode::Offset => 2,
            IndexMode::Pre => 3,
            IndexMode::Post => 1,
        };
        return Ok(0xd920_0000 | (field << 12) | (mode << 10) | regs);
    }
    if mode == IndexMode::Post {
        return Err(AssemblyError::UnsupportedForm(
            "Authenticated load supports offset or pre-index addressing",
        ));
    }
    let field = sized_field(displacement, 10, 8)?;
    Ok(0xf820_0400
        | (u32::from(mnemonic == "ldrab") << 23)
        | ((field & 0x200) << 13)
        | ((field & 0x1ff) << 12)
        | (u32::from(mode == IndexMode::Pre) << 11)
        | regs)
}
