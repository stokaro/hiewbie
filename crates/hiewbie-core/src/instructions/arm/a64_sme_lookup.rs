//! A64 lookup and transfer instructions for the SME2 ZT0 register.

use std::fmt::Write;

use super::{a64_stack_or_register, a64_sve_memory::vector_list};

pub(super) fn decode(word: u32, render_text: bool) -> Option<String> {
    if word & 0xffdf_fc1f == 0xe11f_8000 {
        return Some(render(render_text, || {
            let mnemonic = if word & (1 << 21) == 0 { "ldr" } else { "str" };
            let base = a64_stack_or_register((word >> 5) & 31);
            format!("{mnemonic} zt0, [{base}]")
        }));
    }
    if word & 0xffff_cfe0 == 0xc04f_03e0 {
        return Some(render(render_text, || {
            let vector = word & 31;
            match (word >> 12) & 3 {
                0 => format!("movt zt0, z{vector}"),
                index => format!("movt zt0[{index}, mul vl], z{vector}"),
            }
        }));
    }
    if word & 0xfffd_8fe0 == 0xc04c_03e0 {
        return Some(render(render_text, || {
            let register = match word & 31 {
                31 => "xzr".into(),
                index => format!("x{index}"),
            };
            let byte_offset = ((word >> 12) & 7) * 8;
            if word & (1 << 17) == 0 {
                format!("movt {register}, zt0[{byte_offset}]")
            } else {
                format!("movt zt0[{byte_offset}], {register}")
            }
        }));
    }
    if word == 0xc048_0001 {
        return Some(render(render_text, || "zero {zt0}".into()));
    }
    lookup(word, render_text)
}

fn lookup(word: u32, render_text: bool) -> Option<String> {
    if word & 0x0c00 != 0 {
        return None;
    }
    let (mnemonic, high_index_mask) = match word >> 16 {
        0xc08c..=0xc08f | 0xc09c..=0xc09f | 0xc0cc..=0xc0cf => ("luti2", 3),
        0xc08a..=0xc08b | 0xc09a..=0xc09b | 0xc0ca..=0xc0cb => ("luti4", 1),
        _ => return None,
    };
    let size = (word >> 12) & 3;
    let element = match size {
        0 => 'b',
        1 => 'h',
        2 => 's',
        _ => return None,
    };
    let destination = word & 31;
    let source = (word >> 5) & 31;
    let high_index = (word >> 16) & high_index_mask;
    let low_index = (word >> 14) & 3;
    if word & (1 << 22) != 0 {
        let index = high_index * 4 + low_index;
        return Some(render(render_text, || {
            format!("{mnemonic} z{destination}.{element}, zt0, z{source}[{index}]")
        }));
    }

    let strided = word & (1 << 20) != 0;
    let (count, index) = match low_index {
        1 | 3 => (2, Some(high_index * 2 + low_index / 2)),
        2 if mnemonic == "luti2" || size != 0 => (4, Some(high_index)),
        // LUTv2 uses an aligned source pair in place of a vector segment.
        0 if mnemonic == "luti4" && high_index == 1 && size == 0 && source & 1 == 0 => (4, None),
        _ => return None,
    };
    let stride = if strided { 16 / count } else { 1 };
    // Groups do not cross a bank of sixteen registers in the strided forms.
    let alignment_mask = if strided { 16 - stride } else { count - 1 };
    if destination & alignment_mask != 0 || (strided && size == 2) {
        return None;
    }
    Some(render(render_text, || {
        let list = if strided {
            let mut list = format!("z{destination}.{element}");
            for member in 1..count {
                let register = destination + member * stride;
                let _ = write!(list, ", z{register}.{element}");
            }
            list
        } else {
            vector_list(destination, count as usize, element)
        };
        match index {
            Some(index) => format!("{mnemonic} {{{list}}}, zt0, z{source}[{index}]"),
            None => format!("{mnemonic} {{{list}}}, zt0, {{z{source}, z{}}}", source + 1),
        }
    }))
}

fn render(render_text: bool, format: impl FnOnce() -> String) -> String {
    render_text.then(format).unwrap_or_default()
}
