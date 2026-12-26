//! A32 and Thumb text assembly from tables of encodings.
//!
//! A [`Form`] gives the operands and the bits of one encoding the way the Arm
//! manuals print them. The encoder tries every form of a mnemonic and returns
//! those that the operands fit. The decoder then checks each result, so a
//! selected architecture version limits the input as it limits Decode.

use std::collections::BTreeMap;

use super::syntax::{expression, target};
use super::{Addresses, AssemblyError};
use crate::formats::{Endian, VirtualAddress};
use crate::instructions::{
    ArmRevision, CodePlace, DecodeMode, DecodeStatus, InstructionProfile, ThumbItState,
    decode_in_profile, decode_thumb_with_it,
};

mod a32;
mod operand;
mod shared;
#[cfg(test)]
mod tests;
mod thumb;

use operand::Fields;

/// Condition names by their encoding, with the two older spellings.
const CONDITIONS: [&str; 15] = [
    "eq", "ne", "hs", "lo", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le", "al",
];

/// One encoding of one or more mnemonics.
///
/// `bits` lists the instruction from its most significant bit. A letter is a
/// field, and all bits with the same letter form one number. These fields have
/// a fixed meaning:
///
/// - `c` is the condition and `s` the optional flag-setting suffix.
/// - `o` is the position of the mnemonic in `names`, and `t` the position of
///   the data type in `types`. A `-` skips a position.
/// - `u` is the sign of an offset and `q` the size of the vector registers.
///
/// [`operand`] describes the operands.
#[derive(Debug, Eq, PartialEq)]
struct Form {
    names: &'static str,
    types: &'static str,
    operands: &'static str,
    bits: &'static str,
}

const fn form(names: &'static str, operands: &'static str, bits: &'static str) -> Form {
    typed(names, "", operands, bits)
}

const fn typed(
    names: &'static str,
    types: &'static str,
    operands: &'static str,
    bits: &'static str,
) -> Form {
    Form {
        names,
        types,
        operands,
        bits,
    }
}

/// Where and for which processor the source is assembled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ArmSite {
    pub(crate) thumb: bool,
    pub(crate) endian: Endian,
    pub(crate) place: CodePlace,
    pub(crate) revision: Option<ArmRevision>,
    /// The IT state before a Thumb instruction, if it is known.
    pub(crate) it: Option<ThumbItState>,
}

impl ArmSite {
    fn mode(self) -> DecodeMode {
        if self.thumb {
            DecodeMode::Thumb
        } else {
            DecodeMode::Arm
        }
    }

    /// The condition of the IT slot at the site.
    fn slot(self) -> Option<u32> {
        self.it.and_then(ThumbItState::slot).map(u32::from)
    }

    /// The value that PC reads as.
    fn pc(self) -> i128 {
        i128::from(self.place.address.get()) + if self.thumb { 4 } else { 8 }
    }

    /// The base of a literal load, which is a word of the code.
    fn literal_base(self) -> i128 {
        self.place
            .literal_base(self.thumb)
            .map_or_else(|| self.pc(), i128::from)
    }
}

/// The parts of a mnemonic that a form does not list by name.
#[derive(Clone, Copy, Debug, Default)]
struct Suffixes {
    condition: Option<u32>,
    flags: bool,
    /// `.w` or `.n`.
    width: Option<usize>,
}

/// Assemble one line. The encodings are in the storage order of the site, the
/// shortest first.
pub(super) fn encode(
    source: &str,
    site: ArmSite,
    resolve: impl Addresses,
) -> Result<Vec<Vec<u8>>, AssemblyError> {
    encode_forms(source, site, resolve, forms(site.thumb)).map(|(encodings, _)| encodings)
}

/// A form and whether it is a word of both instruction sets.
type TableForm = (&'static Form, bool);

fn forms(thumb: bool) -> impl Iterator<Item = TableForm> {
    let tables: [&[Form]; 3] = if thumb {
        [thumb::NARROW, thumb::WIDE, shared::FORMS]
    } else {
        [a32::FORMS, &[], shared::FORMS]
    };
    tables
        .into_iter()
        .enumerate()
        .flat_map(|(index, table)| table.iter().map(move |form| (form, index == 2)))
}

/// A source that a search encodes again at each address.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Pattern {
    source: String,
    site: ArmSite,
    symbols: BTreeMap<String, VirtualAddress>,
    /// The forms with the mnemonic of the source.
    forms: Vec<TableForm>,
}

