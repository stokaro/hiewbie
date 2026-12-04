//! Prepare shared ELF reference metadata without blocking on whole tables.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::super::{DynamicTable, relocation_loader};
use super::{
    BranchWrites, ElfBranchPointers, MAX_RELOCATIONS, PackedDecoder, PointerSources, Table,
    UNSUPPORTED_BRANCH_MACHINE, packed_aliases_other_table, packed_table, relocation,
    supports_branch_pointers, tables,
};
use crate::formats::elf::dynamic::DynamicMetadata;
use crate::formats::{Executable, FormatError, PointerRelocation, RelocatedValue};
use crate::symbols::{Reader, relocation_reader};
use crate::{ByteSource, Document};

const MAX_RECORD_BYTES: usize = 24;
const MAX_RECORD_WORK: usize = 128;
const RELR_RECORD_WORK: usize = 8; // A bitmap can describe up to 63 writes.

pub(crate) struct ElfReferenceMetadata {
    pub(crate) pointers: Vec<PointerRelocation>,
    pub(crate) incomplete: bool,
    pub(crate) branch_pointers: Result<ElfBranchPointers, FormatError>,
}

#[derive(Debug)]
pub(crate) struct ElfReferenceLoad {
    tables: VecDeque<(Table, bool)>,
    compressed: Vec<(u64, u64)>,
    offset: u64,
    partial: [u8; MAX_RECORD_BYTES],
    partial_len: usize,
    seen: BTreeSet<u64>,
    packed: Option<PackedDecoder>,
    pointers: Option<PointerSources>,
    branch: Option<BranchWrites>,
    mapping_checks: usize,
    read_bytes: usize,
}

impl ElfReferenceLoad {
    pub(crate) const fn bytes_read(&self) -> usize {
        self.read_bytes
    }

    pub(in crate::symbols) fn new<S: ByteSource>(
        reader: &mut Reader<'_, S>,
        image: &Executable,
        table: &DynamicTable,
        compressed: Vec<(u64, u64)>,
    ) -> Result<Self, FormatError> {
        let loader = relocation_loader(reader, image, table, &compressed)?;
        if packed_aliases_other_table(&loader) {
            return Err(reader.invalid("ELF packed relocations alias another table", 0));
        }
        let mut tables: VecDeque<_> = tables(&loader, reader)?
            .into_iter()
            .map(|table| (table, false))
            .collect();
        if let Some(table) = packed_table(&loader, reader)? {
            tables.push_back((table, true));
        }
        let mapping_checks = loader.mapping_checks.get();
        Ok(Self {
            tables,
            compressed,
            offset: 0,
            partial: [0; MAX_RECORD_BYTES],
            partial_len: 0,
            seen: BTreeSet::new(),
            packed: None,
            pointers: Some(PointerSources::new(image)),
            branch: supports_branch_pointers(image).then(BranchWrites::default),
            mapping_checks,
            read_bytes: reader.read_bytes,
        })
    }

