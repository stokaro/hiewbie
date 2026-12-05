//! T32 dual-register transfers, including the PC-relative load.

use yaxpeax_arm::armv7::{Instruction, Opcode, Operand, Reg};

use super::{AddressOperand, ArmRevision, DecodeStatus, VirtualAddress, arm_literal};

pub(super) struct DualTransfer {
    pub instruction: Instruction,
    literal_offset: Option<i16>,
}

impl DualTransfer {
    pub(super) fn address_operand(&self, address: VirtualAddress) -> Option<AddressOperand> {
        arm_literal::pc_relative_operand(address, true, self.literal_offset?)
    }
}

pub(super) fn decode(
    input: &[u8],
    revision: Option<ArmRevision>,
) -> Option<Result<DualTransfer, (DecodeStatus, &'static str)>> {
    let &[a, b, c, d] = input else { return None };
    let first = u16::from_le_bytes([a, b]);
    let second = u16::from_le_bytes([c, d]);
    // DDI 0597, Load/store dual. P=W=0 selects adjacent exclusive,
    // acquire/release and table-branch instructions.
    if first & 0xfe40 != 0xe840 || first & 0x0120 == 0 {
        return None;
    }
    let pre_index = first & 0x0100 != 0;
    let add = first & 0x0080 != 0;
    let writeback = first & 0x0020 != 0;
    let load = first & 0x0010 != 0;
    let base = (first & 15) as u8;
    let rt = (second >> 12) as u8;
    let rt2 = ((second >> 8) & 15) as u8;
    let invalid = DecodeStatus::InvalidEncoding;

    if base == 15 && load && writeback {
        return Some(Err((invalid, "invalid Thumb dual literal load writeback")));
    }
    if rt == 15 || rt2 == 15 || (load && rt == rt2) {
        return Some(Err((invalid, "invalid Thumb dual transfer register pair")));
    }
    if (!load && base == 15) || (writeback && (base == rt || base == rt2)) {
        return Some(Err((
            invalid,
            "invalid Thumb dual transfer base or writeback",
        )));
    }
    if revision.is_some() && (rt == 13 || rt2 == 13) {
        return Some(Err((
            DecodeStatus::Unsupported,
            "Thumb dual transfer with SP in the data pair requires ARMv8-A",
        )));
    }

    let offset = (second & 0xff) * 4;
    let reg = |index| Operand::Reg(Reg::from_u8(index));
    let base_reg = Reg::from_u8(base);
    let memory = if pre_index {
        Operand::RegDerefPreindexOffset(base_reg, offset, add, writeback)
    } else {
        Operand::RegDerefPostindexOffset(base_reg, offset, add, writeback)
    };
    Some(Ok(DualTransfer {
        instruction: Instruction {
            opcode: if load { Opcode::LDRD } else { Opcode::STRD },
            operands: [reg(rt), reg(rt2), memory, Operand::Nothing],
            thumb: true,
            wide: true,
            ..Instruction::default()
        },
        literal_offset: (base == 15).then_some(if add { offset as i16 } else { -(offset as i16) }),
    }))
}
