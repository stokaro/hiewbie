use super::{Chain, Checkpoint, Import, Layout, Pages, Walk, preferred_base, segment_failed};
use crate::ByteSource;
use crate::formats::{Executable, FormatError};
use crate::symbols::macho::Metadata;
use crate::symbols::{MAX_SYMBOLS, Reader, SymbolTable};
use std::collections::{BTreeMap, btree_map::Entry};

const PAGE_SIZE: u64 = 0x1000;

#[derive(Debug)]
pub(in crate::symbols::macho::dyld) struct Threaded {
    capacity: usize,
    imports: Vec<Import>,
    import_text: usize,
    starts: BTreeMap<(usize, u64), Start>,
    base: u64,
    active: Option<Active>,
    emitted_imports: usize,
}

#[derive(Debug)]
struct Start {
    offset: u64,
    opcode: u64,
}

#[derive(Debug)]
struct Active {
    segment: usize,
    page: u64,
    walk: Walk,
    visited: BTreeMap<u64, u64>,
    checkpoint: Checkpoint,
}

impl Threaded {
    pub(in crate::symbols::macho::dyld) fn new(capacity: usize) -> Self {
        Self {
            capacity,
            imports: Vec::new(),
            import_text: 0,
            starts: BTreeMap::new(),
            base: 0,
            active: None,
            emitted_imports: 0,
        }
    }

    pub(in crate::symbols::macho::dyld) fn add_target<S: ByteSource>(
        &mut self,
        reader: &Reader<'_, S>,
        name: &[u8],
        library: (&str, Option<u64>),
        weak: bool,
        addend: i64,
        record: u64,
    ) -> Result<(), FormatError> {
        if self.imports.len() == self.capacity {
            return Err(reader.invalid("Mach-O threaded bind target exceeds its table", record));
        }
        let name = String::from_utf8_lossy(name).into_owned();
        let (library, ordinal) = library;
        self.import_text += name.len() + library.len();
        if self.import_text > super::super::MAX_IMPORT_TEXT_BYTES {
            return Err(FormatError::Limit {
                resource: "Mach-O threaded bind target text",
                limit: super::super::MAX_IMPORT_TEXT_BYTES,
            });
        }
        self.imports.push(Import {
            name: Some(name),
            name_offset: 0,
            library: Some(library.to_owned()),
            ordinal,
            weak,
            addend,
            record,
            width: 1,
            record_problem: None,
        });
        Ok(())
    }

    pub(in crate::symbols::macho::dyld) fn add_start<S: ByteSource>(
        &mut self,
        reader: &Reader<'_, S>,
        metadata: &Metadata,
        segment: usize,
        offset: u64,
        opcode: u64,
    ) -> Result<(), FormatError> {
        if self.starts.len() == MAX_SYMBOLS {
            return Err(FormatError::Limit {
                resource: "Mach-O threaded bind chain starts",
                limit: MAX_SYMBOLS,
            });
        }
        // All starts are collected before the walker removes the first one.
        if self.starts.is_empty() {
            self.base = preferred_base(reader, metadata, opcode)?;
        }
        let Entry::Vacant(entry) = self.starts.entry((segment, offset / PAGE_SIZE)) else {
            return Err(reader.invalid("duplicate Mach-O threaded bind page start", opcode));
        };
        entry.insert(Start { offset, opcode });
        Ok(())
    }

    pub(in crate::symbols::macho::dyld) fn step<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &Executable,
        metadata: &Metadata,
        label: &str,
        output: &mut SymbolTable,
        budget: &mut usize,
    ) -> Result<bool, FormatError> {
        let layout = Layout {
            image,
            metadata,
            imports: &self.imports,
        };
        for _ in 0..128 {
            if let Some(active) = &mut self.active {
                let pages = Pages {
                    chain: Chain {
                        layout: &layout,
                        label,
                        format: 1,
                        base: self.base,
                        max_valid_pointer: 0,
                    },
                    segment: &metadata.segments[active.segment],
                    size: PAGE_SIZE,
                };
                match active.walk.advance(
                    reader,
                    &pages,
                    active.page * PAGE_SIZE,
                    &mut active.visited,
                    output,
                    budget,
                ) {
                    Ok(true) => self.active = None,
                    Ok(false) if *budget == 0 => return Ok(false),
                    Ok(false) => {}
                    Err(error) => {
                        if let Some(active) = self.active.take() {
                            segment_failed(
                                reader,
                                output,
                                label,
                                active.segment,
                                active.checkpoint,
                                error,
                            )?;
                        }
                    }
                }
            } else if let Some(((segment, page), start)) = self.starts.pop_first() {
                let checkpoint = Checkpoint::new(reader, output);
                // VM_PROT_WRITE without VM_PROT_EXECUTE.
                if metadata.segments[segment].initial_protection & 6 != 2 {
                    let error = reader.invalid(
                        "Mach-O threaded bind start requires a writable non-executable segment",
                        start.opcode,
                    );
                    segment_failed(reader, output, label, segment, checkpoint, error)?;
                    continue;
                }
                self.active = Some(Active {
                    segment,
                    page,
                    checkpoint,
                    walk: Walk {
                        in_page: start.offset % PAGE_SIZE,
                        origin: start.opcode,
                        location: None,
                        bytes: [0; 8],
                        filled: 0,
                    },
                    visited: BTreeMap::new(),
                });
            } else if let Some(import) = self.imports.get(self.emitted_imports) {
                import.emit(reader, output, label, self.emitted_imports)?;
                self.emitted_imports += 1;
            } else {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
