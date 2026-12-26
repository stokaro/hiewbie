//! Instruction boundaries and spellings observed in HIEW 8.63.

use iced_x86::{
    Code, ConstantOffsets, Decoder, DecoderError, DecoderOptions, EncodingKind, Instruction,
    Mnemonic, OpKind, Register,
};

use super::{DecodeMode, DecodeStatus, InstructionProfile, MAX_INSTRUCTION_BYTES, opcode_start};

pub(super) struct FixedRow {
    pub length: usize,
    pub status: DecodeStatus,
    mnemonic: &'static str,
    pub operands: Option<(&'static str, &'static str)>,
}

impl FixedRow {
    fn literal(length: usize, mnemonic: &'static str, status: DecodeStatus) -> Self {
        Self {
            length,
            status,
            mnemonic,
            operands: None,
        }
    }

    pub(super) fn text(&self) -> String {
        match self.operands {
            Some((destination, source)) => format!("{} {destination},{source}", self.mnemonic),
            None => self.mnemonic.to_owned(),
        }
    }
}

pub(super) fn fixed_row(bytes: &[u8], profile: InstructionProfile) -> Option<FixedRow> {
    if !profile.hiew_x86 {
        return None;
    }
    let bytes = &bytes[..bytes.len().min(MAX_INSTRUCTION_BYTES)];
    let long = profile.mode == DecodeMode::X86_64;
    let start = opcode_start(bytes, profile.mode).unwrap_or(bytes.len());
    let (prefixes, opcode) = bytes.split_at(start);
    if long
        && let Some(rex) = prefixes.iter().position(|byte| matches!(byte, 0x40..=0x4f))
        && let Some(&next) = prefixes.get(rex + 1)
    {
        // A REX byte followed by another prefix terminates the observed row.
        // The second prefix itself is the displayed opcode.
        let (text, status) = match next {
            0x26 | 0x2e | 0x36 | 0x3e | 0x40..=0x4f | 0x64 | 0x65 => {
                ("#UD(64)", DecodeStatus::InvalidEncoding)
            }
            _ if active_lock(&prefixes[..rex]) => ("#UD(lock)", DecodeStatus::InvalidEncoding),
            0xf0 => ("lock", DecodeStatus::Decoded),
            0xf2 => ("repne", DecodeStatus::Decoded),
            0xf3 => ("repe", DecodeStatus::Decoded),
            _ => ("#UD", DecodeStatus::InvalidEncoding),
        };
        return Some(FixedRow::literal(rex + 2, text, status));
    }
    if let [0x0f, operation @ 0x20..=0x26, tail @ ..] = opcode {
        return special_register_move(prefixes, *operation, tail.first().copied(), long);
    }
    let &first = opcode.first()?;
    let legacy_mod_error = matches!(opcode, [0x62, 0xc0..=0xff, ..])
        || (profile.mode == DecodeMode::X86_16 && matches!(opcode, [0xc4 | 0xc5, 0xc0..=0xff, ..]));

    let (length, reason) = if long
        && matches!(
            first,
            0x06 | 0x07
                | 0x0e
                | 0x16
                | 0x17
                | 0x1e
                | 0x1f
                | 0x27
                | 0x2f
                | 0x37
                | 0x3f
                | 0x60..=0x62
                | 0x82
                | 0x9a
                | 0xce
                | 0xd4..=0xd6
                | 0xea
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
            .or_else(|| x87_rejection(opcode, prefixes, profile.mode))
            .or_else(|| system_rejection(opcode, prefixes, profile.mode))
            .or_else(|| legacy_extension_rejection(opcode, prefixes, profile.mode))
            .or_else(|| segment_rejection(opcode, prefixes, profile.mode))
            .or_else(|| {
                (profile.mode != DecodeMode::X86_16)
                    .then(|| wide_rejection(opcode, prefixes, long))
                    .flatten()
            })
            .or_else(|| lock_rejection(opcode, prefixes, profile.mode))?
    };
    Some(FixedRow::literal(
        start + length,
        reason,
        DecodeStatus::InvalidEncoding,
    ))
}

fn special_register_move(
    prefixes: &[u8],
    operation: u8,
    modrm: Option<u8>,
    long: bool,
) -> Option<FixedRow> {
    const GPR32: [&str; 8] = ["eax", "ecx", "edx", "ebx", "esp", "ebp", "esi", "edi"];
    const GPR64: [&str; 16] = [
        "rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12",
        "r13", "r14", "r15",
    ];
    const CR: [&str; 8] = ["cr0", "CR1", "cr2", "cr3", "cr4", "CR5", "CR6", "CR7"];
    const DR: [&str; 8] = ["dr0", "dr1", "dr2", "dr3", "DR4", "DR5", "DR6", "dr7"];
    const TR: [&str; 8] = ["TR0", "TR1", "TR2", "TR3", "TR4", "TR5", "tr6", "tr7"];

    let control = matches!(operation, 0x20 | 0x22);
    let lock = active_lock(prefixes);
    let extended_control = !long && control && lock;
    let diagnostic = if lock && !extended_control {
        Some("#UD(lock)")
    } else {
        (operation == 0x25).then_some("#UD")
    };
    if let Some(text) = diagnostic {
        return Some(FixedRow::literal(
            prefixes.len() + 2,
            text,
            DecodeStatus::InvalidEncoding,
        ));
    }

    // The compatibility row always reads register operands. The ModR/M mode
    // bits do not consume SIB or displacement bytes.
    let modrm = modrm?;
    let rex = prefixes
        .last()
        .copied()
        .filter(|byte| matches!(byte, 0x40..=0x4f));
    let rex = if long { rex.unwrap_or(0) } else { 0 };
    let extend_special = rex & 4 != 0;
    let selector = usize::from((modrm >> 3) & 7);
    let general = modrm & 7;
    let gpr = if long {
        GPR64[usize::from(general | ((rex & 1) << 3))]
    } else {
        GPR32[usize::from(general)]
    };
    let (special, status) = match operation {
        0x20 | 0x22 if extended_control || extend_special => {
            if selector == 0 {
                ("cr8", DecodeStatus::Decoded)
            } else {
                ("CR?", DecodeStatus::InvalidEncoding)
            }
        }
        0x20 | 0x22 => (
            CR[selector],
            if matches!(selector, 0 | 2..=4) {
                DecodeStatus::Decoded
            } else {
                DecodeStatus::InvalidEncoding
            },
        ),
        0x21 | 0x23 => (
            DR[selector],
            if extend_special {
                DecodeStatus::InvalidEncoding
            } else {
                DecodeStatus::Decoded
            },
        ),
        _ => (
            TR[selector],
            if long {
                DecodeStatus::InvalidForMode
            } else if selector < 3 {
                DecodeStatus::InvalidEncoding
            } else {
                DecodeStatus::Decoded
            },
        ),
    };
    let operands = if matches!(operation, 0x20 | 0x21 | 0x24) {
        (gpr, special)
    } else {
        (special, gpr)
    };
    Some(FixedRow {
        length: prefixes.len() + 3,
        status,
        mnemonic: "mov",
        operands: Some(operands),
    })
}

