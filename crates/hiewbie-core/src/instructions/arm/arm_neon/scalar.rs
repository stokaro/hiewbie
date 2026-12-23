//! Scalar floating-point data processing and loads and stores (VFP).
//!
//! Arm DDI 0406C.d, sections A7.5 and A7.6, for VFPv2 to VFPv4. Arm DDI 0597
//! for the Armv8-A additions, including half precision and `VJCVT`.

use std::fmt::Write;

use yaxpeax_arm::armv7::ConditionCode;

use super::super::{
    AddressOperand, ArmRevision, TextBuffer, VirtualAddress, arm_literal, armv6_media::REGISTERS,
    condition_from_bits,
};

/// The operand size that the coprocessor number selects.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Size {
    Half,
    Single,
    Double,
}

impl Size {
    fn suffix(self) -> &'static str {
        match self {
            Self::Half => ".f16",
            Self::Single => ".f32",
            Self::Double => ".f64",
        }
    }

    /// The register of a four-bit field and its extension bit.
    fn register(self, field: u32, extension: u32) -> Operand {
        match self {
            Self::Double => Operand::Double(extension << 4 | field),
            Self::Half | Self::Single => Operand::Single(field << 1 | extension),
        }
    }
}

#[derive(Clone, Copy)]
enum Operand {
    None,
    Single(u32),
    Double(u32),
    /// An immediate operand of `VMOV`.
    Constant(f32),
    /// The zero that `VCMP` compares with.
    Zero,
    FractionBits(u32),
}

enum Operation {
    Data {
        mnemonic: &'static str,
        suffix: &'static str,
        second_suffix: &'static str,
        operands: [Operand; 3],
    },
    Transfer {
        load: bool,
        register: Operand,
        suffix: &'static str,
        base: usize,
        add: bool,
        offset: u16,
    },
    Multiple {
        mnemonic: &'static str,
        first: Operand,
        count: u32,
        /// `VPUSH` and `VPOP` name no base.
        base: Option<usize>,
        writeback: bool,
    },
}

pub(in crate::instructions::arm) struct ScalarOperation {
    condition: Option<ConditionCode>,
    pub(super) since: ArmRevision,
    pub(super) allowed_in_thumb_it: bool,
    operation: Operation,
}

type Decoded = Option<Result<ScalarOperation, &'static str>>;

impl ScalarOperation {
    pub(super) fn render(&self, thumb_condition: ConditionCode) -> String {
        let condition = self.condition.unwrap_or(thumb_condition);
        let mut text = TextBuffer::new();
        match &self.operation {
            Operation::Data {
                mnemonic,
                suffix,
                second_suffix,
                operands,
            } => {
                let _ = write!(text, "{mnemonic}{condition}{suffix}{second_suffix}");
                let mut separator = " ";
                for operand in operands {
                    if !matches!(operand, Operand::None) {
                        text.append(separator);
                        append_operand(&mut text, *operand);
                        separator = ", ";
                    }
                }
            }
            Operation::Transfer {
                load,
                register,
                suffix,
                base,
                add,
                offset,
            } => {
                let mnemonic = if *load { "vldr" } else { "vstr" };
                let _ = write!(text, "{mnemonic}{condition}{suffix} ");
                append_operand(&mut text, *register);
                let _ = write!(text, ", [{}", core_register(*base));
                if *offset != 0 || !add {
                    let sign = if *add { "" } else { "-" };
                    let _ = write!(text, ", {sign}0x{offset:x}");
                }
                text.append("]");
            }
            Operation::Multiple {
                mnemonic,
                first,
                count,
                base,
                writeback,
            } => {
                let _ = write!(text, "{mnemonic}{condition} ");
                if let Some(base) = base {
                    let writeback = if *writeback { "!" } else { "" };
                    let _ = write!(text, "{}{writeback}, ", core_register(*base));
                }
                text.append("{");
                append_operand(&mut text, *first);
                if *count > 1 {
                    text.append("-");
                    append_operand(
                        &mut text,
                        match *first {
                            Operand::Double(number) => Operand::Double(number + count - 1),
                            Operand::Single(number) => Operand::Single(number + count - 1),
                            other => other,
                        },
                    );
                }
                text.append("}");
            }
        }
        text.finish()
    }

