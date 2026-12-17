//! Static inspection profiles. Keep profile selection independent of the host,
//! the file's ISA, and the compatibility decoder's recovery policy.
//! Entry IDs and evidence are recorded in docs/cpu-encodings.md.

use std::{fmt, str::FromStr};

pub const CPU_CATALOG_VERSION: u32 = 2;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CpuProfile {
    /// Intel SDM compatibility behavior, without a model-specific claim.
    IntelX87,
    /// Only model-specific findings for the selected processor signature.
    Intel90672,
    /// AMD opcode-map classification, without a model-specific claim.
    AmdX87,
    /// AMD architectural findings plus those qualified for one signature.
    Amd(AmdSignature),
    /// Leave cataloged reserved forms unknown.
    X86Strict,
}

impl CpuProfile {
    /// The AMD signature that the native picker offers after `amd-x87`.
    pub const AMD_PICKER: Self = Self::Amd(AmdSignature(0x0080_0F12));
    pub const EXPECTED: &'static str = "expected intel-x87, intel-90672, amd-x87, \
        amd-<CPUID signature>, amd-f<family>-m<model>-s<stepping>, or x86-strict";
}

impl fmt::Display for CpuProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IntelX87 => f.write_str("intel-x87"),
            Self::Intel90672 => f.write_str("intel-90672"),
            Self::AmdX87 => f.write_str("amd-x87"),
            Self::Amd(signature) => write!(f, "amd-{signature}"),
            Self::X86Strict => f.write_str("x86-strict"),
        }
    }
}

impl FromStr for CpuProfile {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "intel-x87" => Ok(Self::IntelX87),
            "intel-90672" => Ok(Self::Intel90672),
            "amd-x87" => Ok(Self::AmdX87),
            "x86-strict" => Ok(Self::X86Strict),
            _ => match value.strip_prefix("amd-") {
                Some(identity) => identity.parse().map(Self::Amd),
                None => Err(Self::EXPECTED),
            },
        }
    }
}

/// The AMD processor signature from CPUID Fn0000_0001_EAX.
///
/// AMD64 APM Vol. 3 (24594 Rev 3.39, §E.3.2) reserves bits 31:28 and 15:12.
/// ExtFamily and ExtModel are reserved unless BaseFamily is Fh. Only valid
/// encodings are representable, so each one has a single display form.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct AmdSignature(u32);

impl AmdSignature {
    const RESERVED: u32 = 0xF000_F000;

    /// Validate a raw signature. Reserved fields must be zero.
    pub const fn new(eax: u32) -> Result<Self, &'static str> {
        if eax & Self::RESERVED != 0 {
            return Err("AMD signature bits 31:28 and 15:12 are reserved");
        }
        if (eax >> 8) & 0xF != 0xF && eax & 0x0FFF_0000 != 0 {
            return Err("AMD ExtFamily and ExtModel are reserved unless BaseFamily is Fh");
        }
        Ok(Self(eax))
    }

    /// Encode a displayed family, model and stepping.
    pub const fn from_parts(family: u16, model: u8, stepping: u8) -> Result<Self, &'static str> {
        if stepping > 0xF {
            return Err("AMD stepping must be 0h through Fh");
        }
        let stepping = stepping as u32;
        if family < 0xF {
            if model > 0xF {
                return Err("AMD models above Fh need family Fh or later");
            }
            return Ok(Self(
                ((family as u32) << 8) | ((model as u32) << 4) | stepping,
            ));
        }
        let extended = family - 0xF;
        if extended > 0xFF {
            return Err("AMD family must be at most 10Eh");
        }
        Ok(Self(
            ((extended as u32) << 20)
                | (((model >> 4) as u32) << 16)
                | (0xF << 8)
                | (((model & 0xF) as u32) << 4)
                | stepping,
        ))
    }

    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn family(self) -> u16 {
        let base = ((self.0 >> 8) & 0xF) as u16;
        if base == 0xF {
            base + ((self.0 >> 20) & 0xFF) as u16
        } else {
            base
        }
    }

    pub const fn model(self) -> u8 {
        (((self.0 >> 12) & 0xF0) | ((self.0 >> 4) & 0xF)) as u8
    }

    pub const fn stepping(self) -> u8 {
        (self.0 & 0xF) as u8
    }
}

impl fmt::Display for AmdSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:x}", self.0)
    }
}

impl FromStr for AmdSignature {
    type Err = &'static str;

