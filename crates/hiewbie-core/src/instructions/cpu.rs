//! Static inspection profiles. Keep profile selection independent of the host,
//! the file's ISA, and the compatibility decoder's recovery policy.
//! Entry IDs and evidence are recorded in docs/cpu-encodings.md.

use std::{fmt, str::FromStr};

pub const CPU_CATALOG_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CpuProfile {
    /// Intel SDM compatibility behavior, without a model-specific claim.
    IntelX87,
    /// Only model-specific findings for the selected processor signature.
    Intel90672,
    /// Leave cataloged reserved forms unknown.
    X86Strict,
}

impl fmt::Display for CpuProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::IntelX87 => "intel-x87",
            Self::Intel90672 => "intel-90672",
            Self::X86Strict => "x86-strict",
        })
    }
}

impl FromStr for CpuProfile {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "intel-x87" => Ok(Self::IntelX87),
            "intel-90672" => Ok(Self::Intel90672),
            "x86-strict" => Ok(Self::X86Strict),
            _ => Err("expected intel-x87, intel-90672, or x86-strict"),
        }
    }
}

/// A catalog entry and its display text. Never part of editable assembly.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CpuNote {
    pub entry: &'static str,
    pub comment: &'static str,
}
