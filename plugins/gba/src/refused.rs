//! Encodings that are no instruction of ARMv4T, with the reason, and the ones
//! whose result the manual leaves open. The first versions of the later
//! instructions follow the ARM Architecture Reference Manual (ARM DDI 0100 and
//! DDI 0406).

use super::{PC, bit, bits};

const V5T: &str = "requires ARMv5T";
const V5TE: &str = "requires ARMv5TE";
const V5TEJ: &str = "requires ARMv5TEJ";
const V6: &str = "requires ARMv6";
const V6K: &str = "requires ARMv6K";
const V6T2: &str = "requires ARMv6T2";
const V7: &str = "requires ARMv7";
const V8: &str = "requires ARMv8";
/// The manual gives no result for the registers of the instruction.
const OPERANDS: &str = "unpredictable operands";
const SYSTEM: &str = "undefined CP15 operation";

/// The A32 encodings that a later version uses: a mask, its value and the
/// version. [`media`] has the instructions in the undefined space of ARMv4T.
const LATER: [(u32, u32, &str); 36] = [
    (0x0fff_fff0, 0x012f_ff30, V5T),   // BLX
    (0x0fff_0ff0, 0x016f_0f10, V5T),   // CLZ
    (0xfff0_00f0, 0xe120_0070, V5T),   // BKPT
    (0x0f90_0ff0, 0x0100_0050, V5TE),  // QADD, QSUB, QDADD, QDSUB
    (0x0ff0_f090, 0x0160_0080, V5TE),  // SMULxy
    (0x0ff0_f0b0, 0x0120_00a0, V5TE),  // SMULWy
    (0x0ff0_00b0, 0x0120_0080, V5TE),  // SMLAWy
    (0x0fb0_0090, 0x0100_0080, V5TE),  // SMLAxy, SMLALxy
    (0x0f10_10d0, 0x0100_00d0, V5TE),  // LDRD, STRD
    (0x0f30_10d0, 0x0000_00d0, V5TE),  // LDRD, STRD, post-indexed
    (0x0fe0_0000, 0x0c40_0000, V5TE),  // MCRR, MRRC
    (0x0fff_fff0, 0x012f_ff20, V5TEJ), // BXJ
    (0x0ff0_00f0, 0x0040_0090, V6),    // UMAAL
    (0x0ff0_0fff, 0x0190_0f9f, V6),    // LDREX
    (0x0ff0_0ff0, 0x0180_0f90, V6),    // STREX
    (0x0ff0_0fff, 0x01b0_0f9f, V6K),   // LDREXD
    (0x0fd0_0fff, 0x01d0_0f9f, V6K),   // LDREXB, LDREXH
    (0x0ff0_0ff0, 0x01a0_0f90, V6K),   // STREXD
    (0x0fd0_0ff0, 0x01c0_0f90, V6K),   // STREXB, STREXH
    (0x0fff_fff0, 0x0160_0070, V6K),   // SMC
    (0x0ff0_00f0, 0x0060_0090, V6T2),  // MLS
    (0x0fb0_0000, 0x0300_0000, V6T2),  // MOVW, MOVT
    (0x0f70_00f0, 0x0060_00b0, V6T2),  // STRHT, immediate
    (0x0f70_0ff0, 0x0020_00b0, V6T2),  // STRHT
    (0x0f70_00f0, 0x0070_00b0, V6T2),  // LDRHT, immediate
    (0x0f70_0ff0, 0x0030_00b0, V6T2),  // LDRHT
    (0x0f70_00d0, 0x0070_00d0, V6T2),  // LDRSBT, LDRSHT, immediate
    (0x0f70_0fd0, 0x0030_00d0, V6T2),  // LDRSBT, LDRSHT
    (0xfff0_00f0, 0xe140_0070, V7),    // HVC
    (0x0fff_ffff, 0x0160_006e, V7),    // ERET
    (0xfff0_00f0, 0xe100_0070, V8),    // HLT
    (0xff90_0df0, 0xe100_0040, V8),    // CRC32, CRC32C
    (0x0f90_0fff, 0x0190_0c9f, V8),    // LDA, LDAB, LDAH
    (0x0f90_fff0, 0x0180_fc90, V8),    // STL, STLB, STLH
    (0x0f90_0fff, 0x0190_0e9f, V8),    // LDAEX and its sizes
    (0x0f90_0ff0, 0x0180_0e90, V8),    // STLEX and its sizes
];

