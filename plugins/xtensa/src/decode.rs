//! The instructions of the Xtensa processors in Espressif's chips, in the
//! syntax of GNU objdump: the LX106 of the ESP8266, the LX6 of the ESP32 and the
//! LX7 of the ESP32-S2 and ESP32-S3.
//!
//! An Xtensa processor is built from options, so a chip can lack instructions
//! that another one has. The names of the options are those of the Xtensa
//! Instruction Set Architecture Reference Manual. This file has the integer
//! instructions, `float.rs` those of the floating-point coprocessor, `mac16.rs`
//! those of the MAC16 Option and `vector.rs` the vector instructions of the
//! ESP32-S3. `registers.rs` names the special and user registers.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

// The paths also hold where another crate includes this file.
#[path = "float.rs"]
mod float;
#[path = "mac16.rs"]
mod mac16;
#[path = "registers.rs"]
mod registers;
#[path = "vector.rs"]
mod vector;

/// The positions of the `cpu=` lines. Without a selected chip the decoder knows
/// the instructions of all of them but the GPIO instructions of the ESP32-S2,
/// because the ESP32-S3 has others in their place.
const ESP8266: usize = 0;
const ESP32: usize = 1;
const ESP32S2: usize = 2;
const ESP32S3: usize = 3;

/// What an instruction needs and some chip lacks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Feature {
    Windowed,
    Loop,
    /// `MULUH` and `MULSH`. Every chip has `MULL`.
    MultiplyHigh,
    Divide,
    /// `MIN`, `MAX`, `SEXT` and `CLAMPS`. Every chip has `NSA` and `NSAU`.
    Miscellaneous,
    Boolean,
    Mac16,
    Float,
    ConditionalStore,
    Synchronization,
    ThreadPointer,
    /// What the LX6 added.
    Lx6,
    /// What the LX7 added.
    Lx7,
    /// The helpers for double precision and the output signals of the ESP32.
    Esp32,
    /// The GPIO instructions of the ESP32-S2.
    Esp32S2,
    /// The vector and GPIO instructions of the ESP32-S3.
    Esp32S3,
}

impl Feature {
    /// The comment on an instruction that the selected chip lacks.
    const fn name(self) -> &'static str {
        match self {
            Self::Windowed => "Windowed Register Option",
            Self::Loop => "Loop Option",
            Self::MultiplyHigh => "32-bit Integer Multiply Option, high half",
            Self::Divide => "32-bit Integer Divide Option",
            Self::Miscellaneous => "Miscellaneous Operations Option",
            Self::Boolean => "Boolean Option",
            Self::Mac16 => "MAC16 Option",
            Self::Float => "Floating-Point Coprocessor Option",
            Self::ConditionalStore => "Conditional Store Option",
            Self::Synchronization => "Multiprocessor Synchronization Option",
            Self::ThreadPointer => "Thread Pointer Option",
            Self::Lx6 => "LX6",
            Self::Lx7 => "LX7",
            Self::Esp32 => "ESP32",
            Self::Esp32S2 => "ESP32-S2",
            Self::Esp32S3 => "ESP32-S3",
        }
    }

    /// Whether the chip of a profile has it.
    const fn is_in(self, profile: Option<usize>) -> bool {
        match profile {
            Some(ESP8266) => false,
            Some(ESP32) => !matches!(self, Self::Lx7 | Self::Esp32S2 | Self::Esp32S3),
            Some(ESP32S2) => matches!(
                self,
                Self::Windowed
                    | Self::MultiplyHigh
                    | Self::Divide
                    | Self::Miscellaneous
                    | Self::Synchronization
                    | Self::ThreadPointer
                    | Self::Lx6
                    | Self::Lx7
                    | Self::Esp32S2
            ),
            Some(ESP32S3) => !matches!(self, Self::Esp32 | Self::Esp32S2),
            // The ESP32-S3 has other instructions in the place of the GPIO
            // instructions of the ESP32-S2.
            _ => !matches!(self, Self::Esp32S2),
        }
    }
}

