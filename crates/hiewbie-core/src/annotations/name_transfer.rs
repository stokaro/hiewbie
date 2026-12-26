//! Metadata interchange with HIEW Names and PE linker maps.

mod binary_names;
mod borland_map;
mod dede_map;
mod linker_maps;
mod map_export;
mod map_names;

pub use linker_maps::parse_linker_map;

use std::{borrow::Cow, collections::BTreeMap, fmt, fmt::Write};

use map_names::MapNames;

use super::{
    AnnotationAnchor, AnnotationDomain, AnnotationText, AnnotationValue, Annotations, ImportedFrom,
    MAX_ANNOTATION_TEXT, MAX_ANNOTATIONS,
};
use crate::{
    ByteSource, DocumentRevision, Editor, Error, FileOffset,
    codepage::{cp437, encode_cp437},
    formats::{AddressError, BinaryFormat, Executable, FileRange, Machine, VirtualAddress},
};

pub const MAX_NAME_TRANSFER_BYTES: usize = 8 * 1024 * 1024;
const MAX_LINE_BYTES: usize = 1024;
/// For more than [`MAX_ANNOTATIONS`] records.
const TOO_MANY: &str = "Names input exceeds 16384 entries";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NameFormat {
    #[default]
    Namet,
    BinaryNames,
    CoffMap,
    GnuMap,
    LldMap,
    BorlandMap,
    DeDeMap,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Address {
    File(u64),
    Virtual(u64),
    Rva(u64),
    Coff {
        flat: u64,
        section: u16,
        offset: u32,
    },
}

impl Address {
    fn number(self) -> u64 {
        match self {
            Self::File(number)
            | Self::Virtual(number)
            | Self::Rva(number)
            | Self::Coff { flat: number, .. } => number,
        }
    }

    fn from_namet(token: &str) -> Option<Self> {
        if let Some(hex) = token.strip_prefix('.') {
            address_number(hex).map(Self::Virtual)
        } else {
            address_number(token).map(Self::File)
        }
    }
}

fn hex_number(text: &str) -> Option<u64> {
    (!text.is_empty() && text.len() <= 16 && text.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| u64::from_str_radix(text, 16).ok())
        .flatten()
}

fn address_number(token: &str) -> Option<u64> {
    if let Some((high, low)) = token.split_once('`') {
        if (1..=8).contains(&high.len()) && low.len() == 8 {
            return Some((hex_number(high)? << 32) | hex_number(low)?);
        }
        None
    } else {
        hex_number(token)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransferError {
    line: Option<usize>,
    message: &'static str,
}

impl fmt::Display for TransferError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(line) = self.line {
            write!(out, "Line {line}: ")?;
        }
        out.write_str(self.message)
    }
}

impl std::error::Error for TransferError {}

fn failure(line: usize, message: &'static str) -> TransferError {
    TransferError {
        line: (line != 0).then_some(line),
        message,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct MapSection {
    name: String,
    start: u64,
    size: u64,
}

#[derive(Debug)]
enum MapImage {
    Coff(u64),
    Gnu {
        format: BinaryFormat,
        machine: Machine,
        base: u64,
    },
    Lld,
    Borland(Vec<borland_map::Segment>),
    DeDe(dede_map::Layout),
}

impl MapImage {
    fn validate(self, image: Option<&Executable>) -> Result<(), &'static str> {
        let pe = image.filter(|image| {
            matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64)
                && image.image_base.is_some()
        });
        match self {
            Self::Coff(base)
                if !pe.is_some_and(|pe| pe.image_base == Some(VirtualAddress::new(base))) =>
            {
                Err("The COFF map's preferred base does not match the selected PE image")
            }
            Self::Gnu {
                format,
                machine,
                base,
            } if !pe.is_some_and(|pe| {
                pe.format == format
                    && pe.machine == machine
                    && pe.image_base == Some(VirtualAddress::new(base))
            }) =>
            {
                Err("The GNU map's PE format or image base does not match the selected image")
            }
            Self::Lld if pe.is_none() => {
                Err("LLD map import requires a selected PE image with a preferred base")
            }
            Self::Borland(segments) => borland_map::validate_image(pe, &segments),
            Self::DeDe(layout) => layout.validate(pe),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Debug)]
struct Record {
    line: usize,
    address: Address,
    value: AnnotationValue,
    section: Option<MapSection>,
}

/// Parsed records with source line numbers and distinct address domains.
#[derive(Debug, Default)]
pub struct ImportedNames {
    entries: Vec<Record>,
    map_image: Option<MapImage>,
    pub omitted_map_rows: usize,
    skipped_map_names: Vec<SkippedMapName>,
    /// The link time that a COFF map states, unless the build is reproducible.
    map_timestamp: Option<u32>,
    /// The text of each NAMET line that holds a record, as HIEW 8.63 quotes
    /// it when the record collides with an entry.
    sources: BTreeMap<usize, String>,
    /// The lines [`parse_namet_report`] did not take.
    rejected: Vec<ImportProblem>,
}

/// Why the HIEW 8.63 NAMET import skipped a line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportProblemKind {
    /// The line is not a record.
    Syntax,
    /// An entry of the same kind already has the address.
    Collision,
}

/// A line of an import report.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportProblem {
    pub line: usize,
    pub kind: ImportProblemKind,
    /// The line without its leading blanks, as HIEW 8.63 quotes it.
    pub text: String,
}

impl ImportedNames {
    fn from_records(
        records: Records,
        map_image: Option<MapImage>,
        omitted_map_rows: usize,
    ) -> Result<Self, TransferError> {
        if records.is_empty() {
            return Err(failure(0, "No supported name or comment records"));
        }
        Ok(Self {
            entries: records.into_values().collect(),
            map_image,
            omitted_map_rows,
            ..Self::default()
        })
    }

    /// Moves every file offset and virtual address by `delta`, as the Shift
    /// offsets prompt of a HIEW 8.63 NAMET import does. Linker map records
    /// keep their coordinates and refuse a nonzero distance.
    pub fn shift(&mut self, delta: i64) -> Result<(), TransferError> {
        if delta == 0 {
            return Ok(());
        }
        let mut shifted = Vec::with_capacity(self.entries.len());
        for record in &self.entries {
            let moved = |number: u64| {
                number
                    .checked_add_signed(delta)
                    .ok_or(failure(record.line, "The shifted address is out of range"))
            };
            shifted.push(match record.address {
                Address::File(number) => Address::File(moved(number)?),
                Address::Virtual(number) => Address::Virtual(moved(number)?),
                Address::Rva(_) | Address::Coff { .. } => {
                    return Err(failure(
                        record.line,
                        "Linker map addresses cannot be shifted",
                    ));
                }
            });
        }
        for (record, address) in self.entries.iter_mut().zip(shifted) {
            record.address = address;
        }
        Ok(())
    }
}

/// A checked map symbol that needs a choice or cannot be applied.
#[derive(Debug)]
pub struct SkippedMapName {
    pub line: usize,
    pub name: String,
    pub reason: &'static str,
    pub alias_address: Option<u64>,
    comment: bool,
    /// The coordinates of a shared address before the preview checks them.
    origin: Option<(Address, Option<MapSection>)>,
}

impl SkippedMapName {
    pub fn is_comment(&self) -> bool {
        self.comment
    }

    fn alias_key(&self) -> Option<(u64, bool)> {
        self.alias_address.map(|address| (address, self.comment))
    }
}

type Records = BTreeMap<(Address, bool), Record>;

fn check_input_size(input: &[u8]) -> Result<(), TransferError> {
    if input.len() > MAX_NAME_TRANSFER_BYTES {
        return Err(failure(0, "Names input exceeds 8 MiB"));
    }
    Ok(())
}

fn check_line(line: &[u8], line_number: usize) -> Result<(), TransferError> {
    if line.len() > MAX_LINE_BYTES {
        return Err(failure(line_number, "Names record exceeds 1024 bytes"));
    }
    if line
        .iter()
        .any(|&byte| byte.is_ascii_control() && byte != b'\t')
    {
        return Err(failure(line_number, "Unexpected control character"));
    }
    Ok(())
}

const CONFLICT: &str = "Conflicting records occupy the same address and kind";

/// Parse NAMET text as the HIEW 8.63 F12 Import of Names reads it: a line
/// that is not a record, or that repeats the address and kind of an earlier
/// line with other text, is reported and the other lines still count. Only
/// the size limits reject the whole input.
pub fn parse_namet_report(input: &[u8]) -> Result<ImportedNames, TransferError> {
    parse_namet(input, true)
}

