//! Address maps that extensions contribute (ADR 0015, address-map point).
//!
//! A plugin that declares `contributes=address-map@2` and an
//! `address-space=` line describes how the addresses of a CPU reach the bytes
//! of a document: ranges, switchable slots with their banks, mirrors and
//! vectors. A frontend implements [`AddressMaps`] over the plugin runtime.
//! [`check_map`] checks every reply before the analysis uses it, so Goto, F5
//! Entry, branch targets and Code rows never see an overlapping, unsorted or
//! out-of-range map. Nothing here runs guest code.

use std::fmt;
use std::str::FromStr;

use crate::FileOffset;
use crate::extensions::Signature;
use crate::instructions::{ArmRevision, ContributedName, DecodeMode};

/// The most ranges of one map: `R` and `M` records together.
pub const MAX_MAP_RANGES: usize = 256;
/// The most switchable slots of one map.
pub const MAX_MAP_SLOTS: usize = 16;
/// The most banks of one map, over all its slots.
pub const MAX_MAP_BANKS: usize = 1024;
/// The most vectors of one map.
pub const MAX_MAP_VECTORS: usize = 64;
/// The most characters of the name of a slot or a bank.
pub const MAX_MAP_NAME_CHARS: usize = 40;
/// The most characters of the name of a vector, which has no spaces.
pub const MAX_VECTOR_NAME_CHARS: usize = 16;
/// The most named parts of the file outside a map.
pub const MAX_MAP_NOTES: usize = 64;

/// The bank the user chose for each slot, by slot number. `None` leaves the
/// slot to the plugin's default.
pub type BankSelection = [Option<u16>; MAX_MAP_SLOTS];

/// The most characters of a format name in the Hex title, as HIEW has room
/// for `PE+`.
pub const MAX_FORMAT_LABEL: usize = 3;

/// An address space that a loaded plugin declares with an
/// `address-space=<id>:<name>:<bits>` line.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContributedAddressSpace {
    /// `<plugin>.<space>`.
    pub name: ContributedName,
    /// The name the user sees.
    pub title: String,
    /// Width of an address, 8 to 64.
    pub address_bits: u8,
    /// The `format=` signatures of the plugin. A file that one of them
    /// matches and that no built-in format claims uses the map by itself.
    pub signatures: Vec<Signature>,
    /// The decoder that Code uses while the map applies and the user chose
    /// no architecture.
    pub code: Option<MapCode>,
    /// The short format name of the `label=` line, which the Hex title shows
    /// while the map applies.
    pub label: Option<String>,
}

/// What the `code=` line of a map names: a decoder of the plugin, or one of the
/// editor, such as `hiewbie.arm:armv4t`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MapCode {
    pub mode: DecodeMode,
    /// The version of ARM that the code is for, with a decoder of the editor.
    pub arm_revision: Option<ArmRevision>,
}

impl MapCode {
    /// A decoder of the plugin.
    #[must_use]
    pub const fn contributed(name: ContributedName) -> Self {
        Self {
            mode: DecodeMode::Contributed(name),
            arm_revision: None,
        }
    }

    /// Read a name after `hiewbie.`: `<decoder>` or `<decoder>:<ARM version>`.
    pub fn parse_built_in(text: &str) -> Result<Self, String> {
        let (decoder, revision) = match text.split_once(':') {
            Some((decoder, revision)) => (decoder, Some(revision)),
            None => (text, None),
        };
        let mode = match decoder.parse() {
            // Only the name that the editor shows, and no other spelling of it.
            Ok(
                mode @ (DecodeMode::X86_16
                | DecodeMode::X86_32
                | DecodeMode::X86_64
                | DecodeMode::Arm
                | DecodeMode::Thumb
                | DecodeMode::Aarch64),
            ) if mode.to_string() == decoder => mode,
            _ => {
                return Err(
                    "after hiewbie. comes x86-16, x86-32, x86-64, arm, thumb or aarch64".into(),
                );
            }
        };
        let arm_revision = revision.map(str::parse::<ArmRevision>).transpose()?;
        if arm_revision.is_some() && !matches!(mode, DecodeMode::Arm | DecodeMode::Thumb) {
            return Err(format!("{mode} has no version of ARM"));
        }
        Ok(Self { mode, arm_revision })
    }
}

