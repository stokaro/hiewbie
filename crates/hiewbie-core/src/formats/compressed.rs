//! Read-only ELF sections, NE segments, and LX pages in their own logical address spaces.

use flate2::{Decompress, FlushDecompress, Status};
use ruzstd::decoding::{BlockDecodingStrategy, FrameDecoder};
use std::fmt;
use std::io::Read as _;

use crate::{ByteSource, Document, FileOffset, MAX_READ_BYTES};

use super::{Executable, FileRange, FormatError};

pub const MAX_COMPRESSED_SECTION_INPUT: usize = 8 * 1024 * 1024;
pub const MAX_COMPRESSED_SECTION_OUTPUT: usize = 8 * 1024 * 1024;
pub const MAX_ZSTD_WINDOW: u64 = 8 * 1024 * 1024;
const MAX_DECODE_STEPS: usize = 16_384;

/// A section-relative decoded position. It cannot be used as a file offset.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LogicalOffset(u64);

impl LogicalOffset {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// A checked logical span. A LE/LX range may continue past its first page.
/// Raw provenance must be displayed separately.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LogicalLocation {
    pub section: usize,
    pub offset: LogicalOffset,
    pub len: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Compression {
    Zlib,
    Zstd,
    GnuZlib,
    NeIterated,
    LeIterated(u32),
    LxIterated(u32),
    LxExepack2(u32),
    LxSixPack(u32),
    Unknown(u32),
}

impl Compression {
    pub const fn is_lx_page(self) -> bool {
        matches!(
            self,
            Self::LxIterated(_) | Self::LxExepack2(_) | Self::LxSixPack(_)
        )
    }

    pub(crate) const fn is_linear_page(self) -> bool {
        matches!(self, Self::LeIterated(_)) || self.is_lx_page()
    }
}

impl fmt::Display for Compression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Zlib => f.write_str("ZLIB"),
            Self::Zstd => f.write_str("ZSTD"),
            Self::GnuZlib => f.write_str("GNU .zdebug ZLIB"),
            Self::NeIterated => f.write_str("NE iteration records"),
            Self::LeIterated(_) => f.write_str("LE iteration records"),
            Self::LxIterated(_) => f.write_str("EXEPACK:1"),
            Self::LxExepack2(_) => f.write_str("EXEPACK:2"),
            Self::LxSixPack(_) => f.write_str("OS/4 SixPack"),
            Self::Unknown(code) => write!(f, "unknown ({code})"),
        }
    }
}

/// A checked description of the stored bytes and declared decoded size.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CompressedSection {
    pub index: usize,
    pub encoding: Compression,
    pub section_header: FileRange,
    pub compression_header: FileRange,
    pub payload: FileRange,
    pub decoded_len: u64,
    pub decoded_alignment: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CompressedSectionRef {
    pub(crate) generation: u64,
    pub(crate) slice: FileRange,
    pub(crate) index: usize,
}

/// An owned, immutable decoded view with the source spans retained separately.
#[derive(Debug)]
pub struct DecodedSection {
    generation: u64,
    slice: FileRange,
    source: CompressedSection,
    bytes: Vec<u8>,
}

impl DecodedSection {
    pub const fn source(&self) -> CompressedSection {
        self.source
    }

    pub fn is_current(&self, generation: u64, image: &Executable) -> bool {
        generation != u64::MAX
            && self.generation == generation
            && image.generation == generation
            && self.slice == image.slice
    }

    pub const fn len(&self) -> usize {
        self.bytes.len()
    }

