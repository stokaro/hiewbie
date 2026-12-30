//! Instruction sets that extensions contribute (ADR 0015, decoder points 1
//! and 2).
//!
//! The core knows such an architecture only by its name and its declaration.
//! A frontend implements [`Decoders`] over the plugin runtime, and the
//! analysis checks every instruction it gets back with [`check_batch`] before
//! a Code row uses it. Nothing here runs guest code.

use std::fmt;
use std::str::FromStr;

use super::DelaySlot;
use crate::formats::{Endian, VirtualAddress};

/// Characters of a contributed name: a plugin id of up to 32 characters and
/// up to two local ids of up to 15 characters, joined by dots.
const NAME_BYTES: usize = 64;
/// The most characters of the id of a decoder or a CPU profile.
pub const MAX_LOCAL_ID_BYTES: usize = 15;
/// The most decoders one plugin declares.
pub const MAX_DECODERS: usize = 4;
/// The most CPU profiles of one decoder of version 1.
pub const MAX_DECODER_PROFILES: usize = 8;
/// The most CPU profiles of one decoder of version 2.
pub const MAX_DECODER_PROFILES_2: usize = 16;
/// The longest instruction a decoder of version 2 may declare, in bytes.
pub const MAX_CONTRIBUTED_INSTRUCTION_BYTES: usize = 32;
/// The most instruction slots of one bundle.
pub const MAX_BUNDLE_SLOTS: usize = 8;
/// The most bytes in front of a window that a `context=` line asks for.
pub const MAX_CONTEXT_BYTES: u16 = 1024;
/// The most `machine=` lines of one plugin.
pub const MAX_MACHINE_BINDINGS: usize = 32;
/// The most instructions one decoder call returns.
pub const MAX_BATCH_INSTRUCTIONS: usize = 64;
/// The most characters of the text of one instruction.
pub const MAX_CONTRIBUTED_TEXT_CHARS: usize = 80;
/// The most operand spans of one instruction.
pub const MAX_OPERAND_SPANS: usize = 16;
/// The most static targets of one instruction.
pub const MAX_STATIC_TARGETS: usize = 8;
/// The most encodings that an assembler offers for one instruction.
pub const MAX_ASSEMBLY_CANDIDATES: usize = 8;
/// The most characters of the reason for which an assembler refuses text.
pub const MAX_ASSEMBLY_REASON_CHARS: usize = 200;
/// The narrowest and the widest address a decoder may declare, in bits.
pub const MIN_ADDRESS_BITS: u8 = 8;
pub const MAX_ADDRESS_BITS: u8 = 64;

/// The name of a contributed architecture, `<plugin>.<decoder>`, or of one of
/// its CPU profiles, `<plugin>.<decoder>.<profile>`. The name is stored
/// inline, so that decoder selections stay `Copy`.
#[derive(Clone, Copy, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ContributedName {
    len: u8,
    bytes: [u8; NAME_BYTES],
}

/// Whether `id` is a local id of a decoder or a profile: lowercase ASCII
/// letters, digits and hyphens.
#[must_use]
pub fn valid_local_id(id: &str) -> bool {
    (1..=MAX_LOCAL_ID_BYTES).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl ContributedName {
    fn join(parts: &[&str]) -> Option<Self> {
        let (plugin, local) = parts.split_first()?;
        if !crate::extensions::valid_id(plugin) || !local.iter().all(|id| valid_local_id(id)) {
            return None;
        }
        let mut name = Self {
            len: 0,
            bytes: [0; NAME_BYTES],
        };
        for (index, part) in parts.iter().enumerate() {
            if index > 0 {
                name.push(b".")?;
            }
            name.push(part.as_bytes())?;
        }
        Some(name)
    }

    fn push(&mut self, bytes: &[u8]) -> Option<()> {
        let start = usize::from(self.len);
        let end = start
            .checked_add(bytes.len())
            .filter(|end| *end <= NAME_BYTES)?;
        self.bytes[start..end].copy_from_slice(bytes);
        self.len = u8::try_from(end).ok()?;
        Some(())
    }

    /// A plugin id alone, for a contribution without a local id, such as
    /// a format view.
    #[must_use]
    pub fn plugin_id(plugin: &str) -> Option<Self> {
        Self::join(&[plugin])
    }

    /// `<plugin>.<decoder>`.
    #[must_use]
    pub fn architecture(plugin: &str, decoder: &str) -> Option<Self> {
        Self::join(&[plugin, decoder])
    }

    /// `<plugin>.<decoder>.<profile>` for a profile of this architecture.
    #[must_use]
    pub fn profile(self, profile: &str) -> Option<Self> {
        let mut parts = self.as_str().split('.');
        let (Some(plugin), Some(decoder), None) = (parts.next(), parts.next(), parts.next()) else {
            return None;
        };
        Self::join(&[plugin, decoder, profile])
    }

    /// Read `<plugin>.<decoder>`.
    #[must_use]
    pub fn parse_architecture(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split('.').collect();
        (parts.len() == 2).then(|| Self::join(&parts)).flatten()
    }

    /// Read `<plugin>.<decoder>.<profile>`.
    #[must_use]
    pub fn parse_profile(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split('.').collect();
        (parts.len() == 3).then(|| Self::join(&parts)).flatten()
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        // Only ASCII ids enter through `join`.
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or_default()
    }

    /// The id of the plugin that contributes it.
    #[must_use]
    pub fn plugin(&self) -> &str {
        self.as_str().split('.').next().unwrap_or_default()
    }

    /// The last part: the decoder id of an architecture, the profile id of a
    /// profile.
    #[must_use]
    pub fn local(&self) -> &str {
        self.as_str().rsplit('.').next().unwrap_or_default()
    }

    /// Whether this profile name belongs to `architecture`.
    #[must_use]
    pub fn is_profile_of(&self, architecture: Self) -> bool {
        self.as_str()
            .strip_prefix(architecture.as_str())
            .and_then(|rest| rest.strip_prefix('.'))
            .is_some_and(valid_local_id)
    }
}

impl fmt::Display for ContributedName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl fmt::Debug for ContributedName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:?}", self.as_str())
    }
}