    /// The literal of a PC-relative `VLDR` or `VSTR`.
    pub(super) fn address_operand(
        &self,
        address: VirtualAddress,
        thumb: bool,
    ) -> Option<AddressOperand> {
        let Operation::Transfer {
            base: 15,
            add,
            offset,
            ..
        } = self.operation
        else {
            return None;
        };
        let offset = i16::try_from(offset).ok()?;
        arm_literal::pc_relative_operand(address, thumb, if add { offset } else { -offset })
    }
}

fn core_register(number: usize) -> &'static str {
    REGISTERS.get(number).copied().unwrap_or("pc")
}

fn append_operand(text: &mut TextBuffer, operand: Operand) {
    let _ = match operand {
        Operand::None => Ok(()),
        Operand::Single(number) => write!(text, "s{number}"),
        Operand::Double(number) => write!(text, "d{number}"),
        Operand::Constant(value) => write!(text, "#{value:?}"),
        Operand::Zero => write!(text, "#0.0"),
        Operand::FractionBits(count) => write!(text, "#{count}"),
    };
}

/// `word` has the T32 halfwords in A32 order. The core-register moves of
/// this space are decoded before.
pub(super) fn decode(word: u32, thumb: bool) -> Decoded {
    let condition = (word >> 28) as u8;
    if thumb && !matches!(condition, 14 | 15) {
        return None;
    }
    let size = match word >> 8 & 15 {
        9 => Size::Half,
        10 => Size::Single,
        11 => Size::Double,
        _ => return None,
    };
    let unconditional = condition == 15;
    let decoded = match word >> 24 & 15 {
        14 if word & 0x10 == 0 && unconditional => armv8_data_processing(word, size),
        14 if word & 0x10 == 0 => data_processing(word, size),
        12 | 13 if !unconditional => transfer(word, size, thumb),
        _ => None,
    }?;
    Some(decoded.and_then(|(since, operation)| {
        if size == Size::Half && !unconditional && condition != 14 {
            return Err("conditional A32 half-precision instruction is unpredictable");
        }
        Ok(ScalarOperation {
            condition: if unconditional {
                Some(ConditionCode::AL)
            } else {
                (!thumb).then(|| condition_from_bits(condition))
            },
            since: if size == Size::Half {
                ArmRevision::V8
            } else {
                since
            },
            allowed_in_thumb_it: !unconditional && size != Size::Half,
            operation,
        })
    }))
}

type Selected = Option<Result<(ArmRevision, Operation), &'static str>>;

fn uses_upper_registers(operands: &[Operand]) -> bool {
    operands
        .iter()
        .any(|operand| matches!(operand, Operand::Double(16..)))
}

/// D16 to D31 need the 32-register file of VFPv3.
fn data(
    since: ArmRevision,
    mnemonic: &'static str,
    suffix: &'static str,
    second_suffix: &'static str,
    operands: [Operand; 3],
) -> (ArmRevision, Operation) {
    let since = if uses_upper_registers(&operands) && !since.includes(ArmRevision::V7) {
        ArmRevision::V7
    } else {
        since
    };
    (
        since,
        Operation::Data {
            mnemonic,
            suffix,
            second_suffix,
            operands,
        },
    )
}

fn fields(word: u32) -> [(u32, u32); 3] {
    [
        (word >> 12 & 15, word >> 22 & 1),
        (word >> 16 & 15, word >> 7 & 1),
        (word & 15, word >> 5 & 1),
    ]
}

