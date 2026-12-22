//! ISA-006. Classic PowerPC, embedded Book E and server profiles have
//! different resources. The ABI is a separate input to address resolution.
use super::{CpuNote, DecodeStatus, Endian, Sample, bytes, word};

pub(super) const BAT4: CpuNote = CpuNote {
    entry: "PPC-MPC755-IBAT4U",
    comment: "MPC755: IBAT4U",
};
pub(super) const BAT4_ERRATUM: CpuNote = CpuNote {
    entry: "PPC-MPC755-4",
    comment: "MPC755: IBAT4U, see erratum 4",
};

#[derive(Clone, Copy)]
enum Profile {
    Mpc755 { pvr: Option<u32>, high_bat: bool },
    BookE32,
    Server64V207b,
    Server64V31c,
}

#[derive(Debug, PartialEq)]
enum Form {
    ReadSpr(u16),
    LoadDouble,
    PrefixedAdd,
    Relative { delta: i32, link: bool },
    LinkRegister,
    CountRegister,
}

fn sample(input: &[u8], order: Endian, profile: Profile) -> Sample<'_, Form> {
    let Some(row) = input.first_chunk::<4>() else {
        return Sample::raw(input, DecodeStatus::Truncated);
    };
    let instruction = word(row, order);
    match instruction {
        // The Power ISA 3.1 example starts at a 64-byte boundary. Only
        // this reviewed PADDI pair has a reading. Preserve other suffixes.
        prefix if prefix >> 26 == 1 && matches!(profile, Profile::Server64V31c) => {
            let Some(pair) = input.first_chunk::<8>() else {
                return Sample::raw(input, DecodeStatus::Truncated);
            };
            if prefix == 0x0600_0001 && pair[4..] == bytes(0x3864_0000, order) {
                Sample::known(pair, Form::PrefixedAdd, None)
            } else {
                Sample::raw(pair, DecodeStatus::Unknown)
            }
        }
        // XFX form. The two 5-bit halves of the SPR number are exchanged.
        value if value & 0xfc00_07ff == 0x7c00_02a6 => {
            let spr = (((value >> 16) & 31) | ((value >> 6) & 0x3e0)) as u16;
            let note = match (spr, profile) {
                (
                    560,
                    Profile::Mpc755 {
                        pvr: Some(0x0008_3100 | 0x0008_3101),
                        high_bat: true,
                    },
                ) => Some(BAT4_ERRATUM),
                (
                    560,
                    Profile::Mpc755 {
                        pvr: Some(0x0008_3200),
                        high_bat: true,
                    },
                ) => Some(BAT4),
                _ => None,
            };
            Sample::known(row, Form::ReadSpr(spr), note)
        }
        value
            if value & 0xfc00_0003 == 0xe800_0000
                && matches!(profile, Profile::Server64V207b | Profile::Server64V31c) =>
        {
            Sample::known(row, Form::LoadDouble, None)
        }
        // Only relative I-form B/BL. The displacement includes two zeros.
        value if value & 0xfc00_0002 == 0x4800_0000 => {
            let delta = (((value & 0x03ff_fffc) << 6) as i32) >> 6;
            Sample::known(
                row,
                Form::Relative {
                    delta,
                    link: value & 1 != 0,
                },
                None,
            )
        }
        0x4e80_0020 => Sample::known(row, Form::LinkRegister, None),
        0x4e80_0420 => Sample::known(row, Form::CountRegister, None),
        _ => Sample::raw(row, DecodeStatus::Unknown),
    }
}

#[derive(Clone, Copy)]
enum Location {
    Code,
    ElfV1Descriptor,
}

// A statically computed destination is useful only at a known code address.
// Leave descriptor interpretation and mapping to their own format checks.
fn direct(row: &Sample<'_, Form>, pc: u64, location: Location) -> Option<u64> {
    if !matches!(location, Location::Code) {
        return None;
    }
    let Form::Relative { delta, .. } = row.reading.as_ref().ok()? else {
        return None;
    };
    pc.checked_add_signed(i64::from(*delta))
}

