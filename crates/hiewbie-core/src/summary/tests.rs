use super::*;
use crate::MemorySource;

#[path = "../../../../tests/fixtures/identity_images.rs"]
mod identity;

fn summary(bytes: Vec<u8>) -> Summary {
    summarize(&mut Document::new(MemorySource::new(bytes))).unwrap()
}

fn value<'a>(summary: &'a Summary, key: &str) -> Option<&'a Value> {
    let fact = summary.facts.iter().find(|fact| fact.key == key);
    fact.map(|fact| &fact.value)
}

#[test]
fn a_file_of_another_kind_has_no_summary() {
    for bytes in [&b""[..], b"M", b"MZ", b"hello\n", b"\x7fELG"] {
        let mut document = Document::new(MemorySource::new(bytes.to_vec()));
        let found = summarize(&mut document);
        assert!(
            found.is_none_or(|summary| !summary.notes.is_empty()),
            "{bytes:?}"
        );
    }
}

#[test]
fn a_coff_object_is_an_object_file() {
    use crate::coff_objects::{code_section, coff_object, external_symbol};
    for (machine, name, bits) in [(0x14c, "x86", 32), (0xaa64, "AArch64", 64)] {
        for big in [false, true] {
            let sections = [code_section(b".text", &[0; 4], &[])];
            let mut bytes = coff_object(machine, big, &sections, &[external_symbol(b"f", 1, 0)]);
            let at = if big { 8 } else { 4 };
            bytes[at..at + 4].copy_from_slice(&951_782_399_u32.to_le_bytes());
            let summary = summary(bytes);
            let text = |key| match value(&summary, key) {
                Some(Value::Text(text)) => text.clone(),
                Some(Value::Number(number)) => number.to_string(),
                other => panic!("{key}: {other:?}"),
            };
            assert_eq!(text("format"), "COFF object");
            assert_eq!(text("kind"), "object file");
            assert_eq!(text("machine"), name);
            assert_eq!(text("bits"), bits.to_string());
            assert_eq!(text("sections"), "1");
            assert_eq!(text("timestamp"), "2000-02-28 23:59:59 UTC");
            assert!(summary.notes.is_empty(), "{:?}", summary.notes);
        }
    }
}

#[test]
fn time_stamps_are_dates_in_utc() {
    for (seconds, text) in [
        (0, "1970-01-01 00:00:00 UTC"),
        (951_782_399, "2000-02-28 23:59:59 UTC"),
        (951_782_400, "2000-02-29 00:00:00 UTC"),
        (u32::MAX, "2106-02-07 06:28:15 UTC"),
    ] {
        assert_eq!(utc(seconds), text);
    }
}

#[test]
fn a_reproducible_build_has_a_hash_and_no_date() {
    let mut bytes = identity::pe(64);
    // The type of the only debug entry.
    bytes[0x6c0 + 12] = 16;
    let summary = summary(bytes);
    assert_eq!(
        value(&summary, "timestamp"),
        Some(&Value::Text(
            "0x6553F100, a hash of the content and not a time".into()
        ))
    );
    assert_eq!(value(&summary, "debug"), None);
}

#[test]
fn a_damaged_part_becomes_a_note_and_the_rest_stays() {
    let mut bytes = identity::pe(32);
    // The key of the version resource, the metadata address and the address
    // of the library name.
    bytes[0x658 + 0x200 + 6] = b'X';
    bytes[0xd00 + 8..0xd00 + 12].copy_from_slice(&0x00ff_0000_u32.to_le_bytes());
    bytes[0x600 + 12..0x600 + 16].copy_from_slice(&0x00ff_0000_u32.to_le_bytes());
    let summary = summary(bytes);
    let notes = summary.notes.join("\n");
    assert!(notes.contains("Version resource: "), "{notes}");
    assert!(notes.contains("Imports: "), "{notes}");
    assert_eq!(value(&summary, "company"), None);
    assert_eq!(
        value(&summary, "dotnet"),
        Some(&Value::Text(
            "header version 2.5, IL only, strong name".into()
        ))
    );
    assert_eq!(value(&summary, "sections"), Some(&Value::Number(2)));
    assert!(value(&summary, "build_id").is_some());
}

#[test]
fn a_blank_version_text_gives_way_to_the_number() {
    let mut bytes = identity::pe(64);
    let utf16 =
        |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let old = utf16("1.2.3.4 (release)");
    let at = bytes
        .windows(old.len())
        .position(|window| window == old)
        .unwrap();
    bytes[at..at + old.len()].copy_from_slice(&utf16(&" ".repeat(old.len() / 2)));
    let summary = summary(bytes);
    assert_eq!(
        value(&summary, "file_version"),
        Some(&Value::Text("1.2.3.4".into()))
    );
    assert_eq!(value(&summary, "copyright"), None);
}

#[test]
fn an_unreadable_dynamic_table_is_reported_once() {
    let names = ["library"; 600];
    let summary = summary(
        identity::Elf {
            libraries: Some(&names),
            sections: true,
            ..identity::Elf::default()
        }
        .image(),
    );
    assert_eq!(value(&summary, "libraries"), None);
    assert_eq!(value(&summary, "sections"), Some(&Value::Number(4)));
    let [note] = &summary.notes[..] else {
        panic!("{:?}", summary.notes);
    };
    assert!(note.contains("PT_DYNAMIC"), "{note}");
}

#[test]
fn long_lists_and_many_notes_are_cut() {
    let mut found = summary(identity::pe(64));
    assert!(found.notes.is_empty(), "{:?}", found.notes);
    found.facts.clear();
    let names = (0..MAX_NAMES + 5).map(|index| index.to_string()).collect();
    found.list("libraries", "Libraries", names);
    let Some(Value::List(libraries)) = value(&found, "libraries") else {
        panic!("{found:?}");
    };
    assert_eq!(libraries.len(), MAX_NAMES);
    assert_eq!(found.notes, ["Libraries: the first 1000 of 1005 names"]);
    for index in 0..100 {
        found.note(index.to_string());
    }
    assert_eq!(found.notes.len(), MAX_NOTES + 1);
    assert_eq!(found.notes.last().unwrap(), "There are more notes.");
}

#[test]
fn debug_information_is_found_after_the_record_limit() {
    // The names of sections without a record are not kept.
    let mut bytes = identity::Elf {
        object: true,
        sections: true,
        debug_info: true,
        ..identity::Elf::default()
    }
    .image();
    let word = |bytes: &[u8], at: usize| {
        u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()) as usize
    };
    let table = word(&bytes, 0x28);
    let old: Vec<[u8; 64]> = bytes[table..].as_chunks::<64>().0.to_vec();
    let [_, debug, names] = old[..] else {
        panic!("{} sections", old.len());
    };
    bytes.truncate(table);
    let mut filler = names;
    filler[32..40].fill(0);
    // The names first, then more sections than there are records.
    for header in [[0; 64], names]
        .into_iter()
        .chain(std::iter::repeat_n(filler, 5000))
        .chain([debug])
    {
        bytes.extend(header);
    }
    bytes[60..62].copy_from_slice(&5003_u16.to_le_bytes());
    bytes[62..64].copy_from_slice(&1_u16.to_le_bytes());
    let summary = summary(bytes);
    assert_eq!(value(&summary, "sections"), Some(&Value::Number(5003)));
    assert_eq!(
        value(&summary, "debug"),
        Some(&Value::Text("DWARF".into())),
        "{summary:?}"
    );
    assert!(summary.notes.is_empty(), "{:?}", summary.notes);
}
