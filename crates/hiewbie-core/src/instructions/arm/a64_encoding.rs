//! Architectural operand constraints for A64 classes that the backend accepts too broadly.

use std::fmt::{self, Write};
use yaxpeax_arm::armv8::a64::{Instruction, Opcode, Operand, ShiftStyle, SizeCode};

use crate::aarch64_prefetch::CACHE_HINTS;

fn is_addsub_extended(word: u32) -> bool {
    word & 0x1fe0_0000 == 0x0b20_0000
}

pub(super) fn logical_mask_width(n: u32, imms: u32) -> Option<u32> {
    // The highest set bit of N:NOT(imms) selects the repeated field width.
    let marker = (n << 6) | (imms ^ 63);
    (marker >= 2).then(|| 1 << marker.ilog2())
}

pub(super) fn problem(word: u32) -> Option<&'static str> {
    // Bit 21 is zero in all of ADC, CCMP, CSEL and the classes with one and two
    // source registers.
    if word & 0x1f20_0000 == 0x1a20_0000 {
        return Some("unallocated AArch64 register data-processing word");
    }
    if word & 0xbe00_0000 == 0x8c00_0000 {
        return Some("unallocated AArch64 vector structure load or store");
    }
    if word & 0x3fe0_fc00 == 0x38a0_c000 && (word >> 16) & 31 != 31 {
        return Some("reserved register field in AArch64 LDAPR");
    }
    let wide = word >> 31 != 0;
    if word & 0x1f80_0000 == 0x1200_0000 {
        let n = (word >> 22) & 1;
        let imms = (word >> 10) & 63;
        let Some(width) = logical_mask_width(n, imms).filter(|width| wide || *width <= 32) else {
            return Some("reserved AArch64 logical immediate element size");
        };
        let levels = width - 1;
        if imms & levels == levels {
            return Some("reserved all-ones AArch64 logical immediate element");
        }
    } else if word & 0x1f80_0000 == 0x1280_0000 {
        let operation = (word >> 29) & 3;
        let halfword = (word >> 21) & 3;
        if operation == 1 || (!wide && halfword >= 2) {
            return Some("reserved AArch64 move-wide operation or shift");
        }
    } else if word & 0x1f00_0000 == 0x0a00_0000 && !wide && word & 0x0000_8000 != 0 {
        return Some("reserved shift in AArch64 32-bit logical register operation");
    } else if is_addsub_extended(word) && (word >> 10) & 7 > 4 {
        return Some("reserved shift in AArch64 extended-register arithmetic");
    } else if word & 0x3f20_0c00 == 0x3c20_0800 && word & (1 << 14) == 0 {
        return Some("reserved register extension in AArch64 SIMD load/store");
    } else if word & 0xff20_fc00 == 0x1e20_2000 && word & 7 != 0 {
        // The zero forms ignore Rm, including nonzero encodings of that field.
        return Some("reserved AArch64 scalar floating-point compare opcode");
    } else if word & 0x7f20_0000 == 0x1e00_0000 {
        let operation = (word >> 16) & 31;
        let precision = (word >> 22) & 3;
        let scale = (word >> 10) & 63;
        if !matches!(operation, 2 | 3 | 24 | 25) || precision == 2 || (!wide && scale < 32) {
            return Some("reserved AArch64 scalar fixed-point conversion operand");
        }
    }
    match word & 0xffff_fc00 {
        0x1ee3_4000 => Some("reserved AArch64 scalar BFCVT precision"),
        0x1ee8_4000 | 0x1ee8_c000 | 0x1ee9_4000 | 0x1ee9_c000 => {
            Some("reserved AArch64 scalar FRINT32/64 precision")
        }
        _ => None,
    }
}