impl ContributedAddressSpace {
    /// One past the highest address, or `None` for 64-bit addresses.
    #[must_use]
    pub fn address_end(&self) -> Option<u64> {
        1u64.checked_shl(u32::from(self.address_bits))
            .filter(|_| self.address_bits < 64)
    }

    /// Whether `address` fits the declared address bits.
    #[must_use]
    pub fn contains(&self, address: u64) -> bool {
        self.address_end().is_none_or(|end| address < end)
    }

    /// The name and the id, as lists and messages show them.
    #[must_use]
    pub fn label(&self) -> String {
        format!("{} ({})", self.title, self.name)
    }
}

/// What a program may do with a range: `r`, `w` and `x`, in this order, or
/// `-` for none of them.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RangeAccess {
    pub read: bool,
    pub write: bool,
    pub execute: bool,
}

impl FromStr for RangeAccess {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        if text == "-" {
            return Ok(Self::default());
        }
        let mut rest = text;
        let mut take = |letter: char| {
            let present = rest.starts_with(letter);
            if present {
                rest = &rest[1..];
            }
            present
        };
        let access = Self {
            read: take('r'),
            write: take('w'),
            execute: take('x'),
        };
        (rest.is_empty() && !text.is_empty())
            .then_some(access)
            .ok_or(())
    }
}

impl fmt::Display for RangeAccess {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if *self == Self::default() {
            return formatter.write_str("-");
        }
        for (present, letter) in [(self.read, "r"), (self.write, "w"), (self.execute, "x")] {
            if present {
                formatter.write_str(letter)?;
            }
        }
        Ok(())
    }
}

/// `R <start> <end> <slot>|- <file offset>|- <access>`: the addresses
/// `start..=end` reach the bytes from `file`, or no bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MapRange {
    pub start: u64,
    /// The last address of the range.
    pub end: u64,
    /// The switchable slot that the range shows, if any.
    pub slot: Option<usize>,
    /// The file offset of `start`, or `None` for addresses without file
    /// bytes, such as RAM or registers.
    pub file: Option<FileOffset>,
    pub access: RangeAccess,
}

impl MapRange {
    /// The number of addresses, which a 64-bit range from 0 cannot give.
    #[must_use]
    pub fn len(&self) -> Option<u64> {
        (self.end - self.start).checked_add(1)
    }

    /// Never true; a range has at least one address.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        false
    }

    /// The file offset of `address`, which the range contains.
    fn file_at(&self, address: u64) -> Option<FileOffset> {
        let file = self.file?;
        file.get()
            .checked_add(address - self.start)
            .map(FileOffset::new)
    }

    /// The address of a file offset that the range has.
    fn address_of(&self, offset: FileOffset) -> Option<u64> {
        let delta = offset.get().checked_sub(self.file?.get())?;
        (delta <= self.end - self.start).then(|| self.start + delta)
    }
}

/// `S <slot> <name> <bank count>`: a window that shows one of its banks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MapSlot {
    pub slot: usize,
    pub name: String,
    pub banks: usize,
}

/// `B <slot> <bank> <file offset> <length> <name>`: bytes that a slot can show.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MapBank {
    pub slot: usize,
    pub bank: usize,
    pub file: FileOffset,
    pub length: u64,
    pub name: String,
}

impl MapBank {
    fn contains(&self, offset: u64) -> bool {
        offset
            .checked_sub(self.file.get())
            .is_some_and(|delta| delta < self.length)
    }
}

/// `M <start> <end> <of>`: the addresses `start..=end` show what the
/// addresses from `of` show.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MapMirror {
    pub start: u64,
    pub end: u64,
    pub of: u64,
}

impl MapMirror {
    fn target(&self, address: u64) -> u64 {
        self.of + (address - self.start)
    }
}

/// `E <address> <name>[ entry]`: code that the hardware starts. At most one
/// vector is the entry point that F5 Entry follows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MapVector {
    pub address: u64,
    pub name: String,
    pub entry: bool,
}

/// `N <file offset> <length> <name>`: what the bytes of a part of the file are
/// when no address shows them, such as a file header.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MapNote {
    pub file: FileOffset,
    pub length: u64,
    pub name: String,
}

/// `C <profile>|-`: the processor of the code in the file.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MapCpu {
    /// Without a `C` record the decoder of the `code=` line uses its default.
    #[default]
    Default,
    /// The `cpu=` line of that decoder, `<plugin>.<decoder>.<profile>`.
    Profile(ContributedName),
    /// `-`: the file has code of another decoder, so the `code=` line does not
    /// apply to it.
    Other,
}

