//! A32 and T32 banked-register transfers from ARMv7VE and later.

use yaxpeax_arm::armv7::{Bank, ConditionCode, Instruction, Opcode, Operand, Reg};

use super::{ArmRevision, DecodeStatus, condition_from_bits};

pub(super) fn decode(
    bytes: &[u8],
    thumb: bool,
    revision: Option<ArmRevision>,
) -> Option<Result<Instruction, (DecodeStatus, &'static str)>> {
    let word = u32::from_le_bytes(*bytes.first_chunk()?);
    let (write, saved, selector, register, condition, fixed_bits_valid) = if thumb {
        let first = word as u16;
        let second = (word >> 16) as u16;
        // The second halfword distinguishes these from branches and PSR transfers.
        if second & 0xd020 != 0x8020 {
            return None;
        }
        let (write, low, register) = match first & 0xffe0 {
            0xf3e0 => (false, first & 15, (second >> 8) & 15),
            0xf380 => (true, (second >> 8) & 15, first & 15),
            _ => return None,
        };
        (
            write,
            first & 0x10 != 0,
            (low | (second & 0x10)) as u8,
            register as u8,
            ConditionCode::AL,
            second & 0xf0ef == 0x8020,
        )
    } else {
        let condition = (word >> 28) as u8;
        if condition == 15 || word & 0x0f90_02f0 != 0x0100_0200 {
            return None;
        }
        let write = word & 0x0020_0000 != 0;
        let (register, fixed_bits_valid) = if write {
            (word & 15, word & 0xfc00 == 0xf000)
        } else {
            ((word >> 12) & 15, word & 0x0cff == 0)
        };
        (
            write,
            word & 0x0040_0000 != 0,
            (((word >> 16) & 15) | ((word >> 4) & 0x10)) as u8,
            register as u8,
            condition_from_bits(condition),
            fixed_bits_valid,
        )
    };

    if revision.is_some() {
        return Some(Err((
            DecodeStatus::Unsupported,
            "banked register transfers require ARMv7VE or later",
        )));
    }
    if !fixed_bits_valid || register == 15 {
        return Some(Err((
            DecodeStatus::InvalidEncoding,
            "invalid banked transfer register or fixed bits",
        )));
    }
    let Some(banked) = banked_operand(saved, selector) else {
        return Some(Err((
            DecodeStatus::InvalidEncoding,
            "unallocated banked register selector",
        )));
    };
    let general = Operand::Reg(Reg::from_u8(register));
    let (opcode, destination, source) = if write {
        (Opcode::MSR, banked, general)
    } else {
        (Opcode::MRS, general, banked)
    };
    Some(Ok(Instruction {
        condition,
        opcode,
        operands: [destination, source, Operand::Nothing, Operand::Nothing],
        wide: thumb,
        thumb_w: thumb,
        thumb,
        ..Instruction::default()
    }))
}

// Arm DDI 0406C.d, B9.2.3. Current execution mode and privilege are runtime inputs.
fn banked_operand(saved: bool, selector: u8) -> Option<Operand> {
    if saved {
        let bank = match selector {
            14 => Bank::Fiq,
            16 => Bank::Irq,
            18 => Bank::Svc,
            20 => Bank::Abt,
            22 => Bank::Und,
            28 => Bank::Mon,
            30 => Bank::Hyp,
            _ => return None,
        };
        return Some(Operand::BankedSPSR(bank));
    }
    let (bank, register) = match selector {
        0..=6 => (Bank::Usr, 8 + selector),
        8..=14 => (Bank::Fiq, selector),
        16 | 17 => (Bank::Irq, 14 - (selector & 1)),
        18 | 19 => (Bank::Svc, 14 - (selector & 1)),
        20 | 21 => (Bank::Abt, 14 - (selector & 1)),
        22 | 23 => (Bank::Und, 14 - (selector & 1)),
        28 | 29 => (Bank::Mon, 14 - (selector & 1)),
        30 | 31 => (Bank::Hyp, 14 - (selector & 1)),
        _ => return None,
    };
    Some(Operand::BankedReg(bank, Reg::from_u8(register)))
}

pub(super) fn correct_text(text: &mut String) {
    // The formatter uses the ordinary register names inside the banked operand.
    for (backend, architectural) in [
        ("lr_hyp", "elr_hyp"),
        ("sb_usr", "r9_usr"),
        ("sb_fiq", "r9_fiq"),
        ("fp_usr", "r11_usr"),
        ("fp_fiq", "r11_fiq"),
        ("ip_usr", "r12_usr"),
        ("ip_fiq", "r12_fiq"),
    ] {
        if text.contains(backend) {
            *text = text.replacen(backend, architectural, 1);
            return;
        }
    }
}
