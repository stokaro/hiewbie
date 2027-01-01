//! Bounded, host-independent instruction decoding with explicit interpretation.
//!
//! A successful result means that the selected backend recognized the bytes.
//! It does not establish architectural validity, full extension coverage, or
//! execution safety. Every nonempty input makes progress, including unknown
//! encodings and truncated tails. No inspected instruction is executed.

use std::fmt::{self, Write};
use std::ops::Range;
use std::str::FromStr;

use crate::formats::{Endian, VirtualAddress};

mod arm;
mod configured;
mod contributed;
mod cpu;
pub mod spelling;
pub(crate) use arm::{
    BARRIER_OPTIONS, ThumbItState, arm32_span_fits, decode_reference_candidate,
    decode_thumb_with_it, literal_load_width, thumb_encoded_width,
};
pub(crate) use configured::Configuration;
pub use configured::{
    DecoderSetup, MAX_CONFIG_TITLE_CHARS, MAX_DECODER_CONFIG_BYTES, MAX_DECODER_STATE_BYTES,
    RecordWindow, check_setup,
};
pub(crate) use contributed::decoded as contributed_decoded;
pub use contributed::{
    AssembleRequest, AssemblyReply, BundleLayout, BundleRow, ContributedArchitecture,
    ContributedInstruction, ContributedName, ContributedProfile, ContributedStatus, DecodeRequest,
    Decoders, ElfCode, MAX_ADDRESS_BITS, MAX_ASSEMBLY_CANDIDATES, MAX_ASSEMBLY_REASON_CHARS,
    MAX_BATCH_INSTRUCTIONS, MAX_BUNDLE_SLOTS, MAX_CONTEXT_BYTES, MAX_CONTRIBUTED_INSTRUCTION_BYTES,
    MAX_CONTRIBUTED_TEXT_CHARS, MAX_DECODER_PROFILES, MAX_DECODER_PROFILES_2, MAX_DECODERS,
    MAX_LOCAL_ID_BYTES, MAX_MACHINE_BINDINGS, MAX_OPERAND_SPANS, MAX_STATIC_TARGETS,
    MIN_ADDRESS_BITS, MachineBinding, MachineFacts, MachineFormat, OperandRole, OperandSpan,
    ProfileChoice, SlotBits, StaticTarget, TargetKind, check_batch, check_candidates,
    valid_local_id,
};
pub use contributed::{MAX_INSTRUCTION_DESCRIPTION_BYTES, valid_instruction_description};
pub use cpu::{ArmCore, ArmPart, CPU_CATALOG_VERSION, CpuNote, CpuProfile};
mod x86;

pub(crate) use x86::{
    X86Branch, X86ReferenceOperands, X86Source, scan_dos_references, scan_linear_references,
    scan_ne_references, scan_netware_references, scan_pe_import_slot_references, scan_references,
    scan_resource_id_references, x86_assembly_source, x86_flat_span_fits,
};

#[cfg(test)]
mod aarch64_tests;
#[cfg(test)]
mod tests;

/// The longest instruction of the built-in decoders, an x86 one.
pub const MAX_INSTRUCTION_BYTES: usize = 15;
/// The most bytes of one Code row. A decoder of an extension may declare
/// longer instructions than the built-in ones.
pub const MAX_ROW_BYTES: usize = contributed::MAX_CONTRIBUTED_INSTRUCTION_BYTES;
pub const MAX_INSTRUCTION_TEXT_BYTES: usize = 256;

/// The instruction interpretation, independent of the host and parsed machine.
#[derive(Clone, Copy, Debug, serde::Deserialize, Eq, Hash, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DecodeMode {
    X86_16,
    X86_32,
    X86_64,
    Arm,
    Thumb,
    Aarch64,
    /// An architecture that a loaded extension declares, `<plugin>.<decoder>`.
    /// Its declaration, not this value, gives its lengths and address width.
    Contributed(ContributedName),
}

impl DecodeMode {
    pub const fn is_x86(self) -> bool {
        matches!(self, Self::X86_16 | Self::X86_32 | Self::X86_64)
    }

    pub const fn max_instruction_len(self) -> usize {
        match self {
            Self::X86_16 | Self::X86_32 | Self::X86_64 => MAX_INSTRUCTION_BYTES,
            Self::Arm | Self::Thumb | Self::Aarch64 => 4,
            Self::Contributed(_) => MAX_INSTRUCTION_BYTES,
        }
    }