/// A checked reply of one map call.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AddressMap {
    /// Sorted by address, without overlap.
    pub ranges: Vec<MapRange>,
    pub slots: Vec<MapSlot>,
    pub banks: Vec<MapBank>,
    /// Sorted by address, without overlap with each other or with a range.
    pub mirrors: Vec<MapMirror>,
    pub vectors: Vec<MapVector>,
    /// Sorted by file offset, without overlap.
    pub notes: Vec<MapNote>,
    pub cpu: MapCpu,
}

/// Where an address leads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Resolved {
    /// The file offset of the byte at the address.
    File(FileOffset),
    /// A range without file bytes, such as RAM.
    NoFile,
    /// No range or mirror has the address.
    Unmapped,
}

impl AddressMap {
    fn range_at(&self, address: u64) -> Option<&MapRange> {
        let index = self
            .ranges
            .partition_point(|range| range.start <= address)
            .checked_sub(1)?;
        self.ranges.get(index).filter(|range| address <= range.end)
    }

    fn mirror_at(&self, address: u64) -> Option<&MapMirror> {
        let index = self
            .mirrors
            .partition_point(|mirror| mirror.start <= address)
            .checked_sub(1)?;
        self.mirrors
            .get(index)
            .filter(|mirror| address <= mirror.end)
    }

    /// Where `address` leads, through a mirror if needed.
    #[must_use]
    pub fn resolve(&self, address: u64) -> Resolved {
        let address = self
            .mirror_at(address)
            .map_or(address, |mirror| mirror.target(address));
        match self.range_at(address) {
            Some(range) => range
                .file_at(address)
                .map_or(Resolved::NoFile, Resolved::File),
            None => Resolved::Unmapped,
        }
    }

    /// The first address of the range or mirror that has `address`.
    #[must_use]
    pub fn window_start(&self, address: u64) -> Option<u64> {
        self.mirror_at(address)
            .map(|mirror| mirror.start)
            .or_else(|| self.range_at(address).map(|range| range.start))
    }

    /// The addresses from `address` to the end of its range or mirror, at
    /// least one; `None` for an address outside the map.
    #[must_use]
    pub fn room(&self, address: u64) -> Option<u64> {
        let end = self
            .mirror_at(address)
            .map(|mirror| mirror.end)
            .or_else(|| self.range_at(address).map(|range| range.end))?;
        Some((end - address).saturating_add(1))
    }

    /// The address of a file offset. A range wins over a mirror; `alias`,
    /// the first address of the range or mirror that the user looks
    /// through, wins over both when it has the byte.
    #[must_use]
    pub fn address_of(&self, offset: FileOffset, alias: Option<u64>) -> Option<u64> {
        if let Some(alias) = alias {
            if let Some(mirror) = self.mirror_at(alias).filter(|mirror| mirror.start == alias) {
                let target = self.range_at(mirror.of)?;
                let address = target.address_of(offset)?;
                // The mirror shows `of..=of + (end - start)` of that range.
                if let Some(delta) = address.checked_sub(mirror.of)
                    && delta <= mirror.end - mirror.start
                {
                    return Some(mirror.start + delta);
                }
            } else if let Some(address) = self
                .range_at(alias)
                .filter(|range| range.start == alias)
                .and_then(|range| range.address_of(offset))
            {
                return Some(address);
            }
        }
        self.ranges
            .iter()
            .find_map(|range| range.address_of(offset))
    }

    /// The slot that the range or mirror of `address` shows, if any.
    #[must_use]
    pub fn window_slot(&self, address: u64) -> Option<usize> {
        let address = self
            .mirror_at(address)
            .map_or(address, |mirror| mirror.target(address));
        self.range_at(address)?.slot
    }

    /// The bank whose bytes a range of `slot` shows now.
    #[must_use]
    pub fn current_bank(&self, slot: usize) -> Option<usize> {
        let range = self.ranges.iter().find(|range| range.slot == Some(slot))?;
        let file = range.file?.get();
        self.banks
            .iter()
            .find(|bank| bank.slot == slot && bank.contains(file))
            .map(|bank| bank.bank)
    }

