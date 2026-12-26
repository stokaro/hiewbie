//! The instruction sets of the PIC microcontrollers, with the names of the
//! Microchip data sheets. The known answers are those of `gpdasm` of gputils.
//!
//! Program memory has words, and a word is two bytes of a dump with the low
//! byte first. The host counts in bytes, so this decoder divides each address
//! by two and names every address of the program memory in words. The host
//! shows addresses in words too, as the `unit=` lines of the manifest say.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

/// The profiles of the `pic16` decoder, in the order of the `cpu=` lines.
const MIDRANGE: usize = 0;
const BASELINE: usize = 1;
const ENHANCED: usize = 2;
/// The profile of the `pic18` decoder with the extended instruction set.
const EXTENDED: usize = 1;

/// Words of program memory that the address bits of the manifest cover.
const PIC16_WORDS: u32 = 1 << 15;
const PIC18_WORDS: u32 = 1 << 20;

/// PIC10, PIC12 and PIC16: 12-bit and 14-bit words.
pub fn pic16(code: &Code<'_>, out: &mut Instruction) {
    let Some((word, address)) = fetch(code, out, PIC16_WORDS) else {
        return;
    };
    match code.profile.unwrap_or(MIDRANGE) {
        BASELINE => baseline(word, address, out),
        profile => midrange(word, address, profile == ENHANCED, out),
    }
}

/// The word of an instruction and its word address in the program memory of
/// `words` words.
fn fetch(code: &Code<'_>, out: &mut Instruction, words: u32) -> Option<(u16, u32)> {
    if !code.address.is_multiple_of(2) {
        // A dump starts at a word, so this is a position inside one.
        out.unknown(1);
        out.reason("inside a word");
        return None;
    }
    let Some(word) = word_at(code, 0) else {
        out.truncated(code.bytes.len());
        return None;
    };
    Some((word, (code.address / 2 % u64::from(words)) as u32))
}

/// The word at `offset` bytes. Program memory has the low byte first.
fn word_at(code: &Code<'_>, offset: usize) -> Option<u16> {
    let bytes = code.bytes.get(offset..)?.first_chunk()?;
    Some(u16::from_le_bytes(*bytes))
}

/// The 33 instructions of the baseline parts, such as the PIC10F200 and the
/// PIC16F57, and the three that the PIC16F527 adds. Registers have 5 bits.
fn baseline(word: u16, address: u32, out: &mut Instruction) {
    if word > 0xfff {
        out.unknown(2);
        return out.reason("not a 12-bit word");
    }
    let file = word & 0x1f;
    let literal = word & 0xff;
    let to_file = word & 0x20 != 0;
    let skip = next(address, 2, PIC16_WORDS);
    // CALL and GOTO stay in the page of 512 words that STATUS selects.
    let page = address & !0x1ff;
    match word >> 8 {
        0 => match word {
            0x000 => out.start(2, "NOP"),
            0x002 => out.start(2, "OPTION"),
            0x003 => out.start(2, "SLEEP"),
            0x004 => out.start(2, "CLRWDT"),
            // The PIC16F59 has the ports D and E at 08h and 09h.
            0x005..=0x009 => {
                out.start(2, "TRIS");
                number_operand(out, Role::Register, word);
            }
            // The PIC16F527, PIC16F570 and PIC12F529 add these.
            0x010..=0x017 => literal_only(out, "MOVLB", word & 7),
            0x01e => out.start(2, "RETURN"),
            0x01f => out.start(2, "RETFIE"),
            0x020..=0x03f => file_only(out, "MOVWF", file),
            0x040 => out.start(2, "CLRW"),
            0x060..=0x07f => file_only(out, "CLRF", file),
            0x080..=0x0bf => file_to(out, "SUBWF", file, to_file),
            0x0c0..=0x0ff => file_to(out, "DECF", file, to_file),
            _ => out.unknown(2),
        },
        1..=3 => {
            let names = [
                "IORWF", "ANDWF", "XORWF", "ADDWF", "MOVF", "COMF", "INCF", "DECFSZ", "RRF", "RLF",
                "SWAPF", "INCFSZ",
            ];
            let index = usize::from((word >> 6) - 4);
            let Some(&name) = names.get(index) else {
                return out.unknown(2);
            };
            file_to(out, name, file, to_file);
            if matches!(name, "DECFSZ" | "INCFSZ") {
                skips(out, skip);
            }
        }
        4..=7 => {
            let names = ["BCF", "BSF", "BTFSC", "BTFSS"];
            let Some(&name) = names.get(usize::from((word >> 8) - 4)) else {
                return out.unknown(2);
            };
            file_only(out, name, file);
            number_operand(out, Role::Immediate, (word >> 5) & 7);
            if word >= 0x600 {
                skips(out, skip);
            }
        }
        8 => literal_only(out, "RETLW", literal),
        9 => jump(
            out,
            "CALL",
            Kind::Call,
            page | u32::from(literal),
            ";STATUS",
        ),
        10 | 11 => {
            let target = page | u32::from(word & 0x1ff);
            jump(out, "GOTO", Kind::Jump, target, ";STATUS");
        }
        12 => literal_only(out, "MOVLW", literal),
        13 => literal_only(out, "IORLW", literal),
        14 => literal_only(out, "ANDLW", literal),
        _ => literal_only(out, "XORLW", literal),
    }
}

