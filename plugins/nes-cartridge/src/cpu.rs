//! 2A03 instructions at the CPU addresses of a cartridge.
//!
//! `mos6502-decoder` decodes them. No runtime mapper state or code/data
//! boundary is inferred from a ROM.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Status};
use hiewbie_mos6502_decoder::{Chip, LONGEST, decode};

use crate::Source;
use crate::cartridge::{Banks, Cartridge, Mapping};

/// Which opcodes have a meaning.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Opcodes {
    #[default]
    Official,
    /// The stable undocumented opcodes of the 2A03 and the 2A07 as well.
    Undocumented,
}

impl Opcodes {
    pub const fn chip(self) -> Chip {
        match self {
            Self::Official => Chip::Ricoh,
            Self::Undocumented => Chip::RicohUndocumented,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CpuInstructionStatus {
    Decoded,
    Unknown,
    Truncated,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CpuInstruction {
    pub address: u16,
    pub bytes: [u8; LONGEST],
    pub len: u8,
    pub text: String,
    pub status: CpuInstructionStatus,
    /// Direct CPU destination only. An indirect JMP requires runtime memory.
    pub branch: Option<u16>,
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

/// Decode one instruction at a CPU address. Empty input has no instruction.
pub fn decode_2a03(input: &[u8], address: u16, opcodes: Opcodes) -> Option<CpuInstruction> {
    let code = Code {
        bytes: input,
        before: &[],
        previous: None,
        address: address.into(),
        profile: None,
        big_endian: false,
    };
    let mut row = Instruction::new();
    decode(opcodes.chip(), &code, &mut row);
    let taken = input
        .get(..row.length())
        .filter(|taken| !taken.is_empty())?;
    let mut bytes = [0; LONGEST];
    bytes[..taken.len()].copy_from_slice(taken);
    let data = |reason: &str| {
        let listed: Vec<_> = taken.iter().map(|byte| format!("${byte:02X}")).collect();
        format!(".byte {} ; {reason}", listed.join(","))
    };
    let (status, text) = match row.status() {
        Status::Ok => (CpuInstructionStatus::Decoded, row.text().to_owned()),
        Status::Truncated => (
            CpuInstructionStatus::Truncated,
            data("truncated instruction"),
        ),
        Status::Undefined | Status::Unknown => (CpuInstructionStatus::Unknown, data(row.text())),
    };
    let branch = row
        .targets()
        .iter()
        .find(|(kind, _)| matches!(kind, Kind::Jump | Kind::Branch | Kind::Call))
        .map(|(_, target)| *target as u16);
    Some(CpuInstruction {
        address,
        bytes,
        len: taken.len() as u8,
        text,
        status,
        branch,
    })
}

/// Read one CPU instruction through the selected banks. Each byte is mapped
/// separately, including those over the edge of a bank window.
pub fn instruction_at(
    source: &mut dyn Source,
    cartridge: &Cartridge,
    banks: Banks,
    address: u16,
    opcodes: Opcodes,
) -> Result<Option<CpuRow>, String> {
    let Some(start) = cartridge.cpu(banks, address).file else {
        return Ok(None);
    };
    let mut bytes = [0; LONGEST];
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
        decode_2a03(&bytes[..count], address, opcodes).map(|instruction| CpuRow {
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
    opcodes: Opcodes,
) -> Result<Vec<CpuRow>, String> {
    let mut rows = Vec::new();
    let mut next = Some(start);
    while let Some(address) = next.filter(|_| rows.len() < limit) {
        let Some(row) = instruction_at(source, cartridge, banks, address, opcodes)? else {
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

    fn decode_2a03(input: &[u8], address: u16) -> Option<CpuInstruction> {
        super::decode_2a03(input, address, Opcodes::Official)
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
    fn bytes_without_an_instruction_have_a_reason() {
        for (input, opcodes, text, status) in [
            (
                &[0x02, 0x34][..],
                Opcodes::Official,
                ".byte $02 ; undocumented",
                CpuInstructionStatus::Unknown,
            ),
            (
                &[0x8b, 0x34],
                Opcodes::Undocumented,
                ".byte $8B ; unstable opcode",
                CpuInstructionStatus::Unknown,
            ),
            (
                &[0x4c, 0x34],
                Opcodes::Official,
                ".byte $4C,$34 ; truncated instruction",
                CpuInstructionStatus::Truncated,
            ),
        ] {
            let row = super::decode_2a03(input, 0x8000, opcodes).unwrap();
            assert_eq!((row.text.as_str(), row.status), (text, status));
            assert_eq!(row.branch, None);
        }
        assert!(decode_2a03(&[], 0x8000).is_none());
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
