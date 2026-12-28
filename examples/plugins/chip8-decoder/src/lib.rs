//! Example hiewbie decoder plugin, plugin ABI 2.
//!
//! The manifest line `contributes=decoder@2` adds the architecture
//! `chip8-decoder.chip8` to Code view. The editor calls `hiewbie_decode` with
//! a window of bytes and the address of its first byte, and the module answers
//! with one `I` record per instruction:
//!
//! ```text
//! I 2 ok JP #228          length, status and text
//! O 0 2 mnemonic          a span of the text, in characters
//! O 3 7 address
//! T jump 552              a static target, decimal
//! ```
//!
//! The command `listing` decodes the marked block with the same table and
//! returns ordinary view rows.
//!
//! The opcode table follows the public CHIP-8 and SUPER-CHIP 1.1 opcode
//! references. Every instruction is two bytes, high byte first. A skip moves
//! over the next two-byte instruction, so its target is the address plus 4.
//!
//! Build with `examples/plugins/build.sh`; the script packs the module and
//! `chip8-decoder.manifest` into `chip8-decoder.hxe`.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const MAX_INPUT: usize = 64 * 1024;
const MAX_OUTPUT: usize = 160 * 1024;
/// The host asks for at most 64 instructions in one call.
const MAX_BATCH: usize = 64;
/// The CHIP-8 address space has 4 KiB; a program has at most 3,584 bytes.
const MAX_LISTED: usize = 2048;
/// Where CHIP-8 loads a program.
const PROGRAM_START: u64 = 0x200;
/// The declared address width.
const ADDRESS_END: u64 = 1 << 12;

static mut INPUT: [u8; MAX_INPUT] = [0; MAX_INPUT];
static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];

#[derive(Clone, Copy, PartialEq)]
enum Profile {
    /// The original interpreter of the RCA COSMAC VIP.
    Vip,
    /// SUPER-CHIP 1.1 for the HP 48.
    SuperChip,
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    2
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_input(_len: i32) -> *mut u8 {
    addr_of_mut!(INPUT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(OUTPUT).cast()
}

/// Decode up to `count` instructions from the first `length` input bytes.
/// `decoder` is the index of the `decoder=` line and `profile` the index of
/// its `cpu=` line, or -1 for the default. A negative result refuses the call.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_decode(
    length: i32,
    address: i64,
    count: i32,
    decoder: i32,
    profile: i32,
    before: i32,
    _order: i32,
) -> i32 {
    let profile = match (decoder, profile) {
        (0, -1 | 0) => Profile::Vip,
        (0, 1) => Profile::SuperChip,
        _ => return -1,
    };
    let (Ok(length), Ok(address), Ok(count), Ok(before)) = (
        usize::try_from(length),
        u64::try_from(address),
        usize::try_from(count),
        usize::try_from(before),
    ) else {
        return -1;
    };
    // SAFETY: the host calls one export at a time, on one thread, and does
    // not touch these buffers during a call.
    let (input, output) = unsafe { (&*addr_of!(INPUT), &mut *addr_of_mut!(OUTPUT)) };
    let Some(input) = input[..length.min(MAX_INPUT)].get(before..) else {
        return -1;
    };
    let mut text = Text {
        buffer: output,
        len: 0,
    };
    let mut at = 0;
    for _ in 0..count.min(MAX_BATCH) {
        let Some(rest) = input.get(at..).filter(|rest| !rest.is_empty()) else {
            break;
        };
        let here = address.checked_add(at as u64);
        let line = decode(rest, here, profile);
        text.record(&line);
        at += line.length;
    }
    text.len as i32
}

/// Describe one row using the same two bytes the host already decoded.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_describe(
    length: i32,
    _address: i64,
    decoder: i32,
    profile: i32,
    _order: i32,
    state: i32,
    _first: i64,
) -> i32 {
    if decoder != 0 || !matches!(profile, -1..=1) || length != 2 || state != 0 {
        return 0;
    }
    // SAFETY: the host calls only one export at a time, as in hiewbie_decode.
    let (input, output) = unsafe { (&*addr_of!(INPUT), &mut *addr_of_mut!(OUTPUT)) };
    let text: &[u8] = match u16::from_be_bytes([input[0], input[1]]) {
        0x00e0 => b"Clears the display.",
        0x00ee => b"Returns to the address popped from the stack.",
        0x1000..=0x1fff => b"Jumps to the encoded address.",
        0x2000..=0x2fff => b"Saves the return address and calls the encoded address.",
        0x6000..=0x6fff => b"Copies the encoded byte into the selected register.",
        0xa000..=0xafff => b"Loads the encoded address into I.",
        _ => return 0,
    };
    output[..text.len()].copy_from_slice(text);
    text.len() as i32
}

