//! A32 and Thumb instructions of the ARM7TDMI, architecture version ARMv4T.
//!
//! The encodings come from the ARM7TDMI Technical Reference Manual (ARM DDI
//! 0210) and the ARM Architecture Reference Manual (ARM DDI 0100). The rows read
//! like those of the editor's own ARM decoder with ARMv4T selected: its syntax
//! with HIEW's numbers, the version that a later instruction needs, and the
//! comment `UNPREDICTABLE` behind wrong should-be bits.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

// The path also holds where another crate includes this file.
#[path = "refused.rs"]
mod refused;

const REGISTERS: [&str; 16] = [
    "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "sp", "lr",
    "pc",
];
const COPROCESSOR_REGISTERS: [&str; 16] = [
    "c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7", "c8", "c9", "c10", "c11", "c12", "c13", "c14",
    "c15",
];
const COPROCESSORS: [&str; 16] = [
    "p0", "p1", "p2", "p3", "p4", "p5", "p6", "p7", "p8", "p9", "p10", "p11", "p12", "p13", "p14",
    "p15",
];
/// The condition fields 0 to 14. 14 is always, and 15 has no instructions.
const CONDITIONS: [&str; 16] = [
    "eq", "ne", "hs", "lo", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le", "", "",
];
const ALWAYS: u32 = 14;
const NEVER: u32 = 15;
const OPERATIONS: [&str; 16] = [
    "and", "eor", "sub", "rsb", "add", "adc", "sbc", "rsc", "tst", "teq", "cmp", "cmn", "orr",
    "mov", "bic", "mvn",
];
const AND: u32 = 0;
const EOR: u32 = 1;
const SUB: u32 = 2;
const RSB: u32 = 3;
const ADD: u32 = 4;
const ORR: u32 = 12;
const MOV: u32 = 13;
const BIC: u32 = 14;
const MVN: u32 = 15;
const SHIFTS: [&str; 4] = ["lsl", "lsr", "asr", "ror"];
/// The modes of LDM and STM by the bits P and U.
const MODES: [&str; 4] = ["da", "", "db", "ib"];

const SP: u32 = 13;
const LR: u32 = 14;
const PC: u32 = 15;

/// The bits of `word` from `low`, `count` of them.
const fn bits(word: u32, low: u32, count: u32) -> u32 {
    word >> low & ((1 << count) - 1)
}

const fn bit(word: u32, at: u32) -> bool {
    word >> at & 1 != 0
}

/// The low `count` bits of `value` as a signed number.
const fn signed(value: u32, count: u32) -> u32 {
    ((value << (32 - count)) as i32 >> (32 - count)) as u32
}

