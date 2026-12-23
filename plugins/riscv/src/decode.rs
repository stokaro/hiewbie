//! RV32GC and RV64GC instructions in the syntax of GNU objdump, written from
//! the RISC-V Instruction Set Manual, volumes I and II. The instruction set
//! is I, M, A, F, D, Zicsr and Zifencei, with C where the profile has it.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

// The path also holds where another crate includes this file.
#[path = "csr.rs"]
mod csr;

/// The order of the `cpu=` lines of the manifest.
pub const RV64GC: usize = 0;
pub const RV32GC: usize = 1;
pub const RV64G: usize = 2;
pub const RV32G: usize = 3;

const X: [&str; 32] = [
    "zero", "ra", "sp", "gp", "tp", "t0", "t1", "t2", "s0", "s1", "a0", "a1", "a2", "a3", "a4",
    "a5", "a6", "a7", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9", "s10", "s11", "t3", "t4",
    "t5", "t6",
];
const F: [&str; 32] = [
    "ft0", "ft1", "ft2", "ft3", "ft4", "ft5", "ft6", "ft7", "fs0", "fs1", "fa0", "fa1", "fa2",
    "fa3", "fa4", "fa5", "fa6", "fa7", "fs2", "fs3", "fs4", "fs5", "fs6", "fs7", "fs8", "fs9",
    "fs10", "fs11", "ft8", "ft9", "ft10", "ft11",
];

fn x(number: u32) -> &'static str {
    X[number as usize & 31]
}

fn f(number: u32) -> &'static str {
    F[number as usize & 31]
}

/// The profile for a file that a `machine=` line claims. The ELF header has
/// the word size and the RVC flag; a PE image says only its word size.
pub fn profile(format: i32, _subtype: i32, flags: u32, layout: i32) -> i32 {
    const EF_RISCV_RVC: u32 = 1;
    if format != 1 {
        return -1;
    }
    let narrow = layout & 1 == 0;
    let compressed = flags & EF_RISCV_RVC != 0;
    let profile = match (compressed, narrow) {
        (true, false) => RV64GC,
        (true, true) => RV32GC,
        (false, false) => RV64G,
        (false, true) => RV32G,
    };
    profile as i32
}

/// The length that the encoding scheme gives to an instruction whose first
/// 16 bits are `half`. The scheme reserves encodings of 192 bits and more;
/// they count as one unit.
fn length(half: u16) -> usize {
    match half {
        _ if half & 0x03 != 0x03 => 2,
        _ if half & 0x1f != 0x1f => 4,
        _ if half & 0x3f == 0x1f => 6,
        _ if half & 0x7f == 0x3f => 8,
        _ if half >> 12 & 7 != 7 => 10 + 2 * usize::from(half >> 12 & 7),
        _ => 2,
    }
}

pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    // Instruction units are little-endian in every RISC-V file.
    let code = &Code {
        big_endian: false,
        ..*code
    };
    let profile = code.profile.unwrap_or(RV64GC);
    let wide = matches!(profile, RV64GC | RV64G);
    let compressed = matches!(profile, RV64GC | RV32GC);
    let Some(half) = code.half(0) else {
        return out.truncated(code.bytes.len());
    };
    let length = length(half);
    if code.bytes.len() < length {
        return out.truncated(code.bytes.len());
    }
    out.unknown(length);
    let row = &mut Row { code, wide, out };
    let known = match (length, code.word(0)) {
        (2, _) if compressed => row.compressed(half.into()),
        (4, Some(word)) => row.full(word),
        _ => None,
    };
    if known.is_none() {
        out.unknown(length);
    }
}

/// A sign-extended field: the low `bits` of `value`.
fn signed(value: u32, bits: u32) -> i64 {
    i64::from((value << (32 - bits)) as i32 >> (32 - bits))
}

/// The bits of `value` from `low`, `count` of them.
fn bits(value: u32, low: u32, count: u32) -> u32 {
    value >> low & ((1 << count) - 1)
}

struct Row<'a, 'b> {
    code: &'a Code<'a>,
    wide: bool,
    out: &'b mut Instruction,
}

/// `None` is an encoding that the profile does not have. The text written
/// before it is dropped.
type Known = Option<()>;

