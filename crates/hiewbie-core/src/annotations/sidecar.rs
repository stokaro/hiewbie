//! Bounded annotation interchange shared by the browser and native adapters.

use std::io;

use serde::{Deserialize, Serialize};

use super::{AnnotationValue, Annotations, SavedColor};
use crate::{Bookmarks, encoding::EncodingId};

const FORMAT: &str = "hiewbie-annotations";
/// Versions 1 and 2 bind the source's native file ID. Version 3 is the
/// portable form without it. Version 4 adds console attributes for color marks
/// and is written, with or without the file ID, only when a mark needs one.
const NATIVE_VERSION: u32 = 2;
const PORTABLE_VERSION: u32 = 3;
const ATTRIBUTE_VERSION: u32 = 4;
const VIRTUAL_ONLY_VERSION: u32 = 5;
/// Version 6 adds the path of the external Names file.
const NAMES_FILE_VERSION: u32 = 6;
/// Version 7 adds the kind of file that a name or comment came from.
const IMPORTED_VERSION: u32 = 7;
const LATEST_VERSION: u32 = IMPORTED_VERSION;
pub const MAX_SIDECAR_BYTES: usize = 8 * 1024 * 1024;
const MAX_NAMES_PATH_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FileIdentity {
    pub volume: u64,
    pub index: u64,
}

impl FileIdentity {
    /// Whether `current` is the file that a sidecar recorded as `self`, when
    /// the sidecar sits beside the file and is now on `sidecar_volume`.
    ///
    /// A device number need not survive a restart (ADR 0016). The sidecar is
    /// in the file's directory, so a file on the sidecar's volume is compared
    /// by its index: the recorded number is taken as that volume's earlier one.
    /// A file on any other volume must match exactly, so a file on another
    /// volume or Btrfs subvolume never matches by its index alone.
    #[must_use]
    pub const fn matches_beside(self, current: Self, sidecar_volume: u64) -> bool {
        self.index == current.index
            && (self.volume == current.volume || current.volume == sidecar_volume)
    }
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

    /// Native sidecars retain their file-ID check, compared on the volume that
    /// holds the sidecar now (see [`FileIdentity::matches_beside`]). Browser
    /// exports identify the exact content only, because a selected File
    /// exposes no native identity.
    pub fn matches_native(self, current: Self, sidecar_volume: u64) -> bool {
        self.matches_content(current)
            && self.id.is_none_or(|id| {
                current
                    .id
                    .is_some_and(|now| id.matches_beside(now, sidecar_volume))
            })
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

/// The binary `.names` file that F10 Load or F11 Store used last, unless it
/// is the one named after the document.
///
/// A file in the folder of the document or below is stored relative to that
/// folder, with `/` between its parts, so the folder can move. Any other file
/// is stored by its absolute path. The path is only proposed in a prompt. It
/// comes from an untrusted file and F11 replaces what it names, so it must
/// have the `.names` extension and no control characters.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NamesFile {
    Relative(String),
    Absolute(String),
}

impl NamesFile {
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let (Self::Relative(path) | Self::Absolute(path)) = self;
        let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
        let named = name
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("names"));
        let inside = match self {
            Self::Relative(path) => path
                .split(['/', '\\'])
                .all(|part| !matches!(part, "" | "." | "..")),
            Self::Absolute(_) => true,
        };
        named && inside && path.len() <= MAX_NAMES_PATH_BYTES && !path.chars().any(char::is_control)
    }
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Metadata {
    pub annotations: Annotations,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bookmarks: Option<Bookmarks>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_profile: Option<TextProfile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names_file: Option<NamesFile>,
}

