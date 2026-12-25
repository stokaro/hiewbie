//! Bounded, read-only inspection of the i386 NLM loader tables.

use super::{
    ByteSource, Executable, FileOffset, FileRange, FormatError, Reader, StructureKind,
    StructureRecord, StructureStatus,
};
use crate::file_text;
use crate::formats::{MAX_FORMAT_RECORDS, PointerRelocation, RelocatedValue, VirtualAddress};
use crate::symbols::{Symbol, SymbolKind, SymbolTarget};

const CODE_TARGET: u32 = 1 << 31;
const CODE_SITE: u32 = 1 << 30;

#[derive(Clone, Copy)]
struct Table {
    position: u64,
    end: u64,
    sections: Sections,
    shared: bool,
    unbacked_write: bool,
}

impl Table {
    fn take(&mut self, reader: &Reader<'_, impl ByteSource>, len: u64) -> Result<u64, FormatError> {
        let at = self.position;
        if len > self.end.saturating_sub(at) {
            return Err(reader.invalid("NetWare record crosses its loader table boundary", at));
        }
        self.position += len;
        Ok(at)
    }

    fn word(&mut self, reader: &mut Reader<'_, impl ByteSource>) -> Result<u32, FormatError> {
        let at = self.take(reader, 4)?;
        Ok(u32::from_le_bytes(reader.read(at)?))
    }

    fn byte(&mut self, reader: &mut Reader<'_, impl ByteSource>) -> Result<u8, FormatError> {
        let at = self.take(reader, 1)?;
        Ok(reader.read::<1>(at)?[0])
    }

    fn name(&mut self, reader: &mut Reader<'_, impl ByteSource>) -> Result<String, FormatError> {
        let start = self.position;
        let len = usize::from(self.byte(reader)?);
        if len == 0 {
            return Err(reader.invalid("empty NetWare loader name", start));
        }
        let at = self.take(reader, len as u64)?;
        let mut bytes = [0; 255];
        let name = &mut bytes[..len];
        reader.read_into(at, name)?;
        if name.contains(&0) {
            return Err(reader.invalid("NetWare loader name contains NUL", at));
        }
        Ok(file_text(name))
    }

    fn check_words(
        self,
        reader: &Reader<'_, impl ByteSource>,
        count: u32,
        width: u64,
    ) -> Result<(), FormatError> {
        if u64::from(count) > MAX_FORMAT_RECORDS as u64 {
            return Err(FormatError::Limit {
                resource: "NetWare loader records",
                limit: MAX_FORMAT_RECORDS,
            });
        }
        if u64::from(count) * width > self.end.saturating_sub(self.position) {
            return Err(reader.invalid("truncated NetWare loader table", self.position));
        }
        Ok(())
    }

    fn label(self, host: &str, shared: &str) -> String {
        if self.shared { shared } else { host }.to_owned()
    }

