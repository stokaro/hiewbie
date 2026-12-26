//! Shared x86 spelling for the Decode viewport and H19 instruction masks.
//! Disassembly labels and viewport padding do not enter the search string.

use super::{DecodeMode, DecodedInstruction};
use crate::codepage::pc_glyph;
use std::borrow::Cow;

/// The separator on a return row is part of the maskable text in HIEW 8.63.
pub const PROCEDURE_SEPARATOR: &str = "-^-^-^-^-^-^-^-^-^-^-^-^-^-^-^-";

/// The terminal assigns colors to these roles. Search consumes just the text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OperandKind {
    Punctuation,
    Text,
    Register,
    Number,
    Name,
    Memory,
    Comment,
}

/// Text that takes the place of addresses in the operands of a row.
#[derive(Clone, Copy, Debug, Default)]
pub struct OperandNames<'a> {
    /// Replaces the whole memory operand, brackets included.
    pub slot: Option<&'a str>,
    /// Replaces the address between the last brackets of a memory operand.
    pub memory: Option<&'a str>,
    /// Stands between those brackets in a view with file offsets. A name in
    /// `memory` goes first.
    pub address: Option<&'a str>,
    /// Replaces the last immediate.
    pub immediate: Option<&'a str>,
    /// The checked address in the last immediate. It has a label key, so the
    /// row leaves out the character comment.
    pub literal: Option<u64>,
    /// The text goes back to the assembler. There `0F0` is 240, so a negative
    /// constant that the processor extends has its sign.
    pub source: bool,
}

/// HIEW spelling before address labels and alignment are applied.
pub struct X86Spelling<'a> {
    instruction: &'a DecodedInstruction,
    mode: Option<DecodeMode>,
    pub lock: &'a str,
    pub name: &'a str,
    pub repeated: Option<String>,
    operands: Cow<'a, str>,
    memory_size: Option<&'static str>,
    immediate: Option<&'a [u8]>,
}

