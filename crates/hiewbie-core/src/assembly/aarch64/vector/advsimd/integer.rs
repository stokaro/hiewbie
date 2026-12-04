use super::{Arrangement, scalar_register};
use crate::assembly::aarch64::{AssemblyError, operand_count, unsigned};
use crate::formats::VirtualAddress;

const BYTE: u8 = 1 << 0;
const HALF: u8 = 1 << 1;
const WORD: u8 = 1 << 2;
const DOUBLE: u8 = 1 << 3;
const BHS: u8 = BYTE | HALF | WORD;
const HS: u8 = HALF | WORD;
const BHSD: u8 = BHS | DOUBLE;

pub(in crate::assembly::aarch64) fn encode(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    match (mnemonic, operands) {
        (
            "addp" | "addv" | "saddlv" | "uaddlv" | "smaxv" | "sminv" | "umaxv" | "uminv",
            [rd, rn],
        ) => reduction(mnemonic, rd, rn),
        ("saddlp" | "uaddlp" | "sadalp" | "uadalp", [rd, rn]) => widening_pair(mnemonic, rd, rn),
        ("cmeq" | "cmge" | "cmgt" | "cmle" | "cmlt", [rd, rn, zero]) if zero.starts_with('#') => {
            unsigned(zero, 0, resolve)?;
            let opcode = match mnemonic {
                "cmeq" => 0x0e20_9800,
                "cmge" => 0x2e20_8800,
                "cmgt" => 0x0e20_8800,
                "cmle" => 0x2e20_9800,
                _ => 0x0e20_a800,
            };
            same_pair(opcode, BHSD, DOUBLE, rd, rn)
        }
        ("abs" | "neg" | "sqabs" | "sqneg" | "cls" | "clz" | "suqadd" | "usqadd", [rd, rn]) => {
            let (opcode, vector, scalar) = match mnemonic {
                "abs" => (0x0e20_b800, BHSD, DOUBLE),
                "neg" => (0x2e20_b800, BHSD, DOUBLE),
                "sqabs" => (0x0e20_7800, BHSD, BHSD),
                "sqneg" => (0x2e20_7800, BHSD, BHSD),
                "cls" => (0x0e20_4800, BHS, 0),
                "clz" => (0x2e20_4800, BHS, 0),
                "suqadd" => (0x0e20_3800, BHSD, BHSD),
                _ => (0x2e20_3800, BHSD, BHSD),
            };
            same_pair(opcode, vector, scalar, rd, rn)
        }
        (mnemonic, [rd, rn, rm]) => three_same(mnemonic, rd, rn, rm),
        _ => operand_count(),
    }
}

fn three_same(mnemonic: &str, rd: &str, rn: &str, rm: &str) -> Result<u32, AssemblyError> {
    // The upper selector bit is U; the five remaining bits select the operation.
    let (selector, vector, scalar) = match mnemonic {
        "shadd" => (0x00, BHS, 0),
        "uhadd" => (0x20, BHS, 0),
        "sqadd" => (0x01, BHSD, BHSD),
        "uqadd" => (0x21, BHSD, BHSD),
        "srhadd" => (0x02, BHS, 0),
        "urhadd" => (0x22, BHS, 0),
        "shsub" => (0x04, BHS, 0),
        "uhsub" => (0x24, BHS, 0),
        "sqsub" => (0x05, BHSD, BHSD),
        "uqsub" => (0x25, BHSD, BHSD),
        "cmgt" | "cmlt" => (0x06, BHSD, DOUBLE),
        "cmhi" | "cmlo" => (0x26, BHSD, DOUBLE),
        "cmge" | "cmle" => (0x07, BHSD, DOUBLE),
        "cmhs" | "cmls" => (0x27, BHSD, DOUBLE),
        "sshl" => (0x08, BHSD, DOUBLE),
        "ushl" => (0x28, BHSD, DOUBLE),
        "sqshl" => (0x09, BHSD, BHSD),
        "uqshl" => (0x29, BHSD, BHSD),
        "srshl" => (0x0a, BHSD, DOUBLE),
        "urshl" => (0x2a, BHSD, DOUBLE),
        "sqrshl" => (0x0b, BHSD, BHSD),
        "uqrshl" => (0x2b, BHSD, BHSD),
        "smax" => (0x0c, BHS, 0),
        "umax" => (0x2c, BHS, 0),
        "smin" => (0x0d, BHS, 0),
        "umin" => (0x2d, BHS, 0),
        "sabd" => (0x0e, BHS, 0),
        "uabd" => (0x2e, BHS, 0),
        "saba" => (0x0f, BHS, 0),
        "uaba" => (0x2f, BHS, 0),
        "add" => (0x10, BHSD, DOUBLE),
        "sub" => (0x30, BHSD, DOUBLE),
        "cmtst" => (0x11, BHSD, DOUBLE),
        "cmeq" => (0x31, BHSD, DOUBLE),
        "mla" => (0x12, BHS, 0),
        "mls" => (0x32, BHS, 0),
        "mul" => (0x13, BHS, 0),
        "pmul" => (0x33, BYTE, 0),
        "smaxp" => (0x14, BHS, 0),
        "umaxp" => (0x34, BHS, 0),
        "sminp" => (0x15, BHS, 0),
        "uminp" => (0x35, BHS, 0),
        "sqdmulh" => (0x16, HS, HS),
        "sqrdmulh" => (0x36, HS, HS),
        "addp" => (0x17, BHSD, 0),
        _ => return operand_count(),
    };

    let rd = SameShape::parse(rd)?;
    let fields = rd.fields(vector, scalar)?;
    let rn = rd.matching(rn)?;
    let rm = rd.matching(rm)?;
    let (rn, rm) = if matches!(mnemonic, "cmlo" | "cmls" | "cmlt" | "cmle") {
        (rm, rn)
    } else {
        (rn, rm)
    };
    Ok(0x0e20_0400
        | ((selector & 31) << 11)
        | ((selector >> 5) << 29)
        | fields
        | (rm << 16)
        | (rn << 5)
        | rd.register)
}

