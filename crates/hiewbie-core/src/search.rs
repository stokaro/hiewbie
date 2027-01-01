use std::ops::Range;
use std::sync::Arc;

use crate::analysis::{Analysis, Interpretation, ObjectLink};
use crate::assembly::{SelectedInstructionEncoding, X86BranchTemplate};
use crate::document::DocumentRevision;
use crate::formats::{Endian, FileRange, VirtualAddress};
use crate::instructions::{
    ArmRevision, CodePlace, CpuProfile, DecodeMode, DecodeStatus, DecodedInstruction,
    InstructionProfile, MAX_INSTRUCTION_BYTES, ThumbItState, decode_in_profile,
    decode_thumb_with_it,
};
use crate::wildcard::CharacterMask;
use crate::{ByteSource, Document, Error, FileOffset, MAX_READ_BYTES};

mod encoded;
mod hex;
mod labels;
mod stateful;

pub(crate) use labels::MaskLabels;

pub use hex::HexSearchPattern;
use hex::MaskedMatcher;

/// Maximum search pattern size and prefix-table length.
pub const MAX_SEARCH_PATTERN_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SearchDirection {
    #[default]
    Forward,
    Backward,
}

impl SearchDirection {
    #[must_use]
    pub fn reversed(self) -> Self {
        match self {
            Self::Forward => Self::Backward,
            Self::Backward => Self::Forward,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SearchCase {
    #[default]
    Exact,
    AsciiInsensitive,
}

/// One forced-assembly item in an instruction-pattern query.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstructionSearchPart {
    pub source: String,
    pub candidate: usize,
}

impl InstructionSearchPart {
    /// Decode's Asm field interprets wildcard syntax as a whole-instruction
    /// mask unless the caller explicitly requests assembly.
    pub fn is_mask(source: &str, mode: DecodeMode) -> bool {
        // Braces also delimit ordinary AArch64 vector register lists.
        source.contains(['*', '?']) || mode.is_x86() && source.contains('{')
    }

    /// Parse slash-separated assembly source using the first encoding of each item.
    pub fn parse_sequence(input: &str) -> Result<Vec<Self>, Error> {
        if input.len() > MAX_SEARCH_PATTERN_BYTES {
            return Err(Error::InvalidPattern(
                "instruction search source is too large",
            ));
        }
        input
            .split('/')
            .map(str::trim)
            .map(|source| {
                if source.is_empty() {
                    return Err(Error::InvalidPattern(
                        "instruction sequences cannot contain an empty item",
                    ));
                }
                Ok(Self {
                    source: source.into(),
                    candidate: 0,
                })
            })
            .collect()
    }
}

/// A search item whose selected x86 branch form can be retained across addresses.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SelectedInstructionSearchPart {
    pub(crate) part: InstructionSearchPart,
    pub(crate) branch: Option<X86BranchTemplate>,
}

impl SelectedInstructionSearchPart {
    pub fn source(&self) -> &str {
        &self.part.source
    }

    pub(crate) fn selection(&self) -> (&InstructionSearchPart, Option<&X86BranchTemplate>) {
        (&self.part, self.branch.as_ref())
    }
}

impl From<InstructionSearchPart> for SelectedInstructionSearchPart {
    fn from(part: InstructionSearchPart) -> Self {
        Self { part, branch: None }
    }
}

/// Candidate progression for an instruction-pattern query.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum InstructionSearchStep {
    /// Decode one instruction at a time. Unknown bytes still make bounded
    /// progress by the selected architecture's minimum alignment.
    #[default]
    Command,
    /// Try every file byte, including positions inside decoded instructions.
    Byte,
}

/// Absolute file offsets at which a UTF-16 match can start.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Utf16Alignment {
    #[default]
    Even,
    Odd,
    Both,
}

