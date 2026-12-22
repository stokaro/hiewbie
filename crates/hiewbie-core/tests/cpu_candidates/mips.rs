//! ISA-005. A small corpus with a known instruction start, ISA and width.
//! These examples do not select a mode from bytes or from the build host.
use super::{CpuNote, DecodeStatus, Endian, Sample, bytes, word};

pub(super) const COMPACT: CpuNote = CpuNote {
    entry: "MIPS-R6-BEQC",
    comment: "R6 compact branch, no delay slot",
};
pub(super) const SHIFT: CpuNote = CpuNote {
    entry: "MIPS-R4K-28",
    comment: "R4000 #28: shift follows DIV",
};

#[derive(Clone, Copy)]
enum Classic {
    Mips32R2,
    Mips32R6,
    Mips64R6,
    MipsIII {
        r4000_pc_sc: bool,
        prid: Option<u32>,
    },
}

#[derive(Debug, PartialEq)]
enum Form {
    AddImmediate,
    Branch { displacement: i32, delay_slot: bool },
    ShiftRight32,
    Move16,
}

fn classic<'a>(
    input: &'a [u8],
    order: Endian,
    profile: Classic,
    previous: Option<&[u8; 4]>,
) -> Sample<'a, Form> {
    let Some(row) = input.first_chunk::<4>() else {
        return Sample::raw(input, DecodeStatus::Truncated);
    };
    let instruction = word(row, order);
    let opcode = instruction >> 26;
    let rs = (instruction >> 21) & 31;
    let rt = (instruction >> 16) & 31;
    // Signed displacement in bytes from PC + 4. No address map here.
    let displacement = i32::from(instruction as i16) * 4;
    match (opcode, profile) {
        (8, Classic::Mips32R2 | Classic::MipsIII { .. }) => {
            Sample::known(row, Form::AddImmediate, None)
        }
        (8, Classic::Mips32R6 | Classic::Mips64R6) if rs != 0 && rs < rt => Sample::known(
            row,
            Form::Branch {
                displacement,
                delay_slot: false,
            },
            Some(COMPACT),
        ),
        (4, Classic::Mips32R2) => Sample::known(
            row,
            Form::Branch {
                displacement,
                delay_slot: true,
            },
            None,
        ),
        (0, Classic::MipsIII { r4000_pc_sc, prid }) if instruction & 0xffe0_003f == 0x3f => {
            // Erratum 28 supersedes 16. Qualify only a directly preceding
            // signed word DIV in a known straight-line pair. No timing claim.
            let affected = r4000_pc_sc
                && matches!(prid, Some(0x0422 | 0x0430))
                && previous.is_some_and(|div| word(div, order) & 0xfc00_ffff == 0x1a);
            Sample::known(row, Form::ShiftRight32, affected.then_some(SHIFT))
        }
        _ => Sample::raw(row, DecodeStatus::Unknown),
    }
}

// In microMIPS the first parcel contains the major opcode even in
// little-endian storage. Keep an unrecognized long instruction together.
fn micro(input: &[u8], order: Endian, extension: bool) -> Sample<'_, Form> {
    let Some(parcel) = input.first_chunk::<2>() else {
        return Sample::raw(input, DecodeStatus::Truncated);
    };
    let op = match order {
        Endian::Big => u16::from_be_bytes(*parcel),
        Endian::Little => u16::from_le_bytes(*parcel),
    };
    let len = match (op >> 10) & 7 {
        1..=3 => 2,
        _ => 4,
    };
    let Some(row) = input.get(..len) else {
        return Sample::raw(input, DecodeStatus::Truncated);
    };
    if !extension {
        Sample::raw(row, DecodeStatus::Unsupported)
    } else if op >> 10 == 3 {
        Sample::known(parcel, Form::Move16, None)
    } else {
        Sample::raw(row, DecodeStatus::Unknown)
    }
}

