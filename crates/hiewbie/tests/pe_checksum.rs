#![cfg(unix)]

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::MetadataExt,
};

use hiewbie::file::FileSource;
use hiewbie_core::{Document, Editor, FileOffset, MAX_READ_BYTES, PeChecksumProgress};

#[path = "../../../tests/fixtures/pe_directories.rs"]
mod pe;

#[test]
#[ignore = "requires a sparse filesystem and reads more than 4 GiB"]
fn checksum_scans_a_sparse_pe_past_four_gib() {
    const FIELD: usize = 0xd8;
    const STORED: u32 = 0xab12_3456;
    const TAIL: u64 = (1 << 32) + 2;
    const LENGTH: u64 = TAIL + 3;
    const SUFFIX: [u8; 3] = [0xae, 0xbd, 0xcc];
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("sparse-pe.exe");
    let header = pe::runtime_sample(0x8664);
    let mut stored_header = header.clone();
    pe::dword(&mut stored_header, FIELD, STORED);
    {
        let mut file = File::create(&path).unwrap();
        file.write_all(&stored_header).unwrap();
        file.seek(SeekFrom::Start(TAIL)).unwrap();
        file.write_all(&SUFFIX).unwrap();
        file.sync_all().unwrap();
    }
    let backing = File::open(&path).unwrap();
    assert_eq!(backing.metadata().unwrap().len(), LENGTH);
    assert!(backing.metadata().unwrap().blocks() * 512 < 1024 * 1024);

    // The header checksum slot and entire hole contribute zero. Both
    // populated regions start at even offsets. The last word is zero-padded.
    let (words, _) = header.as_chunks::<2>();
    let sum = words
        .iter()
        .map(|&pair| u64::from(u16::from_le_bytes(pair)))
        .sum::<u64>()
        + u64::from(u16::from_le_bytes([SUFFIX[0], SUFFIX[1]]))
        + u64::from(SUFFIX[2]);
    let expected = ((sum - 1) % 65535 + 1 + LENGTH) as u32;

    let mut editor = Editor::new(Document::new(FileSource::open(&path).unwrap()), false);
    let generation = editor.document().generation();
    let canceled = editor.begin_pe_checksum().unwrap();
    let PeChecksumProgress::Pending(canceled) = editor.step_pe_checksum(canceled).unwrap() else {
        panic!("the sparse scan must yield after the first chunk");
    };
    assert_eq!(canceled.position(), (MAX_READ_BYTES as u64, LENGTH));
    drop(canceled);
    assert_eq!(editor.document().generation(), generation);
    assert!(!editor.document().is_dirty());
    assert!(!editor.is_editing());

    let mut scan = editor.begin_pe_checksum().unwrap();
    let proposal = loop {
        let (previous, total) = scan.position();
        assert_eq!(total, LENGTH);
        assert!(previous < total);
        match editor.step_pe_checksum(scan).unwrap() {
            PeChecksumProgress::Pending(next) => {
                assert_eq!(next.position(), (previous + MAX_READ_BYTES as u64, total));
                scan = next;
            }
            PeChecksumProgress::Ready(proposal) => {
                assert!(total - previous <= MAX_READ_BYTES as u64);
                break proposal;
            }
        }
    };
    assert_eq!(proposal.length(), LENGTH);
    assert_eq!(proposal.range().offset, FileOffset::new(FIELD as u64));
    assert_eq!(proposal.stored(), STORED);
    assert_eq!(proposal.proposed(), expected);
    assert!(!editor.document().is_dirty());

    editor
        .document_mut()
        .overwrite(FileOffset::new(TAIL), &[0x78])
        .unwrap();
    assert!(editor.apply_pe_checksum(&proposal).is_err());
    let mut file = backing;
    let mut stored = [0; 4];
    file.seek(SeekFrom::Start(FIELD as u64)).unwrap();
    file.read_exact(&mut stored).unwrap();
    assert_eq!(stored, STORED.to_le_bytes());
    let mut tail = [0; SUFFIX.len()];
    file.seek(SeekFrom::Start(TAIL)).unwrap();
    file.read_exact(&mut tail).unwrap();
    assert_eq!(tail, SUFFIX);
}
