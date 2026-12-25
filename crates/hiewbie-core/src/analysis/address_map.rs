//! The address map of a loaded extension in the analysis (ADR 0015).
//!
//! The analysis picks at most one map for the document: the one the user
//! selected, or else one whose plugin recognizes a file that no built-in
//! format claims. A map that was picked this way stays while the document is
//! edited, also when the bytes that the plugin recognized change. The analysis
//! calls the plugin once per document revision, map and bank selection, checks
//! the reply and keeps it. Goto with a dot, F5 Entry,
//! branch targets and Code addresses then go through the map. A plugin that
//! fails is stopped for the document, and its map no longer applies.

use std::fmt;
use std::sync::Arc;

use super::{Analysis, analysis_error, check_target_offset};
use crate::address_map::{
    AddressMap, AddressMaps, BankSelection, ContributedAddressSpace, MapChoice, MapRequest,
    Resolved, check_map,
};
use crate::formats::VirtualAddress;
use crate::instructions::ContributedName;
use crate::{ByteSource, Document, DocumentRevision, Error, FileOffset};

#[cfg(test)]
mod tests;

/// What the user sees through a map: the banks they selected and the range
/// or mirror they look through, by its first address.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct MapView {
    pub banks: BankSelection,
    pub alias: Option<u64>,
}

/// The checked map that applies to the document now.
#[derive(Clone, Debug)]
pub(crate) struct ActiveMap {
    pub space: ContributedAddressSpace,
    pub map: Arc<AddressMap>,
    revision: DocumentRevision,
    banks: BankSelection,
}

/// The maps of the loaded extensions and the one that applies.
#[derive(Default)]
pub(crate) struct ContributedMaps {
    maps: Option<Arc<dyn AddressMaps>>,
    /// Plugins whose map failed for this document, with the reason.
    stopped: Vec<(String, String)>,
    active: Option<ActiveMap>,
    /// The space that the automatic choice took for this document. An edit
    /// of the recognized bytes does not turn the file into another one.
    recognized: Option<ContributedName>,
    /// Why the map that the user chose does not apply.
    problem: Option<String>,
}

impl fmt::Debug for ContributedMaps {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ContributedMaps")
            .field(
                "spaces",
                &self
                    .spaces()
                    .iter()
                    .map(|space| space.name)
                    .collect::<Vec<_>>(),
            )
            .field("stopped", &self.stopped)
            .field(
                "active",
                &self.active.as_ref().map(|active| active.space.name),
            )
            .field("problem", &self.problem)
            .finish()
    }
}

impl ContributedMaps {
    pub(crate) fn spaces(&self) -> &[ContributedAddressSpace] {
        self.maps.as_deref().map_or(&[], |maps| maps.spaces())
    }

    pub(crate) fn active(&self) -> Option<&ActiveMap> {
        self.active.as_ref()
    }

    pub(crate) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Call the plugin again at the next refresh, and let the automatic
    /// choice look at the document again.
    pub(crate) fn forget_active(&mut self) {
        self.active = None;
        self.recognized = None;
    }

    /// The plugin whose map the automatic choice keeps for this document.
    pub(crate) fn recognized_plugin(&self) -> Option<&str> {
        self.recognized.as_ref().map(ContributedName::plugin)
    }

    fn stopped(&self, plugin: &str) -> Option<&str> {
        self.stopped
            .iter()
            .find(|(stopped, _)| stopped == plugin)
            .map(|(_, reason)| reason.as_str())
    }

    fn stopped_problem(&self, space: &ContributedAddressSpace) -> Option<String> {
        let plugin = space.name.plugin();
        self.stopped(plugin)
            .map(|reason| format!("the map of {plugin} stopped for this document: {reason}"))
    }
}

impl Analysis {
    /// Replace the maps of the loaded extensions. A plugin whose map failed
    /// for this document stays stopped while it is still loaded.
    pub(crate) fn set_address_maps(&mut self, maps: Option<Arc<dyn AddressMaps>>) {
        let state = &mut self.maps;
        let loaded = |plugin: &str| {
            maps.as_deref().is_some_and(|maps| {
                maps.spaces()
                    .iter()
                    .any(|space| space.name.plugin() == plugin)
            })
        };
        state.stopped.retain(|(plugin, _)| loaded(plugin));
        state.recognized = state.recognized.filter(|name| loaded(name.plugin()));
        state.maps = maps;
        state.active = None;
        state.problem = None;
        self.reset_code_window();
    }

