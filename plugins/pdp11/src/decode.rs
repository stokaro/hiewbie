//! PDP-11 instructions in the syntax of MACRO-11, checked against GNU objdump
//! and SIMH, and the HALT mode instructions of the Soviet K1801VM1 and
//! K1801VM2, which no tool checks.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

/// Groups of instructions. A profile is a set of them.
mod set {
    /// The basic instructions, with the RTT, SXT, XOR, SOB and MARK of the
    /// later processors.
    pub const BASIC: u16 = 1;
    /// MUL, which the K1801VM1G has without the rest of EIS.
    pub const MUL: u16 = 2;
    /// DIV, ASH and ASHC.
    pub const EIS: u16 = 4;
    pub const FIS: u16 = 8;
    pub const FP11: u16 = 16;
    /// MTPS and MFPS.
    pub const PSW: u16 = 32;
    /// The system instructions that only some DEC processors have.
    pub const SYSTEM: u16 = 64;
    /// START and STEP in the HALT mode of the K1801.
    pub const HALT: u16 = 128;
    /// The other HALT mode instructions of the K1801VM2.
    pub const VM2: u16 = 256;
}

/// The groups of each profile, in the order of the `cpu=` lines. The first is
/// the one without a selected profile: every DEC instruction.
const PROFILES: [u16; 8] = {
    use set::*;
    let eis = BASIC | MUL | EIS;
    let vm1 = BASIC | PSW | HALT;
    [
        eis | FIS | FP11 | PSW | SYSTEM,
        BASIC,
        eis,
        eis | FIS,
        eis | FP11,
        vm1,
        vm1 | MUL,
        eis | FIS | PSW | HALT | VM2,
    ]
};

const REGISTERS: [&str; 8] = ["R0", "R1", "R2", "R3", "R4", "R5", "SP", "PC"];
const ACCUMULATORS: [&str; 6] = ["AC0", "AC1", "AC2", "AC3", "AC4", "AC5"];
/// The clear instructions by the condition codes they clear, from C in bit 0.
const CLEAR: [&str; 16] = [
    "NOP",
    "CLC",
    "CLV",
    "CLC!CLV",
    "CLZ",
    "CLC!CLZ",
    "CLV!CLZ",
    "CLC!CLV!CLZ",
    "CLN",
    "CLC!CLN",
    "CLV!CLN",
    "CLC!CLV!CLN",
    "CLZ!CLN",
    "CLC!CLZ!CLN",
    "CLV!CLZ!CLN",
    "CCC",
];
/// The set instructions, the same way. The first has no name of its own.
const SET: [&str; 16] = [
    ".WORD",
    "SEC",
    "SEV",
    "SEC!SEV",
    "SEZ",
    "SEC!SEZ",
    "SEV!SEZ",
    "SEC!SEV!SEZ",
    "SEN",
    "SEC!SEN",
    "SEV!SEN",
    "SEC!SEV!SEN",
    "SEZ!SEN",
    "SEC!SEZ!SEN",
    "SEV!SEZ!SEN",
    "SCC",
];

/// How the numbers of a row are written.
#[derive(Clone, Copy)]
enum Radix {
    /// As MACRO-11 reads them.
    Octal,
    /// With `0x`, which MACRO-11 does not know.
    Hex,
}

/// What an instruction does with the operand at an address.
#[derive(Clone, Copy)]
enum Access {
    Read,
    Write,
    Jump,
    Call,
}

#[derive(Clone, Copy)]
enum Operand {
    Register(u16),
    /// The accumulator of an FP11 instruction.
    Accumulator(u16),
    /// The mode and register of an integer operand.
    General(u16, Access),
    /// The mode and register of a floating operand. Mode 0 is an accumulator,
    /// and an immediate operand is one word.
    Floating(u16, Access),
    /// The number of EMT, TRAP, MARK, SPL or `.WORD`, with its hexadecimal
    /// digits.
    Number(u16, u32),
    /// The target of a branch or SOB.
    Target(Kind, u16),
}

impl Operand {
    /// Whether the operand has a word of its own behind the opcode: an index,
    /// or an immediate or absolute operand through PC.
    fn has_word(self) -> bool {
        let (Self::General(field, _) | Self::Floating(field, _)) = self else {
            return false;
        };
        let (mode, register) = (field >> 3, field & 7);
        mode >= 6 || (register == 7 && (mode == 2 || mode == 3))
    }
}

