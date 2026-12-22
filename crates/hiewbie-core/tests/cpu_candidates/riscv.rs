//! ISA-007. Expected rows for a small ILEN=32 corpus, with explicit inputs.
//! The CPU and CSR values describe an inspection profile, never this host.
use super::{CpuNote, DecodeStatus, Sample};

pub(super) const U74_PAUSE: CpuNote = CpuNote {
    entry: "RV-U74-PAUSE",
    comment: "U74 21G1: pause up to 32 cycles",
};
pub(super) const CIP_1200: CpuNote = CpuNote {
    entry: "RV-CIP-1200",
    comment: "SiFive CIP-1200: address fence",
};

#[derive(Clone, Copy)]
struct Ids {
    vendor: u32,
    arch: u64,
    implementation: u32,
}

const U74_21G1: Ids = Ids {
    vendor: 0x489,
    arch: 0x8000_0000_0000_0007,
    implementation: 0x0421_0324,
};

#[derive(Clone, Copy)]
enum Isa {
    Rv32I,
    Rv32Ic,
    Rv64Gcb,
}

#[derive(Clone, Copy)]
struct Profile {
    isa: Isa,
    supervisor_1_10: bool,
    ids: Option<Ids>,
    u74_mc: bool,
}

const GENERIC: Profile = Profile {
    isa: Isa::Rv32I,
    supervisor_1_10: false,
    ids: None,
    u74_mc: false,
};
const U74: Profile = Profile {
    isa: Isa::Rv64Gcb,
    supervisor_1_10: true,
    ids: Some(U74_21G1),
    u74_mc: true,
};

#[derive(Debug, PartialEq)]
enum Form {
    CompressedNop,
    LoadDouble,
    UpperPc,
    FenceHint,
    SupervisorFence,
}

fn sample(input: &[u8], profile: Profile) -> Sample<'_, Form> {
    let Some(parcel) = input.first_chunk::<2>() else {
        return Sample::raw(input, DecodeStatus::Truncated);
    };
    let compressed = u16::from_le_bytes(*parcel) & 3 != 3;
    if compressed && !matches!(profile.isa, Isa::Rv32I) {
        return if parcel == &[1, 0] {
            Sample::known(parcel, Form::CompressedNop, None)
        } else {
            Sample::raw(parcel, DecodeStatus::Unknown)
        };
    }
    let Some(row) = input.first_chunk::<4>() else {
        return Sample::raw(input, DecodeStatus::Truncated);
    };
    let rv64 = matches!(profile.isa, Isa::Rv64Gcb);
    let series7 = profile
        .ids
        .filter(|ids| rv64 && ids.vendor == U74_21G1.vendor && ids.arch == U74_21G1.arch);
    let word = u32::from_le_bytes(*row);
    match word {
        // FENCE W,0 with zero fm, rs1 and rd. Never infer the CPU from it.
        0x0100_000f => {
            let specified = profile.u74_mc
                && series7.is_some_and(|ids| ids.implementation == U74_21G1.implementation);
            Sample::known(row, Form::FenceHint, specified.then_some(U74_PAUSE))
        }
        // SFENCE.VMA with rs2=x0. CIP-1200 concerns address-specific
        // invalidation. Do not annotate a global fence or a missing ID.
        _ if word & 0xfff0_7fff == 0x1200_0073 && profile.supervisor_1_10 => {
            let rs1 = (word >> 15) & 31;
            // Keep the published Linux check bounded to reviewed releases.
            let affected = series7.is_some_and(|ids| ids.implementation == 0x0220_0630);
            Sample::known(
                row,
                Form::SupervisorFence,
                (rs1 != 0 && affected).then_some(CIP_1200),
            )
        }
        _ if word & 0x707f == 0x3003 && rv64 => Sample::known(row, Form::LoadDouble, None),
        _ if word & 0x7f == 0x17 => Sample::known(row, Form::UpperPc, None),
        _ => Sample::raw(row, DecodeStatus::Unknown),
    }
}