    fn describe(self, text: String) -> String {
        if self.shared {
            format!("Shared module: {text}")
        } else {
            text
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Sections {
    pub(super) code: Option<FileRange>,
    pub(super) data: Option<FileRange>,
}

#[derive(Clone, Copy)]
enum Section {
    Code,
    Data,
}

impl Section {
    fn from_flag(value: u32, flag: u32) -> Self {
        if value & flag == 0 {
            Self::Data
        } else {
            Self::Code
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Data => "data",
        }
    }

    fn target(self, sections: Sections, offset: u32, len: u64) -> Option<FileRange> {
        let section = self.range(sections)?;
        let relative = u64::from(offset);
        (relative + len <= section.len).then(|| FileRange {
            offset: FileOffset::new(section.offset.get() + relative),
            len,
        })
    }

    fn range(self, sections: Sections) -> Option<FileRange> {
        match self {
            Self::Code => sections.code,
            Self::Data => sections.data,
        }
    }
}

pub(super) struct Scope<'a> {
    pub(super) header_end: u64,
    pub(super) payloads: &'a [FileRange],
    pub(super) directories: [(u32, u32); 5],
    pub(super) sections: Sections,
    pub(super) shared: bool,
}

#[derive(Clone, Copy, Default)]
pub(super) struct TableSpan {
    pub(super) consumed: Option<FileRange>,
    pub(super) complete: bool,
    pub(super) unbacked_write: bool,
}

pub(super) fn fixup_status(spans: &[TableSpan; 5], fixups: u32, imports: u32) -> (bool, bool) {
    (
        (fixups == 0 || spans[1].complete) && (imports == 0 || spans[2].complete),
        spans[1].unbacked_write || spans[2].unbacked_write,
    )
}

pub(super) fn inspect(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    scope: Scope<'_>,
) -> Result<[TableSpan; 5], FormatError> {
    let mut spans = [TableSpan::default(); 5];
    for (index, (start, count)) in scope.directories.into_iter().enumerate() {
        if count == 0 {
            continue;
        }
        let start = u64::from(start);
        let label = [
            "autoload",
            "fixups",
            "imports",
            "public symbols",
            "debug symbols",
        ][index];
        let minimum = [2, 4, 6, 6, 7][index];
        let mut table = Table {
            position: start,
            end: start,
            sections: scope.sections,
            shared: scope.shared,
            unbacked_write: false,
        };
        let result = (|| {
            if start < scope.header_end
                || start >= reader.slice.len
                || scope.payloads.iter().any(|range| {
                    range.offset.get() <= start && start < range.offset.get() + range.len
                })
                || scope
                    .directories
                    .iter()
                    .filter(|&&(offset, count)| u64::from(offset) == start && count > 0)
                    .count()
                    != 1
            {
                return Err(
                    reader.invalid("invalid or overlapping NetWare loader table start", start)
                );
            }
            table.end = scope
                .directories
                .iter()
                .filter(|&&(_, count)| count > 0)
                .map(|&(offset, _)| u64::from(offset))
                .chain(scope.payloads.iter().map(|range| range.offset.get()))
                .filter(|&offset| offset > start)
                .fold(reader.slice.len, u64::min);
            table.check_words(reader, count, minimum)?;
            for _ in 0..count {
                match index {
                    0 => dependency(reader, image, &mut table)?,
                    1 => fixup(reader, image, &mut table, None)?,
                    2 => import(reader, image, &mut table)?,
                    3 | 4 => symbol(reader, image, &mut table, index == 4)?,
                    _ => unreachable!("fixed number of loader tables"),
                }
            }
            Ok(())
        })();
        if table.position > start {
            let consumed = reader.range(start, table.position - start)?;
            image.file_inventory.claim_independent(Ok(consumed));
            spans[index].consumed = Some(consumed);
        }
        spans[index].unbacked_write = table.unbacked_write;
        match result {
            Ok(()) => spans[index].complete = true,
            Err(error @ FormatError::Document(_)) => return Err(error),
            Err(error) => {
                image.file_inventory.incomplete = true;
                let context = if scope.shared { " shared" } else { "" };
                reader.note(image, format!("NetWare{context} {label}: {error}"))?;
            }
        }
    }
    Ok(spans)
}

fn dependency(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    table: &mut Table,
) -> Result<(), FormatError> {
    let at = table.position;
    let name = table.name(reader)?;
    record_symbol(
        reader,
        image,
        &name,
        SymbolKind::Dependency,
        StructureRecord {
            name: format!("Autoload {name}"),
            kind: StructureKind::Import,
            record: reader.range(at, table.position - at)?,
            target: None,
            status: StructureStatus::Interpreted,
            detail: "External module dependency".to_owned(),
        },
    )?;
    if let Some(module) = &mut image.netware {
        module.libraries.push(name);
    }
    Ok(())
}

fn symbol(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    table: &mut Table,
    debug: bool,
) -> Result<(), FormatError> {
    let at = table.position;
    let (name, section, offset) = if debug {
        let kind = table.byte(reader)?;
        let offset = table.word(reader)?;
        let name = table.name(reader)?;
        let section = match kind {
            0 => Some(Section::Data),
            1 => Some(Section::Code),
            _ => None,
        };
        (name, section, offset)
    } else {
        let name = table.name(reader)?;
        let value = table.word(reader)?;
        (
            name,
            Some(Section::from_flag(value, CODE_TARGET)),
            value & !CODE_TARGET,
        )
    };
    let target = section.and_then(|section| section.target(table.sections, offset, 1));
    let domain = section.map_or("absolute", Section::name);
    let backing = if target.is_some() {
        ""
    } else {
        ", no backing byte"
    };
    let label = if debug {
        table.label("Debug", "Shared debug")
    } else {
        table.label("Public", "Shared public")
    };
    record_symbol(
        reader,
        image,
        &name,
        if debug {
            SymbolKind::Defined
        } else {
            SymbolKind::Export
        },
        StructureRecord {
            name: format!("{label} {name}"),
            kind: if debug {
                StructureKind::DebugData
            } else {
                StructureKind::Name
            },
            record: reader.range(at, table.position - at)?,
            target,
            status: StructureStatus::Interpreted,
            detail: table.describe(format!("{domain} {offset:08X}{backing}")),
        },
    )
}

fn import(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    table: &mut Table,
) -> Result<(), FormatError> {
    let at = table.position;
    let name = table.name(reader)?;
    let count = table.word(reader)?;
    table.check_words(reader, count, 4)?;
    let label = table.label("Import", "Shared import");
    record_symbol(
        reader,
        image,
        &name,
        SymbolKind::Import,
        StructureRecord {
            name: format!("{label} {name}"),
            kind: StructureKind::Import,
            record: reader.range(at, table.position - at + u64::from(count) * 4)?,
            target: None,
            status: StructureStatus::Interpreted,
            detail: table.describe(format!(
                "{count} references, external destination unresolved"
            )),
        },
    )?;
    for _ in 0..count {
        fixup(reader, image, table, Some(&name))?;
    }
    Ok(())
}

fn record_symbol(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    name: &str,
    kind: SymbolKind,
    record: StructureRecord,
) -> Result<(), FormatError> {
    let symbol = Symbol {
        name: name.to_owned(),
        label: false,
        kind,
        library: None,
        ordinal: None,
        target: record.target.map_or(SymbolTarget::Unavailable, |target| {
            SymbolTarget::File(target.offset)
        }),
        record: record.record,
        size: None,
        detail: record.detail.clone(),
    };
    reader.record(image, record)?;
    if let Some(module) = &mut image.netware {
        module.symbols.push(symbol);
    }
    Ok(())
}

fn fixup(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    table: &mut Table,
    external: Option<&str>,
) -> Result<(), FormatError> {
    let at = table.position;
    let word = table.word(reader)?;
    let section = Section::from_flag(word, CODE_SITE);
    let relative = word & !(CODE_TARGET | CODE_SITE);
    let target = section.target(table.sections, relative, 4);
    let record = reader.range(at, 4)?;
    let detail = match external {
        Some(_) if word & CODE_TARGET == 0 => "PC-relative external",
        Some(_) => "absolute external",
        None if word & CODE_TARGET == 0 => "data-base fixup",
        None => "code-base fixup",
    };
    reader.record(
        image,
        StructureRecord {
            name: external.map_or_else(
                || table.label("Local fixup", "Shared local fixup"),
                |name| {
                    format!(
                        "{} {name}",
                        table.label("Import site", "Shared import site")
                    )
                },
            ),
            kind: StructureKind::Relocation,
            record,
            target,
            status: if target.is_some() {
                StructureStatus::Interpreted
            } else {
                StructureStatus::Unsupported
            },
            detail: table.describe(format!("{} {relative:08X}, {detail}", section.name())),
        },
    )?;
    let mut value = RelocatedValue::RuntimeDependent;
    if let (None, Some(site)) = (external, target) {
        // A local absolute fixup adds the selected section base to the stored word.
        let stored = u32::from_le_bytes(reader.read(site.offset.get())?);
        let base = Section::from_flag(word, CODE_TARGET);
        if let Some(destination) = base.target(table.sections, stored, 1) {
            value = if !table.shared && matches!(base, Section::Code) {
                RelocatedValue::Preferred(VirtualAddress::new(u64::from(stored)))
            } else {
                RelocatedValue::File(destination.offset)
            };
            reader.record(
                image,
                StructureRecord {
                    name: table.label("Local fixup destination", "Shared local fixup destination"),
                    kind: StructureKind::Relocation,
                    record: site,
                    target: Some(destination),
                    status: StructureStatus::Interpreted,
                    detail: table
                        .describe(format!("stored offset {stored:08X} in {}", base.name())),
                },
            )?;
        }
    }
    table.unbacked_write |= target.is_none();
    let known_write = target.or_else(|| {
        let section = section.range(table.sections)?;
        let relative = u64::from(relative);
        (relative < section.len).then(|| FileRange {
            offset: FileOffset::new(section.offset.get() + relative),
            len: section.len - relative,
        })
    });
    if let Some(source) = known_write {
        image.pointer_relocations.push(PointerRelocation {
            source,
            record,
            value,
        });
    }
    Ok(())
}