impl Utf16Alignment {
    fn accepts(self, offset: u64) -> bool {
        match self {
            Self::Even => offset.is_multiple_of(2),
            Self::Odd => !offset.is_multiple_of(2),
            Self::Both => true,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum SearchFold {
    Exact,
    Ascii,
    Map(Arc<[u8; 256]>),
    /// Without case, a byte folds by its place in the word. Such a query at
    /// both alignments runs as two: see [`Self::split`].
    Utf16 {
        endian: Endian,
        alignment: Utf16Alignment,
        case: SearchCase,
    },
    Utf32 {
        endian: Endian,
        case: SearchCase,
    },
    NativeBoundary(crate::encoding::EncodingId),
}

impl SearchFold {
    /// The fold for each pass over the same bytes. Only a UTF-16 query without
    /// case at both alignments needs a second one.
    fn split(&self) -> (Self, Option<Self>) {
        match self {
            Self::Utf16 {
                endian,
                alignment: Utf16Alignment::Both,
                case: SearchCase::AsciiInsensitive,
            } => {
                let one = |alignment| Self::Utf16 {
                    endian: *endian,
                    alignment,
                    case: SearchCase::AsciiInsensitive,
                };
                (one(Utf16Alignment::Even), Some(one(Utf16Alignment::Odd)))
            }
            fold => (fold.clone(), None),
        }
    }

    fn accepts(&self, offset: u64, even: bool) -> bool {
        match self {
            Self::Utf16 { alignment, .. } => alignment.accepts(offset),
            Self::Utf32 { .. } => offset.is_multiple_of(4),
            _ => !even || offset & 1 == 0,
        }
    }

    fn apply(&self, bytes: &mut [u8], start: u64, outside: Option<u8>) {
        match self {
            Self::Exact | Self::NativeBoundary(_) => {}
            Self::Ascii => bytes.make_ascii_lowercase(),
            Self::Map(map) => {
                for byte in bytes {
                    *byte = map[usize::from(*byte)];
                }
            }
            Self::Utf16 {
                endian,
                alignment,
                case: SearchCase::AsciiInsensitive,
            } => {
                let big = *endian == Endian::Big;
                let low_is_odd = (*alignment == Utf16Alignment::Odd) ^ big;
                let first = usize::from((start & 1 == 1) != low_is_odd);
                for index in (first..bytes.len()).step_by(2) {
                    let high = if big {
                        index.checked_sub(1)
                    } else {
                        Some(index + 1)
                    };
                    if high.and_then(|high| bytes.get(high)).copied().or(outside) == Some(0) {
                        bytes[index].make_ascii_lowercase();
                    }
                }
            }
            Self::Utf16 { .. } => {}
            Self::Utf32 {
                endian,
                case: SearchCase::AsciiInsensitive,
            } => {
                let first = ((4 - start % 4) % 4) as usize;
                if first < bytes.len() {
                    for word in bytes[first..].as_chunks_mut::<4>().0 {
                        let scalar = match endian {
                            Endian::Little => u32::from_le_bytes(*word),
                            Endian::Big => u32::from_be_bytes(*word),
                        };
                        if let Ok(byte) = u8::try_from(scalar) {
                            let folded = u32::from(byte.to_ascii_lowercase());
                            word.copy_from_slice(&match endian {
                                Endian::Little => folded.to_le_bytes(),
                                Endian::Big => folded.to_be_bytes(),
                            });
                        }
                    }
                }
            }
            Self::Utf32 { .. } => {}
        }
    }

    fn pattern_start(&self) -> u64 {
        match self {
            Self::Utf16 { alignment, .. } => u64::from(*alignment == Utf16Alignment::Odd),
            _ => 0,
        }
    }

    /// A chunk can end (LE) or start (BE) between the bytes of one word.
    /// Read its high byte only when the low byte can be folded.
    fn outside_high(&self, bytes: &[u8], start: u64, first: u64, end: u64) -> Option<u64> {
        let Self::Utf16 {
            endian,
            alignment,
            case: SearchCase::AsciiInsensitive,
        } = self
        else {
            return None;
        };
        let stop = start + bytes.len() as u64;
        match endian {
            Endian::Big if start > first && !alignment.accepts(start) => {
                bytes.first()?.is_ascii_uppercase().then_some(start - 1)
            }
            Endian::Little if stop < end && !alignment.accepts(stop) => {
                bytes.last()?.is_ascii_uppercase().then_some(stop)
            }
            _ => None,
        }
    }
}

/// A validated byte, text, or instruction query.
#[derive(Clone, Debug)]
pub struct SearchRequest {
    pattern: SearchPattern,
    fold: SearchFold,
    non_overlapping_forward_repeat: bool,
    pub direction: SearchDirection,
    /// Half-open file byte range. A match must fit entirely inside it.
    pub scope: Option<Range<FileOffset>>,
    /// Require even absolute offsets for byte queries. UTF-16 has its own alignment.
    pub even: bool,
}

#[derive(Clone, Debug)]
enum SearchPattern {
    Literal(Vec<u8>),
    Masked(HexSearchPattern),
    DifferentByte(u8),
    // Boxed: a profile can name an extension's architecture inline.
    Instructions(Box<InstructionPattern>),
    Stateful(stateful::Pattern),
}

impl SearchPattern {
    fn width(&self) -> usize {
        match self {
            Self::Literal(pattern) => pattern.len(),
            Self::Masked(pattern) => pattern.width(),
            Self::DifferentByte(_) => 1,
            Self::Instructions(pattern) => pattern.width,
            Self::Stateful(_) => 0,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct InstructionPatternPlan<T = SelectedInstructionEncoding> {
    pub parts: Vec<T>,
    pub revision: InstructionSearchRevision,
    pub mode: DecodeMode,
    pub endian: Endian,
    pub cpu: Option<CpuProfile>,
    pub arm_revision: Option<ArmRevision>,
    pub mappings: Vec<InstructionSearchMapping>,
    pub data: InstructionSearchData,
    pub raw_base: Option<VirtualAddress>,
    /// How to read an object file, whose relocations change the branches.
    pub object: Option<Interpretation>,
    pub step: InstructionSearchStep,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct InstructionSearchContext {
    pub interpretation_revision: u64,
    pub hiew_x86: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct InstructionSearchRevision {
    pub document: DocumentRevision,
    pub context: InstructionSearchContext,
}

impl InstructionSearchRevision {
    fn matches_context(&self, context: InstructionSearchContext) -> bool {
        self.context == context && context.interpretation_revision != u64::MAX
    }

    fn check_context(&self, context: InstructionSearchContext) -> Result<(), Error> {
        if self.matches_context(context) {
            Ok(())
        } else {
            Err(Error::Analysis(
                "Decode profile or executable mapping changed after compiling the instruction search"
                    .into(),
            ))
        }
    }

    fn matches<S: ByteSource>(
        &self,
        document: &Document<S>,
        context: InstructionSearchContext,
    ) -> bool {
        self.document.matches(document) && self.matches_context(context)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct InstructionSearchMapping {
    pub file: FileRange,
    pub address: VirtualAddress,
    pub executable: bool,
    /// The address from which the alignment of the instructions counts.
    pub origin: u64,
}

impl InstructionSearchMapping {
    /// Find a template address in file order. A valid byte needs exactly one
    /// mapping in each domain, even where an overlap covers a region's start.
    pub(crate) fn first_template_address(
        mappings: &[Self],
        alignment: usize,
    ) -> Option<VirtualAddress> {
        let alignment = alignment as u64;
        checked_instruction_spans(mappings).iter().find_map(|span| {
            let address = span.address.get();
            let padding = (alignment - (address - span.origin) % alignment) % alignment;
            (padding < span.file.end - span.file.start)
                .then(|| VirtualAddress::new(address + padding))
        })
    }
}

#[derive(Clone, Debug)]
struct InstructionSearchSpan {
    file: Range<u64>,
    address: VirtualAddress,
    origin: u64,
}

fn checked_instruction_spans(mappings: &[InstructionSearchMapping]) -> Vec<InstructionSearchSpan> {
    let files = unique_search_spans(mappings, |mapping| mapping.file.offset.get());
    let addresses = unique_search_spans(mappings, |mapping| mapping.address.get());
    let mut spans = Vec::new();
    for mapping in mappings.iter().filter(|mapping| mapping.executable) {
        let file = u128::from(mapping.file.offset.get());
        let Some(end) = mapping.file.offset.get().checked_add(mapping.file.len) else {
            continue;
        };
        let address = u128::from(mapping.address.get());
        for span in intersecting_search_spans(&files, file..u128::from(end)) {
            let start = address + (span.start - file);
            let end = address + (span.end - file);
            for overlap in intersecting_search_spans(&addresses, start..end) {
                // The intersection is bounded by the checked file range
                // and by the representable virtual address space.
                let start = (file + (overlap.start - address)) as u64;
                let end = (file + (overlap.end - address)) as u64;
                spans.push(InstructionSearchSpan {
                    file: start..end,
                    address: VirtualAddress::new(overlap.start as u64),
                    origin: mapping.origin,
                });
            }
        }
    }
    spans.sort_unstable_by_key(|span| span.file.start);
    spans
}

fn unique_search_spans(
    mappings: &[InstructionSearchMapping],
    start: impl Fn(&InstructionSearchMapping) -> u64,
) -> Vec<Range<u128>> {
    // The exclusive end of a last-byte VA can be one past u64::MAX.
    let address_end = u128::from(u64::MAX) + 1;
    let mut edges = Vec::with_capacity(mappings.len() * 2);
    for mapping in mappings {
        let start = u128::from(start(mapping));
        let end = (start + u128::from(mapping.file.len)).min(address_end);
        if start < end {
            edges.extend([(start, 1), (end, -1)]);
        }
    }
    edges.sort_unstable_by_key(|edge| edge.0);
    let mut active = 0;
    let mut previous = 0;
    let mut spans = Vec::new();
    for edges in edges.chunk_by(|a, b| a.0 == b.0) {
        let at = edges[0].0;
        if active == 1 {
            spans.push(previous..at);
        }
        active += edges.iter().map(|edge| edge.1).sum::<i32>();
        previous = at;
    }
    spans
}

fn intersecting_search_spans(
    spans: &[Range<u128>],
    range: Range<u128>,
) -> impl Iterator<Item = Range<u128>> + '_ {
    let start = spans.partition_point(|span| span.end <= range.start);
    spans[start..]
        .iter()
        .take_while(move |span| span.start < range.end)
        .map(move |span| span.start.max(range.start)..span.end.min(range.end))
}

#[derive(Clone, Debug)]
pub(crate) enum InstructionSearchData {
    ElfMappingsPending,
    Checked {
        // The metadata readers supply sorted, disjoint stored ranges.
        ranges: Arc<[FileRange]>,
        incomplete: bool,
    },
}

impl InstructionSearchData {
    pub(crate) fn checked(ranges: Vec<FileRange>, incomplete: bool) -> Self {
        Self::Checked {
            ranges: ranges.into(),
            incomplete,
        }
    }

    fn containing(&self, offset: FileOffset) -> Option<FileRange> {
        let Self::Checked { ranges, .. } = self else {
            return None;
        };
        let index = ranges.partition_point(|range| range.offset <= offset);
        index
            .checked_sub(1)
            .map(|index| ranges[index])
            .filter(|range| range.contains(offset))
    }

    pub(crate) fn prepare_elf<S: ByteSource>(
        analysis: &mut Analysis,
        document: &mut Document<S>,
        mode: DecodeMode,
        budget: usize,
    ) -> Result<Option<(Self, usize)>, Error> {
        if !analysis.uses_arm_instruction_mappings() {
            return Err(Error::Analysis(
                "ELF instruction mapping context is unavailable".into(),
            ));
        }
        let Some(remaining) = analysis.prepare_arm_mapping_metadata(document, budget)? else {
            return Ok(None);
        };
        let ranges = analysis
            .arm_instruction_mappings()
            .iter()
            .filter(|mapping| mapping.kind.mode() != Some(mode))
            .map(|mapping| mapping.range)
            .collect();
        Ok(Some((
            Self::checked(ranges, analysis.arm_instruction_mappings_incomplete()),
            remaining,
        )))
    }
}

#[derive(Clone, Debug)]
enum InstructionParts {
    Encoded(Arc<[SelectedInstructionEncoding]>),
    Masks(Arc<[CharacterMask]>, MaskState),
}

#[derive(Clone, Debug)]
struct MaskState {
    /// The IT state of the Thumb row at an offset, from the row before it.
    it: Option<(u64, ThumbItState)>,
    labels: MaskLabels,
    // A repeat may overlap the previous sequence, but never its first row.
    first_len: usize,
}

impl InstructionParts {
    fn len(&self) -> usize {
        match self {
            Self::Encoded(parts) => parts.len(),
            Self::Masks(parts, _) => parts.len(),
        }
    }
}

#[derive(Clone, Debug)]
struct InstructionPattern {
    parts: InstructionParts,
    revision: InstructionSearchRevision,
    profile: InstructionProfile,
    endian: Endian,
    spans: Arc<[InstructionSearchSpan]>,
    data: InstructionSearchData,
    raw_base: Option<VirtualAddress>,
    object: Option<Interpretation>,
    step: InstructionSearchStep,
    width: usize,
}

impl SearchRequest {
    pub fn bytes(bytes: Vec<u8>) -> Result<Self, Error> {
        Self::new(bytes, SearchFold::Exact)
    }

    pub fn utf8(text: String, case: SearchCase) -> Result<Self, Error> {
        let fold = match case {
            SearchCase::Exact => SearchFold::Exact,
            SearchCase::AsciiInsensitive => SearchFold::Ascii,
        };
        Self::new(text.into_bytes(), fold)
    }

    /// Search encoded UTF-16 at absolute offsets of the selected alignment.
    /// Insensitive matching folds only ASCII code units and retains byte offsets.
    pub fn utf16(
        bytes: Vec<u8>,
        endian: Endian,
        alignment: Utf16Alignment,
        case: SearchCase,
    ) -> Result<Self, Error> {
        if !bytes.len().is_multiple_of(2) {
            return Err(Error::InvalidPattern("UTF-16 requires complete code units"));
        }
        Self::new(
            bytes,
            SearchFold::Utf16 {
                endian,
                alignment,
                case,
            },
        )
    }

    /// Compare already encoded bytes through the same map on both sides.
    pub fn mapped_bytes(bytes: Vec<u8>, map: Arc<[u8; 256]>) -> Result<Self, Error> {
        Self::new(bytes, SearchFold::Map(map))
    }

    /// Search exact bytes and whole-byte wildcards. An optional case map
    /// applies once to each exact pattern byte and to each source byte.
    pub fn byte_units(bytes: &[Option<u8>], map: Option<Arc<[u8; 256]>>) -> Result<Self, Error> {
        let pattern = HexSearchPattern::from_whole_bytes(bytes)?;
        Ok(Self::with_hex(
            &pattern,
            map.map_or(SearchFold::Exact, SearchFold::Map),
        ))
    }

    /// Search a parsed Hex query without case folding.
    pub fn hex(pattern: &HexSearchPattern) -> Self {
        Self::with_hex(pattern, SearchFold::Exact)
    }

    pub(crate) fn instructions(plan: InstructionPatternPlan) -> Result<Self, Error> {
        if plan.parts.is_empty() {
            return Err(Error::InvalidPattern("the instruction pattern is empty"));
        }
        let mut width = 0usize;
        for part in &plan.parts {
            if part.bytes().is_empty() {
                return Err(Error::InvalidPattern(
                    "an instruction pattern has an empty encoding",
                ));
            }
            if part.bytes().len() > plan.mode.max_instruction_len() {
                return Err(Error::InvalidPattern(
                    "instruction search encoding is too long",
                ));
            }
            width = width
                .checked_add(part.bytes().len())
                .ok_or_else(pattern_limit)?;
            if width > MAX_SEARCH_PATTERN_BYTES {
                return Err(pattern_limit());
            }
        }
        Ok(Self::instruction_pattern(
            plan,
            width,
            InstructionParts::Encoded,
        ))
    }

    pub(crate) fn instruction_masks(
        plan: InstructionPatternPlan<CharacterMask>,
        labels: MaskLabels,
    ) -> Result<Self, Error> {
        if plan.parts.is_empty() {
            return Err(Error::InvalidPattern("the instruction pattern is empty"));
        }
        Ok(Self::instruction_pattern(plan, 0, |parts| {
            InstructionParts::Masks(
                parts,
                MaskState {
                    it: None,
                    labels,
                    first_len: 0,
                },
            )
        }))
    }

    fn instruction_pattern<T>(
        plan: InstructionPatternPlan<T>,
        width: usize,
        compile: impl FnOnce(Arc<[T]>) -> InstructionParts,
    ) -> Self {
        Self::with_pattern(
            SearchPattern::Instructions(Box::new(InstructionPattern {
                parts: compile(plan.parts.into()),
                profile: InstructionProfile {
                    mode: plan.mode,
                    hiew_x86: plan.revision.context.hiew_x86,
                    cpu: plan.cpu,
                    arm_revision: plan.arm_revision,
                },
                revision: plan.revision,
                endian: plan.endian,
                spans: checked_instruction_spans(&plan.mappings).into(),
                data: plan.data,
                raw_base: plan.raw_base,
                object: plan.object,
                step: plan.step,
                width,
            })),
            SearchFold::Exact,
        )
        .with_non_overlapping_forward_repeat()
    }

    /// Resume a forward repeat after the entire match. Backward repeat still
    /// starts one byte before the previous match's first byte.
    #[must_use]
    pub fn with_non_overlapping_forward_repeat(mut self) -> Self {
        self.non_overlapping_forward_repeat = true;
        self
    }

    fn mask_state(&self) -> Option<&MaskState> {
        if let SearchPattern::Instructions(pattern) = &self.pattern
            && let InstructionParts::Masks(_, state) = &pattern.parts
        {
            Some(state)
        } else {
            None
        }
    }

    fn repeat_after(&self, hit: FileRange) -> Option<FileOffset> {
        let start = hit.offset.get();
        match self.direction {
            SearchDirection::Forward if self.non_overlapping_forward_repeat => {
                let stride = self
                    .mask_state()
                    .map_or(hit.len, |mask| mask.first_len as u64);
                start.checked_add(stride)
            }
            SearchDirection::Forward => start.checked_add(1),
            SearchDirection::Backward if self.repeats_before_instruction() => {
                (start != 0).then_some(start)
            }
            SearchDirection::Backward => start.checked_sub(1),
        }
        .map(FileOffset::new)
    }

    fn repeats_before_instruction(&self) -> bool {
        self.direction == SearchDirection::Backward
            && matches!(
                &self.pattern,
                SearchPattern::Instructions(pattern) if pattern.step == InstructionSearchStep::Command
            )
    }

    fn with_hex(pattern: &HexSearchPattern, fold: SearchFold) -> Self {
        let pattern = pattern.exact_bytes().map_or_else(
            || SearchPattern::Masked(pattern.clone()),
            SearchPattern::Literal,
        );
        Self::with_pattern(pattern, fold)
    }

    pub(crate) fn different_byte(byte: u8) -> Self {
        Self::with_pattern(SearchPattern::DifferentByte(byte), SearchFold::Exact)
    }

    fn is_different_byte(&self) -> bool {
        matches!(self.pattern, SearchPattern::DifferentByte(_))
    }

    /// Last byte that a complete scan reaches in the direction of the query.
    fn boundary(&self, len: u64) -> Option<FileOffset> {
        let (first, end) = self.scope.as_ref().map_or((0, len), |range| {
            (range.start.get(), range.end.get().min(len))
        });
        (first < end).then(|| {
            FileOffset::new(match self.direction {
                SearchDirection::Forward => end - 1,
                SearchDirection::Backward => first,
            })
        })
    }

    fn is_byte_pattern(&self) -> bool {
        matches!(
            self.pattern,
            SearchPattern::Literal(_) | SearchPattern::Masked(_)
        )
    }

    fn instruction_revision(&self) -> Option<&InstructionSearchRevision> {
        match &self.pattern {
            SearchPattern::Instructions(pattern) => Some(&pattern.revision),
            _ => None,
        }
    }

    fn is_current<S: ByteSource>(
        &self,
        document: &Document<S>,
        context: InstructionSearchContext,
    ) -> bool {
        self.instruction_revision()
            .is_none_or(|revision| revision.matches(document, context))
    }

    fn new(pattern: Vec<u8>, fold: SearchFold) -> Result<Self, Error> {
        if pattern.is_empty() {
            return Err(Error::InvalidPattern("the pattern is empty"));
        }
        if pattern.len() > MAX_SEARCH_PATTERN_BYTES {
            return Err(pattern_limit());
        }
        Ok(Self::with_pattern(SearchPattern::Literal(pattern), fold))
    }

    fn with_pattern(pattern: SearchPattern, fold: SearchFold) -> Self {
        Self {
            pattern,
            fold,
            non_overlapping_forward_repeat: false,
            direction: SearchDirection::Forward,
            scope: None,
            even: false,
        }
    }
}

fn pattern_limit() -> Error {
    Error::LimitExceeded {
        resource: "search pattern bytes",
        limit: MAX_SEARCH_PATTERN_BYTES,
    }
}

/// Result of one bounded search step. Drop a pending search to cancel it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchProgress {
    Pending {
        next: FileOffset,
    },
    Found(FileOffset),
    NotFound,
    /// A completed Other scan that leaves the cursor in place.
    DifferentByteMiss {
        boundary: Option<FileOffset>,
    },
    /// A completed count, which changes neither the cursor nor the repeat.
    Counted(u64),
}

/// A bounded stream of non-mutating matches over one document revision.
///
/// Unlike [`Editor`](crate::Editor) search, this helper never moves the cursor,
/// changes navigation history, or publishes a highlighted match. It is used by
/// file-set adapters that need the shared matcher while keeping each open file's
/// interactive session untouched.
#[derive(Debug)]
pub struct SearchStream {
    request: SearchRequest,
    search: Option<Search>,
    generation: u64,
    width: u64,
    last_match: Option<FileRange>,
}

impl SearchStream {
    /// Start at the first possible match in the requested direction.
    #[must_use]
    pub fn new(request: SearchRequest, document_len: u64, generation: u64) -> Self {
        let width = request.pattern.width() as u64;
        let start = FileOffset::new(match request.direction {
            SearchDirection::Forward => 0,
            SearchDirection::Backward => document_len.saturating_sub(1),
        });
        let search = (document_len != 0).then(|| Search::from_request(&request, start, generation));
        Self {
            request,
            search,
            generation,
            width,
            last_match: None,
        }
    }

    /// Fixed byte width, or zero for variable-width text or instruction masks.
    #[must_use]
    pub const fn match_len(&self) -> u64 {
        self.width
    }

    /// Physical span if the last step returned a match.
    #[must_use]
    pub const fn last_match_range(&self) -> Option<FileRange> {
        self.last_match
    }

    /// Budget the scan and decoder context reads and retain continuation state.
    /// A native match may also read its bounded pattern and character lookahead.
    ///
    /// A found match is returned before the next scan begins. A following call
    /// resumes after that match according to the request's repeat semantics.
    pub fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        budget: usize,
    ) -> Result<SearchProgress, Error> {
        if document.generation() != self.generation {
            return Err(Error::StaleSearch {
                expected: self.generation,
                actual: document.generation(),
            });
        }
        self.last_match = None;
        let Some(search) = &mut self.search else {
            return Ok(SearchProgress::NotFound);
        };
        let progress = search.step(document, budget)?;
        self.last_match = search.match_range();
        if let Some(hit) = self.last_match {
            search.retain_mask_state(&mut self.request);
            self.search = self.request.repeat_after(hit).and_then(|next| {
                (next.get() < document.len()).then(|| {
                    let mut search = Search::from_request(&self.request, next, self.generation);
                    if self.request.repeats_before_instruction()
                        && let SearchMatcher::Instructions(matcher) = &mut search.matcher
                    {
                        matcher.exclude_start = true;
                    }
                    search
                })
            });
        } else if !matches!(progress, SearchProgress::Pending { .. }) {
            self.search = None;
        }
        Ok(progress)
    }
}

/// Incremental search against one document generation.
///
/// Matchers retain partial progress across chunks in either direction.
/// Literal queries use KMP. Masked and instruction queries bound both
/// reads and state updates per step.
#[derive(Debug)]
pub struct Search {
    matcher: SearchMatcher,
    width: u64,
    fold: SearchFold,
    /// UTF-16 without case at odd offsets, next to even ones in `matcher`.
    /// Both consume the same bytes, so the nearest match of the two wins.
    second: Option<(SearchFold, SearchMatcher)>,
    /// Count the matches of a byte pattern in one pass instead of stopping at
    /// the first one. The next match starts after the last byte of this one.
    count: Option<u64>,
    direction: SearchDirection,
    scope: Option<Range<FileOffset>>,
    even: bool,
    start: FileOffset,
    /// Last position reported to the caller, or `start` before the first step.
    reached: FileOffset,
    next: Option<u64>,
    pending_native_hit: Option<u64>,
    native_seek: crate::encoding::DecoderSeek,
    generation: u64,
    result: Option<SearchProgress>,
}

#[derive(Debug)]
enum SearchMatcher {
    Literal {
        pattern: Vec<u8>,
        prefixes: Vec<usize>,
        matched: usize,
    },
    Masked(MaskedMatcher),
    DifferentByte(u8),
    Instructions(Box<InstructionMatcher>),
    Stateful(Box<stateful::Matcher>),
}

impl SearchMatcher {
    fn literal(mut pattern: Vec<u8>, fold: &SearchFold, backward: bool) -> Self {
        fold.apply(&mut pattern, fold.pattern_start(), None);
        if backward {
            pattern.reverse();
        }
        let prefixes = prefix_table(&pattern);
        Self::Literal {
            pattern,
            prefixes,
            matched: 0,
        }
    }

    fn advance(&mut self, byte: u8) -> bool {
        match self {
            Self::Literal {
                pattern,
                prefixes,
                matched,
            } => {
                *matched = prefix_match(pattern, prefixes, *matched, byte);
                if *matched == pattern.len() {
                    *matched = prefixes[*matched - 1];
                    return true;
                }
                false
            }
            Self::Masked(matcher) => matcher.advance(byte),
            Self::DifferentByte(origin) => byte != *origin,
            Self::Instructions(_) | Self::Stateful(_) => false,
        }
    }

    /// The next match cannot use the bytes before the next one.
    fn restart(&mut self) {
        match self {
            Self::Literal { matched, .. } => *matched = 0,
            Self::Masked(matcher) => matcher.restart(),
            Self::DifferentByte(_) | Self::Instructions(_) | Self::Stateful(_) => {}
        }
    }

    /// Bytes at the end of the scanned part that can begin a match.
    fn matched(&self) -> u64 {
        match self {
            Self::Literal { matched, .. } => *matched as u64,
            _ => 0,
        }
    }
}

#[derive(Debug)]
struct InstructionMatcher {
    pattern: InstructionPattern,
    standalone_elf: Option<Box<Analysis>>,
    /// The relocations of an object file for the rows that a mask sees.
    object: Option<Box<Analysis>>,
    exclude_start: bool,
    position: Option<InstructionPosition>,
    hit_len: u64,
    buffer: InstructionBuffer,
}

#[derive(Debug)]
struct InstructionPosition {
    candidate: u64,
    phase: InstructionPhase,
}

#[derive(Clone, Copy, Debug)]
enum InstructionPhase {
    Match { part: usize, offset: u64 },
    Advance { offset: u64 },
}

#[derive(Debug)]
struct InstructionBuffer {
    bytes: [u8; IT_LOOK_BEHIND + MAX_INSTRUCTION_BYTES],
    filled: usize,
}

impl Default for InstructionBuffer {
    fn default() -> Self {
        Self {
            bytes: [0; IT_LOOK_BEHIND + MAX_INSTRUCTION_BYTES],
            filled: 0,
        }
    }
}

struct InstructionRead<'a, S: ByteSource> {
    document: &'a mut Document<S>,
    object: Option<&'a mut Analysis>,
    buffer: &'a mut InstructionBuffer,
    remaining: usize,
}

impl<S: ByteSource> InstructionRead<'_, S> {
    /// Resume the current instruction read without consuming extra bytes or
    /// discarding bytes collected before the previous step yielded.
    fn read(&mut self, offset: u64, len: usize) -> Result<Option<&[u8]>, Error> {
        let filled = self.buffer.filled;
        let count = (len - filled).min(self.remaining);
        if count != 0 {
            let end = filled + count;
            let start = FileOffset::new(offset + filled as u64);
            if self
                .document
                .read_at(start, &mut self.buffer.bytes[filled..end])?
                != count
            {
                return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
            }
            self.remaining -= count;
            self.buffer.filled = end;
        }
        if self.buffer.filled == len {
            self.buffer.filled = 0;
            Ok(Some(&self.buffer.bytes[..len]))
        } else {
            Ok(None)
        }
    }
}

/// An IT block has up to 16 bytes after its IT instruction. The bytes in front
/// of that tell whether it is an instruction or the end of a longer one.
const IT_LOOK_BEHIND: usize = 18 + 14;

fn halfword(bytes: &[u8], at: usize, endian: Endian) -> u16 {
    let bytes = [bytes[at], bytes[at + 1]];
    match endian {
        Endian::Big => u16::from_be_bytes(bytes),
        Endian::Little => u16::from_le_bytes(bytes),
    }
}

/// Whether the halfword after `behind` starts a Thumb instruction. `bounded`
/// says that the code starts with `behind`.
///
/// The second halfword of a 32-bit instruction can look like the start of
/// one, but the first one always does. So a halfword starts an instruction if
/// an even number of such halfwords stands directly in front of it.
fn starts_thumb_instruction(behind: &[u8], bounded: bool, endian: Endian) -> Option<bool> {
    let count = behind.len() / 2;
    let long = (0..count)
        .rev()
        .take_while(|index| halfword(behind, index * 2, endian) >= 0xe800)
        .count();
    (bounded || long < count).then_some(long.is_multiple_of(2))
}

/// Whether the halfword at `before` in `window` is the second one of a 32-bit
/// instruction. `address` is its address. A word of data before the code can
/// look like the start of an instruction, so the whole one has to decode.
fn ends_thumb_instruction(
    window: &[u8],
    before: usize,
    bounded: bool,
    place: CodePlace,
    endian: Endian,
    revision: Option<ArmRevision>,
) -> bool {
    starts_thumb_instruction(&window[..before], bounded, endian) == Some(false)
        && place.address.get().checked_sub(2).is_some_and(|start| {
            let decoded = decode_thumb_with_it(
                &window[before - 2..],
                place.at(VirtualAddress::new(start)),
                endian,
                revision,
                None,
                &mut None,
            );
            decoded.status == DecodeStatus::Decoded && decoded.length == 4
        })
}

/// The IT state after `behind`, whose last byte precedes a Thumb instruction
/// at `place`.
fn it_state_after(
    behind: &[u8],
    bounded: bool,
    place: CodePlace,
    endian: Endian,
    revision: Option<ArmRevision>,
) -> Option<ThumbItState> {
    let first = behind.len().saturating_sub(18);
    for start in (first..behind.len()).step_by(2).rev() {
        let word = halfword(behind, start, endian);
        if word & 0xff00 != 0xbf00
            || word & 0xf == 0
            || starts_thumb_instruction(&behind[..start], bounded, endian) != Some(true)
        {
            continue;
        }
        let mut state = ThumbItState::default();
        let mut at = start;
        while at < behind.len() {
            let mut next = Some(state);
            let base = place.address.get();
            let base = base.checked_sub((behind.len() - at) as u64)?;
            let bytes = &behind[at..];
            let decoded = decode_thumb_with_it(
                bytes,
                place.at(VirtualAddress::new(base)),
                endian,
                revision,
                None,
                &mut next,
            );
            // Decode ends the block at a row that it cannot decode.
            state = next?;
            at += decoded.length.max(2);
        }
        return (at == behind.len()).then_some(state);
    }
    None
}

enum PartMatch {
    Pending,
    Miss,
    Hit(usize),
}

impl InstructionPattern {
    fn span_index(&self, offset: u64) -> usize {
        self.spans.partition_point(|span| span.file.start <= offset)
    }

    fn address_at(&self, offset: u64) -> Option<VirtualAddress> {
        if self.data.containing(FileOffset::new(offset)).is_some() {
            return None;
        }
        if let Some(base) = self.raw_base {
            return base.get().checked_add(offset).map(VirtualAddress::new);
        }
        let span = &self.spans[self.span_index(offset).checked_sub(1)?];
        span.file
            .contains(&offset)
            .then(|| VirtualAddress::new(span.address.get() + (offset - span.file.start)))
    }

    /// How far `address`, the one of the byte at `offset`, is from the start
    /// of an aligned instruction.
    fn misalignment(&self, offset: u64, address: VirtualAddress) -> u64 {
        address.get().wrapping_sub(self.origin(offset)) % self.profile.mode.alignment() as u64
    }

    /// The address from which the alignment of the code at `offset` counts.
    fn origin(&self, offset: u64) -> u64 {
        match self.raw_base {
            Some(_) => 0,
            None => self
                .span_index(offset)
                .checked_sub(1)
                .map_or(0, |index| self.spans[index].origin),
        }
    }

    /// Return the prefix with a unique, consecutive mapping in both address
    /// domains. Checking endpoints alone can miss an interior gap or alias.
    fn contiguous_len(&self, offset: u64, address: VirtualAddress, limit: usize) -> usize {
        if self.raw_base.is_some() {
            return (u64::MAX - address.get())
                .saturating_add(1)
                .min(limit as u64) as usize;
        }
        for index in 1..limit {
            let actual = offset
                .checked_add(index as u64)
                .and_then(|next| self.address_at(next))
                .map(VirtualAddress::get);
            if actual.is_none() || actual != address.get().checked_add(index as u64) {
                return index;
            }
        }
        limit
    }

    fn decode_row(&self, bytes: &[u8], place: CodePlace) -> Option<DecodedInstruction> {
        let mut instruction = decode_in_profile(bytes, place, self.profile, self.endian)?;
        if matches!(self.parts, InstructionParts::Masks(..))
            && self.profile.mode.is_x86()
            && self.endian == Endian::Little
        {
            instruction.group_x86_padding(bytes);
        }
        Some(instruction)
    }

    fn match_part<S: ByteSource>(
        &mut self,
        reader: &mut InstructionRead<'_, S>,
        candidate: u64,
        offset: u64,
        end: u64,
        part: usize,
        backward: bool,
    ) -> Result<PartMatch, Error> {
        let Some(start_address) = self.address_at(candidate) else {
            return Ok(PartMatch::Miss);
        };
        if self.step == InstructionSearchStep::Command
            && self.misalignment(candidate, start_address) != 0
        {
            return Ok(PartMatch::Miss);
        }
        let Some(address) = start_address
            .get()
            .checked_add(offset - candidate)
            .map(VirtualAddress::new)
        else {
            return Ok(PartMatch::Miss);
        };
        if offset >= end || (offset != candidate && self.address_at(offset) != Some(address)) {
            return Ok(PartMatch::Miss);
        }
        let place = CodePlace::new(address, self.origin(offset));
        // Never decode through a scope edge, data region, gap, or alias. A
        // mask can consume fewer bytes than the available instruction window.
        let width = match &self.parts {
            InstructionParts::Encoded(parts) => {
                let width = parts[part].bytes().len();
                if width as u64 > end - offset
                    || self.contiguous_len(offset, address, width) != width
                {
                    return Ok(PartMatch::Miss);
                }
                width
            }
            InstructionParts::Masks(..) => {
                let limit = (end - offset).min(self.profile.mode.max_instruction_len() as u64);
                self.contiguous_len(offset, address, limit as usize)
            }
        };
        let thumb = self.thumb_mask_state().is_some();
        let known = self
            .thumb_mask_state()
            .and_then(|state| state.it)
            .filter(|(at, _)| *at == offset)
            .map(|(_, state)| state);
        // Backward steps have the width of a halfword, which can be the second
        // one of an instruction.
        let halves = backward
            && part == 0
            && self.profile.mode == DecodeMode::Thumb
            && self.step == InstructionSearchStep::Command;
        let (before, bounded) = if halves || thumb && known.is_none() {
            self.look_behind(offset, place)
        } else {
            (0, true)
        };
        let Some(window) = reader.read(offset - before as u64, before + width)? else {
            return Ok(PartMatch::Pending);
        };
        let (behind, actual) = window.split_at(before);
        if let InstructionParts::Encoded(parts) = &self.parts
            && !parts[part].matches(place, actual)
        {
            return Ok(PartMatch::Miss);
        }
        let (endian, revision) = (self.endian, self.profile.arm_revision);
        if halves && ends_thumb_instruction(window, before, bounded, place, endian, revision) {
            return Ok(PartMatch::Miss);
        }
        let decoded = if thumb {
            let known = known.unwrap_or_else(|| {
                it_state_after(behind, bounded, place, endian, revision).unwrap_or_default()
            });
            let mut state = Some(known);
            let decoded = decode_thumb_with_it(actual, place, endian, revision, None, &mut state);
            if let InstructionParts::Masks(_, mask) = &mut self.parts {
                mask.it = state.map(|state| (offset + decoded.length as u64, state));
            }
            Some(decoded)
        } else {
            self.decode_row(actual, place)
        };
        let Some(mut decoded) = decoded else {
            return Ok(PartMatch::Miss);
        };
        if decoded.status != DecodeStatus::Decoded || !(1..=width).contains(&decoded.length) {
            return Ok(PartMatch::Miss);
        }
        let matches = match &mut self.parts {
            InstructionParts::Encoded(_) => decoded.length == width,
            InstructionParts::Masks(parts, state) => {
                if part == 0 {
                    state.first_len = decoded.length;
                }
                let mut link = None;
                let mut mapped = self.raw_base.is_none();
                if let Some(analysis) = reader.object.as_deref_mut() {
                    let at = (FileOffset::new(offset), address);
                    link = analysis.link_row(reader.document, &mut decoded, at)?;
                    mapped &= !matches!(link, Some(ObjectLink::Unknown));
                    mapped &= !analysis.shows_object_file();
                }
                let external = match &link {
                    Some(ObjectLink::External(name)) => Some(name.as_str()),
                    _ => None,
                };
                let mut text = decoded.mask_text(self.profile.mode, mapped, external);
                if self.profile.mode.is_x86()
                    && decoded.direct_branch.is_some()
                    && decoded.x86_branch16.is_none()
                {
                    state.labels.append(
                        text.to_mut(),
                        &decoded,
                        self.raw_base,
                        reader.document.len(),
                        link.as_ref(),
                    );
                }
                parts[part].matches(&text)
            }
        };
        Ok(if matches {
            PartMatch::Hit(decoded.length)
        } else {
            PartMatch::Miss
        })
    }

    fn thumb_mask_state(&self) -> Option<&MaskState> {
        match &self.parts {
            InstructionParts::Masks(_, state) if self.profile.mode == DecodeMode::Thumb => {
                Some(state)
            }
            _ => None,
        }
    }

    /// The bytes of Thumb code directly before `offset`, up to a limit, and
    /// whether the code starts there.
    fn look_behind(&self, offset: u64, place: CodePlace) -> (usize, bool) {
        if !place.is_aligned(2) {
            return (0, true);
        }
        let address = place.address;
        let mut before = 0;
        while before < IT_LOOK_BEHIND {
            let next = before + 2;
            let contiguous = (before + 1..=next).all(|back| {
                let back = back as u64;
                let Some(at) = offset.checked_sub(back) else {
                    return false;
                };
                self.data.containing(FileOffset::new(at)).is_none()
                    && self.address_at(at).map(VirtualAddress::get)
                        == address.get().checked_sub(back)
            });
            if !contiguous {
                return (before, true);
            }
            before = next;
        }
        (before, false)
    }

    fn forward_step<S: ByteSource>(
        &self,
        reader: &mut InstructionRead<'_, S>,
        offset: u64,
        end: u64,
    ) -> Result<Option<u64>, Error> {
        if let Some(data) = self.data.containing(FileOffset::new(offset)) {
            return Ok(Some(data.offset.get().saturating_add(data.len).min(end)));
        }
        let Some(address) = self.address_at(offset) else {
            let next = self
                .spans
                .get(self.span_index(offset))
                .map_or(end, |span| span.file.start.min(end));
            return Ok(Some(next));
        };
        if self.step == InstructionSearchStep::Byte {
            return Ok(Some(offset.saturating_add(1).min(end)));
        }
        let limit = end
            .saturating_sub(offset)
            .min(self.profile.mode.max_instruction_len() as u64) as usize;
        let count = self.contiguous_len(offset, address, limit);
        if count == 0 {
            return Ok(Some(end));
        }
        let alignment = self.profile.mode.alignment() as u64;
        let misalignment = self.misalignment(offset, address);
        if misalignment != 0 {
            return Ok(Some(offset + (alignment - misalignment).min(count as u64)));
        }
        let Some(bytes) = reader.read(offset, count)? else {
            return Ok(None);
        };
        let length = self
            .decode_row(bytes, CodePlace::new(address, self.origin(offset)))
            .map_or(self.profile.mode.alignment(), |instruction| {
                instruction.length
            })
            .max(1);
        Ok(Some(offset + length.min(bytes.len()) as u64))
    }

    fn advance_phase(&self, candidate: u64, forward: bool, first: u64) -> InstructionPhase {
        let offset = if !forward
            && self.step == InstructionSearchStep::Command
            && self.profile.mode.is_x86()
        {
            // Reverse x86 decoding uses the Code viewport's bounded forward
            // look-behind. Each decoded row has its own resumable read.
            candidate
                .saturating_sub((self.profile.mode.max_instruction_len() * 2) as u64)
                .max(first)
        } else {
            candidate
        };
        InstructionPhase::Advance { offset }
    }

    fn backward_distance(&self, offset: u64) -> u64 {
        if self.step == InstructionSearchStep::Byte {
            return 1;
        }
        let alignment = self.profile.mode.alignment() as u64;
        self.address_at(offset).map_or(1, |address| {
            let misalignment = self.misalignment(offset, address);
            if misalignment == 0 {
                alignment
            } else {
                misalignment
            }
        })
    }

    /// Return the left edge of an interval without a searchable start.
    fn previous_search_boundary(&self, offset: u64) -> u64 {
        if let Some(data) = self.data.containing(FileOffset::new(offset)) {
            return data.offset.get();
        }
        if let Some(base) = self.raw_base {
            return offset.min((u64::MAX - base.get()).saturating_add(1));
        }
        self.span_index(offset)
            .checked_sub(1)
            .map_or(0, |index| offset.min(self.spans[index].file.end))
    }
}

impl InstructionMatcher {
    fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        budget: usize,
        direction: SearchDirection,
        start: FileOffset,
        scope: Range<u64>,
    ) -> Result<SearchProgress, Error> {
        let forward = direction == SearchDirection::Forward;
        let Range { start: first, end } = scope;
        let pattern = &mut self.pattern;
        let position = self.position.get_or_insert_with(|| {
            let candidate = if forward {
                start.get().clamp(first, end)
            } else {
                start.get().min(end)
            };
            let phase = if self.exclude_start && start.get() <= end {
                pattern.advance_phase(candidate, forward, first)
            } else {
                InstructionPhase::Match {
                    part: 0,
                    offset: candidate,
                }
            };
            InstructionPosition { candidate, phase }
        });
        let budget = budget.min(MAX_READ_BYTES);
        if let Some(interpretation) = pattern.object
            && matches!(pattern.parts, InstructionParts::Masks(..))
            && self.object.is_none()
        {
            let mut analysis = Box::<Analysis>::default();
            analysis.interpretation = interpretation;
            analysis.refresh(document);
            self.object = Some(analysis);
        }
        let mut reader = InstructionRead {
            document,
            object: self.object.as_deref_mut(),
            buffer: &mut self.buffer,
            remaining: budget,
        };
        // A work unit is one checked pattern part, one decoder step, or a
        // checked jump over an interval that cannot contain a match.
        for _ in 0..budget {
            let candidate = position.candidate;
            let fits = candidate
                .checked_add(pattern.width.max(pattern.parts.len()) as u64)
                .is_some_and(|stop| stop <= end);
            if candidate < first || (forward && !fits) {
                return Ok(SearchProgress::NotFound);
            }
            match position.phase {
                InstructionPhase::Match { part, offset } => {
                    if !fits {
                        position.phase = pattern.advance_phase(candidate, forward, first);
                        continue;
                    }
                    match pattern.match_part(&mut reader, candidate, offset, end, part, !forward)? {
                        PartMatch::Hit(len) => {
                            // match_part bounded the complete instruction by end.
                            let next = offset + len as u64;
                            if part + 1 == pattern.parts.len() {
                                self.hit_len = next - candidate;
                                return Ok(SearchProgress::Found(FileOffset::new(candidate)));
                            }
                            position.phase = InstructionPhase::Match {
                                part: part + 1,
                                offset: next,
                            };
                        }
                        PartMatch::Miss => {
                            position.phase = pattern.advance_phase(candidate, forward, first)
                        }
                        PartMatch::Pending => break,
                    }
                }
                InstructionPhase::Advance { offset } => {
                    if !forward {
                        let boundary = pattern.previous_search_boundary(candidate);
                        if boundary < candidate {
                            if boundary <= first {
                                return Ok(SearchProgress::NotFound);
                            }
                            position.candidate = boundary;
                            position.phase = pattern.advance_phase(boundary, false, first);
                            continue;
                        }
                    }
                    let next = if forward {
                        let Some(next) = pattern.forward_step(&mut reader, candidate, end)? else {
                            break;
                        };
                        next
                    } else if candidate == first {
                        return Ok(SearchProgress::NotFound);
                    } else if pattern.step == InstructionSearchStep::Byte
                        || !pattern.profile.mode.is_x86()
                    {
                        candidate
                            .saturating_sub(pattern.backward_distance(candidate))
                            .max(first)
                    } else {
                        let Some(decoded_next) =
                            pattern.forward_step(&mut reader, offset, candidate)?
                        else {
                            break;
                        };
                        if offset < decoded_next && decoded_next < candidate {
                            position.phase = InstructionPhase::Advance {
                                offset: decoded_next,
                            };
                            continue;
                        }
                        offset
                    };
                    if next == candidate {
                        return Ok(SearchProgress::NotFound);
                    }
                    position.candidate = next;
                    position.phase = InstructionPhase::Match {
                        part: 0,
                        offset: next,
                    };
                }
            }
        }
        Ok(SearchProgress::Pending {
            next: FileOffset::new(position.candidate),
        })
    }
}

impl Search {
    pub fn new(pattern: Vec<u8>, start: FileOffset, generation: u64) -> Result<Self, Error> {
        Ok(Self::from_request(
            &SearchRequest::bytes(pattern)?,
            start,
            generation,
        ))
    }

    /// Search from an inclusive candidate start offset in the requested direction.
    #[must_use]
    pub fn from_request(request: &SearchRequest, start: FileOffset, generation: u64) -> Self {
        let backward = request.direction == SearchDirection::Backward;
        let (fold, second) = request.fold.split();
        let second = second.and_then(|fold| {
            let SearchPattern::Literal(pattern) = &request.pattern else {
                return None;
            };
            let matcher = SearchMatcher::literal(pattern.clone(), &fold, backward);
            Some((fold, matcher))
        });
        let matcher = match &request.pattern {
            SearchPattern::Literal(pattern) => {
                SearchMatcher::literal(pattern.clone(), &fold, backward)
            }
            SearchPattern::Masked(pattern) => {
                SearchMatcher::Masked(MaskedMatcher::new(pattern, backward, |mut byte| {
                    request.fold.apply(std::slice::from_mut(&mut byte), 0, None);
                    byte
                }))
            }
            SearchPattern::DifferentByte(byte) => SearchMatcher::DifferentByte(*byte),
            SearchPattern::Instructions(pattern) => {
                SearchMatcher::Instructions(Box::new(InstructionMatcher {
                    pattern: InstructionPattern::clone(pattern),
                    standalone_elf: None,
                    object: None,
                    exclude_start: false,
                    position: None,
                    hit_len: 0,
                    buffer: InstructionBuffer::default(),
                }))
            }
            SearchPattern::Stateful(pattern) => SearchMatcher::Stateful(Box::new(
                stateful::Matcher::new(pattern.clone(), request.direction, start, request.even),
            )),
        };
        Self {
            matcher,
            width: request.pattern.width() as u64,
            fold,
            second,
            count: None,
            direction: request.direction,
            scope: request.scope.clone(),
            even: request.even,
            start,
            reached: start,
            next: None,
            pending_native_hit: None,
            native_seek: Default::default(),
            generation,
            result: None,
        }
    }

    pub fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        budget: usize,
    ) -> Result<SearchProgress, Error> {
        if document.generation() == u64::MAX {
            return Err(Error::GenerationExhausted);
        }
        if document.generation() != self.generation {
            return Err(Error::StaleSearch {
                expected: self.generation,
                actual: document.generation(),
            });
        }
        if let SearchMatcher::Instructions(matcher) = &self.matcher {
            check_search_revision(&matcher.pattern.revision.document, document)?;
        }
        if let Some(result) = self.result {
            return Ok(result);
        }

        let (first, end) = self.scope.as_ref().map_or((0, document.len()), |scope| {
            (scope.start.get(), scope.end.get())
        });
        if first > end {
            return Err(Error::InvalidPattern("search scope is reversed"));
        }
        for offset in [end, self.start.get()] {
            if offset > document.len() {
                return Err(Error::OutOfBounds {
                    offset,
                    length: 0,
                    document_len: document.len(),
                });
            }
        }

        if let SearchMatcher::Stateful(matcher) = &mut self.matcher {
            let progress = matcher.step(document, budget, first..end)?;
            return Ok(match progress {
                SearchProgress::Pending { .. } => progress,
                _ => self.finish(progress),
            });
        }

        if let SearchMatcher::Instructions(matcher) = &mut self.matcher {
            let budget = if matches!(
                matcher.pattern.data,
                InstructionSearchData::ElfMappingsPending
            ) {
                // Standalone Search does not have the Editor's cached analysis.
                let analysis = matcher.standalone_elf.get_or_insert_with(|| {
                    let mut analysis = Box::<Analysis>::default();
                    analysis.refresh(document);
                    analysis
                });
                let Some((data, remaining)) = InstructionSearchData::prepare_elf(
                    analysis,
                    document,
                    matcher.pattern.profile.mode,
                    budget,
                )?
                else {
                    return Ok(SearchProgress::Pending { next: self.start });
                };
                matcher.pattern.data = data;
                matcher.standalone_elf = None;
                remaining
            } else {
                budget
            };
            let progress =
                matcher.step(document, budget, self.direction, self.start, first..end)?;
            if progress == SearchProgress::NotFound
                && matches!(
                    matcher.pattern.data,
                    InstructionSearchData::Checked {
                        incomplete: true,
                        ..
                    }
                )
            {
                return Err(Error::Analysis(
                    "Incomplete instruction boundaries; use Hex search to find exact bytes".into(),
                ));
            }
            return Ok(match progress {
                SearchProgress::Pending { .. } => progress,
                _ => self.finish(progress),
            });
        }

        if let Some(hit) = self.pending_native_hit {
            let boundary = if self.direction == SearchDirection::Forward {
                end
            } else {
                first
            };
            return self.validate_native_candidate(document, hit, boundary, budget);
        }

        let width = self.width;
        let forward = self.direction == SearchDirection::Forward;
        // Backward scanning consumes bytes in reverse order, starting after
        // the rightmost candidate's final byte. A hit's offset is still its
        // first byte, regardless of traversal direction.
        let mut next = self.next.unwrap_or(if forward {
            self.start.get().clamp(first, end)
        } else if self.start.get() < first {
            first
        } else {
            self.start.get().saturating_add(width).min(end)
        });
        let boundary = if forward { end } else { first };
        let remaining = next.abs_diff(boundary);
        let (needed, read_limit) = match &self.matcher {
            SearchMatcher::Literal { .. } => {
                let second = self
                    .second
                    .as_ref()
                    .map_or(0, |(_, second)| second.matched());
                (width - self.matcher.matched().max(second), MAX_READ_BYTES)
            }
            SearchMatcher::DifferentByte(_) => (1, MAX_READ_BYTES),
            SearchMatcher::Masked(matcher) => (
                if self.next.is_none() { width } else { 1 },
                matcher.byte_budget(),
            ),
            SearchMatcher::Instructions(_) | SearchMatcher::Stateful(_) => unreachable!(),
        };
        if remaining < needed {
            return Ok(self.finish(SearchProgress::NotFound));
        }

        let count = remaining.min(budget.min(read_limit) as u64) as usize;
        if count == 0 {
            return Ok(SearchProgress::Pending {
                next: FileOffset::new(next),
            });
        }
        let mut buffer = vec![0; count];
        let read_start = if forward { next } else { next - count as u64 };
        // Read before advancing any search state, so an I/O failure is retryable.
        document.read_at(FileOffset::new(read_start), &mut buffer)?;
        let mut outside_high = |fold: &SearchFold, buffer: &[u8]| {
            fold.outside_high(buffer, read_start, first, end)
                .map(|offset| {
                    let mut high = [0];
                    document.read_at(FileOffset::new(offset), &mut high)?;
                    Ok::<_, Error>(high[0])
                })
                .transpose()
        };
        let outside = outside_high(&self.fold, &buffer)?;
        let mut second_buffer = match &self.second {
            Some((fold, _)) => {
                let outside = outside_high(fold, &buffer)?;
                let mut bytes = buffer.clone();
                fold.apply(&mut bytes, read_start, outside);
                bytes
            }
            None => Vec::new(),
        };
        if matches!(
            self.fold,
            SearchFold::Utf32 {
                case: SearchCase::AsciiInsensitive,
                ..
            }
        ) {
            // At most six context bytes complete the boundary words. Only the
            // requested bytes advance the matcher; scope boundaries remain strict.
            let context_start = (read_start - read_start % 4).max(first);
            let read_end = read_start + count as u64;
            let context_end = read_end.saturating_add((4 - read_end % 4) % 4).min(end);
            let before = (read_start - context_start) as usize;
            let mut context = vec![0; (context_end - context_start) as usize];
            context[before..before + count].copy_from_slice(&buffer);
            if before != 0 {
                document.read_at(FileOffset::new(context_start), &mut context[..before])?;
            }
            if context_end > read_end {
                document.read_at(FileOffset::new(read_end), &mut context[before + count..])?;
            }
            self.fold.apply(&mut context, context_start, None);
            buffer.copy_from_slice(&context[before..before + count]);
        } else {
            self.fold.apply(&mut buffer, read_start, outside);
        }
        if !forward {
            buffer.reverse();
            second_buffer.reverse();
        }
        for (index, byte) in buffer.into_iter().enumerate() {
            next = if forward { next + 1 } else { next - 1 };
            let matched = self.matcher.advance(byte);
            let second = self.second.as_mut().is_some_and(|(fold, matcher)| {
                matcher.advance(second_buffer[index])
                    && fold.accepts(if forward { next - width } else { next }, self.even)
            });
            if matched || second {
                let hit = if forward { next - width } else { next };
                if second || self.fold.accepts(hit, self.even) {
                    if matches!(self.fold, SearchFold::NativeBoundary(_)) {
                        // Retain the candidate and matcher position before the
                        // context read. An I/O retry must validate this same hit,
                        // not feed already matched bytes through KMP again.
                        self.next = Some(next);
                        self.pending_native_hit = Some(hit);
                        return self.validate_native_candidate(
                            document,
                            hit,
                            boundary,
                            budget.saturating_sub(count),
                        );
                    }
                    if self.count_match() {
                        continue;
                    }
                    return Ok(self.finish(SearchProgress::Found(FileOffset::new(hit))));
                }
            }
        }

        self.next = Some(next);
        if next == boundary {
            Ok(self.finish(SearchProgress::NotFound))
        } else {
            Ok(SearchProgress::Pending {
                next: FileOffset::new(next),
            })
        }
    }

    /// Whether this scan counts. A counted match ends at the current byte.
    fn count_match(&mut self) -> bool {
        let Some(total) = &mut self.count else {
            return false;
        };
        *total += 1;
        self.matcher.restart();
        if let Some((_, matcher)) = &mut self.second {
            matcher.restart();
        }
        true
    }

    fn validate_native_candidate<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        hit: u64,
        boundary: u64,
        budget: usize,
    ) -> Result<SearchProgress, Error> {
        let SearchFold::NativeBoundary(id) = self.fold else {
            unreachable!("only native boundary searches retain a candidate")
        };
        let Some(decoder) = self.native_seek.step(document, id, hit, budget)? else {
            return Ok(SearchProgress::Pending {
                next: FileOffset::new(hit),
            });
        };
        let valid = encoded::valid_boundaries(document, decoder, hit, self.width)?;
        self.pending_native_hit = None;
        if valid && !self.count_match() {
            return Ok(self.finish(SearchProgress::Found(FileOffset::new(hit))));
        }
        let next = self
            .next
            .expect("a pending native candidate retains its position");
        // Yield after one rejected candidate to bound adversarial validation
        // work independently of the number of byte matches in a source chunk.
        Ok(if next == boundary {
            self.finish(SearchProgress::NotFound)
        } else {
            SearchProgress::Pending {
                next: FileOffset::new(next),
            }
        })
    }

    fn decoder_index_position(&self) -> Option<crate::encoding::DecoderIndexPosition> {
        if let SearchMatcher::Stateful(matcher) = &self.matcher {
            return matcher.decoder_index_position();
        }
        self.native_seek.position(self.pending_native_hit?)
    }

    /// Physical span of the completed match, including any interior state transitions.
    #[must_use]
    pub fn match_range(&self) -> Option<FileRange> {
        let SearchProgress::Found(offset) = self.result? else {
            return None;
        };
        let len = match &self.matcher {
            SearchMatcher::Stateful(matcher) => return matcher.hit(),
            SearchMatcher::Instructions(matcher) => matcher.hit_len,
            _ => self.width,
        };
        Some(FileRange { offset, len })
    }

    // A canceled repeat must not change the previous hit's stride or labels.
    fn retain_mask_state(&self, request: &mut SearchRequest) {
        if let SearchMatcher::Instructions(matcher) = &self.matcher
            && let InstructionParts::Masks(_, state) = &matcher.pattern.parts
            && let SearchPattern::Instructions(pattern) = &mut request.pattern
            && let InstructionParts::Masks(_, saved) = &mut pattern.parts
        {
            saved.clone_from(state);
            saved.it = None;
        }
    }

    fn finish(&mut self, result: SearchProgress) -> SearchProgress {
        self.result = Some(result);
        result
    }
}

fn prefix_table<T: Copy + Eq>(pattern: &[T]) -> Vec<usize> {
    let mut prefixes = vec![0; pattern.len()];
    let mut matched = 0;
    for index in 1..pattern.len() {
        matched = prefix_match(pattern, &prefixes, matched, pattern[index]);
        prefixes[index] = matched;
    }
    prefixes
}

fn prefix_match<T: Copy + Eq>(
    pattern: &[T],
    prefixes: &[usize],
    mut matched: usize,
    unit: T,
) -> usize {
    while matched != 0 && unit != pattern[matched] {
        matched = prefixes[matched - 1];
    }
    matched + usize::from(unit == pattern[matched])
}

fn check_search_revision<S: ByteSource>(
    revision: &DocumentRevision,
    document: &Document<S>,
) -> Result<(), Error> {
    let generation = document.generation();
    if revision.generation() != generation {
        return Err(Error::StaleSearch {
            expected: revision.generation(),
            actual: generation,
        });
    }
    if !revision.matches(document) {
        return Err(Error::Analysis(
            "document was replaced during search".into(),
        ));
    }
    Ok(())
}

/// A count of all matches in the area of a request. It is separate from the
/// search for the next one, so that repeat and the last hit stay as they are.
#[derive(Debug)]
struct CountScan {
    scan: CountedMatches,
    instruction_revision: Option<InstructionSearchRevision>,
    reached: FileOffset,
}

#[derive(Debug)]
enum CountedMatches {
    Bytes(Box<Search>),
    /// Instructions and stateful text have a width of their own for each
    /// match. They read little before a match, so a new scan after each one
    /// does not read the same bytes over and over.
    Stream {
        stream: Box<SearchStream>,
        total: u64,
    },
}

impl CountScan {
    fn new(mut request: SearchRequest, document_len: u64, generation: u64) -> Self {
        request.direction = SearchDirection::Forward;
        let request = request.with_non_overlapping_forward_repeat();
        let instruction_revision = request.instruction_revision().cloned();
        let reached = request
            .scope
            .as_ref()
            .map_or(FileOffset::new(0), |scope| scope.start);
        let scan = if request.is_byte_pattern() {
            let mut search = Search::from_request(&request, FileOffset::new(0), generation);
            search.count = Some(0);
            CountedMatches::Bytes(Box::new(search))
        } else {
            CountedMatches::Stream {
                stream: Box::new(SearchStream::new(request, document_len, generation)),
                total: 0,
            }
        };
        Self {
            scan,
            instruction_revision,
            reached,
        }
    }

    fn total(&self) -> u64 {
        match &self.scan {
            CountedMatches::Bytes(search) => search.count.unwrap_or_default(),
            CountedMatches::Stream { total, .. } => *total,
        }
    }

    fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        budget: usize,
    ) -> Result<SearchProgress, Error> {
        /// A bound for one step over rows that all match.
        const MATCHES: usize = 1024;

        let progress = match &mut self.scan {
            CountedMatches::Bytes(search) => search.step(document, budget)?,
            CountedMatches::Stream { stream, total } => {
                let mut progress = stream.step(document, budget)?;
                for _ in 1..MATCHES {
                    let SearchProgress::Found(_) = progress else {
                        break;
                    };
                    *total += 1;
                    progress = stream.step(document, budget)?;
                }
                if let SearchProgress::Found(next) = progress {
                    *total += 1;
                    progress = SearchProgress::Pending { next };
                }
                progress
            }
        };
        Ok(match progress {
            SearchProgress::Pending { next } => {
                self.reached = next;
                progress
            }
            _ => SearchProgress::Counted(self.total()),
        })
    }
}

/// The request for repeat and the last accepted hit are independent. Esc
/// during a scan keeps the request without accepting its provisional hit.
#[derive(Debug, Default)]
pub(crate) struct SearchSession {
    retained: Option<RetainedSearch>,
    pending: Option<(SearchRequest, Search, bool)>,
    ready: Option<ReadySearch>,
    last_hit: Option<SearchHit>,
    interrupted: Option<InterruptedScan>,
    count: Option<CountScan>,
    hide_match_highlight: bool,
    direction: SearchDirection,
}

/// Where Esc stopped a pattern scan. It never affects repeat or the last hit.
#[derive(Debug)]
struct InterruptedScan {
    position: FileOffset,
    scope: Option<Range<FileOffset>>,
    revision: DocumentRevision,
    instruction_revision: Option<InstructionSearchRevision>,
}

#[derive(Debug)]
struct ReadySearch {
    request: SearchRequest,
    origin: FileOffset,
    reached: FileOffset,
    progress: SearchProgress,
    range: Option<FileRange>,
    revision: DocumentRevision,
    repeat: bool,
}

#[derive(Debug)]
struct SearchHit {
    range: FileRange,
    generation: u64,
    instruction_revision: Option<InstructionSearchRevision>,
}

#[derive(Debug)]
struct RetainedSearch {
    request: SearchRequest,
    resume: SearchResume,
    generation: u64,
}

impl RetainedSearch {
    /// After a new direction or area, an exhausted query repeats from its
    /// last hit or the cursor; a stale one repeats from the cursor.
    fn resume_after_change(&mut self, cursor: FileOffset, generation: u64) {
        self.resume = if self.generation == generation {
            match self.resume {
                SearchResume::Exhausted(Some(hit)) => SearchResume::After(hit),
                SearchResume::Exhausted(None) => SearchResume::At(cursor),
                resume => resume,
            }
        } else {
            SearchResume::At(cursor)
        };
        self.generation = generation;
    }
}

#[derive(Debug)]
pub(crate) struct ByteSearchVisit {
    retained: RetainedSearch,
    last_hit: Option<SearchHit>,
    hide_match_highlight: bool,
}

#[derive(Clone, Copy, Debug)]
enum SearchResume {
    At(FileOffset),
    Boundary,
    After(FileRange),
    Exhausted(Option<FileRange>),
}

impl SearchSession {
    pub(crate) fn decoder_index_position(&self) -> Option<crate::encoding::DecoderIndexPosition> {
        self.pending.as_ref()?.1.decoder_index_position()
    }