    pub const fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn read(&self, offset: LogicalOffset, count: usize) -> Option<&[u8]> {
        let start = usize::try_from(offset.get()).ok()?;
        self.bytes.get(start..start.checked_add(count)?)
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecodeProgress {
    pub input_read: u64,
    pub input_len: u64,
    pub output_ready: usize,
    pub output_len: u64,
}

enum Codec {
    // The size of the decoder depends on the backend that Cargo selects.
    Zlib(Box<Decompress>),
    Zstd(Box<FrameDecoder>),
}

/// A cancellable operation. A step reads at most MAX_READ_BYTES stored bytes
/// or advances one Zstandard block / bounded zlib input and output slices.
/// Dropping the job cancels it and discards private buffers.
pub struct DecodeSection {
    source: CompressedSection,
    generation: u64,
    slice: FileRange,
    input: Vec<u8>,
    output: Vec<u8>,
    codec: Option<Codec>,
    consumed: usize,
    steps: usize,
    done: bool,
}

impl fmt::Debug for DecodeSection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DecodeSection")
            .field("source", &self.source)
            .field("progress", &self.progress())
            .finish_non_exhaustive()
    }
}

impl DecodeSection {
    pub fn start(image: &Executable, reference: CompressedSectionRef) -> Result<Self, FormatError> {
        if image.generation == u64::MAX
            || reference.generation != image.generation
            || reference.slice != image.slice
        {
            return Err(FormatError::Unsupported("stale compressed byte selection"));
        }
        let source = image
            .compressed_sections()
            .iter()
            .find(|section| section.index == reference.index)
            .ok_or(FormatError::Unsupported(
                "no supported compression header for this section",
            ))?;
        Self::new(*source, image.generation, image.slice)
    }

    pub(crate) fn new(
        source: CompressedSection,
        generation: u64,
        slice: FileRange,
    ) -> Result<Self, FormatError> {
        if !slice.contains(source.payload.offset)
            || source
                .payload
                .end()
                .map_err(|_| invalid(source, "compressed span overflows"))?
                > slice
                    .end()
                    .map_err(|_| invalid(source, "selected image span overflows"))?
            || source.payload.len == 0
        {
            return Err(invalid(source, "compressed payload has no checked bytes"));
        }
        if matches!(source.encoding, Compression::Unknown(_)) {
            return Err(FormatError::Unsupported("ELF compression algorithm"));
        }
        Self::check_sizes(source)?;
        Ok(Self {
            source,
            generation,
            slice,
            input: Vec::new(),
            output: Vec::new(),
            codec: None,
            consumed: 0,
            steps: 0,
            done: false,
        })
    }

    pub(crate) fn check_sizes(source: CompressedSection) -> Result<(), FormatError> {
        if source.encoding == Compression::NeIterated
            && (source.payload.len > 65_536 || source.decoded_len > 65_536)
        {
            return Err(invalid(source, "invalid NE iteration extent"));
        }
        if let Compression::LeIterated(page_len)
        | Compression::LxIterated(page_len)
        | Compression::LxExepack2(page_len)
        | Compression::LxSixPack(page_len) = source.encoding
        {
            let page_len = u64::from(page_len);
            if page_len == 0
                || page_len > 65_536
                || source.payload.len > page_len
                || source.decoded_len > page_len
            {
                return Err(invalid(
                    source,
                    "invalid linear executable packed page extent",
                ));
            }
        }
        if source.payload.len > MAX_COMPRESSED_SECTION_INPUT as u64 {
            return Err(FormatError::Limit {
                resource: "compressed ELF section input bytes",
                limit: MAX_COMPRESSED_SECTION_INPUT,
            });
        }
        if source.decoded_len > MAX_COMPRESSED_SECTION_OUTPUT as u64 {
            return Err(FormatError::Limit {
                resource: "decoded ELF section output bytes",
                limit: MAX_COMPRESSED_SECTION_OUTPUT,
            });
        }
        Ok(())
    }

    pub fn is_current(&self, generation: u64, image: &Executable) -> bool {
        generation != u64::MAX
            && self.generation == generation
            && image.generation == generation
            && self.slice == image.slice
            && image.compressed_sections().contains(&self.source)
    }

    pub fn progress(&self) -> DecodeProgress {
        DecodeProgress {
            input_read: self.input.len() as u64,
            input_len: self.source.payload.len,
            output_ready: self.output.len(),
            output_len: self.source.decoded_len,
        }
    }

