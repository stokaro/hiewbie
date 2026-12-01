//! Advanced SIMD mixed register widths and multiplication by a vector lane.

use std::fmt::Write;

use yaxpeax_arm::armv7::ConditionCode;

use super::super::TextBuffer;
use super::{VectorRegister, encoded_registers};

pub(in crate::instructions::arm) struct MixedOperation {
    mnemonic: &'static str,
    suffix: &'static str,
    registers: [VectorRegister; 3],
    lane: Option<u32>,
    pub(super) allowed_in_thumb_it: bool,
}

impl MixedOperation {
    pub(super) fn render(&self, condition: ConditionCode) -> String {
        let [destination, first, second] = &self.registers;
        let mut text = TextBuffer::new();
        let _ = write!(
            text,
            "{}{condition}{} {destination}, {first}, {second}",
            self.mnemonic, self.suffix
        );
        if let Some(lane) = self.lane {
            let _ = write!(text, "[{lane}]");
        }
        text.finish()
    }
}

pub(super) fn decode(
    word: u32,
    u: u32,
    size: usize,
) -> Option<Result<MixedOperation, &'static str>> {
    let opcode = word >> 8 & 15;
    let mut operands = encoded_registers(word);
    let types = if u == 0 {
        [".s8", ".s16", ".s32"]
    } else {
        [".u8", ".u16", ".u32"]
    };
    let kind = types[size];
    let scalar = word & 0x40 != 0;
    let (mnemonic, suffix, widths) = if scalar {
        let integer = [".i8", ".i16", ".i32"][size];
        let float = ["", ".f16", ".f32"][size];
        let packed = [u != 0, u != 0, false];
        let long = [true, false, false];
        if size == 0 {
            return Some(Err("invalid Advanced SIMD multiply lane width"));
        }
        match opcode {
            0 => ("vmla", integer, packed),
            1 => ("vmla", float, packed),
            2 => ("vmlal", kind, long),
            3 if u == 0 => ("vqdmlal", kind, long),
            4 => ("vmls", integer, packed),
            5 => ("vmls", float, packed),
            6 => ("vmlsl", kind, long),
            7 if u == 0 => ("vqdmlsl", kind, long),
            8 => ("vmul", integer, packed),
            9 => ("vmul", float, packed),
            10 => ("vmull", kind, long),
            11 if u == 0 => ("vqdmull", kind, long),
            12..=15 => (
                ["vqdmulh", "vqrdmulh", "vqrdmlah", "vqrdmlsh"][(opcode - 12) as usize],
                [".s16", ".s32"][size - 1],
                packed,
            ),
            _ => return None,
        }
    } else {
        let long = [true, false, false];
        let wide = [true, true, false];
        let narrow = [false, true, true];
        let narrowed = [".i16", ".i32", ".i64"][size];
        match (opcode, u, size) {
            (0, _, _) => ("vaddl", kind, long),
            (1, _, _) => ("vaddw", kind, wide),
            (2, _, _) => ("vsubl", kind, long),
            (3, _, _) => ("vsubw", kind, wide),
            (4, 0, _) => ("vaddhn", narrowed, narrow),
            (4, 1, _) => ("vraddhn", narrowed, narrow),
            (5, _, _) => ("vabal", kind, long),
            (6, 0, _) => ("vsubhn", narrowed, narrow),
            (6, 1, _) => ("vrsubhn", narrowed, narrow),
            (7, _, _) => ("vabdl", kind, long),
            (8, _, _) => ("vmlal", kind, long),
            (9, 0, 1 | 2) => ("vqdmlal", kind, long),
            (10, _, _) => ("vmlsl", kind, long),
            (11, 0, 1 | 2) => ("vqdmlsl", kind, long),
            (12, _, _) => ("vmull", kind, long),
            (13, 0, 1 | 2) => ("vqdmull", kind, long),
            (14, 0, 0) => ("vmull", ".p8", long),
            (14, 0, 2) => ("vmull", ".p64", long),
            _ => return None,
        }
    };
    let lane = if scalar {
        // M:Vm encodes a lane of D0–D7 at 16 bits or of D0–D15 at 32 bits.
        let register_bits = size + 2;
        let lane = operands[2] >> register_bits;
        operands[2] &= (1 << register_bits) - 1;
        Some(lane)
    } else {
        None
    };
    let [destination, first, second] = operands;
    Some((|| {
        Ok(MixedOperation {
            mnemonic,
            suffix,
            registers: [
                VectorRegister::new(destination, widths[0])?,
                VectorRegister::new(first, widths[1])?,
                VectorRegister::new(second, widths[2])?,
            ],
            lane,
            allowed_in_thumb_it: !matches!(suffix, ".f16" | ".p64")
                && !matches!(mnemonic, "vqrdmlah" | "vqrdmlsh"),
        })
    })())
}