struct Row {
    name: &'static str,
    set: u16,
    operands: [Option<Operand>; 2],
}

impl Row {
    fn new(set: u16, name: &'static str) -> Self {
        Self {
            name,
            set,
            operands: [None; 2],
        }
    }

    fn with(mut self, operand: Operand) -> Self {
        if let Some(free) = self.operands.iter_mut().find(|place| place.is_none()) {
            *free = Some(operand);
        }
        self
    }

    /// The reason why the operands make the instruction illegal.
    fn illegal(&self) -> Option<&'static str> {
        self.operands.iter().flatten().find_map(|operand| {
            match *operand {
                // A jump and these two need the address of their operand.
                Operand::General(field, access) if field >> 3 == 0 => {
                    let addressed = matches!(access, Access::Jump | Access::Call)
                        || matches!(self.name, "TSTSET" | "WRTLCK");
                    addressed.then_some("is illegal with a register")
                }
                Operand::Floating(field, _) if field >> 3 == 0 && field & 7 > 5 => {
                    Some("has no accumulator 6 or 7")
                }
                _ => None,
            }
        })
    }
}

/// A word that is no instruction.
enum Refusal {
    /// The processors leave it undefined, or it repeats another instruction.
    Undefined(&'static str),
    /// An instruction that the plugin does not decode.
    Unknown(&'static str),
}

/// The decoder `pdp`.
pub fn octal(code: &Code<'_>, out: &mut Instruction) {
    decode(code, Radix::Octal, out);
}

/// The decoder `pdphex`.
pub fn hex(code: &Code<'_>, out: &mut Instruction) {
    decode(code, Radix::Hex, out);
}

fn decode(code: &Code<'_>, radix: Radix, out: &mut Instruction) {
    // PDP-11 words are little-endian in every file.
    let code = &Code {
        big_endian: false,
        ..*code
    };
    let Some(word) = code.half(0) else {
        return out.truncated(code.bytes.len());
    };
    let profile = code.profile.and_then(|index| PROFILES.get(index));
    let profile = profile.copied().unwrap_or(PROFILES[0]);
    let row = match classify(word, code.address as u16, profile) {
        Ok(row) => row,
        Err(Refusal::Undefined(reason)) => {
            out.undefined(2);
            return out.reason(reason);
        }
        Err(Refusal::Unknown(reason)) => {
            out.unknown(2);
            return out.reason(reason);
        }
    };
    let words = row.operands.iter().flatten().filter(|one| one.has_word());
    let length = 2 + 2 * words.count();
    if code.bytes.len() < length {
        return out.truncated(code.bytes.len());
    }
    // An instruction of another processor keeps its length, so that the rows
    // behind it stay in step with code that traps and emulates it.
    if row.set & profile == 0 {
        out.undefined(length);
        out.push(row.name);
        return out.reason(" is not in this profile");
    }
    if let Some(reason) = row.illegal() {
        out.undefined(length);
        out.push(row.name);
        out.push(" ");
        return out.reason(reason);
    }
    out.start(length, row.name);
    let mut writer = Writer {
        code,
        radix,
        at: 2,
        out,
    };
    for operand in row.operands.into_iter().flatten() {
        writer.operand(operand);
    }
    if word == 0o260 {
        out.push(" ; no-op");
    }
}

/// The instruction of a first word at `address`. `profile` only chooses the
/// reason for words without an instruction of their own.
fn classify(word: u16, address: u16, profile: u16) -> Result<Row, Refusal> {
    use Access::{Call, Jump, Read, Write};
    use Operand::{General, Number, Register, Target};
    use set::{BASIC, EIS, FIS, MUL, PSW, SYSTEM};

    let row = Row::new;
    let source = word >> 6 & 0o77;
    let destination = word & 0o77;
    let register = word >> 6 & 7;
    let low = word & 7;

    // Two operands: the operation in bits 15 to 12.
    let double = |name, access| {
        Ok(row(BASIC, name)
            .with(General(source, Read))
            .with(General(destination, access)))
    };
    match word >> 12 {
        0o01 => return double("MOV", Write),
        0o02 => return double("CMP", Read),
        0o03 => return double("BIT", Read),
        0o04 => return double("BIC", Write),
        0o05 => return double("BIS", Write),
        0o06 => return double("ADD", Write),
        0o11 => return double("MOVB", Write),
        0o12 => return double("CMPB", Read),
        0o13 => return double("BITB", Read),
        0o14 => return double("BICB", Write),
        0o15 => return double("BISB", Write),
        0o16 => return double("SUB", Write),
        0o17 => return float(word),
        _ => {}
    }

    // The branches: a signed distance in words in the low byte.
    let branch = match word >> 8 {
        0o001 => Some((Kind::Jump, "BR")),
        0o002 => Some((Kind::Branch, "BNE")),
        0o003 => Some((Kind::Branch, "BEQ")),
        0o004 => Some((Kind::Branch, "BGE")),
        0o005 => Some((Kind::Branch, "BLT")),
        0o006 => Some((Kind::Branch, "BGT")),
        0o007 => Some((Kind::Branch, "BLE")),
        0o200 => Some((Kind::Branch, "BPL")),
        0o201 => Some((Kind::Branch, "BMI")),
        0o202 => Some((Kind::Branch, "BHI")),
        0o203 => Some((Kind::Branch, "BLOS")),
        0o204 => Some((Kind::Branch, "BVC")),
        0o205 => Some((Kind::Branch, "BVS")),
        0o206 => Some((Kind::Branch, "BCC")),
        0o207 => Some((Kind::Branch, "BCS")),
        _ => None,
    };
    if let Some((kind, name)) = branch {
        let distance = i16::from(word as u8 as i8).wrapping_mul(2);
        let target = address.wrapping_add(2).wrapping_add_signed(distance);
        return Ok(row(BASIC, name).with(Target(kind, target)));
    }

    // One operand in the low six bits.
    let one = |set, name, access| Ok(row(set, name).with(General(destination, access)));
    match word >> 6 {
        0o0001 => return one(BASIC, "JMP", Jump),
        0o0003 => return one(BASIC, "SWAB", Write),
        0o0050 => return one(BASIC, "CLR", Write),
        0o0051 => return one(BASIC, "COM", Write),
        0o0052 => return one(BASIC, "INC", Write),
        0o0053 => return one(BASIC, "DEC", Write),
        0o0054 => return one(BASIC, "NEG", Write),
        0o0055 => return one(BASIC, "ADC", Write),
        0o0056 => return one(BASIC, "SBC", Write),
        0o0057 => return one(BASIC, "TST", Read),
        0o0060 => return one(BASIC, "ROR", Write),
        0o0061 => return one(BASIC, "ROL", Write),
        0o0062 => return one(BASIC, "ASR", Write),
        0o0063 => return one(BASIC, "ASL", Write),
        0o0064 => return Ok(row(BASIC, "MARK").with(Number(destination, 2))),
        0o0065 => return one(SYSTEM, "MFPI", Read),
        0o0066 => return one(SYSTEM, "MTPI", Write),
        0o0067 => return one(BASIC, "SXT", Write),
        0o0070 => return one(SYSTEM, "CSM", Read),
        0o0072 => return one(SYSTEM, "TSTSET", Write),
        0o0073 => return one(SYSTEM, "WRTLCK", Write),
        0o1050 => return one(BASIC, "CLRB", Write),
        0o1051 => return one(BASIC, "COMB", Write),
        0o1052 => return one(BASIC, "INCB", Write),
        0o1053 => return one(BASIC, "DECB", Write),
        0o1054 => return one(BASIC, "NEGB", Write),
        0o1055 => return one(BASIC, "ADCB", Write),
        0o1056 => return one(BASIC, "SBCB", Write),
        0o1057 => return one(BASIC, "TSTB", Read),
        0o1060 => return one(BASIC, "RORB", Write),
        0o1061 => return one(BASIC, "ROLB", Write),
        0o1062 => return one(BASIC, "ASRB", Write),
        0o1063 => return one(BASIC, "ASLB", Write),
        0o1064 => return one(PSW, "MTPS", Read),
        0o1065 => return one(SYSTEM, "MFPD", Read),
        0o1066 => return one(SYSTEM, "MTPD", Write),
        0o1067 => return one(PSW, "MFPS", Write),
        _ => {}
    }

    // A register in bits 8 to 6.
    let with_source = |set, name| {
        Ok(row(set, name)
            .with(General(destination, Read))
            .with(Register(register)))
    };
    match word >> 9 {
        0o004 => {
            return Ok(row(BASIC, "JSR")
                .with(Register(register))
                .with(General(destination, Call)));
        }
        0o070 => return with_source(MUL, "MUL"),
        0o071 => return with_source(EIS, "DIV"),
        0o072 => return with_source(EIS, "ASH"),
        0o073 => return with_source(EIS, "ASHC"),
        0o074 => {
            return Ok(row(BASIC, "XOR")
                .with(Register(register))
                .with(General(destination, Write)));
        }
        0o077 => {
            let back = (word & 0o77).wrapping_mul(2);
            let target = address.wrapping_add(2).wrapping_sub(back);
            return Ok(row(BASIC, "SOB")
                .with(Register(register))
                .with(Target(Kind::Branch, target)));
        }
        _ => {}
    }

    let plain = |set, name| Ok(row(set, name));
    let halt = profile & set::HALT != 0;
    let vm2 = profile & set::VM2 != 0;
    match word {
        0o000000 => plain(BASIC, "HALT"),
        0o000001 => plain(BASIC, "WAIT"),
        0o000002 => plain(BASIC, "RTI"),
        0o000003 => plain(BASIC, "BPT"),
        0o000004 => plain(BASIC, "IOT"),
        0o000005 => plain(BASIC, "RESET"),
        0o000006 => plain(BASIC, "RTT"),
        0o000007 => plain(SYSTEM, "MFPT"),
        0o000012 => plain(set::HALT, "START"),
        0o000016 => plain(set::HALT, "STEP"),
        0o000010..=0o000013 if halt => Err(Refusal::Undefined("acts as START")),
        0o000014..=0o000017 if halt => Err(Refusal::Undefined("acts as STEP")),
        0o000020 => plain(set::VM2, "RSEL"),
        0o000021 => plain(set::VM2, "MFUS"),
        0o000022 => plain(set::VM2, "RCPC"),
        0o000024 => plain(set::VM2, "RCPS"),
        0o000031 => plain(set::VM2, "MTUS"),
        0o000032 => plain(set::VM2, "WCPC"),
        0o000034 => plain(set::VM2, "WCPS"),
        0o000023 if vm2 => Err(Refusal::Undefined("acts as RCPC")),
        0o000025..=0o000027 if vm2 => Err(Refusal::Undefined("acts as RCPS")),
        0o000030 if vm2 => Err(Refusal::Undefined("undocumented")),
        0o000033 if vm2 => Err(Refusal::Undefined("acts as WCPC")),
        0o000035..=0o000037 if vm2 => Err(Refusal::Undefined("acts as WCPS")),
        0o000200..=0o000207 => Ok(row(BASIC, "RTS").with(Register(low))),
        0o000230..=0o000237 => Ok(row(SYSTEM, "SPL").with(Number(low, 1))),
        // NOP is 000240. 000260 sets no condition code and has no name.
        0o000240..=0o000277 => {
            let codes = usize::from(word & 0o17);
            let names = if word & 0o20 == 0 { &CLEAR } else { &SET };
            let instruction = row(BASIC, names.get(codes).copied().unwrap_or_default());
            Ok(if word == 0o260 {
                instruction.with(Number(word, 4))
            } else {
                instruction
            })
        }
        0o075000..=0o075037 => {
            let names = ["FADD", "FSUB", "FMUL", "FDIV"];
            let name = names.get(usize::from(word >> 3 & 3)).copied();
            Ok(row(FIS, name.unwrap_or_default()).with(Register(low)))
        }
        0o076020..=0o076177 => Err(Refusal::Unknown("CIS")),
        0o076600 => Err(Refusal::Unknown("MED of the 11/60")),
        0o076700..=0o076777 => Err(Refusal::Unknown("XFC of the 11/60")),
        0o104000..=0o104377 => Ok(row(BASIC, "EMT").with(Number(word & 0o377, 2))),
        0o104400..=0o104777 => Ok(row(BASIC, "TRAP").with(Number(word & 0o377, 2))),
        _ => Err(Refusal::Undefined("")),
    }
}

/// The instructions of the FP11, with the names for single precision and
/// 16-bit integers. The processor selects the precision and the integer size
/// while it runs.
fn float(word: u16) -> Result<Row, Refusal> {
    use Access::{Read, Write};
    use Operand::{Accumulator, Floating, General};
    use set::FP11;

    let row = |name| Ok(Row::new(FP11, name));
    let field = word & 0o77;
    let accumulator = Accumulator(word >> 6 & 3);
    // Bits 11 to 8 select the operation, bits 7 and 6 the accumulator.
    let group = word >> 8 & 0o17;
    let load = |name| {
        Ok(Row::new(FP11, name)
            .with(Floating(field, Read))
            .with(accumulator))
    };
    let store = |name| {
        Ok(Row::new(FP11, name)
            .with(accumulator)
            .with(Floating(field, Write)))
    };
    match (group, word >> 6 & 3) {
        (0, 0) => match field {
            0o00 => row("CFCC"),
            0o01 => row("SETF"),
            0o02 => row("SETI"),
            0o11 => row("SETD"),
            0o12 => row("SETL"),
            0o03..=0o07 => Err(Refusal::Unknown("FP11 maintenance")),
            _ => Err(Refusal::Undefined("")),
        },
        (0, 1) => Ok(Row::new(FP11, "LDFPS").with(General(field, Read))),
        (0, 2) => Ok(Row::new(FP11, "STFPS").with(General(field, Write))),
        (0, _) => Ok(Row::new(FP11, "STST").with(General(field, Write))),
        (1, 0) => Ok(Row::new(FP11, "CLRF").with(Floating(field, Write))),
        (1, 1) => Ok(Row::new(FP11, "TSTF").with(Floating(field, Read))),
        (1, 2) => Ok(Row::new(FP11, "ABSF").with(Floating(field, Write))),
        (1, _) => Ok(Row::new(FP11, "NEGF").with(Floating(field, Write))),
        (2, _) => load("MULF"),
        (3, _) => load("MODF"),
        (4, _) => load("ADDF"),
        (5, _) => load("LDF"),
        (6, _) => load("SUBF"),
        (7, _) => load("CMPF"),
        (8, _) => store("STF"),
        (9, _) => load("DIVF"),
        (10, _) => Ok(Row::new(FP11, "STEXP")
            .with(accumulator)
            .with(General(field, Write))),
        (11, _) => Ok(Row::new(FP11, "STCFI")
            .with(accumulator)
            .with(General(field, Write))),
        (12, _) => store("STCFD"),
        (13, _) => Ok(Row::new(FP11, "LDEXP")
            .with(General(field, Read))
            .with(accumulator)),
        (14, _) => Ok(Row::new(FP11, "LDCIF")
            .with(General(field, Read))
            .with(accumulator)),
        _ => load("LDCDF"),
    }
}

/// Writes the operands and reads their words.
struct Writer<'a, 'b> {
    code: &'a Code<'b>,
    radix: Radix,
    /// The offset of the next word of an operand.
    at: usize,
    out: &'a mut Instruction,
}

impl Writer<'_, '_> {
    fn operand(&mut self, operand: Operand) {
        self.out.separate();
        match operand {
            Operand::Register(register) => self.register(register),
            Operand::Accumulator(number) => self.accumulator(number),
            Operand::General(field, access) => self.general(field, access, false),
            Operand::Floating(field, _) if field >> 3 == 0 => self.accumulator(field & 7),
            Operand::Floating(field, access) => self.general(field, access, true),
            Operand::Number(value, digits) => self.immediate(value, digits),
            Operand::Target(kind, address) => {
                self.address(address);
                self.out.target(kind, address.into());
            }
        }
    }

    /// An operand in one of the eight modes of a register.
    fn general(&mut self, field: u16, access: Access, floating: bool) {
        let (mode, register) = (field >> 3, field & 7);
        let through_pc = register == 7;
        match mode {
            0 => self.register(register),
            2 if through_pc => {
                let value = self.word();
                self.out.push("#");
                // MACRO-11 reads a bare immediate of a floating operand as a
                // decimal fraction. ^O keeps the word.
                if floating && matches!(self.radix, Radix::Octal) {
                    self.out.push("^O");
                }
                self.immediate(value, 4);
            }
            3 if through_pc => {
                let address = self.word();
                self.out.push("@#");
                self.data_or_code(address, access);
            }
            1..=5 => {
                let deferred = mode == 3 || mode == 5;
                if deferred {
                    self.out.push("@");
                }
                self.out.push(if mode >= 4 { "-(" } else { "(" });
                self.register(register);
                self.out
                    .push(if mode == 2 || mode == 3 { ")+" } else { ")" });
            }
            _ => {
                if mode == 7 {
                    self.out.push("@");
                }
                let value = self.word();
                if through_pc {
                    // Relative to the PC behind the word of the operand.
                    let address = (self.code.address as u16)
                        .wrapping_add(self.at as u16)
                        .wrapping_add(value);
                    if mode == 6 {
                        self.data_or_code(address, access);
                    } else {
                        // The address of a word with the address.
                        self.address(address);
                        let kind = match access {
                            Access::Jump | Access::Call => Kind::Vector,
                            Access::Read | Access::Write => Kind::Read,
                        };
                        self.out.target(kind, address.into());
                    }
                } else {
                    let negative = value & 0x8000 != 0;
                    if negative {
                        self.out.push("-");
                    }
                    let magnitude = if negative {
                        value.wrapping_neg()
                    } else {
                        value
                    };
                    self.immediate(magnitude, 4);
                    self.out.push("(");
                    self.register(register);
                    self.out.push(")");
                }
            }
        }
    }

    /// The next word of an operand. The caller has checked the length.
    fn word(&mut self) -> u16 {
        let word = self.code.half(self.at).unwrap_or_default();
        self.at += 2;
        word
    }

    /// An address that the instruction uses as it stands, with its target.
    fn data_or_code(&mut self, address: u16, access: Access) {
        self.address(address);
        let kind = match access {
            Access::Read => Kind::Read,
            Access::Write => Kind::Write,
            Access::Jump => Kind::Jump,
            Access::Call => Kind::Call,
        };
        self.out.target(kind, address.into());
    }

    fn register(&mut self, register: u16) {
        let name = REGISTERS.get(usize::from(register)).copied();
        let name = name.unwrap_or_default();
        self.out.part(Role::Register, |out| out.push(name));
    }

    fn accumulator(&mut self, number: u16) {
        let name = ACCUMULATORS.get(usize::from(number)).copied();
        let name = name.unwrap_or_default();
        self.out.part(Role::Register, |out| out.push(name));
    }

    /// A value, with at least `hex_digits` digits in hexadecimal.
    fn immediate(&mut self, value: u16, hex_digits: u32) {
        let radix = self.radix;
        self.out.part(Role::Immediate, |out| match radix {
            Radix::Octal => octal_digits(value, 1, out),
            Radix::Hex => hex_digits_of(value, hex_digits, out),
        });
    }

    /// An address with all its digits, as the listings of DEC have it.
    fn address(&mut self, address: u16) {
        let radix = self.radix;
        self.out.part(Role::Address, |out| match radix {
            Radix::Octal => octal_digits(address, 6, out),
            Radix::Hex => hex_digits_of(address, 4, out),
        });
    }
}

fn octal_digits(value: u16, least: u32, out: &mut Instruction) {
    const DIGITS: &str = "01234567";
    let digits = (18 - value.leading_zeros()) / 3;
    for place in (0..digits.max(least)).rev() {
        let digit = usize::from(value.checked_shr(3 * place).unwrap_or(0) & 7);
        out.push(DIGITS.get(digit..=digit).unwrap_or_default());
    }
}

fn hex_digits_of(value: u16, least: u32, out: &mut Instruction) {
    const DIGITS: &str = "0123456789ABCDEF";
    out.push("0x");
    let digits = (19 - value.leading_zeros()) / 4;
    for place in (0..digits.max(least)).rev() {
        let digit = usize::from(value.checked_shr(4 * place).unwrap_or(0) & 15);
        out.push(DIGITS.get(digit..=digit).unwrap_or_default());
    }
}
