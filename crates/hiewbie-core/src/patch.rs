//! Deterministic, bounded review and export of a document's pending changes.
//!
//! Version 1 is a JSON-lines splice description. Source and target offsets are
//! absolute in their respective complete revisions; they are never offsets
//! into a progressively edited file. Unchanged gaps copy source bytes. A full
//! source SHA-256 and a SHA-256 for every removed range are preconditions, and
//! the footer verifies the reconstructed target bytes. Only replacement
//! bytes are serialized. This is a byte operation and performs no format repair.

use std::io::Write;

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::{ByteSource, Document, DocumentRevision, Error, FileOffset, MAX_READ_BYTES, Origin};
use crate::formats::FileRange;

/// Maximum number of retained splice ranges, independent of file length.
pub const MAX_PATCH_RANGES: usize = 65_536;

/// One ordered splice, with coordinates in the original and current files.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PatchRange {
    pub original: FileRange,
    pub current: FileRange,
}

/// A bounded review snapshot of one document identity and generation.
///
/// Unmodified, monotonically ordered original pieces are retained as anchors.
/// Insertions, fills, copied pieces, reordered pieces, and sparse overwrites
/// become explicit replacement ranges. Ranges need not be a minimal byte diff:
/// equal bytes inside an explicitly replaced structural range are retained.
#[derive(Clone, Debug)]
pub struct PatchPlan {
    revision: DocumentRevision,
    source_len: u64,
    target_len: u64,
    ranges: Vec<PatchRange>,
}

impl PatchPlan {
    /// Inspect bounded layout and overwrite metadata without reading the file.
    pub fn new<S: ByteSource>(document: &Document<S>) -> Result<Self, Error> {
        let revision = document.revision()?;
        let retained = source_anchors(document)?;
        let mut builder = PlanBuilder::default();
        for (index, piece) in document.layout.pieces.iter().enumerate() {
            if !retained[index] {
                continue;
            }
            let Origin::Source(source) = piece.origin else {
                continue;
            };
            let length = piece.end - piece.start;
            let skipped = builder.source.saturating_sub(source);
            if skipped >= length {
                continue;
            }
            let mut current = piece.start + skipped;
            for (&modified, _) in document.overlay.range(current..piece.end) {
                builder.anchor(
                    source + (current - piece.start),
                    current,
                    modified - current,
                )?;
                current = modified + 1;
            }
            builder.anchor(
                source + (current - piece.start),
                current,
                piece.end - current,
            )?;
        }
        builder.gap(document.source_len, document.len)?;
        Ok(Self {
            revision,
            source_len: document.source_len,
            target_len: document.len,
            ranges: builder.ranges,
        })
    }

    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.revision.generation
    }

    #[must_use]
    pub const fn source_len(&self) -> u64 {
        self.source_len
    }

    #[must_use]
    pub const fn target_len(&self) -> u64 {
        self.target_len
    }

    #[must_use]
    pub fn ranges(&self) -> &[PatchRange] {
        &self.ranges
    }

    /// Reject a changed, rebased, replaced, or entirely different document.
    pub fn validate<S: ByteSource>(&self, document: &Document<S>) -> Result<(), Error> {
        if !self.revision.matches(document)
            || self.source_len != document.source_len
            || self.target_len != document.len
        {
            return Err(Error::Analysis(
                "Patch review is stale. Review the current document again.".into(),
            ));
        }
        Ok(())
    }
}

/// Retain the greatest number of unchanged source bytes in original order.
/// A greedy first-anchor rule would export nearly the entire file when its
/// last byte is moved to the front. Layouts have at most 4096 pieces, so this
/// weighted subsequence uses bounded metadata and at most 4096² comparisons;
/// it never reads the file or iterates over its logical length.
fn source_anchors<S: ByteSource>(document: &Document<S>) -> Result<Vec<bool>, Error> {
    struct Anchor {
        piece: usize,
        start: u64,
        end: u64,
        weight: u64,
        score: u64,
        previous: Option<usize>,
    }
    let mut anchors = Vec::<Anchor>::new();
    for (index, piece) in document.layout.pieces.iter().enumerate() {
        if let Origin::Source(start) = piece.origin {
            let length = piece.end - piece.start;
            let modified = document.overlay.range(piece.start..piece.end).count() as u64;
            let weight = length - modified;
            if weight != 0 {
                anchors.push(Anchor {
                    piece: index,
                    start,
                    end: start.checked_add(length).ok_or_else(invalid_layout)?,
                    weight,
                    score: 0,
                    previous: None,
                });
            }
        }
    }
    let mut best = None;
    let mut best_score = 0;
    for index in 0..anchors.len() {
        let mut score = 0;
        let mut previous = None;
        for before in 0..index {
            if anchors[before].end <= anchors[index].start && anchors[before].score > score {
                score = anchors[before].score;
                previous = Some(before);
            }
        }
        anchors[index].score = score
            .checked_add(anchors[index].weight)
            .ok_or_else(invalid_layout)?;
        anchors[index].previous = previous;
        if anchors[index].score > best_score {
            best_score = anchors[index].score;
            best = Some(index);
        }
    }
    let mut retained = vec![false; document.layout.pieces.len()];
    while let Some(index) = best {
        retained[anchors[index].piece] = true;
        best = anchors[index].previous;
    }
    Ok(retained)
}