pub(super) fn reserved_3dnow(
    bytes: &[u8],
    address: u64,
    profile: InstructionProfile,
    length: usize,
    error: DecoderError,
) -> Option<(Instruction, ConstantOffsets)> {
    if !profile.hiew_x86
        || error != DecoderError::InvalidInstruction
        || length > MAX_INSTRUCTION_BYTES
    {
        return None;
    }
    let row = bytes.get(..length)?;
    let start = opcode_start(row, profile.mode)?;
    if !matches!(&row[start..], [0x0f, 0x0f, _, _, ..]) {
        return None;
    }
    // The decoder consumed the complete ModR/M, address and selector. Change
    // only the selector in scratch bytes to recover the common operand layout.
    let mut scratch = [0; MAX_INSTRUCTION_BYTES];
    scratch[..length].copy_from_slice(row);
    scratch[length - 1] = 0x9e; // PFADD uses the same operand layout.
    let mut probe = Decoder::with_ip(
        profile.mode.bitness(),
        &scratch[..length],
        address,
        DecoderOptions::NONE,
    );
    let operands = probe.decode();
    (!operands.is_invalid() && operands.len() == length)
        .then(|| (operands, probe.get_constant_offsets(&operands)))
}

pub(super) fn d3now_unknown_source(
    bytes: &[u8],
    decoded: &Instruction,
    profile: InstructionProfile,
) -> bool {
    profile.hiew_x86
        && profile.mode == DecodeMode::X86_64
        && decoded.encoding() == EncodingKind::D3NOW
        && decoded.op1_kind() == OpKind::Register
        && opcode_start(bytes, profile.mode)
            .and_then(|start| start.checked_sub(1))
            .is_some_and(|rex| bytes[rex] & 0xf1 == 0x41)
}

fn x87_rejection(
    opcode: &[u8],
    prefixes: &[u8],
    mode: DecodeMode,
) -> Option<(usize, &'static str)> {
    let &[escape @ 0xd8..=0xdf, modrm, ..] = opcode else {
        return None;
    };
    if active_lock(prefixes) {
        return Some((1, "#UD(lock)"));
    }
    // The register forms are complete after ModR/M. Memory forms can still
    // need SIB or displacement bytes, so classify their reserved selectors
    // directly and preserve truncation for valid selectors.
    let invalid = if modrm >= 0xc0 {
        // HIEW rejects the historical FNSETPM encoding.
        (escape, modrm) == (0xdb, 0xe4)
            || Decoder::new(mode.bitness(), &opcode[..2], DecoderOptions::NONE)
                .decode()
                .is_invalid()
    } else {
        matches!(
            (escape, (modrm >> 3) & 7),
            (0xd9, 1) | (0xdb, 4 | 6) | (0xdd, 5)
        )
    };
    invalid.then_some((2, "#UD"))
}

/// A VEX prefix the backend cannot decode. HIEW 8.63 shows the prefix and the
/// opcode as one rejected row: `#UD(32)` or `#UD(64)` for a C4 opcode map
/// outside 1-3, and `#UD` for an undefined opcode in a valid map. Outside
/// 64-bit mode C4 and C5 are VEX only before a register-form ModR/M byte.
fn undecoded_vex(bytes: &[u8], mode: DecodeMode) -> Option<(usize, &'static str)> {
    let long = match mode {
        DecodeMode::X86_64 => true,
        DecodeMode::X86_32 => false,
        _ => return None,
    };
    let (length, reason) = match *bytes {
        [0xc4, payload, _, _, ..] if long || payload >= 0xc0 => (
            4,
            match (payload & 0x1f, long) {
                (1..=3, _) => "#UD",
                (_, true) => "#UD(64)",
                (_, false) => "#UD(32)",
            },
        ),
        [0xc5, payload, _, ..] if long || payload >= 0xc0 => (3, "#UD"),
        _ => return None,
    };
    Some((length, reason))
}

/// The row of an opcode that the architecture does not define: its length and
/// its mark. The backend gives no instruction for these bytes.
pub(super) fn rejected_opcode(bytes: &[u8], mode: DecodeMode) -> Option<(usize, &'static str)> {
    let profile = InstructionProfile {
        mode,
        hiew_x86: true,
        cpu: None,
        arm_revision: None,
    };
    fixed_row(bytes, profile)
        .filter(|row| row.status == DecodeStatus::InvalidEncoding)
        .map(|row| (row.length, row.mnemonic))
        .or_else(|| undecoded_vex(bytes, mode))
        .or_else(|| undefined_opcode(bytes, mode))
}

/// An opcode that the backend does not decode. HIEW 8.63 shows the prefixes
/// and the whole opcode as one rejected row, and `#UD(mod)` for a register in
/// the place of a memory operand. The reserved selectors of `0F 00` also
/// consume ModR/M. An active LOCK goes before the other reasons and leaves
/// ModR/M to the next row.
fn undefined_opcode(bytes: &[u8], mode: DecodeMode) -> Option<(usize, &'static str)> {
    let start = opcode_start(bytes, mode)?;
    let lock = active_lock(&bytes[..start]);
    let (length, reason) = match bytes[start..] {
        [0x8d, 0xc0..=0xff, ..] => (1, "#UD(mod)"),
        [0x0f, 0xb2 | 0xb4 | 0xb5 | 0xc3, 0xc0..=0xff, ..] => (2, "#UD(mod)"),
        [0x0f, 0x00, _, ..] if lock => (2, "#UD"),
        [0x0f, 0x00 | 0x38 | 0x3a, _, ..] => (3, "#UD"),
        [0x0f, 0x01..=0x37 | 0x39 | 0x3b..=0xff, ..] => (2, "#UD"),
        _ => return None,
    };
    Some((start + length, if lock { "#UD(lock)" } else { reason }))
}