impl<'a> X86Spelling<'a> {
    pub fn new(instruction: &'a DecodedInstruction, mode: Option<DecodeMode>) -> Self {
        let text = instruction.text.as_str();
        let mnemonic = text.strip_prefix("lock ").unwrap_or(text);
        let lock = if mnemonic == text { "" } else { "lock " };
        let relative = relative_branch(instruction.bytes(), mode);
        let far = instruction.x86_far_branch;
        let mnemonic = without_idle_prefixes(mnemonic, relative.is_some(), far.is_some());
        let (name, mut operands) = mnemonic.split_once(' ').unwrap_or((mnemonic, ""));
        let name = match name {
            "pcmpestrm64" => "pcmpestrm",
            "pcmpestri64" => "pcmpestri",
            "vpcmpestrm64" => "vpcmpestrm",
            "vpcmpestri64" => "vpcmpestri",
            _ => name,
        };
        let bytes = instruction.bytes();
        // HIEW 8.63 shows only the name of a string instruction or `xlat`,
        // even with a segment or address-size prefix.
        let (repeat, operation) = if matches!(name, "rep" | "repe" | "repne") {
            (name, operands.split(' ').next().unwrap_or_default())
        } else {
            ("", name)
        };
        let string = string_opcode(bytes, mode).filter(|_| string_operation(operation));
        let (name, repeated) = if string.is_some() {
            operands = "";
            match repeat {
                "" => (operation, None),
                "repne" => (repeat, Some(format!("repne {operation}"))),
                _ => (repeat, Some(format!("rep {operation}"))),
            }
        } else {
            (name, None)
        };
        let name = if string == Some(0xD7) && has_legacy_prefix(bytes, 0x67) {
            "xlatb"
        } else {
            name
        };
        let width = instruction.x86_immediate_bytes;
        // The observed scalar and vector forms display the encoded immediate width.
        let exact_immediate = matches!(
            name,
            "add"
                | "or"
                | "adc"
                | "sbb"
                | "and"
                | "sub"
                | "xor"
                | "cmp"
                | "push"
                | "imul"
                | "mov"
                | "test"
                | "vpshufd"
                | "pclmulqdq"
                | "vpclmulqdq"
                | "pcmpestrm"
                | "pcmpestri"
                | "pcmpistrm"
                | "pcmpistri"
                | "vpcmpestrm"
                | "vpcmpestri"
                | "vpcmpistrm"
                | "vpcmpistri"
                | "pinsrb"
                | "pinsrw"
                | "pinsrd"
                | "pinsrq"
                | "insertps"
                | "pextrb"
                | "pextrw"
                | "pextrd"
                | "pextrq"
                | "extractps"
                | "vpinsrb"
                | "vpinsrw"
                | "vpinsrd"
                | "vpinsrq"
                | "vinsertps"
                | "vpextrb"
                | "vpextrw"
                | "vpextrd"
                | "vpextrq"
                | "vextractps"
                | "roundps"
                | "roundpd"
                | "roundss"
                | "roundsd"
                | "palignr"
                | "dpps"
                | "dppd"
                | "mpsadbw"
        ) || is_packed_shift(name);
        let immediate = if exact_immediate && matches!(width, 1 | 2 | 4 | 8) {
            bytes.len().checked_sub(width).map(|start| &bytes[start..])
        } else {
            None
        };
        // HIEW 8.63 never prints `ptr`: a memory size the backend states
        // becomes the short prefix in every mode.
        let qualify_memory = x87_memory_size(name, &mut operands).unwrap_or(true);
        // Far indirect branches use their own mnemonics.
        let (name, mut operands) = match (name, operands.strip_prefix("far ")) {
            ("call", Some(rest)) => ("callf", rest),
            ("jmp", Some(rest)) => ("jmpf", rest),
            _ => (name, operands),
        };
        let memory_size = qualify_memory.then_some(operands).and_then(|memory| {
            [
                ("byte ptr ", "b,"),
                ("word ptr ", "w,"),
                ("dword ptr ", "d,"),
                ("fword ptr ", "f,"),
                ("qword ptr ", "q,"),
                ("tbyte ptr ", "t,"),
            ]
            .into_iter()
            .find_map(|(intel, hiew)| {
                memory.strip_prefix(intel).map(|remaining| {
                    operands = remaining;
                    hiew
                })
            })
        });
        let stack = if instruction.cpu_note.is_some() {
            // The selected profile already supplies the exact stack operand.
            None
        } else {
            x87_stack_spelling(name, bytes)
        };
        let (name, operands) = stack.unwrap_or_else(|| match name {
            "int3" => ("int", "3"),
            "int1" => ("#ICE1", ""),
            "ret" => operands
                .strip_prefix("far")
                .map_or(("retn", operands), |rest| ("retf", rest.trim_start())),
            "je" => ("jz", operands),
            "jb" => ("jc", operands),
            "jae" => ("jnc", operands),
            "setb" => ("setc", operands),
            "setae" => ("setnc", operands),
            "sete" => ("setz", operands),
            "setne" => ("setnz", operands),
            "cmovb" => ("cmovc", operands),
            "cmovae" => ("cmovnc", operands),
            "cmovne" => ("cmovnz", operands),
            "salc" => ("setalc", operands),
            "vmrun" | "vmload" | "vmsave" | "skinit" | "invlpga" => (name, ""),
            "jne" => ("jnz", operands),
            "cmove" => ("cmovz", operands),
            "aam" | "aad" if operands == "0xa" => (name, ""),
            "jmp" if relative == Some(0xEB) => ("jmps", operands),
            _ => (vex_mnemonic(name, bytes), operands),
        });
        let lane_operands = lane_operands(name, operands, mode, bytes);

        Self {
            instruction,
            mode,
            lock,
            name,
            repeated,
            operands: lane_operands,
            memory_size,
            immediate,
        }
    }

    pub fn has_operands(&self) -> bool {
        !self.operands.is_empty()
    }

    pub fn ends_procedure(&self) -> bool {
        ends_procedure_name(self.name)
    }

