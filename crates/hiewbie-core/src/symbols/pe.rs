//! Independently implemented from Microsoft's PE/COFF specification. The ordinary
//! import/export directories describe names and pointer slots, not loaded DLLs.

mod coff;
mod import_slots;
mod loader;
pub(super) mod raw_imports;

pub(crate) use import_slots::PeImportLoad;

use crate::file_text;
use std::collections::BTreeMap;

use super::{
    CodeExport, MAX_SYMBOL_NAME_BYTES, MAX_SYMBOLS, PeExportEntry, PeImportDescriptor,
    PeImportKind, Reader, Symbol, SymbolKind, SymbolTable, SymbolTarget, merged_spans, row, u16_at,
    u32_at, u64_at,
};
use crate::formats::{
    BinaryFormat, Endian, Executable, FileRange, FormatError, PeDirectory as Directory, Rva,
    VirtualAddress,
};
use crate::{ByteSource, FileOffset};

const LE: Endian = Endian::Little;
const RVA_END: u64 = u32::MAX as u64 + 1;
/// HIEW 8.63 shows an import whose name cannot be read this way.
const UNREADABLE_IMPORT: &str = "<n/a>";

struct ExportTable<'a> {
    directory: Directory,
    library: Option<String>,
    records: u64,
    addresses: &'a [u8],
    ordinal_base: u32,
}

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
) -> Result<SymbolTable, FormatError> {
    let mut table = SymbolTable::new(image);
    let dos = reader.read::<64>(0)?;
    if &dos[..2] != b"MZ" {
        return Err(reader.invalid("invalid PE DOS signature", 0));
    }
    let pe = u64::from(u32_at(&dos, 60, LE));
    let header = reader.read::<24>(pe)?;
    if &header[..4] != b"PE\0\0" {
        return Err(reader.invalid("invalid PE signature", pe));
    }
    let coff_symbols = u64::from(u32_at(&header, 12, LE));
    let coff_count = u64::from(u32_at(&header, 16, LE));
    let section_count = u16_at(&header, 6, LE);
    let optional = pe + 24; // `pe` is a DWORD, so this cannot overflow u64.
    let optional_size = u64::from(u16_at(&header, 20, LE));
    let (minimum, magic, width) = match image.format {
        BinaryFormat::Pe32 => (96, 0x10b, 4),
        BinaryFormat::Pe64 => (112, 0x20b, 8),
        _ => return Err(FormatError::Unsupported("non-PE symbol image")),
    };
    if optional_size < minimum {
        return Err(reader.invalid("truncated PE optional header", optional));
    }
    reader.range(optional, optional_size)?;
    if u16_at(&reader.read::<2>(optional)?, 0, LE) != magic {
        return Err(reader.invalid("PE symbol/image bitness mismatch", optional));
    }
    let declared = u64::from(u32_at(&reader.read::<4>(optional + minimum - 4)?, 0, LE));
    let directory_count = declared.min((optional_size - minimum) / Directory::SIZE);
    if directory_count < declared {
        reader.note(
            &mut table,
            &format!("PE data directory table: {declared} declared; {directory_count} complete in the optional header; remaining directories are unavailable."),
        )?;
    }
    let directory_base = optional + minimum;
    let exports = directory(reader, directory_base, directory_count, 0)?;
    let imports = image.pe_imports.ordinary;
    let bound = directory(reader, directory_base, directory_count, 11)?;
    let delay = image.pe_imports.delay;
    if exports.present() {
        inspect_optional(
            reader,
            &mut table,
            "PE export directory",
            |reader, table| parse_exports(reader, image, table, exports),
        )?;
    }
    if imports.present() {
        match parse_imports(
            reader,
            image,
            &mut table,
            imports,
            width,
            ImportPolicy::Inspect,
        ) {
            Ok(()) => {}
            Err(error @ FormatError::Invalid { .. }) => {
                reader.note(
                    &mut table,
                    &format!("PE ordinary import directory: {error}"),
                )?;
            }
            Err(error) => return Err(error),
        }
    }
    if delay.present() {
        inspect_optional(
            reader,
            &mut table,
            "PE delay-load imports",
            |reader, table| loader::delay(reader, image, table, delay, width),
        )?;
    }
    if bound.present() {
        inspect_optional(
            reader,
            &mut table,
            "PE bound-import directory",
            |reader, table| loader::bound(reader, image, table, bound),
        )?;
    }
    if coff_symbols != 0 || coff_count != 0 {
        let geometry = coff::Layout {
            offset: coff_symbols,
            count: coff_count,
            headers: optional + optional_size + u64::from(section_count) * 40,
            section_count: section_count.into(),
            record: 18,
        };
        inspect_optional(reader, &mut table, "COFF symbols", |reader, table| {
            coff::parse(reader, image, table, geometry)
        })?;
    }
    reader.note(&mut table, EXTERNAL_SYMBOLS)?;
    Ok(table)
}

