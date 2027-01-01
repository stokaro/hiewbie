use std::{io, mem::size_of, sync::Arc};

mod layout;
mod mapping;
mod originals;
pub(crate) use originals::OlderValue;
pub use originals::{MAX_ORIGINAL_BYTES, MAX_ORIGINAL_RANGES, SavedEdits, SavedOriginals};
mod overlay;
mod pending;
mod random;
pub use pending::MAX_PENDING_DELTA_BYTES;
mod salvage;
pub use salvage::SpillReview;
#[path = "patch.rs"]
pub mod patch;
mod spill;
#[cfg(test)]
mod spill_tests;
#[cfg(test)]
mod structural_tests;
mod transfer;
pub(crate) use transfer::BlockTransferJob;
#[cfg(test)]
mod transfer_tests;
use layout::{Layout, Origin, pattern_phase};
use mapping::Mapped;
use overlay::{Exchange, Overlay, Slot};
pub use spill::{MAX_SPILL_BYTES, MAX_SPILL_SEGMENTS, SPILL_SIGNATURE, SpillLimits, SpillStore};

use crate::{Error, FileOffset};

/// Maximum bytes requested from a source by one document read.
pub const MAX_READ_BYTES: usize = 64 * 1024;
/// Maximum span changed by one overwrite command.
pub const MAX_EDIT_BYTES: usize = 64 * 1024;
/// Maximum distinct bytes in the pending sparse overlay kept in memory.
pub const MAX_PENDING_BYTES: usize = 1024 * 1024;
/// Maximum combined undo/redo payload and retained structural metadata.
pub const MAX_HISTORY_BYTES: usize = 8 * 1024 * 1024;
/// Maximum combined undo/redo commands, also bounding record overhead.
pub const MAX_HISTORY_ENTRIES: usize = 4096;

/// Bounded random access supplied by a platform adapter.
///
/// A source reports its fixed logical length. Implementations may return short
/// reads; zero before that length is reached is treated as truncation. Native
/// adapters are responsible for file identity and external-change detection.
/// Source implementations must not return a count larger than `out.len()`.
pub trait ByteSource {
    fn len(&self) -> u64;

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize>;

    /// Make a detached, pathless source for a checked member of this document.
    /// Adapters opt in without granting access to the parent or its save path.
    fn from_member(_bytes: Vec<u8>) -> io::Result<Self>
    where
        Self: Sized,
    {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "This source cannot open embedded images",
        ))
    }

    /// Whether this source can adopt a new piece layout after saving.
    fn supports_structural_edits(&self) -> bool {
        true
    }

    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Immutable, shared bytes retained by staged structural edits and undo history.
/// The adapter owns the backing resource and must keep its contents unchanged.
pub trait EditSnapshot: std::fmt::Debug + Send + Sync {
    fn len(&self) -> u64;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Fill a bounded buffer completely or return an I/O error.
    fn read_exact_at(&self, offset: FileOffset, out: &mut [u8]) -> io::Result<()>;
}

/// An owned source useful for tests, imported browser bytes, and small fixtures.
#[derive(Clone, Debug, Default)]
pub struct MemorySource {
    bytes: Vec<u8>,
}

impl MemorySource {
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }

    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        &self.bytes
    }

    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

impl From<Vec<u8>> for MemorySource {
    fn from(bytes: Vec<u8>) -> Self {
        Self::new(bytes)
    }
}

impl ByteSource for MemorySource {
    fn from_member(bytes: Vec<u8>) -> io::Result<Self> {
        Ok(Self::new(bytes))
    }

    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        let start = usize::try_from(offset.get()).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, "offset exceeds address space")
        })?;
        let bytes = self.bytes.get(start..).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "offset exceeds source length")
        })?;
        let count = out.len().min(bytes.len());
        out[..count].copy_from_slice(&bytes[..count]);
        Ok(count)
    }
}

/// One contiguous pending replacement range, in ascending file order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Patch {
    pub offset: FileOffset,
    pub bytes: Vec<u8>,
}

/// One reviewed literal replacement in the coordinates of the current
/// document. A batch applies ranges from the end of the document so lower
/// offsets remain stable while byte lengths change.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiteralReplacement {
    pub offset: FileOffset,
    pub removed: u64,
    pub bytes: Vec<u8>,
}

#[derive(Debug)]
struct Overwrite {
    offset: u64,
    before: Vec<Slot>,
    after: Vec<Option<u8>>,
}

impl Overwrite {
    fn payload_bytes(&self) -> usize {
        size_of_val(self.before.as_slice()) + size_of_val(self.after.as_slice())
    }
}

#[derive(Debug)]
struct Splice {
    offset: u64,
    removed_len: u64,
    inserted_len: u64,
    before: Arc<Layout>,
    after: Arc<Layout>,
    removed_patches: Vec<(u64, u8)>,
    inserted_patches: Vec<(u64, u8)>,
    literal_bytes: usize,
}

impl Splice {
    fn payload_bytes(&self) -> usize {
        self.after.retained_bytes()
            + (self.removed_patches.capacity() + self.inserted_patches.capacity())
                * size_of::<(u64, u8)>()
            + self.literal_bytes
    }
}

#[derive(Debug)]
enum Edit {
    Overwrite(Overwrite),
    Exchange(Box<Exchange>),
    Mapped(Box<Mapped>),
    Splice(Splice),
    Move(Box<[Splice; 2]>),
    Batch(Box<[Edit]>),
    /// Commands that became one step after they ran.
    Joined(Vec<Edit>),
}

fn payload_bytes(edits: &[Edit]) -> usize {
    edits
        .iter()
        .fold(0, |total, edit| total.saturating_add(edit.payload_bytes()))
}

impl Edit {
    fn needs_store(&self) -> bool {
        matches!(self, Self::Mapped(_))
            || matches!(self, Self::Exchange(exchange) if exchange.needs_store())
    }

    fn payload_bytes(&self) -> usize {
        match self {
            Self::Overwrite(edit) => edit.payload_bytes(),
            Self::Exchange(edit) => edit.payload_bytes(),
            Self::Mapped(edit) => edit.payload_bytes(),
            Self::Splice(edit) => edit.payload_bytes(),
            Self::Move(edits) => edits[0]
                .payload_bytes()
                .saturating_add(edits[1].payload_bytes()),
            Self::Batch(edits) => payload_bytes(edits),
            Self::Joined(edits) => payload_bytes(edits),
        }
    }

