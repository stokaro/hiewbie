//! Pure textual assembly for an explicitly selected inspected address and mode.

use std::collections::BTreeMap;
use std::fmt;

use crate::formats::{Endian, VirtualAddress};
use crate::instructions::{ArmRevision, CodePlace, DecodeMode};

mod aarch64;
mod arm;
mod branch;
mod syntax;
mod x86;

pub(crate) use arm::{ArmSite, has_nop as arm_has_nop, source_text as arm_source_text};
pub(crate) use branch::BranchField;
pub(crate) use x86::X86BranchTemplate;

#[cfg(test)]
mod aarch64_tests;
#[cfg(test)]
mod tests;

/// Maximum source bytes for a single ASCII assembly instruction.
pub const MAX_SOURCE_BYTES: usize = 256;
pub(crate) const UNSUPPORTED_PROFILE_REASON: &str =
    "No assembler for this architecture and byte order";

/// A textual instruction could not be assembled.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AssemblyError {
    UnsupportedProfile,
    SourceLimit,
    Syntax(&'static str),
    UnknownMnemonic(String),
    UnresolvedSymbol(String),
    AmbiguousMemorySize,
    UnsupportedForm(&'static str),
    OutOfRange(&'static str),
    /// The selected ARM version does not have the instruction yet.
    RequiresArm(ArmRevision),
    /// The selected ARM version no longer has the instruction.
    RemovedFromArm(ArmRevision),
    /// Why the assembler of a plugin gave no encoding, shown as it is.
    Refused(String),
}

impl fmt::Display for AssemblyError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedProfile => output.write_str(UNSUPPORTED_PROFILE_REASON),
            Self::SourceLimit => write!(output, "Assembly input exceeds {MAX_SOURCE_BYTES} bytes"),
            Self::Syntax(reason) | Self::UnsupportedForm(reason) | Self::OutOfRange(reason) => {
                output.write_str(reason)
            }
            Self::Refused(reason) => output.write_str(reason),
            Self::UnknownMnemonic(name) => write!(output, "Illegal instruction: {name}"),
            Self::UnresolvedSymbol(name) => {
                write!(output, "Unresolved or ambiguous symbol: {name}")
            }
            Self::RequiresArm(version) => write!(output, "Requires {}", version.title()),
            Self::RemovedFromArm(version) => write!(output, "Not in {}", version.title()),
            Self::AmbiguousMemorySize => output.write_str("Specify the memory operand size"),
        }
    }
}

impl std::error::Error for AssemblyError {}

/// A number of the source.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Value {
    pub number: i128,
    /// It has no name and no mark of a virtual address.
    pub plain: bool,
}

/// The address of a memory operand without registers.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DataAddress {
    pub absolute: i128,
    /// The address for the RIP form, which then comes before the absolute one.
    pub relative: Option<i128>,
}

/// What the names and the numbers of a source mean as addresses. A closure
/// that finds names takes every number as it is.
pub(crate) trait Addresses {
    /// The address of a case-sensitive name.
    fn symbol(&mut self, name: &str) -> Option<VirtualAddress>;

    /// The address of the destination or the literal at a plain number.
    fn target(&mut self, number: i128) -> Result<i128, AssemblyError> {
        Ok(number)
    }

    fn data(&mut self, value: Value) -> Result<DataAddress, AssemblyError> {
        Ok(DataAddress {
            absolute: value.number,
            relative: None,
        })
    }

    /// Whether a 16-bit displacement reaches every place in the 64 KiB that the
    /// instruction is in, because it wraps there.
    fn wraps_words(&self) -> bool {
        false
    }
}

impl<F: FnMut(&str) -> Option<VirtualAddress>> Addresses for F {
    fn symbol(&mut self, name: &str) -> Option<VirtualAddress> {
        self(name)
    }
}

/// `$` is the address of the instruction. The rest comes from `outer`.
struct AtInstruction<'a, A> {
    address: VirtualAddress,
    outer: &'a mut A,
}

