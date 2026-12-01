//! Instruction boundaries and spellings observed in HIEW 8.63.

use iced_x86::{Code, Decoder, DecoderOptions, EncodingKind, Mnemonic, OpKind};

use super::{DecodeMode, InstructionProfile, MAX_INSTRUCTION_BYTES, opcode_start};

pub(super) fn rejected_row(
    bytes: &[u8],
    profile: InstructionProfile,
) -> Option<(usize, &'static str)> {
    if !profile.hiew_x86 {
        return None;
    }
    let bytes = &bytes[..bytes.len().min(MAX_INSTRUCTION_BYTES)];
    let long = profile.mode == DecodeMode::X86_64;
    let start = opcode_start(bytes, profile.mode)?;
    let (prefixes, opcode) = bytes.split_at(start);
    let legacy_mod_error = matches!(opcode, [0x62, 0xc0..=0xff, ..])
        || (profile.mode == DecodeMode::X86_16 && matches!(opcode, [0xc4 | 0xc5, 0xc0..=0xff, ..]));

    let (length, reason) = if long
        && matches!(
            opcode[0],
            0x06 | 0x07 | 0x0e | 0x16 | 0x17 | 0x1e | 0x1f | 0x60 | 0x61 | 0x62 | 0xce | 0xd4
        ) {
        // The observed legacy rows keep prefixes and stop at the opcode,
        // even when a legacy-mode interpretation would use an immediate.
        (1, "#UD(64)")
    } else if legacy_mod_error {
        // BOUND, LES, and LDS require memory. The original leaves the
        // register-only ModR/M byte at the start of the next row.
        (
            1,
            if prefixes.contains(&0xf0) {
                "#UD(lock)"
            } else {
                "#UD(mod)"
            },
        )
    } else {
        group_rejection(opcode, prefixes)
            .or_else(|| {
                (profile.mode != DecodeMode::X86_16)
                    .then(|| wide_rejection(opcode, prefixes, long))
                    .flatten()
            })
            .or_else(|| lock_rejection(opcode, prefixes, profile.mode))?
    };
    Some((start + length, reason))
}

fn group_rejection(opcode: &[u8], prefixes: &[u8]) -> Option<(usize, &'static str)> {
    let (&modrm, escape_len) = match opcode {
        [0x0f, 0xba, modrm, ..] => (modrm, 1),
        [0x8f | 0xc6 | 0xc7 | 0xfe | 0xff, modrm, ..] => (modrm, 0),
        _ => return None,
    };
    let selector = (modrm >> 3) & 7;
    let invalid = match opcode[0] {
        0x0f => selector < 4,
        0xfe => selector >= 2,
        0xff => selector == 7 || (modrm >= 0xc0 && matches!(selector, 3 | 5)),
        // HIEW interprets the XOP and transaction opcode space as legacy groups.
        _ => selector != 0,
    };
    if !invalid {
        return None;
    }
    // Active LOCK stops at the opcode. Otherwise the ModR/M selector is
    // consumed without any addressing bytes or immediate that follow it.
    if active_lock(prefixes) {
        Some((escape_len + 1, "#UD(lock)"))
    } else {
        Some((escape_len + 2, "#UD"))
    }
}

fn lock_or_rep(byte: u8) -> bool {
    matches!(byte, 0xf0 | 0xf2 | 0xf3)
}

fn active_lock(prefixes: &[u8]) -> bool {
    prefixes.iter().rfind(|&&byte| lock_or_rep(byte)) == Some(&0xf0)
}

pub(super) fn normalized_bytes<'a>(
    bytes: &'a [u8],
    profile: InstructionProfile,
    scratch: &'a mut [u8; MAX_INSTRUCTION_BYTES],
) -> (&'a [u8], bool) {
    if !profile.hiew_x86 || !bytes.contains(&0xf0) {
        return (bytes, false);
    }
    let Some(start) = opcode_start(bytes, profile.mode) else {
        return (bytes, false);
    };
    let prefixes = &bytes[..start];
    if !prefixes.contains(&0xf0) {
        return (bytes, false);
    }
    let Some(&repeat @ (0xf2 | 0xf3)) = prefixes.iter().rfind(|&&byte| lock_or_rep(byte)) else {
        return (bytes, legacy_locked_source(&bytes[start..]));
    };
    // The later repeat prefix supersedes LOCK. Keep every prefix position
    // and the original next IP by repeating that prefix in the scratch copy.
    scratch[..bytes.len()].copy_from_slice(bytes);
    for byte in &mut scratch[..start] {
        if *byte == 0xf0 {
            *byte = repeat;
        }
    }
    (&scratch[..bytes.len()], false)
}

// HIEW formats the seven legacy arithmetic families with a memory source.
// The same opcodes reject register-only operands.
fn legacy_locked_source(opcode: &[u8]) -> bool {
    matches!(
        opcode,
        [operation @ 0x02..=0x33, 0x00..=0xbf, ..] if matches!(*operation & 7, 2 | 3)
    )
}

pub(super) fn prefixed_nop_length(
    bytes: &[u8],
    length: usize,
    profile: InstructionProfile,
) -> usize {
    let bytes = &bytes[..bytes.len().min(MAX_INSTRUCTION_BYTES)];
    let Some(start) = length.checked_sub(1) else {
        return length;
    };
    if profile.hiew_x86
        && bytes.get(start) == Some(&0x90)
        && bytes[..start].contains(&0xf0)
        && opcode_start(bytes, profile.mode) == Some(start)
    {
        start
            + bytes[start..]
                .iter()
                .take_while(|&&byte| byte == 0x90)
                .count()
    } else {
        length
    }
}

