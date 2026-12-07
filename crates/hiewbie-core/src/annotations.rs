//! Revision-local analysis metadata. Sidecar I/O is owned by the adapter.

pub mod sidecar;

use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::formats::{Executable, FileRange, SliceOffset, VirtualAddress};
use crate::{ByteSource, Document, Error, FileOffset};

pub mod name_transfer;

pub const MAX_ANNOTATIONS: usize = 1024;
pub const MAX_ANNOTATION_TEXT: usize = 160;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnotationDomain {
    #[default]
    File,
    Virtual,
    Slice,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkColor {
    Yellow,
    Cyan,
    Green,
    Magenta,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAnnotation {
    Name,
    Comment,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AnnotationText {
    bytes: [u8; MAX_ANNOTATION_TEXT],
    len: u8,
}

impl AnnotationText {
    pub fn new(text: &str) -> Option<Self> {
        if text.len() > MAX_ANNOTATION_TEXT || text.chars().any(char::is_control) {
            return None;
        }
        let mut bytes = [0; MAX_ANNOTATION_TEXT];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        Some(Self {
            bytes,
            len: text.len() as u8,
        })
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)])
            .expect("validated annotation text")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnnotationDialog {
    List,
    Text(TextAnnotation),
    Color,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum AnnotationValue {
    Name(String),
    Comment(String),
    Color(MarkColor),
}

impl AnnotationValue {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Name(text) | Self::Comment(text) => Some(text),
            Self::Color(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AnnotationAnchor {
    pub domain: AnnotationDomain,
    pub address: u64,
    pub offset: u64,
    pub length: u64,
    pub slice: Option<usize>,
    #[serde(default)]
    pub stale: bool,
}

impl AnnotationAnchor {
    pub(crate) fn at(
        range: FileRange,
        domain: AnnotationDomain,
        image: Option<&Executable>,
    ) -> Result<Self, Error> {
        let offset = range.offset.get();
        let image = image.filter(|_| domain != AnnotationDomain::File);
        let address = match (domain, image) {
            (AnnotationDomain::File, _) => Some(offset),
            (AnnotationDomain::Virtual, Some(image)) => image
                .unique_file_to_va(range.offset)
                .ok()
                .map(VirtualAddress::get),
            (AnnotationDomain::Slice, Some(image)) if image.selected_slice.is_some() => {
                image.file_to_slice(range.offset).ok().map(SliceOffset::get)
            }
            _ => None,
        };
        let anchor = Self {
            domain,
            address: address.ok_or(Error::Unavailable("No unique address in this domain"))?,
            offset,
            length: range.len,
            slice: image.and_then(|image| image.selected_slice),
            stale: false,
        };
        if !anchor.matches_domain(image) {
            return Err(Error::Unavailable(
                "The annotation crosses an address mapping boundary",
            ));
        }
        Ok(anchor)
    }

    fn end(&self) -> Option<u64> {
        self.offset.checked_add(self.length)
    }

    pub fn resolve(&self, len: u64, image: Option<&Executable>) -> Option<FileRange> {
        (!self.stale && self.end()? <= len && self.matches_domain(image)).then_some(FileRange {
            offset: FileOffset::new(self.offset),
            len: self.length,
        })
    }

    fn matches_domain(&self, image: Option<&Executable>) -> bool {
        if self.domain == AnnotationDomain::File {
            return self.offset == self.address && self.slice.is_none();
        }
        let Some(image) = image.filter(|image| image.selected_slice == self.slice) else {
            return false;
        };
        let resolve = |address| {
            match self.domain {
                AnnotationDomain::Virtual => image.unique_va_to_file(VirtualAddress::new(address)),
                AnnotationDomain::Slice if self.slice.is_some() => {
                    image.slice_to_file(SliceOffset::new(address))
                }
                _ => return None,
            }
            .ok()
            .map(FileOffset::get)
        };
        // Mapped annotations are single-byte points. Color ranges are physical.
        self.length == 1 && resolve(self.address) == Some(self.offset)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Annotation {
    pub id: u64,
    pub anchor: AnnotationAnchor,
    pub value: AnnotationValue,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Annotations(Vec<Annotation>);

impl Annotations {
    pub fn entries(&self) -> &[Annotation] {
        &self.0
    }

    pub fn validate(&self) -> bool {
        self.0.len() <= MAX_ANNOTATIONS
            && self.0.windows(2).all(|pair| pair[0].id < pair[1].id)
            && self.0.iter().all(|entry| {
                let anchor = entry.anchor;
                entry.id != 0
                    && anchor.length != 0
                    && anchor.end().is_some()
                    && match (&entry.value, anchor.domain) {
                        (AnnotationValue::Color(_), AnnotationDomain::File) => true,
                        (AnnotationValue::Color(_), _) => false,
                        _ => anchor.length == 1,
                    }
                    && match anchor.domain {
                        AnnotationDomain::File => {
                            anchor.offset == anchor.address && anchor.slice.is_none()
                        }
                        AnnotationDomain::Slice => anchor.slice.is_some(),
                        AnnotationDomain::Virtual => true,
                    }
                    && entry
                        .value
                        .text()
                        .is_none_or(|text| !text.is_empty() && AnnotationText::new(text).is_some())
            })
    }

    pub(crate) fn find(&self, id: u64) -> Result<&Annotation, Error> {
        self.0
            .iter()
            .find(|entry| entry.id == id)
            .ok_or(Error::Unavailable("Annotation no longer exists"))
    }

    pub(crate) fn put(
        &mut self,
        id: Option<u64>,
        anchor: AnnotationAnchor,
        value: AnnotationValue,
    ) -> Result<(), Error> {
        let existing = match id {
            Some(id) => Some(self.find(id)?),
            None => self.0.iter().find(|entry| {
                entry.anchor == anchor
                    && std::mem::discriminant(&entry.value) == std::mem::discriminant(&value)
            }),
        };
        if let Some(existing) = existing {
            let id = existing.id;
            let index = self
                .0
                .binary_search_by_key(&id, |entry| entry.id)
                .expect("existing annotation");
            self.0[index] = Annotation { id, anchor, value };
        } else {
            if self.0.len() >= MAX_ANNOTATIONS {
                return Err(Error::LimitExceeded {
                    resource: "annotations",
                    limit: MAX_ANNOTATIONS,
                });
            }
            let id = self
                .0
                .last()
                .map_or(0, |entry| entry.id)
                .checked_add(1)
                .ok_or(Error::Unavailable("Annotation IDs exhausted"))?;
            self.0.push(Annotation { id, anchor, value });
        }
        Ok(())
    }

    pub(crate) fn remove(&mut self, id: u64) -> Result<(), Error> {
        let index = self
            .0
            .binary_search_by_key(&id, |entry| entry.id)
            .map_err(|_| Error::Unavailable("Annotation no longer exists"))?;
        self.0.remove(index);
        Ok(())
    }

    /// Retain the old coordinates as quarantined records for explicit repair.
    pub fn mark_stale(&mut self) {
        for entry in &mut self.0 {
            entry.anchor.stale = true;
        }
    }

    pub(crate) fn rebase<S: ByteSource>(&mut self, document: &Document<S>) {
        if !document.has_structural_edits() {
            return;
        }
        let map = document.source_provenance();
        for entry in &mut self.0 {
            let anchor = &mut entry.anchor;
            if anchor.stale {
                continue;
            }
            let Some(offset) = map.rebase(anchor.offset..anchor.offset + anchor.length) else {
                anchor.stale = true;
                continue;
            };
            anchor.offset = offset;
            if anchor.domain == AnnotationDomain::File {
                anchor.address = offset;
            }
        }
    }
}

// One revision's surviving source intervals. Copies do not inherit anchors.
#[derive(Debug)]
pub(crate) struct SourceProvenance(pub Vec<(Range<u64>, u64)>);

impl SourceProvenance {
    pub(crate) fn rebase(&self, range: Range<u64>) -> Option<u64> {
        let first = self
            .0
            .partition_point(|(source, _)| source.end <= range.start);
        let (source, logical) = self.0.get(first)?;
        let offset = logical.checked_add(range.start.checked_sub(source.start)?)?;
        let mut source_end = source.end;
        let mut logical_end = logical.checked_add(source.end - source.start)?;
        for (next, logical) in &self.0[first + 1..] {
            if source_end >= range.end {
                break;
            }
            if next.start != source_end || *logical != logical_end {
                return None;
            }
            source_end = next.end;
            logical_end = logical.checked_add(next.end - next.start)?;
        }
        (source_end >= range.end).then_some(offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(id: u64, text: String) -> Annotation {
        Annotation {
            id,
            anchor: AnnotationAnchor {
                domain: AnnotationDomain::File,
                address: id - 1,
                offset: id - 1,
                length: 1,
                slice: None,
                stale: false,
            },
            value: AnnotationValue::Name(text),
        }
    }

    #[test]
    fn text_and_entry_limits_are_validated_at_the_storage_boundary() {
        assert!(AnnotationText::new(&"é".repeat(MAX_ANNOTATION_TEXT / 2)).is_some());
        assert!(AnnotationText::new(&"é".repeat(MAX_ANNOTATION_TEXT / 2 + 1)).is_none());
        assert!(AnnotationText::new("line\nbreak").is_none());

        let entries = (1..=MAX_ANNOTATIONS as u64)
            .map(|id| name(id, "n".into()))
            .collect();
        let mut annotations = Annotations(entries);
        assert!(annotations.validate());
        annotations
            .0
            .push(name(MAX_ANNOTATIONS as u64 + 1, "n".into()));
        assert!(!annotations.validate());

        annotations.0.pop();
        annotations.0[1].id = 1;
        assert!(!annotations.validate());
        annotations.0[1].id = 2;
        annotations.0[1].value = AnnotationValue::Name("x".repeat(MAX_ANNOTATION_TEXT + 1));
        assert!(!annotations.validate());
    }
}
