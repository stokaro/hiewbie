//! Revision-local analysis metadata. Sidecar I/O is owned by the adapter.

pub mod sidecar;

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::formats::{AddressError, Executable, FileRange, SliceOffset, VirtualAddress};
use crate::{ByteSource, Document, Error, FileOffset};

pub mod name_transfer;

/// Names, comments and color marks of one file together.
pub const MAX_ANNOTATIONS: usize = 16 * 1024;
/// A view looks at all color marks for each byte that it shows.
pub const MAX_COLOR_MARKS: usize = 1024;
pub const MAX_ANNOTATION_TEXT: usize = 160;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize)]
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

/// The color of a saved mark. Every sidecar version stores the four named
/// colors. A console attribute, as HIEW's Alt+M palette chooses it (background
/// in the high four bits, foreground in the low four), needs sidecar version 4.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum SavedColor {
    Named(MarkColor),
    Attribute(u8),
}

impl SavedColor {
    /// The attributes that the views draw for the named colors on the Hex
    /// background. These stay named, so older versions can still read them.
    const NAMED: [(u8, MarkColor); 4] = [
        (0x1E, MarkColor::Yellow),
        (0x30, MarkColor::Cyan),
        (0x1A, MarkColor::Green),
        (0x1D, MarkColor::Magenta),
    ];

    /// A palette choice, kept as a named color where one draws the same.
    #[must_use]
    pub fn from_attribute(attribute: u8) -> Self {
        Self::NAMED
            .iter()
            .find_map(|&(named, color)| (named == attribute).then_some(Self::Named(color)))
            .unwrap_or(Self::Attribute(attribute))
    }

    /// The console attribute the palette shows for this color.
    #[must_use]
    pub fn attribute(self) -> u8 {
        match self {
            Self::Named(color) => Self::NAMED
                .iter()
                .find_map(|&(attribute, named)| (named == color).then_some(attribute))
                .expect("every named color has an attribute"),
            Self::Attribute(attribute) => attribute,
        }
    }

    /// The same color in its stored form: an attribute that a named color
    /// draws becomes that name.
    #[must_use]
    pub fn canonical(self) -> Self {
        Self::from_attribute(self.attribute())
    }

    /// A short label for lists, such as `Cyan` or `Color 4F`.
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Named(color) => format!("{color:?}"),
            Self::Attribute(attribute) => format!("Color {attribute:02X}"),
        }
    }
}