/// The symbols of a COFF object file.
pub(super) fn parse_object<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
) -> Result<SymbolTable, FormatError> {
    let mut table = SymbolTable::new(image);
    let Some(object) = image.coff_object() else {
        return Err(FormatError::Unsupported("missing COFF object metadata"));
    };
    let Some(symbols) = object.symbols else {
        reader.note(&mut table, "The object file has no symbol table.")?;
        return Ok(table);
    };
    let layout = coff::Layout {
        offset: symbols.offset.get() - image.slice.offset.get(),
        count: symbols.len / object.symbol_size,
        headers: object.header + object.section_count * 40,
        section_count: u32::try_from(object.section_count).unwrap_or(u32::MAX),
        record: object.symbol_size,
    };
    inspect_optional(reader, &mut table, "COFF symbols", |reader, table| {
        coff::parse(reader, image, table, layout)
    })?;
    Ok(table)
}

/// The note that every PE symbol table ends with.
pub(super) const EXTERNAL_SYMBOLS: &str =
    "PE debug/PDB references are in Structures; external symbol files are not loaded.";

/// Checked import labels for Code without reading exports, COFF, or external DLLs.
pub(super) fn code_imports<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
) -> Result<BTreeMap<VirtualAddress, Option<Symbol>>, FormatError> {
    let directories = image.pe_imports;
    if directories.incomplete {
        return Err(FormatError::Unsupported(
            "incomplete PE import directory metadata",
        ));
    }
    let width = match image.format {
        BinaryFormat::Pe32 => 4,
        BinaryFormat::Pe64 => 8,
        _ => return Err(FormatError::Unsupported("non-PE symbol image")),
    };
    let mut table = SymbolTable::new(image);
    if directories.ordinary.present() {
        parse_imports(
            reader,
            image,
            &mut table,
            directories.ordinary,
            width,
            ImportPolicy::RequireComplete,
        )?;
    }
    if directories.delay.present() {
        loader::delay(reader, image, &mut table, directories.delay, width)?;
    }
    let mut slots = BTreeMap::new();
    for symbol in table.entries {
        if let SymbolTarget::ImportSlot(slot) = symbol.target {
            match slots.entry(slot) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert((!symbol.label).then_some(symbol));
                }
                std::collections::btree_map::Entry::Occupied(mut entry) => {
                    entry.insert(None);
                }
            }
        }
    }
    Ok(slots)
}

/// One name for every exported address with file bytes, for Decode and Hex.
/// Like HIEW 8.63, the last of several names of an ordinal wins, and the
/// first of several ordinals of an address.
pub(super) fn code_exports<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
) -> Result<BTreeMap<FileOffset, CodeExport>, FormatError> {
    let mut table = SymbolTable::new(image);
    if image.pe_exports.present() {
        parse_exports(reader, image, &mut table, image.pe_exports)?;
    }
    let mut names = BTreeMap::<FileOffset, CodeExport>::new();
    for (symbol, entry) in table.entries.into_iter().zip(table.pe_exports) {
        if entry.unreadable_name {
            continue;
        }
        let SymbolTarget::Virtual(address) = symbol.target else {
            continue;
        };
        let Ok(offset) = image.unique_va_to_file(address) else {
            continue;
        };
        // An address with several exports shows the first name in lexical
        // order, and the first `#ordinal` when no export has a name (DEC-17).
        if names
            .get(&offset)
            .is_some_and(|known| !entry.has_name || (known.named && known.name <= symbol.name))
        {
            continue;
        }
        let data = image
            .regions
            .iter()
            .find(|region| {
                address
                    .get()
                    .checked_sub(region.address.get())
                    .is_some_and(|within| within < region.memory_size)
            })
            .is_some_and(|region| !region.executable);
        names.insert(
            offset,
            CodeExport {
                name: symbol.name,
                named: entry.has_name,
                data,
            },
        );
    }
    Ok(names)
}