impl serde::Serialize for ContributedName {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for ContributedName {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        Self::parse_architecture(&text)
            .or_else(|| Self::parse_profile(&text))
            .ok_or_else(|| serde::de::Error::custom("expected an extension architecture name"))
    }
}

/// A CPU profile that a decoder declares with a `cpu=` line.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContributedProfile {
    /// `<plugin>.<decoder>.<profile>`.
    pub name: ContributedName,
    pub title: String,
}

/// The kind of header that holds a machine value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MachineFormat {
    /// `e_machine` of an ELF file.
    Elf,
    /// The COFF `Machine` of a PE or TE image.
    Pe,
    /// `cputype` of a Mach-O file or slice.
    MachO,
}

impl MachineFormat {
    pub const ALL: [Self; 3] = [Self::Elf, Self::Pe, Self::MachO];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Elf => "elf",
            Self::Pe => "pe",
            Self::MachO => "macho",
        }
    }

    /// The number that `hiewbie_profile` receives.
    #[must_use]
    pub const fn code(self) -> i32 {
        match self {
            Self::Elf => 1,
            Self::Pe => 2,
            Self::MachO => 3,
        }
    }

    /// The highest machine value that the header can hold.
    #[must_use]
    pub const fn highest(self) -> u32 {
        match self {
            Self::Elf | Self::Pe => u16::MAX as u32,
            Self::MachO => u32::MAX,
        }
    }
}

/// A `machine=` line: files with this machine value open with the decoder.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MachineBinding {
    pub format: MachineFormat,
    pub machine: u32,
    /// Index of the CPU profile that the line names.
    pub profile: Option<usize>,
}

impl MachineBinding {
    /// Whether the line claims a file with these header values.
    #[must_use]
    pub fn claims(&self, facts: &MachineFacts) -> bool {
        self.format == facts.format && self.machine == facts.machine
    }
}

/// What the header of an executable says about its machine. A decoder of
/// version 2 chooses a CPU profile from these values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MachineFacts {
    pub format: MachineFormat,
    pub machine: u32,
    /// `cpusubtype` of Mach-O, otherwise 0.
    pub subtype: u32,
    /// `e_flags` of ELF, `Characteristics` of PE, `flags` of Mach-O, and 0
    /// for TE, which has none.
    pub flags: u32,
    /// The 64-bit form of the format.
    pub wide: bool,
    /// Byte order of the file's data.
    pub endian: Endian,
}

impl MachineFacts {
    /// The last argument of `hiewbie_profile`: bit 0 for the 64-bit form,
    /// bit 1 for big-endian data.
    #[must_use]
    pub const fn layout(self) -> i32 {
        self.wide as i32 | (matches!(self.endian, Endian::Big) as i32) << 1
    }
}

/// A decoder's optional restriction to ELF code sections. The manifest
/// specifies the exact header fields and a small identifying section.
/// Only the host checks these bytes. They are never sent to the guest.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ElfCode {
    pub(crate) machine: u16,
    pub(crate) ident: [u8; 5],
    pub(crate) flags: u32,
    pub(crate) section: String,
    pub(crate) kind: u32,
    pub(crate) bytes: Vec<u8>,
}

/// An architecture that a loaded plugin declares with a `decoder=` line.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContributedArchitecture {
    /// The declared version of the decoder point, 1 or 2.
    pub version: u16,
    /// `<plugin>.<decoder>`.
    pub name: ContributedName,
    /// The name the user sees.
    pub title: String,
    /// The index of the `decoder=` line, which the plugin receives.
    pub index: usize,
    /// The most bytes of one instruction.
    pub longest: u8,
    /// Bytes of one data row when the decoder cannot run.
    pub alignment: u8,
    /// Width of an address in units.
    pub address_bits: u8,
    /// In the order of the `cpu=` lines; the plugin receives the index.
    pub profiles: Vec<ContributedProfile>,
    /// The `machine=` lines of this decoder.
    pub machines: Vec<MachineBinding>,
    /// Optional bounds for an explicitly selected decoder in an ELF file.
    pub elf_code: Option<std::sync::Arc<ElfCode>>,
    /// The decoders of code at odd addresses that the `odd=` lines give this
    /// one, for an instruction set with a second instruction state.
    pub odd: Vec<ContributedName>,
    /// When this decoder is one of those: the decoder of even addresses.
    pub even: Option<ContributedName>,
    /// The `bundle=` line, for code whose instructions share an address.
    pub bundle: Option<BundleLayout>,
    /// The bytes of the `context=` line, for a decoder that looks further back
    /// than one instruction.
    pub context: Option<u16>,
    /// The label of the file that the user gives the decoder before it can
    /// decode, from the `argument=` line that a `config=` line names.
    pub config: Option<String>,
    /// Bytes of one address as the user reads and types it, 1 without a
    /// `unit=` line. The decoder and everything else count in bytes.
    pub unit: u8,
    /// Bytes of one address in a pointer that a program stores, 1 or `unit`.
    pub pointer_unit: u8,
}