impl From<MarkColor> for SavedColor {
    fn from(color: MarkColor) -> Self {
        Self::Named(color)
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
    Color(SavedColor),
}

impl AnnotationValue {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Name(text) | Self::Comment(text) => Some(text),
            Self::Color(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AnnotationAnchor {
    pub domain: AnnotationDomain,
    pub address: u64,
    /// Only virtual names and comments in a unique zero-fill range lack
    /// file bytes. A sidecar must spell this out with an explicit null.
    #[serde(deserialize_with = "Option::deserialize")]
    pub offset: Option<u64>,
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
            offset: Some(offset),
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

    /// A local address can point to one byte or one declared zero-fill
    /// location. Gaps, ambiguous aliases and arithmetic errors stay errors.
    pub(crate) fn at_virtual(
        address: VirtualAddress,
        image: &Executable,
    ) -> Result<Self, AddressError> {
        let offset = match image.unique_va_to_file(address) {
            Ok(offset) => Some(offset.get()),
            Err(AddressError::ZeroFill) => None,
            Err(error) => return Err(error),
        };
        Ok(Self {
            domain: AnnotationDomain::Virtual,
            address: address.get(),
            offset,
            length: 1,
            slice: image.selected_slice,
            stale: false,
        })
    }

    /// Recheck the selected member and the current mappings before using
    /// a virtual-only name. A changed mapping needs explicit reattachment.
    pub fn virtual_only(&self, image: Option<&Executable>) -> Option<VirtualAddress> {
        if self.stale || self.offset.is_some() || self.domain != AnnotationDomain::Virtual {
            return None;
        }
        let image = image.filter(|image| image.selected_slice == self.slice)?;
        let address = VirtualAddress::new(self.address);
        (self.length == 1 && image.va_to_file(address) == Err(AddressError::ZeroFill))
            .then_some(address)
    }

    pub fn resolve(&self, len: u64, image: Option<&Executable>) -> Option<FileRange> {
        let offset = self.offset?;
        (!self.stale && offset.checked_add(self.length)? <= len && self.matches_domain(image))
            .then_some(FileRange {
                offset: FileOffset::new(offset),
                len: self.length,
            })
    }

    fn matches_domain(&self, image: Option<&Executable>) -> bool {
        if self.domain == AnnotationDomain::File {
            return self.offset == Some(self.address) && self.slice.is_none();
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
        self.length == 1 && self.offset.is_some() && resolve(self.address) == self.offset
    }
}

/// The kind of file that a name or comment was imported from.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportedFrom {
    Map,
    Names,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Annotation {
    pub id: u64,
    pub anchor: AnnotationAnchor,
    pub value: AnnotationValue,
    /// The extension a name, comment or color came from: the ID of a portable
    /// extension, or `hem:` and the short name of a HEM module. Any change by
    /// the user clears it, and the entry is then the user's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// The file that a name or comment came from. Any change by the user
    /// clears it too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported: Option<ImportedFrom>,
}

impl Annotation {
    /// Where the entry comes from: an extension, an imported file or the user.
    #[must_use]
    pub fn source(&self) -> String {
        match (self.owner.as_deref(), self.imported) {
            (Some(owner), _) => match owner.strip_prefix("hem:") {
                Some(module) => format!("HEM module {module}"),
                None => format!("Extension {owner}"),
            },
            (None, Some(ImportedFrom::Map)) => "Map file".into(),
            (None, Some(ImportedFrom::Names)) => "Names file".into(),
            (None, None) => "User".into(),
        }
    }
}

/// What keeping the findings of an extension did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeptFindings {
    Added {
        names: usize,
        comments: usize,
        /// Colored ranges, which only modules that color bytes keep.
        colors: usize,
        /// Findings whose first byte has another name or comment already.
        skipped: usize,
    },
    /// The same entries were there, or none of the earlier ones apply, so
    /// they were removed.
    Removed {
        names: usize,
        comments: usize,
        colors: usize,
    },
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
                colors: 0,
                ..
            }
        )
    }

    /// What to tell the user.
    #[must_use]
    pub fn summary(self) -> String {
        let entries = |names, comments, colors| {
            let count = |count, kind: &str, plural: &str| {
                let plural = if count == 1 { "" } else { plural };
                (count != 0).then(|| format!("{count} {kind}{plural}"))
            };
            let parts = [
                count(names, "name", "s"),
                count(comments, "comment", "s"),
                count(colors, "colored range", "s"),
            ];
            let parts: Vec<_> = parts.into_iter().flatten().collect();
            match parts.as_slice() {
                [.., last] if parts.len() > 1 => {
                    format!("{} and {last}", parts[..parts.len() - 1].join(", "))
                }
                _ => parts.join(""),
            }
        };
        match self {
            Self::Added { skipped: 0, .. } if !self.changed() => "No findings to keep".into(),
            Self::Added { skipped, .. } if !self.changed() => {
                format!("Nothing added; {skipped} already there")
            }
            Self::Added {
                names,
                comments,
                colors,
                skipped,
            } => {
                let skipped = match skipped {
                    0 => String::new(),
                    _ => format!("; {skipped} already there"),
                };
                format!("Added {}{skipped}", entries(names, comments, colors))
            }
            Self::Removed {
                names,
                comments,
                colors,
            } => {
                format!("Removed {}", entries(names, comments, colors))
            }
        }
    }
}

/// The longest short name a HEM module registers, without its terminating NUL.
const MAX_HEM_SHORT_NAME: usize = 15;

/// Whether an owner names a portable extension by its ID or a HEM module by
/// `hem:` and its short name in printable ASCII.
fn valid_owner(owner: &str) -> bool {
    crate::extensions::valid_id(owner)
        || owner.strip_prefix("hem:").is_some_and(|name| {
            (1..=MAX_HEM_SHORT_NAME).contains(&name.len())
                && name.bytes().all(|byte| (0x20..0x7F).contains(&byte))
        })
}