/// The mid-range parts, such as the PIC16F877A, and the enhanced mid-range
/// ones, such as the PIC16F1937. Registers have 7 bits.
fn midrange(word: u16, address: u32, enhanced: bool, out: &mut Instruction) {
    if word > 0x3fff {
        out.unknown(2);
        return out.reason("not a 14-bit word");
    }
    let file = word & 0x7f;
    let literal = word & 0xff;
    let to_file = word & 0x80 != 0;
    let skip = next(address, 2, PIC16_WORDS);
    match word >> 12 {
        0 => match (word >> 8) & 0xf {
            0 if to_file => file_only(out, "MOVWF", file),
            0 => control(word & 0x7f, enhanced, out),
            1 if to_file => file_only(out, "CLRF", file),
            // Parts with 64 banks have MOVLB with 6 bits here.
            1 if enhanced && file & 0x40 != 0 => literal_only(out, "MOVLB", file & 0x3f),
            // The enhanced parts leave the other words of this group open.
            1 if !enhanced || file <= 3 => out.start(2, "CLRW"),
            1 => out.unknown(2),
            operation => {
                let names = [
                    "SUBWF", "DECF", "IORWF", "ANDWF", "XORWF", "ADDWF", "MOVF", "COMF", "INCF",
                    "DECFSZ", "RRF", "RLF", "SWAPF", "INCFSZ",
                ];
                let Some(&name) = names.get(usize::from(operation - 2)) else {
                    return out.unknown(2);
                };
                file_to(out, name, file, to_file);
                if matches!(name, "DECFSZ" | "INCFSZ") {
                    skips(out, skip);
                }
            }
        },
        1 => {
            let names = ["BCF", "BSF", "BTFSC", "BTFSS"];
            let Some(&name) = names.get(usize::from((word >> 10) & 3)) else {
                return out.unknown(2);
            };
            file_only(out, name, file);
            number_operand(out, Role::Immediate, (word >> 7) & 7);
            if word & 0x800 != 0 {
                skips(out, skip);
            }
        }
        2 => {
            // CALL and GOTO stay in the page of 2048 words that PCLATH selects.
            let target = (address & !0x7ff) | u32::from(word & 0x7ff);
            let (name, kind) = if word & 0x800 == 0 {
                ("CALL", Kind::Call)
            } else {
                ("GOTO", Kind::Jump)
            };
            jump(out, name, kind, target, ";PCLATH");
        }
        _ if enhanced => enhanced_literal(word, address, out),
        _ => match (word >> 8) & 0xf {
            0..=3 => literal_only(out, "MOVLW", literal),
            4..=7 => literal_only(out, "RETLW", literal),
            8 => literal_only(out, "IORLW", literal),
            9 => literal_only(out, "ANDLW", literal),
            10 => literal_only(out, "XORLW", literal),
            12 | 13 => literal_only(out, "SUBLW", literal),
            14 | 15 => literal_only(out, "ADDLW", literal),
            _ => out.unknown(2),
        },
    }
}