/// The command `listing`: one row per instruction of the marked block.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(len: i32) -> i32 {
    let len = usize::try_from(len).unwrap_or(0).min(MAX_INPUT);
    // SAFETY: as in `hiewbie_decode`.
    let (input, output) = unsafe { (&*addr_of!(INPUT), &mut *addr_of_mut!(OUTPUT)) };
    let input = &input[..len];
    let mut text = Text {
        buffer: output,
        len: 0,
    };
    let mut at = 0;
    let mut listed = 0;
    while at < input.len() && listed < MAX_LISTED {
        let here = PROGRAM_START + at as u64;
        let line = decode(&input[at..], Some(here), Profile::Vip);
        text.put(b"G ");
        text.number(at as u64);
        text.put(b" ");
        text.number(line.length as u64);
        text.put(b" ");
        text.hex(here, 4);
        text.put(b"  ");
        for byte in &input[at..at + line.length] {
            text.hex(u64::from(*byte), 2);
        }
        let gap: &[u8] = if line.length == 1 { b"    " } else { b"  " };
        text.put(gap);
        text.put(line.text());
        text.put(b"\n");
        at += line.length;
        listed += 1;
    }
    if input.is_empty() {
        text.put(b"M The block is empty\n");
    } else if at < input.len() {
        text.put(b"M The first ");
        text.number(listed as u64);
        text.put(b" CHIP-8 instructions of the block\n");
    } else {
        text.put(b"M ");
        text.number(listed as u64);
        let noun: &[u8] = if listed == 1 {
            b" CHIP-8 instruction\n"
        } else {
            b" CHIP-8 instructions\n"
        };
        text.put(noun);
    }
    text.len as i32
}

#[derive(Clone, Copy)]
enum Status {
    Ok,
    Unknown,
    Truncated,
}

#[derive(Clone, Copy)]
enum Role {
    Mnemonic,
    Register,
    Immediate,
    Address,
}

#[derive(Clone, Copy)]
enum Kind {
    Jump,
    Branch,
    Call,
    Read,
}

const MAX_TEXT: usize = 24;
const MAX_SPANS: usize = 4;

/// One decoded instruction.
struct Line {
    length: usize,
    status: Status,
    text: [u8; MAX_TEXT],
    len: usize,
    spans: [(u8, u8, Role); MAX_SPANS],
    span_count: usize,
    target: Option<(Kind, u64)>,
}

impl Line {
    fn new(status: Status, length: usize) -> Self {
        Self {
            length,
            status,
            text: [0; MAX_TEXT],
            len: 0,
            spans: [(0, 0, Role::Mnemonic); MAX_SPANS],
            span_count: 0,
            target: None,
        }
    }

    fn op(mnemonic: &str) -> Self {
        let mut line = Self::new(Status::Ok, 2);
        line.part(mnemonic.as_bytes(), Role::Mnemonic);
        line
    }

    fn unknown(length: usize, status: Status) -> Self {
        let mut line = Self::new(status, length);
        line.put(b"???");
        line
    }

    fn text(&self) -> &[u8] {
        &self.text[..self.len]
    }

    fn put(&mut self, bytes: &[u8]) {
        if let Some(slot) = self.text.get_mut(self.len..self.len + bytes.len()) {
            slot.copy_from_slice(bytes);
            self.len += bytes.len();
        }
    }

    /// Add an operand, with a separator after the mnemonic and between
    /// operands, and record its span.
    fn part(&mut self, bytes: &[u8], role: Role) {
        match self.span_count {
            0 => {}
            1 => self.put(b" "),
            _ => self.put(b", "),
        }
        let start = self.len;
        self.put(bytes);
        if let Some(span) = self.spans.get_mut(self.span_count) {
            *span = (start as u8, self.len as u8, role);
            self.span_count += 1;
        }
    }