fn name(names: &[&'static str; 16], index: u32) -> &'static str {
    names.get(index as usize & 15).copied().unwrap_or_default()
}

fn general(index: u32) -> &'static str {
    name(&REGISTERS, index)
}

/// Bytes that are no instruction here, with the reason when there is one.
fn refuse(length: usize, reason: Option<&str>, out: &mut Instruction) {
    out.undefined(length);
    if let Some(reason) = reason {
        out.reason(reason);
    }
}

/// Decode the A32 instruction at the start of `code`.
pub fn arm(code: &Code<'_>, out: &mut Instruction) {
    let Some(word) = code.word(0) else {
        return out.truncated(code.bytes.len());
    };
    let condition = word >> 28;
    if condition == NEVER {
        return refuse(4, Some("condition 1111 is unpredictable in ARMv4T"), out);
    }
    if let Some(reason) = refused::arm(word) {
        return refuse(4, Some(reason), out);
    }
    let row = Arm {
        word,
        pc: (code.address as u32).wrapping_add(8),
        condition,
    };
    if row.decode(out).is_none() {
        return refuse(4, None, out);
    }
    if refused::is_unpredictable(word) {
        out.push(" ; UNPREDICTABLE");
    }
}

struct Arm {
    word: u32,
    /// What an instruction reads from PC: its address and 8.
    pc: u32,
    condition: u32,
}

impl Arm {
    fn bits(&self, low: u32, count: u32) -> u32 {
        bits(self.word, low, count)
    }

    fn bit(&self, at: u32) -> bool {
        bit(self.word, at)
    }

    /// The register whose number is in the four bits from `low`.
    fn register(&self, low: u32, out: &mut Instruction) {
        out.register(general(self.bits(low, 4)));
    }

    fn start(&self, parts: [&str; 3], out: &mut Instruction) {
        let [base, middle, suffix] = parts;
        let condition = name(&CONDITIONS, self.condition);
        out.start_with(4, &[base, middle, suffix, condition]);
    }

    /// `None` for an encoding without an instruction in any version.
    fn decode(&self, out: &mut Instruction) -> Option<()> {
        match self.bits(25, 3) {
            // Bits 4 and 7 leave data processing with a shift.
            0 if self.bit(4) && self.bit(7) => match self.bits(5, 2) {
                0 => self.multiply_or_swap(out),
                _ => self.halfword(out),
            },
            0 | 1 if self.bits(23, 2) == 2 && !self.bit(20) => self.status(out),
            0 | 1 => {
                self.data_processing(out);
                Some(())
            }
            // The undefined instruction of the manual. Later versions use most of
            // its encodings, and the last ones are UDF.
            3 if self.bit(4) => {
                let reserved = self.bits(20, 8) == 0x7f && self.bits(4, 4) == 15;
                if !reserved || self.condition != ALWAYS {
                    return None;
                }
                self.start(["udf", "", ""], out);
                bare_number(self.bits(8, 12) << 4 | self.bits(0, 4), out);
                Some(())
            }
            2 | 3 => {
                self.single_transfer(out);
                Some(())
            }
            4 => {
                self.multiple_transfer(out);
                Some(())
            }
            5 => {
                self.branch(out);
                Some(())
            }
            6 => self.coprocessor_transfer(out),
            _ => {
                self.coprocessor_or_call(out);
                Some(())
            }
        }
    }

    fn data_processing(&self, out: &mut Instruction) {
        let operation = self.bits(21, 4);
        let immediate = self.bit(25);
        let (rn, rd) = (self.bits(16, 4), self.bits(12, 4));
        let compares = (8..12).contains(&operation);
        let moves = matches!(operation, MOV | MVN);
        let flags = if self.bit(20) && !compares { "s" } else { "" };
        let value = self.rotated();
        // The result of an immediate that depends on no other register than PC.
        let result = match operation {
            MOV => Some(value),
            MVN => Some(!value),
            _ if rn != PC => None,
            AND => Some(self.pc & value),
            EOR => Some(self.pc ^ value),
            SUB => Some(self.pc.wrapping_sub(value)),
            RSB => Some(value.wrapping_sub(self.pc)),
            ADD => Some(self.pc.wrapping_add(value)),
            ORR => Some(self.pc | value),
            BIC => Some(self.pc & !value),
            _ => None,
        };
        let result = result.filter(|_| immediate && flags.is_empty());
        if let Some(address) = result
            && matches!(operation, ADD | SUB)
            && rd != PC
        {
            // The distance from PC is in the address.
            self.start(["adr", "", ""], out);
            self.register(12, out);
            return address_operand(Kind::Read, address, address, out);
        }
        self.start([name(&OPERATIONS, operation), flags, ""], out);
        if !compares {
            self.register(12, out);
        }
        if !moves {
            self.register(16, out);
        }
        if immediate {
            wide_number(value, out);
            if let Some(address) = result.filter(|_| rd == PC) {
                out.target(self.jump(), (address & !3).into());
            }
            return;
        }
        self.register(0, out);
        if self.bit(4) {
            out.separate();
            out.push(self.shift_name());
            out.push(" ");
            out.part(Role::Register, |out| out.push(general(self.bits(8, 4))));
        } else {
            self.shift_by_constant(out);
        }
    }

    fn shift_name(&self) -> &'static str {
        let kind = self.bits(5, 2) as usize;
        SHIFTS.get(kind).copied().unwrap_or_default()
    }

    /// The shift behind a register operand, if it has one.
    fn shift_by_constant(&self, out: &mut Instruction) {
        let amount = match (self.bits(5, 2), self.bits(7, 5)) {
            (0, 0) => return,
            (3, 0) => return out.word("rrx"),
            (_, 0) => 32,
            (_, amount) => amount,
        };
        out.separate();
        out.push(self.shift_name());
        out.push(" ");
        out.part(Role::Immediate, |out| count(amount, out));
    }

    /// The immediate of data processing: eight bits, rotated right.
    fn rotated(&self) -> u32 {
        self.bits(0, 8).rotate_right(2 * self.bits(8, 4))
    }

    fn multiply_or_swap(&self, out: &mut Instruction) -> Option<()> {
        let flags = if self.bit(20) { "s" } else { "" };
        match self.bits(20, 8) {
            0 | 1 => self.start(["mul", flags, ""], out),
            2 | 3 => self.start(["mla", flags, ""], out),
            8..=15 => {
                let operation = match self.bits(21, 2) {
                    0 => "umull",
                    1 => "umlal",
                    2 => "smull",
                    _ => "smlal",
                };
                self.start([operation, flags, ""], out);
                for low in [12, 16, 0, 8] {
                    self.register(low, out);
                }
                return Some(());
            }
            0x10 | 0x14 => {
                let size = if self.bit(22) { "b" } else { "" };
                self.start(["swp", size, ""], out);
                self.register(12, out);
                self.register(0, out);
                out.separate();
                self.base(out);
                out.push("]");
                return Some(());
            }
            _ => return None,
        }
        for low in [16, 0, 8] {
            self.register(low, out);
        }
        if self.bit(21) {
            self.register(12, out);
        }
        Some(())
    }

    /// MRS, MSR and BX, in the place of a comparison that sets no flags.
    fn status(&self, out: &mut Instruction) -> Option<()> {
        let register = if self.bit(22) { "SPSR" } else { "CPSR" };
        if self.bit(25) || self.bits(4, 4) == 0 {
            if self.bit(21) {
                self.start(["msr", "", ""], out);
                out.word(register);
                let fields = self.bits(16, 4);
                if fields != 0 {
                    out.push("_");
                }
                for (at, field) in ["c", "x", "s", "f"].into_iter().enumerate() {
                    if bit(fields, at as u32) {
                        out.push(field);
                    }
                }
                if self.bit(25) {
                    wide_number(self.rotated(), out);
                } else {
                    self.register(0, out);
                }
                return Some(());
            }
            if self.bit(25) {
                return None;
            }
            self.start(["mrs", "", ""], out);
            self.register(12, out);
            out.word(register);
            return Some(());
        }
        if self.bits(4, 4) != 1 || self.bits(21, 2) != 1 {
            return None;
        }
        self.start(["bx", "", ""], out);
        self.register(0, out);
        if self.bits(0, 4) == PC {
            // PC is even, so the target is A32 code.
            out.target(self.jump(), self.pc.into());
        }
        Some(())
    }

    /// The kind of a transfer that this instruction makes.
    fn jump(&self) -> Kind {
        if self.condition == ALWAYS {
            Kind::Jump
        } else {
            Kind::Branch
        }
    }

    /// LDRH, STRH, LDRSB and LDRSH.
    fn halfword(&self, out: &mut Instruction) -> Option<()> {
        let load = self.bit(20);
        let (index, writeback) = (self.bit(24), self.bit(21));
        // Signed stores became LDRD and STRD in ARMv5TE. Writeback without
        // indexing became LDRHT and STRHT in ARMv6T2.
        let suffix = match (load, self.bits(5, 2)) {
            (_, 1) => "h",
            (true, 2) => "sb",
            (true, 3) => "sh",
            _ => return None,
        };
        if !index && writeback {
            return None;
        }
        self.start([transfer(load), suffix, ""], out);
        self.register(12, out);
        let offset = if self.bit(22) {
            Offset::Constant(self.bits(8, 4) << 4 | self.bits(0, 4))
        } else {
            Offset::Register
        };
        self.memory(&offset, access(load), out);
        Some(())
    }

    /// LDR, STR, LDRB, STRB and their forms with user access.
    fn single_transfer(&self, out: &mut Instruction) {
        let load = self.bit(20);
        let size = if self.bit(22) { "b" } else { "" };
        let user = !self.bit(24) && self.bit(21);
        let rd = self.bits(12, 4);
        // STR to [sp,#-4]! and LDR from [sp],#4.
        if matches!(self.word & 0x0fff_0fff, 0x052d_0004 | 0x049d_0004) {
            let operation = if load { "pop" } else { "push" };
            self.start([operation, "", ""], out);
            return register_list(1 << rd, out);
        }
        self.start([transfer(load), size, if user { "t" } else { "" }], out);
        self.register(12, out);
        let offset = if self.bit(25) {
            Offset::Shifted
        } else {
            Offset::Constant(self.bits(0, 12))
        };
        let kind = if load && size.is_empty() && rd == PC {
            Kind::Vector
        } else {
            access(load)
        };
        self.memory(&offset, kind, out);
    }

    /// `[` and the base register.
    fn base(&self, out: &mut Instruction) {
        out.push("[");
        out.part(Role::Register, |out| out.push(general(self.bits(16, 4))));
    }

    /// The memory operand by the bits P, U and W.
    fn memory(&self, offset: &Offset, kind: Kind, out: &mut Instruction) {
        let (index, add, writeback) = (self.bit(24), self.bit(23), self.bit(21));
        out.separate();
        if let Offset::Constant(distance) = *offset
            && self.bits(16, 4) == PC
            && index
            && !writeback
        {
            let address = if add {
                self.pc.wrapping_add(distance)
            } else {
                self.pc.wrapping_sub(distance)
            };
            return literal(kind, address, out);
        }
        self.base(out);
        if !index {
            out.push("]");
        }
        match *offset {
            // [r1,#-0] and [r1],#0 differ from [r1] in their bits.
            Offset::Constant(0) if index && add => {}
            Offset::Constant(distance) => {
                out.push(",");
                out.part(Role::Immediate, |out| {
                    out.push(if add { "#" } else { "#-" });
                    number(distance, out);
                });
            }
            Offset::Register | Offset::Shifted => {
                out.push(if add { "," } else { ",-" });
                out.part(Role::Register, |out| out.push(general(self.bits(0, 4))));
                if matches!(offset, Offset::Shifted) {
                    self.shift_by_constant(out);
                }
            }
        }
        if index {
            out.push(if writeback { "]!" } else { "]" });
        }
    }

    fn multiple_transfer(&self, out: &mut Instruction) {
        let load = self.bit(20);
        let mode = self.bits(23, 2);
        let user = self.bit(22);
        let stack = self.bits(16, 4) == SP && self.bit(21) && !user;
        let list = self.bits(0, 16);
        match (stack, load, mode) {
            (true, true, 1) => self.start(["pop", "", ""], out),
            (true, false, 2) => self.start(["push", "", ""], out),
            _ => {
                let mode = MODES.get(mode as usize).copied().unwrap_or_default();
                self.start([if load { "ldm" } else { "stm" }, mode, ""], out);
                self.register(16, out);
                if self.bit(21) {
                    out.push("!");
                }
            }
        }
        register_list(list, out);
        if user {
            out.push("^");
        }
    }

    fn branch(&self, out: &mut Instruction) {
        let link = self.bit(24);
        let target = self.pc.wrapping_add(signed(self.bits(0, 24), 24) << 2);
        self.start([if link { "bl" } else { "b" }, "", ""], out);
        let kind = if link { Kind::Call } else { self.jump() };
        address_operand(kind, target, target, out);
    }

    fn coprocessor_transfer(&self, out: &mut Instruction) -> Option<()> {
        // Without P, U and W the bits are MCRR and MRRC of ARMv5TE.
        if self.bits(21, 4) & !2 == 0 {
            return None;
        }
        let load = self.bit(20);
        let long = if self.bit(22) { "l" } else { "" };
        self.start([if load { "ldc" } else { "stc" }, long, ""], out);
        out.word(name(&COPROCESSORS, self.bits(8, 4)));
        out.word(name(&COPROCESSOR_REGISTERS, self.bits(12, 4)));
        if self.bits(21, 4) & 0b1001 == 0 {
            // Neither indexed nor written back: the coprocessor reads the byte.
            out.separate();
            self.base(out);
            out.push("],{");
            let option = self.bits(0, 8);
            out.part(Role::Immediate, |out| number(option, out));
            out.push("}");
            return Some(());
        }
        let offset = Offset::Constant(4 * self.bits(0, 8));
        self.memory(&offset, access(load), out);
        Some(())
    }

    fn coprocessor_or_call(&self, out: &mut Instruction) {
        if self.bit(24) {
            self.start(["svc", "", ""], out);
            return bare_number(self.bits(0, 24), out);
        }
        let moves = self.bit(4);
        let (operation, first) = match (moves, self.bit(20)) {
            (false, _) => ("cdp", self.bits(20, 4)),
            (true, false) => ("mcr", self.bits(21, 3)),
            (true, true) => ("mrc", self.bits(21, 3)),
        };
        self.start([operation, "", ""], out);
        out.word(name(&COPROCESSORS, self.bits(8, 4)));
        out.decimal(first.into());
        if !moves {
            out.word(name(&COPROCESSOR_REGISTERS, self.bits(12, 4)));
        } else if self.bit(20) && self.bits(12, 4) == PC {
            // MRC with PC writes the flags.
            out.word("apsr_nzcv");
        } else {
            self.register(12, out);
        }
        out.word(name(&COPROCESSOR_REGISTERS, self.bits(16, 4)));
        out.word(name(&COPROCESSOR_REGISTERS, self.bits(0, 4)));
        // HIEW leaves out a second operation code of 0.
        let second = self.bits(5, 3);
        if second != 0 {
            out.decimal(second.into());
        }
    }
}