/// The words `00 0000 0xxx xxxx`.
fn control(low: u16, enhanced: bool, out: &mut Instruction) {
    match low {
        0x00 => out.start(2, "NOP"),
        // The mid-range parts ignore the bits of the bank in NOP.
        0x20 | 0x40 | 0x60 if !enhanced => out.start(2, "NOP"),
        0x01 if enhanced => out.start(2, "RESET"),
        0x08 => out.start(2, "RETURN"),
        0x09 => out.start(2, "RETFIE"),
        0x0a if enhanced => out.start(2, "CALLW"),
        0x0b if enhanced => out.start(2, "BRW"),
        0x10..=0x1f if enhanced => {
            let name = if low < 0x18 { "MOVIW" } else { "MOVWI" };
            out.start(2, name);
            let pointer = if low & 4 == 0 { "FSR0" } else { "FSR1" };
            let (before, after) = match low & 3 {
                0 => ("++", ""),
                1 => ("--", ""),
                2 => ("", "++"),
                _ => ("", "--"),
            };
            out.separate();
            out.push(before);
            out.part(Role::Register, |text| text.push(pointer));
            out.push(after);
        }
        0x20..=0x3f if enhanced => literal_only(out, "MOVLB", low & 0x1f),
        0x62 => out.start(2, "OPTION"),
        0x63 => out.start(2, "SLEEP"),
        0x64 => out.start(2, "CLRWDT"),
        0x65..=0x67 => {
            out.start(2, "TRIS");
            number_operand(out, Role::Register, low & 7);
        }
        _ => out.unknown(2),
    }
}

/// The words `11 xxxx xxxx xxxx` of the enhanced mid-range parts.
fn enhanced_literal(word: u16, address: u32, out: &mut Instruction) {
    let file = word & 0x7f;
    let literal = word & 0xff;
    let to_file = word & 0x80 != 0;
    match (word >> 8) & 0xf {
        0 => literal_only(out, "MOVLW", literal),
        1 if to_file => literal_only(out, "MOVLP", file),
        1 => {
            out.start(2, "ADDFSR");
            out.register(if word & 0x40 == 0 { "FSR0" } else { "FSR1" });
            out.separate();
            out.part(Role::Immediate, |text| push_signed(text, signed(word, 6)));
        }
        2 | 3 => {
            let offset = signed(word, 9);
            let target = relative(address, offset, PIC16_WORDS);
            jump(out, "BRA", Kind::Jump, target, "");
        }
        4 => literal_only(out, "RETLW", literal),
        5 => file_to(out, "LSLF", file, to_file),
        6 => file_to(out, "LSRF", file, to_file),
        7 => file_to(out, "ASRF", file, to_file),
        8 => literal_only(out, "IORLW", literal),
        9 => literal_only(out, "ANDLW", literal),
        10 => literal_only(out, "XORLW", literal),
        11 => file_to(out, "SUBWFB", file, to_file),
        12 => literal_only(out, "SUBLW", literal),
        13 => file_to(out, "ADDWFC", file, to_file),
        14 => literal_only(out, "ADDLW", literal),
        _ => {
            out.start(2, if to_file { "MOVWI" } else { "MOVIW" });
            out.separate();
            out.part(Role::Immediate, |text| push_signed(text, signed(word, 6)));
            out.push("[");
            let pointer = if word & 0x40 == 0 { "FSR0" } else { "FSR1" };
            out.part(Role::Register, |text| text.push(pointer));
            out.push("]");
        }
    }
}