#[test]
fn the_release_controls_pop10_and_delay_slot_interpretation() {
    for order in [Endian::Big, Endian::Little] {
        let row = bytes(0x2043_0002, order); // addi $3,$2,2 or beqc $2,$3,+8
        assert_eq!(
            classic(&row, order, Classic::Mips32R2, None),
            Sample::known(&row, Form::AddImmediate, None)
        );
        for profile in [Classic::Mips32R6, Classic::Mips64R6] {
            assert_eq!(
                classic(&row, order, profile, None),
                Sample::known(
                    &row,
                    Form::Branch {
                        displacement: 8,
                        delay_slot: false
                    },
                    Some(COMPACT)
                )
            );
            // Zero, equal or reversed register numbers select other operations.
            for code in [0x2003_0002, 0x2042_0002, 0x2062_0002, 0x2443_0002] {
                let other = bytes(code, order);
                assert_eq!(
                    classic(&other, order, profile, None),
                    Sample::raw(&other, DecodeStatus::Unknown)
                );
            }
        }
        let beq = bytes(0x1043_fffe, order);
        assert_eq!(
            classic(&beq, order, Classic::Mips32R2, None),
            Sample::known(
                &beq,
                Form::Branch {
                    displacement: -8,
                    delay_slot: true
                },
                None
            )
        );
    }
}

#[test]
fn micro_parcels_are_not_classic_words() {
    for (order, input) in [
        (Endian::Big, [0x0c, 0x43, 0x0c, 0x43]),
        (Endian::Little, [0x43, 0x0c, 0x43, 0x0c]),
    ] {
        let parcel = &input[..2];
        assert_eq!(
            micro(&input, order, true),
            Sample::known(parcel, Form::Move16, None)
        );
        assert_eq!(
            micro(&input, order, false),
            Sample::raw(parcel, DecodeStatus::Unsupported)
        );
        for len in 0..4 {
            let short = &input[..len];
            assert_eq!(
                classic(short, order, Classic::Mips32R2, None),
                Sample::raw(short, DecodeStatus::Truncated)
            );
            if len < 2 {
                assert_eq!(
                    micro(short, order, true),
                    Sample::raw(short, DecodeStatus::Truncated)
                );
            }
        }
    }
}

#[test]
fn a_long_micro_instruction_keeps_both_parcels_in_order() {
    // microMIPS32 ADDIU $2,$3,42 followed by MOVE16 $2,$3. Only MOVE16
    // has a fixture interpretation. Byte order applies per parcel.
    for (order, input) in [
        (Endian::Big, [0x30, 0x43, 0, 42, 0x0c, 0x43]),
        (Endian::Little, [0x43, 0x30, 42, 0, 0x43, 0x0c]),
    ] {
        for end in [2, 3] {
            let short = &input[..end];
            assert_eq!(
                micro(short, order, true),
                Sample::raw(short, DecodeStatus::Truncated)
            );
        }
        let first = micro(&input, order, true);
        assert_eq!(first, Sample::raw(&input[..4], DecodeStatus::Unknown));
        assert_eq!(
            micro(&input[first.bytes.len()..], order, true),
            Sample::known(&input[4..], Form::Move16, None)
        );
    }
}

#[test]
fn the_shift_note_requires_both_the_processor_and_the_preceding_operation() {
    use Classic::MipsIII;
    for order in [Endian::Big, Endian::Little] {
        let div = bytes(0x0043_001a, order);
        let shift = bytes(0x0005_207f, order);
        let ordinary = Sample::known(&shift, Form::ShiftRight32, None);
        for prid in [0x0422, 0x0430] {
            let cpu = MipsIII {
                r4000_pc_sc: true,
                prid: Some(prid),
            };
            assert_eq!(
                classic(&shift, order, cpu, Some(&div)),
                Sample::known(&shift, Form::ShiftRight32, Some(SHIFT))
            );
            assert_eq!(classic(&shift, order, cpu, None), ordinary);
            assert_eq!(
                classic(&shift, order, cpu, Some(&bytes(0, order))),
                ordinary
            );
            let adjacent = bytes(0x0005_207e, order);
            assert_eq!(
                classic(&adjacent, order, cpu, Some(&div)),
                Sample::raw(&adjacent, DecodeStatus::Unknown)
            );
        }
        for (r4000_pc_sc, prid) in [(true, None), (true, Some(0x0440)), (false, Some(0x0422))] {
            let cpu = MipsIII { r4000_pc_sc, prid };
            assert_eq!(classic(&shift, order, cpu, Some(&div)), ordinary);
        }
        assert_eq!(
            classic(&shift, order, Classic::Mips32R2, Some(&div)),
            Sample::raw(&shift, DecodeStatus::Unknown)
        );
    }
}