fn lock_rejection(
    opcode: &[u8],
    prefixes: &[u8],
    mode: DecodeMode,
) -> Option<(usize, &'static str)> {
    if !active_lock(prefixes) || legacy_locked_source(opcode) {
        return None;
    }
    let opcode_len = match opcode {
        [0x0f, 0x38 | 0x3a, _, ..] => 3,
        [0x0f, 0x38 | 0x3a] | [0x0f] => return None,
        [0x0f, _, ..] => 2,
        _ => 1,
    };

    // Identify the legacy operation without LOCK. Padding is only used to
    // classify the prefix, so a missing immediate or displacement is never
    // turned into an instruction or added to the rejected row.
    let mut probe = [0; MAX_INSTRUCTION_BYTES];
    let mut size = 0;
    for &byte in prefixes.iter().filter(|&&byte| !lock_or_rep(byte)) {
        probe[size] = byte;
        size += 1;
    }
    probe[size..size + opcode.len()].copy_from_slice(opcode);
    let decoded = Decoder::new(mode.bitness(), &probe, DecoderOptions::NONE).decode();
    let info = decoded.op_code();
    if decoded.is_invalid() || info.encoding() != EncodingKind::Legacy {
        return None;
    }
    if info.can_use_lock_prefix() && decoded.op0_kind() == OpKind::Memory {
        return None;
    }
    let length = if opcode[0] == 0x90 && decoded.mnemonic() == Mnemonic::Nop {
        opcode.iter().take_while(|&&byte| byte == 0x90).count()
    } else {
        opcode_len
    };
    Some((length, "#UD(lock)"))
}

fn wide_rejection(opcode: &[u8], prefixes: &[u8], long: bool) -> Option<(usize, &'static str)> {
    match opcode {
        [0xc5, flags, ..] if long || flags & 0xc0 == 0xc0 => {
            vex_rejection(opcode, prefixes, 1, *flags, 2)
        }
        [0xc4, map, flags, ..] if long || map & 0xc0 == 0xc0 => {
            vex_rejection(opcode, prefixes, map & 0x1f, *flags, 3)
        }
        [0x0f, 0x01, 0xd5 | 0xd6 | 0xee | 0xef, ..] => Some((3, "#UD")),
        [0x0f, 0x38, 0xc8 | 0xcb | 0xcd, ..] => Some((3, "#UD")),
        [0x0f, 0x38, 0xf6, ..] if prefixes.contains(&0x66) || has_rep(prefixes) => Some((3, "#UD")),
        [0x0f, 0xae, 0xc0..=0xdf, ..] if has_rep(prefixes) => Some((3, "#UD")),
        _ => None,
    }
}

fn has_rep(prefixes: &[u8]) -> bool {
    prefixes
        .iter()
        .rev()
        .find(|&&byte| matches!(byte, 0xf2 | 0xf3))
        == Some(&0xf3)
}

fn vex_rejection(
    opcode: &[u8],
    prefixes: &[u8],
    map: u8,
    flags: u8,
    header: usize,
) -> Option<(usize, &'static str)> {
    if prefixes
        .iter()
        .any(|&byte| matches!(byte, 0x40..=0x4f | 0x66 | 0xf0 | 0xf2 | 0xf3))
    {
        return Some((header, "#UD()"));
    }
    let operation = *opcode.get(header)?;
    let mandatory = flags & 3;
    let wide_vector = flags & 4 != 0;
    // Preserve the validated 128-bit forms and opcode neighbors. The
    // unavailable forms below stop at the opcode, before the ModR/M byte.
    let reason = match (map, operation, mandatory) {
        (1, 0xef | 0xfe, 1) | (2, 0x00, 1) if wide_vector => Some("#UD(vex.L)"),
        (2, 0x58, 1) | (3, 0x46, 1) | (2, 0xf2, 0) | (2, 0xf5, 0 | 2 | 3) => Some("#UD"),
        _ => None,
    }?;
    Some((header + 1, reason))
}

pub(super) fn display_code(code: Code, profile: InstructionProfile) -> Code {
    if !profile.hiew_x86 || profile.mode == DecodeMode::X86_16 {
        return code;
    }
    match code {
        Code::Tzcnt_r16_rm16 => Code::Bsf_r16_rm16,
        Code::Tzcnt_r32_rm32 => Code::Bsf_r32_rm32,
        Code::Tzcnt_r64_rm64 => Code::Bsf_r64_rm64,
        Code::Clflushopt_m8 => Code::Clflush_m8,
        _ => code,
    }
}

#[derive(Default)]
pub(super) struct PrefixOverride {
    pub ignored: usize,
    pub rejection: Option<&'static str>,
    pub display_only_lock: bool,
}

pub(super) fn memory_prefix(bytes: &[u8], profile: InstructionProfile) -> PrefixOverride {
    let [0xf3, 0x0f, 0xae, modrm, ..] = bytes else {
        return PrefixOverride::default();
    };
    if !profile.hiew_x86 || profile.mode == DecodeMode::X86_16 || *modrm >= 0xc0 {
        return PrefixOverride::default();
    }
    let rejection = match modrm & 0x38 {
        // FXSAVE, FXRSTOR, LDMXCSR, and STMXCSR retain their legacy meanings.
        0x00..=0x18 => None,
        // For XSAVE and XRSTOR, HIEW consumes the complete memory operand
        // before reporting the prefix error.
        0x20 | 0x28 => Some("#UD()"),
        _ => return PrefixOverride::default(),
    };
    PrefixOverride {
        ignored: 1,
        rejection,
        ..PrefixOverride::default()
    }
}
