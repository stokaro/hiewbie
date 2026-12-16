//! Portable, revision-bound records shared by the editor and extension host.

use super::{
    AddressDomain, AssetProfile, BankContext, CHR_BANK_LEN, Cartridge, Mapping, PRG_BANK_LEN, Span,
};
use crate::formats::{Executable, FileRange};
use crate::{ByteSource, Document, Editor, Error, FileOffset};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct SourceRange {
    pub logical: FileOffset,
    pub len: u64,
    /// Absent for inserted or noncontiguous source bytes.
    pub raw: Option<FileOffset>,
    pub modified: bool,
}

impl SourceRange {
    fn new<S: ByteSource>(document: &Document<S>, range: FileRange) -> Self {
        let (raw, modified) = document.range_provenance(range.offset.get(), range.len);
        Self {
            logical: range.offset,
            len: range.len,
            raw,
            modified,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RecordKind {
    Header,
    Field {
        name: String,
        value: u8,
    },
    Section {
        span: Span,
    },
    Bank {
        domain: AddressDomain,
        bank: u64,
        span: Span,
        windows: Vec<Mapping>,
    },
    Vector {
        name: &'static str,
        target: Mapping,
    },
    Resource {
        resource: super::ResourceSpec,
    },
    Pointer {
        table: String,
        index: usize,
        target: Mapping,
    },
    Attributes {
        nametable: String,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct CartridgeRecord {
    pub id: String,
    /// Only backed bytes. Declared but missing bytes never form a source.
    pub source: Option<SourceRange>,
    #[serde(flatten)]
    pub kind: RecordKind,
}

#[derive(Clone, Debug, Serialize)]
pub struct CartridgeSnapshot {
    pub schema: u8,
    pub cartridge: Cartridge,
    pub context: BankContext,
    pub windows: [Mapping; 3],
    pub profile: Option<AssetProfile>,
    pub notes: Vec<String>,
    pub records: Vec<CartridgeRecord>,
}

impl CartridgeSnapshot {
    pub(crate) fn build<S: ByteSource>(
        document: &mut Document<S>,
        image: &Executable,
        profile: Option<&AssetProfile>,
    ) -> Result<Self, Error> {
        let cart = image
            .nes
            .as_ref()
            .filter(|cart| cart.is_current(document))
            .ok_or(Error::Unavailable("No current NES cartridge"))?;
        let context = cart.context;
        let windows = [
            cart.cpu(context, 0x8000),
            cart.cpu(context, 0xc000),
            cart.ppu(context, 0),
        ];
        let mut records = Vec::new();
        let mut add =
            |id: String, range: Option<FileRange>, kind: RecordKind, doc: &Document<S>| {
                records.push(CartridgeRecord {
                    id,
                    kind,
                    source: range.map(|range| SourceRange::new(doc, range)),
                });
            };
        let range = |offset, len| Some(FileRange { offset, len });
        add(
            "nes.header".into(),
            range(FileOffset::new(0), 16),
            RecordKind::Header,
            document,
        );
        for (i, (field, value)) in image.header_fields().zip(cart.header).enumerate() {
            add(
                format!("nes.header.{i}"),
                Some(field.range),
                RecordKind::Field {
                    name: field.name.into(),
                    value,
                },
                document,
            );
        }
        for (id, section) in [
            ("trainer", cart.trainer),
            ("prg", Some(cart.prg)),
            ("chr", Some(cart.chr)),
            ("trailing", cart.trailing),
        ] {
            if let Some(span) = section {
                add(
                    format!("nes.{id}"),
                    span.file_range(),
                    RecordKind::Section { span },
                    document,
                );
            }
        }
        for (id, domain, section, unit, window) in [
            (
                "prg",
                AddressDomain::PrgBank,
                cart.prg,
                PRG_BANK_LEN,
                AddressDomain::Cpu,
            ),
            (
                "chr",
                AddressDomain::ChrBank,
                cart.chr,
                CHR_BANK_LEN,
                AddressDomain::Ppu,
            ),
        ] {
            // Same enumeration bound as the generic structure browser.
            for bank in 0..section.declared.div_ceil(unit).min(256) {
                let relative = bank * unit;
                let span = Span {
                    start: section.start + relative,
                    declared: unit.min(section.declared - relative),
                    available: unit.min(section.available.saturating_sub(relative)),
                };
                let aliases = windows
                    .iter()
                    .copied()
                    .filter(|m| m.domain == window && m.bank == Some(bank))
                    .collect();
                add(
                    format!("nes.{id}.bank.{bank}"),
                    span.file_range(),
                    RecordKind::Bank {
                        domain,
                        bank,
                        span,
                        windows: aliases,
                    },
                    document,
                );
            }
        }
        for (id, vector) in ["nmi", "reset", "irq"]
            .into_iter()
            .zip(cart.vector_entries(context))
        {
            if let Some(vector) = vector {
                add(
                    format!("nes.vector.{id}"),
                    range(vector.source, 2),
                    RecordKind::Vector {
                        name: vector.name,
                        target: vector.target,
                    },
                    document,
                );
            }
        }
        if let Some(profile) = profile {
            for (resource, view) in profile
                .resources
                .iter()
                .zip(profile.resolve(document, cart)?)
            {
                add(
                    format!("nes.resource.{}", view.name),
                    range(view.offset, view.len),
                    RecordKind::Resource {
                        resource: resource.clone(),
                    },
                    document,
                );
                match view.kind {
                    super::AssetKind::PointerTable { .. } => {
                        for (index, target) in view
                            .pointer_targets(document, cart, context)?
                            .into_iter()
                            .enumerate()
                        {
                            let source = view.byte_offset(index as u64 * 2)?;
                            add(
                                format!("nes.pointer.{}.{index}", view.name),
                                range(source, 2),
                                RecordKind::Pointer {
                                    table: view.name.clone(),
                                    index,
                                    target,
                                },
                                document,
                            );
                        }
                    }
                    super::AssetKind::Nametable => {
                        add(
                            format!("nes.attributes.{}", view.name),
                            range(view.byte_offset(960)?, 64),
                            RecordKind::Attributes {
                                nametable: view.name,
                            },
                            document,
                        );
                    }
                    _ => {}
                }
            }
        }
        Ok(Self {
            schema: 1,
            cartridge: cart.clone(),
            context,
            windows,
            profile: profile.cloned(),
            notes: image.notes.clone(),
            records,
        })
    }

    #[must_use]
    pub fn is_current<S: ByteSource>(&self, editor: &Editor<S>) -> bool {
        self.cartridge.is_current(editor.document())
            && editor.executable().is_some_and(|image| image.nes.is_some())
            && self.context == editor.nes_bank_context()
            && self.profile.as_ref() == editor.nes_profile()
    }

    /// Recheck both the logical document and the selected mapper context.
    pub fn resolve<S: ByteSource>(
        &self,
        editor: &Editor<S>,
        id: &str,
        follow: bool,
    ) -> Result<FileRange, Error> {
        if !self.is_current(editor) {
            return Err(Error::Unavailable("NES records are stale"));
        }
        let record = self
            .records
            .iter()
            .find(|r| r.id == id)
            .ok_or(Error::Unavailable("No such NES record"))?;
        let range = if follow {
            let target = match record.kind {
                RecordKind::Vector { target, .. } | RecordKind::Pointer { target, .. } => target,
                _ => return Err(Error::Unavailable("This record has no CPU target")),
            };
            let offset = target.file.ok_or(Error::Unavailable(
                "CPU target has no qualified PRG backing",
            ))?;
            FileRange { offset, len: 1 }
        } else {
            let source = record
                .source
                .ok_or(Error::Unavailable("Source bytes are unavailable"))?;
            FileRange {
                offset: source.logical,
                len: source.len,
            }
        };
        if range.len == 0
            || range
                .offset
                .get()
                .checked_add(range.len)
                .is_none_or(|end| end > editor.document().len())
        {
            return Err(Error::Unavailable("NES range is outside the document"));
        }
        Ok(range)
    }
}