    /// Return the completed metadata and any budget left for searching code.
    pub(crate) fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        image: &Executable,
        mut budget: usize,
    ) -> Result<Option<(ElfReferenceMetadata, usize)>, FormatError> {
        let Some(DynamicMetadata::Table(table)) = &image.elf_dynamic else {
            return Err(FormatError::Unsupported(
                "ELF dynamic relocation metadata is unavailable",
            ));
        };
        let mut reader = relocation_reader(document, image)?;
        reader.read_bytes = self.read_bytes;
        // The plan holds all table spans. The remaining mapping checks need
        // only the selected image and its compressed section ranges.
        let compressed = std::mem::take(&mut self.compressed);
        let loader = super::super::Loader {
            image,
            table,
            tags: BTreeMap::new(),
            compressed: &compressed,
            mapping_checks: Cell::new(self.mapping_checks),
        };
        let result = self.read_tables(&loader, &mut reader, &mut budget);
        self.mapping_checks = loader.mapping_checks.get();
        self.read_bytes = reader.read_bytes;
        if result? {
            let (pointers, incomplete) = self
                .pointers
                .take()
                .and_then(|sources| sources.finish(&loader).ok())
                .unwrap_or_else(|| (Vec::new(), true));
            let branch_pointers = self
                .branch
                .take()
                .map(BranchWrites::finish)
                .ok_or(FormatError::Unsupported(UNSUPPORTED_BRANCH_MACHINE));
            return Ok(Some((
                ElfReferenceMetadata {
                    pointers,
                    incomplete,
                    branch_pointers,
                },
                budget,
            )));
        }
        self.compressed = compressed;
        Ok(None)
    }

    fn read_tables<S: ByteSource>(
        &mut self,
        loader: &super::super::Loader<'_>,
        reader: &mut Reader<'_, S>,
        budget: &mut usize,
    ) -> Result<bool, FormatError> {
        let mut work = MAX_RECORD_WORK;
        let mut buffer = [0; MAX_RECORD_BYTES * MAX_RECORD_WORK];
        while let Some(&(table, packed)) = self.tables.front() {
            let weight = if packed { RELR_RECORD_WORK } else { 1 };
            let room = (work / weight) * table.width;
            if room <= self.partial_len || *budget == 0 {
                return Ok(false);
            }
            if packed && self.packed.is_none() {
                self.packed = Some(PackedDecoder::new(
                    table,
                    MAX_RELOCATIONS - self.seen.len(),
                )?);
                self.seen.clear();
            }
            let count = (*budget)
                .min(room - self.partial_len)
                .min((table.size - self.offset) as usize);
            let at = table.offset + self.offset;
            let loaded = self.partial_len + count;
            buffer[..self.partial_len].copy_from_slice(&self.partial[..self.partial_len]);
            reader.read_into(at, &mut buffer[self.partial_len..loaded])?;
            *budget -= count;
            self.offset += count as u64;
            let start = at - self.partial_len as u64;
            let chunks = buffer[..loaded].chunks_exact(table.width);
            let remainder = chunks.remainder();
            self.partial[..remainder.len()].copy_from_slice(remainder);
            self.partial_len = remainder.len();
            for (index, bytes) in chunks.enumerate() {
                let offset = start + (index * table.width) as u64;
                if packed {
                    self.add_packed(loader, reader, offset, bytes)?;
                } else if self.seen.insert(offset) {
                    let record = relocation(loader, reader, offset, bytes)?;
                    if let Some(branch) = &mut self.branch {
                        branch.add(loader.image, record);
                    }
                    if let Some(pointers) = &mut self.pointers
                        && pointers.add_record(loader, reader, record).is_err()
                    {
                        // A mapping-limit failure affects data slots only.
                        self.pointers = None;
                    }
                }
                work -= weight;
            }
            if self.offset == table.size {
                self.tables.pop_front();
                self.offset = 0;
            }
        }
        Ok(true)
    }

    fn add_packed<S: ByteSource>(
        &mut self,
        loader: &super::super::Loader<'_>,
        reader: &Reader<'_, S>,
        offset: u64,
        bytes: &[u8],
    ) -> Result<(), FormatError> {
        let packed = self
            .packed
            .as_mut()
            .ok_or(FormatError::Unsupported("missing ELF RELR decoder state"))?;
        let width = bytes.len() as u64;
        let record = reader.range(offset, width)?;
        for address in packed.decode(loader, reader, offset, bytes)? {
            if let Some(branch) = &mut self.branch {
                branch.packed(address, width);
            }
            if let Some(pointers) = &mut self.pointers
                && pointers
                    .add(
                        loader,
                        reader,
                        address,
                        width,
                        record,
                        RelocatedValue::Stored,
                    )
                    .is_err()
            {
                self.pointers = None;
            }
        }
        Ok(())
    }
}
