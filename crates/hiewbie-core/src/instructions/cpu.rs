//! Static inspection profiles. Keep profile selection independent of the host,
//! the file's ISA, and the compatibility decoder's recovery policy.
//! Entry IDs and evidence are recorded in docs/cpu-encodings.md.

use std::{fmt, str::FromStr};

use super::{ContributedName, DecodeMode};

pub const CPU_CATALOG_VERSION: u32 = 3;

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
    /// One Arm core revision. It applies only to that core's instruction sets.
    Arm(ArmCore),
    /// A profile that an extension's decoder declares,
    /// `<plugin>.<decoder>.<profile>`. It applies only to that architecture.
    Contributed(ContributedName),
}

impl CpuProfile {
    /// The AMD signature that the native picker offers after `amd-x87`.
    pub const AMD_PICKER: Self = Self::Amd(AmdSignature(0x0080_0F12));
    pub const EXPECTED: &'static str = "expected intel-x87, intel-90672, amd-x87, \
        amd-<CPUID signature>, amd-f<family>-m<model>-s<stepping>, x86-strict, \
        or cortex-a9, cortex-a53 or cortex-a710 with -r<variant>p<revision>, \
        or <extension>.<decoder>.<profile>";

    /// Native picker stops, by architecture. A profile outside its list,
    /// such as an AMD signature from `--cpu`, moves on to the last stop.
    pub const X86_PICKER: [Self; 5] = [
        Self::IntelX87,
        Self::Intel90672,
        Self::AmdX87,
        Self::AMD_PICKER,
        Self::X86Strict,
    ];
    pub const ARM32_PICKER: [Self; 2] = [
        Self::Arm(ArmCore::new(ArmPart::CortexA9, 2, 0)),
        Self::Arm(ArmCore::new(ArmPart::CortexA9, 3, 0)),
    ];
    pub const AARCH64_PICKER: [Self; 3] = [
        Self::Arm(ArmCore::new(ArmPart::CortexA53, 0, 4)),
        Self::Arm(ArmCore::new(ArmPart::CortexA710, 2, 0)),
        Self::Arm(ArmCore::new(ArmPart::CortexA710, 2, 1)),
    ];

    /// The next picker stop for code in `mode`; `None` turns notes off.
    #[must_use]
    pub fn next_for(current: Option<Self>, mode: Option<DecodeMode>) -> Option<Self> {
        let stops: &[Self] = match mode {
            Some(DecodeMode::Arm | DecodeMode::Thumb) => &Self::ARM32_PICKER,
            Some(DecodeMode::Aarch64) => &Self::AARCH64_PICKER,
            _ => &Self::X86_PICKER,
        };
        let Some(current) = current else {
            return stops.first().copied();
        };
        match stops.iter().position(|stop| *stop == current) {
            Some(index) => stops.get(index + 1).copied(),
            None if stops.iter().any(|stop| stop.same_architecture(current)) => {
                stops.last().copied()
            }
            None => stops.first().copied(),
        }
    }

    fn same_architecture(self, other: Self) -> bool {
        match (self, other) {
            (Self::Arm(left), Self::Arm(right)) => {
                left.part.is_aarch64() == right.part.is_aarch64()
            }
            (Self::Arm(_), _) | (_, Self::Arm(_)) => false,
            (Self::Contributed(left), Self::Contributed(right)) => {
                let architecture = |name: &ContributedName| {
                    name.as_str()
                        .rsplit_once('.')
                        .map(|(architecture, _)| architecture.to_owned())
                };
                architecture(&left) == architecture(&right)
            }
            (Self::Contributed(_), _) | (_, Self::Contributed(_)) => false,
            _ => true,
        }
    }

    /// Whether the profile describes code in this instruction set.
    pub fn applies_to(self, mode: DecodeMode) -> bool {
        match self {
            Self::Contributed(profile) => {
                matches!(mode, DecodeMode::Contributed(architecture) if profile.is_profile_of(architecture))
            }
            _ if matches!(mode, DecodeMode::Contributed(_)) => false,
            Self::Arm(core) if core.part.is_aarch64() => matches!(mode, DecodeMode::Aarch64),
            Self::Arm(_) => matches!(mode, DecodeMode::Arm | DecodeMode::Thumb),
            _ => mode.is_x86(),
        }
    }
}

impl fmt::Display for CpuProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IntelX87 => f.write_str("intel-x87"),
            Self::Intel90672 => f.write_str("intel-90672"),
            Self::AmdX87 => f.write_str("amd-x87"),
            Self::Amd(signature) => write!(f, "amd-{signature}"),
            Self::X86Strict => f.write_str("x86-strict"),
            Self::Arm(core) => write!(f, "{core}"),
            Self::Contributed(name) => f.write_str(name.as_str()),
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
            _ if value.contains('.') => ContributedName::parse_profile(value)
                .map(Self::Contributed)
                .ok_or(Self::EXPECTED),
            _ => match value.strip_prefix("amd-") {
                Some(identity) => identity.parse().map(Self::Amd),
                None => value.parse().map(Self::Arm),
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

/// Arm cores with cataloged findings. The MIDR part numbers come from each
/// core's Technical Reference Manual; see docs/cpu-encodings.md.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ArmPart {
    CortexA9,
    CortexA53,
    CortexA710,
}

impl ArmPart {
    const ALL: [Self; 3] = [Self::CortexA9, Self::CortexA53, Self::CortexA710];

