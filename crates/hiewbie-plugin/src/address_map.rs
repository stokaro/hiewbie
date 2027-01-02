//! The address-map point of ADR 0015 over the plugin runtime.
//!
//! The host calls `hiewbie_map(document length)` in a fresh instance and
//! reads the reply with `hiewbie_output`. The guest reads the document with
//! `hiewbie.read` and learns the banks the user selected from
//! `hiewbie.context(abi2::CONTEXT_BANK + slot)`, which is -1 for a slot
//! without a selection. The reply has one record per line, in any order:
//!
//! ```text
//! R <start> <end> <slot>|- <file offset>|- <access>
//! S <slot> <name> <bank count>
//! B <slot> <bank> <file offset> <length> <name>
//! M <start> <end> <of>
//! E <address> <name>[ entry]
//! N <file offset> <length> <name>
//! C <profile>|-
//! ```
//!
//! Numbers are decimal, and `<end>` is the last address of a range. A call
//! has [`MAX_MAP_FUEL`] and [`MAX_RUN_TIME`], and can only read the
//! document. [`check_map`] then checks the map as a whole.

use std::sync::Arc;
use std::time::Duration;

use hiewbie_core::FileOffset;
use hiewbie_core::address_map::{
    AddressMap, AddressMaps, ContributedAddressSpace, DocumentReader, MAX_MAP_BANKS, MAX_MAP_NOTES,
    MAX_MAP_RANGES, MAX_MAP_SLOTS, MAX_MAP_VECTORS, MapBank, MapCpu, MapMirror, MapNote, MapRange,
    MapRequest, MapSlot, MapVector, RangeAccess, check_map,
};
use hiewbie_core::instructions::DecodeMode;

use crate::{Access, DocumentInfo, MAX_MAP_FUEL, MAX_RUN_TIME, MapCall, Plugin, Reader, Rejection};

impl Plugin {
    /// The address space that the `address-space=` line declares.
    #[must_use]
    pub fn address_space(&self) -> Option<&ContributedAddressSpace> {
        self.space.as_ref()
    }

    /// Ask the plugin for its map of the document on this thread. `document`
    /// serves its reads; `clock` gives a monotonic time, and the call fails
    /// when it passes [`MAX_RUN_TIME`] between fuel slices.
    pub fn map(
        &self,
        request: &MapRequest<'_>,
        document: &mut Reader<'_>,
        clock: fn() -> Duration,
    ) -> Result<AddressMap, Rejection> {
        let space = self
            .space
            .as_ref()
            .filter(|space| space.name == request.space.name)
            .ok_or(Rejection::Manifest(
                "the plugin does not declare this address space",
            ))?;
        let length = i64::try_from(request.document_len).map_err(|_| Rejection::InputSize)?;
        let started = clock();
        let info = DocumentInfo {
            len: request.document_len,
            cursor: 0,
        };
        let mut run = self.begin(Vec::new(), info, Access::Read, MAX_MAP_FUEL, false)?;
        run.run_time = MAX_RUN_TIME;
        run.long = false;
        run.store.data_mut().banks = request.banks.map(|bank| bank.map_or(-1, i64::from));
        run.map = Some(MapCall {
            length,
            space: space.clone(),
            banks: *request.banks,
        });
        loop {
            let elapsed = clock().saturating_sub(started);
            match run.step(elapsed, document) {
                None => {}
                Some(Ok(_)) => {
                    let map = run.mapped.take().ok_or(Rejection::Trap)?;
                    self.check_cpu(&map)?;
                    return Ok(map);
                }
                Some(Err(rejection)) => return Err(rejection),
            }
        }
    }

    /// The profile of a `C` record needs a `cpu=` line of its decoder.
    fn check_cpu(&self, map: &AddressMap) -> Result<(), Rejection> {
        let MapCpu::Profile(profile) = map.cpu else {
            return Ok(());
        };
        let mut decoders = self.architectures().iter();
        if decoders.any(|decoder| decoder.profile_index(profile).is_some()) {
            Ok(())
        } else {
            Err(Rejection::Mapped(
                "a C record names no cpu= line of the decoder",
            ))
        }
    }
}