impl<A: Addresses> Addresses for AtInstruction<'_, A> {
    fn symbol(&mut self, name: &str) -> Option<VirtualAddress> {
        if name == "$" {
            Some(self.address)
        } else {
            self.outer.symbol(name)
        }
    }

    fn target(&mut self, number: i128) -> Result<i128, AssemblyError> {
        self.outer.target(number)
    }

    fn data(&mut self, value: Value) -> Result<DataAddress, AssemblyError> {
        self.outer.data(value)
    }
}

/// One parsed instruction retained for address-aware instruction search.
///
/// x86 operands are parsed once, including resolved symbol values. The ARM
/// architectures retain the bounded source and the exact symbol values consulted during
/// validation, so later candidate addresses cannot resolve against different
/// document state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CompiledInstruction {
    mode: DecodeMode,
    source: CompiledSource,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum CompiledSource {
    X86(syntax::Source),
    Aarch64 {
        text: String,
        symbols: BTreeMap<String, VirtualAddress>,
    },
    Arm(arm::Pattern),
}

#[derive(Clone, Debug)]
pub(crate) struct SelectedInstructionEncoding {
    bytes: Vec<u8>,
    matching: EncodingMatch,
}

#[derive(Clone, Debug)]
enum EncodingMatch {
    Exact,
    X86Branch(x86::BranchDisplacement),
    X86Comparison(u8),
    Relative(CompiledInstruction),
}

impl SelectedInstructionEncoding {
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(crate) fn branch_template(&self, mode: DecodeMode) -> Option<X86BranchTemplate> {
        match &self.matching {
            EncodingMatch::X86Branch(branch) => Some(branch.template(mode, &self.bytes)),
            _ => None,
        }
    }

    pub(crate) fn append_branch_preview(
        &self,
        address: VirtualAddress,
        output: &mut Vec<Option<u8>>,
    ) {
        if let EncodingMatch::X86Branch(branch) = &self.matching {
            branch.append_preview(address, &self.bytes, output);
        }
    }

    pub(crate) fn bind_x86_branch(
        source: &str,
        mode: DecodeMode,
        endian: Endian,
        template: &X86BranchTemplate,
        resolve: impl FnMut(&str) -> Option<VirtualAddress>,
    ) -> Result<Self, AssemblyError> {
        if endian != Endian::Little {
            return Err(AssemblyError::UnsupportedProfile);
        }
        let source = syntax::parse(source, resolve)?;
        let (bytes, branch) = template.bind(&source, mode)?;
        Ok(Self {
            bytes,
            matching: EncodingMatch::X86Branch(branch),
        })
    }

    pub(crate) fn matches(&self, place: CodePlace, actual: &[u8]) -> bool {
        match &self.matching {
            EncodingMatch::Exact => actual == self.bytes,
            EncodingMatch::X86Branch(branch) => branch.matches(place.address, &self.bytes, actual),
            EncodingMatch::X86Comparison(mask) => self
                .bytes
                .split_last()
                .zip(actual.split_last())
                .is_some_and(|((expected, expected_opcode), (actual, actual_opcode))| {
                    expected_opcode == actual_opcode && expected & mask == actual & mask
                }),
            EncodingMatch::Relative(instruction) => instruction
                .encodings_at(place)
                .is_ok_and(|encodings| encodings.iter().any(|expected| actual == expected)),
        }
    }
}

