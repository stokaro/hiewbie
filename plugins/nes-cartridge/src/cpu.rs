//! Bounded Ricoh 2A03 instruction decoding.
//!
//! The 2A03 executes the documented NMOS 6502 opcodes. Unofficial opcodes are
//! left as one-byte unknowns; no runtime mapper state or code/data boundary is
//! inferred from a ROM. Opcode facts follow the NESdev 6502 instruction
//! reference and the standard opcode matrix at masswerk.at.

use crate::Source;
use crate::cartridge::{Banks, Cartridge, Mapping};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CpuInstructionStatus {
    Decoded,
    Unknown,
    Truncated,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CpuInstruction {
    pub address: u16,
    pub bytes: [u8; 3],
    pub len: u8,
    pub text: String,
    pub status: CpuInstructionStatus,
    /// Direct CPU destination only. An indirect JMP requires runtime memory.
    pub branch: Option<u16>,
    pub flow: Flow,
}

/// How a direct destination is reached.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Flow {
    #[default]
    None,
    Jump,
    Call,
    Branch,
}

impl CpuInstruction {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }
}

#[derive(Clone, Debug)]
pub struct CpuRow {
    pub source: u64,
    pub instruction: CpuInstruction,
    /// A target may be unresolved, RAM, I/O, or not uniquely file-backed.
    pub target: Option<Mapping>,
}

#[derive(Clone, Copy)]
enum Mode {
    Implied,
    Accumulator,
    Immediate,
    ZeroPage,
    ZeroPageX,
    ZeroPageY,
    Absolute,
    AbsoluteX,
    AbsoluteY,
    Indirect,
    IndexedIndirect,
    IndirectIndexed,
    Relative,
}

impl Mode {
    const fn len(self) -> usize {
        match self {
            Self::Implied | Self::Accumulator => 1,
            Self::Immediate
            | Self::ZeroPage
            | Self::ZeroPageX
            | Self::ZeroPageY
            | Self::IndexedIndirect
            | Self::IndirectIndexed
            | Self::Relative => 2,
            Self::Absolute | Self::AbsoluteX | Self::AbsoluteY | Self::Indirect => 3,
        }
    }
}

#[derive(Clone, Copy)]
struct Op {
    name: &'static str,
    mode: Mode,
}

const fn op(name: &'static str, mode: Mode) -> Option<Op> {
    Some(Op { name, mode })
}

