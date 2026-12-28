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
    /// The number of a file offset that has no address.
    NoAddress(i128),
    /// Why the numbered bookmark has no address.
    Bookmark(u8, &'static str),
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
            Self::NoAddress(number) => write!(
                output,
                "File offset {number:X}h has no address. Type .{number:X} for an address."
            ),
            Self::Bookmark(slot, reason) => write!(output, "Bookmark {slot} {reason}"),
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

    /// The address behind `$` and `$1` to `$8`. `None` says that `name` is
    /// not one of them. A name after `@` is always a symbol.
    fn mark(&mut self, _name: &str) -> Option<Result<VirtualAddress, AssemblyError>> {
        None
    }

    /// The address of the destination or the literal at a plain number.
    fn target(&mut self, number: i128) -> Result<i128, AssemblyError> {
        Ok(number)
    }

    /// Convert a resolved destination to the assembler's instruction address space.
    fn branch_address(&mut self, address: i128) -> Result<i128, AssemblyError> {
        Ok(address)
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
        self.outer.symbol(name)
    }

    fn mark(&mut self, name: &str) -> Option<Result<VirtualAddress, AssemblyError>> {
        if name == "$" {
            Some(Ok(self.address))
        } else {
            self.outer.mark(name)
        }
    }

    fn target(&mut self, number: i128) -> Result<i128, AssemblyError> {
        self.outer.target(number)
    }

    fn branch_address(&mut self, address: i128) -> Result<i128, AssemblyError> {
        self.outer.branch_address(address)
    }

    fn data(&mut self, value: Value) -> Result<DataAddress, AssemblyError> {
        self.outer.data(value)
    }
}

/// What the names of a source meant when a search began, so that the search
/// does not read them again at another address in a changed document.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct KnownNames {
    symbols: BTreeMap<String, VirtualAddress>,
    marks: BTreeMap<String, VirtualAddress>,
}

impl Addresses for &KnownNames {
    fn symbol(&mut self, name: &str) -> Option<VirtualAddress> {
        self.symbols.get(name).copied()
    }

    fn mark(&mut self, name: &str) -> Option<Result<VirtualAddress, AssemblyError>> {
        self.marks.get(name).copied().map(Ok)
    }
}

/// Keeps every address that `outer` gives to a name.
struct KeepNames<'a, A> {
    names: &'a mut KnownNames,
    outer: A,
}

impl<A: Addresses> Addresses for KeepNames<'_, A> {
    fn symbol(&mut self, name: &str) -> Option<VirtualAddress> {
        let address = self.outer.symbol(name)?;
        self.names.symbols.insert(name.to_owned(), address);
        Some(address)
    }

    fn mark(&mut self, name: &str) -> Option<Result<VirtualAddress, AssemblyError>> {
        let address = self.outer.mark(name)?;
        if let Ok(address) = address {
            self.names.marks.insert(name.to_owned(), address);
        }
        Some(address)
    }
}

/// One parsed instruction retained for address-aware instruction search.
///
/// x86 operands are parsed once, including resolved symbol values. The ARM
/// architectures retain the bounded source and the values of its names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CompiledInstruction {
    mode: DecodeMode,
    source: CompiledSource,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum CompiledSource {
    X86 {
        source: syntax::Source,
        /// The address and the meaning of the source at another place, if `$`
        /// makes a difference there.
        elsewhere: Option<(VirtualAddress, syntax::Source)>,
    },
    Aarch64 {
        text: String,
        names: KnownNames,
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
    X86Branch(x86::RelativeDisplacement),
    /// A memory operand relative to RIP, and the bits of the last byte that
    /// count.
    X86Memory(x86::RelativeDisplacement, u8),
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
        resolve: impl Addresses,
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
            EncodingMatch::X86Branch(branch) => {
                branch.matches(place.address, &self.bytes, actual, u8::MAX)
            }
            EncodingMatch::X86Memory(memory, mask) => {
                memory.matches(place.address, &self.bytes, actual, *mask)
            }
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
        mut resolve: impl Addresses,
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
            let mut names = KnownNames::default();
            let outer = &mut KeepNames {
                names: &mut names,
                outer: resolve,
            };
            let word = aarch64::encode(source, address, AtInstruction { address, outer })?;
            let compiled = Self {
                mode,
                source: CompiledSource::Aarch64 {
                    text: source.to_owned(),
                    names,
                },
            };
            return Ok((compiled, vec![word.to_le_bytes().to_vec()]));
        } else if mode.is_x86() {
            let mut parse_at = |address| {
                let outer = &mut resolve;
                syntax::parse(source, AtInstruction { address, outer })
            };
            let parsed = parse_at(address)?;
            let other = another_address(address);
            let elsewhere = parse_at(other)?;
            CompiledSource::X86 {
                elsewhere: (elsewhere != parsed).then_some((other, elsewhere)),
                source: parsed,
            }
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
            CompiledSource::X86 { source, elsewhere } => {
                let mask = source.comparison_predicate_mask;
                if let Some((other, moved)) = elsewhere {
                    // A distance from `$` gives the same bytes everywhere.
                    if !x86::encode(moved, self.mode, *other, false)
                        .is_ok_and(|encodings| encodings.contains(&bytes))
                    {
                        return Err(AssemblyError::UnsupportedForm(
                            "Search takes $ only as a distance from it",
                        ));
                    }
                    mask.map_or(EncodingMatch::Exact, EncodingMatch::X86Comparison)
                } else if let Some(memory) =
                    x86::RelativeDisplacement::of_memory(source, self.mode, address, &bytes)?
                {
                    EncodingMatch::X86Memory(memory, mask.unwrap_or(u8::MAX))
                } else if let Some(mask) = mask {
                    EncodingMatch::X86Comparison(mask)
                } else {
                    x86::RelativeDisplacement::of_branch(source, self.mode, address, &bytes)?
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
            CompiledSource::X86 { source, .. } => x86::encode(source, self.mode, address, false),
            CompiledSource::Aarch64 { text, names } => {
                let outer = &mut &*names;
                aarch64::encode(text, address, AtInstruction { address, outer })
                    .map(|word| vec![word.to_le_bytes().to_vec()])
            }
            CompiledSource::Arm(pattern) => pattern.encodings_at(place),
        }
    }
}

/// A place that is some distance away from `address`, to see what an
/// instruction keeps there.
fn another_address(address: VirtualAddress) -> VirtualAddress {
    let address = address.get();
    VirtualAddress::new(address.checked_sub(0x1000).unwrap_or(address + 0x1000))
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
    let ip = u64::try_from(outer.branch_address(i128::from(address.get()))?).map_err(|_| {
        AssemblyError::OutOfRange("Instruction address is outside the address space")
    })?;
    x86::encode(&instruction, mode, VirtualAddress::new(ip), wraps)
}