    pub(crate) fn take_byte_visit(
        &mut self,
        cursor: FileOffset,
        generation: u64,
    ) -> Option<ByteSearchVisit> {
        let mut retained = self.retained.take()?;
        if !retained.request.is_byte_pattern() {
            return None;
        }
        if retained.generation != generation {
            retained.resume = SearchResume::At(cursor);
        }
        let last_hit = self
            .last_hit
            .take()
            .filter(|hit| hit.generation == generation && hit.instruction_revision.is_none());
        Some(ByteSearchVisit {
            retained,
            last_hit,
            hide_match_highlight: self.hide_match_highlight,
        })
    }

    pub(crate) fn restore_byte_visit(&mut self, mut visit: ByteSearchVisit, generation: u64) {
        visit.retained.generation = generation;
        if let Some(hit) = &mut visit.last_hit {
            hit.generation = generation;
        }
        *self = Self {
            direction: visit.retained.request.direction,
            retained: Some(visit.retained),
            last_hit: visit.last_hit,
            hide_match_highlight: visit.hide_match_highlight,
            ..Self::default()
        };
    }

    pub(crate) fn pending_elf_mappings<S: ByteSource>(
        &self,
        document: &Document<S>,
        context: InstructionSearchContext,
    ) -> Option<(FileOffset, DecodeMode)> {
        let (request, search, _) = self.pending.as_ref()?;
        let SearchPattern::Instructions(pattern) = &request.pattern else {
            return None;
        };
        (matches!(pattern.data, InstructionSearchData::ElfMappingsPending)
            && request.is_current(document, context))
        .then_some((search.start, pattern.profile.mode))
    }

