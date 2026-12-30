//! The guest side of `decoder@2` (ADR 0015) for instruction set plugins.
//!
//! A plugin gives [`decoder_exports!`] a function that decodes one
//! instruction. The crate walks the window, writes the records of the reply
//! and keeps the limits of the host. It has no unsafe code; the exports of
//! the macro belong to the plugin crate.

#![no_std]

/// The host asks for at most this many instructions in one call.
pub const MAX_BATCH: usize = 64;
/// The longest instruction that a manifest can declare.
pub const MAX_LENGTH: usize = 32;
/// The largest window: a full batch and the bytes in front of it, those of `context=` included.
pub const MAX_INPUT: usize = (MAX_BATCH + 1) * MAX_LENGTH;
/// Room for a full batch of the longest rows.
pub const MAX_OUTPUT: usize = 64 * 1024;
/// The host accepts at most this much text for one instruction.
pub const MAX_TEXT: usize = 80;
const MAX_SPANS: usize = 16;
const MAX_TARGETS: usize = 8;

/// The arguments of `hiewbie_decode`.
#[derive(Clone, Copy, Debug)]
pub struct Call {
    pub length: i32,
    pub address: i64,
    pub count: i32,
    pub profile: i32,
    pub before: i32,
    pub order: i32,
}

/// The bytes of one instruction and what is known about them.
#[derive(Clone, Copy, Debug)]
pub struct Code<'a> {
    /// The window from the instruction on; never empty.
    pub bytes: &'a [u8],
    /// The bytes in front of the instruction, as far as they are known.
    pub before: &'a [u8],
    /// The length of the instruction in front, when the same call decoded it.
    /// An instruction set with several lengths cannot always tell it from the
    /// bytes.
    pub previous: Option<usize>,
    pub address: u64,
    /// The position of the selected `cpu=` line, or `None`.
    pub profile: Option<usize>,
    pub big_endian: bool,
}

