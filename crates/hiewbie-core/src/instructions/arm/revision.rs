//! Revision limits for qualified A32/T32 integer instruction families.
//!
//! The backend's version constructors do not enforce its revision setting.
//! Keep the positive set explicit so a new backend opcode cannot silently
//! become part of a qualified profile.

use yaxpeax_arm::armv7::{Instruction, Opcode, Operand};

use super::ArmRevision;

pub(super) fn later_barrier(thumb: bool, encoding: &[u8]) -> bool {
    let Ok(bytes) = <[u8; 4]>::try_from(encoding) else {
        return false;
    };
    if thumb {
        let first = u16::from_le_bytes([bytes[0], bytes[1]]);
        let second = u16::from_le_bytes([bytes[2], bytes[3]]);
        return first == 0xf3bf
            && (second == 0x8f2f || matches!(second & 0xfff0, 0x8f40 | 0x8f50 | 0x8f60));
    }
    matches!(
        u32::from_le_bytes(bytes) & 0xffff_fff0,
        0xf57f_f040 | 0xf57f_f050 | 0xf57f_f060
    )
}

pub(super) fn qualifies_supplement(profile: ArmRevision, word: u32) -> bool {
    if word & 0x0fff_ff00 == 0x0320_f000 {
        // ARMv6 uses the MOV alias for NOP. The first five architectural
        // hints are available in ARMv6K and ARMv6T2. SEVL is later.
        return profile == ArmRevision::V6T2 && (word as u8) < 5;
    }
    true // The separately checked A32 media supplement is ARMv6.
}

pub(super) fn qualifies(profile: ArmRevision, instruction: &Instruction, encoding: &[u8]) -> bool {
    use Opcode::*;

    if instruction.thumb && profile == ArmRevision::V6 && encoding.len() == 4 {
        // Pre-Thumb-2 BL and BLX have both high expansion bits set. The
        // backend also recognizes wider Thumb-2 forms of these opcodes.
        let tail = u16::from_le_bytes([encoding[2], encoding[3]]);
        return matches!(instruction.opcode, BL | BLX) && tail & 0x2800 == 0x2800;
    }
    if let Ok(word) = <[u8; 4]>::try_from(encoding)
        && !instruction.thumb
    {
        let word = u32::from_le_bytes(word);
        // Some instructions share backend opcode variants with old encodings.
        // MOVW is reported as MOV. PLDW has the general PLD shape.
        if matches!(instruction.opcode, MOV) && word & 0x0ff0_0000 == 0x0300_0000 {
            return profile == ArmRevision::V6T2;
        }
        if instruction.opcode == PLD && word & 0x0040_0000 == 0 {
            return false;
        }
    }
    match instruction.opcode {
        MRS | MSR => !instruction
            .operands
            .iter()
            .any(|operand| matches!(operand, Operand::BankedReg(..) | Operand::BankedSPSR(..))),
        POP | PUSH | B | BL | BLX | BX | BXJ | AND | EOR | SUB | RSB | ADD | ADC | SBC | RSC
        | TST | TEQ | CMP | CMN | ORR | MOV | BIC | MVN | LSL | LSR | ASR | RRX | ROR | ADR
        | CLZ | LDREX | STREX | LDM(..) | STM(..) | LDR | STR | LDRH | STRH | LDRB | STRB
        | LDRSH | LDRSB | STRD | LDRD | SRS(..) | RFE(..) | LDRT | STRT | LDRBT | STRBT | SWP
        | SWPB | MUL | MLA | UMAAL | UMULL | UMLAL | SMULL | SMUL(..) | SMLA(..) | SMLAL
        | SMLAL_halfword(..) | SMAL(..) | SMLAW(..) | BKPT | QDSUB | QDADD | QSUB | QADD | UDF
        | SVC | SXTH | UXTH | SXTB16 | UXTB16 | SXTB | UXTB | SXTAH | UXTAH | SXTAB16 | UXTAB16
        | SXTAB | UXTAB | SETEND | CPS(..) | CPS_modeonly | REV | REV16 | REVSH | PKHTB | PKHBT
        | SSAT | SSAT16 | USAT | USAT16 | SEL | SADD16 | QADD16 | SHADD16 | SASX | QASX | SHASX
        | SSAX | QSAX | SHSAX | SSUB16 | QSUB16 | SHSUB16 | SADD8 | QADD8 | SHADD8 | SSUB8
        | QSUB8 | SHSUB8 | UADD16 | UQADD16 | UHADD16 | UASX | UQASX | UHASX | USAX | UQSAX
        | UHSAX | USUB16 | UQSUB16 | UHSUB16 | UADD8 | UQADD8 | UHADD8 | USUB8 | UQSUB8
        | UHSUB8 | SMLSD | SMMLA | SMMLAR | SMMLS | SMMLSR | USADA8 | USAD8 | SMLAD | SMUSD
        | SMMUL | SMULW(..) | SMUAD | SMLALD(..) | SMLSLD(..) => true,
        PLD => !instruction.thumb || profile == ArmRevision::V6T2,
        CLREX => !instruction.thumb && profile == ArmRevision::V6T2,
        WFE | WFI | SEV | YIELD | NOP | IT | CBZ | CBNZ | TBB | TBH | BFI | BFC | SBFX | UBFX
        | RBIT | MOVT | MLS | ORN | LDRSHT | LDRSBT | LDRHT | STRHT | LDREXB | STREXB | LDREXH
        | STREXH | LDREXD | STREXD => profile == ArmRevision::V6T2,
        _ => false,
    }
}