/// PIC18: 16-bit words, and two words for MOVFF, LFSR, CALL and GOTO.
pub fn pic18(code: &Code<'_>, out: &mut Instruction) {
    let Some((word, address)) = fetch(code, out, PIC18_WORDS) else {
        return;
    };
    let extended = code.profile == Some(EXTENDED);
    if two_words(word, extended) {
        return pair(code, word, extended, out);
    }
    let low = word & 0xff;
    let registers = Registers {
        file: low,
        banked: word & 0x100 != 0,
        extended,
    };
    let to_file = word & 0x200 != 0;
    let skip = || skip_target(code, address, extended);
    match word >> 12 {
        0 => match word >> 8 {
            0 => misc(low, extended, out),
            1 if low < 0x10 => literal_only(out, "MOVLB", low),
            2 | 3 => registers.file_only(out, "MULWF"),
            4..=7 => registers.file_to(out, "DECF", to_file),
            8 => literal_only(out, "SUBLW", low),
            9 => literal_only(out, "IORLW", low),
            10 => literal_only(out, "XORLW", low),
            11 => literal_only(out, "ANDLW", low),
            12 => literal_only(out, "RETLW", low),
            13 => literal_only(out, "MULLW", low),
            14 => literal_only(out, "MOVLW", low),
            15 => literal_only(out, "ADDLW", low),
            _ => out.unknown(2),
        },
        1..=5 => {
            let names = [
                "IORWF", "ANDWF", "XORWF", "COMF", "ADDWFC", "ADDWF", "INCF", "DECFSZ", "RRCF",
                "RLCF", "SWAPF", "INCFSZ", "RRNCF", "RLNCF", "INFSNZ", "DCFSNZ", "MOVF", "SUBFWB",
                "SUBWFB", "SUBWF",
            ];
            let Some(&name) = names.get(usize::from((word >> 10) - 4)) else {
                return out.unknown(2);
            };
            registers.file_to(out, name, to_file);
            if matches!(name, "DECFSZ" | "INCFSZ" | "INFSNZ" | "DCFSNZ") {
                skips(out, skip());
            }
        }
        6 => {
            let names = [
                "CPFSLT", "CPFSEQ", "CPFSGT", "TSTFSZ", "SETF", "CLRF", "NEGF", "MOVWF",
            ];
            let Some(&name) = names.get(usize::from((word >> 9) & 7)) else {
                return out.unknown(2);
            };
            registers.file_only(out, name);
            if word & 0x800 == 0 {
                skips(out, skip());
            }
        }
        7..=11 => {
            let names = ["BTG", "BSF", "BCF", "BTFSS", "BTFSC"];
            let Some(&name) = names.get(usize::from((word >> 12) - 7)) else {
                return out.unknown(2);
            };
            registers.bit(out, name, (word >> 9) & 7);
            if word >= 0xa000 {
                skips(out, skip());
            }
        }
        13 => {
            let target = relative(address, signed(word, 11), PIC18_WORDS);
            let (name, kind) = if word & 0x800 == 0 {
                ("BRA", Kind::Jump)
            } else {
                ("RCALL", Kind::Call)
            };
            jump(out, name, kind, target, "");
        }
        14 => match (word >> 8) & 0xf {
            condition @ 0..=7 => {
                let names = ["BZ", "BNZ", "BC", "BNC", "BOV", "BNOV", "BN", "BNN"];
                let Some(&name) = names.get(usize::from(condition)) else {
                    return out.unknown(2);
                };
                let target = relative(address, signed(word, 8), PIC18_WORDS);
                jump(out, name, Kind::Branch, target, "");
            }
            8 if extended => pointer_step(out, "ADDFSR", "ADDULNK", low),
            9 if extended => pointer_step(out, "SUBFSR", "SUBULNK", low),
            10 if extended => literal_only(out, "PUSHL", low),
            _ => out.unknown(2),
        },
        // The second word of an instruction executes as NOP on its own.
        15 => out.start(2, "NOP"),
        _ => out.unknown(2),
    }
}

/// The words `0000 0000 xxxx xxxx`.
fn misc(low: u16, extended: bool, out: &mut Instruction) {
    let name = match low {
        0x00 => "NOP",
        0x03 => "SLEEP",
        0x04 => "CLRWDT",
        0x05 => "PUSH",
        0x06 => "POP",
        0x07 => "DAW",
        0x08 => "TBLRD*",
        0x09 => "TBLRD*+",
        0x0a => "TBLRD*-",
        0x0b => "TBLRD+*",
        0x0c => "TBLWT*",
        0x0d => "TBLWT*+",
        0x0e => "TBLWT*-",
        0x0f => "TBLWT+*",
        0x10 | 0x11 => "RETFIE",
        0x12 | 0x13 => "RETURN",
        0x14 if extended => "CALLW",
        0xff => "RESET",
        _ => return out.unknown(2),
    };
    out.start(2, name);
    if matches!(low, 0x11 | 0x13) {
        out.word("FAST");
    }
}