/// The annotations of a file, in the order of their IDs.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(from = "Vec<Annotation>", into = "Vec<Annotation>")]
pub struct Annotations {
    entries: Vec<Annotation>,
    /// Where the color marks are. A view asks for the color of every byte.
    colors: Vec<usize>,
}

impl From<Vec<Annotation>> for Annotations {
    fn from(entries: Vec<Annotation>) -> Self {
        // The user's colors come last, so that they show over an extension's.
        let (mut colors, users): (Vec<_>, Vec<_>) = entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.value.text().is_none())
            .partition(|(_, entry)| entry.owner.is_some());
        colors.extend(users);
        let colors = colors.into_iter().map(|(index, _)| index).collect();
        Self { entries, colors }
    }
}

impl From<Annotations> for Vec<Annotation> {
    fn from(annotations: Annotations) -> Self {
        annotations.entries
    }
}

impl Annotations {
    pub fn entries(&self) -> &[Annotation] {
        &self.entries
    }

    /// The color marks, the latest first.
    pub(crate) fn colors(&self) -> impl Iterator<Item = (&AnnotationAnchor, SavedColor)> {
        self.colors.iter().rev().filter_map(|&index| {
            let Annotation { anchor, value, .. } = &self.entries[index];
            match value {
                AnnotationValue::Color(color) => Some((anchor, *color)),
                AnnotationValue::Name(_) | AnnotationValue::Comment(_) => None,
            }
        })
    }

    /// Stores an attribute that a named color draws under that name.
    pub(crate) fn canonicalize_colors(&mut self) {
        for entry in &mut self.entries {
            if let AnnotationValue::Color(color) = &mut entry.value {
                *color = color.canonical();
            }
        }
    }

    pub fn validate(&self) -> bool {
        self.entries.len() <= MAX_ANNOTATIONS
            && self.colors.len() <= MAX_COLOR_MARKS
            && self.entries.windows(2).all(|pair| pair[0].id < pair[1].id)
            && self.entries.iter().all(|entry| {
                let anchor = entry.anchor;
                entry.id != 0
                    && anchor.length != 0
                    && match anchor.offset {
                        Some(offset) => offset.checked_add(anchor.length).is_some(),
                        None => anchor.domain == AnnotationDomain::Virtual && anchor.length == 1,
                    }
                    && match (&entry.value, anchor.domain) {
                        (AnnotationValue::Color(_), AnnotationDomain::File) => true,
                        (AnnotationValue::Color(_), _) => false,
                        _ => anchor.length == 1,
                    }
                    && match anchor.domain {
                        AnnotationDomain::File => {
                            anchor.offset == Some(anchor.address) && anchor.slice.is_none()
                        }
                        AnnotationDomain::Slice => anchor.slice.is_some(),
                        AnnotationDomain::Virtual => true,
                    }
                    && entry.owner.as_deref().is_none_or(valid_owner)
                    && (entry.imported.is_none()
                        || entry.owner.is_none() && entry.value.text().is_some())
                    && entry
                        .value
                        .text()
                        .is_none_or(|text| !text.is_empty() && AnnotationText::new(text).is_some())
            })
    }

    fn position(&self, id: u64) -> Result<usize, Error> {
        self.entries
            .binary_search_by_key(&id, |entry| entry.id)
            .map_err(|_| Error::Unavailable("Annotation no longer exists"))
    }

    pub(crate) fn find(&self, id: u64) -> Result<&Annotation, Error> {
        self.position(id).map(|index| &self.entries[index])
    }

    pub(crate) fn put(
        &mut self,
        id: Option<u64>,
        anchor: AnnotationAnchor,
        value: AnnotationValue,
    ) -> Result<(), Error> {
        let existing = match id {
            Some(id) => Some(self.position(id)?),
            None => {
                let key = key(&anchor, &value);
                let mut entries = self.entries.iter();
                entries.position(|entry| self::key(&entry.anchor, &entry.value) == key)
            }
        };
        self.place(existing, anchor, value, None).map(|_| ())
    }

