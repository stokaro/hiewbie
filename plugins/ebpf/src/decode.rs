//! eBPF instructions in the syntax of llvm-objdump, written from RFC 9669.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

/// The number of the newest processor version. The `cpu=` lines of the
/// manifest count down from it.
const NEWEST: usize = 4;
/// Instructions, and the distances of jumps, are in units of this length.
const SLOT: usize = 8;

/// eBPF files do not name the processor version.
pub fn profile(format: i32, _subtype: i32, _flags: u32, _layout: i32) -> i32 {
    match format {
        1 => 0,
        _ => -1,
    }
}

pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let wide = code.bytes.first() == Some(&0x18);
    let length = if wide { 2 * SLOT } else { SLOT };
    let (Some(bytes), Some(offset), Some(immediate)) =
        (code.bytes.get(..length), code.half(2), code.word(4))
    else {
        return out.truncated(code.bytes.len().min(length));
    };
    let registers = bytes[1];
    let (high, low) = (registers >> 4, registers & 15);
    let instruction = Fields {
        opcode: bytes[0],
        to: if code.big_endian { high } else { low },
        from: if code.big_endian { low } else { high },
        offset: (offset as i16).into(),
        immediate: (immediate as i32).into(),
        next: code.address.wrapping_add(SLOT as u64),
        version: NEWEST - code.profile.unwrap_or(0).min(NEWEST - 1),
    };
    let known = match (code.word(8), code.word(12)) {
        (Some(0), Some(high)) if wide => instruction.wide(high, out),
        // The second half has a reserved field that is always zero.
        _ if wide => return out.undefined(SLOT),
        _ => instruction.basic(out),
    };
    if known.is_none() {
        out.unknown(length);
    }
}

/// `None` is an encoding without an instruction.
type Known = Option<()>;

struct Fields {
    opcode: u8,
    to: u8,
    from: u8,
    offset: i64,
    immediate: i64,
    /// The address behind the first eight bytes.
    next: u64,
    version: usize,
}

impl Fields {
    fn basic(&self, out: &mut Instruction) -> Known {
        // Most instructions have no mnemonic.
        out.start(SLOT, "");
        match self.opcode & 7 {
            0 => self.packet(out),
            1 => self.load(out),
            2 => self.store_immediate(out),
            3 => self.store(out),
            5 | 6 => self.jump(out),
            _ => self.arithmetic(out),
        }
    }

    /// Whether the fields that the instruction does not use are zero. Each
    /// flag says that it uses the field.
    fn only(&self, to: bool, from: bool, offset: bool, immediate: bool) -> Known {
        ((to || self.to == 0)
            && (from || self.from == 0)
            && (offset || self.offset == 0)
            && (immediate || self.immediate == 0))
            .then_some(())
    }

    fn since(&self, version: usize) -> Known {
        (self.version >= version).then_some(())
    }

    /// Bit 3 selects a register in place of the immediate.
    const fn reads_register(&self) -> bool {
        self.opcode & 8 != 0
    }

    fn source(&self, width: Width, out: &mut Instruction) -> Known {
        if self.reads_register() {
            register(width, self.from, out)
        } else {
            number(self.immediate, out);
            Some(())
        }
    }

    fn arithmetic(&self, out: &mut Instruction) -> Known {
        let width = if self.opcode & 7 == 7 {
            Width::Long
        } else {
            Width::Word
        };
        let source = self.reads_register();
        let operator = match (self.opcode >> 4, self.offset) {
            (0, 0) => "+=",
            (1, 0) => "-=",
            (2, 0) => "*=",
            (3, 0) => "/=",
            (3, 1) => {
                self.since(4)?;
                "s/="
            }
            (4, 0) => "|=",
            (5, 0) => "&=",
            (6, 0) => "<<=",
            (7, 0) => ">>=",
            (8, _) => return self.negate(width, out),
            (9, 0) => "%=",
            (9, 1) => {
                self.since(4)?;
                "s%="
            }
            (10, 0) => "^=",
            (11, 0) => "=",
            (11, _) => return self.convert(width, out),
            (12, 0) => "s>>=",
            (13, _) => return self.swap(width, out),
            _ => return None,
        };
        self.only(true, source, true, !source)?;
        register(width, self.to, out)?;
        out.push(" ");
        out.push(operator);
        out.push(" ");
        self.source(width, out)
    }