// DDI 0406C.d, table A7-16.
fn data_processing(word: u32, size: Size) -> Selected {
    let [destination, first, second] = fields(word).map(|(field, bit)| size.register(field, bit));
    let alternate = word & 0x40 != 0;
    let pair = |plain, other| if alternate { other } else { plain };
    let (since, mnemonic) = match word >> 20 & 11 {
        0 => (ArmRevision::V5TE, pair("vmla", "vmls")),
        1 => (ArmRevision::V5TE, pair("vnmls", "vnmla")),
        2 => (ArmRevision::V5TE, pair("vmul", "vnmul")),
        3 => (ArmRevision::V5TE, pair("vadd", "vsub")),
        8 if !alternate => (ArmRevision::V5TE, "vdiv"),
        9 => (ArmRevision::V7, pair("vfnms", "vfnma")),
        10 => (ArmRevision::V7, pair("vfma", "vfms")),
        11 => return other_data_processing(word, size),
        _ => return None,
    };
    Some(Ok(data(
        since,
        mnemonic,
        size.suffix(),
        "",
        [destination, first, second],
    )))
}

// DDI 0406C.d, table A7-17.
fn other_data_processing(word: u32, size: Size) -> Selected {
    let [destination, _, source] = fields(word);
    let to = |size: Size| size.register(destination.0, destination.1);
    let from = |size: Size| size.register(source.0, source.1);
    let opcode = word >> 16 & 15;
    let upper = word & 0x80 != 0;
    let suffix = size.suffix();
    let unary = |since, mnemonic| {
        Some(Ok(data(
            since,
            mnemonic,
            suffix,
            "",
            [to(size), from(size), Operand::None],
        )))
    };
    if word & 0x40 == 0 {
        if word & 0xa0 != 0 {
            return Some(Err("invalid VMOV immediate fixed bits"));
        }
        let immediate = opcode << 4 | word & 15;
        return Some(Ok(data(
            ArmRevision::V7,
            "vmov",
            suffix,
            "",
            [
                to(size),
                Operand::Constant(expand_immediate(immediate)),
                Operand::None,
            ],
        )));
    }
    match (opcode, upper) {
        (0, false) => unary(ArmRevision::V5TE, "vmov").filter(|_| size != Size::Half),
        (0, true) => unary(ArmRevision::V5TE, "vabs"),
        (1, false) => unary(ArmRevision::V5TE, "vneg"),
        (1, true) => unary(ArmRevision::V5TE, "vsqrt"),
        (2 | 3, _) => half_conversion(word, size),
        (4, _) => unary(ArmRevision::V5TE, if upper { "vcmpe" } else { "vcmp" }),
        (5, _) => {
            if word & 0x2f != 0 {
                return Some(Err("invalid VCMP zero-comparison fixed bits"));
            }
            Some(Ok(data(
                ArmRevision::V5TE,
                if upper { "vcmpe" } else { "vcmp" },
                suffix,
                "",
                [to(size), Operand::Zero, Operand::None],
            )))
        }
        (6, false) => unary(ArmRevision::V8, "vrintr"),
        (6, true) => unary(ArmRevision::V8, "vrintz"),
        (7, false) => unary(ArmRevision::V8, "vrintx"),
        (7, true) => {
            let (target, source) = match size {
                Size::Single => (Size::Double, Size::Single),
                Size::Double => (Size::Single, Size::Double),
                Size::Half => return None,
            };
            Some(Ok(data(
                ArmRevision::V5TE,
                "vcvt",
                target.suffix(),
                source.suffix(),
                [to(target), from(source), Operand::None],
            )))
        }
        (8, _) => Some(Ok(data(
            ArmRevision::V5TE,
            "vcvt",
            suffix,
            if upper { ".s32" } else { ".u32" },
            [to(size), from(Size::Single), Operand::None],
        ))),
        (9, true) if size == Size::Double => Some(Ok(data(
            ArmRevision::V8,
            "vjcvt",
            ".s32",
            ".f64",
            [to(Size::Single), from(Size::Double), Operand::None],
        ))),
        (10 | 11 | 14 | 15, _) => fixed_conversion(word, size),
        // Without the round-to-zero bit the conversion uses the FPSCR mode.
        (12 | 13, _) => Some(Ok(data(
            ArmRevision::V5TE,
            if upper { "vcvt" } else { "vcvtr" },
            if opcode == 12 { ".u32" } else { ".s32" },
            suffix,
            [to(Size::Single), from(size), Operand::None],
        ))),
        _ => None,
    }
}

