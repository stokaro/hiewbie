use super::*;
use hiewbie_document_view::{Source, Span};
use sections::{dword, qword};

const SAMPLE: &[u8] = include_bytes!("../../../tests/fixtures/gpu/sample.cubin");

struct File(Vec<u8>);

impl Source for File {
    fn document(&self) -> Span {
        Span {
            offset: 0,
            len: self.0.len() as u64,
        }
    }

    fn read(&self, at: u64, part: &mut [u8]) -> bool {
        part.copy_from_slice(&self.0[at as usize..][..part.len()]);
        true
    }
}

// Reproduce the image facts of this one generated sample, independently of
// edits to the symbol and attribute records under test. CLI tests use the host.
fn image() -> String {
    use std::fmt::Write;
    let mut image = "format ELF64\n".to_string();
    for header in SAMPLE[0x12b8 + 64..].as_chunks::<64>().0 {
        let start = 0x40 + dword(header, 0) as usize;
        let name = std::str::from_utf8(SAMPLE[start..].split(|b| *b == 0).next().unwrap()).unwrap();
        let size = qword(header, 32);
        let offset = qword(header, 24);
        writeln!(image, "section {offset} {size} 0 {size} {name}").unwrap();
    }
    image
}

fn edited(at: usize, bytes: &[u8]) -> Index {
    let mut file = File(SAMPLE.to_vec());
    file.0[at..at + bytes.len()].copy_from_slice(bytes);
    browse(&file, &image())
}

#[test]
fn separate_code_symbol_metadata_and_relocation_sources() {
    let index = edited(0, &[]);
    for (name, offset, len) in [
        ("Kernel  clear", 0xb00, 256),
        ("Device function  twice", 0xc00, 256),
        ("Kernel  fill", 0xd00, 384),
        ("Symbol 20", 0x5b8, 24),
        (".nv.info.fill  96", 0x8e0, 96),
        (".nv.constant0.fill", 0x1098, 540),
        (".rela.text.fill[0]", 0x970, 24),
        (".nv.info  108", 0x7fc, 108),
    ] {
        let row = index.rows.iter().find(|(_, s)| s.contains(name)).unwrap();
        assert_eq!(row.0, Some(Span { offset, len }), "{name}");
    }
    assert_eq!(
        index
            .rows
            .iter()
            .filter(|(_, s)| s.contains("Kernel"))
            .count(),
        2
    );
}

#[test]
fn only_validated_targets_and_ranges_can_be_followed() {
    for (at, change) in [(4, 1), (5, 2), (16, 3), (18, 62), (48, 0xff), (0x86a, 2)] {
        let mut index = edited(at, &[change]);
        assert!(!index.render(0).contains("Kernel"));
    }
    assert!(edited(0x86a, &[1]).render(0).contains("sm_90a"));
    assert!(edited(0x5b8, &[0; 4]).render(0).contains("<unnamed #20>"));
    let bad_value = edited(0x5b8 + 8, &[0xff; 8]);
    assert!(
        bad_value
            .rows
            .iter()
            .any(|(s, t)| t.contains("Kernel  fill") && s.is_none())
    );
    let file = File(SAMPLE.to_vec());
    assert!(!browse(&file, "").render(0).contains("Kernel"));
    assert!(
        !browse(&file, &image().replace("3328 384", "3329 384"))
            .render(0)
            .contains("Kernel")
    );
    for end in [0, 18, 63, 64, 0x12b8, SAMPLE.len() - 1] {
        assert!(
            !browse(&File(SAMPLE[..end].to_vec()), &image())
                .render(0)
                .contains("Kernel")
        );
    }
}

#[test]
fn unknown_attributes_remain_raw_and_damaged_ones_stop_locally() {
    let mut index = edited(0x885, &[0xff]);
    assert!(index.render(0).contains("attribute FF"));
    let mut index = edited(0x886, &[0xff, 0xff]);
    let report = index.render(0);
    assert!(report.contains("incomplete or unknown attribute"));
    assert!(report.contains(".nv.info.fill  attribute"));
    assert!(report.contains("Device function  twice"));
}

#[test]
fn nobits_never_turns_into_a_file_range() {
    let mut file = File(SAMPLE.to_vec());
    file.0[0x12b8 + 20 * 64 + 4..][..4].copy_from_slice(&NOBITS.to_le_bytes());
    let image = image().replace(
        "4248 540 0 540 .nv.constant0.fill",
        "4248 0 0 540 .nv.shared.fill",
    );
    let index = browse(&file, &image);
    assert!(
        index
            .rows
            .iter()
            .any(|(s, t)| t.contains("memory only") && s.is_none())
    );
}
