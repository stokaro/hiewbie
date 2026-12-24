//! The 2A03 as a contributed instruction decoder (ADR 0015, decoder point 1).

use hiewbie_decoder_guest::{Call, MAX_OUTPUT};
use hiewbie_mos6502_decoder::decode;

use crate::cpu::Opcodes;

/// Decode up to `count` instructions of `window`, whose first byte has the
/// CPU address `address`. The editor maps the window and cuts it at the end of
/// the address space, so its bytes follow each other in the file and there.
pub fn reply(window: &[u8], address: i64, count: i32, opcodes: Opcodes) -> Option<Vec<u8>> {
    let call = Call {
        length: i32::try_from(window.len()).ok()?,
        address,
        count,
        profile: -1,
        before: 0,
        order: 0,
    };
    let mut output = vec![0; MAX_OUTPUT];
    let length = hiewbie_decoder_guest::reply(window, call, &mut output, |code, out| {
        decode(opcodes.chip(), code, out);
    });
    output.truncate(usize::try_from(length).ok()?);
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(window: &[u8], address: i64, count: i32, opcodes: Opcodes) -> String {
        let reply = super::reply(window, address, count, opcodes).unwrap();
        String::from_utf8(reply).unwrap()
    }

    #[test]
    fn records_have_lengths_spans_and_checked_targets() {
        let code = [
            0x78, 0x20, 0x10, 0xc1, 0xb1, 0x12, 0x02, 0x6c, 0xfc, 0xff, 0xa9,
        ];
        assert_eq!(
            reply(&code, 0xc100, 9, Opcodes::Official),
            "I 1 ok SEI\nO 0 3 mnemonic\n\
             I 3 ok JSR $C110\nO 0 3 mnemonic\nO 4 9 address\nT call 49424\n\
             I 2 ok LDA ($12),Y\nO 0 3 mnemonic\nO 5 8 address\nO 10 11 register\n\
             I 1 undefined undocumented\n\
             I 3 ok JMP ($FFFC)\nO 0 3 mnemonic\nO 5 10 address\nT vector 65532\n\
             I 1 truncated\n"
        );
        assert_eq!(
            reply(&code, 0xc100, 1, Opcodes::Official),
            "I 1 ok SEI\nO 0 3 mnemonic\n"
        );
        assert_eq!(
            reply(&[0x0a, 0xa2, 0x40], 0x8000, 2, Opcodes::Official),
            "I 1 ok ASL A\nO 0 3 mnemonic\nO 4 5 register\n\
             I 2 ok LDX #$40\nO 0 3 mnemonic\nO 4 8 immediate\n"
        );
    }

    #[test]
    fn a_comment_has_no_spans_of_its_own() {
        assert_eq!(
            reply(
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
             I 2 truncated\n"
        );
    }
}
