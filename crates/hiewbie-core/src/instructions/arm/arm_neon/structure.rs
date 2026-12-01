use std::fmt::Write;

use yaxpeax_arm::armv7::ConditionCode;

use super::super::{TextBuffer, armv6_media::REGISTERS};

#[derive(Clone, Copy)]
enum Lane {
    WholeRegister,
    Index(u8),
    Replicate,
}

struct Layout {
    structures: u8,
    count: u8,
    stride: u8,
    element_bits: u8,
    alignment_bits: u16,
    lane: Lane,
}

pub(in crate::instructions::arm) struct StructureTransfer {
    load: bool,
    layout: Layout,
    first: u8,
    base: usize,
    update: usize,
}

impl StructureTransfer {
    pub(super) fn render(&self, condition: ConditionCode) -> String {
        let Layout {
            structures,
            count,
            stride,
            element_bits,
            alignment_bits,
            lane,
        } = self.layout;
        let operation = if self.load { "vld" } else { "vst" };
        let mut text = TextBuffer::new();
        let _ = write!(text, "{operation}{structures}{condition}.{element_bits} {{");
        for index in 0..count {
            if index != 0 {
                text.append(", ");
            }
            let _ = write!(text, "d{}", self.first + index * stride);
            match lane {
                Lane::WholeRegister => {}
                Lane::Index(index) => {
                    let _ = write!(text, "[{index}]");
                }
                Lane::Replicate => text.append("[]"),
            }
        }
        let _ = write!(text, "}}, [{}", REGISTERS[self.base]);
        if alignment_bits != 0 {
            let _ = write!(text, ":{alignment_bits}");
        }
        text.append("]");
        match self.update {
            15 => {}
            13 => text.append("!"),
            register => {
                let _ = write!(text, ", {}", REGISTERS[register]);
            }
        }
        text.finish()
    }
}

pub(super) fn decode(word: u32) -> Option<Result<StructureTransfer, &'static str>> {
    let load = word & 0x0020_0000 != 0;
    let single = word & 0x0080_0000 != 0;
    let operation = (word >> 8 & 15) as u8;
    let fields = (word >> 4 & 15) as u8;
    let layout = if !single {
        multiple(operation, fields)?
    } else if operation < 12 {
        one_lane(operation, fields)
    } else if load {
        replicate(operation, fields)
    } else {
        return None;
    };
    let first = ((word >> 12 & 15) | (word >> 18 & 16)) as u8;
    let base = (word >> 16 & 15) as usize;
    let update = (word & 15) as usize;
    Some(layout.and_then(|layout| {
        if base == 15 {
            return Err("unpredictable Advanced SIMD transfer with PC base");
        }
        if first + (layout.count - 1) * layout.stride > 31 {
            return Err("unpredictable Advanced SIMD register list past D31");
        }
        Ok(StructureTransfer {
            load,
            layout,
            first,
            base,
            update,
        })
    }))
}

fn multiple(operation: u8, fields: u8) -> Option<Result<Layout, &'static str>> {
    // The four-register VLD2/VST2 form encodes two adjacent pairs.
    let (structures, count, stride, max_align) = match operation {
        0 => (4, 4, 1, 3),
        1 => (4, 4, 2, 3),
        2 => (1, 4, 1, 3),
        3 => (2, 4, 1, 3),
        4 => (3, 3, 1, 1),
        5 => (3, 3, 2, 1),
        6 => (1, 3, 1, 1),
        7 => (1, 1, 1, 1),
        8 => (2, 2, 1, 2),
        9 => (2, 2, 2, 2),
        10 => (1, 2, 1, 2),
        _ => return None,
    };
    let size = fields >> 2;
    if size == 3 && structures != 1 {
        return Some(Err("invalid Advanced SIMD interleaved element size"));
    }
    let align = fields & 3;
    if align > max_align {
        return Some(Err("invalid Advanced SIMD transfer alignment"));
    }
    Some(Ok(Layout {
        structures,
        count,
        stride,
        element_bits: 8 << size,
        alignment_bits: [0, 64, 128, 256][usize::from(align)],
        lane: Lane::WholeRegister,
    }))
}

fn one_lane(operation: u8, fields: u8) -> Result<Layout, &'static str> {
    let structures = (operation & 3) + 1;
    let size = operation >> 2;
    let element_bits = 8 << size;
    let stride = 1 + u8::from(size != 0 && fields & (1 << size) != 0);
    if structures == 1 && stride != 1 {
        return Err("invalid Advanced SIMD single-register lane encoding");
    }
    let align = fields & if size == 2 { 3 } else { 1 };
    let alignment_bits = match (structures, size, align) {
        (_, _, 0) => 0,
        (1, 1, 1) => 16,
        (1, 2, 3) => 32,
        (2, _, 1) => 2 * u16::from(element_bits),
        (4, 0 | 1, 1) => 4 * u16::from(element_bits),
        (4, 2, 1) => 64,
        (4, 2, 2) => 128,
        _ => return Err("invalid Advanced SIMD lane alignment"),
    };
    Ok(Layout {
        structures,
        count: structures,
        stride,
        element_bits,
        alignment_bits,
        lane: Lane::Index(fields >> (size + 1)),
    })
}

fn replicate(operation: u8, fields: u8) -> Result<Layout, &'static str> {
    let structures = (operation & 3) + 1;
    let size = fields >> 2;
    let aligned = fields & 1 != 0;
    let doubled = fields & 2 != 0;
    let element_bits = 8 << size.min(2);
    let alignment_bits = match (structures, size, aligned) {
        (4, 3, true) => 128,
        (_, 3, _) | (1, 0, true) | (3, _, true) => {
            return Err("invalid Advanced SIMD replicate size or alignment");
        }
        (_, _, false) => 0,
        (4, 2, true) => 64,
        (_, _, true) => u16::from(structures) * u16::from(element_bits),
    };
    Ok(Layout {
        structures,
        count: structures + u8::from(structures == 1 && doubled),
        stride: 1 + u8::from(structures != 1 && doubled),
        element_bits,
        alignment_bits,
        lane: Lane::Replicate,
    })
}
