//! Armv8-A Advanced SIMD in the second coprocessor space: complex numbers,
//! dot products, widening multiply-accumulate and matrix multiplication.
//! See Arm DDI 0597, "Advanced SIMD three registers of the same length
//! extension" and "Advanced SIMD two registers and a scalar extension".

use std::fmt::Write;

use super::super::TextBuffer;

#[derive(Clone, Copy)]
enum Register {
    Single(u32),
    Double(u32),
    Quad(u32),
}

pub(in crate::instructions::arm) struct ExtensionOperation {
    mnemonic: &'static str,
    suffix: &'static str,
    operands: [Register; 3],
    lane: Option<u32>,
    rotation: Option<u32>,
}

/// The register form of the operands.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Shape {
    /// All three registers have the size that the Q bit selects.
    Same,
    /// Q registers only.
    Quad,
    /// The sources are half as wide as the destination.
    Widening,
    /// Q registers, where the Q bit selects the bottom or top elements.
    Halves,
}

impl ExtensionOperation {
    pub(super) fn render(&self) -> String {
        let mut text = TextBuffer::new();
        let _ = write!(text, "{}{}", self.mnemonic, self.suffix);
        for (index, register) in self.operands.iter().enumerate() {
            text.append(if index == 0 { " " } else { ", " });
            let _ = match register {
                Register::Single(number) => write!(text, "s{number}"),
                Register::Double(number) => write!(text, "d{number}"),
                Register::Quad(number) => write!(text, "q{number}"),
            };
        }
        if let Some(lane) = self.lane {
            let _ = write!(text, "[{lane}]");
        }
        if let Some(rotation) = self.rotation {
            let _ = write!(text, ", #{rotation}");
        }
        text.finish()
    }
}

pub(super) fn decode(word: u32) -> Option<Result<ExtensionOperation, &'static str>> {
    // Bits 11 and 9 are fixed. Coprocessors 10 and 11 hold other classes.
    if word >> 28 != 15 || word & 0x0a00 != 0x0800 {
        return None;
    }
    match word >> 24 & 15 {
        12 | 13 => three_registers(word),
        14 => by_element(word),
        _ => None,
    }
}

fn three_registers(word: u32) -> Option<Result<ExtensionOperation, &'static str>> {
    let quad = word & 0x40 != 0;
    let float = if word & 0x0010_0000 != 0 {
        ".f32"
    } else {
        ".f16"
    };
    let (mnemonic, suffix, shape, rotation) = match word & 0x0000_0510 {
        0x000 if word & 0x00a0_0000 == 0x0080_0000 => (
            "vcadd",
            float,
            Shape::Same,
            Some(if word & 0x0100_0000 != 0 { 270 } else { 90 }),
        ),
        0x000 if word & 0x0020_0000 != 0 => {
            ("vcmla", float, Shape::Same, Some((word >> 23 & 3) * 90))
        }
        selector => {
            let (mnemonic, suffix, shape) = match (word & 0x01b0_0000, selector) {
                (0x0020_0000, 0x010) => ("vfmal", ".f16", Shape::Widening),
                (0x00a0_0000, 0x010) => ("vfmsl", ".f16", Shape::Widening),
                (0x0030_0000, 0x010) => {
                    (if quad { "vfmat" } else { "vfmab" }, ".bf16", Shape::Halves)
                }
                (0, 0x400) if quad => ("vmmla", ".bf16", Shape::Quad),
                (0x0020_0000, 0x400) if quad => ("vsmmla", ".s8", Shape::Quad),
                (0x0020_0000, 0x410) if quad => ("vummla", ".u8", Shape::Quad),
                (0x00a0_0000, 0x400) if quad => ("vusmmla", ".s8", Shape::Quad),
                (0, 0x500) => ("vdot", ".bf16", Shape::Same),
                (0x0020_0000, 0x500) => ("vsdot", ".s8", Shape::Same),
                (0x0020_0000, 0x510) => ("vudot", ".u8", Shape::Same),
                (0x00a0_0000, 0x500) => ("vusdot", ".s8", Shape::Same),
                _ => return None,
            };
            (mnemonic, suffix, shape, None)
        }
    };
    Some(registers(word, shape).map(|operands| ExtensionOperation {
        mnemonic,
        suffix,
        operands,
        lane: None,
        rotation,
    }))
}

fn by_element(word: u32) -> Option<Result<ExtensionOperation, &'static str>> {
    let quad = word & 0x40 != 0;
    let selector = word & 0x0000_0510;
    let low = word & 15;
    let extension = word >> 5 & 1;
    let (mnemonic, suffix, shape, rotation) = match (word & 0x00b0_0000, selector) {
        (group, 0x000) => (
            "vcmla",
            if group & 0x0080_0000 != 0 {
                ".f32"
            } else {
                ".f16"
            },
            Shape::Same,
            Some((word >> 20 & 3) * 90),
        ),
        (0, 0x010) => ("vfmal", ".f16", Shape::Widening, None),
        (0x0010_0000, 0x010) => ("vfmsl", ".f16", Shape::Widening, None),
        (0x0030_0000, 0x010) => (
            if quad { "vfmat" } else { "vfmab" },
            ".bf16",
            Shape::Halves,
            None,
        ),
        (0, 0x500) => ("vdot", ".bf16", Shape::Same, None),
        (0x0020_0000, 0x500) => ("vsdot", ".s8", Shape::Same, None),
        (0x0020_0000, 0x510) => ("vudot", ".u8", Shape::Same, None),
        (0x0080_0000, 0x500) => ("vusdot", ".s8", Shape::Same, None),
        (0x0080_0000, 0x510) => ("vsudot", ".u8", Shape::Same, None),
        _ => return None,
    };
    let (element, lane) = match shape {
        Shape::Widening if !quad => (Register::Single((low & 7) << 1 | extension), low >> 3),
        Shape::Widening | Shape::Halves => (Register::Double(low & 7), extension << 1 | low >> 3),
        _ if suffix == ".f32" => (Register::Double(extension << 4 | low), 0),
        _ => (Register::Double(low), extension),
    };
    // The element replaces the third register, so its Q rules do not apply.
    Some(
        registers(word & !0x2f, shape).map(|[destination, first, _]| ExtensionOperation {
            mnemonic,
            suffix,
            operands: [destination, first, element],
            lane: Some(lane),
            rotation,
        }),
    )
}

fn registers(word: u32, shape: Shape) -> Result<[Register; 3], &'static str> {
    let quad = word & 0x40 != 0;
    let double = super::encoded_registers(word);
    let wide = |number: u32| {
        if number & 1 != 0 {
            return Err("invalid Advanced SIMD Q register encoding");
        }
        Ok(Register::Quad(number >> 1))
    };
    let single =
        |field: u32, bit: u32| Register::Single((word >> field & 15) << 1 | word >> bit & 1);
    Ok(match (shape, quad) {
        (Shape::Same, false) => double.map(Register::Double),
        (Shape::Widening, false) => [Register::Double(double[0]), single(16, 7), single(0, 5)],
        (Shape::Widening, true) => [
            wide(double[0])?,
            Register::Double(double[1]),
            Register::Double(double[2]),
        ],
        _ => [wide(double[0])?, wide(double[1])?, wide(double[2])?],
    })
}
