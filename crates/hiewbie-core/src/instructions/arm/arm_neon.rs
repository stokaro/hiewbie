//! A32 and T32 Advanced SIMD data processing and structure transfers.
//! See Arm DDI 0406C.d, sections A7.4 and A7.7.

use yaxpeax_arm::armv7::ConditionCode;

mod immediate;
mod misc;
mod structure;

pub(super) enum NeonInstruction {
    Vector(VectorOperation),
    Immediate(immediate::ImmediateOperation),
    Misc(misc::MiscOperation),
    Structure(structure::StructureTransfer),
}

impl NeonInstruction {
    pub(super) fn render(&self, condition: ConditionCode) -> String {
        match self {
            Self::Vector(operation) => operation.render(condition),
            Self::Immediate(operation) => operation.render(condition),
            Self::Misc(operation) => operation.render(condition),
            Self::Structure(transfer) => transfer.render(condition),
        }
    }

    pub(super) fn allowed_in_thumb_it(&self) -> bool {
        match self {
            Self::Vector(operation) => {
                !operation.mnemonic.starts_with("sha")
                    && !matches!(operation.mnemonic, "vmaxnm" | "vminnm")
            }
            Self::Misc(operation) => operation.allowed_in_thumb_it,
            Self::Immediate(_) | Self::Structure(_) => true,
        }
    }
}

pub(super) struct VectorOperation {
    mnemonic: &'static str,
    suffix: &'static str,
    register: char,
    operands: [u32; 3],
    move_alias: bool,
}

impl VectorOperation {
    pub(super) fn render(&self, condition: ConditionCode) -> String {
        let Self {
            mnemonic,
            suffix,
            register,
            operands: [destination, first, second],
            move_alias,
        } = self;
        if *move_alias {
            format!("vmov{condition} {register}{destination}, {register}{first}")
        } else {
            format!(
                "{mnemonic}{condition}{suffix} {register}{destination}, {register}{first}, {register}{second}"
            )
        }
    }
}

pub(super) fn decode(bytes: &[u8], thumb: bool) -> Option<Result<NeonInstruction, &'static str>> {
    let word = u32::from_le_bytes(bytes.try_into().ok()?);
    let word = if thumb { word.rotate_left(16) } else { word };
    let transfer_prefix = if thumb { 0xf900_0000 } else { 0xf400_0000 };
    if word & 0xff10_0000 == transfer_prefix {
        return structure::decode(word).map(|result| result.map(NeonInstruction::Structure));
    }
    let misc_prefix = if thumb { 0xffb0_0000 } else { 0xf3b0_0000 };
    if word & 0xffb0_0810 == misc_prefix {
        return misc::decode(word).map(|result| result.map(NeonInstruction::Misc));
    }
    let (immediate_mask, immediate_prefix) = if thumb {
        (0xef80_0010, 0xef80_0010)
    } else {
        (0xfe80_0010, 0xf280_0010)
    };
    if word & immediate_mask == immediate_prefix {
        let u = word >> if thumb { 28 } else { 24 } & 1;
        return immediate::decode(word, u).map(|result| result.map(NeonInstruction::Immediate));
    }
    decode_same_length(word, thumb).map(|result| result.map(NeonInstruction::Vector))
}