    fn changes_layout(&self) -> bool {
        match self {
            Self::Overwrite(_) | Self::Exchange(_) => false,
            Self::Mapped(edit) => edit.changes_layout(),
            Self::Splice(_) | Self::Move(_) => true,
            Self::Batch(edits) => edits.iter().any(Self::changes_layout),
            Self::Joined(edits) => edits.iter().any(Self::changes_layout),
        }
    }

    fn prepare(&mut self, overlay: &Overlay, forward: bool) -> Result<(), Error> {
        match self {
            Self::Exchange(edit) => edit.prepare(overlay, forward),
            Self::Mapped(edit) => edit.exchange.prepare(overlay, forward),
            Self::Overwrite(edit) => {
                overlay.verify_range(edit.offset..edit.offset + edit.after.len() as u64)
            }
            Self::Batch(edits) => edits
                .iter_mut()
                .try_for_each(|edit| edit.prepare(overlay, forward)),
            Self::Joined(edits) => edits
                .iter_mut()
                .try_for_each(|edit| edit.prepare(overlay, forward)),
            Self::Splice(_) | Self::Move(_) => Ok(()),
        }
    }
}

/// A bounded logical byte document over its current save baseline.
///
/// A piece layout maps logical offsets to source bytes or inserted data. The
/// sparse overlay stores differing overwrites at logical offsets, in memory
/// and, when needed for a bounded transaction, in an attached
/// [`SpillStore`]. Structural undo/redo keeps shared piece layouts and moves
/// surviving overwrite entries. Validation and resource checks precede
/// transaction mutation.
#[derive(Debug)]
pub struct Document<S: ByteSource> {
    source: S,
    len: u64,
    source_len: u64,
    layout: Arc<Layout>,
    overlay: Overlay,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    history_bytes: usize,
    generation: u64,
    /// A single contiguous overwrite from the immediately preceding revision.
    recent_overwrite: Option<std::ops::Range<u64>>,
    pub(crate) decoder_checkpoints: crate::encoding::DecoderCheckpoints,
    auto_text_detection: Option<crate::encoding::ScopedDetection>,
    /// `None` when the bytes from before saved edits are not kept.
    saved_edits: Option<SavedEdits>,
}

/// An opaque identity and revision for a staged document operation.
#[derive(Clone, Debug)]
pub struct DocumentRevision {
    layout: Arc<Layout>,
    generation: u64,
}

impl PartialEq for DocumentRevision {
    fn eq(&self, other: &Self) -> bool {
        self.generation == other.generation && Arc::ptr_eq(&self.layout, &other.layout)
    }
}

impl Eq for DocumentRevision {}

impl DocumentRevision {
    pub(crate) const fn generation(&self) -> u64 {
        self.generation
    }

    #[must_use]
    pub fn matches<S: ByteSource>(&self, document: &Document<S>) -> bool {
        self.generation == document.generation && Arc::ptr_eq(&self.layout, &document.layout)
    }

    /// No insertion or deletion has moved any byte since this revision.
    pub(crate) fn same_layout<S: ByteSource>(&self, document: &Document<S>) -> bool {
        Arc::ptr_eq(&self.layout, &document.layout)
    }
}

impl<S: ByteSource> Document<S> {
    #[must_use]
    pub fn new(source: S) -> Self {
        let len = source.len();
        Self {
            source,
            len,
            source_len: len,
            layout: Arc::new(Layout::original(len)),
            overlay: Overlay::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            history_bytes: 0,
            generation: 0,
            recent_overwrite: None,
            decoder_checkpoints: crate::encoding::DecoderCheckpoints::default(),
            auto_text_detection: None,
            saved_edits: None,
        }
    }

