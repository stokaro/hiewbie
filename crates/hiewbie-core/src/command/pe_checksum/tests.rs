use super::*;
use crate::formats::{ImageSignature, StructureStatus};
use crate::patch::SignatureImpact;
use crate::{Command, Editor, MemorySource, PatchPlan};

use crate::pe_directory_fixture as pe_fixture;

#[path = "../../../../../tests/fixtures/macho_signature.rs"]
mod macho_signature;
use macho_signature::signed_macho;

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
