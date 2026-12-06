use super::*;
use crate::formats::{ImageSignature, StructureStatus};
use crate::patch::{MachOSignatureEvidence, SignatureAssessment, SignatureImpact};
use crate::{Command, Editor, MemorySource, PatchPlan};

use crate::pe_directory_fixture as pe_fixture;

#[path = "../../../../../tests/fixtures/macho_signature.rs"]
mod macho_signature;
use macho_signature::signed_macho;

fn macho(machine: u32, scatter: u32) -> Vec<u8> {
    let mut bytes = signed_macho(scatter);
    pe_fixture::dword(&mut bytes, 4, machine);
    bytes
}

fn unsigned_macho(machine: u32) -> Vec<u8> {
    let mut bytes = macho(machine, 0);
    pe_fixture::dword(&mut bytes, 16, 0);
    pe_fixture::dword(&mut bytes, 20, 0);
    bytes
}

fn fat_macho(fat64: bool, members: &[Vec<u8>]) -> Vec<u8> {
    let entry_size = if fat64 { 32 } else { 20 };
    let mut bytes = vec![0; 8 + members.len() * entry_size];
    let magic = if fat64 {
        0xcafe_babf_u32
    } else {
        0xcafe_babe_u32
    };
    bytes[..4].copy_from_slice(&magic.to_be_bytes());
    bytes[4..8].copy_from_slice(&(members.len() as u32).to_be_bytes());
    for (index, member) in members.iter().enumerate() {
        let at = 8 + index * entry_size;
        let offset = 0x1000_u64 * (index as u64 + 1);
        let cpu = u32::from_le_bytes(member[4..8].try_into().unwrap());
        bytes[at..at + 4].copy_from_slice(&cpu.to_be_bytes());
        if fat64 {
            bytes[at + 8..at + 16].copy_from_slice(&offset.to_be_bytes());
            bytes[at + 16..at + 24].copy_from_slice(&(member.len() as u64).to_be_bytes());
            bytes[at + 24..at + 28].copy_from_slice(&12_u32.to_be_bytes());
        } else {
            bytes[at + 8..at + 12].copy_from_slice(&(offset as u32).to_be_bytes());
            bytes[at + 12..at + 16].copy_from_slice(&(member.len() as u32).to_be_bytes());
            bytes[at + 16..at + 20].copy_from_slice(&12_u32.to_be_bytes());
        }
        bytes.resize(offset as usize + member.len(), 0);
        bytes[offset as usize..offset as usize + member.len()].copy_from_slice(member);
    }
    bytes
}

fn fat64_directory(members: &[(u32, u64, u64)]) -> Vec<u8> {
    let mut bytes = vec![0; 8 + members.len() * 32];
    bytes[..4].copy_from_slice(&0xcafe_babf_u32.to_be_bytes());
    bytes[4..8].copy_from_slice(&(members.len() as u32).to_be_bytes());
    for (index, &(cpu, offset, size)) in members.iter().enumerate() {
        let at = 8 + index * 32;
        bytes[at..at + 4].copy_from_slice(&cpu.to_be_bytes());
        bytes[at + 8..at + 16].copy_from_slice(&offset.to_be_bytes());
        bytes[at + 16..at + 24].copy_from_slice(&size.to_be_bytes());
        bytes[at + 24..at + 28].copy_from_slice(&12_u32.to_be_bytes());
    }
    bytes
}

struct SparseMachO {
    len: u64,
    chunks: Vec<(u64, Vec<u8>)>,
}

impl ByteSource for SparseMachO {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> std::io::Result<usize> {
        output.fill(0);
        let request_start = offset.get();
        let request_end = request_start + output.len() as u64;
        for (chunk_start, chunk) in &self.chunks {
            let chunk_end = *chunk_start + chunk.len() as u64;
            let start = request_start.max(*chunk_start);
            let end = request_end.min(chunk_end);
            if start >= end {
                continue;
            }
            let output_start = (start - request_start) as usize;
            let chunk_offset = (start - chunk_start) as usize;
            let len = (end - start) as usize;
            output[output_start..output_start + len]
                .copy_from_slice(&chunk[chunk_offset..chunk_offset + len]);
        }
        Ok(output.len())
    }
}