    fn reg(mut self, name: &str) -> Self {
        self.part(name.as_bytes(), Role::Register);
        self
    }

    fn v(mut self, index: u16) -> Self {
        self.part(&[b'V', HEX[usize::from(index & 15)]], Role::Register);
        self
    }

    fn number(mut self, value: u16, digits: usize, role: Role) -> Self {
        let mut bytes = [b'#'; 4];
        for (position, slot) in bytes[1..=digits].iter_mut().enumerate() {
            let shift = 4 * (digits - 1 - position);
            *slot = HEX[usize::from(value >> shift & 15)];
        }
        self.part(&bytes[..=digits], role);
        self
    }

    fn byte(self, value: u16) -> Self {
        self.number(value & 0xff, 2, Role::Immediate)
    }

    fn nibble(self, value: u16) -> Self {
        self.number(value & 15, 1, Role::Immediate)
    }

    fn address(self, value: u16) -> Self {
        self.number(value & 0xfff, 3, Role::Address)
    }

    fn target(mut self, kind: Kind, address: Option<u64>) -> Self {
        self.target = address
            .filter(|address| *address < ADDRESS_END)
            .map(|address| (kind, address));
        self
    }

    /// A skip passes over the next instruction.
    fn skip(self, here: Option<u64>) -> Self {
        let next = here.and_then(|here| here.checked_add(4));
        self.target(Kind::Branch, next)
    }
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// Decode the instruction at the start of `bytes`, which is not empty.
fn decode(bytes: &[u8], here: Option<u64>, profile: Profile) -> Line {
    let [high, low, ..] = *bytes else {
        return Line::unknown(1, Status::Truncated);
    };
    let word = u16::from(high) << 8 | u16::from(low);
    let x = word >> 8 & 15;
    let y = word >> 4 & 15;
    let n = word & 15;
    let kk = word & 0xff;
    let nnn = word & 0xfff;
    let schip = profile == Profile::SuperChip;
    match (word >> 12, x, y, n) {
        (0, 0, 0xe, 0) => Line::op("CLS"),
        (0, 0, 0xe, 0xe) => Line::op("RET"),
        (0, 0, 0xc, _) if schip => Line::op("SCD").nibble(n),
        (0, 0, 0xf, 0xb) if schip => Line::op("SCR"),
        (0, 0, 0xf, 0xc) if schip => Line::op("SCL"),
        (0, 0, 0xf, 0xd) if schip => Line::op("EXIT"),
        (0, 0, 0xf, 0xe) if schip => Line::op("LOW"),
        (0, 0, 0xf, 0xf) if schip => Line::op("HIGH"),
        // A routine in the machine code of the host computer, not CHIP-8.
        (0, ..) => Line::op("SYS").address(nnn),
        (1, ..) => Line::op("JP")
            .address(nnn)
            .target(Kind::Jump, Some(u64::from(nnn))),
        (2, ..) => Line::op("CALL")
            .address(nnn)
            .target(Kind::Call, Some(u64::from(nnn))),
        (3, ..) => Line::op("SE").v(x).byte(kk).skip(here),
        (4, ..) => Line::op("SNE").v(x).byte(kk).skip(here),
        (5, _, _, 0) => Line::op("SE").v(x).v(y).skip(here),
        (6, ..) => Line::op("LD").v(x).byte(kk),
        (7, ..) => Line::op("ADD").v(x).byte(kk),
        (8, _, _, 0) => Line::op("LD").v(x).v(y),
        (8, _, _, 1) => Line::op("OR").v(x).v(y),
        (8, _, _, 2) => Line::op("AND").v(x).v(y),
        (8, _, _, 3) => Line::op("XOR").v(x).v(y),
        (8, _, _, 4) => Line::op("ADD").v(x).v(y),
        (8, _, _, 5) => Line::op("SUB").v(x).v(y),
        // SUPER-CHIP shifts Vx in place; the VIP shifts Vy into Vx.
        (8, _, _, 6) if schip => Line::op("SHR").v(x),
        (8, _, _, 6) => Line::op("SHR").v(x).v(y),
        (8, _, _, 7) => Line::op("SUBN").v(x).v(y),
        (8, _, _, 0xe) if schip => Line::op("SHL").v(x),
        (8, _, _, 0xe) => Line::op("SHL").v(x).v(y),
        (9, _, _, 0) => Line::op("SNE").v(x).v(y).skip(here),
        (0xa, ..) => Line::op("LD")
            .reg("I")
            .address(nnn)
            .target(Kind::Read, Some(u64::from(nnn))),
        // SUPER-CHIP 1.1 adds Vx, where x is the high digit of the address.
        (0xb, ..) if schip => Line::op("JP").v(x).address(nnn),
        (0xb, ..) => Line::op("JP").reg("V0").address(nnn),
        (0xc, ..) => Line::op("RND").v(x).byte(kk),
        (0xd, ..) => Line::op("DRW").v(x).v(y).nibble(n),
        (0xe, _, 9, 0xe) => Line::op("SKP").v(x).skip(here),
        (0xe, _, 0xa, 1) => Line::op("SKNP").v(x).skip(here),
        (0xf, _, 0, 7) => Line::op("LD").v(x).reg("DT"),
        (0xf, _, 0, 0xa) => Line::op("LD").v(x).reg("K"),
        (0xf, _, 1, 5) => Line::op("LD").reg("DT").v(x),
        (0xf, _, 1, 8) => Line::op("LD").reg("ST").v(x),
        (0xf, _, 1, 0xe) => Line::op("ADD").reg("I").v(x),
        (0xf, _, 2, 9) => Line::op("LD").reg("F").v(x),
        (0xf, _, 3, 0) if schip => Line::op("LD").reg("HF").v(x),
        (0xf, _, 3, 3) => Line::op("LD").reg("B").v(x),
        (0xf, _, 5, 5) => Line::op("LD").reg("[I]").v(x),
        (0xf, _, 6, 5) => Line::op("LD").v(x).reg("[I]"),
        (0xf, _, 7, 5) if schip => Line::op("LD").reg("R").v(x),
        (0xf, _, 8, 5) if schip => Line::op("LD").v(x).reg("R"),
        _ => Line::unknown(2, Status::Unknown),
    }
}

struct Text<'a> {
    buffer: &'a mut [u8],
    len: usize,
}