/// The bits of one instruction slot in a bundle, counted from bit 0 of its
/// first byte.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SlotBits {
    pub first: u16,
    pub count: u16,
}

impl SlotBits {
    /// The byte of the bundle that has the first bit.
    #[must_use]
    pub const fn byte(self) -> usize {
        self.first as usize / 8
    }

    /// One past the last bit.
    #[must_use]
    pub const fn end(self) -> u16 {
        self.first + self.count
    }
}

/// How an instruction set packs its instructions: a bundle has one address
/// and several instruction slots, which need not end at whole bytes. A row of
/// Code starts at the byte with the first bit of its slot.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BundleLayout {
    /// Bytes of a bundle, a power of two. A bundle starts at a multiple of it.
    pub bytes: u8,
    /// In order. Each one starts in another byte, the first one in byte 0.
    pub slots: Vec<SlotBits>,
}

/// The place of a Code row in its bundle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BundleRow {
    pub address: VirtualAddress,
    /// The first slot of the instruction, from 0.
    pub slot: usize,
    /// The bits from its first slot to the end of its last one.
    pub bits: SlotBits,
    /// The instruction has the last slot of the bundle.
    pub last: bool,
}

impl BundleRow {
    /// The address of the bundle plus the number of the slot.
    #[must_use]
    pub const fn slot_address(self) -> u64 {
        self.address.get() + self.slot as u64
    }
}

impl BundleLayout {
    fn offset(&self, address: u64) -> u64 {
        address % u64::from(self.bytes.max(1))
    }

    /// The slot whose row has the byte at `address`.
    #[must_use]
    pub fn slot_at(&self, address: u64) -> usize {
        let at = self.offset(address);
        self.slots
            .iter()
            .rposition(|slot| slot.byte() as u64 <= at)
            .unwrap_or(0)
    }

    /// The first byte at or after `address` where a row can start.
    pub(crate) fn next_row(&self, address: u64) -> u64 {
        let at = self.offset(address);
        let starts = self.slots.iter().map(|slot| slot.byte() as u64);
        let next = starts.into_iter().find(|start| *start >= at);
        address.saturating_add(next.unwrap_or(u64::from(self.bytes)) - at)
    }

    /// The address that Code shows for the byte at `address`: the one of the
    /// bundle plus the number of the slot, as debuggers and ELF relocations
    /// write it.
    #[must_use]
    pub fn slot_address(&self, address: u64) -> u64 {
        address - self.offset(address) + self.slot_at(address) as u64
    }

    /// The first byte of the slot that a user names with `address`. Next to
    /// the form of [`Self::slot_address`] this takes any byte of a row.
    #[must_use]
    pub fn row_address(&self, address: u64) -> u64 {
        let at = self.offset(address);
        let named = usize::try_from(at).unwrap_or(usize::MAX);
        let slot = if named < self.slots.len() {
            named
        } else {
            self.slot_at(address)
        };
        let start = self.slots.get(slot).map_or(0, |slot| slot.byte() as u64);
        address - at + start
    }

    /// The place of the row with `length` bytes at `address`. `None` when no
    /// slot starts there, or when the row has the whole bundle.
    #[must_use]
    pub fn row(&self, address: VirtualAddress, length: usize) -> Option<BundleRow> {
        let at = self.offset(address.get()) as usize;
        let end = at + length;
        let slot = self.slots.iter().position(|slot| slot.byte() == at)?;
        let last = end >= usize::from(self.bytes);
        if length == 0 || (at == 0 && last) {
            return None;
        }
        let first = self.slots[slot].first;
        let through = self.slots.iter().rfind(|slot| slot.byte() < end)?.end();
        Some(BundleRow {
            address: VirtualAddress::new(address.get() - at as u64),
            slot,
            bits: SlotBits {
                first,
                count: through - first,
            },
            last,
        })
    }
}

impl ContributedArchitecture {
    /// One past the highest byte address, or `None` for all 64 bits.
    #[must_use]
    pub fn address_end(&self) -> Option<u64> {
        1u64.checked_shl(u32::from(self.address_bits))
            .filter(|_| self.address_bits < 64)
            .and_then(|end| end.checked_mul(u64::from(self.unit)))
    }

    /// Whether the byte address `address` fits the declared address bits.
    #[must_use]
    pub fn contains(&self, address: u64) -> bool {
        self.address_end().is_none_or(|end| address < end)
    }

    /// The index of a profile of this architecture.
    #[must_use]
    pub fn profile_index(&self, profile: ContributedName) -> Option<usize> {
        self.profiles
            .iter()
            .position(|declared| declared.name == profile)
    }

    /// The `machine=` line that claims a file with these header values.
    #[must_use]
    pub fn binding(&self, facts: &MachineFacts) -> Option<MachineBinding> {
        self.machines
            .iter()
            .find(|binding| binding.claims(facts))
            .copied()
    }

    /// Whether bit 0 of a code address is an instruction state and not a
    /// part of the address.
    #[must_use]
    pub fn has_states(&self) -> bool {
        self.even.is_some() || !self.odd.is_empty()
    }

    /// Bytes before the first instruction that a decode call receives, at
    /// most: version 2 sees one longest instruction, so that it recognizes a
    /// delay slot at the top of a window, or as many as its `context=` line
    /// says.
    #[must_use]
    pub fn context_bytes(&self) -> usize {
        match self.context {
            _ if self.version < 2 => 0,
            Some(bytes) => usize::from(bytes),
            None => usize::from(self.longest),
        }
    }

