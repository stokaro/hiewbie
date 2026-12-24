//! The 2A03 as a contributed instruction decoder (ADR 0015, decoder point 1).

use std::fmt::Write;

use crate::cpu::{CpuInstructionStatus, Flow, Opcodes, decode_2a03, unknown_opcode};

const JMP_INDIRECT: u8 = 0x6c;

/// Decode up to `count` instructions of `window`, whose first byte has the
/// CPU address `address`. The editor maps the window, so its bytes follow each
/// other in the file and in the address space.
pub fn reply(window: &[u8], address: u16, count: usize, opcodes: Opcodes) -> String {
    let mut out = String::new();
    let mut at = 0;
    let mut next = Some(address);
    for _ in 0..count {
        let Some(address) = next else {
            break;
        };
        let Some(instruction) = decode_2a03(&window[at..], address, opcodes) else {
            break;
        };
        let _ = write!(out, "I {} ", instruction.len);
        // The editor shows its own mark for the other two, with the reason.
        let _ = match instruction.status {
            CpuInstructionStatus::Decoded => writeln!(out, "ok {}", instruction.text),
            CpuInstructionStatus::Unknown => {
                writeln!(out, "undefined {}", unknown_opcode(opcodes))
            }
            CpuInstructionStatus::Truncated => writeln!(out, "truncated"),
        };
        if instruction.status == CpuInstructionStatus::Decoded {
            spans(&mut out, &instruction.text);
        }
        let kind = match instruction.flow {
            Flow::None => None,
            Flow::Jump => Some("jump"),
            Flow::Call => Some("call"),
            Flow::Branch => Some("branch"),
        };
        if let Some((kind, target)) = kind.zip(instruction.branch) {
            let _ = writeln!(out, "T {kind} {target}");
        } else if let (CpuInstructionStatus::Decoded, [JMP_INDIRECT, low, high]) =
            (instruction.status, instruction.bytes())
        {
            // The word with the destination can be in ROM.
            let _ = writeln!(out, "T vector {}", u16::from_le_bytes([*low, *high]));
        }
        at += usize::from(instruction.len);
        next = address.checked_add(u16::from(instruction.len));
    }
    out
}

/// The mnemonic, the number and the index register of an instruction.
fn spans(out: &mut String, text: &str) {
    let code = text.split_once(" ; ").map_or(text, |(code, _)| code);
    let (mnemonic, operand) = code.split_once(' ').unwrap_or((code, ""));
    let _ = writeln!(out, "O 0 {} mnemonic", mnemonic.len());
    let base = mnemonic.len() + 1;
    if operand == "A" {
        let _ = writeln!(out, "O {base} {} register", base + 1);
        return;
    }
    let Some(dollar) = operand.find('$') else {
        return;
    };
    let (start, role) = if operand.starts_with('#') {
        (0, "immediate")
    } else {
        (dollar, "address")
    };
    let digits = operand[dollar + 1..]
        .bytes()
        .take_while(u8::is_ascii_hexdigit)
        .count();
    let end = dollar + 1 + digits;
    let _ = writeln!(out, "O {} {} {role}", base + start, base + end);
    if let Some(index) = operand[end..].find(['X', 'Y']) {
        let at = base + end + index;
        let _ = writeln!(out, "O {at} {} register", at + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(window: &[u8], address: u16, count: usize) -> String {
        super::reply(window, address, count, Opcodes::Official)
    }

    #[test]
    fn records_have_lengths_spans_and_checked_targets() {
        let code = [0x78, 0x20, 0x10, 0xc1, 0xb1, 0x12, 0x02, 0xa9];
        assert_eq!(
            reply(&code, 0xc100, 9),
            "I 1 ok SEI\nO 0 3 mnemonic\n\
             I 3 ok JSR $C110\nO 0 3 mnemonic\nO 4 9 address\nT call 49424\n\
             I 2 ok LDA ($12),Y\nO 0 3 mnemonic\nO 5 8 address\nO 10 11 register\n\
             I 1 undefined undocumented\n\
             I 1 truncated\n"
        );
        assert_eq!(reply(&code, 0xc100, 1), "I 1 ok SEI\nO 0 3 mnemonic\n");
        assert_eq!(
            reply(&[0x0a, 0xa2, 0x40], 0x8000, 2),
            "I 1 ok ASL A\nO 0 3 mnemonic\nO 4 5 register\n\
             I 2 ok LDX #$40\nO 0 3 mnemonic\nO 4 8 immediate\n"
        );
    }

    #[test]
    fn a_comment_has_no_spans_of_its_own() {
        assert_eq!(
            super::reply(
                &[0xb3, 0x12, 0xcb, 0xfc, 0xf8, 0x1a, 0x8b, 0x0f, 0x34],
                0x8000,
                9,
                Opcodes::Undocumented,
            ),
            "I 2 ok LAX ($12),Y ; LDA+TAX\nO 0 3 mnemonic\nO 5 8 address\nO 10 11 register\n\
             I 2 ok AXS #$FC ; X=(A&X)-imm\nO 0 3 mnemonic\nO 4 8 immediate\n\
             I 1 ok SED ; ADC/SBC stay binary\nO 0 3 mnemonic\n\
             I 1 ok NOP ; undocumented\nO 0 3 mnemonic\n\
             I 1 undefined unstable opcode\n\
             I 1 truncated\n\
             I 1 truncated\n"
        );
    }

    #[test]
    fn decoding_stops_at_the_end_of_the_address_space() {
        let text = reply(&[0xea, 0xea], 0xffff, 5);
        assert_eq!(text.lines().filter(|line| line.starts_with('I')).count(), 1);
    }
}