/// The offset of a memory operand.
enum Offset {
    Constant(u32),
    Register,
    /// A register with a constant shift.
    Shifted,
}

const fn transfer(load: bool) -> &'static str {
    if load { "ldr" } else { "str" }
}

const fn access(load: bool) -> Kind {
    if load { Kind::Read } else { Kind::Write }
}

/// Decode the Thumb instruction at the start of `code`.
pub fn thumb(code: &Code<'_>, out: &mut Instruction) {
    let Some(half) = code.half(0) else {
        return out.truncated(code.bytes.len());
    };
    let row = Thumb {
        half: half.into(),
        pc: (code.address as u32).wrapping_add(4),
    };
    match half >> 11 {
        0b11110 => return row.link(code, out),
        0b11111 => {
            out.unknown(2);
            return out.reason("BL suffix without its prefix");
        }
        _ => {}
    }
    if let Some(reason) = refused::thumb(half.into(), row.pc) {
        return refuse(2, Some(reason), out);
    }
    if row.decode(out).is_none() {
        refuse(2, None, out);
    }
}

struct Thumb {
    half: u32,
    /// What an instruction reads from PC: its address and 4.
    pc: u32,
}

impl Thumb {
    fn bits(&self, low: u32, count: u32) -> u32 {
        bits(self.half, low, count)
    }