    pub(crate) fn set_instruction_data(&mut self, data: InstructionSearchData) {
        if let Some((request, search, _)) = &mut self.pending
            && let SearchPattern::Instructions(pattern) = &mut request.pattern
            && let SearchMatcher::Instructions(matcher) = &mut search.matcher
        {
            pattern.data = data.clone();
            matcher.pattern.data = data;
        }
    }

    pub(crate) fn last_hit<S: ByteSource>(
        &self,
        document: &Document<S>,
        context: InstructionSearchContext,
    ) -> Option<FileRange> {
        self.last_hit
            .as_ref()
            .filter(|hit| {
                hit.generation == document.generation()
                    && hit
                        .instruction_revision
                        .as_ref()
                        .is_none_or(|revision| revision.matches(document, context))
            })
            .map(|hit| hit.range)
    }

    /// Position of the last pattern scan stopped with Esc, for as long as the
    /// bytes and the interpretation it read are unchanged.
    pub(crate) fn interrupted_position<S: ByteSource>(
        &self,
        document: &Document<S>,
        context: InstructionSearchContext,
    ) -> Option<FileOffset> {
        self.interrupted
            .as_ref()
            .filter(|scan| {
                scan.revision.matches(document)
                    && scan
                        .instruction_revision
                        .as_ref()
                        .is_none_or(|revision| revision.matches(document, context))
            })
            .map(|scan| scan.position)
    }