const A: [&str; 16] = [
    "a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8", "a9", "a10", "a11", "a12", "a13", "a14",
    "a15",
];
const F: [&str; 16] = [
    "f0", "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12", "f13", "f14",
    "f15",
];
const B: [&str; 16] = [
    "b0", "b1", "b2", "b3", "b4", "b5", "b6", "b7", "b8", "b9", "b10", "b11", "b12", "b13", "b14",
    "b15",
];
const M: [&str; 4] = ["m0", "m1", "m2", "m3"];

/// The constants of `BEQI` and its relatives by the field `r`. Those of `BLTUI`
/// and `BGEUI` have 32768 and 65536 in the first two places.
const CONSTANTS: [i32; 16] = [-1, 1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 16, 32, 64, 128, 256];

/// The length by the low four bits of the first byte. The instructions of 4
/// bytes are those of the ESP32-S3.
fn length(first: u8, profile: Option<usize>) -> usize {
    match first & 15 {
        0..=7 => 3,
        8..=13 => 2,
        _ if Feature::Esp32S3.is_in(profile) => 4,
        _ => 3,
    }
}

/// What the header of an ELF file says: it does not name the chip, and all chips are
/// little-endian. A big-endian processor has other encodings.
pub const fn profile(_format: i32, _subtype: i32, _flags: u32, layout: i32) -> i32 {
    const BIG_ENDIAN: i32 = 2;
    if layout & BIG_ENDIAN == 0 { -1 } else { -2 }
}

/// Decode the instruction at the start of `code`. Instructions are
/// little-endian in every chip.
pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let first = code.bytes.first().copied().unwrap_or_default();
    let length = length(first, code.profile);
    let Some(bytes) = code.bytes.get(..length) else {
        return out.truncated(code.bytes.len());
    };
    let word = bytes
        .iter()
        .rev()
        .fold(0, |word, byte| word << 8 | u32::from(*byte));
    let mut row = Row {
        word,
        length,
        // An address has 32 bits.
        address: code.address as u32,
        profile: code.profile,
        lacks: None,
        out,
    };
    if row.instruction().is_none() {
        let lacks = row.lacks;
        out.unknown(length);
        if let Some(feature) = lacks {
            out.reason(feature.name());
        }
    }
}

/// `None` is an encoding that the chip does not have. The text written before it
/// is dropped.
type Known = Option<()>;

struct Row<'a> {
    word: u32,
    length: usize,
    address: u32,
    profile: Option<usize>,
    /// What the chip lacks for the instruction, when another one has it.
    lacks: Option<Feature>,
    out: &'a mut Instruction,
}

/// The entry of a table for a field, which always has one.
fn name<'a>(names: &[&'a str], field: u32) -> &'a str {
    names.get(field as usize).copied().unwrap_or_default()
}

/// The name of an instruction, `None` for a place without one.
fn named<'a>(names: &[&'a str], field: u32) -> Option<&'a str> {
    Some(name(names, field)).filter(|name| !name.is_empty())
}

/// The low `count` bits of `value` as a signed number.
const fn signed(value: u32, count: u32) -> i32 {
    (value << (32 - count)) as i32 >> (32 - count)
}

/// The fields of the formats.
impl Row<'_> {
    /// The bits from `low`, `count` of them.
    const fn bits(&self, low: u32, count: u32) -> u32 {
        self.word >> low & ((1 << count) - 1)
    }

    const fn t(&self) -> u32 {
        self.bits(4, 4)
    }

    const fn s(&self) -> u32 {
        self.bits(8, 4)
    }

    const fn r(&self) -> u32 {
        self.bits(12, 4)
    }

    const fn op1(&self) -> u32 {
        self.bits(16, 4)
    }

    const fn op2(&self) -> u32 {
        self.bits(20, 4)
    }

    const fn imm8(&self) -> u32 {
        self.bits(16, 8)
    }
}

