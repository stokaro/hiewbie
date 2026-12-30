use crate::{MAX_HEADER, codec::Codec};
use hiewbie_document_view::Span;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Ptx,
    Cubin,
    Nvvm,
    Other(u16),
}

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub id: u64,
    pub storage: Span,
    pub kind: Kind,
    pub target: Option<u32>,
    // Unknown or contradictory metadata is never passed to a decoder.
    pub codec: Result<Codec, &'static str>,
}

impl Entry {
    /// Once the common prefix proves the next boundary, retain this record even
    /// if its kind, version, flags, encoded count or stream are unreadable.
    pub fn parse(parent: Span, pos: u64, raw: &[u8]) -> Option<(Self, u64)> {
        let prefix: &[u8; 16] = raw.first_chunk()?;
        let kind = match u16::from_le_bytes([prefix[0], prefix[1]]) {
            1 => Kind::Ptx,
            2 => Kind::Cubin,
            8 => Kind::Nvvm,
            n => Kind::Other(n),
        };
        let version = u16::from_le_bytes([prefix[2], prefix[3]]);
        let header = u64::from(u32::from_le_bytes(prefix[4..8].try_into().ok()?));
        let padded = u64::from_le_bytes(prefix[8..].try_into().ok()?);
        if header < 16 || !header.is_multiple_of(8) || !padded.is_multiple_of(8) {
            return None;
        }
        let span = parent.slice(pos, header.checked_add(padded)?)?;
        let mut entry = Self {
            id: span.offset,
            storage: if padded == 0 {
                span
            } else {
                span.slice(header, padded)?
            },
            kind,
            target: None,
            codec: Err("unknown version or header"),
        };
        if padded == 0 {
            entry.codec = Err("empty payload, header only");
        } else if version == 0x101 && (64..=MAX_HEADER).contains(&header) {
            let encoded = u64::from(u32::from_le_bytes(raw.get(16..20)?.try_into().ok()?));
            let flags = u64::from_le_bytes(raw.get(40..48)?.try_into().ok()?);
            let decoded = u64::from_le_bytes(raw.get(56..64)?.try_into().ok()?);
            entry.target = Some(u32::from_le_bytes(raw.get(28..32)?.try_into().ok()?));
            entry.codec = if encoded != 0 && !(encoded <= padded && padded - encoded < 8) {
                Err("invalid stored length")
            } else {
                if encoded != 0 {
                    entry.storage = span.slice(header, encoded)?;
                }
                Codec::from_fields(flags, encoded, decoded)
            };
        }
        Some((entry, span.len))
    }

    pub fn describe(self) -> String {
        let name = match self.kind {
            Kind::Ptx => "PTX".into(),
            Kind::Cubin => "CUBIN".into(),
            Kind::Nvvm => "NVVM IR".into(),
            Kind::Other(n) => format!("kind {n:04X}"),
        };
        let sm = match self.target {
            None | Some(0) => "?".into(),
            Some(sm) => format!("sm_{sm}"),
        };
        let storage = self.storage.len;
        let size = match self.codec {
            Ok(Codec::Stored) => format!("plain {storage:>6} stored"),
            Ok(Codec::Lz4(n)) => format!("LZ4   {storage:>6} stored  {n:>6} logical"),
            Ok(Codec::Zstd(n)) => format!("Zstd  {storage:>6} stored  {n:>6} logical"),
            Err(reason) => format!("raw  {storage} stored  {reason}"),
        };
        format!("ID {:<5X} {name:<7} {sm:<6} {size}", self.id)
    }
}