/// A move with a segment register that does not exist, or into CS. HIEW 8.63
/// shows the whole instruction as one rejected row.
fn segment_rejection(
    opcode: &[u8],
    prefixes: &[u8],
    mode: DecodeMode,
) -> Option<(usize, &'static str)> {
    let &[operation @ (0x8c | 0x8e), modrm, ..] = opcode else {
        return None;
    };
    match (modrm >> 3) & 7 {
        1 if operation == 0x8e => {}
        6 | 7 => {}
        _ => return None,
    }
    if active_lock(prefixes) {
        return Some((1, "#UD(lock)"));
    }
    // The same move of ES has the length.
    let mut probe = [0; MAX_INSTRUCTION_BYTES];
    let probe = &mut probe[..prefixes.len() + opcode.len()];
    probe[..prefixes.len()].copy_from_slice(prefixes);
    probe[prefixes.len()..].copy_from_slice(opcode);
    probe[prefixes.len() + 1] &= !0x38;
    let decoded = Decoder::new(mode.bitness(), probe, DecoderOptions::NONE).decode();
    (!decoded.is_invalid()).then(|| (decoded.len() - prefixes.len(), "#UD(reg)"))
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

pub(super) fn decoder_bytes<'a>(
    bytes: &'a [u8],
    profile: InstructionProfile,
    scratch: &'a mut [u8; MAX_INSTRUCTION_BYTES],
) -> (&'a [u8], PrefixOverride) {
    if !profile.hiew_x86 {
        return (bytes, PrefixOverride::default());
    }
    if let Some(waiting_code) = waiting_code(bytes, profile.mode) {
        return (
            &bytes[1..],
            PrefixOverride {
                ignored: 1,
                waiting_code: Some(waiting_code),
                ..PrefixOverride::default()
            },
        );
    }
    if !bytes.iter().any(|byte| {
        matches!(
            byte,
            0x0d | 0x18..=0x1f
                | 0x2a
                | 0x37
                | 0x77..=0x79
                | 0xae
                | 0xc3..=0xc5
                | 0xc7
                | 0xd6
                | 0xd7
                | 0xf0
                | 0xf7
        )
    }) {
        return (bytes, PrefixOverride::default());
    }
    let Some(start) = opcode_start(bytes, profile.mode) else {
        return (bytes, PrefixOverride::default());
    };
    let (prefixes, opcode) = bytes.split_at(start);
    if let [0x0f, operation @ (0x0d | 0x18..=0x1f), modrm, ..] = opcode
        && (*operation != 0x18 || modrm & 0x20 != 0)
    {
        // HIEW uses a single r/m operand for these hints. Decode the
        // address form as NOP /0 while preserving the original row bytes.
        let mnemonic = (*operation == 0x0d).then_some("prefetch");
        let operand = modrm & 0xc7;
        if *operation != 0x1f || operand != *modrm {
            scratch[..bytes.len()].copy_from_slice(bytes);
            scratch[start + 1] = 0x1f;
            scratch[start + 2] = operand;
            return (
                &scratch[..bytes.len()],
                PrefixOverride {
                    mnemonic,
                    ..PrefixOverride::default()
                },
            );
        }
    }
    if let [0x0f, operation @ (0x78 | 0x79), modrm, ..] = opcode
        && prefixes.contains(&0x66)
    {
        // HIEW reads both EXTRQ operands through the register form. For
        // the immediate form, it ignores the group selector as well.
        let mask = if *operation == 0x78 { 7 } else { 0x3f };
        let register = 0xc0 | (modrm & mask);
        if register != *modrm {
            scratch[..bytes.len()].copy_from_slice(bytes);
            scratch[start + 2] = register;
            return (&scratch[..bytes.len()], PrefixOverride::default());
        }
    }
    if matches!(opcode, [0x0f, 0x38, 0x2a, 0xc0..=0xff, ..]) && prefixes.contains(&0x66) {
        // HIEW displays the register-only MOVNTDQA form. PCMPEQQ has
        // the same prefix and XMM selectors and accepts register sources.
        scratch[..bytes.len()].copy_from_slice(bytes);
        scratch[start + 2] = 0x29;
        return (&scratch[..bytes.len()], PrefixOverride::default());
    }
    if let [0x0f, 0xae, modrm, ..] = opcode {
        if *modrm >= 0xe8
            && prefixes
                .iter()
                .all(|prefix| matches!(prefix, 0x66 | 0xf2 | 0xf3))
        {
            // The original bytes retain their prefixes and display the legacy fence.
            return (
                opcode,
                PrefixOverride {
                    ignored: start,
                    ..PrefixOverride::default()
                },
            );
        }
        if *modrm < 0xc0 {
            let selector = (modrm >> 3) & 7;
            if selector != 6
                && prefixes
                    .iter()
                    .any(|byte| matches!(byte, 0x66 | 0xf2 | 0xf3))
            {
                // Keep the legacy address layout. XSAVE and XRSTOR consume
                // the complete operand before reporting the prefix error.
                let (bytes, ignored) = compact_prefixes(bytes, start, scratch, |_, byte| {
                    byte != 0x66 && !lock_or_rep(byte)
                });
                return (
                    bytes,
                    PrefixOverride {
                        ignored,
                        rejection: matches!(selector, 4 | 5).then_some("#UD()"),
                        ..PrefixOverride::default()
                    },
                );
            }
        }
    }
    if let [0x0f, 0xc7, modrm, ..] = opcode
        && let Ok(rule) = group_nine_prefixes(prefixes, *modrm)
    {
        let keep = |index, byte| {
            if profile.mode == DecodeMode::X86_64 && matches!(byte, 0x40..=0x4f) {
                return index + 1 == start;
            }
            if byte == 0x66 || lock_or_rep(byte) {
                return match rule {
                    GroupNinePrefixes::OperandSize => byte == 0x66,
                    GroupNinePrefixes::Selector(selector) => selector == Some(index),
                };
            }
            true
        };
        if prefixes.iter().enumerate().all(|(i, &b)| keep(i, b)) {
            return (bytes, PrefixOverride::default());
        }
        let (bytes, ignored) = compact_prefixes(bytes, start, scratch, keep);
        return (
            bytes,
            PrefixOverride {
                ignored,
                ..PrefixOverride::default()
            },
        );
    }
    if matches!(opcode, [0x0f, 0x37 | 0x77, ..] | [0x0f, 0xc3, 0..=0xbf, ..])
        && prefixes
            .iter()
            .any(|byte| matches!(byte, 0x66 | 0xf2 | 0xf3))
    {
        // HIEW ignores the mandatory prefixes before GETSEC, EMMS and MOVNTI.
        let (bytes, ignored) = compact_prefixes(bytes, start, scratch, |_, byte| {
            byte != 0x66 && !lock_or_rep(byte)
        });
        return (
            bytes,
            PrefixOverride {
                ignored,
                ..PrefixOverride::default()
            },
        );
    }
    let repeated = prefixes.iter().any(|byte| matches!(byte, 0xf2 | 0xf3));
    if let [
        0x0f,
        operation @ (0xc5 | 0xd6 | 0xd7 | 0xf7),
        modrm @ 0..=0xbf,
        ..,
    ] = opcode
        && (*operation != 0xd6 || repeated)
    {
        // PEXTRW, MOVDQ2Q, MOVQ2DQ, PMOVMSKB and MASKMOVQ use a register even
        // for a memory ModR/M.
        scratch[..bytes.len()].copy_from_slice(bytes);
        scratch[start + 2] = modrm | 0xc0;
        return (&scratch[..bytes.len()], PrefixOverride::default());
    }
    if profile.mode != DecodeMode::X86_16
        && let Some((index, replacement)) =
            vex_decoder_override(opcode, profile.mode == DecodeMode::X86_64)
    {
        // Change only the decoder input. The inspected bytes and their
        // addresses still come from the original encoding.
        scratch[..bytes.len()].copy_from_slice(bytes);
        scratch[start + index] = replacement;
        return (&scratch[..bytes.len()], PrefixOverride::default());
    }
    if !prefixes.contains(&0xf0) {
        return (bytes, PrefixOverride::default());
    }
    let Some(&repeat @ (0xf2 | 0xf3)) = prefixes.iter().rfind(|&&byte| lock_or_rep(byte)) else {
        return (
            bytes,
            PrefixOverride {
                display_only_lock: legacy_locked_source(opcode),
                ..PrefixOverride::default()
            },
        );
    };
    // The later repeat prefix supersedes LOCK. Keep every prefix position
    // and the original next IP by repeating that prefix in the scratch copy.
    scratch[..bytes.len()].copy_from_slice(bytes);
    for byte in &mut scratch[..start] {
        if *byte == 0xf0 {
            *byte = repeat;
        }
    }
    (&scratch[..bytes.len()], PrefixOverride::default())
}