    pub(crate) fn highlighted_hit<S: ByteSource>(
        &self,
        document: &Document<S>,
        context: InstructionSearchContext,
    ) -> Option<FileRange> {
        if self.hide_match_highlight {
            None
        } else {
            self.last_hit(document, context)
        }
    }

    pub(crate) fn show_match_highlight(&mut self) {
        self.hide_match_highlight = false;
    }

    pub(crate) fn is_pending(&self) -> bool {
        self.pending.is_some() || self.ready.is_some() || self.count.is_some()
    }

    pub(crate) fn start_count<S: ByteSource>(
        &mut self,
        request: SearchRequest,
        document: &Document<S>,
    ) {
        self.cancel();
        self.count = Some(CountScan::new(
            request,
            document.len(),
            document.generation(),
        ));
    }

    /// Count the matches of the query that repeat uses, in its area.
    pub(crate) fn start_retained_count<S: ByteSource>(
        &mut self,
        document: &Document<S>,
        context: InstructionSearchContext,
    ) -> bool {
        let Some(request) = self
            .retained
            .as_ref()
            .map(|retained| retained.request.clone())
            .filter(|request| request.is_current(document, context))
        else {
            return false;
        };
        self.start_count(request, document);
        true
    }

    /// The matches so far and how far the running count came.
    pub(crate) fn running_count(&self) -> Option<(u64, FileOffset)> {
        let count = self.count.as_ref()?;
        Some((count.total(), count.reached))
    }