    /// Write unpadded operands with the names and checked literal of a row.
    pub fn write_operands(&self, names: OperandNames<'_>, mut emit: impl FnMut(OperandKind, &str)) {
        let instruction = self.instruction;
        let mode = self.mode;
        let name = self.name;
        let operands = self.operands.as_ref();
        let immediate = self.immediate;
        let bytes = instruction.bytes();
        let width = instruction.x86_immediate_bytes;
        let long_mode = mode == Some(DecodeMode::X86_64);
        if let Some(far) = instruction.x86_far_branch {
            emit(OperandKind::Number, &far_number(u32::from(far.segment)));
            emit(OperandKind::Punctuation, ":");
            emit(OperandKind::Number, &far_number(far.offset));
        } else if let Some(target) = instruction.x86_branch16 {
            emit(OperandKind::Number, &format!("{target:08X}"));
        } else if let Some((label, before, after)) = names.slot.and_then(|label| {
            let open = operands.find('[')?;
            let close = operands.find(']')? + 1;
            let start = operands[..open].rfind(',').map_or(0, |comma| comma + 1);
            let after = operands[close..]
                .find(',')
                .map_or("", |comma| &operands[close + comma..]);
            Some((label, &operands[..start], after))
        }) {
            write_operand_text(
                &mut emit,
                before,
                name,
                mode,
                Encoding::default(),
                OperandNames::default(),
            );
            emit(OperandKind::Name, label);
            let encoding = Encoding {
                immediate,
                ..Encoding::default()
            };
            write_operand_text(&mut emit, after, name, mode, encoding, names);
        } else if name == "enter"
            && let [.., low, high, level] = *bytes
        {
            // Both fields are unsigned. The comment shows the frame size at its
            // field width when it is printable, and otherwise the nesting level.
            let size = u16::from_le_bytes([low, high]);
            emit(OperandKind::Number, &field_number(u64::from(size), 4));
            emit(OperandKind::Punctuation, ",");
            emit(OperandKind::Number, &field_number(u64::from(level), 2));
            if size >= 0x20 {
                write_immediate_comment(&mut emit, [high, low].into_iter());
            } else if level >= 0x20 {
                write_immediate_comment(&mut emit, std::iter::once(level));
            }
        } else if name == "extrq"
            && width == 1
            && let Some(immediates) = bytes.last_chunk::<2>()
            && let Some((register, _)) = operands.split_once(',')
        {
            write_operand_text(
                &mut emit,
                register,
                name,
                mode,
                Encoding::default(),
                OperandNames::default(),
            );
            for &byte in immediates {
                emit(OperandKind::Punctuation, ",");
                write_encoded_number(&mut emit, &[byte]);
            }
            // The first non-control byte supplies the glyph, even when printed as a small negative.
            if let Some(&byte) = immediates.iter().find(|&&byte| byte >= 0x20) {
                write_immediate_comment(&mut emit, std::iter::once(byte));
            }
        } else {
            if let Some(size) = self.memory_size {
                emit(OperandKind::Memory, size);
            }
            let descriptor_uses_32_bit_address = matches!(name, "invept" | "invvpid")
                && long_mode
                && bytes
                    .iter()
                    .take_while(|&&byte| byte != 0x0f)
                    .any(|&byte| byte == 0x67);
            let encoding = Encoding {
                displacement_bytes: instruction.x86_displacement_bytes,
                descriptor_uses_32_bit_address,
                immediate,
            };
            write_operand_text(&mut emit, operands, name, mode, encoding, names);
            // The port of OUT stands before the register, and its character
            // still ends the row.
            if name == "out"
                && width == 1
                && let Some(&port) = bytes.last()
                && port >= 0x20
            {
                write_immediate_comment(&mut emit, std::iter::once(port));
            }
        }
    }
}

impl DecodedInstruction {
    /// The row as HIEW 8.63 puts it into the assembler field, without the
    /// character comment. `target` is the number of a direct destination, and
    /// `address` stands for a memory operand without registers.
    pub(crate) fn assembly_text(
        &self,
        mode: DecodeMode,
        target: Option<&str>,
        address: Option<&str>,
    ) -> String {
        let spelling = X86Spelling::new(self, Some(mode));
        if let Some(repeated) = spelling.repeated {
            return repeated;
        }
        let mut text = format!("{}{}", spelling.lock, spelling.name);
        if !spelling.has_operands() {
            return text;
        }
        text = format!("{text:<12} ");
        if let Some(target) = target.filter(|_| self.x86_far_branch.is_none()) {
            text.push_str(target);
            return text;
        }
        // The source of an operand relative to EIP keeps the register.
        let bytes = &self.bytes[..self.length];
        let from_eip = self.x86_rip_relative && has_legacy_prefix(bytes, 0x67);
        let names = OperandNames {
            address: address.filter(|_| !from_eip),
            source: true,
            ..OperandNames::default()
        };
        let mut comment = false;
        spelling.write_operands(names, |kind, part| {
            comment |= kind == OperandKind::Punctuation && part == " ;";
            if !comment {
                text.push_str(part);
            }
        });
        text
    }

    /// Use one space between the operation and its operands. The caller
    /// appends the current target key when the branch has a destination.
    /// `external` is the name of a destination in another file, which the row
    /// has in place of the number.
    pub(crate) fn mask_text(
        &self,
        mode: DecodeMode,
        mapped: bool,
        external: Option<&str>,
    ) -> Cow<'_, str> {
        if !mode.is_x86() {
            let number = |target: super::BranchTarget| self.branch_text(target.address);
            return match external.zip(self.direct_branch.and_then(number)) {
                Some((name, at)) => {
                    let mut text = self.text.clone();
                    text.replace_range(at, name);
                    Cow::Owned(text)
                }
                None => Cow::Borrowed(&self.text),
            };
        }
        let spelling = X86Spelling::new(self, Some(mode));
        if let Some(repeated) = spelling.repeated {
            return Cow::Owned(repeated);
        }
        let mut text = String::with_capacity(self.text.len() + 8);
        text.push_str(spelling.lock);
        text.push_str(spelling.name);
        if spelling.has_operands() {
            text.push(' ');
            if let Some(name) = external {
                text.push_str(name);
            } else if let Some(target) = self.direct_branch.filter(|_| self.x86_branch16.is_none())
            {
                let address = target.address.get();
                if address > u64::from(u32::MAX) {
                    if mapped {
                        text.push('.');
                    }
                    text.push_str(&format!("{:08X}`{:08X}", address >> 32, address as u32));
                } else {
                    if mapped {
                        text.push('.');
                    }
                    text.push_str(&format!("{address:09X}"));
                }
            } else {
                spelling.write_operands(OperandNames::default(), |_, part| text.push_str(part));
            }
        }
        if spelling.ends_procedure() {
            text.push_str(" ; ");
            text.push_str(PROCEDURE_SEPARATOR);
        }
        Cow::Owned(text)
    }
}