impl Row<'_, '_> {
    fn name(&mut self, length: usize, name: &str) {
        self.out.start(length, name);
    }

    fn relative(&self, distance: i64) -> u64 {
        let target = self.code.address.wrapping_add_signed(distance);
        if self.wide {
            target
        } else {
            target & 0xffff_ffff
        }
    }

    fn jump(&mut self, kind: Kind, distance: i64) {
        self.out.branch(kind, self.relative(distance));
    }

    fn registers(&mut self, names: &[&str]) -> Known {
        for name in names {
            self.out.register(name);
        }
        Some(())
    }

    fn full(&mut self, word: u32) -> Known {
        let rd = bits(word, 7, 5);
        let rs1 = bits(word, 15, 5);
        let rs2 = bits(word, 20, 5);
        let funct3 = bits(word, 12, 3);
        let funct7 = bits(word, 25, 7);
        let immediate = signed(word >> 20, 12);
        let store = signed(funct7 << 5 | rd, 12);
        match bits(word, 2, 5) {
            0x00 => {
                let name = match funct3 {
                    0 => "lb",
                    1 => "lh",
                    2 => "lw",
                    3 if self.wide => "ld",
                    4 => "lbu",
                    5 => "lhu",
                    6 if self.wide => "lwu",
                    _ => return None,
                };
                self.transfer(4, name, x(rd), immediate, rs1)
            }
            0x01 => {
                let name = match funct3 {
                    2 => "flw",
                    3 => "fld",
                    _ => return None,
                };
                self.transfer(4, name, f(rd), immediate, rs1)
            }
            0x03 => self.fence(word),
            0x04 => self.immediate(rd, rs1, funct3, word),
            0x05 => {
                self.name(4, "auipc");
                self.out.register(x(rd));
                self.out.hex((word >> 12).into());
                Some(())
            }
            0x06 if self.wide => self.immediate_word(rd, rs1, funct3, word),
            0x08 => {
                let name = match funct3 {
                    0 => "sb",
                    1 => "sh",
                    2 => "sw",
                    3 if self.wide => "sd",
                    _ => return None,
                };
                self.transfer(4, name, x(rs2), store, rs1)
            }
            0x09 => {
                let name = match funct3 {
                    2 => "fsw",
                    3 => "fsd",
                    _ => return None,
                };
                self.transfer(4, name, f(rs2), store, rs1)
            }
            0x0b => self.atomic(rd, rs1, rs2, funct3, funct7),
            0x0c => self.operation(rd, rs1, rs2, funct3, funct7),
            0x0d => {
                self.name(4, "lui");
                self.out.register(x(rd));
                self.out.hex((word >> 12).into());
                Some(())
            }
            0x0e if self.wide => self.operation_word(rd, rs1, rs2, funct3, funct7),
            0x10..=0x13 => {
                let name = ["fmadd", "fmsub", "fnmsub", "fnmadd"][bits(word, 2, 2) as usize];
                let format = match bits(word, 25, 2) {
                    0 => ".s",
                    1 => ".d",
                    _ => return None,
                };
                self.out.start_with(4, &[name, format]);
                self.registers(&[f(rd), f(rs1), f(rs2), f(bits(word, 27, 5))])?;
                self.rounding(funct3)
            }
            0x14 => self.floating(rd, rs1, rs2, funct3, funct7),
            0x18 => self.conditional(word, rs1, rs2, funct3),
            0x19 if funct3 == 0 => self.indirect(rd, rs1, immediate),
            0x1b => {
                let distance = signed(
                    bits(word, 31, 1) << 20
                        | bits(word, 12, 8) << 12
                        | bits(word, 20, 1) << 11
                        | bits(word, 21, 10) << 1,
                    21,
                );
                if rd == 0 {
                    self.name(4, "j");
                } else {
                    self.name(4, "jal");
                    if rd != 1 {
                        self.out.register(x(rd));
                    }
                }
                let kind = if rd == 0 { Kind::Jump } else { Kind::Call };
                self.jump(kind, distance);
                Some(())
            }
            0x1c => self.system(word, rd, rs1, funct3),
            _ => None,
        }
    }

