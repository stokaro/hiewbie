//! Code rows from a decoder that an extension contributes (ADR 0015).
//!
//! The analysis asks the decoder for a batch of instructions at the first row
//! that it has not decoded yet, checks the batch and keeps it for the
//! document revision, architecture and profile. Scrolling over decoded rows
//! does not call the decoder again. When the decoder fails, its plugin stops
//! for this document and Code shows the bytes as data with the reason.

use std::collections::HashMap;
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use super::{
    Analysis, BranchLink, CodeRow, LabelKey, LoaderOperand, ObjectLink, PointerKey,
    RAW_ADDRESS_OVERFLOW, label_number, replace_text, retarget,
};
use crate::extensions::file_too_large;
use crate::formats::{self, Endian, Executable, VirtualAddress};
use crate::instructions::{
    AddressOperand, AssembleRequest, AssemblyReply, BranchTarget, BundleLayout, Configuration,
    ContributedArchitecture, ContributedInstruction, ContributedName, ContributedStatus,
    CpuProfile, DecodeMode, DecodeRequest, DecoderSetup, Decoders, MAX_BATCH_INSTRUCTIONS,
    MAX_DECODER_CONFIG_BYTES, MAX_ROW_BYTES, MachineFacts, ProfileChoice, RecordWindow,
    StaticTarget, TargetKind, check_batch, check_candidates, check_setup, contributed_decoded,
    mapped_data,
};
use crate::{ByteSource, Document, DocumentRevision, Error, FileOffset};

mod elf_code;

#[cfg(test)]
mod tests;

/// The most instructions kept for one document. A screen needs a few dozen.
const MAX_CACHED_INSTRUCTIONS: usize = 4096;
/// The most instructions that one step of a reference scan asks for. Each
/// call has its own time limit, and a scan can be canceled only between two
/// steps, so a call counts as at least [`MIN_SCAN_CALL`] instructions.
const MAX_SCAN_INSTRUCTIONS: usize = 4 * MAX_BATCH_INSTRUCTIONS;
const MIN_SCAN_CALL: usize = 16;

type MapAddress = fn(&Executable, FileOffset) -> Result<VirtualAddress, formats::AddressError>;

/// What the decoded instructions depend on besides their bytes: the document
/// revision, the architecture, its profile and the byte order.
type Key = (
    DocumentRevision,
    ContributedName,
    Option<usize>,
    Endian,
    bool,
);

type DescriptionSite = (
    u64,
    FileOffset,
    VirtualAddress,
    ContributedName,
    Option<usize>,
    Endian,
);

/// One reply for the Inspector. Keep its boundary even if the listing
/// already has instructions from the block that follows it.
struct Preview {
    offset: FileOffset,
    address: VirtualAddress,
    count: usize,
    rows: Vec<ContributedInstruction>,
}

/// The decoder that a `machine=` line chose for the open file.
#[derive(Clone, Debug)]
struct Bound {
    facts: MachineFacts,
    /// The claiming decoder and its profile, then the decoders of odd code
    /// addresses that the file can use. Empty when no loaded plugin claims
    /// the machine.
    decoders: Vec<(ContributedName, Option<ContributedName>)>,
}

/// The bytes that one step of a reference scan read: the first one is at
/// `file` and `address`, and each next one has the next address.
#[derive(Clone, Copy)]
pub(crate) struct ScanWindow<'a> {
    pub bytes: &'a [u8],
    pub file: FileOffset,
    pub address: VirtualAddress,
}

/// An instruction of a scan step that names a wanted address.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ScanMatch {
    /// Index of its first byte in the window.
    pub start: usize,
    pub length: usize,
    pub kind: TargetKind,
}

/// The decoders of the loaded extensions and what they decoded.
#[derive(Default)]
pub(crate) struct Contributed {
    decoders: Option<Arc<dyn Decoders>>,
    /// Plugins that failed for this document, with the reason.
    stopped: Vec<(String, String)>,
    /// Plugins whose assembler failed for this document, with the reason.
    /// Their decoders keep working.
    stopped_assemblers: Vec<(String, String)>,
    /// What the cached instructions were decoded for.
    key: Option<Key>,
    /// Valid for the same document revision and decoder as the row cache.
    scope: elf_code::Scope,
    /// Instructions by file offset and address.
    cache: HashMap<(u64, u64), ContributedInstruction>,
    preview: Option<Preview>,
    description: Option<(DescriptionSite, Option<String>)>,
    /// The choice for the header of the open file, kept until the header or
    /// the loaded plugins change.
    bound: Option<Bound>,
    /// The files that the user gave to decoders with a `config=` line, one for
    /// each decoder.
    configurations: Vec<Configuration>,
}

impl fmt::Debug for Contributed {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Contributed")
            .field(
                "architectures",
                &self
                    .architectures()
                    .iter()
                    .map(|a| a.name)
                    .collect::<Vec<_>>(),
            )
            .field("stopped", &self.stopped)
            .field("cached", &self.cache.len())
            .finish()
    }
}

impl Contributed {
    pub(crate) fn architectures(&self) -> &[ContributedArchitecture] {
        self.decoders
            .as_deref()
            .map_or(&[], |decoders| decoders.architectures())
    }

    pub(crate) fn architecture(&self, name: ContributedName) -> Option<&ContributedArchitecture> {
        self.architectures()
            .iter()
            .find(|architecture| architecture.name == name)
    }

    /// The architecture as it decodes now: a configured one has the size of a
    /// record as its longest instruction and its alignment.
    fn effective(&self, name: ContributedName) -> Option<ContributedArchitecture> {
        let mut architecture = self.architecture(name)?.clone();
        if let Some((_, setup)) = self.configured(name) {
            architecture.longest = setup.record;
            architecture.alignment = setup.record;
        }
        Some(architecture)
    }

    pub(crate) fn configurations(&self) -> &[Configuration] {
        &self.configurations
    }

    pub(crate) fn configuration(&self, name: ContributedName) -> Option<&Configuration> {
        self.configurations
            .iter()
            .find(|configuration| configuration.decoder == name)
    }

    /// The configuration of a loaded decoder that took its file.
    pub(crate) fn configured(
        &self,
        name: ContributedName,
    ) -> Option<(&Configuration, &DecoderSetup)> {
        self.architecture(name)?.config.as_ref()?;
        let configuration = self.configuration(name)?;
        Some((configuration, configuration.setup.as_ref().ok()?))
    }