/// The value HIEW 8.63 shows for a raw-file branch whose destination is
/// outside the file. It computes destinations in 32 bits: a 16-bit short
/// branch is not wrapped at 64 KiB, and a 64-bit destination keeps its low 32
/// bits. Near 16-bit branches wrap at 64 KiB in both programs.
pub fn hiew_raw_target(
    instruction: &DecodedInstruction,
    mode: Option<DecodeMode>,
    target: u64,
) -> u64 {
    match mode {
        Some(DecodeMode::X86_64) => target & 0xffff_ffff,
        Some(DecodeMode::X86_16) => match instruction.bytes() {
            [.., 0x70..=0x7f | 0xe0..=0xe3 | 0xeb, displacement] => {
                let next = instruction
                    .address
                    .get()
                    .wrapping_add(instruction.length as u64);
                next.wrapping_add_signed(i64::from(*displacement as i8)) & 0xffff_ffff
            }
            _ => target,
        },
        _ => target,
    }
}

/// The returns after which HIEW 8.63 draws its procedure separator: near and
/// far returns, with or without an immediate, and IRET.
fn ends_procedure_name(name: &str) -> bool {
    matches!(name, "retn" | "retf" | "iret" | "iretd" | "iretq")
}

fn x87_memory_size(name: &str, operands: &mut &str) -> Option<bool> {
    if !operands.contains('[') {
        return None;
    }
    let show_size = match name {
        "fldenv" | "fldcw" | "fnstenv" | "fstenv" | "fnstcw" | "fstcw" | "frstor" | "fnsave"
        | "fsave" | "fnstsw" | "fstsw" => false,
        "fisttp" if operands.starts_with("word ptr ") => false,
        "fld" | "fst" | "fstp" | "fild" | "fist" | "fistp" | "fisttp" | "fbld" | "fbstp"
        | "fadd" | "fmul" | "fcom" | "fcomp" | "fsub" | "fsubr" | "fdiv" | "fdivr" | "fiadd"
        | "fimul" | "ficom" | "ficomp" | "fisub" | "fisubr" | "fidiv" | "fidivr" => true,
        _ => return None,
    };
    for register in ["st,", "st(0),"] {
        *operands = operands.strip_prefix(register).unwrap_or(operands);
    }
    for register in [",st", ",st(0)"] {
        *operands = operands.strip_suffix(register).unwrap_or(operands);
    }
    if !show_size && let Some((_, address)) = operands.split_once(" ptr ") {
        *operands = address;
    }
    Some(show_size)
}

fn x87_stack_spelling<'a>(name: &'a str, bytes: &[u8]) -> Option<(&'a str, &'static str)> {
    let &[.., escape @ 0xd8..=0xdf, modrm @ 0xc0..=0xff] = bytes else {
        return None;
    };
    let mnemonic = match (escape, modrm & 0xf8, name) {
        (0xd8, 0xd0 | 0xd8, "fcom" | "fcomp")
        | (0xd9, 0xc0, "fld")
        | (0xd9, 0xc8, "fxch")
        | (0xdd, 0xd0 | 0xd8 | 0xe0 | 0xe8, "fst" | "fstp" | "fucom" | "fucomp") => name,
        // These are reference-view labels for alternate encodings.
        (0xd9, 0xd8, "fstpnce") => "fstp1",
        (0xdc, 0xd0, "fcom") => "fcom2",
        (0xdc, 0xd8, "fcomp") => "fcomp3",
        (0xdd, 0xc8, "fxch") => "fxch4",
        (0xde, 0xd0, "fcomp") => "fcomp5",
        (0xdf, 0xc8, "fxch") => "fxch7",
        (0xdf, 0xd0, "fstp") => "fstp8",
        (0xdf, 0xd8, "fstp") => "fstp9",
        _ => return None,
    };
    const STACK: [&str; 8] = [
        "st(0)", "st(1)", "st(2)", "st(3)", "st(4)", "st(5)", "st(6)", "st(7)",
    ];
    Some((mnemonic, STACK[usize::from(modrm & 7)]))
}

/// The bytes before the opcode, without REX.
fn legacy_prefixes(bytes: &[u8]) -> &[u8] {
    let count = bytes
        .iter()
        .take_while(|byte| {
            matches!(
                byte,
                0x26 | 0x2E | 0x36 | 0x3E | 0x64..=0x67 | 0xF0 | 0xF2 | 0xF3
            )
        })
        .count();
    &bytes[..count]
}

