//! Versioned resource policy passed to the restricted portable HEM child.
//!
//! The policy is deliberately independent of the native Windows helper. Its
//! compact argument form is parsed before the portable child opens a module,
//! so every file read and guest allocation observes one immutable snapshot.

use std::fmt;

pub const ARGUMENT: &str = "--hiewbie-portable-policy-v2";

pub const DEFAULT_MODULE_BYTES: u64 = 16 << 20;
pub const DEFAULT_TOTAL_MODULE_BYTES: u64 = 64 << 20;
pub const DEFAULT_MODULE_COUNT: u32 = 9;
pub const DEFAULT_MEMORY_BYTES: u64 = 64 << 20;
/// The guest's address-space ceiling when the settings name none.
///
/// The guest grows past `memory_bytes` only to hold images at their preferred
/// bases, up to this ceiling; see [`plan_guest`]. Untouched guest memory is
/// not resident, but a module can touch every page of its guest, so this is
/// also the worst-case guest memory of a module whose preferred base is
/// high. [`DEFAULT_MEMORY_BYTES`] here keeps every guest at its allocation
/// budget, and [`MAX_MEMORY_BYTES`] lets the module load where Windows would.
pub const DEFAULT_ADDRESS_SPACE_BYTES: u64 = MAX_MEMORY_BYTES;

pub const MIN_MEMORY_BYTES: u64 = 2 << 20;
pub const MAX_MODULE_BYTES: u64 = 256 << 20;
pub const MAX_TOTAL_MODULE_BYTES: u64 = 512 << 20;
pub const MAX_MODULE_COUNT: u32 = 64;
pub const MAX_MEMORY_BYTES: u64 = 1 << 30;
pub const MEMORY_ALIGNMENT: u64 = 4096;
pub const MAX_OVERRIDES: usize = 64;
/// Maximum number of files a module may create beside the open document in
/// one portable child. Each file also has the wire protocol's 4 MiB limit.
pub const MAX_DERIVED_OUTPUTS: usize = 8;

/// A guest may create a sibling output only under a simple portable leaf name.
/// The editor checks the same name again before publishing the bytes.
pub fn safe_output_leaf(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty()
        || bytes.len() > 128
        || bytes[0] == b'.'
        || bytes.last() == Some(&b'.')
        || !bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(*byte, b'.' | b'_' | b'-'))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