/// The parts of a row.
impl Row<'_> {
    /// The chip has to have `feature` for the instruction.
    fn needs(&mut self, feature: Feature) -> Known {
        if feature.is_in(self.profile) {
            Some(())
        } else {
            self.lacks = Some(feature);
            None
        }
    }

    /// Start the text of the instruction.
    fn start(&mut self, name: &str) {
        self.out.start(self.length, name);
    }

    fn a(&mut self, number: u32) {
        self.out.register(name(&A, number));
    }

    fn f(&mut self, number: u32) {
        self.out.register(name(&F, number));
    }

    fn b(&mut self, number: u32) {
        self.out.register(name(&B, number));
    }

    fn m(&mut self, number: u32) {
        self.out.register(name(&M, number));
    }

    /// A number as objdump writes it: decimal below 256, and else the bits of
    /// the register in hexadecimal.
    fn number(&mut self, value: i32) {
        if value.unsigned_abs() < 256 {
            self.out.decimal(value.into());
        } else {
            self.out.hex((value as u32).into());
        }
    }

    /// An unsigned field.
    fn field(&mut self, value: u32) {
        self.number(value as i32);
    }

    /// The target of a jump or a branch. Its distance counts from the address 4
    /// bytes behind the first one of the instruction, whatever its length.
    fn to(&mut self, kind: Kind, distance: i32) {
        let target = self.address.wrapping_add(4).wrapping_add_signed(distance);
        self.out.branch(kind, target.into());
    }

    fn aaa(&mut self, name: &str) -> Known {
        self.start(name);
        self.a(self.r());
        self.a(self.s());
        self.a(self.t());
        Some(())
    }

    /// The registers `t` and `s` of an instruction with one source.
    fn ts(&mut self, name: &str) -> Known {
        self.start(name);
        self.a(self.t());
        self.a(self.s());
        Some(())
    }

    /// The one register `s`.
    fn s_only(&mut self, name: &str) -> Known {
        self.start(name);
        self.a(self.s());
        Some(())
    }

    fn alone(&mut self, name: &str) -> Known {
        self.start(name);
        Some(())
    }
}

/// `Some` when the field that the instruction does not use is 0.
fn zero(field: u32) -> Known {
    (field == 0).then_some(())
}