/// The fields read before the rest, so that a newer file is refused by its
/// version rather than by a field this version does not know.
#[derive(Deserialize)]
struct Header {
    format: String,
    version: u32,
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
        let header: Header = serde_json::from_slice(bytes).map_err(invalid)?;
        if header.format != FORMAT {
            return Err(invalid("not a hiewbie annotation sidecar"));
        }
        if header.version > LATEST_VERSION {
            return Err(invalid(format!(
                "annotation sidecar version {} is newer than this hiewbie reads (up to {LATEST_VERSION})",
                header.version
            )));
        }
        let mut envelope: Envelope<Metadata> = serde_json::from_slice(bytes).map_err(invalid)?;
        match (envelope.version, envelope.source.id) {
            (1, Some(_)) => {
                if envelope.metadata.bookmarks.is_some() || envelope.metadata.text_profile.is_some()
                {
                    return Err(invalid("version 1 sidecars support annotations only"));
                }
            }
            (NATIVE_VERSION, Some(_))
            | (PORTABLE_VERSION, None)
            | (
                ATTRIBUTE_VERSION | VIRTUAL_ONLY_VERSION | NAMES_FILE_VERSION | IMPORTED_VERSION,
                _,
            ) => {}
            _ => return Err(invalid("unsupported annotation sidecar format or version")),
        }
        if envelope.version < ATTRIBUTE_VERSION && uses_attributes(&envelope.metadata.annotations) {
            return Err(invalid(format!(
                "version {} sidecars store named colors only",
                envelope.version
            )));
        }
        if envelope.version < VIRTUAL_ONLY_VERSION
            && uses_virtual_only(&envelope.metadata.annotations)
        {
            return Err(invalid(
                "Virtual-only annotations require sidecar version 5",
            ));
        }
        if envelope.version < NAMES_FILE_VERSION && envelope.metadata.names_file.is_some() {
            return Err(invalid("A Names file path requires sidecar version 6"));
        }
        if envelope.version < IMPORTED_VERSION && uses_sources(&envelope.metadata.annotations) {
            return Err(invalid(
                "The source of an imported name requires sidecar version 7",
            ));
        }
        envelope.metadata.annotations.canonicalize_colors();
        validate(&envelope.metadata, envelope.source.len)?;
        Ok(Self {
            source: envelope.source,
            metadata: envelope.metadata,
        })
    }

    /// Writes the oldest version that holds the metadata, so a file with only
    /// named colors stays readable by versions before attribute colors.
    pub fn encode(source: SourceRevision, metadata: &Metadata) -> io::Result<Vec<u8>> {
        validate(metadata, source.len)?;
        let version = if uses_sources(&metadata.annotations) {
            IMPORTED_VERSION
        } else if metadata.names_file.is_some() {
            NAMES_FILE_VERSION
        } else if uses_virtual_only(&metadata.annotations) {
            VIRTUAL_ONLY_VERSION
        } else if uses_attributes(&metadata.annotations) {
            ATTRIBUTE_VERSION
        } else if source.id.is_some() {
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

fn uses_virtual_only(annotations: &Annotations) -> bool {
    annotations
        .entries()
        .iter()
        .any(|entry| entry.anchor.offset.is_none())
}

fn uses_sources(annotations: &Annotations) -> bool {
    let mut entries = annotations.entries().iter();
    entries.any(|entry| entry.imported.is_some())
}

fn uses_attributes(annotations: &Annotations) -> bool {
    annotations.entries().iter().any(|entry| {
        matches!(
            entry.value,
            AnnotationValue::Color(color) if matches!(color.canonical(), SavedColor::Attribute(_))
        )
    })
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
        || metadata
            .names_file
            .as_ref()
            .is_some_and(|names| !names.is_valid())
    {
        return Err(invalid(
            "invalid annotation, bookmark, encoding, or Names file data",
        ));
    }
    Ok(())
}

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::MarkColor;
    use serde_json::{Value, json};

    fn revision(id: bool) -> SourceRevision {
        SourceRevision {
            id: id.then_some(FileIdentity {
                volume: 1,
                index: 2,
            }),
            len: 16,
            sha256: [7; 32],
        }
    }

    /// A file with one color mark, written as the given version wrote it.
    fn color_file(version: u32, id: bool, value: Value) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "format": "hiewbie-annotations", "version": version, "source": revision(id),
            "metadata": {"annotations": [{
                "id": 1,
                "anchor": {"domain": "file", "address": 2, "offset": 2, "length": 4, "slice": null},
                "value": {"kind": "color", "value": value}
            }]}
        }))
        .unwrap()
    }

    fn refused(bytes: &[u8]) -> io::Error {
        Sidecar::decode(bytes)
            .err()
            .expect("the sidecar is refused")
    }

    fn color(sidecar: &Sidecar) -> &AnnotationValue {
        &sidecar.metadata.annotations.entries()[0].value
    }

    fn written(sidecar: &Sidecar) -> Value {
        serde_json::from_slice(&Sidecar::encode(sidecar.source, &sidecar.metadata).unwrap())
            .unwrap()
    }

    #[test]
    fn old_versions_read_unchanged_and_named_colors_keep_the_old_version() {
        for (version, id, again) in [(1, true, 2), (2, true, 2), (3, false, 3)] {
            for name in MarkColor::ALL {
                let sidecar =
                    Sidecar::decode(&color_file(version, id, json!(name.name()))).unwrap();
                assert_eq!(color(&sidecar), &AnnotationValue::Color(name.into()));
                let file = written(&sidecar);
                assert_eq!(file["version"], again, "{version} {name:?}");
                assert_eq!(
                    file["metadata"]["annotations"][0]["value"],
                    json!({"kind": "color", "value": name.name()})
                );
            }
        }
    }

    #[test]
    fn attribute_colors_take_version_4_and_round_trip() {
        for id in [true, false] {
            let sidecar = Sidecar::decode(&color_file(4, id, json!(0x4F))).unwrap();
            assert_eq!(
                color(&sidecar),
                &AnnotationValue::Color(SavedColor::Attribute(0x4F))
            );
            let file = written(&sidecar);
            assert_eq!(file["version"], 4);
            assert_eq!(file["source"].get("id").is_some(), id);
            assert_eq!(
                file["metadata"]["annotations"][0]["value"],
                json!({"kind": "color", "value": 0x4F})
            );
            let again = Sidecar::decode(&serde_json::to_vec(&file).unwrap()).unwrap();
            assert_eq!(again.metadata.annotations, sidecar.metadata.annotations);
        }
        // An attribute that a named color draws is kept under the name, so
        // the file goes back to the version that older hiewbie reads.
        let named = Sidecar::decode(&color_file(4, true, json!(0x1E))).unwrap();
        assert_eq!(
            color(&named),
            &AnnotationValue::Color(MarkColor::Yellow.into())
        );
        assert_eq!(written(&named)["version"], 2);
        let named = Sidecar::decode(&color_file(4, false, json!("green"))).unwrap();
        assert_eq!(written(&named)["version"], 3);
        // Older versions hold names only, and an attribute is one byte.
        for (version, id) in [(1, true), (2, true), (3, false)] {
            let error = refused(&color_file(version, id, json!(0x4F)));
            assert_eq!(
                error.to_string(),
                format!("version {version} sidecars store named colors only")
            );
        }
        for value in [json!(256), json!(-1), json!("purple"), json!("4F")] {
            assert!(
                Sidecar::decode(&color_file(4, true, value.clone())).is_err(),
                "{value}"
            );
        }
    }

    /// A restart can give the sidecar's volume another device number. These
    /// numbers stand for the one recorded, the volume's number now, and an
    /// unrelated volume.
    #[test]
    fn a_file_on_its_sidecars_volume_matches_by_index_and_others_match_exactly() {
        const RECORDED: u64 = 7;
        const CURRENT: u64 = 9;
        const OTHER: u64 = 11;
        let id = |volume, index| FileIdentity { volume, index };
        let recorded = id(RECORDED, 5);

        // Nothing renumbered: the file and the sidecar keep the number.
        assert!(recorded.matches_beside(id(RECORDED, 5), RECORDED));
        // The sidecar's volume was renumbered and the file is on it.
        assert!(recorded.matches_beside(id(CURRENT, 5), CURRENT));
        // A file reached through a link to another volume that kept its number.
        assert!(recorded.matches_beside(id(RECORDED, 5), CURRENT));
        // Another file on the sidecar's volume.
        assert!(!recorded.matches_beside(id(CURRENT, 6), CURRENT));
        assert!(!recorded.matches_beside(id(RECORDED, 6), RECORDED));
        // A file on another volume than the sidecar, with the same index.
        assert!(!recorded.matches_beside(id(CURRENT, 5), OTHER));
        assert!(!recorded.matches_beside(id(OTHER, 5), CURRENT));
        assert!(!recorded.matches_beside(id(OTHER, 5), RECORDED));

        let source = |id: Option<FileIdentity>, sha256| SourceRevision {
            id,
            len: 16,
            sha256: [sha256; 32],
        };
        let saved = source(Some(recorded), 7);
        assert!(saved.matches_native(source(Some(id(CURRENT, 5)), 7), CURRENT));
        assert!(!saved.matches_native(source(Some(id(CURRENT, 5)), 8), CURRENT));
        assert!(!saved.matches_native(source(Some(id(CURRENT, 5)), 7), OTHER));
        assert!(!saved.matches_native(source(None, 7), CURRENT));
        // A portable sidecar holds no identity and matches by content.
        assert!(source(None, 7).matches_native(source(Some(id(OTHER, 5)), 7), CURRENT));
    }

    #[test]
    fn virtual_only_text_requires_version_five_and_an_explicit_null_offset() {
        for id in [true, false] {
            let mut file: Value =
                serde_json::from_slice(&color_file(5, id, json!("cyan"))).unwrap();
            file["metadata"]["annotations"][0] = json!({
                "id": 1,
                "anchor": {"domain":"virtual","address":0x140002000_u64,"length":1,"offset":null,"slice":null},
                "value": {"kind":"name","value":"buffer"}
            });
            let bytes = |file: &Value| serde_json::to_vec(file).unwrap();
            let decoded = Sidecar::decode(&bytes(&file)).unwrap();
            let saved = written(&decoded);
            assert_eq!(saved["version"], 5);
            let anchor = &saved["metadata"]["annotations"][0]["anchor"];
            assert_eq!(anchor.get("offset"), Some(&Value::Null));
            assert_eq!(anchor["address"], 0x140002000_u64);
            let again = Sidecar::decode(&bytes(&saved)).unwrap();
            assert_eq!(again.metadata.annotations, decoded.metadata.annotations);
            for older in [if id { 2 } else { 3 }, 4] {
                file["version"] = json!(older);
                assert!(refused(&bytes(&file)).to_string().contains("version 5"));
            }
            file["version"] = json!(5);
            for domain in ["file", "slice"] {
                file["metadata"]["annotations"][0]["anchor"]["domain"] = json!(domain);
                assert_eq!(refused(&bytes(&file)).kind(), io::ErrorKind::InvalidData);
            }
            let anchor = &mut file["metadata"]["annotations"][0]["anchor"];
            anchor["domain"] = json!("virtual");
            anchor.as_object_mut().unwrap().remove("offset");
            assert_eq!(refused(&bytes(&file)).kind(), io::ErrorKind::InvalidData);
        }
    }

    #[test]
    fn a_names_file_path_takes_version_6_and_is_checked() {
        let with = |version: u32, names: Value| {
            let mut file: Value =
                serde_json::from_slice(&color_file(version, true, json!("cyan"))).unwrap();
            file["metadata"]["names_file"] = names;
            serde_json::to_vec(&file).unwrap()
        };
        for names in [
            json!({"relative": "имена/проект.names"}),
            json!({"relative": "a.b.NAMES"}),
            json!({"absolute": "/srv/имена/x.names"}),
            json!({"absolute": "C:\\work\\x.names"}),
        ] {
            let sidecar = Sidecar::decode(&with(6, names.clone())).unwrap();
            let mut file = written(&sidecar);
            assert_eq!(file["version"], 6);
            assert_eq!(file["metadata"]["names_file"], names);
            // Without the path the file goes back to the oldest version.
            file["metadata"]
                .as_object_mut()
                .unwrap()
                .remove("names_file");
            let sidecar = Sidecar::decode(&serde_json::to_vec(&file).unwrap()).unwrap();
            assert_eq!(written(&sidecar)["version"], 2);
            for older in [2, 4, 5] {
                let error = refused(&with(older, names.clone())).to_string();
                assert_eq!(error, "A Names file path requires sidecar version 6");
            }
        }
        // F11 replaces the proposed file without a question.
        for names in [
            json!({"relative": "../x.names"}),
            json!({"relative": "a\\..\\x.names"}),
            json!({"relative": "/x.names"}),
            json!({"relative": "a//x.names"}),
            json!({"relative": ""}),
            json!({"absolute": "/home/user/.profile"}),
            json!({"absolute": "/home/user/names"}),
            json!({"absolute": "/x.names/"}),
            json!({"absolute": "/x\u{1b}[2J.names"}),
            json!({"absolute": format!("/{}.names", "x".repeat(4096))}),
            json!({"other": "/x.names"}),
            json!("/x.names"),
        ] {
            let error = refused(&with(6, names.clone()));
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{names}");
        }
    }

    #[test]
    fn the_source_of_an_imported_name_takes_version_7() {
        let with = |version: u32, value: Value, imported: Value| {
            let mut file: Value =
                serde_json::from_slice(&color_file(version, true, json!("cyan"))).unwrap();
            let entry = &mut file["metadata"]["annotations"][0];
            if value["kind"] == "name" {
                entry["anchor"]["length"] = json!(1);
            }
            entry["value"] = value;
            entry["imported"] = imported;
            serde_json::to_vec(&file).unwrap()
        };
        let name = json!({"kind": "name", "value": "start"});
        for (source, label) in [("map", "Map file"), ("names", "Names file")] {
            let sidecar = Sidecar::decode(&with(7, name.clone(), json!(source))).unwrap();
            assert_eq!(sidecar.metadata.annotations.entries()[0].source(), label);
            let mut file = written(&sidecar);
            assert_eq!(file["version"], 7);
            assert_eq!(file["metadata"]["annotations"][0]["imported"], source);
            // Without the source the file goes back to the oldest version.
            file["metadata"]["annotations"][0]
                .as_object_mut()
                .unwrap()
                .remove("imported");
            let sidecar = Sidecar::decode(&serde_json::to_vec(&file).unwrap()).unwrap();
            assert_eq!(sidecar.metadata.annotations.entries()[0].source(), "User");
            assert_eq!(written(&sidecar)["version"], 2);
            for older in [2, 4, 5, 6] {
                let error = refused(&with(older, name.clone(), json!(source))).to_string();
                assert_eq!(
                    error,
                    "The source of an imported name requires sidecar version 7"
                );
            }
        }
        // Only names and comments come from a file, and from a known kind.
        let color = json!({"kind": "color", "value": "cyan"});
        for file in [with(7, color, json!("map")), with(7, name, json!("other"))] {
            assert_eq!(refused(&file).kind(), io::ErrorKind::InvalidData);
        }
    }

    #[test]
    fn a_newer_version_is_refused_by_its_number_before_its_fields() {
        let mut file: Value = serde_json::from_slice(&color_file(4, true, json!(0x4F))).unwrap();
        file["version"] = json!(8);
        file["metadata"]["future"] = json!(true);
        let error = refused(&serde_json::to_vec(&file).unwrap());
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            error.to_string(),
            "annotation sidecar version 8 is newer than this hiewbie reads (up to 7)"
        );
        file["format"] = json!("other-annotations");
        let error = refused(&serde_json::to_vec(&file).unwrap());
        assert_eq!(error.to_string(), "not a hiewbie annotation sidecar");
        // Version 0 and a portable version 2 stay unsupported.
        for (version, id) in [(0, true), (2, false), (3, true)] {
            let error = refused(&color_file(version, id, json!("cyan")));
            assert_eq!(
                error.to_string(),
                "unsupported annotation sidecar format or version"
            );
        }
    }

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