/// Official NMOS opcode patterns, with irregular instructions listed explicitly.
fn opcode(byte: u8) -> Option<Op> {
    use Mode::{
        Absolute as Abs, AbsoluteX as AbsX, AbsoluteY as AbsY, Accumulator as Acc,
        Immediate as Imm, Implied as Imp, IndexedIndirect as XInd, Indirect as Ind,
        IndirectIndexed as IndY, Relative as Rel, ZeroPage as Zp, ZeroPageX as ZpX,
        ZeroPageY as ZpY,
    };

    if byte & 3 == 1 {
        let name = ["ORA", "AND", "EOR", "ADC", "STA", "LDA", "CMP", "SBC"][usize::from(byte >> 5)];
        let mode = [XInd, Zp, Imm, Abs, IndY, ZpX, AbsY, AbsX][usize::from((byte >> 2) & 7)];
        return (byte != 0x89).then_some(Op { name, mode });
    }

    if byte & 3 == 2 {
        let family = byte >> 5;
        let low = byte & 0x1f;
        if family < 4 {
            let name = ["ASL", "ROL", "LSR", "ROR"][usize::from(family)];
            let mode = match low {
                0x06 => Zp,
                0x0a => Acc,
                0x0e => Abs,
                0x16 => ZpX,
                0x1e => AbsX,
                _ => return None,
            };
            return op(name, mode);
        }
        let standard = match (family, low) {
            (4, 0x06) => op("STX", Zp),
            (4, 0x0e) => op("STX", Abs),
            (4, 0x16) => op("STX", ZpY),
            (5, 0x02) => op("LDX", Imm),
            (5, 0x06) => op("LDX", Zp),
            (5, 0x0e) => op("LDX", Abs),
            (5, 0x16) => op("LDX", ZpY),
            (5, 0x1e) => op("LDX", AbsY),
            (6, 0x06) => op("DEC", Zp),
            (6, 0x0e) => op("DEC", Abs),
            (6, 0x16) => op("DEC", ZpX),
            (6, 0x1e) => op("DEC", AbsX),
            (7, 0x06) => op("INC", Zp),
            (7, 0x0e) => op("INC", Abs),
            (7, 0x16) => op("INC", ZpX),
            (7, 0x1e) => op("INC", AbsX),
            _ => None,
        };
        if standard.is_some() {
            return standard;
        }
    }

    match byte {
        0x00 => op("BRK", Imp),
        0x08 => op("PHP", Imp),
        0x10 => op("BPL", Rel),
        0x18 => op("CLC", Imp),
        0x20 => op("JSR", Abs),
        0x24 => op("BIT", Zp),
        0x28 => op("PLP", Imp),
        0x2c => op("BIT", Abs),
        0x30 => op("BMI", Rel),
        0x38 => op("SEC", Imp),
        0x40 => op("RTI", Imp),
        0x48 => op("PHA", Imp),
        0x4c => op("JMP", Abs),
        0x50 => op("BVC", Rel),
        0x58 => op("CLI", Imp),
        0x60 => op("RTS", Imp),
        0x68 => op("PLA", Imp),
        0x6c => op("JMP", Ind),
        0x70 => op("BVS", Rel),
        0x78 => op("SEI", Imp),
        0x84 => op("STY", Zp),
        0x88 => op("DEY", Imp),
        0x8a => op("TXA", Imp),
        0x8c => op("STY", Abs),
        0x90 => op("BCC", Rel),
        0x94 => op("STY", ZpX),
        0x98 => op("TYA", Imp),
        0x9a => op("TXS", Imp),
        0xa0 => op("LDY", Imm),
        0xa4 => op("LDY", Zp),
        0xa8 => op("TAY", Imp),
        0xaa => op("TAX", Imp),
        0xac => op("LDY", Abs),
        0xb0 => op("BCS", Rel),
        0xb4 => op("LDY", ZpX),
        0xb8 => op("CLV", Imp),
        0xba => op("TSX", Imp),
        0xbc => op("LDY", AbsX),
        0xc0 => op("CPY", Imm),
        0xc4 => op("CPY", Zp),
        0xc8 => op("INY", Imp),
        0xca => op("DEX", Imp),
        0xcc => op("CPY", Abs),
        0xd0 => op("BNE", Rel),
        0xd8 => op("CLD", Imp),
        0xe0 => op("CPX", Imm),
        0xe4 => op("CPX", Zp),
        0xe8 => op("INX", Imp),
        0xea => op("NOP", Imp),
        0xec => op("CPX", Abs),
        0xf0 => op("BEQ", Rel),
        0xf8 => op("SED", Imp),
        _ => None,
    }
}