pub fn parse(input: &[u8], format: NameFormat) -> Result<ImportedNames, TransferError> {
    match format {
        NameFormat::Namet => parse_namet(input, false),
        NameFormat::BinaryNames => binary_names::parse(input),
        NameFormat::CoffMap => parse_coff(input),
        NameFormat::GnuMap => linker_maps::parse_gnu(linker_maps::ascii_text(input)?),
        NameFormat::LldMap => linker_maps::parse_lld(linker_maps::ascii_text(input)?),
        NameFormat::BorlandMap => borland_map::parse(linker_maps::ascii_text(input)?),
        NameFormat::DeDeMap => dede_map::parse(linker_maps::ascii_text(input)?),
    }
}

fn parse_coff(input: &[u8]) -> Result<ImportedNames, TransferError> {
    check_input_size(input)?;
    if !input.is_ascii() {
        return Err(failure(0, "Select a plain ASCII PE COFF /MAP file"));
    }
    let mut names = MapNames::default();
    let mut map = MapHeader::default();
    for (line_number, line) in text_lines(input) {
        let line = std::str::from_utf8(line).expect("ASCII record");
        map_names::check_line(line, line_number)?;
        let line = line.trim_start_matches([' ', '\t']);
        if !line.is_empty() {
            map.parse(&mut names, line_number, line)?;
        }
    }
    if !map.saw_publics || map.preferred_base.is_none() {
        return Err(failure(
            0,
            "Expected a PE COFF /MAP with a preferred base and public symbols table",
        ));
    }
    names.finish(
        map.preferred_base.map(MapImage::Coff),
        map.omitted_rows,
        map.timestamp,
    )
}

/// The lines of a text file, numbered from one, without their line ends.
fn text_lines(input: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    input
        .split_inclusive(|&byte| byte == b'\n')
        .enumerate()
        .map(|(index, line)| {
            let line = line
                .strip_suffix(b"\n")
                .map_or(line, |line| line.strip_suffix(b"\r").unwrap_or(line));
            (index + 1, line)
        })
}

/// A NAMET line as HIEW 8.63 quotes it in its import report: without the
/// leading blanks and up to the first control character.
fn quoted_line(line: &[u8]) -> String {
    let end = line
        .iter()
        .position(|&byte| byte.is_ascii_control() && byte != b'\t')
        .unwrap_or(line.len());
    let text: String = line[..end].iter().copied().map(cp437).collect();
    let text = text.trim_start_matches([' ', '\t']);
    text.chars().take(MAX_QUOTED_CHARS).collect()
}

/// The longest source line an import report keeps. The report window is
/// narrower than this on every supported screen.
const MAX_QUOTED_CHARS: usize = 256;

fn parse_namet(input: &[u8], lenient: bool) -> Result<ImportedNames, TransferError> {
    check_input_size(input)?;
    if !lenient && input.starts_with(b"\xEF\xBB\xBF") {
        return Err(failure(1, "Convert UTF-8 NAMET to CP437 before importing"));
    }
    let mut records = Records::new();
    let mut sources = BTreeMap::new();
    let mut rejected = Vec::new();
    for (line_number, bytes) in text_lines(input) {
        let record = namet_record(bytes, line_number).and_then(|record| {
            let Some((address, comment, value)) = record else {
                return Ok(false);
            };
            add_record(&mut records, line_number, address, &value, comment, None)?;
            Ok(true)
        });
        match record {
            Ok(true) => {
                sources.insert(line_number, quoted_line(bytes));
            }
            Ok(false) => {}
            Err(error) if lenient && error.message != TOO_MANY => {
                let kind = if error.message == CONFLICT {
                    ImportProblemKind::Collision
                } else {
                    ImportProblemKind::Syntax
                };
                rejected.push(ImportProblem {
                    line: line_number,
                    kind,
                    text: quoted_line(bytes),
                });
            }
            Err(error) => return Err(error),
        }
    }
    // HIEW 8.63 reports a file without a record line by line, as a binary
    // `.names` file shows.
    if lenient {
        return Ok(ImportedNames {
            entries: records.into_values().collect(),
            sources,
            rejected,
            ..ImportedNames::default()
        });
    }
    ImportedNames::from_records(records, None, 0)
}

/// One NAMET record, or `None` for a blank line.
fn namet_record(
    line: &[u8],
    line_number: usize,
) -> Result<Option<(Address, bool, String)>, TransferError> {
    check_line(line, line_number)?;
    let line = if line.is_ascii() {
        Cow::Borrowed(std::str::from_utf8(line).expect("ASCII record"))
    } else {
        Cow::Owned(line.iter().copied().map(cp437).collect::<String>())
    };
    let line = line.trim_start_matches([' ', '\t']);
    if line.is_empty() {
        return Ok(None);
    }
    let (address, value) = line
        .split_once([' ', '\t'])
        .ok_or_else(|| failure(line_number, "Expected an address and text"))?;
    let address = Address::from_namet(address)
        .ok_or_else(|| failure(line_number, "Invalid HIEW hexadecimal address"))?;
    let value = value.trim_start_matches([' ', '\t']);
    let (comment, value) = value
        .strip_prefix('*')
        .map_or((false, value), |comment| (true, comment));
    Ok(Some((address, comment, value.to_owned())))
}

fn add_record(
    records: &mut Records,
    line: usize,
    address: Address,
    text: &str,
    comment: bool,
    section: Option<MapSection>,
) -> Result<(), TransferError> {
    if text.trim().is_empty() || AnnotationText::new(text).is_none() {
        return Err(failure(
            line,
            "Text is empty, oversized, or contains controls",
        ));
    }
    let value = if comment {
        AnnotationValue::Comment(text.to_owned())
    } else {
        AnnotationValue::Name(text.to_owned())
    };
    if let Some(previous) = records.get(&(address, comment)) {
        if previous.value != value || previous.section != section {
            return Err(failure(line, CONFLICT));
        }
        return Ok(());
    }
    if records.len() == MAX_ANNOTATIONS {
        return Err(failure(line, TOO_MANY));
    }
    records.insert(
        (address, comment),
        Record {
            line,
            address,
            value,
            section,
        },
    );
    Ok(())
}

#[derive(Default)]
struct MapHeader {
    preferred_base: Option<u64>,
    timestamp: Option<u32>,
    saw_publics: bool,
    in_publics: bool,
    omitted_rows: usize,
}