impl Pattern {
    /// Assemble at the site and keep the symbol values for other addresses.
    pub(super) fn new(
        source: &str,
        site: ArmSite,
        mut resolve: impl Addresses,
    ) -> Result<(Self, Vec<Vec<u8>>), AssemblyError> {
        let mut symbols = BTreeMap::new();
        let resolve = |name: &str| {
            if name == "$" {
                return Some(site.place.address);
            }
            let address = resolve.symbol(name)?;
            symbols.insert(name.to_owned(), address);
            Some(address)
        };
        let (encodings, forms) = encode_forms(source, site, resolve, forms(site.thumb))?;
        let pattern = Self {
            source: source.to_owned(),
            site,
            symbols,
            forms,
        };
        Ok((pattern, encodings))
    }

    pub(super) fn encodings_at(&self, place: CodePlace) -> Result<Vec<Vec<u8>>, AssemblyError> {
        let site = ArmSite { place, ..self.site };
        let address = place.address;
        let resolve = |name: &str| {
            if name == "$" {
                Some(address)
            } else {
                self.symbols.get(name).copied()
            }
        };
        encode_forms(&self.source, site, resolve, self.forms.iter().copied())
            .map(|(encodings, _)| encodings)
    }
}

/// Assemble with the given forms and return those that have the mnemonic.
fn encode_forms(
    source: &str,
    site: ArmSite,
    mut resolve: impl Addresses,
    forms: impl Iterator<Item = TableForm>,
) -> Result<(Vec<Vec<u8>>, Vec<TableForm>), AssemblyError> {
    if site.place.address.get() > u32::MAX.into() {
        return Err(AssemblyError::OutOfRange(
            "ARM instruction addresses have 32 bits",
        ));
    }
    if !source.is_ascii() {
        return Err(AssemblyError::Syntax("Expected one ASCII ARM instruction"));
    }
    let source = source.split(';').next().unwrap_or_default().trim();
    let (mnemonic, operands) = source
        .split_once(char::is_whitespace)
        .unwrap_or((source, ""));
    if !mnemonic.starts_with(|first: char| first.is_ascii_alphabetic()) {
        return Err(AssemblyError::Syntax("Expected an instruction mnemonic"));
    }
    let mnemonic = mnemonic.to_ascii_lowercase();
    let operands = operand::split(operands)?;
    let mut attempt = Attempt {
        site,
        operands: &operands,
        resolve: &mut resolve,
        family: Family::of(&mnemonic),
        pc: operands.iter().map(|operand| count_pc(operand)).sum(),
        encodings: Vec::new(),
        failure: (0, AssemblyError::UnknownMnemonic(mnemonic.clone())),
    };
    if site.thumb
        && let Some(pattern) = mnemonic.strip_prefix("it")
    {
        attempt.it_block(pattern);
    }
    let named = forms
        .filter(|(form, shared)| attempt.form(form, &mnemonic, *shared))
        .collect();
    let Attempt {
        encodings, failure, ..
    } = attempt;
    if encodings.is_empty() {
        return Err(failure.1);
    }
    Ok((encodings, named))
}

struct Attempt<'a, F> {
    site: ArmSite,
    operands: &'a [&'a str],
    resolve: &'a mut F,
    family: Family,
    /// How often the operands name PC.
    pc: usize,
    encodings: Vec<Vec<u8>>,
    /// The error of the form that fitted best so far.
    failure: (usize, AssemblyError),
}