    fn negate(&self, width: Width, out: &mut Instruction) -> Known {
        self.only(true, false, false, false)?;
        if self.reads_register() {
            return None;
        }
        register(width, self.to, out)?;
        out.push(" = -");
        register(width, self.to, out)
    }

    /// A move that extends the sign, or one between address spaces.
    fn convert(&self, width: Width, out: &mut Instruction) -> Known {
        self.since(4)?;
        if !self.reads_register() {
            return None;
        }
        let cast = match (self.offset, width) {
            (8, _) => "(s8)",
            (16, _) => "(s16)",
            (32, Width::Long) => "(s32)",
            (1, Width::Long) => return self.cast(out),
            _ => return None,
        };
        self.only(true, true, true, false)?;
        register(width, self.to, out)?;
        out.push(" = ");
        out.push(cast);
        register(width, self.from, out)
    }

    /// An instruction of Linux that RFC 9669 does not have.
    fn cast(&self, out: &mut Instruction) -> Known {
        register(Width::Long, self.to, out)?;
        out.push(" = addr_space_cast(");
        register(Width::Long, self.from, out)?;
        for space in [self.immediate >> 16 & 0xffff, self.immediate & 0xffff] {
            out.push(", ");
            number(space, out);
        }
        out.push(")");
        Some(())
    }

    fn swap(&self, width: Width, out: &mut Instruction) -> Known {
        self.only(true, false, false, true)?;
        let name = match (width, self.reads_register()) {
            (Width::Word, false) => "le",
            (Width::Word, true) => "be",
            (Width::Long, false) => {
                self.since(4)?;
                "bswap"
            }
            (Width::Long, true) => return None,
        };
        let bits = match self.immediate {
            16 => "16 ",
            32 => "32 ",
            64 => "64 ",
            _ => return None,
        };
        register(Width::Long, self.to, out)?;
        out.push(" = ");
        out.push(name);
        out.push(bits);
        register(Width::Long, self.to, out)
    }

    fn target(&self, distance: i64) -> u64 {
        self.next.wrapping_add_signed(distance * SLOT as i64)
    }

    fn jump(&self, out: &mut Instruction) -> Known {
        match self.opcode {
            0x05 => {
                self.only(false, false, true, false)?;
                out.start(SLOT, "goto");
                out.branch(Kind::Jump, self.target(self.offset));
            }
            0x06 => {
                self.since(4)?;
                self.only(false, false, false, true)?;
                out.start(SLOT, "gotol");
                out.branch(Kind::Jump, self.target(self.immediate));
            }
            0x85 => {
                out.start(SLOT, "call");
                match self.from {
                    1 => {
                        self.only(false, true, false, true)?;
                        out.branch(Kind::Call, self.target(self.immediate));
                    }
                    // A helper function by its number, or by its BTF type.
                    0 | 2 => {
                        self.only(false, true, false, true)?;
                        out.separate();
                        number(self.immediate, out);
                    }
                    _ => return None,
                }
            }
            // LLVM and Linux have two instructions that are not in RFC 9669.
            0x8d => {
                self.only(true, false, false, false)?;
                out.start(SLOT, "callx");
                out.separate();
                register(Width::Long, self.to, out)?;
            }
            0xe5 => {
                self.since(4)?;
                self.only(false, false, true, false)?;
                out.start(SLOT, "may_goto");
                out.branch(Kind::Branch, self.target(self.offset));
            }
            0x95 => {
                self.only(false, false, false, false)?;
                out.start(SLOT, "exit");
            }
            _ => return self.compare(out),
        }
        Some(())
    }