    /// Smallest unit consumed when the backend cannot interpret an encoding.
    pub const fn alignment(self) -> usize {
        match self {
            Self::X86_16 | Self::X86_32 | Self::X86_64 => 1,
            Self::Thumb => 2,
            Self::Arm | Self::Aarch64 => 4,
            Self::Contributed(_) => 1,
        }
    }

    pub const fn bitness(self) -> u32 {
        match self {
            Self::X86_16 => 16,
            Self::X86_32 | Self::Arm | Self::Thumb => 32,
            Self::X86_64 | Self::Aarch64 | Self::Contributed(_) => 64,
        }
    }

    pub const fn backend(self) -> &'static str {
        match self {
            Self::X86_16 | Self::X86_32 | Self::X86_64 => "iced-x86 1.23.0",
            Self::Arm | Self::Thumb | Self::Aarch64 => "yaxpeax-arm 0.5.0",
            Self::Contributed(_) => "extension",
        }
    }
}

impl fmt::Display for DecodeMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Self::Contributed(name) = self {
            return formatter.write_str(name.as_str());
        }
        formatter.write_str(match self {
            Self::X86_16 => "x86-16",
            Self::X86_32 => "x86-32",
            Self::X86_64 => "x86-64",
            Self::Arm => "arm",
            Self::Thumb => "thumb",
            Self::Aarch64 => "aarch64",
            Self::Contributed(_) => "",
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParseDecodeModeError;

impl fmt::Display for ParseDecodeModeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(
            "expected x86-16, x86-32, x86-64, arm, thumb, aarch64, or <extension>.<decoder>",
        )
    }
}

impl std::error::Error for ParseDecodeModeError {}

impl FromStr for DecodeMode {
    type Err = ParseDecodeModeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "x86-16" | "x86_16" => Ok(Self::X86_16),
            "x86-32" | "x86_32" | "x86" => Ok(Self::X86_32),
            "x86-64" | "x86_64" | "x64" => Ok(Self::X86_64),
            "arm" => Ok(Self::Arm),
            "thumb" => Ok(Self::Thumb),
            "aarch64" | "arm64" => Ok(Self::Aarch64),
            _ => ContributedName::parse_architecture(value)
                .map(Self::Contributed)
                .ok_or(ParseDecodeModeError),
        }
    }
}

/// An AArch32 architecture version. It selects which A32 and T32 encodings
/// exist and how their operands are checked. Without one, Decode reads ARMv7
/// together with the Armv8-A additions and the instructions Armv8-A removed.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ArmRevision {
    V4T,
    V5T,
    V5TE,
    V5TEJ,
    V6,
    V6K,
    V6T2,
    V7,
    V8,
}

impl ArmRevision {
    /// Every version, oldest first.
    pub const ALL: [Self; 9] = [
        Self::V4T,
        Self::V5T,
        Self::V5TE,
        Self::V5TEJ,
        Self::V6,
        Self::V6K,
        Self::V6T2,
        Self::V7,
        Self::V8,
    ];

    /// The name that options, commands and recordings use.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::V4T => "armv4t",
            Self::V5T => "armv5t",
            Self::V5TE => "armv5te",
            Self::V5TEJ => "armv5tej",
            Self::V6 => "armv6",
            Self::V6K => "armv6k",
            Self::V6T2 => "armv6t2",
            Self::V7 => "armv7",
            Self::V8 => "armv8",
        }
    }

    /// The name in Arm's own spelling.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::V4T => "ARMv4T",
            Self::V5T => "ARMv5T",
            Self::V5TE => "ARMv5TE",
            Self::V5TEJ => "ARMv5TEJ",
            Self::V6 => "ARMv6",
            Self::V6K => "ARMv6K",
            Self::V6T2 => "ARMv6T2",
            Self::V7 => "ARMv7",
            Self::V8 => "ARMv8",
        }
    }

    /// Whether this version has the instructions that `version` added.
    /// ARMv6K and ARMv6T2 both extend ARMv6 and neither includes the other.
    #[must_use]
    pub const fn includes(self, version: Self) -> bool {
        match version {
            Self::V6K => matches!(self, Self::V6K | Self::V7 | Self::V8),
            Self::V6T2 => matches!(self, Self::V6T2 | Self::V7 | Self::V8),
            _ => self as u8 >= version as u8,
        }
    }

    /// Whether a selected version predates `version`. Decode without a
    /// selected version has every instruction.
    pub(crate) fn lacks(revision: Option<Self>, version: Self) -> bool {
        revision.is_some_and(|revision| !revision.includes(version))
    }
}