pub fn parse_digest(text: &str) -> Result<[u8; 32], Error> {
    digest(text)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ModuleOverride {
    pub digest: [u8; 32],
    pub module_bytes: Option<u64>,
    pub total_module_bytes: Option<u64>,
    pub module_count: Option<u32>,
    pub memory_bytes: Option<u64>,
    pub address_space_bytes: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResourcePolicy {
    pub module_bytes: u64,
    pub total_module_bytes: u64,
    pub module_count: u32,
    /// The guest's allocation budget: heaps, stacks, buffers, file views and
    /// relocated images all stay below it.
    pub memory_bytes: u64,
    /// The ceiling of the guest's address space. Above the budget, the guest
    /// holds only images at their preferred bases.
    pub address_space_bytes: u64,
    pub overrides: Vec<ModuleOverride>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EffectivePolicy {
    pub module_bytes: u64,
    pub total_module_bytes: u64,
    pub module_count: u32,
    pub memory_bytes: u64,
    /// Never below `memory_bytes`: a smaller setting leaves no room above
    /// the budget.
    pub address_space_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl Default for ResourcePolicy {
    fn default() -> Self {
        Self {
            module_bytes: DEFAULT_MODULE_BYTES,
            total_module_bytes: DEFAULT_TOTAL_MODULE_BYTES,
            module_count: DEFAULT_MODULE_COUNT,
            memory_bytes: DEFAULT_MEMORY_BYTES,
            address_space_bytes: DEFAULT_ADDRESS_SPACE_BYTES,
            overrides: Vec::new(),
        }
    }
}

impl ResourcePolicy {
    pub fn validate(&self) -> Result<(), Error> {
        validate_module_bytes(self.module_bytes, "global per-module")?;
        validate_total_bytes(self.total_module_bytes, "global aggregate")?;
        validate_module_count(self.module_count, "global")?;
        validate_memory_bytes(self.memory_bytes, "global")?;
        validate_memory_bytes(self.address_space_bytes, "global address-space")?;
        if self.total_module_bytes < self.module_bytes {
            return Err(Error(format!(
                "aggregate module limit {} bytes is smaller than the per-module limit {} bytes",
                self.total_module_bytes, self.module_bytes
            )));
        }
        if self.overrides.len() > MAX_OVERRIDES {
            return Err(Error(format!(
                "portable HEM policy has {} overrides; limit is {MAX_OVERRIDES}",
                self.overrides.len()
            )));
        }
        let mut digests = Vec::with_capacity(self.overrides.len());
        for (index, override_) in self.overrides.iter().enumerate() {
            if digests.contains(&override_.digest) {
                return Err(Error(format!(
                    "portable HEM policy override {} repeats an artifact identity",
                    index + 1
                )));
            }
            digests.push(override_.digest);
            if let Some(value) = override_.module_bytes {
                validate_module_bytes(value, "override per-module")?;
            }
            if let Some(value) = override_.total_module_bytes {
                validate_total_bytes(value, "override aggregate")?;
            }
            if let Some(value) = override_.module_count {
                validate_module_count(value, "override")?;
            }
            if let Some(value) = override_.memory_bytes {
                validate_memory_bytes(value, "override")?;
            }
            if let Some(value) = override_.address_space_bytes {
                validate_memory_bytes(value, "override address-space")?;
            }
            let effective = self.effective(&override_.digest, true);
            if effective.total_module_bytes < effective.module_bytes {
                return Err(Error(format!(
                    "portable HEM policy override {} has aggregate limit {} bytes below its per-module limit {} bytes",
                    index + 1,
                    effective.total_module_bytes,
                    effective.module_bytes
                )));
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn effective(&self, digest: &[u8; 32], primary: bool) -> EffectivePolicy {
        let override_ = self
            .overrides
            .iter()
            .find(|override_| &override_.digest == digest);
        let memory_bytes = primary
            .then(|| override_.and_then(|value| value.memory_bytes))
            .flatten()
            .unwrap_or(self.memory_bytes);
        let address_space_bytes = primary
            .then(|| override_.and_then(|value| value.address_space_bytes))
            .flatten()
            .unwrap_or(self.address_space_bytes);
        EffectivePolicy {
            module_bytes: override_
                .and_then(|value| value.module_bytes)
                .unwrap_or(self.module_bytes),
            total_module_bytes: primary
                .then(|| override_.and_then(|value| value.total_module_bytes))
                .flatten()
                .unwrap_or(self.total_module_bytes),
            module_count: primary
                .then(|| override_.and_then(|value| value.module_count))
                .flatten()
                .unwrap_or(self.module_count),
            memory_bytes,
            address_space_bytes: address_space_bytes.max(memory_bytes),
        }
    }

    pub fn encode(&self) -> Result<String, Error> {
        self.validate()?;
        let mut encoded = format!(
            "2:{0}:{1}:{2}:{3}:{4}",
            self.module_bytes,
            self.total_module_bytes,
            self.module_count,
            self.memory_bytes,
            self.address_space_bytes
        );
        for override_ in &self.overrides {
            encoded.push(';');
            for byte in override_.digest {
                use fmt::Write as _;
                write!(encoded, "{byte:02x}").expect("writing to String cannot fail");
            }
            use fmt::Write as _;
            write!(
                encoded,
                ":{}:{}:{}:{}:{}",
                override_.module_bytes.unwrap_or(0),
                override_.total_module_bytes.unwrap_or(0),
                override_.module_count.unwrap_or(0),
                override_.memory_bytes.unwrap_or(0),
                override_.address_space_bytes.unwrap_or(0)
            )
            .expect("writing to String cannot fail");
        }
        Ok(encoded)
    }

    pub fn decode(encoded: &str) -> Result<Self, Error> {
        let mut records = encoded.split(';');
        let header = records
            .next()
            .ok_or_else(|| Error("portable HEM policy is empty".into()))?;
        let mut fields = header.split(':');
        if fields.next() != Some("2") {
            return Err(Error("unsupported portable HEM policy version".into()));
        }
        let mut policy = Self {
            module_bytes: decimal(&mut fields, "per-module bytes")?,
            total_module_bytes: decimal(&mut fields, "aggregate bytes")?,
            module_count: decimal(&mut fields, "module count")?,
            memory_bytes: decimal(&mut fields, "guest memory bytes")?,
            address_space_bytes: decimal(&mut fields, "guest address-space bytes")?,
            overrides: Vec::new(),
        };
        if fields.next().is_some() {
            return Err(Error("portable HEM policy header has extra fields".into()));
        }
        for (index, record) in records.enumerate() {
            let mut fields = record.split(':');
            let digest = digest(
                fields
                    .next()
                    .ok_or_else(|| Error("portable HEM override has no identity".into()))?,
            )?;
            let module_bytes = optional_decimal(&mut fields, "override per-module bytes")?;
            let total_module_bytes = optional_decimal(&mut fields, "override aggregate bytes")?;
            let module_count = optional_decimal(&mut fields, "override module count")?;
            let memory_bytes = optional_decimal(&mut fields, "override guest memory bytes")?;
            let address_space_bytes =
                optional_decimal(&mut fields, "override guest address-space bytes")?;
            if fields.next().is_some() {
                return Err(Error(format!(
                    "portable HEM policy override {} has extra fields",
                    index + 1
                )));
            }
            policy.overrides.push(ModuleOverride {
                digest,
                module_bytes,
                total_module_bytes,
                module_count,
                memory_bytes,
                address_space_bytes,
            });
        }
        policy.validate()?;
        Ok(policy)
    }
}

/// Windows allocation granularity: a valid image base is a multiple of it.
const IMAGE_BASE_ALIGNMENT: u32 = 0x1_0000;
const PAGE_BYTES: u32 = 4096;

/// The guest memory of one portable run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuestLayout {
    /// The size of guest memory, a multiple of 4096 bytes.
    pub guest_bytes: u32,
    /// Ranges above the budget that the guest's allocators must not use,
    /// sorted and disjoint. The gaps between them hold images at their
    /// preferred bases.
    pub reserved: Vec<std::ops::Range<u32>>,
}

/// Lays out guest memory for images that prefer the given bases.
///
/// The guest's own allocations stay below `budget`. An image whose
/// preferred range is a multiple of 64 KiB, starts at or above the budget
/// and ends within `ceiling` gets room there: guest memory grows to the
/// highest such end, and everything above the budget except those ranges is
/// reserved. Other images load below the budget at their base if it is free
/// there, or relocated. `budget` and `ceiling` are page multiples; a ceiling
/// below the budget means the budget.
#[must_use]
pub fn plan_guest(budget: u32, ceiling: u32, images: &[(u32, u32)]) -> GuestLayout {
    let ceiling = ceiling.max(budget);
    let mut holes: Vec<std::ops::Range<u32>> = images
        .iter()
        .filter_map(|&(base, size)| {
            let size = size.checked_add(PAGE_BYTES - 1)? & !(PAGE_BYTES - 1);
            let end = base.checked_add(size)?;
            (size > 0
                && base.is_multiple_of(IMAGE_BASE_ALIGNMENT)
                && base >= budget
                && end <= ceiling)
                .then_some(base..end)
        })
        .collect();
    holes.sort_by_key(|hole| hole.start);
    let mut merged: Vec<std::ops::Range<u32>> = Vec::with_capacity(holes.len());
    for hole in holes {
        match merged.last_mut() {
            Some(last) if hole.start <= last.end => last.end = last.end.max(hole.end),
            _ => merged.push(hole),
        }
    }
    let guest_bytes = merged.last().map_or(budget, |hole| hole.end.max(budget));
    let mut reserved = Vec::with_capacity(merged.len() + 1);
    let mut next = budget;
    for hole in &merged {
        if next < hole.start {
            reserved.push(next..hole.start);
        }
        next = hole.end;
    }
    if next < guest_bytes {
        reserved.push(next..guest_bytes);
    }
    GuestLayout {
        guest_bytes,
        reserved,
    }
}

fn validate_module_bytes(value: u64, name: &str) -> Result<(), Error> {
    if !(1..=MAX_MODULE_BYTES).contains(&value) {
        return Err(Error(format!(
            "{name} image limit is {value} bytes; supported range is 1..={MAX_MODULE_BYTES}"
        )));
    }
    Ok(())
}

fn validate_total_bytes(value: u64, name: &str) -> Result<(), Error> {
    if !(1..=MAX_TOTAL_MODULE_BYTES).contains(&value) {
        return Err(Error(format!(
            "{name} image limit is {value} bytes; supported range is 1..={MAX_TOTAL_MODULE_BYTES}"
        )));
    }
    Ok(())
}

fn validate_module_count(value: u32, name: &str) -> Result<(), Error> {
    if !(1..=MAX_MODULE_COUNT).contains(&value) {
        return Err(Error(format!(
            "{name} module count is {value}; supported range is 1..={MAX_MODULE_COUNT}"
        )));
    }
    Ok(())
}

fn validate_memory_bytes(value: u64, name: &str) -> Result<(), Error> {
    if !(MIN_MEMORY_BYTES..=MAX_MEMORY_BYTES).contains(&value)
        || !value.is_multiple_of(MEMORY_ALIGNMENT)
    {
        return Err(Error(format!(
            "{name} guest memory is {value} bytes; supported range is {MIN_MEMORY_BYTES}..={MAX_MEMORY_BYTES} in {MEMORY_ALIGNMENT}-byte increments"
        )));
    }
    Ok(())
}

fn decimal<T: std::str::FromStr>(
    fields: &mut std::str::Split<'_, char>,
    name: &str,
) -> Result<T, Error> {
    fields
        .next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| Error(format!("portable HEM policy has no {name}")))?
        .parse()
        .map_err(|_| Error(format!("portable HEM policy has invalid {name}")))
}

fn optional_decimal<T: std::str::FromStr + Default + PartialEq>(
    fields: &mut std::str::Split<'_, char>,
    name: &str,
) -> Result<Option<T>, Error> {
    let value = decimal(fields, name)?;
    Ok((value != T::default()).then_some(value))
}

fn digest(text: &str) -> Result<[u8; 32], Error> {
    if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(Error(
            "portable HEM override identity must be 64 hexadecimal digits".into(),
        ));
    }
    let mut digest = [0; 32];
    for (index, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16)
            .map_err(|_| Error("portable HEM override identity is invalid".into()))?;
    }
    Ok(digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sibling_output_names_cannot_escape_or_alias_windows_devices() {
        for name in ["dosstub.bin", "pe.exe.pe", "section0.bin"] {
            assert!(safe_output_leaf(name), "{name}");
        }
        for name in [
            "",
            ".hidden",
            "trailing.",
            "../escape",
            "sub/file",
            "sub\\file",
            "C:escape",
            "CON.txt",
            "lpt1.bin",
            "a b",
            "á.txt",
        ] {
            assert!(!safe_output_leaf(name), "{name}");
        }
    }

    #[test]
    fn policy_round_trip_keeps_global_and_artifact_limits() {
        let policy = ResourcePolicy {
            module_bytes: 32 << 20,
            total_module_bytes: 96 << 20,
            module_count: 12,
            memory_bytes: 128 << 20,
            address_space_bytes: 512 << 20,
            overrides: vec![ModuleOverride {
                digest: [0xAB; 32],
                module_bytes: Some(48 << 20),
                total_module_bytes: Some(160 << 20),
                module_count: Some(20),
                memory_bytes: Some(256 << 20),
                address_space_bytes: Some(768 << 20),
            }],
        };
        let encoded = policy.encode().unwrap();
        assert_eq!(ResourcePolicy::decode(&encoded).unwrap(), policy);
        assert_eq!(
            policy.effective(&[0xAB; 32], true),
            EffectivePolicy {
                module_bytes: 48 << 20,
                total_module_bytes: 160 << 20,
                module_count: 20,
                memory_bytes: 256 << 20,
                address_space_bytes: 768 << 20,
            }
        );
        assert_eq!(
            policy.effective(&[0xAB; 32], false),
            EffectivePolicy {
                module_bytes: 48 << 20,
                total_module_bytes: 96 << 20,
                module_count: 12,
                memory_bytes: 128 << 20,
                address_space_bytes: 512 << 20,
            }
        );
    }

    /// The address space never ends below the budget, and a peer does not
    /// select either value.
    #[test]
    fn the_address_space_is_at_least_the_budget() {
        let policy = ResourcePolicy {
            memory_bytes: 256 << 20,
            address_space_bytes: 128 << 20,
            overrides: vec![ModuleOverride {
                digest: [1; 32],
                memory_bytes: Some(512 << 20),
                ..ModuleOverride::default()
            }],
            ..ResourcePolicy::default()
        };
        assert_eq!(
            policy.effective(&[0; 32], true).address_space_bytes,
            256 << 20
        );
        assert_eq!(
            policy.effective(&[1; 32], true).address_space_bytes,
            512 << 20
        );
        assert_eq!(
            policy.effective(&[1; 32], false).address_space_bytes,
            256 << 20
        );
        let unaligned = ResourcePolicy {
            address_space_bytes: (64 << 20) + 1,
            ..ResourcePolicy::default()
        };
        assert!(
            unaligned
                .validate()
                .unwrap_err()
                .to_string()
                .starts_with("global address-space guest memory is"),
        );
    }

    const MIB: u32 = 1 << 20;

    #[test]
    fn a_guest_without_high_images_is_its_budget() {
        for images in [
            &[][..],
            &[(0x0040_0000, 0x3000)][..],      // below the budget
            &[(0x2600_0000, 0x0001_0000)][..], // past the ceiling
            &[(0x0410_1000, 0x3000)][..],      // not on a 64 KiB boundary
            &[(0x03FF_0000, 0x0002_0000)][..], // crosses the budget
            &[(0x0400_0000, 0)][..],           // empty
            &[(0xFFFF_0000, 0x0002_0000)][..], // wraps
        ] {
            assert_eq!(
                plan_guest(64 * MIB, 512 * MIB, images),
                GuestLayout {
                    guest_bytes: 64 * MIB,
                    reserved: Vec::new()
                },
                "{images:x?}"
            );
        }
        assert_eq!(
            plan_guest(64 * MIB, 64 * MIB, &[(0x0800_0000, 0x3000)]).guest_bytes,
            64 * MIB,
            "a ceiling at the budget leaves no room above it"
        );
        assert_eq!(
            plan_guest(64 * MIB, 32 * MIB, &[(0x0800_0000, 0x3000)]).guest_bytes,
            64 * MIB
        );
    }

    #[test]
    fn a_high_image_gets_its_range_and_the_rest_is_reserved() {
        // XorBlock 1.00 prefers 26000000; its image spans 0xD000 bytes.
        assert_eq!(
            plan_guest(64 * MIB, 1024 * MIB, &[(0x2600_0000, 0xC123)]),
            GuestLayout {
                guest_bytes: 0x2600_D000,
                reserved: vec![std::ops::Range {
                    start: 64 * MIB,
                    end: 0x2600_0000,
                }],
            }
        );
        // An image that ends exactly at the ceiling fits.
        assert_eq!(
            plan_guest(64 * MIB, 0x2601_0000, &[(0x2600_0000, 0x0001_0000)]).guest_bytes,
            0x2601_0000
        );
    }

    /// Several images: gaps between them are reserved, and overlapping or
    /// adjacent ranges become one; the later image of an overlap relocates
    /// below the budget at load time.
    #[test]
    fn several_high_images_leave_reserved_gaps_between_them() {
        assert_eq!(
            plan_guest(
                64 * MIB,
                1024 * MIB,
                &[
                    (0x2A00_0000, 0x5000),
                    (0x1000_0000, 0x0002_0000),
                    (0x1001_0000, 0x0002_0000),
                    (0x1003_0000, 0x1000),
                    (0x0040_0000, 0x1000),
                ]
            ),
            GuestLayout {
                guest_bytes: 0x2A00_5000,
                reserved: vec![64 * MIB..0x1000_0000, 0x1003_1000..0x2A00_0000],
            }
        );
    }

    #[test]
    fn policy_rejects_bad_ranges_duplicates_and_versions() {
        let policy = ResourcePolicy {
            module_bytes: MAX_MODULE_BYTES + 1,
            ..ResourcePolicy::default()
        };
        assert!(
            policy
                .validate()
                .unwrap_err()
                .to_string()
                .contains("supported range")
        );

        let duplicate = ModuleOverride {
            digest: [1; 32],
            ..ModuleOverride::default()
        };
        let policy = ResourcePolicy {
            overrides: vec![duplicate, duplicate],
            ..ResourcePolicy::default()
        };
        assert!(
            policy
                .validate()
                .unwrap_err()
                .to_string()
                .contains("repeats")
        );
        // Version 1 had no address-space ceiling; version 3 does not exist.
        for encoded in ["1:1:1:1:2097152", "3:1:1:1:2097152:2097152"] {
            assert_eq!(
                ResourcePolicy::decode(encoded).unwrap_err().to_string(),
                "unsupported portable HEM policy version",
                "{encoded}"
            );
        }
        assert_eq!(
            ResourcePolicy::decode("2:1:1:1:2097152")
                .unwrap_err()
                .to_string(),
            "portable HEM policy has no guest address-space bytes"
        );
    }
}