fn compact_prefixes<'a>(
    bytes: &[u8],
    opcode_start: usize,
    scratch: &'a mut [u8; MAX_INSTRUCTION_BYTES],
    keep: impl Fn(usize, u8) -> bool,
) -> (&'a [u8], usize) {
    // Keep the opcode and operand positions so the decoder's shifted IP
    // still yields the original instruction end and RIP-relative target.
    scratch[opcode_start..bytes.len()].copy_from_slice(&bytes[opcode_start..]);
    let mut start = opcode_start;
    for (index, &byte) in bytes[..opcode_start].iter().enumerate().rev() {
        if keep(index, byte) {
            start -= 1;
            scratch[start] = byte;
        }
    }
    (&scratch[start..bytes.len()], start)
}

fn vex_decoder_override(opcode: &[u8], long: bool) -> Option<(usize, u8)> {
    match opcode {
        // HIEW ignores VEX.W on this VEXTRACTF128 form.
        [0xc4, map, flags, 0x19, ..]
            if (long || map & 0xc0 == 0xc0) && map & 0x1f == 3 && flags & 0x87 == 0x85 =>
        {
            Some((2, flags & 0x7f))
        }
        // HIEW ignores VEX.vvvv on the 128-bit VPMOVZXBW.
        [0xc4, map, flags, 0x30, ..]
            if (long || map & 0xc0 == 0xc0)
                && map & 0x1f == 2
                && flags & 0x87 == 1
                && flags & 0x78 != 0x78 =>
        {
            Some((2, flags | 0x78))
        }
        // The reference ignores VEX.vvvv on the 128-bit VAESKEYGENASSIST.
        [0xc4, map, flags, 0xdf, ..]
            if (long || map & 0xc0 == 0xc0)
                && map & 0x1f == 3
                && flags & 7 == 1
                && flags & 0x78 != 0x78 =>
        {
            Some((2, flags | 0x78))
        }
        // Older VPEXTRW forms consume ModR/M and the immediately following index.
        [0xc5, flags, 0xc5, modrm @ 0..=0xbf, ..]
            if (long || flags & 0xc0 == 0xc0) && flags & 0x7f == 0x79 =>
        {
            Some((3, modrm | 0xc0))
        }
        [0xc4, map, flags, 0xc5, modrm @ 0..=0xbf, ..]
            if (long || map & 0xc0 == 0xc0) && map & 0x1f == 1 && flags & 0x7f == 0x79 =>
        {
            Some((4, modrm | 0xc0))
        }
        // VMOVMSKPS/PD use the r/m field as a register in the reference,
        // even when mod would ordinarily introduce address bytes.
        [0xc5, flags, 0x50, modrm @ 0..=0xbf, ..]
            if (long || flags & 0xc0 == 0xc0) && matches!(flags & 0x7b, 0x78 | 0x79) =>
        {
            Some((3, modrm | 0xc0))
        }
        [0xc4, map, flags, 0x50, modrm @ 0..=0xbf, ..]
            if (long || map & 0xc0 == 0xc0)
                && map & 0x1f == 1
                && matches!(flags & 0x7b, 0x78 | 0x79) =>
        {
            Some((4, modrm | 0xc0))
        }
        _ => None,
    }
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
        && bytes[..start]
            .iter()
            .any(|byte| matches!(byte, 0xf0 | 0xf2))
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

fn system_rejection(
    opcode: &[u8],
    prefixes: &[u8],
    mode: DecodeMode,
) -> Option<(usize, &'static str)> {
    let &[0x0f, group @ (0x01 | 0xae), modrm, ..] = opcode else {
        return None;
    };
    let mandatory = prefixes
        .iter()
        .rfind(|&&byte| matches!(byte, 0x66 | 0xf2 | 0xf3));

    // The observed unprefixed SWAPGS reports its mode before its LOCK error.
    if group == 0x01 && modrm == 0xf8 && mandatory.is_none() {
        match mode {
            DecodeMode::X86_16 => return Some((2, "#UD(16)")),
            DecodeMode::X86_32 => return Some((2, "#UD(32)")),
            _ => {}
        }
    }
    if active_lock(prefixes) {
        return Some((2, "#UD(lock)"));
    }

    let selector = (modrm >> 3) & 7;
    let invalid = match (group, modrm) {
        // Reserved memory forms leave the address bytes for the next row.
        (0x01, 0x00..=0xbf) => selector == 5,
        (0xae, 0x00..=0xbf) => selector == 6,
        // SMSW and LMSW have register operands and accept operand-size prefixes.
        (0x01, 0xe0..=0xe7 | 0xf0..=0xf7) => false,
        (0x01, 0xc1..=0xc4 | 0xc8 | 0xc9 | 0xd0 | 0xd1 | 0xd8..=0xdf | 0xf8 | 0xf9) => {
            mandatory.is_some()
        }
        // The F3 FSGSBASE forms and newer encodings are outside this profile.
        (0xae, 0xe8..=0xff) => false,
        _ => true,
    };
    invalid.then_some((3, "#UD"))
}

fn legacy_extension_rejection(
    opcode: &[u8],
    prefixes: &[u8],
    mode: DecodeMode,
) -> Option<(usize, &'static str)> {
    let mandatory = prefixes
        .iter()
        .rfind(|&&byte| matches!(byte, 0x66 | 0xf2 | 0xf3));
    let group_one = prefixes.iter().rfind(|&&byte| lock_or_rep(byte)).copied();
    match opcode {
        [0x0f, 0x0d | 0x18..=0x1f, ..] if group_one == Some(0xf0) => Some((2, "#UD(lock)")),
        [0x0f, 0x18, 0xc0..=0xff, ..] => Some((3, "#UD")),
        // UD0 and the VIA PadLock groups.
        [0x0f, 0xa6 | 0xa7 | 0xff, ..] if !active_lock(prefixes) => Some((2, "#UD")),
        [0x0f, operation @ 0x71..=0x73, modrm, ..]
            if matches!(mandatory, None | Some(&0x66))
                && !active_lock(prefixes)
                && !valid_packed_shift_group(*operation, *modrm, mandatory.is_some()) =>
        {
            Some((2, "#UD"))
        }
        [0x0f, 0xc7, modrm, ..] => group_nine_prefixes(prefixes, *modrm)
            .err()
            .map(|reason| (2, reason)),
        [0x0f, 0xb8, ..] if !matches!(group_one, Some(0xf0 | 0xf3)) => Some((2, "#UD")),
        [0x0f, 0xbd, ..] if group_one == Some(0xf2) => Some((2, "#UD")),
        [0x0f, 0x0f, ..] if active_lock(prefixes) => Some((2, "#UD(lock)")),
        [0x0f, 0x05 | 0x07, ..] if mode != DecodeMode::X86_64 => Some((
            2,
            if mode == DecodeMode::X86_16 {
                "#UD(16)"
            } else {
                "#UD(32)"
            },
        )),
        [0x0f, 0x78 | 0x79, ..] => match group_one {
            Some(0xf0) => Some((2, "#UD(lock)")),
            Some(0xf2 | 0xf3) => Some((2, "#UD")),
            _ => None,
        },
        [0x0f, 0x38, operation @ 0x80..=0x82, ..] => match group_one {
            Some(0xf0) => Some((3, "#UD(lock)")),
            // HIEW 8.63 supports INVEPT and INVVPID with 66 and a memory
            // operand. INVPCID stays an opcode-only rejection in this profile.
            Some(_) => Some((3, "#UD")),
            None if *operation == 0x82 || !prefixes.contains(&0x66) => Some((3, "#UD")),
            None if matches!(opcode.get(3), Some(0xc0..=0xff)) => Some((3, "#UD(mod)")),
            None => None,
        },
        [0x0f, 0x38, 0xf0 | 0xf1, ..] => match group_one {
            Some(0xf0) => Some((3, "#UD(lock)")),
            Some(0xf3) => Some((3, "#UD")),
            // F2 selects CRC32. The two MOVBE forms require memory and
            // leave a rejected register ModR/M for the next row.
            None if matches!(opcode.get(3), Some(0xc0..=0xff)) => Some((3, "#UD(mod)")),
            _ => None,
        },
        // These legacy SIMD instructions reject repeat and LOCK before
        // ModR/M. SSSE3 packed operations and PALIGNR also have MMX forms.
        [0x0f, map, operation, ..]
            if legacy_simd_map(*map, *operation)
                || matches!(
                    (*map, *operation),
                    (0x38, 0x00..=0x0b | 0x1c..=0x1e)
                        | (0x3a, 0x08..=0x0b | 0x0f | 0x40..=0x42)
                ) =>
        {
            match group_one {
                Some(0xf0) => Some((3, "#UD(lock)")),
                Some(_) => Some((3, "#UD")),
                None if mandatory != Some(&0x66)
                    && !matches!((*map, *operation), (0x38, 0x00..=0x0b | 0x1c..=0x1e) | (0x3a, 0x0f)) =>
                {
                    Some((3, "#UD"))
                }
                None => None,
            }
        }
        [0x0f, 0x3a, 0x14..=0x17 | 0x20..=0x22 | 0x60..=0x63, ..]
            if mandatory != Some(&0x66) && !active_lock(prefixes) =>
        {
            Some((3, "#UD"))
        }
        // HIEW 8.63 stops before ModR/M for these SHA and ADX opcode groups,
        // including their measured prefix and selector variants.
        [0x0f, 0x38, 0xc8..=0xcf | 0xf6, ..] | [0x0f, 0x3a, 0xcb..=0xcd, ..] => Some((
            3,
            if active_lock(prefixes) {
                "#UD(lock)"
            } else {
                "#UD"
            },
        )),
        _ => None,
    }
}

fn legacy_simd_map(map: u8, operation: u8) -> bool {
    matches!(
        (map, operation),
        (
            0x38,
            0x10 | 0x14 | 0x15 | 0x17 | 0x20..=0x25 | 0x28..=0x2b
                | 0x30..=0x35 | 0x37..=0x41 | 0xdb..=0xdf
        ) | (0x3a, 0x44 | 0xdf)
    )
}

pub(super) fn shows_legacy_simd_cs(bytes: &[u8], mode: DecodeMode) -> bool {
    opcode_start(bytes, mode).is_some_and(|start| {
        matches!(&bytes[start..], [0x0f, map, operation, ..] if legacy_simd_map(*map, *operation))
    })
}

enum GroupNinePrefixes {
    OperandSize,
    Selector(Option<usize>),
}

fn group_nine_prefixes(prefixes: &[u8], modrm: u8) -> Result<GroupNinePrefixes, &'static str> {
    let operand_size = prefixes.iter().rposition(|&byte| byte == 0x66);
    let group_one = prefixes.iter().rposition(|&byte| lock_or_rep(byte));
    let selector = (modrm >> 3) & 7;
    let register = modrm >= 0xc0;
    let group_one_byte = group_one.map(|index| prefixes[index]);
    if group_one_byte == Some(0xf0) {
        return if !register && selector == 1 && operand_size.is_none() {
            Ok(GroupNinePrefixes::Selector(group_one))
        } else {
            Err("#UD(lock)")
        };
    }
    match (register, selector) {
        (true, 6 | 7) => Ok(GroupNinePrefixes::OperandSize),
        (false, 1) if group_one.is_none() && operand_size.is_none() => {
            Ok(GroupNinePrefixes::Selector(None))
        }
        (false, 6) if group_one_byte != Some(0xf2) => {
            Ok(GroupNinePrefixes::Selector(group_one.or(operand_size)))
        }
        (false, 7) => Ok(GroupNinePrefixes::Selector(None)),
        _ => Err("#UD"),
    }
}