/// Each optional family is atomic. Its failed read work remains charged.
fn inspect_optional<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    table: &mut SymbolTable,
    label: &str,
    inspect: impl FnOnce(&mut Reader<'_, S>, &mut SymbolTable) -> Result<(), FormatError>,
) -> Result<(), FormatError> {
    let (entries, notes, text) = (table.entries.len(), table.notes.len(), reader.text_bytes);
    let descriptors = table.pe_import_descriptors.len();
    let exports = table.pe_exports.len();
    if let Err(error) = inspect(reader, table) {
        table.entries.truncate(entries);
        table.pe_import_descriptors.truncate(descriptors);
        table.pe_exports.truncate(exports);
        table.notes.truncate(notes);
        reader.text_bytes = text;
        reader.note(table, &format!("{label}: {error}"))?;
    }
    Ok(())
}

fn directory<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    base: u64,
    count: u64,
    index: u64,
) -> Result<Directory, FormatError> {
    if index >= count {
        return Ok(Directory { rva: 0, size: 0 });
    }
    let raw = reader.read::<8>(base + index * Directory::SIZE)?;
    Ok(Directory {
        rva: u64::from(u32_at(&raw, 0, LE)),
        size: u64::from(u32_at(&raw, 4, LE)),
    })
}

fn map<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &Executable,
    rva: u64,
    length: u64,
) -> Result<u64, FormatError> {
    if rva >= RVA_END || length > RVA_END - rva {
        return Err(reader.invalid("PE symbol RVA span exceeds 32 bits", 0));
    }
    reader.rva(image, rva, length)
}

fn directory_offset<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &Executable,
    directory: Directory,
    minimum: u64,
) -> Result<u64, FormatError> {
    if directory.rva == 0 || directory.size < minimum {
        return Err(reader.invalid("incomplete PE symbol directory", 0));
    }
    map(reader, image, directory.rva, directory.size)
}

fn address<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &Executable,
    rva: u64,
) -> Result<VirtualAddress, FormatError> {
    let address = image
        .rva_to_va(Rva::new(rva))
        .map_err(|_| reader.invalid("PE symbol virtual address overflow", 0))?;
    if image.format == BinaryFormat::Pe32 && address.get() > u64::from(u32::MAX) {
        return Err(reader.invalid("PE32 symbol virtual address exceeds 32 bits", 0));
    }
    Ok(address)
}

fn name<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    rva: u64,
    limit: u64,
) -> Result<String, FormatError> {
    let bytes = name_bytes(reader, image, rva, limit)?;
    Ok(file_text(&bytes))
}

/// Stop at the first mapping boundary, overlap, explicit RVA end, or NUL.
fn name_bytes<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    rva: u64,
    limit: u64,
) -> Result<Vec<u8>, FormatError> {
    if rva == 0 || rva >= limit {
        return Err(reader.invalid("invalid PE symbol name RVA", 0));
    }
    let offset = map(reader, image, rva, 1)?;
    let va = address(reader, image, rva)?.get();
    let mut length = limit.min(RVA_END) - rva;
    for region in &image.regions {
        if region.memory_size == 0 {
            continue;
        }
        let start = region.address.get();
        let backed_end = start
            .checked_add(region.memory_size.min(region.file.len))
            .ok_or_else(|| reader.invalid("PE symbol string mapping overflow", offset))?;
        if start <= va && va < backed_end {
            length = length.min(backed_end - va);
        } else if start > va {
            length = length.min(start - va);
        }
    }
    let end = offset
        .checked_add(length)
        .ok_or_else(|| reader.invalid("PE symbol string range overflow", offset))?;
    let bytes = reader.c_string_bytes(offset, end)?;
    if bytes.is_empty() {
        return Err(reader.invalid("empty PE symbol name", offset));
    }
    Ok(bytes)
}

fn mapped_table<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &Executable,
    rva: u64,
    count: u32,
    width: u64,
) -> Result<u64, FormatError> {
    if count as u64 > MAX_SYMBOLS as u64 {
        return Err(FormatError::Limit {
            resource: "symbol table entries",
            limit: MAX_SYMBOLS,
        });
    }
    if count == 0 {
        return Ok(0);
    }
    if rva == 0 {
        return Err(reader.invalid("missing PE symbol table RVA", 0));
    }
    let offset = map(reader, image, rva, u64::from(count) * width)?;
    reader.table(offset, u64::from(count), width)?;
    Ok(offset)
}

