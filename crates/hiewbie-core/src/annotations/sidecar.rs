//! Bounded annotation interchange shared by the browser and native adapters.

use std::io;

use serde::{Deserialize, Serialize};

use super::Annotations;
use crate::{Bookmarks, encoding::EncodingId};

const FORMAT: &str = "hiewbie-annotations";
const NATIVE_VERSION: u32 = 2;
const PORTABLE_VERSION: u32 = 3;
pub const MAX_SIDECAR_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FileIdentity {
    pub volume: u64,
    pub index: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRevision {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<FileIdentity>,
    pub len: u64,
    pub sha256: [u8; 32],
}

impl SourceRevision {
    pub fn matches_content(self, other: Self) -> bool {
        self.len == other.len && self.sha256 == other.sha256
    }

    /// Native sidecars retain their file-ID check. Browser exports identify the
    /// exact content only, because a selected File exposes no native identity.
    pub fn matches_native(self, current: Self) -> bool {
        self.matches_content(current) && self.id.is_none_or(|id| Some(id) == current.id)
    }
}

/// Optional text view settings, independent from the sidecar's UTF-8 encoding.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TextProfile {
    pub mode: u8,
    pub odd: bool,
    pub code_page: u16,
    /// Stable native mapping identity, independent of picker/table ordering.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_native_encoding",
        deserialize_with = "deserialize_native_encoding"
    )]
    pub native_encoding: Option<EncodingId>,
}

impl TextProfile {
    fn valid(self) -> bool {
        self.mode <= 6 && self.code_page != 0
    }
}

fn serialize_native_encoding<S: serde::Serializer>(
    encoding: &Option<EncodingId>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    encoding.map(EncodingId::as_str).serialize(serializer)
}

fn deserialize_native_encoding<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<EncodingId>, D::Error> {
    Option::<String>::deserialize(deserializer)?
        .map(|name| {
            EncodingId::resolve(&name)
                .ok_or_else(|| serde::de::Error::custom("unknown native text encoding"))
        })
        .transpose()
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Metadata {
    pub annotations: Annotations,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bookmarks: Option<Bookmarks>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_profile: Option<TextProfile>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    format: String,
    version: u32,
    source: SourceRevision,
    metadata: T,
}

pub struct Sidecar {
    pub source: SourceRevision,
    pub metadata: Metadata,
}

impl Sidecar {
    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        check_length(bytes)?;
        let envelope: Envelope<Metadata> = serde_json::from_slice(bytes).map_err(invalid)?;
        match (
            envelope.format.as_str(),
            envelope.version,
            envelope.source.id,
        ) {
            (FORMAT, 1, Some(_)) => {
                if envelope.metadata.bookmarks.is_some() || envelope.metadata.text_profile.is_some()
                {
                    return Err(invalid("version 1 sidecars support annotations only"));
                }
            }
            (FORMAT, NATIVE_VERSION, Some(_)) | (FORMAT, PORTABLE_VERSION, None) => {}
            _ => return Err(invalid("unsupported annotation sidecar format or version")),
        }
        validate(&envelope.metadata, envelope.source.len)?;
        Ok(Self {
            source: envelope.source,
            metadata: envelope.metadata,
        })
    }

    pub fn encode(source: SourceRevision, metadata: &Metadata) -> io::Result<Vec<u8>> {
        validate(metadata, source.len)?;
        let version = if source.id.is_some() {
            NATIVE_VERSION
        } else {
            PORTABLE_VERSION
        };
        let bytes = serde_json::to_vec(&Envelope {
            format: FORMAT.into(),
            version,
            source,
            metadata,
        })
        .map_err(invalid)?;
        check_length(&bytes)?;
        Ok(bytes)
    }
}

fn check_length(bytes: &[u8]) -> io::Result<()> {
    if bytes.len() > MAX_SIDECAR_BYTES {
        return Err(invalid("annotation sidecar exceeds 8 MiB"));
    }
    Ok(())
}

fn validate(metadata: &Metadata, len: u64) -> io::Result<()> {
    if !metadata.annotations.validate()
        || metadata
            .bookmarks
            .as_ref()
            .is_some_and(|bookmarks| !bookmarks.validate(len))
        || metadata
            .text_profile
            .is_some_and(|profile| !profile.valid())
    {
        return Err(invalid("invalid annotation, bookmark, or encoding data"));
    }
    Ok(())
}

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_profiles_accept_old_sidecars_and_persist_only_canonical_native_names() {
        let old = r#"{"mode":4,"odd":true,"code_page":866}"#;
        let legacy: TextProfile = serde_json::from_str(old).unwrap();
        assert_eq!(legacy.native_encoding, None);
        assert!(legacy.valid());
        assert_eq!(serde_json::to_string(&legacy).unwrap(), old);

        let native: TextProfile = serde_json::from_str(
            r#"{"mode":0,"odd":false,"code_page":1,"native_encoding":"CP-1251"}"#,
        )
        .unwrap();
        assert_eq!(
            native.native_encoding,
            crate::encoding::resolve("windows-1251")
        );
        let stored = serde_json::to_value(native).unwrap();
        assert_eq!(stored["native_encoding"], "windows-1251");
        assert!(stored["native_encoding"].is_string());
        assert!(
            serde_json::from_str::<TextProfile>(
                r#"{"mode":0,"odd":false,"code_page":1,"native_encoding":"unknown-page"}"#
            )
            .is_err()
        );
    }
}