    /// Put many names and comments from a file. Each replaces the one of its
    /// kind at the same anchor.
    pub(crate) fn put_all(
        &mut self,
        values: impl Iterator<Item = (AnnotationAnchor, AnnotationValue)>,
        imported: ImportedFrom,
    ) -> Result<(), Error> {
        let mut places = HashMap::new();
        for (index, entry) in self.entries.iter().enumerate() {
            // The first one counts, as in [`Self::put`].
            places
                .entry(key(&entry.anchor, &entry.value))
                .or_insert(index);
        }
        for (anchor, value) in values {
            let key = key(&anchor, &value);
            let index = self.place(places.get(&key).copied(), anchor, value, Some(imported))?;
            places.entry(key).or_insert(index);
        }
        Ok(())
    }

    /// Put an annotation in place of the one at `index`, or after the last.
    fn place(
        &mut self,
        index: Option<usize>,
        anchor: AnnotationAnchor,
        value: AnnotationValue,
        imported: Option<ImportedFrom>,
    ) -> Result<usize, Error> {
        let is_color = value.text().is_none();
        let index = match index {
            Some(index) => {
                let id = self.entries[index].id;
                self.entries[index] = Annotation {
                    id,
                    anchor,
                    value,
                    owner: None,
                    imported,
                };
                // A repair or an edit keeps the kind.
                return Ok(index);
            }
            None => self.entries.len(),
        };
        if index >= MAX_ANNOTATIONS {
            return Err(too_many());
        }
        if is_color {
            if self.colors.len() >= MAX_COLOR_MARKS {
                return Err(Error::LimitExceeded {
                    resource: "color marks",
                    limit: MAX_COLOR_MARKS,
                });
            }
            self.colors.push(index);
        }
        let id = self.next_id()?;
        self.entries.push(Annotation {
            id,
            anchor,
            value,
            owner: None,
            imported,
        });
        Ok(index)
    }

    /// Give each entry that `before` has with the same text at the same place
    /// its source from there.
    pub(crate) fn keep_sources(&mut self, before: &Self) {
        let known: HashMap<_, _> = before
            .entries
            .iter()
            .filter(|entry| entry.owner.is_none())
            .map(|entry| (key(&entry.anchor, &entry.value), entry))
            .collect();
        for entry in &mut self.entries {
            if entry.owner.is_none()
                && let Some(earlier) = known.get(&key(&entry.anchor, &entry.value))
                && earlier.value == entry.value
            {
                entry.imported = earlier.imported;
            }
        }
    }

    /// Remove the names and comments, and keep the color marks.
    pub(crate) fn clear_texts(&mut self) {
        let entries = std::mem::take(&mut self.entries);
        let colors = entries
            .into_iter()
            .filter(|entry| entry.value.text().is_none());
        *self = colors.collect::<Vec<_>>().into();
    }

    fn next_id(&self) -> Result<u64, Error> {
        self.entries
            .last()
            .map_or(0, |entry| entry.id)
            .checked_add(1)
            .ok_or(Error::Unavailable("Annotation IDs exhausted"))
    }

