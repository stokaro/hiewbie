//! Sets of PowerPC processors, one bit for each `cpu=` line of the manifest.

pub const P32: u8 = 1 << 0;
pub const G4: u8 = 1 << 1;
pub const P970: u8 = 1 << 2;
pub const P8: u8 = 1 << 3;
pub const P9: u8 = 1 << 4;
pub const P10: u8 = 1 << 5;

pub const ALL: u8 = 0x3f;
/// Processors with 32-bit registers.
pub const NARROW: u8 = P32 | G4;
/// Processors with 64-bit registers.
pub const WIDE: u8 = ALL & !NARROW;
/// Processors with the vector unit.
pub const VMX: u8 = ALL & !P32;
pub const P8_ON: u8 = P8 | P9 | P10;
pub const P9_ON: u8 = P9 | P10;
/// The processors before Power ISA 2.07.
pub const TO_970: u8 = NARROW | P970;
/// Up to Power ISA 3.0.
pub const TO_P9: u8 = ALL & !P10;
