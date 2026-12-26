use hiewbie_core::annotations::sidecar::{Metadata, Sidecar, SourceRevision};
use hiewbie_core::annotations::{
    AnnotationDialog, AnnotationDomain, AnnotationValue, MarkColor, SavedColor,
};
use hiewbie_core::{ByteSource, Command, Error, FileOffset, MAX_READ_BYTES};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::{Session, Style};

#[derive(Serialize, Debug)]
pub(super) struct AnnotationRow {
    id: String,
    domain: AnnotationDomain,
    address: String,
    length: String,
    value: AnnotationValue,
    /// The extension the comment came from.
    owner: Option<String>,
    resolved: bool,
    virtual_only: bool,
}

#[derive(Serialize, Debug)]
pub(super) struct AnnotationFrame {
    bookmarks: bool,
    rows: Vec<AnnotationRow>,
}

pub(super) struct AnnotationTransfer {
    input: Option<Sidecar>,
    offset: u64,
    length: u64,
    hash: Sha256,
    buffer: Vec<u8>,
}

impl<S: ByteSource> Session<S> {
    pub(super) fn annotation_frame(&self) -> Option<AnnotationFrame> {
        self.annotations_visible.then(|| AnnotationFrame {
            bookmarks: self.editor.persistent_bookmarks().is_some(),
            rows: self
                .editor
                .annotations()
                .entries()
                .iter()
                .map(|entry| AnnotationRow {
                    id: entry.id.to_string(),
                    domain: entry.anchor.domain,
                    address: format!("{:X}", entry.anchor.address),
                    length: entry.anchor.length.to_string(),
                    value: entry.value.clone(),
                    owner: entry.owner.clone(),
                    resolved: self.editor.annotation_range(entry.id).is_some(),
                    virtual_only: entry
                        .anchor
                        .virtual_only(self.editor.executable())
                        .is_some(),
                })
                .collect(),
        })
    }

    /// A user color first; otherwise a visible extension mark.
    pub(super) fn annotation_style(&self, offset: FileOffset) -> Option<Style> {
        self.editor
            .annotation_color(offset)
            .map(|color| match color {
                SavedColor::Named(MarkColor::Yellow) => Style::AnnotationYellow,
                SavedColor::Named(MarkColor::Cyan) => Style::AnnotationCyan,
                SavedColor::Named(MarkColor::Green) => Style::AnnotationGreen,
                SavedColor::Named(MarkColor::Magenta) => Style::AnnotationMagenta,
                SavedColor::Attribute(attribute) => Style::AnnotationAttribute(attribute),
            })
            .or_else(|| {
                let marked = self.editor.extension_mark(offset);
                marked.then(|| match self.editor.extension_color(offset) {
                    None => Style::ExtensionMark,
                    Some(MarkColor::Yellow) => Style::ExtensionYellow,
                    Some(MarkColor::Cyan) => Style::ExtensionCyan,
                    Some(MarkColor::Green) => Style::ExtensionGreen,
                    Some(MarkColor::Magenta) => Style::ExtensionMagenta,
                })
            })
    }

    pub(super) fn annotation_bookmarks(&mut self, enabled: bool) -> Result<(), Error> {
        self.editor
            .dispatch(Command::OpenAnnotations(AnnotationDialog::List))?;
        self.editor.set_bookmark_persistence(enabled);
        Ok(())
    }

    pub(crate) fn start_annotation_transfer(&mut self, bytes: Option<&[u8]>) -> Result<(), Error> {
        if self.annotation_transfer.is_some() || self.replay.is_some() || self.editor.is_searching()
        {
            return Err(Error::Unavailable(
                "Finish or cancel the current operation first",
            ));
        }
        self.editor
            .dispatch(Command::OpenAnnotations(AnnotationDialog::List))?;
        let length = self.editor.document().source().len();
        let input = bytes
            .map(Sidecar::decode)
            .transpose()
            .map_err(annotation_error)?;
        if input
            .as_ref()
            .is_some_and(|sidecar| sidecar.source.len != length)
        {
            return Err(Error::Unavailable(
                "Annotations belong to a different file revision",
            ));
        }
        self.annotation_transfer = Some(AnnotationTransfer {
            input,
            offset: 0,
            length,
            hash: Sha256::new(),
            buffer: vec![0; MAX_READ_BYTES],
        });
        self.request_failed = false;
        self.status = "Verifying annotation source · Esc cancels".into();
        Ok(())
    }

