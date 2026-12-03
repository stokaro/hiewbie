//! SVE index generation and transfers between vectors and scalar values.

use super::sign_extend;

const ELEMENTS: [char; 5] = ['b', 'h', 's', 'd', 'q'];

enum Destination {
    GeneralRegister,
    SimdScalar,
    ScalableVector,
}

pub(super) fn decode(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    let destination = word & 31;
    let source = (word >> 5) & 31;
    let size = ((word >> 22) & 3) as usize;
    let element = ELEMENTS[size];
    if word & 0xff20_f000 == 0x0420_4000 {
        return Some(Ok(text(render, || {
            let step = (word >> 16) & 31;
            let start = index_operand(source, size, word & (1 << 10) != 0);
            let step = index_operand(step, size, word & (1 << 11) != 0);
            format!("index z{destination}.{element}, {start}, {step}")
        })));
    }
    if word & 0xff20_fc00 == 0x0520_2000 {
        let tsz = (word >> 16) & 31;
        if tsz == 0 {
            return Some(Err("reserved SVE DUP element width"));
        }
        return Some(Ok(text(render, || {
            // The first set bit of tsz encodes the width. Higher bits
            // together with imm2 encode the index within the source.
            let size = tsz.trailing_zeros();
            let index = (((word >> 22) & 3) << 5 | tsz) >> (size + 1);
            let element = ELEMENTS[size as usize];
            if index == 0 {
                format!("mov z{destination}.{element}, {element}{source}")
            } else {
                format!("mov z{destination}.{element}, z{source}.{element}[{index}]")
            }
        })));
    }
    if word & 0xff30_0000 == 0x0510_0000 || word & 0xff38_c000 == 0x2538_c000 {
        return Some(immediate_move(word, render, element));
    }
    let governor = (word >> 10) & 7;
    let value = match word & 0xff3f_fc00 {
        0x0520_3800 => text(render, || {
            let source = gpr(source, size, true);
            format!("mov z{destination}.{element}, {source}")
        }),
        0x0524_3800 => text(render, || {
            let source = gpr(source, size, false);
            format!("insr z{destination}.{element}, {source}")
        }),
        0x0534_3800 => text(render, || {
            format!("insr z{destination}.{element}, {element}{source}")
        }),
        _ => match word & 0xff3f_e000 {
            0x0520_8000 => text(render, || {
                format!("mov z{destination}.{element}, p{governor}/m, {element}{source}")
            }),
            0x0528_a000 => text(render, || {
                let source = gpr(source, size, true);
                format!("mov z{destination}.{element}, p{governor}/m, {source}")
            }),
            _ => return extract_last(word, render, size).map(Ok),
        },
    };
    Some(Ok(value))
}

fn extract_last(word: u32, render: bool, size: usize) -> Option<String> {
    let (conditional, kind) = match word & 0xff3e_e000 {
        0x0520_a000 => (false, Destination::GeneralRegister),
        0x0522_8000 => (false, Destination::SimdScalar),
        0x0528_8000 => (true, Destination::ScalableVector),
        0x052a_8000 => (true, Destination::SimdScalar),
        0x0530_a000 => (true, Destination::GeneralRegister),
        _ => return None,
    };
    Some(text(render, || {
        let source = (word >> 5) & 31;
        let destination = word & 31;
        let element = ELEMENTS[size];
        let predicate = (word >> 10) & 7;
        let end = if word & (1 << 16) == 0 { 'a' } else { 'b' };
        let destination = match kind {
            Destination::GeneralRegister => gpr(destination, size, false),
            Destination::SimdScalar => format!("{element}{destination}"),
            Destination::ScalableVector => format!("z{destination}.{element}"),
        };
        if conditional {
            format!("clast{end} {destination}, p{predicate}, {destination}, z{source}.{element}")
        } else {
            format!("last{end} {destination}, p{predicate}, z{source}.{element}")
        }
    }))
}

fn immediate_move(word: u32, render: bool, element: char) -> Result<String, &'static str> {
    let predicated = word >> 24 == 0x05;
    let selector = if predicated {
        (word >> 13) & 7
    } else {
        (word >> 16) & 7
    };
    let (floating, qualifier) = match (predicated, selector) {
        (true, 0..=1) => (false, Some('z')),
        (true, 2..=3) => (false, Some('m')),
        (true, 6) => (true, Some('m')),
        (false, 0) => (false, None),
        (false, 1) if word & (1 << 13) == 0 => (true, None),
        _ => return Err("reserved SVE immediate move selector"),
    };
    let shifted = word & (1 << 13) != 0;
    if element == 'b' && (floating || shifted) {
        return Err("reserved SVE immediate move element width");
    }
    Ok(text(render, || {
        let destination = word & 31;
        let predicate = (word >> 16) & 15;
        let governor = qualifier
            .map(|qualifier| format!("p{predicate}/{qualifier}, "))
            .unwrap_or_default();
        let encoded = (word >> 5) & 255;
        if floating {
            let exponent = sign_extend(encoded >> 4 & 7, 3) as i32 + 1;
            let mantissa = f64::from(16 + (encoded & 15)) / 16.0;
            let sign = if encoded & 128 == 0 { 1.0 } else { -1.0 };
            let value = sign * mantissa * 2.0_f64.powi(exponent);
            format!("fmov z{destination}.{element}, {governor}#{value:.8}")
        } else {
            let mut value = sign_extend(encoded, 8);
            if shifted && value == 0 {
                return format!("mov z{destination}.{element}, {governor}#0, lsl #8");
            }
            if shifted {
                value *= 256;
            }
            format!("mov z{destination}.{element}, {governor}#{value}")
        }
    }))
}

fn index_operand(encoded: u32, size: usize, register: bool) -> String {
    if register {
        gpr(encoded, size, false)
    } else {
        format!("#{}", sign_extend(encoded, 5))
    }
}

fn gpr(register: u32, size: usize, stack_register: bool) -> String {
    let wide = size == 3;
    if register == 31 {
        return match (wide, stack_register) {
            (true, true) => "sp",
            (false, true) => "wsp",
            (true, false) => "xzr",
            (false, false) => "wzr",
        }
        .into();
    }
    let bank = if wide { 'x' } else { 'w' };
    format!("{bank}{register}")
}

fn text(render: bool, format: impl FnOnce() -> String) -> String {
    render.then(format).unwrap_or_default()
}