impl MapHeader {
    fn parse<'a>(
        &mut self,
        names: &mut MapNames<'a>,
        number: usize,
        line: &'a str,
    ) -> Result<(), TransferError> {
        if let Some(stamp) = line.strip_prefix("Timestamp is ") {
            // LLD writes 00000000 for a reproducible build, whose header
            // holds a hash instead.
            self.timestamp = stamp
                .split_once(' ')
                .filter(|(_, note)| !note.contains("Repro mode"))
                .and_then(|(stamp, _)| hex_number(stamp))
                .and_then(|stamp| u32::try_from(stamp).ok());
            self.omitted_rows += 1;
            return Ok(());
        }
        if let Some(base) = line.strip_prefix("Preferred load address is ") {
            let base = address_number(base.trim())
                .ok_or_else(|| failure(number, "Invalid COFF map image base"))?;
            if self.preferred_base.replace(base).is_some() {
                return Err(failure(number, "Repeated COFF map image base"));
            }
            return Ok(());
        }
        let mut words = line.split_ascii_whitespace();
        let first = words.next().unwrap_or_default();
        if first == "Address"
            && words
                .clone()
                .take(4)
                .eq(["Publics", "by", "Value", "Rva+Base"])
        {
            if self.saw_publics {
                return Err(failure(number, "Repeated COFF map public symbols table"));
            }
            self.saw_publics = true;
            self.in_publics = true;
            return Ok(());
        }
        if line.starts_with("entry point at") || line.starts_with("Static symbols") {
            self.in_publics = false;
        }
        if !self.in_publics {
            self.omitted_rows += 1;
            return Ok(());
        }
        let (section, offset) = first
            .split_once(':')
            .ok_or_else(|| failure(number, "Expected a COFF symbol section and offset"))?;
        let section = address_number(section)
            .and_then(|value| u16::try_from(value).ok())
            .ok_or_else(|| failure(number, "Invalid COFF symbol section"))?;
        let offset = address_number(offset)
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| failure(number, "Invalid COFF symbol section offset"))?;
        let name = words
            .next()
            .ok_or_else(|| failure(number, "Missing COFF symbol name"))?;
        let flat = words
            .next()
            .and_then(address_number)
            .ok_or_else(|| failure(number, "Invalid COFF flat symbol address"))?;
        if section == 0 {
            self.omitted_rows += 1;
            return Ok(());
        }
        names.add(
            number,
            Address::Coff {
                flat,
                section,
                offset,
            },
            name,
            None,
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportChoice {
    /// Imported records replace entries of the same kind at their addresses.
    Merge,
    /// Imported records replace every name and comment.
    Replace,
    /// Imported records that collide with an entry are skipped, as in the
    /// HIEW 8.63 NAMET import. [`NamePreview::collisions`] lists them.
    Keep,
}

/// Resolve the whole import against one selected image and one annotation revision.
#[derive(Debug)]
pub struct NamePreview {
    document: DocumentRevision,
    before: Annotations,
    slice: Option<usize>,
    records: Vec<(AnnotationAnchor, AnnotationValue)>,
    from: ImportedFrom,
    /// The source line of each record.
    lines: Vec<usize>,
    sources: BTreeMap<usize, String>,
    rejected: Vec<ImportProblem>,
    pub omitted_map_rows: usize,
    skipped_map_names: Vec<SkippedMapName>,
    /// The map names another link time than the image.
    other_build: bool,
    alias_anchors: BTreeMap<u64, AnnotationAnchor>,
    selected_aliases: BTreeMap<(u64, bool), usize>,
}

impl NamePreview {
    pub fn rows(&self) -> impl ExactSizeIterator<Item = (&AnnotationAnchor, &AnnotationValue)> {
        self.records.iter().map(|(anchor, value)| (anchor, value))
    }

    pub fn skipped_map_names(&self) -> &[SkippedMapName] {
        &self.skipped_map_names
    }

    pub fn selected_alias_count(&self) -> usize {
        self.selected_aliases.len()
    }

    pub fn alias_is_selected(&self, index: usize) -> bool {
        self.skipped_map_names
            .get(index)
            .and_then(SkippedMapName::alias_key)
            .and_then(|key| self.selected_aliases.get(&key))
            == Some(&index)
    }

    /// Select one candidate for an address and annotation kind.
    pub fn toggle_map_alias(&mut self, index: usize) {
        let Some(key) = self
            .skipped_map_names
            .get(index)
            .and_then(SkippedMapName::alias_key)
        else {
            return;
        };
        if self.alias_is_selected(index) {
            self.selected_aliases.remove(&key);
        } else {
            self.selected_aliases.insert(key, index);
        }
    }

    /// Whether a COFF map states another link time than the PE header.
    pub fn is_other_build(&self) -> bool {
        self.other_build
    }

    /// Selects the first listed name at every shared address without a
    /// choice, for an import that nobody reviews.
    pub fn select_first_aliases(&mut self) {
        for (index, name) in self.skipped_map_names.iter().enumerate() {
            if let Some(key) = name.alias_key() {
                self.selected_aliases.entry(key).or_insert(index);
            }
        }
    }

    /// The indexes of the records that land on a name or comment of the same
    /// kind at the same address.
    fn colliding_records(&self) -> std::collections::BTreeSet<usize> {
        let existing: std::collections::HashSet<_> = self
            .before
            .entries()
            .iter()
            .filter(|entry| entry.value.text().is_some())
            .map(|entry| (entry.anchor, std::mem::discriminant(&entry.value)))
            .collect();
        self.records
            .iter()
            .enumerate()
            .filter(|(_, (anchor, value))| {
                existing.contains(&(*anchor, std::mem::discriminant(value)))
            })
            .map(|(record, _)| record)
            .collect()
    }

    /// The lines that [`ImportChoice::Keep`] skips, in line order: the lines
    /// that are not records and the records that collide with an entry.
    pub fn report(&self) -> Vec<ImportProblem> {
        let mut report = self.rejected.clone();
        report.extend(self.colliding_records().into_iter().map(|record| {
            let line = self.lines[record];
            ImportProblem {
                line,
                kind: ImportProblemKind::Collision,
                text: self.sources.get(&line).cloned().unwrap_or_default(),
            }
        }));
        report.sort_by_key(|problem| problem.line);
        report
    }

    /// How many records [`ImportChoice::Keep`] adds.
    pub fn kept_count(&self) -> usize {
        self.records.len() - self.colliding_records().len()
    }

    pub fn replaced_text_count(&self) -> usize {
        self.before
            .entries()
            .iter()
            .filter(|entry| entry.value.text().is_some())
            .count()
    }
}

impl<S: ByteSource> Editor<S> {
    pub fn preview_name_transfer(
        &mut self,
        imported: ImportedNames,
    ) -> Result<NamePreview, String> {
        let revision = self
            .document()
            .revision()
            .map_err(|error| error.to_string())?;
        if self.is_editing() || self.document().is_dirty() {
            return Err(Error::EditingInProgress.to_string());
        }
        self.refresh_analysis();
        let image = self.executable();
        let hiew_names = imported.map_image.is_none();
        if let Some(requirement) = imported.map_image {
            requirement.validate(image)?;
        }
        let other_build = imported.map_timestamp.is_some_and(|stamp| {
            let header = image.and_then(|image| {
                let mut fields = image.fields.iter();
                fields.find(|field| field.name == "COFF.TimeDateStamp")
            });
            header.map(|field| field.value) != Some(u64::from(stamp))
        });
        let lines = imported.entries.iter().map(|record| record.line).collect();
        let records = imported
            .entries
            .into_iter()
            .map(|record| {
                resolve(
                    record.address,
                    record.section.as_ref(),
                    hiew_names,
                    self.document().len(),
                    image,
                )
                .map(|anchor| (anchor, record.value))
                .map_err(|message| failure(record.line, message).to_string())
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut alias_anchors = BTreeMap::new();
        let mut skipped_map_names = imported.skipped_map_names;
        for candidate in &mut skipped_map_names {
            if let Some((address, section)) = candidate.origin.take() {
                let anchor = resolve(
                    address,
                    section.as_ref(),
                    false,
                    self.document().len(),
                    image,
                )
                .map_err(|message| failure(candidate.line, message).to_string())?;
                candidate.alias_address = Some(anchor.address);
                alias_anchors.insert(anchor.address, anchor);
            }
            if let Some(address) = candidate.alias_address
                && let std::collections::btree_map::Entry::Vacant(slot) =
                    alias_anchors.entry(address)
            {
                let anchor = resolve(
                    Address::Virtual(address),
                    None,
                    false,
                    self.document().len(),
                    image,
                )
                .map_err(|message| failure(candidate.line, message).to_string())?;
                slot.insert(anchor);
            }
        }
        Ok(NamePreview {
            document: revision,
            before: self.annotations().clone(),
            slice: image.and_then(|image| image.selected_slice),
            records,
            from: if hiew_names {
                ImportedFrom::Names
            } else {
                ImportedFrom::Map
            },
            lines,
            sources: imported.sources,
            rejected: imported.rejected,
            omitted_map_rows: imported.omitted_map_rows,
            skipped_map_names,
            other_build,
            alias_anchors,
            selected_aliases: BTreeMap::new(),
        })
    }

    pub fn apply_name_transfer(
        &mut self,
        preview: &NamePreview,
        choice: ImportChoice,
    ) -> Result<bool, Error> {
        self.refresh_analysis();
        if !preview.document.matches(self.document())
            || preview.before != *self.annotations()
            || preview.slice != self.executable().and_then(|image| image.selected_slice)
        {
            return Err(Error::Unavailable(
                "Names preview changed. Review the import again",
            ));
        }
        if preview.records.is_empty()
            && preview.selected_aliases.is_empty()
            && choice != ImportChoice::Keep
        {
            return Err(Error::Unavailable("Choose a map alias before applying"));
        }
        let mut next = preview.before.clone();
        if choice == ImportChoice::Replace {
            next.clear_texts();
        }
        let mut records = preview.records.clone();
        if choice == ImportChoice::Keep {
            let collisions = preview.colliding_records();
            records = records
                .into_iter()
                .enumerate()
                .filter(|(index, _)| !collisions.contains(index))
                .map(|(_, record)| record)
                .collect();
        }
        for (&(address, comment), index) in &preview.selected_aliases {
            let anchor = preview
                .alias_anchors
                .get(&address)
                .ok_or(Error::Unavailable("Map alias has no backed address"))?;
            let candidate = preview
                .skipped_map_names
                .get(*index)
                .ok_or(Error::Unavailable("Map alias is unavailable"))?;
            let value = if comment {
                AnnotationValue::Comment(candidate.name.clone())
            } else {
                AnnotationValue::Name(candidate.name.clone())
            };
            records.push((*anchor, value));
        }
        next.put_all(records.into_iter(), preview.from)?;
        next.keep_sources(&preview.before);
        if next == preview.before {
            return Ok(false);
        }
        self.replace_annotations(next)?;
        Ok(true)
    }

    /// Export current text metadata. Unsupported or stale entries stop the
    /// export so the caller can reconcile the data before writing anything.
    pub fn export_names(&mut self, format: NameFormat) -> Result<Vec<u8>, String> {
        if self.is_editing() || self.document().is_dirty() {
            return Err(Error::EditingInProgress.to_string());
        }
        self.refresh_analysis();
        let image = self.executable();
        let map_image = if matches!(format, NameFormat::Namet | NameFormat::BinaryNames) {
            None
        } else {
            Some(
                image
                    .filter(|image| matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64))
                    .and_then(|image| image.image_base.map(|base| (image, base)))
                    .ok_or(
                        "Linker map output requires a selected PE image with a preferred base",
                    )?,
            )
        };
        let mut records = Records::new();
        for entry in self.annotations().entries() {
            let Some(text) = entry.value.text() else {
                continue;
            };
            let fail = |reason| format!("Annotation {}: {reason}", entry.id);
            let range = entry.anchor.resolve(self.document().len(), image);
            if range.is_none() && entry.anchor.virtual_only(image).is_none() {
                return Err(fail("The anchor is stale or outside the selected image"));
            }
            let comment = matches!(entry.value, AnnotationValue::Comment(_));
            let address = if let Some((image, _)) = map_image {
                let range = range.ok_or_else(|| {
                    fail("A virtual-only name has no file offset for a linker map")
                })?;
                if format == NameFormat::DeDeMap {
                    dede_map::validate_text(text, comment).map_err(fail)?;
                } else if matches!(format, NameFormat::LldMap | NameFormat::BorlandMap) {
                    if comment || text.trim_ascii() != text {
                        return Err(fail(
                            "Use NAMET for comments or names with surrounding spaces",
                        ));
                    }
                } else if comment || text.bytes().any(|byte| byte.is_ascii_whitespace()) {
                    return Err(fail("Use NAMET for comments or names with spaces"));
                }
                if !text.is_ascii() {
                    return Err(fail("Linker maps require ASCII names"));
                }
                let address = coff_address(image, range.offset).map_err(fail)?;
                map_export::validate_section(format, image, address).map_err(fail)?;
                address
            } else {
                if format == NameFormat::Namet && !comment && text.starts_with(['*', ' ']) {
                    return Err(fail("Text cannot be represented in the CP437 NAMET format"));
                }
                if !text
                    .chars()
                    .all(|character| encode_cp437(character).is_some())
                {
                    return Err(fail(if format == NameFormat::Namet {
                        "Text cannot be represented in the CP437 NAMET format"
                    } else {
                        "Text cannot be represented in the CP437 HIEW Names format"
                    }));
                }
                match entry.anchor.domain {
                    AnnotationDomain::File => Address::File(entry.anchor.address),
                    AnnotationDomain::Virtual => Address::Virtual(entry.anchor.address),
                    AnnotationDomain::Slice => {
                        let mapped = image
                            .zip(range)
                            .and_then(|(image, range)| image.unique_file_to_va(range.offset).ok())
                            .ok_or_else(|| {
                                fail("The slice offset has no unique virtual address")
                            })?;
                        Address::Virtual(mapped.get())
                    }
                }
            };
            add_record(&mut records, 0, address, text, comment, None)
                .map_err(|error| error.to_string())?;
        }
        if records.is_empty() {
            return Err("There are no names or comments to export".into());
        }
        if let Some((image, base)) = map_image {
            return map_export::write(format, image, base, records);
        }
        if format == NameFormat::BinaryNames {
            return binary_names::write(records);
        }

        let mut output = String::new();
        for ((address, comment), record) in records {
            let text = record.value.text().expect("text record");
            let prefix = if matches!(address, Address::Virtual(_)) {
                '.'
            } else {
                ' '
            };
            let marker = if comment { '*' } else { ' ' };
            let number = address.number();
            if number <= u64::from(u32::MAX) {
                write!(output, "{prefix}{number:08X}").expect("write to string");
            } else {
                write!(output, "{prefix}{:08X}`{:08X}", number >> 32, number as u32)
                    .expect("write to string");
            }
            write!(output, " {marker}{text}\r\n").expect("write to string");
        }
        output
            .chars()
            .map(encode_cp437)
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| "Text cannot be represented in the CP437 NAMET format".into())
    }
}

fn coff_address(image: &Executable, file: FileOffset) -> Result<Address, &'static str> {
    let va = image
        .unique_file_to_va(file)
        .map_err(|_| "The offset has no unique backed PE virtual address")?;
    for (index, _) in image.pe_sections().iter().enumerate() {
        if let Some(offset) = coff_section_offset(image, index, file, va) {
            let section =
                u16::try_from(index + 1).map_err(|_| "COFF section index exceeds 16 bits")?;
            return Ok(Address::Coff {
                flat: va.get(),
                section,
                offset,
            });
        }
    }
    Err("COFF symbols must lie inside a backed PE section")
}