impl Code<'_> {
    /// The 16-bit unit at `offset` in the byte order of the data.
    pub fn half(&self, offset: usize) -> Option<u16> {
        let bytes = self.bytes.get(offset..)?.first_chunk()?;
        Some(if self.big_endian {
            u16::from_be_bytes(*bytes)
        } else {
            u16::from_le_bytes(*bytes)
        })
    }

    /// The 32-bit unit at `offset` in the byte order of the data.
    pub fn word(&self, offset: usize) -> Option<u32> {
        let bytes = self.bytes.get(offset..)?.first_chunk()?;
        Some(if self.big_endian {
            u32::from_be_bytes(*bytes)
        } else {
            u32::from_le_bytes(*bytes)
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Ok,
    /// The architecture leaves the encoding undefined or makes it invalid.
    Undefined,
    /// The decoder has no instruction with this encoding.
    Unknown,
    /// The window ends inside the instruction.
    Truncated,
}

/// When an instruction in the delay slot of a branch runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Slot {
    /// Always, before the branch takes effect.
    Always,
    /// Only when the branch is taken.
    Conditional,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Mnemonic,
    Register,
    Immediate,
    Address,
}

impl Role {
    const fn name(self) -> &'static str {
        match self {
            Self::Mnemonic => "mnemonic",
            Self::Register => "register",
            Self::Immediate => "immediate",
            Self::Address => "address",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Jump,
    Branch,
    Call,
    Read,
    Write,
    /// The address of a pointer to code.
    Vector,
}

impl Kind {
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
}

/// One decoded instruction. A decoder sets the length and status and writes
/// the text from left to right.
#[derive(Clone, Debug)]
pub struct Instruction {
    length: usize,
    status: Status,
    slot: Option<Slot>,
    operands: bool,
    text: [u8; MAX_TEXT],
    text_len: usize,
    spans: [(u8, u8, Role); MAX_SPANS],
    span_count: usize,
    targets: [(Kind, u64); MAX_TARGETS],
    target_count: usize,
}

impl Default for Instruction {
    fn default() -> Self {
        Self::new()
    }
}

impl Instruction {
    pub const fn new() -> Self {
        Self {
            length: 0,
            status: Status::Unknown,
            slot: None,
            operands: false,
            text: [0; MAX_TEXT],
            text_len: 0,
            spans: [(0, 0, Role::Mnemonic); MAX_SPANS],
            span_count: 0,
            targets: [(Kind::Jump, 0); MAX_TARGETS],
            target_count: 0,
        }
    }

    pub const fn length(&self) -> usize {
        self.length
    }

    pub const fn status(&self) -> Status {
        self.status
    }

    /// The delay slot that the instruction is in.
    pub const fn slot(&self) -> Option<Slot> {
        self.slot
    }

    pub fn text(&self) -> &str {
        self.text
            .get(..self.text_len)
            .and_then(|text| core::str::from_utf8(text).ok())
            .unwrap_or_default()
    }

    pub fn targets(&self) -> &[(Kind, u64)] {
        self.targets.get(..self.target_count).unwrap_or_default()
    }

    fn clear(&mut self) {
        self.length = 0;
        self.status = Status::Unknown;
        self.slot = None;
        self.restart();
    }

    fn restart(&mut self) {
        self.operands = false;
        self.text_len = 0;
        self.span_count = 0;
        self.target_count = 0;
    }

    /// An encoding of `length` bytes that the architecture leaves undefined or
    /// makes invalid. Use [`Self::unknown`] when that is not certain.
    pub fn undefined(&mut self, length: usize) {
        self.restart();
        self.length = length;
        self.status = Status::Undefined;
    }

    /// An encoding of `length` bytes that the decoder does not know.
    pub fn unknown(&mut self, length: usize) {
        self.restart();
        self.length = length;
        self.status = Status::Unknown;
    }

    /// The `rest` bytes of the window are the start of an instruction.
    pub fn truncated(&mut self, rest: usize) {
        self.restart();
        self.length = rest;
        self.status = Status::Truncated;
    }

    /// Say why the encoding is not an instruction, behind [`Self::undefined`]
    /// or [`Self::unknown`]. The host shows it as a comment.
    pub fn reason(&mut self, text: &str) {
        self.push(text);
    }

    /// Mark the instruction as one in a delay slot.
    pub fn in_slot(&mut self, slot: Slot) {
        self.slot = Some(slot);
    }

    /// Start the text of an instruction of `length` bytes.
    pub fn start(&mut self, length: usize, mnemonic: &str) {
        self.start_with(length, &[mnemonic]);
    }

    /// Start the text with a mnemonic of several parts.
    pub fn start_with(&mut self, length: usize, mnemonic: &[&str]) {
        self.restart();
        self.length = length;
        self.status = Status::Ok;
        let start = self.text_len;
        for part in mnemonic {
            self.push(part);
        }
        self.span(start, Role::Mnemonic);
    }

    /// Append text without a separator and without a role.
    pub fn push(&mut self, text: &str) {
        for &byte in text.as_bytes() {
            self.byte(byte);
        }
    }

    fn byte(&mut self, byte: u8) {
        if let Some(place) = self.text.get_mut(self.text_len) {
            *place = byte;
            self.text_len += 1;
        }
    }

    fn span(&mut self, start: usize, role: Role) {
        if start < self.text_len
            && let Some(place) = self.spans.get_mut(self.span_count)
        {
            *place = (start as u8, self.text_len as u8, role);
            self.span_count += 1;
        }
    }

    /// The separator in front of the next operand: a space after the
    /// mnemonic, then commas.
    pub fn separate(&mut self) {
        self.byte(if self.operands { b',' } else { b' ' });
        self.operands = true;
    }

    /// Append text with a role and without a separator.
    pub fn part(&mut self, role: Role, write: impl FnOnce(&mut Self)) {
        let start = self.text_len;
        write(self);
        self.span(start, role);
    }

    pub fn register(&mut self, name: &str) {
        self.separate();
        self.part(Role::Register, |text| text.push(name));
    }

    /// A named operand, for example a rounding mode.
    pub fn word(&mut self, name: &str) {
        self.separate();
        self.push(name);
    }

    pub fn decimal(&mut self, value: i64) {
        self.separate();
        self.part(Role::Immediate, |text| text.push_decimal(value));
    }

    /// `0x` and the digits of `value`.
    pub fn hex(&mut self, value: u64) {
        self.separate();
        self.part(Role::Immediate, |text| text.push_hex(value));
    }

    /// `offset(base)`, the memory operand of many RISC instruction sets.
    pub fn memory(&mut self, offset: i64, base: &str) {
        self.separate();
        self.part(Role::Immediate, |text| text.push_decimal(offset));
        self.push("(");
        self.part(Role::Register, |text| text.push(base));
        self.push(")");
    }

    /// The address operand of a branch, with its static target.
    pub fn branch(&mut self, kind: Kind, address: u64) {
        self.separate();
        self.part(Role::Address, |text| text.push_hex(address));
        self.target(kind, address);
    }

    pub fn target(&mut self, kind: Kind, address: u64) {
        if let Some(place) = self.targets.get_mut(self.target_count) {
            *place = (kind, address);
            self.target_count += 1;
        }
    }

    pub fn push_decimal(&mut self, value: i64) {
        if value < 0 {
            self.byte(b'-');
        }
        let (digits, start) = decimal(value.unsigned_abs());
        for &digit in digits.get(start..).unwrap_or_default() {
            self.byte(digit);
        }
    }

    pub fn push_hex(&mut self, value: u64) {
        self.push("0x");
        let digits = (67 - value.leading_zeros()).max(4) / 4;
        for digit in (0..digits).rev() {
            let digit = (value >> (4 * digit)) as u8 & 15;
            self.byte(if digit < 10 { b'0' } else { b'a' - 10 } + digit);
        }
    }
}

/// The digits of `value` and where they start.
fn decimal(mut value: u64) -> ([u8; 20], usize) {
    let mut digits = [b'0'; 20];
    let mut start = digits.len();
    while let Some(place) = start.checked_sub(1).and_then(|at| digits.get_mut(at)) {
        *place = b'0' + (value % 10) as u8;
        start -= 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    (digits, start)
}

/// Decode a window and write the reply. Returns its length, or -1 for
/// arguments that the host never gives.
pub fn reply(
    input: &[u8],
    call: Call,
    output: &mut [u8],
    decode: impl Fn(&Code<'_>, &mut Instruction),
) -> i32 {
    let (Ok(length), Ok(count), Ok(before)) = (
        usize::try_from(call.length),
        usize::try_from(call.count),
        usize::try_from(call.before),
    ) else {
        return -1;
    };
    let input = input.get(..length).unwrap_or(input);
    let mut at = before.min(input.len());
    let mut writer = Writer { output, len: 0 };
    let mut instruction = Instruction::new();
    let mut address = call.address as u64;
    let mut previous = None;
    for _ in 0..count.min(MAX_BATCH) {
        let (Some(bytes), Some(before)) = (input.get(at..), input.get(..at)) else {
            break;
        };
        if bytes.is_empty() {
            break;
        }
        instruction.clear();
        decode(
            &Code {
                bytes,
                before,
                previous,
                address,
                profile: usize::try_from(call.profile).ok(),
                big_endian: call.order == 1,
            },
            &mut instruction,
        );
        if instruction.length == 0 || instruction.length > bytes.len() {
            instruction.truncated(bytes.len().min(MAX_LENGTH));
        }
        let complete = writer.len;
        if !writer.instruction(&instruction) {
            writer.len = complete;
            break;
        }
        at += instruction.length;
        previous = Some(instruction.length);
        address = address.wrapping_add(instruction.length as u64);
    }
    writer.len as i32
}

struct Writer<'a> {
    output: &'a mut [u8],
    len: usize,
}

impl Writer<'_> {
    fn put(&mut self, bytes: &[u8]) -> bool {
        let end = self.len.saturating_add(bytes.len());
        match self.output.get_mut(self.len..end) {
            Some(place) => {
                place.copy_from_slice(bytes);
                self.len = end;
                true
            }
            None => false,
        }
    }

    fn number(&mut self, value: u64) -> bool {
        let (digits, start) = decimal(value);
        self.put(digits.get(start..).unwrap_or_default())
    }

    /// The records of one instruction, or false when they do not fit.
    fn instruction(&mut self, instruction: &Instruction) -> bool {
        let status: &[u8] = match instruction.status {
            Status::Ok => b" ok",
            Status::Undefined => b" undefined",
            Status::Unknown => b" unknown",
            Status::Truncated => b" truncated",
        };
        // The host accepts no slot for a truncated instruction.
        let slot: &[u8] = match instruction.slot {
            Some(Slot::Always) if instruction.status != Status::Truncated => b",slot",
            Some(Slot::Conditional) if instruction.status != Status::Truncated => {
                b",conditional-slot"
            }
            _ => b"",
        };
        let mut done = self.put(b"I ")
            && self.number(instruction.length as u64)
            && self.put(status)
            && self.put(slot);
        if !instruction.text().is_empty() {
            done = done && self.put(b" ") && self.put(instruction.text().as_bytes());
        }
        done = done && self.put(b"\n");
        for &(start, end, role) in instruction
            .spans
            .get(..instruction.span_count)
            .unwrap_or_default()
        {
            done = done
                && self.put(b"O ")
                && self.number(start.into())
                && self.put(b" ")
                && self.number(end.into())
                && self.put(b" ")
                && self.put(role.name().as_bytes())
                && self.put(b"\n");
        }
        for &(kind, address) in instruction.targets() {
            done = done
                && self.put(b"T ")
                && self.put(kind.name().as_bytes())
                && self.put(b" ")
                && self.number(address)
                && self.put(b"\n");
        }
        done
    }
}

/// The two functions of a decoder.
#[derive(Clone, Copy)]
pub struct Decoder {
    pub decode: fn(&Code<'_>, &mut Instruction),
    /// `format`, `subtype`, `flags` and `layout` of `hiewbie_profile`.
    pub profile: fn(i32, i32, u32, i32) -> i32,
}

/// The decoder at a position that the host gives, which is the position of
/// its `decoder=` line.
pub fn decoder(decoders: &[Decoder], position: i32) -> Option<Decoder> {
    decoders.get(usize::try_from(position).ok()?).copied()
}

/// The exports of a plugin. For each `decoder=` line of the manifest, in the
/// same order, it takes `decode`, a `fn(&Code, &mut Instruction)`, and
/// `profile`, a `fn(format, subtype, flags, layout) -> i32` with the
/// arguments of `hiewbie_profile`. A plugin without `machine=` lines gives
/// `decode` alone, because the host refuses `hiewbie_profile` there.
/// It can append `; batch = limit` where `limit(&[u8]) -> i32` caps the
/// number of instructions in one reply, for example at a block boundary.
#[macro_export]
macro_rules! decoder_exports {
    ($(($decode:path, $profile:path)),+ $(,)?) => {
        const DECODERS: &[$crate::Decoder] = &[$($crate::Decoder {
            decode: $decode,
            profile: $profile,
        }),+];

        #[unsafe(no_mangle)]
        pub extern "C" fn hiewbie_profile(
            decoder: i32,
            format: i32,
            _machine: i32,
            subtype: i32,
            flags: i32,
            layout: i32,
        ) -> i32 {
            $crate::decoder(DECODERS, decoder).map_or(-1, |decoder| {
                (decoder.profile)(format, subtype, flags as u32, layout)
            })
        }

        $crate::decoder_exports!(@shared);
    };
    ($($decode:path),+ $(,)? $(; batch = $limit:path)?) => {
        const DECODERS: &[$crate::Decoder] = &[$($crate::Decoder {
            decode: $decode,
            profile: |_, _, _, _| -1,
        }),+];

        $crate::decoder_exports!(@shared $($limit)?);
    };
    (@shared $($limit:path)?) => {
        static mut INPUT: [u8; $crate::MAX_INPUT] = [0; $crate::MAX_INPUT];
        static mut OUTPUT: [u8; $crate::MAX_OUTPUT] = [0; $crate::MAX_OUTPUT];

        #[unsafe(no_mangle)]
        pub extern "C" fn hiewbie_abi() -> i32 {
            2
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn hiewbie_input(_length: i32) -> *mut u8 {
            core::ptr::addr_of_mut!(INPUT).cast()
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn hiewbie_output() -> *const u8 {
            core::ptr::addr_of!(OUTPUT).cast()
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn hiewbie_analyze(_length: i32) -> i32 {
            0
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn hiewbie_decode(
            length: i32,
            address: i64,
            count: i32,
            decoder: i32,
            profile: i32,
            before: i32,
            order: i32,
        ) -> i32 {
            let Some(decoder) = $crate::decoder(DECODERS, decoder) else {
                return -1;
            };
            // SAFETY: the host calls one export at a time, on one thread, and
            // does not touch these buffers during a call.
            let (input, output) = unsafe {
                (
                    &*core::ptr::addr_of!(INPUT),
                    &mut *core::ptr::addr_of_mut!(OUTPUT),
                )
            };
            $(
                let Some(window) = input.get(before as usize..length as usize) else {
                    return -1;
                };
                let count = count.min($limit(window));
            )?
            $crate::reply(
                input,
                $crate::Call {
                    length,
                    address,
                    count,
                    profile,
                    before,
                    order,
                },
                output,
                decoder.decode,
            )
        }

        #[panic_handler]
        fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
            core::arch::wasm32::unreachable()
        }
    };
}

mod records;
pub use records::{
    MAX_RECORD_INPUT, MAX_STATE, Record, RecordCall, configured, decode_records, refused, state,
};

#[cfg(test)]
mod tests {
    use super::*;

    extern crate std;
    use std::{string::String, vec};

    const CALL: Call = Call {
        length: 0,
        address: 0x1000,
        count: 64,
        profile: -1,
        before: 0,
        order: 0,
    };

    fn run(input: &[u8], call: Call, size: usize) -> String {
        let mut output = vec![0; size];
        let length = reply(input, call, &mut output, |code, out| {
            let Some(word) = code.half(0) else {
                return out.truncated(code.bytes.len());
            };
            match word {
                0xfffd => {
                    out.undefined(2);
                    return out.reason("reserved");
                }
                0xffff => return out.unknown(2),
                0xfffe => return out.undefined(2),
                _ => {}
            }
            out.start_with(2, &["b", ".n"]);
            out.register("r1");
            out.memory(-8, "sp");
            out.branch(Kind::Branch, code.address + u64::from(word));
            match code.before.last() {
                Some(1) => out.in_slot(Slot::Always),
                Some(2) => out.in_slot(Slot::Conditional),
                _ => {}
            }
        });
        String::from_utf8(output[..usize::try_from(length).unwrap()].to_vec()).unwrap()
    }

    #[test]
    fn a_reply_has_the_records_of_each_instruction() {
        let input = [0, 1, 0x10, 0, 0xff, 0xff, 7];
        let call = Call {
            length: 7,
            before: 2,
            ..CALL
        };
        assert_eq!(
            run(&input, call, 1024),
            "I 2 ok,slot b.n r1,-8(sp),0x1010\n\
             O 0 3 mnemonic\nO 4 6 register\nO 7 9 immediate\nO 10 12 register\n\
             O 14 20 address\nT branch 4112\n\
             I 2 unknown\n\
             I 1 truncated\n"
        );
        let big = Call {
            length: 2,
            order: 1,
            ..CALL
        };
        assert!(run(&input, big, 1024).contains("T branch 4097\n"));
        let call = Call {
            length: 6,
            before: 2,
            ..CALL
        };
        let reply = run(&[0, 2, 0x10, 0, 0xfe, 0xff], call, 1024);
        assert!(reply.starts_with("I 2 ok,conditional-slot b.n "), "{reply}");
        assert!(reply.ends_with("\nI 2 undefined\n"), "{reply}");
        let call = Call { length: 2, ..CALL };
        assert_eq!(run(&[0xfd, 0xff], call, 1024), "I 2 undefined reserved\n");
    }

    #[test]
    fn a_full_output_ends_after_a_complete_instruction() {
        let input = [0; 32];
        let call = Call { length: 32, ..CALL };
        let one = run(&input, Call { count: 1, ..call }, 1024).len();
        assert_eq!(run(&input, call, 2 * one + 5).len(), 2 * one);
        assert_eq!(run(&input, call, 1).len(), 0);
        assert_eq!(
            reply(&input, Call { length: -1, ..CALL }, &mut [], |_, _| ()),
            -1
        );
    }

    #[test]
    fn numbers_and_long_text_stay_in_bounds() {
        let mut out = Instruction::new();
        out.start(4, "li");
        out.decimal(i64::MIN);
        out.hex(0);
        out.hex(u64::MAX);
        assert_eq!(out.text(), "li -9223372036854775808,0x0,0xffffffffffffffff");
        for _ in 0..200 {
            out.register("r");
            out.target(Kind::Read, 1);
        }
        assert_eq!((out.text().len(), out.targets().len()), (MAX_TEXT, 8));
        assert_eq!(out.span_count, MAX_SPANS);
    }
}