    /// The profile after `current` in the order of the `cpu=` lines; after
    /// the last one, none.
    #[must_use]
    pub fn next_profile(&self, current: Option<super::CpuProfile>) -> Option<super::CpuProfile> {
        let next = match current {
            Some(super::CpuProfile::Contributed(profile)) => self
                .profile_index(profile)
                .map_or(0, |index| index.saturating_add(1)),
            _ => 0,
        };
        self.profiles
            .get(next)
            .map(|profile| super::CpuProfile::Contributed(profile.name))
    }
}

/// What a decoder says about one instruction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContributedStatus {
    /// `ok`: a decoded instruction.
    Decoded,
    /// `undefined`: an encoding that the architecture leaves undefined or
    /// makes invalid.
    Undefined,
    /// `unknown`: bytes the decoder does not know.
    Unknown,
    /// `truncated`: an instruction that the window ends inside.
    Truncated,
    /// `data`: bytes the decoder knows are not code.
    Data,
}

impl ContributedStatus {
    pub const ALL: [Self; 5] = [
        Self::Decoded,
        Self::Undefined,
        Self::Unknown,
        Self::Truncated,
        Self::Data,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Decoded => "ok",
            Self::Undefined => "undefined",
            Self::Unknown => "unknown",
            Self::Truncated => "truncated",
            Self::Data => "data",
        }
    }
}

impl From<ContributedStatus> for super::DecodeStatus {
    fn from(status: ContributedStatus) -> Self {
        match status {
            ContributedStatus::Decoded => Self::Decoded,
            ContributedStatus::Undefined => Self::InvalidEncoding,
            ContributedStatus::Unknown => Self::Unknown,
            ContributedStatus::Truncated => Self::Truncated,
            ContributedStatus::Data => Self::Data,
        }
    }
}

/// What part of the text an operand span marks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OperandRole {
    Mnemonic,
    Register,
    Immediate,
    Address,
}

impl OperandRole {
    pub const ALL: [Self; 4] = [
        Self::Mnemonic,
        Self::Register,
        Self::Immediate,
        Self::Address,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Mnemonic => "mnemonic",
            Self::Register => "register",
            Self::Immediate => "immediate",
            Self::Address => "address",
        }
    }
}

/// A span of the instruction text, in characters, `start..end`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OperandSpan {
    pub start: usize,
    pub end: usize,
    pub role: OperandRole,
}

/// How an instruction uses a static address.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetKind {
    /// An unconditional transfer.
    Jump,
    /// A conditional transfer, including a skip.
    Branch,
    Call,
    /// A data address the instruction reads.
    Read,
    Write,
    /// The address of a pointer to code.
    Vector,
}

impl TargetKind {
    pub const ALL: [Self; 6] = [
        Self::Jump,
        Self::Branch,
        Self::Call,
        Self::Read,
        Self::Write,
        Self::Vector,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Jump => "jump",
            Self::Branch => "branch",
            Self::Call => "call",
            Self::Read => "read",
            Self::Write => "write",
            Self::Vector => "vector",
        }
    }

    /// Whether the target is code that control can reach.
    #[must_use]
    pub const fn is_code(self) -> bool {
        matches!(self, Self::Jump | Self::Branch | Self::Call)
    }
}

macro_rules! named {
    ($type:ty) => {
        impl FromStr for $type {
            type Err = ();

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                Self::ALL
                    .into_iter()
                    .find(|item| item.name() == value)
                    .ok_or(())
            }
        }
    };
}

named!(ContributedStatus);
named!(MachineFormat);
named!(OperandRole);
named!(TargetKind);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StaticTarget {
    pub kind: TargetKind,
    pub address: VirtualAddress,
    /// The state bit of a code address, which `address` does not include.
    /// Only an architecture with [`ContributedArchitecture::has_states`] sets it.
    pub odd: bool,
}

impl StaticTarget {
    /// The target that a decoder of `architecture` names with `address`.
    #[must_use]
    pub fn new(architecture: &ContributedArchitecture, kind: TargetKind, address: u64) -> Self {
        let state = kind.is_code() && architecture.has_states();
        Self {
            kind,
            address: VirtualAddress::new(if state { address & !1 } else { address }),
            odd: state && address & 1 != 0,
        }
    }
}

/// What a plugin says about the header of a file, for one of its decoders.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProfileChoice {
    /// The profile of the `machine=` line, or the decoder's default.
    Declared,
    /// An index into [`ContributedArchitecture::profiles`].
    Profile(usize),
    /// The file has no code of this decoder.
    Absent,
}

/// One instruction of a decoder's reply.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContributedInstruction {
    pub length: usize,
    pub status: ContributedStatus,
    /// The instruction, or what the bytes are when the status is `data`. For
    /// the other statuses it is an optional reason behind the host's mark.
    pub text: String,
    /// The instruction is in the delay slot of the branch in front of it.
    pub delay_slot: Option<DelaySlot>,
    pub operands: Vec<OperandSpan>,
    pub targets: Vec<StaticTarget>,
}