/// `ADDFSR` and `SUBFSR`. With pointer 3 they are `ADDULNK` and `SUBULNK`,
/// which also return.
fn pointer_step(out: &mut Instruction, name: &str, returns: &str, low: u16) {
    let pointers = ["FSR0", "FSR1", "FSR2"];
    match pointers.get(usize::from(low >> 6)) {
        Some(pointer) => {
            out.start(2, name);
            out.register(pointer);
        }
        None => out.start(2, returns),
    }
    number_operand(out, Role::Immediate, low & 0x3f);
}

/// Whether `word` starts an instruction of two words.
fn two_words(word: u16, extended: bool) -> bool {
    match word >> 8 {
        // MOVFF
        0xc0..=0xcf => true,
        // CALL, GOTO
        0xec | 0xed | 0xef => true,
        // LFSR with FSR0, FSR1 or FSR2
        0xee => word & 0xff < 0x30,
        // MOVSF, MOVSS
        0xeb => extended,
        _ => false,
    }
}

/// Whether `second` is the second word of the instruction that starts with
/// `first`. All have `1111` in front, and LFSR four more zeros.
fn completes(first: u16, second: u16) -> bool {
    if first >> 8 == 0xee {
        second >> 8 == 0xf0
    } else {
        second >> 12 == 0xf
    }
}

/// An instruction of two words.
fn pair(code: &Code<'_>, first: u16, extended: bool, out: &mut Instruction) {
    let Some(second) = word_at(code, 2) else {
        return out.truncated(code.bytes.len());
    };
    if !completes(first, second) {
        out.unknown(2);
        return out.reason("no second word");
    }
    let low = first & 0xff;
    let rest = second & 0xfff;
    match first >> 8 {
        0xc0..=0xcf => {
            out.start(4, "MOVFF");
            number_operand(out, Role::Register, first & 0xfff);
            number_operand(out, Role::Register, rest);
        }
        0xeb if extended => {
            let source = low & 0x7f;
            let indirect = low & 0x80 != 0;
            out.start(4, if indirect { "MOVSS" } else { "MOVSF" });
            indexed(out, source);
            if indirect {
                indexed(out, rest & 0x7f);
            } else {
                number_operand(out, Role::Register, rest);
            }
        }
        0xee => {
            out.start(4, "LFSR");
            let pointers = ["FSR0", "FSR1", "FSR2"];
            out.register(
                pointers
                    .get(usize::from(low >> 4))
                    .copied()
                    .unwrap_or("FSR0"),
            );
            number_operand(out, Role::Immediate, ((low & 0xf) << 8) | (second & 0xff));
        }
        high => {
            let target = u32::from(low) | u32::from(rest) << 8;
            let (name, kind) = if high == 0xef {
                ("GOTO", Kind::Jump)
            } else {
                ("CALL", Kind::Call)
            };
            jump_of(out, 4, name, kind, target);
            if high == 0xed {
                out.word("FAST");
            }
        }
    }
}

/// Where a skip goes: behind the next instruction. A second word executes as
/// NOP, so a skip over an instruction of two words runs on behind it.
fn skip_target(code: &Code<'_>, address: u32, extended: bool) -> u32 {
    let long = word_at(code, 2)
        .zip(word_at(code, 4))
        .is_some_and(|(first, second)| two_words(first, extended) && completes(first, second));
    next(address, if long { 3 } else { 2 }, PIC18_WORDS)
}

/// The file register operand of PIC18 with its access bit.
struct Registers {
    file: u16,
    banked: bool,
    extended: bool,
}

impl Registers {
    /// In the extended set, an operand in the access bank below 60h counts
    /// from FSR2, and the data sheet writes it in brackets without the bank.
    fn is_indexed(&self) -> bool {
        self.extended && !self.banked && self.file < 0x60
    }

    fn register(&self, out: &mut Instruction) {
        if self.is_indexed() {
            indexed(out, self.file);
        } else {
            number_operand(out, Role::Register, self.file);
        }
    }

    fn bank(&self, out: &mut Instruction) {
        if !self.is_indexed() {
            out.word(if self.banked { "BANKED" } else { "ACCESS" });
        }
    }