fn coff_section_offset(
    image: &Executable,
    section_index: usize,
    file: FileOffset,
    va: VirtualAddress,
) -> Option<u32> {
    let region = &image.regions[image.pe_section_region_index(section_index)?];
    let offset = va.get().checked_sub(region.address.get())?;
    if offset >= region.memory_size
        || offset >= region.file.len
        || region.file.offset.get().checked_add(offset)? != file.get()
    {
        return None;
    }
    u32::try_from(offset).ok()
}

/// Whether a map places a symbol in the zero-filled part of the section it
/// names, so that the map agrees with the image although no byte backs it.
fn in_zero_fill(
    address: Address,
    section: Option<&MapSection>,
    image: &Executable,
    va: VirtualAddress,
) -> bool {
    let Some(rva) = image
        .image_base
        .and_then(|base| va.get().checked_sub(base.get()))
    else {
        return false;
    };
    let relative = matches!(address, Address::Rva(_));
    match (address, section) {
        (
            Address::Coff {
                section, offset, ..
            },
            _,
        ) => image
            .pe_sections()
            .get(usize::from(section) - 1)
            .is_some_and(|candidate| {
                u64::from(offset) < candidate.virtual_size
                    && candidate.rva.get().checked_add(u64::from(offset)) == Some(rva)
            }),
        (_, Some(section)) => image.pe_sections().iter().any(|candidate| {
            let start = candidate.rva.get();
            let named = if relative {
                section.start == start && section.size == candidate.virtual_size
            } else {
                section.start == va.get() - rva + start
            };
            named
                && candidate.name == section.name
                && rva
                    .checked_sub(start)
                    .is_some_and(|offset| offset < candidate.virtual_size)
        }),
        _ => false,
    }
}