impl Text<'_> {
    fn put(&mut self, bytes: &[u8]) {
        if let Some(slot) = self.buffer.get_mut(self.len..self.len + bytes.len()) {
            slot.copy_from_slice(bytes);
            self.len += bytes.len();
        }
    }

    /// The `I`, `O`, and `T` records of one instruction.
    fn record(&mut self, line: &Line) {
        self.put(b"I ");
        self.number(line.length as u64);
        // Without text, the host shows the bytes of the instruction.
        let status: &[u8] = match line.status {
            Status::Ok => b" ok ",
            Status::Unknown => b" unknown",
            Status::Truncated => b" truncated",
        };
        self.put(status);
        if let Status::Ok = line.status {
            self.put(line.text());
        }
        self.put(b"\n");
        for &(start, end, role) in &line.spans[..line.span_count] {
            self.put(b"O ");
            self.number(u64::from(start));
            self.put(b" ");
            self.number(u64::from(end));
            let role: &[u8] = match role {
                Role::Mnemonic => b" mnemonic\n",
                Role::Register => b" register\n",
                Role::Immediate => b" immediate\n",
                Role::Address => b" address\n",
            };
            self.put(role);
        }
        if let Some((kind, address)) = line.target {
            let kind: &[u8] = match kind {
                Kind::Jump => b"T jump ",
                Kind::Branch => b"T branch ",
                Kind::Call => b"T call ",
                Kind::Read => b"T read ",
            };
            self.put(kind);
            self.number(address);
            self.put(b"\n");
        }
    }

    fn number(&mut self, mut value: u64) {
        let mut digits = [0; 20];
        let mut first = digits.len();
        loop {
            first -= 1;
            digits[first] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        self.put(&digits[first..]);
    }

    fn hex(&mut self, value: u64, digits: u32) {
        for index in (0..digits).rev() {
            self.put(&[HEX[(value >> (4 * index) & 15) as usize]]);
        }
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
