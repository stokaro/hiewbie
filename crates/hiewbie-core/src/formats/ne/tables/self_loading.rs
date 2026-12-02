//! Win16 self-loader table in the first stored segment.

use super::{
    super::{NeSelfLoader, SEGMENT_DATA},
    word,
};
use crate::ByteSource;
use crate::formats::{
    Executable, FileRange, FormatError, Reader, StructureKind, StructureRecord, StructureStatus,
};

const TABLE_SIZE: usize = 0x28;
const VERSION: u16 = u16::from_le_bytes(*b"A0");
const APPLICATION_SLOTS: [(usize, &str); 3] =
    [(4, "BootApp"), (8, "LoadAppSeg"), (0x18, "ExitProc")];
const KERNEL_SLOTS: [(usize, &str); 3] = [
    (0x10, "MyAlloc"),
    (0x14, "EntryAddrProc"),
    (0x24, "SetOwner"),
];

#[derive(Clone, Copy, Default)]
struct Fixup {
    seen: bool,
    destination: Option<FileRange>,
    chained: bool,
}

pub(super) struct SelfLoader {
    payload: FileRange,
    bytes: [u8; TABLE_SIZE],
    application_fixups: [Fixup; APPLICATION_SLOTS.len()],
}

pub(super) fn read(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    flags_at: u64,
) -> Result<Option<SelfLoader>, FormatError> {
    let slice_start = reader.slice.offset.get();
    let mut row = StructureRecord {
        name: "NE.SelfLoader".into(),
        kind: StructureKind::DataDirectory,
        record: reader.range(flags_at, 2)?,
        target: None,
        status: StructureStatus::Unsupported,
        detail: "No stored first segment for the Win16 self-loader".into(),
    };
    let mut loader = None;
    if let Some(first) = image.ne_segments().first()
        && let Some(payload) = first.stored()
    {
        let at = payload.offset.get() - slice_start;
        row.record = reader.range(at, payload.len.min(TABLE_SIZE as u64))?;
        if first.is_iterated() {
            row.detail = "Win16 self-loader first segment is iterated".into();
        } else if first.flags & SEGMENT_DATA != 0 {
            row.detail = "Win16 self-loader first segment is not executable".into();
        } else if payload.len < TABLE_SIZE as u64 {
            row.detail = "Truncated Win16 self-loader data table".into();
        } else {
            let bytes = reader.read::<TABLE_SIZE>(at)?;
            let version = word(&bytes, 0);
            reader.field(image, "NE.SelfLoader.Version", u64::from(version), at, 2)?;
            if version == VERSION {
                row.status = StructureStatus::Interpreted;
                row.target = Some(row.record);
                row.detail = "Win16 self-loader data table, version 3041 (A0)".into();
                loader = Some(SelfLoader {
                    payload,
                    bytes,
                    application_fixups: [Fixup::default(); APPLICATION_SLOTS.len()],
                });
            } else {
                row.detail = format!("Unsupported Win16 self-loader version {version:04X}");
            }
        }
    }
    reader.record(image, row)?;
    Ok(loader)
}

impl SelfLoader {
    pub(super) fn observe_fixup(
        &mut self,
        source: FileRange,
        target: Option<FileRange>,
        additive: bool,
    ) {
        let start = self.payload.offset.get();
        for ((slot, _), fixup) in APPLICATION_SLOTS
            .into_iter()
            .zip(&mut self.application_fixups)
        {
            let slot_start = start + slot as u64;
            let source_start = source.offset.get();
            if source_start >= slot_start + 4 || source_start + source.len <= slot_start {
                continue;
            }
            fixup.destination = if !fixup.seen && source_start == slot_start && source.len == 4 {
                target.filter(|range| {
                    range.offset.get() >= start + TABLE_SIZE as u64
                        && range.offset.get() - start < self.payload.len
                        && (!additive || self.bytes[slot..slot + 4] == [0; 4])
                })
            } else {
                None
            };
            fixup.seen = true;
            fixup.chained = !additive;
        }
    }

    pub(super) fn record_pointers(
        self,
        reader: &Reader<'_, impl ByteSource>,
        image: &mut Executable,
    ) -> Result<(), FormatError> {
        let table = self.payload.offset.get() - reader.slice.offset.get();
        let [startup, reload, exit] = self.application_fixups.map(|fixup| {
            fixup
                .destination
                .filter(|_| fixup.chained)
                .map(|range| range.offset)
        });
        if let Some(header) = &mut image.ne {
            header.self_loader = Some(NeSelfLoader {
                words: std::array::from_fn(|index| word(&self.bytes, index * 2)),
                startup,
                reload,
                exit,
            });
        }
        for (slot, name) in APPLICATION_SLOTS.into_iter().chain(KERNEL_SLOTS) {
            let application = APPLICATION_SLOTS
                .iter()
                .position(|&(offset, _)| offset == slot);
            let target = application.and_then(|index| self.application_fixups[index].destination);
            let explanation = match (application, target) {
                (Some(_), Some(_)) => "checked relocation within the first segment",
                (Some(_), None) => "no unique checked relocation within the first segment",
                (None, _) => "supplied by the Windows kernel at runtime",
            };
            let offset = word(&self.bytes, slot);
            let selector = word(&self.bytes, slot + 2);
            let name = format!("NE.SelfLoader.{name}");
            let record = reader.range(table + slot as u64, 4)?;
            let raw = u32::from(selector) << 16 | u32::from(offset);
            reader.field(image, &name, u64::from(raw), table + slot as u64, 4)?;
            reader.record(
                image,
                StructureRecord {
                    name,
                    kind: if application.is_some() {
                        StructureKind::EntryPoint
                    } else {
                        StructureKind::Import
                    },
                    record,
                    target,
                    status: if application.is_none() || target.is_some() {
                        StructureStatus::Interpreted
                    } else {
                        StructureStatus::Unsupported
                    },
                    detail: format!("Stored words {selector:04X}:{offset:04X}, {explanation}"),
                },
            )?;
        }
        Ok(())
    }
}