    /// Ask the loaded plugin about the file and check its answer.
    fn setup(&self, name: ContributedName, file: &[u8]) -> Result<DecoderSetup, String> {
        let architecture = self
            .architecture(name)
            .ok_or_else(|| format!("no loaded extension decodes {name}"))?;
        if architecture.config.is_none() {
            return Err(format!("{name} takes no file"));
        }
        if file.len() > MAX_DECODER_CONFIG_BYTES {
            return Err(file_too_large(MAX_DECODER_CONFIG_BYTES));
        }
        let decoders = self
            .decoders
            .as_deref()
            .ok_or_else(|| format!("no loaded extension decodes {name}"))?;
        let setup = decoders.configure(architecture, file)?;
        check_setup(architecture, &setup)
            .map_err(|problem| format!("invalid decoder reply: {problem}"))?;
        Ok(setup)
    }

    /// Why the plugin stopped for this document, if it did.
    pub(crate) fn stopped(&self, plugin: &str) -> Option<&str> {
        self.stopped
            .iter()
            .find(|(stopped, _)| stopped == plugin)
            .map(|(_, reason)| reason.as_str())
    }

    /// Why Code cannot decode `name` now, if it cannot.
    pub(crate) fn problem(&self, name: ContributedName) -> Option<String> {
        if self.architecture(name).is_none() {
            return Some(format!("no loaded extension decodes {name}"));
        }
        if let Some(reason) = self.stopped(name.plugin()) {
            return Some(format!(
                "{} stopped for this document: {reason}",
                name.plugin()
            ));
        }
        let label = self.architecture(name)?.config.as_ref()?;
        match self.configuration(name).map(|known| &known.setup) {
            None => Some(format!("{name} needs a file: {label}")),
            Some(Err(reason)) => Some(format!("{name} does not take the file: {reason}")),
            Some(Ok(_)) => None,
        }
    }

    /// The architecture whose `machine=` line claims the open file.
    pub(crate) fn bound(&self) -> Option<ContributedName> {
        let (architecture, _) = self.bound.as_ref()?.decoders.first()?;
        Some(*architecture)
    }

    /// The profile that the header of the open file selects in `mode`.
    pub(crate) fn bound_profile(&self, mode: DecodeMode) -> Option<CpuProfile> {
        let decoders = &self.bound.as_ref()?.decoders;
        let (_, profile) = decoders
            .iter()
            .find(|(architecture, _)| mode == DecodeMode::Contributed(*architecture))?;
        profile.map(CpuProfile::Contributed)
    }

    /// The decoder of code at an odd or even code address in a file that
    /// `name` decodes. Without instruction states it is `name`.
    pub(crate) fn state_decoder(&self, name: ContributedName, odd: bool) -> ContributedName {
        let Some(architecture) = self.architecture(name) else {
            return name;
        };
        match (odd, architecture.even) {
            (false, Some(even)) => even,
            (false, None) | (true, Some(_)) => name,
            (true, None) => {
                // The header of the file can exclude some of them.
                let usable = |odd: &&ContributedName| {
                    self.bound() != Some(name)
                        || self.bound.as_ref().is_some_and(|bound| {
                            bound.decoders.iter().any(|(decoder, _)| decoder == *odd)
                        })
                };
                let odd = &architecture.odd;
                *odd.iter().find(usable).or(odd.first()).unwrap_or(&name)
            }
        }
    }

    /// Split a code pointer of the file, such as its entry point, into the
    /// address and the decoder there. `None` when no plugin claims the file or
    /// its decoder has no instruction states.
    pub(crate) fn code_pointer(
        &self,
        pointer: VirtualAddress,
    ) -> Option<(VirtualAddress, ContributedName)> {
        let bound = self.bound()?;
        self.architecture(bound)?.has_states().then(|| {
            let odd = pointer.get() & 1 != 0;
            (
                VirtualAddress::new(pointer.get() & !1),
                self.state_decoder(bound, odd),
            )
        })
    }

    /// Choose the decoder for a file with these header values. The first
    /// loaded plugin that claims the machine wins, and it may choose the
    /// profile itself.
    fn bind(&mut self, facts: Option<MachineFacts>) {
        let Some(facts) = facts else {
            self.bound = None;
            return;
        };
        if self
            .bound
            .as_ref()
            .is_some_and(|bound| bound.facts == facts)
        {
            return;
        }
        let claims: Vec<(ContributedArchitecture, Option<usize>)> = self
            .architectures()
            .iter()
            .filter_map(|architecture| {
                Some((architecture.clone(), architecture.binding(&facts)?.profile))
            })
            .collect();
        let mut decoders = Vec::new();
        for (architecture, declared) in claims {
            let Some(first) = self.bind_decoder(&architecture, declared, &facts) else {
                continue;
            };
            decoders.push(first);
            for name in &architecture.odd {
                if let Some(odd) = self.architecture(*name).cloned() {
                    decoders.extend(self.bind_decoder(&odd, None, &facts));
                }
            }
            break;
        }
        self.bound = Some(Bound { facts, decoders });
    }

    /// The decoder with its profile for the file. `None` when the plugin
    /// answers that the file has no code of the decoder.
    fn bind_decoder(
        &mut self,
        architecture: &ContributedArchitecture,
        declared: Option<usize>,
        facts: &MachineFacts,
    ) -> Option<(ContributedName, Option<ContributedName>)> {
        let index = match self.choose_profile(architecture, facts) {
            Ok(ProfileChoice::Profile(index)) => Some(index),
            Ok(ProfileChoice::Declared) => declared,
            Ok(ProfileChoice::Absent) => return None,
            Err(reason) => {
                self.stop(architecture.name.plugin(), reason);
                declared
            }
        };
        let profile = index
            .and_then(|index| architecture.profiles.get(index))
            .map(|profile| profile.name);
        Some((architecture.name, profile))
    }

    /// Ask the plugin about the header and check its answer.
    fn choose_profile(
        &self,
        architecture: &ContributedArchitecture,
        facts: &MachineFacts,
    ) -> Result<ProfileChoice, String> {
        let Some(decoders) = self.decoders.as_deref() else {
            return Ok(ProfileChoice::Declared);
        };
        let name = architecture.name;
        match decoders.profile(architecture, facts)? {
            ProfileChoice::Profile(index) if index >= architecture.profiles.len() => Err(format!(
                "invalid decoder reply: {name} has no profile {index}"
            )),
            choice => Ok(choice),
        }
    }

    /// Run one call and check its reply. An error is the reason to stop the
    /// plugin.
    fn batch(&self, request: &DecodeRequest<'_>) -> Result<Vec<ContributedInstruction>, String> {
        let name = request.architecture.name;
        let decoders = self
            .decoders
            .as_deref()
            .ok_or_else(|| format!("no loaded extension decodes {name}"))?;
        let batch = decoders.decode(request)?;
        check_batch(request, &batch)
            .map_err(|problem| format!("invalid decoder reply: {problem}"))?;
        Ok(batch)
    }

    /// Whether a fault stopped the plugin of `name` or its assembler.
    pub(crate) fn assembler_stopped(&self, name: ContributedName) -> bool {
        let plugin = name.plugin();
        self.stopped(plugin).is_some()
            || self
                .stopped_assemblers
                .iter()
                .any(|(stopped, _)| stopped == plugin)
    }

