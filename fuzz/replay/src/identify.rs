use std::{cell::Cell, rc::Rc};

use hiewbie_core::{Document, FileOffset, magic, summary};

use crate::source::Source;

/// Above what the readers of one image may read together.
const SUMMARY_READ_LIMIT: usize = 256 << 20;
/// Above what one evaluation may read: the start of the file and the reads at
/// other places.
const READ_LIMIT: usize = 80 << 20;
/// Above the longest description: the rules stop at 4 KiB, and a byte that
/// cannot be printed takes four characters.
const DESCRIPTION_LIMIT: usize = 20 << 10;

/// The type of any input is one printable line, does not depend on how the
/// source cuts its reads, and leaves the document alone. So do the facts
/// about an executable, whose lists are short.
pub(crate) fn check(data: &[u8]) {
    let plain = describe(data, data.len() as u64, usize::MAX);
    assert_eq!(plain, describe(data, data.len() as u64, 7));

    // The rules follow offsets from the file and count from its end.
    describe(data, u64::MAX, usize::MAX);

    let facts = summarize(data, usize::MAX);
    assert_eq!(facts, summarize(data, 7));
    if let Some(summary) = facts {
        assert!(!summary.facts.is_empty() || !summary.notes.is_empty());
        assert!(summary.notes.len() <= 33);
        for fact in &summary.facts {
            assert!(!fact.value.to_string().is_empty(), "{fact:?}");
        }
    }
}

fn summarize(bytes: &[u8], short: usize) -> Option<summary::Summary> {
    let mut document = Document::new(Source {
        bytes,
        len: bytes.len() as u64,
        short,
        read: Rc::new(Cell::new(0)),
        limit: Rc::new(Cell::new(SUMMARY_READ_LIMIT)),
    });
    let found = summary::summarize(&mut document);
    assert!(!document.is_dirty());
    found
}

fn describe(bytes: &[u8], len: u64, short: usize) -> magic::FileType {
    let mut document = Document::new(Source {
        bytes,
        len,
        short,
        read: Rc::new(Cell::new(0)),
        limit: Rc::new(Cell::new(READ_LIMIT)),
    });
    let found = magic::identify(&mut document);
    assert!(!found.description.is_empty());
    assert!(found.description.len() <= DESCRIPTION_LIMIT);
    assert!(!found.description.contains(char::is_control), "{found:?}");
    assert!(!matches!(found.limit, Some(magic::Limit::Read(_))));

    assert!(!document.is_dirty());
    assert_eq!(document.generation(), 0);
    let mut kept = vec![0; bytes.len()];
    let mut done = 0;
    while done < kept.len() {
        let count = document
            .read_at(FileOffset::new(done as u64), &mut kept[done..])
            .unwrap();
        assert_ne!(count, 0);
        done += count;
    }
    assert_eq!(kept, bytes);
    found
}

/// Files of other kinds than the images that the corpus already has.
pub(crate) fn seeds() -> Vec<(&'static str, Vec<u8>)> {
    let mut tar = vec![0; 1024];
    tar[..5].copy_from_slice(b"a.txt");
    tar[257..265].copy_from_slice(b"ustar\x0000");
    let sum = tar.iter().copied().map(u32::from).sum::<u32>() + 8 * u32::from(b' ');
    tar[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let mut central = b"PK\x01\x02\x14\x03\x14\0\0\0\x08\0\x8f\x52\x97\x5d".to_vec();
    central.resize(46, 0);
    central.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0\x2e\0\0\0\0\0\0\0\0\0");
    vec![
        ("tar", tar),
        ("zip-directory", central),
        (
            "png",
            b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x02\x90\0\0\x01\xb7\x08\x02\0\0\0".to_vec(),
        ),
        (
            "ole2",
            [&b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"[..], &[0; 504]].concat(),
        ),
        ("der", b"\x30\x82\x01\x0a\x02\x82\x01\x01\x00\xc0".to_vec()),
        ("json", b"{\"a\": [1, 2, null]}\n".to_vec()),
        ("csv", b"a,b\n1,2\n3,4\n5,6\n".to_vec()),
        ("script", b"#!/usr/bin/env python3\nimport os\n".to_vec()),
        (
            "source",
            b"#include <stdio.h>\n\tint main(void);\n".to_vec(),
        ),
        ("utf-16", b"\xff\xfeh\0i\0\r\0\n\0".to_vec()),
        ("latin-1", b"caf\xe9\n".to_vec()),
    ]
}
