//! LoongArch instructions in the syntax of GNU objdump, written from the
//! LoongArch Reference Manual, volume 1: the basic integer and floating-point
//! instructions and the privileged ones.

use hiewbie_decoder_guest::{Code, Instruction, Kind};

// The path also holds where another crate includes this file.
#[path = "table.rs"]
mod table;

/// The order of the `cpu=` lines of the manifest.
const LA64: usize = 0;
const LA32: usize = 1;

const GENERAL: [&str; 32] = [
    "$zero", "$ra", "$tp", "$sp", "$a0", "$a1", "$a2", "$a3", "$a4", "$a5", "$a6", "$a7", "$t0",
    "$t1", "$t2", "$t3", "$t4", "$t5", "$t6", "$t7", "$t8", "$r21", "$fp", "$s0", "$s1", "$s2",
    "$s3", "$s4", "$s5", "$s6", "$s7", "$s8",
];
const FLOAT: [&str; 32] = [
    "$fa0", "$fa1", "$fa2", "$fa3", "$fa4", "$fa5", "$fa6", "$fa7", "$ft0", "$ft1", "$ft2", "$ft3",
    "$ft4", "$ft5", "$ft6", "$ft7", "$ft8", "$ft9", "$ft10", "$ft11", "$ft12", "$ft13", "$ft14",
    "$ft15", "$fs0", "$fs1", "$fs2", "$fs3", "$fs4", "$fs5", "$fs6", "$fs7",
];
const CONDITION: [&str; 8] = [
    "$fcc0", "$fcc1", "$fcc2", "$fcc3", "$fcc4", "$fcc5", "$fcc6", "$fcc7",
];
const CONTROL: [&str; 4] = ["$fcsr0", "$fcsr1", "$fcsr2", "$fcsr3"];

/// The profile for a file that a `machine=` line claims: the word size of an
/// ELF file. The `machine=` lines name the profile of a PE or TE image.
pub fn profile(format: i32, _subtype: i32, _flags: u32, layout: i32) -> i32 {
    match format {
        1 if layout & 1 == 0 => LA32 as i32,
        1 => LA64 as i32,
        _ => -1,
    }
}

pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    // Instructions are little-endian in every LoongArch file.
    let code = Code {
        big_endian: false,
        ..*code
    };
    let Some(word) = code.word(0) else {
        return out.truncated(code.bytes.len());
    };
    let wide = code.profile != Some(LA32);
    let end = table::ROWS.partition_point(|row| row.1 <= word);
    let row = table::ROWS[..end]
        .iter()
        .rev()
        .take_while(|row| row.1 >> 26 == word >> 26)
        .find(|row| word & row.0 == row.1 && (wide || row.4));
    let Some(&(_, _, name, operands, _)) = row else {
        return out.unknown(4);
    };
    out.start(4, name);
    for token in operands.split(',').filter(|token| !token.is_empty()) {
        operand(token, word, &code, wide, out);
    }
}

/// The bits of `value` from `low`, `count` of them.
fn bits(value: u32, low: u32, count: u32) -> u32 {
    value >> low & ((1 << count) - 1)
}

/// A sign-extended field: the low `count` bits of `value`.
fn signed(value: u32, count: u32) -> i64 {
    i64::from((value << (32 - count)) as i32 >> (32 - count))
}

fn name(names: &[&'static str], number: u32) -> &'static str {
    names.get(number as usize).copied().unwrap_or_default()
}

/// One operand of a row:
///
/// - `d`, `j`, `k`: a general register from bit 0, 5 or 10;
/// - `D`, `J`, `K`, `A`: a floating-point register from bit 0, 5, 10 or 15;
/// - `c<low>`, `f<low>`: a condition flag, a control register;
/// - `u<low>.<count>`, `s<low>.<count>`: an unsigned or signed number;
/// - `x<low>.<count>`: a signed number of words, shown in bytes;
/// - `n<low>`: a shift of 1 to 4;
/// - `b16`, `b21`, `b26`: a branch target with that many bits.
fn operand(token: &str, word: u32, code: &Code<'_>, wide: bool, out: &mut Instruction) {
    let (kind, rest) = token.split_at(1);
    let (low, count) = rest.split_once('.').unwrap_or((rest, "0"));
    let low = low.parse().unwrap_or(0);
    let count = count.parse().unwrap_or(0);
    let register = |low| bits(word, low, 5);
    match kind {
        "d" => out.register(name(&GENERAL, register(0))),
        "j" => out.register(name(&GENERAL, register(5))),
        "k" => out.register(name(&GENERAL, register(10))),
        "D" => out.register(name(&FLOAT, register(0))),
        "J" => out.register(name(&FLOAT, register(5))),
        "K" => out.register(name(&FLOAT, register(10))),
        "A" => out.register(name(&FLOAT, register(15))),
        "c" => out.register(name(&CONDITION, bits(word, low, 3))),
        "f" => out.register(name(&CONTROL, bits(word, low, 2))),
        "u" => out.hex(bits(word, low, count).into()),
        "s" => out.decimal(signed(word >> low, count)),
        "x" => out.decimal(signed(word >> low, count) * 4),
        "n" => out.hex((bits(word, low, 2) + 1).into()),
        _ => {
            // The high bits of a long distance are the low bits of the word.
            let high = match low {
                21 => bits(word, 0, 5),
                26 => bits(word, 0, 10),
                _ => 0,
            };
            let distance = signed(bits(word, 10, 16) | high << 16, low) * 4;
            let target = code.address.wrapping_add_signed(distance);
            let kind = match word >> 26 {
                0x14 => Kind::Jump,
                0x15 => Kind::Call,
                _ => Kind::Branch,
            };
            out.branch(kind, if wide { target } else { target & 0xffff_ffff });
        }
    }
}