impl fmt::Display for ArmRevision {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

impl FromStr for ArmRevision {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|revision| revision.name() == value)
            .ok_or(
                "expected armv4t, armv5t, armv5te, armv5tej, armv6, armv6k, armv6t2, armv7 or armv8",
            )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecodeStatus {
    Decoded,
    /// A format record marks these file bytes as data.
    Data,
    /// Rejected or unknown to this backend; not a definitive ISA-validity claim.
    Unknown,
    /// A recognized encoding is unavailable in the selected instruction mode.
    InvalidForMode,
    /// Rejected by the selected compatibility decoder's encoding rules.
    InvalidEncoding,
    Truncated,
    Unsupported,
}

impl DecodeStatus {
    /// The short form of HIEW for bytes that are not an instruction. Both the
    /// built-in decoders and the decoders of extensions use it.
    ///
    /// `#UD` is an encoding that the architecture leaves undefined or that the
    /// selected decoder rejects. `#UNK` only says that the decoder does not
    /// know the bytes. `#TRUNC` is an instruction without all of its bytes.
    #[must_use]
    pub const fn mark(self) -> Option<&'static str> {
        match self {
            Self::Unknown => Some("#UNK"),
            // Only 64-bit x86 code has instructions of another mode.
            Self::InvalidForMode => Some("#UD(64)"),
            Self::InvalidEncoding => Some("#UD"),
            Self::Truncated => Some("#TRUNC"),
            Self::Decoded | Self::Data | Self::Unsupported => None,
        }
    }
}

/// When an instruction in the delay slot of a branch runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DelaySlot {
    /// Always, before the branch takes effect.
    Always,
    /// Only when the branch is taken, as after MIPS branch-likely
    /// instructions and SPARC branches with the annul bit.
    Conditional,
}

impl DelaySlot {
    /// The value in reports.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::Conditional => "conditional",
        }
    }

    /// The comment of the row.
    #[must_use]
    pub const fn comment(self) -> &'static str {
        match self {
            Self::Always => "delay slot",
            Self::Conditional => "delay slot (conditional)",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct InstructionProfile {
    pub mode: DecodeMode,
    pub hiew_x86: bool,
    pub cpu: Option<CpuProfile>,
    pub arm_revision: Option<ArmRevision>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BranchTarget {
    pub address: VirtualAddress,
    pub mode: DecodeMode,
}

/// The address of an instruction and the one from which the alignment of its
/// code counts. A section of an object file can start at any file offset, and
/// the linker gives it an aligned address.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CodePlace {
    pub address: VirtualAddress,
    /// The distance of the origin from a multiple of 4.
    origin: u8,
}

impl From<VirtualAddress> for CodePlace {
    fn from(address: VirtualAddress) -> Self {
        Self { address, origin: 0 }
    }
}

impl CodePlace {
    pub(crate) fn new(address: VirtualAddress, origin: u64) -> Self {
        Self {
            address,
            origin: (origin & 3) as u8,
        }
    }

    /// Another place in the same code.
    pub(crate) fn at(self, address: VirtualAddress) -> Self {
        Self { address, ..self }
    }

    /// Whether the linker puts the instruction at a multiple of `width`, which
    /// is 2 or 4.
    pub(crate) fn is_aligned(self, width: u64) -> bool {
        let distance = self.address.get().wrapping_sub(self.origin.into());
        distance.is_multiple_of(width)
    }

    /// `address` rounded down to the start of a word of the code.
    pub(crate) fn word(self, address: u32) -> u32 {
        let origin = u32::from(self.origin);
        (address.wrapping_sub(origin) & !3).wrapping_add(origin)
    }

    /// `Align(PC, 4)` of the Arm Architecture Reference Manual, the base of a
    /// literal load.
    pub(crate) fn literal_base(self, thumb: bool) -> Option<u32> {
        let address = u32::try_from(self.address.get()).ok()?;
        Some(self.word(address.wrapping_add(if thumb { 4 } else { 8 })))
    }
}

/// An encoded immediate far pointer. Interpreting its segment requires the
/// executable's loader metadata.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct X86FarBranch {
    pub segment: u16,
    pub offset: u32,
    /// Byte offset of the segment word within the complete instruction.
    pub segment_byte: usize,
}

