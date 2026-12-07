//! A single machine-readable support matrix for native, CLI, and web consumers.

use super::{CodecBackend, profiles};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct EncodingSupport {
    pub id: &'static str,
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub family: &'static str,
    pub backend: String,
    pub decode: bool,
    pub encode: bool,
    pub search: bool,
    pub edit: bool,
    pub export: bool,
    pub distinct_mapping: bool,
    pub provenance: &'static str,
}

#[derive(Debug, Serialize)]
pub struct EncodingSupportMatrix {
    pub schema_version: u32,
    pub distinct_mappings: usize,
    pub profiles: Vec<EncodingSupport>,
}

#[must_use]
pub fn support_matrix() -> EncodingSupportMatrix {
    let profiles: Vec<_> = profiles()
        .iter()
        .map(|profile| EncodingSupport {
            id: profile.id.as_str(),
            name: profile.name,
            aliases: profile.aliases,
            family: profile.family.label(),
            backend: format!("{:?}", profile.backend),
            decode: profile.capabilities.decode,
            encode: profile.capabilities.encode,
            search: profile.capabilities.search,
            edit: profile.capabilities.edit,
            export: profile.capabilities.export,
            distinct_mapping: !matches!(
                profile.backend,
                CodecBackend::Utf16Bom | CodecBackend::Utf32Bom
            ),
            provenance: profile.provenance,
        })
        .collect();
    EncodingSupportMatrix {
        schema_version: 1,
        distinct_mappings: profiles
            .iter()
            .filter(|profile| profile.distinct_mapping)
            .count(),
        profiles,
    }
}
