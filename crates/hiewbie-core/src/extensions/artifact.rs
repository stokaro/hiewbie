//! The single-file `.hxe` container: a Core Wasm module and its declarations.

use std::ops::Range;

use sha2::{Digest, Sha256};

use super::{Descriptor, MAX_MANIFEST_BYTES, manifest_error};
use crate::Error;

/// Original guest module budget, including its non-manifest custom sections.
pub const MAX_MODULE_BYTES: usize = 1024 * 1024;
/// Maximum complete installed artifact. Both section and name lengths may use
/// five-byte unsigned LEB encodings, even when a shorter encoding is possible.
pub const MAX_ARTIFACT_BYTES: usize =
    MAX_MODULE_BYTES + MAX_MANIFEST_BYTES + 1 + 5 + 5 + MANIFEST_SECTION.len();
/// Exact, case-sensitive name of the one required metadata section.
pub const MANIFEST_SECTION: &str = "hiewbie.manifest";
const HEADER: &[u8; 8] = b"\0asm\x01\0\0\0";

/// Host-computed identity of the complete artifact, never a manifest field.
/// A descriptor parsed from source alone has the default, unbound identity.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ArtifactIdentity {
    pub sha256: [u8; 32],
}

/// Metadata and identity borrowed from one immutable snapshot of an artifact.
#[derive(Debug)]
pub struct Artifact<'a> {
    pub descriptor: Descriptor,
    bytes: &'a [u8],
    manifest: &'a str,
    section: Range<usize>,
    identity: ArtifactIdentity,
}

impl<'a> Artifact<'a> {
    /// Validate the whole Core Wasm file and its one embedded manifest without
    /// instantiating or executing guest code.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        let inspected = inspect(bytes)?;
        let (section, contents) = inspected
            .manifest
            .ok_or_else(|| manifest_error(".hxe has no hiewbie.manifest section"))?;
        if bytes.len() - section.len() > MAX_MODULE_BYTES {
            return Err(module_limit());
        }
        if contents.len() > MAX_MANIFEST_BYTES {
            return Err(Error::LimitExceeded {
                resource: "extension manifest",
                limit: MAX_MANIFEST_BYTES,
            });
        }
        let manifest = std::str::from_utf8(&bytes[contents])
            .map_err(|_| manifest_error("embedded manifest is not UTF-8"))?;
        let mut descriptor = Descriptor::parse(manifest)?;
        check_kind(&descriptor, inspected.standard_sections)?;
        let identity = ArtifactIdentity {
            sha256: Sha256::digest(bytes).into(),
        };
        if let Descriptor::Analysis(analysis) = &mut descriptor {
            analysis.identity = identity;
        }
        Ok(Self {
            descriptor,
            bytes,
            manifest,
            section,
            identity,
        })
    }

    #[must_use]
    pub const fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    #[must_use]
    pub const fn manifest(&self) -> &'a str {
        self.manifest
    }

    #[must_use]
    pub const fn sha256(&self) -> [u8; 32] {
        self.identity.sha256
    }

    /// Extract the original Core Wasm bytes for explicit editing/repacking.
    /// Other sections are retained verbatim and in their original order.
    #[must_use]
    pub fn module_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.bytes.len() - self.section.len());
        bytes.extend_from_slice(&self.bytes[..self.section.start]);
        bytes.extend_from_slice(&self.bytes[self.section.end..]);
        bytes
    }
}

/// Append the manifest after all compilation/optimization steps. Equal inputs
/// produce equal bytes; an already packaged input is rejected explicitly.
/// Operations and key maps may omit the module and use an empty Core Wasm file.
pub fn pack(manifest: &str, module: Option<&[u8]>) -> Result<Vec<u8>, Error> {
    let descriptor = Descriptor::parse(manifest)?;
    if matches!(descriptor, Descriptor::Analysis(_)) && module.is_none() {
        return Err(manifest_error("kind=plugin needs a Core Wasm module"));
    }
    let module = module.unwrap_or(HEADER);
    if module.len() > MAX_MODULE_BYTES {
        return Err(module_limit());
    }
    let inspected = inspect(module)?;
    if inspected.manifest.is_some() {
        return Err(manifest_error(
            "input already contains hiewbie.manifest; unpack it before repacking",
        ));
    }
    check_kind(&descriptor, inspected.standard_sections)?;
    let payload_len = 1 + MANIFEST_SECTION.len() + manifest.len();
    let mut section = Vec::with_capacity(payload_len + 6);
    section.push(0);
    write_u32(payload_len as u32, &mut section);
    write_u32(MANIFEST_SECTION.len() as u32, &mut section);
    section.extend_from_slice(MANIFEST_SECTION.as_bytes());
    section.extend_from_slice(manifest.as_bytes());
    let size = module
        .len()
        .checked_add(section.len())
        .ok_or_else(artifact_limit)?;
    if size > MAX_ARTIFACT_BYTES {
        return Err(artifact_limit());
    }
    let mut bytes = Vec::with_capacity(size);
    bytes.extend_from_slice(module);
    bytes.extend_from_slice(&section);
    Ok(bytes)
}