    /// A load or a store: `name register,offset(base)`.
    fn transfer(
        &mut self,
        length: usize,
        name: &str,
        register: &str,
        offset: i64,
        base: u32,
    ) -> Known {
        self.name(length, name);
        self.out.register(register);
        self.out.memory(offset, x(base));
        Some(())
    }

    fn fence(&mut self, word: u32) -> Known {
        const SETS: [&str; 16] = [
            "unknown", "w", "r", "rw", "o", "ow", "or", "orw", "i", "iw", "ir", "irw", "io", "iow",
            "ior", "iorw",
        ];
        match word {
            0x0ff0_000f => self.name(4, "fence"),
            0x8330_000f => self.name(4, "fence.tso"),
            0x0000_100f => self.name(4, "fence.i"),
            _ if word & 0xf00f_ffff == 0x0000_000f => {
                self.name(4, "fence");
                self.out.word(SETS[bits(word, 24, 4) as usize]);
                self.out.word(SETS[bits(word, 20, 4) as usize]);
            }
            _ => return None,
        }
        Some(())
    }

    fn immediate(&mut self, rd: u32, rs1: u32, funct3: u32, word: u32) -> Known {
        let value = signed(word >> 20, 12);
        // RV32 has a 5-bit shift amount.
        let (amount, kind) = if self.wide {
            (bits(word, 20, 6), bits(word, 26, 6) << 1)
        } else {
            (bits(word, 20, 5), bits(word, 25, 7))
        };
        let name = match (funct3, kind) {
            (0, _) if word == 0x13 => {
                self.name(4, "nop");
                return Some(());
            }
            (0, _) if rs1 == 0 => {
                self.name(4, "li");
                self.out.register(x(rd));
                self.out.decimal(value);
                return Some(());
            }
            (0, _) if value == 0 => return self.pair("mv", rd, rs1),
            (3, _) if value == 1 => return self.pair("seqz", rd, rs1),
            (4, _) if value == -1 => return self.pair("not", rd, rs1),
            (7, _) if value == 255 => return self.pair("zext.b", rd, rs1),
            (0, _) => "addi",
            (2, _) => "slti",
            (3, _) => "sltiu",
            (4, _) => "xori",
            (6, _) => "ori",
            (7, _) => "andi",
            (1, 0x00) => return self.shift("slli", rd, rs1, amount),
            (5, 0x00) => return self.shift("srli", rd, rs1, amount),
            (5, 0x20) => return self.shift("srai", rd, rs1, amount),
            _ => return None,
        };
        self.name(4, name);
        self.registers(&[x(rd), x(rs1)])?;
        self.out.decimal(value);
        Some(())
    }

    fn pair(&mut self, name: &str, rd: u32, rs: u32) -> Known {
        self.name(4, name);
        self.registers(&[x(rd), x(rs)])
    }

    fn shift(&mut self, name: &str, rd: u32, rs1: u32, amount: u32) -> Known {
        self.pair(name, rd, rs1)?;
        self.out.hex(amount.into());
        Some(())
    }

    fn immediate_word(&mut self, rd: u32, rs1: u32, funct3: u32, word: u32) -> Known {
        let value = signed(word >> 20, 12);
        let amount = bits(word, 20, 5);
        match (funct3, bits(word, 25, 7)) {
            (0, _) if value == 0 => self.pair("sext.w", rd, rs1),
            (0, _) => {
                self.pair("addiw", rd, rs1)?;
                self.out.decimal(value);
                Some(())
            }
            (1, 0x00) => self.shift("slliw", rd, rs1, amount),
            (5, 0x00) => self.shift("srliw", rd, rs1, amount),
            (5, 0x20) => self.shift("sraiw", rd, rs1, amount),
            _ => None,
        }
    }

