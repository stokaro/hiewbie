//! Instructions of the Sony SPC700, the sound processor of the SNES, in the
//! syntax of its maker: the destination comes first.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

use super::{address, immediate, number, register};

/// The first entry of the table of TCALL, which grows down.
const CALL_TABLE: u16 = 0xffde;
/// The page of the routines of PCALL.
const UPPER_PAGE: u16 = 0xff00;

/// The 256 instructions. A small letter is an operand: `d` a place in the direct
/// page, `a` an address, `b` an address with the number of a bit, `i` a byte,
/// `r` the distance of a branch and `u` a place in the upper page.
#[rustfmt::skip]
const INSTRUCTIONS: [[&str; 16]; 16] = [
    ["NOP", "TCALL 0", "SET1 d.0", "BBS d.0,r", "OR A,d", "OR A,!a", "OR A,(X)", "OR A,[d+X]",
     "OR A,i", "OR d,d", "OR1 C,b", "ASL d", "ASL !a", "PUSH PSW", "TSET1 !a", "BRK"],
    ["BPL r", "TCALL 1", "CLR1 d.0", "BBC d.0,r", "OR A,d+X", "OR A,!a+X", "OR A,!a+Y", "OR A,[d]+Y",
     "OR d,i", "OR (X),(Y)", "DECW d", "ASL d+X", "ASL A", "DEC X", "CMP X,!a", "JMP [!a+X]"],
    ["CLRP", "TCALL 2", "SET1 d.1", "BBS d.1,r", "AND A,d", "AND A,!a", "AND A,(X)", "AND A,[d+X]",
     "AND A,i", "AND d,d", "OR1 C,/b", "ROL d", "ROL !a", "PUSH A", "CBNE d,r", "BRA r"],
    ["BMI r", "TCALL 3", "CLR1 d.1", "BBC d.1,r", "AND A,d+X", "AND A,!a+X", "AND A,!a+Y", "AND A,[d]+Y",
     "AND d,i", "AND (X),(Y)", "INCW d", "ROL d+X", "ROL A", "INC X", "CMP X,d", "CALL !a"],
    ["SETP", "TCALL 4", "SET1 d.2", "BBS d.2,r", "EOR A,d", "EOR A,!a", "EOR A,(X)", "EOR A,[d+X]",
     "EOR A,i", "EOR d,d", "AND1 C,b", "LSR d", "LSR !a", "PUSH X", "TCLR1 !a", "PCALL u"],
    ["BVC r", "TCALL 5", "CLR1 d.2", "BBC d.2,r", "EOR A,d+X", "EOR A,!a+X", "EOR A,!a+Y", "EOR A,[d]+Y",
     "EOR d,i", "EOR (X),(Y)", "CMPW YA,d", "LSR d+X", "LSR A", "MOV X,A", "CMP Y,!a", "JMP !a"],
    ["CLRC", "TCALL 6", "SET1 d.3", "BBS d.3,r", "CMP A,d", "CMP A,!a", "CMP A,(X)", "CMP A,[d+X]",
     "CMP A,i", "CMP d,d", "AND1 C,/b", "ROR d", "ROR !a", "PUSH Y", "DBNZ d,r", "RET"],
    ["BVS r", "TCALL 7", "CLR1 d.3", "BBC d.3,r", "CMP A,d+X", "CMP A,!a+X", "CMP A,!a+Y", "CMP A,[d]+Y",
     "CMP d,i", "CMP (X),(Y)", "ADDW YA,d", "ROR d+X", "ROR A", "MOV A,X", "CMP Y,d", "RETI"],
    ["SETC", "TCALL 8", "SET1 d.4", "BBS d.4,r", "ADC A,d", "ADC A,!a", "ADC A,(X)", "ADC A,[d+X]",
     "ADC A,i", "ADC d,d", "EOR1 C,b", "DEC d", "DEC !a", "MOV Y,i", "POP PSW", "MOV d,i"],
    ["BCC r", "TCALL 9", "CLR1 d.4", "BBC d.4,r", "ADC A,d+X", "ADC A,!a+X", "ADC A,!a+Y", "ADC A,[d]+Y",
     "ADC d,i", "ADC (X),(Y)", "SUBW YA,d", "DEC d+X", "DEC A", "MOV X,SP", "DIV YA,X", "XCN A"],
    ["EI", "TCALL 10", "SET1 d.5", "BBS d.5,r", "SBC A,d", "SBC A,!a", "SBC A,(X)", "SBC A,[d+X]",
     "SBC A,i", "SBC d,d", "MOV1 C,b", "INC d", "INC !a", "CMP Y,i", "POP A", "MOV (X)+,A"],
    ["BCS r", "TCALL 11", "CLR1 d.5", "BBC d.5,r", "SBC A,d+X", "SBC A,!a+X", "SBC A,!a+Y", "SBC A,[d]+Y",
     "SBC d,i", "SBC (X),(Y)", "MOVW YA,d", "INC d+X", "INC A", "MOV SP,X", "DAS A", "MOV A,(X)+"],
    ["DI", "TCALL 12", "SET1 d.6", "BBS d.6,r", "MOV d,A", "MOV !a,A", "MOV (X),A", "MOV [d+X],A",
     "CMP X,i", "MOV !a,X", "MOV1 b,C", "MOV d,Y", "MOV !a,Y", "MOV X,i", "POP X", "MUL YA"],
    ["BNE r", "TCALL 13", "CLR1 d.6", "BBC d.6,r", "MOV d+X,A", "MOV !a+X,A", "MOV !a+Y,A", "MOV [d]+Y,A",
     "MOV d,X", "MOV d+Y,X", "MOVW d,YA", "MOV d+X,Y", "DEC Y", "MOV A,Y", "CBNE d+X,r", "DAA A"],
    ["CLRV", "TCALL 14", "SET1 d.7", "BBS d.7,r", "MOV A,d", "MOV A,!a", "MOV A,(X)", "MOV A,[d+X]",
     "MOV A,i", "MOV X,!a", "NOT1 b", "MOV Y,d", "MOV Y,!a", "NOTC", "POP Y", "SLEEP"],
    ["BEQ r", "TCALL 15", "CLR1 d.7", "BBC d.7,r", "MOV A,d+X", "MOV A,!a+X", "MOV A,!a+Y", "MOV A,[d]+Y",
     "MOV X,d", "MOV X,d+Y", "MOV d,d", "MOV Y,d+X", "INC Y", "MOV Y,A", "DBNZ Y,r", "STOP"],
];

