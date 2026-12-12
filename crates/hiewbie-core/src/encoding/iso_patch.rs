//! Bounded, revision-checked replacement of decoded ISO-2022-JP text.

use crate::formats::FileRange;
use crate::{
    ByteSource, Document, DocumentRevision, Error, FileOffset, LiteralReplacement, MAX_READ_BYTES,
};

use super::{DecodeStatus, DecodedUnit, Decoder, DecoderIndexPosition, DecoderSeek, EncodingId};

const MAX_SOURCE_BYTES: u64 = 16_384;
const MAX_REPLACEMENT_TEXT_BYTES: usize = 4096;
const SUFFIX_PROBE_BYTES: u64 = 16;

/// A state change emitted at an offset within the complete replacement bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IsoPatchTransition {
    pub replacement_offset: usize,
    pub designation: [u8; 3],
}

#[derive(Debug)]
pub enum IsoPatchProgress {
    Indexing(DecoderIndexPosition),
    Reading { read: usize, total: usize },
    Ready(IsoPatchPreview),
}

/// A reviewable edit bound to the exact logical document that was inspected.
#[derive(Debug)]
pub struct IsoPatchPreview {
    revision: DocumentRevision,
    range: FileRange,
    bytes: Vec<u8>,
    transitions: Vec<IsoPatchTransition>,
}

impl IsoPatchPreview {
    pub fn range(&self) -> FileRange {
        self.range
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn transitions(&self) -> &[IsoPatchTransition] {
        &self.transitions
    }

    pub fn length_change(&self) -> i64 {
        self.bytes.len() as i64 - self.range.len as i64
    }

    /// Apply one undoable edit after the caller has reviewed the preview.
    pub fn apply<S: ByteSource>(&self, document: &mut Document<S>) -> Result<(), Error> {
        check_revision(&self.revision, document)?;
        document.replace_literal(self.range.offset, self.range.len, &self.bytes)
    }

    pub(crate) fn checked_replacement<S: ByteSource>(
        &self,
        document: &Document<S>,
    ) -> Result<LiteralReplacement, Error> {
        check_revision(&self.revision, document)?;
        Ok(LiteralReplacement {
            offset: self.range.offset,
            removed: self.range.len,
            bytes: self.bytes.clone(),
        })
    }
}

/// Prepare decoder context and read the selected bytes without modifying them.
/// Drop the draft to cancel. Completed decoder checkpoints remain reusable.
#[derive(Debug)]
pub struct IsoPatchDraft {
    id: EncodingId,
    revision: DocumentRevision,
    range: FileRange,
    read_start: u64,
    end: u64,
    read_end: u64,
    text: String,
    seek: DecoderSeek,
    decoder: Option<Decoder>,
    source: Vec<u8>,
}

impl IsoPatchDraft {
    /// Only the ISO-2022-JP profile supports this checked editing route.
    pub fn supports_encoding(id: EncodingId) -> bool {
        super::multibyte::is_stateful(id.profile().backend)
    }

    /// Interpret the hexadecimal physical coordinates entered in the patch form.
    pub fn parse_range(offset: &str, length: &str) -> Result<FileRange, Error> {
        fn hex_number(input: &str) -> Result<u64, Error> {
            const INVALID: Error =
                Error::InvalidPattern("Enter an unsigned hexadecimal offset and length");
            let input = input.trim();
            let digits = input
                .strip_prefix("0x")
                .or_else(|| input.strip_prefix("0X"))
                .unwrap_or(input);
            if digits.len() > 16 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(INVALID);
            }
            u64::from_str_radix(digits, 16).map_err(|_| INVALID)
        }

        Ok(FileRange {
            offset: FileOffset::new(hex_number(offset)?),
            len: hex_number(length)?,
        })
    }

    pub fn begin<S: ByteSource>(
        document: &Document<S>,
        id: EncodingId,
        range: FileRange,
        text: String,
    ) -> Result<Self, Error> {
        if !Self::supports_encoding(id) {
            return Err(Error::Unavailable("This patch requires ISO-2022-JP"));
        }
        if range.len > MAX_SOURCE_BYTES || text.len() > MAX_REPLACEMENT_TEXT_BYTES {
            return Err(Error::InvalidPattern(
                "ISO-2022-JP patch range or replacement is too large",
            ));
        }
        let end = range
            .offset
            .get()
            .checked_add(range.len)
            .filter(|&end| end <= document.len())
            .ok_or(Error::OutOfBounds {
                offset: range.offset.get(),
                length: range.len,
                document_len: document.len(),
            })?;
        let read_end = end.saturating_add(SUFFIX_PROBE_BYTES).min(document.len());
        Ok(Self {
            id,
            revision: document.revision()?,
            range,
            read_start: range.offset.get().saturating_sub(3),
            end,
            read_end,
            text,
            seek: DecoderSeek::default(),
            decoder: None,
            source: Vec::new(),
        })
    }

