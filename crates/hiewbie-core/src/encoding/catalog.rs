//! Versioned, portable encoding catalog. IDs describe mappings, never host locales.

/// Data schema version of the checked-in native encoding catalog.
pub const CATALOG_VERSION: u32 = 1;

/// Stable canonical encoding identifier. Persist `as_str()`, not the private index.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct EncodingId {
    canonical: &'static str,
    index: usize,
}

impl EncodingId {
    /// Direct character entry requires an encoding with independent units.
    #[must_use]
    pub fn supports_character_edit(self) -> bool {
        let profile = self.profile();
        profile.capabilities.edit && !super::multibyte::is_stateful(profile.backend)
    }

    pub const ASCII: Self = Self::new("ascii", 0);
    pub const UTF8: Self = Self::new("utf-8", 1);
    pub const UTF16LE: Self = Self::new("utf-16le", 2);
    pub const UTF16BE: Self = Self::new("utf-16be", 3);
    pub const UTF16: Self = Self::new("utf-16", 4);
    pub const UTF32LE: Self = Self::new("utf-32le", 5);
    pub const UTF32BE: Self = Self::new("utf-32be", 6);
    pub const UTF32: Self = Self::new("utf-32", 7);

    const fn new(canonical: &'static str, index: usize) -> Self {
        Self { canonical, index }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.canonical
    }

    #[must_use]
    pub fn resolve(name: &str) -> Option<Self> {
        resolve(name)
    }

    #[must_use]
    pub fn profile(self) -> &'static EncodingProfile {
        &PROFILES[self.index]
    }

    #[must_use]
    pub fn is_stateful(self) -> bool {
        super::multibyte::is_stateful(self.profile().backend)
    }
}

impl std::fmt::Display for EncodingId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.canonical)
    }
}

/// Picker grouping; it does not change codec semantics.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum EncodingFamily {
    Unicode,
    Western,
    CentralEuropean,
    Cyrillic,
    DosOem,
    EastAsian,
    Other,
}

impl EncodingFamily {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unicode => "Unicode",
            Self::Western => "Western European",
            Self::CentralEuropean => "Central European",
            Self::Cyrillic => "Cyrillic",
            Self::DosOem => "DOS / OEM",
            Self::EastAsian => "East Asian",
            Self::Other => "Other",
        }
    }
}

/// Exact implementation selected by the catalog, independent of OS locale.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CodecBackend {
    Ascii,
    Utf8,
    Utf16Le,
    Utf16Be,
    Utf16Bom,
    Utf32Le,
    Utf32Be,
    Utf32Bom,
    SingleByte(usize),
    MultiByte(usize),
    EncodingRs(&'static str),
}

/// Individual capabilities. A decoder alone does not imply editing support.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EncodingCapabilities {
    pub decode: bool,
    pub encode: bool,
    pub search: bool,
    pub edit: bool,
    pub export: bool,
}

impl EncodingCapabilities {
    const REVERSIBLE: Self = Self {
        decode: true,
        encode: true,
        search: true,
        edit: true,
        export: true,
    };
    const STATEFUL: Self = Self {
        decode: true,
        encode: true,
        search: true,
        edit: false,
        export: true,
    };
}

/// Inspectable catalog metadata. Exact source files and hashes are in the manifest.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EncodingProfile {
    pub id: EncodingId,
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub family: EncodingFamily,
    pub backend: CodecBackend,
    pub capabilities: EncodingCapabilities,
    pub provenance: &'static str,
}

include!("catalog_data.rs");

#[must_use]
pub fn profiles() -> &'static [EncodingProfile] {
    PROFILES
}

/// Match canonical IDs and explicit aliases. Case, hyphens, underscores and ASCII
/// spaces are insignificant. Ambiguous platform/default aliases are not accepted.
#[must_use]
pub fn resolve(name: &str) -> Option<EncodingId> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    PROFILES
        .iter()
        .find(|profile| {
            equivalent(name, profile.id.as_str())
                || profile.aliases.iter().any(|alias| equivalent(name, alias))
        })
        .map(|profile| profile.id)
}

