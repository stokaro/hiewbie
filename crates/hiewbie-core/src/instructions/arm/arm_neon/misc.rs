//! Advanced SIMD two-register encodings from DDI 0406C.d A7.4.5 and DDI 0597.

use std::fmt::Write;

use yaxpeax_arm::armv7::ConditionCode;

use super::super::TextBuffer;

pub(in crate::instructions::arm) struct MiscOperation {
    mnemonic: &'static str,
    pub(super) suffix: &'static str,
    registers: [u32; 2],
    quad: [bool; 2],
    immediate: Option<usize>,
    same_register_shuffle: bool,
    pub(super) allowed_in_thumb_it: bool,
}

impl MiscOperation {
    pub(super) fn render(&self, condition: ConditionCode) -> String {
        let mut text = TextBuffer::new();
        let [destination, source] = self.registers;
        let [destination_kind, source_kind] = self.quad.map(|quad| if quad { 'q' } else { 'd' });
        let _ = write!(
            text,
            "{}{condition}{} {destination_kind}{destination}, {source_kind}{source}",
            self.mnemonic, self.suffix
        );
        if let Some(immediate) = self.immediate {
            let _ = write!(text, ", #{immediate}");
        }
        if self.same_register_shuffle {
            text.append(" ; overlapping registers give an unpredictable result");
        }
        text.finish()
    }
}