    pub const fn name(self) -> &'static str {
        match self {
            Self::CortexA9 => "cortex-a9",
            Self::CortexA53 => "cortex-a53",
            Self::CortexA710 => "cortex-a710",
        }
    }

    /// Short name for narrow captions.
    pub const fn short_name(self) -> &'static str {
        match self {
            Self::CortexA9 => "A9",
            Self::CortexA53 => "A53",
            Self::CortexA710 => "A710",
        }
    }

    /// Cortex-A53 and Cortex-A710 run A64 code; Cortex-A9 runs A32 and T32.
    pub const fn is_aarch64(self) -> bool {
        !matches!(self, Self::CortexA9)
    }

    /// MIDR PartNum with implementer 0x41 (Arm).
    pub const fn part_number(self) -> u16 {
        match self {
            Self::CortexA9 => 0xC09,
            Self::CortexA53 => 0xD03,
            Self::CortexA710 => 0xD47,
        }
    }
}

/// An Arm core revision `rNpM`: MIDR Variant N and Revision M.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ArmCore {
    pub part: ArmPart,
    pub variant: u8,
    pub revision: u8,
}

impl ArmCore {
    pub const fn new(part: ArmPart, variant: u8, revision: u8) -> Self {
        Self {
            part,
            variant,
            revision,
        }
    }
}

impl fmt::Display for ArmCore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}-r{}p{}",
            self.part.name(),
            self.variant,
            self.revision
        )
    }
}

impl FromStr for ArmCore {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        // Both MIDR fields are four bits wide and written in decimal.
        fn field(text: &str) -> Option<u8> {
            let valid = !text.is_empty()
                && text.len() <= 2
                && text.bytes().all(|b| b.is_ascii_digit())
                && (text.len() == 1 || !text.starts_with('0'));
            valid
                .then(|| text.parse().ok())
                .flatten()
                .filter(|value| *value <= 15)
        }
        for part in ArmPart::ALL {
            let Some(rest) = value
                .strip_prefix(part.name())
                .and_then(|rest| rest.strip_prefix("-r"))
            else {
                continue;
            };
            let Some((variant, revision)) = rest.split_once('p') else {
                break;
            };
            if let (Some(variant), Some(revision)) = (field(variant), field(revision)) {
                return Ok(Self {
                    part,
                    variant,
                    revision,
                });
            }
            break;
        }
        Err(CpuProfile::EXPECTED)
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
            "cortex-a9-r2p0",
            "cortex-a9-r3p0",
            "cortex-a53-r0p4",
            "cortex-a710-r2p1",
            "cortex-a710-r15p15",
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
            "cortex-a9",
            "cortex-a9-r2",
            "cortex-a9-r16p0",
            "cortex-a9-r01p0",
            "cortex-a9-r2p0x",
            "cortex-a7-r0p0",
            "cortex-a53-rap0",
        ] {
            assert!(text.parse::<CpuProfile>().is_err(), "{text}");
        }
    }
}

#[cfg(test)]
mod arm_tests {
    use super::*;

    #[test]
    fn arm_cores_apply_only_to_their_instruction_sets() {
        let a9: CpuProfile = "cortex-a9-r2p0".parse().unwrap();
        let a53: CpuProfile = "cortex-a53-r0p4".parse().unwrap();
        let amd: CpuProfile = "amd-x87".parse().unwrap();
        for mode in [
            DecodeMode::X86_16,
            DecodeMode::X86_32,
            DecodeMode::X86_64,
            DecodeMode::Arm,
            DecodeMode::Thumb,
            DecodeMode::Aarch64,
            DecodeMode::Nes2a03,
        ] {
            assert_eq!(
                a9.applies_to(mode),
                matches!(mode, DecodeMode::Arm | DecodeMode::Thumb)
            );
            assert_eq!(a53.applies_to(mode), mode == DecodeMode::Aarch64);
            assert_eq!(amd.applies_to(mode), mode.is_x86());
        }
        let CpuProfile::Arm(core) = a53 else { panic!() };
        let picker = |current: Option<&str>, mode| {
            CpuProfile::next_for(current.map(|text| text.parse().unwrap()), mode)
                .map(|profile| profile.to_string())
        };
        let a64 = Some(DecodeMode::Aarch64);
        assert_eq!(picker(None, a64).as_deref(), Some("cortex-a53-r0p4"));
        assert_eq!(
            picker(Some("cortex-a53-r0p4"), a64).as_deref(),
            Some("cortex-a710-r2p0")
        );
        assert_eq!(picker(Some("cortex-a710-r2p1"), a64), None);
        // A revision from --cpu moves on; an x86 profile starts the A64 list.
        assert_eq!(
            picker(Some("cortex-a53-r0p1"), a64).as_deref(),
            Some("cortex-a710-r2p1")
        );
        assert_eq!(
            picker(Some("amd-x87"), a64).as_deref(),
            Some("cortex-a53-r0p4")
        );
        assert_eq!(
            picker(Some("cortex-a9-r2p0"), a64).as_deref(),
            Some("cortex-a53-r0p4")
        );
        let thumb = Some(DecodeMode::Thumb);
        assert_eq!(picker(None, thumb).as_deref(), Some("cortex-a9-r2p0"));
        assert_eq!(picker(Some("cortex-a9-r3p0"), thumb), None);
        assert_eq!(
            picker(Some("cortex-a53-r0p4"), thumb).as_deref(),
            Some("cortex-a9-r2p0")
        );
        for mode in [None, Some(DecodeMode::X86_32), Some(DecodeMode::Nes2a03)] {
            assert_eq!(picker(None, mode).as_deref(), Some("intel-x87"));
            assert_eq!(
                picker(Some("amd-830f10"), mode).as_deref(),
                Some("x86-strict")
            );
            assert_eq!(
                picker(Some("cortex-a9-r2p0"), mode).as_deref(),
                Some("intel-x87")
            );
        }
        assert_eq!(
            (core.part.part_number(), core.variant, core.revision),
            (0xD03, 0, 4)
        );
    }
}