    pub(crate) fn stop(&mut self, plugin: &str, reason: String) {
        if self.stopped(plugin).is_none() {
            self.stopped.push((plugin.to_owned(), reason));
        }
        self.cache.clear();
        self.preview = None;
        self.description = None;
    }

    /// Whether `name` has an assembler. A stopped plugin still has one, so
    /// that the user reads why it stopped. A configured decoder and one of
    /// bundles have none.
    pub(crate) fn assembles(&self, name: ContributedName) -> bool {
        let Some(architecture) = self.effective(name) else {
            return false;
        };
        architecture.config.is_none()
            && architecture.bundle.is_none()
            && self
                .decoders
                .as_deref()
                .is_some_and(|decoders| decoders.assembles(&architecture))
    }

    /// The encodings of one instruction that the decoder of `name` reads back.
    /// An error is what the user reads. A fault of the assembler, or a reply of
    /// an invalid form, stops it for this document.
    fn assemble(
        &mut self,
        name: ContributedName,
        profile: Option<usize>,
        endian: Endian,
        (address, origin): (VirtualAddress, u64),
        source: &str,
        destination: Option<i64>,
    ) -> Result<AssemblyReply, String> {
        let plugin = name.plugin();
        if let Some(reason) = self.stopped(plugin) {
            return Err(format!("{plugin} stopped for this document: {reason}"));
        }
        if let Some((_, reason)) = self
            .stopped_assemblers
            .iter()
            .find(|(stopped, _)| stopped == plugin)
        {
            return Err(format!(
                "The assembler of {plugin} stopped for this document: {reason}"
            ));
        }
        let (Some(decoders), Some(architecture)) = (self.decoders.clone(), self.effective(name))
        else {
            return Err(format!("no loaded extension decodes {name}"));
        };
        let alignment = u64::from(architecture.alignment.max(1));
        if !(address.get() - origin).is_multiple_of(alignment) {
            return Err(format!(
                "The address is not a multiple of {alignment} bytes"
            ));
        }
        if !architecture.contains(address.get()) {
            return Err(format!(
                "address does not fit the {}-bit addresses of {}",
                architecture.address_bits, architecture.title
            ));
        }
        let reply = decoders.assemble(&AssembleRequest {
            architecture: &architecture,
            profile,
            address,
            endian,
            source,
            destination,
        });
        let checked = match reply {
            Ok(AssemblyReply::Refused(reason)) => return Err(reason),
            Ok(AssemblyReply::Number(number)) if destination.is_none() => {
                return Ok(AssemblyReply::Number(number));
            }
            Ok(AssemblyReply::Number(_)) => {
                Err("invalid assembler reply: it asks for a number twice".to_owned())
            }
            Ok(AssemblyReply::Candidates(candidates)) => {
                check_candidates(&architecture, &candidates)
                    .map(|()| candidates)
                    .map_err(|problem| format!("invalid assembler reply: {problem}"))
            }
            Err(reason) => Err(reason),
        };
        let candidates = match checked {
            Ok(candidates) => candidates,
            Err(reason) => {
                let message = format!("The assembler of {plugin} failed: {reason}");
                self.stopped_assemblers.push((plugin.to_owned(), reason));
                return Err(message);
            }
        };
        for candidate in &candidates {
            let read = self.batch(&DecodeRequest {
                architecture: &architecture,
                profile,
                address,
                before: &[],
                bytes: candidate,
                endian,
                count: 1,
                records: None,
            });
            let read = match read {
                Ok(read) => read,
                // A fault of the decoder, as in Code.
                Err(reason) => {
                    let message = format!("{plugin} stopped for this document: {reason}");
                    self.stop(plugin, reason);
                    return Err(message);
                }
            };
            // A disagreement with the decoder refuses this text only.
            let same = matches!(
                &read[..],
                [instruction]
                    if instruction.status == ContributedStatus::Decoded
                        && instruction.length == candidate.len()
            );
            if !same {
                let hex: String = candidate.iter().map(|byte| format!("{byte:02X}")).collect();
                return Err(format!(
                    "The assembler of {plugin} failed: the decoder does not read {hex} back"
                ));
            }
        }
        Ok(AssemblyReply::Candidates(candidates))
    }
}

impl Analysis {
    /// Replace the decoders of the loaded extensions. A plugin that stopped
    /// for this document stays stopped while it is still loaded.
    pub(crate) fn set_decoders(&mut self, decoders: Option<Arc<dyn Decoders>>) {
        let state = &mut self.contributed;
        let loaded = |plugin: &str| {
            decoders.as_deref().is_some_and(|decoders| {
                decoders
                    .architectures()
                    .iter()
                    .any(|architecture| architecture.name.plugin() == plugin)
            })
        };
        state.stopped.retain(|(plugin, _)| loaded(plugin));
        state
            .stopped_assemblers
            .retain(|(plugin, _)| loaded(plugin));
        state.decoders = decoders;
        state.key = None;
        state.cache.clear();
        state.description = None;
        state.bound = None;
        // A scan that another set of decoders started cannot continue.
        self.reference_revision = self.reference_revision.saturating_add(1);
        self.configure_again();
        self.bind_machine();
    }

    /// Give the loaded plugins the files that the user chose before. Another
    /// version of a plugin can answer something else.
    fn configure_again(&mut self) {
        let state = &mut self.contributed;
        for index in 0..state.configurations.len() {
            let (name, file) = {
                let known = &state.configurations[index];
                (known.decoder, Arc::clone(&known.file))
            };
            if state.architecture(name).is_some() {
                state.configurations[index].setup = state.setup(name, &file);
            }
        }
    }

    /// Give the decoders the files of an earlier visit of the document.
    pub(crate) fn restore_configurations(&mut self, configurations: Vec<Configuration>) {
        let state = &mut self.contributed;
        state.configurations = configurations;
        state.key = None;
        state.cache.clear();
        state.description = None;
        self.configure_again();
    }

    /// Give the decoder the user's file, with record 0 at `origin`. When the
    /// plugin does not take the file, the previous one stays.
    pub(crate) fn configure_decoder(
        &mut self,
        name: ContributedName,
        file: &[u8],
        origin: FileOffset,
    ) -> Result<(), String> {
        let state = &mut self.contributed;
        if let Some(reason) = state.stopped(name.plugin()) {
            return Err(format!(
                "{} stopped for this document: {reason}",
                name.plugin()
            ));
        }
        let setup = state.setup(name, file)?;
        state.configurations.retain(|known| known.decoder != name);
        state.configurations.push(Configuration {
            decoder: name,
            origin,
            file: file.into(),
            setup: Ok(setup),
        });
        state.key = None;
        state.cache.clear();
        state.description = None;
        Ok(())
    }