/// The fields that should be 0 and the ones that should be 1, for the mask and
/// value of an instruction.
const SHOULD_BE: [(u32, u32, u32, u32); 10] = [
    (0x0fb0_00f0, 0x0100_0000, 0x0000_0f0f, 0x000f_0000), // MRS
    (0x0fb0_00f0, 0x0120_0000, 0x0000_0f00, 0x0000_f000), // MSR
    (0x0fb0_0000, 0x0320_0000, 0, 0x0000_f000),           // MSR, immediate
    (0x0ff0_00f0, 0x0120_0010, 0, 0x000f_ff00),           // BX
    (0x0fe0_00f0, 0x0000_0090, 0x0000_f000, 0),           // MUL
    (0x0fb0_00f0, 0x0100_0090, 0x0000_0f00, 0),           // SWP
    (0x0e40_00f0, 0x0000_00b0, 0x0000_0f00, 0),           // LDRH, STRH
    (0x0e40_00d0, 0x0000_00d0, 0x0000_0f00, 0),           // LDRSB, LDRSH
    (0x0d90_0000, 0x0110_0000, 0x0000_f000, 0),           // TST, TEQ, CMP, CMN
    (0x0da0_0000, 0x01a0_0000, 0x000f_0000, 0),           // MOV, MVN
];

/// Why an A32 word is no instruction of ARMv4T. `None` also for a word that no
/// version uses.
pub fn arm(word: u32) -> Option<&'static str> {
    if bits(word, 25, 3) == 3 && bit(word, 4) {
        return media(word);
    }
    LATER
        .iter()
        .find(|(mask, value, _)| word & mask == *value)
        .map(|(.., version)| *version)
        .or_else(|| operands(word))
}

/// The version that added a media instruction.
fn media(word: u32) -> Option<&'static str> {
    match (bits(word, 20, 5), bits(word, 5, 3)) {
        // The parallel additions and subtractions.
        (1..=3 | 5..=7, 0..=4 | 7) => Some(V6),
        // PKHBT and PKHTB, SEL, and the extensions with an addition.
        (8, 0 | 2 | 4 | 6 | 5) => Some(V6),
        (8 | 10 | 11 | 12 | 14 | 15, 3) => Some(V6),
        // SSAT, USAT, SSAT16, USAT16, REV, REV16, REVSH and RBIT.
        (10 | 11 | 14 | 15, 0 | 2 | 4 | 6) | (10 | 11 | 14, 1) | (11 | 15, 5) => Some(V6),
        (15, 1) => Some(V6T2),
        // SMLAD, SMLSD, SMLALD, SMLSLD, SMMLA, SMMLS and USADA8.
        (16 | 20, 0..=3) | (21, 0 | 1 | 6 | 7) | (24, 0) => Some(V6),
        // SDIV and UDIV.
        (17 | 19, 0) => Some(V7),
        // The bit fields.
        (26 | 27 | 30 | 31, 2 | 6) | (28 | 29, 0 | 4) => Some(V6T2),
        _ => None,
    }
}

