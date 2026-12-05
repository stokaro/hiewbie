use super::binds::BindLoad;
use super::chains::{ChainLoad, FirmwareLoad};
use super::indirect::IndirectLoad;
use super::rebase::RebaseLoad;
use super::{Checkpoint, Data, Kind, MAX_PAYLOAD_BYTES};
use crate::formats::macho::dyld::Payload;
use crate::formats::{Executable, FormatError, PointerRelocation};
use crate::symbols::macho::{LoadCommands, Metadata, finish_relocation_references};
use crate::symbols::{Reader, SymbolTable, relocation_reader};
use crate::{ByteSource, Document, MAX_READ_BYTES};

type References = (Vec<PointerRelocation>, bool);

#[derive(Debug)]
enum PayloadParser {
    Rebase(RebaseLoad),
    Bind(BindLoad),
    Chains(Box<ChainLoad>),
    Firmware(FirmwareLoad),
}

#[derive(Debug)]
struct PayloadLoad {
    label: String,
    bytes: Vec<u8>,
    checkpoint: Checkpoint,
    parser: PayloadParser,
}

#[derive(Debug)]
enum Commands {
    Loading(Box<LoadCommands>),
    Complete(Metadata),
}

/// Owns the unfinished metadata for one selected image. No pointers leave
/// this job until the binding families have been checked for conflicts.
#[derive(Debug)]
pub(crate) struct MachReferenceLoad {
    commands: Commands,
    output: SymbolTable,
    payload_index: usize,
    payload_load: Option<PayloadLoad>,
    indirect_load: Option<(Checkpoint, IndirectLoad)>,
    read_bytes: usize,
    text_bytes: usize,
}

impl MachReferenceLoad {
    pub(crate) const fn bytes_read(&self) -> usize {
        self.read_bytes
    }

    pub(crate) fn new(image: &Executable) -> Self {
        let mut output = SymbolTable::new(image);
        output.dyld_reference_sources = Some(Default::default());
        Self {
            commands: Commands::Loading(Box::default()),
            output,
            payload_index: 0,
            payload_load: None,
            indirect_load: None,
            read_bytes: 0,
            text_bytes: 0,
        }
    }