    /// The configuration of the decoder in `mode`, if it has one.
    pub(crate) fn records(&self, mode: Option<DecodeMode>) -> Option<&Configuration> {
        let Some(DecodeMode::Contributed(name)) = mode else {
            return None;
        };
        self.contributed.configured(name).map(|(known, _)| known)
    }

    /// Choose the decoder for the machine that the open file declares, or for
    /// the instruction set that the detectors found in raw bytes.
    pub(crate) fn bind_machine(&mut self) {
        let facts = self.machine_facts();
        self.contributed.bind(facts);
    }

    /// The machine value that a `machine=` line can claim.
    pub(crate) fn machine_facts(&self) -> Option<MachineFacts> {
        match &self.executable {
            Some(image) => image.machine_facts(),
            None => self
                .raw_candidate
                .and_then(|found| found.architecture.machine_facts()),
        }
    }

    /// The decoder of a loaded plugin for the open file. When the plugin has
    /// decoders for two instruction states, the entry point selects one.
    pub(crate) fn machine_decoder(&self) -> Option<ContributedName> {
        let bound = self.contributed.bound()?;
        let entry = self.executable.as_ref().and_then(|image| image.entry);
        let selected = entry.and_then(|entry| self.contributed.code_pointer(entry));
        Some(selected.map_or(bound, |(_, decoder)| decoder))
    }

    /// The decoder of a function whose code pointer has bit 0 `odd`.
    pub(crate) fn state_mode(&self, odd: bool) -> Option<DecodeMode> {
        let (_, decoder) = self
            .contributed
            .code_pointer(VirtualAddress::new(odd.into()))?;
        Some(DecodeMode::Contributed(decoder))
    }

    /// Bytes of one backward step in Code without a known boundary.
    pub(crate) fn step_alignment(&self, mode: DecodeMode) -> usize {
        match mode {
            DecodeMode::Contributed(name) => self
                .contributed
                .effective(name)
                .map_or(1, |architecture| usize::from(architecture.alignment)),
            _ => mode.alignment(),
        }
    }

    /// The bundles of the code that `mode` decodes, if it has any.
    pub(crate) fn bundle_layout(&self, mode: Option<DecodeMode>) -> Option<&BundleLayout> {
        let Some(DecodeMode::Contributed(name)) = mode else {
            return None;
        };
        self.contributed.architecture(name)?.bundle.as_ref()
    }

    /// The index of the selected profile in the architecture's declaration.
    fn contributed_profile(&self, architecture: &ContributedArchitecture) -> Option<usize> {
        match self.cpu_for(DecodeMode::Contributed(architecture.name)) {
            Some(CpuProfile::Contributed(profile)) => architecture.profile_index(profile),
            _ => None,
        }
    }

    /// Ask for one block of fixed-width code, within the Inspector's byte
    /// budget and the executable section verified for this exact listing.
    /// Configured or stateful guests need more than the destination bytes.
    pub(crate) fn preview_contributed<S: ByteSource>(
        &mut self,
        document: &Document<S>,
        name: ContributedName,
        offset: FileOffset,
        address: VirtualAddress,
        bytes: &[u8],
    ) -> Option<Vec<ContributedInstruction>> {
        let (revision, decoder, profile, endian, _) = self.contributed.key.as_ref()?;
        let architecture = self.contributed.architecture(name)?;
        let width = usize::from(architecture.alignment);
        if *decoder != name
            || !revision.matches(document)
            || self.contributed.stopped(name.plugin()).is_some()
            || architecture.elf_code.is_none()
            || architecture.config.is_some()
            || architecture.bundle.is_some()
            || architecture.context.is_some()
            || architecture.longest != architecture.alignment
            || architecture.unit != 1
            || width == 0
            || !architecture.contains(address.get())
            || !address.get().is_multiple_of(width as u64)
        {
            return None;
        }
        let mut length = bytes.len() as u64;
        if let Some(span) = self.contributed.scope.at(offset.get()).ok()? {
            length = length.min(span.end - offset.get());
        }
        let last = architecture.address_end().map_or(u64::MAX, |end| end - 1);
        length = length.min((last - address.get()).saturating_add(1));
        let count = (length as usize / width).min(MAX_BATCH_INSTRUCTIONS);
        if count == 0 {
            return None;
        }
        if let Some(preview) = &self.contributed.preview
            && (preview.offset, preview.address, preview.count) == (offset, address, count)
        {
            return Some(preview.rows.clone());
        }
        let rows = match self.contributed.batch(&DecodeRequest {
            architecture,
            profile: *profile,
            address,
            before: &[],
            bytes: &bytes[..count * width],
            endian: *endian,
            count,
            records: None,
        }) {
            Ok(rows) => rows,
            Err(reason) => {
                self.contributed.stop(name.plugin(), reason);
                return None;
            }
        };
        self.contributed.preview = Some(Preview {
            offset,
            address,
            count,
            rows: rows.clone(),
        });
        Some(rows)
    }

    pub(crate) fn describe_contributed<S: ByteSource>(
        &mut self,
        document: &Document<S>,
        row: &super::CodeRow,
    ) -> Option<String> {
        let DecodeMode::Contributed(name) = row.mode? else {
            return None;
        };
        if row.instruction.status != crate::instructions::DecodeStatus::Decoded {
            return None;
        }
        let architecture = self.contributed.effective(name)?;
        let profile = self.contributed_profile(&architecture);
        let address = row.instruction.address;
        let endian = self.context().endian;
        let site = (
            document.generation(),
            row.offset,
            address,
            name,
            profile,
            endian,
        );
        if let Some((cached, text)) = &self.contributed.description
            && *cached == site
        {
            return text.clone();
        }
        let records = self
            .contributed
            .configured(name)
            .map(|(configuration, setup)| RecordWindow {
                state: &setup.state,
                first: configuration.number(row.offset).unwrap_or(0),
            });
        let request = DecodeRequest {
            architecture: &architecture,
            profile,
            address,
            before: &[],
            bytes: row.instruction.bytes(),
            endian,
            count: 1,
            records,
        };
        let text = self
            .contributed
            .decoders
            .as_deref()?
            .describe(&request)
            .filter(|text| crate::instructions::valid_instruction_description(text));
        self.contributed.description = Some((site, text.clone()));
        text
    }

    /// Assemble one instruction with the assembler of `name`, for the profile
    /// and the byte order that Code decodes with.
    pub(crate) fn assemble_contributed(
        &mut self,
        name: ContributedName,
        address: VirtualAddress,
        source: &str,
        destination: Option<i64>,
    ) -> Result<AssemblyReply, String> {
        let profile = self
            .contributed
            .architecture(name)
            .and_then(|architecture| self.contributed_profile(architecture));
        let endian = self.context().endian;
        // The alignment in an object file counts from the section.
        let place = (address, self.code_origin(address));
        self.contributed
            .assemble(name, profile, endian, place, source, destination)
    }