/// An absolute, CS-relative branch pointer slot encoded in an x86-16 instruction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct X86CsBranchSlot {
    pub offset: u64,
    pub offset_width: usize,
    pub far: bool,
}

/// An address encoded by an instruction operand. A memory-indirect control
/// transfer encodes a pointer slot whose contents require a separate mapping check.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AddressOperand {
    Memory(VirtualAddress),
    Literal(VirtualAddress),
    Indirect { slot: VirtualAddress, width: usize },
}

impl AddressOperand {
    #[must_use]
    pub fn address(self) -> VirtualAddress {
        match self {
            Self::Memory(address) | Self::Literal(address) => address,
            Self::Indirect { slot, .. } => slot,
        }
    }
}

/// The displacement of a near branch that gives only 16 bits of its target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WordBranch {
    /// Of 8 bits.
    Short,
    /// Of 16 bits.
    Near,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReturnAddress {
    Stack,
    ArmLink,
    Aarch64Register(u8),
    Exception,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodedInstruction {
    pub address: VirtualAddress,
    pub length: usize,
    pub bytes: [u8; MAX_ROW_BYTES],
    pub text: String,
    pub cpu_note: Option<CpuNote>,
    pub status: DecodeStatus,
    /// Branch targets computed from the instruction and its address.
    pub direct_branch: Option<BranchTarget>,
    pub x86_far_branch: Option<X86FarBranch>,
    /// The 16-bit target of a near branch in 32-bit code. HIEW 8.63 shows it
    /// with eight digits and does not follow it, so a Code row has no
    /// `direct_branch` for it.
    pub(crate) x86_branch16: Option<u16>,
    /// A near branch in 16-bit code that keeps the low 16 bits of its target.
    pub(crate) x86_word_branch: Option<WordBranch>,
    pub(crate) indirect_branch: bool,
    pub(crate) return_address: Option<ReturnAddress>,
    /// Control transfer without a necessarily resolved destination.
    pub(crate) ends_preview_block: bool,
    pub(crate) branch_unavailable: Option<&'static str>,
    pub(crate) x86_cs_branch_slot: Option<X86CsBranchSlot>,
    pub(crate) x86_trailing_rel32: bool,
    pub address_operand: Option<AddressOperand>,
    /// Width in file bytes of the encoded x86 memory displacement, if any.
    pub x86_displacement_bytes: usize,
    /// Width in file bytes of the first encoded x86 immediate, if any.
    pub x86_immediate_bytes: usize,
    /// An x86 immediate that is as wide as an address of the mode. It does not
    /// claim that the image maps the value.
    pub x86_address_immediate: Option<VirtualAddress>,
    /// An x86 displacement next to a register that is as wide as a flat
    /// address. The row does not read this address itself.
    pub x86_address_displacement: Option<VirtualAddress>,
    /// The memory operand counts from the next instruction.
    pub x86_rip_relative: bool,
    /// The instruction is in the delay slot of the branch in front of it.
    /// Only a decoder of an extension reports this.
    pub delay_slot: Option<DelaySlot>,
    /// The parts of the text in order. Only a decoder of an extension
    /// reports them.
    pub operand_spans: Vec<OperandSpan>,
}

impl DecodedInstruction {
    /// Drop the operands whose values are no flat addresses in this mapping.
    pub(crate) fn clear_flat_addresses(&mut self) {
        self.address_operand = None;
        self.x86_address_immediate = None;
        self.x86_address_displacement = None;
    }

    /// In x86 Decode, adjacent NOP or INT3 padding shares a single row.
    /// The caller supplies only the bytes available in this mapping and scope.
    pub(crate) fn group_x86_padding(&mut self, data: &[u8]) {
        let Some(&pad @ (0x90 | 0xcc)) = data.first() else {
            return;
        };
        self.length = data
            .iter()
            .take(MAX_INSTRUCTION_BYTES)
            .take_while(|&&byte| byte == pad)
            .count();
        self.bytes[..self.length].fill(pad);
    }

    /// Plain text for reports and unstyled rows. Assembly uses `text` alone.
    #[must_use]
    pub fn display_text(&self) -> std::borrow::Cow<'_, str> {
        let comment = match (self.cpu_note, self.delay_slot) {
            (Some(note), _) => note.comment,
            (None, Some(slot)) => slot.comment(),
            (None, None) => return self.text.as_str().into(),
        };
        format!("{} ; {comment}", self.text).into()
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length.min(MAX_ROW_BYTES)]
    }

    /// Where the text of a branch has its target, in bytes. The target is the
    /// last operand of every branch.
    pub(crate) fn branch_text(&self, target: VirtualAddress) -> Option<Range<usize>> {
        let text = self.text.as_str();
        if self.operand_spans.is_empty() {
            return text.rmatch_indices("0x").find_map(|(start, _)| {
                let digits = &text[start + 2..];
                let length = digits
                    .find(|next: char| !next.is_ascii_hexdigit())
                    .unwrap_or(digits.len());
                let number = u64::from_str_radix(&digits[..length], 16).ok()?;
                (number == target.get()).then_some(start..start + 2 + length)
            });
        }
        let byte = |index| {
            let at = text.char_indices().nth(index);
            at.map_or(text.len(), |at| at.0)
        };
        self.operand_spans
            .iter()
            .rev()
            .filter(|span| span.role == OperandRole::Address)
            .map(|span| byte(span.start)..byte(span.end))
            .find(|at| {
                let written = text
                    .get(at.clone())
                    .and_then(crate::analysis::written_address);
                written == Some(target.get())
            })
    }
}