fn decode_same_length(word: u32, thumb: bool) -> Option<Result<VectorOperation, &'static str>> {
    let unsigned = if thumb {
        if word & 0xef80_0000 != 0xef00_0000 {
            return None;
        }
        word >> 28 & 1
    } else {
        if word & 0xfe80_0000 != 0xf200_0000 {
            return None;
        }
        word >> 24 & 1
    };

    let opcode = word >> 8 & 15;
    let secondary = word >> 4 & 1;
    let size = (word >> 20 & 3) as usize;
    let integer = [".i8", ".i16", ".i32", ".i64"];
    let signed = [".s8", ".s16", ".s32", ".s64"];
    let signedness = if unsigned == 0 {
        signed
    } else {
        [".u8", ".u16", ".u32", ".u64"]
    };
    let float = if size & 1 == 0 { ".f32" } else { ".f16" };

    // Bits U and size also select operations in the bitwise and floating-point
    // groups. Keep selectors outside the implemented encodings for the backend.
    let (mnemonic, suffix) = match (opcode, secondary, unsigned, size >> 1) {
        (0, 0, _, _) => ("vhadd", signedness[..3].get(size)),
        (0, 1, _, _) => ("vqadd", signedness.get(size)),
        (1, 0, _, _) => ("vrhadd", signedness[..3].get(size)),
        (1, 1, 0, _) => (["vand", "vbic", "vorr", "vorn"][size], Some(&"")),
        (1, 1, 1, _) => (["veor", "vbsl", "vbit", "vbif"][size], Some(&"")),
        (2, 0, _, _) => ("vhsub", signedness[..3].get(size)),
        (2, 1, _, _) => ("vqsub", signedness.get(size)),
        (3, 0, _, _) => ("vcgt", signedness[..3].get(size)),
        (3, 1, _, _) => ("vcge", signedness[..3].get(size)),
        (4, 0, _, _) => ("vshl", signedness.get(size)),
        (4, 1, _, _) => ("vqshl", signedness.get(size)),
        (5, 0, _, _) => ("vrshl", signedness.get(size)),
        (5, 1, _, _) => ("vqrshl", signedness.get(size)),
        (6, 0, _, _) => ("vmax", signedness[..3].get(size)),
        (6, 1, _, _) => ("vmin", signedness[..3].get(size)),
        (7, 0, _, _) => ("vabd", signedness[..3].get(size)),
        (7, 1, _, _) => ("vaba", signedness[..3].get(size)),
        (8, 0, 0, _) => ("vadd", integer.get(size)),
        (8, 0, 1, _) => ("vsub", integer.get(size)),
        (8, 1, 0, _) => ("vtst", [".8", ".16", ".32"].get(size)),
        (8, 1, 1, _) => ("vceq", integer[..3].get(size)),
        (9, 0, 0, _) => ("vmla", integer[..3].get(size)),
        (9, 0, 1, _) => ("vmls", integer[..3].get(size)),
        (9, 1, 0, _) => ("vmul", integer[..3].get(size)),
        (9, 1, 1, _) => ("vmul", (size == 0).then_some(&".p8")),
        (10, 0, _, _) => ("vpmax", signedness[..3].get(size)),
        (10, 1, _, _) => ("vpmin", signedness[..3].get(size)),
        (11, 0, 0, _) => (
            "vqdmulh",
            signed.get(size).filter(|_| matches!(size, 1 | 2)),
        ),
        (11, 0, 1, _) => (
            "vqrdmulh",
            signed.get(size).filter(|_| matches!(size, 1 | 2)),
        ),
        (11, 1, 0, _) => ("vpadd", integer[..3].get(size)),
        (11, 1, 1, _) => (
            "vqrdmlah",
            signed.get(size).filter(|_| matches!(size, 1 | 2)),
        ),
        (12, 0, 0, _) => (["sha1c", "sha1p", "sha1m", "sha1su0"][size], Some(&".32")),
        (12, 0, 1, _) => (
            *["sha256h", "sha256h2", "sha256su1"].get(size)?,
            Some(&".32"),
        ),
        (12, 1, 0, 0) => ("vfma", Some(&float)),
        (12, 1, 0, 1) => ("vfms", Some(&float)),
        (12, 1, 1, _) => (
            "vqrdmlsh",
            signed.get(size).filter(|_| matches!(size, 1 | 2)),
        ),
        (13, 0, 0, 0) => ("vadd", Some(&float)),
        (13, 0, 0, 1) => ("vsub", Some(&float)),
        (13, 0, 1, 0) => ("vpadd", Some(&float)),
        (13, 0, 1, 1) => ("vabd", Some(&float)),
        (13, 1, 0, 0) => ("vmla", Some(&float)),
        (13, 1, 0, 1) => ("vmls", Some(&float)),
        (13, 1, 1, 0) => ("vmul", Some(&float)),
        (14, 0, 0, 0) => ("vceq", Some(&float)),
        (14, 0, 1, 0) => ("vcge", Some(&float)),
        (14, 0, 1, 1) => ("vcgt", Some(&float)),
        (14, 1, 1, 0) => ("vacge", Some(&float)),
        (14, 1, 1, 1) => ("vacgt", Some(&float)),
        (15, 0, 0, 0) => ("vmax", Some(&float)),
        (15, 0, 0, 1) => ("vmin", Some(&float)),
        (15, 0, 1, 0) => ("vpmax", Some(&float)),
        (15, 0, 1, 1) => ("vpmin", Some(&float)),
        (15, 1, 0, 0) => ("vrecps", Some(&float)),
        (15, 1, 0, 1) => ("vrsqrts", Some(&float)),
        (15, 1, 1, 0) => ("vmaxnm", Some(&float)),
        (15, 1, 1, 1) => ("vminnm", Some(&float)),
        _ => return None,
    };
    let Some(&suffix) = suffix else {
        return Some(Err("invalid Advanced SIMD element size"));
    };
    let quad = word & 0x40 != 0;
    let mut operands = [
        (word >> 12 & 15) | (word >> 18 & 16),
        (word >> 16 & 15) | (word >> 3 & 16),
        (word & 15) | (word >> 1 & 16),
    ];
    if quad {
        if operands.iter().any(|operand| operand & 1 != 0) {
            return Some(Err("invalid Advanced SIMD Q register encoding"));
        }
        if matches!(mnemonic, "vpadd" | "vpmin" | "vpmax") {
            return Some(Err("Advanced SIMD pairwise operation requires D registers"));
        }
        operands = operands.map(|register| register >> 1);
    } else if opcode == 12 && secondary == 0 {
        return Some(Err("Advanced SIMD SHA operation requires Q registers"));
    }
    if matches!(opcode, 4 | 5) {
        operands.swap(1, 2);
    }
    Some(Ok(VectorOperation {
        mnemonic,
        suffix,
        register: if quad { 'q' } else { 'd' },
        operands,
        move_alias: mnemonic == "vorr" && operands[1] == operands[2],
    }))
}