impl ContributedInstruction {
    /// Keep a stored branch operand visible, but only offer navigation
    /// within the verified ELF section. A relative displacement alone
    /// cannot establish the layout of two independent object sections.
    pub fn restrict_code_targets(
        &mut self,
        section: &std::ops::Range<u64>,
        offset: u64,
        address: u64,
        alignment: u8,
    ) {
        self.targets.retain(|target| {
            if !target.kind.is_code() {
                return true;
            }
            // A file offset and two unsigned addresses can differ by more
            // than i64::MAX. Keep the sum signed until the range check.
            let to = i128::from(offset) + i128::from(target.address.get()) - i128::from(address);
            to >= i128::from(section.start) && to + i128::from(alignment) <= i128::from(section.end)
        });
    }
}

/// One call of a decoder: decode up to `count` instructions from `bytes`,
/// whose first byte is at `address`.
#[derive(Clone, Copy, Debug)]
pub struct DecodeRequest<'a> {
    pub architecture: &'a ContributedArchitecture,
    /// Index into [`ContributedArchitecture::profiles`], or `None` for the
    /// decoder's default.
    pub profile: Option<usize>,
    pub address: VirtualAddress,
    /// The bytes right before `address`, at most
    /// [`ContributedArchitecture::context_bytes`]. They are not decoded.
    pub before: &'a [u8],
    pub bytes: &'a [u8],
    /// Byte order of the file or the one the user chose. Version 1 does not
    /// receive it.
    pub endian: Endian,
    pub count: usize,
    /// The state and the first record of a configured decoder.
    pub records: Option<super::RecordWindow<'a>>,
}

/// One call of an assembler: the bytes of the instruction `source` at
/// `address`.
#[derive(Clone, Copy, Debug)]
pub struct AssembleRequest<'a> {
    pub architecture: &'a ContributedArchitecture,
    /// Index into [`ContributedArchitecture::profiles`], or `None` for the
    /// decoder's default.
    pub profile: Option<usize>,
    pub address: VirtualAddress,
    /// Byte order of the file or the one the user chose.
    pub endian: Endian,
    /// One instruction in printable ASCII, 1 to 256 bytes.
    pub source: &'a str,
    /// The address that the number of [`AssemblyReply::Number`] stands for,
    /// in the second call for one instruction.
    pub destination: Option<i64>,
}

/// What an assembler answers for one instruction.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AssemblyReply {
    /// Encodings, the preferred one first. The caller checks them with
    /// [`check_candidates`].
    Candidates(Vec<Vec<u8>>),
    /// Why the text is not an instruction, which the user reads.
    Refused(String),
    /// The destination is this plain number. It means what the number means in
    /// the rows of the view, so the editor passes its address in a second call.
    Number(i64),
}

/// Maximum bytes accepted from an optional instruction description.
pub const MAX_INSTRUCTION_DESCRIPTION_BYTES: usize = 192;

pub fn valid_instruction_description(text: &str) -> bool {
    !text.trim().is_empty()
        && text.len() <= MAX_INSTRUCTION_DESCRIPTION_BYTES
        && text
            .bytes()
            .all(|byte| byte == b' ' || byte.is_ascii_graphic())
}

/// Decoders of the loaded plugins, and the assemblers of those that declare
/// one. A frontend implements this over the plugin runtime and gives it to the
/// editor with [`crate::Editor::set_decoders`]. An error of [`Self::decode`]
/// stops the plugin for the document; its bytes stay unchanged.
pub trait Decoders: Send + Sync {
    /// The architectures of the loaded plugins.
    fn architectures(&self) -> &[ContributedArchitecture];

    /// Run one call. The caller checks the result with [`check_batch`].
    fn decode(&self, request: &DecodeRequest<'_>) -> Result<Vec<ContributedInstruction>, String>;

    /// Optional explanation for one already decoded instruction. Nothing in
    /// this request needs access to a document or to the current viewport.
    fn describe(&self, _request: &DecodeRequest<'_>) -> Option<String> {
        None
    }

    /// The profile that the plugin chooses for a file that a `machine=` line
    /// of the architecture, or of the one with its `odd=` line, claims.
    fn profile(
        &self,
        architecture: &ContributedArchitecture,
        facts: &MachineFacts,
    ) -> Result<ProfileChoice, String> {
        let _ = (architecture, facts);
        Ok(ProfileChoice::Declared)
    }

    /// Whether the plugin of the architecture declares an assembler.
    fn assembles(&self, _architecture: &ContributedArchitecture) -> bool {
        false
    }

    /// Run one call of the assembler. An error is a fault of the plugin, such
    /// as a trap, a limit or a bad reply. The analysis then stops the
    /// assembler of the plugin for the document, and not its decoder.
    fn assemble(&self, request: &AssembleRequest<'_>) -> Result<AssemblyReply, String> {
        Err(format!("{} has no assembler", request.architecture.name))
    }

    /// Give the plugin the file for a decoder with a `config=` line. An error
    /// is what the user reads, and it does not stop the plugin.
    fn configure(
        &self,
        architecture: &ContributedArchitecture,
        file: &[u8],
    ) -> Result<super::DecoderSetup, String> {
        let _ = file;
        Err(format!("{} takes no file", architecture.name))
    }
}

/// The Code row instruction of a checked contributed instruction at
/// `address`. `bytes` start at the instruction. The analysis adds targets
/// after it checks them against the file's mapping.
pub(crate) fn decoded(
    bytes: &[u8],
    address: VirtualAddress,
    contributed: &ContributedInstruction,
) -> super::DecodedInstruction {
    let bytes = &bytes[..contributed.length.min(bytes.len())];
    let status = super::DecodeStatus::from(contributed.status);
    let row = if contributed.text.is_empty() || status.mark().is_some() {
        super::fallback_with_reason(bytes, address, status, &contributed.text)
    } else {
        super::DecodedInstruction {
            operand_spans: contributed.operands.clone(),
            ..super::instruction(bytes, address, contributed.text.clone(), status, None)
        }
    };
    super::DecodedInstruction {
        delay_slot: contributed.delay_slot,
        ..row
    }
}

/// Whether a character may appear in instruction text.
pub(super) fn printable(character: char) -> bool {
    crate::extensions::is_printable(character)
}

/// Check the form of an assembler's encodings against the declaration of the
/// architecture. The analysis then has the decoder read each one back.
pub fn check_candidates(
    architecture: &ContributedArchitecture,
    candidates: &[Vec<u8>],
) -> Result<(), &'static str> {
    if candidates.is_empty() {
        return Err("the reply has no candidate");
    }
    if candidates.len() > MAX_ASSEMBLY_CANDIDATES {
        return Err("the reply has more than 8 candidates");
    }
    // An edit of one instruction holds at most the longest built-in one.
    let longest = usize::from(architecture.longest).min(super::MAX_INSTRUCTION_BYTES);
    let alignment = usize::from(architecture.alignment.max(1));
    for (index, candidate) in candidates.iter().enumerate() {
        if !(1..=longest).contains(&candidate.len()) {
            return Err("a candidate is empty or longer than the declared longest instruction");
        }
        if !candidate.len().is_multiple_of(alignment) {
            return Err("a candidate is not a multiple of the alignment");
        }
        if candidates[..index].contains(candidate) {
            return Err("two candidates are equal");
        }
    }
    Ok(())
}