    fn bit(&self, at: u32) -> bool {
        bit(self.half, at)
    }

    /// The low register whose number is in the three bits from `low`.
    fn register(&self, low: u32, out: &mut Instruction) {
        out.register(general(self.bits(low, 3)));
    }

    fn start(name: &str, out: &mut Instruction) {
        out.start(2, name);
    }

    /// `None` for an encoding without an instruction in any version.
    fn decode(&self, out: &mut Instruction) -> Option<()> {
        match self.bits(11, 5) {
            0..=2 => self.shift(out),
            3 => self.add_subtract(out),
            4..=7 => {
                let operations = ["movs", "cmp", "adds", "subs"];
                Self::start(pick(&operations, self.bits(11, 2)), out);
                self.register(8, out);
                number_operand(self.bits(0, 8), out);
            }
            8 if self.bit(10) => self.high_registers(out),
            8 => self.arithmetic(out),
            9 => {
                Self::start("ldr", out);
                self.register(8, out);
                out.separate();
                let address = self.aligned_pc().wrapping_add(4 * self.bits(0, 8));
                literal(Kind::Read, address, out);
            }
            10 | 11 => {
                let operations = [
                    "str", "strh", "strb", "ldrsb", "ldr", "ldrh", "ldrb", "ldrsh",
                ];
                Self::start(pick(&operations, self.bits(9, 3)), out);
                self.register(0, out);
                out.separate();
                self.base(out);
                out.push(",");
                out.part(Role::Register, |out| out.push(general(self.bits(6, 3))));
                out.push("]");
            }
            12..=17 => {
                let (operations, size) = match self.bits(12, 4) {
                    6 => (["str", "ldr"], 4),
                    7 => (["strb", "ldrb"], 1),
                    _ => (["strh", "ldrh"], 2),
                };
                Self::start(pick(&operations, self.bits(11, 1)), out);
                self.register(0, out);
                out.separate();
                self.base(out);
                offset(size * self.bits(6, 5), out);
            }
            18 | 19 => {
                Self::start(pick(&["str", "ldr"], self.bits(11, 1)), out);
                self.register(8, out);
                out.separate();
                out.push("[");
                out.part(Role::Register, |out| out.push(general(SP)));
                offset(4 * self.bits(0, 8), out);
            }
            20 => {
                Self::start("adr", out);
                self.register(8, out);
                let address = self.aligned_pc().wrapping_add(4 * self.bits(0, 8));
                address_operand(Kind::Read, address, address, out);
            }
            21 => {
                Self::start("add", out);
                self.register(8, out);
                out.register(general(SP));
                number_operand(4 * self.bits(0, 8), out);
            }
            22 | 23 => return self.stack(out),
            24 | 25 => self.multiple_transfer(out),
            26 | 27 => self.conditional(out),
            28 => {
                Self::start("b", out);
                let target = self.pc.wrapping_add(signed(self.bits(0, 11), 11) << 1);
                address_operand(Kind::Jump, target, target | 1, out);
            }
            _ => return None,
        }
        Some(())
    }

