//! The architecture version that added each A32 and T32 encoding.
//!
//! Arm DDI 0100I, tables A3-3 to A3-7, and Arm DDI 0406C.d, the encoding
//! diagrams of chapter A8 and appendixes D12 and D15, give the versions up
//! to ARMv7. Arm DDI 0597 gives the Armv8-A additions and removals.

use yaxpeax_arm::armv7::{ConditionCode, Instruction, Opcode, Operand};

use super::{ArmRevision, DecodeStatus};
use crate::instructions::CpuNote;

/// The encoding is defined, but a field that should be zero or one is not.
pub(super) const UNPREDICTABLE: CpuNote = CpuNote {
    entry: "A32-SBZ",
    comment: "UNPREDICTABLE",
};

/// Why a selected version does not have an A32 word at all.
pub(super) fn a32_problem(
    word: u32,
    revision: Option<ArmRevision>,
) -> Option<(DecodeStatus, &'static str)> {
    let revision = revision?;
    if word >> 28 == 15 && !revision.includes(ArmRevision::V5T) {
        return Some((
            DecodeStatus::InvalidEncoding,
            "condition 1111 is unpredictable in ARMv4T",
        ));
    }
    if revision.includes(ArmRevision::V8) && word >> 28 != 15 && word & 0x0fb0_00f0 == 0x0100_0090 {
        return Some((DecodeStatus::Unsupported, "not in ARMv8"));
    }
    if !revision.includes(ArmRevision::V6) && a32_writes_offset_register(word) {
        return Some((
            DecodeStatus::InvalidEncoding,
            "before ARMv6 the A32 base register with writeback is not the offset register",
        ));
    }
    None
}

/// Whether a transfer changes its base register, and the base is the offset
/// register too (Arm DDI 0406C.d, A8.8.66 and the other register forms).
fn a32_writes_offset_register(word: u32) -> bool {
    let word_or_byte = word & 0x0e00_0010 == 0x0600_0000;
    let halfword = word & 0x0e40_0090 == 0x0000_0090 && word & 0x60 != 0;
    let changes_base = word & 0x0100_0000 == 0 || word & 0x0020_0000 != 0;
    word >> 28 != 15 && (word_or_byte || halfword) && changes_base && (word >> 16) & 15 == word & 15
}

/// Before ARMv6 HIEW and the tools of the time read a word whose
/// should-be-zero or should-be-one fields are wrong as the instruction that
/// the other bits select. Returns that instruction.
pub(super) fn a32_should_be(word: u32) -> Option<u32> {
    // Mask and value of the selector, then the fields that should be zero
    // and the fields that should be one.
    const FIELDS: [(u32, u32, u32, u32); 17] = [
        (0x0fb0_00f0, 0x0100_0000, 0x0000_0f0f, 0x000f_0000), // MRS
        (0x0fb0_00f0, 0x0120_0000, 0x0000_0f00, 0x0000_f000), // MSR
        (0x0fb0_0000, 0x0320_0000, 0, 0x0000_f000),           // MSR
        (0x0ff0_00f0, 0x0120_0010, 0, 0x000f_ff00),           // BX
        (0x0ff0_00f0, 0x0120_0020, 0, 0x000f_ff00),           // BXJ
        (0x0ff0_00f0, 0x0120_0030, 0, 0x000f_ff00),           // BLX
        (0x0ff0_00f0, 0x0160_0010, 0, 0x000f_0f00),           // CLZ
        (0x0f90_00f0, 0x0100_0050, 0x0000_0f00, 0),           // QADD
        (0x0ff0_0090, 0x0160_0080, 0x0000_f000, 0),           // SMULxy
        (0x0ff0_00b0, 0x0120_00a0, 0x0000_f000, 0),           // SMULWy
        (0x0fe0_00f0, 0x0000_0090, 0x0000_f000, 0),           // MUL
        (0x0fb0_00f0, 0x0100_0090, 0x0000_0f00, 0),           // SWP
        (0x0e40_00f0, 0x0000_00b0, 0x0000_0f00, 0),           // LDRH
        (0x0e40_00d0, 0x0000_00d0, 0x0000_0f00, 0),           // LDRSB
        (0x0d90_0000, 0x0110_0000, 0x0000_f000, 0),           // TST
        (0x0de0_0000, 0x01a0_0000, 0x000f_0000, 0),           // MOV
        (0x0de0_0000, 0x01e0_0000, 0x000f_0000, 0),           // MVN
    ];
    if word >> 28 == 15 {
        return None;
    }
    // Multiplies and extra transfers share the opcode bits of the
    // data-processing instructions at the end of the table.
    let register_control = word & 0x0200_0090 == 0x90;
    let data_processing = FIELDS.len() - 3;
    let (_, &(_, _, zero, one)) =
        FIELDS
            .iter()
            .enumerate()
            .find(|(index, (mask, value, ..))| {
                word & mask == *value && !(register_control && *index >= data_processing)
            })?;
    let canonical = word & !zero | one;
    (canonical != word).then_some(canonical)
}