impl CompiledInstruction {
    pub(crate) fn new(
        source: &str,
        mode: DecodeMode,
        endian: Endian,
        revision: Option<ArmRevision>,
        place: impl Into<CodePlace>,
        mut resolve: impl FnMut(&str) -> Option<VirtualAddress>,
    ) -> Result<(Self, Vec<Vec<u8>>), AssemblyError> {
        let place = place.into();
        let address = place.address;
        if source.len() > MAX_SOURCE_BYTES {
            return Err(AssemblyError::SourceLimit);
        }
        if matches!(mode, DecodeMode::Arm | DecodeMode::Thumb) {
            let site = ArmSite {
                thumb: mode == DecodeMode::Thumb,
                endian,
                place,
                revision,
                it: None,
            };
            let (pattern, encodings) = arm::Pattern::new(source, site, resolve)?;
            let source = CompiledSource::Arm(pattern);
            return Ok((Self { mode, source }, encodings));
        }
        if endian != Endian::Little {
            return Err(AssemblyError::UnsupportedProfile);
        }
        let compiled = if mode == DecodeMode::Aarch64 {
            let mut symbols = BTreeMap::new();
            let mut tracked = |name: &str| {
                let address = resolve(name);
                if let Some(address) = address {
                    symbols.insert(name.to_owned(), address);
                }
                address
            };
            let word = aarch64::encode(source, address, &mut tracked)?;
            let compiled = Self {
                mode,
                source: CompiledSource::Aarch64 {
                    text: source.to_owned(),
                    symbols,
                },
            };
            return Ok((compiled, vec![word.to_le_bytes().to_vec()]));
        } else if mode.is_x86() {
            CompiledSource::X86(syntax::parse(source, resolve)?)
        } else {
            return Err(AssemblyError::UnsupportedProfile);
        };
        let compiled = Self {
            mode,
            source: compiled,
        };
        let encodings = compiled.encodings_at(place)?;
        Ok((compiled, encodings))
    }

    pub(crate) fn select_encoding(
        self,
        place: impl Into<CodePlace>,
        bytes: Vec<u8>,
    ) -> Result<SelectedInstructionEncoding, AssemblyError> {
        let place = place.into();
        let address = place.address;
        let binding = match &self.source {
            CompiledSource::X86(source) => {
                if let Some(mask) = source.comparison_predicate_mask {
                    EncodingMatch::X86Comparison(mask)
                } else {
                    x86::BranchDisplacement::from_encoding(source, self.mode, address, &bytes)?
                        .map_or(EncodingMatch::Exact, EncodingMatch::X86Branch)
                }
            }
            CompiledSource::Aarch64 { .. } | CompiledSource::Arm(_) => {
                let probe = address.get().checked_add(0x1000).map(VirtualAddress::new);
                if probe.is_none_or(|probe| {
                    self.encodings_at(place.at(probe))
                        .ok()
                        .is_none_or(|encodings| !encodings.contains(&bytes))
                }) {
                    EncodingMatch::Relative(self)
                } else {
                    EncodingMatch::Exact
                }
            }
        };
        Ok(SelectedInstructionEncoding {
            bytes,
            matching: binding,
        })
    }

    fn encodings_at(&self, place: CodePlace) -> Result<Vec<Vec<u8>>, AssemblyError> {
        let address = place.address;
        match &self.source {
            CompiledSource::X86(source) => x86::encode(source, self.mode, address, false),
            CompiledSource::Aarch64 { text, symbols } => {
                aarch64::encode(text, address, |name: &str| symbols.get(name).copied())
                    .map(|word| vec![word.to_le_bytes().to_vec()])
            }
            CompiledSource::Arm(pattern) => pattern.encodings_at(place),
        }
    }
}