    fn file_only(&self, out: &mut Instruction, name: &str) {
        out.start(2, name);
        self.register(out);
        self.bank(out);
    }

    fn file_to(&self, out: &mut Instruction, name: &str, to_file: bool) {
        out.start(2, name);
        self.register(out);
        out.word(if to_file { "F" } else { "W" });
        self.bank(out);
    }

    fn bit(&self, out: &mut Instruction, name: &str, bit: u16) {
        out.start(2, name);
        self.register(out);
        number_operand(out, Role::Immediate, bit);
        self.bank(out);
    }
}

/// `[offset]`, an operand that counts from FSR2.
fn indexed(out: &mut Instruction, offset: u16) {
    out.separate();
    out.push("[");
    out.part(Role::Register, |text| push_number(text, u32::from(offset)));
    out.push("]");
}

/// An instruction with one file register of a baseline or mid-range part.
fn file_only(out: &mut Instruction, name: &str, file: u16) {
    out.start(2, name);
    number_operand(out, Role::Register, file);
}

/// An instruction that puts its result into `W` or into the register.
fn file_to(out: &mut Instruction, name: &str, file: u16, to_file: bool) {
    file_only(out, name, file);
    out.word(if to_file { "F" } else { "W" });
}

fn literal_only(out: &mut Instruction, name: &str, value: u16) {
    out.start(2, name);
    number_operand(out, Role::Immediate, value);
}

fn number_operand(out: &mut Instruction, role: Role, value: u16) {
    out.separate();
    out.part(role, |text| push_number(text, u32::from(value)));
}

/// A branch or call of one word to the word address `target`.
fn jump(out: &mut Instruction, name: &str, kind: Kind, target: u32, note: &str) {
    jump_of(out, 2, name, kind, target);
    if !note.is_empty() {
        out.push(" ");
        out.push(note);
    }
}

fn jump_of(out: &mut Instruction, length: usize, name: &str, kind: Kind, target: u32) {
    out.start(length, name);
    out.separate();
    out.part(Role::Address, |text| push_number(text, target));
    out.target(kind, u64::from(target) * 2);
}

/// The target of a conditional skip. It has no operand in the text.
fn skips(out: &mut Instruction, target: u32) {
    out.target(Kind::Branch, u64::from(target) * 2);
}

/// The word address `steps` words behind `address`, as the program counter
/// counts.
fn next(address: u32, steps: u32, words: u32) -> u32 {
    address.wrapping_add(steps) % words
}

/// The target of a relative branch with `offset` words.
fn relative(address: u32, offset: i32, words: u32) -> u32 {
    next(address, 1, words).wrapping_add_signed(offset) % words
}

/// The low `bits` of `word` as a signed number.
fn signed(word: u16, bits: u32) -> i32 {
    let shift = 32 - bits;
    (i32::from(word) << shift) >> shift
}

fn push_signed(out: &mut Instruction, value: i32) {
    if value < 0 {
        out.push("-");
    }
    push_number(out, value.unsigned_abs());
}

/// Numbers as the data sheets write them: one digit below ten, and otherwise
/// hexadecimal with `h` and with a `0` in front of a letter.
fn push_number(out: &mut Instruction, value: u32) {
    // A zero in front, eight digits and `h`.
    let mut text = [0u8; 10];
    let mut start = 9;
    let mut rest = value;
    loop {
        start -= 1;
        let digit = (rest % 16) as u8;
        if let Some(place) = text.get_mut(start) {
            *place = if digit < 10 {
                b'0' + digit
            } else {
                b'A' + digit - 10
            };
        }
        rest /= 16;
        if rest == 0 || start == 1 {
            break;
        }
    }
    if text
        .get(start)
        .is_some_and(|digit| digit.is_ascii_uppercase())
    {
        start -= 1;
        if let Some(place) = text.get_mut(start) {
            *place = b'0';
        }
    }
    let mut end = 9;
    if value >= 10 {
        text[9] = b'h';
        end = 10;
    }
    let digits = text.get(start..end).unwrap_or_default();
    out.push(core::str::from_utf8(digits).unwrap_or_default());
}