    fn step_count<S: ByteSource>(
        &mut self,
        mut count: CountScan,
        document: &mut Document<S>,
        context: InstructionSearchContext,
        budget: usize,
    ) -> Result<SearchProgress, Error> {
        if let Some(revision) = &count.instruction_revision {
            revision.check_context(context)?;
        }
        let progress = count.step(document, budget)?;
        if matches!(progress, SearchProgress::Pending { .. }) {
            self.count = Some(count);
        }
        Ok(progress)
    }

    pub(crate) fn is_different_byte_pending(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|(request, ..)| request.is_different_byte())
            || self
                .ready
                .as_ref()
                .is_some_and(|ready| ready.request.is_different_byte())
    }

    pub(crate) fn direction(&self) -> SearchDirection {
        self.direction
    }

    pub(crate) fn uses_block<S: ByteSource>(
        &self,
        document: &Document<S>,
        context: InstructionSearchContext,
    ) -> bool {
        self.pending
            .as_ref()
            .map(|(request, ..)| request)
            .or_else(|| self.ready.as_ref().map(|ready| &ready.request))
            .filter(|request| !request.is_different_byte() && request.is_current(document, context))
            .or_else(|| {
                self.retained
                    .as_ref()
                    .map(|search| &search.request)
                    .filter(|request| request.is_current(document, context))
            })
            .is_some_and(|request| request.scope.is_some())
    }