fn resolve(
    address: Address,
    section: Option<&MapSection>,
    hiew_names: bool,
    len: u64,
    image: Option<&Executable>,
) -> Result<AnnotationAnchor, &'static str> {
    let (offset, domain) = if let Address::File(offset) = address {
        (FileOffset::new(offset), AnnotationDomain::File)
    } else {
        let image =
            image.ok_or("Virtual address has no unique backed byte in the selected image")?;
        let relative = matches!(address, Address::Rva(_));
        let flat = |number| {
            if relative {
                image
                    .image_base
                    .and_then(|base| base.get().checked_add(number))
                    .ok_or("LLD map RVA cannot be added to the selected image base")
            } else {
                Ok(number)
            }
        };
        let va = VirtualAddress::new(flat(address.number())?);
        if hiew_names && matches!(address, Address::Virtual(_)) {
            return AnnotationAnchor::at_virtual(va, image)
                .map_err(|_| "Virtual address has no unique mapping in the selected image");
        }
        let offset = match image.unique_va_to_file(va) {
            Ok(offset) => offset,
            Err(AddressError::ZeroFill) if in_zero_fill(address, section, image, va) => {
                return AnnotationAnchor::at_virtual(va, image)
                    .map_err(|_| "Virtual address has no unique mapping in the selected image");
            }
            Err(_) => {
                return Err("Virtual address has no unique backed byte in the selected image");
            }
        };
        if let Address::Coff {
            section,
            offset: expected,
            ..
        } = address
            && coff_section_offset(image, usize::from(section - 1), offset, va) != Some(expected)
        {
            return Err("COFF symbol section and offset disagree with its flat address");
        }
        if let Some(section) = section {
            let start = flat(section.start)?;
            let base = image
                .image_base
                .ok_or("Map import requires a selected PE image base")?
                .get();
            let matches = image
                .pe_sections()
                .iter()
                .enumerate()
                .any(|(index, candidate)| {
                    candidate.name == section.name
                        && base.checked_add(candidate.rva.get()) == Some(start)
                        && (!relative || candidate.virtual_size == section.size)
                        && coff_section_offset(image, index, offset, va).is_some()
                });
            if !matches {
                return Err("Map symbol section disagrees with the selected PE image");
            }
        }
        (offset, AnnotationDomain::Virtual)
    };
    if offset.get() >= len {
        return Err("Address is outside the backed file");
    }
    AnnotationAnchor::at(FileRange { offset, len: 1 }, domain, image)
        .map_err(|_| "Address changed during mapping")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::{MarkColor, TextAnnotation};
    use crate::{Command, Document, MemorySource, symbol_fixtures::pe64};

    // Generated from two deliberately placed annotations and equivalent
    // raw and VA examples. No reference executable is a test dependency.
    const NAMET: &[u8] = b" 00000204  raw_point\r\n 00000204 *raw_note\r\n.00000001`40001000  virtual_point\r\n.00000001`40001000 *virtual_note\r\n";
    const MAP: &[u8] = b" generated\r\n Preferred load address is 0000000140000000\r\n\r\n Start Length Name Class\r\n 0001:00000000 00000008H .text CODE\r\n\r\n Address Publics by Value Rva+Base Lib:Object\r\n 0000:00000000 absolute 0000000140000000 <absolute>\r\n 0001:00000000 virtual_point 0000000140001000 f sample.obj\r\n entry point at 0001:00000000\r\n";

    fn editor() -> Editor<MemorySource> {
        Editor::new(Document::new(MemorySource::new(pe64())), false)
    }

    fn image_with_bss() -> Editor<MemorySource> {
        use crate::symbol_fixtures::put32;
        let mut bytes = pe64();
        // The last 0x100 bytes of .text and all of .bss have no file bytes.
        bytes[0x86..0x88].copy_from_slice(&2_u16.to_le_bytes());
        put32(&mut bytes, 0xd0, 0x3000);
        put32(&mut bytes, 0x190, 0x700);
        bytes[0x1b0..0x1b4].copy_from_slice(b".bss");
        put32(&mut bytes, 0x1b8, 0x80);
        put32(&mut bytes, 0x1bc, 0x2000);
        put32(&mut bytes, 0x1d4, 0xc000_0080);
        Editor::new(Document::new(MemorySource::new(bytes)), false)
    }

    #[test]
    fn an_imported_name_keeps_its_source_until_the_user_changes_it() {
        let sources = |editor: &Editor<MemorySource>| {
            let entries = editor.annotations().entries().iter();
            entries
                .map(super::super::Annotation::source)
                .collect::<Vec<_>>()
        };
        let put = |editor: &mut Editor<MemorySource>, id, text: &str| {
            let command = Command::SetAnnotationText {
                kind: TextAnnotation::Name,
                domain: AnnotationDomain::Virtual,
                text: AnnotationText::new(text).unwrap(),
                id,
            };
            editor.dispatch(command).unwrap();
        };
        let mut editor = image_with_bss();
        editor
            .dispatch(Command::Goto(FileOffset::new(0x200)))
            .unwrap();
        put(&mut editor, None, "mine");
        assert_eq!(sources(&editor), ["User"]);
        let names = b".140001000  mine\n.140001001  theirs\n.140001002 *note\n";
        let import = |editor: &mut Editor<MemorySource>, choice| {
            let input = parse(names, NameFormat::Namet).unwrap();
            let plan = editor.preview_name_transfer(input).unwrap();
            editor.apply_name_transfer(&plan, choice).unwrap()
        };
        // The same name at the same place stays the user's.
        for choice in [ImportChoice::Merge, ImportChoice::Replace] {
            import(&mut editor, choice);
            assert_eq!(sources(&editor), ["User", "Names file", "Names file"]);
            assert!(!import(&mut editor, choice));
        }
        editor.shift_annotation_texts(1, true, 1).unwrap();
        assert_eq!(sources(&editor), ["User", "Names file", "Names file"]);
        let id = editor.annotations().entries()[1].id;
        put(&mut editor, Some(id), "ours");
        assert_eq!(sources(&editor), ["User", "User", "Names file"]);
        assert!(editor.annotations().validate());
    }

    #[test]
    fn virtual_only_names_shift_to_zero_fill_and_back_without_inventing_a_byte() {
        let mut editor = image_with_bss();
        let input = parse(b".140001000  label\n.140001001 *note\n", NameFormat::Namet).unwrap();
        let plan = editor.preview_name_transfer(input).unwrap();
        editor
            .apply_name_transfer(&plan, ImportChoice::Replace)
            .unwrap();
        let before = editor.annotations().clone();
        let cursor = editor.cursor();
        for delta in [0x600, 0x1000] {
            assert_eq!(editor.shift_annotation_texts(delta, true, 1).unwrap(), 2);
            let moved = editor.annotations().clone();
            assert!(editor.annotation_range(1).is_none());
            assert!(editor.annotation_range(2).is_none());
            let error = editor.dispatch(Command::GotoAnnotation(1)).unwrap_err();
            assert!(error.to_string().contains("no file offset"), "{error}");
            assert_eq!(editor.cursor(), cursor);
            assert_eq!(editor.annotations(), &moved);
            assert_eq!(editor.shift_annotation_texts(-delta, true, 1).unwrap(), 2);
            assert_eq!(editor.annotations(), &before);
        }
        // The second name alone would land in the gap or beyond .bss.
        for delta in [0x6ff, 0x107f, i64::MIN, i64::MAX] {
            assert!(editor.shift_annotation_texts(delta, true, 1).is_err());
            assert_eq!(editor.annotations(), &before);
        }
        assert!(!editor.document().is_dirty());
    }

    #[test]
    fn virtual_only_names_round_trip_in_both_hiew_formats_and_refuse_gaps() {
        let wire = b".00000001`40001600  tail\r\n.00000001`4000207F *end\r\n";
        let mut source = image_with_bss();
        let mut imported = parse_namet_report(b".1400015ff  tail\n.14000207e *end\n").unwrap();
        imported.shift(1).unwrap();
        let plan = source.preview_name_transfer(imported).unwrap();
        source
            .apply_name_transfer(&plan, ImportChoice::Keep)
            .unwrap();
        assert_eq!(source.export_names(NameFormat::Namet).unwrap(), wire);
        assert!(source.export_names(NameFormat::CoffMap).is_err());
        for format in [NameFormat::Namet, NameFormat::BinaryNames] {
            let bytes = source.export_names(format).unwrap();
            let mut other = image_with_bss();
            let plan = other
                .preview_name_transfer(parse(&bytes, format).unwrap())
                .unwrap();
            other
                .apply_name_transfer(&plan, ImportChoice::Replace)
                .unwrap();
            assert_eq!(other.annotations(), source.annotations());
            assert_eq!(other.export_names(format).unwrap(), bytes);
            let mut invalid = parse(&bytes, format).unwrap();
            invalid.shift(1).unwrap();
            assert!(other.preview_name_transfer(invalid).is_err());
            assert_eq!(other.annotations(), source.annotations());
        }
        for address in [0x1_4000_1700_u64, 0x1_4000_1fff, 0x1_4000_2080] {
            let input = format!("00000008 ok\n.{address:X} bad\n");
            let records = parse_namet_report(input.as_bytes()).unwrap();
            assert!(source.preview_name_transfer(records).is_err());
            assert_eq!(source.export_names(NameFormat::Namet).unwrap(), wire);
        }
    }

    #[test]
    fn virtual_only_anchor_rechecks_membership_ambiguity_and_backing() {
        let mut editor = image_with_bss();
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        let address = VirtualAddress::new(0x1_4000_1600);
        let anchor = AnnotationAnchor::at_virtual(address, image).unwrap();
        assert_eq!(anchor.virtual_only(Some(image)), Some(address));
        assert!(anchor.virtual_only(None).is_none());
        let mut changed = image.clone();
        changed.selected_slice = Some(0);
        assert!(anchor.virtual_only(Some(&changed)).is_none());
        let mut changed = image.clone();
        let region = changed
            .regions
            .iter_mut()
            .find(|r| r.address.get() == 0x1_4000_1000)
            .unwrap();
        region.file.len += 1;
        assert!(anchor.virtual_only(Some(&changed)).is_none());
        assert!(
            anchor
                .resolve(editor.document().len(), Some(&changed))
                .is_none()
        );
        let mut changed = image.clone();
        let extra = changed
            .regions
            .iter()
            .find(|r| r.address.get() == 0x1_4000_1000)
            .unwrap()
            .clone();
        changed.regions.push(extra);
        assert!(anchor.virtual_only(Some(&changed)).is_none());
        assert!(AnnotationAnchor::at_virtual(address, &changed).is_err());
        let stale = AnnotationAnchor {
            stale: true,
            ..anchor
        };
        assert!(stale.virtual_only(Some(image)).is_none());
    }

    #[test]
    fn overflowing_import_shift_leaves_every_record_unchanged() {
        let mut input = parse_namet_report(b"00000005 kept\n.FFFFFFFFFFFFFFFF overflow\n").unwrap();
        assert!(input.shift(1).is_err());
        assert_eq!(input.entries[0].address, Address::File(5));
        assert_eq!(input.entries[1].address, Address::Virtual(u64::MAX));
        let mut input = parse_namet_report(b".140001000 kept\n00000000 underflow\n").unwrap();
        assert!(input.shift(-1).is_err());
        assert_eq!(input.entries[0].address, Address::File(0));
        assert_eq!(input.entries[1].address, Address::Virtual(0x1_4000_1000));
    }

    /// HIEW 8.63's F12 Import: a bad line or a line that lands on an entry
    /// of the same kind is reported, and the other lines still count.
    #[test]
    fn namet_report_skips_bad_lines_and_collisions_and_keeps_the_entries() {
        let mut editor = editor();
        let existing = parse(b"00000204 old\n00000208 *note\n", NameFormat::Namet).unwrap();
        let preview = editor.preview_name_transfer(existing).unwrap();
        editor
            .apply_name_transfer(&preview, ImportChoice::Merge)
            .unwrap();
        let before = editor.annotations().clone();
        let input = b" 00000204  new\r\n garbage\r\n\r\n00000208  name\r\n 00000208 *other\r\n\t0000020C  fresh\r\n0000020C  again\r\nHiewNames\0\0\x07\r\n";
        let imported = parse_namet_report(input).unwrap();
        let preview = editor.preview_name_transfer(imported).unwrap();
        let report: Vec<_> = preview
            .report()
            .into_iter()
            .map(|problem| (problem.line, problem.kind, problem.text))
            .collect();
        use ImportProblemKind::{Collision, Syntax};
        assert_eq!(
            report,
            [
                (1, Collision, "00000204  new".to_owned()),
                (2, Syntax, "garbage".to_owned()),
                (5, Collision, "00000208 *other".to_owned()),
                (7, Collision, "0000020C  again".to_owned()),
                (8, Syntax, "HiewNames".to_owned()),
            ]
        );
        // The name at 208 and `fresh` at 20C are new.
        assert_eq!(preview.kept_count(), 2);
        assert!(
            editor
                .apply_name_transfer(&preview, ImportChoice::Keep)
                .unwrap()
        );
        let texts: Vec<_> = editor
            .annotations()
            .entries()
            .iter()
            .map(|entry| {
                (
                    entry.anchor.offset.expect("file-backed fixture"),
                    entry.value.text().unwrap().to_owned(),
                )
            })
            .collect();
        assert_eq!(
            texts,
            [
                (0x204, "old".to_owned()),
                (0x208, "note".to_owned()),
                (0x208, "name".to_owned()),
                (0x20C, "fresh".to_owned()),
            ]
        );
        // Nothing to add changes nothing.
        let again = parse_namet_report(b"00000204 old\n").unwrap();
        let preview = editor.preview_name_transfer(again).unwrap();
        assert_eq!(preview.kept_count(), 0);
        assert_eq!(preview.report().len(), 1);
        assert!(
            !editor
                .apply_name_transfer(&preview, ImportChoice::Keep)
                .unwrap()
        );
        assert_ne!(editor.annotations(), &before);
        // A file without a record, such as a binary `.names` file, is
        // reported line by line.
        let binary = parse_namet_report(b"HiewNames\0\0\0\0\0\x07PBLZ\x01").unwrap();
        let preview = editor.preview_name_transfer(binary).unwrap();
        assert_eq!(preview.kept_count(), 0);
        assert_eq!(
            preview.report(),
            [ImportProblem {
                line: 1,
                kind: Syntax,
                text: "HiewNames".to_owned(),
            }]
        );
        assert!(parse(b"HiewNames\0", NameFormat::Namet).is_err());
        // Only the size limits refuse the whole input.
        let big = vec![b' '; MAX_NAME_TRANSFER_BYTES + 1];
        assert!(parse_namet_report(&big).is_err());
        // The strict parser still refuses the first bad line.
        assert!(parse(input, NameFormat::Namet).is_err());
    }

    #[test]
    fn imported_records_shift_by_a_distance_in_both_domains() {
        let mut imported =
            parse_namet_report(b"00000200 file\n.0000000140001000 virtual\n").unwrap();
        imported.shift(4).unwrap();
        let mut editor = editor();
        let preview = editor.preview_name_transfer(imported).unwrap();
        assert_eq!(
            preview
                .rows()
                .map(|(anchor, value)| (anchor.domain, anchor.address, value.text().unwrap()))
                .collect::<Vec<_>>(),
            [
                (AnnotationDomain::File, 0x204, "file"),
                (AnnotationDomain::Virtual, 0x1_4000_1004, "virtual"),
            ]
        );
        let mut imported = parse_namet_report(b"00000001 low\n").unwrap();
        assert!(imported.shift(-2).is_err());
        let mut imported = parse_namet_report(b"FFFFFFFFFFFFFFFF high\n").unwrap();
        assert!(imported.shift(1).is_err());
        assert!(imported.shift(0).is_ok());
    }

    #[test]
    fn golden_namet_round_trip_retains_names_comments_and_domains() {
        let mut editor = editor();
        let preview = editor
            .preview_name_transfer(parse(NAMET, NameFormat::Namet).unwrap())
            .unwrap();
        assert_eq!(
            preview
                .rows()
                .map(|(anchor, _)| (
                    anchor.domain,
                    anchor.address,
                    anchor.offset.expect("file-backed fixture")
                ))
                .collect::<Vec<_>>(),
            [
                (AnnotationDomain::File, 0x204, 0x204),
                (AnnotationDomain::File, 0x204, 0x204),
                (AnnotationDomain::Virtual, 0x1_4000_1000, 0x200),
                (AnnotationDomain::Virtual, 0x1_4000_1000, 0x200),
            ],
        );
        assert!(editor.annotations().entries().is_empty());
        assert!(
            editor
                .apply_name_transfer(&preview, ImportChoice::Merge)
                .unwrap()
        );
        assert_eq!(editor.export_names(NameFormat::Namet).unwrap(), NAMET);
        assert!(
            editor
                .apply_name_transfer(&preview, ImportChoice::Replace)
                .is_err()
        );
    }

    #[test]
    fn binary_names_round_trip_retains_cp437_address_domains_and_existing_color() {
        let fixture = b" 00000204  Caf\x82\r\n 00000204 *raw_note\r\n.00000001`40001000  virtual_point\r\n.00000001`40001000 *virtual_note\r\n";
        let mut source = editor();
        let initial = source
            .preview_name_transfer(parse(fixture, NameFormat::Namet).unwrap())
            .unwrap();
        source
            .apply_name_transfer(&initial, ImportChoice::Merge)
            .unwrap();
        let binary = source.export_names(NameFormat::BinaryNames).unwrap();

        let mut target = editor();
        target
            .dispatch(Command::SetAnnotationColor(MarkColor::Cyan.into()))
            .unwrap();
        let review = target
            .preview_name_transfer(parse(&binary, NameFormat::BinaryNames).unwrap())
            .unwrap();
        assert_eq!(
            review.rows().collect::<Vec<_>>(),
            initial.rows().collect::<Vec<_>>()
        );
        assert_eq!(target.annotations().entries().len(), 1);
        target
            .apply_name_transfer(&review, ImportChoice::Replace)
            .unwrap();
        assert_eq!(target.export_names(NameFormat::Namet).unwrap(), fixture);
        assert_eq!(
            target.annotation_color(FileOffset::new(0)),
            Some(MarkColor::Cyan.into())
        );
        assert!(
            target
                .apply_name_transfer(&review, ImportChoice::Merge)
                .is_err()
        );
        assert_eq!(target.document().source().as_slice(), pe64());
    }

    #[test]
    fn map_uses_flat_addresses_and_checks_preferred_image_base() {
        let mut editor = editor();
        let preview = editor
            .preview_name_transfer(parse(MAP, NameFormat::CoffMap).unwrap())
            .unwrap();
        assert!(preview.omitted_map_rows >= 3);
        let [(anchor, value)] = preview.rows().collect::<Vec<_>>()[..] else {
            panic!("expected one backed public symbol");
        };
        assert_eq!(anchor.domain, AnnotationDomain::Virtual);
        assert_eq!(anchor.address, 0x1_4000_1000);
        assert_eq!(anchor.offset, Some(0x200));
        assert_eq!(value.text(), Some("virtual_point"));

        let incorrect =
            String::from_utf8_lossy(MAP).replace("is 0000000140000000", "is 0000000040000000");
        assert!(
            editor
                .preview_name_transfer(parse(incorrect.as_bytes(), NameFormat::CoffMap).unwrap())
                .unwrap_err()
                .contains("preferred base")
        );
        let mut raw = Editor::new(Document::new(MemorySource::new(vec![0; 16])), false);
        assert!(
            raw.preview_name_transfer(parse(b".4 name\r\n", NameFormat::Namet).unwrap())
                .unwrap_err()
                .contains("no unique backed byte")
        );
    }

    #[test]
    fn coff_map_exports_ordered_symbols_with_exact_backed_section_coordinates() {
        const EXPORTED: &[u8] = b" hiewbie annotations\r\n\r\n Preferred load address is 0000000140000000\r\n\r\n Address Publics by Value Rva+Base Lib:Object\r\n\r\n 0001:00000000 virtual_point 0000000140001000 hiewbie:annotations\r\n 0001:00000004 raw_point 0000000140001004 hiewbie:annotations\r\n";
        let mut source = editor();
        let names = parse(
            b"00000204 raw_point\n.0000000140001000 virtual_point\n.0000000140001004 raw_point\n",
            NameFormat::Namet,
        )
        .unwrap();
        let preview = source.preview_name_transfer(names).unwrap();
        source
            .apply_name_transfer(&preview, ImportChoice::Merge)
            .unwrap();
        assert_eq!(source.export_names(NameFormat::CoffMap).unwrap(), EXPORTED);

        let mut destination = editor();
        let imported = destination
            .preview_name_transfer(parse(EXPORTED, NameFormat::CoffMap).unwrap())
            .unwrap();
        assert_eq!(
            imported
                .rows()
                .map(|(anchor, value)| {
                    assert_eq!(anchor.domain, AnnotationDomain::Virtual);
                    (
                        anchor.address,
                        anchor.offset.expect("file-backed fixture"),
                        value.text().unwrap(),
                    )
                })
                .collect::<Vec<_>>(),
            [
                (0x1_4000_1000, 0x200, "virtual_point"),
                (0x1_4000_1004, 0x204, "raw_point"),
            ]
        );
    }

    #[test]
    fn coff_map_rejects_mismatched_section_coordinates_before_preview() {
        let mut source = editor();
        for coordinate in ["0001:00000004", "0002:00000000"] {
            let incorrect = std::str::from_utf8(MAP).unwrap().replace(
                "0001:00000000 virtual_point",
                &format!("{coordinate} virtual_point"),
            );
            let names = parse(incorrect.as_bytes(), NameFormat::CoffMap).unwrap();
            assert!(
                source
                    .preview_name_transfer(names)
                    .unwrap_err()
                    .contains("disagree")
            );
            assert!(source.annotations().entries().is_empty());
        }
    }

    /// The rows of an ordinary build: symbols that share an address, a
    /// symbol in zero-filled data and a decorated name over the limit.
    #[test]
    fn linker_maps_keep_the_other_names_when_a_row_needs_a_choice_or_does_not_fit() {
        let long = "?".repeat(161);
        let coff = format!(
            " app\n Preferred load address is 0000000140000000\n Address Publics by Value Rva+Base Lib:Object\n 0001:00000000 folded 0000000140001000 f a.obj\n 0001:00000000 other 0000000140001000 f a.obj\n 0001:00000000 other 0000000140001000 f a.obj\n 0001:00000004 entry 0000000140001004 f a.obj\n 0001:00000008 {long} 0000000140001008 f a.obj\n 0001:00000600 tail 0000000140001600 a.obj\n 0002:00000010 buffer 0000000140002010 a.obj\n"
        );
        let gnu = format!(
            "Linker script and memory map\n                0x140000000 __image_base__ = 0x140000000\n.text           0x140001000 0x700\n                0x140001000 folded\n                0x140001000 other\n                0x140001000 other\n                0x140001004 entry\n                0x140001008 {long}\n                0x140001600 tail\n.bss            0x140002000 0x80\n                0x140002010 buffer\nOUTPUT(app.exe pei-x86-64)\n"
        );
        let symbol =
            |rva: u32, name: &str| format!("{rva:08x} 00000000     0                 {name}\n");
        let lld = [
            "Address  Size     Align Out     In      Symbol\n00001000 00000700  4096 .text\n00001000 00000700    16         a.obj:(.text)\n".to_owned(),
            symbol(0x1000, "folded"),
            symbol(0x1000, "other"),
            symbol(0x1000, "other"),
            symbol(0x1004, "entry"),
            symbol(0x1008, &long),
            symbol(0x1600, "tail"),
            "00002000 00000080  4096 .bss\n00002000 00000080    16         a.obj:(.bss)\n".to_owned(),
            symbol(0x2010, "buffer"),
        ]
        .concat();
        for map in [&coff, &gnu, &lld] {
            let mut editor = image_with_bss();
            let mut preview = editor
                .preview_name_transfer(parse_linker_map(map.as_bytes()).unwrap())
                .unwrap();
            let rows: Vec<_> = preview
                .rows()
                .map(|(anchor, value)| (anchor.address, anchor.offset, value.text().unwrap()))
                .collect();
            assert_eq!(
                rows,
                [
                    (0x1_4000_1004, Some(0x204), "entry"),
                    (0x1_4000_1600, None, "tail"),
                    (0x1_4000_2010, None, "buffer"),
                ],
                "{map}"
            );
            let skipped: Vec<_> = preview
                .skipped_map_names()
                .iter()
                .map(|row| (row.name.len(), row.reason, row.alias_address))
                .collect();
            let shared = "Multiple symbols share this address";
            assert_eq!(
                skipped,
                [
                    (6, shared, Some(0x1_4000_1000)),
                    (5, shared, Some(0x1_4000_1000)),
                    (163, "Name is longer than 160 bytes", None),
                ],
                "{map}"
            );
            assert!(!preview.is_other_build());
            // A chosen name stays; an address without a choice takes the
            // first name of the map.
            preview.toggle_map_alias(1);
            preview.select_first_aliases();
            assert!(preview.alias_is_selected(1));
            preview.toggle_map_alias(1);
            preview.select_first_aliases();
            assert!(preview.alias_is_selected(0));
            editor
                .apply_name_transfer(&preview, ImportChoice::Keep)
                .unwrap();
            assert_eq!(
                editor.export_names(NameFormat::Namet).unwrap(),
                b".00000001`40001000  folded\r\n.00000001`40001004  entry\r\n.00000001`40001600  tail\r\n.00000001`40002010  buffer\r\n"
            );
            assert!(!editor.document().is_dirty());
        }
        // The rows that share an address are checked like the others.
        let moved = coff.replace("0001:00000000 ", "0001:00000002 ");
        // A zero-filled address must be in the section that the map names.
        let foreign = coff.replace("0002:00000010 ", "0001:00000010 ");
        let gap = coff.replace("140001600", "140001700");
        for (map, message) in [
            (moved, "Line 4: COFF symbol section"),
            (
                foreign,
                "Line 10: Virtual address has no unique backed byte",
            ),
            (gap, "Line 9: Virtual address has no unique backed byte"),
            (
                gnu.replace("0x140002000 0x80", "0x140001f00 0x180"),
                "no unique backed byte",
            ),
            (
                lld.replace("00002000 00000080  4096", "00002000 00000090  4096"),
                "no unique backed byte",
            ),
        ] {
            let mut editor = image_with_bss();
            let error = editor
                .preview_name_transfer(parse_linker_map(map.as_bytes()).unwrap())
                .unwrap_err();
            assert!(error.contains(message), "{error}");
        }
        // A map with nothing but long names has no name to offer.
        let only = format!(
            " Preferred load address is 0000000140000000\n Address Publics by Value Rva+Base\n 0001:00000008 {long} 0000000140001008\n"
        );
        assert!(parse_linker_map(only.as_bytes()).is_err());
    }

    /// MSVC and LLD write the link time of the PE header into a COFF map.
    #[test]
    fn a_coff_map_tells_whether_it_belongs_to_another_build() {
        let mut bytes = pe64();
        crate::symbol_fixtures::put32(&mut bytes, 0x88, 0x6b2a_ca67);
        for (line, other) in [
            ("", false),
            (" Timestamp is 6b2aca67 (Tue Dec 22 20:07:19 2026)", false),
            (" Timestamp is 5f000000 (Sat Jul  4 03:35:44 2020)", true),
            // A reproducible LLD build: the header holds a hash.
            (" Timestamp is 00000000 (Repro mode)", false),
            (" Timestamp is unknown (none)", false),
            (" Timestamp is 5f000000", false),
        ] {
            let map = std::str::from_utf8(MAP)
                .unwrap()
                .replace(" generated\r\n", &format!(" generated\r\n{line}\r\n"));
            let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), true);
            let preview = editor
                .preview_name_transfer(parse_linker_map(map.as_bytes()).unwrap())
                .unwrap();
            assert_eq!(preview.is_other_build(), other, "{line}");
        }
    }

    #[test]
    fn coff_map_export_rejects_text_or_addresses_it_cannot_preserve() {
        for (namet, message) in [
            (&b"0200 *comment\n"[..], "Use NAMET"),
            (&b"0200 multiple words\n"[..], "Use NAMET"),
            (&b"0004 header_name\n"[..], "inside a backed PE section"),
            (
                &b"0200 raw_name\n.0000000140001000 different_name\n"[..],
                "Conflicting records",
            ),
        ] {
            let mut source = editor();
            let preview = source
                .preview_name_transfer(parse(namet, NameFormat::Namet).unwrap())
                .unwrap();
            source
                .apply_name_transfer(&preview, ImportChoice::Merge)
                .unwrap();
            assert!(
                source
                    .export_names(NameFormat::CoffMap)
                    .unwrap_err()
                    .contains(message)
            );
            assert!(source.export_names(NameFormat::Namet).is_ok());
        }
    }

    #[test]
    fn namet_round_trips_cp437_names_and_comments_at_checked_addresses() {
        let wire = b" 00000204  Caf\x82\r\n.00000001`40001000 *Greek \xE9\r\n";
        let mut editor = editor();
        let preview = editor
            .preview_name_transfer(parse(wire, NameFormat::Namet).unwrap())
            .unwrap();
        let rows: Vec<_> = preview
            .rows()
            .map(|(anchor, value)| {
                (
                    anchor.domain,
                    anchor.offset.expect("file-backed fixture"),
                    value.clone(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                (
                    AnnotationDomain::File,
                    0x204,
                    AnnotationValue::Name("Café".into())
                ),
                (
                    AnnotationDomain::Virtual,
                    0x200,
                    AnnotationValue::Comment("Greek Θ".into())
                ),
            ]
        );
        assert!(
            editor
                .apply_name_transfer(&preview, ImportChoice::Merge)
                .unwrap()
        );
        assert_eq!(editor.export_names(NameFormat::Namet).unwrap(), wire);
        assert!(editor.export_names(NameFormat::CoffMap).is_err());
    }

    #[test]
    fn namet_rejects_unrepresentable_text_and_utf8_bom() {
        let mut editor = editor();
        editor
            .dispatch(Command::SetAnnotationText {
                kind: TextAnnotation::Name,
                domain: AnnotationDomain::File,
                text: AnnotationText::new("Žluťoučký").unwrap(),
                id: None,
            })
            .unwrap();
        let error = editor.export_names(NameFormat::Namet).unwrap_err();
        assert!(error.starts_with("Annotation "));
        assert!(error.contains("CP437 NAMET"));

        let error =
            parse(b"\xEF\xBB\xBF 00000204  Caf\xC3\xA9\r\n", NameFormat::Namet).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Line 1: Convert UTF-8 NAMET to CP437 before importing"
        );
    }

    #[test]
    fn rejects_bad_encodings_controls_addresses_conflicts_and_limits() {
        for bytes in [
            &b"0001 valid\r\n0002 \xFF"[..],
            b"0002 \x1b[2J",
            b".00000001`4000100 short",
            b"10000000000000000 overflow",
            b"0001 one\n0001 two",
            b"0001",
            b"0001 \x00",
        ] {
            assert!(parse(bytes, NameFormat::Namet).is_err(), "{bytes:?}");
        }
        let line = format!("0000 {}", "a".repeat(1024));
        assert!(parse(line.as_bytes(), NameFormat::Namet).is_err());
        let big = vec![b' '; MAX_NAME_TRANSFER_BYTES + 1];
        assert!(parse(&big, NameFormat::Namet).is_err());
        assert!(parse(b"0001 one\r\n0001 one\n", NameFormat::Namet).is_ok());
        assert!(
            parse(
                b"Linker script and memory map\n0x1000 label",
                NameFormat::CoffMap
            )
            .is_err()
        );
        let mut editor = editor();
        assert!(
            editor
                .preview_name_transfer(
                    parse(b"0204 valid\r\nFFFFFFFF outside\r\n", NameFormat::Namet).unwrap()
                )
                .is_err()
        );
        assert!(editor.annotations().entries().is_empty());
    }

    #[test]
    fn a_full_list_of_names_is_imported_stored_and_exported() {
        let text = "n".repeat(crate::annotations::MAX_ANNOTATION_TEXT);
        let rows = |count| -> String {
            (0..count)
                .map(|offset| format!(" {offset:08X}  {text}\r\n"))
                .collect()
        };
        let source = MemorySource::new(vec![0; MAX_ANNOTATIONS]);
        let mut editor = Editor::new(Document::new(source), false);
        let input = rows(MAX_ANNOTATIONS);
        for changed in [true, false] {
            let imported = parse(input.as_bytes(), NameFormat::Namet).unwrap();
            let preview = editor.preview_name_transfer(imported).unwrap();
            let outcome = editor.apply_name_transfer(&preview, ImportChoice::Merge);
            assert_eq!(outcome.unwrap(), changed);
        }
        let annotations = editor.annotations();
        assert_eq!(annotations.entries().len(), MAX_ANNOTATIONS);
        assert!(annotations.validate());
        let stored = serde_json::to_vec_pretty(annotations).unwrap();
        assert!(stored.len() < crate::annotations::sidecar::MAX_SIDECAR_BYTES);
        let exported = editor.export_names(NameFormat::Namet).unwrap();
        assert_eq!(exported, input.as_bytes());
        let more = rows(MAX_ANNOTATIONS + 1);
        assert!(parse(more.as_bytes(), NameFormat::Namet).is_err());
    }

    #[test]
    fn replace_preserves_colors_and_merge_preserves_distinct_anchors() {
        let mut editor = editor();
        editor
            .dispatch(Command::SetAnnotationColor(MarkColor::Cyan.into()))
            .unwrap();
        let first = editor
            .preview_name_transfer(parse(b"0001 existing\n", NameFormat::Namet).unwrap())
            .unwrap();
        assert!(
            editor
                .apply_name_transfer(&first, ImportChoice::Merge)
                .unwrap()
        );
        let second = editor
            .preview_name_transfer(parse(b"0002 next\n", NameFormat::Namet).unwrap())
            .unwrap();
        assert!(
            editor
                .apply_name_transfer(&second, ImportChoice::Merge)
                .unwrap()
        );
        assert_eq!(editor.annotations().entries().len(), 3);
        let replace = editor
            .preview_name_transfer(parse(b"0002 next\n", NameFormat::Namet).unwrap())
            .unwrap();
        assert!(
            editor
                .apply_name_transfer(&replace, ImportChoice::Replace)
                .unwrap()
        );
        assert_eq!(editor.annotations().entries().len(), 2);
        assert_eq!(
            editor.annotation_color(FileOffset::new(0)),
            Some(MarkColor::Cyan.into())
        );
        assert_eq!(
            editor.export_names(NameFormat::Namet).unwrap(),
            b" 00000002  next\r\n"
        );
    }
}