/// ARMv5 and earlier leave the result of these multiplies unknown when the
/// first operand is also a destination.
pub(super) fn a32_multiply_overlap(word: u32) -> bool {
    if word >> 28 == 15 || word & 0x0f00_00f0 != 0x0000_0090 {
        return false;
    }
    let operand = word & 15;
    let high = word >> 16 & 15;
    let low = word >> 12 & 15;
    operand == high || word & 0x0080_0000 != 0 && operand == low
}

/// The version that added a decoded instruction.
pub(super) fn since(instruction: &Instruction, encoding: &[u8]) -> ArmRevision {
    if instruction.thumb {
        thumb_since(instruction, encoding)
    } else {
        a32_since(instruction)
    }
}

fn banked(instruction: &Instruction) -> bool {
    instruction
        .operands
        .iter()
        .any(|operand| matches!(operand, Operand::BankedReg(..) | Operand::BankedSPSR(..)))
}

fn a32_since(instruction: &Instruction) -> ArmRevision {
    use Opcode::*;

    match instruction.opcode {
        MCRR(_, _, false) | MRRC(_, _, false) => ArmRevision::V5TE,
        MCRR(..) | MRRC(..) => ArmRevision::V6,
        CDP(_, _, _, true) | MCR(_, _, _, true) | MRC(_, _, _, true) => ArmRevision::V5T,
        LDC(_, true) | LDCL(_, true) | STC(_, true) | STCL(_, true) => ArmRevision::V5T,
        CDP(..) | MCR(..) | MRC(..) | LDC(..) | LDCL(..) | STC(..) | STCL(..) => ArmRevision::V4T,
        MRS | MSR if banked(instruction) => ArmRevision::V7,
        POP | PUSH | B | BL | BX | AND | EOR | SUB | RSB | ADD | ADC | SBC | RSC | TST | TEQ
        | CMP | CMN | ORR | MOV | BIC | MVN | LSL | LSR | ASR | RRX | ROR | ADR | LDM(..)
        | STM(..) | LDR | STR | LDRH | STRH | LDRB | STRB | LDRSH | LDRSB | LDRT | STRT | LDRBT
        | STRBT | SWP | SWPB | MUL | MLA | UMULL | UMLAL | SMULL | SMLAL | MRS | MSR | SVC
        | UDF => ArmRevision::V4T,
        BLX | BKPT | CLZ => ArmRevision::V5T,
        LDRD | STRD | QADD | QSUB | QDADD | QDSUB | SMLA(..) | SMLAL_halfword(..) | SMLAW(..)
        | SMUL(..) | SMULW(..) => ArmRevision::V5TE,
        BXJ => ArmRevision::V5TEJ,
        LDREXB | LDREXH | LDREXD | STREXB | STREXH | STREXD | SMC => ArmRevision::V6K,
        MLS | LDRHT | LDRSBT | LDRSHT | STRHT | BFC | BFI | SBFX | UBFX | RBIT | MOVT => {
            ArmRevision::V6T2
        }
        SDIV | UDIV | HVC | ERET => ArmRevision::V7,
        LDA | LDAB | LDAH | LDAEX | LDAEXB | LDAEXH | LDAEXD | STL | STLB | STLH | STLEX
        | STLEXB | STLEXH | STLEXD => ArmRevision::V8,
        LDREX | STREX | UMAAL | SRS(..) | RFE(..) | SETEND | CPS(..) | CPS_modeonly | PLD
        | SXTH | UXTH | SXTB16 | UXTB16 | SXTB | UXTB | SXTAH | UXTAH | SXTAB16 | UXTAB16
        | SXTAB | UXTAB | REV | REV16 | REVSH | PKHTB | PKHBT | SSAT | SSAT16 | USAT | USAT16
        | SEL | SADD16 | QADD16 | SHADD16 | SASX | QASX | SHASX | SSAX | QSAX | SHSAX | SSUB16
        | QSUB16 | SHSUB16 | SADD8 | QADD8 | SHADD8 | SSUB8 | QSUB8 | SHSUB8 | UADD16 | UQADD16
        | UHADD16 | UASX | UQASX | UHASX | USAX | UQSAX | UHSAX | USUB16 | UQSUB16 | UHSUB16
        | UADD8 | UQADD8 | UHADD8 | USUB8 | UQSUB8 | UHSUB8 | SMLSD | SMMLA | SMMLAR | SMMLS
        | SMMLSR | USADA8 | USAD8 | SMLAD | SMUSD | SMMUL | SMUAD | SMLALD(..) | SMLSLD(..) => {
            ArmRevision::V6
        }
        // An opcode that the backend adds later is not part of an older version.
        _ => ArmRevision::V8,
    }
}

