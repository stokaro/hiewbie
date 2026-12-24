//! SuperH instructions in the syntax of GNU objdump, written from the Renesas
//! software manuals of the SH-2A, SH-3, SH3-DSP and SH-4A.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role, Slot};

// The paths also hold where another crate includes this file.
#[path = "dsp.rs"]
mod dsp;
#[path = "table.rs"]
mod table;

use table::{DSP, SH2A};

pub const REGISTERS: [&str; 16] = [
    "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "r13", "r14",
    "r15",
];
const BANKED: [&str; 8] = [
    "r0_bank", "r1_bank", "r2_bank", "r3_bank", "r4_bank", "r5_bank", "r6_bank", "r7_bank",
];
const SINGLE: [&str; 16] = [
    "fr0", "fr1", "fr2", "fr3", "fr4", "fr5", "fr6", "fr7", "fr8", "fr9", "fr10", "fr11", "fr12",
    "fr13", "fr14", "fr15",
];
const DOUBLE: [&str; 8] = ["dr0", "dr2", "dr4", "dr6", "dr8", "dr10", "dr12", "dr14"];
const VECTOR: [&str; 4] = ["fv0", "fv4", "fv8", "fv12"];

/// The value of `format` for ELF files.
const ELF: i32 = 1;
/// The bits of the ELF flags with the processor.
const EF_SH_MACH: u32 = 0x1f;
/// No code of this decoder is in the file.
const ABSENT: i32 = -2;

/// The profile for a file that a `machine=` line claims. The flags of an ELF
/// file name the processor. The `machine=` lines name the profile of a PE
/// image.
pub fn profile(format: i32, _subtype: i32, flags: u32, _layout: i32) -> i32 {
    if format != ELF {
        return -1;
    }
    match flags & EF_SH_MACH {
        1 => 9,
        2 => 8,
        3 | 20 => 4,
        4 => 7,
        // The SH4AL-DSP extends the SH3-DSP.
        5 | 6 => 3,
        8 => 2,
        9 | 16 | 18 => 1,
        // SHmedia, another instruction set.
        10 => ABSENT,
        11 => 6,
        13 | 19 => 5,
        // Code for the SH-2A and for an SH-3 or SH-4.
        21 | 23 => 1,
        22 => 4,
        24 => 2,
        // The SH-4A, or no processor: the newest one.
        _ => 0,
    }
}

/// The bits of `value` from `low`, `count` of them.
fn bits(value: u16, low: u32, count: u32) -> u16 {
    value >> low & ((1 << count) - 1)
}

fn name(names: &[&'static str], number: u16) -> &'static str {
    names.get(usize::from(number)).copied().unwrap_or_default()
}

pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let processor = 1 << code.profile.unwrap_or(0).min(15);
    let Some(unit) = code.half(0) else {
        return out.truncated(code.bytes.len());
    };
    let slot = in_slot(code, processor);
    let mut row = Row {
        unit,
        distance: 0,
        address: code.address,
        slot,
        out,
    };
    if !is_long(unit, processor) {
        if processor & DSP != 0 && unit >> 12 == 15 {
            dsp::transfer(unit, row.out);
        } else {
            row.short(processor);
        }
    } else if let Some(second) = code.half(2) {
        if processor & DSP != 0 {
            dsp::parallel(unit, second, row.out);
        } else {
            row.long(second);
        }
    } else {
        row.out.truncated(code.bytes.len());
    }
    // `bt.s` and `bf.s` run the slot also when they are not taken.
    if slot {
        out.in_slot(Slot::Always);
    }
}

/// Whether `unit` starts a 32-bit instruction.
fn is_long(unit: u16, processor: u16) -> bool {
    (processor & DSP != 0 && unit >> 10 == 0x3e)
        || (processor & SH2A != 0
            && (unit & 0xf00e == 0 || unit & 0xf00f == 0x3001 || unit & 0xf08f == 0x3009))
}

/// Whether the instruction stands behind a delayed branch.
fn in_slot(code: &Code<'_>, processor: u16) -> bool {
    let half = |back: usize| {
        let at = code.before.len().checked_sub(back)?;
        let bytes = code.before.get(at..)?.first_chunk()?;
        Some(if code.big_endian {
            u16::from_be_bytes(*bytes)
        } else {
            u16::from_le_bytes(*bytes)
        })
    };
    // Without a known length the unit counts as the second half of an
    // instruction when the one in front of it can start a 32-bit one.
    let second = match code.previous {
        Some(length) => length == 4,
        None => half(4).is_some_and(|unit| is_long(unit, processor)),
    };
    !second && half(2).is_some_and(|unit| delays(unit, processor))
}

fn delays(unit: u16, processor: u16) -> bool {
    find(unit, processor).is_some_and(|row| {
        matches!(
            row.2,
            "bra" | "braf" | "bsr" | "bsrf" | "bt.s" | "bf.s" | "jmp" | "jsr" | "rts" | "rte"
        )
    })
}

/// The row of a 16-bit instruction.
fn find(unit: u16, processor: u16) -> Option<&'static table::Row> {
    let start = table::ROWS.partition_point(|row| row.1 >> 12 < unit >> 12);
    table::ROWS
        .get(start..)?
        .iter()
        .take_while(|row| row.1 >> 12 == unit >> 12)
        .find(|row| unit & row.0 == row.1 && row.4 & processor != 0)
}

struct Row<'a> {
    unit: u16,
    /// The scaled distance of a 32-bit instruction.
    distance: i64,
    address: u64,
    slot: bool,
    out: &'a mut Instruction,
}