#[derive(Default)]
struct PlanBuilder {
    source: u64,
    target: u64,
    ranges: Vec<PatchRange>,
}

impl PlanBuilder {
    fn anchor(&mut self, source: u64, target: u64, length: u64) -> Result<(), Error> {
        if length == 0 {
            return Ok(());
        }
        self.gap(source, target)?;
        self.source = source + length;
        self.target = target + length;
        Ok(())
    }

    fn gap(&mut self, source: u64, target: u64) -> Result<(), Error> {
        if source == self.source && target == self.target {
            return Ok(());
        }
        // Layout invariants and monotonic source anchors prove both
        // subtractions fit. Check them here to keep export fail-closed.
        let source_len = source.checked_sub(self.source).ok_or_else(invalid_layout)?;
        let target_len = target.checked_sub(self.target).ok_or_else(invalid_layout)?;
        if self.ranges.len() == MAX_PATCH_RANGES {
            return Err(Error::LimitExceeded {
                resource: "patch ranges",
                limit: MAX_PATCH_RANGES,
            });
        }
        self.ranges.push(PatchRange {
            original: FileRange {
                offset: FileOffset::new(self.source),
                len: source_len,
            },
            current: FileRange {
                offset: FileOffset::new(self.target),
                len: target_len,
            },
        });
        self.source = source;
        self.target = target;
        Ok(())
    }
}

fn invalid_layout() -> Error {
    Error::Analysis("Patch layout is not a monotonic source/target splice sequence.".into())
}

/// The currently bounded portion of patch preparation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PatchStage {
    SourceHash,
    Preconditions,
    Replacement,
    TargetHash,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PatchProgress {
    Progress {
        stage: PatchStage,
        completed: u64,
        total: u64,
    },
    Complete,
}

enum State {
    SourceHash { at: u64, hash: Sha256 },
    Preconditions { index: usize, at: u64, hash: Sha256 },
    Replacement { index: usize, at: u64 },
    TargetHash { at: u64, hash: Sha256 },
    Complete,
    Failed,
}

/// A cancellable writer over one immutable review generation.
///
/// Each step reads at most `MAX_READ_BYTES` and emits at most one JSON line.
/// Callers own destination staging, backing-source conflict checks, and atomic
/// publication after `Complete`. Dropping this value cancels without editing
/// the document. After a read/write failure it cannot resume a partial stream.
pub struct PatchEncoder {
    plan: PatchPlan,
    state: State,
    buffer: Vec<u8>,
    processed: u128,
    total: u128,
}

impl PatchEncoder {
    #[must_use]
    pub fn new(plan: PatchPlan) -> Self {
        let total = plan.ranges.iter().fold(
            u128::from(plan.source_len) + u128::from(plan.target_len),
            |sum, range| sum + u128::from(range.original.len) + u128::from(range.current.len),
        );
        Self {
            plan,
            state: State::SourceHash {
                at: 0,
                hash: Sha256::new(),
            },
            buffer: vec![0; MAX_READ_BYTES],
            processed: 0,
            total,
        }
    }

    #[must_use]
    pub const fn plan(&self) -> &PatchPlan {
        &self.plan
    }

    /// Logical bytes processed across the complete patch. The original and
    /// target file lengths plus their changed ranges can exceed `u64::MAX`.
    #[must_use]
    pub const fn work_progress(&self) -> (u128, u128) {
        (self.processed, self.total)
    }