/// Decode one instruction at a CPU address. Empty input has no instruction.
/// Unknown and truncated input consumes one byte, preserving raw navigation.
pub fn decode_2a03(input: &[u8], address: u16) -> Option<CpuInstruction> {
    let first = *input.first()?;
    let info = opcode(first);
    let expected = info.map_or(1, |info| info.mode.len());
    let status = match info {
        None => CpuInstructionStatus::Unknown,
        Some(_) if input.len() < expected => CpuInstructionStatus::Truncated,
        Some(_) => CpuInstructionStatus::Decoded,
    };
    let len = if status == CpuInstructionStatus::Decoded {
        expected
    } else {
        1
    };
    let mut bytes = [0; 3];
    bytes[..len].copy_from_slice(&input[..len]);
    if status != CpuInstructionStatus::Decoded {
        return Some(CpuInstruction {
            address,
            bytes,
            len: 1,
            text: format!(
                ".byte ${first:02X} ; {}",
                if status == CpuInstructionStatus::Unknown {
                    "unofficial/unknown opcode"
                } else {
                    "truncated instruction"
                }
            ),
            status,
            branch: None,
            flow: Flow::None,
        });
    }
    let info = info?;
    let word = u16::from_le_bytes([bytes[1], bytes[2]]);
    let (operand, branch) = match info.mode {
        Mode::Implied => (String::new(), None),
        Mode::Accumulator => (" A".into(), None),
        Mode::Immediate => (format!(" #${:02X}", bytes[1]), None),
        Mode::ZeroPage => (format!(" ${:02X}", bytes[1]), None),
        Mode::ZeroPageX => (format!(" ${:02X},X", bytes[1]), None),
        Mode::ZeroPageY => (format!(" ${:02X},Y", bytes[1]), None),
        Mode::Absolute => (
            format!(" ${word:04X}"),
            matches!(first, 0x20 | 0x4c).then_some(word),
        ),
        Mode::AbsoluteX => (format!(" ${word:04X},X"), None),
        Mode::AbsoluteY => (format!(" ${word:04X},Y"), None),
        Mode::Indirect => (format!(" (${word:04X})"), None),
        Mode::IndexedIndirect => (format!(" (${:02X},X)", bytes[1]), None),
        Mode::IndirectIndexed => (format!(" (${:02X}),Y", bytes[1]), None),
        Mode::Relative => {
            let target = address
                .wrapping_add(2)
                .wrapping_add_signed(i16::from(bytes[1] as i8));
            (format!(" ${target:04X}"), Some(target))
        }
    };
    Some(CpuInstruction {
        address,
        bytes,
        len: len as u8,
        text: format!("{}{}", info.name, operand),
        status,
        branch,
        flow: match first {
            0x20 => Flow::Call,
            0x4c => Flow::Jump,
            _ if branch.is_some() => Flow::Branch,
            _ => Flow::None,
        },
    })
}

/// Read one CPU instruction through the selected banks. Each byte is mapped
/// separately, including those over the edge of a bank window.
pub fn instruction_at(
    source: &mut dyn Source,
    cartridge: &Cartridge,
    banks: Banks,
    address: u16,
) -> Result<Option<CpuRow>, String> {
    let Some(start) = cartridge.cpu(banks, address).file else {
        return Ok(None);
    };
    let mut bytes = [0; 3];
    let mut count = 0;
    for (step, byte) in bytes.iter_mut().enumerate() {
        let file = address
            .checked_add(step as u16)
            .and_then(|address| cartridge.cpu(banks, address).file);
        let Some(file) = file else {
            break;
        };
        source.read(file, std::slice::from_mut(byte))?;
        count += 1;
    }
    Ok(
        decode_2a03(&bytes[..count], address).map(|instruction| CpuRow {
            source: start,
            target: instruction
                .branch
                .map(|branch| cartridge.cpu(banks, branch)),
            instruction,
        }),
    )
}