    fn operation(&mut self, rd: u32, rs1: u32, rs2: u32, funct3: u32, funct7: u32) -> Known {
        let name = match (funct7, funct3) {
            (0x20, 0) if rs1 == 0 => return self.pair("neg", rd, rs2),
            (0x00, 2) if rs2 == 0 => return self.pair("sltz", rd, rs1),
            (0x00, 2) if rs1 == 0 => return self.pair("sgtz", rd, rs2),
            (0x00, 3) if rs1 == 0 => return self.pair("snez", rd, rs2),
            (0x00, 0) => "add",
            (0x00, 1) => "sll",
            (0x00, 2) => "slt",
            (0x00, 3) => "sltu",
            (0x00, 4) => "xor",
            (0x00, 5) => "srl",
            (0x00, 6) => "or",
            (0x00, 7) => "and",
            (0x01, 0) => "mul",
            (0x01, 1) => "mulh",
            (0x01, 2) => "mulhsu",
            (0x01, 3) => "mulhu",
            (0x01, 4) => "div",
            (0x01, 5) => "divu",
            (0x01, 6) => "rem",
            (0x01, 7) => "remu",
            (0x20, 0) => "sub",
            (0x20, 5) => "sra",
            _ => return None,
        };
        self.name(4, name);
        self.registers(&[x(rd), x(rs1), x(rs2)])
    }

    fn operation_word(&mut self, rd: u32, rs1: u32, rs2: u32, funct3: u32, funct7: u32) -> Known {
        let name = match (funct7, funct3) {
            (0x20, 0) if rs1 == 0 => return self.pair("negw", rd, rs2),
            (0x00, 0) => "addw",
            (0x00, 1) => "sllw",
            (0x00, 5) => "srlw",
            (0x01, 0) => "mulw",
            (0x01, 4) => "divw",
            (0x01, 5) => "divuw",
            (0x01, 6) => "remw",
            (0x01, 7) => "remuw",
            (0x20, 0) => "subw",
            (0x20, 5) => "sraw",
            _ => return None,
        };
        self.name(4, name);
        self.registers(&[x(rd), x(rs1), x(rs2)])
    }

    fn atomic(&mut self, rd: u32, rs1: u32, rs2: u32, funct3: u32, funct7: u32) -> Known {
        let size = match funct3 {
            2 => ".w",
            3 if self.wide => ".d",
            _ => return None,
        };
        let order = ["", ".rl", ".aq", ".aqrl"][funct7 as usize & 3];
        let name = match funct7 >> 2 {
            0x00 => "amoadd",
            0x01 => "amoswap",
            0x02 if rs2 == 0 => "lr",
            0x03 => "sc",
            0x04 => "amoxor",
            0x08 => "amoor",
            0x0c => "amoand",
            0x10 => "amomin",
            0x14 => "amomax",
            0x18 => "amominu",
            0x1c => "amomaxu",
            _ => return None,
        };
        self.out.start_with(4, &[name, size, order]);
        self.out.register(x(rd));
        if name != "lr" {
            self.out.register(x(rs2));
        }
        self.out.separate();
        self.out.push("(");
        self.out.part(Role::Register, |text| {
            text.push(x(rs1));
        });
        self.out.push(")");
        Some(())
    }

    /// The rounding mode, which the syntax leaves out when it is dynamic.
    fn rounding(&mut self, mode: u32) -> Known {
        const MODES: [&str; 7] = ["rne", "rtz", "rdn", "rup", "rmm", "unknown", "unknown"];
        if let Some(name) = MODES.get(mode as usize) {
            self.out.word(name);
        }
        Some(())
    }