fn known_checksum(bytes: &[u8], field: usize) -> u32 {
    let sum: u64 = bytes
        .chunks(2)
        .enumerate()
        .map(|(i, pair)| {
            let a = 2 * i;
            let byte = |j: usize| {
                if (field..field + 4).contains(&(a + j)) {
                    0
                } else {
                    *pair.get(j).unwrap_or(&0)
                }
            };
            u64::from(byte(0)) + 256 * u64::from(byte(1))
        })
        .sum();
    let folded = if sum == 0 { 0 } else { (sum - 1) % 65535 + 1 };
    (folded + bytes.len() as u64) as u32
}

fn preview<S: ByteSource>(editor: &mut Editor<S>) -> PeChecksumProposal {
    let mut run = editor.begin_pe_checksum().unwrap();
    loop {
        match editor.step_pe_checksum(run).unwrap() {
            PeChecksumProgress::Pending(next) => run = next,
            PeChecksumProgress::Ready(result) => return result,
        }
    }
}

#[test]
fn checksum_repair_covers_pending_and_file_only_bytes_and_is_one_edit() {
    let field = 0x98 + 64;
    for machine in [0x14c, 0x8664] {
        let mut original = pe_fixture::sample(machine);
        pe_fixture::dword(&mut original, field, 0x1234_5678);
        original.resize(MAX_READ_BYTES + 3, 0);
        original[MAX_READ_BYTES - 1..].copy_from_slice(&[0xff, 0xff, 0xff, 0xa1]);
        let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
        editor.dispatch(Command::BeginEdit).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(0x200)))
            .unwrap();
        editor.dispatch(Command::WriteByte(0x23)).unwrap();
        original[0x200] = 0x23;
        let proposal = preview(&mut editor);
        assert_eq!(proposal.proposed(), known_checksum(&original, field));
        assert_eq!(proposal.stored(), 0x1234_5678);
        assert_eq!(proposal.length(), original.len() as u64);
        assert!(proposal.has_certificate());
        let cursor = editor.cursor();
        assert!(editor.apply_pe_checksum(&proposal).unwrap());
        assert_eq!(editor.cursor(), cursor);
        let mut actual = [0; 4];
        editor
            .document_mut()
            .read_at(proposal.range().offset, &mut actual)
            .unwrap();
        assert_eq!(actual, proposal.proposed().to_le_bytes());
        editor.dispatch(Command::Undo).unwrap();
        editor
            .document_mut()
            .read_at(proposal.range().offset, &mut actual)
            .unwrap();
        assert_eq!(actual, proposal.stored().to_le_bytes());
        assert!(editor.document().is_byte_modified(FileOffset::new(0x200)));
        editor.dispatch(Command::Redo).unwrap();
        editor
            .document_mut()
            .read_at(proposal.range().offset, &mut actual)
            .unwrap();
        assert_eq!(actual, proposal.proposed().to_le_bytes());
    }
}

#[test]
fn checksum_review_rejects_stale_different_and_read_only_documents() {
    let source = || Document::new(MemorySource::new(pe_fixture::sample(0x8664)));
    let mut editor = Editor::new(source(), false);
    let mut other = Editor::new(source(), false);
    let run = editor.begin_pe_checksum().unwrap();
    assert!(other.step_pe_checksum(run).is_err());
    let run = editor.begin_pe_checksum().unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x200), &[0x12])
        .unwrap();
    assert!(editor.step_pe_checksum(run).is_err());
    let proposal = preview(&mut editor);
    assert!(other.apply_pe_checksum(&proposal).is_err());
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x200), &[0x13])
        .unwrap();
    assert!(editor.apply_pe_checksum(&proposal).is_err());
    let mut reader = Editor::new(source(), true);
    let read_only = preview(&mut reader);
    assert!(matches!(
        reader.apply_pe_checksum(&read_only),
        Err(Error::ReadOnly)
    ));
    assert!(!reader.document().is_dirty());
    let mut malformed = pe_fixture::sample(0x14c);
    pe_fixture::word(&mut malformed, 0x94, 64);
    let mut invalid = Editor::new(Document::new(MemorySource::new(malformed)), false);
    assert!(invalid.begin_pe_checksum().is_err());
    assert!(!invalid.document().is_dirty());
}

#[test]
fn dropping_an_incomplete_checksum_leaves_bytes_and_history_untouched() {
    let mut bytes = pe_fixture::sample(0x8664);
    bytes.resize(3 * MAX_READ_BYTES, 0);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    let run = editor.begin_pe_checksum().unwrap();
    let PeChecksumProgress::Pending(run) = editor.step_pe_checksum(run).unwrap() else {
        panic!("one read cannot complete the scan");
    };
    assert_eq!(
        run.position(),
        (MAX_READ_BYTES as u64, 3 * MAX_READ_BYTES as u64)
    );
    drop(run);
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.is_editing());
    assert!(!editor.document().is_dirty());
}