fn valid_packed_shift_group(operation: u8, modrm: u8, xmm: bool) -> bool {
    modrm >= 0xc0
        && match (operation, (modrm >> 3) & 7) {
            (_, 2 | 6) | (0x71 | 0x72, 4) => true,
            (0x73, 3 | 7) => xmm,
            _ => false,
        }
}

fn wide_rejection(opcode: &[u8], prefixes: &[u8], long: bool) -> Option<(usize, &'static str)> {
    match opcode {
        [0xc5, flags, ..] if long || flags & 0xc0 == 0xc0 => {
            vex_rejection(opcode, prefixes, 1, *flags, 2, long)
        }
        [0xc4, map, flags, ..] if long || map & 0xc0 == 0xc0 => {
            vex_rejection(opcode, prefixes, map & 0x1f, *flags, 3, long)
        }
        _ => None,
    }
}

fn vex_rejection(
    opcode: &[u8],
    prefixes: &[u8],
    map: u8,
    flags: u8,
    header: usize,
    long: bool,
) -> Option<(usize, &'static str)> {
    if prefixes
        .iter()
        .any(|&byte| matches!(byte, 0x40..=0x4f | 0x66 | 0xf0 | 0xf2 | 0xf3))
    {
        return Some((header, "#UD()"));
    }
    let operation = *opcode.get(header)?;
    if map == 1 && matches!(operation, 0x77 | 0xae) {
        return vex_control_rejection(operation, flags, header, opcode.get(header + 1));
    }
    let mandatory = flags & 3;
    let wide_vector = flags & 4 != 0;
    let vex_w = header == 3 && flags & 0x80 != 0;
    if map == 1
        && (0x71..=0x73).contains(&operation)
        && mandatory == 1
        && let Some(&modrm) = opcode.get(header + 1)
        && !valid_packed_shift_group(operation, modrm, true)
    {
        // HIEW checks the VEX group selector and MOD before the vector width.
        return Some((header + 2, "#UD"));
    }
    // Preserve the validated 128-bit forms and opcode neighbors. The
    // unavailable forms below stop at the opcode, before the ModR/M byte.
    let reason = match (map, operation, mandatory) {
        (1, 0x71..=0x73, 0 | 2 | 3) => Some("#UD"),
        (2, 0x18..=0x1a | 0x2a | 0x2c..=0x2f, _) => {
            vex_memory_rejection(operation, flags, opcode.get(header + 1))
        }
        (2, 0x1b, _) | (2, 0x30, 0 | 2 | 3) => Some("#UD"),
        (2, 0x30, 1) if vex_w => Some("#UD(vex.W)"),
        (2, 0x30, 1) if wide_vector => Some("#UD(vex.L)"),
        (2, 0x0c..=0x0f | 0x17, 0 | 2 | 3) | (3, 0x04..=0x06 | 0x18 | 0x19, 0 | 2 | 3) => {
            Some("#UD")
        }
        (2, 0x0c..=0x0f, 1) | (3, 0x04..=0x06 | 0x18, 1) if vex_w => Some("#UD(vex.W)"),
        (3, 0x06 | 0x18 | 0x19, 1) if !wide_vector => Some("#UD(vex.L)"),
        // HIEW stops at the opcode for an invalid FMA3 prefix or neighboring selector.
        (2, 0x96..=0x9f | 0xa6..=0xaf | 0xb6..=0xbf, 0 | 2 | 3)
        | (2, 0x94 | 0x95 | 0xa4 | 0xa5 | 0xb4 | 0xb5, 1) => Some("#UD"),
        (2, 0x13 | 0x36 | 0x58 | 0x59 | 0x8c, 1)
        | (3, 0x00 | 0x02 | 0x1d | 0x46 | 0x68, 1)
        // The observed BMI map entries stop at the opcode for every pp value.
        | (2, 0xf2 | 0xf3 | 0xf5..=0xf7, _)
        | (3, 0xf0, _) => Some("#UD"),
        (3, 0x60..=0x63, 0 | 2 | 3) => Some("#UD"),
        (3, 0x60..=0x63, 1) if flags & 0x78 != 0x78 => Some("#UD(vex.vvvv)"),
        (3, 0x60..=0x63, 1) if wide_vector => Some("#UD(vex.L)"),
        _ => vex_lane_rejection(map, operation, flags, vex_w, long)
            .or_else(|| vex_arithmetic_rejection(map, operation, flags))
            .or_else(|| {
                (map == 1)
                    .then(|| {
                        vex_move_conversion_rejection(
                            operation,
                            flags,
                            vex_w && !long,
                            opcode.get(header + 1),
                        )
                    })
                    .flatten()
            }),
    }?;
    Some((header + 1, reason))
}