fn half_conversion(word: u32, size: Size) -> Selected {
    let [destination, _, source] = fields(word);
    let mnemonic = if word & 0x80 != 0 { "vcvtt" } else { "vcvtb" };
    let from_half = word & 0x0001_0000 == 0;
    let single = |field: (u32, u32)| Size::Single.register(field.0, field.1);
    let (since, target, origin, operands) = match (size, from_half) {
        (Size::Half, true) => return None,
        (Size::Half, false) => (
            ArmRevision::V8,
            ".bf16",
            ".f32",
            [single(destination), single(source)],
        ),
        // The FP16 extension of VFPv3 has the single-precision forms.
        (Size::Single, true) => (
            ArmRevision::V7,
            ".f32",
            ".f16",
            [single(destination), single(source)],
        ),
        (Size::Single, false) => (
            ArmRevision::V7,
            ".f16",
            ".f32",
            [single(destination), single(source)],
        ),
        (Size::Double, true) => (
            ArmRevision::V8,
            ".f64",
            ".f16",
            [size.register(destination.0, destination.1), single(source)],
        ),
        (Size::Double, false) => (
            ArmRevision::V8,
            ".f16",
            ".f64",
            [single(destination), size.register(source.0, source.1)],
        ),
    };
    Some(Ok(data(
        since,
        mnemonic,
        target,
        origin,
        [operands[0], operands[1], Operand::None],
    )))
}

fn fixed_conversion(word: u32, size: Size) -> Selected {
    let [destination, ..] = fields(word);
    let to_fixed = word & 0x0004_0000 != 0;
    let unsigned = word & 0x0001_0000 != 0;
    let wide = word & 0x80 != 0;
    let encoded = (word & 15) << 1 | word >> 5 & 1;
    let Some(fraction) = (if wide { 32_u32 } else { 16 }).checked_sub(encoded) else {
        return Some(Err("invalid VCVT fraction width"));
    };
    let fixed = match (unsigned, wide) {
        (false, false) => ".s16",
        (false, true) => ".s32",
        (true, false) => ".u16",
        (true, true) => ".u32",
    };
    let float = size.suffix();
    let (target, origin) = if to_fixed {
        (fixed, float)
    } else {
        (float, fixed)
    };
    let register = size.register(destination.0, destination.1);
    Some(Ok(data(
        ArmRevision::V7,
        "vcvt",
        target,
        origin,
        [register, register, Operand::FractionBits(fraction)],
    )))
}

// DDI 0597, Floating-point data-processing with cond = 0b1111.
fn armv8_data_processing(word: u32, size: Size) -> Selected {
    let [destination, first, second] = fields(word);
    let registers = [destination, first, second].map(|(field, bit)| size.register(field, bit));
    let alternate = word & 0x40 != 0;
    let since = ArmRevision::V8;
    let suffix = size.suffix();
    if word & 0x0080_0000 == 0 {
        if alternate {
            return None;
        }
        let mnemonic = ["vseleq", "vselvs", "vselge", "vselgt"][(word >> 20 & 3) as usize];
        return Some(Ok(data(since, mnemonic, suffix, "", registers)));
    }
    if word & 0x0030_0000 == 0 {
        let mnemonic = if alternate { "vminnm" } else { "vmaxnm" };
        return Some(Ok(data(since, mnemonic, suffix, "", registers)));
    }
    if word & 0x0030_0000 != 0x0030_0000 || !alternate {
        return None;
    }
    let upper = word & 0x80 != 0;
    let rounding = (word >> 16 & 3) as usize;
    let single = |field: (u32, u32)| Size::Single.register(field.0, field.1);
    match word >> 16 & 15 {
        0 if size == Size::Single => Some(Ok(data(
            since,
            if upper { "vins" } else { "vmovx" },
            ".f16",
            "",
            [single(destination), single(second), Operand::None],
        ))),
        8..=11 if !upper => Some(Ok(data(
            since,
            ["vrinta", "vrintn", "vrintp", "vrintm"][rounding],
            suffix,
            "",
            [registers[0], registers[2], Operand::None],
        ))),
        12..=15 => Some(Ok(data(
            since,
            ["vcvta", "vcvtn", "vcvtp", "vcvtm"][rounding],
            if upper { ".s32" } else { ".u32" },
            suffix,
            [single(destination), registers[2], Operand::None],
        ))),
        _ => None,
    }
}

