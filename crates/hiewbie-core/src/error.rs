use std::{fmt, io};

use crate::{
    FileOffset,
    assembly::AssemblyError,
    encoding::{DecodeError, EncodingId},
    hex_text::HexTextError,
    transform::TransformError,
};

/// A checked core operation failed without changing the logical document.
#[derive(Debug)]
pub enum Error {
    /// The backing byte source failed or changed length unexpectedly.
    Io(io::Error),
    /// A byte range does not fit in the document.
    OutOfBounds {
        offset: u64,
        length: u64,
        document_len: u64,
    },
    /// An operation would exceed an explicit resource limit.
    LimitExceeded {
        resource: &'static str,
        limit: usize,
    },
    /// A goto expression could not be interpreted safely.
    InvalidGoto(&'static str),
    /// A Goto expression that no byte of a file can answer.
    GotoOutside(&'static str),
    /// A fixed-width integer field or value is invalid.
    InvalidInteger(&'static str),
    /// Virtual addresses require an address-mapping backend.
    UnsupportedAddress,
    /// An interpretation or navigation operation is unavailable or invalid.
    Analysis(String),
    /// A bounded seek could not prove the decoder state at this offset.
    DecoderCheckpointRequired {
        encoding: EncodingId,
        offset: FileOffset,
    },
    /// An interactive command is unavailable in the current editor state.
    Unavailable(&'static str),
    /// A bounded operation was canceled before it could publish a result.
    Canceled(&'static str),
    /// A textual instruction could not be assembled.
    Assembly(AssemblyError),
    /// A Crypt program, byte range, or preview is invalid.
    Transform(TransformError),
    /// A block command is unavailable in the current state.
    Block(&'static str),
    /// Read-only sessions cannot edit or request persistence.
    ReadOnly,
    /// A mutation or save requires an active edit transaction.
    NotEditing,
    /// An inserted byte has no counterpart in the saved source.
    NoSourceOrigin,
    /// Opening another document requires leaving the current edit transaction.
    EditingInProgress,
    /// A search pattern is empty or invalid.
    InvalidPattern(&'static str),
    /// A text is not certainly a list of bytes.
    InvalidHex(HexTextError),
    /// A search belongs to an older document generation.
    StaleSearch {
        expected: u64,
        actual: u64,
    },
    ReferenceScanIncomplete,
    /// Automatic ARM ELF code boundaries could not be fully established.
    ReferenceArmMappingsIncomplete,
    /// Automatic AArch64 ELF code boundaries could not be fully established.
    ReferenceAarch64MappingsIncomplete,
    /// An extension failed while a reference scan called its decoder.
    DecoderStopped {
        plugin: String,
        reason: String,
    },
    /// The generation counter cannot represent another changed document.
    GenerationExhausted,
}

impl Error {
    /// Whether an entry of Goto is not an address, so that only a name can
    /// match it.
    #[must_use]
    pub const fn is_no_address(&self) -> bool {
        matches!(self, Self::InvalidGoto(_) | Self::UnsupportedAddress)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "byte source: {error}"),
            Self::OutOfBounds {
                offset,
                length,
                document_len,
            } => write!(
                formatter,
                "range at 0x{offset:X} with length {length} exceeds document length {document_len}"
            ),
            Self::LimitExceeded { resource, limit } => {
                write!(
                    formatter,
                    "{resource} exceeds the configured limit of {limit}"
                )
            }
            Self::InvalidGoto(reason) | Self::GotoOutside(reason) => {
                write!(formatter, "invalid goto expression: {reason}")
            }
            Self::InvalidInteger(reason) => formatter.write_str(reason),
            Self::UnsupportedAddress => write!(
                formatter,
                "dotted virtual addresses require an address-mapping backend"
            ),
            Self::Analysis(reason) => formatter.write_str(reason),
            Self::DecoderCheckpointRequired { .. } => {
                DecodeError::CheckpointRequired.fmt(formatter)
            }
            Self::Unavailable(reason) => formatter.write_str(reason),
            Self::Canceled(operation) => write!(formatter, "{operation} canceled"),
            Self::Assembly(error) => error.fmt(formatter),
            Self::Transform(error) => error.fmt(formatter),
            Self::Block(reason) => formatter.write_str(reason),
            Self::ReadOnly => formatter.write_str("the document is open read-only"),
            Self::EditingInProgress => formatter.write_str("finish editing before opening a file"),
            Self::NotEditing => formatter.write_str("begin an edit transaction first"),
            Self::NoSourceOrigin => formatter.write_str("inserted byte has no saved source value"),
            Self::InvalidPattern(reason) => write!(formatter, "invalid search pattern: {reason}"),
            Self::InvalidHex(reason) => write!(formatter, "invalid hex bytes: {reason}"),
            Self::StaleSearch { expected, actual } => write!(
                formatter,
                "search generation {expected} is stale; document generation is {actual}"
            ),
            Self::ReferenceScanIncomplete => {
                formatter.write_str("Reference scan incomplete: analysis metadata unavailable")
            }
            Self::ReferenceArmMappingsIncomplete => formatter
                .write_str("Reference scan incomplete: ARM ELF mapping symbols unavailable"),
            Self::ReferenceAarch64MappingsIncomplete => formatter
                .write_str("Reference scan incomplete: AArch64 ELF mapping symbols unavailable"),
            Self::DecoderStopped { plugin, reason } => {
                write!(formatter, "{plugin} stopped for this document: {reason}")
            }
            Self::GenerationExhausted => formatter.write_str("document generation is exhausted"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Assembly(error) => Some(error),
            Self::Transform(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<TransformError> for Error {
    fn from(error: TransformError) -> Self {
        Self::Transform(error)
    }
}