    pub(crate) fn has_owned(&self, owner: &str) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.owner.as_deref() == Some(owner))
    }

    /// Replace the names, comments and colors of an extension with
    /// `findings`, or remove them if they are the same. A name or comment
    /// belongs to the first byte of its range; a byte that has a name or
    /// comment from anyone else keeps it. A color covers its whole range, and
    /// where the user's color covers the same bytes, the user's shows.
    pub(crate) fn toggle_owned(
        &mut self,
        owner: &str,
        findings: impl Iterator<Item = (FileRange, AnnotationValue)>,
    ) -> Result<KeptFindings, Error> {
        let mut kept: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| entry.owner.as_deref() != Some(owner))
            .cloned()
            .collect();
        let is_name = |value: &AnnotationValue| matches!(value, AnnotationValue::Name(_));
        let mut taken: BTreeSet<(u64, bool)> = kept
            .iter()
            .filter(|entry| !entry.anchor.stale && entry.value.text().is_some())
            .filter_map(|entry| Some((entry.anchor.offset?, is_name(&entry.value))))
            .collect();
        let (first, mut skipped) = (kept.len(), 0);
        let mut colors = kept
            .iter()
            .filter(|entry| entry.value.text().is_none())
            .count();
        let mut colored = BTreeSet::new();
        let mut id = self.next_id()?;
        for (range, value) in findings {
            let place = if matches!(value, AnnotationValue::Color(_)) {
                // The same range twice in one run keeps its first color.
                if !colored.insert((range.offset.get(), range.len)) {
                    skipped += 1;
                    continue;
                }
                if colors == MAX_COLOR_MARKS {
                    return Err(Error::LimitExceeded {
                        resource: "color marks",
                        limit: MAX_COLOR_MARKS,
                    });
                }
                colors += 1;
                range
            } else {
                if !taken.insert((range.offset.get(), is_name(&value))) {
                    skipped += 1;
                    continue;
                }
                FileRange {
                    offset: range.offset,
                    len: 1,
                }
            };
            if kept.len() == MAX_ANNOTATIONS {
                return Err(too_many());
            }
            kept.push(Annotation {
                id,
                anchor: AnnotationAnchor::at(place, AnnotationDomain::File, None)?,
                value: match value {
                    AnnotationValue::Name(text) => AnnotationValue::Name(shortened(text)),
                    AnnotationValue::Comment(text) => AnnotationValue::Comment(shortened(text)),
                    AnnotationValue::Color(_) => value,
                },
                owner: Some(owner.into()),
                imported: None,
            });
            id = id
                .checked_add(1)
                .ok_or(Error::Unavailable("Annotation IDs exhausted"))?;
        }
        let added = kept.split_off(first);
        let earlier: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| entry.owner.as_deref() == Some(owner))
            .map(|entry| (entry.anchor, &entry.value))
            .collect();
        let same = added
            .iter()
            .map(|entry| (entry.anchor, &entry.value))
            .eq(earlier.iter().copied());
        let count = |values: &mut dyn Iterator<Item = &AnnotationValue>| {
            values.fold((0, 0, 0), |(names, comments, colors), value| match value {
                AnnotationValue::Name(_) => (names + 1, comments, colors),
                AnnotationValue::Comment(_) => (names, comments + 1, colors),
                AnnotationValue::Color(_) => (names, comments, colors + 1),
            })
        };
        let result = if !earlier.is_empty() && (same || added.is_empty()) {
            let (names, comments, colors) = count(&mut earlier.iter().map(|(_, value)| *value));
            KeptFindings::Removed {
                names,
                comments,
                colors,
            }
        } else {
            let (names, comments, colors) = count(&mut added.iter().map(|entry| &entry.value));
            kept.extend(added);
            KeptFindings::Added {
                names,
                comments,
                colors,
                skipped,
            }
        };
        *self = kept.into();
        Ok(result)
    }

    pub(crate) fn remove(&mut self, id: u64) -> Result<(), Error> {
        let index = self.position(id)?;
        let mut entries = std::mem::take(&mut self.entries);
        entries.remove(index);
        *self = entries.into();
        Ok(())
    }

    /// Give an entry a new anchor and keep its value and owner.
    pub(crate) fn move_to(&mut self, id: u64, anchor: AnnotationAnchor) -> Result<(), Error> {
        let index = self.position(id)?;
        self.entries[index].anchor = anchor;
        Ok(())
    }

    /// Retain the old coordinates as quarantined records for explicit repair.
    pub fn mark_stale(&mut self) {
        for entry in &mut self.entries {
            entry.anchor.stale = true;
        }
    }

    pub(crate) fn rebase<S: ByteSource>(&mut self, document: &Document<S>) {
        if !document.has_structural_edits() {
            return;
        }
        let map = document.source_provenance();
        for entry in &mut self.entries {
            let anchor = &mut entry.anchor;
            if anchor.stale {
                continue;
            }
            // Virtual-only points have no physical provenance to rebase.
            // Their next use validates them against the new image.
            let Some(old) = anchor.offset else { continue };
            let Some(offset) = map.rebase(old..old + anchor.length) else {
                anchor.stale = true;
                continue;
            };
            anchor.offset = Some(offset);
            if anchor.domain == AnnotationDomain::File {
                anchor.address = offset;
            }
        }
    }
}

/// What [`Annotations::put`] replaces: one value of each kind at an anchor.
fn key(
    anchor: &AnnotationAnchor,
    value: &AnnotationValue,
) -> (AnnotationAnchor, std::mem::Discriminant<AnnotationValue>) {
    (*anchor, std::mem::discriminant(value))
}