    pub fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        budget: usize,
    ) -> Result<IsoPatchProgress, Error> {
        check_revision(&self.revision, document)?;
        let total = (self.read_end - self.read_start) as usize;
        if self.decoder.is_none() {
            self.decoder = self.seek.step(document, self.id, self.read_start, budget)?;
            if let Some(position) = self.seek.position(self.read_start) {
                return Ok(IsoPatchProgress::Indexing(position));
            }
            return Ok(IsoPatchProgress::Reading { read: 0, total });
        }
        if self.source.len() < total {
            let before = self.source.len();
            let count = (total - before).min(budget.min(MAX_READ_BYTES));
            let mut chunk = vec![0; count];
            let read =
                document.read_at(FileOffset::new(self.read_start + before as u64), &mut chunk)?;
            if read != count {
                return Err(Error::Analysis(
                    "ISO-2022-JP patch lost source bytes".into(),
                ));
            }
            self.source.extend_from_slice(&chunk);
            return Ok(IsoPatchProgress::Reading {
                read: self.source.len(),
                total,
            });
        }
        self.preview(document.len()).map(IsoPatchProgress::Ready)
    }

    fn preview(&self, len: u64) -> Result<IsoPatchPreview, Error> {
        let decoder = self.decoder.as_ref().expect("context was prepared");
        let start = self.range.offset.get();
        let eof = self.read_end == len;
        let original = probe(decoder.clone(), &self.source, start, self.end, eof)?;
        if let Some(preview) = self.build_at(decoder, &original, start, eof)? {
            return Ok(preview);
        }
        // Two adjacent designations would invalidate the first. When a legal
        // designation immediately precedes the requested range, include it in
        // the reviewed span and establish any required states inside the splice.
        if let Some(previous) = original.prefix.last()
            && previous.status == DecodeStatus::Control
            && previous.source == (self.read_start..start)
            && start - self.read_start == 3
        {
            let expanded = probe(
                decoder.clone(),
                &self.source,
                self.read_start,
                self.end,
                eof,
            )?;
            if let Some(preview) = self.build_at(decoder, &expanded, self.read_start, eof)? {
                return Ok(preview);
            }
        }
        Err(Error::InvalidPattern(
            "The patch changes an untouched ISO-2022-JP unit",
        ))
    }

    fn build_at(
        &self,
        decoder: &Decoder,
        original: &Probe,
        start: u64,
        eof: bool,
    ) -> Result<Option<IsoPatchPreview>, Error> {
        let prefix = &self.source[..(start - self.read_start) as usize];
        let suffix = &self.source[(self.end - self.read_start) as usize..];
        let mut bytes = Vec::new();
        let mut transitions = Vec::new();
        let mut mode = original.before_mode;
        for ch in self.text.chars() {
            let (next_mode, payload, width) = payload(self.id, mode, ch)?;
            if next_mode != mode {
                designate(&mut bytes, &mut transitions, next_mode);
                mode = next_mode;
            }
            bytes.extend_from_slice(&payload[..width]);
        }
        if !preserves(
            decoder,
            original,
            start,
            eof,
            (prefix, suffix),
            &bytes,
            &self.text,
        )? {
            if mode == original.after_mode || suffix.is_empty() {
                return Ok(None);
            }
            designate(&mut bytes, &mut transitions, original.after_mode);
            if !preserves(
                decoder,
                original,
                start,
                eof,
                (prefix, suffix),
                &bytes,
                &self.text,
            )? {
                return Ok(None);
            }
        }
        Ok(Some(IsoPatchPreview {
            revision: self.revision.clone(),
            range: FileRange {
                offset: FileOffset::new(start),
                len: self.end - start,
            },
            bytes,
            transitions,
        }))
    }
}