    /// PC as the base of an address.
    const fn aligned_pc(&self) -> u32 {
        self.pc & !3
    }

    /// `[` and the base register in bits 3 to 5.
    fn base(&self, out: &mut Instruction) {
        out.push("[");
        out.part(Role::Register, |out| out.push(general(self.bits(3, 3))));
    }

    fn shift(&self, out: &mut Instruction) {
        let amount = self.bits(6, 5);
        let operation = self.bits(11, 2);
        if (operation, amount) == (0, 0) {
            Self::start("movs", out);
        } else {
            Self::start(pick(&["lsls", "lsrs", "asrs"], operation), out);
        }
        self.register(0, out);
        self.register(3, out);
        match (operation, amount) {
            (0, 0) => {}
            (_, 0) => number_operand(32, out),
            _ => number_operand(amount, out),
        }
    }

    fn add_subtract(&self, out: &mut Instruction) {
        Self::start(pick(&["adds", "subs"], self.bits(9, 1)), out);
        self.register(0, out);
        self.register(3, out);
        if self.bit(10) {
            number_operand(self.bits(6, 3), out);
        } else {
            self.register(6, out);
        }
    }

    fn arithmetic(&self, out: &mut Instruction) {
        let operations = [
            "ands", "eors", "lsls", "lsrs", "asrs", "adcs", "sbcs", "rors", "tst", "rsbs", "cmp",
            "cmn", "orrs", "muls", "bics", "mvns",
        ];
        let operation = pick(&operations, self.bits(6, 4));
        Self::start(operation, out);
        self.register(0, out);
        self.register(3, out);
        match operation {
            "rsbs" => number_operand(0, out),
            "muls" => self.register(0, out),
            _ => {}
        }
    }