    pub fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        out: &mut impl Write,
    ) -> Result<PatchProgress, Error> {
        self.plan.validate(document)?;
        let state = std::mem::replace(&mut self.state, State::Failed);
        match state {
            State::SourceHash { mut at, mut hash } => {
                self.hash_source(document, &mut hash, &mut at, self.plan.source_len, 0)?;
                if at == self.plan.source_len {
                    write_line(
                        out,
                        &Header {
                            kind: "header",
                            format: "hiewbie-patch",
                            version: 1,
                            source_length: self.plan.source_len,
                            target_length: self.plan.target_len,
                            source_sha256: hex(&hash.finalize()),
                        },
                    )?;
                    self.next_range(0);
                } else {
                    self.state = State::SourceHash { at, hash };
                }
                Ok(progress(PatchStage::SourceHash, at, self.plan.source_len))
            }
            State::Preconditions {
                index,
                mut at,
                mut hash,
            } => {
                let range = self.plan.ranges[index];
                self.hash_source(
                    document,
                    &mut hash,
                    &mut at,
                    range.original.len,
                    range.original.offset.get(),
                )?;
                if at == range.original.len {
                    write_line(
                        out,
                        &RangeRecord {
                            kind: "range",
                            source_offset: range.original.offset.get(),
                            source_length: range.original.len,
                            target_offset: range.current.offset.get(),
                            target_length: range.current.len,
                            source_sha256: hex(&hash.finalize()),
                        },
                    )?;
                    if range.current.len == 0 {
                        self.next_range(index + 1);
                    } else {
                        self.state = State::Replacement { index, at: 0 };
                    }
                } else {
                    self.state = State::Preconditions { index, at, hash };
                }
                Ok(progress(PatchStage::Preconditions, at, range.original.len))
            }
            State::Replacement { index, mut at } => {
                let range = self.plan.ranges[index];
                let offset = range.current.offset.get() + at;
                let count = chunk(range.current.len - at);
                let read = document.read_at(FileOffset::new(offset), &mut self.buffer[..count])?;
                require_count(read, count)?;
                write_line(
                    out,
                    &DataRecord {
                        kind: "data",
                        target_offset: offset,
                        hex: hex(&self.buffer[..count]),
                    },
                )?;
                at += count as u64;
                self.processed += count as u128;
                if at == range.current.len {
                    self.next_range(index + 1);
                } else {
                    self.state = State::Replacement { index, at };
                }
                Ok(progress(PatchStage::Replacement, at, range.current.len))
            }
            State::TargetHash { mut at, mut hash } => {
                let count = chunk(self.plan.target_len - at);
                let read = document.read_at(FileOffset::new(at), &mut self.buffer[..count])?;
                require_count(read, count)?;
                hash.update(&self.buffer[..count]);
                at += count as u64;
                self.processed += count as u128;
                if at == self.plan.target_len {
                    write_line(
                        out,
                        &Footer {
                            kind: "end",
                            ranges: self.plan.ranges.len(),
                            target_sha256: hex(&hash.finalize()),
                        },
                    )?;
                    self.state = State::Complete;
                    Ok(PatchProgress::Complete)
                } else {
                    self.state = State::TargetHash { at, hash };
                    Ok(progress(PatchStage::TargetHash, at, self.plan.target_len))
                }
            }
            State::Complete => {
                self.state = State::Complete;
                Ok(PatchProgress::Complete)
            }
            State::Failed => Err(Error::Analysis(
                "Patch export failed. Start a new export with a new staging destination.".into(),
            )),
        }
    }

    fn hash_source<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        hash: &mut Sha256,
        at: &mut u64,
        length: u64,
        offset: u64,
    ) -> Result<(), Error> {
        let count = chunk(length - *at);
        let read =
            document.read_source_at(FileOffset::new(offset + *at), &mut self.buffer[..count])?;
        require_count(read, count)?;
        hash.update(&self.buffer[..count]);
        *at += count as u64;
        self.processed += count as u128;
        Ok(())
    }

    fn next_range(&mut self, index: usize) {
        self.state = if index < self.plan.ranges.len() {
            State::Preconditions {
                index,
                at: 0,
                hash: Sha256::new(),
            }
        } else {
            State::TargetHash {
                at: 0,
                hash: Sha256::new(),
            }
        };
    }
}

fn chunk(remaining: u64) -> usize {
    remaining.min(MAX_READ_BYTES as u64) as usize
}

fn require_count(actual: usize, expected: usize) -> Result<(), Error> {
    if actual != expected {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "patch input ended before the reviewed length",
        )
        .into());
    }
    Ok(())
}

fn progress(stage: PatchStage, completed: u64, total: u64) -> PatchProgress {
    PatchProgress::Progress {
        stage,
        completed,
        total,
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push(DIGITS[(byte >> 4) as usize] as char);
        result.push(DIGITS[(byte & 15) as usize] as char);
    }
    result
}

fn write_line(out: &mut impl Write, value: &impl Serialize) -> Result<(), Error> {
    serde_json::to_writer(&mut *out, value).map_err(std::io::Error::other)?;
    out.write_all(b"\n")?;
    Ok(())
}