fn parse_exports<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    table: &mut SymbolTable,
    directory: Directory,
) -> Result<(), FormatError> {
    let offset = if directory.rva != 0 && directory.size == 0 {
        let offset = map(reader, image, directory.rva, 40)?;
        reader.note(table, "PE export directory has no declared size. Its stored entries cannot distinguish forwarders from targets.")?;
        offset
    } else {
        directory_offset(reader, image, directory, 40)?
    };
    let raw = reader.read::<40>(offset)?;
    let library_rva = u64::from(u32_at(&raw, 12, LE));
    let library = if library_rva == 0 {
        None
    } else {
        match row(name(reader, image, library_rva, RVA_END))? {
            Ok(library) => Some(library),
            Err(error) => {
                reader.note(table, &format!("PE export library name: {error}"))?;
                None
            }
        }
    };
    let base = u32_at(&raw, 16, LE);
    let function_count = u32_at(&raw, 20, LE);
    let name_count = u32_at(&raw, 24, LE);
    let functions = mapped_table(
        reader,
        image,
        u64::from(u32_at(&raw, 28, LE)),
        function_count,
        4,
    )?;
    let names = mapped_table(
        reader,
        image,
        u64::from(u32_at(&raw, 32, LE)),
        name_count,
        4,
    )?;
    let ordinals = mapped_table(
        reader,
        image,
        u64::from(u32_at(&raw, 36, LE)),
        name_count,
        2,
    )?;
    if function_count != 0 && base.checked_add(function_count - 1).is_none() {
        return Err(reader.invalid("PE export ordinal overflow", offset + 16));
    }
    let addresses = reader.bytes(functions, function_count as usize * 4)?;
    let name_pointers = reader.bytes(names, name_count as usize * 4)?;
    let ordinal_indexes = reader.bytes(ordinals, name_count as usize * 2)?;
    let exports = ExportTable {
        directory,
        library,
        records: functions,
        addresses: &addresses,
        ordinal_base: base,
    };
    let mut named = vec![false; function_count as usize];
    for index in 0..name_count as usize {
        let ordinal_index = usize::from(u16_at(&ordinal_indexes, index * 2, LE));
        if ordinal_index >= named.len() {
            reader.note(
                table,
                "PE export names with an ordinal outside the address table are omitted.",
            )?;
            continue;
        }
        let export_name = row(name(
            reader,
            image,
            u64::from(u32_at(&name_pointers, index * 4, LE)),
            RVA_END,
        ))?;
        if export_name.is_err() {
            reader.note(
                table,
                "PE exports whose name cannot be read keep their ordinal and address.",
            )?;
        }
        named[ordinal_index] = true;
        push_export(
            reader,
            image,
            table,
            &exports,
            ordinal_index,
            Some(export_name),
        )?;
    }
    for (index, has_name) in named.into_iter().enumerate() {
        if !has_name && u32_at(&addresses, index * 4, LE) != 0 {
            push_export(reader, image, table, &exports, index, None)?;
        }
    }
    Ok(())
}