pub(super) fn write_instruction(
    out: &mut impl Write,
    word: u32,
    decoded: &mut Instruction,
) -> fmt::Result {
    let [data, address, ..] = decoded.operands;
    if word & 0xbfe0_fc00 == 0x0e00_0400 {
        // The backend uses MOV for vector DUP from a lane. MOV from a lane
        // is the scalar alias and does not accept a vector arrangement.
        return write!(out, "dup {data}, {address}");
    }
    let register_offset = match address {
        Operand::RegRegOffset(base, index, width, extend, amount)
            if word & 0x3b20_0c00 == 0x3820_0800 =>
        {
            Some((base, index, width, extend, amount))
        }
        _ => None,
    };
    if register_offset.is_none() && !matches!(data, Operand::PrefetchOp(_)) {
        let suffix = format_operand_suffix(word, decoded);
        return write!(out, "{decoded}{suffix}");
    }

    write!(out, "{} ", decoded.opcode)?;
    match data {
        Operand::PrefetchOp(24) if word & 0xffc0_0000 == 0xf980_0000 => out.write_str("ir")?,
        Operand::PrefetchOp(hint) => match CACHE_HINTS.get(usize::from(hint)) {
            Some(name) => out.write_str(name)?,
            None => write!(out, "#{hint:#x}")?,
        },
        _ => write!(out, "{data}")?,
    }
    let Some((base, index, width, extend, amount)) = register_offset else {
        return write!(out, ", {address}");
    };
    let base = Operand::RegisterOrSP(SizeCode::X, base);
    let index = Operand::Register(width, index);
    write!(out, ", [{base}, {index}")?;
    // The backend's shift amount cannot distinguish the two byte forms.
    if word & 0x1000 != 0 {
        write!(out, ", {extend} #{amount}")?;
    } else if extend != ShiftStyle::LSL {
        write!(out, ", {extend}")?;
    }
    out.write_char(']')
}

fn format_operand_suffix(word: u32, decoded: &mut Instruction) -> &'static str {
    if matches!(word & 0x1f20_0000, 0x0a00_0000 | 0x0a20_0000 | 0x0b00_0000)
        && word & 0x00c0_0000 != 0
        && word & 0x0000_fc00 == 0
    {
        // Unlike LSL #0, an explicitly encoded LSR, ASR, or ROR needs its amount.
        return " #0";
    }
    if !is_addsub_extended(word) {
        return "";
    }
    let Operand::RegShift(ShiftStyle::LSL, shift, size, register) = decoded.operands[2] else {
        return "";
    };
    let stack_pointer = decoded.operands[..2]
        .iter()
        .any(|operand| matches!(operand, Operand::RegisterOrSP(_, 31)));
    let extension = match ((word >> 13) & 7, word >> 31 != 0, stack_pointer) {
        (2, true, _) | (2, false, false) => ShiftStyle::UXTW,
        (3, true, false) => ShiftStyle::UXTX,
        _ => return "",
    };
    decoded.operands[2] = Operand::RegShift(extension, shift, size, register);
    // The formatter elides UXTX #0 even when it must distinguish this form.
    if extension == ShiftStyle::UXTX && shift == 0 {
        ", uxtx"
    } else {
        ""
    }
}

pub(super) fn constrained_register_overlap(word: u32, opcode: Opcode) -> bool {
    use Opcode::*;

    let data = word & 31;
    let base = (word >> 5) & 31;
    let second = (word >> 10) & 31;
    let status = (word >> 16) & 31;
    match opcode {
        STXR | STXRB | STXRH | STLXR | STLXRB | STLXRH => {
            status == data || (base != 31 && status == base)
        }
        STXP | STLXP => status == data || status == second || (base != 31 && status == base),
        LDXP | LDAXP | LDNP => data == second,
        LDP | LDPSW | STP => {
            let gpr_data = word & (1 << 26) == 0;
            let writeback = word & (1 << 23) != 0;
            (opcode != STP && data == second)
                || (gpr_data && writeback && base != 31 && (base == data || base == second))
        }
        LDR | LDRB | LDRH | LDRSB | LDRSH | LDRSW | STR | STRB | STRH => {
            // Scalar immediate offset with pre-indexed or post-indexed writeback.
            word & 0x3f20_0400 == 0x3800_0400 && base != 31 && base == data
        }
        _ => false,
    }
}