/// Decode up to `limit` sequential CPU instructions without guessing a bank.
pub fn rows(
    source: &mut dyn Source,
    cartridge: &Cartridge,
    banks: Banks,
    start: u16,
    limit: usize,
) -> Result<Vec<CpuRow>, String> {
    let mut rows = Vec::new();
    let mut next = Some(start);
    while let Some(address) = next.filter(|_| rows.len() < limit) {
        let Some(row) = instruction_at(source, cartridge, banks, address)? else {
            break;
        };
        next = address.checked_add(u16::from(row.instruction.len));
        rows.push(row);
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_direct_control_flow_has_a_kind() {
        for (bytes, flow) in [
            (&[0x20, 0, 0xc1][..], Flow::Call),
            (&[0x4c, 0, 0xc1][..], Flow::Jump),
            (&[0xd0, 0xfc][..], Flow::Branch),
            (&[0x6c, 0, 0xc1][..], Flow::None),
            (&[0xad, 0, 0xc1][..], Flow::None),
        ] {
            assert_eq!(decode_2a03(bytes, 0x8000).unwrap().flow, flow);
        }
    }

    #[test]
    fn exactly_the_151_official_opcodes_are_recognized() {
        // Independently transcribed legal columns from the NMOS opcode matrix.
        let rows = [
            "00 01 05 06 08 09 0A 0D 0E",
            "10 11 15 16 18 19 1D 1E",
            "20 21 24 25 26 28 29 2A 2C 2D 2E",
            "30 31 35 36 38 39 3D 3E",
            "40 41 45 46 48 49 4A 4C 4D 4E",
            "50 51 55 56 58 59 5D 5E",
            "60 61 65 66 68 69 6A 6C 6D 6E",
            "70 71 75 76 78 79 7D 7E",
            "81 84 85 86 88 8A 8C 8D 8E",
            "90 91 94 95 96 98 99 9A 9D",
            "A0 A1 A2 A4 A5 A6 A8 A9 AA AC AD AE",
            "B0 B1 B4 B5 B6 B8 B9 BA BC BD BE",
            "C0 C1 C4 C5 C6 C8 C9 CA CC CD CE",
            "D0 D1 D5 D6 D8 D9 DD DE",
            "E0 E1 E4 E5 E6 E8 E9 EA EC ED EE",
            "F0 F1 F5 F6 F8 F9 FD FE",
        ];
        let expected = rows
            .iter()
            .flat_map(|row| row.split_ascii_whitespace())
            .map(|code| u8::from_str_radix(code, 16).unwrap())
            .collect::<Vec<_>>();
        let actual = (0..=255)
            .filter(|&byte| opcode(byte).is_some())
            .collect::<Vec<_>>();
        assert_eq!(expected.len(), 151);
        assert_eq!(actual, expected);
        assert_eq!(
            decode_2a03(&[0x02], 0x8000).unwrap().status,
            CpuInstructionStatus::Unknown
        );
        assert_eq!(
            decode_2a03(&[0xa9], 0x8000).unwrap().status,
            CpuInstructionStatus::Truncated
        );
    }

    #[test]
    fn addressing_modes_keep_operand_width_and_syntax() {
        for (input, expected) in [
            (&[0xa9, 0x7f][..], "LDA #$7F"),
            (&[0x96, 0x12][..], "STX $12,Y"),
            (&[0xb5, 0x12][..], "LDA $12,X"),
            (&[0x81, 0x12][..], "STA ($12,X)"),
            (&[0x91, 0x12][..], "STA ($12),Y"),
            (&[0xbe, 0x34, 0x12][..], "LDX $1234,Y"),
            (&[0x7e, 0x34, 0x12][..], "ROR $1234,X"),
            (&[0x0a][..], "ASL A"),
        ] {
            let instruction = decode_2a03(input, 0x8000).unwrap();
            assert_eq!(instruction.text, expected);
            assert_eq!(instruction.bytes(), input);
        }
    }

    #[test]
    fn relative_targets_wrap_in_the_cpu_address_domain() {
        let row = decode_2a03(&[0xd0, 0xfc], 0x8004).unwrap();
        assert_eq!(row.text, "BNE $8002");
        assert_eq!(row.branch, Some(0x8002));
        let wrapped = decode_2a03(&[0x10, 0x02], 0xfffe).unwrap();
        assert_eq!(wrapped.branch, Some(0x0002));
    }

    #[test]
    fn absolute_and_indirect_control_flows_stay_distinct() {
        let jsr = decode_2a03(&[0x20, 0x34, 0x12], 0x8000).unwrap();
        assert_eq!(jsr.text, "JSR $1234");
        assert_eq!(jsr.branch, Some(0x1234));
        let indirect = decode_2a03(&[0x6c, 0x34, 0x12], 0x8000).unwrap();
        assert_eq!(indirect.text, "JMP ($1234)");
        assert_eq!(indirect.branch, None);
    }
}