/// A decimal number without a sign or leading zeros.
fn number(text: &str) -> Result<u64, Rejection> {
    let canonical = text == "0" || (!text.starts_with('0') && !text.is_empty());
    (canonical && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
        .ok_or(Rejection::Mapped("a number in a record is not decimal"))
}

fn index(text: &str) -> Result<usize, Rejection> {
    usize::try_from(number(text)?).map_err(|_| Rejection::Mapped("a number is too large"))
}

/// `-` or a number.
fn optional<T>(
    text: &str,
    parse: impl FnOnce(&str) -> Result<T, Rejection>,
) -> Result<Option<T>, Rejection> {
    if text == "-" {
        Ok(None)
    } else {
        parse(text).map(Some)
    }
}

/// Read and check the reply of a map call. An empty one gives a map without ranges.
pub(crate) fn parse_map_reply(
    reply: &[u8],
    request: &MapRequest<'_>,
) -> Result<AddressMap, Rejection> {
    let text =
        std::str::from_utf8(reply).map_err(|_| Rejection::Mapped("the reply is not UTF-8"))?;
    let text = text.strip_suffix('\n').unwrap_or(text);
    let mut map = AddressMap::default();
    if text.is_empty() {
        // The plugin has no map for the file.
        return Ok(map);
    }
    for line in text.split('\n') {
        let (kind, rest) = line.split_once(' ').ok_or(Rejection::Mapped(
            "a record is not R, S, B, M, E, N or C with its fields",
        ))?;
        match kind {
            "R" | "M" if map.ranges.len() + map.mirrors.len() == MAX_MAP_RANGES => {
                return Err(Rejection::Mapped(
                    "the map has more than 256 ranges and mirrors",
                ));
            }
            "R" => {
                let fields: Vec<&str> = rest.splitn(5, ' ').collect();
                let [start, end, slot, file, access] = fields[..] else {
                    return Err(Rejection::Mapped(
                        "expected R <start> <end> <slot>|- <file offset>|- <access>",
                    ));
                };
                map.ranges.push(MapRange {
                    start: number(start)?,
                    end: number(end)?,
                    slot: optional(slot, index)?,
                    file: optional(file, number)?.map(FileOffset::new),
                    access: access.parse::<RangeAccess>().map_err(|_| {
                        Rejection::Mapped("a range access is -, or r, w and x in this order")
                    })?,
                });
            }
            "M" => {
                let fields: Vec<&str> = rest.splitn(3, ' ').collect();
                let [start, end, of] = fields[..] else {
                    return Err(Rejection::Mapped("expected M <start> <end> <of>"));
                };
                map.mirrors.push(MapMirror {
                    start: number(start)?,
                    end: number(end)?,
                    of: number(of)?,
                });
            }
            "S" => {
                if map.slots.len() == MAX_MAP_SLOTS {
                    return Err(Rejection::Mapped("the map has more than 16 slots"));
                }
                let (slot, rest) = rest
                    .split_once(' ')
                    .ok_or(Rejection::Mapped("expected S <slot> <name> <bank count>"))?;
                let (name, banks) = rest
                    .rsplit_once(' ')
                    .ok_or(Rejection::Mapped("expected S <slot> <name> <bank count>"))?;
                map.slots.push(MapSlot {
                    slot: index(slot)?,
                    name: name.to_owned(),
                    banks: index(banks)?,
                });
            }
            "B" => {
                if map.banks.len() == MAX_MAP_BANKS {
                    return Err(Rejection::Mapped("the map has more than 1,024 banks"));
                }
                let fields: Vec<&str> = rest.splitn(5, ' ').collect();
                let [slot, bank, file, length, name] = fields[..] else {
                    return Err(Rejection::Mapped(
                        "expected B <slot> <bank> <file offset> <length> <name>",
                    ));
                };
                map.banks.push(MapBank {
                    slot: index(slot)?,
                    bank: index(bank)?,
                    file: FileOffset::new(number(file)?),
                    length: number(length)?,
                    name: name.to_owned(),
                });
            }
            "E" => {
                if map.vectors.len() == MAX_MAP_VECTORS {
                    return Err(Rejection::Mapped("the map has more than 64 vectors"));
                }
                let fields: Vec<&str> = rest.splitn(3, ' ').collect();
                let (address, name, entry) = match fields[..] {
                    [address, name] => (address, name, false),
                    [address, name, "entry"] => (address, name, true),
                    _ => {
                        return Err(Rejection::Mapped("expected E <address> <name>[ entry]"));
                    }
                };
                map.vectors.push(MapVector {
                    address: number(address)?,
                    name: name.to_owned(),
                    entry,
                });
            }
            "C" if map.cpu != MapCpu::Default => {
                return Err(Rejection::Mapped("the map has two C records"));
            }
            "C" if rest == "-" => map.cpu = MapCpu::Other,
            "C" => {
                let code = request
                    .space
                    .code
                    .ok_or(Rejection::Mapped("a C record needs a code= line"))?;
                let DecodeMode::Contributed(decoder) = code.mode else {
                    return Err(Rejection::Mapped(
                        "a C record names a profile of the plugin, and the code= line a decoder of the editor",
                    ));
                };
                map.cpu = decoder
                    .profile(rest)
                    .map(MapCpu::Profile)
                    .ok_or(Rejection::Mapped("expected C <profile> or C -"))?;
            }
            "N" => {
                if map.notes.len() == MAX_MAP_NOTES {
                    return Err(Rejection::Mapped(
                        "the map names more than 64 parts of the file",
                    ));
                }
                let fields: Vec<&str> = rest.splitn(3, ' ').collect();
                let [file, length, name] = fields[..] else {
                    return Err(Rejection::Mapped(
                        "expected N <file offset> <length> <name>",
                    ));
                };
                map.notes.push(MapNote {
                    file: FileOffset::new(number(file)?),
                    length: number(length)?,
                    name: name.to_owned(),
                });
            }
            _ => {
                return Err(Rejection::Mapped(
                    "a record is not R, S, B, M, E, N or C with its fields",
                ));
            }
        }
    }
    map.notes.sort_by_key(|note| note.file);
    check_map(request, &map).map_err(Rejection::Mapped)?;
    Ok(map)
}

/// The address maps of the loaded plugins, for
/// [`hiewbie_core::Editor::set_address_maps`].
pub struct PluginAddressMaps {
    plugins: Vec<Arc<Plugin>>,
    spaces: Vec<ContributedAddressSpace>,
    clock: fn() -> Duration,
}

impl PluginAddressMaps {
    /// `None` when no plugin declares an address space. `clock` is monotonic.
    pub fn new(
        plugins: impl IntoIterator<Item = Arc<Plugin>>,
        clock: fn() -> Duration,
    ) -> Option<Self> {
        let plugins: Vec<Arc<Plugin>> = plugins
            .into_iter()
            .filter(|plugin| plugin.space.is_some())
            .collect();
        let spaces = plugins
            .iter()
            .filter_map(|plugin| plugin.space.clone())
            .collect();
        (!plugins.is_empty()).then_some(Self {
            plugins,
            spaces,
            clock,
        })
    }
}

impl AddressMaps for PluginAddressMaps {
    fn spaces(&self) -> &[ContributedAddressSpace] {
        &self.spaces
    }

    fn map(
        &self,
        request: &MapRequest<'_>,
        read: &mut DocumentReader<'_>,
    ) -> Result<AddressMap, String> {
        let plugin = self
            .plugins
            .iter()
            .find(|plugin| {
                plugin
                    .space
                    .as_ref()
                    .is_some_and(|space| space.name == request.space.name)
            })
            .ok_or_else(|| "the extension is not loaded".to_owned())?;
        plugin
            .map(request, read, self.clock)
            .map_err(|rejection| rejection.to_string())
    }
}
