//! The answers of the command line. The tests of the hiewbie program run the
//! packed plugin with the same queries.

use super::{Query, reply};
use crate::json::{self, Fields, Value};
use crate::profile::Profile;
use crate::tests::{Bytes, PROFILE, images};

fn ask(bytes: Vec<u8>, bank: Option<u64>, query: &str) -> super::Reply {
    reply(&mut Bytes(bytes), bank, 0, query, None)
}

fn with_profile(query: &str) -> super::Reply {
    let profile = Profile::from_json(PROFILE).unwrap();
    reply(
        &mut Bytes(images::homebrew()),
        None,
        0,
        query,
        Some(&profile),
    )
}

fn rows(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|line| line.strip_prefix("V "))
        .collect()
}

#[test]
fn a_query_is_words_with_one_output() {
    assert_eq!(Query::parse("  ").unwrap(), Query::default());
    assert_eq!(
        Query::parse("json cpu=C100  tile=2").unwrap(),
        Query {
            json: true,
            cpu: Some(0xc100),
            tile: Some(2),
            ..Query::default()
        }
    );
    assert_eq!(
        Query::parse("extract=title screen 1").unwrap().extract,
        Some(("title screen 1".into(), false))
    );
    for text in [
        "map",
        "json=1",
        "cpu=",
        "cpu=10000",
        "cpu=xyz",
        "tile=-1",
        "json tile-bytes=0",
        "json decoded=runs",
    ] {
        assert!(Query::parse(text).is_err(), "{text}");
    }
}

#[test]
fn header_facts_name_vectors_addresses_tiles_and_resources() {
    let reply = with_profile("cpu=C100 ppu=0000 disasm=C100 tile=0");
    let rows = rows(&reply.text);
    for expected in [
        "NES cartridge: NES 2.0",
        "Mapper: 0  Submapper: 0  Profile: NROM fixed/mirrored",
        "PRG-ROM: FO 10, declared 32768, available 32768, 16 KiB banks 2",
        "Reset vector FO 800C -> CPU $C100: bank 1 -> FO 4110 (Fixed)",
        "CPU $C100: bank 1 -> FO 4110 (Fixed)",
        "  CPU $C100 FO 4110 78       SEI",
        "  CPU $C102 FO 4112 4C 00 C1 JMP $C100 -> FO 4110 (Fixed)",
        "PPU $0000: bank 0 -> FO 8010 (Fixed)",
        "CHR tile 0 in physical bank 0: FO 8010+10",
        "11112222",
        "Bitplanes: F0 F0 F0 F0 F0 F0 F0 F0 0F 0F 0F 0F 0F 0F 0F 0F",
        "Analyst preview palette: #101010 #5078F0 #F0A028 #FAFAFA",
        "    Pointer 2: CPU $CC00: bank 1 -> FO 4C10 (Fixed)",
        "    Raw text: HELLO\\u{0}",
        "    Decoded 6 bytes: [41, 41, 41, 42, 42, 43]",
    ] {
        assert!(rows.contains(&expected), "{expected}\n{}", reply.text);
    }
    assert!(rows.iter().all(|row| row.chars().count() <= 120));
}

#[test]
fn an_answer_that_needs_a_bank_says_so() {
    let refused = |bytes: Vec<u8>, bank, query, reason: &str| {
        let reply = ask(bytes, bank, query);
        assert!(reply.text.starts_with("X "), "{}", reply.text);
        assert!(reply.text.contains(reason), "{}", reply.text);
        assert!(reply.derived.is_empty());
    };
    let ux = || images::uxrom(3);
    refused(ux(), None, "disasm=8000", "no qualified PRG backing");
    refused(ux(), None, "tile=0", "CHR bank is incomplete");
    refused(images::cnrom(2), None, "tile=0", "select a CNROM CHR bank");
    refused(images::homebrew(), None, "tile-bytes=512", "tiles 0 to 511");
    refused(
        images::homebrew(),
        None,
        "extract=x",
        "no resource with that name",
    );
    refused(vec![0; 64], None, "", "No iNES or NES 2.0 signature");
    assert!(
        with_profile("decoded=message")
            .text
            .contains("no declared decoding transformation")
    );
    let unselected = ask(ux(), None, "cpu=8000").text;
    assert!(unselected.contains("CPU $8000: bank - -> unavailable (Unresolved)"));
    let selected = ask(ux(), Some(1), "cpu=8000").text;
    assert!(selected.contains("CPU $8000: bank 1 -> FO 4010 (Selected)"));
    let selected = ask(images::cnrom(2), Some(1), "ppu=0000").text;
    assert!(selected.contains("PPU $0000: bank 1 -> FO A010 (Selected)"));
}