fn has_legacy_prefix(bytes: &[u8], prefix: u8) -> bool {
    legacy_prefixes(bytes).contains(&prefix)
}

/// The bytes of an instruction from its opcode on.
fn opcode_bytes(bytes: &[u8], mode: Option<DecodeMode>) -> &[u8] {
    match &bytes[legacy_prefixes(bytes).len()..] {
        [0x40..=0x4F, rest @ ..] if mode == Some(DecodeMode::X86_64) => rest,
        rest => rest,
    }
}

/// The text without the prefixes that change nothing in the row. HIEW 8.63 does
/// not name them: the operand size of a stack operation, a return or a branch,
/// BND or a repeat before a branch or a return, and the hint of a conditional
/// branch. An instruction can have several.
fn without_idle_prefixes(mut text: &str, relative: bool, far: bool) -> &str {
    while let Some((prefix, rest)) = text.split_once(' ') {
        // Another prefix can stand before the operation.
        let operation = rest
            .split(' ')
            .find(|word| {
                !matches!(
                    *word,
                    "bnd" | "rep" | "repne" | "data16" | "data32" | "data64"
                )
            })
            .unwrap_or_default();
        let idle = match prefix {
            "bnd" => true,
            "hint-taken" | "hint-not-taken" => relative,
            "data16" | "data32" | "data64" | "addr16" | "addr32" => {
                relative || far || matches!(operation, "push" | "pop" | "enter" | "leave" | "ret")
            }
            "rep" | "repne" => operation == "ret",
            _ => false,
        };
        if !idle {
            break;
        }
        text = rest;
    }
    text
}

/// The last opcode byte of a branch whose target counts from the instruction.
pub(crate) fn relative_branch(bytes: &[u8], mode: Option<DecodeMode>) -> Option<u8> {
    match *opcode_bytes(bytes, mode) {
        [
            opcode @ (0x70..=0x7F | 0xE0..=0xE3 | 0xE8 | 0xE9 | 0xEB),
            ..,
        ]
        | [0x0F, opcode @ 0x80..=0x8F, ..] => Some(opcode),
        _ => None,
    }
}

/// The segment or the offset of a far address in HIEW's form: a zero, then
/// four digits, or eight for a larger offset.
fn far_number(value: u32) -> String {
    if value > u32::from(u16::MAX) {
        format!("0{value:08X}")
    } else {
        format!("0{value:04X}")
    }
}

/// The opcode of a string instruction, including port input and output, or
/// of `xlat`. The XMM forms of `movsd` and `cmpsd` are not among them.
fn string_opcode(bytes: &[u8], mode: Option<DecodeMode>) -> Option<u8> {
    opcode_bytes(bytes, mode)
        .first()
        .copied()
        .filter(|opcode| matches!(opcode, 0x6C..=0x6F | 0xA4..=0xA7 | 0xAA..=0xAF | 0xD7))
}

fn string_operation(name: &str) -> bool {
    name == "xlat"
        || ["ins", "outs", "movs", "cmps", "scas", "stos", "lods"]
            .into_iter()
            .filter_map(|operation| name.strip_prefix(operation))
            .any(|size| matches!(size, "b" | "w" | "d" | "q"))
}

/// An unsigned field as HIEW prints it: decimal up to nine, otherwise
/// hexadecimal padded to the field's digits after a leading zero.
fn field_number(value: u64, digits: usize) -> String {
    if value <= 9 {
        value.to_string()
    } else {
        format!("0{value:0>digits$X}")
    }
}

fn hex_literal(digits: &str) -> String {
    if digits.len() == 1 && digits.as_bytes()[0].is_ascii_digit() {
        digits.to_owned()
    } else {
        format!("0{}", digits.to_ascii_uppercase())
    }
}

fn absolute_operand(address: u64, short: bool) -> String {
    if address < 10 {
        address.to_string()
    } else if short && address <= u64::from(u16::MAX) {
        format!("{address:05X}")
    } else {
        address_digits(address)
    }
}

/// Nine digits, or two groups of eight above 4 GiB.
fn address_digits(address: u64) -> String {
    if address > u64::from(u32::MAX) {
        format!("{:08X}`{:08X}", address >> 32, address as u32)
    } else {
        format!("{address:09X}")
    }
}