fn push_export<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    table: &mut SymbolTable,
    exports: &ExportTable<'_>,
    index: usize,
    export_name: Option<Result<String, FormatError>>,
) -> Result<(), FormatError> {
    let rva = u64::from(u32_at(exports.addresses, index * 4, LE));
    let directory = exports.directory;
    let directory_end = directory.rva + directory.size; // validated by `map`
    let (target, mut detail, forwarder) = if rva == 0 {
        reader.note(
            table,
            "PE named exports with an empty address-table entry have no target.",
        )?;
        (
            SymbolTarget::Unavailable,
            "empty export address".to_owned(),
            None,
        )
    } else if directory.size == 0 {
        (
            SymbolTarget::Unavailable,
            "unknown export directory extent".to_owned(),
            None,
        )
    } else if (directory.rva..directory_end).contains(&rva) {
        match export_forwarder(reader, image, rva, directory_end) {
            Ok((source, forwarder)) => (
                SymbolTarget::PeExportForwarder(source),
                format!("forwarder to {forwarder}; external target unresolved"),
                Some(forwarder),
            ),
            Err(error @ FormatError::Invalid { .. }) => {
                reader.note(
                    table,
                    "Malformed PE export forwarders retain their address-table records.",
                )?;
                (
                    SymbolTarget::Unavailable,
                    format!("forwarder string unavailable: {error}"),
                    None,
                )
            }
            Err(error) => return Err(error),
        }
    } else {
        // Virtual targets may legitimately be zero-fill. Navigation separately
        // checks that the address has unambiguous, file-backed bytes.
        match row(address(reader, image, rva))? {
            Ok(address) => (
                SymbolTarget::Virtual(address),
                "export RVA".to_owned(),
                None,
            ),
            Err(error) => (
                SymbolTarget::Unavailable,
                format!("export RVA; {error}"),
                None,
            ),
        }
    };
    let (export_name, unreadable_name) = match export_name {
        Some(Err(error)) => {
            detail.push_str(&format!("; name unavailable: {error}"));
            (None, true)
        }
        Some(Ok(name)) => (Some(name), false),
        None => (None, false),
    };
    let record = reader.range(exports.records + index as u64 * 4, 4)?;
    let ordinal = u64::from(exports.ordinal_base) + index as u64;
    let metadata = PeExportEntry {
        symbol_index: table.entries.len(),
        rva: Rva::new(rva),
        has_name: export_name.is_some(),
        unreadable_name,
        forwarder,
    };
    reader.push(
        table,
        Symbol {
            // The ordinal is how a program and Decode name such an export.
            name: export_name.unwrap_or_else(|| format!("#{ordinal}")),
            label: false,
            kind: SymbolKind::Export,
            library: exports.library.clone(),
            ordinal: Some(ordinal),
            target,
            record,
            size: None,
            detail,
        },
    )?;
    table.pe_exports.push(metadata);
    Ok(())
}

fn export_forwarder<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    rva: u64,
    directory_end: u64,
) -> Result<(FileRange, String), FormatError> {
    let bytes = name_bytes(reader, image, rva, directory_end)?;
    if bytes.len() == MAX_SYMBOL_NAME_BYTES && bytes.ends_with(b"...") {
        return Err(reader.invalid("PE export forwarder string is too long", 0));
    }
    let length = bytes.len() as u64 + 1; // Include the stored terminator.
    let offset = map(reader, image, rva, length)?;
    let source = reader.range(offset, length)?;
    let forwarder = file_text(&bytes);
    reader.retain_text(forwarder.len())?;
    Ok((source, forwarder))
}

struct OrdinaryImport {
    lookup: u64,
    timestamp: u32,
    forwarder: u32,
    library: u64,
    iat: u64,
}

impl OrdinaryImport {
    fn decode(bytes: &[u8]) -> Self {
        Self {
            lookup: u64::from(u32_at(bytes, 0, LE)),
            timestamp: u32_at(bytes, 4, LE),
            forwarder: u32_at(bytes, 8, LE),
            library: u64::from(u32_at(bytes, 12, LE)),
            iat: u64::from(u32_at(bytes, 16, LE)),
        }
    }

    fn bound(&self) -> bool {
        self.timestamp != 0
    }

    /// Like HIEW 8.63, take the names from the import address table when the
    /// lookup table does not map. A bound address table has none.
    fn lookup_is_lost<S: ByteSource>(&self, reader: &Reader<'_, S>, image: &Executable) -> bool {
        self.lookup != 0 && !self.bound() && map(reader, image, self.lookup, 1).is_err()
    }

    fn lookup_or_iat<S: ByteSource>(
        &self,
        reader: &Reader<'_, S>,
        image: &Executable,
        descriptor: u64,
    ) -> Result<u64, FormatError> {
        if self.iat == 0 {
            return Err(reader.invalid("missing PE import address table", descriptor + 16));
        }
        // The IAT supplies slot extents when the INT is absent, including bound-only DLLs.
        Ok(if self.lookup == 0 || self.lookup_is_lost(reader, image) {
            self.iat
        } else {
            self.lookup
        })
    }
}