    /// The bank of a slot that has the byte at `offset` and that no range
    /// shows now, for the reason of a data row.
    #[must_use]
    pub fn hidden_bank_at(&self, offset: u64) -> Option<&MapBank> {
        self.banks
            .iter()
            .find(|bank| bank.contains(offset) && self.current_bank(bank.slot) != Some(bank.bank))
    }

    /// The name of the part of the file that has the byte at `offset`.
    #[must_use]
    pub fn note_at(&self, offset: u64) -> Option<&MapNote> {
        let index = self
            .notes
            .partition_point(|note| note.file.get() <= offset)
            .checked_sub(1)?;
        self.notes
            .get(index)
            .filter(|note| offset - note.file.get() < note.length)
    }

    /// Why the byte at `offset` has no address in this map of `space`: the
    /// plugin's name for that part of the file, the bank that has it and is
    /// not selected, or no range that has it.
    #[must_use]
    pub fn unmapped_reason(&self, space: &ContributedAddressSpace, offset: FileOffset) -> String {
        if let Some(note) = self.note_at(offset.get()) {
            return note.name.clone();
        }
        match self.hidden_bank_at(offset.get()) {
            Some(bank) => {
                let slot = self.slot(bank.slot).map_or("", |slot| slot.name.as_str());
                format!("{slot} bank {} is not selected", bank.bank)
            }
            None => format!("not in the address map of {}", space.title),
        }
    }

    /// The file offset of the next byte after `offset` that a range has.
    #[must_use]
    pub fn next_mapped_offset(&self, offset: u64) -> Option<u64> {
        self.ranges
            .iter()
            .filter_map(|range| {
                let start = range.file?.get();
                let last = start.checked_add(range.end - range.start)?;
                if offset < start {
                    Some(start)
                } else if offset < last {
                    Some(offset + 1)
                } else {
                    None
                }
            })
            .min()
    }

    /// The address of `offset`, or `None` when no range has it, and the file
    /// offset where that answer stops: up to there, each next byte has the
    /// next address, or no address either.
    #[must_use]
    pub fn run(&self, offset: FileOffset, alias: Option<u64>) -> (Option<u64>, Option<u64>) {
        let Some(address) = self.address_of(offset, alias) else {
            return (None, self.next_mapped_offset(offset.get()));
        };
        let end = self
            .room(address)
            .and_then(|room| offset.get().checked_add(room));
        // An earlier range that starts inside this one wins there.
        let next = self
            .ranges
            .iter()
            .filter_map(|range| Some(range.file?.get()))
            .filter(|start| *start > offset.get())
            .min();
        (Some(address), end.into_iter().chain(next).min())
    }

    /// The vector that F5 Entry follows.
    #[must_use]
    pub fn entry(&self) -> Option<&MapVector> {
        self.vectors.iter().find(|vector| vector.entry)
    }

    /// The slot with this number.
    #[must_use]
    pub fn slot(&self, slot: usize) -> Option<&MapSlot> {
        self.slots.iter().find(|declared| declared.slot == slot)
    }

    /// The banks of a slot, in bank order.
    pub fn banks_of(&self, slot: usize) -> impl Iterator<Item = &MapBank> {
        let mut banks: Vec<&MapBank> = self.banks.iter().filter(|bank| bank.slot == slot).collect();
        banks.sort_by_key(|bank| bank.bank);
        banks.into_iter()
    }
}

/// One map call: the map of `space` for a document of `document_len` bytes,
/// with the banks the user selected.
#[derive(Clone, Copy, Debug)]
pub struct MapRequest<'a> {
    pub space: &'a ContributedAddressSpace,
    pub document_len: u64,
    pub banks: &'a BankSelection,
}

/// Reads document bytes for a map call: the range is nonempty and inside the
/// document.
pub type DocumentReader<'a> = dyn FnMut(u64, &mut [u8]) -> Result<(), String> + 'a;

/// Address maps of the loaded plugins. A frontend implements this over the
/// plugin runtime and gives it to the editor with
/// [`crate::Editor::set_address_maps`]. An error drops the plugin's map for
/// the document; its bytes stay unchanged.
pub trait AddressMaps: Send + Sync {
    /// The address spaces of the loaded plugins.
    fn spaces(&self) -> &[ContributedAddressSpace];