fn check_revision<S: ByteSource>(
    revision: &DocumentRevision,
    document: &Document<S>,
) -> Result<(), Error> {
    if !revision.matches(document) {
        return Err(Error::Analysis(
            "Document changed during ISO-2022-JP patch review".into(),
        ));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Ascii,
    Roman,
    Katakana,
    Jis,
}

impl Mode {
    fn of(decoder: &Decoder) -> Self {
        match decoder.iso_resume_state().0.designation() {
            Some([_, b'(', b'J']) => Self::Roman,
            Some([_, b'(', b'I']) => Self::Katakana,
            Some([_, b'$', _]) => Self::Jis,
            _ => Self::Ascii,
        }
    }

    fn designation(self) -> [u8; 3] {
        match self {
            Self::Ascii => *b"\x1b(B",
            Self::Roman => *b"\x1b(J",
            Self::Katakana => *b"\x1b(I",
            Self::Jis => *b"\x1b$B",
        }
    }
}

fn designate(bytes: &mut Vec<u8>, transitions: &mut Vec<IsoPatchTransition>, mode: Mode) {
    let designation = mode.designation();
    transitions.push(IsoPatchTransition {
        replacement_offset: bytes.len(),
        designation,
    });
    bytes.extend_from_slice(&designation);
}

fn payload(id: EncodingId, current: Mode, ch: char) -> Result<(Mode, [u8; 2], usize), Error> {
    match ch {
        '\u{001b}' | '\u{000e}' | '\u{000f}' => {
            return Err(Error::InvalidPattern(
                "ISO-2022-JP control bytes require Hex editing",
            ));
        }
        '¥' => return Ok((Mode::Roman, [b'\\', 0], 1)),
        '‾' => return Ok((Mode::Roman, [b'~', 0], 1)),
        '\u{ff61}'..='\u{ff9f}' => {
            return Ok((
                Mode::Katakana,
                [0x21 + (u32::from(ch) - 0xff61) as u8, 0],
                1,
            ));
        }
        ch if ch.is_ascii() => {
            let mode = if current == Mode::Roman && !matches!(ch, '\\' | '~') {
                current
            } else {
                Mode::Ascii
            };
            return Ok((mode, [ch as u8, 0], 1));
        }
        _ => {}
    }
    let bytes = super::encode(id, ch.encode_utf8(&mut [0; 4]))
        .map_err(|error| Error::Analysis(error.to_string()))?;
    if let [0x1b, b'$', b'B', high, low, 0x1b, b'(', b'B'] = bytes.as_slice() {
        return Ok((Mode::Jis, [*high, *low], 2));
    }
    Err(Error::InvalidPattern(
        "The replacement scalar has no exact ISO-2022-JP representation",
    ))
}

#[derive(Debug)]
struct Probe {
    decoder: Decoder,
    before_mode: Mode,
    after_mode: Mode,
    prefix: Vec<DecodedUnit>,
    suffix: Vec<DecodedUnit>,
    changed_text: String,
    changed_valid: bool,
}

fn probe(
    mut decoder: Decoder,
    bytes: &[u8],
    start: u64,
    end: u64,
    eof: bool,
) -> Result<Probe, Error> {
    let mut before_mode = Mode::of(&decoder);
    let mut after_mode = before_mode;
    let mut prefix = Vec::new();
    let mut suffix = Vec::new();
    let mut changed_text = String::new();
    let mut changed_valid = true;
    let mut read = 0;
    loop {
        let mut unit = None;
        let progress = decoder
            .feed_with(&bytes[read..], eof, 1, |value| unit = Some(value))
            .map_err(|error| Error::Analysis(error.to_string()))?;
        read += progress.consumed;
        let Some(mut unit) = unit else {
            break;
        };
        if unit.source.end <= start {
            before_mode = Mode::of(&decoder);
            after_mode = before_mode;
            prefix.push(unit);
        } else if unit.source.start >= end {
            unit.source = unit.source.start - end..unit.source.end - end;
            suffix.push(unit);
        } else if unit.source.start < start || unit.source.end > end {
            return Err(Error::InvalidPattern(
                "The patch splits an ISO-2022-JP source unit",
            ));
        } else {
            after_mode = Mode::of(&decoder);
            changed_valid &= unit.is_valid();
            if unit.status != DecodeStatus::Control {
                changed_text.push_str(unit.text.as_str());
            }
        }
        if progress.finished {
            break;
        }
    }
    Ok(Probe {
        decoder,
        before_mode,
        after_mode,
        prefix,
        suffix,
        changed_text,
        changed_valid,
    })
}

fn preserves(
    decoder: &Decoder,
    original: &Probe,
    start: u64,
    eof: bool,
    outside: (&[u8], &[u8]),
    replacement: &[u8],
    text: &str,
) -> Result<bool, Error> {
    let end = start
        .checked_add(replacement.len() as u64)
        .ok_or(Error::InvalidPattern("ISO-2022-JP patch offset overflow"))?;
    let (prefix, suffix) = outside;
    let mut candidate = Vec::with_capacity(prefix.len() + replacement.len() + suffix.len());
    candidate.extend_from_slice(prefix);
    candidate.extend_from_slice(replacement);
    candidate.extend_from_slice(suffix);
    let candidate = match probe(decoder.clone(), &candidate, start, end, eof) {
        Ok(candidate) => candidate,
        Err(Error::InvalidPattern(_)) => return Ok(false),
        Err(error) => return Err(error),
    };
    let (old_state, old_pending) = original.decoder.iso_resume_state();
    let (new_state, new_pending) = candidate.decoder.iso_resume_state();
    let same_resume = old_pending == new_pending
        && old_state.follows_escape() == new_state.follows_escape()
        && Mode::of(&original.decoder) == Mode::of(&candidate.decoder);
    Ok(candidate.changed_valid
        && candidate.changed_text == text
        && candidate.prefix == original.prefix
        && candidate.suffix == original.suffix
        && (eof || same_resume))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Editor, MemorySource};
    use std::{cell::Cell, io};

    fn document(bytes: &[u8]) -> Document<MemorySource> {
        Document::new(MemorySource::new(bytes.to_vec()))
    }

    fn id() -> EncodingId {
        EncodingId::resolve("iso-2022-jp").unwrap()
    }

    fn range(offset: u64, len: u64) -> FileRange {
        FileRange {
            offset: FileOffset::new(offset),
            len,
        }
    }

    fn content(document: &mut Document<MemorySource>) -> Vec<u8> {
        let mut bytes = vec![0; document.len() as usize];
        document.read_at(FileOffset::new(0), &mut bytes).unwrap();
        bytes
    }

    fn preview(
        document: &mut Document<MemorySource>,
        range: FileRange,
        text: &str,
    ) -> Result<IsoPatchPreview, Error> {
        let mut draft = IsoPatchDraft::begin(document, id(), range, text.to_owned())?;
        for _ in 0..128 {
            if let IsoPatchProgress::Ready(preview) = draft.step(document, 3)? {
                return Ok(preview);
            }
        }
        panic!("the small fixture must fit in the given steps");
    }

    #[test]
    fn replacing_inside_jis_restores_the_suffix_and_replays_reviewed_bytes() {
        let original = b"\x1b$B$\x22$\x24$\x26\x1b(BZ";
        let mut doc = document(original);
        let patch = preview(&mut doc, range(5, 2), "A").unwrap();
        assert_eq!(patch.range(), range(5, 2));
        assert_eq!(patch.bytes(), b"\x1b(BA\x1b$B");
        assert_eq!(patch.length_change(), 5);
        assert_eq!(
            patch.transitions(),
            [
                IsoPatchTransition {
                    replacement_offset: 0,
                    designation: *b"\x1b(B"
                },
                IsoPatchTransition {
                    replacement_offset: 4,
                    designation: *b"\x1b$B"
                },
            ]
        );
        assert!(!doc.is_dirty());
        patch.apply(&mut doc).unwrap();
        let patched = content(&mut doc);
        assert_eq!(&patched[..5], &original[..5]);
        assert_eq!(&patched[12..], &original[7..]);
        assert_eq!(
            super::super::decode(id(), &patched, 0)
                .unwrap()
                .iter()
                .map(|unit| unit.text.as_str())
                .collect::<String>(),
            "あAうZ"
        );
        assert!(doc.undo().unwrap());
        assert_eq!(content(&mut doc), original);
        assert!(doc.redo().unwrap());
        assert_eq!(content(&mut doc), patched);
    }

    #[test]
    fn insert_katakana_and_delete_without_changing_roman_suffix() {
        let original = b"\x1b(JY\\~\x1b(BZ";
        let mut doc = document(original);
        let patch = preview(&mut doc, range(4, 0), "ｱ").unwrap();
        assert_eq!(patch.bytes(), b"\x1b(I1\x1b(J");
        patch.apply(&mut doc).unwrap();
        let full = content(&mut doc);
        assert_eq!(&full[11..], &original[4..]);

        // The freshly inserted complete Katakana designation and scalar can be
        // removed together while retaining the following Roman state change.
        let delete = preview(&mut doc, range(4, 4), "").unwrap();
        assert!(delete.bytes().is_empty());
        delete.apply(&mut doc).unwrap();
        let shortened = content(&mut doc);
        assert_eq!(&shortened[4..], &full[8..]);
        assert!(doc.undo().unwrap());
        assert_eq!(content(&mut doc), full);
    }

    #[test]
    fn a_required_adjacent_designation_is_included_in_the_reviewed_span() {
        let original = b"pre\x1b$B$\x22$\x24\x1b(BZ";
        let mut doc = document(original);
        let patch = preview(&mut doc, range(6, 2), "A").unwrap();
        assert_eq!(patch.range(), range(3, 5));
        assert_eq!(patch.bytes(), b"A\x1b$B");
        assert_eq!(
            patch.transitions(),
            [IsoPatchTransition {
                replacement_offset: 1,
                designation: *b"\x1b$B"
            }]
        );
        assert_eq!(patch.length_change(), -1);
        patch.apply(&mut doc).unwrap();
        let patched = content(&mut doc);
        assert_eq!(&patched[..3], b"pre");
        assert_eq!(&patched[7..], &original[8..]);
    }

    #[test]
    fn mid_character_or_stale_previews_cannot_touch_bytes_or_history() {
        let original = b"\x1b$B$\x22$\x24\xff$\x26";
        let mut doc = document(original);
        let generation = doc.generation();
        assert!(preview(&mut doc, range(4, 1), "Z").is_err());
        assert!(preview(&mut doc, range(1, 1), "Z").is_err());
        assert!(preview(&mut doc, range(5, 1), "").is_err());
        assert_eq!(doc.generation(), generation);
        assert!(!doc.is_dirty());
        assert!(!doc.undo().unwrap());
        let patch = preview(&mut doc, range(5, 2), "え").unwrap();
        doc.overwrite(FileOffset::new(3), b"&").unwrap();
        let changed = content(&mut doc);
        let generation = doc.generation();
        assert!(patch.apply(&mut doc).is_err());
        assert_eq!(doc.generation(), generation);
        assert_eq!(content(&mut doc), changed);
        assert!(doc.undo().unwrap());
        assert_eq!(content(&mut doc), original);
    }

    #[test]
    fn a_checked_patch_preserves_the_bytes_and_ownership_of_malformed_neighbors() {
        let original = b"\x1b$B$\x22\xff$\x24\x1b(BZ\x1b(";
        let mut document = document(original);
        let patch = preview(&mut document, range(6, 2), "A").unwrap();
        assert_eq!(patch.range(), range(6, 2));
        assert_eq!(patch.bytes(), b"\x1b(BA");
        patch.apply(&mut document).unwrap();

        let patched = content(&mut document);
        assert_eq!(patched, b"\x1b$B$\x22\xff\x1b(BA\x1b(BZ\x1b(");
        let decoded = super::super::decode(id(), &patched, 0).unwrap();
        let invalid: Vec<_> = decoded.iter().filter(|unit| !unit.is_valid()).collect();
        assert_eq!(invalid.len(), 2);
        assert_eq!(invalid[0].source, 5..6);
        assert_eq!(invalid[0].status, DecodeStatus::Malformed);
        assert_eq!(invalid[1].source, 14..15);
        assert_eq!(invalid[1].status, DecodeStatus::Incomplete);
        let last = decoded.last().unwrap();
        assert_eq!(last.source, 15..16);
        assert_eq!(last.text.as_str(), "(");
        assert!(document.undo().unwrap());
        assert_eq!(content(&mut document), original);
    }

    #[test]
    fn a_distant_patch_reads_only_its_bounded_context_and_selection() {
        const BASE: u64 = (1 << 32) + 32;
        const SAMPLE: &[u8] = b"\x1b(BX\x1b$B$\x22$\x24$\x26\x1b(BZ";
        struct SparseProbe(Cell<usize>);
        impl ByteSource for SparseProbe {
            fn len(&self) -> u64 {
                1 << 40
            }

            fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<usize> {
                if offset.get() < BASE - 16 {
                    return Err(io::Error::other(
                        "the sparse patch must not scan the file prefix",
                    ));
                }
                self.0.set(self.0.get() + output.len());
                for (index, byte) in output.iter_mut().enumerate() {
                    let position = offset.get() + index as u64;
                    *byte = position
                        .checked_sub(BASE)
                        .and_then(|index| SAMPLE.get(index as usize))
                        .copied()
                        .unwrap_or(b'X');
                }
                Ok(output.len())
            }
        }
        let mut doc = Document::new(SparseProbe(Cell::new(0)));
        let mut draft =
            IsoPatchDraft::begin(&doc, id(), range(BASE + 9, 2), "Z".to_owned()).unwrap();
        let mut result = None;
        for _ in 0..8 {
            doc.source().0.set(0);
            let step = draft.step(&mut doc, 16).unwrap();
            assert!(doc.source().0.get() <= 16);
            if let IsoPatchProgress::Ready(plan) = step {
                result = Some(plan);
                break;
            }
        }
        let plan = result.unwrap();
        assert_eq!(plan.range(), range(BASE + 9, 2));
        assert_eq!(plan.bytes(), b"\x1b(BZ\x1b$B");
        assert!(!doc.is_dirty());

        let read = |doc: &mut Document<SparseProbe>, count: usize| {
            let mut bytes = vec![0; count];
            doc.read_at(FileOffset::new(BASE), &mut bytes).unwrap();
            bytes
        };
        plan.apply(&mut doc).unwrap();
        let patched = read(&mut doc, SAMPLE.len() + 5);
        assert_eq!(&patched[..9], &SAMPLE[..9]);
        assert_eq!(&patched[9..16], plan.bytes());
        assert_eq!(&patched[16..], &SAMPLE[11..]);
        assert!(doc.undo().unwrap());
        assert_eq!(read(&mut doc, SAMPLE.len()), SAMPLE);
        assert!(doc.redo().unwrap());
        assert_eq!(read(&mut doc, patched.len()), patched);
    }

    #[test]
    fn a_canceled_cold_patch_keeps_bounded_checkpoint_work_and_never_opens_an_edit() {
        const OFFSET: u64 = (1 << 32) + 32;
        const BUDGET: usize = 16;
        struct NoReset(Cell<usize>);
        impl ByteSource for NoReset {
            fn len(&self) -> u64 {
                1 << 40
            }

            fn read_at(&mut self, _: FileOffset, output: &mut [u8]) -> io::Result<usize> {
                self.0.set(self.0.get() + output.len());
                output.fill(b'A');
                Ok(output.len())
            }
        }
        let mut document = Document::new(NoReset(Cell::new(0)));
        let prepare = |document: &Document<NoReset>| {
            IsoPatchDraft::begin(document, id(), range(OFFSET, 1), "Z".to_owned()).unwrap()
        };
        let step = |document: &mut Document<NoReset>, draft: &mut IsoPatchDraft| {
            document.source().0.set(0);
            let IsoPatchProgress::Indexing(position) = draft.step(document, BUDGET).unwrap() else {
                panic!("a cold distant offset still requires context");
            };
            assert_eq!(position.target, OFFSET - 3);
            assert!(document.source().0.get() <= BUDGET);
            position.indexed_until
        };

        let mut canceled = prepare(&document);
        step(&mut document, &mut canceled);
        let reached = step(&mut document, &mut canceled);
        assert_eq!(reached, BUDGET as u64);
        drop(canceled);
        assert_eq!(document.generation(), 0);
        assert!(!document.is_dirty());
        assert!(!document.undo().unwrap());
        assert!(!document.redo().unwrap());

        let mut retry = prepare(&document);
        step(&mut document, &mut retry);
        assert_eq!(step(&mut document, &mut retry), reached + BUDGET as u64);
    }

    #[test]
    fn editor_stages_the_reviewed_patch_and_discards_the_whole_transaction() {
        let original = b"\x1b$B$\x22$\x24$\x26\x1b(BZ";
        let mut editor = Editor::new(document(original), false);
        let unchanged = preview(editor.document_mut(), range(5, 2), "い").unwrap();
        assert!(!editor.stage_iso_text_patch(&unchanged).unwrap());
        assert!(!editor.is_editing());
        let patch = preview(editor.document_mut(), range(5, 2), "A").unwrap();
        assert_eq!(content(editor.document_mut()), original);

        assert!(editor.stage_iso_text_patch(&patch).unwrap());
        assert!(editor.is_editing());
        assert_eq!(
            content(editor.document_mut()),
            b"\x1b$B$\x22\x1b(BA\x1b$B$\x26\x1b(BZ"
        );
        assert!(editor.stage_iso_text_patch(&patch).is_err());
        editor.dispatch(Command::DiscardEdit).unwrap();
        assert_eq!(content(editor.document_mut()), original);
        assert!(!editor.is_editing());
    }
}