#[test]
fn hints_do_not_identify_a_vendor_and_neighbors_do_not_match() {
    let pause = 0x0100_000fu32.to_le_bytes();
    assert_eq!(
        sample(&pause, U74),
        Sample::known(&pause, Form::FenceHint, Some(U74_PAUSE))
    );
    for profile in [
        GENERIC,
        Profile { ids: None, ..U74 },
        Profile {
            u74_mc: false,
            ..U74
        },
        Profile {
            ids: Some(Ids {
                vendor: 0x1234,
                ..U74_21G1
            }),
            ..U74
        },
        Profile {
            ids: Some(Ids {
                arch: 1,
                ..U74_21G1
            }),
            ..U74
        },
    ] {
        assert_eq!(
            sample(&pause, profile),
            Sample::known(&pause, Form::FenceHint, None)
        );
    }
    for word in [0x0100_008fu32, 0x0110_000f, 0x1100_000f, 0x0000_000b] {
        let bytes = word.to_le_bytes();
        assert_eq!(
            sample(&bytes, U74),
            Sample::raw(&bytes, DecodeStatus::Unknown)
        );
    }
}

#[test]
fn cip_1200_requires_a_specific_revision_and_a_nonzero_address_register() {
    let address = 0x1205_0073u32.to_le_bytes(); // sfence.vma a0
    let revision = Ids {
        implementation: 0x0220_0630,
        ..U74_21G1
    };
    let affected = Profile {
        ids: Some(revision),
        u74_mc: false,
        ..U74
    };
    assert_eq!(
        sample(&address, affected),
        Sample::known(&address, Form::SupervisorFence, Some(CIP_1200))
    );
    for implementation in [0x0120_0626, 0x0220_0710, U74_21G1.implementation] {
        let other = Profile {
            ids: Some(Ids {
                implementation,
                ..U74_21G1
            }),
            ..affected
        };
        assert_eq!(
            sample(&address, other),
            Sample::known(&address, Form::SupervisorFence, None)
        );
    }
    for ids in [
        None,
        Some(Ids {
            vendor: 0,
            ..revision
        }),
        Some(Ids {
            arch: 1,
            ..revision
        }),
    ] {
        assert_eq!(
            sample(&address, Profile { ids, ..affected }),
            Sample::known(&address, Form::SupervisorFence, None),
        );
    }
    let asid = 0x12b5_0073u32.to_le_bytes(); // sfence.vma a0,a1
    assert_eq!(
        sample(&asid, affected),
        Sample::raw(&asid, DecodeStatus::Unknown)
    );
    let global = 0x1200_0073u32.to_le_bytes();
    assert_eq!(
        sample(&global, affected),
        Sample::known(&global, Form::SupervisorFence, None)
    );
    let unknown = Profile {
        supervisor_1_10: false,
        ..affected
    };
    assert_eq!(
        sample(&address, unknown),
        Sample::raw(&address, DecodeStatus::Unknown)
    );
}

#[test]
fn parcels_respect_compression_xlen_and_truncation() {
    // c.nop / ld ra,0(zero) / auipc ra,1. The last row alone implies
    // neither a branch nor a data reference.
    let bytes = [1, 0, 0x83, 0x30, 0, 0, 0x97, 0x10, 0, 0];
    let rv32c = Profile {
        isa: Isa::Rv32Ic,
        ..GENERIC
    };
    assert_eq!(
        sample(&bytes, rv32c),
        Sample::known(&bytes[..2], Form::CompressedNop, None)
    );
    assert_eq!(
        sample(&bytes, GENERIC),
        Sample::raw(&bytes[..4], DecodeStatus::Unknown)
    );
    assert_eq!(
        sample(&bytes[2..], rv32c),
        Sample::raw(&bytes[2..6], DecodeStatus::Unknown)
    );
    assert_eq!(
        sample(&bytes[2..], U74),
        Sample::known(&bytes[2..6], Form::LoadDouble, None)
    );
    assert_eq!(
        sample(&bytes[6..], U74),
        Sample::known(&bytes[6..], Form::UpperPc, None)
    );
    for short in [&bytes[..1], &bytes[2..4], &bytes[2..5]] {
        assert_eq!(
            sample(short, U74),
            Sample::raw(short, DecodeStatus::Truncated)
        );
    }
}