#[test]
fn bounded_final_step_preserves_64_bit_offset_and_checksum_length() {
    struct Sparse {
        header: Vec<u8>,
    }
    impl ByteSource for Sparse {
        fn len(&self) -> u64 {
            (1 << 32) + 5
        }
        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
            assert!(out.len() <= MAX_READ_BYTES);
            out.fill(0);
            if let Ok(start) = usize::try_from(offset.get())
                && start < self.header.len()
            {
                let len = out.len().min(self.header.len() - start);
                out[..len].copy_from_slice(&self.header[start..start + len]);
            }
            if offset.get() + out.len() as u64 == self.len() {
                *out.last_mut().unwrap() = 0x8b;
            }
            Ok(out.len())
        }
    }
    let header = pe_fixture::sample(0x8664);
    let prefix = known_checksum(&header, 0x98 + 64) - header.len() as u32;
    let mut document = Document::new(Sparse { header });
    let mut run = PeChecksumRun::start(&mut document).unwrap();
    run.offset = (1 << 32) - 2;
    run.sum = prefix;
    let PeChecksumProgress::Ready(proposal) = run.step(&mut document).unwrap() else {
        panic!("the final seven bytes fit in one chunk");
    };
    let total = prefix + 0x8b;
    assert_eq!(proposal.proposed(), (total - 1) % 65535 + 1 + 5);
    assert_eq!(proposal.length(), (1 << 32) + 5);
}

#[test]
fn patch_advisory_uses_the_persisted_pe_certificate_directory() {
    let mut editor = Editor::new(
        Document::new(MemorySource::new(pe_fixture::sample(0x8664))),
        false,
    );
    let proposal = preview(&mut editor);
    assert!(editor.apply_pe_checksum(&proposal).unwrap());
    let document = editor.document_mut();
    let plan = PatchPlan::new(document).unwrap();
    assert_eq!(
        plan.signature_impact(document, None).unwrap(),
        Some(SignatureImpact::PeChecksumOnly)
    );
    document.overwrite(FileOffset::new(0x128), &[0; 8]).unwrap();
    assert!(plan.signature_impact(document, None).is_err());
    assert_eq!(
        PatchPlan::new(document)
            .unwrap()
            .signature_impact(document, None)
            .unwrap(),
        Some(SignatureImpact::PeMayInvalidate)
    );
}

#[test]
fn macho_signature_uses_checked_code_and_blob_ranges() {
    let bytes = signed_macho(0);
    let image = formats::inspect(&mut Document::new(MemorySource::new(bytes.clone())), None)
        .unwrap()
        .unwrap();
    assert_eq!(
        image.signature,
        Some(ImageSignature::MachO {
            command: FileRange {
                offset: FileOffset::new(32),
                len: 16
            },
            blob: Some(FileRange {
                offset: FileOffset::new(0x400),
                len: 0x80
            }),
            coverage: Some(FileRange {
                offset: FileOffset::new(0),
                len: 0x380
            }),
        })
    );
    assert_eq!(image.records[0].status, StructureStatus::Interpreted);
    for (offset, expected) in [
        (0x200, SignatureImpact::MachOMayInvalidate),
        (0x430, SignatureImpact::MachOMayInvalidate),
        (0x390, SignatureImpact::MachOCoverageUnchanged),
        (0x1f, SignatureImpact::MachOMayInvalidate),
    ] {
        let mut document = Document::new(MemorySource::new(bytes.clone()));
        document
            .overwrite(FileOffset::new(offset), &[0xfa])
            .unwrap();
        assert_eq!(
            PatchPlan::new(&document)
                .unwrap()
                .signature_impact(&mut document, None)
                .unwrap(),
            Some(expected)
        );
    }
    let mut document = Document::new(MemorySource::new(signed_macho(48)));
    let image = formats::inspect(&mut document, None).unwrap().unwrap();
    assert_eq!(image.records[0].status, StructureStatus::Unsupported);
    assert!(image.records[0].target.is_some());
    document.overwrite(FileOffset::new(0x390), &[0xfa]).unwrap();
    assert_eq!(
        PatchPlan::new(&document)
            .unwrap()
            .signature_impact(&mut document, None)
            .unwrap(),
        Some(SignatureImpact::MachOMayInvalidate)
    );
}