fn too_many() -> Error {
    Error::LimitExceeded {
        resource: "annotations",
        limit: MAX_ANNOTATIONS,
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
                offset: Some(id - 1),
                length: 1,
                slice: None,
                stale: false,
            },
            value: AnnotationValue::Name(text),
            owner: None,
            imported: None,
        }
    }

    #[test]
    fn text_and_entry_limits_are_validated_at_the_storage_boundary() {
        assert!(AnnotationText::new(&"é".repeat(MAX_ANNOTATION_TEXT / 2)).is_some());
        assert!(AnnotationText::new(&"é".repeat(MAX_ANNOTATION_TEXT / 2 + 1)).is_none());
        assert!(AnnotationText::new("line\nbreak").is_none());

        let valid = |entries: &Vec<_>| Annotations::from(entries.clone()).validate();
        let mut entries: Vec<_> = (1..=MAX_ANNOTATIONS as u64)
            .map(|id| name(id, "n".into()))
            .collect();
        assert!(valid(&entries));
        entries.push(name(MAX_ANNOTATIONS as u64 + 1, "n".into()));
        assert!(!valid(&entries));

        entries.pop();
        entries[1].id = 1;
        assert!(!valid(&entries));
        entries[1].id = 2;
        entries[1].value = AnnotationValue::Name("x".repeat(MAX_ANNOTATION_TEXT + 1));
        assert!(!valid(&entries));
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
            let comments = findings.into_iter().map(|(offset, text)| {
                let point = FileRange { offset, len: 1 };
                (point, AnnotationValue::Comment(text))
            });
            annotations.toggle_owned(owner, comments)
        };
        let texts = |annotations: &Annotations| -> Vec<(u64, String, Option<String>)> {
            let mut texts: Vec<_> = annotations
                .entries()
                .iter()
                .map(|entry| {
                    let text = entry.value.text().unwrap().to_owned();
                    (
                        entry.anchor.offset.expect("file-backed fixture"),
                        text,
                        entry.owner.clone(),
                    )
                })
                .collect();
            texts.sort();
            texts
        };
        let before = annotations.clone();
        assert!(!annotations.has_owned("runs"));

        // A name does not block a comment, another comment does, and the first
        // of two findings at one byte wins.
        let findings = [(2, "a"), (4, "b"), (8, "c"), (8, "d")];
        assert_eq!(
            keep(&mut annotations, "runs", &findings).unwrap(),
            KeptFindings::Added {
                names: 0,
                comments: 2,
                colors: 0,
                skipped: 2
            }
        );
        assert!(annotations.validate());
        assert!(annotations.has_owned("runs"));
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
                colors: 0,
                skipped: 0
            }
        );
        assert_eq!(
            keep(&mut annotations, "other", &[(3, "z")]).unwrap(),
            KeptFindings::Added {
                names: 0,
                comments: 0,
                colors: 0,
                skipped: 1
            }
        );
        // The same findings again remove them.
        let mut removed = annotations.clone();
        assert_eq!(
            keep(&mut removed, "runs", &[(3, "a"), (8, "c")]).unwrap(),
            KeptFindings::Removed {
                names: 0,
                comments: 2,
                colors: 0,
            }
        );
        assert_eq!(removed, before);
        assert!(!removed.has_owned("runs"));
        // So does a run that no longer finds anything.
        let mut removed = annotations.clone();
        let outcome = keep(&mut removed, "runs", &[]).unwrap();
        assert_eq!(
            outcome,
            KeptFindings::Removed {
                names: 0,
                comments: 2,
                colors: 0,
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
            .find(|entry| entry.anchor.offset == Some(3))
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
        let mut entries = Vec::from(annotations);
        entries.last_mut().unwrap().owner = Some("Not an ID".into());
        assert!(!Annotations::from(entries).validate());
    }

    #[test]
    fn names_of_an_extension_do_not_replace_a_name_of_the_user() {
        let mut annotations = Annotations::from(vec![name(5, "mine".into())]);
        let before = annotations.clone();
        let at = |offset| FileRange {
            offset: FileOffset::new(offset),
            len: 1,
        };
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
                AnnotationValue::Name(text) => Some((
                    entry.anchor.offset.expect("file-backed fixture"),
                    text.as_str(),
                )),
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
        // A color can have an owner too, and a HEM module owns by its short name.
        let mut entries = Vec::from(annotations);
        entries[0].value = AnnotationValue::Color(MarkColor::Cyan.into());
        assert!(Annotations::from(entries.clone()).validate());
        entries[0].owner = Some("map".into());
        assert!(Annotations::from(entries.clone()).validate());
        for (owner, valid) in [
            ("hem:Xor block", true),
            ("hem:kiewtai", true),
            ("hem:", false),
            ("hem:fifteen chars!!", true),
            ("hem:sixteen chars!!!", false),
            ("hem:tab\there", false),
            ("Not an ID", false),
        ] {
            entries[0].owner = Some(owner.into());
            assert_eq!(
                Annotations::from(entries.clone()).validate(),
                valid,
                "{owner}"
            );
        }
    }

    #[test]
    fn color_marks_stay_found_when_other_entries_come_and_go() {
        let at = |offset: u64, length| AnnotationAnchor {
            address: offset,
            offset: Some(offset),
            length,
            ..name(1, String::new()).anchor
        };
        let text = |text: &str| AnnotationValue::Name(text.into());
        let colors = |annotations: &Annotations| -> Vec<_> {
            let marks = annotations.colors();
            marks
                .map(|(anchor, color)| (anchor.offset.expect("file-backed fixture"), color))
                .collect()
        };
        let mut annotations = Annotations::default();
        annotations.put(None, at(0, 1), text("a")).unwrap();
        let cyan = AnnotationValue::Color(MarkColor::Cyan.into());
        annotations.put(None, at(4, 8), cyan).unwrap();
        annotations.put(None, at(9, 1), text("b")).unwrap();
        let green = AnnotationValue::Color(MarkColor::Green.into());
        annotations.put(None, at(6, 2), green.clone()).unwrap();
        // The latest mark comes first, and another color replaces the same one.
        let both = [(6, MarkColor::Green.into()), (4, MarkColor::Cyan.into())];
        assert_eq!(colors(&annotations), both);
        annotations.remove(1).unwrap();
        assert_eq!(colors(&annotations), both);
        annotations.put(None, at(4, 8), green).unwrap();
        assert_eq!(annotations.entries().len(), 3);

        // Records of an import replace a name at the same place, also one of
        // the same import, and leave the colors alone.
        let records = [(9, "c"), (2, "d"), (2, "e")];
        let records = records.map(|(offset, name)| (at(offset, 1), text(name)));
        annotations
            .put_all(records.into_iter(), ImportedFrom::Map)
            .unwrap();
        let texts = annotations.entries().iter();
        let texts: Vec<_> = texts.filter_map(|entry| entry.value.text()).collect();
        assert_eq!(texts, ["c", "e"]);
        assert!(annotations.validate());
        annotations.clear_texts();
        assert_eq!(annotations.entries().len(), 2);
        assert_eq!(colors(&annotations).len(), 2);

        // More marks than a view can look at are refused.
        let mark = |offset| {
            (
                at(offset, 1),
                AnnotationValue::Color(MarkColor::Cyan.into()),
            )
        };
        let mut full = Annotations::default();
        let marks = (0..MAX_COLOR_MARKS as u64).map(mark);
        full.put_all(marks, ImportedFrom::Names).unwrap();
        let more = [mark(1 << 20)].into_iter();
        assert!(full.put_all(more, ImportedFrom::Names).is_err());
        // A color mark comes from no file.
        assert!(!full.validate());
        let mut entries = Vec::from(full);
        for entry in &mut entries {
            entry.imported = None;
        }
        assert!(Annotations::from(entries.clone()).validate());
        entries.push(Annotation {
            id: 1 << 20,
            ..entries[0].clone()
        });
        assert!(!Annotations::from(entries).validate());
    }

    #[test]
    fn keeping_findings_is_complete_or_changes_nothing() {
        let entries: Vec<_> = (1..MAX_ANNOTATIONS as u64)
            .map(|id| name(id, "n".into()))
            .collect();
        let mut annotations = Annotations::from(entries);
        let before = annotations.clone();
        let findings = |count: u64| {
            (0..count).map(|offset| {
                let text = "\u{10348}".repeat(64);
                let point = FileRange {
                    offset: FileOffset::new(offset),
                    len: 1,
                };
                (point, AnnotationValue::Comment(text))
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