fn vex_memory_rejection(operation: u8, flags: u8, modrm: Option<&u8>) -> Option<&'static str> {
    // The HIEW AVX profile checks the VEX fields before the memory form.
    // Register-source broadcasts added by AVX2 reach the portable decoder.
    if flags & 3 != 1 {
        return Some("#UD");
    }
    if matches!(operation, 0x18..=0x1a | 0x2a) && flags & 0x78 != 0x78 {
        return Some("#UD(vex.vvvv)");
    }
    if operation != 0x2a && flags & 0x80 != 0 {
        return Some("#UD(vex.W)");
    }
    let wide_vector = flags & 4 != 0;
    if matches!(
        (operation, wide_vector),
        (0x19 | 0x1a, false) | (0x2a, true)
    ) {
        return Some("#UD(vex.L)");
    }
    matches!(modrm, Some(0xc0..=0xff)).then_some("#UD(mod)")
}

fn vex_control_rejection(
    operation: u8,
    flags: u8,
    header: usize,
    modrm: Option<&u8>,
) -> Option<(usize, &'static str)> {
    let opcode_end = header + 1;
    if flags & 3 != 0 {
        return Some((opcode_end, "#UD"));
    }
    if operation == 0xae {
        let &modrm = modrm?;
        // The MXCSR group checks the selector and addressing mode before
        // vvvv or L. A rejected selector consumes ModR/M and stops there.
        if modrm >= 0xc0 || !matches!((modrm >> 3) & 7, 2 | 3) {
            return Some((opcode_end + 1, "#UD"));
        }
    }
    if flags & 0x78 != 0x78 {
        Some((opcode_end, "#UD(vex.vvvv)"))
    } else if operation == 0xae && flags & 4 != 0 {
        Some((opcode_end, "#UD(vex.L)"))
    } else {
        None
    }
}