    fn compare(&self, out: &mut Instruction) -> Known {
        let width = if self.opcode & 7 == 5 {
            Width::Long
        } else {
            self.since(3)?;
            Width::Word
        };
        let (operator, version) = match self.opcode >> 4 {
            1 => ("==", 1),
            2 => (">", 1),
            3 => (">=", 1),
            4 => ("&", 1),
            5 => ("!=", 1),
            6 => ("s>", 1),
            7 => ("s>=", 1),
            10 => ("<", 2),
            11 => ("<=", 2),
            12 => ("s<", 2),
            13 => ("s<=", 2),
            _ => return None,
        };
        self.since(version)?;
        let source = self.reads_register();
        self.only(true, source, true, !source)?;
        out.push("if ");
        register(width, self.to, out)?;
        out.push(" ");
        out.push(operator);
        out.push(" ");
        self.source(width, out)?;
        out.push(" goto");
        out.branch(Kind::Branch, self.target(self.offset));
        Some(())
    }

    /// The bits of the operation code that select a load or a store, and the
    /// size of the data.
    const fn access(&self) -> (u8, Size) {
        let size = match self.opcode >> 3 & 3 {
            0 => Size::Word,
            1 => Size::Half,
            2 => Size::Byte,
            _ => Size::Long,
        };
        (self.opcode >> 5, size)
    }

    /// The register of a load or a store. Since version 3 the smaller sizes
    /// use the 32-bit registers.
    const fn width(&self, size: Size) -> Width {
        match size {
            Size::Long => Width::Long,
            _ if self.version < 3 => Width::Long,
            _ => Width::Word,
        }
    }

    /// The deprecated instructions that read a network packet.
    fn packet(&self, out: &mut Instruction) -> Known {
        let (mode, size) = self.access();
        let indirect = match mode {
            1 => false,
            2 => true,
            _ => return None,
        };
        if matches!(size, Size::Long) {
            return None;
        }
        self.only(false, indirect, false, true)?;
        register(Width::Long, 0, out)?;
        out.push(" = *(");
        out.push(size.name(false));
        out.push(" *)skb[");
        if indirect {
            register(Width::Long, self.from, out)?;
            if self.immediate != 0 {
                distance(self.immediate, out);
            }
        } else {
            number(self.immediate, out);
        }
        out.push("]");
        Some(())
    }

    fn load(&self, out: &mut Instruction) -> Known {
        self.only(true, true, true, false)?;
        let (mode, size) = self.access();
        let (width, signed) = match (mode, size) {
            (3, _) => (self.width(size), false),
            (4, Size::Long) => return None,
            (4, _) => {
                self.since(4)?;
                (Width::Long, true)
            }
            _ => return None,
        };
        register(width, self.to, out)?;
        out.push(" = *");
        self.memory(size.name(signed), self.from, out)
    }

    fn store_immediate(&self, out: &mut Instruction) -> Known {
        self.only(true, false, true, true)?;
        let (3, size) = self.access() else {
            return None;
        };
        out.push("*");
        self.memory(size.name(false), self.to, out)?;
        out.push(" = ");
        number(self.immediate, out);
        Some(())
    }

    fn store(&self, out: &mut Instruction) -> Known {
        let (mode, size) = self.access();
        match mode {
            3 => {
                self.only(true, true, true, false)?;
                out.push("*");
                self.memory(size.name(false), self.to, out)?;
                out.push(" = ");
                register(self.width(size), self.from, out)
            }
            6 => self.atomic(size, out),
            _ => None,
        }
    }