    pub(crate) fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        image: &Executable,
        budget: &mut usize,
    ) -> Result<Option<References>, FormatError> {
        let mut reader = relocation_reader(document, image)?;
        reader.read_bytes = self.read_bytes;
        reader.text_bytes = self.text_bytes;
        let result = self.advance(&mut reader, image, budget);
        self.read_bytes = reader.read_bytes;
        self.text_bytes = reader.text_bytes;
        result
    }

    fn advance<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &Executable,
        budget: &mut usize,
    ) -> Result<Option<References>, FormatError> {
        let dyld = &image.mach_o_dyld;
        if dyld.rebase_descriptors_incomplete {
            return Ok(Some((Vec::new(), true)));
        }
        if !dyld.payloads.iter().any(|payload| {
            matches!(
                payload.kind,
                Kind::Rebase | Kind::Chains | Kind::FirmwareChains(_)
            ) || dyld.permits_threaded(*payload)
        }) {
            return Ok(Some((Vec::new(), false)));
        }
        let metadata = match &mut self.commands {
            Commands::Loading(load) => {
                if let Some(metadata) = load.step(reader, image, budget)? {
                    self.commands = Commands::Complete(metadata);
                }
                return Ok(None);
            }
            Commands::Complete(metadata) => metadata,
        };
        while let Some(&payload) = dyld.payloads.get(self.payload_index) {
            if payload.kind == Kind::Exports {
                self.payload_index += 1;
                continue;
            }
            if *budget == 0 {
                return Ok(None);
            }
            let mut load = self.payload_load.take().unwrap_or_else(|| PayloadLoad {
                label: payload.name(),
                bytes: Vec::new(),
                checkpoint: Checkpoint::new(reader, &self.output),
                parser: match payload.kind {
                    Kind::Rebase => PayloadParser::Rebase(RebaseLoad::default()),
                    Kind::Chains => PayloadParser::Chains(Box::default()),
                    Kind::FirmwareChains(starts) => {
                        PayloadParser::Firmware(FirmwareLoad::new(starts))
                    }
                    _ => PayloadParser::Bind(BindLoad::new(payload, image)),
                },
            });
            match load.advance(reader, image, metadata, payload, &mut self.output, budget) {
                Ok(false) => self.payload_load = Some(load),
                Ok(true) => self.payload_index += 1,
                Err(error) => {
                    load.checkpoint
                        .fail(reader, &mut self.output, &load.label, error)?;
                    if let Some(sources) = &mut self.output.dyld_reference_sources {
                        sources.incomplete = true;
                        sources.stored_bindings_incomplete |= matches!(
                            payload.kind,
                            Kind::Bind
                                | Kind::WeakBind
                                | Kind::LazyBind
                                | Kind::Chains
                                | Kind::FirmwareChains(_)
                        );
                    }
                    self.payload_index += 1;
                }
            }
            return Ok(None);
        }
        if let Some((offset, count)) = metadata.indirect {
            let (checkpoint, load) = match self.indirect_load.take() {
                Some((checkpoint, load)) => (checkpoint, Ok(Some(load))),
                None => (
                    Checkpoint::new(reader, &self.output),
                    IndirectLoad::new(reader, image, metadata, offset, count, &self.output),
                ),
            };
            let complete = match load {
                Ok(Some(mut load)) => {
                    match load.step(reader, image, metadata, &mut self.output, budget) {
                        Ok(false) => {
                            self.indirect_load = Some((checkpoint, load));
                            return Ok(None);
                        }
                        result => result,
                    }
                }
                Ok(None) => Ok(true),
                Err(error) => Err(error),
            };
            if let Err(error) = complete {
                checkpoint.fail(
                    reader,
                    &mut self.output,
                    "LC_DYSYMTAB indirect symbols",
                    error,
                )?;
                if let Some(sources) = &mut self.output.dyld_reference_sources {
                    // Unknown import claims can intersect any candidate slot.
                    sources.pointers.clear();
                    sources.incomplete = true;
                }
            }
        }
        let output = std::mem::replace(&mut self.output, SymbolTable::new(image));
        Ok(Some(finish_relocation_references(image, output)))
    }
}

impl PayloadLoad {
    fn advance<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &Executable,
        metadata: &Metadata,
        payload: Payload,
        output: &mut SymbolTable,
        budget: &mut usize,
    ) -> Result<bool, FormatError> {
        let length = payload.length as usize;
        if length > MAX_PAYLOAD_BYTES {
            return Err(FormatError::Limit {
                resource: "Mach-O dyld payload bytes",
                limit: MAX_PAYLOAD_BYTES,
            });
        }
        if self.bytes.is_empty() {
            reader.range(payload.offset, u64::from(payload.length))?;
        }
        let filled = self.bytes.len();
        let count = (length - filled).min(*budget).min(MAX_READ_BYTES);
        self.bytes.resize(filled + count, 0);
        if count != 0 {
            reader.read_into(payload.offset + filled as u64, &mut self.bytes[filled..])?;
            *budget -= count;
        }
        if self.bytes.len() < length {
            return Ok(false);
        }
        let data = Data {
            bytes: &self.bytes,
            offset: payload.offset,
            label: &self.label,
        };
        match &mut self.parser {
            PayloadParser::Rebase(load) => load.step(reader, image, metadata, data, output, budget),
            PayloadParser::Bind(load) => load.step(reader, image, metadata, data, output, budget),
            PayloadParser::Chains(load) => load.step(reader, image, metadata, data, output, budget),
            PayloadParser::Firmware(load) => {
                load.step(reader, image, metadata, data, output, budget)
            }
        }
    }
}
