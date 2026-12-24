//! The header that marks a PE file as a .NET assembly.

use crate::file_text;
use crate::formats::{Endian, Executable, FormatError, Rva, StructureKind, u16_at, u32_at};
use crate::{ByteSource, Document};

const DIRECTORY: usize = 14;
const HEADER_SIZE: usize = 24;
const METADATA_SIGNATURE: u32 = 0x424a_5342;
const MAX_VERSION_BYTES: u32 = 255;

const IL_ONLY: u32 = 1;
const REQUIRES_32_BITS: u32 = 2;
const STRONG_NAME: u32 = 8;
const PREFERS_32_BITS: u32 = 0x2_0000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Clr {
    /// The version of the header format.
    pub header: (u16, u16),
    /// The runtime version that the metadata name, such as `v4.0.30319`.
    pub runtime: Option<String>,
    flags: u32,
}

impl Clr {
    pub(crate) fn describe(&self) -> String {
        let mut parts = vec![match &self.runtime {
            Some(runtime) => format!("runtime {runtime}"),
            None => format!("header version {}.{}", self.header.0, self.header.1),
        }];
        let has = |flag| self.flags & flag != 0;
        parts.push(
            if has(IL_ONLY) {
                "IL only"
            } else {
                "IL and native code"
            }
            .into(),
        );
        if has(REQUIRES_32_BITS) {
            let word = if has(PREFERS_32_BITS) {
                "prefers"
            } else {
                "requires"
            };
            parts.push(format!("{word} 32 bits"));
        }
        if has(STRONG_NAME) {
            parts.push("strong name".into());
        }
        parts.join(", ")
    }
}

impl Executable {
    pub(crate) fn pe_clr<S: ByteSource>(
        &self,
        document: &mut Document<S>,
    ) -> Result<Option<Clr>, FormatError> {
        let Some(span) = self
            .records
            .iter()
            .find(|record| {
                matches!(record.kind, StructureKind::PeDirectory { index: DIRECTORY, size, .. } if size != 0)
            })
            .map(|record| record.target)
        else {
            return Ok(None);
        };
        let mut reader = self.detail_reader(document)?;
        let base = reader.slice.offset.get();
        let Some(at) = span
            .filter(|span| span.len >= HEADER_SIZE as u64)
            .map(|span| span.offset.get() - base)
        else {
            return Err(FormatError::Unsupported("a .NET header outside the file"));
        };
        let bytes = reader.read::<HEADER_SIZE>(at)?;
        let half = |at| u16_at(&bytes, at, Endian::Little);
        let metadata = self
            .rva_to_va(Rva::new(u64::from(u32_at(&bytes, 8, Endian::Little))))
            .and_then(|address| self.va_to_file(address))
            .ok()
            .map(|offset| offset.get() - base);
        let mut runtime = None;
        if let Some(at) = metadata
            && let Ok(root) = reader.read::<16>(at)
            && u32_at(&root, 0, Endian::Little) == METADATA_SIGNATURE
        {
            let length = u32_at(&root, 12, Endian::Little).min(MAX_VERSION_BYTES);
            let mut text = vec![0; length as usize];
            if reader.read_into(at + 16, &mut text).is_ok() {
                let end = text.iter().position(|&byte| byte == 0);
                let text = file_text(&text[..end.unwrap_or(text.len())]);
                runtime = Some(text).filter(|text| !text.is_empty());
            }
        }
        Ok(Some(Clr {
            header: (half(4), half(6)),
            runtime,
            flags: u32_at(&bytes, 16, Endian::Little),
        }))
    }
}