/// A short static reading of instructions with reviewed semantics.
pub(crate) fn describe(instruction: &DecodedInstruction, mode: DecodeMode) -> Option<String> {
    if instruction.status != DecodeStatus::Decoded {
        return None;
    }
    if mode.is_x86() {
        return x86::describe(instruction, mode);
    }
    let mnemonic = instruction.text.split_whitespace().next()?;
    let text = match (mode, mnemonic) {
        (DecodeMode::Aarch64, "bl" | "blr") => {
            "Writes the return address to X30 and calls the destination."
        }
        (DecodeMode::Aarch64, "b" | "br") => "Branches to the destination.",
        (DecodeMode::Aarch64, "cbz") => "Branches if the tested register is zero.",
        (DecodeMode::Aarch64, "cbnz") => "Branches if the tested register is nonzero.",
        (DecodeMode::Aarch64, "tbz") => "Branches if the selected register bit is zero.",
        (DecodeMode::Aarch64, "tbnz") => "Branches if the selected register bit is one.",
        (DecodeMode::Aarch64, mnemonic) if mnemonic.starts_with("b.") => {
            "Branches if the condition flags match."
        }
        (DecodeMode::Arm | DecodeMode::Thumb, "bl" | "blx") => {
            "Writes the return address to LR and calls the destination."
        }
        (DecodeMode::Arm | DecodeMode::Thumb, "b" | "bx") => "Branches to the destination.",
        (DecodeMode::Arm | DecodeMode::Thumb | DecodeMode::Aarch64, "nop") => {
            "Performs no operation."
        }
        _ => return None,
    };
    Some(text.to_owned())
}

/// Decode at most one instruction. Empty input returns `None`.
///
/// The byte order describes instruction storage. A32 and Thumb support both
/// orders. x86 and AArch64 instruction bytes are little-endian. Input beyond
/// the architecture's maximum instruction length is not passed to a backend.
pub fn decode_one(
    bytes: &[u8],
    address: VirtualAddress,
    mode: DecodeMode,
    endian: Endian,
) -> Option<DecodedInstruction> {
    decode_in_profile(
        bytes,
        address,
        InstructionProfile {
            mode,
            hiew_x86: false,
            cpu: None,
            arm_revision: None,
        },
        endian,
    )
}

pub(crate) fn decode_in_profile(
    bytes: &[u8],
    place: impl Into<CodePlace>,
    profile: InstructionProfile,
    endian: Endian,
) -> Option<DecodedInstruction> {
    if bytes.is_empty() {
        return None;
    }
    let place = place.into();
    let address = place.address;
    let mode = profile.mode;
    let bytes = &bytes[..bytes.len().min(mode.max_instruction_len())];
    Some(match (mode, endian) {
        (DecodeMode::Arm | DecodeMode::Thumb, _) => arm::decode_arm(
            bytes,
            place,
            mode,
            endian,
            profile.arm_revision,
            profile.cpu,
        ),
        (DecodeMode::X86_16 | DecodeMode::X86_32 | DecodeMode::X86_64, Endian::Little) => {
            x86::decode(bytes, address, profile)
        }
        (DecodeMode::Aarch64, Endian::Little) => arm::decode_aarch64(bytes, address, profile.cpu),
        // Only the Code view calls an extension's decoder, through its batch
        // interface. Other users see the byte.
        (DecodeMode::Contributed(_), _) => fallback_with_reason(
            &bytes[..1],
            address,
            DecodeStatus::Unsupported,
            "decoded by an extension in Code view",
        ),
        (_, Endian::Big) => fallback(bytes, address, mode, DecodeStatus::Unsupported),
    })
}