fn parse_imports<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    table: &mut SymbolTable,
    directory: Directory,
    width: u64,
    policy: ImportPolicy,
) -> Result<(), FormatError> {
    const SIZE: u64 = 20;
    let (offset, full_range) = match directory_offset(reader, image, directory, SIZE) {
        Ok(offset) => (offset, true),
        Err(FormatError::Invalid { .. })
            if policy == ImportPolicy::Inspect
                && directory.rva != 0
                && (directory.size == 0 || directory.size >= SIZE) =>
        {
            let offset = map(reader, image, directory.rva, SIZE)?;
            reader.note(table, "PE ordinary import directory has an unchecked declared extent; only the checked prefix is shown.")?;
            (offset, false)
        }
        Err(error) => return Err(error),
    };
    for index in 0..=MAX_SYMBOLS {
        let relative = index as u64 * SIZE;
        // A zero-size descriptor table can still be displayed. Check every
        // prefix through the terminator and keep the loader's stricter rule.
        if directory.size != 0 && directory.size.saturating_sub(relative) < SIZE {
            return Err(reader.invalid("unterminated PE import directory", offset + relative));
        }
        if !full_range {
            map(reader, image, directory.rva, relative + SIZE)?;
        }
        let at = offset + relative;
        let raw = reader.read::<20>(at)?;
        if raw.iter().all(|byte| *byte == 0) {
            return Ok(());
        }
        if index == MAX_SYMBOLS {
            return Err(FormatError::Limit {
                resource: "PE import descriptors",
                limit: MAX_SYMBOLS,
            });
        }
        let imports = OrdinaryImport::decode(&raw);
        let (first, notes, text) = (table.entries.len(), table.notes.len(), reader.text_bytes);
        let (library, outcome) = match name(reader, image, imports.library, RVA_END) {
            Ok(library) => {
                let outcome =
                    parse_ordinary_thunks(reader, image, table, &imports, &library, at, width);
                (library, outcome)
            }
            Err(error @ FormatError::Invalid { .. }) if policy == ImportPolicy::Inspect => (
                format!("<ordinary DLL descriptor {}>", index + 1),
                Err(error),
            ),
            Err(error) => return Err(error),
        };
        let hints = match outcome {
            Ok(hints) => hints,
            Err(error @ FormatError::Invalid { .. }) if policy == ImportPolicy::Inspect => {
                // A failed thunk group has no trustworthy paired terminator.
                // Keep its descriptor and charge every read made during inspection.
                table.entries.truncate(first);
                table.notes.truncate(notes);
                reader.text_bytes = text;
                reader.note(
                    table,
                    "Malformed ordinary PE imports retain their checked DLL descriptors.",
                )?;
                loader::dependency(
                    reader,
                    table,
                    at,
                    SIZE,
                    library.clone(),
                    format!("ordinary DLL descriptor; import entries unavailable: {error}"),
                )?;
                Vec::new()
            }
            Err(error) => return Err(error),
        };
        let symbols = first..table.entries.len();
        reader.push_pe_import_descriptor(
            table,
            PeImportDescriptor {
                kind: PeImportKind::Ordinary,
                name: library,
                record: reader.range(at, SIZE)?,
                symbols,
                hints,
            },
        )?;
    }
    Err(FormatError::Limit {
        resource: "PE import descriptors",
        limit: MAX_SYMBOLS,
    })
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ImportPolicy {
    Inspect,
    RequireComplete,
}

fn parse_ordinary_thunks<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    table: &mut SymbolTable,
    imports: &OrdinaryImport,
    library: &str,
    descriptor: u64,
    width: u64,
) -> Result<Vec<u16>, FormatError> {
    let OrdinaryImport {
        lookup,
        timestamp,
        forwarder,
        iat,
        ..
    } = *imports;
    let bound = imports.bound();
    if bound || !matches!(forwarder, 0 | u32::MAX) {
        reader.note(table, "PE import binding/forwarder-chain metadata is not resolved; targets are IAT pointer slots.")?;
    }
    if lookup == 0 && bound {
        reader.note(table, "PE bound-only imports without a lookup table retain the DLL descriptor; bound IAT values do not supply names or ordinals.")?;
        loader::dependency(
            reader,
            table,
            descriptor,
            20,
            library.to_owned(),
            format!(
                "ordinary bound DLL descriptor; timestamp 0x{timestamp:08X}; IAT RVA 0x{iat:X}; names unavailable"
            ),
        )?;
        return Ok(Vec::new());
    }
    if lookup == 0 {
        reader.note(table, "PE imports without a lookup table use the validated unbound IAT as name/ordinal metadata.")?;
    } else if imports.lookup_is_lost(reader, image) {
        reader.note(table, "PE imports with an unmapped lookup table use the validated unbound IAT as name/ordinal metadata.")?;
    }
    parse_thunks(
        reader,
        image,
        table,
        Thunks {
            lookup: imports.lookup_or_iat(reader, image, descriptor)?,
            iat,
            width,
            library,
            source: ImportSource::Ordinary,
        },
    )
}