    /// ADD, CMP and MOV with a register from r8 to pc, and BX.
    fn high_registers(&self, out: &mut Instruction) {
        let (operation, source) = (self.bits(8, 2), self.bits(3, 4));
        Self::start(pick(&["add", "cmp", "mov", "bx"], operation), out);
        let destination = self.bits(7, 1) << 3 | self.bits(0, 3);
        if operation != 3 {
            out.register(general(destination));
        }
        out.register(general(source));
        match (operation, source, destination) {
            // The bits of PC are the state and the address: A32 code.
            (3, PC, _) => out.target(Kind::Jump, self.pc.into()),
            // The others stay in Thumb code.
            (2, PC, PC) => out.target(Kind::Jump, (self.pc | 1).into()),
            (0, PC, PC) => out.target(Kind::Jump, (self.pc.wrapping_add(self.pc) | 1).into()),
            _ => {}
        }
    }

    /// ADD and SUB with SP, PUSH and POP.
    fn stack(&self, out: &mut Instruction) -> Option<()> {
        match self.bits(8, 4) {
            0 => {
                Self::start(pick(&["add", "sub"], self.bits(7, 1)), out);
                out.register(general(SP));
                out.register(general(SP));
                number_operand(4 * self.bits(0, 7), out);
            }
            4 | 5 => {
                Self::start("push", out);
                register_list(self.bits(0, 8) | self.bits(8, 1) << LR, out);
            }
            12 | 13 => {
                Self::start("pop", out);
                register_list(self.bits(0, 8) | self.bits(8, 1) << PC, out);
            }
            _ => return None,
        }
        Some(())
    }

