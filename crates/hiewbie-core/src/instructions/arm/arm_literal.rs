//! A32 literal loads and T32 byte, halfword, and signed literal loads.

use yaxpeax_arm::armv7::{ConditionCode, Instruction, Opcode, Operand, Reg};

use super::{AddressOperand, VirtualAddress, a32_split_offset, condition_from_bits};

pub(super) struct LiteralLoad {
    pub instruction: Instruction,
    pub uses_armv8_sp: bool,
    offset: i16,
}

impl LiteralLoad {
    pub(super) fn address_operand(&self, address: VirtualAddress) -> Option<AddressOperand> {
        pc_relative_operand(address, self.instruction.thumb, self.offset)
    }
}

pub(super) fn pc_relative_operand(
    address: VirtualAddress,
    thumb: bool,
    offset: i16,
) -> Option<AddressOperand> {
    let ip = u32::try_from(address.get()).ok()?;
    let pc = ip.wrapping_add(if thumb { 4 } else { 8 }) & !3;
    let target = pc.wrapping_add_signed(i32::from(offset));
    Some(AddressOperand::Memory(VirtualAddress::new(u64::from(
        target,
    ))))
}

pub(super) fn decode(bytes: &[u8], thumb: bool) -> Option<Result<LiteralLoad, &'static str>> {
    let &[a, b, c, d] = bytes.first_chunk()?;
    if thumb {
        return decode_thumb(u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d]));
    }

    let word = u32::from_le_bytes([a, b, c, d]);
    let condition = (word >> 28) as u8;
    if condition == 15 {
        return None;
    }
    let register = ((word >> 12) & 15) as u8;
    let add = word & 0x0080_0000 != 0;
    let extra_offset = a32_split_offset(word) as u16;
    let (opcode, second, immediate) = match word & 0x0f7f_00f0 {
        value if value & 0x0f7f_0000 == 0x055f_0000 => (Opcode::LDRB, None, (word & 0xfff) as u16),
        0x015f_00b0 => (Opcode::LDRH, None, extra_offset),
        0x015f_00d0 => (Opcode::LDRSB, None, extra_offset),
        0x015f_00f0 => (Opcode::LDRSH, None, extra_offset),
        0x014f_00d0 => (Opcode::LDRD, Some(register + 1), extra_offset),
        _ => return None,
    };
    Some(make_load(
        opcode,
        (register, second),
        immediate,
        add,
        Some(condition),
    ))
}

fn decode_thumb(first: u16, second: u16) -> Option<Result<LiteralLoad, &'static str>> {
    let register = (second >> 12) as u8;
    let add = first & 0x80 != 0;
    let immediate = second & 0xfff;
    let opcode = match first & 0xff7f {
        0xf81f => Opcode::LDRB,
        0xf83f => Opcode::LDRH,
        0xf91f => Opcode::LDRSB,
        0xf93f => Opcode::LDRSH,
        _ => return None,
    };
    // Rt=PC selects a separate prefetch or hint encoding in these groups.
    (register != 15).then(|| make_load(opcode, (register, None), immediate, add, None))
}

fn make_load(
    opcode: Opcode,
    (register, second): (u8, Option<u8>),
    immediate: u16,
    add: bool,
    condition: Option<u8>,
) -> Result<LiteralLoad, &'static str> {
    if register == 15 || second == Some(15) {
        return Err("PC is not a destination for this literal load");
    }
    let thumb = condition.is_none();
    let destination = Operand::Reg(Reg::from_u8(register));
    let memory = Operand::RegDerefPreindexOffset(Reg::from_u8(15), immediate, add, false);
    let operands = match second {
        Some(other) => [
            destination,
            Operand::Reg(Reg::from_u8(other)),
            memory,
            Operand::Nothing,
        ],
        None => [destination, memory, Operand::Nothing, Operand::Nothing],
    };
    Ok(LiteralLoad {
        instruction: Instruction {
            condition: condition.map_or(ConditionCode::AL, condition_from_bits),
            opcode,
            operands,
            wide: thumb,
            thumb_w: thumb && second.is_none(),
            thumb,
            ..Instruction::default()
        },
        uses_armv8_sp: thumb && (register == 13 || second == Some(13)),
        offset: if add {
            immediate as i16
        } else {
            -(immediate as i16)
        },
    })
}