    /// Whether the decoder `name` reads `bytes` at `address` as an instruction
    /// that leads to other code.
    pub(crate) fn is_contributed_branch(
        &self,
        name: ContributedName,
        address: VirtualAddress,
        bytes: &[u8],
    ) -> bool {
        let Some(architecture) = self.contributed.effective(name) else {
            return false;
        };
        let request = DecodeRequest {
            architecture: &architecture,
            profile: self.contributed_profile(&architecture),
            address,
            before: &[],
            bytes,
            endian: self.context().endian,
            count: 1,
            records: None,
        };
        self.contributed.batch(&request).is_ok_and(|read| {
            read.iter()
                .flat_map(|instruction| &instruction.targets)
                .any(|target| target.kind.is_code())
        })
    }

    /// Give an instruction that the decoder `name` read from `bytes` at
    /// `offset` the branch target of its row in Code. In an object file a
    /// relocation can change the one that the bytes hold.
    pub(crate) fn link_contributed<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        name: ContributedName,
        (offset, address): (FileOffset, VirtualAddress),
        bytes: &[u8],
        instruction: &mut ContributedInstruction,
    ) -> Result<BranchLink, Error> {
        let branch = instruction
            .targets
            .iter()
            .position(|target| target.kind.is_code())
            .filter(|_| instruction.status == ContributedStatus::Decoded);
        let Some(branch) = branch else {
            return Ok(BranchLink::Stored);
        };
        let encoded = BranchTarget {
            address: instruction.targets[branch].address,
            mode: DecodeMode::Contributed(name),
        };
        let end = offset.get().saturating_add(instruction.length as u64);
        let source = (offset.get()..end, address);
        let link = self.object_link(document, source, encoded)?;
        let mut row = contributed_decoded(bytes, address, instruction);
        row.direct_branch = Some(encoded);
        let link = match link {
            None => return Ok(BranchLink::Stored),
            Some(ObjectLink::Target(target)) => {
                retarget(&mut row, target);
                instruction.targets[branch].address = target.address;
                BranchLink::Linked
            }
            Some(ObjectLink::External(symbol)) => {
                if let Some(at) = row.branch_text(encoded.address) {
                    replace_text(&mut row, at, &symbol);
                }
                instruction.targets.remove(branch);
                BranchLink::External(symbol)
            }
            Some(ObjectLink::Unknown) => {
                instruction.targets.remove(branch);
                BranchLink::Unknown
            }
        };
        instruction.text = row.text;
        instruction.operands = row.operand_spans;
        Ok(link)
    }

    pub(super) fn contributed_rows<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        start: FileOffset,
        limit: usize,
        stop_before: Option<FileOffset>,
        name: ContributedName,
        file_view: bool,
    ) -> Result<Vec<CodeRow>, Error> {
        let mode = DecodeMode::Contributed(name);
        let architecture = self.contributed.effective(name);
        let profile = architecture
            .as_ref()
            .and_then(|architecture| self.contributed_profile(architecture));
        let endian = self.context().endian;
        let key = (
            document.revision()?,
            name,
            profile,
            endian,
            self.structured_decode,
        );
        if self.contributed.key.as_ref() != Some(&key) {
            self.contributed.scope = elf_code::Scope::read(
                document,
                self.executable.as_ref(),
                architecture.as_ref().and_then(|a| a.elf_code.as_deref()),
            )?;
            self.contributed.cache.clear();
            self.contributed.preview = None;
            self.contributed.key = Some(key);
        }
        let map_address: MapAddress = Executable::file_view_va;
        let raw_end = (self.executable.is_none() && self.active_map().is_none())
            .then(|| self.raw_addressable_end());
        let alignment = self.step_alignment(mode);
        let target_count = self.jump_table.target_keys().len();
        let mut keys: Vec<LabelKey> = Vec::with_capacity(target_count);
        let mut rows = Vec::with_capacity(limit);
        let mut offset = start;
        while rows.len() < limit {
            let header_room = self.header_room(offset);
            let raw_overflow = raw_end.is_some_and(|end| offset.get() >= end);
            let (address, mapped) = if raw_overflow {
                (VirtualAddress::new(offset.get()), false)
            } else {
                self.address_at_with(offset, map_address)?
            };
            let mut reason = if header_room.is_some() {
                Some("Executable header".to_owned())
            } else {
                self.contributed.problem(name)
            };
            if reason.is_none() && raw_overflow {
                reason = Some(RAW_ADDRESS_OVERFLOW.to_owned());
            }
            // Bytes in front of record 0 and a start inside a record: the rows
            // after them start at records again.
            let records = self.records(Some(mode)).filter(|_| header_room.is_none());
            let records_room = records.map(|records| records.room(offset));
            if let Some(records) = records {
                if records.number(offset).is_none() {
                    reason.get_or_insert("in front of record 0".into());
                } else if records.row_start(offset) != offset {
                    reason.get_or_insert("inside a record".into());
                }
            }
            // An extension's map shows bytes outside it as data.
            let unmapped = self
                .active_map()
                .filter(|_| !mapped)
                .map(|active| (Self::unmapped_reason(active, offset), active));
            let data_room = unmapped.as_ref().and_then(|(_, active)| {
                active
                    .map
                    .next_mapped_offset(offset.get())
                    .map(|next| next - offset.get())
            });
            if let Some((unmapped, _)) = unmapped {
                reason.get_or_insert(unmapped);
            }
            let (scope_room, scope_error) = match self.contributed.scope.at(offset.get()) {
                Err((why, room)) => {
                    reason.get_or_insert_with(|| why.into());
                    (room, Some(why))
                }
                Ok(_) => (None, None),
            };
            if let Some(architecture) = architecture.as_ref().filter(|_| reason.is_none())
                && !architecture.contains(address.get())
            {
                reason = Some(format!(
                    "address does not fit the {}-bit addresses of {}",
                    architecture.address_bits, architecture.title
                ));
            }
            let decoded = match (&architecture, reason) {
                (Some(architecture), None) => self.contributed_instruction(
                    document,
                    architecture,
                    (profile, endian),
                    (offset, address, mapped),
                    map_address,
                )?,
                (_, Some(reason)) => Err(reason),
                (None, None) => Err(format!("no loaded extension decodes {name}")),
            };
            let row = match decoded {
                Ok(contributed) => {
                    let mut bytes = [0; MAX_ROW_BYTES];
                    let length = contributed.length.min(bytes.len());
                    let count = document.read_at(offset, &mut bytes[..length])?;
                    if count != length {
                        return Err(Error::Analysis(
                            "the document changed while it was decoded".into(),
                        ));
                    }
                    let mut instruction =
                        contributed_decoded(&bytes[..count], address, &contributed);
                    let mut branch = contributed
                        .targets
                        .iter()
                        .find(|target| target.kind.is_code())
                        .map(|target| BranchTarget {
                            address: target.address,
                            mode: match &architecture {
                                Some(architecture) if architecture.has_states() => {
                                    DecodeMode::Contributed(
                                        self.contributed.state_decoder(name, target.odd),
                                    )
                                }
                                _ => mode,
                            },
                        });
                    let link = match branch {
                        Some(encoded) => {
                            let end = offset.get().saturating_add(length as u64);
                            let source = (offset.get()..end, address);
                            self.object_link(document, source, encoded)?
                        }
                        None => None,
                    };
                    let mut external_branch = None;
                    let unlinked =
                        matches!(link, Some(ObjectLink::External(_) | ObjectLink::Unknown));
                    let linked = match link {
                        Some(ObjectLink::Target(target)) => {
                            instruction.direct_branch = branch;
                            retarget(&mut instruction, target);
                            branch = Some(target);
                            true
                        }
                        Some(ObjectLink::External(name)) => {
                            external_branch = Some(name.into_boxed_str());
                            false
                        }
                        Some(ObjectLink::Unknown) => false,
                        None => {
                            mapped
                                && branch.is_some_and(|target| {
                                    self.branch_offset(document, target).is_ok()
                                })
                        }
                    };
                    let code = branch.filter(|_| linked);
                    let unmapped_branch = branch.filter(|_| {
                        !linked && (unlinked || !mapped && self.shows_unmapped_branches())
                    });
                    // The first two data targets that have bytes in the file
                    // get a key each, as the source and the destination of a
                    // block transfer do.
                    let mut readable = contributed.targets.iter().filter(|target| {
                        !target.kind.is_code()
                            && mapped
                            && self.operand_offset(target.address, document.len()).is_ok()
                    });
                    let data = readable.next();
                    let second = data
                        .and_then(|first| readable.find(|target| target.address != first.address));
                    let operand = data.map(|target| AddressOperand::Memory(target.address));
                    let vector = code.is_none()
                        && data.is_some_and(|target| target.kind == TargetKind::Vector);
                    instruction.direct_branch = code.or(unmapped_branch);
                    instruction.address_operand = operand;
                    // Rows with the same destination or the same data share a key.
                    let key = code
                        .map(|target| LabelKey::Branch(target, None))
                        .or_else(|| data.map(|target| LabelKey::Data(target.address)));
                    let numbered = key.and_then(|key| label_number(&mut keys, key, target_count));
                    // A row with a code target has the one key for it.
                    let pointer = second
                        .filter(|_| code.is_none() && numbered.is_some())
                        .and_then(|target| {
                            let key = LabelKey::Data(target.address);
                            let number = label_number(&mut keys, key, target_count)?;
                            Some(PointerKey {
                                number,
                                label: self.jump_table.label(number),
                                target: BranchTarget {
                                    address: target.address,
                                    mode,
                                },
                                checked: false,
                            })
                        });
                    CodeRow {
                        offset,
                        instruction,
                        mode: Some(mode),
                        mapped,
                        branch_number: numbered,
                        branch_label: numbered.and_then(|number| self.jump_table.label(number)),
                        header_target: None,
                        operand,
                        loader_operand: LoaderOperand::Stored,
                        map_branch: None,
                        indirect_target: None,
                        thumb_it_unknown: false,
                        loaded_value: None,
                        branch_outside_file: unmapped_branch.is_some(),
                        branch_virtual_address: unmapped_branch
                            .filter(|_| !unlinked)
                            .and_then(|target| self.unmapped_target(target, map_address)),
                        external_branch,
                        dos_target: None,
                        indirect_branch_target: None,
                        branch_problem: None,
                        cell_problem: None,
                        address_cell: vector,
                        pointer,
                    }
                }
                Err(reason) => {
                    let mut bytes = [0; MAX_ROW_BYTES];
                    let room = data_room
                        .into_iter()
                        .chain(records_room)
                        .chain(scope_room)
                        .min();
                    let wanted = header_room.unwrap_or_else(|| {
                        room.map_or(alignment, |room| {
                            alignment.min(usize::try_from(room).unwrap_or(usize::MAX))
                        })
                    });
                    let wanted = wanted.clamp(1, bytes.len());
                    let count = document.read_at(offset, &mut bytes[..wanted])?;
                    if count == 0 {
                        break;
                    }
                    let instruction = if header_room.is_some()
                        && let Some((image, headers)) = self.decode_headers()
                        && let Some(description) = headers.row_description(image, offset)
                    {
                        crate::instructions::structured_data(&bytes[..count], address, &description)
                    } else if scope_error == Some(reason.as_str()) {
                        // The byte column already holds this entire row. A
                        // duplicate db list would displace the Inspector.
                        crate::instructions::structured_data(&bytes[..count], address, &reason)
                    } else {
                        mapped_data(&bytes[..count], address, &reason)
                    };
                    let header_target = header_room
                        .filter(|_| file_view)
                        .and_then(|_| self.header_target(offset, document.len()));
                    let numbered = header_target.and_then(|target| {
                        label_number(&mut keys, LabelKey::Header(target), target_count)
                    });
                    CodeRow {
                        offset,
                        instruction,
                        mode: None,
                        mapped,
                        branch_number: numbered,
                        branch_label: numbered.and_then(|number| self.jump_table.label(number)),
                        header_target,
                        operand: None,
                        loader_operand: LoaderOperand::Stored,
                        map_branch: None,
                        indirect_target: None,
                        thumb_it_unknown: false,
                        loaded_value: None,
                        branch_outside_file: false,
                        branch_virtual_address: None,
                        external_branch: None,
                        dos_target: None,
                        indirect_branch_target: None,
                        branch_problem: None,
                        cell_problem: None,
                        address_cell: false,
                        pointer: None,
                    }
                }
            };
            let next = offset
                .get()
                .checked_add(row.instruction.length as u64)
                .ok_or_else(|| Error::Analysis("instruction file offset overflow".into()))?;
            rows.push(row);
            if next >= document.len() || stop_before.is_some_and(|stop| next >= stop.get()) {
                break;
            }
            offset = FileOffset::new(next);
        }
        Ok(rows)
    }

    /// The instruction at `offset`, from the cache or from a new batch.
    /// `Err` says why the plugin stopped.
    fn contributed_instruction<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        architecture: &ContributedArchitecture,
        (profile, endian): (Option<usize>, Endian),
        (offset, address, mapped): (FileOffset, VirtualAddress, bool),
        map_address: MapAddress,
    ) -> Result<Result<ContributedInstruction, String>, Error> {
        if let Some(cached) = self.contributed.cache.get(&(offset.get(), address.get())) {
            return Ok(Ok(cached.clone()));
        }
        let longest = usize::from(architecture.longest);
        let (len, boundary) = self.contributed_window(
            document,
            architecture,
            (offset, address, mapped),
            map_address,
        );
        let mut bytes = vec![0; len];
        let count = document.read_at(offset, &mut bytes)?;
        bytes.truncate(count);
        let boundary = boundary || count < len;
        let configured = self.contributed.configured(architecture.name);
        // A record means the same behind any other one.
        let room = match configured {
            Some(_) => 0,
            None => self.context_room(architecture, (offset, address, mapped), map_address),
        };
        let section = self.contributed.scope.at(offset.get()).ok().flatten();
        let room = match section {
            Some(span) => (room as u64).min(offset.get() - span.start) as usize,
            None => room,
        };
        let mut before = vec![0; room];
        if room > 0
            && document.read_at(FileOffset::new(offset.get() - room as u64), &mut before)? != room
        {
            before.clear();
        }
        let request = DecodeRequest {
            architecture,
            profile,
            address,
            before: &before,
            bytes: &bytes,
            endian,
            count: MAX_BATCH_INSTRUCTIONS,
            records: configured.map(|(known, setup)| RecordWindow {
                state: &setup.state,
                first: known.number(offset).unwrap_or(0),
            }),
        };
        let plugin = architecture.name.plugin();
        let batch = match self.contributed.batch(&request) {
            Ok(batch) => batch,
            Err(reason) => {
                let message = format!("{plugin} stopped for this document: {reason}");
                self.contributed.stop(plugin, reason);
                return Ok(Err(message));
            }
        };
        let cache = &mut self.contributed.cache;
        if cache.len().saturating_add(batch.len()) > MAX_CACHED_INSTRUCTIONS {
            cache.clear();
        }
        let mut first = None;
        let mut at = 0usize;
        for mut instruction in batch {
            let start = at;
            at += instruction.length;
            if let Some(span) = section {
                instruction.restrict_code_targets(
                    span,
                    offset.get(),
                    address.get(),
                    architecture.alignment,
                );
            }
            // The decoder saw every byte that this instruction can have.
            let complete = boundary || start + longest <= bytes.len();
            if first.is_none() {
                first = Some(instruction.clone());
            }
            if complete {
                // `check_batch` kept the batch inside the window, whose
                // offsets and addresses do not overflow.
                let key = (offset.get() + start as u64, address.get() + start as u64);
                cache.insert(key, instruction);
            }
        }
        Ok(first.ok_or_else(|| format!("{plugin} returned no instruction")))
    }

    /// How many bytes one step of a reference scan can decode in `mode`, and
    /// how many more the last instruction of the step may need.
    pub(crate) fn contributed_scan_limits(&self, mode: DecodeMode) -> Option<(usize, usize)> {
        let DecodeMode::Contributed(name) = mode else {
            return None;
        };
        let longest = usize::from(self.contributed.architecture(name)?.longest);
        Some((MAX_SCAN_INSTRUCTIONS * longest, longest - 1))
    }

    /// Bytes of an address of this architecture that data can hold.
    pub(crate) fn contributed_pointer_width(&self, mode: DecodeMode) -> Option<usize> {
        let DecodeMode::Contributed(name) = mode else {
            return None;
        };
        let bits = usize::from(self.contributed.architecture(name)?.address_bits);
        Some(bits.div_ceil(8).next_power_of_two())
    }

    /// Decode the instructions that start in `starts` until one names a
    /// `wanted` address, and return where the next one starts. The result is
    /// before the end of `starts` when the step asked for all it may.
    pub(crate) fn scan_contributed<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        name: ContributedName,
        window: ScanWindow<'_>,
        starts: Range<usize>,
        bytewise: bool,
        mut wanted: impl FnMut(
            &mut Document<S>,
            (Range<u64>, VirtualAddress),
            &StaticTarget,
        ) -> Result<bool, Error>,
    ) -> Result<(usize, Option<ScanMatch>), Error> {
        let stopped = |reason| Error::DecoderStopped {
            plugin: name.plugin().to_owned(),
            reason,
        };
        if let Some(reason) = self.contributed.stopped(name.plugin()) {
            return Err(stopped(reason.to_owned()));
        }
        if let Some((_, setup)) = self.contributed.configured(name) {
            return Err(Error::Analysis(format!(
                "references are not searched in records of {}",
                setup.title
            )));
        }
        let architecture = self
            .contributed
            .architecture(name)
            .ok_or_else(|| stopped(format!("no loaded extension decodes {name}")))?;
        let profile = self.contributed_profile(architecture);
        let endian = self.context().endian;
        let step = if bytewise {
            1
        } else {
            u64::from(architecture.alignment)
        };
        // A section of an object file can start at any file offset.
        let origin = self.code_origin(window.address);
        let longest = usize::from(architecture.longest);
        // One batch can hold later starts of a bytewise scan too.
        let mut decoded: HashMap<usize, (usize, Option<TargetKind>)> = HashMap::new();
        let mut asked = 0;
        let mut count = if bytewise {
            MIN_SCAN_CALL
        } else {
            MAX_BATCH_INSTRUCTIONS
        };
        let mut at = starts.start;
        // A scan usually starts from Decode. Reuse its section table only
        // while it describes these bytes and the same decoder.
        let fresh;
        let scope = if self
            .contributed
            .key
            .as_ref()
            .is_some_and(|(revision, decoder, ..)| *decoder == name && revision.matches(document))
        {
            &self.contributed.scope
        } else {
            fresh = elf_code::Scope::read(
                document,
                self.executable.as_ref(),
                architecture.elf_code.as_deref(),
            )?;
            &fresh
        };
        if let elf_code::Scope::Unsupported(reason) = scope {
            return Err(Error::Analysis((*reason).into()));
        }
        while at < starts.end {
            let Some(file) = window.file.get().checked_add(at as u64) else {
                return Ok((starts.end, None));
            };
            let section = match scope.at(file) {
                Ok(section) => section,
                Err((_, None)) => return Ok((starts.end, None)),
                Err((_, Some(gap))) => {
                    at += gap.min((starts.end - at) as u64) as usize;
                    continue;
                }
            };
            let address = window.address.get().checked_add(at as u64);
            let Some(address) = address.filter(|address| architecture.contains(*address)) else {
                return Ok((starts.end, None));
            };
            let start = match &architecture.bundle {
                Some(bundle) if !bytewise => bundle.next_row(address),
                _ => origin + (address - origin).next_multiple_of(step),
            };
            if start != address {
                at += (start - address) as usize;
                continue;
            }
            if !decoded.contains_key(&at) {
                let cost = count.max(MIN_SCAN_CALL);
                if asked + cost > MAX_SCAN_INSTRUCTIONS {
                    return Ok((at, None));
                }
                asked += cost;
                let address = VirtualAddress::new(address);
                let file = FileOffset::new(file);
                let before =
                    self.scan_context(document, architecture, window, at, (file, address))?;
                let before = match section {
                    Some(span) => {
                        &before[before.len()
                            - (before.len() as u64).min(file.get() - span.start) as usize..]
                    }
                    None => &before[..],
                };
                // The room ends with the address space, which has `address`.
                let room = architecture
                    .address_end()
                    .map_or(u64::MAX - address.get(), |end| end - address.get() - 1);
                let len = (window.bytes.len() - at).min(count * longest).min(
                    usize::try_from(room)
                        .unwrap_or(usize::MAX)
                        .saturating_add(1),
                );
                let len =
                    section.map_or(len, |span| (len as u64).min(span.end - file.get()) as usize);
                let bytes = &window.bytes[at..at + len];
                let batch = self
                    .contributed
                    .batch(&DecodeRequest {
                        architecture,
                        profile,
                        address,
                        before,
                        bytes,
                        endian,
                        count,
                        records: None,
                    })
                    .map_err(stopped)?;
                // The first instruction has all its bytes. A later one may
                // lack some when the batch, not the window, ends there.
                let boundary = at + len == window.bytes.len()
                    || section.is_some_and(|span| file.get() + len as u64 == span.end);
                let mut start = at;
                let mut known = None;
                for (index, mut instruction) in batch.into_iter().enumerate() {
                    if decoded.contains_key(&start) {
                        known = Some(index);
                        break;
                    }
                    if start == at || boundary || start - at + longest <= len {
                        let first = window.file.get() + start as u64;
                        let row = window.address.get() + start as u64;
                        if let Some(span) = section {
                            instruction.restrict_code_targets(
                                span,
                                first,
                                row,
                                architecture.alignment,
                            );
                        }
                        let source = (
                            first..first + instruction.length as u64,
                            VirtualAddress::new(row),
                        );
                        let mut kind = None;
                        for target in &instruction.targets {
                            if wanted(document, source.clone(), target)? {
                                kind = Some(target.kind);
                                break;
                            }
                        }
                        decoded.insert(start, (instruction.length, kind));
                    }
                    start += instruction.length;
                }
                // Decoding from an odd byte often falls in with the starts of
                // an earlier batch. Then the next one asks for less.
                count = known.unwrap_or((2 * count).min(MAX_BATCH_INSTRUCTIONS));
            }
            let Some(&(length, kind)) = decoded.get(&at) else {
                return Err(stopped("the reply has no instruction".into()));
            };
            let next = at + if bytewise { 1 } else { length };
            if let Some(kind) = kind {
                let found = ScanMatch {
                    start: at,
                    length,
                    kind,
                };
                return Ok((next, Some(found)));
            }
            at = next;
        }
        Ok((at, None))
    }

    /// The bytes right before `window.bytes[at]` that the decoder may see.
    fn scan_context<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        architecture: &ContributedArchitecture,
        window: ScanWindow<'_>,
        at: usize,
        (file, address): (FileOffset, VirtualAddress),
    ) -> Result<Vec<u8>, Error> {
        let wanted = architecture.context_bytes();
        if wanted <= at {
            return Ok(window.bytes[at - wanted..at].to_vec());
        }
        let room = self.context_room(
            architecture,
            (file, address, true),
            Executable::unique_file_to_va,
        );
        let mut before = vec![0; room];
        if room > 0
            && document.read_at(FileOffset::new(file.get() - room as u64), &mut before)? != room
        {
            before.clear();
        }
        Ok(before)
    }

    /// The bytes of one batch at `offset`, and whether the window ends at
    /// the end of the document, of the address space or of a mapping rather
    /// than at the batch limit.
    fn contributed_window<S: ByteSource>(
        &self,
        document: &Document<S>,
        architecture: &ContributedArchitecture,
        (offset, address, mapped): (FileOffset, VirtualAddress, bool),
        map_address: MapAddress,
    ) -> (usize, bool) {
        let mut len = MAX_BATCH_INSTRUCTIONS * usize::from(architecture.longest);
        let mut boundary = false;
        let mut limit = |room: u64| {
            if room <= len as u64 {
                len = room as usize;
                boundary = true;
            }
        };
        limit(document.len().saturating_sub(offset.get()));
        if let Ok(Some(span)) = self.contributed.scope.at(offset.get()) {
            limit(span.end - offset.get());
        }
        if let Some((_, headers)) = self.decode_headers()
            && let Some(next) = headers.neighbors(offset).1
        {
            limit(next.get() - offset.get());
        }
        // The address fits, so the room is at least one byte.
        let address_room = architecture
            .address_end()
            .map_or(u64::MAX - address.get(), |end| end - address.get() - 1);
        limit(address_room.saturating_add(1));
        if let Some(active) = self.active_map() {
            // Decode only inside one range or mirror of the map.
            if let Some(room) = active.map.room(address.get()).filter(|_| mapped) {
                limit(room);
            }
        } else if let Some(image) = &self.executable {
            // Decode only a contiguous span of addresses.
            let whole = len;
            for byte in 1..whole {
                let next = offset
                    .get()
                    .checked_add(byte as u64)
                    .map(|file| map_address(image, FileOffset::new(file)));
                let contiguous = match next {
                    Some(next) if mapped => address
                        .get()
                        .checked_add(byte as u64)
                        .is_some_and(|va| next == Ok(VirtualAddress::new(va))),
                    Some(next) => next.is_err(),
                    None => false,
                };
                if !contiguous {
                    len = byte;
                    boundary = true;
                    break;
                }
            }
        }
        (len, boundary)
    }

    /// How many bytes right before `offset` precede `address` too, up to one
    /// longest instruction. A decoder of version 2 sees them as context.
    fn context_room(
        &self,
        architecture: &ContributedArchitecture,
        (offset, address, mapped): (FileOffset, VirtualAddress, bool),
        map_address: MapAddress,
    ) -> usize {
        let header_end = self
            .decode_headers()
            .and_then(|(_, headers)| headers.neighbors(offset).0)
            .and_then(|region| region.range.end().ok());
        let precedes = |back: u64| {
            let (Some(file), Some(expected)) = (
                offset.get().checked_sub(back).map(FileOffset::new),
                address.get().checked_sub(back).map(VirtualAddress::new),
            ) else {
                return false;
            };
            if header_end.is_some_and(|end| file < end) {
                return false;
            }
            if let Some(active) = self.active_map() {
                // One range or mirror of the map shows its bytes in order.
                return mapped
                    && active
                        .map
                        .window_start(address.get())
                        .is_some_and(|start| expected.get() >= start);
            }
            match &self.executable {
                None => true,
                Some(image) if mapped => map_address(image, file) == Ok(expected),
                Some(image) => map_address(image, file).is_err(),
            }
        };
        (1..=architecture.context_bytes())
            .take_while(|back| precedes(*back as u64))
            .count()
    }
}