fn memory_operand(source: &str, mode: Option<DecodeMode>, displacement_bytes: usize) -> String {
    if let Some(digits) = source.strip_prefix("0x")
        && let Ok(address) = u64::from_str_radix(digits, 16)
    {
        let short = displacement_bytes == 2
            || (displacement_bytes == 0 && mode == Some(DecodeMode::X86_16));
        return format!("[{}]", absolute_operand(address, short));
    }
    let mut result = String::new();
    let mut negative = false;
    let mut implicit_zero = displacement_bytes != 0;
    for term in source.split_inclusive(['+', '-']) {
        let sign = term.ends_with('-');
        let term = term.trim_end_matches(['+', '-']);
        if let Some(displacement) = term.strip_prefix("0x") {
            implicit_zero = false;
            let sign = if negative { "-" } else { "" };
            let digits = displacement.to_ascii_uppercase();
            if digits.len() == 1 && digits.as_bytes()[0].is_ascii_digit() {
                result.push_str(&format!("[{sign}{digits}]"));
            } else {
                let width = displacement_bytes * 2;
                result.push_str(&format!("[{sign}0{digits:0>width$}]"));
            }
        } else if let Some((register, scale)) = term.split_once('*') {
            result.push_str(&format!("[{register}]*{scale}"));
        } else {
            result.push_str(&format!("[{term}]"));
        }
        negative = sign;
    }
    if implicit_zero {
        result.push_str("[0]");
    }
    result
}

fn is_packed_shift(mnemonic: &str) -> bool {
    matches!(
        mnemonic.strip_prefix('v').unwrap_or(mnemonic),
        "psllw"
            | "pslld"
            | "psllq"
            | "pslldq"
            | "psraw"
            | "psrad"
            | "psrlw"
            | "psrld"
            | "psrlq"
            | "psrldq"
    )
}

fn signed_memory_address(
    operand: &str,
    mnemonic: &str,
    mode: Option<DecodeMode>,
    displacement_bytes: usize,
    descriptor_uses_32_bit_address: bool,
) -> Option<String> {
    let signed_address = matches!(
        mnemonic,
        "pcmpestrm"
            | "pcmpestri"
            | "pcmpistrm"
            | "pcmpistri"
            | "vpcmpestrm"
            | "vpcmpestri"
            | "vpcmpistrm"
            | "vpcmpistri"
            | "crc32"
            | "invept"
            | "invvpid"
    ) || is_packed_shift(mnemonic);
    if mode != Some(DecodeMode::X86_64) || displacement_bytes != 4 || !signed_address {
        return None;
    }
    let value = u64::from_str_radix(operand.strip_prefix("0x")?, 16).ok()?;
    let value = if descriptor_uses_32_bit_address {
        u32::try_from(value).ok()? as i32
    } else {
        i32::try_from(value as i64).ok()?
    };
    // The reference displays the negative address in signed form for these operands.
    (value < 0).then(|| format!("[-{:09X}]", value.unsigned_abs()))
}

// Match the observed instruction column while keeping the architectural
// mnemonic available to the assembly editor and headless callers.
fn vex_mnemonic<'a>(name: &'a str, bytes: &[u8]) -> &'a str {
    let alternate = match name {
        "vpaddb" => "vpsubq",
        "vpsubb" => "vpaddb",
        "vpsubw" => "vpsubb",
        "vpsubd" => "vpsubw",
        "vpsubq" => "vpsubd",
        _ => return name,
    };
    let lead = bytes
        .iter()
        .copied()
        .find(|byte| !matches!(byte, 0x26 | 0x2e | 0x36 | 0x3e | 0x64 | 0x65 | 0x67));
    if matches!(lead, Some(0xc4 | 0xc5)) {
        alternate
    } else {
        name
    }
}

// Assembly keeps the architectural register names.
fn lane_operands<'a>(
    mnemonic: &str,
    operands: &'a str,
    mode: Option<DecodeMode>,
    bytes: &[u8],
) -> Cow<'a, str> {
    if mode == Some(DecodeMode::X86_32)
        && matches!(mnemonic, "vblendvps" | "vblendvpd" | "vpblendvb")
        && let Some(&immediate) = bytes.last()
        && immediate >= 0x80
        && let Some((sources, register)) = operands.rsplit_once(',')
        && let Some(vector) = register.get(..3)
    {
        return Cow::Owned(format!("{sources},{vector}{}", immediate >> 4));
    }
    if mode != Some(DecodeMode::X86_64) {
        return Cow::Borrowed(operands);
    }
    let position = match mnemonic {
        "pextrb" | "pextrw" | "extractps" | "vpextrb" | "vpextrw" | "vextractps" => 0,
        "vpinsrb" => 2,
        _ => return Cow::Borrowed(operands),
    };
    let mut prefix = bytes
        .iter()
        .copied()
        .skip_while(|byte| matches!(byte, 0x26 | 0x2e | 0x36 | 0x3e | 0x64 | 0x65 | 0x66 | 0x67));
    let wide = match prefix.next() {
        Some(0xc4) => prefix.nth(1).is_some_and(|flags| flags & 0x80 != 0),
        Some(0x48..=0x4f) => true,
        _ => false,
    };
    if !wide {
        return Cow::Borrowed(operands);
    }

    let start = if position == 0 {
        0
    } else {
        let Some((end, _)) = operands.match_indices(',').nth(position - 1) else {
            return Cow::Borrowed(operands);
        };
        end + 1
    };
    let Some((register, remainder)) = operands[start..].split_once(',') else {
        return Cow::Borrowed(operands);
    };
    let Some(register) = wide_lane_register(register) else {
        return Cow::Borrowed(operands);
    };
    Cow::Owned(format!("{}{register},{remainder}", &operands[..start]))
}