    #[must_use]
    pub const fn len(&self) -> u64 {
        self.len
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[must_use]
    pub fn is_dirty(&self) -> bool {
        !self.overlay.is_empty() || self.has_structural_edits()
    }

    /// The current piece layout differs from the persisted source layout.
    #[must_use]
    pub fn has_structural_edits(&self) -> bool {
        !self.layout.is_original(self.source_len)
    }

    pub(crate) fn source_provenance(&self) -> crate::annotations::SourceProvenance {
        let mut intervals: Vec<_> = self
            .layout
            .pieces
            .iter()
            .filter_map(|piece| {
                let source = piece.origin.source_at(0)?;
                Some((
                    source..source.checked_add(piece.end - piece.start)?,
                    piece.start,
                ))
            })
            .collect();
        intervals.sort_unstable_by_key(|(source, _)| source.start);
        crate::annotations::SourceProvenance(intervals)
    }

    /// Report whether this logical byte was inserted or has a pending replacement.
    #[must_use]
    pub fn is_byte_modified(&self, offset: FileOffset) -> bool {
        offset.get() < self.len
            && (self.layout.is_modified(offset.get()) || self.overlay.contains(offset.get()))
    }

    /// Logical byte revision. Searches reject the exhausted `u64::MAX` state.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Capture the current revision without copying any logical bytes.
    pub fn revision(&self) -> Result<DocumentRevision, Error> {
        if self.generation == u64::MAX {
            return Err(Error::GenerationExhausted);
        }
        Ok(DocumentRevision {
            layout: Arc::clone(&self.layout),
            generation: self.generation,
        })
    }

    /// Evidence from the bounded Auto Text prefix of the current logical revision.
    pub fn auto_text_detection(&mut self) -> Result<crate::encoding::Detection, Error> {
        if let Some(cached) = &self.auto_text_detection
            && cached.revision.matches(self)
        {
            return Ok(cached.result);
        }
        let scope = crate::formats::FileRange {
            offset: FileOffset::new(0),
            len: self.len,
        };
        let detected =
            crate::encoding::detect_range(self, scope, crate::encoding::AUTO_SAMPLE_BYTES)?;
        let result = detected.result;
        self.auto_text_detection = Some(detected);
        Ok(result)
    }

    #[must_use]
    pub const fn source(&self) -> &S {
        &self.source
    }

    /// Read the persisted baseline, ignoring pending structural edits and
    /// overwrites. Offsets belong to the original source rather than the
    /// current logical document. The same bounded and exact short-read rules
    /// as [`Self::read_at`] apply, and reading never alters edit history.
    pub fn read_source_at(&mut self, offset: FileOffset, out: &mut [u8]) -> Result<usize, Error> {
        if out.len() > MAX_READ_BYTES {
            return Err(Error::LimitExceeded {
                resource: "read buffer",
                limit: MAX_READ_BYTES,
            });
        }
        if offset.get() > self.source_len {
            return Err(Error::OutOfBounds {
                offset: offset.get(),
                length: 0,
                document_len: self.source_len,
            });
        }
        let count = out
            .len()
            .min((self.source_len - offset.get()).min(MAX_READ_BYTES as u64) as usize);
        Self::read_source_exact(&mut self.source, offset.get(), &mut out[..count])?;
        Ok(count)
    }

    /// Read logical bytes, including pending edits, up to the end of the file.
    ///
    /// A request may contain at most [`MAX_READ_BYTES`] bytes. Short source reads
    /// are completed; premature EOF is an error, never an invented zero byte.
    /// On failure the caller's output buffer may have been partly filled, while
    /// the document and its history remain unchanged.
    pub fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> Result<usize, Error> {
        let count = self.logical_read_len(offset, out)?;
        let out = &mut out[..count];
        Self::read_pieces(&self.layout, &mut self.source, offset, out)?;
        self.overlay.apply_read(offset.get(), out)?;
        Ok(count)
    }

    /// Read the logical document against an independently verified baseline.
    ///
    /// The adapter must establish that the alternate reader exposes the
    /// original source bytes. The document's own source and history stay
    /// intact. Use this when a native recovery copy cannot read by source path.
    pub fn read_at_from(
        &self,
        baseline: &mut impl ByteSource,
        offset: FileOffset,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        if baseline.len() != self.source_len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "recovery baseline length changed",
            )
            .into());
        }
        let count = self.logical_read_len(offset, out)?;
        let out = &mut out[..count];
        Self::read_pieces(&self.layout, baseline, offset, out)?;
        self.overlay.apply_read(offset.get(), out)?;
        Ok(count)
    }

    fn logical_read_len(&self, offset: FileOffset, out: &[u8]) -> Result<usize, Error> {
        if out.len() > MAX_READ_BYTES {
            return Err(Error::LimitExceeded {
                resource: "read buffer",
                limit: MAX_READ_BYTES,
            });
        }
        self.check_range(offset, 0)?;
        Ok(out
            .len()
            .min((self.len - offset.get()).min(MAX_READ_BYTES as u64) as usize))
    }

    /// Atomically replace an existing bounded byte range without resizing.
    ///
    /// A no-op preserves redo history and generation. A real overwrite clears
    /// redo history only after all checks and source reads have succeeded.
    pub fn overwrite(&mut self, offset: FileOffset, bytes: &[u8]) -> Result<(), Error> {
        let staged = self.stage_overwrite(offset, bytes)?;
        if !staged.changed {
            return Ok(());
        }
        self.commit_overwrite(offset.get(), staged)
    }

    fn commit_overwrite(&mut self, offset: u64, staged: StagedOverwrite) -> Result<(), Error> {
        let changed = offset..offset + staged.after.len() as u64;
        if staged.memory_len > self.overlay.memory_limit() && self.overlay.can_spill() {
            let mut step = Exchange::step(&self.overlay, offset, staged.after)?;
            let history_bytes = self.reserve_history(step.payload_bytes())?;
            let generation = self.next_generation()?;
            step.move_to_disk(&mut self.overlay)?;
            self.record(Edit::Exchange(Box::new(step)), history_bytes, generation);
            return Ok(());
        }
        self.check_memory(staged.memory_len)?;
        self.commit_edit(Edit::Overwrite(Overwrite {
            offset,
            before: staged.before,
            after: staged.after,
        }))?;
        self.recent_overwrite = Some(changed);
        Ok(())
    }

    /// Apply a step of a large operation, moving pending bytes to the attached
    /// [`SpillStore`] as needed. A run from a fresh transaction forms one
    /// command until [`Self::finish_bulk`], another edit, or Undo. Within an
    /// existing edit history each call is a separate undoable command.
    ///
    /// A failed move, including a full store, preserves all pending bytes and
    /// both history stacks. Without a store the usual memory bound applies.
    pub fn overwrite_bulk(&mut self, offset: FileOffset, bytes: &[u8]) -> Result<(), Error> {
        let staged = self.stage_overwrite(offset, bytes)?;
        if !staged.changed {
            return Ok(());
        }
        let spill = staged.memory_len > self.overlay.memory_limit();
        if spill && !self.overlay.can_spill() {
            self.check_memory(staged.memory_len)?;
        }
        let continuing = self.redo.is_empty()
            && matches!(self.undo.last(), Some(Edit::Exchange(run)) if run.is_open());
        if !self.undo.is_empty() && !continuing {
            return self.commit_overwrite(offset.get(), staged);
        }
        let generation = self.next_generation()?;
        if spill {
            // The new tier holds at most MAX_EDIT_BYTES. The staged values
            // are relative to the unchanged baseline, so no reread can fail
            // after the store has committed the move.
            self.overlay.spill()?;
        }
        for (index, value) in staged.after.into_iter().enumerate() {
            self.overlay.set(offset.get() + index as u64, value);
        }
        if continuing {
            self.generation = generation;
        } else {
            self.record(Edit::Exchange(Box::new(Exchange::run())), 0, generation);
        }
        // A move changes every slot's tier, even outside the last write.
        self.recent_overwrite = (!spill).then(|| offset.get()..offset.get() + bytes.len() as u64);
        Ok(())
    }

    /// End a grouped operation without changing its pending bytes or writing
    /// the source. Its single history entry remains available for Undo.
    pub fn finish_bulk(&mut self) {
        if let Some(Edit::Exchange(run)) = self.undo.last_mut() {
            run.finish();
        }
    }

    /// Check one overwrite and compute its effect on the overlay.
    fn stage_overwrite(
        &mut self,
        offset: FileOffset,
        bytes: &[u8],
    ) -> Result<StagedOverwrite, Error> {
        if bytes.len() > MAX_EDIT_BYTES {
            return Err(Error::LimitExceeded {
                resource: "overwrite span",
                limit: MAX_EDIT_BYTES,
            });
        }
        self.check_range(offset, bytes.len() as u64)?;
        let mut original = vec![0; bytes.len()];
        self.read_baseline(offset, &mut original)?;
        let mut before = vec![Slot::Inherit; bytes.len()];
        let mut after = vec![None; bytes.len()];
        let mut memory_len = self.overlay.memory_len();
        let mut changed = false;
        for (index, (&byte, &base)) in bytes.iter().zip(&original).enumerate() {
            let position = offset.get() + index as u64;
            before[index] = self.overlay.slot(position);
            after[index] = (byte != base).then_some(byte);
            changed |= self.overlay.get(position)? != after[index];
            memory_len =
                memory_len.saturating_add_signed(self.overlay.memory_delta(position, after[index]));
        }
        Ok(StagedOverwrite {
            before,
            after,
            changed,
            memory_len,
        })
    }

    fn check_memory(&self, memory_len: usize) -> Result<(), Error> {
        let limit = self.overlay.memory_limit();
        if memory_len > limit {
            return Err(Error::LimitExceeded {
                resource: "pending edited bytes",
                limit,
            });
        }
        Ok(())
    }

    /// Keep pending overwrites in `store` when an edit exceeds the memory
    /// bound or remaps a large pending range. The store must be private
    /// to this document. It replaces an earlier store; this fails while the
    /// earlier one holds pending bytes or is referenced by Undo or Redo.
    /// A lower memory limit requires an empty history.
    pub fn attach_spill(
        &mut self,
        store: Box<dyn SpillStore>,
        limits: SpillLimits,
    ) -> Result<(), Error> {
        if self.overlay.is_spilled() || self.undo.iter().chain(&self.redo).any(Edit::needs_store) {
            return Err(Error::Unavailable(STORE_IN_USE));
        }
        if limits.memory() < self.overlay.memory_limit()
            && (!self.undo.is_empty() || !self.redo.is_empty())
        {
            return Err(Error::Unavailable(
                "Save or discard the current edits before reducing the pending memory limit",
            ));
        }
        self.overlay.attach(store, limits);
        Ok(())
    }

    /// Whether some pending bytes are kept in the attached store.
    #[must_use]
    pub fn has_spilled_edits(&self) -> bool {
        self.overlay.is_spilled()
    }

    /// Pending values and restored markers kept in memory. The memory bound
    /// applies to this count.
    #[must_use]
    pub fn pending_memory_entries(&self) -> usize {
        self.overlay.memory_len()
    }

    /// Segments in the attached store and the bytes it holds.
    #[must_use]
    pub fn spill_usage(&self) -> (usize, u64) {
        (self.overlay.spill_segments(), self.overlay.spilled_bytes())
    }

    fn clear_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.history_bytes = 0;
    }

    /// Insert literal bytes at a logical offset, including the end of the file.
    pub fn insert(&mut self, offset: FileOffset, bytes: &[u8]) -> Result<(), Error> {
        self.replace_literal(offset, 0, bytes)
    }

    /// Atomically replace one checked range, allowing the byte length to change.
    pub fn replace_literal(
        &mut self,
        offset: FileOffset,
        removed: u64,
        bytes: &[u8],
    ) -> Result<(), Error> {
        if removed == bytes.len() as u64 && removed != 0 {
            return self.overwrite(offset, bytes);
        }
        if bytes.len() > MAX_EDIT_BYTES {
            return Err(Error::LimitExceeded {
                resource: "literal insertion span",
                limit: MAX_EDIT_BYTES,
            });
        }
        self.splice(
            offset,
            removed,
            bytes.len() as u64,
            Origin::Literal {
                bytes: Arc::from(bytes),
                start: 0,
                hex_append: false,
            },
            bytes.len(),
        )
    }

    pub(crate) fn append_hex_cell(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.splice(
            FileOffset::new(self.len),
            0,
            bytes.len() as u64,
            Origin::Literal {
                bytes: Arc::from(bytes),
                start: 0,
                hex_append: true,
            },
            bytes.len(),
        )
    }

    /// Only retract a whole typed cell that is still at the end. A word
    /// appended after an unpaired byte includes its own alignment byte.
    pub(crate) fn retract_hex_cell(&mut self, at: u64, width: u64) -> Result<bool, Error> {
        let Some(last) = self.layout.pieces.last() else {
            return Ok(false);
        };
        let Origin::Literal {
            bytes,
            start: 0,
            hex_append: true,
        } = &last.origin
        else {
            return Ok(false);
        };
        if self.len.checked_sub(at) != Some(width)
            || self.len - last.start != bytes.len() as u64
            || !(at == last.start || (width == 2 && bytes.len() == 3))
        {
            return Ok(false);
        }
        self.truncate(FileOffset::new(last.start))?;
        Ok(true)
    }

    /// Atomically apply non-overlapping reviewed replacements as one undo/redo
    /// command. Every range is validated against the same starting revision;
    /// any source, allocation-policy, or history-limit error leaves the
    /// document and its prior redo chain unchanged.
    pub fn replace_many_literal(
        &mut self,
        replacements: &[LiteralReplacement],
    ) -> Result<bool, Error> {
        if replacements.is_empty() {
            return Ok(false);
        }
        if self.undo.len() >= MAX_HISTORY_ENTRIES {
            return Err(Error::LimitExceeded {
                resource: "undo/redo command count",
                limit: MAX_HISTORY_ENTRIES,
            });
        }
        let next_generation = self.next_generation()?;
        let mut order: Vec<_> = replacements.iter().collect();
        order.sort_unstable_by_key(|replacement| replacement.offset);
        let mut previous_start = None;
        let mut previous_end = 0;
        let mut final_len = self.len;
        for replacement in &order {
            self.check_range(replacement.offset, replacement.removed)?;
            if replacement.bytes.len() > MAX_EDIT_BYTES {
                return Err(Error::LimitExceeded {
                    resource: "literal insertion span",
                    limit: MAX_EDIT_BYTES,
                });
            }
            let start = replacement.offset.get();
            if previous_start == Some(start) || start < previous_end {
                return Err(Error::Analysis(
                    "reviewed replacement ranges overlap or share an offset".into(),
                ));
            }
            previous_start = Some(start);
            previous_end = start
                .checked_add(replacement.removed)
                .ok_or(Error::OutOfBounds {
                    offset: start,
                    length: replacement.removed,
                    document_len: self.len,
                })?;
            final_len = final_len
                .checked_sub(replacement.removed)
                .and_then(|length| length.checked_add(replacement.bytes.len() as u64))
                .ok_or(Error::OutOfBounds {
                    offset: start,
                    length: replacement.bytes.len() as u64,
                    document_len: self.len,
                })?;
        }
        if self.map_batch(&order) {
            return self.replace_mapped(&order, final_len);
        }
        let previous_undo = std::mem::take(&mut self.undo);
        let previous_redo = std::mem::take(&mut self.redo);
        let previous_history_bytes = self.history_bytes;
        let previous_generation = self.generation;
        self.history_bytes = 0;
        // Intermediate revisions are private staging details. Reserving only
        // the final generation lets a batch remain one observable command.
        self.generation = 0;
        for replacement in order.into_iter().rev() {
            if let Err(error) =
                self.replace_literal(replacement.offset, replacement.removed, &replacement.bytes)
            {
                self.rollback_batch(
                    previous_undo,
                    previous_redo,
                    previous_history_bytes,
                    previous_generation,
                );
                return Err(error);
            }
        }
        if self.undo.is_empty() {
            self.undo = previous_undo;
            self.redo = previous_redo;
            self.history_bytes = previous_history_bytes;
            self.generation = previous_generation;
            return Ok(false);
        }
        debug_assert_eq!(self.len, final_len);
        let staged = std::mem::take(&mut self.undo).into_boxed_slice();
        let batch = Edit::Batch(staged);
        let retained_history_bytes = previous_history_bytes.saturating_sub(
            previous_redo
                .iter()
                .fold(0, |total, edit| total.saturating_add(edit.payload_bytes())),
        );
        let history_bytes = retained_history_bytes.saturating_add(batch.payload_bytes());
        if history_bytes > MAX_HISTORY_BYTES {
            self.undo.push(batch);
            self.rollback_batch(
                previous_undo,
                previous_redo,
                previous_history_bytes,
                previous_generation,
            );
            return Err(Error::LimitExceeded {
                resource: "undo/redo payload bytes",
                limit: MAX_HISTORY_BYTES,
            });
        }
        self.undo = previous_undo;
        self.redo = previous_redo;
        self.record(batch, history_bytes, next_generation);
        Ok(true)
    }

    /// Insert a run of indistinguishable bytes without allocating its length.
    pub fn insert_fill(&mut self, offset: FileOffset, length: u64, byte: u8) -> Result<(), Error> {
        self.splice(offset, 0, length, Origin::Fill(byte), 0)
    }

    /// Remove a checked half-open range. Removing an empty range is a no-op.
    pub fn delete(&mut self, offset: FileOffset, length: u64) -> Result<(), Error> {
        self.splice(offset, length, 0, Origin::Fill(0), 0)
    }

    /// Stage a shorter logical length without writing the backing source.
    pub fn truncate(&mut self, length: FileOffset) -> Result<(), Error> {
        self.check_range(length, 0)?;
        self.delete(length, self.len - length.get())
    }

    pub(crate) fn stage_pattern(
        &mut self,
        range: crate::formats::FileRange,
        pattern: crate::BlockPattern,
    ) -> Result<(), Error> {
        self.check_range(range.offset, range.len)?;
        if range.len == 0 {
            return Ok(());
        }
        let at = range.offset.get();
        let bytes: Arc<[u8]> = Arc::from(pattern.bytes());
        let after = self.layout.with_pattern(at, at + range.len, bytes)?;
        self.commit_splice(at, range.len, range.len, after, pattern.bytes().len())
    }

    /// Replace a range by the random bytes of a seed as one edit.
    pub(crate) fn stage_random(
        &mut self,
        range: crate::formats::FileRange,
        seed: u64,
    ) -> Result<(), Error> {
        self.check_range(range.offset, range.len)?;
        if range.len == 0 {
            return Ok(());
        }
        let at = range.offset.get();
        let after = self
            .layout
            .with_replacement(at, at + range.len, |start, source| Origin::Random {
                seed,
                start,
                source,
            })?;
        self.commit_splice(at, range.len, range.len, after, 0)
    }

    pub(crate) fn stage_snapshot(
        &mut self,
        offset: FileOffset,
        snapshot: Arc<dyn EditSnapshot>,
        insert: bool,
    ) -> Result<(), Error> {
        let len = snapshot.len();
        if insert {
            return self.splice(
                offset,
                0,
                len,
                Origin::Snapshot {
                    snapshot,
                    start: 0,
                    source: None,
                },
                0,
            );
        }
        self.check_range(offset, len)?;
        let at = offset.get();
        let after = self
            .layout
            .with_replacement(at, at + len, |start, source| Origin::Snapshot {
                snapshot: Arc::clone(&snapshot),
                start,
                source,
            })?;
        self.commit_splice(at, len, len, after, 0)
    }

    fn splice(
        &mut self,
        offset: FileOffset,
        removed_len: u64,
        inserted_len: u64,
        origin: Origin,
        literal_bytes: usize,
    ) -> Result<(), Error> {
        self.check_range(offset, removed_len)?;
        if removed_len == 0 && inserted_len == 0 {
            return Ok(());
        }
        (self.len - removed_len)
            .checked_add(inserted_len)
            .ok_or(Error::OutOfBounds {
                offset: offset.get(),
                length: inserted_len,
                document_len: self.len,
            })?;
        let at = offset.get();
        let after = self.layout.splice(at, removed_len, inserted_len, origin)?;
        self.commit_splice(at, removed_len, inserted_len, after, literal_bytes)
    }

    fn commit_splice(
        &mut self,
        at: u64,
        removed_len: u64,
        inserted_len: u64,
        after: Layout,
        literal_bytes: usize,
    ) -> Result<(), Error> {
        if self.map_splice(removed_len) {
            return self.splice_mapped(at, removed_len, inserted_len, after, literal_bytes, None);
        }
        let removed_patches = self.patches_in(at..at + removed_len)?;
        self.commit_edit(Edit::Splice(Splice {
            offset: at,
            removed_len,
            inserted_len,
            before: Arc::clone(&self.layout),
            after: Arc::new(after),
            removed_patches,
            inserted_patches: Vec::new(),
            literal_bytes,
        }))
    }

    /// Give each of these ranges of `plan` its original bytes again, as one step of
    /// Undo. Ranges behind one of another length move.
    pub(crate) fn take_back(
        &mut self,
        plan: &patch::PatchPlan,
        chosen: &std::collections::BTreeSet<usize>,
    ) -> Result<bool, Error> {
        plan.validate(self)?;
        let first = self.undo.len();
        let mut result = Ok(());
        // From the end, so that the places of the others stay valid.
        for change in chosen.iter().rev().filter_map(|&at| plan.ranges().get(at)) {
            let original = change.original;
            result = self.splice(
                change.current.offset,
                change.current.len,
                original.len,
                Origin::Source(original.offset.get()),
                0,
            );
            if result.is_err() {
                break;
            }
        }
        if let Err(error) = result {
            while self.undo.len() > first {
                self.undo()?;
            }
            self.forget_undone();
            return Err(error);
        }
        self.join_edits(first);
        Ok(self.undo.len() > first)
    }

    /// Restore one byte to the backing source value for this transaction.
    ///
    /// This removes that byte's pending replacement rather than undoing the
    /// last command. The restoration itself can be undone/redone. An unchanged
    /// source-backed byte preserves history and generation. An inserted byte
    /// has no source origin until save establishes a new baseline. Source
    /// failures leave the entire transaction unchanged.
    pub fn restore_byte(&mut self, offset: FileOffset) -> Result<(), Error> {
        self.check_range(offset, 1)?;
        let source = self
            .layout
            .source_offset(offset.get())
            .ok_or(Error::NoSourceOrigin)?;
        if self.layout.is_modified(offset.get()) {
            // Restore the original extent under a replacement piece.
            Self::read_source_exact(&mut self.source, source, &mut [0])?;
            return self.splice(offset, 1, 1, Origin::Source(source), 0);
        }
        let Some(_) = self.overlay.get(offset.get())? else {
            return Ok(());
        };
        // Ensure the original byte remains readable before exposing it again.
        Self::read_source_exact(&mut self.source, source, &mut [0])?;
        self.commit_overwrite(
            offset.get(),
            StagedOverwrite {
                memory_len: self
                    .overlay
                    .memory_len()
                    .saturating_add_signed(self.overlay.memory_delta(offset.get(), None)),
                before: vec![self.overlay.slot(offset.get())],
                after: vec![None],
                changed: true,
            },
        )
    }

    /// Restore a complete character as one history entry, even when a
    /// structural change left its bytes in different source extents.
    pub(crate) fn restore_word(&mut self, offset: FileOffset) -> Result<(), Error> {
        self.check_range(offset, 2)?;
        let at = offset.get();
        let source = |pos| self.layout.source_offset(pos).ok_or(Error::NoSourceOrigin);
        let low = source(at)?;
        let high = source(at + 1)?;
        let mut original = [0; 2];
        Self::read_source_exact(&mut self.source, low, &mut original[..1])?;
        Self::read_source_exact(&mut self.source, high, &mut original[1..])?;
        if !self.layout.is_modified(at) && !self.layout.is_modified(at + 1) {
            return self.overwrite(offset, &original);
        }
        let layout = self.layout.splice(at, 1, 1, Origin::Source(low))?.splice(
            at + 1,
            1,
            1,
            Origin::Source(high),
        )?;
        self.commit_splice(at, 2, 2, layout, 0)
    }

    pub(crate) fn retain_high_digit_and_restore_previous(
        &mut self,
        offset: FileOffset,
        digit: u8,
    ) -> Result<(), Error> {
        let Some(previous) = offset.get().checked_sub(1) else {
            return Ok(());
        };
        let start = FileOffset::new(previous);
        self.check_range(start, 2)?;
        let source = self
            .layout
            .source_offset(previous)
            .ok_or(Error::NoSourceOrigin)?;
        let mut original = [0];
        Self::read_source_exact(&mut self.source, source, &mut original)?;
        let mut baseline = [0];
        self.read_baseline(offset, &mut baseline)?;
        let current = self.overlay.get(offset.get())?.unwrap_or(baseline[0]);
        let replacement = (digit << 4) | (current & 0x0f);
        if !self.layout.is_modified(previous) {
            return self.overwrite(start, &[original[0], replacement]);
        }

        // The preceding byte may have a replacement piece. Restore its source
        // origin and change the adjacent overlay as one same-length edit.
        let layout = self.layout.splice(previous, 1, 1, Origin::Source(source))?;
        if self.map_splice(2)
            || (self.overlay.can_spill()
                && self.overlay.memory_len() == self.overlay.memory_limit())
        {
            return self.splice_mapped(
                previous,
                2,
                2,
                layout,
                0,
                (replacement != baseline[0]).then_some((offset.get(), replacement)),
            );
        }
        let removed_patches = self.patches_in(previous..previous + 2)?;
        let inserted_patches: Vec<_> = (replacement != baseline[0])
            .then_some((offset.get(), replacement))
            .into_iter()
            .collect();
        if self.overlay.memory_len() - removed_patches.len() + inserted_patches.len()
            > MAX_PENDING_BYTES
        {
            return Err(Error::LimitExceeded {
                resource: "pending edited bytes",
                limit: MAX_PENDING_BYTES,
            });
        }
        self.commit_edit(Edit::Splice(Splice {
            offset: previous,
            removed_len: 2,
            inserted_len: 2,
            before: Arc::clone(&self.layout),
            after: Arc::new(layout),
            removed_patches,
            inserted_patches,
            literal_bytes: 0,
        }))
    }

    /// Undo one pending command. Returns false when no command can be undone.
    pub fn undo(&mut self) -> Result<bool, Error> {
        if self.undo.is_empty() {
            return Ok(false);
        }
        let generation = self.next_generation()?;
        if let Some(edit) = self.undo.last_mut() {
            edit.prepare(&self.overlay, false)?;
        }
        if let Some(mut edit) = self.undo.pop() {
            self.apply_edit(&mut edit, false);
            self.redo.push(edit);
        }
        self.recent_overwrite = None;
        self.generation = generation;
        Ok(true)
    }

    pub(crate) fn next_history_changes_layout(&self, redo: bool) -> bool {
        let history = if redo { &self.redo } else { &self.undo };
        history.last().is_some_and(Edit::changes_layout)
    }

    /// Reapply one undone command. Returns false when redo history is empty.
    pub fn redo(&mut self) -> Result<bool, Error> {
        if self.redo.is_empty() {
            return Ok(false);
        }
        let generation = self.next_generation()?;
        if let Some(edit) = self.redo.last_mut() {
            edit.prepare(&self.overlay, true)?;
        }
        if let Some(mut edit) = self.redo.pop() {
            self.apply_edit(&mut edit, true);
            self.undo.push(edit);
        }
        self.recent_overwrite = None;
        self.generation = generation;
        Ok(true)
    }

    /// The number of steps that Undo can take.
    pub(crate) fn edit_count(&self) -> usize {
        self.undo.len()
    }

    /// Bytes of the saved file, without the pending changes.
    pub(crate) fn read_source(&mut self, offset: FileOffset, out: &mut [u8]) -> Result<(), Error> {
        Self::read_source_exact(&mut self.source, offset.get(), out)
    }

    /// Take back pending changes of a range that no edit has moved.
    pub(crate) fn restore_source(&mut self, offset: FileOffset, length: u64) -> Result<(), Error> {
        self.splice(offset, length, length, Origin::Source(offset.get()), 0)
    }

    /// Make all edits from `first` on one step of Undo. An edit that moved
    /// pending bytes to the disk stays a step of its own, because its Undo needs
    /// the state right after it.
    pub(crate) fn join_edits(&mut self, first: usize) {
        let moved = |edit: &Edit| matches!(edit, Edit::Exchange(_) | Edit::Mapped(_));
        let first = self
            .undo
            .iter()
            .rposition(moved)
            .map_or(first, |last| first.max(last + 1));
        if self.undo.len() < first.saturating_add(2) {
            return;
        }
        // Later calls add to the same step, so it does not nest.
        let mut edits = self.undo.split_off(first);
        let joined = match edits.first_mut() {
            Some(Edit::Joined(joined)) => {
                let mut joined = std::mem::take(joined);
                joined.extend(edits.drain(1..));
                joined
            }
            _ => edits,
        };
        self.undo.push(Edit::Joined(joined));
        self.recent_overwrite = None;
    }

    /// Drop the edits that Redo would make again.
    pub(crate) fn forget_undone(&mut self) {
        let undone = std::mem::take(&mut self.redo);
        self.history_bytes = self
            .history_bytes
            .saturating_sub(undone.iter().map(Edit::payload_bytes).sum());
    }

    /// Discard all pending edits and history without writing the source.
    pub fn discard(&mut self) {
        if self.is_dirty() {
            self.invalidate_generation();
        }
        self.clear_transaction();
    }

    /// Adopt backing bytes after a platform adapter has completed persistence.
    ///
    /// Callers must supply the successfully persisted logical document. This
    /// method does not itself perform or report filesystem writes. The bytes
    /// from before saved edits are at new places then, see
    /// [`Self::saved_edits_after_save`].
    pub fn rebase(&mut self, source: S) {
        self.saved_edits = self.saved_edits.take().map(|_| SavedEdits::default());
        self.source_len = source.len();
        self.source = source;
        self.clear_transaction();
        self.invalidate_generation();
    }

    /// Read the same persisted bytes through another source, for example after
    /// a change of the file's metadata. Everything derived from the bytes stays
    /// valid, and so do the pending edits.
    pub fn refresh_source(&mut self, source: S) {
        debug_assert_eq!(self.source_len, source.len());
        self.source = source;
    }

    /// Copy overwritten ranges at their current logical offsets.
    ///
    /// Consumers reconstructing a source file from these patches must first
    /// check `has_structural_edits()`. A structurally edited file can be
    /// exported in full through bounded logical reads.
    ///
    /// Without an attached store the total byte payload is at most
    /// [`MAX_PENDING_BYTES`]. This review snapshot allocates only in
    /// proportion to pending edits, never file size. Spilled edits are read
    /// back from the store, so the call can fail.
    pub fn patches(&self) -> Result<Vec<Patch>, Error> {
        let mut patches: Vec<Patch> = Vec::new();
        self.overlay.for_each(0..self.len, |offset, byte| {
            if let Some(previous) = patches.last_mut()
                && previous
                    .offset
                    .get()
                    .checked_add(previous.bytes.len() as u64)
                    == Some(offset)
            {
                previous.bytes.push(byte);
                return;
            }
            patches.push(Patch {
                offset: FileOffset::new(offset),
                bytes: vec![byte],
            });
        })?;
        Ok(patches)
    }

    fn commit_edit(&mut self, mut edit: Edit) -> Result<(), Error> {
        if edit.changes_layout() && !self.source.supports_structural_edits() {
            return Err(Error::Unavailable(
                "This source supports in-place overwrites only",
            ));
        }
        let history_bytes = self.reserve_history(edit.payload_bytes())?;
        let generation = self.next_generation()?;
        self.apply_edit(&mut edit, true);
        self.record(edit, history_bytes, generation);
        Ok(())
    }

    fn reserve_history(&self, payload: usize) -> Result<usize, Error> {
        let retained_history_bytes =
            self.history_bytes - self.redo.iter().map(Edit::payload_bytes).sum::<usize>();
        let history_bytes = retained_history_bytes.saturating_add(payload);
        if history_bytes > MAX_HISTORY_BYTES {
            return Err(Error::LimitExceeded {
                resource: "undo/redo payload bytes",
                limit: MAX_HISTORY_BYTES,
            });
        }
        if self.undo.len() >= MAX_HISTORY_ENTRIES {
            return Err(Error::LimitExceeded {
                resource: "undo/redo command count",
                limit: MAX_HISTORY_ENTRIES,
            });
        }
        Ok(history_bytes)
    }

    fn record(&mut self, edit: Edit, history_bytes: usize, generation: u64) {
        self.recent_overwrite = None;
        self.undo.push(edit);
        // Only a committed branch can retire the last dormant index. During
        // batch staging the original stacks are held by the caller.
        if self.redo.iter().any(Edit::needs_store)
            && !self.overlay.is_spilled()
            && !self.undo.iter().any(Edit::needs_store)
        {
            self.overlay.release_store();
        }
        self.redo.clear();
        self.history_bytes = history_bytes;
        self.generation = generation;
    }

    pub(crate) fn check_range(&self, offset: FileOffset, length: u64) -> Result<(), Error> {
        match offset.get().checked_add(length) {
            Some(end) if end <= self.len => Ok(()),
            _ => Err(Error::OutOfBounds {
                offset: offset.get(),
                length,
                document_len: self.len,
            }),
        }
    }

    fn read_baseline(&mut self, offset: FileOffset, out: &mut [u8]) -> Result<(), Error> {
        Self::read_pieces(&self.layout, &mut self.source, offset, out)
    }

    fn read_pieces(
        layout: &Layout,
        source: &mut impl ByteSource,
        offset: FileOffset,
        out: &mut [u8],
    ) -> Result<(), Error> {
        let mut start = offset.get();
        let mut capacity = out;
        for piece in &layout.pieces[layout.first_piece(start)..] {
            if capacity.is_empty() {
                break;
            }
            let count = (piece.end - start).min(capacity.len() as u64) as usize;
            let relative = start - piece.start;
            let (target, remaining) = capacity.split_at_mut(count);
            match &piece.origin {
                Origin::Source(origin) | Origin::CopiedSource(origin) => {
                    Self::read_source_exact(source, origin + relative, target)?
                }
                Origin::Fill(byte) => target.fill(*byte),
                Origin::Pattern { bytes, phase, .. } => {
                    let at = pattern_phase(*phase, relative, bytes.len());
                    for (out, byte) in target
                        .iter_mut()
                        .zip(bytes[at..].iter().chain(bytes.iter().cycle()))
                    {
                        *out = *byte;
                    }
                }
                Origin::Literal { bytes, start, .. } => {
                    let at = start + relative as usize;
                    target.copy_from_slice(&bytes[at..at + count]);
                }
                Origin::Random { seed, start, .. } => {
                    random::fill(*seed, start + relative, target);
                }
                Origin::Snapshot {
                    snapshot, start, ..
                } => {
                    snapshot.read_exact_at(FileOffset::new(start + relative), target)?;
                }
            }
            start += count as u64;
            capacity = remaining;
        }
        debug_assert!(capacity.is_empty());
        Ok(())
    }

    fn read_source_exact(
        source: &mut impl ByteSource,
        offset: u64,
        out: &mut [u8],
    ) -> Result<(), Error> {
        let mut completed = 0;
        while completed < out.len() {
            let next = FileOffset::new(offset + completed as u64);
            let read = source.read_at(next, &mut out[completed..])?;
            if read == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "source ended before its declared length",
                )
                .into());
            }
            if read > out.len() - completed {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "source returned an invalid read length",
                )
                .into());
            }
            completed += read;
        }
        Ok(())
    }

    fn apply_edit(&mut self, edit: &mut Edit, forward: bool) {
        match edit {
            Edit::Exchange(exchange) => exchange.apply(&mut self.overlay, forward),
            Edit::Mapped(edit) => {
                edit.exchange.apply(&mut self.overlay, forward);
                self.layout = Arc::clone(if forward { &edit.after } else { &edit.before });
                self.len = self.layout.len();
            }
            Edit::Overwrite(edit) if forward => {
                for (index, &value) in edit.after.iter().enumerate() {
                    self.overlay.set(edit.offset + index as u64, value);
                }
            }
            Edit::Overwrite(edit) => {
                for (index, &slot) in edit.before.iter().enumerate() {
                    self.overlay.restore_slot(edit.offset + index as u64, slot);
                }
            }
            Edit::Splice(edit) => self.apply_splice(edit, forward),
            Edit::Move(edits) => {
                let [first, second] = if forward { [0, 1] } else { [1, 0] };
                self.apply_splice(&edits[first], forward);
                self.apply_splice(&edits[second], forward);
            }
            Edit::Batch(edits) => self.apply_edits(edits, forward),
            Edit::Joined(edits) => self.apply_edits(edits, forward),
        }
    }

    fn apply_edits(&mut self, edits: &mut [Edit], forward: bool) {
        if forward {
            for edit in edits {
                self.apply_edit(edit, true);
            }
        } else {
            for edit in edits.iter_mut().rev() {
                self.apply_edit(edit, false);
            }
        }
    }

    fn rollback_batch(
        &mut self,
        previous_undo: Vec<Edit>,
        previous_redo: Vec<Edit>,
        previous_history_bytes: usize,
        previous_generation: u64,
    ) {
        let mut staged = std::mem::take(&mut self.undo);
        for edit in staged.iter_mut().rev() {
            self.apply_edit(edit, false);
        }
        self.undo = previous_undo;
        self.redo = previous_redo;
        self.history_bytes = previous_history_bytes;
        self.recent_overwrite = None;
        self.generation = previous_generation;
    }

    fn apply_splice(&mut self, edit: &Splice, forward: bool) {
        let (removed, inserted, layout, patches) = if forward {
            (
                edit.removed_len,
                edit.inserted_len,
                &edit.after,
                &edit.inserted_patches,
            )
        } else {
            (
                edit.inserted_len,
                edit.removed_len,
                &edit.before,
                &edit.removed_patches,
            )
        };
        let memory = self.overlay.memory_mut();
        let mut tail = memory.split_off(&edit.offset);
        let old_end = edit.offset + removed;
        let new_end = edit.offset + inserted;
        for (at, byte) in tail.split_off(&old_end) {
            memory.insert(new_end + (at - old_end), byte);
        }
        memory.extend(patches.iter().copied());
        self.len = layout.len();
        self.layout = Arc::clone(layout);
    }

    fn next_generation(&self) -> Result<u64, Error> {
        self.generation
            .checked_add(1)
            .ok_or(Error::GenerationExhausted)
    }

    fn invalidate_generation(&mut self) {
        // Discard and rebasing must remain available even in the exhausted
        // state. Searches always reject MAX, so saturation cannot revive one.
        self.generation = self.generation.saturating_add(1);
        self.recent_overwrite = None;
    }

    fn clear_transaction(&mut self) {
        self.len = self.source_len;
        self.layout = Arc::new(Layout::original(self.len));
        self.overlay.clear();
        self.clear_history();
    }
}

/// The checked effect of one overwrite, before it is committed.
struct StagedOverwrite {
    before: Vec<Slot>,
    after: Vec<Option<u8>>,
    changed: bool,
    /// Memory entries of the overlay after the overwrite.
    memory_len: usize,
}

const STORE_IN_USE: &str = "The pending edits or their history still use this store";