impl<F: Addresses> Attempt<'_, F> {
    fn fail(&mut self, progress: usize, error: AssemblyError) {
        let vague = self.failure.1 == operand::UNFIT;
        if progress > self.failure.0 || vague && progress == self.failure.0 {
            self.failure = (progress, error);
        }
    }

    /// Encode IT with up to three more letters `t` or `e`.
    fn it_block(&mut self, pattern: &str) {
        if pattern.len() > 3 || !pattern.bytes().all(|letter| matches!(letter, b't' | b'e')) {
            return;
        }
        let name = self.operands.first().map(|name| name.to_ascii_lowercase());
        let condition = match name.as_deref() {
            Some("cs") => Some(2),
            Some("cc") => Some(3),
            name => CONDITIONS
                .iter()
                .position(|condition| Some(*condition) == name),
        };
        let Some(condition) = condition.filter(|_| self.operands.len() == 1) else {
            return self.fail(2, AssemblyError::UnsupportedForm("IT takes one condition"));
        };
        let condition = condition as u32;
        // Each letter becomes the low condition bit of its slot. A one ends
        // the mask.
        let mask = pattern
            .bytes()
            .map(|letter| condition & 1 ^ u32::from(letter == b'e'))
            .chain([1])
            .enumerate()
            .fold(0, |mask, (index, bit)| mask | bit << (3 - index));
        self.check(0xbf00 | condition << 4 | mask, 2, false);
    }

    /// Try a form and return whether it has the mnemonic.
    fn form(&mut self, form: &Form, mnemonic: &str, shared: bool) -> bool {
        let mut named = false;
        for (operation, name) in form.names.split(' ').enumerate() {
            for (data_type, suffix) in form.types.split(' ').enumerate() {
                let Some(suffixes) = self.suffixes(form, name, suffix, mnemonic) else {
                    continue;
                };
                let suffixes = match suffixes {
                    Ok(suffixes) => suffixes,
                    Err((progress, reason)) => {
                        self.fail(progress, AssemblyError::UnsupportedForm(reason));
                        continue;
                    }
                };
                named = true;
                self.fields(form, [operation as u32, data_type as u32], suffixes, shared);
            }
        }
        named
    }

    /// Match `name`, the optional suffixes and the data type of a mnemonic.
    /// An error has the progress of the match.
    fn suffixes(
        &self,
        form: &Form,
        name: &str,
        data_type: &str,
        mnemonic: &str,
    ) -> Option<Result<Suffixes, (usize, &'static str)>> {
        // `*` marks 16-bit Thumb instructions that set the flags outside an
        // IT block only. `^` marks those that an IT block does not permit, and
        // `!` those that ignore its condition.
        let implicit_flags = name.ends_with('*');
        let outside_it = name.ends_with('^');
        let always = name.ends_with('!');
        let name = name.trim_end_matches(['*', '^', '!']);
        let rest = mnemonic.strip_prefix(name).filter(|_| name != "-")?;
        let (rest, width) = match (self.site.thumb, rest) {
            (true, rest) if rest.ends_with(".w") => (&rest[..rest.len() - 2], Some(4)),
            (true, rest) if rest.ends_with(".n") => (&rest[..rest.len() - 2], Some(2)),
            _ => (rest, None),
        };
        let rest = match data_type {
            "" => rest,
            "-" => return None,
            _ => rest.strip_suffix(data_type)?.strip_suffix('.')?,
        };
        let (flags, rest) = match rest.strip_prefix('s') {
            Some(rest) if implicit_flags || form.bits.contains('s') => (true, rest),
            _ => (false, rest),
        };
        let condition = match rest {
            "" => None,
            "cs" => Some(2),
            "cc" => Some(3),
            _ => Some(CONDITIONS.iter().position(|name| *name == rest)? as u32),
        };
        let suffixes = Suffixes {
            condition,
            flags,
            width,
        };
        if form.bits.contains('c') && !self.site.thumb {
            return Some(Ok(suffixes));
        }
        if !self.site.thumb {
            return match condition {
                None | Some(14) => Some(Ok(suffixes)),
                Some(_) => Some(Err((2, "This instruction has no condition"))),
            };
        }
        let slot = self.site.slot();
        if form.bits.contains('c') && !form.bits.starts_with("cccc") {
            // A Thumb branch with its own condition.
            return match (condition, slot) {
                (Some(0..=13), None) => Some(Ok(suffixes)),
                _ => None,
            };
        }
        if always && condition.is_none() {
            return Some(Ok(suffixes));
        }
        if implicit_flags && flags == slot.is_some() {
            // The 32-bit encoding has the other meaning of the suffix.
            return None;
        }
        Some(if outside_it && slot.is_some() {
            Err((1, "Not permitted in an IT block"))
        } else if condition.unwrap_or(14) == slot.unwrap_or(14) || outside_it && condition.is_none()
        {
            Ok(suffixes)
        } else if slot.is_some() {
            Err((2, "The condition differs from the IT block"))
        } else {
            Err((2, "A Thumb condition needs an IT instruction"))
        })
    }

    fn fields(&mut self, form: &Form, indexes: [u32; 2], suffixes: Suffixes, shared: bool) {
        let mut fields = Fields::new(form.bits);
        let condition = if self.site.thumb && form.bits.starts_with("cccc") {
            14
        } else {
            suffixes.condition.unwrap_or(14)
        };
        for (letter, value) in [
            ('o', indexes[0]),
            ('t', indexes[1]),
            ('c', condition),
            ('s', suffixes.flags.into()),
        ] {
            if form.bits.contains(letter) && fields.set(letter, value).is_err() {
                return;
            }
        }
        let matched = operand::fit(
            form.operands,
            self.operands,
            fields,
            self.site,
            &mut *self.resolve,
        );
        match matched {
            Ok(fields) => {
                let (word, length) = fields.word();
                if suffixes.width.is_none_or(|width| width == length) {
                    self.check(word, length, shared);
                } else {
                    self.fail(
                        90,
                        AssemblyError::UnsupportedForm("No encoding has the requested width"),
                    );
                }
            }
            Err((progress, error)) => self.fail(2 + progress, error),
        }
    }

    /// Keep the first encoding of each length that the selected version has.
    fn check(&mut self, word: u32, length: usize, shared: bool) {
        if self
            .encodings
            .iter()
            .any(|encoding| encoding.len() == length)
        {
            return;
        }
        let mut bytes = if !self.site.thumb {
            word.to_le_bytes().to_vec()
        } else if length == 2 {
            (word as u16).to_le_bytes().to_vec()
        } else {
            let word = if shared { thumb_word(word) } else { word };
            let mut bytes = ((word >> 16) as u16).to_le_bytes().to_vec();
            bytes.extend((word as u16).to_le_bytes());
            bytes
        };
        if let Err(error) = decodes(&bytes, self.site, self.family, self.pc) {
            self.fail(100, error);
            return;
        }
        if self.site.endian == Endian::Big {
            bytes
                .chunks_exact_mut(self.site.mode().alignment())
                .for_each(<[u8]>::reverse);
        }
        self.encodings.push(bytes);
    }
}