fn equivalent(left: &str, right: &str) -> bool {
    fn normalized(name: &str) -> impl Iterator<Item = u8> + '_ {
        name.bytes()
            .filter(|byte| !matches!(byte, b'-' | b'_' | b' '))
            .map(|byte| byte.to_ascii_lowercase())
    }
    normalized(left).eq(normalized(right))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identities_and_aliases_are_unambiguous() {
        for (index, profile) in profiles().iter().enumerate() {
            assert_eq!(profile.id.index, index);
            assert_eq!(profile.id.profile(), profile);
            assert_eq!(resolve(profile.id.as_str()), Some(profile.id));
            for alias in profile.aliases {
                assert_eq!(resolve(alias), Some(profile.id), "{alias}");
                for other in profiles().iter().filter(|other| other.id != profile.id) {
                    assert!(!equivalent(alias, other.id.as_str()), "{alias}");
                    assert!(
                        !other.aliases.iter().any(|name| equivalent(alias, name)),
                        "{alias}"
                    );
                }
            }
        }
        assert_eq!(resolve(" CP-1251 "), resolve("windows_1251"));
        assert_eq!(resolve("ASCII"), Some(EncodingId::ASCII));
        assert!(resolve("system").is_none());
        assert!(resolve("iso-8859-12").is_none());
        assert!(resolve("utf-7").is_none());
    }

    #[test]
    fn unicode_modes_do_not_duplicate_mapping_count() {
        assert_eq!(EncodingId::UTF16.profile().backend, CodecBackend::Utf16Bom);
        assert_eq!(EncodingId::UTF32.profile().backend, CodecBackend::Utf32Bom);
        assert!(profiles().len() - 2 >= 80);
        assert_eq!(profiles().len(), UNIQUE_MAPPING_COUNT + 2);
    }

    #[test]
    fn every_counted_profile_has_a_distinct_decode_witness() {
        use crate::encoding::{DecodeStatus, decode};
        use std::collections::BTreeMap;
        let mut samples: Vec<Vec<u8>> = (0..=u8::MAX).map(|byte| vec![byte]).collect();
        // Independent source sequences distinguish endian modes, UTF-8/ASCII,
        // JIS/Windows variants, EUC/UHC, Big5/HKSCS, GBK/four-byte GB18030,
        // Johab, and ISO-2022 state changes. Precision flags are deliberately
        // ignored: a different inverse does not create a different decoder.
        for bytes in [
            &b"\xc2\xa3"[..],
            &b"A\0"[..],
            &b"\0A"[..],
            &b"A\0\0\0"[..],
            &b"\0\0\0A"[..],
            &b"\x82\xa0"[..],
            &b"\xa4\xa2"[..],
            &b"\xb0\xa1"[..],
            &b"\x81\x41"[..],
            &b"\xc9\xa1"[..],
            &b"\x81\x40"[..],
            &b"\xa4\x40"[..],
            &b"\xd6\xd0"[..],
            &b"\x88\x41"[..],
            &b"\x8f\xa2\xaf"[..],
            &b"\x81\x30\x81\x30"[..],
            &b"\x1b(B"[..],
            &b"\x1b$B$\"\x1b(B"[..],
        ] {
            samples.push(bytes.to_vec());
        }
        let mut witnesses = BTreeMap::new();
        for profile in profiles().iter().filter(|profile| {
            !matches!(
                profile.backend,
                CodecBackend::Utf16Bom | CodecBackend::Utf32Bom
            )
        }) {
            let signature: Vec<Option<String>> = samples
                .iter()
                .map(|bytes| {
                    let units = decode(profile.id, bytes, 0).unwrap();
                    units
                        .iter()
                        .all(|unit| {
                            matches!(
                                unit.status,
                                DecodeStatus::Valid | DecodeStatus::Bom | DecodeStatus::Control
                            )
                        })
                        .then(|| units.iter().map(|unit| unit.text.as_str()).collect())
                })
                .collect();
            assert!(
                witnesses.insert(signature, profile.id).is_none(),
                "{} has no independent decoder witness; do not count aliases",
                profile.id
            );
        }
        assert_eq!(witnesses.len(), UNIQUE_MAPPING_COUNT);
    }

    #[test]
    fn all_explicit_p0_profiles_resolve() {
        for number in [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 14, 15, 16] {
            assert!(resolve(&format!("iso-8859-{number}")).is_some());
        }
        for number in 1250..=1258 {
            assert!(resolve(&format!("windows-{number}")).is_some());
        }
        for number in [
            437, 720, 737, 775, 850, 852, 855, 857, 858, 860, 861, 862, 863, 864, 865, 866, 869,
        ] {
            assert!(resolve(&number.to_string()).is_some());
        }
        for name in ["koi8-r", "koi8-u", "tis-620", "mac-roman", "mac-cyrillic"] {
            assert!(resolve(name).is_some(), "{name}");
        }
    }
}