    fn multiple_transfer(&self, out: &mut Instruction) {
        let load = self.bit(11);
        let list = self.bits(0, 8);
        Self::start(if load { "ldm" } else { "stmia" }, out);
        self.register(8, out);
        // LDM does not write back a base that it loads.
        if !(load && bit(list, self.bits(8, 3))) {
            out.push("!");
        }
        register_list(list, out);
    }

    fn conditional(&self, out: &mut Instruction) {
        let condition = self.bits(8, 4);
        match condition {
            14 => {
                Self::start("udf", out);
                bare_number(self.bits(0, 8), out);
            }
            15 => {
                Self::start("svc", out);
                bare_number(self.bits(0, 8), out);
            }
            _ => {
                out.start_with(2, &["b", name(&CONDITIONS, condition)]);
                let target = self.pc.wrapping_add(signed(self.bits(0, 8), 8) << 1);
                address_operand(Kind::Branch, target, target | 1, out);
            }
        }
    }

    /// BL takes two halfwords. Each one alone is not a call.
    fn link(&self, code: &Code<'_>, out: &mut Instruction) {
        let Some(suffix) = code.half(2) else {
            return out.truncated(code.bytes.len());
        };
        if suffix >> 11 != 0b11111 {
            out.unknown(2);
            return out.reason("BL prefix without its suffix");
        }
        let high = signed(self.bits(0, 11), 11) << 12;
        let low = u32::from(suffix & 0x7ff) << 1;
        let target = self.pc.wrapping_add(high).wrapping_add(low);
        out.start(4, "bl");
        address_operand(Kind::Call, target, target | 1, out);
    }
}

