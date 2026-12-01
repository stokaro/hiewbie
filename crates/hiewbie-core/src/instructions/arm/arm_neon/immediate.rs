//! Advanced SIMD modified immediates and shifts by immediate.

use std::fmt::{self, Write};

use yaxpeax_arm::armv7::ConditionCode;

use super::super::TextBuffer;

pub(in crate::instructions::arm) struct ImmediateOperation {
    mnemonic: &'static str,
    suffix: &'static str,
    destination: VectorRegister,
    source: Option<VectorRegister>,
    immediate: Option<Immediate>,
}

enum Immediate {
    Integer(u64),
    Float(f32),
    Count(u32),
}

impl fmt::Display for Immediate {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Integer(value) => write!(out, "#0x{value:x}"),
            Self::Float(value) => write!(out, "#{value:?}"),
            Self::Count(value) => write!(out, "#{value}"),
        }
    }
}

struct VectorRegister {
    number: u32,
    quad: bool,
}

impl VectorRegister {
    fn new(encoded: u32, quad: bool) -> Result<Self, &'static str> {
        if quad && encoded & 1 != 0 {
            return Err("invalid Advanced SIMD Q register encoding");
        }
        Ok(Self {
            number: encoded >> u32::from(quad),
            quad,
        })
    }
}

impl fmt::Display for VectorRegister {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let prefix = if self.quad { 'q' } else { 'd' };
        write!(out, "{prefix}{}", self.number)
    }
}

impl ImmediateOperation {
    pub(super) fn render(&self, condition: ConditionCode) -> String {
        let Self {
            mnemonic,
            suffix,
            destination,
            source,
            immediate,
        } = self;
        let mut text = TextBuffer::new();
        let _ = write!(text, "{mnemonic}{condition}{suffix} {destination}");
        if let Some(source) = source {
            let _ = write!(text, ", {source}");
        }
        if let Some(immediate) = immediate {
            let _ = write!(text, ", {immediate}");
        }
        text.finish()
    }
}

pub(super) fn decode(word: u32, u: u32) -> Option<Result<ImmediateOperation, &'static str>> {
    let imm7 = (word >> 16 & 63) | (word >> 1 & 64);
    let destination = (word >> 12 & 15) | (word >> 18 & 16);
    let selector = word & 0x40 != 0;
    let opcode = word >> 8 & 15;
    if imm7 < 8 {
        let imm8 = (u << 7) | (imm7 << 4) | (word & 15);
        let op = word >> 5 & 1;
        return Some(decode_modified(opcode, op, imm8, destination, selector));
    }
    let source = (word & 15) | (word >> 1 & 16);
    decode_shift(opcode, u, imm7, destination, source, selector)
}

fn decode_modified(
    cmode: u32,
    op: u32,
    imm8: u32,
    destination: u32,
    quad: bool,
) -> Result<ImmediateOperation, &'static str> {
    let mnemonic = match (cmode, op) {
        (15, 1) => return Err("unallocated Advanced SIMD modified immediate"),
        (0..=11, 0) if cmode & 1 != 0 => "vorr",
        (0..=11, 1) if cmode & 1 != 0 => "vbic",
        (0..=13, 1) => "vmvn",
        _ => "vmov",
    };
    let integer = |value: u32| Immediate::Integer(value.into());
    let (suffix, immediate) = match cmode {
        0..=7 => (".i32", integer(imm8 << ((cmode / 2) * 8))),
        8..=11 => (".i16", integer(imm8 << (((cmode - 8) / 2) * 8))),
        12 => (".i32", integer(imm8 << 8 | 0xff)),
        13 => (".i32", integer(imm8 << 16 | 0xffff)),
        14 if op == 0 => (".i8", integer(imm8)),
        14 => {
            let mask = (0..8).fold(0, |mask, index| {
                mask | (0xff * u64::from(imm8 >> index & 1)) << (index * 8)
            });
            (".i64", Immediate::Integer(mask))
        }
        _ => {
            // The inverted exponent bit is followed by five copies of the input bit.
            let exponent_bit = imm8 >> 6 & 1;
            let exponent = ((exponent_bit ^ 1) << 7) | (exponent_bit * 0x7c) | (imm8 >> 4 & 3);
            let bits = ((imm8 & 0x80) << 24) | (exponent << 23) | ((imm8 & 15) << 19);
            (".f32", Immediate::Float(f32::from_bits(bits)))
        }
    };
    Ok(ImmediateOperation {
        mnemonic,
        suffix,
        destination: VectorRegister::new(destination, quad)?,
        source: None,
        immediate: Some(immediate),
    })
}

fn decode_shift(
    opcode: u32,
    unsigned: u32,
    imm7: u32,
    destination: u32,
    source: u32,
    selector: bool,
) -> Option<Result<ImmediateOperation, &'static str>> {
    let size = (imm7.ilog2() - 3) as usize;
    let bits = 8 << size;
    let right = bits * 2 - imm7;
    let left = imm7 - bits;
    let signed = [".s8", ".s16", ".s32", ".s64"];
    let unsigned_types = [".u8", ".u16", ".u32", ".u64"];
    let integer = [".i8", ".i16", ".i32", ".i64"];
    let widths = [".8", ".16", ".32", ".64"];
    let types = if unsigned == 0 {
        signed
    } else {
        unsigned_types
    };
    let (mnemonic, suffix, qd, qm, amount) = match (opcode, unsigned, selector) {
        (0..=3, _, q) => (
            ["vshr", "vsra", "vrshr", "vrsra"][opcode as usize],
            types[size],
            q,
            q,
            Some(right),
        ),
        (4, 1, q) => ("vsri", widths[size], q, q, Some(right)),
        (5, 0, q) => ("vshl", integer[size], q, q, Some(left)),
        (5, 1, q) => ("vsli", widths[size], q, q, Some(left)),
        (6, 1, q) => ("vqshlu", signed[size], q, q, Some(left)),
        (7, _, q) => ("vqshl", types[size], q, q, Some(left)),
        (8 | 9, _, round) if size < 3 => {
            let (names, suffix) = match (opcode, unsigned) {
                (8, 0) => (["vshrn", "vrshrn"], integer[size + 1]),
                (8, 1) => (["vqshrun", "vqrshrun"], signed[size + 1]),
                _ => (["vqshrn", "vqrshrn"], types[size + 1]),
            };
            (names[usize::from(round)], suffix, false, true, Some(right))
        }
        (10, _, false) if size < 3 => {
            if left == 0 {
                ("vmovl", types[size], true, false, None)
            } else {
                ("vshll", types[size], true, false, Some(left))
            }
        }
        (12..=15, _, q) if size == 2 => {
            if opcode < 14 && right > 16 {
                return Some(Err("invalid Advanced SIMD FP16 fraction width"));
            }
            let suffixes = [
                [".f16.s16", ".f16.u16"],
                [".s16.f16", ".u16.f16"],
                [".f32.s32", ".f32.u32"],
                [".s32.f32", ".u32.f32"],
            ];
            (
                "vcvt",
                suffixes[(opcode - 12) as usize][unsigned as usize],
                q,
                q,
                Some(right),
            )
        }
        _ => return None,
    };
    Some((|| {
        Ok(ImmediateOperation {
            mnemonic,
            suffix,
            destination: VectorRegister::new(destination, qd)?,
            source: Some(VectorRegister::new(source, qm)?),
            immediate: amount.map(Immediate::Count),
        })
    })())
}
