//! Register extraction, byte-table lookup, and duplication of one lane.

use std::fmt::Write;

use yaxpeax_arm::armv7::ConditionCode;

use super::super::TextBuffer;
use super::{VectorRegister, encoded_registers};

pub(in crate::instructions::arm) enum Permutation {
    Extract {
        registers: [VectorRegister; 3],
        size: u32,
        index: u32,
    },
    Table {
        destination: u32,
        start: u32,
        count: u32,
        indices: u32,
        extend: bool,
    },
    Duplicate {
        destination: VectorRegister,
        source: u32,
        size: u32,
        lane: u32,
    },
}

impl Permutation {
    pub(super) fn render(&self, condition: ConditionCode) -> String {
        match self {
            Self::Extract {
                registers: [destination, first, second],
                size,
                index,
            } => format!("vext{condition}.{size} {destination}, {first}, {second}, #{index}"),
            Self::Table {
                destination,
                start,
                count,
                indices,
                extend,
            } => {
                let mut text = TextBuffer::new();
                let mnemonic = if *extend { "vtbx" } else { "vtbl" };
                let _ = write!(text, "{mnemonic}{condition}.8 d{destination}, {{d{start}");
                for register in start + 1..start + count {
                    let _ = write!(text, ", d{register}");
                }
                let _ = write!(text, "}}, d{indices}");
                text.finish()
            }
            Self::Duplicate {
                destination,
                source,
                size,
                lane,
            } => format!("vdup{condition}.{size} {destination}, d{source}[{lane}]"),
        }
    }
}

pub(super) fn decode(word: u32, u: u32) -> Option<Result<Permutation, &'static str>> {
    let [destination, first, second] = encoded_registers(word);
    let opcode = word >> 8 & 15;
    let selector = word & 0x40 != 0;
    let decoded = match (u, opcode) {
        (0, byte_offset) => {
            if !selector && byte_offset >= 8 {
                return Some(Err("Advanced SIMD extract offset exceeds the D register"));
            }
            // Choose the largest element width that expresses this byte offset.
            let shift = byte_offset
                .trailing_zeros()
                .min(if selector { 3 } else { 2 });
            (|| {
                Ok(Permutation::Extract {
                    registers: [
                        VectorRegister::new(destination, selector)?,
                        VectorRegister::new(first, selector)?,
                        VectorRegister::new(second, selector)?,
                    ],
                    size: 8 << shift,
                    index: byte_offset >> shift,
                })
            })()
        }
        (1, 8..=11) => {
            let count = opcode - 7;
            if first + count > 32 {
                return Some(Err(
                    "Advanced SIMD table crosses D31 with an unpredictable result",
                ));
            }
            Ok(Permutation::Table {
                destination,
                start: first,
                count,
                indices: second,
                extend: selector,
            })
        }
        (1, 12) if word & 0x80 == 0 => {
            let imm4 = first;
            let shift = imm4.trailing_zeros();
            if shift > 2 {
                return Some(Err("invalid Advanced SIMD duplicate lane width"));
            }
            VectorRegister::new(destination, selector).map(|destination| Permutation::Duplicate {
                destination,
                source: second,
                size: 8 << shift,
                lane: imm4 >> (shift + 1),
            })
        }
        _ => return None,
    };
    Some(decoded)
}