fn pick<const N: usize>(names: &[&'static str; N], index: u32) -> &'static str {
    names.get(index as usize).copied().unwrap_or_default()
}

/// HIEW's shortest number: a digit below ten, and hexadecimal digits behind a 0
/// from there on.
fn number(value: u32, out: &mut Instruction) {
    let digits = (35 - value.leading_zeros()) / 4;
    padded(value, digits, out);
}

/// A digit below ten, or 0 and `digits` hexadecimal digits.
fn padded(value: u32, digits: u32, out: &mut Instruction) {
    if value < 10 {
        out.push_decimal(value.into());
    } else {
        hexadecimal(value, digits, out);
    }
}

/// 0 and `digits` hexadecimal digits.
fn hexadecimal(value: u32, digits: u32, out: &mut Instruction) {
    const DIGITS: &str = "0123456789ABCDEF";
    out.push("0");
    for digit in (0..digits).rev() {
        let digit = (value >> (4 * digit) & 15) as usize;
        out.push(DIGITS.get(digit..=digit).unwrap_or_default());
    }
}

fn number_operand(value: u32, out: &mut Instruction) {
    out.separate();
    out.part(Role::Immediate, |out| {
        out.push("#");
        number(value, out);
    });
}

/// The number of SVC and UDF, which HIEW writes without `#`.
fn bare_number(value: u32, out: &mut Instruction) {
    out.separate();
    out.part(Role::Immediate, |out| number(value, out));
}

/// A 32-bit immediate, which has all its digits from ten on.
fn wide_number(value: u32, out: &mut Instruction) {
    out.separate();
    out.part(Role::Immediate, |out| {
        out.push("#");
        padded(value, 8, out);
    });
}

/// `#` and a decimal number, for the amount of a shift.
fn count(value: u32, out: &mut Instruction) {
    out.push("#");
    out.push_decimal(value.into());
}

/// An address and its target. The editor reads bit 0 of a code target as the
/// Thumb state, so the target can differ from the address.
fn address_operand(kind: Kind, address: u32, target: u32, out: &mut Instruction) {
    out.separate();
    out.part(Role::Address, |out| hexadecimal(address, 8, out));
    out.target(kind, target.into());
}

/// A memory operand at a distance from PC, as the address.
fn literal(kind: Kind, address: u32, out: &mut Instruction) {
    out.push("[");
    out.part(Role::Address, |out| hexadecimal(address, 8, out));
    out.push("]");
    out.target(kind, address.into());
}

/// The rest of a memory operand behind its base register.
fn offset(distance: u32, out: &mut Instruction) {
    if distance != 0 {
        out.push(",");
        out.part(Role::Immediate, |out| {
            out.push("#");
            number(distance, out);
        });
    }
    out.push("]");
}

/// `{r4-r7,lr}`. Three or more registers from r0 to r12 in a row are a range,
/// so the longest list has room.
fn register_list(list: u32, out: &mut Instruction) {
    out.separate();
    out.push("{");
    let mut first = true;
    let mut at = 0;
    while at < 16 {
        if !bit(list, at) {
            at += 1;
            continue;
        }
        let mut last = at;
        while last + 1 < SP && bit(list, last + 1) {
            last += 1;
        }
        if !first {
            out.push(",");
        }
        first = false;
        out.part(Role::Register, |out| out.push(general(at)));
        if last >= at + 2 {
            out.push("-");
            out.part(Role::Register, |out| out.push(general(last)));
            at = last;
        }
        at += 1;
    }
    out.push("}");
}
