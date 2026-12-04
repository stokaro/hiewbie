//! T32 single-item transfer allocation and operand checks.

use yaxpeax_arm::armv7::{ConditionCode, Instruction, Opcode, Operand};

use super::{AddressOperand, ArmRevision, DecodeStatus, VirtualAddress};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Form {
    Register,
    Literal,
    Offset,
    Writeback,
    Unprivileged,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Hint {
    Data,
    Write,
    Instruction,
    Reserved,
}

#[derive(Clone, Copy)]
pub(super) struct SingleTransfer {
    hint: Option<Hint>,
    literal_hint_offset: Option<i16>,
}

impl SingleTransfer {
    pub(super) fn nop(self) -> Option<Instruction> {
        (self.hint == Some(Hint::Reserved)).then(|| Instruction {
            condition: ConditionCode::AL,
            opcode: Opcode::NOP,
            thumb: true,
            wide: true,
            thumb_w: true,
            ..Instruction::default()
        })
    }

    pub(super) fn correct_display(self, decoded: &Instruction, text: &mut String) {
        if self.hint == Some(Hint::Write) && text.starts_with("pld") {
            text.insert(3, 'w');
        }
        // The backend omits zero pre-index offsets even when the encoding
        // selects subtraction. Positive and negative zero use different bytes.
        if decoded
            .operands
            .iter()
            .any(|operand| matches!(operand, Operand::RegDerefPreindexOffset(_, 0, false, _)))
            && let Some(close) = text.find(']')
        {
            text.insert_str(close, ", -0x0");
        }
    }

    pub(super) fn address_operand(self, address: VirtualAddress) -> Option<AddressOperand> {
        let offset = self.literal_hint_offset?;
        let ip = u32::try_from(address.get()).ok()?;
        let pc = ip.wrapping_add(4) & !3;
        let target = pc.wrapping_add_signed(i32::from(offset));
        Some(AddressOperand::Memory(VirtualAddress::new(u64::from(
            target,
        ))))
    }
}

type Problem = (DecodeStatus, &'static str);

pub(super) fn check(
    input: &[u8],
    revision: Option<ArmRevision>,
) -> Option<Result<SingleTransfer, Problem>> {
    let &[a, b, c, d] = input else { return None };
    let first = u16::from_le_bytes([a, b]);
    let second = u16::from_le_bytes([c, d]);
    // DDI 0597, Load/store single. The adjacent 0xF9 store selectors
    // belong to the separate Advanced SIMD structure-transfer class.
    if first & 0xfe00 != 0xf800 || first & 0x0110 == 0x0100 {
        return None;
    }
    Some(check_operands(first, second, revision))
}

fn check_operands(
    first: u16,
    second: u16,
    revision: Option<ArmRevision>,
) -> Result<SingleTransfer, Problem> {
    let invalid = DecodeStatus::InvalidEncoding;
    let signed = first & 0x100 != 0;
    let load = first & 0x10 != 0;
    let size = (first >> 5) & 3;
    let rn = first & 15;
    let rt = second >> 12;
    let positive = first & 0x80 != 0;
    if size == 3 || (signed && size == 2) {
        return Err((invalid, "unallocated Thumb single transfer size"));
    }

    let form = if rn == 15 {
        if !load {
            return Err((invalid, "PC is not a base register for a Thumb store"));
        }
        Form::Literal
    } else if positive {
        Form::Offset
    } else {
        match second & 0x0f00 {
            0 if second & 0x00c0 == 0 => Form::Register,
            0x0c00 => Form::Offset,
            0x0e00 => Form::Unprivileged,
            control if control & 0x0900 == 0x0900 => Form::Writeback,
            _ => return Err((invalid, "unallocated Thumb single transfer addressing form")),
        }
    };

    let legacy = revision == Some(ArmRevision::V6T2);
    let hint = if load
        && rt == 15
        && size != 2
        && matches!(form, Form::Literal | Form::Offset | Form::Register)
    {
        Some(match (signed, size, form) {
            (false, 0, _) | (false, 1, Form::Literal) => Hint::Data,
            (false, 1, _) if !legacy => Hint::Write,
            (true, 0, _) if legacy => {
                return Err((DecodeStatus::Unsupported, "Thumb PLI requires ARMv7"));
            }
            (true, 0, _) => Hint::Instruction,
            _ => Hint::Reserved,
        })
    } else {
        None
    };

    // The reserved memory-hint encodings have no operands. In ARMv6T2
    // this includes the later PLDW encodings.
    if hint != Some(Hint::Reserved) {
        let rm = second & 15;
        if form == Form::Register && rm == 15 {
            return Err((invalid, "PC is not a Thumb transfer offset register"));
        }
        if hint.is_none() {
            if rt == 15 && (!load || size != 2 || form == Form::Unprivileged) {
                return Err((invalid, "PC is invalid as the Thumb transfer register"));
            }
            if form == Form::Writeback && rn == rt {
                return Err((
                    invalid,
                    "Thumb transfer writeback overlaps the transfer register",
                ));
            }
        }
        if legacy
            && ((form == Form::Register && rm == 13)
                || (rt == 13 && (size != 2 || form == Form::Unprivileged)))
        {
            return Err((
                DecodeStatus::Unsupported,
                "this Thumb transfer SP operand requires Armv8-A",
            ));
        }
    }

    let literal_hint_offset = (form == Form::Literal
        && matches!(hint, Some(Hint::Data | Hint::Instruction)))
    .then(|| {
        let offset = (second & 0x0fff) as i16;
        if positive { offset } else { -offset }
    });
    Ok(SingleTransfer {
        hint,
        literal_hint_offset,
    })
}
