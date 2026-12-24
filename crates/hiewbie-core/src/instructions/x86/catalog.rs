//! Version 2 x87 findings. See docs/cpu-encodings.md for source revisions,
//! profile limits and the corrected FXCH selector in Intel SDM 253669-087.

use super::super::{
    CpuNote, CpuProfile, DecodeMode, DecodeStatus, DecodedInstruction, TextBuffer, instruction,
};
use super::opcode_start;

/// Qualify only complete rows. Neither decoder recovery nor the reference scan
/// needs to guess how many bytes an undocumented encoding would consume.
pub(super) fn qualify(row: &mut DecodedInstruction, mode: DecodeMode, cpu: CpuProfile) {
    if row.status != DecodeStatus::Decoded {
        return;
    }
    let bytes = row.bytes();
    let Some(start) = opcode_start(bytes, mode) else {
        return;
    };
    let opcode = &bytes[start..];

    // The HIEW profile may join WAIT to the store. A portable WAIT is its
    // own row. Never treat a register selector or a displacement as the store.
    if cpu == CpuProfile::Intel90672
        && mode == DecodeMode::X86_16
        && let [0xd9 | 0xdd, modrm, ..] = opcode.strip_prefix(&[0x9b]).unwrap_or(opcode)
        && modrm & 0x38 == 0x30
        && *modrm < 0xc0
        && bytes[..start]
            .iter()
            .all(|b| matches!(b, 0x26 | 0x2e | 0x36 | 0x3e | 0x64..=0x67))
    {
        row.cpu_note = Some(CpuNote {
            entry: "ADL001",
            comment: "real/v86 FDP risk",
        });
        return;
    }

    let &[escape, modrm] = opcode else { return };

    // AMD revision guide 55449 erratum 1049 lists these three signatures.
    // The FCOMI and RFLAGS writes before the FCMOV and the internal timing
    // are not visible here, so the note only states a risk.
    if let CpuProfile::Amd(signature) = cpu
        && matches!(signature.raw(), 0x0080_0F11 | 0x0080_0F12 | 0x0080_0F82)
        && start == 0
        && matches!(escape, 0xda | 0xdb)
        && (0xc0..=0xdf).contains(&modrm)
    {
        row.cpu_note = Some(CpuNote {
            entry: "AMD-1049",
            comment: "FCOMI/FCMOV risk",
        });
        return;
    }

    let (entry, mnemonic, comment) = match (escape, modrm & 0xf8) {
        (0xdf, 0xc0) => ("X87-FREE", "ffreep", "Intel free + pop"),
        (0xd9, 0xd8) => ("X87-NCE", "fstpnce", "no stack underflow"),
        (0xdc, 0xd0) => ("X87-COM", "fcom", "Intel reserved alias"),
        (0xdc, 0xd8) | (0xde, 0xd0) => ("X87-COMP", "fcomp", "Intel reserved alias"),
        (0xdd | 0xdf, 0xc8) => ("X87-XCH", "fxch", "Intel reserved alias"),
        (0xdf, 0xd0 | 0xd8) => ("X87-STP", "fstp", "Intel reserved alias"),
        _ => return,
    };
    let verified = cpu == CpuProfile::IntelX87 && start == 0;
    // AMD 24594 Table A-15 marks every one of these cells reserved. That is
    // one AMD entry; no AMD document assigns them an operation today.
    let entry = if matches!(cpu, CpuProfile::AmdX87 | CpuProfile::Amd(_)) {
        "AMD-X87"
    } else {
        entry
    };
    let comment = if verified {
        // Make even an implicit ST(1) explicit. The low three bits select ST(i).
        row.text = format!("{mnemonic} st({})", modrm & 7);
        comment
    } else {
        // The bytes are not unknown. The selected processor leaves their
        // meaning open, so the row keeps them.
        let mut text = TextBuffer::new();
        text.append_bytes(bytes);
        *row = instruction(
            bytes,
            row.address,
            text.finish(),
            DecodeStatus::Unknown,
            None,
        );
        if start != 0 {
            "unverified prefix"
        } else if entry == "AMD-X87" {
            "AMD reserved x87"
        } else {
            "reserved x87"
        }
    };
    row.cpu_note = Some(CpuNote { entry, comment });
}