fn wide_lane_register(register: &str) -> Option<&str> {
    match register {
        "eax" => Some("rax"),
        "ecx" => Some("rcx"),
        "edx" => Some("rdx"),
        "ebx" => Some("rbx"),
        "esp" => Some("rsp"),
        "ebp" => Some("rbp"),
        "esi" => Some("rsi"),
        "edi" => Some("rdi"),
        "r8d" | "r9d" | "r10d" | "r11d" | "r12d" | "r13d" | "r14d" | "r15d" => {
            register.strip_suffix('d')
        }
        _ => None,
    }
}

/// The memory size of a later operand. HIEW 8.63 never prints `ptr`: a stated
/// size becomes the short prefix, and the BOUND bounds pair has none.
fn sized_memory_operand<'a>(source: &'a str, mnemonic: &str) -> Option<(&'a str, &'static str)> {
    const SIZES: [(&str, &str); 6] = [
        ("byte ptr ", "b,"),
        ("word ptr ", "w,"),
        ("dword ptr ", "d,"),
        ("fword ptr ", "f,"),
        ("qword ptr ", "q,"),
        ("tbyte ptr ", "t,"),
    ];
    match mnemonic {
        "vcvtpd2ps" | "vcvtpd2dq" | "vcvttpd2dq" => source
            .strip_prefix("xmmword ptr ")
            .or_else(|| source.strip_prefix("ymmword ptr "))
            .map(|memory| (memory, "")),
        "bound" => SIZES
            .into_iter()
            .find_map(|(prefix, _)| source.strip_prefix(prefix).map(|memory| (memory, ""))),
        _ => SIZES
            .into_iter()
            .find_map(|(prefix, size)| source.strip_prefix(prefix).map(|memory| (memory, size))),
    }
}

fn punctuated_register(source: &str) -> Option<(&str, &str)> {
    for register in ["mm?", "CR?"] {
        if let Some(tail) = source.strip_prefix(register) {
            return Some((register, tail));
        }
    }
    let tail = source.strip_prefix("st")?;
    if matches!(tail.as_bytes(), [b'(', b'0'..=b'7', b')', ..]) {
        Some(source.split_at(5))
    } else if tail.is_empty() || tail.starts_with(',') {
        Some(("st(0)", tail))
    } else {
        None
    }
}

/// The encoded fields that decide how an operand is written.
#[derive(Clone, Copy, Default)]
struct Encoding<'a> {
    displacement_bytes: usize,
    descriptor_uses_32_bit_address: bool,
    immediate: Option<&'a [u8]>,
}

/// Write the last immediate when the row has a name or a key for its address.
fn write_address_immediate(
    emit: &mut impl FnMut(OperandKind, &str),
    value: u64,
    mode: Option<DecodeMode>,
    immediate: Option<&[u8]>,
    names: OperandNames<'_>,
) -> bool {
    match (names.immediate, names.literal) {
        (Some(name), _) => emit(OperandKind::Name, name),
        (None, Some(address)) => emit(
            OperandKind::Number,
            &absolute_operand(address, mode == Some(DecodeMode::X86_16)),
        ),
        (None, None) => return false,
    }
    if names.literal.is_none() {
        let bytes = value.to_be_bytes();
        let start = immediate.map_or_else(
            || bytes.iter().position(|byte| *byte != 0).unwrap_or(7),
            |stored| bytes.len() - stored.len().min(8),
        );
        if bytes[start..].iter().any(|&byte| byte >= 0x20) {
            write_immediate_comment(emit, bytes[start..].iter().copied());
        }
    }
    true
}

