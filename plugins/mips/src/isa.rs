//! Sets of MIPS architectures.

pub const I1: u16 = 1 << 0;
pub const I2: u16 = 1 << 1;
pub const I3: u16 = 1 << 2;
pub const I4: u16 = 1 << 3;
pub const I5: u16 = 1 << 4;
const R1: u16 = 1 << 5;
const R2: u16 = 1 << 6;
pub const R5: u16 = 1 << 7;
const R6_32: u16 = 1 << 8;
const D1: u16 = 1 << 9;
const D2: u16 = 1 << 10;
pub const D5: u16 = 1 << 11;
/// MIPS64 Release 6.
pub const D6: u16 = 1 << 12;

pub const ALL: u16 = 0x1fff;
/// Release 6 took many encodings away or gave them another meaning.
pub const R6: u16 = R6_32 | D6;
pub const OLD: u16 = ALL & !R6;

pub const SINCE_64: u16 = D1 | D2 | D5 | D6;
pub const SINCE_64_OLD: u16 = SINCE_64 & OLD;
pub const SINCE_32: u16 = R1 | R2 | R5 | R6 | SINCE_64;
pub const SINCE_32_OLD: u16 = SINCE_32 & OLD;
pub const SINCE_2: u16 = ALL & !I1;
pub const SINCE_2_OLD: u16 = SINCE_2 & OLD;
pub const SINCE_3: u16 = SINCE_2 & !I2;
pub const SINCE_3_OLD: u16 = SINCE_3 & OLD;
pub const SINCE_4_OLD: u16 = SINCE_3_OLD & !I3;
pub const EARLY: u16 = I1 | I2 | I3;

/// Architectures with 64-bit registers.
pub const WIDE: u16 = I3 | I4 | I5 | SINCE_64;
pub const WIDE_OLD: u16 = WIDE & OLD;

pub const R2_ON: u16 = R2 | R5 | R6 | D2 | D5;
pub const R5_ON: u16 = R5 | R6 | D5;
pub const D2_ON: u16 = D2 | D5 | D6;
/// Architectures with coprocessor 3.
pub const COP3: u16 = I1 | I2 | R1;

/// Floating-point instructions of a 64-bit FPU, which MIPS32 has since
/// Release 2.
pub const LONG: u16 = WIDE | R2_ON;
pub const SINCE_4_FP: u16 = LONG & !I3;
pub const INDEXED: u16 = SINCE_4_FP & OLD;
pub const PAIRED: u16 = INDEXED & !I4;