fn vex_lane_rejection(
    map: u8,
    operation: u8,
    flags: u8,
    vex_w: bool,
    long: bool,
) -> Option<&'static str> {
    let mandatory = flags & 3;
    let wide_vector = flags & 4 != 0;
    let has_vvvv_operand = flags & 0x78 != 0x78;
    match (map, operation, mandatory) {
        (1, 0xc4 | 0xc5, 0 | 2 | 3) | (3, 0x14..=0x17 | 0x20..=0x22 | 0x4a..=0x4c, 0 | 2 | 3) => {
            Some("#UD")
        }
        (1, 0xc5, 1) | (3, 0x14..=0x17 | 0x20 | 0x22, 1) if vex_w && !long => Some("#UD(32)"),
        (3, 0x4a..=0x4c, 1) if vex_w => Some("#UD(vex.W)"),
        (1, 0xc5, 1) | (3, 0x14..=0x17, 1) if has_vvvv_operand => Some("#UD(vex.vvvv)"),
        (1, 0xc4 | 0xc5, 1) | (3, 0x14..=0x17 | 0x20..=0x22 | 0x4c, 1) if wide_vector => {
            Some("#UD(vex.L)")
        }
        _ => None,
    }
}

fn vex_arithmetic_rejection(map: u8, operation: u8, flags: u8) -> Option<&'static str> {
    let mandatory = flags & 3;
    let wide_vector = flags & 4 != 0;
    let has_vvvv_operand = flags & 0x78 != 0x78;
    match (map, operation, mandatory) {
        (1, 0x2e | 0x2f | 0x54..=0x57, 2 | 3)
        | (1, 0x52 | 0x53, 1 | 3)
        | (1, 0x7c | 0x7d | 0xd0, 0 | 2)
        | (2, 0xdb..=0xdf, 0 | 2 | 3)
        | (3, 0xdf, 0 | 2 | 3) => Some("#UD"),
        (1, 0x2e | 0x2f | 0x51, 0 | 1) | (1, 0x52 | 0x53, 0) | (2, 0xdb, 1) if has_vvvv_operand => {
            Some("#UD(vex.vvvv)")
        }
        (2, 0xdb..=0xdf, 1) | (3, 0xdf, 1) if wide_vector => Some("#UD(vex.L)"),
        (_, _, 1) if wide_vector && vex_packed_integer(map, operation) => Some("#UD(vex.L)"),
        _ => None,
    }
}

fn vex_packed_integer(map: u8, operation: u8) -> bool {
    matches!(
        (map, operation),
        (
            1,
            0x63 | 0x6d | 0x71..=0x73 | 0xd1..=0xd5 | 0xd8 | 0xdc | 0xe0..=0xe2 | 0xe4 | 0xe5
                | 0xe8 | 0xec | 0xef | 0xf1..=0xf6 | 0xf8..=0xfe
        ) | (
            2,
            0x00 | 0x03 | 0x04 | 0x07 | 0x08 | 0x1c..=0x1e | 0x21 | 0x28 | 0x29
                | 0x2b | 0x32 | 0x37 | 0x38 | 0x3f..=0x41
        )
    )
}

fn vex_move_conversion_rejection(
    operation: u8,
    flags: u8,
    wide_gpr_in_32_bit_mode: bool,
    modrm: Option<&u8>,
) -> Option<&'static str> {
    let mandatory = flags & 3;
    let wide_vector = flags & 4 != 0;
    let has_vvvv_operand = flags & 0x78 != 0x78;
    match (operation, mandatory) {
        (0x13 | 0x16 | 0x17, 3)
        | (0x13 | 0x17 | 0x2b | 0x50, 2)
        | (0x2b | 0x50 | 0x5b, 3)
        | (0x2a | 0x2c | 0x2d, 0 | 1)
        | (0x6e | 0x7e | 0xe6, 0)
        | (0x6e, 2 | 3)
        | (0x7e, 3) => Some("#UD"),
        (0x2a | 0x2c | 0x2d, 2 | 3) | (0x50, 0 | 1) | (0x6e | 0x7e, 1)
            if wide_gpr_in_32_bit_mode =>
        {
            Some("#UD(32)")
        }
        (0x12 | 0x13 | 0x16 | 0x17, 0 | 1) | (0x6e | 0x7e, 1) if wide_vector => Some("#UD(vex.L)"),
        (0x12, 2 | 3) | (0x16, 2) | (0x10 | 0x11 | 0x13 | 0x17 | 0x2b | 0x50, 0 | 1)
            if has_vvvv_operand =>
        {
            Some("#UD(vex.vvvv)")
        }
        (0x12 | 0x16, 1) | (0x13 | 0x17 | 0x2b, 0 | 1) if matches!(modrm, Some(0xc0..=0xff)) => {
            Some("#UD(mod)")
        }
        _ => None,
    }
}