#[derive(Serialize)]
struct Header {
    #[serde(rename = "type")]
    kind: &'static str,
    format: &'static str,
    version: u8,
    source_length: u64,
    target_length: u64,
    source_sha256: String,
}

#[derive(Serialize)]
struct RangeRecord {
    #[serde(rename = "type")]
    kind: &'static str,
    source_offset: u64,
    source_length: u64,
    target_offset: u64,
    target_length: u64,
    source_sha256: String,
}

#[derive(Serialize)]
struct DataRecord {
    #[serde(rename = "type")]
    kind: &'static str,
    target_offset: u64,
    hex: String,
}

#[derive(Serialize)]
struct Footer {
    #[serde(rename = "type")]
    kind: &'static str,
    ranges: usize,
    target_sha256: String,
}

#[cfg(test)]
#[path = "patch/tests.rs"]
mod tests;

/// Conservative signature consequences for a patch to the persisted image.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SignatureImpact {
    PeChecksumOnly,
    PeMayInvalidate,
    MachOMayInvalidate,
    MachOCoverageUnchanged,
    MachOOtherSlices,
}

impl std::fmt::Display for SignatureImpact {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::PeChecksumOnly => "PE CheckSum is excluded from the Authenticode image hash.",
            Self::PeMayInvalidate => "PE certificate declared. Edits may invalidate the signature.",
            Self::MachOMayInvalidate => "Mach-O edits may invalidate the declared code signature.",
            Self::MachOCoverageUnchanged => {
                "Edits are outside the checked Mach-O signature ranges."
            }
            Self::MachOOtherSlices => "Mach-O signature impact in other members is unassessed.",
        })
    }
}

impl PatchPlan {
    /// Inspect the persisted source so a changed signature command or directory
    /// cannot hide the impact of the patch that changes it.
    pub fn signature_impact<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        selected_slice: Option<usize>,
    ) -> Result<Option<SignatureImpact>, Error> {
        use crate::formats::{ImageSignature, inspect};
        self.validate(document)?;
        if self.ranges.is_empty() {
            return Ok(None);
        }
        let mut source = Document::new(Original {
            document,
            length: self.source_len,
        });
        let result = match inspect(&mut source, selected_slice) {
            Err(crate::formats::FormatError::InvalidSlice { .. }) => inspect(&mut source, None),
            result => result,
        };
        let image = match result {
            Ok(image) => image,
            Err(crate::formats::FormatError::Document(error)) => return Err(error),
            Err(_) => None,
        };
        let Some(image) = image else {
            return Ok(None);
        };
        let other_slices = image.slices.len() > 1
            && self
                .ranges
                .iter()
                .any(|range| !contains_span(image.slice, range.original));
        let impact = match image.signature {
            Some(ImageSignature::Pe { checksum, .. }) => {
                if self.ranges.iter().all(|change| {
                    change.original == change.current && contains_span(checksum, change.original)
                }) {
                    Some(SignatureImpact::PeChecksumOnly)
                } else {
                    Some(SignatureImpact::PeMayInvalidate)
                }
            }
            Some(ImageSignature::MachO {
                command,
                blob,
                coverage,
            }) => {
                let damaged = coverage.is_none()
                    || self.ranges.iter().any(|change| {
                        touches(change, coverage.unwrap_or(image.slice))
                            || touches(change, command)
                            || blob.is_some_and(|range| touches(change, range))
                    });
                if damaged {
                    Some(SignatureImpact::MachOMayInvalidate)
                } else if other_slices {
                    Some(SignatureImpact::MachOOtherSlices)
                } else {
                    Some(SignatureImpact::MachOCoverageUnchanged)
                }
            }
            None if other_slices => Some(SignatureImpact::MachOOtherSlices),
            None => None,
        };
        Ok(impact)
    }
}

struct Original<'a, S: ByteSource> {
    document: &'a mut Document<S>,
    length: u64,
}

impl<S: ByteSource> ByteSource for Original<'_, S> {
    fn len(&self) -> u64 {
        self.length
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
        self.document
            .read_source_at(offset, out)
            .map_err(std::io::Error::other)
    }
}

fn contains_span(container: FileRange, range: FileRange) -> bool {
    range
        .offset
        .get()
        .checked_sub(container.offset.get())
        .is_some_and(|start| start <= container.len && range.len <= container.len - start)
}

fn touches(change: &PatchRange, protected: FileRange) -> bool {
    let start = change.original.offset.get();
    let protected_start = protected.offset.get();
    let protected_end = protected_start + protected.len;
    if change.original.len != change.current.len {
        // A structural splice can shift protected bytes even if its own range
        // is empty or before the protected span.
        start < protected_end
    } else {
        start < protected_end && protected_start < start + change.original.len
    }
}