fn thumb_since(instruction: &Instruction, encoding: &[u8]) -> ArmRevision {
    use Opcode::*;

    if super::thumb_integer::uses_later_sp_operand(encoding) {
        // Armv8-A lifted the R13 restriction for these Thumb-2 forms.
        return ArmRevision::V8;
    }
    if let &[low, high] = encoding {
        return match (high, low) {
            (0x44, 0..=0x3f) => ArmRevision::V6T2,
            (0x46, 0..=0x3f) => ArmRevision::V6,
            (0x47, 0x80..) | (0xbe, _) => ArmRevision::V5T,
            // CPS, SETEND, the extensions and the byte reversals.
            (0xb2 | 0xb6 | 0xba, _) => ArmRevision::V6,
            // CBZ, CBNZ, IT and the hints.
            (0xb1 | 0xb3 | 0xb9 | 0xbb | 0xbf, _) => ArmRevision::V6T2,
            _ => ArmRevision::V4T,
        };
    }
    match instruction.opcode {
        // The classic two-halfword branch is decoded before.
        MRS | MSR if banked(instruction) => ArmRevision::V7,
        LDREXB | LDREXH | LDREXD | STREXB | STREXH | STREXD | CLREX | SDIV | UDIV | DMB | DSB
        | ISB | SMC | HVC | ERET | ENTERX | LEAVEX => ArmRevision::V7,
        LDA | LDAB | LDAH | LDAEX | LDAEXB | LDAEXH | LDAEXD | STL | STLB | STLH | STLEX
        | STLEXB | STLEXH | STLEXD => ArmRevision::V8,
        _ => ArmRevision::V6T2,
    }
}

/// The text of an A32 or T32 hint. Hints that a version does not name execute
/// as NOP. ARMv6T2 has no named hint, and ARMv6K has no `DBG`
/// (DDI 0406C.d A8-378, A8-607 and A8-1105 to A8-1109).
pub(super) fn hint_text(
    number: u8,
    condition: ConditionCode,
    width: &str,
    revision: Option<ArmRevision>,
) -> String {
    let named = match number {
        0 => Some("nop"),
        _ if revision == Some(ArmRevision::V6T2) => return format!("nop{condition}{width}"),
        1 => Some("yield"),
        2 => Some("wfe"),
        3 => Some("wfi"),
        4 => Some("sev"),
        0xf0.. if revision == Some(ArmRevision::V6K) => Some("nop"),
        0xf0.. => return format!("dbg{condition}{width} 0x{:x}", number & 15),
        _ if ArmRevision::lacks(revision, ArmRevision::V8) => None,
        5 => Some("sevl"),
        0x10 => Some("esb"),
        0x12 => return format!("tsb{condition}{width} csync"),
        0x14 => Some("csdb"),
        0x16 => Some("clearbhb"),
        _ => None,
    };
    match named {
        Some(name) => format!("{name}{condition}{width}"),
        None => format!("hint{condition}{width} 0x{number:x}"),
    }
}

/// The hint number of a T32 hint and the width suffix of its text.
pub(super) fn thumb_hint(encoding: &[u8]) -> Option<(u8, &'static str)> {
    match *encoding {
        [hint, 0xbf] if hint & 15 == 0 => Some((hint >> 4, "")),
        [0xaf, 0xf3, hint, 0x80] => Some((hint, ".w")),
        _ => None,
    }
}