#[test]
fn signed_fat_member_coverage_is_in_global_file_offsets() {
    let arm = signed_macho(0);
    let mut x64 = signed_macho(0);
    pe_fixture::dword(&mut x64, 4, 0x0100_0007);
    let mut bytes = vec![0; 0x2500];
    for (offset, word) in [
        (0, 0xcafe_babe_u32),
        (4, 2),
        (8, 0x0100_000c),
        (16, 0x1000),
        (20, 0x500),
        (24, 12),
        (28, 0x0100_0007),
        (36, 0x2000),
        (40, 0x500),
        (44, 12),
    ] {
        bytes[offset..offset + 4].copy_from_slice(&word.to_be_bytes());
    }
    bytes[0x1000..0x1500].copy_from_slice(&arm);
    bytes[0x2000..0x2500].copy_from_slice(&x64);
    let mut document = Document::new(MemorySource::new(bytes));
    let image = formats::inspect(&mut document, Some(1)).unwrap().unwrap();
    assert!(matches!(
        image.signature,
        Some(ImageSignature::MachO { coverage: Some(range), .. })
            if range.offset == FileOffset::new(0x2000) && range.len == 0x380
    ));
    document.overwrite(FileOffset::new(0x1200), &[1]).unwrap();
    let plan = PatchPlan::new(&document).unwrap();
    assert_eq!(
        plan.signature_impact(&mut document, Some(1)).unwrap(),
        Some(SignatureImpact::MachOOtherSlices)
    );
    assert_eq!(
        plan.signature_impact(&mut document, Some(0)).unwrap(),
        Some(SignatureImpact::MachOMayInvalidate)
    );
}

#[test]
fn universal_signature_assessment_reports_every_affected_member_independently() {
    let bytes = fat_macho(false, &[macho(0x0100_000c, 0), macho(0x0100_0007, 0)]);
    let mut document = Document::new(MemorySource::new(bytes));
    document
        .overwrite(FileOffset::new(0x1200), &[0xa1])
        .unwrap();
    document
        .overwrite(FileOffset::new(0x2390), &[0xb2])
        .unwrap();
    let assessment = PatchPlan::new(&document)
        .unwrap()
        .signature_assessment(&mut document)
        .unwrap()
        .unwrap();
    let SignatureAssessment::MachO {
        directory_changed,
        members,
    } = assessment
    else {
        panic!("expected universal Mach-O assessment");
    };
    assert!(!directory_changed);
    assert_eq!(members.len(), 2);
    assert_eq!(members[0].index, 0);
    assert_eq!(members[0].machine, crate::formats::Machine::Aarch64);
    assert!(members[0].coverage_changed);
    assert!(!members[0].outside_checked_ranges_changed);
    assert_eq!(members[1].index, 1);
    assert_eq!(members[1].machine, crate::formats::Machine::X86_64);
    assert!(!members[1].coverage_changed);
    assert!(members[1].outside_checked_ranges_changed);

    let lines = SignatureAssessment::MachO {
        directory_changed,
        members,
    }
    .lines();
    assert!(lines[0].contains("Member 0 AArch64 @1000+500"));
    assert!(lines[0].contains("covered code"));
    assert!(lines[1].contains("Member 1 x86-64 @2000+500"));
    assert!(lines[1].contains("coverage unchanged"));
}

#[test]
fn universal_signature_assessment_distinguishes_unsigned_and_unavailable_members() {
    let bytes = fat_macho(
        true,
        &[
            unsigned_macho(0x0100_000c),
            macho(0x0100_0007, 48),
            macho(0x0100_000c, 0),
        ],
    );
    let mut document = Document::new(MemorySource::new(bytes));
    document
        .overwrite(FileOffset::new(0x1100), &[0xa1])
        .unwrap();
    document
        .overwrite(FileOffset::new(0x2390), &[0xb2])
        .unwrap();
    document
        .overwrite(FileOffset::new(0x3020), &[0xc3])
        .unwrap();
    document
        .overwrite(FileOffset::new(0x3430), &[0xd4])
        .unwrap();
    let SignatureAssessment::MachO { members, .. } = PatchPlan::new(&document)
        .unwrap()
        .signature_assessment(&mut document)
        .unwrap()
        .unwrap()
    else {
        panic!("expected universal Mach-O assessment");
    };
    assert_eq!(members.len(), 3);
    assert_eq!(members[0].evidence, MachOSignatureEvidence::Unsigned);
    assert_eq!(members[1].evidence, MachOSignatureEvidence::Unavailable);
    assert_eq!(members[2].evidence, MachOSignatureEvidence::Checked);
    assert!(members[2].command_changed);
    assert!(members[2].blob_changed);
}