    /// The map that applies to the document, as of the last refresh.
    pub(crate) fn active_map(&self) -> Option<&ActiveMap> {
        self.maps.active()
    }

    /// The space of the map that the interpretation asks for, or why it
    /// cannot apply.
    fn chosen_space<S: ByteSource>(
        &self,
        document: &mut Document<S>,
    ) -> Result<Option<ContributedAddressSpace>, String> {
        let spaces = self.maps.spaces();
        match self.interpretation.map {
            MapChoice::Off => Ok(None),
            MapChoice::Selected(name) => {
                let space = spaces
                    .iter()
                    .find(|space| space.name == name)
                    .ok_or_else(|| format!("no loaded extension maps {name}"))?;
                match self.maps.stopped_problem(space) {
                    Some(problem) => Err(problem),
                    None => Ok(Some(space.clone())),
                }
            }
            MapChoice::Auto => {
                // Built-in formats, raw addressing and a raw base keep their
                // own mapping.
                if !self.automatic_raw()
                    || self.interpretation.base.is_some()
                    || self.interpretation.dos_com
                {
                    return Ok(None);
                }
                if let Some(space) = self
                    .maps
                    .recognized
                    .and_then(|name| spaces.iter().find(|space| space.name == name))
                    && self.maps.stopped(space.name.plugin()).is_none()
                {
                    return Ok(Some(space.clone()));
                }
                let mut problem = None;
                for space in spaces {
                    if !space
                        .signatures
                        .iter()
                        .any(|signature| signature.matches(document))
                    {
                        continue;
                    }
                    match self.maps.stopped_problem(space) {
                        None => return Ok(Some(space.clone())),
                        Some(stopped) => {
                            problem.get_or_insert(stopped);
                        }
                    }
                }
                problem.map_or(Ok(None), Err)
            }
        }
    }

    /// Find the map that applies and call its plugin when the document, the
    /// map or the bank selection changed since the last call.
    pub(crate) fn refresh_map<S: ByteSource>(&mut self, document: &mut Document<S>) {
        if self.maps.maps.is_none() {
            self.maps.active = None;
            self.maps.problem = None;
            return;
        }
        let space = match self.chosen_space(document) {
            Ok(Some(space)) => space,
            Ok(None) => {
                self.drop_map(None);
                return;
            }
            Err(problem) => {
                self.drop_map(Some(problem));
                return;
            }
        };
        let Ok(revision) = document.revision() else {
            self.drop_map(Some("the document cannot be read".into()));
            return;
        };
        let automatic = self.interpretation.map == MapChoice::Auto;
        // The bytes that the plugin recognized were edited since.
        let edited = automatic
            && !space
                .signatures
                .iter()
                .any(|signature| signature.matches(document));
        let changed_space = self
            .maps
            .active
            .as_ref()
            .is_none_or(|active| active.space.name != space.name);
        if !changed_space
            && let Some(active) = &self.maps.active
            && active.revision == revision
            && active.banks == self.map_view.banks
        {
            return;
        }
        if changed_space {
            self.map_view = MapView::default();
        }
        let banks = self.map_view.banks;
        let result = self.call_map(document, &space, &banks);
        let plugin = space.name.plugin().to_owned();
        match result {
            Ok(map) => {
                // A selection that the new reply has no bank for is gone.
                for (slot, bank) in self.map_view.banks.iter_mut().enumerate() {
                    if bank.is_some_and(|bank| {
                        map.slot(slot)
                            .is_none_or(|declared| usize::from(bank) >= declared.banks)
                    }) {
                        *bank = None;
                    }
                }
                if self
                    .map_view
                    .alias
                    .is_some_and(|alias| map.window_start(alias) != Some(alias))
                {
                    self.map_view.alias = None;
                }
                self.maps.active = Some(ActiveMap {
                    space,
                    map: Arc::new(map),
                    revision,
                    banks: self.map_view.banks,
                });
                self.maps.problem = None;
                if automatic {
                    self.maps.recognized =
                        self.maps.active.as_ref().map(|active| active.space.name);
                }
            }
            // The plugin has no map for the edited file, which it no longer
            // recognizes either: that is no fault of the plugin.
            Err(_) if edited => {
                self.maps.recognized = None;
                self.drop_map(None);
            }
            Err(reason) => {
                let problem = format!("the map of {plugin} stopped for this document: {reason}");
                if self.maps.stopped(&plugin).is_none() {
                    self.maps.stopped.push((plugin, reason));
                }
                self.drop_map(Some(problem));
            }
        }
        self.reset_code_window();
    }