    fn atomic(&self, size: Size, out: &mut Instruction) -> Known {
        let (exchange, compare) = match size {
            Size::Word => ("xchg32_32", "cmpxchg32_32"),
            Size::Long => ("xchg_64", "cmpxchg_64"),
            Size::Half | Size::Byte => return None,
        };
        // Version 1 has the addition only.
        if self.immediate != 0 {
            self.since(3)?;
        }
        let width = self.width(size);
        let (operator, fetch) = match self.immediate {
            0x00 => ("+=", None),
            0x40 => ("|=", None),
            0x50 => ("&=", None),
            0xa0 => ("^=", None),
            0x01 => ("", Some("atomic_fetch_add")),
            0x41 => ("", Some("atomic_fetch_or")),
            0x51 => ("", Some("atomic_fetch_and")),
            0xa1 => ("", Some("atomic_fetch_xor")),
            0xe1 => ("", Some(exchange)),
            0xf1 => ("", Some(compare)),
            _ => return None,
        };
        let Some(function) = fetch else {
            out.push("lock *");
            self.memory(size.name(false), self.to, out)?;
            out.push(" ");
            out.push(operator);
            out.push(" ");
            return register(width, self.from, out);
        };
        // The comparison uses register 0 and writes the old value to it.
        let compares = self.immediate == 0xf1;
        let result = if compares { 0 } else { self.from };
        register(width, result, out)?;
        out.push(" = ");
        out.push(function);
        out.push("(");
        if self.immediate & 0xe0 == 0xe0 {
            register(Width::Long, self.to, out)?;
            distance(self.offset, out);
        } else {
            self.memory(size.name(false), self.to, out)?;
        }
        out.push(", ");
        if compares {
            register(width, 0, out)?;
            out.push(", ");
        }
        register(width, self.from, out)?;
        out.push(")");
        Some(())
    }

    /// `(u32 *)(r1 + 0x4)`
    fn memory(&self, name: &str, base: u8, out: &mut Instruction) -> Known {
        out.push("(");
        out.push(name);
        out.push(" *)(");
        register(Width::Long, base, out)?;
        distance(self.offset, out);
        out.push(")");
        Some(())
    }

    /// An instruction of 16 bytes with 64 bits of data. The field of the
    /// source register says what they are.
    fn wide(&self, high: u32, out: &mut Instruction) -> Known {
        self.only(true, true, false, true)?;
        out.start(2 * SLOT, "");
        register(Width::Long, self.to, out)?;
        out.push(" = ");
        let high = i64::from(high as i32);
        let (name, end) = match self.from {
            0 => {
                number(high << 32 | self.immediate & 0xffff_ffff, out);
                out.push(" ll");
                return Some(());
            }
            1 => ("map_by_fd(", ")"),
            2 => ("map_val(map_by_fd(", "))"),
            3 => ("var_addr(", ")"),
            4 => ("code_addr(", ")"),
            5 => ("map_by_idx(", ")"),
            6 => ("map_val(map_by_idx(", "))"),
            _ => return None,
        };
        // Only the address of a value has a distance.
        let value = matches!(self.from, 2 | 6);
        if high != 0 && !value {
            return None;
        }
        out.push(name);
        if self.from == 4 {
            out.part(Role::Address, |text| {
                text.push_hex(self.target(self.immediate));
            });
        } else {
            number(self.immediate, out);
        }
        out.push(end);
        if high != 0 {
            distance(high, out);
        }
        Some(())
    }
}

#[derive(Clone, Copy)]
enum Width {
    Word,
    Long,
}

#[derive(Clone, Copy)]
enum Size {
    Byte,
    Half,
    Word,
    Long,
}

impl Size {
    const fn name(self, signed: bool) -> &'static str {
        match (self, signed) {
            (Self::Byte, false) => "u8",
            (Self::Half, false) => "u16",
            (Self::Word, false) => "u32",
            (Self::Long, false) => "u64",
            (Self::Byte, true) => "s8",
            (Self::Half, true) => "s16",
            (Self::Word, true) => "s32",
            (Self::Long, true) => "s64",
        }
    }
}

/// `r1`, or `w1` for its low 32 bits. There are 11 registers.
fn register(width: Width, number: u8, out: &mut Instruction) -> Known {
    if number > 10 {
        return None;
    }
    out.part(Role::Register, |text| {
        text.push(match width {
            Width::Word => "w",
            Width::Long => "r",
        });
        text.push_decimal(number.into());
    });
    Some(())
}

/// Hexadecimal digits with a sign.
fn number(value: i64, out: &mut Instruction) {
    out.part(Role::Immediate, |text| {
        if value < 0 {
            text.push("-");
        }
        text.push_hex(value.unsigned_abs());
    });
}

/// ` + 0x4` or ` - 0x4`
fn distance(value: i64, out: &mut Instruction) {
    out.push(if value < 0 { " - " } else { " + " });
    out.part(Role::Immediate, |text| text.push_hex(value.unsigned_abs()));
}