fn instruction(
    bytes: &[u8],
    address: VirtualAddress,
    text: String,
    status: DecodeStatus,
    direct_branch: Option<BranchTarget>,
) -> DecodedInstruction {
    let length = bytes.len().min(MAX_ROW_BYTES);
    let mut backing = [0; MAX_ROW_BYTES];
    backing[..length].copy_from_slice(&bytes[..length]);
    DecodedInstruction {
        address,
        length,
        bytes: backing,
        text,
        cpu_note: None,
        status,
        direct_branch,
        x86_far_branch: None,
        x86_branch16: None,
        x86_word_branch: None,
        indirect_branch: false,
        return_address: None,
        ends_preview_block: false,
        branch_unavailable: None,
        x86_cs_branch_slot: None,
        x86_trailing_rel32: false,
        address_operand: None,
        x86_displacement_bytes: 0,
        x86_immediate_bytes: 0,
        x86_address_immediate: None,
        x86_address_displacement: None,
        x86_rip_relative: false,
        delay_slot: None,
        operand_spans: Vec::new(),
    }
}

pub(crate) fn mapped_data(
    bytes: &[u8],
    address: VirtualAddress,
    reason: &str,
) -> DecodedInstruction {
    fallback_with_reason(bytes, address, DecodeStatus::Data, reason)
}

pub(crate) fn structured_data(
    bytes: &[u8],
    address: VirtualAddress,
    description: &str,
) -> DecodedInstruction {
    let mut text = TextBuffer::new();
    text.append(description);
    instruction(bytes, address, text.finish(), DecodeStatus::Data, None)
}

fn fallback(
    bytes: &[u8],
    address: VirtualAddress,
    mode: DecodeMode,
    status: DecodeStatus,
) -> DecodedInstruction {
    fallback_span(&bytes[..bytes.len().min(mode.alignment())], address, status)
}

fn fallback_span(
    bytes: &[u8],
    address: VirtualAddress,
    status: DecodeStatus,
) -> DecodedInstruction {
    let reason = match status {
        DecodeStatus::Data => "ELF $d mapping",
        DecodeStatus::Unsupported => "unsupported instruction endianness",
        _ => "",
    };
    fallback_with_reason(bytes, address, status, reason)
}

/// A row that is not an instruction: its mark, or its bytes when the status has
/// none, and the reason as a comment.
fn fallback_with_reason(
    bytes: &[u8],
    address: VirtualAddress,
    status: DecodeStatus,
    reason: &str,
) -> DecodedInstruction {
    let mut text = TextBuffer::new();
    match status.mark() {
        Some(mark) => text.append(mark),
        None => text.append_bytes(bytes),
    }
    if !reason.is_empty() {
        text.append(" ; ");
        text.append(reason);
    }
    instruction(bytes, address, text.finish(), status, None)
}

/// Formatter output is bounded independently of instruction-byte storage.
struct TextBuffer {
    text: String,
    clipped: bool,
}

impl TextBuffer {
    /// The bytes as a `db` directive.
    fn append_bytes(&mut self, bytes: &[u8]) {
        self.append("db ");
        for (index, byte) in bytes.iter().enumerate() {
            if index != 0 {
                self.append(", ");
            }
            let _ = write!(self, "0x{byte:02x}");
        }
    }

    fn new() -> Self {
        Self {
            text: String::with_capacity(MAX_INSTRUCTION_TEXT_BYTES),
            clipped: false,
        }
    }

    fn append(&mut self, text: &str) {
        let available = MAX_INSTRUCTION_TEXT_BYTES - self.text.len();
        let mut length = available.min(text.len());
        while !text.is_char_boundary(length) {
            length -= 1;
        }
        self.text.push_str(&text[..length]);
        self.clipped |= length < text.len();
    }

    fn finish(mut self) -> String {
        if self.clipped {
            while self.text.len() > MAX_INSTRUCTION_TEXT_BYTES - 3 {
                self.text.pop();
            }
            self.text.push_str("...");
        }
        self.text
    }
}

impl fmt::Write for TextBuffer {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.append(text);
        Ok(())
    }
}