/// Check a decoder's reply against its request and declaration. Each rule of
/// ADR 0015 has its own message, so the user learns why a plugin stopped.
pub fn check_batch(
    request: &DecodeRequest<'_>,
    instructions: &[ContributedInstruction],
) -> Result<(), &'static str> {
    if instructions.is_empty() {
        return Err("the reply has no instruction");
    }
    if instructions.len() > request.count.min(MAX_BATCH_INSTRUCTIONS) {
        return Err("the reply has more instructions than the host asked for");
    }
    let longest = usize::from(request.architecture.longest);
    let mut consumed = 0usize;
    if request.before.is_empty() && instructions[0].delay_slot.is_some() {
        return Err("a delay slot has no instruction before it");
    }
    for instruction in instructions {
        if !(1..=longest).contains(&instruction.length) {
            return Err("an instruction length is 0 or more than the declared longest instruction");
        }
        let start = consumed;
        consumed = consumed
            .checked_add(instruction.length)
            .filter(|end| *end <= request.bytes.len())
            .ok_or("an instruction extends past the bytes the host gave")?;
        if request.records.is_some()
            && instruction.length != longest
            && (instruction.status != ContributedStatus::Truncated
                || consumed != request.bytes.len())
        {
            return Err("an instruction does not have the size of a record");
        }
        if let Some(bundle) = &request.architecture.bundle {
            let at = bundle.offset(request.address.get().wrapping_add(start as u64)) as usize;
            if at + instruction.length > usize::from(bundle.bytes) {
                return Err("an instruction extends past the end of its bundle");
            }
        }
        check_instruction(request.architecture, instruction)?;
    }
    Ok(())
}

