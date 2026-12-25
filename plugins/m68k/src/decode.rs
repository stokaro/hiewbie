//! Instructions of the Motorola 68000, 68010, 68020, 68030, 68040 and CPU32 in
//! Motorola syntax, written from the M68000 Family Programmer's Reference
//! Manual (M68000PM/AD) and the CPU32 Reference Manual.
//!
//! The decoder knows the encodings of all these processors. An encoding that
//! the selected processor lacks is unknown, and one that no processor of the
//! family has is undefined.

use hiewbie_decoder_guest::{Code, Instruction};

// The paths also hold where another crate includes this file.
#[path = "ea.rs"]
mod ea;
#[path = "float.rs"]
mod float;
#[path = "integer.rs"]
mod integer;
#[path = "system.rs"]
mod system;
#[path = "text.rs"]
mod text;

use text::Insn;

/// The processors, one bit for each `cpu=` line of the manifest. Bit 0 is the
/// 68000, which lacks everything that the other constants name.
const M68010: u8 = 2;
const M68020: u8 = 4;
const M68030: u8 = 8;
const M68040: u8 = 16;
const CPU32: u8 = 32;
/// The 68020 and its successors, which CPU32 is not.
const FROM_68020: u8 = M68020 | M68030 | M68040;
/// What the 68020 added and CPU32 took over.
const LONG: u8 = FROM_68020 | CPU32;
/// What the 68010 added.
const FROM_68010: u8 = M68010 | LONG;
/// The number of the `cpu=` lines.
const PROFILES: usize = 6;
/// The processors of all `cpu=` lines.
const EVERY: u8 = (1 << PROFILES) - 1;

/// The values of `format` for ELF and Mach-O files.
const ELF: i32 = 1;
const MACH_O: i32 = 3;
/// The bits of the ELF flags that name the architecture.
const EF_M68K_ARCH: u32 = 0x0381_0000;
const EF_M68K_M68000: u32 = 0x0100_0000;
const EF_M68K_CPU32: u32 = 0x0081_0000;
const EF_M68K_FIDO: u32 = 0x0200_0000;
/// The bits of the ELF flags that only ColdFire code has.
const EF_M68K_COLDFIRE: u32 = 0x800f;
/// The Mach-O subtype of code for the 68030 alone.
const CPU_SUBTYPE_MC68030_ONLY: i32 = 3;
/// No code of this decoder is in the file.
const ABSENT: i32 = -2;

/// The profile for a file that a `machine=` line claims. The `machine=` lines
/// name the profile for a header that says nothing.
pub fn profile(format: i32, subtype: i32, flags: u32, _layout: i32) -> i32 {
    match format {
        ELF => match flags & EF_M68K_ARCH {
            EF_M68K_M68000 => 0,
            // Fido is a CPU32 with some instructions less and more.
            EF_M68K_CPU32 | EF_M68K_FIDO => 5,
            _ if flags & EF_M68K_COLDFIRE != 0 => ABSENT,
            _ => -1,
        },
        MACH_O if subtype == CPU_SUBTYPE_MC68030_ONLY => 3,
        _ => -1,
    }
}

/// Why the bytes are not an instruction of the selected processor.
#[derive(Clone, Copy, Debug)]
enum Fail {
    Truncated,
    /// Another processor of the family has the encoding.
    Unknown,
    /// No processor of the family has the encoding.
    Undefined,
}

type Decoded = Result<Insn, Fail>;

/// The words of one instruction and the processor that reads them.
struct Stream<'a> {
    bytes: &'a [u8],
    at: usize,
    address: u32,
    cpu: u8,
    /// The processors that have all parts of the instruction so far.
    having: u8,
}

impl Stream<'_> {
    /// The next word. The processors of the family are big-endian.
    fn word(&mut self) -> Result<u16, Fail> {
        let bytes = self
            .bytes
            .get(self.at..)
            .and_then(<[u8]>::first_chunk)
            .ok_or(Fail::Truncated)?;
        self.at += 2;
        Ok(u16::from_be_bytes(*bytes))
    }

    fn long(&mut self) -> Result<u32, Fail> {
        Ok(u32::from(self.word()?) << 16 | u32::from(self.word()?))
    }

    /// An immediate operand of 1, 2, 4, 8 or 12 bytes. A byte is the low half
    /// of a word.
    fn immediate(&mut self, bytes: u32) -> Result<u128, Fail> {
        if bytes == 1 {
            return Ok(u128::from(self.word()? & 0xff));
        }
        let mut value = 0;
        for _ in 0..bytes / 2 {
            value = value << 16 | u128::from(self.word()?);
        }
        Ok(value)
    }

    /// The address of the next extension word.
    fn here(&self) -> u32 {
        self.address.wrapping_add(self.at as u32)
    }

    /// The instruction has a part that only `processors` have, a set that is
    /// empty for an encoding that none of them has. Fail when no processor has
    /// all parts. The decoder reads on when the selected processor lacks a
    /// part, because a later field can show that no processor has the encoding.
    fn need(&mut self, processors: u8) -> Result<(), Fail> {
        self.having &= processors;
        if self.having == 0 {
            Err(Fail::Undefined)
        } else {
            Ok(())
        }
    }
}

pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let position = code
        .profile
        .filter(|position| *position < PROFILES)
        .unwrap_or(0);
    let mut stream = Stream {
        bytes: code.bytes,
        at: 0,
        address: code.address as u32,
        cpu: 1 << position,
        having: EVERY,
    };
    let Ok(op) = stream.word() else {
        return out.truncated(code.bytes.len());
    };
    let decoded = match op >> 12 {
        0x0 => integer::zero(&mut stream, op),
        0x1..=0x3 => integer::copy(&mut stream, op),
        0x4 => integer::miscellaneous(&mut stream, op),
        0x5 => integer::quick(&mut stream, op),
        0x6 => integer::branch(&mut stream, op),
        0x7 => integer::move_quick(op),
        0x8 | 0xc => integer::logic(&mut stream, op),
        0x9 | 0xd => integer::arithmetic(&mut stream, op),
        0xb => integer::compare(&mut stream, op),
        0xe => integer::shift(&mut stream, op),
        // The coprocessor number.
        0xf => match op >> 9 & 7 {
            0 => system::paged(&mut stream, op),
            1 => float::decode(&mut stream, op),
            2 => system::cache(&mut stream, op),
            3 => system::move16(&mut stream, op),
            4 => system::table(&mut stream, op),
            _ => Err(Fail::Undefined),
        },
        _ => Err(Fail::Undefined),
    };
    let decoded = match decoded {
        // The selected processor lacks the instruction. Its other words do not
        // matter then, also when the file cuts them.
        Ok(_) | Err(Fail::Truncated) if stream.having & stream.cpu == 0 => Err(Fail::Unknown),
        decoded => decoded,
    };
    match decoded {
        Ok(instruction) => instruction.write(stream.at, out),
        Err(Fail::Truncated) => out.truncated(code.bytes.len()),
        Err(Fail::Unknown) => out.unknown(2),
        Err(Fail::Undefined) => {
            out.undefined(2);
            match op >> 12 {
                0xa => out.reason("line A"),
                0xf => out.reason("line F"),
                _ => {}
            }
        }
    }
}