/// Why the manual does not define what an instruction does with its operands.
fn operands(word: u32) -> Option<&'static str> {
    let register = |low| bits(word, low, 4);
    let (first, second, third, last) = (register(16), register(12), register(8), register(0));
    let (index, writeback, load) = (bit(word, 24), bit(word, 21), bit(word, 20));
    // A base that is written back is neither PC nor the other register. Before
    // ARMv6 it is not the offset register either.
    let changed = !index || writeback;
    let written = changed && (first == PC || first == second);
    let offset = last == PC || changed && first == last;
    let status = bits(word, 23, 2) == 2 && !load;
    let refused = match bits(word, 25, 3) {
        0 if bit(word, 4) && bit(word, 7) => match (bits(word, 5, 2), index) {
            // MUL has no second register.
            (0, false) => {
                let long = bit(word, 23);
                [first, third, last].contains(&PC)
                    || second == PC && (long || writeback)
                    || long && first == second
            }
            (0, true) => [first, second, last].contains(&PC) || first == second || first == last,
            _ => second == PC || written || !bit(word, 22) && offset,
        },
        // MSR with a register, and MRS.
        0 if status && bits(word, 4, 4) == 0 => {
            if writeback {
                last == PC || first == 0
            } else {
                second == PC
            }
        }
        0 if status => false,
        // A shift by a register. A comparison has no result, and MOV and MVN
        // have no first operand.
        0 if bit(word, 4) => {
            let operation = bits(word, 21, 4);
            [third, last].contains(&PC)
                || first == PC && !matches!(operation, 13 | 15)
                || second == PC && !(8..12).contains(&operation)
        }
        2 | 3 => {
            let user = !index && writeback;
            bit(word, 25) && offset || second == PC && (bit(word, 22) || load && user) || written
        }
        4 => {
            let returns = load && bit(word, 15);
            bits(word, 0, 16) == 0 || first == PC || writeback && bit(word, 22) && !returns
        }
        6 if third == 15 => return Some(SYSTEM),
        6 => first == PC && writeback,
        7 if !index && !bit(word, 4) => return (third == 15).then_some(SYSTEM),
        // MCR with PC.
        7 => !index && !load && second == PC,
        _ => false,
    };
    refused.then_some(OPERANDS)
}

/// Whether an A32 instruction runs but the manual leaves its result open: for
/// wrong should-be bits, and for a multiplication whose first operand is also a
/// result.
pub fn is_unpredictable(word: u32) -> bool {
    let operand = bits(word, 0, 4);
    if word & 0x0f00_00f0 == 0x0000_0090
        && (operand == bits(word, 16, 4) || bit(word, 23) && operand == bits(word, 12, 4))
    {
        return true;
    }
    // Multiplications and halfwords share bits with data processing.
    let extra = word & 0x0200_0090 == 0x90;
    let data = SHOULD_BE.len() - 2;
    SHOULD_BE
        .iter()
        .enumerate()
        .find(|(row, (mask, value, ..))| word & mask == *value && !(extra && *row >= data))
        .is_some_and(|(_, (.., zero, one))| word & zero != 0 || !word & one != 0)
}

/// Why a Thumb halfword is no instruction of ARMv4T. `pc` is what the
/// instruction reads from PC.
pub fn thumb(half: u32, pc: u32) -> Option<&'static str> {
    match half {
        0x4400..=0x46ff if bits(half, 6, 2) == 0 => Some(match bits(half, 8, 2) {
            0 => V6T2,
            1 => OPERANDS,
            _ => V6,
        }),
        0x4500..=0x45ff if bits(half, 7, 1) << 3 | bits(half, 0, 3) == PC => Some(OPERANDS),
        0x4700..=0x47ff if half & 7 != 0 => Some(OPERANDS),
        0x4778 if pc & 3 != 0 => Some("BX PC needs a word-aligned address"),
        0x47f8 => Some(OPERANDS),
        // BLX, BKPT and the suffix of BLX.
        0x4780..=0x47ff | 0xbe00..=0xbeff | 0xe800..=0xefff => Some(V5T),
        // SXTH, SXTB, UXTH, UXTB, SETEND, CPS, REV, REV16 and REVSH.
        0xb200..=0xb2ff | 0xba00..=0xba7f | 0xbac0..=0xbaff => Some(V6),
        0xb650 | 0xb658 | 0xb661..=0xb667 | 0xb671..=0xb677 => Some(V6),
        // CBZ and CBNZ, and the hints and IT.
        0xb100..=0xb1ff | 0xb300..=0xb3ff | 0xb900..=0xb9ff | 0xbb00..=0xbbff => Some(V6T2),
        0xbf00..=0xbfff => Some(V6T2),
        // SETPAN and HLT.
        0xb610 | 0xb618 | 0xba80..=0xbabf => Some(V8),
        // An empty register list.
        0xb400 | 0xbc00 => Some(OPERANDS),
        0xc000..=0xcfff if half & 0xff == 0 => Some(OPERANDS),
        _ => None,
    }
}
