use crate::ByteSource;
use crate::formats::{
    Executable, FormatError, Reader, StructureKind, StructureRecord, StructureStatus, u32_at,
};

pub(crate) const LC_DYLD_INFO: u32 = 0x22;
pub(crate) const LC_DYLD_INFO_ONLY: u32 = 0x8000_0022;
pub(crate) const LC_DYLD_EXPORTS_TRIE: u32 = 0x8000_0033;
pub(crate) const LC_DYLD_CHAINED_FIXUPS: u32 = 0x8000_0034;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    Rebase,
    Bind,
    WeakBind,
    LazyBind,
    Exports,
    Chains,
}

impl Kind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Rebase => "rebase stream",
            Self::Bind => "bind stream",
            Self::WeakBind => "weak bind stream",
            Self::LazyBind => "lazy bind stream",
            Self::Exports => "export trie",
            Self::Chains => "chained fixups",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Payload {
    pub(crate) kind: Kind,
    pub(crate) offset: u64,
    pub(crate) length: u32,
    command: &'static str,
}

impl Payload {
    pub(crate) fn name(self) -> String {
        format!("{} {}", self.command, self.kind.label())
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Metadata {
    pub(crate) payloads: Vec<Payload>,
    pub(crate) pointer_fixups: bool,
    pub(crate) rebase_descriptors_incomplete: bool,
    pub(crate) arm64e: bool,
}

impl Metadata {
    pub(crate) fn permits_threaded(&self, payload: Payload) -> bool {
        self.arm64e
            && payload.kind == Kind::Bind
            && payload.command == "LC_DYLD_INFO_ONLY"
            && !self.payloads.iter().any(|entry| entry.kind == Kind::Chains)
    }
}

pub(super) fn describe<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    record: &mut StructureRecord,
    at: u64,
    size: u64,
    command: u32,
) -> Result<(), FormatError> {
    let (name, expected, fields): (_, _, &[(usize, Kind)]) = match command {
        LC_DYLD_INFO | LC_DYLD_INFO_ONLY => (
            if command == LC_DYLD_INFO {
                "LC_DYLD_INFO"
            } else {
                "LC_DYLD_INFO_ONLY"
            },
            48,
            &[
                (8, Kind::Rebase),
                (16, Kind::Bind),
                (24, Kind::WeakBind),
                (32, Kind::LazyBind),
                (40, Kind::Exports),
            ],
        ),
        LC_DYLD_EXPORTS_TRIE => ("LC_DYLD_EXPORTS_TRIE", 16, &[(8, Kind::Exports)]),
        _ => ("LC_DYLD_CHAINED_FIXUPS", 16, &[(8, Kind::Chains)]),
    };
    record.name.push_str(&format!(" {name}"));
    if size != expected {
        image.file_inventory.incomplete = true;
        let may_describe_rebases = command != LC_DYLD_EXPORTS_TRIE;
        image.mach_o_dyld.pointer_fixups |= may_describe_rebases;
        image.mach_o_dyld.rebase_descriptors_incomplete |= may_describe_rebases;
        record.status = StructureStatus::Unsupported;
        record.detail = format!(
            "Invalid {name} size {size}, expected {expected}; raw command remains available"
        );
        return Ok(());
    }
    record.detail = "Link-edit descriptors identify stored loader metadata; inspect Symbols for on-demand interpretation".into();
    let mut bytes = [0; 48];
    reader.read_into(at, &mut bytes[..expected as usize])?;
    for &(field, kind) in fields {
        let offset = u64::from(u32_at(&bytes, field, image.endian));
        let length = u32_at(&bytes, field + 4, image.endian);
        if length == 0 {
            continue;
        }
        image.mach_o_dyld.pointer_fixups |= kind != Kind::Exports;
        let payload = Payload {
            offset,
            length,
            kind,
            command: name,
        };
        let label = payload.name();
        let descriptor = at + field as u64;
        let target = reader.range(offset, u64::from(length));
        let file_span = target.as_ref().ok().copied();
        image.file_inventory.claim(target);
        let target = file_span;
        reader.record(image, StructureRecord {
            name: label,
            kind: StructureKind::DataDirectory,
            record: reader.range(descriptor, 8)?,
            target,
            status: if target.is_some() { StructureStatus::Interpreted } else { StructureStatus::Unsupported },
            detail: if target.is_some() {
                "Offset/size pair and exact stored payload; use Symbols to interpret records".into()
            } else {
                "Declared payload lies outside the selected image; raw descriptor remains available".into()
            },
        })?;
        let payloads = &mut image.mach_o_dyld.payloads;
        if let Some(previous) = payloads.iter_mut().find(|previous| previous.kind == kind) {
            if command == LC_DYLD_EXPORTS_TRIE {
                *previous = payload;
            } else if kind != Kind::Exports
                && (previous.offset, previous.length) != (payload.offset, payload.length)
            {
                image.mach_o_dyld.rebase_descriptors_incomplete = true;
            }
        } else {
            payloads.push(payload);
        }
    }
    Ok(())
}