    fn floating(&mut self, rd: u32, rs1: u32, rs2: u32, funct3: u32, funct7: u32) -> Known {
        let double = funct7 & 1 == 1;
        let format = match funct7 & 3 {
            0 => ".s",
            1 => ".d",
            _ => return None,
        };
        let integers = ["w", "wu", "l", "lu"];
        let integer = integers
            .get(rs2 as usize)
            .copied()
            .filter(|_| self.wide || rs2 < 2);
        match (funct7 >> 2, funct3) {
            (operation @ 0x00..=0x03, _) => {
                let name = ["fadd", "fsub", "fmul", "fdiv"][operation as usize];
                self.out.start_with(4, &[name, format]);
                self.registers(&[f(rd), f(rs1), f(rs2)])?;
                self.rounding(funct3)
            }
            (0x04, 0..=2) => {
                if rs1 == rs2 {
                    let name = ["fmv", "fneg", "fabs"][funct3 as usize];
                    self.out.start_with(4, &[name, format]);
                    return self.registers(&[f(rd), f(rs1)]);
                }
                let name = ["fsgnj", "fsgnjn", "fsgnjx"][funct3 as usize];
                self.out.start_with(4, &[name, format]);
                self.registers(&[f(rd), f(rs1), f(rs2)])
            }
            (0x05, 0..=1) => {
                let name = ["fmin", "fmax"][funct3 as usize];
                self.out.start_with(4, &[name, format]);
                self.registers(&[f(rd), f(rs1), f(rs2)])
            }
            (0x08, _) if rs2 == u32::from(!double) => {
                let name = if double { "fcvt.d.s" } else { "fcvt.s.d" };
                self.name(4, name);
                self.registers(&[f(rd), f(rs1)])?;
                // The conversion to double is exact.
                if double && funct3 == 0 {
                    return Some(());
                }
                self.rounding(funct3)
            }
            (0x0b, _) if rs2 == 0 => {
                self.out.start_with(4, &["fsqrt", format]);
                self.registers(&[f(rd), f(rs1)])?;
                self.rounding(funct3)
            }
            (0x14, 0..=2) => {
                let name = ["fle", "flt", "feq"][funct3 as usize];
                self.out.start_with(4, &[name, format]);
                self.registers(&[x(rd), f(rs1), f(rs2)])
            }
            (0x18, _) => {
                self.out.start_with(4, &["fcvt.", integer?, format]);
                self.registers(&[x(rd), f(rs1)])?;
                self.rounding(funct3)
            }
            (0x1a, _) => {
                self.out.start_with(4, &["fcvt", format, ".", integer?]);
                self.registers(&[f(rd), x(rs1)])?;
                // A 32-bit integer fits a double without rounding.
                if double && rs2 < 2 && funct3 == 0 {
                    return Some(());
                }
                self.rounding(funct3)
            }
            (0x1c, 0) if rs2 == 0 && (self.wide || !double) => {
                self.name(4, if double { "fmv.x.d" } else { "fmv.x.w" });
                self.registers(&[x(rd), f(rs1)])
            }
            (0x1c, 1) if rs2 == 0 => {
                self.out.start_with(4, &["fclass", format]);
                self.registers(&[x(rd), f(rs1)])
            }
            (0x1e, 0) if rs2 == 0 && (self.wide || !double) => {
                self.name(4, if double { "fmv.d.x" } else { "fmv.w.x" });
                self.registers(&[f(rd), x(rs1)])
            }
            _ => None,
        }
    }

    fn conditional(&mut self, word: u32, rs1: u32, rs2: u32, funct3: u32) -> Known {
        let distance = signed(
            bits(word, 31, 1) << 12
                | bits(word, 7, 1) << 11
                | bits(word, 25, 6) << 5
                | bits(word, 8, 4) << 1,
            13,
        );
        match (funct3, rs1, rs2) {
            (0, _, 0) => self.zero_branch(4, "beqz", rs1, distance),
            (1, _, 0) => self.zero_branch(4, "bnez", rs1, distance),
            (4, _, 0) => self.zero_branch(4, "bltz", rs1, distance),
            (4, 0, _) => self.zero_branch(4, "bgtz", rs2, distance),
            (5, 0, _) => self.zero_branch(4, "blez", rs2, distance),
            (5, _, 0) => self.zero_branch(4, "bgez", rs1, distance),
            _ => {
                let name = match funct3 {
                    0 => "beq",
                    1 => "bne",
                    4 => "blt",
                    5 => "bge",
                    6 => "bltu",
                    7 => "bgeu",
                    _ => return None,
                };
                self.name(4, name);
                self.registers(&[x(rs1), x(rs2)])?;
                self.jump(Kind::Branch, distance);
                Some(())
            }
        }
    }

    /// A comparison with zero: `beqz register,target`.
    fn zero_branch(&mut self, length: usize, name: &str, register: u32, distance: i64) -> Known {
        self.name(length, name);
        self.out.register(x(register));
        self.jump(Kind::Branch, distance);
        Some(())
    }

