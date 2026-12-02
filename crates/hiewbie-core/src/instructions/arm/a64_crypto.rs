//! SVE cryptographic encodings and fixed-bit guards for Advanced SIMD.

use yaxpeax_arm::armv8::a64::Opcode;

use super::a64_sve_memory::vector_list;

pub(super) fn valid_advsimd_encoding(word: u32, opcode: Opcode) -> bool {
    match opcode {
        // The backend selects the operation without checking all fixed bits.
        Opcode::SHA512SU0 | Opcode::SM4E => word & 0xffff_f800 == 0xcec0_8000,
        Opcode::SHA512H
        | Opcode::SHA512H2
        | Opcode::SHA512SU1
        | Opcode::RAX1
        | Opcode::SM3PARTW1
        | Opcode::SM3PARTW2
        | Opcode::SM4EKEY => word & 0xffe0_b000 == 0xce60_8000,
        Opcode::EOR3 => word & 0xffe0_8000 == 0xce00_0000,
        Opcode::BCAX => word & 0xffe0_8000 == 0xce20_0000,
        Opcode::SM3SS1 => word & 0xffe0_8000 == 0xce40_0000,
        Opcode::XAR => word & 0xffe0_0000 == 0xce80_0000,
        Opcode::SM3TT1A | Opcode::SM3TT1B | Opcode::SM3TT2A | Opcode::SM3TT2B => {
            word & 0xffe0_c000 == 0xce40_8000
        }
        _ => true,
    }
}

pub(super) fn decode_sve(word: u32) -> Option<String> {
    if word >> 24 != 0x45 {
        return None;
    }
    let destination = word & 31;
    let first = (word >> 5) & 31;
    let second = (word >> 16) & 31;
    match word & 0xffff_fc00 {
        0x4522_e000 => {
            return Some(format!(
                "aese z{destination}.b, z{destination}.b, z{first}.b"
            ));
        }
        0x4522_e400 => {
            return Some(format!(
                "aesd z{destination}.b, z{destination}.b, z{first}.b"
            ));
        }
        0x4523_e000 => {
            return Some(format!(
                "sm4e z{destination}.s, z{destination}.s, z{first}.s"
            ));
        }
        _ => {}
    }
    match word & 0xffff_ffe0 {
        0x4520_e000 => return Some(format!("aesmc z{destination}.b, z{destination}.b")),
        0x4520_e400 => return Some(format!("aesimc z{destination}.b, z{destination}.b")),
        _ => {}
    }
    match word & 0xffe0_fc00 {
        0x4520_f000 => return Some(format!("sm4ekey z{destination}.s, z{first}.s, z{second}.s")),
        0x4520_f400 => return Some(format!("rax1 z{destination}.d, z{first}.d, z{second}.d")),
        _ => {}
    }
    decode_sve_aes2(word, destination, first, second)
}

fn decode_sve_aes2(word: u32, destination: u32, first: u32, second: u32) -> Option<String> {
    if word & 0xffe2_f801 == 0x4522_e800 {
        let count = if word & (1 << 18) == 0 { 2 } else { 4 };
        if !destination.is_multiple_of(count as u32) {
            return None;
        }
        let mix_columns = word & (1 << 16) != 0;
        let decrypt = word & (1 << 10) != 0;
        let mnemonic = match (decrypt, mix_columns) {
            (false, false) => "aese",
            (true, false) => "aesd",
            (false, true) => "aesemc",
            (true, true) => "aesdimc",
        };
        let lane = (word >> 19) & 3;
        let group = vector_list(destination, count, 'b');
        return Some(format!(
            "{mnemonic} {{ {group} }}, {{ {group} }}, z{first}.q[{lane}]"
        ));
    }
    let mnemonic = match word & 0xffe0_fc01 {
        0x4520_f800 => "pmull",
        0x4520_fc00 => "pmlal",
        _ => return None,
    };
    let pair = vector_list(destination, 2, 'q');
    Some(format!("{mnemonic} {{ {pair} }}, z{first}.d, z{second}.d"))
}