/// The formats.
impl Row<'_> {
    fn instruction(&mut self) -> Known {
        match self.bits(0, 4) {
            0 => self.registers(),
            1 => {
                self.start("l32r");
                self.a(self.t());
                // The literal is in front of the instruction.
                let distance = (self.bits(8, 16) | 0xffff_0000) << 2;
                let literal = (self.address.wrapping_add(3) & !3).wrapping_add(distance);
                self.out.branch(Kind::Read, literal.into());
                Some(())
            }
            2 => self.load_store(),
            3 => self.float_load_store(),
            4 => self.mac16().or_else(|| self.vector()),
            5 => {
                const NAMES: [&str; 4] = ["call0", "call4", "call8", "call12"];
                let window = self.bits(4, 2);
                if window != 0 {
                    self.needs(Feature::Windowed)?;
                }
                self.start(name(&NAMES, window));
                let target = (self.address & !3)
                    .wrapping_add(4)
                    .wrapping_add_signed(signed(self.bits(6, 18), 18) << 2);
                self.out.branch(Kind::Call, target.into());
                Some(())
            }
            6 => self.jump_or_immediate(),
            7 => self.branch(),
            8 | 9 => {
                self.start(if self.word & 1 == 0 {
                    "l32i.n"
                } else {
                    "s32i.n"
                });
                self.a(self.t());
                self.a(self.s());
                self.field(self.r() << 2);
                Some(())
            }
            10 => self.aaa("add.n"),
            11 => {
                self.start("addi.n");
                self.a(self.r());
                self.a(self.s());
                self.number(match self.t() {
                    0 => -1,
                    value => value as i32,
                });
                Some(())
            }
            12 => self.narrow_immediate(),
            13 => self.narrow(),
            _ => self.vector(),
        }
    }

    /// `MOVI.N`, `BEQZ.N` and `BNEZ.N`.
    fn narrow_immediate(&mut self) -> Known {
        let t = self.t();
        if t & 8 == 0 {
            self.start("movi.n");
            self.a(self.s());
            let value = ((t & 7) << 4 | self.r()) as i32;
            // -32 to 95
            self.number(if value > 95 { value - 128 } else { value });
        } else {
            self.start(if t & 4 == 0 { "beqz.n" } else { "bnez.n" });
            self.a(self.s());
            self.to(Kind::Branch, ((t & 3) << 4 | self.r()) as i32);
        }
        Some(())
    }

    fn narrow(&mut self) -> Known {
        let s = self.s();
        match (self.r(), self.t()) {
            (0, _) => self.ts("mov.n"),
            (15, 0) => self.alone("ret.n"),
            (15, 1) => {
                self.needs(Feature::Windowed)?;
                self.alone("retw.n")
            }
            (15, 2) => {
                self.start("break.n");
                self.field(s);
                Some(())
            }
            (15, 3) => zero(s).and_then(|()| self.alone("nop.n")),
            (15, 6) => zero(s).and_then(|()| self.alone("ill.n")),
            _ => None,
        }
    }

    /// `L8UI` to `S32RI`, `MOVI`, `ADDI` and `ADDMI`.
    fn load_store(&mut self) -> Known {
        let offset = self.imm8();
        let (name, value) = match self.r() {
            0 => ("l8ui", offset as i32),
            1 => ("l16ui", (offset << 1) as i32),
            2 => ("l32i", (offset << 2) as i32),
            4 => ("s8i", offset as i32),
            5 => ("s16i", (offset << 1) as i32),
            6 => ("s32i", (offset << 2) as i32),
            9 => ("l16si", (offset << 1) as i32),
            10 => {
                self.start("movi");
                self.a(self.t());
                self.number(signed(self.s() << 8 | offset, 12));
                return Some(());
            }
            11 => {
                self.needs(Feature::Synchronization)?;
                ("l32ai", (offset << 2) as i32)
            }
            12 => ("addi", signed(offset, 8)),
            13 => ("addmi", signed(offset, 8) << 8),
            14 => {
                self.needs(Feature::ConditionalStore)?;
                ("s32c1i", (offset << 2) as i32)
            }
            15 => {
                self.needs(Feature::Synchronization)?;
                ("s32ri", (offset << 2) as i32)
            }
            // 7 has the instructions for a cache, which no chip has in its
            // processor.
            _ => return None,
        };
        self.ts(name)?;
        self.number(value);
        Some(())
    }

    fn float_load_store(&mut self) -> Known {
        let name = match self.r() {
            0 => "lsi",
            4 => "ssi",
            8 => "lsip",
            12 => "ssip",
            _ => return None,
        };
        self.needs(Feature::Float)?;
        self.start(name);
        self.f(self.t());
        self.a(self.s());
        self.field(self.imm8() << 2);
        Some(())
    }

    /// `J`, the branches that compare with 0 or a constant, `ENTRY` and the
    /// loops.
    fn jump_or_immediate(&mut self) -> Known {
        const ZERO: [&str; 4] = ["beqz", "bnez", "bltz", "bgez"];
        const CONSTANT: [&str; 4] = ["beqi", "bnei", "blti", "bgei"];
        let m = self.bits(6, 2);
        let near = signed(self.imm8(), 8);
        match (self.bits(4, 2), m) {
            (0, _) => {
                self.start("j");
                self.to(Kind::Jump, signed(self.bits(6, 18), 18));
            }
            (1, _) => {
                self.s_only(name(&ZERO, m))?;
                self.to(Kind::Branch, signed(self.bits(12, 12), 12));
            }
            (2, _) => {
                self.s_only(name(&CONSTANT, m))?;
                let constant = CONSTANTS.get(self.r() as usize).copied();
                self.number(constant.unwrap_or_default());
                self.to(Kind::Branch, near);
            }
            (_, 0) => {
                self.needs(Feature::Windowed)?;
                self.s_only("entry")?;
                self.field(self.bits(12, 12) << 3);
            }
            (_, 1) => {
                let (name, feature) = match self.r() {
                    0 => ("bf", Feature::Boolean),
                    1 => ("bt", Feature::Boolean),
                    8 => ("loop", Feature::Loop),
                    9 => ("loopnez", Feature::Loop),
                    10 => ("loopgtz", Feature::Loop),
                    _ => return None,
                };
                self.needs(feature)?;
                if feature == Feature::Boolean {
                    self.start(name);
                    self.b(self.s());
                    self.to(Kind::Branch, near);
                } else {
                    self.s_only(name)?;
                    // The end of the loop, which is always behind it.
                    self.to(Kind::Branch, self.imm8() as i32);
                }
            }
            _ => {
                self.s_only(if m == 2 { "bltui" } else { "bgeui" })?;
                self.number(match self.r() {
                    0 => 0x8000,
                    1 => 0x1_0000,
                    r => CONSTANTS.get(r as usize).copied().unwrap_or_default(),
                });
                self.to(Kind::Branch, near);
            }
        }
        Some(())
    }

    /// The branches that compare two registers or test a bit.
    fn branch(&mut self) -> Known {
        const NAMES: [&str; 16] = [
            "bnone", "beq", "blt", "bltu", "ball", "bbc", "bbci", "bbci", "bany", "bne", "bge",
            "bgeu", "bnall", "bbs", "bbsi", "bbsi",
        ];
        let r = self.r();
        self.s_only(name(&NAMES, r))?;
        if matches!(r, 6 | 7 | 14 | 15) {
            self.field((r & 1) << 4 | self.t());
        } else {
            self.a(self.t());
        }
        self.to(Kind::Branch, signed(self.imm8(), 8));
        Some(())
    }

    /// The instructions on registers, which `op1` and `op2` tell apart.
    fn registers(&mut self) -> Known {
        let op2 = self.op2();
        match self.op1() {
            0 => self.arithmetic(),
            1 => self.shifts(),
            2 => self.multiply_divide(),
            3 => self.special_and_moves(),
            op1 @ (4 | 5) => {
                self.start("extui");
                self.a(self.r());
                self.a(self.t());
                self.field((op1 & 1) << 4 | self.s());
                self.field(op2 + 1);
                Some(())
            }
            6 => self.gpio().or_else(|| self.vector()),
            7 => self.vector(),
            8 => {
                let name = match op2 {
                    0 => "lsx",
                    1 => "lsxp",
                    4 => "ssx",
                    5 => "ssxp",
                    _ => return None,
                };
                self.needs(Feature::Float)?;
                self.start(name);
                self.f(self.r());
                self.a(self.s());
                self.a(self.t());
                Some(())
            }
            9 => {
                let (name, feature, base) = match op2 {
                    0 => ("l32e", Feature::Windowed, -64),
                    4 => ("s32e", Feature::Windowed, -64),
                    5 => ("s32nb", Feature::Lx6, 0),
                    _ => return None,
                };
                self.needs(feature)?;
                self.ts(name)?;
                self.number((self.r() << 2) as i32 + base);
                Some(())
            }
            10 => self.float(),
            11 => self.float_compare(),
            14 => self.double_helpers(),
            15 => {
                self.needs(Feature::Esp32)?;
                self.aaa("f64cmph")?;
                self.field(op2);
                Some(())
            }
            _ => None,
        }
    }

    /// `op1` 0: arithmetic, the jumps to a register and what the manual calls
    /// the group ST0, ST1, TLB and RT0.
    fn arithmetic(&mut self) -> Known {
        const NAMES: [&str; 16] = [
            "", "and", "or", "xor", "", "", "", "", "add", "addx2", "addx4", "addx8", "sub",
            "subx2", "subx4", "subx8",
        ];
        let (t, s) = (self.t(), self.s());
        match self.op2() {
            0 => self.system(),
            4 => match self.r() {
                r @ 0..=3 => {
                    const SHIFT: [&str; 4] = ["ssr", "ssl", "ssa8l", "ssa8b"];
                    zero(t)?;
                    self.s_only(name(&SHIFT, r))
                }
                4 if t < 2 => {
                    self.start("ssai");
                    self.field(t << 4 | s);
                    Some(())
                }
                6 => self.ts("rer"),
                7 => self.ts("wer"),
                8 => {
                    zero(s)?;
                    self.needs(Feature::Windowed)?;
                    self.start("rotw");
                    self.number(signed(t, 4));
                    Some(())
                }
                14 => self.ts("nsa"),
                15 => self.ts("nsau"),
                _ => None,
            },
            5 => {
                const TLB: [&str; 16] = [
                    "", "", "", "ritlb0", "iitlb", "pitlb", "witlb", "ritlb1", "", "", "",
                    "rdtlb0", "idtlb", "pdtlb", "wdtlb", "rdtlb1",
                ];
                let r = self.r();
                let name = named(&TLB, r)?;
                if matches!(r, 4 | 12) {
                    zero(t)?;
                    self.s_only(name)
                } else {
                    self.ts(name)
                }
            }
            6 => {
                let name = match s {
                    0 => "neg",
                    1 => "abs",
                    _ => return None,
                };
                self.start(name);
                self.a(self.r());
                self.a(t);
                Some(())
            }
            op2 => {
                let name = named(&NAMES, op2)?;
                self.aaa(name)
            }
        }
    }

    /// Returns, calls and jumps to a register, synchronization and exceptions.
    fn system(&mut self) -> Known {
        let (t, s) = (self.t(), self.s());
        match (self.r(), t) {
            (0, 0) => zero(s).and_then(|()| self.alone("ill")),
            (0, 8) => self.alone("ret"),
            (0, 9) => {
                self.needs(Feature::Windowed)?;
                self.alone("retw")
            }
            (0, 10) => self.s_only("jx"),
            (0, 12) => self.s_only("callx0"),
            (0, 13..) => {
                const NAMES: [&str; 3] = ["callx4", "callx8", "callx12"];
                self.needs(Feature::Windowed)?;
                self.s_only(name(&NAMES, t - 13))
            }
            (1, _) => {
                self.needs(Feature::Windowed)?;
                self.ts("movsp")
            }
            (2, _) => {
                const NAMES: [&str; 16] = [
                    "isync", "rsync", "esync", "dsync", "", "", "", "", "excw", "", "", "", "memw",
                    "extw", "", "nop",
                ];
                zero(s)?;
                let name = named(&NAMES, t)?;
                self.alone(name)
            }
            (3, 0) => {
                let name = match s {
                    0 => "rfe",
                    2 => "rfde",
                    4 | 5 => {
                        self.needs(Feature::Windowed)?;
                        if s == 4 { "rfwo" } else { "rfwu" }
                    }
                    _ => return None,
                };
                self.alone(name)
            }
            (3, 1) => self.level("rfi"),
            (4, _) => {
                self.start("break");
                self.field(s);
                self.field(t);
                Some(())
            }
            (5, 0) if s < 2 => self.alone(if s == 0 { "syscall" } else { "simcall" }),
            (6, _) => {
                self.start("rsil");
                self.a(t);
                self.field(s);
                Some(())
            }
            (7, 0) => self.level("waiti"),
            (7, 14) => {
                self.needs(Feature::Lx6)?;
                self.s_only("lddr32.p")
            }
            (7, 15) => {
                self.needs(Feature::Lx6)?;
                self.s_only("sddr32.p")
            }
            (r @ 8..=11, _) => {
                const NAMES: [&str; 4] = ["any4", "all4", "any8", "all8"];
                self.needs(Feature::Boolean)?;
                self.start(name(&NAMES, r - 8));
                self.b(t);
                self.booleans(s, if r < 10 { 4 } else { 8 });
                Some(())
            }
            _ => None,
        }
    }

    /// An instruction with an interrupt level in `s`.
    fn level(&mut self, name: &str) -> Known {
        self.start(name);
        self.field(self.s());
        Some(())
    }

    /// The group of `count` Boolean registers that has the register `s`, as one
    /// operand. The first one is a multiple of `count`.
    fn booleans(&mut self, s: u32, count: u32) {
        let first = s & !(count - 1);
        self.out.separate();
        self.out.part(Role::Register, |out| {
            for number in 0..count {
                if number > 0 {
                    out.push(":");
                }
                out.push(name(&B, first + number));
            }
        });
    }

    /// `op1` 1: shifts, `XSR` and the products of 16 bits.
    fn shifts(&mut self) -> Known {
        let (t, s) = (self.t(), self.s());
        match self.op2() {
            op2 @ (0 | 1) => {
                self.start("slli");
                self.a(self.r());
                self.a(s);
                self.field(32 - ((op2 & 1) << 4 | t));
            }
            op2 @ (2 | 3) => {
                self.start("srai");
                self.a(self.r());
                self.a(t);
                self.field((op2 & 1) << 4 | s);
            }
            4 => {
                self.start("srli");
                self.a(self.r());
                self.a(t);
                self.field(s);
            }
            6 => return self.special(registers::Access::Exchange),
            8 => return self.aaa("src"),
            op2 @ (9 | 11) => {
                zero(s)?;
                self.start(if op2 == 9 { "srl" } else { "sra" });
                self.a(self.r());
                self.a(t);
            }
            10 => {
                zero(t)?;
                self.start("sll");
                self.a(self.r());
                self.a(s);
            }
            12 => return self.aaa("mul16u"),
            13 => return self.aaa("mul16s"),
            15 if self.r() == 14 => match t {
                0 => return self.level("rfdo"),
                1 => return self.alone("rfdd"),
                _ => return None,
            },
            _ => return None,
        }
        Some(())
    }

    /// `op1` 2: Boolean registers, products of 32 bits and quotients.
    fn multiply_divide(&mut self) -> Known {
        let (name, feature) = match self.op2() {
            op2 @ 0..=4 => {
                const NAMES: [&str; 5] = ["andb", "andbc", "orb", "orbc", "xorb"];
                self.needs(Feature::Boolean)?;
                self.start(name(&NAMES, op2));
                self.b(self.r());
                self.b(self.s());
                self.b(self.t());
                return Some(());
            }
            6 => ("saltu", Feature::Lx7),
            7 => ("salt", Feature::Lx7),
            8 => return self.aaa("mull"),
            10 => ("muluh", Feature::MultiplyHigh),
            11 => ("mulsh", Feature::MultiplyHigh),
            12 => ("quou", Feature::Divide),
            13 => ("quos", Feature::Divide),
            14 => ("remu", Feature::Divide),
            15 => ("rems", Feature::Divide),
            _ => return None,
        };
        self.needs(feature)?;
        self.aaa(name)
    }

    /// `op1` 3: special and user registers, conditional moves and the
    /// Miscellaneous Operations Option.
    fn special_and_moves(&mut self) -> Known {
        const EXTREMES: [&str; 4] = ["min", "max", "minu", "maxu"];
        const MOVES: [&str; 4] = ["moveqz", "movnez", "movltz", "movgez"];
        let (t, s) = (self.t(), self.s());
        match self.op2() {
            0 => self.special(registers::Access::Read),
            1 => self.special(registers::Access::Write),
            op2 @ (2 | 3) => {
                self.needs(Feature::Miscellaneous)?;
                self.start(if op2 == 2 { "sext" } else { "clamps" });
                self.a(self.r());
                self.a(s);
                self.field(t + 7);
                Some(())
            }
            op2 @ 4..=7 => {
                self.needs(Feature::Miscellaneous)?;
                self.aaa(name(&EXTREMES, op2 - 4))
            }
            op2 @ 8..=11 => self.aaa(name(&MOVES, op2 - 8)),
            op2 @ (12 | 13) => {
                self.needs(Feature::Boolean)?;
                self.start(if op2 == 12 { "movf" } else { "movt" });
                self.a(self.r());
                self.a(s);
                self.b(t);
                Some(())
            }
            14 => self.user("rur.", s << 4 | t, self.r()),
            _ => self.user("wur.", self.bits(8, 8), t),
        }
    }

    /// `RSR`, `WSR` or `XSR`, with the special register in the name.
    fn special(&mut self, access: registers::Access) -> Known {
        let (register, feature) = registers::special(self.bits(8, 8), access)?;
        if let Some(feature) = feature {
            self.needs(feature)?;
        }
        self.out
            .start_with(self.length, &[access.instruction(), register]);
        self.a(self.t());
        Some(())
    }

    /// `RUR` or `WUR`, with the user register in the name.
    fn user(&mut self, instruction: &str, number: u32, register: u32) -> Known {
        // The ESP32-S2 and the ESP32-S3 give another register the number 0.
        let gpio = number == 0 && Feature::Esp32S2.is_in(self.profile);
        let (user, feature) = if gpio {
            ("gpio_out", Feature::Esp32S2)
        } else {
            registers::user(number)?
        };
        self.needs(feature)?;
        self.out.start_with(self.length, &[instruction, user]);
        self.a(register);
        Some(())
    }

    /// `op1` 6 of the ESP32-S2: the pins of a GPIO bundle.
    fn gpio(&mut self) -> Known {
        zero(self.op2())?;
        // The ESP32-S3 has another instruction here.
        if !Feature::Esp32S2.is_in(self.profile) {
            return None;
        }
        let (r, s, t) = (self.r(), self.s(), self.t());
        match (r, s) {
            (0 | 1, _) => {
                self.start(if r == 0 {
                    "clr_bit_gpio_out"
                } else {
                    "set_bit_gpio_out"
                });
                self.field(s << 4 | t);
            }
            (2, _) => {
                self.start("wr_mask_gpio_out");
                self.a(s);
                self.a(t);
            }
            (3, 0) => {
                self.start("get_gpio_in");
                self.a(t);
            }
            _ => return None,
        }
        Some(())
    }

    /// The vector instructions of the ESP32-S3.
    fn vector(&mut self) -> Known {
        let found = vector::find(self.word, self.length)?;
        self.needs(Feature::Esp32S3)?;
        self.start(found.name);
        for operand in found.operands {
            match *operand {
                vector::Operand::Q(bits) => {
                    let number = vector::collect(self.word, &bits);
                    self.out.register(name(&vector::Q, number));
                }
                vector::Operand::A(low) => self.a(self.bits(low.into(), 4)),
                vector::Operand::F(bits) => self.f(vector::collect(self.word, &bits)),
                vector::Operand::Number(bits, shift) => {
                    self.field(vector::collect(self.word, bits) << shift);
                }
                vector::Operand::Offset(bits, shift) => {
                    let value = vector::collect(self.word, bits);
                    self.number(signed(value, bits.len() as u32) << shift);
                }
            }
        }
        Some(())
    }
}