    fn indirect(&mut self, rd: u32, rs1: u32, offset: i64) -> Known {
        if (rd, rs1, offset) == (0, 1, 0) {
            self.name(4, "ret");
            return Some(());
        }
        self.name(4, if rd == 0 { "jr" } else { "jalr" });
        if rd > 1 {
            self.out.register(x(rd));
        }
        if offset == 0 {
            self.out.register(x(rs1));
        } else {
            self.out.memory(offset, x(rs1));
        }
        Some(())
    }

    fn system(&mut self, word: u32, rd: u32, rs1: u32, funct3: u32) -> Known {
        let plain = match word {
            0x0000_0073 => "ecall",
            0x0010_0073 => "ebreak",
            0x0020_0073 => "uret",
            0x1020_0073 => "sret",
            0x1050_0073 => "wfi",
            0x2020_0073 => "hret",
            0x3020_0073 => "mret",
            0x7b20_0073 => "dret",
            0xc000_1073 => "unimp",
            _ => "",
        };
        if !plain.is_empty() {
            self.name(4, plain);
            return Some(());
        }
        let csr = word >> 20;
        if funct3 == 0 {
            return self.translation_fence(word, rs1);
        }
        let immediate = funct3 & 4 != 0;
        // The floating-point and counter registers have their own names.
        let special = match (funct3, csr) {
            (1, 1) => "fsflags",
            (1, 2) => "fsrm",
            (1, 3) => "fscsr",
            (5, 1) => "fsflagsi",
            (5, 2) => "fsrmi",
            (2, 1) if rs1 == 0 => "frflags",
            (2, 2) if rs1 == 0 => "frrm",
            (2, 3) if rs1 == 0 => "frcsr",
            (2, 0xc00) if rs1 == 0 => "rdcycle",
            (2, 0xc01) if rs1 == 0 => "rdtime",
            (2, 0xc02) if rs1 == 0 => "rdinstret",
            (2, 0xc80) if rs1 == 0 && !self.wide => "rdcycleh",
            (2, 0xc81) if rs1 == 0 && !self.wide => "rdtimeh",
            (2, 0xc82) if rs1 == 0 && !self.wide => "rdinstreth",
            _ => "",
        };
        if !special.is_empty() {
            self.name(4, special);
            if rd != 0 || funct3 != 1 {
                self.out.register(x(rd));
            }
            if funct3 != 2 {
                self.source(rs1, immediate);
            }
            return Some(());
        }
        let name = match (funct3, rd, rs1) {
            (2, _, 0) => "csrr",
            (1, 0, _) => "csrw",
            (2, 0, _) => "csrs",
            (3, 0, _) => "csrc",
            (5, 0, _) => "csrwi",
            (6, 0, _) => "csrsi",
            (7, 0, _) => "csrci",
            (1, ..) => "csrrw",
            (2, ..) => "csrrs",
            (3, ..) => "csrrc",
            (5, ..) => "csrrwi",
            (6, ..) => "csrrsi",
            (7, ..) => "csrrci",
            _ => return None,
        };
        self.name(4, name);
        if rd != 0 || name == "csrr" {
            self.out.register(x(rd));
        }
        self.csr(csr);
        if name != "csrr" {
            self.source(rs1, immediate);
        }
        Some(())
    }

    fn source(&mut self, rs1: u32, immediate: bool) {
        if immediate {
            self.out.decimal(rs1.into());
        } else {
            self.out.register(x(rs1));
        }
    }

    /// `sfence.vma`, with the operands that are not `zero`.
    fn translation_fence(&mut self, word: u32, rs1: u32) -> Known {
        if word & 0xfe00_7fff != 0x1200_0073 {
            return None;
        }
        self.name(4, "sfence.vma");
        let rs2 = bits(word, 20, 5);
        if (rs1, rs2) != (0, 0) {
            self.out.register(x(rs1));
        }
        if rs2 != 0 {
            self.out.register(x(rs2));
        }
        Some(())
    }

    fn csr(&mut self, number: u32) {
        self.out.separate();
        self.out.part(Role::Register, |text| {
            csr::write(number, text);
        });
    }