fn same_pair(
    opcode: u32,
    vector: u8,
    scalar: u8,
    rd: &str,
    rn: &str,
) -> Result<u32, AssemblyError> {
    let rd = SameShape::parse(rd)?;
    let fields = rd.fields(vector, scalar)?;
    Ok(opcode | fields | (rd.matching(rn)? << 5) | rd.register)
}

struct SameShape {
    register: u32,
    size: u32,
    lanes: Option<u32>,
}

impl SameShape {
    fn parse(text: &str) -> Result<Self, AssemblyError> {
        if text.contains('.') {
            let vector = Arrangement::parse(text)?;
            Ok(Self {
                register: vector.register,
                size: vector.size,
                lanes: Some(vector.count),
            })
        } else {
            let (register, size) = scalar_register(text)?;
            Ok(Self {
                register,
                size,
                lanes: None,
            })
        }
    }

    fn fields(&self, vector: u8, scalar: u8) -> Result<u32, AssemblyError> {
        let (allowed, class) = match self.lanes {
            Some(lanes) => (vector, u32::from(lanes << self.size == 16) << 30),
            None => (scalar, 0x5000_0000),
        };
        if allowed & (1 << self.size) == 0 {
            return Err(AssemblyError::UnsupportedForm(
                "Unsupported Advanced SIMD element width for this operation",
            ));
        }
        Ok(class | (self.size << 22))
    }

    fn matching(&self, source: &str) -> Result<u32, AssemblyError> {
        let other = Self::parse(source)?;
        if (self.lanes, self.size) != (other.lanes, other.size) {
            return Err(AssemblyError::UnsupportedForm(
                "Advanced SIMD arrangements must match",
            ));
        }
        Ok(other.register)
    }
}

fn reduction(mnemonic: &str, rd: &str, rn: &str) -> Result<u32, AssemblyError> {
    let (rd, result_size) = scalar_register(rd)?;
    let rn = Arrangement::parse(rn)?;
    if mnemonic == "addp" {
        if result_size != 3 || rn.size != 3 {
            return Err(AssemblyError::UnsupportedForm(
                "Scalar ADDP requires a D destination and a 2D source",
            ));
        }
        return Ok(0x5ef1_b800 | (rn.register << 5) | rd);
    }

    let (opcode, wider) = match mnemonic {
        "addv" => (0x0e31_b800, false),
        "smaxv" => (0x0e30_a800, false),
        "umaxv" => (0x2e30_a800, false),
        "sminv" => (0x0e31_a800, false),
        "uminv" => (0x2e31_a800, false),
        "saddlv" => (0x0e30_3800, true),
        _ => (0x2e30_3800, true),
    };
    if rn.size > 2 || rn.count < 4 || result_size != rn.size + u32::from(wider) {
        return Err(AssemblyError::UnsupportedForm(
            "Invalid source arrangement or scalar result width for this SIMD reduction",
        ));
    }
    Ok(opcode | rn.q() | (rn.size << 22) | (rn.register << 5) | rd)
}

fn widening_pair(mnemonic: &str, rd: &str, rn: &str) -> Result<u32, AssemblyError> {
    let rd = Arrangement::with_single_doubleword(rd)?;
    let rn = Arrangement::parse(rn)?;
    if rd.size != rn.size + 1 || rd.count * 2 != rn.count {
        return Err(AssemblyError::UnsupportedForm(
            "Pairwise widening requires half as many result elements of twice the source width",
        ));
    }
    let opcode = match mnemonic {
        "saddlp" => 0x0e20_2800,
        "uaddlp" => 0x2e20_2800,
        "sadalp" => 0x0e20_6800,
        _ => 0x2e20_6800,
    };
    Ok(opcode | rn.q() | (rn.size << 22) | (rn.register << 5) | rd.register)
}
