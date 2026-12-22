//! ISA-008. Static conformance examples for one standard wide constant,
//! short and long unconditional jumps, and an exit. Never load a program.
use super::{CpuNote, DecodeStatus, Sample};
use hiewbie_core::formats::Endian;

pub(super) const LONG_JUMP: CpuNote = CpuNote {
    entry: "BPF-JA32",
    comment: "JA32: signed immediate in slots",
};

#[derive(Clone, Copy)]
enum Platform {
    Linux516,
    Rfc9669,
    ClassicBpf,
}

#[derive(Clone, Copy)]
struct Profile {
    platform: Platform,
    llvm_cpu: u8,
    gotol: bool,
    order: Endian,
}

#[derive(Debug, PartialEq)]
enum Form {
    Constant { register: u8, value: u64 },
    Relative(i32),
    Exit,
}

const V4: Profile = Profile {
    platform: Platform::Rfc9669,
    llvm_cpu: 4,
    gotol: true,
    order: Endian::Little,
};

fn sample(bytes: &[u8], profile: Profile) -> Sample<'_, Form> {
    let Some(slot) = bytes.first_chunk::<8>() else {
        return Sample::raw(bytes, DecodeStatus::Truncated);
    };
    if matches!(profile.platform, Platform::ClassicBpf) {
        return Sample::raw(slot, DecodeStatus::Unsupported);
    }
    let [op, regs, a, b, c, d, e, f] = *slot;
    let (src, dst, offset) = match profile.order {
        Endian::Little => (regs >> 4, regs & 15, i16::from_le_bytes([a, b])),
        Endian::Big => (regs & 15, regs >> 4, i16::from_be_bytes([a, b])),
    };
    let word = |bytes| match profile.order {
        Endian::Little => u32::from_le_bytes(bytes),
        Endian::Big => u32::from_be_bytes(bytes),
    };
    let imm = word([c, d, e, f]);
    match op {
        0xb7 if src == 0 && dst < 10 && offset == 0 => {
            let value = i64::from(imm as i32) as u64;
            Sample::known(
                slot,
                Form::Constant {
                    register: dst,
                    value,
                },
                None,
            )
        }
        0x18 => {
            let Some(pair) = bytes.first_chunk::<16>() else {
                return Sample::raw(bytes, DecodeStatus::Truncated);
            };
            // Only literal loads into writable registers. Other src values
            // can denote platform-specific objects. Keep the two-slot span.
            if src != 0 || dst >= 10 || offset != 0 || pair[8..12] != [0; 4] {
                return Sample::raw(pair, DecodeStatus::Unknown);
            }
            let high = word(pair[12..].try_into().unwrap());
            let value = u64::from(imm) | (u64::from(high) << 32);
            Sample::known(
                pair,
                Form::Constant {
                    register: dst,
                    value,
                },
                None,
            )
        }
        0x05 if regs == 0 && imm == 0 => {
            Sample::known(slot, Form::Relative(i32::from(offset)), None)
        }
        0x06 if regs == 0
            && offset == 0
            && matches!(profile.platform, Platform::Rfc9669)
            && profile.llvm_cpu == 4
            && profile.gotol =>
        {
            Sample::known(slot, Form::Relative(imm as i32), Some(LONG_JUMP))
        }
        0x95 if slot[1..] == [0; 7] => Sample::known(slot, Form::Exit, None),
        _ => Sample::raw(slot, DecodeStatus::Unknown),
    }
}

// Byte offset within this fixture only. Distances are relative to the next
// 8-byte slot. Require both the source and destination to start a known row.
fn destination(program: &[u8], origin: usize, profile: Profile) -> Option<usize> {
    let mut at = 0;
    let mut starts = Vec::new();
    let mut target = None;
    while at < program.len() {
        let row = sample(&program[at..], profile);
        let form = row.reading.ok()?;
        starts.push(at);
        if at == origin
            && let Form::Relative(delta) = form
        {
            target = at
                .checked_add(8)?
                .checked_add_signed(isize::try_from(delta).ok()?.checked_mul(8)?);
        }
        at += row.bytes.len();
    }
    target.filter(|offset| starts.contains(offset))
}