#[test]
fn derived_bytes_are_exact() {
    assert_eq!(with_profile("extract=message").derived, b"HELLO\0");
    assert_eq!(with_profile("extract=runs").derived, [3, 65, 2, 66, 1, 67]);
    assert_eq!(with_profile("decoded=runs").derived, b"AAABBC");
    let tile = ask(images::cnrom(2), Some(1), "tile-bytes=511");
    assert_eq!(tile.derived, [1; 16]);
}

#[test]
fn the_index_links_every_record_and_names_what_is_missing() {
    let index = with_profile("").text;
    for expected in [
        "V Mapper 0  NROM fixed/mirrored\nV Document 0\n",
        "C 16 1 view.set-mode=hex CPU $8000   PRG   0   fixed",
        "C 32784 1 view.set-mode=hex PPU $0000   CHR   0   fixed",
        "V  Bytes  Source\nC 0 16 view.set-mode=hex     16  Header",
        "C 16400 16384 block.select-file-range  16384  PRG bank 1\n",
        "C 16656 1 view.set-mode=hex CPU $C100   PRG   1   fixed  Vector reset\n",
        "C 19408 64 block.select-file-range     64  Attributes nametable\n",
        "C 17680 6 block.select-file-range      6  Asset message\n",
        "C 17680 1 view.set-mode=hex CPU $C500   PRG   1   fixed  Pointer pointers.0\n",
    ] {
        assert!(index.contains(expected), "{expected}\n{index}");
    }
    let unselected = ask(images::uxrom(3), None, "").text;
    assert!(unselected.contains("V CPU $8000   PRG   -   unresolved"));
    let mut cut = images::homebrew();
    cut.truncate(0x4010);
    let cut = ask(cut, None, "").text;
    assert!(cut.contains("V CHR-ROM    missing\n"), "{cut}");
    assert!(cut.contains("V PRG bank 1   missing\n"), "{cut}");
}

#[test]
fn a_long_index_is_short_and_says_so() {
    let profile = std::str::from_utf8(PROFILE)
        .unwrap()
        .replace("\"entries\":3", "\"entries\":512")
        .replace("\"entries\": 3", "\"entries\": 512");
    let profile = Profile::from_json(profile.as_bytes()).unwrap();
    let mut source = Bytes(images::homebrew());
    let index = reply(&mut source, None, 0, "", Some(&profile)).text;
    let count = index.lines().count();
    assert!((900..=1000).contains(&count), "{count}");
    assert!(index.contains("V Index shortened."));
}

/// A field of a JSON object by its path, `0` for the first item of a list.
fn at<'a>(value: &Value<'a>, path: &str) -> Value<'a> {
    path.split('.')
        .fold(value.clone(), |value, name| match value {
            Value::List(items) => items[name.parse::<usize>().unwrap()].clone(),
            object => Fields::new(object, "test").unwrap().take(name).unwrap(),
        })
}

#[test]
fn the_snapshot_has_the_records_of_schema_1() {
    let reply = with_profile("json tile=0 disasm=C100");
    let value = json::parse(&reply.derived).unwrap();
    let text = |path| match at(&value, path) {
        Value::Text(text) => text,
        other => panic!("{path}: {other:?}"),
    };
    let number = |path| match at(&value, path) {
        Value::Integer(number) => number,
        other => panic!("{path}: {other:?}"),
    };
    assert_eq!(number("schema"), 1);
    assert_eq!(text("cartridge.version"), "nes2");
    assert_eq!(text("cartridge.profile"), "nrom");
    assert_eq!(text("windows.0.status"), "fixed");
    assert_eq!(number("tile.logical"), 0x8010);
    assert_eq!(text("disassembly.0.instruction.text"), "SEI");
    assert_eq!(number("disassembly.2.target.file"), 0x4110);
    assert_eq!(number("profile.identity.marker_bank"), 1);
    assert_eq!(number("context.revision"), 1);
    let Value::List(records) = at(&value, "records") else {
        panic!("no records");
    };
    let find = |id: &str| {
        records
            .iter()
            .find(|record| at(record, "id") == Value::Text(id.into()))
            .unwrap()
    };
    let pointer = find("nes.pointer.pointers.2");
    assert_eq!(at(pointer, "target.file"), Value::Integer(0x4c10));
    assert_eq!(at(pointer, "source.raw"), Value::Integer(0x4c34));
    let reset = find("nes.vector.reset");
    assert_eq!(at(reset, "source.logical"), Value::Integer(0x800c));
    let runs = find("nes.resource.runs");
    assert_eq!(
        at(runs, "resource.kind.type"),
        Value::Text("rle_pairs".into())
    );
    // The offsets of a changed document are not those of the file.
    let mut source = Bytes(images::homebrew());
    let changed = super::reply(&mut source, None, 3, "json", None);
    assert!(changed.text.starts_with("X Save the document first"));
}