    fn compressed(&mut self, half: u32) -> Known {
        // Registers of three bits are x8 to x15.
        let high = bits(half, 7, 3) + 8;
        let low = bits(half, 2, 3) + 8;
        let rd = bits(half, 7, 5);
        let rs2 = bits(half, 2, 5);
        let funct3 = bits(half, 13, 3);
        let six = bits(half, 12, 1) << 5 | rs2;
        let value = signed(six, 6);
        match (half & 3, funct3) {
            (0, 0) => {
                if half == 0 {
                    self.name(2, "unimp");
                    return Some(());
                }
                let offset = bits(half, 11, 2) << 4
                    | bits(half, 7, 4) << 6
                    | bits(half, 6, 1) << 2
                    | bits(half, 5, 1) << 3;
                if offset == 0 {
                    return None;
                }
                self.name(2, "addi");
                self.registers(&[x(low), x(2)])?;
                self.out.decimal(offset.into());
                Some(())
            }
            (0, _) => {
                let word = bits(half, 10, 3) << 3 | bits(half, 6, 1) << 2 | bits(half, 5, 1) << 6;
                let double = bits(half, 10, 3) << 3 | bits(half, 5, 2) << 6;
                let (name, register, offset) = match (funct3, self.wide) {
                    (1, _) => ("fld", f(low), double),
                    (2, _) => ("lw", x(low), word),
                    (3, true) => ("ld", x(low), double),
                    (3, false) => ("flw", f(low), word),
                    (5, _) => ("fsd", f(low), double),
                    (6, _) => ("sw", x(low), word),
                    (7, true) => ("sd", x(low), double),
                    (7, false) => ("fsw", f(low), word),
                    _ => return None,
                };
                self.transfer(2, name, register, offset.into(), high)
            }
            (1, 0) => {
                match (rd, value) {
                    (0, 0) => self.name(2, "nop"),
                    (0, _) => {
                        self.name(2, "c.nop");
                        self.out.decimal(value);
                    }
                    _ => {
                        self.name(2, "addi");
                        self.registers(&[x(rd), x(rd)])?;
                        self.out.decimal(value);
                    }
                }
                Some(())
            }
            (1, 1) if self.wide => {
                if rd == 0 {
                    return None;
                }
                if value == 0 {
                    self.name(2, "sext.w");
                    return self.registers(&[x(rd), x(rd)]);
                }
                self.name(2, "addiw");
                self.registers(&[x(rd), x(rd)])?;
                self.out.decimal(value);
                Some(())
            }
            (1, 1 | 5) => {
                let distance = signed(
                    bits(half, 12, 1) << 11
                        | bits(half, 11, 1) << 4
                        | bits(half, 9, 2) << 8
                        | bits(half, 8, 1) << 10
                        | bits(half, 7, 1) << 6
                        | bits(half, 6, 1) << 7
                        | bits(half, 3, 3) << 1
                        | bits(half, 2, 1) << 5,
                    12,
                );
                let (name, kind) = if funct3 == 1 {
                    ("jal", Kind::Call)
                } else {
                    ("j", Kind::Jump)
                };
                self.name(2, name);
                self.jump(kind, distance);
                Some(())
            }
            (1, 2) => {
                self.name(2, if rd == 0 { "c.li" } else { "li" });
                self.out.register(x(rd));
                self.out.decimal(value);
                Some(())
            }
            (1, 3) if rd == 2 => {
                let offset = signed(
                    bits(half, 12, 1) << 9
                        | bits(half, 6, 1) << 4
                        | bits(half, 5, 1) << 6
                        | bits(half, 3, 2) << 7
                        | bits(half, 2, 1) << 5,
                    10,
                );
                if offset == 0 {
                    return None;
                }
                self.name(2, "addi");
                self.registers(&[x(2), x(2)])?;
                self.out.decimal(offset);
                Some(())
            }
            (1, 3) => {
                if value == 0 {
                    return None;
                }
                self.name(2, if rd == 0 { "c.lui" } else { "lui" });
                self.out.register(x(rd));
                self.out.hex((value as u32 & 0xf_ffff).into());
                Some(())
            }
            (1, 4) => self.compressed_operation(half, high, low, six, value),
            (1, _) => {
                let distance = signed(
                    bits(half, 12, 1) << 8
                        | bits(half, 10, 2) << 3
                        | bits(half, 5, 2) << 6
                        | bits(half, 3, 2) << 1
                        | bits(half, 2, 1) << 5,
                    9,
                );
                let name = if funct3 == 6 { "beqz" } else { "bnez" };
                self.zero_branch(2, name, high, distance)
            }
            (_, 0) => self.compressed_shift(rd, six, ["slli", "c.slli", "c.slli64"]),
            (_, 4) => self.compressed_register(half, rd, rs2),
            _ => {
                let load = bits(half, 12, 1) << 5;
                let word_load = load | bits(half, 4, 3) << 2 | bits(half, 2, 2) << 6;
                let double_load = load | bits(half, 5, 2) << 3 | bits(half, 2, 3) << 6;
                let word_store = bits(half, 9, 4) << 2 | bits(half, 7, 2) << 6;
                let double_store = bits(half, 10, 3) << 3 | bits(half, 7, 3) << 6;
                let (name, register, offset) = match (funct3, self.wide) {
                    (1, _) => ("fld", f(rd), double_load),
                    // A load into x0 is reserved.
                    (2 | 3, _) if rd == 0 && (funct3 == 2 || self.wide) => return None,
                    (2, _) => ("lw", x(rd), word_load),
                    (3, true) => ("ld", x(rd), double_load),
                    (3, false) => ("flw", f(rd), word_load),
                    (5, _) => ("fsd", f(rs2), double_store),
                    (6, _) => ("sw", x(rs2), word_store),
                    (7, true) => ("sd", x(rs2), double_store),
                    _ => ("fsw", f(rs2), word_store),
                };
                self.transfer(2, name, register, offset.into(), 2)
            }
        }
    }