// DDI 0406C.d, section A7.6 and the encodings of VLDM, VLDR, VSTM and VSTR.
fn transfer(word: u32, size: Size, thumb: bool) -> Selected {
    let [(field, bit), ..] = fields(word);
    let pre_index = word & 0x0100_0000 != 0;
    let add = word & 0x0080_0000 != 0;
    let writeback = word & 0x0020_0000 != 0;
    let load = word & 0x0010_0000 != 0;
    let base = (word >> 16 & 15) as usize;
    let immediate = word & 0xff;
    let register = size.register(field, bit);
    let upper = |used: u32| {
        matches!(register, Operand::Double(number) if number + used > 16)
            .then_some(ArmRevision::V7)
            .unwrap_or(ArmRevision::V5TE)
    };
    if pre_index && !writeback {
        if base == 15 && !load && thumb {
            return Some(Err("PC is not a base register for a Thumb VSTR"));
        }
        return Some(Ok((
            upper(1),
            Operation::Transfer {
                load,
                register,
                suffix: if size == Size::Half { ".16" } else { "" },
                base,
                add,
                offset: (immediate << if size == Size::Half { 1 } else { 2 }) as u16,
            },
        )));
    }
    if size == Size::Half {
        return None;
    }
    let decrement = match (pre_index, add) {
        (false, true) => false,
        (true, false) => true,
        // P = U = 0 holds the two-register moves, and P = U = 1 is unallocated.
        _ => return None,
    };
    let double = size == Size::Double;
    let count = if double { immediate / 2 } else { immediate };
    let last = match register {
        Operand::Double(number) | Operand::Single(number) => number + count,
        _ => return None,
    };
    if count == 0 || last > 32 || (double && count > 16) {
        return Some(Err("invalid VFP multiple transfer register list"));
    }
    if base == 15 && (writeback || thumb) {
        return Some(Err("PC is not a base register for this VFP transfer"));
    }
    // An odd count selects the deprecated FLDMX and FSTMX.
    let extended = double && immediate & 1 != 0;
    if extended && last > 16 {
        return Some(Err("invalid FLDMX or FSTMX register list"));
    }
    let stack = base == 13 && writeback && !extended && load != decrement;
    let mnemonic = match (extended, stack, load, decrement) {
        (true, _, true, false) => "fldmiax",
        (true, _, true, true) => "fldmdbx",
        (true, _, false, false) => "fstmiax",
        (true, _, false, true) => "fstmdbx",
        (_, true, true, _) => "vpop",
        (_, true, false, _) => "vpush",
        (_, _, true, false) => "vldmia",
        (_, _, true, true) => "vldmdb",
        (_, _, false, false) => "vstmia",
        (_, _, false, true) => "vstmdb",
    };
    Some(Ok((
        upper(count),
        Operation::Multiple {
            mnemonic,
            first: register,
            count,
            base: (!stack).then_some(base),
            writeback,
        },
    )))
}

/// `VFPExpandImm`. Every encoded value is exact in single precision.
fn expand_immediate(encoded: u32) -> f32 {
    let sign = encoded >> 7 & 1;
    let exponent = if encoded & 0x40 == 0 { 0x80 } else { 0x7c } | encoded >> 4 & 3;
    f32::from_bits(sign << 31 | exponent << 23 | (encoded & 15) << 19)
}