    /// The worker yields between steps. No metadata changes before the entire
    /// selected source has been verified and the editor still accepts metadata.
    pub(crate) fn step_annotation_transfer(&mut self) -> Result<Option<Vec<u8>>, Error> {
        let mut job = self
            .annotation_transfer
            .take()
            .ok_or(Error::Unavailable("No annotation transfer is active"))?;
        let count = self
            .editor
            .document_mut()
            .read_source_at(FileOffset::new(job.offset), &mut job.buffer)?;
        job.hash.update(&job.buffer[..count]);
        job.offset += count as u64;
        if job.offset < job.length {
            self.annotation_transfer = Some(job);
            return Ok(None);
        }

        self.editor
            .dispatch(Command::OpenAnnotations(AnnotationDialog::List))?;
        let source = SourceRevision {
            id: None,
            len: job.length,
            sha256: job.hash.finalize().into(),
        };
        if let Some(sidecar) = job.input {
            if !sidecar.source.matches_content(source) {
                return Err(Error::Unavailable(
                    "Annotations belong to a different file revision",
                ));
            }
            let Metadata {
                annotations,
                bookmarks,
                text_profile,
                names_file,
            } = sidecar.metadata;
            self.editor.replace_annotations(annotations)?;
            if let Some(bookmarks) = bookmarks {
                self.editor.restore_bookmarks(bookmarks)?;
            } else {
                self.editor.set_bookmark_persistence(false);
            }
            // Preserve a native profile when transferring a sidecar back to
            // the terminal. The browser has separate Text display preferences.
            self.annotation_text_profile = text_profile;
            self.annotation_names_file = names_file;
            self.status = "Annotations imported".into();
            Ok(Some(Vec::new()))
        } else {
            let metadata = Metadata {
                annotations: self.editor.annotations().clone(),
                bookmarks: self.editor.persistent_bookmarks().cloned(),
                text_profile: self.annotation_text_profile,
                names_file: self.annotation_names_file.clone(),
            };
            let bytes = Sidecar::encode(source, &metadata).map_err(annotation_error)?;
            self.status = "Annotations ready to download".into();
            Ok(Some(bytes))
        }
    }

    pub(crate) fn cancel_annotation_transfer(&mut self) {
        if self.annotation_transfer.take().is_some() {
            self.status = "Annotation transfer canceled".into();
        }
    }
}

