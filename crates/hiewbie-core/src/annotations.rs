//! Revision-local analysis metadata. Sidecar I/O is owned by the adapter.

pub mod sidecar;

use std::collections::BTreeSet;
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

impl MarkColor {
    pub const ALL: [Self; 4] = [Self::Yellow, Self::Cyan, Self::Green, Self::Magenta];

    /// The name a sidecar, a command and a report use.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Yellow => "yellow",
            Self::Cyan => "cyan",
            Self::Green => "green",
            Self::Magenta => "magenta",
        }
    }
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
    /// The extension a name or comment came from. Any change by the user
    /// clears it, and the entry is then the user's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

/// What keeping the findings of an extension did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeptFindings {
    Added {
        names: usize,
        comments: usize,
        /// Findings whose first byte has another name or comment already.
        skipped: usize,
    },
    /// The same entries were there, or none of the earlier ones apply, so
    /// they were removed.
    Removed { names: usize, comments: usize },
}

impl KeptFindings {
    /// Whether the annotations differ from before.
    #[must_use]
    pub fn changed(self) -> bool {
        !matches!(
            self,
            Self::Added {
                names: 0,
                comments: 0,
                ..
            }
        )
    }

    /// What to tell the user.
    #[must_use]
    pub fn summary(self) -> String {
        let entries = |names, comments| {
            let count = |count, kind| {
                let plural = if count == 1 { "" } else { "s" };
                (count != 0).then(|| format!("{count} {kind}{plural}"))
            };
            let parts = [count(names, "name"), count(comments, "comment")];
            let parts: Vec<_> = parts.into_iter().flatten().collect();
            parts.join(" and ")
        };
        match self {
            Self::Added { skipped: 0, .. } if !self.changed() => "No findings to keep".into(),
            Self::Added { skipped, .. } if !self.changed() => {
                format!("Nothing added; {skipped} already there")
            }
            Self::Added {
                names,
                comments,
                skipped,
            } => {
                let skipped = match skipped {
                    0 => String::new(),
                    _ => format!("; {skipped} already there"),
                };
                format!("Added {}{skipped}", entries(names, comments))
            }
            Self::Removed { names, comments } => {
                format!("Removed {}", entries(names, comments))
            }
        }
    }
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
                    && entry.owner.as_deref().is_none_or(|owner| {
                        entry.value.text().is_some() && crate::extensions::valid_id(owner)
                    })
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
            self.0[index] = Annotation {
                id,
                anchor,
                value,
                owner: None,
            };
        } else {
            if self.0.len() >= MAX_ANNOTATIONS {
                return Err(Error::LimitExceeded {
                    resource: "annotations",
                    limit: MAX_ANNOTATIONS,
                });
            }
            let id = self.next_id()?;
            self.0.push(Annotation {
                id,
                anchor,
                value,
                owner: None,
            });
        }
        Ok(())
    }

    fn next_id(&self) -> Result<u64, Error> {
        self.0
            .last()
            .map_or(0, |entry| entry.id)
            .checked_add(1)
            .ok_or(Error::Unavailable("Annotation IDs exhausted"))
    }

    /// Replace the names and comments of an extension with `findings`, or
    /// remove them if they are the same. A byte that has a name or comment from
    /// anyone else keeps it.
    pub(crate) fn toggle_owned(
        &mut self,
        owner: &str,
        findings: impl Iterator<Item = (FileOffset, AnnotationValue)>,
    ) -> Result<KeptFindings, Error> {
        let mut kept = Self(
            self.0
                .iter()
                .filter(|entry| entry.owner.as_deref() != Some(owner))
                .cloned()
                .collect(),
        );
        let is_name = |value: &AnnotationValue| matches!(value, AnnotationValue::Name(_));
        let mut taken: BTreeSet<(u64, bool)> = kept
            .0
            .iter()
            .filter(|entry| !entry.anchor.stale && entry.value.text().is_some())
            .map(|entry| (entry.anchor.offset, is_name(&entry.value)))
            .collect();
        let (first, mut skipped) = (kept.0.len(), 0);
        let mut id = self.next_id()?;
        for (offset, value) in findings {
            if !taken.insert((offset.get(), is_name(&value))) {
                skipped += 1;
                continue;
            }
            if kept.0.len() == MAX_ANNOTATIONS {
                return Err(Error::LimitExceeded {
                    resource: "annotations",
                    limit: MAX_ANNOTATIONS,
                });
            }
            let point = FileRange { offset, len: 1 };
            kept.0.push(Annotation {
                id,
                anchor: AnnotationAnchor::at(point, AnnotationDomain::File, None)?,
                value: match value {
                    AnnotationValue::Name(text) => AnnotationValue::Name(shortened(text)),
                    AnnotationValue::Comment(text) => AnnotationValue::Comment(shortened(text)),
                    AnnotationValue::Color(_) => value,
                },
                owner: Some(owner.into()),
            });
            id = id
                .checked_add(1)
                .ok_or(Error::Unavailable("Annotation IDs exhausted"))?;
        }
        let added = kept.0.split_off(first);
        let earlier: Vec<_> = self
            .0
            .iter()
            .filter(|entry| entry.owner.as_deref() == Some(owner))
            .map(|entry| (entry.anchor, &entry.value))
            .collect();
        let same = added
            .iter()
            .map(|entry| (entry.anchor, &entry.value))
            .eq(earlier.iter().copied());
        let count = |values: &mut dyn Iterator<Item = &AnnotationValue>| {
            let (names, comments): (Vec<_>, Vec<_>) = values.partition(|value| is_name(value));
            (names.len(), comments.len())
        };
        let result = if !earlier.is_empty() && (same || added.is_empty()) {
            let (names, comments) = count(&mut earlier.iter().map(|(_, value)| *value));
            KeptFindings::Removed { names, comments }
        } else {
            let (names, comments) = count(&mut added.iter().map(|entry| &entry.value));
            kept.0.extend(added);
            KeptFindings::Added {
                names,
                comments,
                skipped,
            }
        };
        *self = kept;
        Ok(result)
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

/// A label has fewer characters than an annotation has bytes, but they may be
/// longer than one byte.
fn shortened(mut text: String) -> String {
    while text.len() > MAX_ANNOTATION_TEXT {
        text.pop();
    }
    text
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
            owner: None,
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

    #[test]
    fn comments_of_an_extension_stay_apart_from_the_users() {
        let mut annotations = Annotations::default();
        let at = |offset| {
            let point = FileRange {
                offset: FileOffset::new(offset),
                len: 1,
            };
            AnnotationAnchor::at(point, AnnotationDomain::File, None).unwrap()
        };
        let comment = |text: &str| AnnotationValue::Comment(text.into());
        annotations.put(None, at(4), comment("mine")).unwrap();
        annotations
            .put(None, at(8), AnnotationValue::Name("entry".into()))
            .unwrap();
        let keep = |annotations: &mut Annotations, owner: &str, findings: &[(u64, &str)]| {
            let findings: Vec<_> = findings
                .iter()
                .map(|&(offset, text)| (FileOffset::new(offset), text.to_owned()))
                .collect();
            let comments = findings
                .into_iter()
                .map(|(offset, text)| (offset, AnnotationValue::Comment(text)));
            annotations.toggle_owned(owner, comments)
        };
        let texts = |annotations: &Annotations| -> Vec<(u64, String, Option<String>)> {
            let mut texts: Vec<_> = annotations
                .entries()
                .iter()
                .map(|entry| {
                    let text = entry.value.text().unwrap().to_owned();
                    (entry.anchor.offset, text, entry.owner.clone())
                })
                .collect();
            texts.sort();
            texts
        };
        let before = annotations.clone();

        // A name does not block a comment, another comment does, and the first
        // of two findings at one byte wins.
        let findings = [(2, "a"), (4, "b"), (8, "c"), (8, "d")];
        assert_eq!(
            keep(&mut annotations, "runs", &findings).unwrap(),
            KeptFindings::Added {
                names: 0,
                comments: 2,
                skipped: 2
            }
        );
        assert!(annotations.validate());
        let owned = |offset, text: &str| (offset, text.to_owned(), Some("runs".to_owned()));
        let own = |offset, text: &str| (offset, text.to_owned(), None);
        assert_eq!(
            texts(&annotations),
            [
                owned(2, "a"),
                own(4, "mine"),
                owned(8, "c"),
                own(8, "entry")
            ]
        );

        // Other findings replace them; another extension does not touch them.
        assert_eq!(
            keep(&mut annotations, "runs", &[(3, "a"), (8, "c")]).unwrap(),
            KeptFindings::Added {
                names: 0,
                comments: 2,
                skipped: 0
            }
        );
        assert_eq!(
            keep(&mut annotations, "other", &[(3, "z")]).unwrap(),
            KeptFindings::Added {
                names: 0,
                comments: 0,
                skipped: 1
            }
        );
        // The same findings again remove them.
        let mut removed = annotations.clone();
        assert_eq!(
            keep(&mut removed, "runs", &[(3, "a"), (8, "c")]).unwrap(),
            KeptFindings::Removed {
                names: 0,
                comments: 2
            }
        );
        assert_eq!(removed, before);
        // So does a run that no longer finds anything.
        let mut removed = annotations.clone();
        let outcome = keep(&mut removed, "runs", &[]).unwrap();
        assert_eq!(
            outcome,
            KeptFindings::Removed {
                names: 0,
                comments: 2
            }
        );
        assert_eq!(removed, before);
        let outcome = keep(&mut removed, "runs", &[]).unwrap();
        assert_eq!(outcome.summary(), "No findings to keep");
        assert!(!outcome.changed());

        // An edited comment is the user's and survives.
        let id = annotations
            .entries()
            .iter()
            .find(|entry| entry.anchor.offset == 3)
            .unwrap()
            .id;
        annotations
            .put(Some(id), at(3), comment("checked"))
            .unwrap();
        keep(&mut annotations, "runs", &[(8, "c")]).unwrap();
        assert!(texts(&annotations).contains(&own(3, "checked")));

        // The sidecar keeps the owner and refuses one that cannot exist.
        keep(&mut annotations, "runs", &[(9, "c")]).unwrap();
        let stored = serde_json::to_string(&annotations).unwrap();
        assert_eq!(
            serde_json::from_str::<Annotations>(&stored).unwrap(),
            annotations
        );
        assert_eq!(stored.matches("owner").count(), 1);
        annotations.0.last_mut().unwrap().owner = Some("Not an ID".into());
        assert!(!annotations.validate());
    }

    #[test]
    fn names_of_an_extension_do_not_replace_a_name_of_the_user() {
        let mut annotations = Annotations(vec![name(5, "mine".into())]);
        let before = annotations.clone();
        let at = |offset| FileOffset::new(offset);
        let name = |text: &str| AnnotationValue::Name(text.into());
        let findings = [
            (at(2), name("start")),
            (at(4), name("other")),
            // A name and a comment can share a byte.
            (at(4), AnnotationValue::Comment("a remark".into())),
            (at(6), name("end")),
        ];
        let keep = |annotations: &mut Annotations| {
            annotations
                .toggle_owned("map", findings.clone().into_iter())
                .unwrap()
        };
        let outcome = keep(&mut annotations);
        assert!(outcome.changed());
        assert_eq!(
            outcome.summary(),
            "Added 2 names and 1 comment; 1 already there"
        );
        assert!(annotations.validate());
        let names: Vec<_> = annotations
            .entries()
            .iter()
            .filter_map(|entry| match &entry.value {
                AnnotationValue::Name(text) => Some((entry.anchor.offset, text.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(names, [(4, "mine"), (2, "start"), (6, "end")]);
        let stored = serde_json::to_string(&annotations).unwrap();
        assert_eq!(
            serde_json::from_str::<Annotations>(&stored).unwrap(),
            annotations
        );
        let outcome = keep(&mut annotations);
        assert_eq!(outcome.summary(), "Removed 2 names and 1 comment");
        assert_eq!(annotations, before);
        let taken = [(at(4), name("other"))].into_iter();
        let outcome = annotations.toggle_owned("map", taken).unwrap();
        assert_eq!(outcome.summary(), "Nothing added; 1 already there");
        assert!(!outcome.changed());
        // A color has no owner.
        annotations.0[0].value = AnnotationValue::Color(MarkColor::Cyan);
        annotations.0[0].owner = Some("map".into());
        assert!(!annotations.validate());
    }

    #[test]
    fn keeping_findings_is_complete_or_changes_nothing() {
        let entries = (1..MAX_ANNOTATIONS as u64)
            .map(|id| name(id, "n".into()))
            .collect();
        let mut annotations = Annotations(entries);
        let before = annotations.clone();
        let findings = |count: u64| {
            (0..count).map(|offset| {
                let text = "\u{10348}".repeat(64);
                (FileOffset::new(offset), AnnotationValue::Comment(text))
            })
        };
        assert!(annotations.toggle_owned("runs", findings(2)).is_err());
        assert_eq!(annotations, before);
        assert!(annotations.toggle_owned("runs", findings(1)).is_ok());
        assert!(annotations.validate());
        let kept = annotations.entries().last().unwrap();
        assert_eq!(kept.value.text().unwrap().len(), MAX_ANNOTATION_TEXT);
    }
}
