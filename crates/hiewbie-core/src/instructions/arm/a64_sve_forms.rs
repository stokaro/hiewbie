//! SVE and SVE2 forms with regular operands, from one table of encodings.
//! Encodings and operands are from Arm DDI 0602.

use super::a64_extensions::scalar;
use super::a64_sve_memory::{
    immediate_address, register_address, scalar_base, signed_index, vector_list,
};

const ELEMENTS: [char; 4] = ['b', 'h', 's', 'd'];

/// The element sizes that a form has, by the value of bits 23 and 22.
const ALL: u8 = 0b1111;
const HSD: u8 = 0b1110;
const SD: u8 = 0b1100;
const S: u8 = 0b0100;
const D: u8 = 0b1000;

/// How the operands of a form are written. `T` is the element size.
#[derive(Clone, Copy)]
enum Operands {
    /// `zd.T, pg/m, zn.T`
    Unary,
    /// `zdn.T, pg/m, zdn.T, zm.T`
    Binary,
    /// `zd.T, zn.T, zm.T`
    Vectors,
    /// `zd.T, { zn.T }, zm.T`
    Table,
    /// `zda.T, pg/m, zn.half(T)`
    Accumulate,
    /// `vd.arrangement, pg, zn.T`
    Quadwords,
}

/// Encoding without the size, mnemonic, sizes and operands. The fixed bits
/// follow from the operands.
type Form = (u32, &'static str, u8, Operands);

const FORMS: &[Form] = {
    use Operands::{Accumulate, Binary, Quadwords, Table, Unary, Vectors};
    &[
        (0x0410_a000, "sxtb", HSD, Unary),
        (0x0411_a000, "uxtb", HSD, Unary),
        (0x0412_a000, "sxth", SD, Unary),
        (0x0413_a000, "uxth", SD, Unary),
        (0x0414_a000, "sxtw", D, Unary),
        (0x0415_a000, "uxtw", D, Unary),
        (0x0416_a000, "abs", ALL, Unary),
        (0x0417_a000, "neg", ALL, Unary),
        (0x0418_a000, "cls", ALL, Unary),
        (0x0419_a000, "clz", ALL, Unary),
        (0x041a_a000, "cnt", ALL, Unary),
        (0x041b_a000, "cnot", ALL, Unary),
        (0x041e_a000, "not", ALL, Unary),
        (0x4400_a000, "urecpe", S, Unary),
        (0x4401_a000, "ursqrte", S, Unary),
        (0x4408_a000, "sqabs", ALL, Unary),
        (0x4409_a000, "sqneg", ALL, Unary),
        (0x0404_0000, "addpt", D, Binary),
        (0x0405_0000, "subpt", D, Binary),
        (0x4402_8000, "srshl", ALL, Binary),
        (0x4403_8000, "urshl", ALL, Binary),
        (0x4406_8000, "srshlr", ALL, Binary),
        (0x4407_8000, "urshlr", ALL, Binary),
        (0x4408_8000, "sqshl", ALL, Binary),
        (0x4409_8000, "uqshl", ALL, Binary),
        (0x440a_8000, "sqrshl", ALL, Binary),
        (0x440b_8000, "uqrshl", ALL, Binary),
        (0x440c_8000, "sqshlr", ALL, Binary),
        (0x440d_8000, "uqshlr", ALL, Binary),
        (0x440e_8000, "sqrshlr", ALL, Binary),
        (0x440f_8000, "uqrshlr", ALL, Binary),
        (0x4410_8000, "shadd", ALL, Binary),
        (0x4411_8000, "uhadd", ALL, Binary),
        (0x4412_8000, "shsub", ALL, Binary),
        (0x4413_8000, "uhsub", ALL, Binary),
        (0x4414_8000, "srhadd", ALL, Binary),
        (0x4415_8000, "urhadd", ALL, Binary),
        (0x4416_8000, "shsubr", ALL, Binary),
        (0x4417_8000, "uhsubr", ALL, Binary),
        (0x4418_8000, "sqadd", ALL, Binary),
        (0x4419_8000, "uqadd", ALL, Binary),
        (0x441a_8000, "sqsub", ALL, Binary),
        (0x441b_8000, "uqsub", ALL, Binary),
        (0x441c_8000, "suqadd", ALL, Binary),
        (0x441d_8000, "usqadd", ALL, Binary),
        (0x441e_8000, "sqsubr", ALL, Binary),
        (0x441f_8000, "uqsubr", ALL, Binary),
        (0x4411_a000, "addp", ALL, Binary),
        (0x4414_a000, "smaxp", ALL, Binary),
        (0x4415_a000, "umaxp", ALL, Binary),
        (0x4416_a000, "sminp", ALL, Binary),
        (0x4417_a000, "uminp", ALL, Binary),
        (0x6410_8000, "faddp", HSD, Binary),
        (0x6414_8000, "fmaxnmp", HSD, Binary),
        (0x6415_8000, "fminnmp", HSD, Binary),
        (0x6416_8000, "fmaxp", HSD, Binary),
        (0x6417_8000, "fminp", HSD, Binary),
        (0x4404_a000, "sadalp", HSD, Accumulate),
        (0x4405_a000, "uadalp", HSD, Accumulate),
        (0x6410_a000, "faddqv", HSD, Quadwords),
        (0x6414_a000, "fmaxnmqv", HSD, Quadwords),
        (0x6415_a000, "fminnmqv", HSD, Quadwords),
        (0x6416_a000, "fmaxqv", HSD, Quadwords),
        (0x6417_a000, "fminqv", HSD, Quadwords),
        (0x0420_1000, "sqadd", ALL, Vectors),
        (0x0420_1400, "uqadd", ALL, Vectors),
        (0x0420_1800, "sqsub", ALL, Vectors),
        (0x0420_1c00, "uqsub", ALL, Vectors),
        (0x0420_0800, "addpt", D, Vectors),
        (0x0420_0c00, "subpt", D, Vectors),
        (0x0420_b000, "ftssel", HSD, Vectors),
        (0x0520_3400, "tbxq", ALL, Vectors),
        (0x4400_c000, "sclamp", ALL, Vectors),
        (0x4400_c400, "uclamp", ALL, Vectors),
        (0x4400_d000, "mlapt", D, Vectors),
        (0x4400_e000, "zipq1", ALL, Vectors),
        (0x4400_e400, "zipq2", ALL, Vectors),
        (0x4400_e800, "uzpq1", ALL, Vectors),
        (0x4400_ec00, "uzpq2", ALL, Vectors),
        (0x4400_f800, "tblq", ALL, Table),
        (0x6420_2400, "fclamp", HSD, Vectors),
    ]
};

pub(super) fn decode(word: u32) -> Option<String> {
    let size = (word >> 22) & 3;
    // The predicated forms have the opcode in bits 21 to 16, and the others a
    // register there.
    let (predicated, plain) = (word & 0xff3f_e000, word & 0xff20_fc00);
    let form = FORMS.iter().find(|(encoding, _, sizes, operands)| {
        let fixed = match operands {
            Operands::Vectors | Operands::Table => plain,
            _ => predicated,
        };
        fixed == *encoding && sizes >> size & 1 != 0
    });
    if let Some((_, mnemonic, _, operands)) = form {
        return Some(regular(word, mnemonic, *operands, size as usize));
    }
    single_forms(word)
        .or_else(|| complex(word))
        .or_else(|| indexed(word))
        .or_else(|| narrow_pair(word))
        .or_else(|| lanes(word))
        .or_else(|| predicate_move(word))
        .or_else(|| quadword_memory(word))
}

fn regular(word: u32, mnemonic: &str, operands: Operands, size: usize) -> String {
    let element = ELEMENTS[size];
    let [d, n, m] = [word & 31, (word >> 5) & 31, (word >> 16) & 31];
    let p = (word >> 10) & 7;
    match operands {
        Operands::Unary => format!("{mnemonic} z{d}.{element}, p{p}/m, z{n}.{element}"),
        Operands::Binary => {
            format!("{mnemonic} z{d}.{element}, p{p}/m, z{d}.{element}, z{n}.{element}")
        }
        Operands::Vectors => format!("{mnemonic} z{d}.{element}, z{n}.{element}, z{m}.{element}"),
        Operands::Table => {
            format!("{mnemonic} z{d}.{element}, {{ z{n}.{element} }}, z{m}.{element}")
        }
        Operands::Accumulate => {
            let half = ELEMENTS[size - 1];
            format!("{mnemonic} z{d}.{element}, p{p}/m, z{n}.{half}")
        }
        Operands::Quadwords => {
            let arrangement = ["16b", "8h", "4s", "2d"][size];
            format!("{mnemonic} v{d}.{arrangement}, p{p}, z{n}.{element}")
        }
    }
}

/// Forms whose elements do not follow from the size field alone.
fn single_forms(word: u32) -> Option<String> {
    let [d, n, m] = [word & 31, (word >> 5) & 31, (word >> 16) & 31];
    let p = (word >> 10) & 7;
    if let Some((mnemonic, to, from)) = match word & 0xffff_e000 {
        0x052e_8000 => Some(("revd", 'q', 'q')),
        0x640a_a000 => Some(("fcvtxnt", 's', 'd')),
        0x6488_a000 => Some(("fcvtnt", 'h', 's')),
        0x64ca_a000 => Some(("fcvtnt", 's', 'd')),
        0x6489_a000 => Some(("fcvtlt", 's', 'h')),
        0x64cb_a000 => Some(("fcvtlt", 'd', 's')),
        0x648a_a000 => Some(("bfcvtnt", 'h', 's')),
        _ => None,
    } {
        return Some(format!("{mnemonic} z{d}.{to}, p{p}/m, z{n}.{from}"));
    }
    if let Some(mnemonic) = match word & 0xffe0_e000 {
        0x6520_0000 => Some("bfmla"),
        0x6520_2000 => Some("bfmls"),
        _ => None,
    } {
        return Some(format!("{mnemonic} z{d}.h, p{p}/m, z{n}.h, z{m}.h"));
    }
    if word & 0xffe0_fc00 == 0x44c0_d800 {
        // The multiplicand is in the destination, and Zn holds the addend.
        return Some(format!("madpt z{d}.d, z{m}.d, z{n}.d"));
    }
    if word & 0xffe0_fc00 == 0x6420_2400 {
        return Some(format!("bfclamp z{d}.h, z{n}.h, z{m}.h"));
    }
    if word & 0xff3f_fc00 == 0x0420_b800 {
        let element = ELEMENTS[((word >> 22) & 3) as usize];
        return (element != 'b').then(|| format!("fexpa z{d}.{element}, z{n}.{element}"));
    }
    if word & 0xffa0_fc0f == 0x25a0_2000 {
        let mnemonic = if word & 16 == 0 { "ctermeq" } else { "ctermne" };
        let width = if word & (1 << 22) == 0 { 'w' } else { 'x' };
        return Some(format!(
            "{mnemonic} {}, {}",
            scalar(width, n),
            scalar(width, m)
        ));
    }
    None
}

fn complex(word: u32) -> Option<String> {
    let element = ELEMENTS[((word >> 22) & 3) as usize];
    let [d, n, m] = [word & 31, (word >> 5) & 31, (word >> 16) & 31];
    let p = (word >> 10) & 7;
    if element == 'b' {
        None
    } else if word & 0xff20_8000 == 0x6400_0000 {
        let rotation = ((word >> 13) & 3) * 90;
        Some(format!(
            "fcmla z{d}.{element}, p{p}/m, z{n}.{element}, z{m}.{element}, #{rotation}"
        ))
    } else if word & 0xff3e_e000 == 0x6400_8000 {
        let rotation = 90 + ((word >> 16) & 1) * 180;
        Some(format!(
            "fcadd z{d}.{element}, p{p}/m, z{d}.{element}, z{n}.{element}, #{rotation}"
        ))
    } else {
        None
    }
}

/// FP8 products with one element of the second source.
fn indexed(word: u32) -> Option<String> {
    let [d, n, m] = [word & 31, (word >> 5) & 31, (word >> 16) & 7];
    let high = (word >> 19) & 3;
    let (mnemonic, element, lane) = match word & 0xffe0_f000 {
        0x6420_5000 => ("fmlalb", 'h', high << 2 | (word >> 10) & 3),
        0x64a0_5000 => ("fmlalt", 'h', high << 2 | (word >> 10) & 3),
        0x6420_c000 => ("fmlallbb", 's', high << 2 | (word >> 10) & 3),
        0x6460_c000 => ("fmlallbt", 's', high << 2 | (word >> 10) & 3),
        0x64a0_c000 => ("fmlalltb", 's', high << 2 | (word >> 10) & 3),
        0x64e0_c000 => ("fmlalltt", 's', high << 2 | (word >> 10) & 3),
        0x6420_4000 if word & (1 << 10) != 0 => ("fdot", 'h', high << 1 | (word >> 11) & 1),
        0x6460_4000 if (word >> 10) & 3 == 1 => ("fdot", 's', high),
        _ => return None,
    };
    Some(format!("{mnemonic} z{d}.{element}, z{n}.b, z{m}.b[{lane}]"))
}

/// The narrowing of two consecutive registers to one.
fn narrow_pair(word: u32) -> Option<String> {
    let d = word & 31;
    let first = (word >> 5) & 31;
    let source = vector_list(first, 2, 's');
    if let Some(mnemonic) = match word & 0xffff_fc20 {
        0x4531_4000 => Some("sqcvtn"),
        0x4531_4800 => Some("uqcvtn"),
        0x4531_5000 => Some("sqcvtun"),
        _ => None,
    } {
        return Some(format!("{mnemonic} z{d}.h, {{ {source} }}"));
    }
    let mnemonic = match word & 0xfff0_fc20 {
        0x45b0_2800 => "sqrshrn",
        0x45b0_3800 => "uqrshrn",
        0x45b0_0800 => "sqrshrun",
        _ => return None,
    };
    let shift = 16 - ((word >> 16) & 15);
    Some(format!("{mnemonic} z{d}.h, {{ {source} }}, #{shift}"))
}

fn lanes(word: u32) -> Option<String> {
    let [d, n] = [word & 31, (word >> 5) & 31];
    if word & 0xffe0_fc00 == 0x0520_2400 {
        // The lowest set bit selects the element, and the bits above it the lane.
        let encoded = (word >> 16) & 31;
        let size = encoded.trailing_zeros();
        let element = ELEMENTS.get(size as usize)?;
        let lane = encoded >> (size + 1);
        return Some(format!("dupq z{d}.{element}, z{n}.{element}[{lane}]"));
    }
    if word & 0xfff0_fc00 == 0x0560_2400 {
        let amount = (word >> 16) & 15;
        return Some(format!("extq z{d}.b, z{d}.b, z{n}.b, #{amount}"));
    }
    None
}

/// PMOV between a predicate and one part of a vector.
fn predicate_move(word: u32) -> Option<String> {
    if word & 0xff30_fc00 != 0x0520_3800 || word & (1 << 19) == 0 {
        return None;
    }
    let to_vector = word & (1 << 16) != 0;
    let low = (word >> 17) & 3;
    // The highest set bit of the size selects the element.
    let (element, part) = match ((word >> 22) & 3, low) {
        (0, 1) => ('b', None),
        (0, 2 | 3) => ('h', Some(low & 1)),
        (1, _) => ('s', Some(low)),
        (high @ (2 | 3), _) => ('d', Some((high & 1) << 2 | low)),
        _ => return None,
    };
    let (predicate, vector) = if to_vector {
        ((word >> 5) & 31, word & 31)
    } else {
        (word & 31, (word >> 5) & 31)
    };
    if predicate > 15 {
        return None;
    }
    let part = part.map_or_else(String::new, |part| format!("[{part}]"));
    Some(if to_vector {
        format!("pmov z{vector}{part}, p{predicate}.{element}")
    } else {
        format!("pmov p{predicate}.{element}, z{vector}{part}")
    })
}

/// Loads and stores of quadword elements.
fn quadword_memory(word: u32) -> Option<String> {
    let index = (word >> 16) & 31;
    let vector = word & 31;
    let p = (word >> 10) & 7;
    if let Some((mnemonic, zeroing)) = match word & 0xffe0_e000 {
        0xc400_a000 => Some(("ld1q", "/z")),
        0xe420_2000 => Some(("st1q", "")),
        _ => None,
    } {
        let base = (word >> 5) & 31;
        let offset = if index == 31 {
            String::new()
        } else {
            format!(", x{index}")
        };
        return Some(format!(
            "{mnemonic} {{ z{vector}.q }}, p{p}{zeroing}, [z{base}.d{offset}]"
        ));
    }
    let (mnemonic, count, shift, register) = match word & 0xffe0_e000 {
        0xa500_8000 => ("ld1w", 1, 2, true),
        0xa500_2000 if index >= 16 => ("ld1w", 1, 2, false),
        0xa580_8000 => ("ld1d", 1, 3, true),
        0xa580_2000 if index >= 16 => ("ld1d", 1, 3, false),
        0xe500_4000 => ("st1w", 1, 2, true),
        0xe500_e000 if index < 16 => ("st1w", 1, 2, false),
        0xe5c0_4000 => ("st1d", 1, 3, true),
        0xe5c0_e000 if index < 16 => ("st1d", 1, 3, false),
        0xa4a0_8000 => ("ld2q", 2, 4, true),
        0xa480_e000 if index >= 16 => ("ld2q", 2, 4, false),
        0xa520_8000 => ("ld3q", 3, 4, true),
        0xa500_e000 if index >= 16 => ("ld3q", 3, 4, false),
        0xa5a0_8000 => ("ld4q", 4, 4, true),
        0xa580_e000 if index >= 16 => ("ld4q", 4, 4, false),
        0xe460_0000 => ("st2q", 2, 4, true),
        0xe440_0000 if index < 16 => ("st2q", 2, 4, false),
        0xe4a0_0000 => ("st3q", 3, 4, true),
        0xe480_0000 if index < 16 => ("st3q", 3, 4, false),
        0xe4e0_0000 => ("st4q", 4, 4, true),
        0xe4c0_0000 if index < 16 => ("st4q", 4, 4, false),
        _ => return None,
    };
    if register && index == 31 {
        return None;
    }
    let zeroing = if mnemonic.starts_with("ld") { "/z" } else { "" };
    let base = scalar_base(word);
    let address = if register {
        register_address(&base, index, shift)
    } else {
        immediate_address(&base, signed_index(index) * count as i32, ", mul vl")
    };
    let elements = vector_list(vector, count, 'q');
    Some(format!(
        "{mnemonic} {{ {elements} }}, p{p}{zeroing}, [{address}]"
    ))
}