fn module_limit() -> Error {
    Error::LimitExceeded {
        resource: "extension module",
        limit: MAX_MODULE_BYTES,
    }
}

fn artifact_limit() -> Error {
    Error::LimitExceeded {
        resource: "extension artifact",
        limit: MAX_ARTIFACT_BYTES,
    }
}

fn check_kind(descriptor: &Descriptor, standard_sections: bool) -> Result<(), Error> {
    if !matches!(descriptor, Descriptor::Analysis(_)) && standard_sections {
        return Err(manifest_error(
            "operation and key-map artifacts may contain only custom sections",
        ));
    }
    Ok(())
}

struct Inspected {
    manifest: Option<(Range<usize>, Range<usize>)>,
    standard_sections: bool,
}

fn inspect(bytes: &[u8]) -> Result<Inspected, Error> {
    if bytes.len() > MAX_ARTIFACT_BYTES {
        return Err(artifact_limit());
    }
    if !bytes.starts_with(HEADER) {
        return Err(manifest_error(
            ".hxe must be a version 1 Core Wasm binary; rebuild the extension as a binary .hxe",
        ));
    }
    // Match the portable guest feature profile instead of accepting whatever
    // proposals a future validator happens to enable by default.
    let features = wasmparser::WasmFeatures::MVP
        | wasmparser::WasmFeatures::MUTABLE_GLOBAL
        | wasmparser::WasmFeatures::SATURATING_FLOAT_TO_INT
        | wasmparser::WasmFeatures::SIGN_EXTENSION
        | wasmparser::WasmFeatures::MULTI_VALUE
        | wasmparser::WasmFeatures::BULK_MEMORY
        | wasmparser::WasmFeatures::REFERENCE_TYPES;
    wasmparser::Validator::new_with_features(features)
        .validate_all(bytes)
        .map_err(|error| manifest_error(&format!("invalid Core Wasm: {error}")))?;
    let mut found = None;
    let mut standard_sections = false;
    let mut position = HEADER.len();
    while position < bytes.len() {
        let start = position;
        let id = bytes[position];
        position += 1;
        let len = read_u32(bytes, &mut position)? as usize;
        let end = position
            .checked_add(len)
            .filter(|&end| end <= bytes.len())
            .ok_or_else(|| manifest_error("truncated Wasm section"))?;
        if id == 0 {
            let name_len = read_u32(&bytes[..end], &mut position)? as usize;
            let name_end = position
                .checked_add(name_len)
                .filter(|&end_name| end_name <= end)
                .ok_or_else(|| manifest_error("truncated Wasm section name"))?;
            if &bytes[position..name_end] == MANIFEST_SECTION.as_bytes() {
                if found.is_some() {
                    return Err(manifest_error(
                        ".hxe has duplicate hiewbie.manifest sections",
                    ));
                }
                found = Some((start..end, name_end..end));
            }
        } else {
            standard_sections = true;
        }
        position = end;
    }
    Ok(Inspected {
        manifest: found,
        standard_sections,
    })
}

fn read_u32(bytes: &[u8], position: &mut usize) -> Result<u32, Error> {
    let mut result = 0;
    for shift in (0..35).step_by(7) {
        let byte = *bytes
            .get(*position)
            .ok_or_else(|| manifest_error("truncated Wasm section length"))?;
        *position += 1;
        if shift == 28 && byte & 0xf0 != 0 {
            return Err(manifest_error("Wasm section length exceeds u32"));
        }
        result |= u32::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(result);
        }
    }
    Err(manifest_error("invalid Wasm section length"))
}