#[test]
fn universal_directory_and_structural_changes_keep_affected_members_unassessed() {
    let bytes = fat_macho(false, &[macho(0x0100_000c, 0), macho(0x0100_0007, 0)]);
    let mut directory = Document::new(MemorySource::new(bytes.clone()));
    directory
        .overwrite(FileOffset::new(16), &[0, 0, 0x20, 0])
        .unwrap();
    let SignatureAssessment::MachO {
        directory_changed,
        members,
    } = PatchPlan::new(&directory)
        .unwrap()
        .signature_assessment(&mut directory)
        .unwrap()
        .unwrap()
    else {
        panic!("expected universal Mach-O assessment");
    };
    assert!(directory_changed);
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].index, 0);
    assert!(members[0].mapping_changed);

    let mut shifted = Document::new(MemorySource::new(bytes));
    shifted.insert(FileOffset::new(0x1800), &[0]).unwrap();
    let SignatureAssessment::MachO { members, .. } = PatchPlan::new(&shifted)
        .unwrap()
        .signature_assessment(&mut shifted)
        .unwrap()
        .unwrap()
    else {
        panic!("expected universal Mach-O assessment");
    };
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].index, 1);
    assert!(members[0].mapping_changed);
}

#[test]
fn fat64_signature_assessment_keeps_member_offsets_above_four_gibibytes() {
    let first = macho(0x0100_000c, 0);
    let second = macho(0x0100_0007, 0);
    let high = 0x1_0000_1000_u64;
    let directory = fat64_directory(&[
        (0x0100_000c, 0x1000, first.len() as u64),
        (0x0100_0007, high, second.len() as u64),
    ]);
    let source = SparseMachO {
        len: high + second.len() as u64,
        chunks: vec![(0, directory), (0x1000, first), (high, second)],
    };
    let mut document = Document::new(source);
    document
        .overwrite(FileOffset::new(high + 0x200), &[0xa5])
        .unwrap();
    let SignatureAssessment::MachO { members, .. } = PatchPlan::new(&document)
        .unwrap()
        .signature_assessment(&mut document)
        .unwrap()
        .unwrap()
    else {
        panic!("expected universal Mach-O assessment");
    };
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].index, 1);
    assert_eq!(members[0].file.offset, FileOffset::new(high));
    assert!(members[0].coverage_changed);
}

#[test]
fn universal_signature_assessment_rejects_stale_edit_undo_and_redo_generations() {
    let bytes = fat_macho(false, &[macho(0x0100_000c, 0), macho(0x0100_0007, 0)]);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(0x1200)))
        .unwrap();
    editor.dispatch(Command::WriteByte(0xa1)).unwrap();
    let plan = PatchPlan::new(editor.document()).unwrap();
    assert!(
        plan.signature_assessment(editor.document_mut())
            .unwrap()
            .is_some()
    );
    editor.dispatch(Command::Undo).unwrap();
    assert!(plan.signature_assessment(editor.document_mut()).is_err());
    editor.dispatch(Command::Redo).unwrap();
    assert!(plan.signature_assessment(editor.document_mut()).is_err());
}

#[test]
fn pe_signature_assessment_retains_checksum_and_other_edit_distinction() {
    let mut editor = Editor::new(
        Document::new(MemorySource::new(pe_fixture::sample(0x8664))),
        false,
    );
    let proposal = preview(&mut editor);
    assert!(editor.apply_pe_checksum(&proposal).unwrap());
    let document = editor.document_mut();
    assert_eq!(
        PatchPlan::new(document)
            .unwrap()
            .signature_assessment(document)
            .unwrap(),
        Some(SignatureAssessment::Pe(SignatureImpact::PeChecksumOnly))
    );

    let image = formats::inspect(document, None).unwrap().unwrap();
    let Some(ImageSignature::Pe {
        certificates: Some(certificates),
        ..
    }) = image.signature
    else {
        panic!("fixture must declare a certificate");
    };
    document.overwrite(FileOffset::new(0x200), &[0x42]).unwrap();
    document.overwrite(certificates.offset, &[0x24]).unwrap();
    assert_eq!(
        PatchPlan::new(document)
            .unwrap()
            .signature_assessment(document)
            .unwrap(),
        Some(SignatureAssessment::Pe(SignatureImpact::PeMayInvalidate))
    );
}