/// Instructions that share words in different versions. A hint is another
/// one, a numbered one or MSR, and floating point is a coprocessor operation,
/// before they exist.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Family {
    Status,
    Hint(&'static str),
    Coprocessor,
    Other,
}

const HINTS: [&str; 10] = [
    "hint", "nop", "yield", "wfe", "wfi", "sevl", "sev", "esb", "csdb", "dbg",
];

impl Family {
    fn of(text: &str) -> Self {
        if text.starts_with("msr") {
            Self::Status
        } else if let Some(hint) = HINTS.iter().find(|hint| text.starts_with(**hint)) {
            Self::Hint(hint)
        } else if ["cdp", "mcr", "mrc", "mrrc", "ldc", "stc"]
            .iter()
            .any(|name| text.starts_with(name))
        {
            Self::Coprocessor
        } else {
            Self::Other
        }
    }
}

/// The text of Decode as source for ARM, Thumb and AArch64. Decode shows shifts,
/// lanes, rotations and coprocessor operations in decimal, while a plain number
/// is hexadecimal. Only the lane of an AArch64 register is decimal too.
pub(crate) fn source_text(text: &str, mode: DecodeMode) -> String {
    let text = text.split(';').next().unwrap_or_default().trim_end();
    let mut source = String::with_capacity(text.len() + 4);
    let operands = text.find(' ').unwrap_or(text.len());
    source.push_str(&text[..operands]);
    let mut rest = &text[operands..];
    let mut previous = ' ';
    while let Some(start) = rest.find(|character: char| character.is_ascii_digit()) {
        source.push_str(&rest[..start]);
        previous = rest[..start].chars().next_back().unwrap_or(previous);
        let end = rest[start..]
            .find(|character: char| !character.is_ascii_alphanumeric() && character != '.')
            .map_or(rest.len(), |length| start + length);
        let token = &rest[start..end];
        source.push_str(token);
        let decimal = token.bytes().all(|digit| digit.is_ascii_digit());
        let lane = mode == DecodeMode::Aarch64 && previous == '[';
        if decimal
            && token.len() > 1
            && !lane
            && !previous.is_ascii_alphanumeric()
            && previous != ':'
        {
            source.push('t');
        }
        previous = '0';
        rest = &rest[end..];
    }
    source.push_str(rest);
    source
}