#[derive(Clone, Copy)]
enum ImportSource {
    Ordinary,
    Delay { domain: loader::AddressDomain },
}

struct Thunks<'a> {
    lookup: u64,
    iat: u64,
    width: u64,
    library: &'a str,
    source: ImportSource,
}

/// Read one import table and return the hint of each entry.
fn parse_thunks<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    table: &mut SymbolTable,
    thunks: Thunks<'_>,
) -> Result<Vec<u16>, FormatError> {
    let Thunks {
        lookup,
        iat,
        width,
        library,
        source,
    } = thunks;
    let ordinal_flag = if width == 8 { 1u64 << 63 } else { 1u64 << 31 };
    let slot = match source {
        ImportSource::Ordinary => "IAT pointer slot",
        ImportSource::Delay {
            domain: loader::AddressDomain::Rva,
        } => "delay IAT pointer slot (RVA descriptor)",
        ImportSource::Delay {
            domain: loader::AddressDomain::Va32,
        } => "delay IAT pointer slot (legacy VA descriptor)",
    };
    let mut hints = Vec::new();
    for index in 0..=MAX_SYMBOLS {
        let delta = index as u64 * width;
        let lookup_offset = map(reader, image, lookup + delta, width)?;
        let value = thunk(reader, lookup_offset, width)?;
        let iat_offset = map(reader, image, iat + delta, width)?;
        if value == 0 {
            if lookup != iat && thunk(reader, iat_offset, width)? != 0 {
                return Err(reader.invalid("PE IAT lacks its matching terminator", iat_offset));
            }
            return Ok(hints);
        }
        if index == MAX_SYMBOLS {
            break;
        }
        let (import_name, ordinal, hint, detail) = if value & ordinal_flag != 0 {
            if value & !(ordinal_flag | 0xffff) != 0 {
                return Err(reader.invalid("reserved bits in PE ordinal import", lookup_offset));
            }
            let ordinal = value & 0xffff;
            (
                format!("#{ordinal}"),
                Some(ordinal),
                0,
                format!("ordinal import; {slot}"),
            )
        } else {
            let name_rva = match source {
                ImportSource::Delay {
                    domain: loader::AddressDomain::Va32,
                } => loader::AddressDomain::Va32.rva(reader, image, value, lookup_offset)?,
                _ if value <= 0x7fff_ffff => value,
                _ => {
                    return Err(reader.invalid(
                        "reserved bits or bound address in PE name import",
                        lookup_offset,
                    ));
                }
            };
            if name_rva == 0 {
                return Err(reader.invalid("missing PE import name RVA", lookup_offset));
            }
            match row(hint_and_name(reader, image, name_rva))? {
                Ok((hint, name)) => (name, None, hint, format!("hint {hint}; {slot}")),
                // Without a lookup table the value may be a bound address.
                Err(error) if lookup == iat => return Err(error),
                Err(error) => {
                    reader.note(
                        table,
                        "PE imports whose name cannot be read keep their address-table slot.",
                    )?;
                    (
                        UNREADABLE_IMPORT.to_owned(),
                        None,
                        0,
                        format!("name unavailable: {error}; {slot}"),
                    )
                }
            }
        };
        let target = SymbolTarget::ImportSlot(address(reader, image, iat + delta)?);
        let record = reader.range(lookup_offset, width)?;
        reader.push(
            table,
            Symbol {
                label: import_name == UNREADABLE_IMPORT,
                name: import_name,
                kind: SymbolKind::Import,
                library: Some(library.to_owned()),
                ordinal,
                target,
                record,
                size: None,
                detail,
            },
        )?;
        hints.push(hint);
    }
    Err(FormatError::Limit {
        resource: "PE import thunks",
        limit: MAX_SYMBOLS,
    })
}

fn hint_and_name<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    rva: u64,
) -> Result<(u16, String), FormatError> {
    let offset = map(reader, image, rva, 2)?;
    let hint = u16_at(&reader.read::<2>(offset)?, 0, LE);
    Ok((hint, name(reader, image, rva + 2, RVA_END)?))
}

fn thunk<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    offset: u64,
    width: u64,
) -> Result<u64, FormatError> {
    if width == 8 {
        Ok(u64_at(&reader.read::<8>(offset)?, 0, LE))
    } else {
        Ok(u64::from(u32_at(&reader.read::<4>(offset)?, 0, LE)))
    }
}

#[cfg(test)]
#[path = "pe_tests.rs"]
mod tests;
