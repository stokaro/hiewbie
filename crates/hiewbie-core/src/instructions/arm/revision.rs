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
        return profile == ArmRevision::V6T2 && matches!(word as u8, 0..=4 | 0xf0..=0xff);
    }
    if super::armv6_media::is_rbit(word)
        || super::armv6_media::bit_field_mnemonic(word).is_some()
        || super::a32_data_processing::wide_move_mnemonic(word).is_some()
    {
        return profile == ArmRevision::V6T2;
    }
    word != super::armv6_system::A32_CLREX
}

pub(super) fn qualifies(profile: ArmRevision, instruction: &Instruction, encoding: &[u8]) -> bool {
    use Opcode::*;

    if instruction.thumb && super::thumb_integer::uses_later_sp_operand(encoding) {
        // Armv8-A lifted the R13 restriction for these Thumb-2 forms.
        return false;
    }
    match instruction.opcode {
        CDP(..) | MCR(..) | MRC(..) | MCRR(..) | MRRC(..) | LDC(..) | LDCL(..) | STC(..)
        | STCL(..) => !instruction.thumb || profile == ArmRevision::V6T2,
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
        WFE | WFI | SEV | YIELD | DBG | NOP | IT | CBZ | CBNZ | TBB | TBH | BFI | BFC | SBFX
        | UBFX | RBIT | MOVT | MLS | ORN | LDRSHT | LDRSBT | LDRHT | STRHT => {
            profile == ArmRevision::V6T2
        }
        _ => false,
    }
}

pub(super) fn normalize_hint(profile: ArmRevision, instruction: &mut Instruction) {
    use Opcode::*;

    if profile == ArmRevision::V6T2 && matches!(instruction.opcode, WFE | WFI | SEV | YIELD | DBG) {
        // The allocated hint encodings, A32 and Thumb, execute as NOP in
        // ARMv6T2 (DDI 0406C.d A8-378, A8-607 and A8-1105 to A8-1109).
        instruction.opcode = NOP;
        instruction.operands = [Operand::Nothing; 4];
    }
}