pub(super) fn display_instruction(
    decoded: Instruction,
    profile: InstructionProfile,
    bytes: &[u8],
) -> Instruction {
    if !profile.hiew_x86 {
        return decoded;
    }
    let mut displayed = decoded;
    match decoded.code() {
        Code::Tzcnt_r16_rm16 => displayed.set_code(Code::Bsf_r16_rm16),
        Code::Tzcnt_r32_rm32 => displayed.set_code(Code::Bsf_r32_rm32),
        Code::Tzcnt_r64_rm64 => displayed.set_code(Code::Bsf_r64_rm64),
        Code::Clflushopt_m8 => displayed.set_code(Code::Clflush_m8),
        Code::Wbnoinvd => displayed.set_code(Code::Wbinvd),
        // The formatter spells `66 90` as an exchange of AX with itself.
        Code::Nopw if profile.mode != DecodeMode::X86_16 => displayed.set_code(Code::Nopd),
        Code::Nopd if profile.mode == DecodeMode::X86_16 => displayed.set_code(Code::Nopw),
        Code::Pcmpeqq_xmm_xmmm128
            if opcode_start(bytes, profile.mode)
                .is_some_and(|start| matches!(&bytes[start..], [0x0f, 0x38, 0x2a, ..])) =>
        {
            displayed.set_code(Code::Movntdqa_xmm_m128);
        }
        // The observed comparison names use only the predicate field.
        // Keep the original immediate for byte spans and metadata.
        Code::Cmpps_xmm_xmmm128_imm8
        | Code::Cmppd_xmm_xmmm128_imm8
        | Code::Cmpss_xmm_xmmm32_imm8
        | Code::Cmpsd_xmm_xmmm64_imm8 => displayed.set_immediate8(decoded.immediate8() & 7),
        Code::VEX_Vcmpps_xmm_xmm_xmmm128_imm8
        | Code::VEX_Vcmpps_ymm_ymm_ymmm256_imm8
        | Code::VEX_Vcmppd_xmm_xmm_xmmm128_imm8
        | Code::VEX_Vcmppd_ymm_ymm_ymmm256_imm8
        | Code::VEX_Vcmpss_xmm_xmm_xmmm32_imm8
        | Code::VEX_Vcmpsd_xmm_xmm_xmmm64_imm8 => {
            displayed.set_immediate8(decoded.immediate8() & 31);
        }
        Code::Movbe_r16_m16
        | Code::Movbe_m16_r16
        | Code::Movbe_r32_m32
        | Code::Movbe_m32_r32
        | Code::Movbe_r64_m64
        | Code::Movbe_m64_r64 => display_movbe_width(&mut displayed, profile.mode, bytes),
        _ if matches!(
            decoded.mnemonic(),
            Mnemonic::Vmaskmovps | Mnemonic::Vmaskmovpd
        ) && decoded.op0_kind() == OpKind::Memory =>
        {
            // HIEW prints data before mask on the store forms.
            displayed.set_op1_register(decoded.op2_register());
            displayed.set_op2_register(decoded.op1_register());
        }
        _ => {}
    }
    if profile.mode == DecodeMode::X86_32
        && let Some(start) = opcode_start(bytes, profile.mode)
        && let [0xc4, map, flags, 0x71..=0x73, modrm @ 0xc0..=0xff, ..] = &bytes[start..]
        && map & 0x1f == 1
        && displayed.op0_register().is_xmm()
        && displayed.op1_register().is_xmm()
    {
        // The observed 32-bit view uses the full VEX.vvvv destination and
        // the VEX.B-extended register source for these immediate shifts.
        let destination = usize::from((!flags >> 3) & 15);
        let source = usize::from((modrm & 7) | ((!map & 0x20) >> 2));
        if let (Ok(destination), Ok(source)) = (
            Register::try_from(Register::XMM0 as usize + destination),
            Register::try_from(Register::XMM0 as usize + source),
        ) {
            displayed.set_op0_register(destination);
            displayed.set_op1_register(source);
        }
    }
    displayed
}

pub(super) fn wide_mask_destination(
    bytes: &[u8],
    decoded: &Instruction,
    profile: InstructionProfile,
) -> Option<Register> {
    // HIEW displays the wide destination when VEX.W is set. The Intel
    // formatter uses the architectural 32-bit spelling for the whole family.
    (profile.hiew_x86
        && profile.mode == DecodeMode::X86_64
        && matches!(
            decoded.mnemonic(),
            Mnemonic::Vmovmskps | Mnemonic::Vmovmskpd
        )
        && opcode_start(bytes, profile.mode)
            .is_some_and(|start| matches!(&bytes[start..], [0xc4, _, 0x80..=0xff, ..])))
    .then(|| decoded.op0_register().full_register())
}

/// The register operands of the forms where HIEW 8.63 shows another width than
/// the formatter: the encoded source of a segment register move, and the
/// 16-bit selector of LAR and LSL.
pub(super) fn selector_operands(
    decoded: &Instruction,
    profile: InstructionProfile,
) -> Option<(Register, Register)> {
    if !profile.hiew_x86 || decoded.op1_kind() != OpKind::Register {
        return None;
    }
    let source = decoded.op1_register();
    let source = match decoded.code() {
        Code::Mov_Sreg_r32m16 | Code::Mov_Sreg_r64m16 => source,
        Code::Lar_r32_r32m16
        | Code::Lsl_r32_r32m16
        | Code::Lar_r64_r64m16
        | Code::Lsl_r64_r64m16 => {
            Register::try_from(Register::AX as usize + source.number()).ok()?
        }
        _ => return None,
    };
    Some((decoded.op0_register(), source))
}

fn display_movbe_width(displayed: &mut Instruction, mode: DecodeMode, bytes: &[u8]) {
    // HIEW uses a 32-bit default operand width for MOVBE in its 16-bit view.
    let (code, operand, use_word) = match (mode, displayed.code()) {
        (DecodeMode::X86_16, Code::Movbe_r16_m16) => (Code::Movbe_r32_m32, 0, false),
        (DecodeMode::X86_16, Code::Movbe_m16_r16) => (Code::Movbe_m32_r32, 1, false),
        (DecodeMode::X86_16, Code::Movbe_r32_m32) => (Code::Movbe_r16_m16, 0, true),
        (DecodeMode::X86_16, Code::Movbe_m32_r32) => (Code::Movbe_m16_r16, 1, true),
        // The observed long-mode MOVBE display gives 66 priority over REX.W.
        (DecodeMode::X86_64, code @ (Code::Movbe_r64_m64 | Code::Movbe_m64_r64))
            if opcode_start(bytes, mode).is_some_and(|start| bytes[..start].contains(&0x66)) =>
        {
            if code == Code::Movbe_r64_m64 {
                (Code::Movbe_r16_m16, 0, true)
            } else {
                (Code::Movbe_m16_r16, 1, true)
            }
        }
        _ => return,
    };
    let original = displayed.op_register(operand);
    let register = if use_word {
        let Ok(word) = Register::try_from(Register::AX as usize + original.number()) else {
            return;
        };
        word
    } else {
        original.full_register32()
    };
    displayed.set_code(code);
    displayed.set_op_register(operand, register);
}

#[derive(Default)]
pub(super) struct PrefixOverride {
    pub ignored: usize,
    pub rejection: Option<&'static str>,
    pub display_only_lock: bool,
    pub waiting_code: Option<Code>,
    pub mnemonic: Option<&'static str>,
}

fn waiting_code(bytes: &[u8], mode: DecodeMode) -> Option<Code> {
    // HIEW joins WAIT only with an immediately adjacent, complete no-wait form.
    if !matches!(bytes, [0x9b, 0xd9 | 0xdb | 0xdd | 0xdf, _, ..]) {
        return None;
    }
    let decoded = Decoder::new(mode.bitness(), &bytes[1..], DecoderOptions::NONE).decode();
    Some(match decoded.code() {
        Code::Fnstenv_m14byte => Code::Fstenv_m14byte,
        Code::Fnstenv_m28byte => Code::Fstenv_m28byte,
        Code::Fnstcw_m2byte => Code::Fstcw_m2byte,
        Code::Fnclex => Code::Fclex,
        Code::Fninit => Code::Finit,
        Code::Fnsave_m94byte => Code::Fsave_m94byte,
        Code::Fnsave_m108byte => Code::Fsave_m108byte,
        Code::Fnstsw_m2byte => Code::Fstsw_m2byte,
        Code::Fnstsw_AX => Code::Fstsw_AX,
        _ => return None,
    })
}
