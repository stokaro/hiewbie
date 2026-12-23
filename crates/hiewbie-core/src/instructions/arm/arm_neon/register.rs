//! Core-register moves in the A32/T32 Advanced SIMD and VFP encoding spaces.

use std::fmt::{self, Write};

use yaxpeax_arm::armv7::ConditionCode;

use super::super::{ArmRevision, TextBuffer, armv6_media::REGISTERS, condition_from_bits};
use super::VectorRegister;

pub(in crate::instructions::arm) struct RegisterTransfer {
    arm_condition: Option<ConditionCode>,
    operation: Operation,
}

enum Operation {
    Move {
        core: &'static str,
        operand: ExtensionOperand,
        suffix: &'static str,
        to_core: bool,
    },
    Duplicate {
        vector: VectorRegister,
        bits: u32,
        core: &'static str,
    },
    Pair {
        first: &'static str,
        second: &'static str,
        number: u32,
        double: bool,
        to_core: bool,
    },
    Control {
        core: &'static str,
        register: &'static str,
        to_core: bool,
    },
}

enum ExtensionOperand {
    Single(u32),
    Lane { register: u32, index: u32 },
}

impl fmt::Display for ExtensionOperand {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Single(number) => write!(out, "s{number}"),
            Self::Lane { register, index } => write!(out, "d{register}[{index}]"),
        }
    }
}

impl RegisterTransfer {
    pub(super) fn allowed_in_thumb_it(&self) -> bool {
        !matches!(self.operation, Operation::Move { suffix: ".f16", .. })
    }

    pub(super) fn since(&self) -> ArmRevision {
        match self.operation {
            Operation::Move { suffix: ".f16", .. }
            | Operation::Control {
                register: "mvfr2", ..
            } => ArmRevision::V8,
            // VFPv2 has 16 doubleword registers and moves words only.
            Operation::Move {
                operand: ExtensionOperand::Single(_),
                ..
            }
            | Operation::Move {
                operand: ExtensionOperand::Lane { register: ..16, .. },
                suffix: ".32",
                ..
            }
            | Operation::Pair { double: false, .. }
            | Operation::Pair { number: ..16, .. } => ArmRevision::V5TE,
            Operation::Control {
                register: "mvfr0" | "mvfr1",
                ..
            } => ArmRevision::V6,
            Operation::Control { .. } => ArmRevision::V5TE,
            Operation::Move { .. } | Operation::Pair { .. } | Operation::Duplicate { .. } => {
                ArmRevision::V7
            }
        }
    }

    pub(super) fn render(&self, thumb_condition: ConditionCode) -> String {
        let condition = self.arm_condition.unwrap_or(thumb_condition);
        match &self.operation {
            Operation::Move {
                core,
                operand,
                suffix,
                to_core,
            } => {
                if *to_core {
                    format!("vmov{condition}{suffix} {core}, {operand}")
                } else {
                    format!("vmov{condition}{suffix} {operand}, {core}")
                }
            }
            Operation::Duplicate { vector, bits, core } => {
                format!("vdup{condition}.{bits} {vector}, {core}")
            }
            Operation::Pair {
                first,
                second,
                number,
                double,
                to_core,
            } => {
                let mut text = TextBuffer::new();
                let _ = write!(text, "vmov{condition} ");
                if *to_core {
                    let _ = write!(text, "{first}, {second}, ");
                }
                if *double {
                    let _ = write!(text, "d{number}");
                } else {
                    let _ = write!(text, "s{number}, s{}", number + 1);
                }
                if !to_core {
                    let _ = write!(text, ", {first}, {second}");
                }
                text.finish()
            }
            Operation::Control {
                core,
                register,
                to_core,
            } => {
                if *to_core {
                    format!("vmrs{condition} {core}, {register}")
                } else {
                    format!("vmsr{condition} {register}, {core}")
                }
            }
        }
    }
}