#[test]
fn the_implementation_alias_is_narrower_than_the_spr_encoding() {
    // mfspr r3,560. Both storage orders are synthetic inputs.
    for (order, row) in [
        (Endian::Big, [0x7c, 0x70, 0x8a, 0xa6]),
        (Endian::Little, [0xa6, 0x8a, 0x70, 0x7c]),
    ] {
        let model = |pvr, high_bat| Profile::Mpc755 { pvr, high_bat };
        for (profile, note) in [
            (model(Some(0x0008_3100), true), Some(BAT4_ERRATUM)),
            (model(Some(0x0008_3101), true), Some(BAT4_ERRATUM)),
            (model(Some(0x0008_3200), true), Some(BAT4)),
            (model(None, true), None),
            (model(Some(0x0008_3100), false), None),
            (model(Some(0x0008_0000), true), None),
            (Profile::BookE32, None),
            (Profile::Server64V207b, None),
            (Profile::Server64V31c, None),
        ] {
            assert_eq!(
                sample(&row, order, profile),
                Sample::known(&row, Form::ReadSpr(560), note)
            );
            let lower = bytes(0x7c71_8aa6, order);
            assert_eq!(
                sample(&lower, order, profile),
                Sample::known(&lower, Form::ReadSpr(561), None)
            );
            for neighbor in [0x7c70_8ba6, 0x7c70_8aa7] {
                let other = bytes(neighbor, order);
                assert_eq!(
                    sample(&other, order, profile),
                    Sample::raw(&other, DecodeStatus::Unknown)
                );
            }
        }
    }
}

#[test]
fn the_doubleword_sample_preserves_exactly_one_complete_word() {
    for order in [Endian::Big, Endian::Little] {
        let load = bytes(0xe864_0000, order);
        let pair = [load, bytes(0x4e80_0020, order)].concat();
        for server in [Profile::Server64V207b, Profile::Server64V31c] {
            for len in 0..4 {
                let short = &pair[..len];
                assert_eq!(
                    sample(short, order, server),
                    Sample::raw(short, DecodeStatus::Truncated)
                );
            }
            assert_eq!(
                sample(&pair, order, server),
                Sample::known(&load, Form::LoadDouble, None)
            );
        }
        assert_eq!(
            sample(&pair, order, Profile::BookE32),
            Sample::raw(&load, DecodeStatus::Unknown)
        );
    }
}

#[test]
fn the_prefix_needs_the_new_server_profile_and_a_complete_suffix() {
    for order in [Endian::Big, Endian::Little] {
        let prefix = bytes(0x0600_0001, order);
        let suffix = bytes(0x3864_0000, order);
        let following = bytes(0x4e80_0020, order);
        let mut input = [prefix, suffix, following].concat();
        for old in [Profile::BookE32, Profile::Server64V207b] {
            assert_eq!(
                sample(&input, order, old),
                Sample::raw(&prefix, DecodeStatus::Unknown)
            );
        }
        let new = Profile::Server64V31c;
        for len in 4..8 {
            assert_eq!(
                sample(&input[..len], order, new),
                Sample::raw(&input[..len], DecodeStatus::Truncated)
            );
        }
        let add = sample(&input, order, new);
        assert_eq!(add, Sample::known(&input[..8], Form::PrefixedAdd, None));
        assert_eq!(
            sample(&input[add.bytes.len()..], order, new),
            Sample::known(&following, Form::LinkRegister, None)
        );
        input[4..8].copy_from_slice(&following);
        assert_eq!(
            sample(&input, order, new),
            Sample::raw(&input[..8], DecodeStatus::Unknown)
        );
    }
}

#[test]
fn linking_and_register_branches_do_not_turn_descriptors_into_code_addresses() {
    for order in [Endian::Big, Endian::Little] {
        let server = Profile::Server64V207b;
        for (code, delta, link) in [
            (0x4800_0008, 8, false),
            (0x4800_0009, 8, true),
            (0x4bff_fff8, -8, false),
        ] {
            let row = bytes(code, order);
            let result = sample(&row, order, server);
            assert_eq!(
                result,
                Sample::known(&row, Form::Relative { delta, link }, None)
            );
            assert_eq!(
                direct(&result, 0x1000, Location::Code),
                Some(if delta > 0 { 0x1008 } else { 0xff8 })
            );
            assert_eq!(direct(&result, 0x1000, Location::ElfV1Descriptor), None);
            let edge = if delta > 0 { u64::MAX - 3 } else { 0 };
            assert_eq!(direct(&result, edge, Location::Code), None);
        }
        for (code, form) in [
            (0x4e80_0020, Form::LinkRegister),
            (0x4e80_0420, Form::CountRegister),
        ] {
            let row = bytes(code, order);
            let result = sample(&row, order, server);
            assert_eq!(result, Sample::known(&row, form, None));
            assert_eq!(direct(&result, 0x1000, Location::Code), None);
        }
    }
}