/// The bytes of an operand in the instruction.
const fn size(operand: u8) -> usize {
    match operand {
        b'd' | b'i' | b'r' | b'u' => 1,
        b'a' | b'b' => 2,
        _ => 0,
    }
}

/// Decode the instruction at the start of `code`.
pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let Some(&opcode) = code.bytes.first() else {
        return out.truncated(0);
    };
    let text = INSTRUCTIONS
        .get(usize::from(opcode >> 4))
        .and_then(|row| row.get(usize::from(opcode & 15)))
        .copied()
        .unwrap_or_default();
    let (name, operands) = text.split_once(' ').unwrap_or((text, ""));
    let length = 1 + operands.bytes().map(size).sum::<usize>();
    let Some(bytes) = code.bytes.get(1..length) else {
        return out.truncated(code.bytes.len());
    };
    out.start(length, name);
    if operands.is_empty() {
        return;
    }
    out.separate();
    // Two bytes of data have the source first, although the text has it last.
    // The distance of a branch is always the last byte.
    let swapped = matches!(operands, "d,d" | "d,i");
    let mut at = 0;
    let mut rest = operands;
    while let Some(first) = rest.bytes().next() {
        // A name, a number or one other character.
        let same = |test: fn(&u8) -> bool| rest.bytes().take_while(test).count();
        let length = match first {
            b'A'..=b'Z' => same(u8::is_ascii_uppercase),
            b'0'..=b'9' => same(u8::is_ascii_digit),
            _ => 1,
        };
        let Some((part, behind)) = rest.split_at_checked(length) else {
            return;
        };
        let place = if swapped { 1 - at.min(1) } else { at };
        let byte = |offset: usize| bytes.get(place + offset).copied().unwrap_or_default();
        let word = u16::from_le_bytes([byte(0), byte(1)]);
        match first {
            b'A'..=b'Z' => register(part, out),
            b'0'..=b'9' => out.part(Role::Immediate, |out| out.push(part)),
            b'd' => address(byte(0).into(), 2, out),
            b'i' => immediate(byte(0).into(), 2, out),
            b'a' => {
                address(word.into(), 4, out);
                // An index makes the address unknown, and so does a pointer.
                if !operands.contains('+') {
                    out.target(kind(name, rest.len() == operands.len() - 1), word.into());
                }
            }
            b'b' => {
                let place = word & 0x1fff;
                out.part(Role::Address, |out| {
                    number(place.into(), 4, out);
                    out.push(".");
                    out.push_decimal((word >> 13).into());
                });
                out.target(kind(name, rest.len() == operands.len()), place.into());
            }
            b'r' => {
                let to = (code.address as u16)
                    .wrapping_add(bytes.len() as u16 + 1)
                    .wrapping_add_signed((byte(0) as i8).into());
                address(to.into(), 4, out);
                let kind = if name == "BRA" {
                    Kind::Jump
                } else {
                    Kind::Branch
                };
                out.target(kind, to.into());
            }
            b'u' => {
                address(byte(0).into(), 2, out);
                out.target(Kind::Call, (UPPER_PAGE | u16::from(byte(0))).into());
            }
            _ => out.push(part),
        }
        at += size(first);
        rest = behind;
    }
    if name == "TCALL" {
        let entry = CALL_TABLE - 2 * u16::from(opcode >> 4);
        out.target(Kind::Vector, entry.into());
    }
}

/// What an instruction does at an address, which is its first operand or not.
fn kind(name: &str, first: bool) -> Kind {
    match name {
        "CALL" => Kind::Call,
        "JMP" => Kind::Jump,
        _ if first => Kind::Write,
        _ => Kind::Read,
    }
}
