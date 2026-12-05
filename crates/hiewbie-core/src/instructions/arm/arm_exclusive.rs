//! A32 and T32 exclusive and acquire/release transfers.

use yaxpeax_arm::armv7::{ConditionCode, Instruction, Opcode, Operand, Reg};

use super::{ArmRevision, DecodeStatus, condition_from_bits};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Size {
    Word,
    Double,
    Byte,
    Half,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    Exclusive,
    OrderedExclusive,
    Ordered,
}

struct Transfer {
    condition: ConditionCode,
    thumb: bool,
    kind: Kind,
    size: Size,
    load: bool,
    base: u8,
    data: u8,
    pair: Option<u8>,
    status: Option<u8>,
    offset: u16,
    fixed: bool,
}

type Problem = (DecodeStatus, &'static str);

pub(super) fn decode(
    bytes: &[u8],
    thumb: bool,
    revision: Option<ArmRevision>,
) -> Option<Result<Instruction, Problem>> {
    let word = u32::from_le_bytes(*bytes.first_chunk()?);
    let transfer = if thumb {
        Transfer::thumb(word as u16, (word >> 16) as u16)?
    } else {
        Transfer::arm(word)?
    };
    Some(transfer.and_then(|transfer| transfer.instruction(revision)))
}

impl Transfer {
    // DDI 0597, A32 Load/Store Exclusive and Load-Acquire/Store-Release.
    fn arm(word: u32) -> Option<Result<Self, Problem>> {
        let condition = (word >> 28) as u8;
        if condition == 15 || word & 0x0f80_00f0 != 0x0180_0090 {
            return None;
        }
        let size = [Size::Word, Size::Double, Size::Byte, Size::Half][(word >> 21 & 3) as usize];
        let kind = match word >> 8 & 3 {
            0 if size != Size::Double => Kind::Ordered,
            2 => Kind::OrderedExclusive,
            3 => Kind::Exclusive,
            _ => return Some(Err(unallocated())),
        };
        let load = word & 0x0010_0000 != 0;
        let upper = (word >> 12 & 15) as u8;
        let lower = (word & 15) as u8;
        let data = if load { upper } else { lower };
        let has_status = !load && kind != Kind::Ordered;
        Some(Ok(Self {
            condition: condition_from_bits(condition),
            thumb: false,
            kind,
            size,
            load,
            base: (word >> 16 & 15) as u8,
            data,
            pair: (size == Size::Double).then_some(data + 1),
            status: has_status.then_some(upper),
            offset: 0,
            fixed: word & 0x0c00 == 0x0c00
                && (!load || lower == 15)
                && (load || has_status || upper == 15),
        }))
    }

    // DDI 0597, T32 Load/store exclusive and Load-acquire / Store-release.
    fn thumb(first: u16, second: u16) -> Option<Result<Self, Problem>> {
        let load = first & 0x10 != 0;
        let base = (first & 15) as u8;
        let data = (second >> 12) as u8;
        let middle = (second >> 8 & 15) as u8;
        if first & 0xffe0 == 0xe840 {
            return Some(Ok(Self {
                condition: ConditionCode::AL,
                thumb: true,
                kind: Kind::Exclusive,
                size: Size::Word,
                load,
                base,
                data,
                pair: None,
                status: (!load).then_some(middle),
                offset: (second & 0xff) << 2,
                fixed: !load || middle == 15,
            }));
        }
        if first & 0xffe0 != 0xe8c0 {
            return None;
        }
        let (kind, size) = match second >> 4 & 15 {
            4 => (Kind::Exclusive, Size::Byte),
            5 => (Kind::Exclusive, Size::Half),
            7 => (Kind::Exclusive, Size::Double),
            8 => (Kind::Ordered, Size::Byte),
            9 => (Kind::Ordered, Size::Half),
            10 => (Kind::Ordered, Size::Word),
            12 => (Kind::OrderedExclusive, Size::Byte),
            13 => (Kind::OrderedExclusive, Size::Half),
            14 => (Kind::OrderedExclusive, Size::Word),
            15 => (Kind::OrderedExclusive, Size::Double),
            6 | 11 => return Some(Err(unallocated())),
            _ => return None, // Includes the adjacent table branch encodings.
        };
        let lower = (second & 15) as u8;
        let has_status = !load && kind != Kind::Ordered;
        Some(Ok(Self {
            condition: ConditionCode::AL,
            thumb: true,
            kind,
            size,
            load,
            base,
            data,
            pair: (size == Size::Double).then_some(middle),
            status: has_status.then_some(lower),
            offset: 0,
            fixed: (size == Size::Double || middle == 15) && (has_status || lower == 15),
        }))
    }

    fn instruction(&self, revision: Option<ArmRevision>) -> Result<Instruction, Problem> {
        if !self.fixed {
            return Err((
                DecodeStatus::InvalidEncoding,
                "invalid exclusive or ordered transfer fixed bits",
            ));
        }
        if self.base == 15
            || self.data == 15
            || self.pair.is_some_and(|pair| pair >= 15)
            || (!self.thumb && self.pair.is_some() && self.data & 1 != 0)
            || (self.load && self.pair == Some(self.data))
            || self.status.is_some_and(|status| {
                status == 15
                    || status == self.base
                    || status == self.data
                    || Some(status) == self.pair
            })
        {
            return Err((
                DecodeStatus::InvalidEncoding,
                "invalid exclusive or ordered transfer registers",
            ));
        }
        if revision.is_some() {
            if self.kind != Kind::Exclusive {
                return Err((
                    DecodeStatus::Unsupported,
                    "acquire/release transfers require ARMv8",
                ));
            }
            if self.size != Size::Word {
                let reason = if self.thumb {
                    "narrow and doubleword Thumb exclusives require ARMv7"
                } else {
                    "narrow and doubleword A32 exclusives require ARMv6K"
                };
                return Err((DecodeStatus::Unsupported, reason));
            }
            if self.thumb && (self.data == 13 || self.status == Some(13)) {
                return Err((
                    DecodeStatus::Unsupported,
                    "Thumb exclusive data or status in SP requires ARMv8-A",
                ));
            }
        }

        let memory =
            Operand::RegDerefPreindexOffset(Reg::from_u8(self.base), self.offset, true, false);
        let reg = |reg| Operand::Reg(Reg::from_u8(reg));
        let data = reg(self.data);
        let operands = match (self.status, self.pair) {
            (None, None) => [data, memory, Operand::Nothing, Operand::Nothing],
            (None, Some(pair)) => [data, reg(pair), memory, Operand::Nothing],
            (Some(status), None) => [reg(status), data, memory, Operand::Nothing],
            (Some(status), Some(pair)) => [reg(status), data, reg(pair), memory],
        };
        Ok(Instruction {
            condition: self.condition,
            opcode: self.opcode()?,
            operands,
            wide: self.thumb,
            thumb: self.thumb,
            ..Instruction::default()
        })
    }

    fn opcode(&self) -> Result<Opcode, Problem> {
        use Opcode::*;
        Ok(match (self.kind, self.load) {
            (Kind::Exclusive, true) => self.size.select([LDREX, LDREXD, LDREXB, LDREXH]),
            (Kind::Exclusive, false) => self.size.select([STREX, STREXD, STREXB, STREXH]),
            (Kind::OrderedExclusive, true) => self.size.select([LDAEX, LDAEXD, LDAEXB, LDAEXH]),
            (Kind::OrderedExclusive, false) => self.size.select([STLEX, STLEXD, STLEXB, STLEXH]),
            (Kind::Ordered, load) => match (self.size, load) {
                (Size::Word, true) => LDA,
                (Size::Word, false) => STL,
                (Size::Byte, true) => LDAB,
                (Size::Byte, false) => STLB,
                (Size::Half, true) => LDAH,
                (Size::Half, false) => STLH,
                (Size::Double, _) => return Err(unallocated()),
            },
        })
    }
}

impl Size {
    fn select(self, values: [Opcode; 4]) -> Opcode {
        values[self as usize]
    }
}

fn unallocated() -> Problem {
    (
        DecodeStatus::InvalidEncoding,
        "unallocated exclusive or ordered transfer encoding",
    )
}