fn check_instruction(
    architecture: &ContributedArchitecture,
    instruction: &ContributedInstruction,
) -> Result<(), &'static str> {
    let characters = instruction.text.chars().count();
    if characters > MAX_CONTRIBUTED_TEXT_CHARS || !instruction.text.chars().all(printable) {
        return Err("instruction text must be at most 80 printable characters");
    }
    if instruction.text.trim() != instruction.text {
        return Err("instruction text must not start or end with a space");
    }
    if instruction.status == ContributedStatus::Decoded && instruction.text.is_empty() {
        return Err("a decoded instruction needs text");
    }
    if instruction.delay_slot.is_some()
        && !matches!(
            instruction.status,
            ContributedStatus::Decoded | ContributedStatus::Undefined | ContributedStatus::Unknown
        )
    {
        return Err("only an ok, undefined or unknown instruction can be a delay slot");
    }
    if instruction.operands.len() > MAX_OPERAND_SPANS {
        return Err("an instruction has more than 16 operand spans");
    }
    let mut after = 0;
    for span in &instruction.operands {
        if span.start < after || span.start >= span.end || span.end > characters {
            return Err("operand spans must lie inside the text, in order, and not overlap");
        }
        after = span.end;
    }
    if instruction.targets.len() > MAX_STATIC_TARGETS {
        return Err("an instruction has more than 8 targets");
    }
    if instruction
        .targets
        .iter()
        .any(|target| !architecture.contains(target.address.get()))
    {
        return Err("a target does not fit the declared address bits");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instructions::DecodeMode;

    fn architecture() -> ContributedArchitecture {
        ContributedArchitecture {
            name: ContributedName::architecture("chip8-decoder", "chip8").unwrap(),
            title: "CHIP-8".into(),
            version: 1,
            index: 0,
            longest: 2,
            alignment: 2,
            address_bits: 12,
            profiles: Vec::new(),
            machines: Vec::new(),
            odd: Vec::new(),
            even: None,
            elf_code: None,
            bundle: None,
            context: None,
            config: None,
            unit: 1,
            pointer_unit: 1,
        }
    }

    fn instruction(length: usize, text: &str) -> ContributedInstruction {
        ContributedInstruction {
            length,
            status: ContributedStatus::Decoded,
            text: text.into(),
            delay_slot: None,
            operands: Vec::new(),
            targets: Vec::new(),
        }
    }

    fn bundles() -> BundleLayout {
        let slot = |first| SlotBits { first, count: 41 };
        BundleLayout {
            bytes: 16,
            slots: vec![slot(5), slot(46), slot(87)],
        }
    }

    #[test]
    fn an_address_of_a_bundle_names_a_slot() {
        let layout = bundles();
        // The bytes of each row, and the address that Code shows for them.
        for (at, shown) in [(0, 0), (4, 0), (5, 1), (9, 1), (10, 2), (15, 2)] {
            assert_eq!(layout.slot_address(0x1230 + at), 0x1230 + shown, "{at}");
        }
        // A slot number, or a byte of the row.
        for (typed, start) in [
            (0, 0),
            (1, 5),
            (2, 10),
            (3, 0),
            (5, 5),
            (9, 5),
            (10, 10),
            (15, 10),
        ] {
            assert_eq!(layout.row_address(0x1230 + typed), 0x1230 + start);
        }
        for (at, next) in [(0, 0), (1, 5), (5, 5), (6, 10), (11, 16)] {
            assert_eq!(layout.next_row(0x1230 + at), 0x1230 + next, "{at}");
        }
        assert_eq!(layout.next_row(u64::MAX), u64::MAX);
        assert_eq!(layout.slot_address(u64::MAX), u64::MAX - 13);
    }

    #[test]
    fn a_row_of_a_bundle_has_the_bits_of_its_slots() {
        let layout = bundles();
        let place = |at: u64, length| {
            let row = layout.row(VirtualAddress::new(0x1230 + at), length)?;
            assert_eq!(row.address.get(), 0x1230);
            assert_eq!(row.slot_address(), 0x1230 + row.slot as u64);
            Some((row.slot, row.bits.first, row.bits.count, row.last))
        };
        assert_eq!(place(0, 5), Some((0, 5, 41, false)));
        assert_eq!(place(5, 5), Some((1, 46, 41, false)));
        assert_eq!(place(10, 6), Some((2, 87, 41, true)));
        // An instruction in two slots, and a slot that the file cuts.
        assert_eq!(place(5, 11), Some((1, 46, 82, true)));
        assert_eq!(place(10, 2), Some((2, 87, 41, false)));
        // A whole bundle, no bytes, and a byte inside a row.
        assert_eq!(place(0, 16), None);
        assert_eq!(place(5, 0), None);
        assert_eq!(place(3, 2), None);
    }

    #[test]
    fn an_instruction_ends_with_its_bundle() {
        let mut architecture = architecture();
        architecture.version = 2;
        architecture.address_bits = 64;
        architecture.longest = 16;
        architecture.bundle = Some(bundles());
        let bytes = [0; 32];
        let check = |address, lengths: &[usize]| {
            let request = DecodeRequest {
                architecture: &architecture,
                profile: None,
                address: VirtualAddress::new(address),
                before: &[],
                bytes: &bytes,
                endian: Endian::Little,
                count: 8,
                records: None,
            };
            let batch: Vec<_> = lengths.iter().map(|&n| instruction(n, "nop")).collect();
            check_batch(&request, &batch)
        };
        assert_eq!(check(0x1230, &[5, 5, 6, 5, 11]), Ok(()));
        assert_eq!(check(0x1235, &[5, 6]), Ok(()));
        let crossed = Err("an instruction extends past the end of its bundle");
        assert_eq!(check(0x1230, &[5, 5, 7]), crossed);
        assert_eq!(check(0x123a, &[6, 5, 12]), crossed);
    }

    #[test]
    fn the_profile_key_cycles_through_the_declared_profiles() {
        use crate::instructions::CpuProfile;
        let mut architecture = architecture();
        assert_eq!(architecture.next_profile(None), None);
        for id in ["vip", "schip"] {
            architecture.profiles.push(ContributedProfile {
                name: architecture.name.profile(id).unwrap(),
                title: id.into(),
            });
        }
        let vip = CpuProfile::Contributed(architecture.profiles[0].name);
        let schip = CpuProfile::Contributed(architecture.profiles[1].name);
        assert_eq!(architecture.next_profile(None), Some(vip));
        assert_eq!(architecture.next_profile(Some(vip)), Some(schip));
        assert_eq!(architecture.next_profile(Some(schip)), None);
        assert_eq!(
            architecture.next_profile(Some(CpuProfile::X86Strict)),
            Some(vip)
        );
        assert!(vip.applies_to(DecodeMode::Contributed(architecture.name)));
        assert!(!vip.applies_to(DecodeMode::X86_32));
        assert!(!CpuProfile::X86Strict.applies_to(DecodeMode::Contributed(architecture.name)));
        assert_eq!("chip8-decoder.chip8.vip".parse::<CpuProfile>(), Ok(vip));
        assert_eq!(
            "chip8-decoder.chip8".parse::<DecodeMode>(),
            Ok(DecodeMode::Contributed(architecture.name))
        );
        assert!("chip8-decoder.Chip8".parse::<DecodeMode>().is_err());
    }

    #[test]
    fn names_have_two_or_three_checked_parts() {
        let name = ContributedName::parse_architecture("chip8-decoder.chip8").unwrap();
        assert_eq!(name.as_str(), "chip8-decoder.chip8");
        assert_eq!(name.plugin(), "chip8-decoder");
        assert_eq!(name.local(), "chip8");
        let profile = name.profile("cosmac-vip").unwrap();
        assert_eq!(profile.to_string(), "chip8-decoder.chip8.cosmac-vip");
        assert!(profile.is_profile_of(name));
        assert!(!profile.is_profile_of(ContributedName::parse_architecture("a.chip8x").unwrap()));
        assert_eq!(
            ContributedName::parse_profile(profile.as_str()),
            Some(profile)
        );
        for invalid in [
            "chip8",
            "chip8.",
            ".chip8",
            "Chip8.chip8",
            "chip8.sixteen-chars-xx",
            "a.b.c",
            "x86-32",
        ] {
            assert_eq!(
                ContributedName::parse_architecture(invalid),
                None,
                "{invalid}"
            );
        }
        let longest = format!("{}.{}.{}", "p".repeat(32), "d".repeat(15), "c".repeat(15));
        assert_eq!(
            ContributedName::parse_profile(&longest).unwrap().as_str(),
            longest
        );
        let json = serde_json::to_string(&name).unwrap();
        assert_eq!(json, "\"chip8-decoder.chip8\"");
        assert_eq!(
            serde_json::from_str::<ContributedName>(&json).unwrap(),
            name
        );
        assert!(serde_json::from_str::<ContributedName>("\"x86\"").is_err());
    }

    #[test]
    fn candidates_are_checked_against_the_declaration() {
        let mut architecture = architecture();
        architecture.longest = 4;
        let check = |candidates: &[&[u8]]| {
            let candidates: Vec<Vec<u8>> = candidates.iter().map(|bytes| bytes.to_vec()).collect();
            check_candidates(&architecture, &candidates)
        };
        assert_eq!(check(&[&[1, 2], &[1, 2, 3, 4]]), Ok(()));
        for (candidates, expected) in [
            (&[][..], "no candidate"),
            (&[&[1, 2][..]; 9][..], "more than 8"),
            (&[&[][..]][..], "empty or longer"),
            (&[&[0; 6][..]][..], "empty or longer"),
            (&[&[1, 2, 3][..]][..], "not a multiple of the alignment"),
            (&[&[1, 2][..], &[1, 2][..]][..], "two candidates are equal"),
        ] {
            assert!(
                check(candidates).is_err_and(|problem| problem.contains(expected)),
                "{expected}"
            );
        }
        // A declaration may allow more bytes than one edit of an instruction.
        architecture.longest = 32;
        let long = vec![vec![0; 16]];
        assert!(check_candidates(&architecture, &long).is_err());
    }

    #[test]
    fn a_batch_is_checked_against_the_request_and_the_declaration() {
        let architecture = architecture();
        let bytes = [0x12, 0x00, 0x00, 0xe0];
        let request = DecodeRequest {
            architecture: &architecture,
            profile: None,
            address: VirtualAddress::new(0x200),
            before: &[],
            bytes: &bytes,
            endian: Endian::Little,
            count: 2,
            records: None,
        };
        let good = [instruction(2, "JP 200"), instruction(2, "CLS")];
        assert_eq!(check_batch(&request, &good), Ok(()));
        let cases: [(Vec<ContributedInstruction>, &str); 9] = [
            (Vec::new(), "no instruction"),
            (
                vec![
                    instruction(1, "A"),
                    instruction(1, "B"),
                    instruction(1, "C"),
                ],
                "more instructions",
            ),
            (vec![instruction(0, "X")], "length is 0"),
            (vec![instruction(3, "X")], "length is 0"),
            (vec![instruction(2, "A"), instruction(2, "B")], ""),
            (vec![instruction(2, &"x".repeat(81))], "80 printable"),
            (vec![instruction(2, "bad\u{7}")], "80 printable"),
            (vec![instruction(2, "")], "needs text"),
            (
                vec![ContributedInstruction {
                    targets: vec![StaticTarget {
                        kind: TargetKind::Jump,
                        address: VirtualAddress::new(0x1000),
                        odd: false,
                    }],
                    ..instruction(2, "JP 1000")
                }],
                "address bits",
            ),
        ];
        for (instructions, expected) in cases {
            let result = check_batch(&request, &instructions);
            if expected.is_empty() {
                assert_eq!(result, Ok(()));
            } else {
                assert!(
                    result.is_err_and(|problem| problem.contains(expected)),
                    "{expected}"
                );
            }
        }
        let past = DecodeRequest {
            bytes: &bytes[..3],
            ..request
        };
        assert!(check_batch(&past, &good).is_err_and(|problem| problem.contains("past the bytes")));
        let spans = |operands: Vec<OperandSpan>| {
            vec![ContributedInstruction {
                operands,
                ..instruction(2, "LD V1, 2")
            }]
        };
        let span = |start, end| OperandSpan {
            start,
            end,
            role: OperandRole::Register,
        };
        assert_eq!(
            check_batch(&request, &spans(vec![span(0, 2), span(3, 5)])),
            Ok(())
        );
        for wrong in [
            vec![span(3, 9)],
            vec![span(2, 2)],
            vec![span(3, 5), span(0, 2)],
            vec![span(0, 3), span(2, 5)],
        ] {
            assert!(
                check_batch(&request, &spans(wrong))
                    .is_err_and(|problem| problem.contains("operand spans"))
            );
        }
        let too_many = ContributedInstruction {
            targets: vec![
                StaticTarget {
                    kind: TargetKind::Read,
                    address: VirtualAddress::new(0x300),
                    odd: false,
                };
                9
            ],
            ..instruction(2, "LD I, 300")
        };
        assert!(
            check_batch(&request, &[too_many]).is_err_and(|problem| problem.contains("8 targets"))
        );
    }
}