    /// Return owned contents only after length, stream end, and checksum checks.
    pub fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
    ) -> Result<Option<DecodedSection>, FormatError> {
        if self.generation == u64::MAX || document.generation() != self.generation {
            return Err(invalid(self.source, "compressed byte decode became stale"));
        }
        let slice_offset = self.slice.offset.get();
        self.advance(|at, buffer| {
            let at = FileOffset::new(slice_offset + at);
            if document.read_at(at, buffer)? != buffer.len() {
                return Err(FormatError::Invalid {
                    message: "short compressed payload read",
                    offset: at,
                });
            }
            Ok(())
        })
    }

    pub(crate) fn advance(
        &mut self,
        read: impl FnMut(u64, &mut [u8]) -> Result<(), FormatError>,
    ) -> Result<Option<DecodedSection>, FormatError> {
        self.advance_with_budget(MAX_READ_BYTES, read)
    }

    pub(crate) fn advance_with_budget(
        &mut self,
        budget: usize,
        read: impl FnMut(u64, &mut [u8]) -> Result<(), FormatError>,
    ) -> Result<Option<DecodedSection>, FormatError> {
        if self.done {
            return Err(FormatError::Unsupported(
                "compressed byte decode already finished",
            ));
        }
        if budget == 0 {
            return Ok(None);
        }
        let result = self.advance_active(budget.min(MAX_READ_BYTES), read);
        if !matches!(result, Ok(None)) {
            self.done = true;
            self.codec = None;
            self.input = Vec::new();
            self.output = Vec::new();
        }
        result
    }

    fn advance_active(
        &mut self,
        input_budget: usize,
        mut read: impl FnMut(u64, &mut [u8]) -> Result<(), FormatError>,
    ) -> Result<Option<DecodedSection>, FormatError> {
        if self.steps == MAX_DECODE_STEPS {
            return Err(FormatError::Limit {
                resource: "ELF section decode steps",
                limit: MAX_DECODE_STEPS,
            });
        }
        let expected_input = self.source.payload.len as usize;
        if self.input.len() < expected_input {
            let at = self.input.len();
            let end = expected_input.min(at + input_budget);
            let relative = self.source.payload.offset.get() - self.slice.offset.get();
            self.input.resize(end, 0);
            if let Err(error) = read(relative + at as u64, &mut self.input[at..]) {
                self.input.truncate(at);
                return Err(error);
            }
            return Ok(None);
        }
        self.steps += 1;
        if self.source.encoding == Compression::NeIterated || self.source.encoding.is_linear_page()
        {
            let bytes = if self.source.encoding == Compression::NeIterated {
                super::ne::iterated::expand(&self.input, self.source.decoded_len as usize)
            } else {
                super::linear::packed::expand(self.source, &self.input)
            };
            let bytes = bytes.map_err(|message| FormatError::Invalid {
                message,
                offset: self.source.payload.offset,
            })?;
            return Ok(Some(DecodedSection {
                generation: self.generation,
                slice: self.slice,
                source: self.source,
                bytes,
            }));
        }
        if self.codec.is_none() {
            self.codec = Some(match self.source.encoding {
                Compression::Zlib | Compression::GnuZlib => {
                    Codec::Zlib(Box::new(Decompress::new(true)))
                }
                Compression::Zstd => {
                    let Some(header) = self.input.get(4) else {
                        return Err(invalid(self.source, "truncated ELF Zstandard frame header"));
                    };
                    if self.input[..4] != [0x28, 0xb5, 0x2f, 0xfd] || header & 8 != 0 {
                        return Err(invalid(self.source, "invalid ELF Zstandard frame header"));
                    }
                    let mut decoder = Box::new(FrameDecoder::new());
                    decoder.set_max_window_size(MAX_ZSTD_WINDOW);
                    let mut input = self.input.as_slice();
                    decoder.init(&mut input).map_err(|error| {
                        use ruzstd::decoding::errors::FrameDecoderError;
                        if matches!(error, FrameDecoderError::WindowSizeTooBig { .. }) {
                            FormatError::Limit {
                                resource: "ELF Zstandard frame window",
                                limit: MAX_ZSTD_WINDOW as usize,
                            }
                        } else {
                            invalid(
                                self.source,
                                "invalid or truncated ELF Zstandard frame header",
                            )
                        }
                    })?;
                    if (header >> 6 != 0 || header & 0x20 != 0)
                        && decoder.content_size() != self.source.decoded_len
                    {
                        return Err(invalid(
                            self.source,
                            "ELF Zstandard frame size disagrees with its section",
                        ));
                    }
                    self.consumed = expected_input - input.len();
                    Codec::Zstd(decoder)
                }
                Compression::NeIterated
                | Compression::LeIterated(_)
                | Compression::LxIterated(_)
                | Compression::LxExepack2(_)
                | Compression::LxSixPack(_)
                | Compression::Unknown(_) => unreachable!("validated ELF compression type"),
            });
        }
        let mut buffer = [0; MAX_READ_BYTES];
        let expected_output = self.source.decoded_len as usize;
        let bound = (expected_output - self.output.len() + 1).min(buffer.len());
        let (written, finished) = match self.codec.as_mut().expect("initialized section codec") {
            Codec::Zlib(codec) => {
                let first = self.consumed;
                let last = expected_input.min(first + MAX_READ_BYTES);
                let produced = codec.total_out();
                let result = codec
                    .decompress(
                        &self.input[first..last],
                        &mut buffer[..bound],
                        FlushDecompress::None,
                    )
                    .map_err(|_| invalid(self.source, "corrupt ELF zlib stream or checksum"))?;
                self.consumed = codec.total_in() as usize;
                let written = (codec.total_out() - produced) as usize;
                if result != Status::StreamEnd && written == 0 && self.consumed == first {
                    return Err(invalid(self.source, "truncated ELF zlib stream"));
                }
                (written, result == Status::StreamEnd)
            }
            Codec::Zstd(codec) => {
                if !codec.is_finished() {
                    let mut input = &self.input[self.consumed..];
                    codec
                        .decode_blocks(&mut input, BlockDecodingStrategy::UptoBlocks(1))
                        .map_err(|_| {
                            invalid(self.source, "corrupt or truncated ELF Zstandard block")
                        })?;
                    self.consumed = expected_input - input.len();
                }
                let written = codec
                    .read(&mut buffer[..bound])
                    .map_err(|_| invalid(self.source, "ELF Zstandard output read failed"))?;
                let finished = codec.is_finished() && codec.can_collect() == 0;
                if finished
                    && let Some(checksum) = codec.get_checksum_from_data()
                    && codec.get_calculated_checksum() != Some(checksum)
                {
                    return Err(invalid(
                        self.source,
                        "ELF Zstandard content checksum mismatch",
                    ));
                }
                (written, finished)
            }
        };
        if self.output.len() + written > expected_output {
            return Err(invalid(
                self.source,
                "ELF section expands beyond its declared size",
            ));
        }
        self.output.extend_from_slice(&buffer[..written]);
        if !finished {
            return Ok(None);
        }
        if self.consumed != expected_input {
            return Err(invalid(
                self.source,
                "trailing or concatenated ELF compressed stream",
            ));
        }
        if self.output.len() != expected_output {
            return Err(invalid(
                self.source,
                "decoded ELF section size disagrees with its header",
            ));
        }
        Ok(Some(DecodedSection {
            generation: self.generation,
            slice: self.slice,
            source: self.source,
            bytes: std::mem::take(&mut self.output),
        }))
    }
}

fn invalid(source: CompressedSection, message: &'static str) -> FormatError {
    FormatError::Invalid {
        message,
        offset: source.compression_header.offset,
    }
}