impl Row<'_> {
    fn short(&mut self, processor: u16) {
        // The SH-2A has 32-bit instructions in place of these.
        let Some(&(_, _, name, operands, _)) = find(self.unit, processor) else {
            // The manuals name this code as the undefined instruction.
            return if self.unit == 0xfffd {
                self.out.undefined(2)
            } else {
                self.out.unknown(2)
            };
        };
        self.out.start(2, name);
        self.operands(operands);
    }

    /// The 32-bit instructions of the SH-2A.
    fn long(&mut self, second: u16) {
        let high = usize::from(second >> 12);
        let distance = i64::from(bits(second, 0, 12));
        if self.unit >> 12 == 0 {
            let value = i32::from(bits(self.unit, 4, 4) << 12) << 16;
            let value = value >> 12 | i32::from(second);
            if self.unit & 1 == 0 {
                self.out.start(4, "movi20");
                self.number(value.into());
            } else {
                self.out.start(4, "movi20s");
                self.number(i64::from(value) << 8);
            }
            self.operands(",n");
        } else if self.unit & 0xf == 1 {
            let Some(&(name, operands, scale)) = table::WIDE.get(high) else {
                return self.out.unknown(4);
            };
            self.distance = distance * i64::from(scale);
            self.out.start(4, name);
            self.operands(operands);
        } else {
            let name = table::BITS.get(high).copied().unwrap_or_default();
            if name.is_empty() {
                return self.out.unknown(4);
            }
            self.distance = distance;
            self.out.start(4, name);
            // The bit number is where the second register of others is.
            self.number(bits(self.unit, 4, 3).into());
            self.operands(",@(d,n)");
        }
    }

    /// An immediate operand with its sign.
    fn number(&mut self, value: i64) {
        if self.out.text().bytes().all(|byte| byte != b' ') {
            self.out.push(" ");
        }
        self.immediate(value);
    }

    fn immediate(&mut self, value: i64) {
        self.out.part(Role::Immediate, |text| {
            text.push("#");
            text.push_decimal(value);
        });
    }

    fn offset(&mut self, value: i64) {
        self.out
            .part(Role::Immediate, |text| text.push_decimal(value));
    }

    fn register(&mut self, name: &str) {
        self.out.part(Role::Register, |text| text.push(name));
    }

    /// The address operand of a branch, a load or a loop.
    fn reference(&mut self, kind: Kind, base: u64, distance: i64) {
        let address = base.wrapping_add_signed(distance) & 0xffff_ffff;
        self.out.part(Role::Address, |text| text.push_hex(address));
        self.out.target(kind, address);
    }

    /// Data behind the code, relative to this instruction. In a delay slot the
    /// program counter is already that of the branch target.
    fn literal(&mut self, base: u64, distance: i64) {
        if self.slot {
            self.out.push("@(");
            self.offset(distance);
            self.out.push(",");
            self.register("pc");
            self.out.push(")");
        } else {
            self.reference(Kind::Read, base, distance);
        }
    }

    /// The operands of a row. A name in braces is a register, and these
    /// letters and digits are fields. Every other character stands for itself.
    ///
    /// - `n`, `m`: a general register from bit 8 or 4; `k`: a banked one;
    /// - `N`, `M`: a single-precision register, `D`: a double-precision one;
    /// - `V`, `v`: a vector register from bit 10 or 8;
    /// - `i`, `u`, `b`: a signed or unsigned 8-bit number, a bit number;
    /// - `1`, `2`, `4`: a 4-bit distance in bytes, words or long words;
    /// - `x`, `y`, `t`: an 8-bit distance in the same units;
    /// - `d`: the distance of a 32-bit instruction;
    /// - `W`, `L`: the address of a word or long word behind the code;
    /// - `B`, `J`, `C`: the target of a branch, a jump or a call.
    fn operands(&mut self, operands: &str) {
        let unit = self.unit;
        let next = self.address.wrapping_add(4);
        let byte = i64::from(unit & 0xff);
        let near = i64::from(unit as i8) * 2;
        let far = i64::from((unit << 4) as i16 >> 4) * 2;
        if !operands.is_empty() && !operands.starts_with(',') {
            self.out.push(" ");
        }
        let mut rest = operands;
        while let Some(letter) = rest.chars().next() {
            if letter == '{'
                && let Some((name, tail)) = rest.get(1..).and_then(|rest| rest.split_once('}'))
            {
                self.register(name);
                rest = tail;
                continue;
            }
            let (literal, tail) = rest.split_at(letter.len_utf8());
            rest = tail;
            match letter {
                'n' => self.register(name(&REGISTERS, bits(unit, 8, 4))),
                'm' => self.register(name(&REGISTERS, bits(unit, 4, 4))),
                'k' => self.register(name(&BANKED, bits(unit, 4, 3))),
                'N' => self.register(name(&SINGLE, bits(unit, 8, 4))),
                'M' => self.register(name(&SINGLE, bits(unit, 4, 4))),
                'D' => self.register(name(&DOUBLE, bits(unit, 9, 3))),
                'V' => self.register(name(&VECTOR, bits(unit, 10, 2))),
                'v' => self.register(name(&VECTOR, bits(unit, 8, 2))),
                'i' => self.immediate(i64::from(unit as i8)),
                'u' => self.immediate(byte),
                'b' => self.immediate(byte & 7),
                '1' => self.offset(byte & 15),
                '2' => self.offset((byte & 15) * 2),
                '4' => self.offset((byte & 15) * 4),
                'x' => self.offset(byte),
                'y' => self.offset(byte * 2),
                't' => self.offset(byte * 4),
                'd' => self.offset(self.distance),
                'W' => self.literal(next, byte * 2),
                'L' => self.literal(next & !3, byte * 4),
                'B' => self.reference(Kind::Branch, next, near),
                'J' => self.reference(Kind::Jump, next, far),
                'C' => self.reference(Kind::Call, next, far),
                _ => self.out.push(literal),
            }
        }
    }
}
