//! Arm core notes in the shared CPU catalog; docs/cpu-encodings.md lists
//! the sources, affected and unaffected profiles, and unresolved cases.
//!
//! Entries match raw encodings, so a backend change cannot add or drop a
//! note silently. A note never changes the text, bytes, length, status or
//! branch and operand metadata of its row.

use crate::instructions::{
    ArmCore, ArmPart, CpuNote, CpuProfile, DecodeStatus, DecodedInstruction, Endian,
};

/// Cortex-A9 erratum 751480: present in all r0, r1 and r2 revisions.
const A9_751480: CpuNote = CpuNote {
    entry: "A9-751480",
    comment: "LDREXcc monitor risk",
};
/// Cortex-A53 erratum 843419: present in r0p0 to r0p4.
const A53_843419: CpuNote = CpuNote {
    entry: "A53-843419",
    comment: "843419 ADRP risk",
};
/// Cortex-A710 erratum 2054223: present in r0p0, r1p0 and r2p0.
const A710_2054223: CpuNote = CpuNote {
    entry: "A710-2054223",
    comment: "TSB trace risk",
};
const NOP_WITHOUT_PAUTH: CpuNote = CpuNote {
    entry: "A64-PAUTH-HINT",
    comment: "NOP without PAuth",
};
const NOP_WITHOUT_BTI: CpuNote = CpuNote {
    entry: "A64-BTI-HINT",
    comment: "NOP without BTI",
};

fn core(cpu: Option<CpuProfile>, part: ArmPart) -> Option<ArmCore> {
    match cpu {
        Some(CpuProfile::Arm(core)) if core.part == part => Some(core),
        _ => None,
    }
}

/// `conditional` is true only for a Thumb row whose IT condition is known
/// and is not AL. A32 rows carry their condition in the word.
pub(super) fn qualify_arm32(
    row: &mut DecodedInstruction,
    cpu: Option<CpuProfile>,
    thumb: bool,
    endian: Endian,
    conditional: bool,
) {
    let Some(a9) = core(cpu, ArmPart::CortexA9) else {
        return;
    };
    if row.status != DecodeStatus::Decoded || a9.variant > 2 {
        return;
    }
    let Ok(&[b0, b1, b2, b3]) = <&[u8; 4]>::try_from(row.bytes()) else {
        return;
    };
    let ldrex_cc = if thumb {
        let halfword = |pair: [u8; 2]| match endian {
            Endian::Little => u16::from_le_bytes(pair),
            Endian::Big => u16::from_be_bytes(pair),
        };
        let (first, second) = (halfword([b0, b1]), halfword([b2, b3]));
        // LDREX T1 is E85n tFii; inside an IT block it takes the block's condition.
        conditional && first & 0xfff0 == 0xe850 && second & 0x0f00 == 0x0f00
    } else {
        let word = match endian {
            Endian::Little => u32::from_le_bytes([b0, b1, b2, b3]),
            Endian::Big => u32::from_be_bytes([b0, b1, b2, b3]),
        };
        // LDREX A1 is cond 0001 1001 Rn Rt 1111 1001 1111.
        word & 0x0ff0_0fff == 0x0190_0f9f && !matches!(word >> 28, 0xe | 0xf)
    };
    if ldrex_cc {
        row.cpu_note = Some(A9_751480);
    }
}

/// A64 instructions are little-endian in every image.
pub(super) fn qualify_a64(row: &mut DecodedInstruction, cpu: Option<CpuProfile>) {
    let Some(CpuProfile::Arm(core)) = cpu else {
        return;
    };
    if row.status != DecodeStatus::Decoded {
        return;
    }
    let Ok(&word) = <&[u8; 4]>::try_from(row.bytes()) else {
        return;
    };
    let word = u32::from_le_bytes(word);
    // HINT #imm is 1101 0101 0000 0011 0010 imm7 1 1111.
    let hint = (word & 0xffff_f01f == 0xd503_201f).then_some((word >> 5) & 0x7f);
    let note = match core.part {
        ArmPart::CortexA53 => match hint {
            // Armv8.0-A has neither extension; these hints execute as NOP.
            Some(7 | 8 | 10 | 12 | 14 | 24..=31) => Some(NOP_WITHOUT_PAUTH),
            Some(32 | 34 | 36 | 38) => Some(NOP_WITHOUT_BTI),
            Some(_) => None,
            None => {
                let page_end = matches!(row.address.get() & 0xfff, 0xff8 | 0xffc);
                (core.variant == 0
                    && core.revision <= 4
                    && word & 0x9f00_0000 == 0x9000_0000
                    && page_end)
                    .then_some(A53_843419)
            }
        },
        ArmPart::CortexA710 => (hint == Some(18)
            && matches!((core.variant, core.revision), (0 | 1 | 2, 0)))
        .then_some(A710_2054223),
        ArmPart::CortexA9 => None,
    };
    if note.is_some() {
        row.cpu_note = note;
    }
}