    pub(crate) fn miss_boundary<S: ByteSource>(
        &self,
        document: &Document<S>,
        context: InstructionSearchContext,
    ) -> Option<FileOffset> {
        let search = self.retained.as_ref()?;
        if search.generation != document.generation()
            || !search.request.is_current(document, context)
            || !matches!(search.resume, SearchResume::Exhausted(_))
        {
            return None;
        }
        search.request.boundary(document.len())
    }

    pub(crate) fn reverse(&mut self, cursor: FileOffset, generation: u64) -> SearchDirection {
        self.direction = self.direction.reversed();
        if let Some(retained) = &mut self.retained {
            retained.request.direction = self.direction;
            retained.resume_after_change(cursor, generation);
        }
        self.direction
    }

    /// Give the saved query another area. Returns whether a query changed.
    pub(crate) fn rescope(
        &mut self,
        scope: Option<Range<FileOffset>>,
        cursor: FileOffset,
        generation: u64,
    ) -> bool {
        self.interrupted.take_if(|scan| scan.scope != scope);
        let Some(retained) = self
            .retained
            .as_mut()
            .filter(|retained| retained.request.scope != scope)
        else {
            return false;
        };
        retained.request.scope = scope;
        retained.resume_after_change(cursor, generation);
        true
    }

    pub(crate) fn cancel(&mut self) {
        self.pending = None;
        self.ready = None;
        self.count = None;
    }

