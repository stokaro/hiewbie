//! Barriers, division, halting and the later system instructions in A32 and
//! T32 that the backend does not decode.

use super::{ArmRevision, DecodeStatus, armv6_media::REGISTERS, condition_from_bits};

type Decoded = Option<(ArmRevision, Result<String, &'static str>)>;

// Arm DDI 0597, Barriers. An option that a version does not define acts as SY.
pub(crate) const BARRIER_OPTIONS: [Option<&str>; 16] = [
    None,
    Some("oshld"),
    Some("oshst"),
    Some("osh"),
    None,
    Some("nshld"),
    Some("nshst"),
    Some("nsh"),
    None,
    Some("ishld"),
    Some("ishst"),
    Some("ish"),
    None,
    Some("ld"),
    Some("st"),
    Some("sy"),
];

/// The text of a barrier from the low byte of its A32 word or second T32
/// halfword. `width` follows the mnemonic.
pub(super) fn barrier(low: u8, width: &str) -> Option<String> {
    let mnemonic = match low >> 4 {
        4 => "dsb",
        5 => "dmb",
        6 => "isb",
        _ => return None,
    };
    let option = low & 15;
    let name = BARRIER_OPTIONS[usize::from(option)].filter(|_| mnemonic != "isb" || option == 15);
    Some(match name {
        Some(name) => format!("{mnemonic}{width} {name}"),
        None => format!("{mnemonic}{width} 0x{option:x}"),
    })
}

pub(super) fn decode(word: u32) -> Decoded {
    let condition = (word >> 28) as u8;
    if word & 0xffff_ff00 == 0xf57f_f000 {
        if word & 0xff == 0x70 {
            return Some((ArmRevision::V8, Ok("sb".to_owned())));
        }
        return barrier(word as u8, "").map(|text| (ArmRevision::V7, Ok(text)));
    }
    if word & 0xfff0_00f0 == 0xf110_0000 {
        let problem = (word & 0x000f_fd0f != 0).then_some("invalid A32 SETPAN fixed bits");
        return Some((
            ArmRevision::V8,
            problem.map_or_else(|| Ok(format!("setpan 0x{:x}", word >> 9 & 1)), Err),
        ));
    }
    if condition == 15 {
        return None;
    }
    if word & 0x0ff0_00f0 == 0x0100_0070 {
        let immediate = word >> 4 & 0xfff0 | word & 15;
        return Some((
            ArmRevision::V8,
            if condition == 14 {
                Ok(format!("hlt 0x{immediate:x}"))
            } else {
                Err("A32 HLT requires the AL condition")
            },
        ));
    }
    divide(word, condition).map(|result| (ArmRevision::V7, result))
}

// DDI 0406C.d, A8.8.165 and A8.8.248.
fn divide(word: u32, condition: u8) -> Option<Result<String, &'static str>> {
    let mnemonic = match word & 0x0ff0_00f0 {
        0x0710_0010 => "sdiv",
        0x0730_0010 => "udiv",
        _ => return None,
    };
    if word & 0xf000 != 0xf000 {
        return Some(Err("invalid A32 divide fixed bits"));
    }
    let register = |shift: u32| REGISTERS.get((word >> shift & 15) as usize).copied();
    let (Some(destination), Some(dividend), Some(divisor)) =
        (register(16), register(0), register(8))
    else {
        return Some(Err("PC is invalid in an A32 divide"));
    };
    let condition = condition_from_bits(condition);
    Some(Ok(format!(
        "{mnemonic}{condition} {destination}, {dividend}, {divisor}"
    )))
}

/// A Thumb instruction with its version, length and place in an IT block.
pub(super) struct ThumbSystem {
    pub since: ArmRevision,
    pub length: usize,
    pub text: String,
    /// `HLT` executes in an IT block without its condition.
    pub allowed_in_it: bool,
}

pub(super) fn decode_thumb(
    input: &[u8],
) -> Option<Result<ThumbSystem, (DecodeStatus, &'static str)>> {
    let first = u16::from_le_bytes(*input.first_chunk()?);
    let system = |length, text, allowed_in_it| ThumbSystem {
        since: ArmRevision::V8,
        length,
        text,
        allowed_in_it,
    };
    if first & 0xffc0 == 0xba80 {
        return Some(Ok(system(2, format!("hlt 0x{:x}", first & 63), true)));
    }
    if first & 0xfff0 == 0xb610 {
        if first & 7 != 0 {
            return Some(Err((
                DecodeStatus::InvalidEncoding,
                "invalid Thumb SETPAN fixed bits",
            )));
        }
        return Some(Ok(system(
            2,
            format!("setpan 0x{:x}", first >> 3 & 1),
            false,
        )));
    }
    (input == [0xbf, 0xf3, 0x70, 0x8f]).then(|| Ok(system(4, "sb".to_owned(), false)))
}