fn annotation_error(error: std::io::Error) -> Error {
    Error::Analysis(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::annotations::sidecar::{FileIdentity, NamesFile, TextProfile};
    use hiewbie_core::annotations::{AnnotationText, TextAnnotation};
    use hiewbie_core::encoding::EncodingId;
    use hiewbie_core::{BookmarkCommand, BookmarkViewport, MemorySource, ViewMode};

    fn finish(session: &mut Session<MemorySource>) -> Result<Vec<u8>, Error> {
        loop {
            if let Some(bytes) = session.step_annotation_transfer()? {
                return Ok(bytes);
            }
        }
    }

    #[test]
    fn browser_virtual_only_names_keep_the_address_without_enabling_follow() {
        use hiewbie_core::annotations::name_transfer::{ImportChoice, NameFormat, parse};

        let bytes = super::super::pe_checksum_fixture::sample(0x8664);
        let mut source = Session::new(MemorySource::new(bytes.clone()));
        let records = parse(b".00401500  buffer\n", NameFormat::Namet).unwrap();
        let plan = source.editor.preview_name_transfer(records).unwrap();
        source
            .editor
            .apply_name_transfer(&plan, ImportChoice::Replace)
            .unwrap();
        source.start_annotation_transfer(None).unwrap();
        let portable = finish(&mut source).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&portable).unwrap();
        // An imported name keeps its source.
        assert_eq!(json["version"], 7);
        assert!(json["source"].get("id").is_none());
        let mut session = Session::new(MemorySource::new(bytes));
        session.start_annotation_transfer(Some(&portable)).unwrap();
        assert!(finish(&mut session).unwrap().is_empty());
        session.annotations_visible = true;
        let frame = session.annotation_frame().unwrap();
        let row = &frame.rows[0];
        assert_eq!(row.address, "401500");
        assert!(row.virtual_only);
        assert!(!row.resolved);
        let cursor = session.editor.cursor();
        assert!(session.editor.dispatch(Command::GotoAnnotation(1)).is_err());
        assert_eq!(session.editor.cursor(), cursor);
        assert!(!session.dirty());
        session.start_annotation_transfer(None).unwrap();
        assert_eq!(finish(&mut session).unwrap(), portable);
    }

    #[test]
    fn browser_draws_and_exports_palette_attributes_as_version_4() {
        let original = b"0123456789".to_vec();
        let mut session = Session::new(MemorySource::new(original.clone()));
        session
            .editor
            .dispatch(Command::Goto(FileOffset::new(2)))
            .unwrap();
        session
            .editor
            .dispatch(Command::SetAnnotationColor(SavedColor::Attribute(0x4F)))
            .unwrap();
        let class = session
            .annotation_style(FileOffset::new(2))
            .map(|style| serde_json::to_value(style).unwrap());
        assert_eq!(
            class,
            Some(serde_json::json!("annotation_attribute fg-f bg-4"))
        );
        let named = session.annotation_style(FileOffset::new(3));
        assert!(named.is_none());

        session.start_annotation_transfer(None).unwrap();
        let exported = finish(&mut session).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&exported).unwrap();
        assert_eq!(json["version"], 4);
        assert!(json["source"].get("id").is_none());
        assert_eq!(
            json["metadata"]["annotations"][0]["value"],
            serde_json::json!({"kind": "color", "value": 0x4F})
        );
        let mut imported = Session::new(MemorySource::new(original));
        imported.start_annotation_transfer(Some(&exported)).unwrap();
        assert!(finish(&mut imported).unwrap().is_empty());
        assert_eq!(
            imported.editor.annotation_color(FileOffset::new(2)),
            Some(SavedColor::Attribute(0x4F))
        );
    }

    #[test]
    fn browser_annotation_transfer_preserves_native_encoding_in_portable_exports() {
        let original = [0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2];
        let profile = TextProfile {
            mode: 0,
            odd: false,
            code_page: 1,
            native_encoding: EncodingId::resolve("CP-1251"),
        };
        let source = SourceRevision {
            id: Some(FileIdentity {
                volume: 1,
                index: 2,
            }),
            len: original.len() as u64,
            sha256: Sha256::digest(original).into(),
        };
        let names = NamesFile::Relative("имена/x.names".into());
        let bytes = Sidecar::encode(
            source,
            &Metadata {
                text_profile: Some(profile),
                names_file: Some(names.clone()),
                ..Metadata::default()
            },
        )
        .unwrap();
        let mut session = Session::new(MemorySource::new(original.to_vec()));
        session.start_annotation_transfer(Some(&bytes)).unwrap();
        assert!(finish(&mut session).unwrap().is_empty());
        session.start_annotation_transfer(None).unwrap();
        let exported = finish(&mut session).unwrap();
        let portable = Sidecar::decode(&exported).unwrap();
        assert_eq!(portable.source.id, None);
        assert!(portable.source.matches_content(source));
        assert_eq!(portable.metadata.text_profile, Some(profile));
        assert_eq!(portable.metadata.names_file, Some(names));
        let json: serde_json::Value = serde_json::from_slice(&exported).unwrap();
        assert_eq!(json["version"], 6);
        assert_eq!(
            json["metadata"]["text_profile"]["native_encoding"],
            "windows-1251"
        );
        let mut unchanged = [0; 6];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut unchanged)
            .unwrap();
        assert_eq!(unchanged, original);
        assert!(!session.dirty());
    }

    #[test]
    fn browser_annotation_transfer_verifies_content_before_replacing_metadata() {
        let original = vec![0x51; MAX_READ_BYTES + 5];
        let mut source = Session::new(MemorySource::new(original.clone()));
        source
            .editor
            .dispatch(Command::SetMode(ViewMode::Hex))
            .unwrap();
        source
            .editor
            .dispatch(Command::Goto(FileOffset::new(1)))
            .unwrap();
        source
            .editor
            .dispatch(Command::SetAnnotationText {
                kind: TextAnnotation::Name,
                domain: AnnotationDomain::File,
                text: AnnotationText::new("Entry α").unwrap(),
                id: None,
            })
            .unwrap();
        source
            .editor
            .dispatch(Command::SetAnnotationColor(MarkColor::Cyan.into()))
            .unwrap();
        source.annotation_bookmarks(true).unwrap();
        source
            .editor
            .dispatch(Command::Bookmark(BookmarkCommand::Store(
                BookmarkViewport::default(),
            )))
            .unwrap();
        source.start_annotation_transfer(None).unwrap();
        assert!(source.step_annotation_transfer().unwrap().is_none());
        let bytes = finish(&mut source).unwrap();
        let sidecar = Sidecar::decode(&bytes).unwrap();
        assert_eq!(sidecar.source.id, None);
        assert_eq!(
            sidecar.source.sha256,
            <[u8; 32]>::from(Sha256::digest(&original))
        );
        assert_eq!(sidecar.metadata.annotations, *source.editor.annotations());
        assert_eq!(
            sidecar.metadata.bookmarks.as_ref(),
            source.editor.persistent_bookmarks()
        );

        let mut same = Session::new(MemorySource::new(original.clone()));
        same.start_annotation_transfer(Some(&bytes)).unwrap();
        assert!(same.step_annotation_transfer().unwrap().is_none());
        assert!(same.editor.annotations().entries().is_empty());
        same.cancel_annotation_transfer();
        assert!(same.step_annotation_transfer().is_err());
        assert!(same.editor.annotations().entries().is_empty());
        same.start_annotation_transfer(Some(&bytes)).unwrap();
        assert!(finish(&mut same).unwrap().is_empty());
        assert_eq!(same.editor.annotations(), source.editor.annotations());
        same.editor
            .dispatch(Command::SetMode(ViewMode::Text))
            .unwrap();
        let lines = same.text_lines().unwrap();
        assert!(matches!(lines[0][0].style, Style::Selected));
        assert!(matches!(lines[0][1].style, Style::AnnotationCyan));
        assert!(matches!(lines[0][2].style, Style::Plain));
        assert_eq!(
            same.editor.persistent_bookmarks(),
            source.editor.persistent_bookmarks()
        );
        assert!(!same.dirty());

        let mut wrong = Session::new(MemorySource::new(vec![0x50; original.len()]));
        wrong.start_annotation_transfer(Some(&bytes)).unwrap();
        assert!(finish(&mut wrong).is_err());
        assert!(wrong.editor.annotations().entries().is_empty());
        assert!(wrong.start_annotation_transfer(Some(b"{}")).is_err());
        wrong
            .editor
            .dispatch(Command::SetMode(ViewMode::Hex))
            .unwrap();
        wrong.editor.dispatch(Command::BeginEdit).unwrap();
        wrong.editor.dispatch(Command::WriteByte(0x77)).unwrap();
        assert!(wrong.start_annotation_transfer(Some(&bytes)).is_err());
        let mut pending = [0];
        wrong
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut pending)
            .unwrap();
        assert_eq!(pending, [0x77]);
        assert!(wrong.dirty());
    }
}