    /// Run one call. The caller checks the result with [`check_map`]. A map
    /// without ranges says that the plugin cannot map the document.
    fn map(
        &self,
        request: &MapRequest<'_>,
        read: &mut DocumentReader<'_>,
    ) -> Result<AddressMap, String>;
}

/// Whether a name of a slot or a bank is 1 to 40 printable ASCII characters
/// without a leading or trailing space.
#[must_use]
pub fn valid_map_name(text: &str) -> bool {
    (1..=MAX_MAP_NAME_CHARS).contains(&text.len())
        && text.trim() == text
        && text.bytes().all(|byte| (b' '..=b'~').contains(&byte))
}

/// Whether a vector name is 1 to 16 printable ASCII characters without a
/// space.
#[must_use]
pub fn valid_vector_name(text: &str) -> bool {
    (1..=MAX_VECTOR_NAME_CHARS).contains(&text.len())
        && text.bytes().all(|byte| (b'!'..=b'~').contains(&byte))
}

/// The bank selected for `slot`, if the map has that bank.
fn selected_bank(map: &AddressMap, banks: &BankSelection, slot: usize) -> Option<usize> {
    let bank = usize::from(banks.get(slot).copied().flatten()?);
    map.slot(slot)
        .filter(|declared| bank < declared.banks)
        .map(|_| bank)
}