    fn drop_map(&mut self, problem: Option<String>) {
        if self.maps.active.take().is_some() {
            self.reset_code_window();
        }
        self.maps.problem = problem;
    }

    fn call_map<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        space: &ContributedAddressSpace,
        banks: &BankSelection,
    ) -> Result<AddressMap, String> {
        let maps = self
            .maps
            .maps
            .clone()
            .ok_or_else(|| "the extension is not loaded".to_owned())?;
        let request = MapRequest {
            space,
            document_len: document.len(),
            banks,
        };
        let mut read = |offset: u64, buffer: &mut [u8]| match document
            .read_at(FileOffset::new(offset), buffer)
        {
            Ok(count) if count == buffer.len() => Ok(()),
            Ok(_) => Err("the document ended during a read".to_owned()),
            Err(error) => Err(error.to_string()),
        };
        let map = maps.map(&request, &mut read)?;
        check_map(&request, &map).map_err(|problem| format!("invalid address map: {problem}"))?;
        Ok(map)
    }

    /// The file offset of an address through the active map, or a precise
    /// reason why it has none.
    pub(crate) fn map_offset(
        &self,
        active: &ActiveMap,
        address: VirtualAddress,
        len: u64,
    ) -> Result<FileOffset, Error> {
        let value = address.get();
        let space = &active.space;
        if !space.contains(value) {
            return Err(analysis_error(format!(
                "address {value:X} does not fit the {}-bit addresses of {}",
                space.address_bits,
                space.label()
            )));
        }
        match active.map.resolve(value) {
            Resolved::File(offset) => check_target_offset(offset, len),
            Resolved::NoFile => Err(analysis_error(format!(
                "address {value:X} has no file bytes in the address map of {}",
                space.label()
            ))),
            Resolved::Unmapped => Err(analysis_error(format!(
                "address {value:X} is not in the address map of {}",
                space.label()
            ))),
        }
    }

    /// The address of a file offset through the active map.
    pub(crate) fn map_address(&self, active: &ActiveMap, offset: FileOffset) -> Option<u64> {
        active.map.address_of(offset, self.map_view.alias)
    }

    /// The address of `offset` in the active map, or `None` for a byte that
    /// it does not have, and the offset before `end` where that stops.
    pub(crate) fn map_run(&self, offset: FileOffset, end: u64) -> (Option<VirtualAddress>, u64) {
        let Some(active) = self.active_map() else {
            return (None, end);
        };
        let (address, stop) = active.map.run(offset, self.map_view.alias);
        (
            address.map(VirtualAddress::new),
            stop.map_or(end, |stop| stop.min(end)),
        )
    }

    /// Whether the active map shows the byte at `offset` at `address`.
    pub(crate) fn map_shows(&self, address: VirtualAddress, offset: FileOffset) -> bool {
        self.active_map().is_some_and(|active| {
            active.space.contains(address.get())
                && matches!(active.map.resolve(address.get()), Resolved::File(file) if file == offset)
        })
    }

    /// Why Code shows a byte that the map does not have as data.
    pub(crate) fn unmapped_reason(active: &ActiveMap, offset: FileOffset) -> String {
        active.map.unmapped_reason(&active.space, offset)
    }

    /// Look at the bytes of `address` through its range or mirror, so that a
    /// mirror keeps its own addresses.
    pub(crate) fn set_map_alias(&mut self, address: u64) {
        if let Some(active) = &self.maps.active {
            self.map_view.alias = active.map.window_start(address);
            self.reset_code_window();
        }
    }

    /// Show `bank` in `slot`. The next refresh calls the plugin with it.
    pub(crate) fn select_bank(&mut self, slot: usize, bank: usize) -> Result<(), Error> {
        let active = self.maps.active.as_ref().ok_or(Error::Unavailable(
            "No extension address map applies to this document",
        ))?;
        let declared = active.map.slot(slot).ok_or_else(|| {
            analysis_error(format!(
                "the address map of {} has no slot {slot}",
                active.space.label()
            ))
        })?;
        if bank >= declared.banks {
            return Err(analysis_error(format!(
                "slot {slot} ({}) has banks 0 to {}",
                declared.name,
                declared.banks - 1
            )));
        }
        // The bank count is at most 1,024.
        self.map_view.banks[slot] = Some(bank as u16);
        Ok(())
    }
}