fn write_u32(mut value: u32, bytes: &mut Vec<u8>) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        bytes.push(byte | if value == 0 { 0 } else { 0x80 });
        if value == 0 {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::{Catalog, Decision, Grants, Permission};

    const PLUGIN: &str = "hiewbie-extension 4\nkind=plugin\nid=fixture\nname=Fixture\nversion=1\ninput=window\ncapability=edit\n";
    const OPERATION: &str =
        "hiewbie-extension 4\nkind=operation\nid=fixture\nname=Fixture\noperation=invert-block\n";
    const KEYS: &str = "hiewbie-extension 4\nkind=key-map\nid=fixture\nname=Fixture\nmap=ab AB\n";

    fn custom(name: &str, data: &[u8]) -> Vec<u8> {
        let mut payload = Vec::new();
        write_u32(name.len() as u32, &mut payload);
        payload.extend_from_slice(name.as_bytes());
        payload.extend_from_slice(data);
        let mut section = vec![0];
        write_u32(payload.len() as u32, &mut section);
        section.extend_from_slice(&payload);
        section
    }

    fn binary(sections: &[&[u8]]) -> Vec<u8> {
        let mut bytes = HEADER.to_vec();
        for section in sections {
            bytes.extend_from_slice(section);
        }
        bytes
    }

    #[test]
    fn packing_preserves_core_bytes_and_hashes_the_complete_immutable_artifact() {
        let note = custom("producer-note", b"preserved exactly");
        let core = binary(&[&note]);
        let bytes = pack(PLUGIN, Some(&core)).unwrap();
        assert_eq!(pack(PLUGIN, Some(&core)).unwrap(), bytes);
        assert!(bytes.starts_with(&core));
        let artifact = Artifact::parse(&bytes).unwrap();
        assert_eq!(artifact.bytes(), bytes);
        assert_eq!(artifact.manifest(), PLUGIN);
        assert_eq!(artifact.module_bytes(), core);
        assert_eq!(artifact.sha256(), <[u8; 32]>::from(Sha256::digest(&bytes)));
        let Descriptor::Analysis(manifest) = &artifact.descriptor else {
            panic!("expected plugin");
        };
        assert_eq!(manifest.identity.sha256, artifact.sha256());
        manifest.verify_artifact(&bytes).unwrap();
        let Descriptor::Analysis(unbound) = Descriptor::parse(PLUGIN).unwrap() else {
            panic!("expected source declarations");
        };
        assert!(unbound.verify_artifact(&bytes).is_err());
    }

    #[test]
    fn metadata_can_precede_other_sections_and_duplicate_metadata_is_rejected() {
        let metadata = custom(MANIFEST_SECTION, PLUGIN.as_bytes());
        let note = custom("note", b"kept");
        // An empty type section is valid Core Wasm, following the metadata.
        let types = [1, 1, 0];
        let bytes = binary(&[&metadata, &types, &note]);
        let artifact = Artifact::parse(&bytes).unwrap();
        assert_eq!(artifact.module_bytes(), binary(&[&types, &note]));
        let duplicate = binary(&[&metadata, &note, &metadata]);
        assert!(
            Artifact::parse(&duplicate)
                .unwrap_err()
                .to_string()
                .contains("duplicate")
        );
        assert!(
            pack(PLUGIN, Some(&bytes))
                .unwrap_err()
                .to_string()
                .contains("already contains")
        );
    }

    #[test]
    fn data_only_artifacts_register_without_a_runtime_and_reject_standard_sections() {
        for source in [OPERATION, KEYS] {
            let bytes = pack(source, None).unwrap();
            let artifact = Artifact::parse(&bytes).unwrap();
            assert_eq!(artifact.module_bytes(), HEADER);
            let mut catalog = Catalog::default();
            let index = catalog.register_descriptor(artifact.descriptor).unwrap();
            assert_eq!(catalog.id(index), Some("fixture"));
            let invalid = binary(&[&[1, 1, 0], &custom(MANIFEST_SECTION, source.as_bytes())]);
            assert!(
                Artifact::parse(&invalid)
                    .unwrap_err()
                    .to_string()
                    .contains("only custom")
            );
            assert!(pack(source, Some(&binary(&[&[1, 1, 0]]))).is_err());
        }
        assert!(pack(PLUGIN, None).is_err());
    }

    #[test]
    fn changing_only_metadata_changes_identity_and_does_not_inherit_grants() {
        let first = pack(PLUGIN, Some(HEADER)).unwrap();
        let second = pack(
            &PLUGIN.replace("name=Fixture", "name=Changed"),
            Some(HEADER),
        )
        .unwrap();
        let first = Artifact::parse(&first).unwrap();
        let second = Artifact::parse(&second).unwrap();
        assert_ne!(first.sha256(), second.sha256());
        assert_eq!(first.module_bytes(), second.module_bytes());
        let (Descriptor::Analysis(first), Descriptor::Analysis(second)) =
            (first.descriptor, second.descriptor)
        else {
            panic!("expected plugins");
        };
        let mut grants = Grants::default();
        grants
            .save(&first, Permission::Edits, Decision::Allow)
            .unwrap();
        assert_eq!(
            grants.decision(&first, Permission::Edits),
            Some(Decision::Allow)
        );
        assert_eq!(grants.decision(&second, Permission::Edits), None);
    }

    #[test]
    fn legacy_text_bare_wasm_components_and_invalid_whole_modules_are_not_artifacts() {
        let metadata = custom(MANIFEST_SECTION, PLUGIN.as_bytes());
        for bytes in [
            b"hiewbie-extension 2\nid=old\n".to_vec(),
            PLUGIN.as_bytes().to_vec(),
            HEADER.to_vec(),
            b"\0asm\x0d\0\x01\0".to_vec(),
            binary(&[&metadata, &[1, 1, 255]]),
            binary(&[&metadata, &[1, 255, 255, 255, 255, 16]]),
            binary(&[&metadata, &[255]]),
        ] {
            assert!(Artifact::parse(&bytes).is_err());
        }
        let valid = pack(PLUGIN, Some(HEADER)).unwrap();
        for len in 0..valid.len() {
            assert!(
                Artifact::parse(&valid[..len]).is_err(),
                "truncated at {len}"
            );
        }
    }

    #[test]
    fn metadata_has_its_own_budget_beyond_a_full_size_original_module() {
        let core = binary(&[&custom("padding", &vec![0; MAX_MODULE_BYTES - 20])]);
        assert_eq!(core.len(), MAX_MODULE_BYTES);
        let bytes = pack(PLUGIN, Some(&core)).unwrap();
        assert!(bytes.len() > MAX_MODULE_BYTES);
        let artifact = Artifact::parse(&bytes).unwrap();
        assert_eq!(artifact.module_bytes(), core);
        let extra = binary(&[&custom("padding", &vec![0; MAX_MODULE_BYTES - 19])]);
        assert_eq!(extra.len(), MAX_MODULE_BYTES + 1);
        assert!(pack(PLUGIN, Some(&extra)).is_err());
        let unbounded_raw = [extra, custom(MANIFEST_SECTION, PLUGIN.as_bytes())].concat();
        assert!(matches!(
            Artifact::parse(&unbounded_raw),
            Err(Error::LimitExceeded {
                resource: "extension module",
                ..
            })
        ));
        assert_eq!(MAX_ARTIFACT_BYTES, 1_052_699);
    }

    #[test]
    fn metadata_schema_utf8_size_and_reserved_fields_are_checked() {
        for source in [
            PLUGIN.replace("extension 4", "extension 3"),
            PLUGIN.replace("extension 4", "extension 5"),
            PLUGIN.replace("kind=plugin", "kind=unknown"),
            PLUGIN.replace("kind=plugin\n", ""),
            format!("{PLUGIN}module=other.wasm\n"),
            format!("{PLUGIN}sha256={}\n", "00".repeat(32)),
        ] {
            assert!(pack(&source, Some(HEADER)).is_err());
            assert!(
                Artifact::parse(&binary(&[&custom(MANIFEST_SECTION, source.as_bytes())])).is_err()
            );
        }
        assert!(
            Artifact::parse(&binary(&[&custom(MANIFEST_SECTION, &[255])]))
                .unwrap_err()
                .to_string()
                .contains("UTF-8")
        );
        let oversized = custom(MANIFEST_SECTION, &vec![b'a'; MAX_MANIFEST_BYTES + 1]);
        assert!(matches!(
            Artifact::parse(&binary(&[&oversized])),
            Err(Error::LimitExceeded {
                resource: "extension manifest",
                ..
            })
        ));
        assert!(matches!(
            Artifact::parse(&vec![0; MAX_ARTIFACT_BYTES + 1]),
            Err(Error::LimitExceeded {
                resource: "extension artifact",
                ..
            })
        ));
        let large_core = binary(&[&custom("padding", &vec![0; MAX_ARTIFACT_BYTES - 20])]);
        assert!(matches!(
            pack(PLUGIN, Some(&large_core)),
            Err(Error::LimitExceeded {
                resource: "extension module",
                ..
            })
        ));
    }
}