pub(super) fn decode(word: u32, thumb: bool) -> Option<Result<RegisterTransfer, &'static str>> {
    let condition = (word >> 28) as u8;
    if condition == 15 || (thumb && condition != 14) {
        return None;
    }
    let arm_condition = (!thumb).then(|| condition_from_bits(condition));
    let to_core = word & 0x0010_0000 != 0;
    let rt = (word >> 12 & 15) as usize;
    let operation = match word & 0x0fe0_0f7f {
        0x0e00_0910 if condition != 14 => {
            Err("conditional A32 half-precision VMOV is unpredictable")
        }
        0x0e00_0910 => scalar(word, rt, to_core, ".f16"),
        0x0e00_0a10 => scalar(word, rt, to_core, ""),
        _ if word & 0x0f00_0f1f == 0x0e00_0b10 => lane_or_duplicate(word, rt, to_core),
        _ if word & 0x0fe0_0ed0 == 0x0c40_0a10 => pair(word, rt, to_core),
        _ if word & 0x0fe0_0fff == 0x0ee0_0a10 => control(word, rt, to_core)?,
        _ => return None,
    };
    Some(operation.map(|operation| RegisterTransfer {
        arm_condition,
        operation,
    }))
}

fn core_register(number: usize) -> Result<&'static str, &'static str> {
    REGISTERS
        .get(number)
        .copied()
        .ok_or("PC is unpredictable in an Advanced SIMD or VFP register transfer")
}

fn scalar(
    word: u32,
    rt: usize,
    to_core: bool,
    suffix: &'static str,
) -> Result<Operation, &'static str> {
    let number = ((word >> 16 & 15) << 1) | (word >> 7 & 1);
    Ok(Operation::Move {
        core: core_register(rt)?,
        operand: ExtensionOperand::Single(number),
        suffix,
        to_core,
    })
}

fn lane_or_duplicate(word: u32, rt: usize, to_core: bool) -> Result<Operation, &'static str> {
    let number = (word >> 16 & 15) | (word >> 3 & 16);
    let core = core_register(rt)?;
    let upper_bit = word >> 23 & 1;
    if !to_core && upper_bit != 0 {
        if word & 0x40 != 0 {
            return Err("unallocated Advanced SIMD duplicate opcode");
        }
        let size = (word >> 21 & 2) | (word >> 5 & 1);
        if size == 3 {
            return Err("reserved Advanced SIMD duplicate size");
        }
        return Ok(Operation::Duplicate {
            vector: VectorRegister::new(number, word & (1 << 21) != 0)?,
            bits: 32 >> size,
            core,
        });
    }

    let selector = (word >> 19 & 12) | (word >> 5 & 3);
    let (width, index) = match selector {
        8..=15 => (8, selector & 7),
        1 | 3 | 5 | 7 => (16, selector >> 1),
        0 | 4 if upper_bit == 0 => (32, selector >> 2),
        _ => return Err("reserved Advanced SIMD scalar move selector"),
    };
    let suffix = match (to_core, width, upper_bit) {
        (true, 8, 0) => ".s8",
        (true, 8, _) => ".u8",
        (true, 16, 0) => ".s16",
        (true, 16, _) => ".u16",
        (_, 32, _) => ".32",
        (_, 8, _) => ".8",
        _ => ".16",
    };
    Ok(Operation::Move {
        core,
        operand: ExtensionOperand::Lane {
            register: number,
            index,
        },
        suffix,
        to_core,
    })
}

fn pair(word: u32, rt: usize, to_core: bool) -> Result<Operation, &'static str> {
    let rt2 = (word >> 16 & 15) as usize;
    let first = core_register(rt)?;
    let second = core_register(rt2)?;
    if to_core && rt == rt2 {
        return Err("repeated core destination is unpredictable in pair VMOV");
    }
    let double = word & 0x100 != 0;
    let low = word & 15;
    let high = word >> 5 & 1;
    let number = if double {
        (high << 4) | low
    } else {
        (low << 1) | high
    };
    if !double && number == 31 {
        return Err("single-precision VMOV pair exceeds S31");
    }
    Ok(Operation::Pair {
        first,
        second,
        number,
        double,
        to_core,
    })
}

fn control(word: u32, rt: usize, to_core: bool) -> Option<Result<Operation, &'static str>> {
    let register = match (word >> 16 & 15, to_core) {
        (0, true) => "fpsid",
        (1, _) => "fpscr",
        (5, true) => "mvfr2",
        (6, true) => "mvfr1",
        (7, true) => "mvfr0",
        (8, _) => "fpexc",
        (9, _) => "fpinst",
        (10, _) => "fpinst2",
        _ => return None,
    };
    let core = if to_core && rt == 15 && register == "fpscr" {
        Ok("apsr_nzcv")
    } else {
        core_register(rt)
    };
    Some(core.map(|core| Operation::Control {
        core,
        register,
        to_core,
    }))
}