/// The T32 encoding of an A32 coprocessor or SIMD word.
fn thumb_word(word: u32) -> u32 {
    match word >> 24 {
        0xf2 | 0xf3 => word & 0x00ff_ffff | 0xef00_0000 | (word >> 24 & 1) << 28,
        0xf4 => word & 0x00ff_ffff | 0xf900_0000,
        _ => word,
    }
}

fn count_pc(text: &str) -> usize {
    text.split(|letter: char| !letter.is_ascii_alphanumeric())
        .filter(|word| word.eq_ignore_ascii_case("pc") || word.eq_ignore_ascii_case("r15"))
        .count()
}

/// Many register fields use the number of PC for another instruction: SUBS to
/// PC is CMP, and LDRB to PC is PLD. ADR shows PC as an address, MRC and VMRS
/// show it as the flags.
fn keeps_pc(text: &str, count: usize) -> bool {
    count_pc(text) >= count
        || ["adr", "mrc", "vmrs"]
            .iter()
            .any(|name| text.starts_with(name))
}

/// Check that the selected version reads the bytes as an instruction of the
/// family.
fn decodes(bytes: &[u8], site: ArmSite, family: Family, pc: usize) -> Result<(), AssemblyError> {
    let known = |revision| {
        let row = if site.thumb {
            let mut state = site.it;
            decode_thumb_with_it(
                bytes,
                site.place,
                Endian::Little,
                revision,
                None,
                &mut state,
            )
        } else {
            let profile = InstructionProfile {
                mode: DecodeMode::Arm,
                hiew_x86: false,
                cpu: None,
                arm_revision: revision,
            };
            match decode_in_profile(bytes, site.place, profile, Endian::Little) {
                Some(row) => row,
                None => return false,
            }
        };
        row.status == DecodeStatus::Decoded
            && row.bytes().len() == bytes.len()
            && match (family, Family::of(&row.text)) {
                (Family::Hint("hint"), Family::Hint(_)) => true,
                (source, row) => source == row,
            }
            && keeps_pc(&row.text, pc)
    };
    if known(site.revision) {
        return Ok(());
    }
    let undefined =
        AssemblyError::UnsupportedForm("The architecture does not define these operands");
    let Some(selected) = site.revision else {
        return Err(undefined);
    };
    let versions = || {
        ArmRevision::ALL
            .into_iter()
            .filter(|version| known(Some(*version)))
    };
    Err(
        match versions().find(|version| !selected.includes(*version)) {
            Some(version) => AssemblyError::RequiresArm(version),
            None if versions().next().is_some() => AssemblyError::RemovedFromArm(selected),
            None => undefined,
        },
    )
}

/// Whether the version has NOP. ARM has it since ARMv6K, and ARMv6T2 added it
/// to both instruction sets.
pub(crate) fn has_nop(thumb: bool, revision: Option<ArmRevision>) -> bool {
    revision.is_none_or(|revision| {
        revision.includes(ArmRevision::V6T2) || !thumb && revision.includes(ArmRevision::V6K)
    })
}

/// The instruction that fills unused bytes, in little-endian order.
pub(super) fn no_operation(thumb: bool, revision: Option<ArmRevision>) -> &'static [u8] {
    match (thumb, has_nop(thumb, revision)) {
        (true, true) => &[0x00, 0xbf],
        (true, false) => &[0xc0, 0x46], // mov r8, r8
        (false, true) => &[0x00, 0xf0, 0x20, 0xe3],
        (false, false) => &[0x00, 0x00, 0xa0, 0xe1], // mov r0, r0
    }
}