/// Assemble one instruction at the inspected address. The resolver maps
/// case-sensitive symbol names to absolute virtual addresses.
pub fn assemble(
    source: &str,
    mode: DecodeMode,
    endian: Endian,
    address: VirtualAddress,
    mut resolve: impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<Vec<Vec<u8>>, AssemblyError> {
    check_alignment(mode, address, 0)?;
    assemble_with(source, mode, endian, address, &mut resolve)
}

/// Check that an instruction can start at `address`. The alignment counts from
/// `origin`: a section of an object file has only a file offset, and the linker
/// moves it to an aligned address.
pub(crate) fn check_alignment(
    mode: DecodeMode,
    address: VirtualAddress,
    origin: u64,
) -> Result<(), AssemblyError> {
    let unit = mode.alignment() as u64;
    if address.get().wrapping_sub(origin).is_multiple_of(unit) {
        return Ok(());
    }
    Err(AssemblyError::OutOfRange(match mode {
        DecodeMode::Arm => "ARM instruction addresses must be four-byte aligned",
        DecodeMode::Thumb => "Thumb instruction addresses must be two-byte aligned",
        _ => "AArch64 instruction addresses must be four-byte aligned",
    }))
}

/// Assemble with the meaning that `addresses` gives to numbers.
pub(crate) fn assemble_with(
    source: &str,
    mode: DecodeMode,
    endian: Endian,
    address: VirtualAddress,
    addresses: &mut impl Addresses,
) -> Result<Vec<Vec<u8>>, AssemblyError> {
    if matches!(mode, DecodeMode::Arm | DecodeMode::Thumb) {
        let site = ArmSite {
            thumb: mode == DecodeMode::Thumb,
            endian,
            place: address.into(),
            revision: None,
            it: None,
        };
        return assemble_arm(source, site, addresses);
    }
    if endian != Endian::Little {
        return Err(AssemblyError::UnsupportedProfile);
    }
    if mode == DecodeMode::Aarch64 {
        if source.len() > MAX_SOURCE_BYTES {
            return Err(AssemblyError::SourceLimit);
        }
        let outer = addresses;
        return aarch64::encode(source, address, AtInstruction { address, outer })
            .map(|word| vec![word.to_le_bytes().to_vec()]);
    }
    assemble_x86_with(source, mode, endian, address, addresses)
}

/// Whether text can be assembled for the architecture in this byte order.
#[must_use]
pub const fn supports(mode: DecodeMode, endian: Endian) -> bool {
    match mode {
        DecodeMode::Arm | DecodeMode::Thumb => true,
        DecodeMode::Contributed(_) => false,
        _ => matches!(endian, Endian::Little),
    }
}

/// The instruction that fills unused bytes, in storage order.
pub(crate) fn no_operation(
    mode: DecodeMode,
    endian: Endian,
    revision: Option<ArmRevision>,
) -> Option<Vec<u8>> {
    let mut bytes = match mode {
        DecodeMode::Arm | DecodeMode::Thumb => {
            arm::no_operation(mode == DecodeMode::Thumb, revision).to_vec()
        }
        DecodeMode::Aarch64 => vec![0x1f, 0x20, 0x03, 0xd5],
        mode if mode.is_x86() => vec![0x90],
        _ => return None,
    };
    if endian == Endian::Big {
        bytes.reverse();
    }
    Some(bytes)
}

/// Assemble one A32 or Thumb instruction for a processor version and an IT
/// slot. The encodings are ordered by length.
pub(crate) fn assemble_arm(
    source: &str,
    site: ArmSite,
    outer: &mut impl Addresses,
) -> Result<Vec<Vec<u8>>, AssemblyError> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(AssemblyError::SourceLimit);
    }
    let address = site.place.address;
    arm::encode(source, site, AtInstruction { address, outer })
}

/// Assemble one textual x86 instruction and return distinct byte encodings.
/// Alternatives are ordered by length and then by their bytes.
/// JMP uses a near branch and JMPS selects its short form.
/// The resolver maps case-sensitive names to inspected virtual addresses.
pub fn assemble_x86(
    source: &str,
    mode: DecodeMode,
    endian: Endian,
    address: VirtualAddress,
    mut resolve: impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<Vec<Vec<u8>>, AssemblyError> {
    assemble_x86_with(source, mode, endian, address, &mut resolve)
}

fn assemble_x86_with(
    source: &str,
    mode: DecodeMode,
    endian: Endian,
    address: VirtualAddress,
    outer: &mut impl Addresses,
) -> Result<Vec<Vec<u8>>, AssemblyError> {
    if !mode.is_x86() || endian != Endian::Little {
        return Err(AssemblyError::UnsupportedProfile);
    }
    if source.len() > MAX_SOURCE_BYTES {
        return Err(AssemblyError::SourceLimit);
    }
    let wraps = mode == DecodeMode::X86_16 && outer.wraps_words();
    let instruction = syntax::parse(source, AtInstruction { address, outer })?;
    x86::encode(&instruction, mode, address, wraps)
}