    /// A shift by a constant. The names are the one of the instruction, of
    /// its hint for `zero`, and of its hint for the amount 0.
    fn compressed_shift(&mut self, register: u32, amount: u32, names: [&str; 3]) -> Known {
        let [name, hint, hint64] = names;
        if amount == 0 {
            self.name(2, hint64);
            self.out.register(x(register));
            return Some(());
        }
        // RV32 reserves amounts of 32 and more.
        if !self.wide && amount >= 32 {
            return None;
        }
        if register == 0 {
            self.name(2, hint);
            self.out.register(x(0));
        } else {
            self.name(2, name);
            self.registers(&[x(register), x(register)])?;
        }
        self.out.hex(amount.into());
        Some(())
    }

    fn compressed_operation(
        &mut self,
        half: u32,
        register: u32,
        source: u32,
        amount: u32,
        value: i64,
    ) -> Known {
        match bits(half, 10, 2) {
            0 => self.compressed_shift(register, amount, ["srli", "c.srli", "c.srli64"]),
            1 => self.compressed_shift(register, amount, ["srai", "c.srai", "c.srai64"]),
            2 => {
                self.name(2, "andi");
                self.registers(&[x(register), x(register)])?;
                self.out.decimal(value);
                Some(())
            }
            _ => {
                let name = match (bits(half, 12, 1), bits(half, 5, 2)) {
                    (0, 0) => "sub",
                    (0, 1) => "xor",
                    (0, 2) => "or",
                    (0, _) => "and",
                    (_, 0) if self.wide => "subw",
                    (_, 1) if self.wide => "addw",
                    _ => return None,
                };
                self.name(2, name);
                self.registers(&[x(register), x(register), x(source)])
            }
        }
    }

    fn compressed_register(&mut self, half: u32, rd: u32, rs2: u32) -> Known {
        match (bits(half, 12, 1), rd, rs2) {
            (0, 0, 0) => return None,
            (0, 1, 0) => self.name(2, "ret"),
            (0, _, 0) => {
                self.name(2, "jr");
                self.out.register(x(rd));
            }
            (0, ..) => {
                self.name(2, if rd == 0 { "c.mv" } else { "mv" });
                self.registers(&[x(rd), x(rs2)])?;
            }
            (_, 0, 0) => self.name(2, "ebreak"),
            (_, _, 0) => {
                self.name(2, "jalr");
                self.out.register(x(rd));
            }
            (_, 0, _) => {
                self.name(2, "c.add");
                self.registers(&[x(0), x(rs2)])?;
            }
            _ => {
                self.name(2, "add");
                self.registers(&[x(rd), x(rd), x(rs2)])?;
            }
        }
        Some(())
    }
}