/// Check a map against its request and declaration. Each rule of ADR 0015
/// has its own message, so the user learns why a map was dropped.
pub fn check_map(request: &MapRequest<'_>, map: &AddressMap) -> Result<(), &'static str> {
    let space = request.space;
    if map.ranges.is_empty() {
        return Err("the map has no range");
    }
    if map.ranges.len().saturating_add(map.mirrors.len()) > MAX_MAP_RANGES {
        return Err("the map has more than 256 ranges and mirrors");
    }
    if map.slots.len() > MAX_MAP_SLOTS {
        return Err("the map has more than 16 slots");
    }
    if map.banks.len() > MAX_MAP_BANKS {
        return Err("the map has more than 1,024 banks");
    }
    if map.vectors.len() > MAX_MAP_VECTORS {
        return Err("the map has more than 64 vectors");
    }
    let inside = |file: FileOffset, length: u64| {
        file.get()
            .checked_add(length)
            .is_some_and(|end| end <= request.document_len)
    };
    for (index, slot) in map.slots.iter().enumerate() {
        if slot.slot >= MAX_MAP_SLOTS {
            return Err("a slot number is more than 15");
        }
        if map.slots[..index]
            .iter()
            .any(|other| other.slot == slot.slot)
        {
            return Err("two S records declare the same slot");
        }
        if !valid_map_name(&slot.name) {
            return Err("a slot name must be 1 to 40 printable ASCII characters");
        }
        if !(1..=MAX_MAP_BANKS).contains(&slot.banks) {
            return Err("a slot has 1 to 1,024 banks");
        }
    }
    for (index, bank) in map.banks.iter().enumerate() {
        let slot = map
            .slot(bank.slot)
            .ok_or("a B record names a slot without an S record")?;
        if bank.bank >= slot.banks {
            return Err("a bank number is not less than the bank count of its slot");
        }
        if map.banks[..index]
            .iter()
            .any(|other| other.slot == bank.slot && other.bank == bank.bank)
        {
            return Err("two B records declare the same bank of a slot");
        }
        if bank.length == 0 || !inside(bank.file, bank.length) {
            return Err("a bank has no bytes or extends past the end of the document");
        }
        if !valid_map_name(&bank.name) {
            return Err("a bank name must be 1 to 40 printable ASCII characters");
        }
    }
    for slot in &map.slots {
        if map
            .banks
            .iter()
            .filter(|bank| bank.slot == slot.slot)
            .count()
            != slot.banks
        {
            return Err("a slot does not have a B record for each of its banks");
        }
    }
    match (map.cpu, space.code) {
        (MapCpu::Default, _) | (MapCpu::Other, Some(_)) => {}
        (
            MapCpu::Profile(profile),
            Some(MapCode {
                mode: DecodeMode::Contributed(decoder),
                ..
            }),
        ) if profile.is_profile_of(decoder) => {}
        (_, None) => return Err("a C record needs a code= line"),
        (MapCpu::Profile(_), Some(_)) => {
            return Err("a C record names a processor of another decoder than the code= line");
        }
    }
    let mut after: Option<u64> = None;
    for range in &map.ranges {
        if range.start > range.end {
            return Err("a range ends before it starts");
        }
        if !space.contains(range.end) {
            return Err("a range does not fit the declared address bits");
        }
        if after.is_some_and(|after| range.start <= after) {
            return Err("ranges must be sorted by address and must not overlap");
        }
        after = Some(range.end);
        if let Some(file) = range.file {
            // A range with file bytes has a length that fits u64: a document
            // is shorter than 2^64 bytes.
            let fits = range.len().is_some_and(|length| inside(file, length));
            if !fits {
                return Err("a range extends past the end of the document");
            }
        }
        if let Some(slot) = range.slot {
            map.slot(slot)
                .ok_or("an R record names a slot without an S record")?;
            let file = range
                .file
                .ok_or("a range of a slot needs file bytes")?
                .get();
            let last = file + (range.end - range.start);
            let shows =
                |bank: &&MapBank| bank.slot == slot && bank.contains(file) && bank.contains(last);
            let bank = map
                .banks
                .iter()
                .find(shows)
                .ok_or("a range of a slot does not lie inside one of its banks")?;
            if selected_bank(map, request.banks, slot).is_some_and(|selected| selected != bank.bank)
            {
                return Err("a range of a slot does not show the bank that the user selected");
            }
            if map.current_bank(slot) != Some(bank.bank) {
                return Err("the ranges of a slot show different banks");
            }
        }
    }
    let mut after: Option<u64> = None;
    for mirror in &map.mirrors {
        if mirror.start > mirror.end {
            return Err("a mirror ends before it starts");
        }
        if !space.contains(mirror.end) {
            return Err("a mirror does not fit the declared address bits");
        }
        if after.is_some_and(|after| mirror.start <= after) {
            return Err("mirrors must be sorted by address and must not overlap");
        }
        after = Some(mirror.end);
        if map
            .ranges
            .iter()
            .any(|range| range.start <= mirror.end && mirror.start <= range.end)
        {
            return Err("a mirror overlaps a range");
        }
        let last = mirror
            .of
            .checked_add(mirror.end - mirror.start)
            .ok_or("a mirror refers past the declared address bits")?;
        match map.range_at(mirror.of) {
            Some(range) if last <= range.end => {}
            _ => return Err("a mirror does not refer to addresses inside one range"),
        }
    }
    let mut entries = 0usize;
    for vector in &map.vectors {
        if !space.contains(vector.address) {
            return Err("a vector does not fit the declared address bits");
        }
        if !valid_vector_name(&vector.name) {
            return Err("a vector name must be 1 to 16 printable ASCII characters without spaces");
        }
        entries += usize::from(vector.entry);
    }
    if entries > 1 {
        return Err("more than one vector is the entry");
    }
    if map.notes.len() > MAX_MAP_NOTES {
        return Err("the map names more than 64 parts of the file");
    }
    let mut after = 0;
    for note in &map.notes {
        if note.length == 0 || !inside(note.file, note.length) {
            return Err("a named part has no bytes or extends past the end of the document");
        }
        if note.file.get() < after {
            return Err("named parts must not overlap");
        }
        after = note.file.get() + note.length;
        if !valid_map_name(&note.name) {
            return Err("the name of a part must be 1 to 40 printable ASCII characters");
        }
    }
    Ok(())
}

/// Which address map the analysis uses.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum MapChoice {
    /// A loaded plugin's map whose `format=` signature matches a file that no
    /// built-in format claims, unless the user set raw addressing or a raw
    /// base.
    #[default]
    Auto,
    /// No extension's map.
    Off,
    /// This map, `<plugin>.<space>`, also over a built-in format.
    Selected(ContributedName),
}

impl fmt::Display for MapChoice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::Off => formatter.write_str("none"),
            Self::Selected(name) => formatter.write_str(name.as_str()),
        }
    }
}

/// `auto`, `none` or `<plugin>.<space>`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParseMapChoiceError;

impl fmt::Display for ParseMapChoiceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("expected auto, none, or <extension>.<address space>")
    }
}

impl FromStr for MapChoice {
    type Err = ParseMapChoiceError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "auto" => Ok(Self::Auto),
            "none" => Ok(Self::Off),
            _ => ContributedName::parse_architecture(value)
                .map(Self::Selected)
                .ok_or(ParseMapChoiceError),
        }
    }
}

#[cfg(test)]
mod tests;