fn write_operand_text(
    emit: &mut impl FnMut(OperandKind, &str),
    operands: &str,
    mnemonic: &str,
    mode: Option<DecodeMode>,
    encoding: Encoding<'_>,
    names: OperandNames<'_>,
) {
    let Encoding {
        displacement_bytes,
        descriptor_uses_32_bit_address,
        immediate,
    } = encoding;
    let mut source = operands;
    while !source.is_empty() {
        let number = source
            .strip_prefix("0x")
            .and_then(|digits| u64::from_str_radix(digits, 16).ok())
            .or_else(|| source.parse().ok());
        if let Some(value) = number
            && write_address_immediate(emit, value, mode, immediate, names)
        {
            break;
        }
        if let Some((memory, size)) = sized_memory_operand(source, mnemonic) {
            if !size.is_empty() {
                emit(OperandKind::Memory, size);
            }
            source = memory;
        }
        let segment = ["cs:", "ds:", "es:", "fs:", "gs:", "ss:"]
            .into_iter()
            .find(|segment| source.starts_with(segment))
            .unwrap_or("");
        if let Some(memory) = source[segment.len()..].strip_prefix('[')
            && let Some(end) = memory.find(']')
        {
            let operand = &memory[..end];
            let address = signed_memory_address(
                operand,
                mnemonic,
                mode,
                displacement_bytes,
                descriptor_uses_32_bit_address,
            )
            .unwrap_or_else(|| memory_operand(operand, mode, displacement_bytes));
            if let Some(name) = names.memory
                && let Some(open) = address.rfind('[')
            {
                emit(
                    OperandKind::Memory,
                    &format!("{segment}{}", &address[..=open]),
                );
                emit(OperandKind::Name, name);
                emit(OperandKind::Memory, "]");
            } else if let Some(shown) = names.address
                && let Some(open) = address.rfind('[')
            {
                let before = &address[..=open];
                emit(OperandKind::Memory, &format!("{segment}{before}{shown}]"));
            } else {
                emit(OperandKind::Memory, &format!("{segment}{address}"));
            }
            source = &memory[end + 1..];
        } else if let Some((register, remaining)) = punctuated_register(source) {
            emit(OperandKind::Register, register);
            source = remaining;
        } else if let Some(remaining) = source.strip_prefix("0x") {
            let end = remaining
                .find(|value: char| !value.is_ascii_hexdigit())
                .unwrap_or(remaining.len());
            let number = &remaining[..end];
            if end == remaining.len()
                && let Some(bytes) = immediate
            {
                match extended_negative(bytes, number).filter(|_| names.source) {
                    Some(magnitude) => {
                        emit(
                            OperandKind::Number,
                            &format!("-{}", hex_literal(&format!("{magnitude:x}"))),
                        );
                    }
                    None => write_encoded_number(emit, bytes),
                }
                if bytes.iter().any(|&byte| byte >= 0x20) {
                    write_immediate_comment(emit, bytes.iter().rev().copied());
                }
                break;
            }
            emit(OperandKind::Number, &hex_literal(number));
            if end == remaining.len()
                && let Ok(value) = u64::from_str_radix(number, 16)
                && value >= 0x20
            {
                let bytes = value.to_be_bytes();
                let first = bytes.iter().position(|byte| *byte != 0).unwrap_or(0);
                write_immediate_comment(emit, bytes[first..].iter().copied());
            }
            source = &remaining[end..];
        } else {
            let end = source
                .find(|value: char| !value.is_ascii_alphanumeric())
                .unwrap_or(source.len());
            let value = source.chars().next().unwrap();
            let length = if end == 0 { value.len_utf8() } else { end };
            let kind = if value.is_ascii_digit() {
                OperandKind::Number
            } else if value.is_ascii_alphabetic() {
                OperandKind::Register
            } else {
                OperandKind::Text
            };
            emit(kind, &source[..length]);
            source = &source[length..];
        }
    }
}

/// The magnitude of the constant in `bytes` when the operand `number` shows
/// that the processor extends its sign.
fn extended_negative(bytes: &[u8], number: &str) -> Option<u64> {
    let mut buffer = [0; 8];
    buffer.get_mut(..bytes.len())?.copy_from_slice(bytes);
    let stored = u64::from_le_bytes(buffer);
    let extended = u64::from_str_radix(number, 16).ok()? != stored;
    let sign = 1_u64.checked_shl(bytes.len() as u32 * 8)?;
    extended.then(|| sign.wrapping_sub(stored))
}

fn write_encoded_number(emit: &mut impl FnMut(OperandKind, &str), bytes: &[u8]) {
    let mut buffer = [0; 8];
    buffer[..bytes.len()].copy_from_slice(bytes);
    let value = u64::from_le_bytes(buffer);
    let shift = 64 - bytes.len() * 8;
    let signed = ((value << shift) as i64) >> shift;
    let literal = if (-9..=9).contains(&signed) {
        signed.to_string()
    } else if value > u64::from(u32::MAX) {
        format!("{:08X}`{:08X}", value >> 32, value as u32)
    } else {
        let digits = bytes.len().min(4) * 2;
        format!("0{value:0>digits$X}")
    };
    // Split qwords can begin with A-F. HIEW uses the name color for those cells.
    let kind = if matches!(literal.as_bytes().first(), Some(b'A'..=b'F')) {
        OperandKind::Name
    } else {
        OperandKind::Number
    };
    emit(kind, &literal);
}

fn write_immediate_comment(
    emit: &mut impl FnMut(OperandKind, &str),
    bytes: impl Iterator<Item = u8>,
) {
    let text: String = bytes.map(pc_glyph).collect();
    emit(OperandKind::Punctuation, " ;");
    emit(OperandKind::Comment, &format!("'{text}'"));
}