pub(super) fn decode(word: u32) -> Option<Result<MiscOperation, &'static str>> {
    let size = (word >> 18 & 3) as usize;
    let group = word >> 16 & 3;
    let opcode = (word >> 6 & 31) as usize;
    let mut quad = [opcode & 1 != 0; 2];
    let mut immediate = None;
    let mut allowed_in_thumb_it = true;
    let width = [".8", ".16", ".32"];
    let integer = [".i8", ".i16", ".i32"];
    let signed = [".s8", ".s16", ".s32"];
    let unsigned = [".u8", ".u16", ".u32"];
    let float = [None, Some(&".f16"), Some(&".f32"), None][size];
    let size_is = |required, suffix| (size == required).then_some(suffix);

    let (mnemonic, suffix) = match (group, opcode) {
        (0, 0..=5) => {
            let reverse = opcode >> 1;
            (
                ["vrev64", "vrev32", "vrev16"][reverse],
                width[..3 - reverse].get(size),
            )
        }
        (0, 8..=11 | 24..=27) => (
            if opcode < 16 { "vpaddl" } else { "vpadal" },
            if opcode & 2 == 0 {
                signed.get(size)
            } else {
                unsigned.get(size)
            },
        ),
        (0, 12..=15) => {
            quad = [true; 2];
            allowed_in_thumb_it = false;
            (
                ["aese", "aesd", "aesmc", "aesimc"][opcode - 12],
                size_is(0, &".8"),
            )
        }
        (0, 16 | 17) => ("vcls", signed.get(size)),
        (0, 18 | 19) => ("vclz", integer.get(size)),
        (0, 20 | 21) => ("vcnt", size_is(0, &".8")),
        (0, 22 | 23) => ("vmvn", size_is(0, &"")),
        (0, 28 | 29) => ("vqabs", signed.get(size)),
        (0, 30 | 31) => ("vqneg", signed.get(size)),
        (1, 0..=9 | 12..=25 | 28..=31) => {
            let operation = (opcode >> 1) & 7;
            let mnemonic = ["vcgt", "vcge", "vceq", "vcle", "vclt", "", "vabs", "vneg"][operation];
            immediate = (operation < 5).then_some(0);
            let suffix = if opcode >= 16 {
                float
            } else if operation == 2 {
                integer.get(size)
            } else {
                signed.get(size)
            };
            (mnemonic, suffix)
        }
        (1, 11) | (2, 14 | 15) => {
            quad = [true; 2];
            allowed_in_thumb_it = false;
            let mnemonic = match opcode {
                11 => "sha1h",
                14 => "sha1su1",
                _ => "sha256su0",
            };
            (mnemonic, size_is(2, &".32"))
        }
        (2, 0 | 1) => ("vswp", size_is(0, &"")),
        (2, 2 | 3) => ("vtrn", width.get(size)),
        (2, 4..=7) => (
            if opcode < 6 { "vuzp" } else { "vzip" },
            width.get(size).filter(|_| quad[0] || size != 2),
        ),
        (2, 8..=11) => {
            quad = [false, true];
            const NARROW: [(&str, [&str; 3]); 4] = [
                ("vmovn", [".i16", ".i32", ".i64"]),
                ("vqmovun", [".s16", ".s32", ".s64"]),
                ("vqmovn", [".s16", ".s32", ".s64"]),
                ("vqmovn", [".u16", ".u32", ".u64"]),
            ];
            let (mnemonic, widths) = &NARROW[opcode - 8];
            (*mnemonic, widths.get(size))
        }
        (2, 12) => {
            quad = [true, false];
            immediate = Some(8 << size);
            ("vshll", integer.get(size))
        }
        (2, 16..=23 | 26 | 27 | 30 | 31) => {
            allowed_in_thumb_it = false;
            (
                [
                    "vrintn", "vrintx", "vrinta", "vrintz", "", "vrintm", "", "vrintp",
                ][(opcode - 16) >> 1],
                float,
            )
        }
        (2, 24 | 25 | 28) => {
            quad = if opcode == 28 {
                [true, false]
            } else {
                [false, true]
            };
            let suffix = match opcode {
                24 => &".f16.f32",
                25 => &".bf16.f32",
                _ => &".f32.f16",
            };
            ("vcvt", size_is(1, suffix))
        }
        (3, 0..=15 | 24..=31) => {
            let direction = opcode >= 24 && opcode & 4 == 0;
            let unsigned = opcode & 2 != 0;
            let suffix = match (direction, unsigned, size) {
                (true, false, 1) => Some(&".f16.s16"),
                (true, false, 2) => Some(&".f32.s32"),
                (true, true, 1) => Some(&".f16.u16"),
                (true, true, 2) => Some(&".f32.u32"),
                (false, false, 1) => Some(&".s16.f16"),
                (false, false, 2) => Some(&".s32.f32"),
                (false, true, 1) => Some(&".u16.f16"),
                (false, true, 2) => Some(&".u32.f32"),
                _ => None,
            };
            allowed_in_thumb_it = opcode >= 24;
            let mnemonic = if allowed_in_thumb_it {
                "vcvt"
            } else {
                ["vcvta", "vcvtn", "vcvtp", "vcvtm"][opcode >> 2]
            };
            (mnemonic, suffix)
        }
        (3, 16..=23) => (
            if opcode & 2 == 0 { "vrecpe" } else { "vrsqrte" },
            if opcode & 4 == 0 {
                size_is(2, &".u32")
            } else {
                float
            },
        ),
        _ => return None,
    };
    let Some(&suffix) = suffix else {
        return Some(Err("invalid Advanced SIMD two-register element size"));
    };
    let mut registers = [
        (word >> 12 & 15) | (word >> 18 & 16),
        (word & 15) | (word >> 1 & 16),
    ];
    for (register, quad) in registers.iter_mut().zip(quad) {
        if quad {
            if *register & 1 != 0 {
                return Some(Err("invalid Advanced SIMD Q register encoding"));
            }
            *register >>= 1;
        }
    }
    Some(Ok(MiscOperation {
        mnemonic,
        suffix,
        registers,
        quad,
        immediate,
        same_register_shuffle: registers[0] == registers[1]
            && matches!(mnemonic, "vswp" | "vtrn" | "vuzp" | "vzip"),
        allowed_in_thumb_it: allowed_in_thumb_it
            && suffix != ".f16"
            && !(group == 3 && size == 1 && opcode >= 24),
    }))
}
