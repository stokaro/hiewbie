//! Source-backed examples for deferred CPU catalog entries. These tests
//! describe a small set of expected rows, not a decoder exposed to users.
//! All bytes are generated here. See docs/cpu-encodings.md for provenance.
use hiewbie_core::capabilities::{Status, current};
use hiewbie_core::instructions::{CPU_CATALOG_VERSION, CpuNote, DecodeStatus};

#[path = "cpu_candidates/ebpf.rs"]
mod ebpf;
#[path = "cpu_candidates/riscv.rs"]
mod riscv;

#[derive(Debug, PartialEq)]
struct Sample<'a, T> {
    bytes: &'a [u8],
    reading: Result<T, DecodeStatus>,
    note: Option<CpuNote>,
}

impl<'a, T> Sample<'a, T> {
    fn raw(bytes: &'a [u8], reason: DecodeStatus) -> Self {
        Self {
            bytes,
            reading: Err(reason),
            note: None,
        }
    }

    fn known(bytes: &'a [u8], reading: T, note: Option<CpuNote>) -> Self {
        Self {
            bytes,
            reading: Ok(reading),
            note,
        }
    }
}

#[test]
fn candidate_notes_belong_to_the_catalog_but_enable_no_backend() {
    let report = current();
    for id in ["decode.riscv32", "decode.riscv64", "decode.ebpf"] {
        let capability = report.get(id).unwrap();
        assert_eq!(capability.status, Status::Unavailable, "{id}");
        assert!(capability.backend.is_none());
    }
    let catalog = include_str!("../../../docs/cpu-encodings.md");
    assert!(catalog.contains(&format!("CPU encoding catalog v{CPU_CATALOG_VERSION}")));
    for note in [riscv::U74_PAUSE, riscv::CIP_1200, ebpf::LONG_JUMP] {
        assert!(catalog.contains(note.entry), "{}", note.entry);
        assert!(catalog.contains(note.comment), "{}", note.comment);
    }
}