    /// H07-04. Only a new fixed mark changes a Block query. Removing the
    /// mark, moving a live endpoint or marking during a File search does not.
    pub(crate) fn replace_block(&mut self, range: FileRange, generation: u64) {
        self.interrupted.take_if(|scan| {
            scan.scope
                .as_ref()
                .is_some_and(|scope| range.end().is_ok_and(|end| *scope != (range.offset..end)))
        });
        let Some(saved) = &mut self.retained else {
            return;
        };
        let Some(scope) = &mut saved.request.scope else {
            return;
        };
        // The editor only supplies selections backed by the current file.
        if let Ok(end) = range.end()
            && *scope != (range.offset..end)
        {
            *scope = range.offset..end;
            saved.resume = SearchResume::Boundary;
            saved.generation = generation;
        }
    }

    /// H07-05. A worker may have finished while Esc was being delivered.
    /// In either case save only the request and its original start. A repeat
    /// already has a resume point. Instruction and Other searches keep
    /// their own cancellation and overlap rules.
    pub(crate) fn remember_interrupted<S: ByteSource>(&mut self, document: &Document<S>) {
        self.remember_interrupted_position(document);
        let generation = document.generation();
        let (request, mut origin) = match (self.pending.take(), self.ready.take()) {
            (Some((request, search, false)), _) if search.generation == generation => {
                (request, search.start)
            }
            (_, Some(ready)) if !ready.repeat && ready.revision.matches(document) => {
                (ready.request, ready.origin)
            }
            _ => return,
        };
        if !request.is_byte_pattern() {
            return;
        }
        if request.direction == SearchDirection::Backward && origin.get() == document.len() {
            origin = FileOffset::new(document.len().saturating_sub(1));
        }
        self.direction = request.direction;
        self.retained = Some(RetainedSearch {
            request,
            resume: SearchResume::At(origin),
            generation,
        });
    }

    /// Unlike the retained request, this covers repeats and instruction
    /// queries. Other has no pattern and keeps the previous position.
    fn remember_interrupted_position<S: ByteSource>(&mut self, document: &Document<S>) {
        let (request, reached) = match (&self.pending, &self.ready) {
            (Some((request, search, _)), _) if search.generation == document.generation() => {
                (request, search.reached)
            }
            (_, Some(ready)) if ready.revision.matches(document) => (&ready.request, ready.reached),
            _ => return,
        };
        let (Some(last), Ok(revision)) = (document.len().checked_sub(1), document.revision())
        else {
            return;
        };
        if request.is_different_byte() {
            return;
        }
        self.interrupted = Some(InterruptedScan {
            position: FileOffset::new(reached.get().min(last)),
            scope: request.scope.clone(),
            revision,
            instruction_revision: request.instruction_revision().cloned(),
        });
    }

    pub(crate) fn reset(&mut self, cursor: FileOffset, generation: u64) {
        if let Some(retained) = &mut self.retained {
            retained.resume = SearchResume::At(cursor);
            retained.generation = generation;
        }
    }

    pub(crate) fn restart_at_boundary(&mut self, generation: u64) {
        if let Some(retained) = &mut self.retained {
            retained.resume = SearchResume::Boundary;
            retained.generation = generation;
        }
    }

    pub(crate) fn start(&mut self, request: SearchRequest, cursor: FileOffset, generation: u64) {
        self.begin(request, cursor, generation, false, false);
    }

    fn begin(
        &mut self,
        request: SearchRequest,
        cursor: FileOffset,
        generation: u64,
        repeat: bool,
        exclude_start: bool,
    ) {
        let mut search = Search::from_request(&request, cursor, generation);
        if let SearchMatcher::Instructions(matcher) = &mut search.matcher {
            matcher.exclude_start = exclude_start;
        }
        if !request.is_different_byte() {
            self.interrupted = None;
        }
        self.pending = Some((request, search, repeat));
        self.ready = None;
    }

    pub(crate) fn repeat<S: ByteSource>(
        &mut self,
        cursor: FileOffset,
        document: &Document<S>,
        context: InstructionSearchContext,
    ) -> SearchRepeat {
        let Some(retained) = &self.retained else {
            return SearchRepeat::NoQuery;
        };
        if !retained.request.is_current(document, context) {
            self.retained = None;
            return SearchRepeat::NoQuery;
        }
        let generation = document.generation();
        let len = document.len();
        let next_start = if retained.generation == generation {
            match retained.resume {
                SearchResume::At(start) => Some(start),
                SearchResume::Boundary => Some(FileOffset::new(match retained.request.direction {
                    SearchDirection::Forward => 0,
                    SearchDirection::Backward => len.saturating_sub(1),
                })),
                SearchResume::After(hit) => retained.request.repeat_after(hit),
                SearchResume::Exhausted(_) => None,
            }
        } else {
            Some(cursor)
        };
        let Some(start) = next_start.filter(|offset| offset.get() < len) else {
            if retained.generation == generation
                && retained.request.direction == SearchDirection::Forward
                && retained.request.mask_state().is_some()
                && matches!(retained.resume, SearchResume::After(_))
            {
                // In H19, F7 remains available immediately when Decode cannot
                // step off the last row. No scan ran and no miss was reported.
                return SearchRepeat::AtLastRow;
            }
            return SearchRepeat::Exhausted;
        };
        let exclude_start = retained.generation == generation
            && matches!(retained.resume, SearchResume::After(_))
            && retained.request.repeats_before_instruction();
        self.begin(
            retained.request.clone(),
            start,
            generation,
            true,
            exclude_start,
        );
        SearchRepeat::Started
    }

    pub(crate) fn scan<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        context: InstructionSearchContext,
        budget: usize,
    ) -> Result<Option<SearchProgress>, Error> {
        if let Some(count) = self.count.take() {
            return self.step_count(count, document, context, budget).map(Some);
        }
        if let Some(ready) = &self.ready {
            if let Some(revision) = ready.request.instruction_revision()
                && let Err(error) = check_search_revision(&revision.document, document)
                    .and_then(|()| revision.check_context(context))
            {
                self.ready = None;
                return Err(error);
            }
            return Ok(Some(ready.progress));
        }
        let Some((mut request, mut search, repeat)) = self.pending.take() else {
            return Ok(None);
        };
        if let Some(revision) = request.instruction_revision() {
            revision.check_context(context)?;
        }
        let progress = search.step(document, budget)?;
        search.reached = match progress {
            SearchProgress::Pending { next } => next,
            SearchProgress::Found(hit) => hit,
            _ => request.boundary(document.len()).unwrap_or(search.reached),
        };
        match progress {
            SearchProgress::Pending { .. } => self.pending = Some((request, search, repeat)),
            SearchProgress::Found(_)
            | SearchProgress::NotFound
            | SearchProgress::Counted(_)
            | SearchProgress::DifferentByteMiss { .. } => {
                if matches!(progress, SearchProgress::Found(_)) {
                    search.retain_mask_state(&mut request);
                }
                self.ready = Some(ReadySearch {
                    request,
                    origin: search.start,
                    reached: search.reached,
                    progress,
                    range: search.match_range(),
                    revision: document.revision()?,
                    repeat,
                });
            }
        }
        Ok(Some(progress))
    }

    pub(crate) fn accept<S: ByteSource>(
        &mut self,
        document: &Document<S>,
        context: InstructionSearchContext,
    ) -> Result<Option<SearchProgress>, Error> {
        let Some(ReadySearch {
            request,
            origin: _,
            reached: _,
            progress,
            range,
            revision,
            repeat,
        }) = self.ready.take()
        else {
            return Ok(None);
        };
        let generation = document.generation();
        check_search_revision(&revision, document)?;
        if let Some(revision) = request.instruction_revision() {
            revision.check_context(context)?;
        }
        if let SearchPattern::DifferentByte(byte) = &request.pattern {
            if progress == SearchProgress::NotFound {
                if request.direction == SearchDirection::Backward {
                    return Ok(Some(SearchProgress::DifferentByteMiss { boundary: None }));
                }
                if *byte == 0 {
                    return Ok(Some(SearchProgress::DifferentByteMiss {
                        boundary: Some(FileOffset::new(document.len())),
                    }));
                }
            }
            self.hide_match_highlight = true;
            return Ok(Some(progress));
        }
        if let Some(range) = range {
            self.last_hit = Some(SearchHit {
                range,
                generation,
                instruction_revision: request.instruction_revision().cloned(),
            });
            self.show_match_highlight();
        }
        let resume = if let Some(range) = range {
            SearchResume::After(range)
        } else {
            let previous_hit = self.retained.as_ref().and_then(|previous| {
                if repeat
                    && previous.generation == generation
                    && let SearchResume::After(hit) = previous.resume
                {
                    Some(hit)
                } else {
                    None
                }
            });
            SearchResume::Exhausted(previous_hit)
        };
        self.direction = request.direction;
        self.retained = Some(RetainedSearch {
            request,
            resume,
            generation,
        });
        Ok(Some(progress))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchRepeat {
    Started,
    NoQuery,
    Exhausted,
    /// Repeating a Decode mask at the last row leaves the hit in place.
    AtLastRow,
}