#[test]
fn the_long_jump_needs_both_the_platform_and_the_feature() {
    let long = [0x06, 0, 0, 0, 0xfe, 0xff, 0xff, 0xff];
    assert_eq!(
        sample(&long, V4),
        Sample::known(&long, Form::Relative(-2), Some(LONG_JUMP))
    );
    for inactive in [
        Profile { llvm_cpu: 3, ..V4 },
        Profile { gotol: false, ..V4 },
        Profile {
            platform: Platform::Linux516,
            ..V4
        },
    ] {
        assert_eq!(
            sample(&long, inactive),
            Sample::raw(&long, DecodeStatus::Unknown)
        );
    }
    let classic = Profile {
        platform: Platform::ClassicBpf,
        ..V4
    };
    assert_eq!(
        sample(&long, classic),
        Sample::raw(&long, DecodeStatus::Unsupported)
    );
    for field in [0, 1, 2] {
        let mut neighbor = long;
        neighbor[field] += 1;
        assert_eq!(
            sample(&neighbor, V4),
            Sample::raw(&neighbor, DecodeStatus::Unknown)
        );
    }
}

#[test]
fn unreachable_slots_do_not_produce_file_destinations() {
    // At slot zero a delta of -2 underflows. Positive deltas point beyond
    // this single complete slot, even if part of the next slot is present.
    for delta in [i32::MIN, -2, 0, 1, i32::MAX] {
        let mut bytes = [0; 15];
        bytes[0] = 0x06;
        bytes[4..8].copy_from_slice(&delta.to_le_bytes());
        assert_eq!(destination(&bytes[..8], 0, V4), None);
        assert_eq!(destination(&bytes, 0, V4), None);
    }
}

#[test]
fn mov64_sign_extends_one_slot_only() {
    // MOV64 r3, -2 immediately followed by EXIT.
    let bytes = [
        0xb7, 3, 0, 0, 0xfe, 0xff, 0xff, 0xff, 0x95, 0, 0, 0, 0, 0, 0, 0,
    ];
    assert_eq!(
        sample(&bytes, V4),
        Sample::known(
            &bytes[..8],
            Form::Constant {
                register: 3,
                value: u64::MAX - 1
            },
            None
        )
    );
    assert_eq!(
        sample(&bytes[8..], V4),
        Sample::known(&bytes[8..], Form::Exit, None)
    );
}

#[test]
fn wide_constants_and_continuation_slots_preserve_boundaries() {
    for (profile, short, wide, long) in [
        (
            V4,
            [5, 0, 2, 0, 0, 0, 0, 0],
            [
                0x18, 3, 0, 0, 0x88, 0x77, 0x66, 0x55, 0, 0, 0, 0, 0x44, 0x33, 0x22, 0x11,
            ],
            [6, 0, 0, 0, 0xfd, 0xff, 0xff, 0xff],
        ),
        (
            Profile {
                order: Endian::Big,
                ..V4
            },
            [5, 0, 0, 2, 0, 0, 0, 0],
            [
                0x18, 0x30, 0, 0, 0x55, 0x66, 0x77, 0x88, 0, 0, 0, 0, 0x11, 0x22, 0x33, 0x44,
            ],
            [6, 0, 0, 0, 0xff, 0xff, 0xff, 0xfd],
        ),
    ] {
        let exit = [0x95, 0, 0, 0, 0, 0, 0, 0];
        let mut program = [&short[..], &wide, &long, &exit].concat();
        assert_eq!(
            sample(&program, profile),
            Sample::known(&short, Form::Relative(2), None)
        );
        assert_eq!(
            sample(&program[8..], profile),
            Sample::known(
                &wide,
                Form::Constant {
                    register: 3,
                    value: 0x1122_3344_5566_7788,
                },
                None
            )
        );
        assert_eq!(destination(&program, 0, profile), Some(24));
        assert_eq!(destination(&program, 24, profile), Some(8));
        assert_eq!(destination(&program, 16, profile), None);
        let (off, imm) = if profile.order == Endian::Little {
            (2, 28)
        } else {
            (3, 31)
        };
        program[off] = 1;
        program[imm] = 0xfe;
        assert_eq!(destination(&program, 0, profile), None);
        assert_eq!(destination(&program, 24, profile), None);
        program[off] = 8;
        program[imm] = 0xf0;
        assert_eq!(destination(&program, 0, profile), None);
        assert_eq!(destination(&program, 24, profile), None);
        for size in 1..16 {
            let prefix = &wide[..size];
            assert_eq!(
                sample(prefix, profile),
                Sample::raw(prefix, DecodeStatus::Truncated)
            );
        }
        for index in [1, 8, 9, 10] {
            let mut other = wide;
            other[index] |= if index == 1 && profile.order == Endian::Little {
                16
            } else {
                1
            };
            assert_eq!(
                sample(&other, profile),
                Sample::raw(&other, DecodeStatus::Unknown)
            );
        }
    }
}