    /// Accept the raw hexadecimal signature, such as `800f12`, or the
    /// displayed fields in hexadecimal, such as `f17-m01-s2`.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        fn hex(field: &str, digits: usize) -> Option<u32> {
            if field.is_empty()
                || field.len() > digits
                || !field.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return None;
            }
            u32::from_str_radix(field, 16).ok()
        }
        let tagged = |field: Option<&str>, tag: char, digits| {
            field
                .and_then(|text| text.strip_prefix(tag))
                .and_then(|text| hex(text, digits))
        };
        let fields: Vec<&str> = value.split('-').collect();
        match fields[..] {
            [raw] => Self::new(hex(raw, 8).ok_or(CpuProfile::EXPECTED)?),
            [family, model, stepping] => match (
                tagged(Some(family), 'f', 3),
                tagged(Some(model), 'm', 2),
                tagged(Some(stepping), 's', 1),
            ) {
                (Some(family), Some(model), Some(stepping)) => {
                    Self::from_parts(family as u16, model as u8, stepping as u8)
                }
                _ => Err(CpuProfile::EXPECTED),
            },
            _ => Err(CpuProfile::EXPECTED),
        }
    }
}

/// A catalog entry and its display text. Never part of editable assembly.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CpuNote {
    pub entry: &'static str,
    pub comment: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amd_signatures_follow_the_extended_field_rules() {
        for (raw, family, model, stepping) in [
            (0x0080_0F12, 0x17, 0x01, 2),
            (0x0083_0F10, 0x17, 0x31, 0),
            (0x0002_0F32, 0x0F, 0x23, 2),
            (0x0000_058C, 0x05, 0x08, 0xC),
            (0x0FFF_0FFF, 0x10E, 0xFF, 0xF),
        ] {
            let signature = AmdSignature::new(raw).unwrap();
            assert_eq!(
                (signature.family(), signature.model(), signature.stepping()),
                (family, model, stepping),
                "{raw:08x}"
            );
        }
        // Reserved bits, and extended fields below family Fh.
        for raw in [
            0x1080_0F12,
            0x8000_0000,
            0x0080_1F12,
            0x0080_8F12,
            0x0010_0582,
            0x0001_0582,
        ] {
            assert!(AmdSignature::new(raw).is_err(), "{raw:08x}");
        }
    }

    #[test]
    fn amd_parts_and_signatures_round_trip() {
        for (family, model, stepping, raw) in [
            (0x17, 0x01, 2, 0x0080_0F12),
            (0x17, 0x08, 2, 0x0080_0F82),
            (0x17, 0x31, 0, 0x0083_0F10),
            (0x19, 0xA0, 2, 0x00AA_0F02),
            (0x0F, 0x23, 2, 0x0002_0F32),
            (0x06, 0x0A, 0, 0x0000_06A0),
        ] {
            let signature = AmdSignature::from_parts(family, model, stepping).unwrap();
            assert_eq!(signature.raw(), raw);
            let text = format!("f{family:x}-m{model:02x}-s{stepping:x}");
            assert_eq!(text.parse::<AmdSignature>().unwrap(), signature);
            assert_eq!(
                signature.to_string().parse::<AmdSignature>().unwrap(),
                signature
            );
        }
        assert!(AmdSignature::from_parts(0x6, 0x10, 0).is_err());
        assert!(AmdSignature::from_parts(0x10F, 0, 0).is_err());
        assert!(AmdSignature::from_parts(0x17, 0, 0x10).is_err());
    }

    #[test]
    fn profile_names_are_canonical_and_reversible() {
        for text in [
            "intel-x87",
            "intel-90672",
            "amd-x87",
            "amd-800f12",
            "amd-830f10",
            "amd-58c",
            "x86-strict",
        ] {
            assert_eq!(text.parse::<CpuProfile>().unwrap().to_string(), text);
        }
        assert_eq!(
            "amd-f17-m01-s2".parse::<CpuProfile>().unwrap(),
            CpuProfile::AMD_PICKER
        );
        assert_eq!(
            "amd-00800F12".parse::<CpuProfile>().unwrap().to_string(),
            "amd-800f12"
        );
        for text in [
            "amd",
            "amd-",
            "amd-x86",
            "amd-0x800f12",
            "amd-100800f12",
            "amd-10800f12",
            "amd-f17-m01",
            "amd-f17-m100-s2",
            "amd-17-01-2",
            "amd-f17-m01-s2-x",
            "intel-800f12",
            "AMD-x87",
        ] {
            assert!(text.parse::<CpuProfile>().is_err(), "{text}");
        }
    }
}
